//! Wrong links: files Shoko linked to another episode than the one they hold.
//!
//! - **Judging.** [`sonoko_decision::links`] judges each file by its name and its neighbours'. Nothing of it is stored: the
//!   verdicts are worked out from the mirror each time, and only the links the user marks as right are kept.
//! - **The guard.** While a file on an episode is suspect, no file of that episode leaves the library as a duplicate: not by
//!   Move All, the task, by hand, or as a replaced file ([`doubts`]).
//! - **Relinking.** Saves the file's release record in Shoko again with the right episode, after writing the old one into the
//!   journal, and reads the file back. Each change can be undone.
//! - **Shoko's own deletion.** Saving a release makes Shoko look for redundant files in the whole series when it is set to
//!   delete them on import. With several wrong links in a series that could take the only copy of an episode, so nothing is
//!   relinked or brought back while it is on.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use axum::Json;
use axum::extract::{Path as UrlPath, State};
use serde::Deserialize;
use serde_json::{Value, json};
use sonoko_decision::links::{LinkEpisode, LinkFile, Verdict};
use sonoko_shoko::ShokoClient;
use sonoko_store::{EpisodeRow, LinkChange, LinkedFile};

use crate::grab::history;
use crate::{ApiError, AppState};

/// One link or file changed at a time.
#[derive(Clone)]
pub struct LinkState {
    pub(crate) changing: Arc<tokio::sync::Mutex<()>>,
    /// How often a file being brought back is looked for in Shoko.
    pub poll: Duration,
    /// How long Shoko is given to identify a file by itself before its link is saved for it. A search of Shoko's own that
    /// ended later would replace that link.
    pub grace: Duration,
}

impl Default for LinkState {
    fn default() -> Self {
        Self { changing: Arc::default(), poll: Duration::from_secs(10), grace: Duration::from_secs(120) }
    }
}

pub(crate) fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

// ── Judging ─────────────────────────────────────────────────────────────────

pub(crate) fn link_file(file: &LinkedFile) -> LinkFile {
    LinkFile {
        id: file.shoko_file_id,
        name: file_name(&file.path).to_string(),
        original_name: file.original_filename.as_deref().map(|name| file_name(name).to_string()),
        folder: file.path.rsplit_once(['/', '\\']).map_or(String::new(), |(folder, _)| folder.to_string()),
        episodes: file.episodes.clone(),
    }
}

pub(crate) fn link_episode(episode: &EpisodeRow) -> LinkEpisode {
    LinkEpisode {
        eid: episode.eid,
        kind: episode.ep_type,
        number: episode.ep_number,
        titles: [&episode.title_en, &episode.title_romaji].into_iter().flatten().cloned().collect(),
    }
}

/// An anime's files and episodes with the verdicts on them.
pub(crate) struct Judged {
    pub files: Vec<LinkedFile>,
    pub episodes: Vec<EpisodeRow>,
    pub verdicts: Vec<Verdict>,
}

pub(crate) async fn judge_anime(state: &AppState, aid: i64, marks: &HashMap<(String, i64), i64>) -> Result<Judged, ApiError> {
    let files = state.store.linked_files(aid).await?;
    let episodes = state.store.episodes_of(aid).await?;
    let confirmed: HashSet<(i64, i64)> =
        files.iter().filter_map(|file| Some((file.shoko_file_id, *marks.get(&(file.ed2k.as_ref()?.to_uppercase(), file.size))?))).collect();
    let (named, known) = (files.iter().map(link_file).collect::<Vec<_>>(), episodes.iter().map(link_episode).collect::<Vec<_>>());
    // Reading hundreds of names takes a while, so not on the server's own threads.
    let verdicts = tokio::task::spawn_blocking(move || sonoko_decision::links::judge(&named, &known, &confirmed))
        .await
        .map_err(|error| ApiError::internal(error.to_string()))?;
    Ok(Judged { files, episodes, verdicts })
}

/// The files whose place is in doubt: suspect links that share an episode, and files being brought back into the library,
/// which return with the link they had.
pub async fn doubts(state: &AppState) -> Result<HashSet<i64>, ApiError> {
    let marks = state.store.link_marks().await?;
    let mut out = returning(state).await?;
    for aid in state.store.anime_with_shared_episodes().await? {
        out.extend(sonoko_decision::links::suspects(&judge_anime(state, aid, &marks).await?.verdicts));
    }
    Ok(out)
}

