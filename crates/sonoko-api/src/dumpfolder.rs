//! Activity > Dump Folder: the video files in the dump folder and the duplicates folder, and which of them the library is
//! missing.
//!
//! - **The dump folder** is Sonoko's own holding place, which Shoko cannot see: downloads the user sets aside (`queue_dump`)
//!   and files put there by hand. It may not overlap a folder Shoko, a download client or the clean-up uses.
//! - **The inventory** reads names, sizes and times. Each file keeps a row, with what is known of where it came from: history
//!   is pruned, the row is not.
//! - **Identifying** uses the evidence of [`sonoko_decision::links`] against the library's files. What Shoko had a file
//!   linked to is never used: that link may be why the file is here. An answer is kept until the file or the anime changes.
//! - **Checking** looks the episode up in the library each time, and asks Shoko about the ones that seem to be missing.
//!
//! Nothing here moves or changes a file; `restore` does.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use axum::Json;
use axum::extract::{Path as UrlPath, Query, State};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sonoko_decision::language::AudioRule;
use sonoko_decision::links::{LinkEpisode, LinkFile};
use sonoko_jobs::{JobContext, JobError, JobResult, Lane, NewJob};
use sonoko_store::DumpFile;

use crate::cleanup::Settings;
use crate::links::{episode_json, file_name};
use crate::{ApiError, AppState};

pub const CHECK: &str = "CheckDumpFolder";

/// Video files, as Shoko and people know them: more kinds than a download is expected to hold.
const VIDEO_EXTENSIONS: [&str; 22] = [
    "mkv", "mp4", "avi", "m2ts", "webm", "m4v", "mov", "wmv", "ts", "mts", "mpg", "mpeg", "ogm", "ogv", "flv", "rm", "rmvb", "3gp", "divx",
    "vob", "asf", "mk3d",
];
/// A file changed this recently may still be being written.
const SETTLE_SECONDS: i64 = 20;

/// The two inventories, as stored.
pub const DUMP: &str = "dump";
pub const DUPLICATES: &str = "duplicates";

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    done: usize,
    total: usize,
    file: String,
}

/// The running check.
#[derive(Clone, Default)]
pub struct DumpState {
    progress: Arc<Mutex<Option<Progress>>>,
    cancel: Arc<AtomicBool>,
}

// ── The dump folder's place ─────────────────────────────────────────────────

/// A path with its links followed, as far as it exists, and without `.` and `..`.
fn resolve(path: &Path) -> PathBuf {
    let mut plain = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                plain.pop();
            }
            Component::CurDir => {}
            part => plain.push(part),
        }
    }
    for existing in plain.ancestors() {
        if let Ok(real) = std::fs::canonicalize(existing) {
            return real.join(plain.strip_prefix(existing).unwrap_or(Path::new("")));
        }
    }
    plain
}

fn overlap(a: &Path, b: &Path) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

/// Why a folder cannot be the dump folder: it is inside, or holds, a folder something else uses. Checked when it is set and
/// before each move, as Shoko's folders can change in between.
pub async fn problem(state: &AppState, folder: &Path, settings: &Settings) -> Result<Option<String>, ApiError> {
    if !folder.is_absolute() {
        return Ok(Some("Give the whole path, from /".into()));
    }
    let maps = state.store.path_maps().await?;
    let mut others: Vec<(String, PathBuf)> = Vec::new();
    for shoko in state.store.folders().await? {
        others.push((format!("Shoko's folder {}", shoko.name), crate::handoff::to_local(&maps, "shoko", None, &shoko.path)));
    }
    for (name, other) in [("the Duplicates Folder", &settings.duplicates_folder), ("the Wrong Audio Folder", &settings.wrong_audio_folder)]
    {
        others.extend(other.clone().map(|other| (name.to_string(), other)));
    }
    // A download client's folder is where its downloads were: the folder each download stands in.
    for grab in state.store.recent_grabs(1000).await? {
        let Some(output) = grab.output_path.as_deref() else { continue };
        let local = crate::handoff::to_local(&maps, "download_client", Some(grab.client_id), output);
        if let Some(parent) = local.parent().filter(|parent| parent.components().count() > 1)
            && !others.iter().any(|(_, other)| other == parent)
        {
            others.push(("a download folder".into(), parent.to_path_buf()));
        }
    }
    let folder = folder.to_path_buf();
    let found = tokio::task::spawn_blocking(move || {
        let own = resolve(&folder);
        others.into_iter().find(|(_, other)| overlap(&own, &resolve(other)))
    })
    .await
    .map_err(|error| ApiError::internal(error.to_string()))?;
    Ok(found.map(|(name, other)| {
        format!("It overlaps {name} ({}). The dump folder must stand apart, or its files could be imported or cleaned up", other.display())
    }))
}

