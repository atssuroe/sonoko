//! Library clean-up: Activity > Wrong Audio, and moving files out of the library into a folder for the user to check.
//!
//! - **Wrong audio.** Shoko's media info lists each file's audio tracks. The Check Library Files task reads them for
//!   every file in a franchise with an audio rule (and the hand-off check records them for Sonoko's downloads); a file
//!   whose tracks are all known and lack the wanted language is listed, until it is kept, moved or deleted.
//! - **Moving.** Settings > Download Clients names a wrong-audio folder and a duplicates folder, as Sonoko's container
//!   sees them. Moving puts the file under `<folder>/<franchise>/`, then has Shoko forget the location without touching
//!   the file, so the user can check Shoko and their library before deciding what becomes of it. Sonoko does nothing
//!   more with a moved file.
//! - **Hardlinks.** A file hardlinked into the library from a torrent still in its client (the hand-off's hardlink
//!   mode) is not moved: Shoko removes the library link, and the download client keeps the only copy. When none of
//!   the torrent's files is left in Shoko, its download shows in Activity as orphaned (wrong language, or duplicate)
//!   until it leaves the client.
//! - **Automatic.** With "move automatically" on, the task (and the hand-off check, for wrong audio) moves the files
//!   it finds. Duplicates move only when every episode of the file keeps a better file, so no episode is left without
//!   one.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use axum::Json;
use axum::extract::{Path as UrlPath, State};
use serde::Deserialize;
use serde_json::{Value, json};
use sonoko_decision::language::{AudioRule, tracks_verdict};
use sonoko_jobs::{JobError, Lane, TaskDef};

use crate::grab::history;
use crate::{ApiError, AppState};

pub const TASK: &str = "CheckLibraryFiles";
/// How many files one run of the task reads the audio of.
const READS_PER_RUN: usize = 2000;
const READ_PAUSE: Duration = Duration::from_millis(10);

/// Why a file is moved, which picks the folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    WrongAudio,
    Duplicate,
}

impl Reason {
    fn key(self) -> &'static str {
        match self {
            Reason::WrongAudio => "wrongAudio",
            Reason::Duplicate => "duplicate",
        }
    }

    fn folder_name(self) -> &'static str {
        match self {
            Reason::WrongAudio => "Wrong Audio Folder",
            Reason::Duplicate => "Duplicates Folder",
        }
    }
}

/// The clean-up settings, in the hand-off section.
#[derive(Debug, Clone, Default)]
pub struct Settings {
    pub wrong_audio_folder: Option<PathBuf>,
    pub duplicates_folder: Option<PathBuf>,
    /// Where downloads the user sets aside go (`dumpfolder`).
    pub dump_folder: Option<PathBuf>,
    pub move_wrong_audio: bool,
    pub move_duplicates: bool,
}

impl Settings {
    fn folder(&self, reason: Reason) -> Option<&PathBuf> {
        match reason {
            Reason::WrongAudio => self.wrong_audio_folder.as_ref(),
            Reason::Duplicate => self.duplicates_folder.as_ref(),
        }
    }
}

pub async fn settings(state: &AppState) -> Settings {
    let Ok(section) = crate::app::read_section(state, "handoff").await else { return Settings::default() };
    let folder = |key: &str| section[key].as_str().map(str::trim).filter(|path| !path.is_empty()).map(PathBuf::from);
    Settings {
        wrong_audio_folder: folder("wrongAudioFolder"),
        duplicates_folder: folder("duplicatesFolder"),
        dump_folder: folder("dumpFolder"),
        move_wrong_audio: section["moveWrongAudio"].as_bool().unwrap_or(false),
        move_duplicates: section["moveDuplicates"].as_bool().unwrap_or(false),
    }
}

// ── Wrong audio ─────────────────────────────────────────────────────────────

/// Which files the audio checks judge (`audioCheckScope` in the indexer settings). Openings, endings and other extras
/// often exist only in Japanese, so by default they are never listed or moved for their audio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioScope {
    /// Every file.
    All,
    /// Not files that hold only credits (openings and endings), trailers, parodies or other extras.
    SkipExtras,
    /// Not those, nor files that hold only specials.
    SkipExtrasAndSpecials,
}

impl AudioScope {
    pub fn parse(text: &str) -> Self {
        match text {
            "all" => Self::All,
            "skipExtrasAndSpecials" => Self::SkipExtrasAndSpecials,
            _ => Self::SkipExtras,
        }
    }

    /// Whether a file holding episodes of these AniDB types is left out of the audio checks: every one of them must
    /// be an exempt type.
    pub fn exempt(self, types: &[i64]) -> bool {
        let exempt_type = |kind: i64| match self {
            Self::All => false,
            Self::SkipExtras => (3..=6).contains(&kind),
            Self::SkipExtrasAndSpecials => (2..=6).contains(&kind),
        };
        !types.is_empty() && types.iter().all(|kind| exempt_type(*kind))
    }
}

pub async fn audio_scope(state: &AppState) -> AudioScope {
    match crate::app::read_section(state, "indexer").await {
        Ok(section) => AudioScope::parse(section["audioCheckScope"].as_str().unwrap_or("skipExtras")),
        Err(_) => AudioScope::SkipExtras,
    }
}