/// Files being brought back whose link is not settled yet.
async fn returning(state: &AppState) -> Result<HashSet<i64>, ApiError> {
    let mut out = HashSet::new();
    for change in state.store.open_link_changes().await?.into_iter().filter(|change| change.kind != "relink") {
        out.extend(change.shoko_file_id);
        if let Some(path) = &change.shoko_path {
            out.extend(state.store.files_at_paths(std::slice::from_ref(path)).await?.into_iter().map(|(file, _, _)| file));
        }
    }
    Ok(out)
}

/// Why a file may not leave the library as a duplicate, when a link on one of its episodes is in doubt. One of a file's
/// several places may always go.
pub async fn guard(state: &AppState, shoko_file_id: i64) -> Result<(), ApiError> {
    if state.store.file_locations(shoko_file_id).await?.len() > 1 {
        return Ok(());
    }
    let marks = state.store.link_marks().await?;
    let mut doubtful = returning(state).await?;
    for aid in state.store.anime_of_file(shoko_file_id).await? {
        doubtful.extend(sonoko_decision::links::suspects(&judge_anime(state, aid, &marks).await?.verdicts));
    }
    for (_, eid) in state.store.file_episode_links(&[shoko_file_id]).await? {
        if state.store.whole_files(eid).await?.iter().any(|file| doubtful.contains(file)) {
            return Err(ApiError::new(
                axum::http::StatusCode::CONFLICT,
                "A file on this episode may be linked to the wrong one, so this could be the only copy of an episode. Check it in Activity > Duplicates > Wrong Links first",
            ));
        }
    }
    Ok(())
}

// ── The report ──────────────────────────────────────────────────────────────

pub(crate) fn episode_json(episode: Option<&EpisodeRow>) -> Value {
    episode.map_or(Value::Null, |episode| {
        json!({
            "eid": episode.eid,
            "aid": episode.aid,
            "number": episode.ep_number,
            "type": episode.ep_type,
            "title": episode.title_en.clone().or_else(|| episode.title_romaji.clone()),
        })
    })
}

/// `GET /links/suspects`: the files sharing an episode whose link is in doubt, with why and the episode they seem to be. Also
/// the links marked as right, and how many episodes have several files by each way of counting.
pub async fn suspects(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let marks = state.store.link_marks().await?;
    let franchises = state.store.file_franchises().await?;
    let mut titles: HashMap<i64, String> = HashMap::new();
    let (mut records, mut marked, mut anime) = (Vec::new(), Vec::new(), 0);
    for aid in state.store.anime_with_shared_episodes().await? {
        anime += 1;
        let judged = judge_anime(&state, aid, &marks).await?;
        let files: HashMap<i64, &LinkedFile> = judged.files.iter().map(|file| (file.shoko_file_id, file)).collect();
        let episodes: HashMap<i64, &EpisodeRow> = judged.episodes.iter().map(|episode| (episode.eid, episode)).collect();
        for verdict in judged.verdicts.iter().filter(|verdict| verdict.shared) {
            let Some(file) = files.get(&verdict.file_id) else { continue };
            let is_marked =
                file.ed2k.as_ref().is_some_and(|hash| marks.get(&(hash.to_uppercase(), file.size)).is_some_and(|eid| *eid == verdict.eid));
            if !verdict.outcome.is_suspect() && !is_marked {
                continue;
            }
            let series = franchises.get(&verdict.file_id).and_then(|ids| ids.first().copied());
            let series_title = match series {
                Some(id) => {
                    if let std::collections::hash_map::Entry::Vacant(entry) = titles.entry(id) {
                        entry.insert(crate::cleanup::franchise_title(&state, id).await);
                    }
                    Some(titles[&id].clone())
                }
                None => None,
            };
            let row = json!({
                "fileId": verdict.file_id,
                "path": file.path,
                "name": file_name(&file.path),
                "originalName": file.original_filename,
                "size": file.size,
                "ed2k": file.ed2k,
                "seriesId": series,
                "seriesTitle": series_title,
                "aid": aid,
                "episode": episode_json(episodes.get(&verdict.eid).copied()),
                "proposed": episode_json(verdict.proposed.and_then(|eid| episodes.get(&eid).copied())),
                "outcome": verdict.outcome,
                "confidence": if verdict.outcome.is_mislink() { "high" } else { "low" },
                "evidence": verdict.evidence,
                "reason": verdict.reason,
            });
            if is_marked { marked.push(row) } else { records.push(row) }
        }
    }
    records.sort_by_cached_key(|row| {
        (row["seriesTitle"].as_str().unwrap_or_default().to_lowercase(), row["episode"]["number"].as_i64(), row["name"].to_string())
    });
    let counts = state.store.shared_counts().await?;
    Ok(Json(json!({
        "records": records,
        "marked": marked,
        // Shoko counts every link, so also files that hold only a part of an episode. The two differing by that much is no fault.
        "counts": { "linkedEpisodes": counts.linked, "wholeEpisodes": counts.whole, "anime": anime },
    })))
}

