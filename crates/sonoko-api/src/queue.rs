//! The download queue (M4; bible, "Queue polling and failure handling"): each poll reconciles the clients' items
//! with the grabs, records progress, hands finished downloads to Shoko, follows placed ones through Shoko, and
//! handles failures, stalls and items removed by hand.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::json;
use sonoko_clients::{ClientItem, ItemStatus};
use sonoko_jobs::{JobContext, JobError, JobResult, Lane, NewJob};
use sonoko_store::{GrabProgress, GrabRow};

use crate::events::{Event, GrabRef};
use crate::grab::history;
use crate::{ApiError, AppState};

/// With nothing to follow, the clients are asked only this often (bible: 5 min when idle).
const IDLE_POLL: Duration = Duration::from_secs(5 * 60);
/// A grab missing from its client this soon after the add is not yet removed (adds can be asynchronous).
const GRACE: i64 = 120;

/// What the queue shows beside grabs: the clients' items in Sonoko's category with no grab (added by hand).
#[derive(Clone, Default)]
pub struct QueueState {
    pub unknown: Arc<Mutex<Vec<(i64, String, ClientItem)>>>,
    last_full_poll: Arc<Mutex<Option<Instant>>>,
    /// One poll at a time.
    pub(crate) running: Arc<tokio::sync::Mutex<()>>,
    /// Whether a close follow is running (`follow_closely`).
    close: Arc<std::sync::atomic::AtomicBool>,
    /// Grabs whose hand-off is running.
    handing_off: Arc<Mutex<HashSet<i64>>>,
}

/// Download settings (Settings → Download Clients → Hand-off).
struct Settings {
    stall_minutes: i64,
    redownload_failed: bool,
    /// Torrents seed until the client stops them, and only then move to Shoko.
    seed_before_move: bool,
}

async fn settings(state: &AppState) -> Result<Settings, ApiError> {
    let section = crate::app::read_section(state, "handoff").await?;
    Ok(Settings {
        stall_minutes: section["stallTimeout"].as_i64().unwrap_or(360).max(1),
        redownload_failed: section["redownloadFailed"].as_bool().unwrap_or(true),
        seed_before_move: section["torrentTransfer"].as_str() == Some("seedThenMove"),
    })
}

fn minutes_since(at: Option<&str>) -> i64 {
    at.and_then(|at| at.parse::<jiff::Timestamp>().ok()).map_or(0, |at| (jiff::Timestamp::now().as_second() - at.as_second()) / 60)
}

fn seconds_since(at: Option<&str>) -> i64 {
    at.and_then(|at| at.parse::<jiff::Timestamp>().ok()).map_or(i64::MAX, |at| jiff::Timestamp::now().as_second() - at.as_second())
}

/// Tells the browsers the queue changed: the queue page, episode rows' queue icons, the sidebar count, and
/// episode statuses.
pub async fn notify(state: &AppState) {
    notify_queue(state).await;
    state.hub.send("series", "sync", json!({}));
}

async fn notify_queue(state: &AppState) {
    state.hub.send("queue", "updated", json!({}));
    state.hub.send("queue/details", "updated", json!({}));
    if let Ok(status) = crate::activity::status_value(state).await {
        state.hub.send("queue/status", "updated", status);
    }
}

/// Asks for a poll now (after a grab, or when a target was picked).
pub async fn poll_soon(state: &AppState) {
    if let Err(error) = state.jobs.enqueue(NewJob::new("ClientPoll").dedupe("ClientPoll")).await {
        tracing::warn!(%error, "could not queue a download client poll");
    }
}

fn status_name(status: ItemStatus) -> &'static str {
    match status {
        ItemStatus::Queued => "queued",
        ItemStatus::Paused => "paused",
        ItemStatus::Downloading => "downloading",
        ItemStatus::PostProcessing => "postProcessing",
        ItemStatus::Completed => "completed",
        ItemStatus::Failed => "failed",
        ItemStatus::Warning => "warning",
    }
}

/// How often the clients are asked while a download is about to finish, or Shoko is reading a placed file.
const CLOSE_POLL: Duration = Duration::from_secs(10);

