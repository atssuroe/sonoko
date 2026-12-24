//! RSS sync (bible, "Automatic grabbing", optional and off by default): every `rssSyncInterval` minutes, the newest
//! releases of each RSS-enabled indexer are pulled through Prowlarr (a search with no query, which Prowlarr answers
//! with each indexer's latest releases), and those of each enabled torrent RSS feed (`feeds.rs`), and decided on like
//! any automatic search. Releases for monitored episodes of entries that are airing are grabbed: missing episodes, and
//! upgrades the profile allows.

use std::collections::{BTreeSet, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sonoko_decision::decide::{Rejection, RejectionType, decide_all, sort_best};
use sonoko_jobs::{JobError, JobResult};
use sonoko_prowlarr::SearchQuery;

use crate::search::{Loaded, Purpose};
use crate::{ApiError, AppState};

/// When the last sync ran, so the task (every 5 min) syncs only every `rssSyncInterval`.
#[derive(Clone, Default)]
pub struct RssState {
    last: Arc<Mutex<Option<Instant>>>,
}

/// How far back an entry's latest aired episode may be for the entry to count as airing.
const AIRING_DAYS: i64 = 30;

/// Monitored episodes of entries that are airing: an entry with an unaired regular episode, or one aired in the
/// last 30 days. Episodes with a file stay in, for upgrades; the decision engine judges those.
pub(crate) fn airing_wanted(loaded: &Loaded) -> HashSet<i64> {
    let since = jiff::Timestamp::now()
        .checked_sub(jiff::SignedDuration::from_hours(AIRING_DAYS * 24))
        .map(|at| at.to_string()[..10].to_string())
        .unwrap_or_default();
    let airing: BTreeSet<(i64, i64)> = loaded
        .episodes
        .values()
        .filter(|episode| episode.ep_type == 1)
        .filter(|episode| episode.status == "unaired" || episode.air_date.as_deref().is_some_and(|date| date >= since.as_str()))
        .map(|episode| (episode.franchise_id, episode.aid))
        .collect();
    loaded
        .episodes
        .values()
        .filter(|episode| airing.contains(&(episode.franchise_id, episode.aid)))
        .filter(|episode| episode.monitored && episode.ep_type <= 2 && matches!(episode.status.as_str(), "missing" | "have"))
        .filter(|episode| loaded.franchises.get(&episode.franchise_id).is_some_and(|franchise| franchise.monitored))
        .map(|episode| episode.eid)
        .collect()
}

/// One RSS sync. `forced` (run from the UI) ignores the interval, not the switch.
pub async fn sync(state: &AppState, forced: bool) -> JobResult {
    let fail = |error: ApiError| JobError::Fail(error.message());
    let section = crate::app::read_section(state, "indexer").await.map_err(fail)?;
    if !section["enableRss"].as_bool().unwrap_or(false) {
        return Ok("RSS sync is off (Settings > Indexers > Options)".into());
    }
    let interval = section["rssSyncInterval"].as_u64().unwrap_or(15);
    if interval == 0 {
        return Ok("RSS sync is off: its interval is 0".into());
    }
    {
        let mut last = state.rss.last.lock().expect("rss lock");
        if !forced && last.is_some_and(|at| at.elapsed() < Duration::from_secs(interval * 60).saturating_sub(Duration::from_secs(30))) {
            return Ok("Not due yet".into());
        }
        *last = Some(Instant::now());
    }
    let (indexer_ids, priorities, categories) = crate::search::indexers(state, Purpose::Rss).await.map_err(fail)?;
    // Sonoko: torrent RSS feeds are read beside Prowlarr's RSS indexers.
    let (mut releases, mut unread, feed_count) = crate::feeds::read_all(state).await.map_err(fail)?;
    if indexer_ids.is_empty() && feed_count == 0 {
        return Ok("No indexer has RSS on and no torrent RSS feed is enabled (Settings > Indexers)".into());
    }
    let sources = feed_count + usize::from(!indexer_ids.is_empty());
    if !indexer_ids.is_empty() {
        let query = SearchQuery { query: String::new(), indexer_ids, categories };
        match crate::search::prowlarr(state).await {
            Ok(prowlarr) => match prowlarr.search(&query).await {
                Ok(candidates) => {
                    releases.extend(candidates.into_iter().map(|candidate| crate::search::release_info(candidate, &priorities)));
                }
                Err(error) => unread.push(format!("Prowlarr's feed: {error}")),
            },
            Err(error) => unread.push(error.message()),
        }
    }
    if unread.len() == sources {
        return Err(JobError::Retry(unread.join("; ")));
    }
    let mut loaded = crate::search::load(state, true).await.map_err(fail)?;
    let wanted = airing_wanted(&loaded);
    let found = releases.len();
    let mut decisions = decide_all(&loaded.context, releases);
    for decision in &mut decisions {
        let touches = decision.mapping.as_ref().is_some_and(|mapping| mapping.eids.iter().any(|eid| wanted.contains(eid)));
        if decision.mapping.as_ref().is_some_and(|mapping| !mapping.eids.is_empty()) && !touches {
            decision.rejections.push(Rejection {
                code: "notAiring",
                reason: "Not a monitored episode of an entry that is airing (RSS sync takes those only)".into(),
                kind: RejectionType::Permanent,
            });
        }
    }
    crate::search::check_audio(state, &loaded, &mut decisions).await;
    crate::search::learn_dub_groups(state, &mut loaded, &mut decisions).await;
    sort_best(&loaded.context, &mut decisions);
    state.releases.remember(&decisions);
    let (grabbed, failures, accepted) = crate::search::grab_best(state, &decisions, &wanted, "rss").await;
    let mut message = format!("RSS: {found} release(s), {accepted} accepted");
    if !grabbed.is_empty() {
        message.push_str(&format!(", grabbed {}", grabbed.iter().map(|title| format!("'{title}'")).collect::<Vec<_>>().join(", ")));
    }
    if !failures.is_empty() {
        message.push_str(&format!(". Not grabbed: {}", failures.join("; ")));
    }
    if !unread.is_empty() {
        message.push_str(&format!(". Not read: {}", unread.join("; ")));
    }
    Ok(message)
}

/// Registers the job and its task (every 5 minutes; the sync itself keeps to `rssSyncInterval`).
pub fn register(state: &AppState) {
    let job_state = state.clone();
    state.jobs.register("RssSync", sonoko_jobs::Lane::Indexer, move |context: sonoko_jobs::JobContext| {
        let state = job_state.clone();
        async move { sync(&state, context.trigger == "manual").await }
    });
}

pub fn task() -> sonoko_jobs::TaskDef {
    sonoko_jobs::TaskDef {
        name: "RssSync".into(),
        title: "RSS Sync".into(),
        interval: Duration::from_secs(5 * 60),
        first_run: sonoko_jobs::FirstRun::After(Duration::from_secs(120)),
        enabled: true,
    }
}