/// The dump folder, when it is set, there, and apart from every other folder.
pub(crate) async fn ready(state: &AppState, settings: &Settings) -> Result<PathBuf, ApiError> {
    let folder =
        settings.dump_folder.clone().ok_or_else(|| ApiError::bad_request("Set the Dump Folder in Settings > Download Clients first"))?;
    if !folder.is_dir() {
        return Err(ApiError::bad_request(format!("The Dump Folder {} does not exist in Sonoko's container", folder.display())));
    }
    match problem(state, &folder, settings).await? {
        Some(problem) => Err(ApiError::bad_request(format!("The Dump Folder cannot be used. {problem}"))),
        None => Ok(folder),
    }
}

// ── The inventory ───────────────────────────────────────────────────────────

#[derive(Debug)]
pub(crate) struct Found {
    pub path: PathBuf,
    pub size: i64,
    modified_at: String,
    /// When it came to be where it is.
    changed_at: String,
}

pub(crate) fn time_of(seconds: i64, nanos: i64) -> String {
    jiff::Timestamp::new(seconds, i32::try_from(nanos).unwrap_or(0)).map(|at| at.to_string()).unwrap_or_default()
}

/// A file's size and modified time, as the inventory keeps them.
pub(crate) fn stamp(path: &Path) -> std::io::Result<(i64, String)> {
    use std::os::unix::fs::MetadataExt;
    let data = std::fs::symlink_metadata(path)?;
    if !data.is_file() {
        return Err(std::io::Error::other("not a file"));
    }
    Ok((i64::try_from(data.len()).unwrap_or(i64::MAX), time_of(data.mtime(), data.mtime_nsec())))
}

/// Whether a file changed so recently that it may still be being written.
pub(crate) fn settling(modified_at: &str) -> bool {
    modified_at.parse::<jiff::Timestamp>().is_ok_and(|at| (jiff::Timestamp::now().as_second() - at.as_second()).abs() < SETTLE_SECONDS)
}

/// Every video file under a folder, links not followed. A subfolder that cannot be read is passed over.
pub(crate) fn walk(root: &Path) -> Vec<Found> {
    use std::os::unix::fs::MetadataExt;
    let mut found = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(folder) = stack.pop() {
        let entries = match std::fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(error) => {
                tracing::warn!(%error, folder = %folder.display(), "could not read a folder");
                continue;
            }
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(data) = std::fs::symlink_metadata(&path) else { continue };
            if data.is_dir() {
                stack.push(path);
                continue;
            }
            let video = path.extension().is_some_and(|kind| VIDEO_EXTENSIONS.contains(&kind.to_string_lossy().to_lowercase().as_str()));
            if data.is_file() && video {
                found.push(Found {
                    path,
                    size: i64::try_from(data.len()).unwrap_or(i64::MAX),
                    modified_at: time_of(data.mtime(), data.mtime_nsec()),
                    changed_at: time_of(data.ctime(), data.ctime_nsec()),
                });
            }
        }
    }
    found
}

/// A dump_file row for a file, with what history knows of it.
async fn describe(state: &AppState, folder: &str, found: &Found) -> Result<DumpFile, ApiError> {
    let path = found.path.to_string_lossy().to_string();
    let mut row = DumpFile {
        folder: folder.into(),
        size: found.size,
        modified_at: found.modified_at.clone(),
        added_at: found.changed_at.clone(),
        ..DumpFile::default()
    };
    if let Some((franchise, data)) = state.store.moved_to(&path).await? {
        let data: Value = serde_json::from_str(&data).unwrap_or_default();
        row.franchise_id = franchise;
        row.grab_id = data["grabId"].as_i64();
        row.original_path = (folder == DUPLICATES).then(|| data["from"].as_str().map(str::to_string)).flatten();
        row.origin_eids = data["eids"].as_array().into_iter().flatten().filter_map(Value::as_i64).collect();
        if folder == DUMP && data["hold"] == true {
            row.hold_eids = row.origin_eids.clone();
        }
    }
    row.path = path;
    Ok(row)
}

