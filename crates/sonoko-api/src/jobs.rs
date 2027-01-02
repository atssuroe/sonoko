//! The jobs this app runs, the scheduled tasks that queue them, and their Sonarr-shaped resources:
//! `/command` (a job, as Sonarr's UI knows it), `/system/task` and `/system/backup`.

use std::path::{Path as FsPath, PathBuf};
use std::time::Duration;

use axum::Json;
use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Value, json};
use sonoko_jobs::{FirstRun, JobContext, JobError, JobResult, Lane, NewJob, TaskDef};
use sonoko_store::{JobRow, NewJobRow, TaskRow, format_time, parse_time};
use time::OffsetDateTime;
use tokio::task::JoinHandle;

use crate::{ApiError, AppState};

/// How many backups of each kind are kept (bible: "Database backup, 7 days (keep 4)").
const KEEP_BACKUPS: usize = 4;
/// How long finished jobs stay listed, and how long history is kept.
const KEEP_JOBS_DAYS: i64 = 7;
const KEEP_HISTORY_DAYS: i64 = 180;

/// The name the UI shows for a job kind.
fn title(kind: &str) -> String {
    match kind {
        "RefreshSeries" => "Refresh Series".into(),
        "ShokoFullResync" => "Shoko Full Re-sync".into(),
        "Housekeeping" => "Housekeeping".into(),
        "Backup" => "Backup".into(),
        "RefreshIndexers" => "Indexer Status Refresh".into(),
        "CheckHealth" => "Check Health".into(),
        "EpisodeSearch" => "Episode Search".into(),
        "SeasonSearch" => "Season Search".into(),
        "SeriesSearch" => "Series Search".into(),
        "MissingEpisodeSearch" => "Missing Episode Search".into(),
        "MissingCatchup" => "Search All Missing".into(),
        "ClientPoll" => "Download Client Poll".into(),
        "HandOff" => "Hand-off to Shoko".into(),
        "RssSync" => "RSS Sync".into(),
        "RefreshReleaseTimes" => "Refresh Release Times".into(),
        "DeletedEpisodeSearch" => "Re-search Deleted Episodes".into(),
        "CheckLibraryFiles" => "Check Library Files".into(),
        "MoveWrongAudio" => "Move Wrong Audio".into(),
        "MoveDuplicates" => "Move Duplicates".into(),
        "CheckDumpFolder" => "Check Dump Folder".into(),
        "SendToDumpFolder" => "Send to Dump Folder".into(),
        "RestoreFile" => "Restore File".into(),
        "SyncShokoGroups" => "Sync Shoko Groups".into(),
        "SyncFranchiseCollections" => "Sync Franchise Collections".into(),
        "CheckArtwork" => "Check Artwork".into(),
        "FillArtwork" => "Fill Missing Artwork".into(),
        "ApplyArtworkSet" => "Apply Artwork Set".into(),
        "FollowArtworkSets" => "Follow Artwork Sets".into(),
        "UndoArtworkSet" => "Undo Artwork Set".into(),
        "CheckMissingArtwork" => "Check Missing Artwork".into(),
        other => other.into(),
    }
}

