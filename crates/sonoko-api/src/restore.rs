//! Bringing a file back: from the duplicates folder (Restore), or from the dump folder (Import).
//!
//! A file that returns brings the link Shoko remembers for its hash, which may be the one that sent it away, so its link is
//! settled before it counts as back. Each file is a `link_change`, written down before anything moves, and a `RestoreFile`
//! job that goes on from what is written: a restart never moves or copies a file twice.
//!
//! `started` → the file moves into a Shoko folder → `moved` → Shoko is told → `waiting` → Shoko lists the file and its link is
//! right → `done`. A file that Shoko does not list in time stays where it is, `waiting` with an error, until it is tried again.

use std::path::{Path, PathBuf};

use axum::Json;
use axum::extract::State;
use serde::Deserialize;
use serde_json::{Value, json};
use sonoko_jobs::{JobContext, JobError, JobResult, Lane, NewJob};
use sonoko_shoko::ShokoClient;
use sonoko_store::{DumpFile, FolderRow, GrabRow, LinkChange, PathMapRow};

use crate::grab::history;
use crate::links::{file_name, links_of, mirror_file, save_link, shoko_to_change};
use crate::{ApiError, AppState};

pub const KIND: &str = "RestoreFile";

/// Registers the job, and goes on with the files a restart left half way.
pub async fn register(state: &AppState) {
    let job_state = state.clone();
    // Housekeeping runs one job at a time, so files come back one by one.
    state.jobs.register(KIND, Lane::Housekeeping, move |context: JobContext| {
        let state = job_state.clone();
        async move { run(&state, &context).await }
    });
    for change in state.store.open_link_changes().await.unwrap_or_default() {
        if change.kind != "relink" && change.error.is_none() {
            queue(state, change.id, None).await;
        }
    }
}

async fn queue(state: &AppState, id: i64, delay: Option<std::time::Duration>) {
    let mut job = NewJob::new(KIND).payload(json!({ "changeId": id })).dedupe(format!("{KIND}:{id}"));
    if let Some(delay) = delay {
        job = job.delay(delay);
    }
    if let Err(error) = state.jobs.enqueue(job).await {
        tracing::error!(%error, change = id, "could not queue a file's return");
    }
}

// ── Starting ────────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct Item {
    id: i64,
    eid: i64,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct StartBody {
    items: Vec<Item>,
    /// Files that wait for Shoko, to wait for again.
    retry: Vec<i64>,
}

/// `POST /dumpfolder/restore` with `{items: [{id, eid}]}`: brings the files back, one after another. Each is answered with
/// whether it was started, or why not; a file refused stops none of the others.
pub async fn start(State(state): State<AppState>, Json(body): Json<StartBody>) -> Result<Json<Value>, ApiError> {
    shoko_to_change(&state).await.map_err(ApiError::bad_request)?;
    let mut results = Vec::new();
    for item in &body.items {
        let (ok, message) = match start_one(&state, item).await {
            Ok(message) => (true, message),
            Err(error) => (false, error.message()),
        };
        results.push(json!({ "id": item.id, "ok": ok, "message": message }));
    }
    for id in body.retry {
        let waiting = state.store.link_change(id).await?.filter(|change| change.state == "waiting" && change.kind != "relink");
        if waiting.is_some() {
            state.store.restart_link_change(id).await?;
            queue(&state, id, None).await;
        }
        results.push(json!({ "changeId": id, "ok": waiting.is_some(), "message": if waiting.is_some() { "Waiting for Shoko again" } else { "It is not waiting for Shoko" } }));
    }
    crate::links::changed(&state);
    Ok(Json(json!(results)))
}

