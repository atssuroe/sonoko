//! The hand-off to Shoko (M4; bible, "Hand-off to Shoko and import verification"). A finished download is placed
//! in a Shoko managed folder, Shoko is told to look, and the grab is followed until Shoko links the file to AniDB
//! episodes. Sonoko never renames or organises files, and writes nothing outside a managed folder.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde_json::json;
use sonoko_store::{FolderRow, GrabRow, PathMapRow};

use crate::events::{Event, GrabRef};
use crate::grab::history;
use crate::{ApiError, AppState};

/// Video files Shoko imports.
const VIDEO_EXTENSIONS: [&str; 5] = ["mkv", "mp4", "avi", "m2ts", "webm"];
/// Smaller files are samples.
const SAMPLE_BYTES: u64 = 40 * 1024 * 1024;

/// The `torrentTransfer` setting for Move and keep seeding.
pub const SEED_IN_PLACE: &str = "moveAndSeed";
/// How long a hand-off waits for the client to move a torrent. On one file system it takes no time; a longer move goes
/// on in the client, and the poll picks it up.
const MOVE_WAIT: std::time::Duration = std::time::Duration::from_secs(15);

/// Hand-off settings (Settings → Download Clients → Hand-off).
#[derive(Debug, Clone)]
pub struct HandoffSettings {
    pub place_next_to_existing: bool,
    pub identify_timeout_minutes: i64,
    pub remove_replaced_files: bool,
    /// Torrents are moved, like usenet downloads, instead of hardlinked: they leave the client and stop seeding.
    /// With Seed, then move, the queue holds them back until the client stops them (`queue::waits_to_move`).
    pub move_torrents: bool,
    /// The client moves the torrent into Shoko's folder itself and seeds it from there (Move and keep seeding).
    pub seed_in_place: bool,
}

pub async fn settings(state: &AppState) -> Result<HandoffSettings, ApiError> {
    let section = crate::app::read_section(state, "handoff").await?;
    Ok(HandoffSettings {
        place_next_to_existing: section["placeNextToExisting"].as_bool().unwrap_or(false),
        identify_timeout_minutes: section["shokoIdentifyTimeout"].as_i64().unwrap_or(120).max(1),
        remove_replaced_files: section["removeReplacedFiles"].as_bool().unwrap_or(false),
        move_torrents: matches!(section["torrentTransfer"].as_str(), Some("move" | "seedThenMove")),
        seed_in_place: section["torrentTransfer"].as_str() == Some(SEED_IN_PLACE),
    })
}

// ── Paths ───────────────────────────────────────────────────────────────────

/// A path as Sonoko sees it: through the longest matching path map for the service (and client).
pub fn to_local(maps: &[PathMapRow], service: &str, client_id: Option<i64>, path: &str) -> PathBuf {
    maps.iter()
        .filter(|map| map.service == service && (service != "download_client" || map.download_client_id == client_id))
        .filter_map(|map| {
            crate::integrations::map_path(&map.remote_prefix, &map.local_prefix, path).map(|local| (map.remote_prefix.len(), local))
        })
        .max_by_key(|(length, _)| *length)
        .map_or_else(|| PathBuf::from(path), |(_, local)| local)
}

/// A path Sonoko sees, as Shoko sees it: the Shoko path map read backwards.
pub fn to_shoko(maps: &[PathMapRow], local: &Path) -> String {
    let text = local.to_string_lossy().to_string();
    maps.iter()
        .filter(|map| map.service == "shoko")
        .filter_map(|map| {
            let prefix = map.local_prefix.trim_end_matches('/');
            let rest = text.strip_prefix(prefix).filter(|rest| rest.is_empty() || rest.starts_with('/'))?;
            Some((prefix.len(), format!("{}{}", map.remote_prefix.trim_end_matches(['/', '\\']), rest)))
        })
        .max_by_key(|(length, _)| *length)
        .map_or(text, |(_, remote)| remote)
}

/// A path Sonoko sees, as a download client sees it: its path maps read backwards.
pub fn to_client(maps: &[PathMapRow], client_id: i64, local: &Path) -> String {
    let text = local.to_string_lossy().to_string();
    maps.iter()
        .filter(|map| map.service == "download_client" && map.download_client_id == Some(client_id))
        .filter_map(|map| {
            let prefix = map.local_prefix.trim_end_matches('/');
            let rest = text.strip_prefix(prefix).filter(|rest| rest.is_empty() || rest.starts_with('/'))?;
            Some((prefix.len(), format!("{}{}", map.remote_prefix.trim_end_matches(['/', '\\']), rest)))
        })
        .max_by_key(|(length, _)| *length)
        .map_or(text, |(_, remote)| remote)
}

/// A folder name safe on every file system. A video extension is dropped (a single-file release's title is often
/// its file name), so the folder does not look like a video.
pub(crate) fn safe_name(text: &str) -> String {
    let text = match text.rsplit_once('.') {
        Some((stem, extension)) if VIDEO_EXTENSIONS.contains(&extension.to_lowercase().as_str()) => stem,
        _ => text,
    };
    let cleaned: String = text
        .chars()
        .map(|c| if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() { ' ' } else { c })
        .collect();
    let cleaned = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    cleaned.chars().take(150).collect::<String>().trim_end_matches(['.', ' ']).to_string()
}

// ── Where the file goes ─────────────────────────────────────────────────────