#[derive(Debug, Deserialize)]
pub struct MarkBody {
    correct: bool,
}

/// `PUT /links/{fileId}` with `{correct}`: marks the file's link as right, so it is no longer doubted, or clears the mark.
/// Marks are kept by hash and size, so they hold when the file leaves and returns.
pub async fn mark(State(state): State<AppState>, UrlPath(id): UrlPath<i64>, Json(body): Json<MarkBody>) -> Result<Json<Value>, ApiError> {
    let links = state.store.file_episode_links(&[id]).await?;
    let location = state.store.file_locations(id).await?.into_iter().next().ok_or_else(ApiError::not_found)?;
    let [(_, eid)] = links[..] else {
        return Err(ApiError::bad_request("Only a file linked to one episode can be marked"));
    };
    let hash = hash_of(&state, id).await?;
    state.store.mark_link(&hash, location.size, body.correct.then_some(eid)).await?;
    changed(&state);
    Ok(Json(json!({ "fileId": id, "eid": eid, "correct": body.correct })))
}

/// A file's ED2K hash: from the mirror, or from Shoko for a file mirrored before hashes were kept.
async fn hash_of(state: &AppState, id: i64) -> Result<String, ApiError> {
    for aid in state.store.anime_of_file(id).await? {
        let files = state.store.linked_files(aid).await?;
        if let Some(hash) = files.into_iter().find(|file| file.shoko_file_id == id).and_then(|file| file.ed2k) {
            return Ok(hash.to_uppercase());
        }
    }
    let shoko = state.shoko.client().ok_or_else(|| ApiError::bad_request("Shoko is not connected"))?;
    let file = shoko.file(id).await.map_err(|error| ApiError::bad_request(format!("Shoko did not answer: {error}")))?;
    let hash = file.as_ref().and_then(|file| file.hash("ED2K")).map(str::to_uppercase);
    let hash = hash.ok_or_else(|| ApiError::bad_request("Shoko has no hash for that file yet"))?;
    state.store.set_file_hash(id, &hash).await?;
    Ok(hash)
}

/// Tells the browsers the links, duplicates and folders changed.
pub(crate) fn changed(state: &AppState) {
    for resource in ["links", "duplicates", "dumpfolder", "history"] {
        state.hub.send(resource, "updated", json!({}));
    }
}

// ── Relinking ───────────────────────────────────────────────────────────────

/// Shoko, when it may be changed: connected, answering, with an administrator's key, and not set to delete files by itself.
/// Nothing has changed when this refuses.
pub(crate) async fn shoko_to_change(state: &AppState) -> Result<Arc<ShokoClient>, String> {
    let shoko = state.shoko.client().ok_or("Shoko is not connected, so nothing was changed")?;
    match shoko.is_admin().await {
        Ok(true) => {}
        Ok(false) => return Err("Shoko's API key is not an administrator's, so nothing was changed".into()),
        Err(error) => return Err(format!("Shoko did not answer, so nothing was changed: {error}")),
    }
    match shoko.deletes_redundant_files().await {
        Ok(false) => Ok(shoko),
        Ok(true) => Err("Shoko is set to delete redundant files on import (Settings > Release Management in Shoko). Saving one link makes it check the whole series, and it could delete the only copy of an episode. Turn that off first; nothing was changed".into()),
        Err(error) => Err(format!("Sonoko could not read Shoko's settings, so nothing was changed: {error}")),
    }
}

/// The episodes of a Shoko file: (episode, percent).
pub(crate) fn links_of(file: &sonoko_shoko::models::File) -> Vec<(i64, i64)> {
    let row = sonoko_mirror::file_row(file);
    let mut links: Vec<(i64, i64)> = row.episodes.iter().map(|episode| (episode.eid, episode.percent)).collect();
    links.sort_unstable();
    links.dedup();
    links
}

