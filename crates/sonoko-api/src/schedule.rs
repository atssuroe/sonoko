//! AnimeSchedule.net in Sonoko: Add New's seasonal anime (`GET /api/v3/season`) and the posters they show. The
//! calendar's use of it is in `calendar.rs`.
//!
//! Season lists are kept for six hours and timetables for one, so a page of posters costs AnimeSchedule a handful of
//! requests a day. Every list read also records which AniDB anime each AnimeSchedule anime is, for the calendar.

use std::collections::{HashMap, HashSet};
use std::path::Path as FsPath;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Json;
use axum::body::Body;
use axum::extract::{Path, Query, Request, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use sonoko_animeschedule::{AirType, Anime, AnimeScheduleClient, AnimeScheduleError, Season, TimetableEntry, known_date};
use url::Url;

use crate::series::{ImageResource, LookupResult, year_of};
use crate::{ApiError, AppState};

/// How long a season's list is reused.
const SEASON_TTL: Duration = Duration::from_secs(6 * 3600);
/// How long a week's timetable is reused.
const TIMETABLE_TTL: Duration = Duration::from_secs(3600);
/// Pages of 18 read for one season (an ordinary season has 60 to 120 anime).
const SEASON_PAGES: i64 = 12;

type SeasonKey = (i32, Season, bool);
type WeekKey = (AirType, i32, u32);
/// Answers kept by key, with when they were read.
type Kept<K, V> = Arc<Mutex<HashMap<K, (Instant, Arc<Vec<V>>)>>>;

/// AnimeSchedule's address and what Sonoko keeps of its answers.
#[derive(Clone)]
pub struct ScheduleState {
    base: Url,
    seasons: Kept<SeasonKey, Anime>,
    weeks: Kept<WeekKey, TimetableEntry>,
}

impl Default for ScheduleState {
    fn default() -> Self {
        Self::new(Url::parse(sonoko_animeschedule::DEFAULT_URL).expect("the default URL parses"))
    }
}

impl ScheduleState {
    /// AnimeSchedule's API at `base` (tests point it at a stand-in).
    pub fn new(base: Url) -> Self {
        Self { base, seasons: Arc::default(), weeks: Arc::default() }
    }

    fn cached_season(&self, key: SeasonKey) -> Option<Arc<Vec<Anime>>> {
        let seasons = self.seasons.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        seasons.get(&key).filter(|(at, _)| at.elapsed() < SEASON_TTL).map(|(_, list)| list.clone())
    }

    fn cached_week(&self, key: WeekKey) -> Option<Arc<Vec<TimetableEntry>>> {
        let weeks = self.weeks.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        weeks.get(&key).filter(|(at, _)| at.elapsed() < TIMETABLE_TTL).map(|(_, list)| list.clone())
    }
}

/// What a missing or refused token means to the user.
pub(crate) const NO_TOKEN: &str =
    "Seasonal anime come from AnimeSchedule.net, which needs an application token: add one in Settings > General > AnimeSchedule.net";

pub(crate) fn schedule_error(error: AnimeScheduleError) -> ApiError {
    ApiError::new(StatusCode::BAD_GATEWAY, error.to_string())
}

/// A client with the stored token, or `None` without one.
pub(crate) async fn client(state: &AppState) -> Result<Option<AnimeScheduleClient>, ApiError> {
    let Some(token) = crate::app::section_secret(state, "schedule", "animeScheduleToken").await? else { return Ok(None) };
    AnimeScheduleClient::new(state.schedule.base.clone(), Some(token)).map(Some).map_err(schedule_error)
}

/// A season's anime, from the cache or AnimeSchedule. Records each anime's AniDB link.
pub(crate) async fn season_anime(
    state: &AppState,
    client: &AnimeScheduleClient,
    year: i32,
    season: Season,
    dub_only: bool,
) -> Result<Arc<Vec<Anime>>, ApiError> {
    let key = (year, season, dub_only);
    if let Some(list) = state.schedule.cached_season(key) {
        return Ok(list);
    }
    let list = Arc::new(client.season(year, season, dub_only, SEASON_PAGES).await.map_err(schedule_error)?);
    for anime in list.iter() {
        if let Some(aid) = anime.anidb_id() {
            state.store.set_schedule_link(aid, Some(&anime.route)).await?;
        }
    }
    state.schedule.seasons.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).insert(key, (Instant::now(), list.clone()));
    Ok(list)
}

/// One ISO week's sub or dub timetable, from the cache or AnimeSchedule.
pub(crate) async fn week(
    state: &AppState,
    client: &AnimeScheduleClient,
    air_type: AirType,
    year: i32,
    week: u32,
) -> Result<Arc<Vec<TimetableEntry>>, ApiError> {
    let key = (air_type, year, week);
    if let Some(list) = state.schedule.cached_week(key) {
        return Ok(list);
    }
    let list = Arc::new(client.timetable(air_type, year, week).await.map_err(schedule_error)?);
    state.schedule.weeks.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).insert(key, (Instant::now(), list.clone()));
    Ok(list)
}