/// The library files the audio checks leave out under the current setting.
pub async fn exempt_files(state: &AppState) -> HashSet<i64> {
    let scope = audio_scope(state).await;
    if scope == AudioScope::All {
        return HashSet::new();
    }
    let types = state.store.file_episode_types().await.unwrap_or_default();
    types.into_iter().filter(|(_, kinds)| scope.exempt(kinds)).map(|(file, _)| file).collect()
}

/// A library file without the audio its franchise wants.
#[derive(Debug, Clone)]
pub struct WrongFile {
    pub shoko_file_id: i64,
    pub franchise_id: i64,
    pub tracks: Vec<String>,
    pub wanted: AudioRule,
}

/// The audio rules of franchises, looked up once each.
#[derive(Default)]
struct Rules(HashMap<i64, AudioRule>);

impl Rules {
    async fn of(&mut self, state: &AppState, franchise_id: i64) -> AudioRule {
        if let Some(rule) = self.0.get(&franchise_id) {
            return *rule;
        }
        let rule = crate::search::audio_rule(state, franchise_id).await.unwrap_or(AudioRule::Any);
        self.0.insert(franchise_id, rule);
        rule
    }
}

/// The files whose known audio breaks their franchise's rule, and that the user has not kept.
pub async fn wrong_files(state: &AppState) -> Result<Vec<WrongFile>, ApiError> {
    let audio = state.store.file_audio().await?;
    let franchises = state.store.file_franchises().await?;
    let exempt = exempt_files(state).await;
    let mut rules = Rules::default();
    let mut out = Vec::new();
    for file in audio.into_iter().filter(|file| !file.kept && !exempt.contains(&file.shoko_file_id)) {
        for franchise_id in franchises.get(&file.shoko_file_id).into_iter().flatten() {
            let rule = rules.of(state, *franchise_id).await;
            if tracks_verdict(rule, &file.tracks) == Some(false) {
                out.push(WrongFile {
                    shoko_file_id: file.shoko_file_id,
                    franchise_id: *franchise_id,
                    tracks: file.tracks.clone(),
                    wanted: rule,
                });
                break;
            }
        }
    }
    Ok(out)
}

/// `GET /wrongaudio`: one row per location of each file without the wanted audio.
pub async fn list(State(state): State<AppState>) -> Result<Json<Vec<Value>>, ApiError> {
    let wrong = wrong_files(&state).await?;
    let mut titles: HashMap<i64, String> = HashMap::new();
    let mut out = Vec::new();
    for file in wrong {
        if let std::collections::hash_map::Entry::Vacant(entry) = titles.entry(file.franchise_id) {
            entry.insert(franchise_title(&state, file.franchise_id).await);
        }
        let episodes: Vec<i64> = state.store.file_episodes(file.shoko_file_id).await?.into_iter().map(|(eid, _)| eid).collect();
        for location in state.store.file_locations(file.shoko_file_id).await? {
            let name = location.path.rsplit(['/', '\\']).next().unwrap_or(&location.path).to_string();
            let parsed = sonoko_parser::parse_release(&name);
            let quality = parsed.as_ref().map_or_else(|| sonoko_parser::parse_quality(&name), |parsed| parsed.quality);
            out.push(json!({
                "shokoFileId": file.shoko_file_id,
                "locationId": location.location_id,
                "path": location.path,
                "size": location.size,
                "seriesId": file.franchise_id,
                "seriesTitle": titles[&file.franchise_id],
                "eids": episodes,
                "releaseGroup": parsed.as_ref().and_then(|parsed| parsed.group.clone()),
                "quality": quality.quality.name(),
                "audioTracks": file.tracks,
                "wanted": file.wanted,
            }));
        }
    }
    Ok(Json(out))
}

#[derive(Debug, Deserialize)]
pub struct KeepBody {
    kept: bool,
}

/// `PUT /wrongaudio/{fileId}` with `{kept}`: keeps a file despite its audio (it leaves the list), or flags it again.
pub async fn keep(State(state): State<AppState>, UrlPath(file): UrlPath<i64>, Json(body): Json<KeepBody>) -> Result<Json<Value>, ApiError> {
    if !state.store.keep_file_audio(file, body.kept).await? {
        return Err(ApiError::not_found());
    }
    refresh_health(&state).await;
    Ok(Json(json!({ "shokoFileId": file, "kept": body.kept })))
}

/// `DELETE /wrongaudio/location/{id}`: deletes the file through Shoko.
pub async fn delete(State(state): State<AppState>, UrlPath(id): UrlPath<i64>) -> Result<Json<Value>, ApiError> {
    let shoko = state.shoko.client().ok_or_else(|| ApiError::bad_request("Shoko is not connected"))?;
    let location = state.store.library_location(id).await?.ok_or_else(ApiError::not_found)?;
    crate::handoff::stop_seeding(&state, location.shoko_file_id).await;
    shoko.delete_file_location(id).await.map_err(|error| ApiError::bad_request(format!("Shoko did not delete it: {error}")))?;
    state.store.forget_location(location.shoko_file_id, id).await?;
    let franchise =
        state.store.file_franchises().await.ok().and_then(|map| map.get(&location.shoko_file_id).and_then(|ids| ids.first().copied()));
    history(&state, "wrongAudioRemoved", franchise, &[], json!({ "locationId": id, "path": location.path })).await;
    refresh_health(&state).await;
    Ok(Json(json!({})))
}

