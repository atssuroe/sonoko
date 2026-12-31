//! When each episode is released, for the audience its franchise's audio rule names (docs/app-notes.md, "Release
//! times"): the English dub's time for franchises that want English audio, the subbed release's for the others. The
//! calendar reads the times for its range; the `RefreshReleaseTimes` task keeps them in the store, where RSS sync, the
//! clients' priorities and Activity > Timings read them.
//!
//! - Dub times come from AnimeSchedule.net's dub timetable. An episode without one has no dub time: the Japanese date
//!   is never given in its place.
//! - Subbed times come from the source Settings > General names: Shoko's airing calendar or AnimeSchedule.net.

use std::collections::{HashMap, HashSet};
use std::str::FromStr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use jiff::{Span, Timestamp, ToSpan};
use sonoko_animeschedule::AirType;
use sonoko_decision::language::AudioRule;
use sonoko_jobs::{JobError, JobResult, Lane, TaskDef};

use crate::schedule;
use crate::{ApiError, AppState};

/// AniDB IDs looked up on AnimeSchedule per read (18 to a lookup).
const LOOKUPS_PER_REQUEST: usize = 90;
/// How long "AnimeSchedule has no such anime" is believed.
const UNLINKED_FOR_DAYS: i64 = 7;
/// How often the kept times are read again, and how far they reach. The first read goes further back, so a dub that
/// is under way counts from its first day.
const REFRESH_EVERY: Duration = Duration::from_secs(3 * 60 * 60);
const DAYS_BACK: i64 = 7;
const FIRST_DAYS_BACK: i64 = 35;
const DAYS_AHEAD: i64 = 14;

/// An episode's release as one source has it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Release {
    pub at: Timestamp,
    pub time_known: bool,
    pub source: &'static str,
}

pub(crate) fn parse_time(text: &str) -> Option<Timestamp> {
    Timestamp::from_str(text.trim()).ok()
}

/// The ISO weeks `(year, week)` a range touches.
fn iso_weeks(start: Timestamp, end: Timestamp) -> Vec<(i32, u32)> {
    let utc = jiff::tz::TimeZone::UTC;
    let mut day = start.to_zoned(utc.clone()).date();
    let last = end.to_zoned(utc).date();
    let mut weeks = Vec::new();
    while day <= last {
        let week = day.iso_week_date();
        let key = (i32::from(week.year()), week.week() as u32);
        if !weeks.contains(&key) {
            weeks.push(key);
        }
        match day.checked_add(1.day()) {
            Ok(next) => day = next,
            Err(_) => break,
        }
    }
    weeks
}

/// One franchise's episodes and how its dates are chosen.
pub(crate) struct FranchiseEpisodes {
    pub dub: bool,
    pub episodes: Vec<sonoko_store::EpisodeView>,
}

/// Release times in a range, by episode.
#[derive(Debug, Default)]
pub(crate) struct Times {
    pub sub: HashMap<i64, Release>,
    pub dub: HashMap<i64, Release>,
    /// Whether each kind's timetables were read in full, so an episode missing from them has no release there.
    pub sub_known: bool,
    pub dub_known: bool,
}