/// The AniDB anime the library already has: those in a franchise, those in Shoko's collection, and those AniDB
/// relates directly to an anime in a franchise (a new sequel of a franchise appears there, not here).
pub(crate) async fn library_anime(state: &AppState) -> Result<HashSet<i64>, ApiError> {
    let in_franchise: HashSet<i64> = state.store.all_entries().await?.into_iter().map(|entry| entry.aid).collect();
    let mut have = in_franchise.clone();
    have.extend(state.store.anime_facts().await?.into_values().filter(|anime| anime.shoko_series_id.is_some()).map(|anime| anime.aid));
    for (aid, related) in state.store.relation_pairs().await? {
        if in_franchise.contains(&aid) {
            have.insert(related);
        }
        if in_franchise.contains(&related) {
            have.insert(aid);
        }
    }
    Ok(have)
}

/// AnimeSchedule's media type as the anime kind Sonoko shows (`tv`, `movie`, `ova`, `web`...).
fn kind(anime: &Anime) -> Option<String> {
    let route = anime.media_types.first()?.route.clone().unwrap_or_else(|| anime.media_types[0].name.to_lowercase());
    Some(
        match route.as_str() {
            "tv" | "tv-short" | "tv-chinese" => "tv",
            "movie" | "movie-chinese" => "movie",
            "ova" => "ova",
            "ona" | "ona-chinese" => "web",
            "special" | "tv-special" => "tv_special",
            "music" | "music-video" => "music_video",
            _ => "other",
        }
        .to_string(),
    )
}