/// `POST /wrongaudio/location/{id}/move`
pub async fn move_wrong_audio(State(state): State<AppState>, UrlPath(id): UrlPath<i64>) -> Result<Json<Value>, ApiError> {
    let outcome = move_location(&state, id, Reason::WrongAudio).await.map_err(ApiError::bad_request)?;
    refresh_health(&state).await;
    Ok(Json(outcome.json()))
}

/// `POST /duplicates/location/{id}/move`
pub async fn move_duplicate(State(state): State<AppState>, UrlPath(id): UrlPath<i64>) -> Result<Json<Value>, ApiError> {
    if let Some(location) = state.store.library_location(id).await? {
        crate::links::guard(&state, location.shoko_file_id).await?;
    }
    let outcome = move_location(&state, id, Reason::Duplicate).await.map_err(ApiError::bad_request)?;
    Ok(Json(outcome.json()))
}

pub(crate) async fn franchise_title(state: &AppState, franchise_id: i64) -> String {
    match state.store.franchise(franchise_id).await {
        Ok(Some(franchise)) => franchise.title_override.unwrap_or(franchise.title),
        _ => format!("Franchise {franchise_id}"),
    }
}

// ── Moving ──────────────────────────────────────────────────────────────────

/// What became of a file location the clean-up took out of the library.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// Moved into the folder, to this path.
    Moved(PathBuf),
    /// A hardlink of a torrent still in its client: the library link was removed. `orphaned` when none of the
    /// torrent's files is left in Shoko.
    Unlinked { orphaned: bool },
}

impl Outcome {
    fn json(&self) -> Value {
        match self {
            Outcome::Moved(path) => json!({ "moved": true, "path": path.display().to_string() }),
            Outcome::Unlinked { orphaned } => json!({ "moved": false, "unlinked": true, "orphaned": orphaned }),
        }
    }
}

/// Moves one file location out of the library into the folder for `reason`, under the franchise's name, and has
/// Shoko forget it; or, for a hardlink of a torrent still seeding, removes the library link. Returns what happened,
/// or why nothing did (nothing changed then, unless the answer says the file moved).
pub async fn move_location(state: &AppState, location_id: i64, reason: Reason) -> Result<Outcome, String> {
    let shoko = state.shoko.client().ok_or("Shoko is not connected")?;
    let location =
        state.store.library_location(location_id).await.map_err(|error| error.to_string())?.ok_or("Shoko no longer lists that file")?;
    let maps = state.store.path_maps().await.map_err(|error| error.to_string())?;
    let source = crate::handoff::to_local(&maps, "shoko", None, &location.path);
    if !source.is_file() {
        return Err(format!("Sonoko cannot see {} (Shoko's path {}): check the Shoko path map", source.display(), location.path));
    }
    let franchise =
        state.store.file_franchises().await.ok().and_then(|map| map.get(&location.shoko_file_id).and_then(|ids| ids.first().copied()));
    if let Some(grab) = hardlinked_grab(state, &source, location.shoko_file_id).await {
        return unlink(state, &shoko, &location, &grab, reason, franchise).await;
    }
    let settings = settings(state).await;
    let folder =
        settings.folder(reason).ok_or_else(|| format!("Set the {} in Settings > Download Clients first", reason.folder_name()))?.clone();
    if !folder.is_dir() {
        return Err(format!("The {} {} does not exist in Sonoko's container", reason.folder_name(), folder.display()));
    }
    let title = match franchise {
        Some(id) => franchise_title(state, id).await,
        None => "Unknown".into(),
    };
    let name = source.file_name().map(|name| name.to_os_string()).ok_or("the file has no name")?;
    let directory = folder.join(crate::handoff::safe_name(&title));
    crate::handoff::stop_seeding(state, location.shoko_file_id).await;
    let target = tokio::task::spawn_blocking(move || move_file(&source, &directory, &name)).await.map_err(|error| error.to_string())??;
    if let Err(error) = shoko.forget_file_location(location_id).await {
        return Err(format!("Moved it to {}, but Shoko did not forget the location: {error}", target.display()));
    }
    let _ = state.store.forget_location(location.shoko_file_id, location_id).await;
    let eids: Vec<i64> =
        state.store.file_episodes(location.shoko_file_id).await.unwrap_or_default().into_iter().map(|(eid, _)| eid).collect();
    history(
        state,
        "fileMoved",
        franchise,
        &eids,
        json!({ "reason": reason.key(), "from": location.path, "to": target.display().to_string(), "shokoFileId": location.shoko_file_id, "eids": eids }),
    )
    .await;
    tracing::info!(from = %location.path, to = %target.display(), reason = reason.key(), "moved a file out of the library");
    Ok(Outcome::Moved(target))
}

/// The torrent grab whose download holds the other link of this library file: the file has more than one link, and a
/// torrent Sonoko grabbed, still in its client, brought it in.
async fn hardlinked_grab(state: &AppState, local: &Path, shoko_file_id: i64) -> Option<sonoko_store::GrabRow> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if std::fs::metadata(local).ok()?.nlink() < 2 {
            return None;
        }
    }
    state.store.seeding_grab_of_file(shoko_file_id).await.ok().flatten()
}