/// Brings the rows in step with the folders. A folder that is set but not there keeps its rows: its drive may only be away.
pub(crate) async fn take_stock(state: &AppState, settings: &Settings) -> Result<(), ApiError> {
    let mut rows: HashMap<String, DumpFile> = state.store.dump_files().await?.into_iter().map(|row| (row.path.clone(), row)).collect();
    // A file on its way into the library keeps its row until it is there.
    let moving: HashSet<String> = state.store.open_link_changes().await?.into_iter().filter_map(|change| change.source_path).collect();
    for (kind, root) in [(DUMP, &settings.dump_folder), (DUPLICATES, &settings.duplicates_folder)] {
        let Some(root) = root.clone() else { continue };
        let there = {
            let root = root.clone();
            tokio::task::spawn_blocking(move || root.is_dir().then(|| walk(&root)))
                .await
                .map_err(|error| ApiError::internal(error.to_string()))?
        };
        let Some(found) = there else {
            rows.retain(|_, row| row.folder != kind || !Path::new(&row.path).starts_with(&root));
            continue;
        };
        for file in found {
            let known = rows.remove(file.path.to_string_lossy().as_ref());
            if known.is_some_and(|row| row.size == file.size && row.modified_at == file.modified_at && row.folder == kind) {
                continue;
            }
            state.store.save_dump_file(&describe(state, kind, &file).await?).await?;
        }
    }
    for (path, row) in rows {
        // In a folder no longer set, or gone. One that only could not be read stays.
        let root = if row.folder == DUMP { &settings.dump_folder } else { &settings.duplicates_folder };
        let outside = !root.as_ref().is_some_and(|root| Path::new(&path).starts_with(root));
        let gone = matches!(std::fs::symlink_metadata(&path), Err(error) if error.kind() == std::io::ErrorKind::NotFound);
        if (outside || gone) && !moving.contains(&path) {
            state.store.delete_dump_file(row.id).await?;
        }
    }
    Ok(())
}

// ── Identifying ─────────────────────────────────────────────────────────────

type Anime = Vec<(i64, Vec<LinkFile>, Vec<LinkEpisode>)>;

/// What a check reads once.
struct Reader<'a> {
    state: &'a AppState,
    roots: [Option<PathBuf>; 2],
    /// Folder name, lower case → franchise.
    folders: HashMap<String, i64>,
    anime: HashMap<i64, Arc<Anime>>,
    loaded: Option<sonoko_decision::map::Catalog>,
    marks: HashMap<(String, i64), i64>,
    /// Files linked to the wrong episode, by anime.
    wrong: HashMap<i64, HashSet<i64>>,
    /// Shoko did not answer, so the mirror's word is all there is.
    unasked: bool,
}

impl<'a> Reader<'a> {
    async fn new(state: &'a AppState, settings: &Settings) -> Result<Self, ApiError> {
        let mut folders = HashMap::new();
        for franchise in state.store.franchises().await? {
            for title in franchise.title_override.iter().chain([&franchise.title]) {
                folders.entry(crate::handoff::safe_name(title).to_lowercase()).or_insert(franchise.id);
            }
        }
        Ok(Self {
            state,
            roots: [settings.dump_folder.clone(), settings.duplicates_folder.clone()],
            folders,
            anime: HashMap::new(),
            loaded: None,
            marks: state.store.link_marks().await?,
            wrong: HashMap::new(),
            unasked: false,
        })
    }

    /// The franchise whose name is the folder the file stands in, under its inventory's.
    fn by_folder(&self, path: &str) -> Option<i64> {
        let path = Path::new(path);
        let under = self.roots.iter().flatten().find_map(|root| path.strip_prefix(root).ok())?;
        let mut parts = under.parent()?.components();
        parts.find_map(|part| self.folders.get(&part.as_os_str().to_string_lossy().to_lowercase()).copied())
    }

    async fn anime_of(&mut self, franchise: i64) -> Result<Arc<Anime>, ApiError> {
        if let Some(known) = self.anime.get(&franchise) {
            return Ok(Arc::clone(known));
        }
        let mut out = Vec::new();
        for entry in self.state.store.entries(franchise).await? {
            let files = self.state.store.linked_files(entry.aid).await?.iter().map(crate::links::link_file).collect();
            let episodes = self.state.store.episodes_of(entry.aid).await?.iter().map(crate::links::link_episode).collect();
            out.push((entry.aid, files, episodes));
        }
        let out = Arc::new(out);
        self.anime.insert(franchise, Arc::clone(&out));
        Ok(out)
    }

    /// Where the name alone would put the file, as a release's title is read: (franchise, anime, episodes).
    async fn by_title(&mut self, name: &str) -> Result<Vec<(i64, i64, Vec<i64>)>, ApiError> {
        let Some(parsed) = sonoko_parser::parse_release(name) else { return Ok(Vec::new()) };
        if self.loaded.is_none() {
            let catalog = crate::search::load(self.state, false).await?.context.catalog;
            // Without the files Shoko knows by checksum: this very file's wrong link may be among them.
            self.loaded = Some(catalog.without_files());
        }
        let Some(catalog) = &self.loaded else { return Ok(Vec::new()) };
        Ok(sonoko_decision::map::map_release(catalog, &parsed)
            .into_iter()
            .map(|mapping| (mapping.franchise_id, mapping.aid, mapping.eids))
            .collect())
    }

