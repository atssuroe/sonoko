//! Activity > Queue: Send to Dump Folder. Sets finished downloads aside, outside Shoko's sight, for the user to look at
//! (`dumpfolder`) and bring in later (`restore`).
//!
//! Its video files move to `<dump folder>/<franchise>/`, and only once all of them have does the download leave its client and
//! the queue. What could not move is named, and the download stays in the queue; what did move is listed in the dump folder
//! either way. Automatic search leaves the episodes alone while a file is there, unless the user wants another release, since
//! Sonoko would otherwise fetch the same episode again at once.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use axum::Json;
use axum::extract::State;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sonoko_jobs::{JobContext, JobError, JobResult, Lane, NewJob};
use sonoko_store::{DumpFile, GrabRow};

use crate::grab::history;
use crate::links::file_name;
use crate::{ApiError, AppState};

pub const KIND: &str = "SendToDumpFolder";

pub fn register(state: &AppState) {
    let job_state = state.clone();
    state.jobs.register(KIND, Lane::Handoff, move |context: JobContext| {
        let state = job_state.clone();
        async move { run(&state, &context).await }
    });
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct SendBody {
    ids: Vec<i64>,
    /// Look for another release now, and do not hold the episodes back.
    search: bool,
    /// Never take this release again.
    blocklist: bool,
    /// Only say what would happen.
    #[serde(skip_serializing)]
    preview: bool,
}

/// A file to send: where it is, and its place in Shoko when it is in one of Shoko's folders and Shoko lists it.
#[derive(Debug, Clone)]
struct Piece {
    path: PathBuf,
    size: i64,
    in_shoko: Option<(i64, i64)>,
}

/// What sending an item comes to.
#[derive(Debug, Default)]
struct Plan {
    title: String,
    /// Why it stays as it is.
    skip: Option<String>,
    files: Vec<Piece>,
    /// Files that stay in the library: each the only copy of an episode.
    kept: Vec<String>,
    /// The files are in the download client's folder, not Shoko's.
    with_client: bool,
    /// The files stay where they are for the torrent, and a second name or copy goes to the dump folder.
    keeps_seeding: bool,
    stops_seeding: bool,
}

impl Plan {
    fn skip(title: &str, reason: impl Into<String>) -> Self {
        Self { title: title.into(), skip: Some(reason.into()), ..Self::default() }
    }
}

async fn plan(state: &AppState, id: i64) -> Result<Plan, ApiError> {
    if id <= 0 {
        return Ok(Plan::skip("", "Not grabbed by Sonoko: map it to episodes first"));
    }
    let Some(grab) = state.store.grab(id).await? else { return Ok(Plan::skip("", "No longer in the queue")) };
    let skip = |reason: &str| Ok(Plan::skip(&grab.release_title, reason));
    let finished = grab.client_status.as_deref() == Some("completed") || grab.client_removed;
    match grab.state.as_str() {
        "grabbed" | "downloading" if !finished => skip("Still downloading"),
        "grabbed" | "downloading" | "needs_target" | "import_blocked" | "orphaned_language" | "orphaned_duplicate" => {
            from_client(state, &grab).await
        }
        "placed" | "hashing" => skip("Shoko is still identifying it"),
        "unrecognized" | "verified_other" => from_library(state, &grab).await,
        "verified" => skip("Already imported"),
        _ => skip("It has no files to send"),
    }
}

/// A download still in its client's folder.
async fn from_client(state: &AppState, grab: &GrabRow) -> Result<Plan, ApiError> {
    let title = grab.release_title.as_str();
    let settings = crate::handoff::settings(state).await?;
    let torrent = grab.protocol == "torrent";
    let item = if grab.client_removed { None } else { crate::handoff::current_item(state, grab).await? };
    if item.as_ref().is_some_and(|item| item.status == sonoko_clients::ItemStatus::PostProcessing) {
        return Ok(Plan::skip(title, "The download client is still moving it"));
    }
    let output = item.as_ref().and_then(|item| item.output_path.clone()).or_else(|| grab.output_path.clone());
    let Some(output) = output else { return Ok(Plan::skip(title, "The client did not say where the download is")) };
    let maps = state.store.path_maps().await?;
    let local = crate::handoff::to_local(&maps, "download_client", Some(grab.client_id), &output);
    let names = crate::files::wanted_names(state, grab).await;
    let found = {
        let local = local.clone();
        tokio::task::spawn_blocking(move || videos(&local)).await.map_err(|error| ApiError::internal(error.to_string()))?
    };
    let files: Vec<Piece> = found
        .into_iter()
        // A torrent whose files were chosen: the others may be there in part.
        .filter(|(path, _)| {
            let text = path.to_string_lossy().replace('\\', "/");
            names.as_ref().is_none_or(|names| names.iter().any(|name| text.ends_with(&name.replace('\\', "/"))))
        })
        .map(|(path, size)| Piece { path, size, in_shoko: None })
        .collect();
    if files.is_empty() {
        return Ok(Plan::skip(title, format!("Sonoko finds no video files at {}: check the path maps", local.display())));
    }
    let in_client = torrent && item.is_some();
    Ok(Plan {
        title: title.into(),
        files,
        with_client: true,
        keeps_seeding: in_client && !settings.move_torrents && !grab.seeds_in_place,
        stops_seeding: in_client && (settings.move_torrents || grab.seeds_in_place),
        ..Plan::default()
    })
}

/// The video files of a download, whatever their size: what is not sent would go when the client clears the download away.
/// Only what is named a sample is left.
fn videos(output: &Path) -> Vec<(PathBuf, i64)> {
    let mut files: Vec<(PathBuf, i64)> = if output.is_dir() {
        crate::dumpfolder::walk(output).into_iter().map(|file| (file.path, file.size)).collect()
    } else {
        crate::dumpfolder::stamp(output).map(|(size, _)| (output.to_path_buf(), size)).into_iter().collect()
    };
    let sample = |path: &Path| path.file_stem().is_some_and(|name| name.to_string_lossy().to_lowercase().contains("sample"));
    if files.iter().any(|(path, _)| !sample(path)) {
        files.retain(|(path, _)| !sample(path));
    }
    files.sort();
    files
}

/// A download placed in Shoko's folder that Shoko did not link to its episodes.
async fn from_library(state: &AppState, grab: &GrabRow) -> Result<Plan, ApiError> {
    let maps = state.store.path_maps().await?;
    let local = |path: &str| crate::handoff::to_local(&maps, "shoko", None, path);
    let mut files: Vec<Piece> = Vec::new();
    let mut kept = Vec::new();
    for file in &grab.shoko_file_ids {
        let locations = state.store.file_locations(*file).await?;
        let only = only_copy(state, *file, &grab.shoko_file_ids).await?;
        for location in locations {
            if only {
                kept.push(file_name(&location.path).to_string());
                continue;
            }
            files.push(Piece { path: local(&location.path), size: location.size, in_shoko: Some((*file, location.location_id)) });
        }
    }
    // Placed, and never listed by Shoko.
    for path in &grab.placed_paths {
        let path = local(path);
        let named = kept.iter().any(|name| path.file_name().is_some_and(|own| own.to_string_lossy() == name.as_str()));
        if let Ok((size, _)) = crate::dumpfolder::stamp(&path)
            && !named
            && !files.iter().any(|file| file.path == path)
        {
            files.push(Piece { path, size, in_shoko: None });
        }
    }
    files.retain(|file| crate::dumpfolder::stamp(&file.path).is_ok());
    let title = grab.release_title.clone();
    if files.is_empty() {
        let reason = if kept.is_empty() {
            "Sonoko cannot find its files: check the Shoko path map"
        } else {
            "Each of its files is the only copy of an episode in the library"
        };
        return Ok(Plan { kept, ..Plan::skip(&title, reason) });
    }
    Ok(Plan { title, files, kept, stops_seeding: grab.seeds_in_place && !grab.client_removed, ..Plan::default() })
}

/// Whether the library has an episode only in this file. The other files of the same download do not count: they go too.
async fn only_copy(state: &AppState, file: i64, going: &[i64]) -> Result<bool, ApiError> {
    for (_, eid) in state.store.file_episode_links(&[file]).await? {
        let whole = state.store.whole_files(eid).await?;
        if whole.contains(&file) && whole.iter().all(|other| going.contains(other)) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// `POST /queue/dump` with `{ids, search, blocklist}`: sends the downloads to the dump folder, one after another. With
/// `preview`, only answers what would move, what would stay and why.
pub async fn send(State(state): State<AppState>, Json(body): Json<SendBody>) -> Result<Json<Value>, ApiError> {
    if body.ids.is_empty() {
        return Err(ApiError::bad_request("Choose the downloads to send"));
    }
    let settings = crate::cleanup::settings(&state).await;
    crate::dumpfolder::ready(&state, &settings).await?;
    if !body.preview {
        let (job, _) =
            state.jobs.enqueue(NewJob::new(KIND).payload(json!(body))).await.map_err(|error| ApiError::internal(error.to_string()))?;
        return Ok(Json(json!({ "id": job.id })));
    }
    let mut items = Vec::new();
    let mut total = 0;
    for id in body.ids {
        let plan = match plan(&state, id).await {
            Ok(plan) => plan,
            Err(error) => Plan::skip("", error.message()),
        };
        let size: i64 = plan.files.iter().map(|file| file.size).sum();
        total += size;
        items.push(json!({
            "id": id,
            "title": plan.title,
            "skip": plan.skip,
            "files": plan.files.iter().map(|file| json!({ "name": file_name(&file.path.to_string_lossy()), "size": file.size })).collect::<Vec<_>>(),
            "kept": plan.kept,
            "size": size,
            "keepsSeeding": plan.keeps_seeding,
            "stopsSeeding": plan.stops_seeding,
        }));
    }
    Ok(Json(json!({ "items": items, "size": total })))
}

async fn run(state: &AppState, context: &JobContext) -> JobResult {
    let body: SendBody = serde_json::from_value(context.payload.clone()).map_err(|error| JobError::Fail(error.to_string()))?;
    let (mut sent, mut skipped, mut failed) = (0usize, Vec::new(), Vec::new());
    for id in &body.ids {
        match send_one(state, *id, &body).await {
            Ok(None) => sent += 1,
            Ok(Some(reason)) => skipped.push(reason),
            Err(error) => {
                tracing::warn!(grab = id, %error, "could not send a download to the dump folder");
                failed.push(error);
            }
        }
    }
    crate::links::changed(state);
    crate::queue::notify(state).await;
    let mut text = format!("Sent {sent} download(s) to the dump folder");
    if !skipped.is_empty() {
        text.push_str(&format!(". Skipped: {}", skipped.join("; ")));
    }
    if failed.is_empty() {
        return Ok(text);
    }
    Err(JobError::Fail(format!("{text}. Not sent: {}", failed.join("; "))))
}

/// Sends one download. Answers why it was skipped, if it was. On an error it is still in the queue, and every file is either
/// where it was or in the dump folder and listed there.
async fn send_one(state: &AppState, id: i64, body: &SendBody) -> Result<Option<String>, String> {
    // The hand-off leaves it alone from here, and what it is is read anew.
    let Some(_only) = crate::queue::HandoffGuard::take(&state.queue, id) else {
        return Ok(Some("It is being handed to Shoko right now".into()));
    };
    let text = |error: ApiError| error.message();
    let store = |error: sonoko_store::StoreError| error.to_string();
    let plan = plan(state, id).await.map_err(text)?;
    if let Some(reason) = plan.skip {
        return Ok(Some(if plan.title.is_empty() { reason } else { format!("'{}': {reason}", plan.title) }));
    }
    let Some(grab) = state.store.grab(id).await.map_err(store)? else { return Ok(Some("No longer in the queue".into())) };
    let named = |error: String| format!("'{}': {error}", grab.release_title);
    let settings = crate::cleanup::settings(state).await;
    let root = crate::dumpfolder::ready(state, &settings).await.map_err(text)?;
    let shoko = if plan.files.iter().any(|file| file.in_shoko.is_some()) {
        Some(crate::links::shoko_to_change(state).await.map_err(named)?)
    } else {
        None
    };
    let title = match grab.franchise_id {
        Some(franchise) => crate::cleanup::franchise_title(state, franchise).await,
        None => "Unknown".into(),
    };
    let directory = root.join(crate::handoff::safe_name(&title));
    let (folder, pieces, keep) = (directory.clone(), plan.files.clone(), plan.keeps_seeding);
    tokio::task::spawn_blocking(move || {
        std::fs::create_dir_all(&folder).map_err(|error| format!("cannot make {}: {error}", folder.display()))?;
        let size = pieces.iter().map(|file| file.size).sum();
        pieces.first().map_or(Ok(()), |file| crate::restore::room(&file.path, &folder, size))
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(named)?;
    // A torrent seeding the library's own file has to let go of it first.
    if grab.seeds_in_place && !grab.client_removed {
        let row =
            state.store.download_client(grab.client_id).await.map_err(store)?.ok_or_else(|| named("its download client is gone".into()))?;
        let client = crate::grab::client_for(state, &row).await.map_err(text)?;
        let item = grab.client_item_id.clone().unwrap_or_default();
        client.remove(&item, false).await.map_err(|error| named(format!("{} did not stop seeding it: {error}", row.name)))?;
        state.store.set_grab_client_removed(id).await.map_err(store)?;
    }

    let hold: &[i64] = if body.search { &[] } else { &grab.eids };
    let (mut rows, mut left, mut failed) = (Vec::new(), Vec::new(), Vec::new());
    let sent = state.store.dump_files().await.map_err(store)?;
    for file in &plan.files {
        // Sent by a try that was cut short, and still with the client: a second copy is of no use.
        if let Some(row) = sent.iter().find(|row| row.grab_id == Some(id) && file.in_shoko.is_none() && is_copy(row, &file.path)) {
            left.push(file.path.clone());
            rows.push(row.id);
            continue;
        }
        let (from, folder) = (file.path.clone(), directory.clone());
        let done = tokio::task::spawn_blocking(move || -> Result<(PathBuf, bool), String> {
            let name = from.file_name().ok_or("the file has no name")?;
            let target = crate::cleanup::free_name(&folder, name);
            if keep {
                if std::fs::hard_link(&from, &target).is_err() {
                    crate::cleanup::copy_to(&from, &target)?;
                }
                return Ok((target, true));
            }
            let left = crate::cleanup::move_or_copy(&from, &target)?;
            Ok((target, left.is_some()))
        })
        .await
        .map_err(|error| error.to_string())?;
        let (target, stays) = match done {
            Ok(done) => done,
            Err(error) => {
                failed.push(format!("{}: {error}", file_name(&file.path.to_string_lossy())));
                continue;
            }
        };
        if stays {
            left.push(file.path.clone());
        }
        rows.push(listed(state, &grab, file, &target, hold).await.map_err(store)?);
        if let (Some(shoko), Some((shoko_file, location))) = (&shoko, file.in_shoko) {
            // It is in the dump folder either way. Shoko finds it gone at its next look.
            if let Err(error) = shoko.forget_file_location(location).await {
                tracing::warn!(%error, location, "Shoko did not forget a file that went to the dump folder");
            }
            state.store.forget_location(shoko_file, location).await.map_err(store)?;
        }
    }
    if !failed.is_empty() {
        return Err(format!(
            "'{}' stays in the queue, {} of its {} file(s) in the dump folder. {}",
            grab.release_title,
            rows.len(),
            plan.files.len(),
            failed.join("; ")
        ));
    }
    if plan.with_client && !plan.keeps_seeding && !grab.client_removed {
        let files: Vec<PathBuf> = plan.files.iter().map(|file| file.path.clone()).collect();
        crate::handoff::remove_moved_torrent(state, &grab, &files, &left).await.map_err(text)?;
    }
    if body.blocklist {
        let reason = "Sent to the dump folder";
        let (guid, hash) = (grab.guid.as_deref(), grab.info_hash.as_deref());
        state.store.add_blocklist(grab.franchise_id, &grab.release_title, guid, hash, reason).await.map_err(store)?;
    }
    state.store.set_grab_state(id, "dumped", Some("Sent to the dump folder")).await.map_err(store)?;
    state.events.episodes_changed(state.store.set_episodes_status(&grab.eids, "missing").await.map_err(store)?);
    let _ = state.library.refresh_status().await;
    settle_holds(state, &grab, &rows, hold).await;
    tracing::info!(grab = id, release = %grab.release_title, files = rows.len(), folder = %directory.display(), "sent a download to the dump folder");
    if body.search {
        let mut missing = Vec::new();
        for eid in &grab.eids {
            if state.store.whole_files(*eid).await.map_err(store)?.is_empty() {
                missing.push(*eid);
            }
        }
        if !missing.is_empty() {
            let job = NewJob::new("EpisodeSearch").payload(json!({ "episodeIds": missing }));
            let _ = state.jobs.enqueue(job).await;
        }
    }
    Ok(None)
}

/// Whether a listed file is there and is a copy of another: of its size, time and name, or that name numbered.
fn is_copy(row: &DumpFile, of: &Path) -> bool {
    let stem = |path: &Path| path.file_stem().map(|stem| stem.to_string_lossy().to_string()).unwrap_or_default();
    let same = |one: &Path, other: &Path| matches!((crate::dumpfolder::stamp(one), crate::dumpfolder::stamp(other)), (Ok(one), Ok(other)) if one == other);
    let path = Path::new(&row.path);
    stem(path).starts_with(&stem(of)) && same(path, of)
}

/// Lists a file in the dump folder, and records where it came from.
async fn listed(state: &AppState, grab: &GrabRow, file: &Piece, target: &Path, hold: &[i64]) -> Result<i64, sonoko_store::StoreError> {
    let (size, modified_at) = crate::dumpfolder::stamp(target).unwrap_or((file.size, sonoko_store::now()));
    let path = target.to_string_lossy().to_string();
    let row = DumpFile {
        folder: crate::dumpfolder::DUMP.into(),
        path: path.clone(),
        size,
        modified_at,
        grab_id: Some(grab.id),
        franchise_id: grab.franchise_id,
        origin_eids: grab.eids.clone(),
        hold_eids: hold.to_vec(),
        ..DumpFile::default()
    };
    let id = state.store.save_dump_file(&row).await?;
    history(
        state,
        "sentToDump",
        grab.franchise_id,
        &grab.eids,
        json!({ "grabId": grab.id, "releaseTitle": grab.release_title, "from": file.path.display().to_string(), "to": path, "eids": grab.eids,
            "hold": !hold.is_empty(), "shokoFileId": file.in_shoko.map(|(file, _)| file) }),
    )
    .await;
    Ok(id)
}

/// Each file of a batch holds back its own episode only, where its name tells which; the files that don't tell hold back the
/// rest. So bringing one episode in lets go of that one alone.
async fn settle_holds(state: &AppState, grab: &GrabRow, rows: &[i64], hold: &[i64]) {
    if rows.len() < 2 || hold.is_empty() {
        return;
    }
    if let Err(error) = crate::dumpfolder::check_files(state, rows).await {
        tracing::warn!(error = error.message(), grab = grab.id, "could not tell which episodes a batch's files hold");
        return;
    }
    let Ok(all) = state.store.dump_files().await else { return };
    let mine: Vec<&DumpFile> = all.iter().filter(|row| rows.contains(&row.id)).collect();
    let own = |row: &DumpFile| row.eid.filter(|eid| hold.contains(eid));
    let told: HashSet<i64> = mine.iter().filter_map(|row| own(row)).collect();
    let rest: Vec<i64> = hold.iter().copied().filter(|eid| !told.contains(eid)).collect();
    // Every file tells, and some episodes have none: the first holds those, or nothing would.
    let untold = mine.iter().any(|row| own(row).is_none());
    for (at, row) in mine.iter().enumerate() {
        let mut eids: Vec<i64> = own(row).into_iter().collect();
        if own(row).is_none() || (!untold && at == 0) {
            eids.extend(&rest);
        }
        let _ = state.store.set_dump_file_hold(row.id, &eids).await;
    }
}