/// Removes a hardlink from the library through Shoko (the download client's copy stays), and marks the torrent
/// orphaned when Shoko holds none of its files any more.
async fn unlink(
    state: &AppState,
    shoko: &sonoko_shoko::ShokoClient,
    location: &sonoko_store::LibraryLocation,
    grab: &sonoko_store::GrabRow,
    reason: Reason,
    franchise: Option<i64>,
) -> Result<Outcome, String> {
    shoko.delete_file_location(location.location_id).await.map_err(|error| format!("Shoko did not remove the library link: {error}"))?;
    let _ = state.store.forget_location(location.shoko_file_id, location.location_id).await;
    let mut left = false;
    for file in &grab.shoko_file_ids {
        if !state.store.file_locations(*file).await.unwrap_or_default().is_empty() {
            left = true;
            break;
        }
    }
    let orphaned = !left;
    if orphaned {
        let orphan_state = match reason {
            Reason::WrongAudio => "orphaned_language",
            Reason::Duplicate => "orphaned_duplicate",
        };
        let _ = state.store.set_grab_state(grab.id, orphan_state, None).await;
    }
    let eids: Vec<i64> =
        state.store.file_episodes(location.shoko_file_id).await.unwrap_or_default().into_iter().map(|(eid, _)| eid).collect();
    history(
        state,
        "hardlinkRemoved",
        franchise.or(grab.franchise_id),
        &eids,
        json!({ "reason": reason.key(), "path": location.path, "grabId": grab.id, "releaseTitle": grab.release_title, "orphaned": orphaned }),
    )
    .await;
    tracing::info!(path = %location.path, grab = grab.id, orphaned, reason = reason.key(), "removed a hardlink from the library; the download client keeps its copy");
    Ok(Outcome::Unlinked { orphaned })
}

/// Moves `source` into `directory` (made if needed) as `name`, or `name (2)`, … when taken.
pub(crate) fn move_file(source: &Path, directory: &Path, name: &std::ffi::OsStr) -> Result<PathBuf, String> {
    std::fs::create_dir_all(directory).map_err(|error| format!("cannot make {}: {error}", directory.display()))?;
    let target = free_name(directory, name);
    move_to(source, &target)?;
    Ok(target)
}

/// Moves `source` to `target`, whose folder exists, and never over another file. A rename when both are on one file system,
/// else a copy, checked, and then the original removed.
pub(crate) fn move_to(source: &Path, target: &Path) -> Result<(), String> {
    if let Some(error) = move_or_copy(source, target)? {
        let _ = std::fs::remove_file(target);
        return Err(format!("copied it, but cannot remove {}: {error}", source.display()));
    }
    Ok(())
}

/// As [`move_to`], but a whole copy stays when the original cannot be taken away. Answers why it could not.
pub(crate) fn move_or_copy(source: &Path, target: &Path) -> Result<Option<String>, String> {
    match rename_new(source, target) {
        Ok(()) => return Ok(None),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            return Err(format!("{} is there already", target.display()));
        }
        Err(_) => {}
    }
    copy_to(source, target)?;
    // Only while the original is there: the copy may be all that is left.
    Ok(std::fs::remove_file(source).err().filter(|_| source.exists()).map(|error| error.to_string()))
}

/// Copies `source` to `target`, never over another file. The copy takes its name only once it is whole, so one cut short by
/// a full disk or a restart is never taken for the file. Its modified time is the original's.
pub(crate) fn copy_to(source: &Path, target: &Path) -> Result<(), String> {
    // Short, as the whole name may be as long as names get, and the same each time, so a copy cut short is written over.
    let part = {
        use std::hash::{Hash, Hasher};
        let mut name = std::collections::hash_map::DefaultHasher::new();
        target.file_name().hash(&mut name);
        target.with_file_name(format!(".{:016x}{PART}", name.finish()))
    };
    let copy = || -> std::io::Result<()> {
        let data = std::fs::metadata(source)?;
        let copied = std::fs::copy(source, &part)?;
        let file = std::fs::File::options().write(true).open(&part)?;
        file.set_modified(data.modified()?)?;
        file.sync_all()?;
        let (now, there) = (std::fs::metadata(source)?.len(), file.metadata()?.len());
        if copied != data.len() || now != data.len() || there != data.len() {
            return Err(std::io::Error::other(format!("{there} bytes were copied of {now}")));
        }
        rename_new(&part, target)
    };
    copy().map_err(|error| {
        let _ = std::fs::remove_file(&part);
        format!("cannot copy to {}: {error}", target.display())
    })
}

/// The end of a name while its file is being copied.
pub(crate) const PART: &str = ".sonoko-part";

/// Renames without replacing a file that has the name already.
fn rename_new(source: &Path, target: &Path) -> std::io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    use rustix::io::Errno;
    match renameat_with(CWD, source, CWD, target, RenameFlags::NOREPLACE) {
        Ok(()) => Ok(()),
        // File systems that cannot promise it (some network shares): a look first is the best there is.
        Err(Errno::INVAL | Errno::NOSYS | Errno::NOTSUP) => {
            if std::fs::symlink_metadata(target).is_ok() {
                return Err(std::io::ErrorKind::AlreadyExists.into());
            }
            std::fs::rename(source, target)
        }
        Err(error) => Err(error.into()),
    }
}