/// Registers the jobs and scheduled tasks, starts the runner, and forwards job updates to the browsers.
pub async fn start_jobs(state: &AppState) -> Result<JoinHandle<()>, sonoko_jobs::JobsError> {
    let jobs = &state.jobs;
    let refresh = state.clone();
    jobs.register("RefreshSeries", Lane::Shoko, move |context| {
        let state = refresh.clone();
        async move { refresh_series(&state, &context).await }
    });
    let resync = state.clone();
    jobs.register("ShokoFullResync", Lane::Shoko, move |_| {
        let state = resync.clone();
        async move {
            state.shoko.full_resync().await.map_err(JobError::Retry)?;
            Ok("Re-synced the mirror from Shoko".into())
        }
    });
    let housekeeping = state.clone();
    jobs.register("Housekeeping", Lane::Housekeeping, move |_| {
        let state = housekeeping.clone();
        async move { housekeep(&state).await }
    });
    let backup = state.clone();
    jobs.register("Backup", Lane::Housekeeping, move |context| {
        let state = backup.clone();
        async move { back_up(&state, &context).await }
    });

    let indexers = state.clone();
    jobs.register("RefreshIndexers", Lane::Indexer, move |_| {
        let state = indexers.clone();
        async move { crate::integrations::refresh_indexers(&state).await }
    });
    let health = state.clone();
    jobs.register("CheckHealth", Lane::Housekeeping, move |_| {
        let state = health.clone();
        async move { crate::integrations::check_health(&state).await }
    });

    crate::search::register(state);
    crate::catchup::register(state);
    crate::queue::register(state);
    crate::rss::register(state);
    crate::research::register(state);
    crate::cleanup::register(state);
    crate::dumpfolder::register(state);
    crate::queue_dump::register(state);
    crate::restore::register(state).await;
    crate::groups::register(state);
    crate::artwork_keep::register(state);
    crate::artwork_missing::register(state);
    crate::artwork_sets::register(state);
    crate::artwork_fill::register(state);
    crate::collections::register(state);
    crate::releases::register(state);
    crate::notifications::register(state);

    const DAY: Duration = Duration::from_secs(24 * 60 * 60);
    jobs.schedule(TaskDef {
        name: "ShokoFullResync".into(),
        title: title("ShokoFullResync"),
        interval: DAY,
        first_run: FirstRun::DailyAt(4),
        enabled: true,
    });
    jobs.schedule(TaskDef {
        name: "Housekeeping".into(),
        title: title("Housekeeping"),
        interval: DAY,
        first_run: FirstRun::After(Duration::from_secs(60 * 60)),
        enabled: true,
    });
    jobs.schedule(TaskDef {
        name: "Backup".into(),
        title: title("Backup"),
        interval: 7 * DAY,
        first_run: FirstRun::AfterInterval,
        enabled: true,
    });
    const QUARTER_HOUR: Duration = Duration::from_secs(15 * 60);
    jobs.schedule(TaskDef {
        name: "RefreshIndexers".into(),
        title: title("RefreshIndexers"),
        interval: QUARTER_HOUR,
        first_run: FirstRun::After(Duration::from_secs(60)),
        enabled: true,
    });
    jobs.schedule(TaskDef {
        name: "CheckHealth".into(),
        title: title("CheckHealth"),
        interval: QUARTER_HOUR,
        first_run: FirstRun::After(Duration::from_secs(90)),
        enabled: true,
    });
    // Last, so the other tasks keep their IDs. Off by default (bible, "Automatic grabbing"): searches the monitored missing episodes searched longest ago.
    jobs.schedule(TaskDef {
        name: "MissingEpisodeSearch".into(),
        title: title("MissingEpisodeSearch"),
        interval: DAY,
        first_run: FirstRun::AfterInterval,
        enabled: false,
    });
    jobs.schedule(crate::queue::task());
    jobs.schedule(crate::rss::task());
    jobs.schedule(crate::research::task());
    jobs.schedule(crate::cleanup::task());
    jobs.schedule(crate::groups::task());
    jobs.schedule(crate::artwork_keep::task());
    jobs.schedule(crate::artwork_missing::task());
    jobs.schedule(crate::artwork_sets::task());
    jobs.schedule(crate::artwork_fill::task());
    jobs.schedule(crate::collections::task());
    jobs.schedule(crate::releases::task());

    let runner = jobs.start().await?;
    let mut updates = jobs.subscribe();
    let hub = state.hub.clone();
    let forward = tokio::spawn(async move {
        loop {
            match updates.recv().await {
                Ok(job) => hub.send("command", "updated", command_resource(&job)),
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
            }
        }
    });
    Ok(tokio::spawn(async move {
        let _ = runner.await;
        forward.abort();
    }))
}