    /// Works out the file's franchise and episode, unless it is known and still holds.
    async fn identify(&mut self, row: &mut DumpFile) -> Result<(), ApiError> {
        let chosen = row.confidence.as_deref() == Some("user") && row.eid.is_some();
        if chosen || (row.identified_at.is_some() && row.confidence.as_deref() == Some("high")) {
            return Ok(());
        }
        let name = file_name(&row.path).to_string();
        row.franchise_id = row.franchise_id.or_else(|| self.by_folder(&row.path));
        let mut titled = None;
        if row.franchise_id.is_none() {
            let found = self.by_title(&name).await?;
            row.franchise_id = found.first().map(|(franchise, ..)| *franchise);
            titled = Some(found);
        }
        (row.aid, row.eid, row.confidence, row.evidence_json) = (None, None, None, None);
        let Some(franchise) = row.franchise_id else {
            row.reason = Some("No series in the library goes by its folder or its name".into());
            return Ok(self.state.store.set_dump_file_episode(row).await?);
        };
        let anime = self.anime_of(franchise).await?;
        let original = row.original_path.as_deref().map(|path| file_name(path).to_string()).filter(|original| *original != name);
        let placed = {
            let name = name.clone();
            tokio::task::spawn_blocking(move || sonoko_decision::links::place(&name, original.as_deref(), &anime))
                .await
                .map_err(|error| ApiError::internal(error.to_string()))?
        };
        if let Some(placed) = placed {
            row.aid = Some(placed.aid);
            row.eid = Some(placed.eid);
            row.confidence = Some(if placed.sure { "high" } else { "low" }.into());
            row.evidence_json = serde_json::to_string(&placed.evidence).ok();
            row.reason = Some(placed.reason);
        } else {
            let found = match titled {
                Some(found) => found,
                None => self.by_title(&name).await?,
            };
            match found.into_iter().find(|(id, ..)| *id == franchise) {
                Some((_, aid, eids)) if eids.len() == 1 => {
                    // Grabbed for that very episode, and its name says the same.
                    let grabbed_for = row.folder == DUMP && row.origin_eids == eids;
                    (row.aid, row.eid) = (Some(aid), Some(eids[0]));
                    row.confidence = Some(if grabbed_for { "high" } else { "low" }.into());
                    row.reason = Some(
                        if grabbed_for {
                            "It was downloaded for this episode, and its name agrees"
                        } else {
                            "Its name gives this episode number, and no files beside it confirm the numbering"
                        }
                        .into(),
                    );
                }
                Some((_, _, eids)) if eids.len() > 1 => {
                    row.reason = Some(format!("Its name gives {} episodes, and only files of one can come back", eids.len()));
                }
                _ => self.by_grab(row, &name).await?,
            }
        }
        Ok(self.state.store.set_dump_file_episode(row).await?)
    }

    /// A name that says nothing by itself, of a download for one episode: it is that one if the name has its number. Otherwise
    /// the user decides, as Shoko or the indexer may have been right to call it something else.
    async fn by_grab(&self, row: &mut DumpFile, name: &str) -> Result<(), ApiError> {
        row.reason = Some("Its name gives no episode of the series".into());
        let ([eid], DUMP, Some(grab)) = (row.origin_eids.as_slice(), row.folder.as_str(), row.grab_id) else { return Ok(()) };
        let alone = self.state.store.dump_files().await?.iter().filter(|other| other.grab_id == Some(grab)).count() < 2;
        let Some(episode) = self.state.store.episode(*eid).await?.filter(|_| alone) else { return Ok(()) };
        let numbers: Vec<i64> = sonoko_parser::parse_release(name)
            .map(|parsed| parsed.episodes.iter().map(|number| i64::from(*number)).collect())
            .unwrap_or_default();
        let agrees = !numbers.is_empty() && numbers.iter().all(|number| *number == episode.ep_number);
        (row.aid, row.eid) = (Some(episode.aid), Some(*eid));
        row.confidence = Some(if agrees { "high" } else { "low" }.into());
        row.reason = Some(
            if agrees {
                "It was downloaded for this episode, and its name has the same number"
            } else {
                "It was downloaded for this episode, and its name does not confirm it"
            }
            .into(),
        );
        Ok(())
    }

    // ── Against the library ──

    /// The episode's whole files: those that truly hold it, and how many are linked to it by mistake.
    async fn files(&mut self, eid: i64) -> Result<(Vec<i64>, usize), ApiError> {
        let whole = self.state.store.whole_files(eid).await?;
        let Some(aid) = self.state.store.aid_of_episode(eid).await?.filter(|_| !whole.is_empty()) else { return Ok((whole, 0)) };
        if !self.wrong.contains_key(&aid) {
            let wrong = crate::links::wrong_files(self.state, aid, &self.marks).await?;
            self.wrong.insert(aid, wrong);
        }
        let wrong = &self.wrong[&aid];
        let (linked_wrong, whole): (Vec<i64>, Vec<i64>) = whole.into_iter().partition(|file| wrong.contains(file));
        Ok((whole, linked_wrong.len()))
    }