/// Reads the release times of these franchises' regular episodes between two times.
pub(crate) async fn read(state: &AppState, shown: &[FranchiseEpisodes], start: Timestamp, end: Timestamp) -> Result<Times, ApiError> {
    // Regular episodes by (anime, number), for the timetables.
    let mut by_number: HashMap<(i64, i64), i64> = HashMap::new();
    for franchise in shown {
        for episode in franchise.episodes.iter().filter(|episode| episode.ep_type == 1) {
            by_number.insert((episode.aid, episode.ep_number), episode.eid);
        }
    }
    let dub_anime: HashSet<i64> = shown.iter().filter(|f| f.dub).flat_map(|f| f.episodes.iter().map(|e| e.aid)).collect();
    let sub_anime: HashSet<i64> = shown.iter().filter(|f| !f.dub).flat_map(|f| f.episodes.iter().map(|e| e.aid)).collect();

    let schedule_section = crate::app::read_section(state, "schedule").await?;
    let sub_from_schedule = schedule_section["subSchedule"].as_str() == Some("animeschedule");

    // Subbed times from Shoko's airing calendar.
    let mut sub_times: HashMap<i64, Release> = HashMap::new();
    let mut sub_known = false;
    if !sub_from_schedule
        && !sub_anime.is_empty()
        && let Some(shoko) = state.shoko.client()
    {
        match shoko.airing_calendar(&start.to_string(), &end.to_string()).await {
            Ok(days) => {
                sub_known = true;
                for lead in days.iter().flat_map(|day| day.episodes.iter().map(|episode| &episode.lead)) {
                    let (Some(eid), Some(at)) = (lead.airing.ids.anidb_episode, parse_time(&lead.time)) else { continue };
                    if lead.is_all_day || lead.airing.is_date_only {
                        continue;
                    }
                    let release = Release { at, time_known: true, source: "shoko" };
                    // The first airing of the episode in the range.
                    sub_times.entry(eid).and_modify(|have| have.at = have.at.min(at)).or_insert(release);
                }
            }
            Err(error) => tracing::warn!(%error, "could not read Shoko's airing calendar; the calendar shows AniDB dates"),
        }
    }

    // Dubbed (and, when chosen, subbed) times from AnimeSchedule.
    let mut dub_times: HashMap<i64, Release> = HashMap::new();
    let mut dub_known = false;
    let want_dub = !dub_anime.is_empty();
    let want_sub = sub_from_schedule && !sub_anime.is_empty();
    if want_dub || want_sub {
        match schedule::client(state).await? {
            None => tracing::debug!("no AnimeSchedule token; the calendar shows AniDB dates"),
            Some(client) => {
                let wanted: HashSet<i64> = if want_sub { dub_anime.union(&sub_anime).copied().collect() } else { dub_anime.clone() };
                let routes = match link_anime(state, &client, &wanted, start, end).await {
                    Ok(routes) => routes,
                    Err(error) => {
                        tracing::warn!(error = %error.message(), "could not look anime up on AnimeSchedule.net");
                        state.store.schedule_links().await?.into_iter().filter_map(|(aid, (route, _))| Some((route?, aid))).collect()
                    }
                };
                let mut kinds = Vec::new();
                if want_dub {
                    kinds.push(AirType::Dub);
                }
                if want_sub {
                    kinds.push(AirType::Sub);
                }
                for air_type in kinds {
                    let mut complete = true;
                    for (year, number) in iso_weeks(start, end) {
                        match schedule::week(state, &client, air_type, year, number).await {
                            Ok(entries) => {
                                for entry in entries.iter() {
                                    let (Some(aid), Some(at)) = (routes.get(&entry.route), parse_time(&entry.episode_date)) else {
                                        continue;
                                    };
                                    // Each anime by the release its franchise follows, and no other.
                                    if !(if air_type == AirType::Dub { &dub_anime } else { &sub_anime }).contains(aid) {
                                        continue;
                                    }
                                    let release = Release { at, time_known: true, source: "animeschedule" };
                                    for number in entry.episode_numbers() {
                                        if let Some(eid) = by_number.get(&(*aid, number)) {
                                            let times = if air_type == AirType::Dub { &mut dub_times } else { &mut sub_times };
                                            times.insert(*eid, release);
                                        }
                                    }
                                }
                            }
                            Err(error) => {
                                complete = false;
                                tracing::warn!(error = %error.message(), "could not read an AnimeSchedule.net timetable");
                            }
                        }
                    }
                    if air_type == AirType::Dub {
                        dub_known = complete;
                    } else {
                        sub_known = complete;
                    }
                }
            }
        }
    }
    Ok(Times { sub: sub_times, dub: dub_times, sub_known, dub_known })
}