// ── Jobs ────────────────────────────────────────────────────────────────────

/// Re-reads franchises' anime from Shoko (when Shoko is configured) and recomputes them. With no franchise named,
/// recomputes every franchise from the mirror as it is.
async fn refresh_series(state: &AppState, context: &JobContext) -> JobResult {
    let fail = |error: &dyn std::fmt::Display| JobError::Fail(error.to_string());
    let mut series_ids: Vec<i64> = context.payload["seriesIds"].as_array().into_iter().flatten().filter_map(Value::as_i64).collect();
    series_ids.extend(context.payload["seriesId"].as_i64());
    if series_ids.is_empty() {
        let summary = state.library.recompute_all().await.map_err(|error| fail(&error))?;
        if let Some(fetcher) = state.shoko.fetcher() {
            fetcher.fetch(summary.missing).await;
        }
        return Ok("Recomputed every franchise".into());
    }
    let mut aids = Vec::new();
    for id in &series_ids {
        aids.extend(state.store.entries(*id).await.map_err(|error| fail(&error))?.iter().map(|entry| entry.aid));
    }
    if aids.is_empty() {
        let ids: Vec<String> = series_ids.iter().map(i64::to_string).collect();
        return Err(JobError::Fail(format!("There is no franchise {}", ids.join(", "))));
    }
    if let Some(shoko) = state.shoko.client() {
        for aid in &aids {
            sonoko_mirror::refresh_anime(&shoko, &state.store, *aid).await.map_err(|error| JobError::Fail(format!("Shoko: {error}")))?;
        }
    }
    let summary = state.library.anime_changed(&aids).await.map_err(|error| fail(&error))?;
    if let Some(fetcher) = state.shoko.fetcher() {
        fetcher.fetch(summary.missing).await;
    }
    Ok(if state.shoko.is_configured() { "Refreshed from Shoko".into() } else { "Recomputed (Shoko is not configured)".into() })
}

fn days_ago(days: i64) -> String {
    format_time(OffsetDateTime::now_utc() - time::Duration::days(days))
}

/// Drops finished jobs after a week and history after 180 days.
async fn housekeep(state: &AppState) -> JobResult {
    let store_error = |error: sonoko_store::StoreError| JobError::Retry(error.to_string());
    let jobs = state.store.prune_jobs(&days_ago(KEEP_JOBS_DAYS)).await.map_err(store_error)?;
    let history = state.store.prune_history(&days_ago(KEEP_HISTORY_DAYS)).await.map_err(store_error)?;
    crate::artwork_change::prune(state, &days_ago(KEEP_HISTORY_DAYS)).await.map_err(store_error)?;
    Ok(format!("Removed {jobs} old jobs and {history} old history rows"))
}

fn backups_dir(state: &AppState) -> PathBuf {
    FsPath::new(&state.info.app_data).join("Backups")
}

/// A copy of the database in `Backups/scheduled` (from the task) or `Backups/manual`; the oldest beyond four go.
async fn back_up(state: &AppState, context: &JobContext) -> JobResult {
    let kind = if context.trigger == "scheduled" { "scheduled" } else { "manual" };
    let dir = backups_dir(state).join(kind);
    tokio::fs::create_dir_all(&dir).await.map_err(|error| JobError::Fail(format!("cannot make {}: {error}", dir.display())))?;
    let stamp = OffsetDateTime::now_utc();
    let name = format!(
        "sonoko_backup_v{}_{:04}.{:02}.{:02}_{:02}.{:02}.{:02}.db",
        state.info.version,
        stamp.year(),
        u8::from(stamp.month()),
        stamp.day(),
        stamp.hour(),
        stamp.minute(),
        stamp.second()
    );
    let path = dir.join(&name);
    state.store.backup_to(&path).await.map_err(|error| JobError::Retry(error.to_string()))?;
    if let Err(error) = sonoko_store::Store::finish_job_in_copy(&path, context.id, "The backup this job made").await {
        tracing::warn!(%error, "could not mark the backup job finished inside the backup");
    }
    let mut all = list_backups(&dir, kind).await;
    all.sort_by_key(|(_, modified)| std::cmp::Reverse(*modified));
    for (old, _) in all.iter().skip(KEEP_BACKUPS) {
        let _ = tokio::fs::remove_file(dir.join(old)).await;
    }
    Ok(format!("Backed up the database to {name}"))
}