/// The managed folder and the directory (as Sonoko sees it) a grab goes to, or `None` (needs a target).
pub(crate) async fn target(
    state: &AppState,
    grab: &GrabRow,
    maps: &[PathMapRow],
    settings: &HandoffSettings,
) -> Result<Option<(FolderRow, PathBuf)>, ApiError> {
    let folders = state.store.folders().await?;
    let sub_folder =
        |folder: &FolderRow| to_local(maps, "shoko", None, &folder.path).join(safe_name(&format!("{} {}", grab.id, grab.release_title)));
    // A folder picked for this grab (from "needs target"), then the franchise's own.
    let franchise_folder = match grab.franchise_id {
        Some(id) => state.store.franchise(id).await?.and_then(|franchise| franchise.target_folder_id),
        None => None,
    };
    for id in [grab.target_folder_id, franchise_folder].into_iter().flatten() {
        if let Some(folder) = folders.iter().find(|folder| folder.id == id) {
            return Ok(Some((folder.clone(), sub_folder(folder))));
        }
    }
    // Next to the anime's existing files, when that option is on.
    if settings.place_next_to_existing
        && let Some(eid) = grab.eids.first()
        && let Some(aid) = state.store.aid_of_episode(*eid).await?
    {
        let locations = state.store.anime_file_locations(aid).await?;
        let mut counts: Vec<(i64, usize)> = Vec::new();
        for (folder, _) in &locations {
            if let Some(folder) = folder {
                match counts.iter_mut().find(|(id, _)| id == folder) {
                    Some((_, count)) => *count += 1,
                    None => counts.push((*folder, 1)),
                }
            }
        }
        counts.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        if let Some((id, _)) = counts.first()
            && let Some(folder) = folders.iter().find(|folder| folder.id == *id)
            && let Some((_, path)) = locations.iter().find(|(folder, _)| *folder == Some(*id))
        {
            let directory = to_local(maps, "shoko", None, path)
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| to_local(maps, "shoko", None, &folder.path));
            return Ok(Some((folder.clone(), directory)));
        }
    }
    // Shoko's drop source (the default).
    if let Some(folder) = folders.iter().filter(|folder| folder.drop_source).min_by_key(|folder| folder.id) {
        return Ok(Some((folder.clone(), sub_folder(folder))));
    }
    Ok(None)
}

// ── Collect and check ───────────────────────────────────────────────────────

/// The video files of a finished download: one file, or every video file under a folder, without samples or
/// opening and ending credits.
pub fn collect(output: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut stack = vec![output.to_path_buf()];
    while let Some(path) = stack.pop() {
        let meta = std::fs::metadata(&path)?;
        if meta.is_dir() {
            for entry in std::fs::read_dir(&path)? {
                stack.push(entry?.path());
            }
            continue;
        }
        let name = path.file_name().map(|name| name.to_string_lossy().to_lowercase()).unwrap_or_default();
        let video =
            path.extension().is_some_and(|extension| VIDEO_EXTENSIONS.contains(&extension.to_string_lossy().to_lowercase().as_str()));
        let sample = meta.len() < SAMPLE_BYTES || name.contains("sample");
        let credits = sonoko_parser::parse_release(&name).and_then(|parsed| parsed.special).is_some_and(|kind| kind.is_credits());
        if video && !sample && !credits {
            found.push(path);
        }
    }
    found.sort();
    Ok(found)
}

/// CRC-32 (IEEE), as anime release names carry it.
pub fn crc32(path: &Path) -> std::io::Result<u32> {
    use std::io::Read;
    let mut table = [0u32; 256];
    for (index, entry) in table.iter_mut().enumerate() {
        let mut value = u32::try_from(index).unwrap_or(0);
        for _ in 0..8 {
            value = if value & 1 == 1 { 0xEDB8_8320 ^ (value >> 1) } else { value >> 1 };
        }
        *entry = value;
    }
    let mut file = std::fs::File::open(path)?;
    let mut buffer = vec![0u8; 1 << 20];
    let mut crc = 0xFFFF_FFFFu32;
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        for byte in &buffer[..read] {
            crc = table[((crc ^ u32::from(*byte)) & 0xFF) as usize] ^ (crc >> 8);
        }
    }
    Ok(!crc)
}

/// Words of a title, for the plain-wrong-download check.
fn words(title: &str) -> BTreeSet<String> {
    sonoko_decision::map::normalize_title(title).split(' ').filter(|word| word.len() > 1).map(str::to_string).collect()
}

/// The bible's sanity check: a file plainly of another show, or whose name's CRC does not match its contents.
fn check_file(grab: &GrabRow, file: &Path) -> Result<(), String> {
    let name = file.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_default();
    if let (Some(release), Some(parsed)) = (sonoko_parser::parse_release(&grab.release_title), sonoko_parser::parse_release(&name)) {
        let (expected, found) = (words(&release.title_raw), words(&parsed.title_raw));
        if !expected.is_empty() && !found.is_empty() && expected.is_disjoint(&found) {
            return Err(format!("{name} looks like another show ('{}', not '{}')", parsed.title_raw, release.title_raw));
        }
        if let Some(crc) = parsed.crc32 {
            let actual = crc32(file).map_err(|error| format!("could not read {name}: {error}"))?;
            if format!("{actual:08X}") != crc.to_uppercase() {
                return Err(format!("CRC mismatch: {name} names {crc}, its contents are {actual:08X}"));
            }
        }
    }
    Ok(())
}

// ── Transfer ────────────────────────────────────────────────────────────────

/// Torrents keep seeding: hardlink, or copy when a hardlink is impossible. Usenet downloads move.
/// Whether `dir`, resolved (links followed), sits inside `root`, resolved.
pub(crate) fn inside(root: &Path, dir: &Path) -> std::io::Result<bool> {
    Ok(std::fs::canonicalize(dir)?.starts_with(std::fs::canonicalize(root)?))
}