/// Whether a grab is worth following every few seconds: nearly downloaded and moving on, finished but not handed off,
/// or just placed. A torrent waiting to seed, or stuck near its end, is left to the ordinary poll.
fn close(grab: &GrabRow) -> bool {
    let status = grab.client_status.as_deref().unwrap_or_default();
    match grab.state.as_str() {
        "grabbed" | "downloading" => match status {
            "completed" => !grab.seeding,
            "postProcessing" => true,
            _ => {
                let near = grab.progress >= 0.95 || grab.eta_seconds.is_some_and(|eta| (1..=180).contains(&eta));
                near && seconds_since(grab.last_progress_at.as_deref()) <= 600
            }
        },
        "placed" | "hashing" => seconds_since(grab.placed_at.as_deref()) <= 900,
        _ => false,
    }
}

/// Polls every few seconds while a grab is worth it, beside the ordinary poll. One such follow at a time.
async fn follow_closely(state: &AppState) {
    use std::sync::atomic::Ordering;
    let worth = async |state: &AppState| state.store.active_grabs().await.is_ok_and(|grabs| grabs.iter().any(close));
    if !worth(state).await || state.queue.close.swap(true, Ordering::SeqCst) {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        while worth(&state).await {
            tokio::time::sleep(CLOSE_POLL).await;
            if let Err(error) = poll_once(&state, false, true).await {
                tracing::debug!(?error, "a close poll failed; the ordinary poll goes on");
                break;
            }
        }
        state.queue.close.store(false, Ordering::SeqCst);
    });
}

/// One poll of every client.
pub async fn poll(state: &AppState, manual: bool) -> JobResult {
    let outcome = poll_once(state, manual, false).await;
    follow_closely(state).await;
    outcome
}

/// `quiet`: tells the browsers about the queue only, not to read the series again.
async fn poll_once(state: &AppState, manual: bool, quiet: bool) -> JobResult {
    let _one_at_a_time = state.queue.running.lock().await;
    let retry = |error: &dyn std::fmt::Display| JobError::Retry(error.to_string());
    let grabs = state.store.active_grabs().await.map_err(|error| retry(&error))?;
    let downloading: Vec<&GrabRow> = grabs.iter().filter(|grab| matches!(grab.state.as_str(), "grabbed" | "downloading")).collect();
    let mut notes: Vec<String> = Vec::new();

    // Ask the clients only when something is downloading, or every few minutes for items added by hand.
    let full = {
        let last = *state.queue.last_full_poll.lock().expect("poll lock");
        manual || !downloading.is_empty() || last.is_none_or(|at| at.elapsed() >= IDLE_POLL)
    };
    if full {
        *state.queue.last_full_poll.lock().expect("poll lock") = Some(Instant::now());
        let settings = settings(state).await.map_err(|error| JobError::Retry(error.message()))?;
        let clients = state.store.download_clients().await.map_err(|error| retry(&error))?;
        let known_ids: HashSet<(i64, String)> = state
            .store
            .recent_grabs(5000)
            .await
            .map_err(|error| retry(&error))?
            .into_iter()
            .filter_map(|grab| Some((grab.client_id, grab.client_item_id?.to_lowercase())))
            .collect();
        let mut unknown = Vec::new();
        // Orphaned downloads stay in the queue until their client no longer has them.
        let orphaned = state.store.orphaned_grabs().await.map_err(|error| retry(&error))?;
        for row in &clients {
            let mine: Vec<&&GrabRow> = downloading.iter().filter(|grab| grab.client_id == row.id).collect();
            if !row.enable && mine.is_empty() {
                continue;
            }
            let client = match crate::grab::client_for(state, row).await {
                Ok(client) => client,
                Err(error) => {
                    notes.push(format!("{}: {}", row.name, error.message()));
                    continue;
                }
            };
            let items = match client.list().await {
                Ok(items) => items,
                Err(error) => {
                    notes.push(format!("{} did not answer: {error}", row.name));
                    continue;
                }
            };
            for grab in mine {
                let item = grab.client_item_id.as_deref().and_then(|id| items.iter().find(|item| item.id.eq_ignore_ascii_case(id)));
                let hand_off = {
                    // Read before the clients were asked: a hand-off or the dump folder may have taken it since, and its item
                    // with it, which would look like a lost download here.
                    let Some(_only) = HandoffGuard::take(&state.queue, grab.id) else { continue };
                    let now = state.store.grab(grab.id).await.map_err(|error| retry(&error))?;
                    let Some(now) = now.filter(|now| now.state == grab.state) else { continue };
                    follow(state, &now, item, &settings).await.map_err(|error| JobError::Retry(error.message()))?
                };
                if hand_off {
                    queue_hand_off(state, grab.id).await;
                }
            }
            for grab in orphaned.iter().filter(|grab| grab.client_id == row.id) {
                let present = grab.client_item_id.as_deref().is_some_and(|id| items.iter().any(|item| item.id.eq_ignore_ascii_case(id)));
                if !present {
                    let _ = state.store.set_grab_client_removed(grab.id).await;
                }
            }
            for item in &items {
                if !known_ids.contains(&(row.id, item.id.to_lowercase())) {
                    unknown.push((row.id, row.name.clone(), item.clone()));
                }
            }
            if row.remove_completed_downloads {
                clean_up(state, row.id, &client, &items).await;
            }
        }
        *state.queue.unknown.lock().expect("queue lock") = unknown;
    }

    // Placed grabs: follow them through Shoko. Grabs whose target was picked: hand them off.
    for grab in state.store.active_grabs().await.map_err(|error| retry(&error))? {
        match grab.state.as_str() {
            "placed" | "hashing" => {
                if let Some(note) = crate::handoff::verify(state, &grab).await.map_err(|error| JobError::Retry(error.message()))? {
                    notes.push(format!("{}: {note}", grab.release_title));
                }
            }
            "needs_target" if grab.target_folder_id.is_some() => queue_hand_off(state, grab.id).await,
            // Stopped by a path map or a folder: tried again each poll, so fixing the setup is enough.
            "import_blocked" => queue_hand_off(state, grab.id).await,
            _ => {}
        }
    }
    // Layer three of the audio rule: verified files whose audio is not known yet, and the warning for wrong ones.
    crate::handoff::recheck_imported_audio(state).await;
    crate::handoff::recheck_verified_other(state).await;
    crate::cleanup::refresh_health(state).await;
    if quiet {
        notify_queue(state).await;
    } else {
        notify(state).await;
    }
    Ok(if notes.is_empty() {
        format!("{} download(s) followed", downloading.len())
    } else {
        format!("{} download(s) followed. {}", downloading.len(), notes.join(". "))
    })
}

