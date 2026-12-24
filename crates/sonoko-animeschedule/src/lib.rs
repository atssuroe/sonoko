//! AnimeSchedule.net (<https://animeschedule.net>) tracks each season's anime and when every episode is released:
//! the Japanese airing, the English sub and the English dub. Its API v3 needs an application token, made in an
//! AnimeSchedule account's settings (API tab) and sent as a bearer token. With it, each anime carries its AniDB ID
//! (`websites.anidb`), which is how Sonoko adds it.
//!
//! - [`AnimeScheduleClient::season`] lists a season's anime, 18 a page, optionally only those with a dub.
//! - [`AnimeScheduleClient::timetable`] gives one week's sub or dub episodes with their release times.
//!
//! The API allows 120 requests a minute per application and per address; Sonoko caches what it reads.

use std::time::Duration;

use reqwest::StatusCode;
use serde::Deserialize;
use thiserror::Error;
use url::Url;

pub const DEFAULT_URL: &str = "https://animeschedule.net/api/v3/";
/// Where `imageVersionRoute` paths are served from.
pub const IMAGE_BASE: &str = "https://img.animeschedule.net/production/assets/public/img/";
/// Anime a page of `/anime`.
pub const PAGE_SIZE: usize = 18;

#[derive(Debug, Error)]
pub enum AnimeScheduleError {
    #[error("invalid AnimeSchedule URL: {0}")]
    Url(#[from] url::ParseError),
    #[error("could not reach AnimeSchedule.net: {}", transport_detail(.0))]
    Transport(reqwest::Error),
    #[error("AnimeSchedule.net refused the token (HTTP {status}): check it in Settings > General")]
    Unauthorized { status: u16 },
    #[error("AnimeSchedule.net is rate limiting Sonoko; try again in a minute")]
    RateLimited,
    #[error("AnimeSchedule.net answered HTTP {status} for {route}")]
    Status { status: u16, route: String },
    #[error("unexpected answer from AnimeSchedule.net for {route}: {source}")]
    Decode {
        route: String,
        #[source]
        source: serde_json::Error,
    },
}

impl From<reqwest::Error> for AnimeScheduleError {
    fn from(error: reqwest::Error) -> Self {
        AnimeScheduleError::Transport(error.without_url())
    }
}

/// The error chain of a transport failure, without the URL.
fn transport_detail(error: &reqwest::Error) -> String {
    let mut text = error.to_string();
    let mut source = std::error::Error::source(error);
    while let Some(inner) = source {
        text.push_str(": ");
        text.push_str(&inner.to_string());
        source = inner.source();
    }
    text
}

/// A calendar season.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Season {
    Winter,
    Spring,
    Summer,
    Fall,
}

impl Season {
    pub fn parse(text: &str) -> Option<Self> {
        match text.to_ascii_lowercase().as_str() {
            "winter" => Some(Self::Winter),
            "spring" => Some(Self::Spring),
            "summer" => Some(Self::Summer),
            "fall" | "autumn" => Some(Self::Fall),
            _ => None,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Winter => "winter",
            Self::Spring => "spring",
            Self::Summer => "summer",
            Self::Fall => "fall",
        }
    }

    /// The season a month (1–12) falls in: winter is January to March, and so on.
    pub fn of_month(month: u8) -> Self {
        match month {
            1..=3 => Self::Winter,
            4..=6 => Self::Spring,
            7..=9 => Self::Summer,
            _ => Self::Fall,
        }
    }
}

/// Which release a timetable follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AirType {
    /// The English sub (the Japanese airing when there is no separate sub release).
    Sub,
    Dub,
}