fn transfer(source: &Path, destination: &Path, keep_source: bool) -> std::io::Result<&'static str> {
    if keep_source {
        if std::fs::hard_link(source, destination).is_ok() {
            return Ok("hardlinked");
        }
        std::fs::copy(source, destination)?;
        return Ok("copied");
    }
    if std::fs::rename(source, destination).is_ok() {
        return Ok("moved");
    }
    let copied = std::fs::copy(source, destination)?;
    if let Err(error) = std::fs::remove_file(source) {
        // Sonoko may read the download but not take it away: a download in a folder of its own, made by a client that runs
        // as another user. The library's copy is whole, so the hand-off is done; the client clears away its own. Trying
        // again would only copy it again, each time.
        if copied != std::fs::metadata(source)?.len() {
            let _ = std::fs::remove_file(destination);
            return Err(error);
        }
        return Ok(LEFT_BEHIND);
    }
    Ok("moved")
}

/// Copied whole into Shoko's folder, as the download could not be taken out of its own.
const LEFT_BEHIND: &str = "copied, as Sonoko may not remove the download";

/// Hands a finished download to Shoko: picks the folder, collects and checks the files, transfers them, notifies
/// Shoko. The grab ends `placed`, `needs_target` or `failed`.
pub async fn hand_off(state: &AppState, grab: &GrabRow) -> Result<String, ApiError> {
    let maps = state.store.path_maps().await?;
    let settings = settings(state).await?;
    let in_place = settings.seed_in_place && grab.protocol == "torrent" && !grab.client_removed;
    // Where it is now: a torrent on its way into Shoko's folder is not where the last poll saw it.
    let output = if in_place {
        match current_item(state, grab).await? {
            Some(item) if item.status == sonoko_clients::ItemStatus::PostProcessing => {
                return Ok("The download client is still moving it".into());
            }
            item => item.and_then(|item| item.output_path),
        }
    } else {
        grab.output_path.clone()
    };
    let Some(output) = output else {
        return Err(ApiError::bad_request("The client did not say where the download is"));
    };
    let mut local_output = to_local(&maps, "download_client", Some(grab.client_id), &output);
    let Some((folder, directory)) = target(state, grab, &maps, &settings).await? else {
        state.store.set_grab_state(grab.id, "needs_target", None).await?;
        state.events.publish(Event::HandoffNeedsTarget { grab: GrabRef::from(grab) });
        history(state, "needsTarget", grab.franchise_id, &grab.eids, json!({ "grabId": grab.id, "releaseTitle": grab.release_title }))
            .await;
        return Ok("No Shoko managed folder to place it in: pick one in the queue".into());
    };
    let root = to_local(&maps, "shoko", None, &folder.path);
    let moved_in = in_place && local_output.starts_with(&directory);
    let files = {
        let path = local_output.clone();
        tokio::task::spawn_blocking(move || collect(&path)).await.map_err(|error| ApiError::internal(error.to_string()))?
    };
    // A torrent whose files were chosen: only those (the rest may be partly there).
    let files = match (files, crate::files::wanted_names(state, grab).await) {
        (Ok(files), Some(names)) => Ok(files
            .into_iter()
            .filter(|path| {
                let text = path.to_string_lossy().replace('\\', "/");
                names.iter().any(|name| text.ends_with(&name.replace('\\', "/")))
            })
            .collect::<Vec<_>>()),
        (files, None) => files,
        (Err(error), Some(_)) => Err(error),
    };
    let mut files = match files {
        Ok(files) if !files.is_empty() => files,
        Ok(_) => return fail(state, grab, &format!("No video files in {}", local_output.display())).await,
        Err(error) => {
            return blocked(state, grab, &format!("Cannot read {} ({error}): check the path maps", local_output.display())).await;
        }
    };
    for file in files.iter().filter(|_| !moved_in) {
        let (grab_copy, file_copy) = (grab.clone(), file.clone());
        let checked = tokio::task::spawn_blocking(move || check_file(&grab_copy, &file_copy))
            .await
            .map_err(|error| ApiError::internal(error.to_string()))?;
        if let Err(reason) = checked {
            return fail(state, grab, &reason).await;
        }
    }
    if in_place {
        if !moved_in {
            match move_by_client(state, grab, &maps, &root, &directory).await? {
                Moved::To(output) => local_output = output,
                Moved::Moving => return Ok(format!("The download client is moving it into {}", folder.name)),
                Moved::Blocked(reason) => return blocked(state, grab, &reason).await,
            }
            let path = local_output.clone();
            let names: BTreeSet<_> = files.iter().filter_map(|file| file.file_name().map(std::ffi::OsStr::to_os_string)).collect();
            let found = tokio::task::spawn_blocking(move || collect(&path)).await.map_err(|error| ApiError::internal(error.to_string()))?;
            files =
                found.unwrap_or_default().into_iter().filter(|file| file.file_name().is_some_and(|name| names.contains(name))).collect();
            if files.is_empty() {
                let reason = format!(
                    "The download client moved it, but Sonoko cannot see it at {}: check the client's path map for Shoko's folder",
                    local_output.display()
                );
                return blocked(state, grab, &reason).await;
            }
        }
        let sizes = files.iter().map(|file| std::fs::metadata(file).map_or(0, |data| i64::try_from(data.len()).unwrap_or(i64::MAX)));
        let sizes: Vec<i64> = sizes.collect();
        let placed: Vec<String> = files.iter().map(|file| to_shoko(&maps, file)).collect();
        state.store.set_grab_seeds_in_place(grab.id).await?;
        return record_placed(state, grab, &folder, placed, &sizes, "moved, still seeding").await;
    }
    // Torrents are hardlinked so they keep seeding, unless the setting says to move them. A moved torrent leaves its
    // client once every file is in Shoko's folder (below), not before: a hand-off stopped half way keeps it there.
    let keep_source = grab.protocol == "torrent" && !settings.move_torrents;
    let mut placed = Vec::new();
    let mut sizes = Vec::new();
    let mut how = "moved";
    let mut left: Vec<PathBuf> = Vec::new();
    for file in &files {
        let destination = directory.join(file.file_name().unwrap_or_default());
        let (source, target_path, folder_path, root) = (file.clone(), destination.clone(), directory.clone(), root.clone());
        let done = tokio::task::spawn_blocking(move || -> std::io::Result<(&'static str, u64)> {
            std::fs::create_dir_all(&folder_path)?;
            // Bible, "Security": every write is resolved and checked to sit inside a Shoko managed folder.
            if !inside(&root, &folder_path)? {
                return Err(std::io::Error::other(format!(
                    "{} is not inside the managed folder {}",
                    folder_path.display(),
                    root.display()
                )));
            }
            let how = transfer(&source, &target_path, keep_source)?;
            Ok((how, std::fs::metadata(&target_path)?.len()))
        })
        .await
        .map_err(|error| ApiError::internal(error.to_string()))?;
        match done {
            Ok((done, size)) => {
                how = done;
                sizes.push(i64::try_from(size).unwrap_or(i64::MAX));
            }
            Err(error) => {
                return blocked(state, grab, &format!("Could not place {} in {}: {error}", file.display(), directory.display())).await;
            }
        }
        if how == "copied" {
            tracing::warn!(grab = grab.id, file = %file.display(), "a hardlink was not possible, so the file was copied: it now takes twice the space");
        }
        if how == LEFT_BEHIND {
            left.push(file.clone());
        }
        placed.push(to_shoko(&maps, &destination));
    }
    if !left.is_empty() {
        how = LEFT_BEHIND;
        tracing::warn!(grab = grab.id, files = left.len(), folder = %local_output.display(), "Sonoko may not remove files from the download folder, so they were copied: the download client clears them away. Run both as the same user, or give Sonoko's user write access there, and they are moved");
    }
    if grab.protocol == "torrent" && settings.move_torrents && !grab.client_removed {
        remove_moved_torrent(state, grab, &files, &left).await?;
    }
    record_placed(state, grab, &folder, placed, &sizes, how).await
}