/// AnimeSchedule's routes for the anime that air around the range, as `route -> aid`: the ones already linked, and
/// the rest looked up by AniDB ID (a few batches per request; the others on the next).
async fn link_anime(
    state: &AppState,
    client: &sonoko_animeschedule::AnimeScheduleClient,
    wanted: &HashSet<i64>,
    start: Timestamp,
    end: Timestamp,
) -> Result<HashMap<String, i64>, ApiError> {
    let facts = state.store.anime_facts().await?;
    let utc = jiff::tz::TimeZone::UTC;
    let first = (start - Span::new().hours(60 * 24)).to_zoned(utc.clone()).date().to_string();
    let last = (end + Span::new().hours(30 * 24)).to_zoned(utc.clone()).date().to_string();
    // Anime that may air in the range: started before its end (or with no date) and not finished well before it.
    let airing: Vec<i64> = wanted
        .iter()
        .copied()
        .filter(|aid| {
            let Some(anime) = facts.get(aid) else { return true };
            let started = anime.start_date.as_deref().is_none_or(|date| date <= last.as_str());
            let running = anime.end_date.as_deref().is_none_or(|date| date >= first.as_str());
            started && running
        })
        .collect();
    let links = state.store.schedule_links().await?;
    let stale = (Timestamp::now() - Span::new().hours(UNLINKED_FOR_DAYS * 24)).to_string();
    let mut unknown: Vec<i64> = airing
        .iter()
        .copied()
        .filter(|aid| match links.get(aid) {
            None => true,
            Some((None, checked)) => checked.as_str() < stale.as_str(),
            Some((Some(_), _)) => false,
        })
        .collect();
    unknown.sort_unstable();
    unknown.truncate(LOOKUPS_PER_REQUEST);
    for batch in unknown.chunks(sonoko_animeschedule::PAGE_SIZE) {
        let found = client.by_anidb_ids(batch).await.map_err(schedule::schedule_error)?;
        let mut linked = HashSet::new();
        for anime in &found {
            if let Some(aid) = anime.anidb_id().filter(|aid| batch.contains(aid)) {
                state.store.set_schedule_link(aid, Some(&anime.route)).await?;
                linked.insert(aid);
            }
        }
        for aid in batch.iter().filter(|aid| !linked.contains(aid)) {
            state.store.set_schedule_link(*aid, None).await?;
        }
    }
    let airing: HashSet<i64> = airing.into_iter().collect();
    Ok(state
        .store
        .schedule_links()
        .await?
        .into_iter()
        .filter(|(aid, _)| airing.contains(aid))
        .filter_map(|(aid, (route, _))| Some((route?, aid)))
        .collect())
}

/// The kind of release a franchise's audio rule follows.
pub(crate) fn kind_of(rule: AudioRule) -> &'static str {
    if rule == AudioRule::English { "dub" } else { "sub" }
}

/// The kept release times, by kind and episode.
#[derive(Debug, Default, Clone)]
pub(crate) struct Kept {
    pub dub: HashMap<i64, Timestamp>,
    pub sub: HashMap<i64, Timestamp>,
}

impl Kept {
    pub async fn load(state: &AppState) -> Result<Self, ApiError> {
        let times = |rows: HashMap<i64, String>| rows.into_iter().filter_map(|(eid, at)| Some((eid, parse_time(&at)?))).collect();
        Ok(Self { dub: times(state.store.release_times("dub").await?), sub: times(state.store.release_times("sub").await?) })
    }

    /// When an episode is out for a franchise with this rule, when a time is known.
    pub fn at(&self, rule: AudioRule, eid: i64) -> Option<Timestamp> {
        if rule == AudioRule::English { &self.dub } else { &self.sub }.get(&eid).copied()
    }
}

/// When the kept times were last read.
#[derive(Clone, Default)]
pub struct ReleaseTimesState {
    last: Arc<Mutex<Option<Instant>>>,
}

