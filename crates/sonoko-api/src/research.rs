//! Re-search on delete (bible, "Automatic grabbing", optional and off by default): when Shoko reports that a
//! monitored episode's last file is gone, the episode is searched again. Episode status refreshes record the episodes
//! that lose their last file; this job, every 5 minutes, searches those still without one after a 10-minute grace
//! (so a file Shoko is only replacing or moving does not set off a search).

use std::time::Duration;

use serde_json::json;
use sonoko_jobs::{JobError, JobResult, NewJob};

use crate::AppState;

/// How long an episode must stay without a file before it is searched.
const GRACE: Duration = Duration::from_secs(10 * 60);

pub async fn run(state: &AppState) -> JobResult {
    let retry = |error: &dyn std::fmt::Display| JobError::Retry(error.to_string());
    let section = crate::app::read_section(state, "indexer").await.map_err(|error| JobError::Fail(error.message()))?;
    let enabled = section["researchOnDelete"].as_bool().unwrap_or(false);
    let before = jiff::Timestamp::now()
        .checked_sub(jiff::SignedDuration::try_from(GRACE).unwrap_or_default())
        .map(|at| at.to_string())
        .unwrap_or_default();
    // With the switch off, nothing is kept for later.
    let lost = state.store.lost_episodes(if enabled { &before } else { "9999" }).await.map_err(|error| retry(&error))?;
    let handled: Vec<i64> = lost.iter().map(|(eid, ..)| *eid).collect();
    let wanted: Vec<i64> =
        lost.iter().filter(|(_, _, monitored, status)| enabled && *monitored && status == "missing").map(|(eid, ..)| *eid).collect();
    state.store.forget_lost(&handled).await.map_err(|error| retry(&error))?;
    if !enabled {
        return Ok("Re-search on delete is off (Settings > Indexers > Options)".into());
    }
    if wanted.is_empty() {
        return Ok("No monitored episode lost its file".into());
    }
    for eid in &wanted {
        crate::grab::history(
            state,
            "fileDeleted",
            state.store.franchise_of_episode(*eid).await.ok().flatten(),
            &[*eid],
            json!({ "eids": [eid], "searchAgain": true }),
        )
        .await;
    }
    state
        .jobs
        .enqueue(NewJob::new("EpisodeSearch").payload(json!({ "episodeIds": wanted, "trigger": "researchOnDelete" })))
        .await
        .map_err(|error| retry(&error))?;
    Ok(format!("{} episode(s) lost their file: searching again", wanted.len()))
}

pub fn register(state: &AppState) {
    let job_state = state.clone();
    state.jobs.register("DeletedEpisodeSearch", sonoko_jobs::Lane::Engine, move |_| {
        let state = job_state.clone();
        async move { run(&state).await }
    });
}

pub fn task() -> sonoko_jobs::TaskDef {
    sonoko_jobs::TaskDef {
        name: "DeletedEpisodeSearch".into(),
        title: "Re-search Deleted Episodes".into(),
        interval: Duration::from_secs(5 * 60),
        first_run: sonoko_jobs::FirstRun::After(Duration::from_secs(150)),
        enabled: true,
    }
}