/// Records files placed in Shoko's folder and tells Shoko to look at them.
async fn record_placed(
    state: &AppState,
    grab: &GrabRow,
    folder: &FolderRow,
    placed: Vec<String>,
    sizes: &[i64],
    how: &str,
) -> Result<String, ApiError> {
    state.store.set_grab_placed(grab.id, folder.id, &placed, sizes).await?;
    tracing::info!(grab = grab.id, release = %grab.release_title, files = placed.len(), how, folder = %folder.name, "placed a finished download in Shoko's folder");
    state.events.publish(Event::HandoffPlaced { grab: GrabRef::from(grab), folder: folder.name.clone(), paths: placed.clone() });
    let mut notified = 0;
    if let Some(shoko) = state.shoko.client() {
        for path in &placed {
            match shoko.notify_change_detected(path).await {
                Ok(()) => notified += 1,
                Err(error) => tracing::warn!(%error, path, "Shoko was not told about a placed file; its own folder watcher will find it"),
            }
        }
    }
    history(
        state,
        "placed",
        grab.franchise_id,
        &grab.eids,
        json!({ "grabId": grab.id, "releaseTitle": grab.release_title, "folder": folder.name, "paths": placed, "how": how, "shokoNotified": notified }),
    )
    .await;
    Ok(format!("Placed {} file(s) in {} ({how}); Shoko notified of {notified}", placed.len(), folder.name))
}

/// What asking the client to move a torrent came to.
enum Moved {
    /// There, at this path as Sonoko sees it.
    To(PathBuf),
    /// On its way: a later poll finds it there.
    Moving,
    Blocked(String),
}

/// A grab's item as its client has it now.
pub(crate) async fn current_item(state: &AppState, grab: &GrabRow) -> Result<Option<sonoko_clients::ClientItem>, ApiError> {
    let Some(row) = state.store.download_client(grab.client_id).await? else { return Ok(None) };
    let client = crate::grab::client_for(state, &row).await?;
    let items = client.list().await.map_err(|error| ApiError::bad_request(format!("{} did not answer: {error}", row.name)))?;
    let id = grab.client_item_id.as_deref().unwrap_or_default();
    Ok(items.into_iter().find(|item| item.id.eq_ignore_ascii_case(id)))
}