pub(crate) fn free_name(directory: &Path, name: &std::ffi::OsStr) -> PathBuf {
    let first = directory.join(name);
    if !first.exists() {
        return first;
    }
    let path = Path::new(name);
    let stem = path.file_stem().unwrap_or(name).to_string_lossy().to_string();
    let extension = path.extension().map(|extension| format!(".{}", extension.to_string_lossy())).unwrap_or_default();
    (2..).map(|n| directory.join(format!("{stem} ({n}){extension}"))).find(|candidate| !candidate.exists()).expect("some number is free")
}

// ── Duplicates ──────────────────────────────────────────────────────────────

/// The files to move from duplicated episodes: those not kept anywhere, and only when every episode the file covers
/// is a duplicated one that keeps another file. `groups` is each duplicated episode with its files and which is kept;
/// `file_eids` every episode each file covers, and how much of it (percent). A part of an episode, as an episode of a show
/// that is also in a film, may go when a file that is kept in its place holds as much of it. While a file of an episode is
/// one of the `doubtful`, which may be linked to the wrong episode, none of that episode's files go: any of them could be the
/// only copy of another.
pub fn duplicate_moves(groups: &[(i64, Vec<(i64, bool)>)], file_eids: &HashMap<i64, Vec<(i64, i64)>>, doubtful: &HashSet<i64>) -> Vec<i64> {
    let held_back: HashSet<i64> = groups
        .iter()
        .filter(|(_, files)| files.iter().any(|(file, _)| doubtful.contains(file)))
        .flat_map(|(_, files)| files.iter().map(|(file, _)| *file))
        .collect();
    let kept: HashSet<i64> = groups.iter().flat_map(|(_, files)| files.iter().filter(|(_, keep)| *keep).map(|(file, _)| *file)).collect();
    let duplicated: HashMap<i64, i64> =
        groups.iter().filter_map(|(eid, files)| files.iter().find(|(_, keep)| *keep).map(|(file, _)| (*eid, *file))).collect();
    let covered = |file: i64, eids: &[(i64, i64)]| {
        let whole: Vec<i64> = eids.iter().filter(|(_, percent)| *percent >= 100).map(|(eid, _)| *eid).collect();
        let keepers: Vec<i64> = whole.iter().filter_map(|eid| duplicated.get(eid).copied()).filter(|keeper| *keeper != file).collect();
        let held = |eid: i64, part: i64| {
            let holds =
                |keeper: &i64| file_eids.get(keeper).is_some_and(|eids| eids.iter().any(|(other, has)| *other == eid && *has >= part));
            keepers.iter().any(holds)
        };
        !whole.is_empty() && keepers.len() == whole.len() && eids.iter().all(|(eid, percent)| *percent >= 100 || held(*eid, *percent))
    };
    let mut out: Vec<i64> = groups
        .iter()
        .flat_map(|(_, files)| files.iter().map(|(file, _)| *file))
        .filter(|file| !kept.contains(file) && !held_back.contains(file) && file_eids.get(file).is_some_and(|eids| covered(*file, eids)))
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

async fn planned_duplicate_moves(state: &AppState) -> Result<Vec<i64>, ApiError> {
    let groups = crate::activity::duplicate_groups(state).await?;
    let groups: Vec<(i64, Vec<(i64, bool)>)> = groups
        .iter()
        .map(|group| {
            let files = group["files"].as_array().into_iter().flatten();
            let files = files.filter_map(|file| Some((file["shokoFileId"].as_i64()?, file["keep"].as_bool().unwrap_or(false)))).collect();
            (group["eid"].as_i64().unwrap_or(0), files)
        })
        .collect();
    let mut file_eids: HashMap<i64, Vec<(i64, i64)>> = HashMap::new();
    for file in state.store.files_on_disk().await? {
        file_eids.entry(file.shoko_file_id).or_default().push((file.eid, file.percent));
    }
    Ok(duplicate_moves(&groups, &file_eids, &crate::links::doubts(state).await?))
}

/// Moves the identical copies of the files that stay: every place of a file but the one to keep. Each only while the one to
/// keep is there, and is another file on the disk than the one that goes.
async fn move_copies(state: &AppState) -> Result<MoveSummary, ApiError> {
    let several = crate::activity::places_to_keep(&state.store.all_locations().await?);
    let maps = state.store.path_maps().await?;
    let mut summary = MoveSummary { text: String::new(), done: 0, failures: 0 };
    let mut first = String::new();
    let mut files: Vec<_> = several.into_values().collect();
    files.sort_by_key(|places| places[0].location_id);
    for places in files {
        let local = |place: &sonoko_store::LibraryLocation| crate::handoff::to_local(&maps, "shoko", None, &place.path);
        for copy in &places[1..] {
            let moved = match apart(&local(&places[0]), &local(copy)) {
                Ok(()) => move_location(state, copy.location_id, Reason::Duplicate).await.map(|_| ()),
                Err(reason) => Err(reason),
            };
            match moved {
                Ok(()) => summary.done += 1,
                Err(error) => {
                    tracing::warn!(%error, path = %copy.path, "could not move an identical copy out of the library");
                    if first.is_empty() {
                        first = error;
                    }
                    summary.failures += 1;
                }
            }
        }
    }
    if summary.done > 0 {
        summary.text = format!("moved {} identical cop{}", summary.done, if summary.done == 1 { "y" } else { "ies" });
    }
    if summary.failures > 0 {
        let start = if summary.done > 0 { format!("{} ", summary.text) } else { String::new() };
        summary.text = format!("{start}({} identical copies could not move: {first})", summary.failures);
    }
    Ok(summary)
}

/// Whether moving `copy` leaves `keep`: not when two paths lead to one file, as with a folder Shoko has twice.
fn apart(keep: &Path, copy: &Path) -> Result<(), String> {
    use std::os::unix::fs::MetadataExt;
    let read = |path: &Path| std::fs::metadata(path).map_err(|error| format!("Sonoko cannot see {}: {error}", path.display()));
    let (kept, gone) = (read(keep)?, read(copy)?);
    if !kept.is_file() || kept.len() != gone.len() {
        return Err(format!("{} is not the same file any more", keep.display()));
    }
    if (kept.dev(), kept.ino()) == (gone.dev(), gone.ino()) && kept.nlink() < 2 {
        return Err(format!("{} and {} are one file", keep.display(), copy.display()));
    }
    Ok(())
}

// ── The task ────────────────────────────────────────────────────────────────

pub fn task() -> TaskDef {
    TaskDef {
        name: TASK.into(),
        title: "Check Library Files".into(),
        interval: Duration::from_secs(6 * 60 * 60),
        first_run: sonoko_jobs::FirstRun::After(Duration::from_secs(120)),
        enabled: true,
    }
}

/// The Move All commands of Activity > Wrong Audio and Activity > Duplicates.
pub const MOVE_WRONG_AUDIO: &str = "MoveWrongAudio";
pub const MOVE_DUPLICATES: &str = "MoveDuplicates";

pub fn register(state: &AppState) {
    let job_state = state.clone();
    state.jobs.register(TASK, Lane::Housekeeping, move |_| {
        let state = job_state.clone();
        async move { check_library(&state).await }
    });
    for (kind, reason) in [(MOVE_WRONG_AUDIO, Reason::WrongAudio), (MOVE_DUPLICATES, Reason::Duplicate)] {
        let job_state = state.clone();
        state.jobs.register(kind, Lane::Housekeeping, move |_| {
            let state = job_state.clone();
            async move { move_all(&state, reason).await }
        });
    }
}

/// Move All: every file on the Wrong Audio list, or every duplicate the "keep best" rule would move (never the only
/// copy of an episode), into its folder.
async fn move_all(state: &AppState, reason: Reason) -> Result<String, JobError> {
    let settings = settings(state).await;
    let folder = settings
        .folder(reason)
        .ok_or_else(|| JobError::Fail(format!("Set the {} in Settings > Download Clients first", reason.folder_name())))?;
    if !folder.is_dir() {
        return Err(JobError::Fail(format!("The {} {} does not exist in Sonoko's container", reason.folder_name(), folder.display())));
    }
    let message = |error: ApiError| JobError::Retry(error.body["message"].as_str().unwrap_or("the store failed").to_string());
    let files: Vec<i64> = match reason {
        Reason::WrongAudio => wrong_files(state).await.map_err(message)?.iter().map(|file| file.shoko_file_id).collect(),
        Reason::Duplicate => planned_duplicate_moves(state).await.map_err(message)?,
    };
    let mut summary = move_files(state, &files, reason).await;
    // The same file in two places. Only here: a library can have hundreds, which nobody asked the task to move.
    if reason == Reason::Duplicate {
        let copies = move_copies(state).await.map_err(message)?;
        if files.is_empty() {
            summary.text = copies.text;
        } else if !copies.text.is_empty() {
            summary.text = format!("{}, {}", summary.text, copies.text);
        }
        summary.done += copies.done;
        summary.failures += copies.failures;
    }
    if summary.done + summary.failures == 0 {
        return Ok("Nothing to move".into());
    }
    refresh_health(state).await;
    let mut chars = summary.text.chars();
    let text = chars.next().map(|first| first.to_uppercase().collect::<String>() + chars.as_str()).unwrap_or_default();
    // Nothing moved at all: the job failed, and says why.
    if summary.done == 0 && summary.failures > 0 {
        return Err(JobError::Fail(text));
    }
    Ok(text)
}

/// Reads the audio of files not read yet (in franchises with an audio rule), then moves what the settings say to.
async fn check_library(state: &AppState) -> Result<String, JobError> {
    let read = read_missing_audio(state).await;
    let settings = settings(state).await;
    let mut parts = vec![format!("Read the audio of {read} file(s)")];
    if settings.move_wrong_audio && settings.wrong_audio_folder.is_some() {
        let files: Vec<i64> = wrong_files(state)
            .await
            .map_err(|error| JobError::Retry(error.body["message"].as_str().unwrap_or("the store failed").to_string()))?
            .iter()
            .map(|file| file.shoko_file_id)
            .collect();
        parts.push(move_files(state, &files, Reason::WrongAudio).await.text);
    }
    if settings.move_duplicates && settings.duplicates_folder.is_some() {
        let files = planned_duplicate_moves(state)
            .await
            .map_err(|error| JobError::Retry(error.body["message"].as_str().unwrap_or("the store failed").to_string()))?;
        parts.push(move_files(state, &files, Reason::Duplicate).await.text);
    }
    refresh_health(state).await;
    Ok(parts.join("; "))
}

/// What a batch of moves did.
pub struct MoveSummary {
    pub text: String,
    pub done: usize,
    pub failures: usize,
}

/// Takes every location of the files out of the library. Returns a summary: how many moved, how many hardlinks were
/// removed, and the first failure.
pub async fn move_files(state: &AppState, files: &[i64], reason: Reason) -> MoveSummary {
    let (mut moved, mut unlinked, mut failures, mut first) = (0, 0, 0, String::new());
    for file in files {
        for location in state.store.file_locations(*file).await.unwrap_or_default() {
            match move_location(state, location.location_id, reason).await {
                Ok(Outcome::Moved(_)) => moved += 1,
                Ok(Outcome::Unlinked { .. }) => unlinked += 1,
                Err(error) => {
                    tracing::warn!(%error, path = %location.path, "could not move a file out of the library");
                    if first.is_empty() {
                        first = error;
                    }
                    failures += 1;
                }
            }
        }
    }
    let what = match reason {
        Reason::WrongAudio => "wrong-audio",
        Reason::Duplicate => "duplicate",
    };
    let mut text = format!("moved {moved} {what} file(s)");
    if unlinked > 0 {
        text.push_str(&format!(", removed {unlinked} hardlink(s) of downloads still seeding"));
    }
    if failures > 0 {
        text.push_str(&format!(" ({failures} could not move: {first})"));
    }
    MoveSummary { text, done: moved + unlinked, failures }
}

async fn read_missing_audio(state: &AppState) -> usize {
    let (Some(shoko), Ok(files)) = (state.shoko.client(), state.store.files_without_audio().await) else { return 0 };
    // Exempt files are not read; they are read on a later run if the setting changes.
    let exempt = exempt_files(state).await;
    let files: Vec<(i64, Vec<i64>)> = files.into_iter().filter(|(file, _)| !exempt.contains(file)).collect();
    let mut rules = Rules::default();
    let mut read = 0;
    let mut tried = 0;
    for (file, franchises) in files {
        let mut wanted = false;
        for franchise in &franchises {
            if rules.of(state, *franchise).await != AudioRule::Any {
                wanted = true;
                break;
            }
        }
        if !wanted {
            continue;
        }
        if tried == READS_PER_RUN {
            break;
        }
        tried += 1;
        match shoko.file_media(file).await {
            Ok(Some(media)) => {
                if let Some(info) = media.media_info
                    && state.store.set_file_audio(file, &info.audio_languages()).await.is_ok()
                {
                    read += 1;
                }
            }
            Ok(None) => {}
            Err(error) => {
                tracing::debug!(%error, file, "could not read a file's media info from Shoko; trying again next run");
                break;
            }
        }
        tokio::time::sleep(READ_PAUSE).await;
    }
    read
}

// ── Health ──────────────────────────────────────────────────────────────────

/// The health warnings: files without the wanted audio, and clean-up folders that are missing.
pub async fn refresh_health(state: &AppState) {
    let mut checks = Vec::new();
    if let Ok(wrong) = wrong_files(state).await
        && !wrong.is_empty()
    {
        let mut names: Vec<String> = Vec::new();
        for file in wrong.iter().take(3) {
            if let Ok(locations) = state.store.file_locations(file.shoko_file_id).await
                && let Some(location) = locations.first()
            {
                names.push(location.path.rsplit(['/', '\\']).next().unwrap_or(&location.path).to_string());
            }
        }
        let more = if wrong.len() > 3 { format!(" and {} more", wrong.len() - 3) } else { String::new() };
        checks.push(crate::integrations::finding(
            "AudioLanguage",
            sonoko_mirror::HealthLevel::Warning,
            format!(
                "{} file(s) lack the audio their franchise wants (from Shoko's media info): {}{more}. See Activity > Wrong Audio",
                wrong.len(),
                names.join(", ")
            ),
        ));
    }
    let settings = settings(state).await;
    if let Some(folder) = &settings.dump_folder {
        let problem = if folder.is_dir() {
            crate::dumpfolder::problem(state, folder, &settings).await.ok().flatten()
        } else {
            Some("It does not exist in Sonoko's container: mount it, or clear the setting".into())
        };
        if let Some(problem) = problem {
            checks.push(crate::integrations::finding(
                "CleanupFolder",
                sonoko_mirror::HealthLevel::Warning,
                format!("The Dump Folder {} cannot be used. {problem}", folder.display()),
            ));
        }
    }
    for reason in [Reason::WrongAudio, Reason::Duplicate] {
        if let Some(folder) = settings.folder(reason)
            && !folder.is_dir()
        {
            checks.push(crate::integrations::finding(
                "CleanupFolder",
                sonoko_mirror::HealthLevel::Warning,
                format!(
                    "The {} {} does not exist in Sonoko's container: mount it, or clear the setting",
                    reason.folder_name(),
                    folder.display()
                ),
            ));
        }
    }
    state.health.set("audio", checks);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicates_move_only_when_every_episode_keeps_another_file() {
        // Episode 1: files 10 (kept) and 11. Episode 2: files 20 (kept) and 12, a batch covering 1–3, and episode 3
        // only in the batch. File 13 covers episode 1 only and is not kept.
        let whole = |files: &[(i64, &[i64])]| -> HashMap<i64, Vec<(i64, i64)>> {
            files.iter().map(|(file, eids)| (*file, eids.iter().map(|eid| (*eid, 100)).collect())).collect()
        };
        let groups = vec![(1, vec![(10, true), (11, false), (12, false), (13, false)]), (2, vec![(20, true), (12, false)])];
        let file_eids = whole(&[(10, &[1]), (11, &[1]), (12, &[1, 2, 3]), (13, &[1]), (20, &[2])]);
        // The batch holds episode 3 alone, so it stays.
        let sure = HashSet::new();
        assert_eq!(duplicate_moves(&groups, &file_eids, &sure), [11, 13]);
        // A file of episode 1 may be linked wrong: none of its files go.
        assert_eq!(duplicate_moves(&groups, &file_eids, &HashSet::from([13])), Vec::<i64>::new());
        assert_eq!(duplicate_moves(&groups, &file_eids, &HashSet::from([20])), [11, 13]);
        // A file kept for one episode stays for all.
        let groups = vec![(1, vec![(10, true), (30, false)]), (2, vec![(30, true), (31, false)])];
        assert_eq!(duplicate_moves(&groups, &whole(&[(10, &[1]), (30, &[1, 2]), (31, &[2])]), &sure), [31]);
        // Episode 1 is also a quarter of a film (9). Its extra copy goes when the one that stays holds that quarter too.
        let groups = vec![(1, vec![(10, true), (11, false)])];
        let part = |keeper: Vec<(i64, i64)>| HashMap::from([(10, keeper), (11, vec![(1, 100), (9, 25)])]);
        assert_eq!(duplicate_moves(&groups, &part(vec![(1, 100), (9, 25)]), &sure), [11]);
        assert_eq!(duplicate_moves(&groups, &part(vec![(1, 100)]), &sure), Vec::<i64>::new());
        assert_eq!(duplicate_moves(&groups, &part(vec![(1, 100), (9, 10)]), &sure), Vec::<i64>::new());
    }

    #[test]
    fn a_copy_goes_only_while_the_other_stays() {
        let dir = std::env::temp_dir().join(format!("sonoko-apart-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("show")).unwrap();
        let (one, two) = (dir.join("show/01.mkv"), dir.join("show/copy.mkv"));
        std::fs::write(&one, b"video").unwrap();
        std::fs::write(&two, b"video").unwrap();
        assert!(apart(&one, &two).is_ok());
        assert!(apart(&dir.join("gone.mkv"), &two).is_err(), "the one to keep isn't there");
        // The same folder under two names: moving one would take both.
        std::os::unix::fs::symlink(dir.join("show"), dir.join("again")).unwrap();
        assert!(apart(&one, &dir.join("again/01.mkv")).unwrap_err().contains("are one file"));
        std::fs::write(&two, b"other video").unwrap();
        assert!(apart(&one, &two).is_err(), "no longer the same");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn extras_are_exempt_by_default() {
        let (regular, special, credit, other) = (1, 2, 3, 6);
        let default = AudioScope::parse("");
        assert_eq!(default, AudioScope::SkipExtras);
        assert!(default.exempt(&[credit]) && default.exempt(&[credit, other]));
        assert!(!default.exempt(&[special]) && !default.exempt(&[regular]) && !default.exempt(&[credit, regular]) && !default.exempt(&[]));
        assert!(AudioScope::parse("skipExtrasAndSpecials").exempt(&[special, credit]));
        assert!(!AudioScope::parse("all").exempt(&[credit]));
    }

    #[test]
    fn moving_keeps_names_free() {
        let base = std::env::temp_dir().join(format!("sonoko-cleanup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let library = base.join("library");
        std::fs::create_dir_all(&library).unwrap();
        for _ in 0..2 {
            std::fs::write(library.join("Show - 01.mkv"), b"video").unwrap();
            move_file(&library.join("Show - 01.mkv"), &base.join("quarantine/Show"), std::ffi::OsStr::new("Show - 01.mkv")).unwrap();
        }
        assert!(!library.join("Show - 01.mkv").exists());
        assert!(base.join("quarantine/Show/Show - 01.mkv").is_file());
        assert!(base.join("quarantine/Show/Show - 01 (2).mkv").is_file());
        // A name that is taken is never written over, and a copy is whole or not there.
        std::fs::write(library.join("new.mkv"), b"new").unwrap();
        let taken = base.join("quarantine/Show/Show - 01.mkv");
        assert!(move_to(&library.join("new.mkv"), &taken).unwrap_err().contains("there already"));
        assert!(copy_to(&library.join("new.mkv"), &taken).is_err());
        assert_eq!((std::fs::read(&taken).unwrap(), std::fs::read(library.join("new.mkv")).unwrap()), (b"video".to_vec(), b"new".to_vec()));
        assert!(copy_to(&library.join("gone.mkv"), &base.join("quarantine/Show/gone.mkv")).is_err());
        copy_to(&library.join("new.mkv"), &base.join("quarantine/Show/new.mkv")).unwrap();
        let time = |path: PathBuf| std::fs::metadata(path).unwrap().modified().unwrap();
        assert_eq!(time(library.join("new.mkv")), time(base.join("quarantine/Show/new.mkv")));
        assert_eq!(std::fs::read_dir(base.join("quarantine/Show")).unwrap().count(), 3, "nothing half copied stays");
        let _ = std::fs::remove_dir_all(&base);
    }
}