/// Whether a finished torrent is still seeding before it moves (Settings > Download Clients: Seed, then move).
fn waits_to_move(grab: &GrabRow, item: &ClientItem, settings: &Settings) -> bool {
    settings.seed_before_move && grab.protocol == "torrent" && item.seeding
}

/// Reconciles one grab with its client item. Answers whether to hand it off now.
async fn follow(state: &AppState, grab: &GrabRow, item: Option<&ClientItem>, settings: &Settings) -> Result<bool, ApiError> {
    let Some(item) = item else {
        if seconds_since(grab.grabbed_at.as_deref()) >= GRACE {
            mark_removed(state, grab).await?;
        }
        return Ok(false);
    };
    state
        .store
        .set_grab_progress(
            grab.id,
            &GrabProgress {
                client_status: status_name(item.status).into(),
                progress: item.progress,
                size_left: Some(item.left),
                eta_seconds: item.eta_seconds,
                output_path: item.output_path.clone(),
                seeding: item.seeding,
            },
        )
        .await?;
    // A multi-file torrent: download only the grab's video files, once its file list is known. Not once it has
    // finished: its files are all there, and leaving some out now would only leave them behind in the download folder.
    if grab.protocol == "torrent"
        && !grab.files_chosen
        && !matches!(item.status, ItemStatus::Failed | ItemStatus::Completed)
        && item.progress < 1.0
        && let Err(error) = crate::files::choose_for(state, grab).await
    {
        tracing::warn!(error = %error.message(), grab = grab.id, "could not choose the torrent's files");
    }
    match item.status {
        ItemStatus::Failed => {
            fail_grab(state, grab, item.error.as_deref().unwrap_or("The download client reports a failure")).await?;
        }
        ItemStatus::Completed => {
            state.store.set_grab_finished(grab.id).await?;
            if grab.client_status.as_deref() != Some("completed") {
                state.events.publish(Event::DownloadCompleted { grab: GrabRef::from(grab), output_path: item.output_path.clone() });
            }
            if grab.state != "downloading" {
                state.store.set_grab_state(grab.id, "downloading", None).await?;
            }
            // Seed, then move: the torrent stays until the client stops it at its seeding limits (or by hand).
            if waits_to_move(grab, item, settings) {
                return Ok(false);
            }
            return Ok(true);
        }
        _ => {
            state.events.publish(Event::DownloadProgress {
                grab: GrabRef::from(grab),
                progress: item.progress,
                size_left: Some(item.left),
                eta_seconds: item.eta_seconds,
                client_status: status_name(item.status).into(),
            });
            if grab.state == "grabbed" {
                state.store.set_grab_state(grab.id, "downloading", None).await?;
                history(
                    state,
                    "downloading",
                    grab.franchise_id,
                    &grab.eids,
                    json!({ "grabId": grab.id, "releaseTitle": grab.release_title }),
                )
                .await;
            }
            // A torrent with no seeds that has not moved for the stall timeout.
            let stalled = grab.protocol == "torrent"
                && item.seeds == Some(0)
                && item.progress < 1.0
                && minutes_since(grab.last_progress_at.as_deref().or(grab.grabbed_at.as_deref())) >= settings.stall_minutes;
            if stalled {
                fail_grab(state, grab, &format!("Stalled: no seeds and no progress for {} min", settings.stall_minutes)).await?;
            }
        }
    }
    Ok(false)
}