async fn start_one(state: &AppState, item: &Item) -> Result<String, ApiError> {
    let row = state.store.dump_file(item.id).await?.ok_or_else(|| ApiError::bad_request("The file is no longer listed"))?;
    if row.eid != Some(item.eid) || !matches!(row.confidence.as_deref(), Some("high" | "user")) {
        return Err(ApiError::bad_request("Choose the file's episode first"));
    }
    let open = state.store.open_link_changes().await?;
    if open.iter().any(|change| change.source_path.as_deref() == Some(row.path.as_str())) {
        return Err(ApiError::bad_request("It is on its way already"));
    }
    if open.iter().any(|change| change.kind != "relink" && change.eid == item.eid) {
        return Err(ApiError::bad_request("Another file is being brought back for that episode"));
    }
    unchanged(&row.path, row.size, &row.modified_at).map_err(ApiError::bad_request)?;
    let result = crate::dumpfolder::result_now(state, &row).await?;
    allowed(result).map_err(ApiError::bad_request)?;
    let change = LinkChange {
        kind: if row.folder == crate::dumpfolder::DUMP { "import" } else { "restore" }.into(),
        state: "started".into(),
        size: row.size,
        franchise_id: state.store.franchise_of_episode(item.eid).await?.or(row.franchise_id),
        aid: row.aid.ok_or_else(|| ApiError::bad_request("Choose the file's episode first"))?,
        eid: item.eid,
        name: file_name(&row.path).to_string(),
        source_path: Some(row.path.clone()),
        modified_at: Some(row.modified_at.clone()),
        origin_json: serde_json::to_string(&row).ok(),
        ..LinkChange::default()
    };
    let id = state.store.insert_link_change(&change).await?;
    queue(state, id, None).await;
    Ok("Bringing it back".into())
}

fn allowed(result: &str) -> Result<(), String> {
    match result {
        result if crate::dumpfolder::restorable(result) => Ok(()),
        "inLibrary" => Err("The library has that episode".into()),
        "afterLinkFix" => {
            Err("A file in the library is linked to that episode by mistake. Put its link right first (Duplicates > Wrong Links)".into())
        }
        _ => Err("Choose the file's episode first".into()),
    }
}

/// Whether a file is still the one that was approved.
fn unchanged(path: &str, size: i64, modified_at: &str) -> Result<(), String> {
    match crate::dumpfolder::stamp(Path::new(path)) {
        Err(error) => Err(format!("Sonoko cannot read {path}: {error}")),
        Ok((now, _)) if now != size => Err("The file has changed since it was checked: check it again".into()),
        Ok((_, at)) if at != modified_at => Err("The file has changed since it was checked: check it again".into()),
        Ok((_, at)) if crate::dumpfolder::settling(&at) => Err("The file is still being written".into()),
        Ok(_) => Ok(()),
    }
}

// ── The job ─────────────────────────────────────────────────────────────────

async fn run(state: &AppState, context: &JobContext) -> JobResult {
    let retry = |error: &dyn std::fmt::Display| JobError::Retry(error.to_string());
    let id = context.payload["changeId"].as_i64().ok_or_else(|| JobError::Fail(format!("{KIND} needs changeId")))?;
    let _one = state.links.changing.lock().await;
    let Some(change) = state.store.link_change(id).await.map_err(|error| retry(&error))? else { return Ok("Nothing to bring back".into()) };
    if change.kind == "relink" {
        return Ok("Nothing to bring back".into());
    }
    let change = match change.state.as_str() {
        "started" => {
            // One at a time: the file before this one settles first.
            let before = state.store.open_link_changes().await.map_err(|error| retry(&error))?;
            if before.iter().any(|other| other.kind != "relink" && other.id < id && other.error.is_none()) {
                queue(state, id, Some(state.links.poll)).await;
                return Ok(format!("{} waits for the file before it", change.name));
            }
            match move_in(state, &change).await {
                Ok(change) => change,
                Err(error) => {
                    tracing::warn!(change = id, file = %change.name, %error, "could not bring a file back");
                    state.store.set_link_change_state(id, "failed", Some(&error)).await.map_err(|error| retry(&error))?;
                    crate::links::changed(state);
                    return Err(JobError::Fail(format!("{}: {error}", change.name)));
                }
            }
        }
        "moved" | "waiting" => change,
        _ => return Ok("Nothing to bring back".into()),
    };
    let outcome = settle(state, &change).await;
    crate::links::changed(state);
    match outcome {
        Ok(Some(message)) => Ok(format!("{}: {message}", change.name)),
        Ok(None) => {
            queue(state, id, Some(state.links.poll)).await;
            Ok(format!("{}: waiting for Shoko", change.name))
        }
        Err(error) => {
            tracing::warn!(change = id, file = %change.name, %error, "a returned file's link could not be settled");
            // It is in the library all the same. It can be tried again, or undone.
            state.store.set_link_change_state(id, "waiting", Some(&error)).await.map_err(|error| retry(&error))?;
            crate::links::changed(state);
            Err(JobError::Fail(format!("{}: {error}", change.name)))
        }
    }
}