/// A release record linked to one whole episode and nothing else. Everything else in it stays, or Shoko would lose its group,
/// source and version. A file with no record gets a plain one.
pub(crate) fn release_for(old: Option<&Value>, name: &str, aid: i64, eid: i64) -> Value {
    let now = sonoko_store::now();
    let mut release = old.cloned().unwrap_or_else(|| {
        json!({
            "ProviderName": "User",
            "Version": sonoko_decision::links::name_version(name),
            "OriginalFilename": name,
            "IsCorrupted": false,
            "IsDeprecated": false,
            "Source": "Unknown",
            "Updated": now,
            "Created": now,
            "DeferToNext": false,
        })
    });
    // Without the record's other IDs: they name what the wrong episode is on other sites.
    release["CrossReferences"] = json!([{ "AnidbEpisodeID": eid, "AnidbAnimeID": aid, "PercentageStart": 0, "PercentageEnd": 100 }]);
    release["PreventRescan"] = json!(true);
    release
}

/// Puts a Shoko file into the mirror as Shoko has it now, and brings the episodes' statuses up to date.
pub(crate) async fn mirror_file(state: &AppState, file: &sonoko_shoko::models::File) -> Result<(), ApiError> {
    let mut tx = state.store.begin().await?;
    sonoko_store::upsert_file(&mut tx, &sonoko_mirror::file_row(file)).await?;
    tx.commit().await.map_err(sonoko_store::StoreError::from)?;
    let _ = state.library.refresh_status().await;
    Ok(())
}

/// Saves the release that links a file to its approved episode, and reads the file back. The change must be in the journal,
/// with the old record. When Shoko ends up with anything else, the old record is put back and this says why.
pub(crate) async fn save_link(
    state: &AppState,
    shoko: &ShokoClient,
    change: &LinkChange,
    file_id: i64,
    old: Option<&Value>,
) -> Result<(), String> {
    let release = release_for(old, &change.name, change.aid, change.eid);
    state.store.set_link_change_release(change.id, &release.to_string()).await.map_err(|error| error.to_string())?;
    let saved = shoko.save_release_info(file_id, &release).await;
    let problem = match shoko.file(file_id).await {
        Ok(Some(file)) if links_of(&file) == [(change.eid, 100)] => {
            return mirror_file(state, &file).await.map_err(|error| error.message());
        }
        // Refused, and the links are as they were.
        Ok(Some(file)) if saved.is_err() && links_of(&file).iter().map(|(eid, _)| *eid).eq(change.old_eids.iter().copied()) => {
            return Err(format!("Shoko did not save the link, and nothing was changed: {}", saved.expect_err("checked")));
        }
        Ok(Some(file)) => {
            format!("Shoko linked the file to {:?}, not to episode {}", links_of(&file), change.eid)
        }
        Ok(None) => return Err("Shoko no longer has the file".into()),
        Err(error) => format!("Shoko did not say how the file is linked now: {error}"),
    };
    match put_back(shoko, file_id, old).await {
        Ok(()) => Err(format!("{problem}. The old link was put back")),
        Err(error) => Err(format!("{problem}. Putting the old link back failed too: {error}. Undo tries it again")),
    }
}