pub(crate) async fn queue_hand_off(state: &AppState, grab_id: i64) {
    let job = NewJob::new("HandOff").payload(json!({ "grabId": grab_id })).dedupe(format!("handoff:{grab_id}"));
    if let Err(error) = state.jobs.enqueue(job).await {
        tracing::warn!(%error, grab_id, "could not queue a hand-off");
    }
}

/// The client no longer has it and it did not finish: removed by hand. No blocklist.
async fn mark_removed(state: &AppState, grab: &GrabRow) -> Result<(), ApiError> {
    state.store.set_grab_state(grab.id, "removed", Some("Removed from the download client")).await?;
    state.events.episodes_changed(state.store.set_episodes_status(&grab.eids, "missing").await?);
    history(state, "downloadRemoved", grab.franchise_id, &grab.eids, json!({ "grabId": grab.id, "releaseTitle": grab.release_title }))
        .await;
    Ok(())
}

/// A failed grab: blocklisted, removed from the client, recorded, and searched again when that is on.
pub async fn fail_grab(state: &AppState, grab: &GrabRow, reason: &str) -> Result<(), ApiError> {
    state.store.set_grab_state(grab.id, "failed", Some(reason)).await?;
    state.events.publish(Event::DownloadFailed { grab: GrabRef::from(grab), reason: reason.to_string() });
    state.store.add_blocklist(grab.franchise_id, &grab.release_title, grab.guid.as_deref(), grab.info_hash.as_deref(), reason).await?;
    if let (Some(item), Some(row)) = (grab.client_item_id.as_deref(), state.store.download_client(grab.client_id).await?) {
        // Usenet data goes; torrents keep theirs unless the client says to remove failed downloads.
        let remove = grab.protocol == "usenet" || row.remove_failed_downloads;
        if remove && let Ok(client) = crate::grab::client_for(state, &row).await {
            match client.mark_failed(item).await {
                Ok(()) => state.store.set_grab_client_removed(grab.id).await?,
                Err(error) => tracing::warn!(%error, grab = grab.id, "could not remove a failed download from its client"),
            }
        }
    }
    state.events.episodes_changed(state.store.set_episodes_status(&grab.eids, "missing").await?);
    history(
        state,
        "downloadFailed",
        grab.franchise_id,
        &grab.eids,
        json!({ "grabId": grab.id, "releaseTitle": grab.release_title, "reason": reason }),
    )
    .await;
    let settings = settings(state).await?;
    if settings.redownload_failed && !grab.eids.is_empty() {
        let job = NewJob::new("EpisodeSearch").payload(json!({ "episodeIds": grab.eids, "trigger": "redownload" }));
        if let Err(error) = state.jobs.enqueue(job).await {
            tracing::warn!(%error, "could not queue the search again");
        }
    }
    Ok(())
}