/// Moves the file into the library, or finds that it has moved already. On an error, the file is where it was.
async fn move_in(state: &AppState, change: &LinkChange) -> Result<LinkChange, String> {
    let text = |error: &dyn std::fmt::Display| error.to_string();
    let source = change.source_path.clone().ok_or("the change names no file")?;
    let modified_at = change.modified_at.clone().unwrap_or_default();
    let moved = match &change.target_path {
        // Cut off after the move, or between a copy and taking the original away. The copy only has its name once it is whole.
        Some(target) if matches!(crate::dumpfolder::stamp(Path::new(target)), Ok((size, at)) if size == change.size && at == modified_at) =>
        {
            if unchanged_now(&source, change.size, &modified_at) {
                std::fs::remove_file(&source).map_err(|error| format!("copied it, but cannot remove {source}: {error}"))?;
            }
            true
        }
        _ => false,
    };
    if !moved {
        unchanged(&source, change.size, &modified_at)?;
        shoko_to_change(state).await?;
        let row = state.store.dump_files().await.map_err(|error| text(&error))?.into_iter().find(|row| row.path == source);
        let row = row.ok_or("The file is no longer listed")?;
        allowed(crate::dumpfolder::result_now(state, &row).await.map_err(|error| error.message())?)?;
        let maps = state.store.path_maps().await.map_err(|error| text(&error))?;
        let (folder, target) = destination(state, change, &row, &maps).await?;
        let shoko_path = crate::handoff::to_shoko(&maps, &target);
        state.store.set_link_change_target(change.id, &target.to_string_lossy(), &shoko_path).await.map_err(|error| text(&error))?;
        let (from, root, size) = (PathBuf::from(&source), crate::handoff::to_local(&maps, "shoko", None, &folder.path), change.size);
        tokio::task::spawn_blocking(move || -> Result<(), String> {
            let directory = target.parent().ok_or("the file has no folder to go to")?;
            std::fs::create_dir_all(directory).map_err(|error| format!("cannot make {}: {error}", directory.display()))?;
            if !crate::handoff::inside(&root, directory).map_err(|error| error.to_string())? {
                return Err(format!("{} is not inside Shoko's folder {}", directory.display(), root.display()));
            }
            room(&from, directory, size)?;
            crate::cleanup::move_to(&from, &target)
        })
        .await
        .map_err(|error| text(&error))??;
    }
    state.store.set_link_change_state(change.id, "moved", None).await.map_err(|error| text(&error))?;
    let change = state.store.link_change(change.id).await.map_err(|error| text(&error))?.ok_or("the change is gone")?;
    tracing::info!(from = %source, to = change.target_path, "moved a file back into the library");
    Ok(change)
}

fn unchanged_now(path: &str, size: i64, modified_at: &str) -> bool {
    matches!(crate::dumpfolder::stamp(Path::new(path)), Ok((now, at)) if now == size && at == modified_at)
}

/// Whether there is room for a file in a folder. On the same drive a move takes none.
pub(crate) fn room(from: &Path, folder: &Path, size: i64) -> Result<(), String> {
    use std::os::unix::fs::MetadataExt;
    let device = |path: &Path| std::fs::metadata(path).map(|data| data.dev());
    if matches!((device(from), device(folder)), (Ok(one), Ok(other)) if one == other) {
        return Ok(());
    }
    let drive = rustix::fs::statvfs(folder).map_err(|error| format!("cannot read the free space of {}: {error}", folder.display()))?;
    let free = drive.f_bavail.saturating_mul(drive.f_frsize);
    if u64::try_from(size).unwrap_or(0) > free {
        return Err(format!("There is no room in {}", folder.display()));
    }
    Ok(())
}