#[derive(Debug, Deserialize)]
pub struct SeasonQuery {
    pub year: Option<i32>,
    pub season: Option<String>,
    /// `sub` (every anime of the season) or `dub` (those with an English dub).
    pub audio: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SeasonAnime {
    #[serde(flatten)]
    pub anime: LookupResult,
    /// AnimeSchedule's slug for it, and its page there.
    pub route: String,
    pub schedule_url: String,
    pub english_title: Option<String>,
    /// When the first episode is out in the chosen audio (the English dub's, for `dub`).
    pub premiere: Option<String>,
    /// Upcoming, Ongoing, Finished or Delayed.
    pub status: Option<String>,
    pub genres: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SeasonAnswer {
    pub year: i32,
    pub season: &'static str,
    pub audio: &'static str,
    pub anime: Vec<SeasonAnime>,
    /// Left out because the library has them.
    pub in_library: usize,
    /// Left out because AnimeSchedule gives no AniDB link for them.
    pub unlinked: usize,
}

/// The season now, in UTC.
pub(crate) fn current_season() -> (i32, Season) {
    let today = jiff::Timestamp::now().to_zoned(jiff::tz::TimeZone::UTC).date();
    (i32::from(today.year()), Season::of_month(today.month() as u8))
}

/// `GET /api/v3/season?year=&season=&audio=sub|dub`: a season's anime the library does not have yet, most popular first.
pub async fn season(State(state): State<AppState>, Query(query): Query<SeasonQuery>) -> Result<Json<SeasonAnswer>, ApiError> {
    let (this_year, this_season) = current_season();
    let year = query.year.unwrap_or(this_year);
    if !(1917..=this_year + 2).contains(&year) {
        return Err(ApiError::bad_request("year is out of range"));
    }
    let season = match query.season.as_deref() {
        None | Some("") => this_season,
        Some(text) => Season::parse(text).ok_or_else(|| ApiError::bad_request("season is winter, spring, summer or fall"))?,
    };
    let dub = match query.audio.as_deref() {
        None | Some("") | Some("sub") => false,
        Some("dub") => true,
        Some(_) => return Err(ApiError::bad_request("audio is sub or dub")),
    };
    let Some(client) = client(&state).await? else { return Err(ApiError::bad_request(NO_TOKEN)) };
    let list = season_anime(&state, &client, year, season, dub).await?;
    let have = library_anime(&state).await?;
    let facts = state.store.anime_facts().await?;
    let base = state.info.url_base.trim_end_matches('/');
    let mut answer =
        SeasonAnswer { year, season: season.key(), audio: if dub { "dub" } else { "sub" }, anime: Vec::new(), in_library: 0, unlinked: 0 };
    let mut seen = HashSet::new();
    for anime in list.iter() {
        let Some(aid) = anime.anidb_id() else {
            answer.unlinked += 1;
            continue;
        };
        if have.contains(&aid) {
            answer.in_library += 1;
            continue;
        }
        if !seen.insert(aid) {
            continue;
        }
        let premiere = if dub {
            known_date(anime.dub_premier.as_deref())
        } else {
            known_date(anime.sub_premier.as_deref()).or(known_date(anime.premier.as_deref()))
        }
        .map(|date| date.chars().take(10).collect::<String>());
        let images = anime
            .image_version_route
            .as_deref()
            .filter(|route| poster_path_ok(route))
            .map(|route| {
                let url = format!("{base}/MediaCover/animeschedule/{route}");
                vec![ImageResource { cover_type: "poster", remote_url: url.clone(), url }]
            })
            .unwrap_or_default();
        let cached = facts.get(&aid);
        answer.anime.push(SeasonAnime {
            anime: LookupResult {
                aid,
                title: anime.title.clone(),
                kind: kind(anime),
                year: year_of(known_date(anime.premier.as_deref())).or(Some(i64::from(year))),
                start_date: known_date(anime.premier.as_deref()).map(|date| date.chars().take(10).collect()),
                episode_count: anime.episodes.filter(|count| *count > 0),
                cached: cached.is_some(),
                collected: false,
                series_id: None,
                series_title_slug: None,
                overview: None,
                images,
            },
            schedule_url: format!("https://animeschedule.net/anime/{}", anime.route),
            route: anime.route.clone(),
            english_title: anime.names.english.clone().filter(|english| !english.is_empty() && *english != anime.title),
            premiere,
            status: anime.status.clone(),
            genres: anime.genres.iter().take(3).map(|genre| genre.name.clone()).collect(),
        });
    }
    Ok(Json(answer))
}

// ── Posters ─────────────────────────────────────────────────────────────────

/// Whether a poster path is one of AnimeSchedule's image routes (`anime/jpg/default/name-hash.jpg`), with nothing that
/// could leave its image folder.
fn poster_path_ok(path: &str) -> bool {
    path.starts_with("anime/")
        && path.len() < 300
        && !path.contains("..")
        && path.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.'))
}

/// `GET /MediaCover/animeschedule/{*path}`: a seasonal anime's poster from AnimeSchedule's image server, kept on disk
/// after the first fetch.
pub async fn poster(State(state): State<AppState>, Path(path): Path<String>, request: Request) -> Response {
    if !crate::auth::has_session(&state, request.headers(), crate::auth::peer(&request)).await {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if !poster_path_ok(&path) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let cached = state.media_dir.join("animeschedule").join(path.replace('/', "_"));
    if let Some(response) = from_disk(&cached).await {
        return response;
    }
    let url = format!("{}{path}", state.schedule.image_base());
    let fetched = async {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .user_agent(concat!("Sonoko/", env!("CARGO_PKG_VERSION")))
            .build()?;
        let response = http.get(url).send().await?.error_for_status()?;
        let kind = response.headers().get(header::CONTENT_TYPE).and_then(|kind| kind.to_str().ok()).unwrap_or("").to_string();
        let bytes = response.bytes().await?.to_vec();
        Ok::<_, reqwest::Error>((kind, bytes))
    };
    match fetched.await {
        Ok((kind, bytes)) if kind.starts_with("image/") && !bytes.is_empty() => {
            if let Some(parent) = cached.parent()
                && tokio::fs::create_dir_all(parent).await.is_ok()
            {
                let mut stored = kind.clone().into_bytes();
                stored.push(b'\n');
                stored.extend_from_slice(&bytes);
                if let Err(error) = tokio::fs::write(&cached, stored).await {
                    tracing::warn!(%error, "could not keep a seasonal poster");
                }
            }
            image_response(kind, bytes)
        }
        Ok(_) => StatusCode::NOT_FOUND.into_response(),
        Err(error) => {
            tracing::warn!(error = %error.without_url(), "could not fetch a poster from AnimeSchedule.net");
            StatusCode::BAD_GATEWAY.into_response()
        }
    }
}

impl ScheduleState {
    /// Where posters come from: AnimeSchedule's image server, or beside a stand-in API in tests.
    fn image_base(&self) -> String {
        if self.base.as_str() == sonoko_animeschedule::DEFAULT_URL {
            sonoko_animeschedule::IMAGE_BASE.to_string()
        } else {
            format!("{}img/", self.base)
        }
    }
}

async fn from_disk(path: &FsPath) -> Option<Response> {
    let stored = tokio::fs::read(path).await.ok()?;
    let split = stored.iter().position(|&byte| byte == b'\n')?;
    let kind = String::from_utf8(stored[..split].to_vec()).ok()?;
    Some(image_response(kind, stored[split + 1..].to_vec()))
}

fn image_response(kind: String, bytes: Vec<u8>) -> Response {
    let kind = if kind.starts_with("image/") { kind } else { "application/octet-stream".into() };
    ([(header::CONTENT_TYPE, kind), (header::CACHE_CONTROL, "private, max-age=86400".to_string())], Body::from(bytes)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn poster_paths_stay_in_the_image_folder() {
        assert!(poster_path_ok("anime/jpg/default/psyren-721a53a23a34250f25c5bfc45334d784.jpg"));
        assert!(!poster_path_ok("anime/../secret"));
        assert!(!poster_path_ok("users/1.jpg"));
        assert!(!poster_path_ok("anime/a b.jpg"));
    }
}