    /// What the library says of the file's episode.
    async fn look_up(&mut self, row: &DumpFile) -> Result<&'static str, ApiError> {
        let Some(eid) = row.eid else { return Ok("unidentified") };
        let (whole, wrong) = self.files(eid).await?;
        if !whole.is_empty() {
            return Ok("inLibrary");
        }
        if row.confidence.as_deref() == Some("low") {
            return Ok("needsReview");
        }
        if wrong > 0 {
            return Ok("afterLinkFix");
        }
        Ok(match self.state.store.episode_wanted(eid).await? {
            Some((_, _, status)) if status == "grabbed" || status == "downloading" => "downloading",
            Some((_, true, _)) => "wanted",
            _ => "missing",
        })
    }

    /// The file's result now. An episode that seems to be missing is asked of Shoko too: the mirror may be behind.
    async fn result(&mut self, row: &DumpFile) -> Result<&'static str, ApiError> {
        let result = self.look_up(row).await?;
        let (Some(eid), Some(shoko), true) =
            (row.eid, self.state.shoko.client(), matches!(result, "wanted" | "missing" | "downloading" | "needsReview"))
        else {
            self.unasked |= self.state.shoko.client().is_none();
            return Ok(result);
        };
        if self.unasked {
            return Ok(result);
        }
        let files = match shoko.episode_files(eid).await {
            Ok(files) => files,
            Err(error) => {
                tracing::warn!(%error, eid, "Shoko did not say whether an episode has a file");
                self.unasked = true;
                return Ok(result);
            }
        };
        let mut learned = false;
        for file in files {
            if let Ok(Some(file)) = shoko.file(file).await
                && crate::links::links_of(&file).contains(&(eid, 100))
            {
                crate::links::mirror_file(self.state, &file).await?;
                learned = true;
            }
        }
        if !learned {
            return Ok(result);
        }
        self.wrong.clear();
        self.look_up(row).await
    }
}

/// Which files a check is for. Nothing given means both folders.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Scope {
    /// dump | duplicates
    folder: Option<String>,
    ids: Option<Vec<i64>>,
    /// Files that could fill this franchise's missing episodes.
    series_id: Option<i64>,
    episode_id: Option<i64>,
}

/// Checks the files of a scope against the library, and answers how many of each result.
async fn check(state: &AppState, scope: &Scope, progress: bool) -> Result<(HashMap<&'static str, usize>, bool), ApiError> {
    let settings = crate::cleanup::settings(state).await;
    take_stock(state, &settings).await?;
    let mut reader = Reader::new(state, &settings).await?;
    let series = match (scope.series_id, scope.episode_id) {
        (None, Some(eid)) => Some(state.store.franchise_of_episode(eid).await?.ok_or_else(ApiError::not_found)?),
        (series, _) => series,
    };
    let rows: Vec<DumpFile> = state
        .store
        .dump_files()
        .await?
        .into_iter()
        .filter(|row| scope.folder.as_ref().is_none_or(|folder| row.folder == *folder))
        .filter(|row| scope.ids.as_ref().is_none_or(|ids| ids.contains(&row.id)))
        .filter(|row| !row.ignored || scope.ids.is_some())
        .filter(|row| {
            series.is_none_or(|series| match row.franchise_id.or_else(|| reader.by_folder(&row.path)) {
                Some(id) => id == series,
                // Not tried again each time someone searches for an episode.
                None => scope.episode_id.is_none() || row.identified_at.is_none(),
            })
        })
        .collect();
    let total = rows.len();
    let mut counts = HashMap::new();
    for (done, mut row) in rows.into_iter().enumerate() {
        if progress {
            if state.dump.cancel.load(Ordering::SeqCst) {
                break;
            }
            let file = file_name(&row.path).to_string();
            *state.dump.progress.lock().expect("dump lock") = Some(Progress { done, total, file });
            if done % 25 == 0 {
                state.hub.send("dumpfolder", "updated", json!({}));
            }
        }
        if settling(&row.modified_at) {
            *counts.entry("beingWritten").or_default() += 1;
            continue;
        }
        reader.identify(&mut row).await?;
        // Only the rows asked about: a file whose series was not known until now may be another's.
        if series.is_some_and(|series| row.franchise_id != Some(series)) || scope.episode_id.is_some_and(|eid| row.eid != Some(eid)) {
            continue;
        }
        let result = reader.result(&row).await?;
        state.store.set_dump_file_result(row.id, result).await?;
        *counts.entry(result).or_default() += 1;
    }
    Ok((counts, reader.unasked))
}

