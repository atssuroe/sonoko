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

use std::collections::HashMap;
use std::str::FromStr;

use axum::Json;
use axum::extract::{RawQuery, State};
use jiff::civil::Date;
use jiff::{Span, Timestamp};
use serde::Serialize;
use sonoko_decision::language::AudioRule;

use crate::releases::{FranchiseEpisodes, Release, Times, parse_time};
use crate::series::EpisodeResource;
use crate::{ApiError, AppState};

/// The longest range one request may cover.
const MAX_DAYS: i64 = 120;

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

/// An AniDB air date as noon UTC that day, so it lands on that date in any time zone from UTC−11 to UTC+11.
fn date_release(date: &str) -> Option<Release> {
    let date = Date::from_str(date.get(..10)?).ok()?;
    let at = date.at(12, 0, 0, 0).to_zoned(jiff::tz::TimeZone::UTC).ok()?.timestamp();
    Some(Release { at, time_known: false, source: "anidb" })
}

fn query_pairs(query: Option<String>) -> Vec<(String, String)> {
    url::form_urlencoded::parse(query.unwrap_or_default().as_bytes()).into_owned().collect()
}

fn flag(pairs: &[(String, String)], key: &str, default: bool) -> bool {
    pairs.iter().find(|(name, _)| name == key).map_or(default, |(_, value)| value.eq_ignore_ascii_case("true"))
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
    let library_rule = crate::releases::library_rule(&state).await?;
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

    let Times { sub: sub_times, dub: dub_times, dub_known, .. } = crate::releases::read(&state, &shown, start, end).await?;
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
}