/// The backup files of one kind: name and modification time.
async fn list_backups(dir: &FsPath, _kind: &str) -> Vec<(String, std::time::SystemTime)> {
    let mut found = Vec::new();
    let Ok(mut entries) = tokio::fs::read_dir(dir).await else { return found };
    while let Ok(Some(entry)) = entries.next_entry().await {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !(name.starts_with("sonoko_backup_") && name.ends_with(".db")) {
            continue;
        }
        if let Ok(meta) = entry.metadata().await {
            found.push((name, meta.modified().unwrap_or(std::time::UNIX_EPOCH)));
        }
    }
    found
}

// ── /command ────────────────────────────────────────────────────────────────

/// A .NET TimeSpan, as Sonarr's UI parses it: `hh:mm:ss.fffffff`.
fn time_span(millis: i64) -> String {
    let millis = millis.max(0);
    format!("{:02}:{:02}:{:02}.{:07}", millis / 3_600_000, millis / 60_000 % 60, millis / 1000 % 60, millis % 1000 * 10_000)
}

fn millis_between(start: &str, end: &str) -> Option<i64> {
    let (start, end) = (parse_time(start)?, parse_time(end)?);
    i64::try_from((end - start).whole_milliseconds()).ok()
}

/// A job as Sonarr's command resource.
pub fn command_resource(job: &JobRow) -> Value {
    let status = match job.status.as_str() {
        "running" => "started",
        other => other,
    };
    let result = match job.status.as_str() {
        "completed" => "successful",
        "failed" => "unsuccessful",
        _ => "unknown",
    };
    let body: Value = job.payload_json.as_deref().and_then(|text| serde_json::from_str(text).ok()).unwrap_or_else(|| json!({}));
    let changed = job.ended_at.clone().or_else(|| job.started_at.clone()).or_else(|| job.queued_at.clone());
    let duration = match (&job.started_at, &job.ended_at) {
        (Some(start), Some(end)) => millis_between(start, end).map(time_span),
        _ => None,
    };
    json!({
        "id": job.id,
        "name": job.kind,
        "commandName": title(&job.kind),
        "message": job.message,
        "body": body,
        "priority": if job.priority > 0 { "high" } else { "normal" },
        "status": status,
        "result": result,
        "queued": job.queued_at,
        "started": job.started_at,
        "ended": job.ended_at,
        "duration": duration,
        "trigger": job.trigger,
        "stateChangeTime": changed,
        "sendUpdatesToClient": true,
        "updateScheduledTask": job.trigger == "scheduled",
        "lastExecutionTime": job.ended_at,
        "lane": job.lane,
        "attempts": job.attempts,
    })
}

pub async fn list_commands(State(state): State<AppState>) -> Result<Json<Vec<Value>>, ApiError> {
    Ok(Json(state.store.recent_jobs(100).await?.iter().map(command_resource).collect()))
}

