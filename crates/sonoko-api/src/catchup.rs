//! "Search All Missing": a catch-up run through every monitored missing episode, never searched first, then searched
//! longest ago. It runs as a chain of small `MissingCatchup` jobs, each searching one entry (when several of its
//! episodes are due, so batches are found) or one episode, then queueing the next step after a pause. Other searches
//! and RSS sync are never stuck behind it, and a step waits while another search job is queued or running. It needs
//! something to search with: an enabled Prowlarr indexer with automatic search on, or Anime Tosho turned on for
//! automatic searches.

use std::time::Duration;

use axum::Json;
use axum::extract::State;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sonoko_jobs::{JobContext, JobError, JobResult, NewJob};

use crate::search::Scope;
use crate::{ApiError, AppState};

/// The job, its dedupe key, and the settings section holding the run.
pub const KIND: &str = "MissingCatchup";
const DEDUPE: &str = "catchup";
const SECTION: &str = "catchup";
/// Search jobs a step waits for.
const OTHER_SEARCHES: [&str; 5] = ["EpisodeSearch", "SeasonSearch", "SeriesSearch", "MissingEpisodeSearch", "RssSync"];

/// The run, kept between steps.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Run {
    started_at: String,
    total: i64,
    searched: i64,
    grabbed: i64,
    finished_at: Option<String>,
    stopped: bool,
    last: Option<String>,
}

async fn read_run(state: &AppState) -> Result<Option<Run>, ApiError> {
    Ok(state.store.setting(SECTION).await?.and_then(|text| serde_json::from_str(&text).ok()))
}

async fn write_run(state: &AppState, run: &Run) -> Result<(), ApiError> {
    state.store.set_setting(SECTION, &serde_json::to_string(run).expect("a run serializes")).await?;
    Ok(())
}

/// Whether a catch-up can search anything: `Err` says why not.
pub async fn available(state: &AppState) -> Result<(), String> {
    let section = crate::app::read_section(state, "indexer").await.map_err(|error| error.message())?;
    if section["animeToshoEnabled"].as_bool().unwrap_or(false) && section["animeToshoAutomatic"].as_bool().unwrap_or(false) {
        return Ok(());
    }
    let configured = state.store.prowlarr_config().await.ok().flatten().is_some_and(|row| !row.url.trim().is_empty());
    if configured {
        for indexer in state.store.prowlarr_indexers().await.map_err(|error| error.to_string())? {
            let setting = state.store.indexer_setting(indexer.id).await.map_err(|error| error.to_string())?;
            if indexer.enabled && setting.enable_automatic_search {
                return Ok(());
            }
        }
    }
    Err("Search All Missing needs automatic search on for at least one Prowlarr indexer (Settings > Indexers), or Anime Tosho turned on with its Automatic Search switch".into())
}

fn pause(section: &Value) -> Duration {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let seconds = section["catchupPause"].as_f64().unwrap_or(30.0).clamp(5.0, 3600.0) as u64;
    Duration::from_secs(seconds)
}

async fn next_step(state: &AppState, delay: Duration) {
    let job = NewJob::new(KIND).dedupe(DEDUPE).delay(delay);
    if let Err(error) = state.jobs.enqueue(job).await {
        tracing::warn!(%error, "could not queue the next catch-up step");
    }
}

/// Starts a run (from the command): checked, counted, and recorded; the job queued by the command is its first step.
pub async fn begin(state: &AppState) -> Result<(), ApiError> {
    available(state).await.map_err(ApiError::bad_request)?;
    if let Some(run) = read_run(state).await?
        && run.finished_at.is_none()
        && !run.stopped
    {
        return Err(ApiError::bad_request("Search All Missing is already running: stop it first to start again"));
    }
    let started_at = sonoko_store::now();
    let total = state.store.catchup_remaining(&started_at).await?;
    write_run(state, &Run { started_at, total, ..Run::default() }).await
}