/// Move and keep seeding: has the client move the torrent into Shoko's folder, and waits a little for it. The client
/// is first shown to see that folder, so a missing path map cannot send the files somewhere inside its container.
async fn move_by_client(state: &AppState, grab: &GrabRow, maps: &[PathMapRow], root: &Path, directory: &Path) -> Result<Moved, ApiError> {
    let row = state.store.download_client(grab.client_id).await?.ok_or_else(|| ApiError::bad_request("Its download client is gone"))?;
    let client = crate::grab::client_for(state, &row).await?;
    if let Err(problem) = client_sees(&client, maps, row.id, root).await {
        return Ok(Moved::Blocked(format!("{} cannot move it into Shoko's folder: {problem}", row.name)));
    }
    // Bible, "Security": nothing goes outside a managed folder, through a link in it either.
    let existing = directory.ancestors().find(|path| path.exists()).unwrap_or(root);
    if !inside(root, existing).unwrap_or(false) {
        return Ok(Moved::Blocked(format!("{} is not inside the managed folder {}", directory.display(), root.display())));
    }
    let id = grab.client_item_id.as_deref().unwrap_or_default();
    if let Err(error) = client.move_to(id, &to_client(maps, row.id, directory)).await {
        return Ok(Moved::Blocked(format!("{} did not move it into Shoko's folder: {error}", row.name)));
    }
    let started = std::time::Instant::now();
    loop {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        let items = client.list().await.map_err(|error| ApiError::bad_request(format!("{} did not answer: {error}", row.name)))?;
        let Some(item) = items.iter().find(|item| item.id.eq_ignore_ascii_case(id)) else {
            return Ok(Moved::Blocked(format!("{} no longer has the torrent", row.name)));
        };
        let moving = item.status == sonoko_clients::ItemStatus::PostProcessing;
        let at = item.output_path.as_deref().map(|output| to_local(maps, "download_client", Some(row.id), output));
        if let Some(at) = at.filter(|at| !moving && at.starts_with(directory)) {
            return Ok(Moved::To(at));
        }
        if started.elapsed() >= MOVE_WAIT {
            return Ok(if moving {
                Moved::Moving
            } else {
                Moved::Blocked(format!("{} did not move it into Shoko's folder: check that it may write there", row.name))
            });
        }
    }
}

/// Whether a client sees a folder Sonoko sees: a folder made in it must be in the client's own listing.
pub async fn client_sees(client: &sonoko_clients::DownloadClient, maps: &[PathMapRow], client_id: i64, root: &Path) -> Result<(), String> {
    let name = format!(".sonoko-path-check-{}", crate::integrations::rand_suffix());
    let probe = root.join(&name);
    std::fs::create_dir_all(probe.join("seen")).map_err(|error| format!("Sonoko cannot write in {}: {error}", root.display()))?;
    let remote = to_client(maps, client_id, &probe);
    let listed = client.folder(&remote).await;
    let _ = std::fs::remove_dir_all(&probe);
    match listed {
        Ok(names) if names.iter().any(|name| name == "seen") => Ok(()),
        Ok(_) | Err(sonoko_clients::ClientError::Rejected(_)) => Err(format!(
            "it does not see Sonoko's {} at {}. Its container needs that folder, and the client a path map for it",
            root.display(),
            to_client(maps, client_id, root)
        )),
        Err(error) => Err(error.to_string()),
    }
}

/// Takes a torrent that seeds a library file out of its client, keeping the data, before that file is moved or
/// deleted: a torrent moved into Shoko's folder has no copy of its own.
pub async fn stop_seeding(state: &AppState, shoko_file_id: i64) {
    let Ok(Some(grab)) = state.store.seeding_grab_of_file(shoko_file_id).await else { return };
    if !grab.seeds_in_place {
        return;
    }
    let (Some(item), Ok(Some(row))) = (grab.client_item_id.as_deref(), state.store.download_client(grab.client_id).await) else { return };
    let removed = match crate::grab::client_for(state, &row).await {
        Ok(client) => client.remove(item, false).await.map_err(|error| error.to_string()),
        Err(error) => Err(error.message()),
    };
    match removed {
        Ok(()) => {
            let _ = state.store.set_grab_client_removed(grab.id).await;
        }
        Err(error) => {
            tracing::warn!(error, grab = grab.id, client = %row.name, "could not stop a torrent whose file is leaving the library")
        }
    }
}

/// A moved torrent (Move, or Seed, then move) leaves its client once its video files are in Shoko's folder, with its
/// data: what is still in the download folder by then is only what was not handed off (samples, extras, files left
/// out of the download). The client deletes it, so Sonoko writes nothing outside a managed folder. If a handed-off
/// file is somehow still there, the data is kept, except for `copied` ones, which Shoko's folder has whole. A client that
/// does not answer leaves the torrent in place.
pub(crate) async fn remove_moved_torrent(state: &AppState, grab: &GrabRow, files: &[PathBuf], copied: &[PathBuf]) -> Result<(), ApiError> {
    let (Some(item), Some(row)) = (grab.client_item_id.as_deref(), state.store.download_client(grab.client_id).await?) else {
        return Ok(());
    };
    let still_there = files.iter().any(|file| !copied.contains(file) && file.exists());
    let client = crate::grab::client_for(state, &row).await?;
    match client.remove(item, !still_there).await {
        Ok(()) => state.store.set_grab_client_removed(grab.id).await?,
        Err(error) => tracing::warn!(%error, grab = grab.id, client = %row.name, "could not take a moved torrent out of its client"),
    }
    Ok(())
}

/// A hand-off stopped by Sonoko's setup (path maps, folder permissions), not by the release: the download stays in
/// its client, is not blocklisted and is not searched again. The poll tries the hand-off again until it works or the
/// download is removed from the queue.
async fn blocked(state: &AppState, grab: &GrabRow, reason: &str) -> Result<String, ApiError> {
    let first = grab.state != "import_blocked";
    if first {
        tracing::warn!(grab = grab.id, release = %grab.release_title, reason, "a finished download is waiting to be handed to Shoko");
    }
    state.store.set_grab_state(grab.id, "import_blocked", Some(reason)).await?;
    if first {
        history(
            state,
            "importBlocked",
            grab.franchise_id,
            &grab.eids,
            json!({ "grabId": grab.id, "releaseTitle": grab.release_title, "reason": reason }),
        )
        .await;
    }
    Ok(format!("Waiting: {reason}"))
}