/// One file's result now, as a restore checks it before it moves anything.
pub(crate) async fn result_now(state: &AppState, row: &DumpFile) -> Result<&'static str, ApiError> {
    let settings = crate::cleanup::settings(state).await;
    let result = Reader::new(state, &settings).await?.result(row).await?;
    state.store.set_dump_file_result(row.id, result).await?;
    Ok(result)
}

/// Checks these files now.
pub(crate) async fn check_files(state: &AppState, ids: &[i64]) -> Result<(), ApiError> {
    check(state, &Scope { ids: Some(ids.to_vec()), ..Scope::default() }, false).await.map(|_| ())
}

/// Checks an anime's files again after a link or a file changed: what was wanted may be in the library now, and the other way
/// around.
pub(crate) async fn recheck_anime(state: &AppState, aid: i64) {
    let Ok(rows) = state.store.dump_files().await else { return };
    let ids: Vec<i64> = rows.iter().filter(|row| row.aid == Some(aid) && row.result.is_some()).map(|row| row.id).collect();
    if !ids.is_empty()
        && let Err(error) = check_files(state, &ids).await
    {
        tracing::warn!(error = error.message(), aid, "could not check the files outside the library again");
    }
}

async fn run_check(state: &AppState, context: &JobContext) -> JobResult {
    let scope: Scope = serde_json::from_value(context.payload.clone()).unwrap_or_default();
    state.dump.cancel.store(false, Ordering::SeqCst);
    let outcome = check(state, &scope, true).await;
    *state.dump.progress.lock().expect("dump lock") = None;
    let stopped = state.dump.cancel.swap(false, Ordering::SeqCst);
    state.hub.send("dumpfolder", "updated", json!({}));
    let (counts, unasked) = outcome.map_err(|error| JobError::Fail(error.message()))?;
    let checked: usize = counts.values().sum();
    let wanted = ["wanted", "missing", "downloading"].iter().filter_map(|result| counts.get(result)).sum::<usize>();
    let mut text = format!("Checked {checked} file(s): {wanted} could fill a missing episode");
    for (result, what) in
        [("needsReview", "need a look"), ("unidentified", "could not be identified"), ("beingWritten", "are still being written")]
    {
        if let Some(count) = counts.get(result) {
            text.push_str(&format!(", {count} {what}"));
        }
    }
    if unasked {
        text.push_str(". Shoko did not answer, so this goes by Sonoko's own copy of its library");
    }
    if stopped {
        text.push_str(". Stopped before the end");
    }
    Ok(text)
}

pub fn register(state: &AppState) {
    let job_state = state.clone();
    state.jobs.register(CHECK, Lane::Housekeeping, move |context: JobContext| {
        let state = job_state.clone();
        async move { run_check(&state, &context).await }
    });
}

// ── The page ────────────────────────────────────────────────────────────────

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ListQuery {
    /// Checks the series' files, and lists those that hold this episode.
    episode_id: Option<i64>,
    series_id: Option<i64>,
}

/// Whether a file breaks its franchise's audio rule, as far as its grab or its name tells.
fn audio_warning(rule: AudioRule, terms: &[String], groups: &[String], name: &str, tracks: &[String]) -> Option<String> {
    use sonoko_decision::language::{dual_audio, english_evidence, tracks_verdict};
    if rule == AudioRule::Any {
        return None;
    }
    let wanted = if rule == AudioRule::English { "English" } else { "Japanese" };
    match tracks_verdict(rule, tracks) {
        Some(true) => return None,
        Some(false) => return Some(format!("Its audio is {}, and the series wants {wanted}", tracks.join(", "))),
        None => {}
    }
    let parsed = sonoko_parser::parse_release(name)?;
    let english = english_evidence(terms, groups, &parsed, name);
    match rule {
        AudioRule::English if english.is_none() => Some("Its name has no sign of English audio, which the series wants".into()),
        AudioRule::Japanese if english.is_some() && !dual_audio(&parsed, name) => {
            Some("Its name says English only, and the series wants Japanese".into())
        }
        _ => None,
    }
}

/// Whether a result's file may come back into the library.
pub(crate) fn restorable(result: &str) -> bool {
    matches!(result, "wanted" | "missing" | "downloading")
}