/// "Remove completed": verified downloads leave the client; torrents once their seeding limits are met (the client
/// stops them), usenet at once. A usenet job's video files were moved to Shoko, so its folder holds only leftovers
/// (samples, .nfo and .par2 files): SABnzbd deletes them with the job. Unrecognized usenet jobs go too, since their
/// files are in Shoko's folder either way. Hardlinked torrents keep their data (it is the other name of Shoko's file),
/// and moved torrents already left the client at the hand-off. A torrent seeding Shoko's own file (Move and keep
/// seeding) leaves its data too: it is the library's.
async fn clean_up(state: &AppState, client_id: i64, client: &sonoko_clients::DownloadClient, items: &[ClientItem]) {
    let Ok(grabs) = state.store.finished_grabs_on_client(client_id).await else { return };
    for grab in grabs {
        let usenet = grab.protocol == "usenet";
        if !usenet && grab.state == "unrecognized" {
            continue;
        }
        let Some(id) = grab.client_item_id.as_deref() else { continue };
        let item = items.iter().find(|item| item.id.eq_ignore_ascii_case(id));
        let done_seeding = match item {
            None => true,
            Some(item) => usenet || !item.seeding,
        };
        if !done_seeding {
            continue;
        }
        if item.is_some() && client.remove(id, usenet).await.is_err() {
            continue;
        }
        let _ = state.store.set_grab_client_removed(grab.id).await;
    }
}

/// Holds a grab's hand-off; released when dropped.
pub(crate) struct HandoffGuard {
    set: Arc<Mutex<HashSet<i64>>>,
    id: i64,
}

impl HandoffGuard {
    pub(crate) fn take(queue: &QueueState, id: i64) -> Option<Self> {
        let taken = queue.handing_off.lock().expect("hand-off lock").insert(id);
        // Built only when taken: a guard dropped here would release another hand-off's claim.
        if taken { Some(Self { set: Arc::clone(&queue.handing_off), id }) } else { None }
    }
}

impl Drop for HandoffGuard {
    fn drop(&mut self) {
        self.set.lock().expect("hand-off lock").remove(&self.id);
    }
}

/// Registers the poll, the hand-off and their scheduled task.
pub fn register(state: &AppState) {
    let poll_state = state.clone();
    state.jobs.register("ClientPoll", Lane::Client, move |context: JobContext| {
        let state = poll_state.clone();
        async move { poll(&state, context.trigger == "manual").await }
    });
    let handoff_state = state.clone();
    state.jobs.register("HandOff", Lane::Handoff, move |context: JobContext| {
        let state = handoff_state.clone();
        async move {
            let id = context.payload["grabId"].as_i64().ok_or_else(|| JobError::Fail("HandOff needs grabId".into()))?;
            // One hand-off per grab at a time: the lane runs two jobs, and a poll can queue the same grab again while
            // its hand-off runs. The second would find the files already moved and mark a placed grab blocked.
            let Some(_only) = HandoffGuard::take(&state.queue, id) else {
                return Ok("Already being handed off".into());
            };
            let Some(grab) = state.store.grab(id).await.map_err(|error| JobError::Retry(error.to_string()))? else {
                return Ok("The grab is gone".into());
            };
            if !matches!(grab.state.as_str(), "downloading" | "needs_target" | "import_blocked") {
                return Ok(format!("Already handed off ({})", grab.state));
            }
            let message = crate::handoff::hand_off(&state, &grab).await.map_err(|error| JobError::Retry(error.message()))?;
            notify(&state).await;
            Ok(message)
        }
    });
}

/// The poll's scheduled task.
pub fn task() -> sonoko_jobs::TaskDef {
    sonoko_jobs::TaskDef {
        name: "ClientPoll".into(),
        title: "Download Client Poll".into(),
        interval: Duration::from_secs(60),
        first_run: sonoko_jobs::FirstRun::After(Duration::from_secs(20)),
        enabled: true,
    }
}
