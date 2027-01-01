//! Activity > Timings (docs/app-notes.md, "Timings"): how long recent downloads took from their release to Shoko
//! knowing them, step by step, and the settings that add a wait.
//!
//! - `GET /timings`: the newest identified downloads with the time each step took, and each step's median.
//! - `GET /timings/waits`: the settings, in Sonoko and Jellyfin, that make episodes wait.

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::State;
use jiff::Timestamp;
use serde::Serialize;
use serde_json::{Value, json};
use sonoko_decision::language::AudioRule;
use sonoko_store::GrabRow;

use crate::releases::{Kept, kind_of, library_rule, parse_time};
use crate::{ApiError, AppState};

/// How many identified downloads are looked at.
const LOOKED_AT: i64 = 200;
/// A download of something released longer ago than this was not waiting for it: it is left out.
const FRESH_DAYS: i64 = 7;

/// The steps, in order.
const STEPS: [&str; 5] = ["publish", "grab", "download", "handoff", "identify"];

/// One step's time, in seconds.
#[derive(Debug, Clone, PartialEq, Serialize)]
struct Step {
    key: &'static str,
    seconds: i64,
}

/// A download's times, as far as they are known.
#[derive(Debug, Clone, Copy, Default)]
struct Moments {
    released: Option<Timestamp>,
    published: Option<Timestamp>,
    grabbed: Option<Timestamp>,
    finished: Option<Timestamp>,
    placed: Option<Timestamp>,
    verified: Option<Timestamp>,
}

impl Moments {
    /// Where its wait starts: its release, or the moment it was put up or grabbed when that came first (a release
    /// ahead of its announced time).
    fn start(&self) -> Option<Timestamp> {
        [self.released, self.published, self.grabbed].into_iter().flatten().min()
    }

    /// The steps with both ends known. Without a finish time (downloads from before it was kept), the download step
    /// runs to the hand-off.
    fn steps(&self) -> Vec<Step> {
        let seconds = |from: Option<Timestamp>, to: Option<Timestamp>| Some(to?.as_second() - from?.as_second());
        let start = self.start();
        let mut steps = Vec::new();
        let mut add = |key, time: Option<i64>| {
            if let Some(seconds) = time.filter(|seconds| *seconds >= 0) {
                steps.push(Step { key, seconds });
            }
        };
        if self.released.is_some() {
            add("publish", seconds(self.released, self.published));
        }
        if start != self.grabbed {
            add("grab", seconds(self.published.or(self.released), self.grabbed));
        }
        add("download", seconds(self.grabbed, self.finished.or(self.placed)));
        add("handoff", seconds(self.finished, self.placed));
        add("identify", seconds(self.placed, self.verified));
        steps
    }

    /// Grabbed while it was new, or with nothing saying it was not.
    fn fresh(&self) -> bool {
        match (self.start(), self.grabbed) {
            (Some(start), Some(grabbed)) => grabbed.as_second() - start.as_second() <= FRESH_DAYS * 86_400,
            _ => false,
        }
    }
}

fn median(mut values: Vec<i64>) -> Option<i64> {
    values.sort_unstable();
    let middle = values.len() / 2;
    match values.len() {
        0 => None,
        length if length % 2 == 1 => Some(values[middle]),
        _ => Some((values[middle - 1] + values[middle]) / 2),
    }
}

fn moments(grab: &GrabRow, released: Option<Timestamp>) -> Moments {
    let time = |text: &Option<String>| text.as_deref().and_then(parse_time);
    Moments {
        released,
        published: time(&grab.published_at),
        grabbed: time(&grab.grabbed_at),
        finished: time(&grab.finished_at),
        placed: time(&grab.placed_at),
        verified: time(&grab.verified_at),
    }
}

pub async fn list(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let kept = Kept::load(&state).await?;
    let library_rule = library_rule(&state).await?;
    let franchises: BTreeMap<i64, _> = state.store.franchises().await?.into_iter().map(|row| (row.id, row)).collect();
    let episodes_by_id: BTreeMap<i64, _> =
        state.store.catalog_episodes().await?.into_iter().map(|episode| (episode.eid, episode)).collect();
    let mut titles: BTreeMap<i64, String> = BTreeMap::new();
    for (aid, title) in state.store.entry_titles().await? {
        titles.entry(aid).or_insert(title);
    }
    let mut downloads = Vec::new();
    let mut by_step: BTreeMap<&str, Vec<i64>> = BTreeMap::new();
    let mut totals = Vec::new();
    for grab in state.store.identified_grabs(LOOKED_AT).await? {
        let franchise = grab.franchise_id.and_then(|id| franchises.get(&id));
        let rule = franchise.and_then(|row| row.audio_language.as_deref()).map(AudioRule::parse).unwrap_or(library_rule);
        // A batch waits for its last episode.
        let released = grab.eids.iter().filter_map(|eid| kept.at(rule, *eid)).max();
        let moments = moments(&grab, released);
        if !moments.fresh() {
            continue;
        }
        let steps = moments.steps();
        for step in &steps {
            by_step.entry(step.key).or_default().push(step.seconds);
        }
        let total = moments.verified.zip(moments.start()).map(|(end, start)| end.as_second() - start.as_second());
        totals.extend(total);
        let mut episodes: Vec<(i64, i64)> =
            grab.eids.iter().filter_map(|eid| episodes_by_id.get(eid)).map(|episode| (episode.ep_type, episode.ep_number)).collect();
        episodes.sort_unstable();
        // The anime, not the franchise: several anime of one franchise have an episode of each number.
        let entry = grab.eids.iter().find_map(|eid| titles.get(&episodes_by_id.get(eid)?.aid));
        downloads.push(json!({
            "id": grab.id,
            "seriesId": grab.franchise_id,
            "seriesTitle": franchise.map(|row| row.title_override.clone().unwrap_or_else(|| row.title.clone())),
            "entryTitle": entry,
            "episodeNumbers": episodes.iter().map(|(_, number)| number).collect::<Vec<_>>(),
            "releaseTitle": grab.release_title,
            "protocol": grab.protocol,
            // What the release time is of: the dub, or the subbed release. None: no time is known for it.
            "releaseKind": released.is_some().then(|| kind_of(rule)),
            "start": moments.start().map(crate::releases::text),
            "verified": grab.verified_at,
            "steps": steps,
            "total": total,
        }));
    }
    let medians: Vec<Value> = STEPS
        .iter()
        .filter_map(|key| {
            let times = by_step.remove(key)?;
            let count = times.len();
            Some(json!({ "key": key, "seconds": median(times)?, "count": count }))
        })
        .collect();
    Ok(Json(json!({ "downloads": downloads, "medians": medians, "total": median(totals) })))
}