/// `GET /dumpfolder`: both inventories, each file with its last result, and each folder's state, count and space used.
/// Several files for one episode share a `group`, whose best is marked. With `episodeId`, the files that hold that episode,
/// checked now.
pub async fn list(State(state): State<AppState>, Query(query): Query<ListQuery>) -> Result<Json<Value>, ApiError> {
    let settings = crate::cleanup::settings(&state).await;
    if let Some(eid) = query.episode_id {
        check(&state, &Scope { episode_id: Some(eid), ..Scope::default() }, false).await?;
    } else {
        take_stock(&state, &settings).await?;
    }
    let all = state.store.dump_files().await?;
    let indexer = crate::app::read_section(&state, "indexer").await?;
    let (terms, groups) = crate::search::dub_signs(&indexer);
    let changes = state.store.open_link_changes().await?;
    let mut titles: HashMap<i64, (String, AudioRule)> = HashMap::new();
    let mut records: Vec<Value> = Vec::new();
    for row in &all {
        if query.episode_id.is_some_and(|eid| row.eid != Some(eid))
            || query.series_id.is_some_and(|series| row.franchise_id != Some(series))
        {
            continue;
        }
        if let Some(id) = row.franchise_id
            && let std::collections::hash_map::Entry::Vacant(entry) = titles.entry(id)
        {
            let rule = crate::search::audio_rule(&state, id).await.unwrap_or(AudioRule::Any);
            entry.insert((crate::cleanup::franchise_title(&state, id).await, rule));
        }
        let name = file_name(&row.path);
        let parsed = sonoko_parser::parse_release(name);
        let quality = parsed.as_ref().map_or_else(|| sonoko_parser::parse_quality(name), |parsed| parsed.quality);
        let tracks = match row.grab_id {
            Some(id) => state.store.grab(id).await?.map(|grab| grab.audio_tracks).unwrap_or_default(),
            None => Vec::new(),
        };
        let about = row.franchise_id.and_then(|id| titles.get(&id));
        let episode = match row.eid {
            Some(eid) => state.store.episode(eid).await?,
            None => None,
        };
        let change = changes.iter().find(|change| change.source_path.as_deref() == Some(row.path.as_str()));
        records.push(json!({
            "id": row.id,
            "folder": row.folder,
            "path": row.path,
            "name": name,
            "size": row.size,
            "modified": row.modified_at,
            "added": row.added_at,
            "seriesId": row.franchise_id,
            "seriesTitle": about.map(|(title, _)| title),
            "quality": quality.quality.name(),
            "qualityWeight": sonoko_decision::quality::ladder_step(quality.quality.id().into()).map_or(0, |step| step.weight),
            "version": sonoko_decision::links::name_version(name).max(quality.revision.version.into()),
            "originalPath": row.original_path,
            "episode": episode_json(episode.as_ref()),
            "confidence": row.confidence,
            "reason": row.reason,
            "evidence": row.evidence_json.as_deref().and_then(|text| serde_json::from_str::<Value>(text).ok()),
            "result": row.result.as_deref().filter(|_| row.identified_at.is_some()),
            "checkedAt": row.checked_at,
            "ignored": row.ignored,
            "searchHeld": !row.hold_eids.is_empty(),
            "beingWritten": settling(&row.modified_at),
            "audioWarning": about.and_then(|(_, rule)| audio_warning(*rule, &terms, &groups, name, &tracks)),
            "best": false,
            // On its way into the library.
            "change": change.map(|change| json!({ "id": change.id, "state": change.state, "error": change.error })),
        }));
    }
    mark_best(&mut records);
    let section = |kind: &str, root: &Option<PathBuf>| {
        let mine: Vec<&DumpFile> = all.iter().filter(|row| row.folder == kind).collect();
        json!({
            "path": root.as_ref().map(|root| root.display().to_string()),
            "state": match root { None => "unset", Some(root) if !root.is_dir() => "missing", Some(_) => "ok" },
            "count": mine.len(),
            "size": mine.iter().map(|row| row.size).sum::<i64>(),
        })
    };
    Ok(Json(json!({
        "records": records,
        "folders": { "dump": section(DUMP, &settings.dump_folder), "duplicates": section(DUPLICATES, &settings.duplicates_folder) },
        "check": state.dump.progress.lock().expect("dump lock").clone(),
    })))
}

/// Groups the files that could come back for one episode, across both folders, and marks the one to bring back: the best
/// quality, then version, then size. A file that breaks the audio rule is never the one.
fn mark_best(records: &mut [Value]) {
    let mut groups: HashMap<i64, Vec<usize>> = HashMap::new();
    for (at, row) in records.iter().enumerate() {
        if let Some(eid) = row["episode"]["eid"].as_i64().filter(|_| row["ignored"] == false) {
            groups.entry(eid).or_default().push(at);
        }
    }
    for (eid, rows) in groups {
        if rows.len() > 1 {
            for at in &rows {
                records[*at]["group"] = json!(eid);
            }
        }
        let best = rows
            .into_iter()
            .filter(|at| records[*at]["result"].as_str().is_some_and(restorable) && records[*at]["audioWarning"].is_null())
            .max_by_key(|at| {
                let number = |key: &str| records[*at][key].as_i64().unwrap_or(0);
                (number("qualityWeight"), number("version"), number("size"), std::cmp::Reverse(number("id")))
            });
        if let Some(best) = best {
            records[best]["best"] = json!(true);
        }
    }
}

