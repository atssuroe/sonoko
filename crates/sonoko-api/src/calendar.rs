//! `GET /api/v3/calendar`: the episodes of the library's franchises that come out between two times, for Sonarr's
//! calendar page.
//!
//! Each episode starts from its AniDB air date (a date with no time). Then:
//! - franchises whose audio rule is English take the English dub's release time from AnimeSchedule.net's dub
//!   timetable, and their episodes without a dub release are left out (the Japanese date says nothing about the dub);
//! - the others take a time from the source Settings > General names for subbed episodes: Shoko's airing calendar or
//!   AnimeSchedule.net's sub timetable. Episodes neither source lists keep their AniDB date.
//!
//! When a source cannot be reached, the AniDB dates stand, so the calendar never goes empty.

use std::collections::{HashMap, HashSet};
use std::str::FromStr;

use axum::Json;
use axum::extract::{RawQuery, State};
use jiff::civil::Date;
use jiff::{Span, Timestamp, ToSpan};
use serde::Serialize;
use sonoko_animeschedule::AirType;
use sonoko_decision::language::AudioRule;

use crate::schedule;
use crate::series::EpisodeResource;
use crate::{ApiError, AppState};

/// The longest range one request may cover.
const MAX_DAYS: i64 = 120;
/// AniDB IDs looked up on AnimeSchedule per request (18 to a lookup).
const LOOKUPS_PER_REQUEST: usize = 90;
/// How long "AnimeSchedule has no such anime" is believed.
const UNLINKED_FOR_DAYS: i64 = 7;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarItem {
    #[serde(flatten)]
    pub episode: EpisodeResource,
    /// When the episode is out, in UTC. For a date with no time, noon UTC on that date.
    pub air_date_utc: String,
    /// Whether the time of day is known (else only the date is).
    pub air_time_known: bool,
    /// Where the date came from: anidb, shoko or animeschedule.
    pub air_source: &'static str,
    /// The English dub's release, not the Japanese or subbed one.
    pub dub: bool,
}

/// An episode's release as one source has it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Release {
    at: Timestamp,
    time_known: bool,
    source: &'static str,
}

fn parse_time(text: &str) -> Option<Timestamp> {
    Timestamp::from_str(text.trim()).ok()
}