impl AirType {
    pub fn key(self) -> &'static str {
        match self {
            Self::Sub => "sub",
            Self::Dub => "dub",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Names {
    #[serde(default)]
    pub romaji: Option<String>,
    #[serde(default)]
    pub english: Option<String>,
    #[serde(default)]
    pub native: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Category {
    pub name: String,
    #[serde(default)]
    pub route: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Websites {
    #[serde(default)]
    pub anidb: Option<String>,
    #[serde(default)]
    pub mal: Option<String>,
    #[serde(default, rename = "aniList")]
    pub anilist: Option<String>,
}

/// One anime, the parts Sonoko reads.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Anime {
    pub route: String,
    pub title: String,
    #[serde(default)]
    pub names: Names,
    /// The Japanese release date of the first episode; `0001-01-01T00:00:00Z` when unknown.
    #[serde(default)]
    pub premier: Option<String>,
    #[serde(default)]
    pub sub_premier: Option<String>,
    #[serde(default)]
    pub dub_premier: Option<String>,
    #[serde(default)]
    pub episodes: Option<i64>,
    #[serde(default)]
    pub length_min: Option<i64>,
    /// `Upcoming`, `Ongoing`, `Finished` or `Delayed`.
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub media_types: Vec<Category>,
    #[serde(default)]
    pub genres: Vec<Category>,
    #[serde(default)]
    pub image_version_route: Option<String>,
    /// The dub's release time of day (only the hour and minute count).
    #[serde(default)]
    pub dub_time: Option<String>,
    #[serde(default)]
    pub websites: Websites,
}

impl Anime {
    /// The AniDB anime ID from `websites.anidb` (`anidb.net/anime/19765`).
    pub fn anidb_id(&self) -> Option<i64> {
        anidb_id(self.websites.anidb.as_deref()?)
    }

    /// Whether an English dub is known: a dub premiere date or a dub release time.
    pub fn has_dub(&self) -> bool {
        known_date(self.dub_premier.as_deref()).is_some() || known_date(self.dub_time.as_deref()).is_some()
    }

    pub fn poster_url(&self) -> Option<String> {
        self.image_version_route.as_deref().filter(|route| !route.is_empty()).map(|route| format!("{IMAGE_BASE}{route}"))
    }
}

/// The ID in an AniDB anime link, with or without the scheme: `anidb.net/anime/19765`, `https://anidb.net/a19765`.
pub fn anidb_id(link: &str) -> Option<i64> {
    let rest = link.split("anidb.net/").nth(1)?;
    let rest = rest
        .strip_prefix("anime/")
        .or_else(|| rest.strip_prefix("perl-bin/animedb.pl?show=anime&aid="))
        .or_else(|| rest.strip_prefix('a'))?;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok().filter(|aid| *aid > 0)
}

/// A date the API gives, or `None` for its empty value (`0001-01-01T00:00:00Z`).
pub fn known_date(value: Option<&str>) -> Option<&str> {
    value.filter(|date| !date.is_empty() && !date.starts_with("0001-"))
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnimePage {
    pub page: i64,
    pub total_amount: i64,
    #[serde(default)]
    pub anime: Vec<Anime>,
}

/// One episode of a week's timetable.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimetableEntry {
    pub title: String,
    /// The anime's route, as in [`Anime::route`].
    pub route: String,
    #[serde(default)]
    pub english: Option<String>,
    /// When the episode is released, in UTC (Sonoko asks with `tz=UTC`).
    pub episode_date: String,
    pub episode_number: i64,
    /// When several episodes are released at once: the first of them.
    #[serde(default)]
    pub subtracted_episode_number: Option<i64>,
    #[serde(default)]
    pub episodes: Option<i64>,
    #[serde(default)]
    pub air_type: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub image_version_route: Option<String>,
}

impl TimetableEntry {
    /// The episode numbers released at this time: one, or a run when several come out together.
    pub fn episode_numbers(&self) -> std::ops::RangeInclusive<i64> {
        let first =
            self.subtracted_episode_number.filter(|first| *first > 0 && *first <= self.episode_number).unwrap_or(self.episode_number);
        first..=self.episode_number
    }
}

pub struct AnimeScheduleClient {
    http: reqwest::Client,
    base: Url,
    token: Option<String>,
}

impl AnimeScheduleClient {
    /// A client for the API at `base_url`. Without a token, Sonoko's requests go out without one: the season lists
    /// still answer (without AniDB IDs), the timetables do not.
    pub fn new(base_url: Url, token: Option<String>) -> Result<Self, AnimeScheduleError> {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .user_agent(concat!("Sonoko/", env!("CARGO_PKG_VERSION")))
            .build()?;
        let mut base = base_url;
        if !base.path().ends_with('/') {
            let path = format!("{}/", base.path());
            base.set_path(&path);
        }
        Ok(Self { http, base, token: token.filter(|token| !token.trim().is_empty()) })
    }

    async fn get<T: for<'de> Deserialize<'de>>(&self, route: &str, query: &[(&str, String)]) -> Result<T, AnimeScheduleError> {
        let mut url = self.base.join(route)?;
        {
            let mut pairs = url.query_pairs_mut();
            for (key, value) in query {
                pairs.append_pair(key, value);
            }
        }
        let mut request = self.http.get(url);
        if let Some(token) = &self.token {
            request = request.bearer_auth(token.trim());
        }
        let response = request.send().await?;
        let status = response.status();
        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            return Err(AnimeScheduleError::Unauthorized { status: status.as_u16() });
        }
        if status == StatusCode::TOO_MANY_REQUESTS {
            return Err(AnimeScheduleError::RateLimited);
        }
        if !status.is_success() {
            return Err(AnimeScheduleError::Status { status: status.as_u16(), route: route.into() });
        }
        let bytes = response.bytes().await?;
        serde_json::from_slice(&bytes).map_err(|source| AnimeScheduleError::Decode { route: route.into(), source })
    }

    /// One page (from 1) of a season's anime, most popular first. `dub_only` keeps the anime with an English dub.
    pub async fn season_page(&self, year: i32, season: Season, dub_only: bool, page: i64) -> Result<AnimePage, AnimeScheduleError> {
        let mut query = vec![("years", year.to_string()), ("seasons", season.key().to_string()), ("page", page.to_string())];
        if dub_only {
            query.push(("dub-exists", "1".into()));
        }
        self.anime_page(&query).await
    }

    /// A page of `/anime`. AnimeSchedule answers 404 when nothing matches: that is an empty page.
    async fn anime_page(&self, query: &[(&str, String)]) -> Result<AnimePage, AnimeScheduleError> {
        match self.get("anime", query).await {
            Err(AnimeScheduleError::Status { status: 404, .. }) => Ok(AnimePage { page: 1, total_amount: 0, anime: Vec::new() }),
            other => other,
        }
    }

    /// Every anime of a season, at most `max_pages` pages.
    pub async fn season(&self, year: i32, season: Season, dub_only: bool, max_pages: i64) -> Result<Vec<Anime>, AnimeScheduleError> {
        let mut out: Vec<Anime> = Vec::new();
        for page in 1..=max_pages.max(1) {
            let answer = self.season_page(year, season, dub_only, page).await?;
            let count = answer.anime.len();
            for anime in answer.anime {
                if !out.iter().any(|have| have.route == anime.route) {
                    out.push(anime);
                }
            }
            if count < PAGE_SIZE || out.len() as i64 >= answer.total_amount {
                break;
            }
        }
        Ok(out)
    }

    /// The anime AnimeSchedule has for these AniDB IDs (at most 18 IDs, one page): AniDB IDs it does not know are left
    /// out of the answer.
    pub async fn by_anidb_ids(&self, aids: &[i64]) -> Result<Vec<Anime>, AnimeScheduleError> {
        if aids.is_empty() {
            return Ok(Vec::new());
        }
        let mut query: Vec<(&str, String)> = aids.iter().take(PAGE_SIZE).map(|aid| ("anidb-ids", aid.to_string())).collect();
        query.push(("mt", "any".into()));
        Ok(self.anime_page(&query).await?.anime)
    }

    /// One anime by its route.
    pub async fn anime(&self, route: &str) -> Result<Anime, AnimeScheduleError> {
        let route = route.trim_matches('/');
        if route.is_empty() || route.contains(['/', '?', '#']) {
            return Err(AnimeScheduleError::Status { status: 404, route: route.into() });
        }
        self.get(&format!("anime/{route}"), &[]).await
    }

    /// One ISO week's sub or dub episodes, with times in UTC.
    pub async fn timetable(&self, air_type: AirType, year: i32, week: u32) -> Result<Vec<TimetableEntry>, AnimeScheduleError> {
        let query = [("tz", "UTC".to_string()), ("year", year.to_string()), ("week", week.to_string())];
        self.get(&format!("timetables/{}", air_type.key()), &query).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anidb_links_give_their_ids() {
        assert_eq!(anidb_id("anidb.net/anime/19765"), Some(19765));
        assert_eq!(anidb_id("https://anidb.net/anime/17789/"), Some(17789));
        assert_eq!(anidb_id("https://anidb.net/a69"), Some(69));
        assert_eq!(anidb_id("https://anidb.net/perl-bin/animedb.pl?show=anime&aid=239"), Some(239));
        assert_eq!(anidb_id("myanimelist.net/anime/63098"), None);
        assert_eq!(anidb_id("anidb.net/anime/"), None);
    }

    #[test]
    fn seasons_follow_the_calendar() {
        assert_eq!(
            (Season::of_month(1), Season::of_month(4), Season::of_month(9), Season::of_month(12)),
            (Season::Winter, Season::Spring, Season::Summer, Season::Fall)
        );
        assert_eq!(Season::parse("Autumn"), Some(Season::Fall));
        assert_eq!(known_date(Some("0001-01-01T00:00:00Z")), None);
        assert_eq!(known_date(Some("2026-10-21T00:00:00Z")), Some("2026-10-21T00:00:00Z"));
    }
}