/// Where the file goes: back where it was, when that folder is there and the name is free; else beside most of the anime's
/// files; else where a download of the series would go.
async fn destination(state: &AppState, change: &LinkChange, row: &DumpFile, maps: &[PathMapRow]) -> Result<(FolderRow, PathBuf), String> {
    let folders = state.store.folders().await.map_err(|error| error.to_string())?;
    let managed = |path: &Path| {
        folders.iter().find(|folder| {
            let root = crate::handoff::to_local(maps, "shoko", None, &folder.path);
            path.parent().is_some_and(|parent| parent.is_dir() && crate::handoff::inside(&root, parent).unwrap_or(false))
        })
    };
    if let Some(original) = &row.original_path {
        let path = crate::handoff::to_local(maps, "shoko", None, original);
        if let Some(folder) = managed(&path).filter(|_| std::fs::symlink_metadata(&path).is_err()) {
            return Ok((folder.clone(), path));
        }
    }
    let name = std::ffi::OsString::from(&change.name);
    if change.kind == "restore" {
        let mut counts: Vec<(PathBuf, usize)> = Vec::new();
        for (_, path) in state.store.anime_file_locations(change.aid).await.map_err(|error| error.to_string())? {
            let local = crate::handoff::to_local(maps, "shoko", None, &path);
            let Some(parent) = local.parent() else { continue };
            match counts.iter_mut().find(|(folder, _)| folder == parent) {
                Some((_, count)) => *count += 1,
                None => counts.push((parent.to_path_buf(), 1)),
            }
        }
        counts.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        for (directory, _) in counts {
            if let Some(folder) = managed(&directory.join(&name)) {
                return Ok((folder.clone(), crate::cleanup::free_name(&directory, &name)));
            }
        }
    }
    let settings = crate::handoff::settings(state).await.map_err(|error| error.message())?;
    // As the download it came from would go, or one made up for it.
    let grab = match row.grab_id {
        Some(id) => state.store.grab(id).await.map_err(|error| error.to_string())?,
        None => None,
    };
    let grab = grab.unwrap_or_else(|| GrabRow { release_title: change.name.clone(), ..GrabRow::default() });
    let grab = GrabRow { franchise_id: change.franchise_id, eids: vec![change.eid], ..grab };
    let (folder, directory) = crate::handoff::target(state, &grab, maps, &settings)
        .await
        .map_err(|error| error.message())?
        .ok_or("No Shoko folder to place it in: choose one for the series, or mark a drop source in Shoko")?;
    Ok((folder, crate::cleanup::free_name(&directory, &name)))
}

/// Waits for Shoko to list the file and puts its link right. `None`: not there yet. After an error the file stays in the
/// library, and nothing goes on until it is tried again.
async fn settle(state: &AppState, change: &LinkChange) -> Result<Option<String>, String> {
    let waited = |at: Option<&str>| {
        let at = at.and_then(|at| at.parse::<jiff::Timestamp>().ok());
        at.map_or(0, |at| jiff::Timestamp::now().as_second() - at.as_second())
    };
    let limit = crate::handoff::settings(state).await.map_err(|error| error.message())?.identify_timeout_minutes;
    let late = waited(change.moved_at.as_deref()) >= limit * 60;
    let wait = async |reason: String| -> Result<Option<String>, String> {
        let error = late.then_some(reason.as_str());
        state.store.set_link_change_state(change.id, "waiting", error).await.map_err(|error| error.to_string())?;
        Ok(late.then(|| format!("Shoko has not listed it in {limit} min, so it stays in the library and waits. {reason}")))
    };
    let Some(shoko) = state.shoko.client() else { return wait("Shoko is not connected".into()).await };
    let path = change.shoko_path.clone().ok_or("the change does not say where the file went")?;
    if change.state == "moved" {
        if let Err(error) = shoko.notify_change_detected(&path).await {
            return wait(format!("Shoko was not told about it: {error}")).await;
        }
        state.store.set_link_change_state(change.id, "waiting", None).await.map_err(|error| error.to_string())?;
    }
    let file = match find(state, &shoko, change, &path).await {
        Ok(Some(file)) => file,
        Ok(None) => return wait("Shoko does not list it yet".into()).await,
        Err(error) => return wait(format!("Shoko did not answer: {error}")).await,
    };
    let Some(hash) = file.hash("ED2K").map(str::to_uppercase) else { return wait("Shoko is reading it".into()).await };
    let links = links_of(&file);
    if links != [(change.eid, 100)] {
        let first = change.shoko_file_id.is_none();
        // What Shoko has, written down before anything is saved over it.
        let old = if change.new_release_json.is_none() {
            let old = match shoko.release_info(file.id).await {
                Ok(old) => old,
                Err(error) => return wait(format!("Shoko did not answer: {error}")).await,
            };
            let eids: Vec<i64> = links.iter().map(|(eid, _)| *eid).collect();
            if first || eids != change.old_eids {
                let text = old.as_ref().map(Value::to_string);
                let store = &state.store;
                store.set_link_change_file(change.id, file.id, &hash, &eids, text.as_deref()).await.map_err(|error| error.to_string())?;
            }
            old
        } else {
            change.old_release_json.as_deref().and_then(|text| serde_json::from_str(text).ok())
        };
        // Shoko may be about to identify it.
        let grace = i64::try_from(state.links.grace.as_secs()).unwrap_or(0);
        if links.is_empty() && !late && (if first { 0 } else { waited(Some(&change.updated_at)) }) < grace {
            return Ok(None);
        }
        shoko_to_change(state).await?;
        let listed = state.store.link_change(change.id).await.map_err(|error| error.to_string())?.ok_or("the change is gone")?;
        save_link(state, &shoko, &listed, file.id, old.as_ref())
            .await
            .map_err(|error| format!("It is in the library, but not linked to its episode. {error}"))?;
    } else {
        if change.shoko_file_id.is_none() {
            let old = shoko.release_info(file.id).await.ok().flatten().map(|old| old.to_string());
            state
                .store
                .set_link_change_file(change.id, file.id, &hash, &[change.eid], old.as_deref())
                .await
                .map_err(|error| error.to_string())?;
        }
        mirror_file(state, &file).await.map_err(|error| error.message())?;
    }
    if !state.store.whole_files(change.eid).await.map_err(|error| error.to_string())?.contains(&file.id) {
        return wait("Shoko does not have it on its episode yet".into()).await;
    }
    state.store.set_link_change_state(change.id, "done", None).await.map_err(|error| error.to_string())?;
    forget_row(state, change).await;
    crate::dumpfolder::recheck_anime(state, change.aid).await;
    tracing::info!(path, eid = change.eid, file = file.id, "a file is back in the library");
    history(
        state,
        "fileRestored",
        change.franchise_id,
        &[change.eid],
        json!({ "changeId": change.id, "shokoFileId": file.id, "name": change.name, "from": change.source_path, "path": path, "eid": change.eid,
            "imported": change.kind == "import" }),
    )
    .await;
    Ok(Some("back in the library".into()))
}