/// An AniDB air date as noon UTC that day, so it lands on that date in any time zone from UTC−11 to UTC+11.
fn date_release(date: &str) -> Option<Release> {
    let date = Date::from_str(date.get(..10)?).ok()?;
    let at = date.at(12, 0, 0, 0).to_zoned(jiff::tz::TimeZone::UTC).ok()?.timestamp();
    Some(Release { at, time_known: false, source: "anidb" })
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

fn query_pairs(query: Option<String>) -> Vec<(String, String)> {
    url::form_urlencoded::parse(query.unwrap_or_default().as_bytes()).into_owned().collect()
}

fn flag(pairs: &[(String, String)], key: &str, default: bool) -> bool {
    pairs.iter().find(|(name, _)| name == key).map_or(default, |(_, value)| value.eq_ignore_ascii_case("true"))
}

/// One franchise's episodes and how its dates are chosen.
struct FranchiseEpisodes {
    dub: bool,
    episodes: Vec<sonoko_store::EpisodeView>,
}

pub async fn calendar(State(state): State<AppState>, RawQuery(query): RawQuery) -> Result<Json<Vec<CalendarItem>>, ApiError> {
    let pairs = query_pairs(query);
    let value = |key: &str| pairs.iter().find(|(name, _)| name == key).map(|(_, value)| value.clone());
    let now = Timestamp::now();
    let start = match value("start") {
        Some(text) => parse_time(&text).ok_or_else(|| ApiError::bad_request("start is not a time"))?,
        None => now - Span::new().hours(7 * 24),
    };
    let end = match value("end") {
        Some(text) => parse_time(&text).ok_or_else(|| ApiError::bad_request("end is not a time"))?,
        None => now + Span::new().hours(28 * 24),
    };
    if end < start {
        return Err(ApiError::bad_request("end is before start"));
    }
    if (end.as_second() - start.as_second()) / 86_400 > MAX_DAYS {
        return Err(ApiError::bad_request(format!("the range is at most {MAX_DAYS} days")));
    }
    let unmonitored = flag(&pairs, "includeUnmonitored", false) || flag(&pairs, "unmonitored", false);
    let specials = flag(&pairs, "includeSpecials", false);
    let tags: Vec<i64> = pairs
        .iter()
        .filter(|(key, _)| key == "tags" || key == "tags[]")
        .flat_map(|(_, value)| value.split(',').filter_map(|id| id.trim().parse().ok()).collect::<Vec<i64>>())
        .collect();

    // The franchises shown, and which of them follow the dub.
    let indexer = crate::app::read_section(&state, "indexer").await?;
    let library_rule = AudioRule::parse(indexer["audioLanguage"].as_str().unwrap_or("any"));
    let franchise_tags = state.store.franchise_tags().await?;
    let mut shown: Vec<FranchiseEpisodes> = Vec::new();
    for franchise in state.store.franchises().await? {
        if !unmonitored && !franchise.monitored {
            continue;
        }
        if !tags.is_empty() && !franchise_tags.get(&franchise.id).is_some_and(|have| have.iter().any(|tag| tags.contains(tag))) {
            continue;
        }
        let rule = franchise.audio_language.as_deref().map(AudioRule::parse).unwrap_or(library_rule);
        let episodes = state
            .store
            .franchise_episodes(franchise.id)
            .await?
            .into_iter()
            .filter(|episode| episode.ep_type == 1 || (specials && episode.ep_type == 2))
            .filter(|episode| unmonitored || episode.monitored)
            .collect();
        shown.push(FranchiseEpisodes { dub: rule == AudioRule::English, episodes });
    }

    // Regular episodes by (anime, number), for the timetables.
    let mut by_number: HashMap<(i64, i64), i64> = HashMap::new();
    for franchise in &shown {
        for episode in franchise.episodes.iter().filter(|episode| episode.ep_type == 1) {
            by_number.insert((episode.aid, episode.ep_number), episode.eid);
        }
    }
    let dub_anime: HashSet<i64> = shown.iter().filter(|f| f.dub).flat_map(|f| f.episodes.iter().map(|e| e.aid)).collect();
    let sub_anime: HashSet<i64> = shown.iter().filter(|f| !f.dub).flat_map(|f| f.episodes.iter().map(|e| e.aid)).collect();

    let schedule_section = crate::app::read_section(&state, "schedule").await?;
    let sub_from_schedule = schedule_section["subSchedule"].as_str() == Some("animeschedule");

    // Subbed times from Shoko's airing calendar.
    let mut sub_times: HashMap<i64, Release> = HashMap::new();
    if !sub_from_schedule
        && !sub_anime.is_empty()
        && let Some(shoko) = state.shoko.client()
    {
        match shoko.airing_calendar(&start.to_string(), &end.to_string()).await {
            Ok(days) => {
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
        match schedule::client(&state).await? {
            None => tracing::debug!("no AnimeSchedule token; the calendar shows AniDB dates"),
            Some(client) => {
                let wanted: HashSet<i64> = if want_sub { dub_anime.union(&sub_anime).copied().collect() } else { dub_anime.clone() };
                let routes = match link_anime(&state, &client, &wanted, start, end).await {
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
                        match schedule::week(&state, &client, air_type, year, number).await {
                            Ok(entries) => {
                                for entry in entries.iter() {
                                    let (Some(aid), Some(at)) = (routes.get(&entry.route), parse_time(&entry.episode_date)) else {
                                        continue;
                                    };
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
                    }
                }
            }
        }
    }

    let facts = state.store.anime_facts().await?;
    let mut positions: HashMap<i64, HashMap<i64, i64>> = HashMap::new();
    let mut out: Vec<CalendarItem> = Vec::new();
    for franchise in shown {
        for episode in franchise.episodes {
            let anidb = episode.air_date.as_deref().and_then(date_release);
            let (release, dub) = if franchise.dub && dub_known {
                (dub_times.get(&episode.eid).copied(), true)
            } else if franchise.dub {
                (dub_times.get(&episode.eid).copied().or(anidb), dub_times.contains_key(&episode.eid))
            } else {
                (sub_times.get(&episode.eid).copied().or(anidb), false)
            };
            let Some(release) = release else { continue };
            if release.at < start || release.at > end {
                continue;
            }
            if let std::collections::hash_map::Entry::Vacant(slot) = positions.entry(episode.franchise_id) {
                let entries = state.store.entries(episode.franchise_id).await?;
                slot.insert(entries.iter().map(|entry| (entry.aid, entry.sort_order)).collect());
            }
            let season_number = positions[&episode.franchise_id].get(&episode.aid).copied().unwrap_or(0);
            let air_date_utc = release.at.strftime("%Y-%m-%dT%H:%M:%SZ").to_string();
            out.push(CalendarItem {
                episode: EpisodeResource {
                    id: episode.eid,
                    series_id: episode.franchise_id,
                    season_number,
                    season_title: facts.get(&episode.aid).map(|anime| anime.title.clone()),
                    episode_number: episode.ep_number,
                    absolute_episode_number: episode.absolute_number,
                    title: episode.title_en.or(episode.title_romaji),
                    air_date: Some(air_date_utc[..10].to_string()),
                    monitored: episode.monitored,
                    has_file: episode.status == "have",
                    aid: episode.aid,
                    eid: episode.eid,
                    episode_type: crate::series::episode_type(episode.ep_type),
                    status: episode.status,
                    file_count: episode.file_count,
                    shoko_episode_id: episode.shoko_episode_id,
                },
                air_date_utc,
                air_time_known: release.time_known,
                air_source: release.source,
                dub,
            });
        }
    }
    out.sort_by(|a, b| a.air_date_utc.cmp(&b.air_date_utc).then(a.episode.id.cmp(&b.episode.id)));
    Ok(Json(out))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_without_times_sit_at_noon_utc() {
        let release = date_release("2026-04-03").unwrap();
        assert_eq!(release.at.to_string(), "2026-04-03T12:00:00Z");
        assert!(!release.time_known);
        assert!(date_release("2027-04").is_none());
    }

    #[test]
    fn a_range_covers_its_iso_weeks() {
        let start = parse_time("2026-12-13T05:00:00.000Z").unwrap();
        let end = parse_time("2026-12-28T04:59:59Z").unwrap();
        assert_eq!(iso_weeks(start, end), [(2026, 50), (2026, 51), (2026, 52), (2026, 53)]);
        let new_year = parse_time("2027-01-01T00:00:00Z").unwrap();
        assert_eq!(iso_weeks(new_year, new_year), [(2026, 53)]);
    }
}