/// One step.
async fn step(state: &AppState) -> JobResult {
    let fail = |error: ApiError| JobError::Retry(error.message());
    let Some(mut run) = read_run(state).await.map_err(fail)? else { return Ok("No catch-up is running".into()) };
    if run.stopped || run.finished_at.is_some() {
        return Ok("Search All Missing was stopped".into());
    }
    if let Err(reason) = available(state).await {
        run.stopped = true;
        run.last = Some(reason.clone());
        write_run(state, &run).await.map_err(fail)?;
        return Ok(format!("Stopped: {reason}"));
    }
    let section = crate::app::read_section(state, "indexer").await.map_err(fail)?;
    let pause = pause(&section);
    // Searches you start, RSS sync and the daily sweep go first.
    if state.store.busy_jobs(&OTHER_SEARCHES).await.map_err(|error| JobError::Retry(error.to_string()))? > 0 {
        next_step(state, pause).await;
        return Ok("Waiting for another search to finish".into());
    }
    let Some((franchise_id, aid, eid)) =
        state.store.catchup_next(&run.started_at).await.map_err(|error| JobError::Retry(error.to_string()))?
    else {
        run.finished_at = Some(sonoko_store::now());
        write_run(state, &run).await.map_err(fail)?;
        return Ok(format!("Search All Missing finished: searched {} episode(s), grabbed {}", run.searched, run.grabbed));
    };
    let entry = state.store.catchup_entry(&run.started_at, franchise_id, aid).await.map_err(|error| JobError::Retry(error.to_string()))?;
    let (scope, eids) = if entry.len() > 1 { (Scope::Entry { franchise_id, aid }, entry) } else { (Scope::Episodes(vec![eid]), vec![eid]) };
    let before = state.store.recent_grabs(1).await.ok().and_then(|grabs| grabs.first().map(|grab| grab.id)).unwrap_or(0);
    let outcome = match crate::search::run_automatic(state, scope, false).await {
        Ok(message) => message,
        Err(JobError::Fail(message) | JobError::Retry(message)) => message,
    };
    // Searched, whatever the outcome, so a step that fails cannot come back to the same episodes.
    state.store.mark_searched(&eids).await.map_err(|error| JobError::Retry(error.to_string()))?;
    let grabbed = state.store.recent_grabs(50).await.map(|grabs| grabs.iter().filter(|grab| grab.id > before).count()).unwrap_or(0);
    run.searched += i64::try_from(eids.len()).unwrap_or(0);
    run.grabbed += i64::try_from(grabbed).unwrap_or(0);
    run.last = Some(outcome.clone());
    write_run(state, &run).await.map_err(fail)?;
    next_step(state, pause).await;
    let remaining = state.store.catchup_remaining(&run.started_at).await.unwrap_or(0);
    Ok(format!("Search All Missing: {} searched, {remaining} to go. {outcome}", run.searched))
}

/// Registers the step job.
pub fn register(state: &AppState) {
    let job_state = state.clone();
    state.jobs.register(KIND, sonoko_jobs::Lane::Indexer, move |_: JobContext| {
        let state = job_state.clone();
        async move { step(&state).await }
    });
}

/// `GET /api/v3/catchup`: whether Search All Missing can run, and the current or last run.
pub async fn status(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let run = read_run(&state).await?;
    let running = run.as_ref().is_some_and(|run| run.finished_at.is_none() && !run.stopped);
    let remaining = match &run {
        Some(run) if running => state.store.catchup_remaining(&run.started_at).await?,
        _ => 0,
    };
    let reason = available(&state).await.err();
    Ok(Json(json!({
        "available": reason.is_none(),
        "reason": reason,
        "running": running,
        "remaining": remaining,
        "run": run,
    })))
}

/// `DELETE /api/v3/catchup`: stops the run; the step already queued ends at once.
pub async fn stop(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    if let Some(mut run) = read_run(&state).await?
        && run.finished_at.is_none()
        && !run.stopped
    {
        run.stopped = true;
        run.last = Some("Stopped by hand".into());
        write_run(&state, &run).await?;
    }
    status(State(state)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pause_is_the_setting_kept_within_bounds() {
        assert_eq!(pause(&json!({ "catchupPause": 90 })), Duration::from_secs(90));
        assert_eq!(pause(&json!({})), Duration::from_secs(30), "the default");
        assert_eq!(pause(&json!({ "catchupPause": 1 })), Duration::from_secs(5), "at least 5 s");
        assert_eq!(pause(&json!({ "catchupPause": 99999 })), Duration::from_secs(3600), "at most an hour");
    }
}