/// Takes the file's row out of the inventory, and with it the hold on its episodes.
async fn forget_row(state: &AppState, change: &LinkChange) {
    let Ok(rows) = state.store.dump_files().await else { return };
    if let Some(row) = rows.into_iter().find(|row| Some(&row.path) == change.source_path.as_ref()) {
        let _ = state.store.delete_dump_file(row.id).await;
    }
}

/// The returned file as Shoko has it: by its ID once that is known, since Shoko may have moved it, else by where it was put.
async fn find(
    state: &AppState,
    shoko: &ShokoClient,
    change: &LinkChange,
    path: &str,
) -> Result<Option<sonoko_shoko::models::File>, sonoko_shoko::ShokoError> {
    if let Some(id) = change.shoko_file_id
        && let Some(file) = shoko.file(id).await?
    {
        return Ok(Some(file));
    }
    let plain = |path: &str| path.replace('\\', "/");
    let same = |file: &sonoko_shoko::models::File| {
        file.size == change.size
            && file.locations.iter().filter_map(|place| place.absolute_path.as_deref()).any(|place| plain(place) == plain(path))
    };
    if let Some(file) = shoko.files_at(path).await?.into_iter().find(same) {
        return Ok(Some(file));
    }
    // Shoko may have renamed it on import: the one file of its size that is new since.
    let since = change.moved_at.as_deref().unwrap_or_default();
    match state.store.files_by_size_since(change.size, since).await.unwrap_or_default()[..] {
        [only] => shoko.file(only).await,
        _ => Ok(None),
    }
}

// ── Undo ────────────────────────────────────────────────────────────────────