/// `POST /dumpfolder/check`: queues a check of a folder, some files, a series or an episode.
pub async fn start_check(State(state): State<AppState>, Json(scope): Json<Scope>) -> Result<Json<Value>, ApiError> {
    if scope.folder.as_deref().is_some_and(|folder| folder != DUMP && folder != DUPLICATES) {
        return Err(ApiError::bad_request("The folder is dump or duplicates"));
    }
    let payload = json!(scope);
    let job = NewJob::new(CHECK).dedupe(format!("{CHECK}:{payload}")).payload(payload);
    let (job, _) = state.jobs.enqueue(job).await.map_err(|error| ApiError::internal(error.to_string()))?;
    Ok(Json(json!({ "id": job.id })))
}

/// `DELETE /dumpfolder/check`: stops the running check after the file it is at. What it found stays.
pub async fn stop_check(State(state): State<AppState>) -> Json<Value> {
    if state.dump.progress.lock().expect("dump lock").is_some() {
        state.dump.cancel.store(true, Ordering::SeqCst);
    }
    Json(json!({}))
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EditBody {
    /// The episode the file holds.
    eid: Option<i64>,
    ignored: Option<bool>,
    /// False: automatic search may look for its episodes again.
    search_held: Option<bool>,
}

/// `PUT /dumpfolder/{id}`: sets the file's episode by hand, ignores it, or lets its episodes be searched for again.
pub async fn edit(State(state): State<AppState>, UrlPath(id): UrlPath<i64>, Json(body): Json<EditBody>) -> Result<Json<Value>, ApiError> {
    let mut row = state.store.dump_file(id).await?.ok_or_else(ApiError::not_found)?;
    if let Some(ignored) = body.ignored {
        state.store.set_dump_file_ignored(id, ignored).await?;
    }
    if let Some(held) = body.search_held {
        if held && row.folder != DUMP {
            return Err(ApiError::bad_request("Only a file in the dump folder holds back a search"));
        }
        let eids = if row.origin_eids.is_empty() { row.eid.into_iter().collect() } else { row.origin_eids.clone() };
        state.store.set_dump_file_hold(id, if held { &eids } else { &[] }).await?;
    }
    if let Some(eid) = body.eid {
        let episode = state.store.episode(eid).await?.ok_or_else(|| ApiError::bad_request("Sonoko does not know that episode"))?;
        row.franchise_id = state.store.franchise_of_episode(eid).await?.or(row.franchise_id);
        (row.aid, row.eid) = (Some(episode.aid), Some(eid));
        (row.confidence, row.reason, row.evidence_json) = (Some("user".into()), Some("Chosen by hand".into()), None);
        state.store.set_dump_file_episode(&row).await?;
        result_now(&state, &row).await?;
    }
    state.hub.send("dumpfolder", "updated", json!({}));
    Ok(Json(json!({ "id": id })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_overlap_through_links_and_dots() {
        let base = std::env::temp_dir().join(format!("sonoko-overlap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("anime/shows")).unwrap();
        std::fs::create_dir_all(base.join("check")).unwrap();
        std::os::unix::fs::symlink(base.join("anime"), base.join("link")).unwrap();
        let anime = resolve(&base.join("anime"));
        for inside in ["anime", "anime/shows", "link/dump", "check/../anime/new/dump", "link/shows/./x"] {
            assert!(overlap(&resolve(&base.join(inside)), &anime), "{inside}");
        }
        assert!(overlap(&resolve(&base), &anime), "a folder that holds it");
        for apart in ["check/dump", "anime2", "check/new/dump"] {
            assert!(!overlap(&resolve(&base.join(apart)), &anime), "{apart}");
        }
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn the_best_file_of_an_episode_is_marked_across_both_folders() {
        let row = |id: i64, folder: &str, weight: i64, version: i64, warning: Option<&str>, result: &str| {
            json!({ "id": id, "folder": folder, "episode": { "eid": 7 }, "ignored": false, "result": result, "audioWarning": warning,
                "qualityWeight": weight, "version": version, "size": 100, "best": false })
        };
        let mut rows = vec![
            row(1, "dump", 9, 1, Some("English only"), "wanted"),
            row(2, "dump", 8, 1, None, "wanted"),
            row(3, "duplicates", 8, 2, None, "wanted"),
        ];
        mark_best(&mut rows);
        assert!(rows.iter().all(|row| row["group"] == 7));
        let best: Vec<_> = rows.iter().filter(|row| row["best"] == true).map(|row| row["id"].clone()).collect();
        assert_eq!(best, [3]);
        let mut rows = vec![row(1, "dump", 9, 1, None, "inLibrary")];
        mark_best(&mut rows);
        assert_eq!((rows[0]["best"].as_bool(), rows[0].get("group")), (Some(false), None));
    }
}