/// Gives a file the release record it had, or none when it had none.
async fn put_back(shoko: &ShokoClient, file_id: i64, old: Option<&Value>) -> Result<(), sonoko_shoko::ShokoError> {
    match old {
        Some(old) => shoko.save_release_info(file_id, old).await,
        None => shoko.delete_release_info(file_id).await,
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FixBody {
    /// The episode to link the file to.
    eid: i64,
    /// The link the user saw.
    current_eid: i64,
    size: i64,
    ed2k: Option<String>,
}

/// `POST /links/{fileId}/fix`: links the file to the given episode in Shoko, and nothing else. Refuses when the file or its
/// link is not what the user saw.
pub async fn fix(State(state): State<AppState>, UrlPath(id): UrlPath<i64>, Json(body): Json<FixBody>) -> Result<Json<Value>, ApiError> {
    let episode = state.store.episode(body.eid).await?.ok_or_else(|| ApiError::bad_request("Sonoko does not know that episode"))?;
    if body.eid == body.current_eid {
        return Err(ApiError::bad_request("The file is linked to that episode already"));
    }
    let _one = state.links.changing.lock().await;
    let shoko = shoko_to_change(&state).await.map_err(ApiError::bad_request)?;
    let answer = |error: sonoko_shoko::ShokoError| ApiError::bad_request(format!("Shoko did not answer, so nothing was changed: {error}"));
    let file = shoko.file(id).await.map_err(answer)?.ok_or_else(|| ApiError::bad_request("Shoko no longer has that file"))?;
    let hash = file.hash("ED2K").map(str::to_uppercase).ok_or_else(|| ApiError::bad_request("Shoko has no hash for that file yet"))?;
    let links = links_of(&file);
    if links != [(body.current_eid, 100)] || file.size != body.size || body.ed2k.is_some_and(|seen| !seen.eq_ignore_ascii_case(&hash)) {
        mirror_file(&state, &file).await?;
        changed(&state);
        return Err(ApiError::new(
            axum::http::StatusCode::CONFLICT,
            "The file or its link has changed since this list was made, so nothing was changed. Look at it again",
        ));
    }
    let old = shoko.release_info(id).await.map_err(answer)?;
    let path = file.locations.first().map(|location| location.absolute_path.clone().unwrap_or_else(|| location.relative_path.clone()));
    let path = path.unwrap_or_default();
    let change = LinkChange {
        kind: "relink".into(),
        shoko_file_id: Some(id),
        ed2k: Some(hash),
        size: file.size,
        franchise_id: state.store.franchise_of_episode(body.eid).await?,
        aid: episode.aid,
        eid: body.eid,
        old_eids: vec![body.current_eid],
        name: file_name(&path).to_string(),
        shoko_path: Some(path.clone()),
        old_release_json: old.as_ref().map(Value::to_string),
        ..LinkChange::default()
    };
    let change = LinkChange { id: state.store.insert_link_change(&change).await?, ..change };
    if let Err(error) = save_link(&state, &shoko, &change, id, old.as_ref()).await {
        tracing::warn!(file = id, eid = body.eid, %error, "could not relink a file");
        state.store.set_link_change_state(change.id, "failed", Some(&error)).await?;
        return Err(ApiError::bad_request(error));
    }
    state.store.set_link_change_state(change.id, "done", None).await?;
    tracing::info!(file = id, from = body.current_eid, to = body.eid, %path, "relinked a file in Shoko");
    history(
        &state,
        "fileRelinked",
        change.franchise_id,
        &[body.eid],
        json!({ "changeId": change.id, "shokoFileId": id, "name": change.name, "path": path, "oldEids": [body.current_eid], "eid": body.eid,
            "episode": episode.ep_number }),
    )
    .await;
    crate::dumpfolder::recheck_anime(&state, change.aid).await;
    changed(&state);
    Ok(Json(json!({ "changeId": change.id, "fileId": id, "eid": body.eid })))
}

// ── Undo ────────────────────────────────────────────────────────────────────

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UndoBody {
    /// Take the file out of the library even when its episode has no other.
    only_copy: bool,
}

/// `POST /links/changes/{id}/undo`: puts the old link back, or a file back where it came from.
pub async fn undo(State(state): State<AppState>, UrlPath(id): UrlPath<i64>, body: Option<Json<UndoBody>>) -> Result<Json<Value>, ApiError> {
    let _one = state.links.changing.lock().await;
    let change = state.store.link_change(id).await?.ok_or_else(ApiError::not_found)?;
    let undoable = match change.kind.as_str() {
        // A change that failed half way may have left Shoko with the new record.
        "relink" => matches!(change.state.as_str(), "done" | "failed" | "started"),
        _ => matches!(change.state.as_str(), "done" | "failed" | "waiting" | "moved"),
    };
    if !undoable {
        return Err(ApiError::bad_request("There is nothing to undo"));
    }
    if change.kind != "relink" {
        crate::restore::undo(&state, &change, body.unwrap_or_default().only_copy).await?;
        crate::dumpfolder::recheck_anime(&state, change.aid).await;
        changed(&state);
        return Ok(Json(json!({ "changeId": id })));
    }
    let shoko = shoko_to_change(&state).await.map_err(ApiError::bad_request)?;
    let file = find_file(&state, &shoko, &change).await?;
    restore_link(&shoko, &change, file.id).await?;
    let back = shoko.file(file.id).await.map_err(|error| ApiError::bad_request(format!("Shoko did not answer: {error}")))?;
    if let Some(back) = back {
        mirror_file(&state, &back).await?;
        let now: Vec<i64> = links_of(&back).into_iter().map(|(eid, _)| eid).collect();
        if change.old_release_json.is_some() && now != change.old_eids {
            let error = format!("Shoko saved the old record, but the file is linked to {now:?}, not to {:?}", change.old_eids);
            return Err(ApiError::bad_request(error));
        }
    }
    state.store.set_link_change_state(id, "undone", None).await?;
    tracing::info!(file = file.id, from = change.eid, to = ?change.old_eids, "undid a relink in Shoko");
    history(
        &state,
        "relinkUndone",
        change.franchise_id,
        &change.old_eids,
        json!({ "shokoFileId": file.id, "name": change.name, "eid": change.eid, "oldEids": change.old_eids }),
    )
    .await;
    crate::dumpfolder::recheck_anime(&state, change.aid).await;
    changed(&state);
    Ok(Json(json!({ "changeId": id })))
}

/// The Shoko file a change was made to. Its ID changes when it leaves Shoko and returns, its hash does not.
pub(crate) async fn find_file(state: &AppState, shoko: &ShokoClient, change: &LinkChange) -> Result<sonoko_shoko::models::File, ApiError> {
    let same = |file: &sonoko_shoko::models::File| {
        file.size == change.size && file.hash("ED2K").map(str::to_uppercase) == change.ed2k.as_deref().map(str::to_uppercase)
    };
    let mut ids: Vec<i64> = change.shoko_file_id.into_iter().collect();
    for file in state.store.linked_files(change.aid).await? {
        if file.size == change.size && file.ed2k.is_some() && file.ed2k == change.ed2k && !ids.contains(&file.shoko_file_id) {
            ids.push(file.shoko_file_id);
        }
    }
    for id in ids {
        let file = shoko.file(id).await.map_err(|error| ApiError::bad_request(format!("Shoko did not answer: {error}")))?;
        if let Some(file) = file.filter(same) {
            return Ok(file);
        }
    }
    Err(ApiError::bad_request("Shoko no longer has that file, so there is no link to put back"))
}

/// The links a release record gives: (episode, start, end).
fn record_links(release: Option<&Value>) -> BTreeMap<i64, (i64, i64)> {
    release
        .and_then(|release| release["CrossReferences"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|link| {
            Some((
                link["AnidbEpisodeID"].as_i64()?,
                (link["PercentageStart"].as_i64().unwrap_or(0), link["PercentageEnd"].as_i64().unwrap_or(100)),
            ))
        })
        .collect()
}

/// Puts the record a change replaced back in Shoko. Refuses when the link is no longer the one the change made, and answers
/// with both.
pub(crate) async fn restore_link(shoko: &ShokoClient, change: &LinkChange, file_id: i64) -> Result<(), ApiError> {
    let parse = |text: &Option<String>| text.as_deref().and_then(|text| serde_json::from_str::<Value>(text).ok());
    let (old, new) = (parse(&change.old_release_json), parse(&change.new_release_json));
    // No record was saved: there is nothing to put back.
    if new.is_none() {
        return Ok(());
    }
    let answer = |error: sonoko_shoko::ShokoError| ApiError::bad_request(format!("Shoko did not answer, so nothing was changed: {error}"));
    let now = shoko.release_info(file_id).await.map_err(answer)?;
    if record_links(now.as_ref()) == record_links(old.as_ref()) && now.is_some() == old.is_some() {
        return Ok(());
    }
    if record_links(now.as_ref()) != record_links(new.as_ref()) {
        return Err(ApiError::new(axum::http::StatusCode::CONFLICT, "The link has changed since, so it was left as it is")
            .with("current", json!(now))
            .with("saved", json!(new)));
    }
    put_back(shoko, file_id, old.as_ref())
        .await
        .map_err(|error| ApiError::bad_request(format!("Shoko did not put the old link back: {error}")))
}

/// An anime's files whose link is wrong, as far as the evidence is sure.
pub(crate) async fn wrong_files(state: &AppState, aid: i64, marks: &HashMap<(String, i64), i64>) -> Result<HashSet<i64>, ApiError> {
    let judged = judge_anime(state, aid, marks).await?;
    Ok(judged.verdicts.iter().filter(|verdict| verdict.outcome.is_mislink()).map(|verdict| verdict.file_id).collect())
}