/// Puts a file back in the folder it came from, with the link it had. Refuses when its episode has no other file, unless
/// `only_copy` says that is meant.
pub async fn undo(state: &AppState, change: &LinkChange, only_copy: bool) -> Result<(), ApiError> {
    let refuse = |text: String| ApiError::bad_request(text);
    let target = change.target_path.clone().filter(|_| change.moved_at.is_some());
    let target = target.ok_or_else(|| refuse("The file never left its folder, so there is nothing to undo".into()))?;
    let source = PathBuf::from(change.source_path.clone().unwrap_or_default());
    let mut origin: DumpFile = change
        .origin_json
        .as_deref()
        .and_then(|text| serde_json::from_str(text).ok())
        .ok_or_else(|| refuse("Sonoko no longer knows where the file came from".into()))?;
    let settings = crate::cleanup::settings(state).await;
    let (folder, name) = if change.kind == "import" {
        (Some(crate::dumpfolder::ready(state, &settings).await?), "Dump")
    } else {
        (settings.duplicates_folder.clone().filter(|folder| folder.is_dir()), "Duplicates")
    };
    let folder = folder.ok_or_else(|| refuse(format!("The {name} Folder is not there, so the file cannot go back")))?;
    // Where it stood, unless the folder is another now.
    let directory = match source.parent().filter(|parent| parent.starts_with(&folder)) {
        Some(parent) => parent.to_path_buf(),
        None => folder.join(crate::handoff::safe_name(&match change.franchise_id {
            Some(id) => crate::cleanup::franchise_title(state, id).await,
            None => "Unknown".into(),
        })),
    };
    let shoko = shoko_to_change(state).await.map_err(refuse)?;
    let maps = state.store.path_maps().await?;
    let file = if change.shoko_file_id.is_some() {
        Some(crate::links::find_file(state, &shoko, change).await?)
    } else {
        // Shoko never listed it, or has only now.
        let path = change.shoko_path.clone().unwrap_or_default();
        find(state, &shoko, change, &path).await.map_err(|error| refuse(format!("Shoko did not answer: {error}")))?
    };
    let location = file.as_ref().and_then(|file| {
        let local = |path: &str| crate::handoff::to_local(&maps, "shoko", None, path);
        let places = file.locations.iter().filter_map(|place| Some((place.id, local(place.absolute_path.as_deref()?))));
        let places: Vec<(i64, PathBuf)> = places.collect();
        places.iter().find(|(_, path)| path.as_path() == Path::new(&target)).or(places.first()).cloned()
    });
    let at = location.as_ref().map_or_else(|| PathBuf::from(&target), |(_, path)| path.clone());
    if let Some(file) = &file
        && !only_copy
    {
        for (eid, _) in links_of(file) {
            if state.store.whole_files(eid).await?.iter().all(|other| *other == file.id) {
                return Err(ApiError::new(
                    axum::http::StatusCode::CONFLICT,
                    "It is now the only file of its episode, which would be missing again",
                )
                .with("onlyCopy", json!(true)));
            }
        }
    }
    match crate::dumpfolder::stamp(&at) {
        Ok((size, _)) if size == change.size => {}
        _ => return Err(refuse(format!("Sonoko cannot find the file at {}, so nothing was changed", at.display()))),
    }
    if let Some(file) = &file {
        crate::links::restore_link(&shoko, change, file.id).await?;
        crate::handoff::stop_seeding(state, file.id).await;
    }
    let (from, file_name, size) = (at.clone(), std::ffi::OsString::from(&change.name), change.size);
    let back = tokio::task::spawn_blocking(move || {
        std::fs::create_dir_all(&directory).map_err(|error| format!("cannot make {}: {error}", directory.display()))?;
        room(&from, &directory, size)?;
        crate::cleanup::move_file(&from, &directory, &file_name)
    })
    .await
    .map_err(|error| ApiError::internal(error.to_string()))?;
    let back = match back {
        Ok(back) => back,
        Err(error) => {
            // It stays, so it keeps the link it was given: the one before may be to the wrong episode.
            let given = change.new_release_json.as_deref().and_then(|text| serde_json::from_str::<Value>(text).ok());
            if let (Some(file), Some(given)) = (&file, given)
                && let Err(problem) = shoko.save_release_info(file.id, &given).await
            {
                return Err(refuse(format!("The file stays in the library: {error}. Its old link is back, and stays too: {problem}")));
            }
            return Err(refuse(format!("The file stays in the library: {error}")));
        }
    };
    // Its row first: with it, the hold on its episodes.
    origin.path = back.to_string_lossy().to_string();
    (origin.size, origin.modified_at) = crate::dumpfolder::stamp(&back).unwrap_or((origin.size, origin.modified_at));
    origin.identified_at = Some(sonoko_store::now());
    state.store.save_dump_file(&origin).await?;
    state.store.set_link_change_state(change.id, "undone", None).await?;
    if let (Some(file), Some((location, _))) = (&file, &location) {
        if let Err(error) = shoko.forget_file_location(*location).await {
            tracing::warn!(%error, location, "Shoko did not forget a file that left the library");
        }
        state.store.forget_location(file.id, *location).await?;
    }
    let _ = state.library.refresh_status().await;
    tracing::info!(from = %at.display(), to = %back.display(), "took a returned file out of the library again");
    history(
        state,
        "restoreUndone",
        change.franchise_id,
        &[change.eid],
        json!({ "name": change.name, "from": at.display().to_string(), "path": back.display().to_string(), "eid": change.eid }),
    )
    .await;
    Ok(())
}