pub(crate) fn text(at: Timestamp) -> String {
    at.strftime("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// The `RefreshReleaseTimes` job. Every run refreshes the episodes' statuses (an episode becomes missing when its day
/// comes, with nothing else to say so); every three hours, or when run by hand, the release times are read again.
async fn refresh(state: &AppState, forced: bool) -> JobResult {
    let fail = |error: ApiError| JobError::Retry(error.message());
    state.library.refresh_status().await.map_err(|error| JobError::Retry(error.to_string()))?;
    let first = {
        let last = state.release_times.last.lock().expect("release times lock");
        if !forced && last.is_some_and(|at| at.elapsed() < REFRESH_EVERY) {
            return Ok("Episode statuses refreshed; release times are not due yet".into());
        }
        last.is_none()
    };
    let library_rule = library_rule(state).await.map_err(fail)?;
    let mut shown = Vec::new();
    for franchise in state.store.franchises().await.map_err(|error| JobError::Retry(error.to_string()))? {
        if !franchise.monitored {
            continue;
        }
        let rule = franchise.audio_language.as_deref().map(AudioRule::parse).unwrap_or(library_rule);
        let episodes = state.store.franchise_episodes(franchise.id).await.map_err(|error| JobError::Retry(error.to_string()))?;
        let episodes = episodes.into_iter().filter(|episode| episode.ep_type == 1).collect();
        shown.push(FranchiseEpisodes { dub: rule == AudioRule::English, episodes });
    }
    let now = Timestamp::now();
    let start = now - Span::new().hours(if first { FIRST_DAYS_BACK } else { DAYS_BACK } * 24);
    let end = now + Span::new().hours(DAYS_AHEAD * 24);
    let times = read(state, &shown, start, end).await.map_err(fail)?;
    let window = (text(start), text(end));
    let mut counts = Vec::new();
    for (kind, found, known) in [("dub", &times.dub, times.dub_known), ("sub", &times.sub, times.sub_known)] {
        let rows: Vec<(i64, String, &str)> = found.iter().map(|(eid, release)| (*eid, text(release.at), release.source)).collect();
        let window = known.then_some((window.0.as_str(), window.1.as_str()));
        state.store.keep_release_times(kind, &rows, window).await.map_err(|error| JobError::Retry(error.to_string()))?;
        counts.push(rows.len());
    }
    *state.release_times.last.lock().expect("release times lock") = Some(Instant::now());
    Ok(format!("Release times: {} dubbed, {} subbed episode(s)", counts[0], counts[1]))
}

/// Reads the release times now, as running the task by hand does.
pub async fn refresh_release_times(state: &AppState) -> JobResult {
    refresh(state, true).await
}

/// The library's audio rule, for franchises without one of their own.
pub(crate) async fn library_rule(state: &AppState) -> Result<AudioRule, ApiError> {
    let indexer = crate::app::read_section(state, "indexer").await?;
    Ok(AudioRule::parse(indexer["audioLanguage"].as_str().unwrap_or("any")))
}

pub fn register(state: &AppState) {
    let job_state = state.clone();
    state.jobs.register("RefreshReleaseTimes", Lane::Housekeeping, move |context: sonoko_jobs::JobContext| {
        let state = job_state.clone();
        async move { refresh(&state, context.trigger == "manual").await }
    });
}

pub fn task() -> TaskDef {
    TaskDef {
        name: "RefreshReleaseTimes".into(),
        title: "Refresh Release Times".into(),
        interval: Duration::from_secs(15 * 60),
        first_run: sonoko_jobs::FirstRun::After(Duration::from_secs(45)),
        enabled: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_range_covers_its_iso_weeks() {
        let start = parse_time("2026-12-13T05:00:00.000Z").unwrap();
        let end = parse_time("2026-12-28T04:59:59Z").unwrap();
        assert_eq!(iso_weeks(start, end), [(2026, 50), (2026, 51), (2026, 52), (2026, 53)]);
        let new_year = parse_time("2027-01-01T00:00:00Z").unwrap();
        assert_eq!(iso_weeks(new_year, new_year), [(2026, 53)]);
    }
}