pub async fn get_command(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<Value>, ApiError> {
    let job = state.store.job(id).await?.ok_or_else(ApiError::not_found)?;
    Ok(Json(command_resource(&job)))
}

/// Starts a command: queues its job. A command Sonoko has no job for is recorded as failed, as Sonarr would answer.
pub async fn start_command(State(state): State<AppState>, Json(body): Json<Value>) -> Result<Response, ApiError> {
    let name = body["name"].as_str().ok_or_else(|| ApiError::bad_request("a command needs a name"))?.to_string();
    let mut payload = body.clone();
    if let Value::Object(fields) = &mut payload {
        fields.remove("name");
    }
    if state.jobs.lane_of(&name).is_none() {
        let (job, _) = state
            .store
            .enqueue_job(&NewJobRow { kind: name.clone(), lane: "none".into(), trigger: "manual".into(), ..Default::default() })
            .await?;
        let job = state.store.finish_job(job.id, "failed", Some(&format!("{name} is not available in Sonoko yet"))).await?.unwrap_or(job);
        return Ok((StatusCode::CREATED, Json(command_resource(&job))).into_response());
    }
    // A scheduled task's "Run now" waits behind its own unfinished run instead of queueing twice.
    let is_task = state.jobs.task_defs().iter().any(|task| task.name == name);
    let mut job = NewJob::new(name.clone()).payload(payload);
    if is_task {
        job = job.dedupe(format!("task:{name}"));
    }
    // Sonoko: Search All Missing needs something to search with, and one run at a time.
    if name == crate::catchup::KIND {
        crate::catchup::begin(&state).await?;
        job = job.dedupe("catchup");
    }
    // Sonoko: one Move All of each kind at a time.
    if name == crate::cleanup::MOVE_WRONG_AUDIO || name == crate::cleanup::MOVE_DUPLICATES {
        job = job.dedupe(name.clone());
    }
    let (job, _) = state.jobs.enqueue(job).await.map_err(|error| match error {
        sonoko_jobs::JobsError::Unknown(_) => ApiError::bad_request(error.to_string()),
        sonoko_jobs::JobsError::Store(error) => ApiError::from(error),
    })?;
    Ok((StatusCode::CREATED, Json(command_resource(&job))).into_response())
}

/// Cancels a queued command.
pub async fn cancel_command(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<Value>, ApiError> {
    match state.jobs.cancel(id).await.map_err(|error| ApiError::internal(error.to_string()))? {
        Some(job) => Ok(Json(command_resource(&job))),
        None if state.store.job(id).await?.is_some() => Err(ApiError::bad_request("only a queued command can be cancelled")),
        None => Err(ApiError::not_found()),
    }
}

// ── /system/task ────────────────────────────────────────────────────────────

/// The tasks that can be switched off. The rest keep downloads moving (the client poll, the hand-off), the library in
/// step with Shoko, or the database tidy, so the API refuses to switch them off.
const OPTIONAL_TASKS: [&str; 11] = [
    "MissingEpisodeSearch",
    "RssSync",
    "DeletedEpisodeSearch",
    "Backup",
    "CheckLibraryFiles",
    "SyncShokoGroups",
    crate::artwork_keep::TASK,
    crate::artwork_missing::TASK,
    crate::artwork_sets::FOLLOW,
    crate::artwork_fill::TASK,
    crate::collections::TASK,
];

fn task_resource(index: usize, def_title: &str, task: &TaskRow) -> Value {
    json!({
        "canDisable": OPTIONAL_TASKS.contains(&task.name.as_str()),
        "id": index + 1,
        "name": def_title,
        "taskName": task.name,
        "interval": task.interval_minutes,
        "enabled": task.enabled,
        "lastExecution": task.last_ended_at.clone().or_else(|| task.last_started_at.clone()),
        "lastStartTime": task.last_started_at,
        "lastDuration": time_span(task.last_duration_ms.unwrap_or(0)),
        "nextExecution": if task.enabled { Some(task.next_run_at.clone()) } else { None },
    })
}

async fn tasks_with_ids(state: &AppState) -> Result<Vec<Value>, ApiError> {
    let defs = state.jobs.task_defs();
    let rows = state.store.tasks().await?;
    Ok(defs
        .iter()
        .enumerate()
        .filter_map(|(index, def)| rows.iter().find(|row| row.name == def.name).map(|row| task_resource(index, &def.title, row)))
        .collect())
}

pub async fn list_tasks(State(state): State<AppState>) -> Result<Json<Vec<Value>>, ApiError> {
    Ok(Json(tasks_with_ids(&state).await?))
}

pub async fn get_task(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<Value>, ApiError> {
    tasks_with_ids(&state).await?.into_iter().find(|task| task["id"] == id).map(Json).ok_or_else(ApiError::not_found)
}

#[derive(Debug, Deserialize)]
pub struct TaskBody {
    interval: i64,
    #[serde(default = "yes")]
    enabled: bool,
}

fn yes() -> bool {
    true
}

/// Changes a task's interval (minutes, at least 5) and whether it runs (the bible's "editable under System → Tasks").
pub async fn edit_task(State(state): State<AppState>, Path(id): Path<i64>, Json(body): Json<TaskBody>) -> Result<Json<Value>, ApiError> {
    if !(5..=60 * 24 * 365).contains(&body.interval) {
        return Err(ApiError::bad_request("a task's interval must be between 5 minutes and a year"));
    }
    let task = tasks_with_ids(&state).await?.into_iter().find(|task| task["id"] == id).ok_or_else(ApiError::not_found)?;
    let name = task["taskName"].as_str().unwrap_or_default().to_string();
    if !body.enabled && !OPTIONAL_TASKS.contains(&name.as_str()) {
        return Err(ApiError::bad_request(format!(
            "{} keeps Sonoko working and cannot be switched off",
            task["name"].as_str().unwrap_or(&name)
        )));
    }
    let next = format_time(state.jobs.next_run(&name, body.interval));
    state.store.edit_task(&name, body.interval, body.enabled, &next).await?;
    state.jobs.reschedule();
    get_task(State(state), Path(id)).await
}

// ── /system/backup ──────────────────────────────────────────────────────────

pub async fn list_backup_files(State(state): State<AppState>) -> Json<Vec<Value>> {
    let mut all = Vec::new();
    for kind in ["scheduled", "manual"] {
        let dir = backups_dir(&state).join(kind);
        for (name, modified) in list_backups(&dir, kind).await {
            let size = tokio::fs::metadata(dir.join(&name)).await.map(|meta| meta.len()).unwrap_or(0);
            let at = OffsetDateTime::from(modified);
            all.push(json!({
                "id": backup_id(kind, &name),
                "name": name,
                "path": format!("/backup/{kind}/{name}"),
                "type": kind,
                "size": size,
                "time": format_time(at),
            }));
        }
    }
    all.sort_by(|a, b| b["time"].as_str().cmp(&a["time"].as_str()));
    Json(all)
}

/// A stable ID for a backup file, from its kind and name.
fn backup_id(kind: &str, name: &str) -> i64 {
    let mut hash: u32 = 2_166_136_261;
    for byte in kind.bytes().chain(*b"/").chain(name.bytes()) {
        hash = (hash ^ u32::from(byte)).wrapping_mul(16_777_619);
    }
    i64::from(hash & 0x7fff_ffff)
}

pub async fn delete_backup(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<Value>, ApiError> {
    for kind in ["scheduled", "manual"] {
        let dir = backups_dir(&state).join(kind);
        for (name, _) in list_backups(&dir, kind).await {
            if backup_id(kind, &name) == id {
                tokio::fs::remove_file(dir.join(&name)).await.map_err(|error| ApiError::internal(error.to_string()))?;
                return Ok(Json(json!({})));
            }
        }
    }
    Err(ApiError::not_found())
}

fn database_path(state: &AppState) -> PathBuf {
    FsPath::new(&state.info.app_data).join("sonoko.db")
}

/// Checks a backup and stages it to replace the database at the next start. The UI then asks for a restart.
async fn stage_restore(state: &AppState, file: &FsPath) -> Result<Json<Value>, ApiError> {
    let version = sonoko_store::check_backup(file).await.map_err(|problem| ApiError::validation(vec![problem]))?;
    let staged = sonoko_store::staged_restore_path(&database_path(state));
    tokio::fs::copy(file, &staged).await.map_err(|error| ApiError::internal(format!("cannot stage the restore: {error}")))?;
    tracing::info!(file = %file.display(), schema = version, "a backup is staged; it replaces the database when Sonoko restarts");
    Ok(Json(json!({ "restartRequired": true, "schemaVersion": version })))
}

/// `POST /system/backup/restore/{id}`: restores one of the listed backups.
pub async fn restore_backup(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<Value>, ApiError> {
    for kind in ["scheduled", "manual"] {
        let dir = backups_dir(&state).join(kind);
        for (name, _) in list_backups(&dir, kind).await {
            if backup_id(kind, &name) == id {
                return stage_restore(&state, &dir.join(&name)).await;
            }
        }
    }
    Err(ApiError::not_found())
}

/// `POST /system/backup/restore/upload`: restores an uploaded backup (form field `restore`, a Sonoko `.db` file).
pub async fn restore_upload(State(state): State<AppState>, mut form: axum::extract::Multipart) -> Result<Json<Value>, ApiError> {
    while let Some(field) = form.next_field().await.map_err(|error| ApiError::bad_request(error.to_string()))? {
        if field.name() != Some("restore") {
            continue;
        }
        let bytes = field.bytes().await.map_err(|error| ApiError::bad_request(error.to_string()))?;
        let upload = backups_dir(&state).join(format!(".upload-{}.db", std::process::id()));
        tokio::fs::create_dir_all(backups_dir(&state)).await.map_err(|error| ApiError::internal(error.to_string()))?;
        tokio::fs::write(&upload, &bytes).await.map_err(|error| ApiError::internal(error.to_string()))?;
        let outcome = stage_restore(&state, &upload).await;
        let _ = tokio::fs::remove_file(&upload).await;
        return outcome;
    }
    Err(ApiError::bad_request("send the backup in the form field \"restore\""))
}

/// `POST /system/restart`: stops Sonoko cleanly and starts it again in the same process.
pub async fn restart(State(state): State<AppState>) -> Json<Value> {
    tracing::info!("restart requested");
    let control = state.control.clone();
    // Answer first, then restart.
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(200)).await;
        control.request_restart();
    });
    Json(json!({}))
}

/// `GET /backup/{kind}/{file}`: downloads a backup. Needs the session cookie (or the API key), like the pages.
pub async fn download_backup(
    State(state): State<AppState>,
    Path((kind, name)): Path<(String, String)>,
    request: axum::extract::Request,
) -> Response {
    if !crate::auth::has_session(&state, request.headers(), crate::auth::peer(&request)).await {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let known = matches!(kind.as_str(), "scheduled" | "manual")
        && list_backups(&backups_dir(&state).join(&kind), &kind).await.iter().any(|(file, _)| *file == name);
    if !known {
        return StatusCode::NOT_FOUND.into_response();
    }
    match tokio::fs::read(backups_dir(&state).join(&kind).join(&name)).await {
        Ok(bytes) => (
            [
                (header::CONTENT_TYPE, "application/vnd.sqlite3".to_string()),
                (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{name}\"")),
            ],
            Body::from(bytes),
        )
            .into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_spans_read_like_dotnet() {
        assert_eq!(time_span(0), "00:00:00.0000000");
        assert_eq!(time_span(3_723_456), "01:02:03.4560000");
    }

    #[test]
    fn backup_ids_are_stable_and_differ_by_kind() {
        assert_eq!(backup_id("manual", "a.db"), backup_id("manual", "a.db"));
        assert_ne!(backup_id("manual", "a.db"), backup_id("scheduled", "a.db"));
    }
}