async fn fail(state: &AppState, grab: &GrabRow, reason: &str) -> Result<String, ApiError> {
    tracing::warn!(grab = grab.id, release = %grab.release_title, reason, "a finished download failed its hand-off");
    crate::queue::fail_grab(state, grab, reason).await?;
    Ok(format!("Failed: {reason}"))
}

// ── Verification ────────────────────────────────────────────────────────────

/// The Shoko files of a placed grab: each placed path found at its path or, once Shoko has moved the file out of the
/// drop source, by its size (a file of that size seen since it was placed, and not taken by another path). Files found
/// on earlier polls are kept. Answers the files and whether every placed file is accounted for.
async fn placed_files(state: &AppState, grab: &GrabRow) -> Result<(Vec<i64>, bool), ApiError> {
    let known: BTreeSet<i64> = grab.shoko_file_ids.iter().copied().collect();
    let sizes: Vec<i64> = if grab.placed_sizes.len() == grab.placed_paths.len() {
        grab.placed_sizes.clone()
    } else if grab.placed_paths.len() == 1 {
        // Placed before sizes were kept: the release's size is the file's.
        vec![grab.size]
    } else {
        vec![0; grab.placed_paths.len()]
    };
    let mut taken: BTreeSet<i64> = BTreeSet::new();
    let mut missing = 0usize;
    for (path, size) in grab.placed_paths.iter().zip(sizes) {
        let at_path = state.store.files_at_paths(std::slice::from_ref(path)).await?;
        if let Some((file, _, _)) = at_path.into_iter().find(|(file, _, _)| !taken.contains(file)) {
            taken.insert(file);
            continue;
        }
        if size > 0
            && let Some(placed_at) = grab.placed_at.as_deref()
        {
            let candidates: Vec<i64> =
                state.store.files_by_size_since(size, placed_at).await?.into_iter().filter(|file| !taken.contains(file)).collect();
            let ours: Vec<i64> = candidates.iter().copied().filter(|file| known.contains(file)).collect();
            let pick = match (candidates.as_slice(), ours.as_slice()) {
                ([only], _) | (_, [only]) => Some(*only),
                _ => None,
            };
            if let Some(file) = pick {
                taken.insert(file);
                continue;
            }
        }
        missing += 1;
    }
    // A file found on an earlier poll still counts for a path this poll could not place.
    let earlier = known.difference(&taken).count();
    let mut files: Vec<i64> = known.union(&taken).copied().collect();
    files.sort_unstable();
    Ok((files, missing <= earlier))
}

/// Follows placed grabs through Shoko: hashing once Shoko has a file, verified once it has every placed file and has
/// linked each to AniDB episodes (or `verified_other` to others), unrecognized after the timeout with none linked. A
/// batch is not verified on its first file: until the timeout, it waits for the rest. At the timeout, what Shoko has
/// linked by then is verified and the episodes it has not go back to missing.
pub async fn verify(state: &AppState, grab: &GrabRow) -> Result<Option<String>, ApiError> {
    let settings = settings(state).await?;
    let (files, all_found) = placed_files(state, grab).await?;
    if !files.is_empty() && files != grab.shoko_file_ids {
        state.store.set_grab_shoko_files(grab.id, &files).await?;
    }
    let links = state.store.file_episode_links(&files).await?;
    let linked_files: BTreeSet<i64> = links.iter().map(|(file, _)| *file).collect();
    let complete = all_found && !files.is_empty() && files.iter().all(|file| linked_files.contains(file));
    let since = grab.placed_at.as_deref().and_then(|at| at.parse::<jiff::Timestamp>().ok());
    let waited = since.map_or(0, |since| (jiff::Timestamp::now().as_second() - since.as_second()) / 60);
    let timed_out = waited >= settings.identify_timeout_minutes;
    if !complete && !timed_out {
        if !files.is_empty() && grab.state == "placed" {
            state.store.set_grab_state(grab.id, "hashing", None).await?;
            return Ok(Some(if grab.placed_paths.len() > 1 {
                format!(
                    "Shoko has {} of {} file(s) and is identifying them",
                    files.len().min(grab.placed_paths.len()),
                    grab.placed_paths.len()
                )
            } else {
                "Shoko has the file and is identifying it".into()
            }));
        }
        return Ok(None);
    }
    if links.is_empty() {
        let reason = format!("Shoko did not identify it within {} min. AniDB may still be catching up", settings.identify_timeout_minutes);
        state.store.set_grab_state(grab.id, "unrecognized", Some(&reason)).await?;
        state.events.publish(Event::HandoffUnrecognized { grab: GrabRef::from(grab), reason: reason.clone() });
        tracing::warn!(grab = grab.id, release = %grab.release_title, "Shoko did not identify a placed download in time");
        history(
            state,
            "unrecognized",
            grab.franchise_id,
            &grab.eids,
            json!({ "grabId": grab.id, "releaseTitle": grab.release_title, "reason": reason }),
        )
        .await;
        return Ok(Some(reason));
    }
    let linked: BTreeSet<i64> = links.iter().map(|(_, eid)| *eid).collect();
    let expected: BTreeSet<i64> = grab.eids.iter().copied().collect();
    let other: Vec<i64> = linked.difference(&expected).copied().collect();
    let state_name = verdict(&expected, &linked);
    let wrong = state_name == "verified_other";
    state.store.set_grab_state(grab.id, state_name, None).await?;
    tracing::info!(grab = grab.id, release = %grab.release_title, files = files.len(), episodes = linked.len(), complete, "Shoko identified a placed download");
    state.events.publish(Event::HandoffVerified { grab: GrabRef::from(grab), shoko_file_ids: files.clone(), other_eids: other.clone() });
    // Episodes the grab targeted but Shoko did not link go back to missing; the linked ones are `have` once the
    // mirror's status refresh runs.
    let unlinked: Vec<i64> = expected.difference(&linked).copied().collect();
    if !unlinked.is_empty() {
        state.events.episodes_changed(state.store.set_episodes_status(&unlinked, "missing").await?);
    }
    let _ = state.library.refresh_status().await;
    history(
        state,
        if wrong { "importOtherEpisodes" } else { "importVerified" },
        grab.franchise_id,
        &grab.eids,
        json!({ "grabId": grab.id, "releaseTitle": grab.release_title, "shokoFileIds": files, "linkedEids": linked, "otherEids": other,
            "placedFiles": grab.placed_paths.len(), "complete": complete }),
    )
    .await;
    if settings.remove_replaced_files && !wrong {
        remove_replaced(state, grab, &files).await;
    }
    if let Ok(Some(grab)) = state.store.grab(grab.id).await {
        check_imported_audio(state, &grab).await;
    }
    Ok(Some(if wrong {
        format!("Shoko linked it to none of the episodes it was grabbed for, but to {other:?}. Check it in Shoko")
    } else if other.is_empty() {
        format!("Verified: Shoko linked it to {} episode(s)", linked.len())
    } else {
        format!(
            "Verified: Shoko linked it to {} episode(s), {} more than it was grabbed for (extras in a batch)",
            linked.len(),
            other.len()
        )
    }))
}