/// A setting that makes episodes wait: what it is, for how long when that is known, and where it is set.
fn wait(key: &str, value: Option<i64>, link: Option<&str>) -> Value {
    json!({ "key": key, "value": value, "link": link })
}

pub async fn waits(State(state): State<AppState>) -> Result<Json<Vec<Value>>, ApiError> {
    let mut found = Vec::new();
    let indexer = crate::app::read_section(&state, "indexer").await?;
    let interval = indexer["rssSyncInterval"].as_i64().unwrap_or(15);
    if !indexer["enableRss"].as_bool().unwrap_or(false) || interval == 0 {
        found.push(wait("rssOff", None, Some("/settings/indexers")));
    } else if interval > 5 {
        found.push(wait("rssInterval", Some(interval), Some("/settings/indexers")));
    }
    let delay = crate::profiles::longest_delay(&state).await?;
    if delay > 0 {
        found.push(wait("delayProfile", Some(delay), Some("/settings/profiles")));
    }
    let handoff = crate::app::read_section(&state, "handoff").await?;
    if handoff["torrentTransfer"].as_str() == Some("seedThenMove") {
        found.push(wait("seedThenMove", None, Some("/settings/downloadclients")));
    }
    let library_rule = library_rule(&state).await?;
    let english = library_rule == AudioRule::English
        || state
            .store
            .franchises()
            .await?
            .iter()
            .any(|row| row.audio_language.as_deref().map(AudioRule::parse) == Some(AudioRule::English));
    if english && crate::schedule::client(&state).await?.is_none() {
        found.push(wait("dubTimes", None, Some("/settings/general")));
    }
    if let Ok(Some(jellyfin)) = crate::jellyfin::stored_client(&state).await {
        let (link, delay) = tokio::join!(jellyfin.shokofin_signalr(), jellyfin.library_monitor_delay());
        if link.is_ok_and(|status| !crate::jellyfin::link_connected(&status)) {
            found.push(wait("shokofinLink", None, None));
        }
        if let Some(delay) = delay.ok().flatten().filter(|delay| *delay >= 30) {
            found.push(wait("jellyfinDelay", Some(delay), None));
        }
    }
    Ok(Json(found))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(minutes: i64) -> Option<Timestamp> {
        Some(Timestamp::from_second(1_800_000_000 + minutes * 60).unwrap())
    }

    fn keys(moments: &Moments) -> Vec<(&'static str, i64)> {
        moments.steps().iter().map(|step| (step.key, step.seconds / 60)).collect()
    }

    #[test]
    fn each_step_runs_from_the_last_known_moment() {
        let all = Moments { released: at(0), published: at(20), grabbed: at(27), finished: at(31), placed: at(32), verified: at(40) };
        assert_eq!(keys(&all), [("publish", 20), ("grab", 7), ("download", 4), ("handoff", 1), ("identify", 8)]);
        // Published before its scheduled time: the wait starts at the publication, with no step below zero.
        let early = Moments { published: at(-5), ..all };
        assert_eq!((early.start(), keys(&early)[0]), (at(-5), ("grab", 32)));
        // Taken before its announced time: nothing below zero.
        let ahead = Moments { released: at(60), published: None, ..all };
        assert_eq!((ahead.start(), keys(&ahead)), (at(27), vec![("download", 4), ("handoff", 1), ("identify", 8)]));
        // From before finish and publication times were kept.
        let old = Moments { released: None, published: None, finished: None, ..all };
        assert_eq!(keys(&old), [("download", 5), ("identify", 8)]);
        // Something old, searched for now, was not waiting.
        assert!(all.fresh() && old.fresh());
        assert!(!Moments { released: at(-60 * 24 * 30), published: None, ..all }.fresh());
    }

    #[test]
    fn medians() {
        assert_eq!((median(vec![]), median(vec![5, 1, 9]), median(vec![4, 2])), (None, Some(5), Some(3)));
    }
}