/// A verified download's state: `verified` when Shoko linked at least one of the episodes it was grabbed for (a
/// batch's openings, endings and specials, or a whole season grabbed for one episode, are extras, not a mistake), else
/// `verified_other`: Shoko placed it somewhere else entirely.
fn verdict(expected: &BTreeSet<i64>, linked: &BTreeSet<i64>) -> &'static str {
    if expected.is_empty() || !expected.is_disjoint(linked) { "verified" } else { "verified_other" }
}

/// Judges downloads marked `verified_other` again by `verdict`, for those marked before it counted extras as fine.
pub async fn recheck_verified_other(state: &AppState) {
    let Ok(grabs) = state.store.grabs_verified_other().await else { return };
    for grab in grabs {
        let Ok(links) = state.store.file_episode_links(&grab.shoko_file_ids).await else { continue };
        let linked: BTreeSet<i64> = links.iter().map(|(_, eid)| *eid).collect();
        let expected: BTreeSet<i64> = grab.eids.iter().copied().collect();
        if !linked.is_empty() && verdict(&expected, &linked) == "verified" {
            tracing::info!(grab = grab.id, release = %grab.release_title, "a download linked to its episodes and extras counts as verified");
            let _ = state.store.set_grab_state(grab.id, "verified", None).await;
        }
    }
}

/// Layer three of the audio rule: once Shoko has verified a grab, reads its files' audio tracks from Shoko's media
/// info and checks them against the franchise's rule. A file without the wanted audio is flagged ("wrong audio" in
/// history, and a health warning while it stays in Shoko), never removed. With no media info yet, it is "unknown"
/// and checked again on later polls (see `recheck_imported_audio`).
pub async fn check_imported_audio(state: &AppState, grab: &GrabRow) {
    let (Some(franchise_id), Some(shoko)) = (grab.franchise_id, state.shoko.client()) else { return };
    let Ok(rule) = crate::search::audio_rule(state, franchise_id).await else { return };
    if rule == sonoko_decision::language::AudioRule::Any || grab.shoko_file_ids.is_empty() {
        return;
    }
    // Openings, endings and other extras are left out (Settings > Indexers > Options > Audio Check Scope).
    let exempt = crate::cleanup::exempt_files(state).await;
    let files: Vec<i64> = grab.shoko_file_ids.iter().copied().filter(|file| !exempt.contains(file)).collect();
    if files.is_empty() {
        let _ = state.store.set_grab_audio(grab.id, "exempt", &[]).await;
        return;
    }
    let mut tracks: Vec<String> = Vec::new();
    let mut known = false;
    // Each file's own tracks, for Activity > Wrong Audio.
    let mut per_file: Vec<(i64, Vec<String>)> = Vec::new();
    for file in &files {
        match shoko.file_media(*file).await {
            Ok(Some(media)) => {
                if let Some(info) = media.media_info {
                    known = true;
                    let languages = info.audio_languages();
                    for language in &languages {
                        if !tracks.contains(language) {
                            tracks.push(language.clone());
                        }
                    }
                    per_file.push((*file, languages));
                }
            }
            Ok(None) => {}
            Err(error) => {
                tracing::debug!(%error, file, "could not read a file's media info from Shoko");
                return;
            }
        }
    }
    for (file, languages) in &per_file {
        let _ = state.store.set_file_audio(*file, languages).await;
    }
    let verdict = if known { sonoko_decision::language::tracks_verdict(rule, &tracks) } else { None };
    let check = match verdict {
        Some(true) => "ok",
        Some(false) => "wrong",
        None => "unknown",
    };
    if state.store.set_grab_audio(grab.id, check, &tracks).await.is_err() {
        return;
    }
    if check == "wrong" {
        history(
            state,
            "wrongAudio",
            grab.franchise_id,
            &grab.eids,
            json!({ "grabId": grab.id, "releaseTitle": grab.release_title, "audioTracks": tracks, "wanted": rule }),
        )
        .await;
        let settings = crate::cleanup::settings(state).await;
        if settings.move_wrong_audio && settings.wrong_audio_folder.is_some() {
            let wrong: Vec<i64> = per_file
                .iter()
                .filter(|(_, languages)| sonoko_decision::language::tracks_verdict(rule, languages) == Some(false))
                .map(|(file, _)| *file)
                .collect();
            crate::cleanup::move_files(state, &wrong, crate::cleanup::Reason::WrongAudio).await;
        }
        crate::cleanup::refresh_health(state).await;
    }
}

/// Checks the audio of recently verified grabs whose media info was not there yet.
pub async fn recheck_imported_audio(state: &AppState) {
    let Ok(grabs) = state.store.grabs_awaiting_audio(6).await else { return };
    for grab in grabs {
        check_imported_audio(state, &grab).await;
    }
}

/// "Remove replaced file after verification": other files of the same episodes go, through Shoko.
async fn remove_replaced(state: &AppState, grab: &GrabRow, keep: &[i64]) {
    let Some(shoko) = state.shoko.client() else { return };
    let Ok(locations) = state.store.locations_for_episodes(&grab.eids).await else { return };
    for (file, location) in locations.into_iter().filter(|(file, _)| !keep.contains(file)) {
        if let Err(error) = crate::links::guard(state, file).await {
            tracing::warn!(reason = error.message(), file, "a replaced file stays");
            continue;
        }
        stop_seeding(state, file).await;
        match shoko.delete_file_location(location).await {
            Ok(()) => {
                history(
                    state,
                    "replacedFileRemoved",
                    grab.franchise_id,
                    &grab.eids,
                    json!({ "grabId": grab.id, "shokoFileId": file, "locationId": location }),
                )
                .await
            }
            Err(error) => tracing::warn!(%error, location, "could not remove a replaced file"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(service: &str, client: Option<i64>, remote: &str, local: &str) -> PathMapRow {
        PathMapRow {
            id: 0,
            service: service.into(),
            download_client_id: client,
            remote_prefix: remote.into(),
            local_prefix: local.into(),
            checked_at: None,
        }
    }

    #[test]
    fn paths_map_both_ways() {
        let maps =
            vec![map("shoko", None, "/mnt/anime/", "/data/anime/"), map("download_client", Some(2), "/downloads/", "/data/downloads/")];
        assert_eq!(to_local(&maps, "download_client", Some(2), "/downloads/sonoko/x.mkv"), PathBuf::from("/data/downloads/sonoko/x.mkv"));
        assert_eq!(to_local(&maps, "download_client", Some(3), "/downloads/x.mkv"), PathBuf::from("/downloads/x.mkv"));
        assert_eq!(to_shoko(&maps, Path::new("/data/anime/drop/7 Show/x.mkv")), "/mnt/anime/drop/7 Show/x.mkv");
        assert_eq!(safe_name("12 [Grp] Show: Part 2? - 05"), "12 [Grp] Show Part 2 - 05");
        assert_eq!(safe_name("10 [SubsPlease] Show - 03 (1080p) [AD5FF547].mkv"), "10 [SubsPlease] Show - 03 (1080p) [AD5FF547]");
        assert_eq!(safe_name("3 Show.S01E03.1080p.WEB.H264-VARYG"), "3 Show.S01E03.1080p.WEB.H264-VARYG");
    }

    #[test]
    fn a_folder_that_links_out_of_the_managed_folder_is_refused() {
        let dir = std::env::temp_dir().join(format!("sonoko-inside-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (root, outside) = (dir.join("drop"), dir.join("elsewhere"));
        std::fs::create_dir_all(root.join("1 Show")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, root.join("2 Show")).unwrap();
        assert!(inside(&root, &root.join("1 Show")).unwrap());
        assert!(!inside(&root, &root.join("2 Show")).unwrap(), "a link out of the folder");
        assert!(!inside(&root, &root.join("1 Show").join("..").join("..").join("elsewhere")).unwrap());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A download client running as another user makes folders Sonoko may read, but not take files out of.
    #[test]
    fn a_download_that_cannot_be_taken_away_is_copied_once() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("sonoko-left-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (batch, drop) = (dir.join("batch"), dir.join("drop"));
        std::fs::create_dir_all(&batch).unwrap();
        std::fs::create_dir_all(&drop).unwrap();
        std::fs::write(batch.join("01.mkv"), b"video").unwrap();
        std::fs::set_permissions(&batch, std::fs::Permissions::from_mode(0o555)).unwrap();
        // Root may do it all the same.
        let may = std::fs::write(batch.join("probe"), b"").is_ok();
        let how = transfer(&batch.join("01.mkv"), &drop.join("01.mkv"), false).unwrap();
        assert_eq!(how, if may { "moved" } else { LEFT_BEHIND });
        assert_eq!(std::fs::read(drop.join("01.mkv")).unwrap(), b"video");
        assert_eq!(batch.join("01.mkv").exists(), !may);
        std::fs::set_permissions(&batch, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn crc_matches_the_standard() {
        let dir = std::env::temp_dir().join(format!("sonoko-crc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.bin");
        std::fs::write(&file, b"123456789").unwrap();
        assert_eq!(crc32(&file).unwrap(), 0xCBF4_3926);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
