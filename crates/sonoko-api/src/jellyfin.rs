//! Jellyfin, and the Shokofin plugin inside it, as far as System > Status needs them: Jellyfin's version and whether a
//! library scan is running, Shokofin's version, settings, live link to Shoko, and whether it reaches Shoko.
//!
//! The connection is the `jellyfin` settings section (Settings > Connect > Jellyfin): a URL and an API key made in
//! Jellyfin (Dashboard > API Keys), sealed when stored. Requests carry the key in Jellyfin's `Authorization` header,
//! never in the URL, and errors never carry the URL.

use std::time::Duration;

use axum::Json;
use axum::extract::{Path, State};
use reqwest::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::settings::MASK;
use crate::{ApiError, AppState};

/// Shokofin's plugin ID (`Shokofin/Plugin.cs`).
pub const SHOKOFIN_ID: &str = "5216ccbf-d24a-4eb3-8a7e-7da4230b7052";

#[derive(Debug, thiserror::Error)]
pub enum JellyfinError {
    #[error("Jellyfin refused the API key (HTTP {0})")]
    Unauthorized(u16),
    #[error("{route} answered HTTP {status}")]
    Status { status: u16, route: String },
    #[error("Jellyfin did not answer: {0}")]
    Transport(String),
    #[error("{route} answered something unexpected")]
    Decode { route: String },
    #[error("Jellyfin gave an item ID that isn't one: {0}")]
    BadId(String),
}

impl JellyfinError {
    pub fn status(&self) -> Option<u16> {
        match self {
            Self::Unauthorized(status) | Self::Status { status, .. } => Some(*status),
            _ => None,
        }
    }
}

#[derive(Clone)]
pub struct JellyfinClient {
    http: reqwest::Client,
    base: url::Url,
    key: String,
}

impl JellyfinClient {
    pub fn new(base: &str, key: &str) -> Result<Self, String> {
        let mut base: url::Url = base.trim().parse().map_err(|_| format!("{base} is not a URL"))?;
        if !matches!(base.scheme(), "http" | "https") {
            return Err("Jellyfin's URL must start with http:// or https://".into());
        }
        if !base.path().ends_with('/') {
            let path = format!("{}/", base.path());
            base.set_path(&path);
        }
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::limited(3))
            .build()
            .map_err(|error| error.to_string())?;
        Ok(Self { http, base, key: key.to_string() })
    }

    async fn get(&self, route: &str) -> Result<Value, JellyfinError> {
        let url = self.base.join(route).map_err(|_| JellyfinError::Decode { route: route.into() })?;
        let response = self
            .http
            .get(url)
            .header("Authorization", format!("MediaBrowser Token=\"{}\"", self.key))
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(|error| JellyfinError::Transport(error.without_url().to_string()))?;
        let status = response.status();
        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            return Err(JellyfinError::Unauthorized(status.as_u16()));
        }
        if !status.is_success() {
            return Err(JellyfinError::Status { status: status.as_u16(), route: route.split('?').next().unwrap_or(route).into() });
        }
        let text = response.text().await.map_err(|error| JellyfinError::Transport(error.without_url().to_string()))?;
        serde_json::from_str(&text).map_err(|_| JellyfinError::Decode { route: route.into() })
    }

    /// `GET /System/Info`: the server's name and version.
    pub async fn system_info(&self) -> Result<(String, String), JellyfinError> {
        let info = self.get("System/Info").await?;
        let text = |name: &str| field(&info, name).and_then(Value::as_str).unwrap_or_default().to_string();
        Ok((text("ServerName"), text("Version")))
    }

    /// `GET /Plugins`: Shokofin's entry (`Name`, `Version`, `Status`), if installed.
    pub async fn shokofin_plugin(&self) -> Result<Option<Value>, JellyfinError> {
        let plugins = self.get("Plugins").await?;
        let wanted = SHOKOFIN_ID.replace('-', "");
        Ok(plugins
            .as_array()
            .into_iter()
            .flatten()
            .find(|plugin| field(plugin, "Id").and_then(Value::as_str).is_some_and(|id| id.replace('-', "").eq_ignore_ascii_case(&wanted)))
            .cloned())
    }

    /// `GET /Plugins/{id}/Configuration`: Shokofin's settings.
    pub async fn shokofin_configuration(&self) -> Result<Value, JellyfinError> {
        self.get(&format!("Plugins/{SHOKOFIN_ID}/Configuration")).await
    }

    /// `GET /Shokofin/SignalR/Status`: Shokofin's live link to Shoko (`IsUsable`, `IsActive`, `State`).
    pub async fn shokofin_signalr(&self) -> Result<Value, JellyfinError> {
        self.get("Shokofin/SignalR/Status").await
    }

    /// `GET /Shokofin/Host/Version`: the Shoko version Shokofin reaches (HTTP 502 when it can't reach Shoko).
    pub async fn shokofin_shoko_version(&self) -> Result<Option<String>, JellyfinError> {
        let version = self.get("Shokofin/Host/Version").await?;
        Ok(field(&version, "Version").and_then(Value::as_str).map(str::to_string))
    }

    /// `GET /ScheduledTasks`: the library scan's progress (0 to 100) when one is running.
    pub async fn library_scan(&self) -> Result<Option<f64>, JellyfinError> {
        let tasks = self.get("ScheduledTasks?isHidden=false").await?;
        Ok(tasks
            .as_array()
            .into_iter()
            .flatten()
            .find(|task| field(task, "Key").and_then(Value::as_str) == Some("RefreshLibrary"))
            .filter(|task| field(task, "State").and_then(Value::as_str) == Some("Running"))
            .map(|task| field(task, "CurrentProgressPercentage").and_then(Value::as_f64).unwrap_or(0.0)))
    }
}

impl JellyfinClient {
    /// Jellyfin's address, for links to its web client.
    pub fn web_url(&self, item_id: &str) -> String {
        format!("{}web/#/details?id={item_id}", self.base)
    }

    /// `GET /Items` (shows only, every library): each show's `Id`, `Name` and `ProviderIds`.
    pub async fn shows(&self) -> Result<Vec<Value>, JellyfinError> {
        let page =
            self.get("Items?Recursive=true&IncludeItemTypes=Series&Fields=ProviderIds&EnableImages=false&EnableUserData=false").await?;
        Ok(items(&page))
    }

    /// `GET /Users`: an administrator's ID (else any user's), for calls that answer per user. `None` without users.
    pub async fn some_user(&self) -> Result<Option<String>, JellyfinError> {
        let users = self.get("Users").await?;
        let list = users.as_array().cloned().unwrap_or_default();
        let admin = |user: &&Value| {
            field(user, "Policy").and_then(|policy| field(policy, "IsAdministrator")).and_then(Value::as_bool) == Some(true)
        };
        Ok(list.iter().find(admin).or(list.first()).and_then(|user| field(user, "Id")).and_then(Value::as_str).map(str::to_string))
    }

    /// `GET /Shows/{id}/Seasons`: a show's seasons, as clients ask for them (with a user, each has its `ChildCount`).
    pub async fn seasons(&self, show_id: &str, user: Option<&str>) -> Result<Vec<Value>, JellyfinError> {
        let mut route = format!("Shows/{}/Seasons?Fields=ChildCount&EnableImages=false", safe_id(show_id)?);
        if let Some(user) = user {
            route.push_str(&format!("&userId={}", safe_id(user)?));
        }
        let page = self.get(&route).await?;
        Ok(items(&page))
    }

    /// `GET /Shows/{id}/Episodes?seasonId=`: one season's episodes, as Jellyfin's web client asks for them. Jellyfin
    /// finds these by the season's folder, and a show's whole list by the show's key on each episode, so the two can
    /// disagree.
    pub async fn season_episodes(&self, show_id: &str, season_id: &str) -> Result<Vec<Value>, JellyfinError> {
        let route = format!("Shows/{}/Episodes?seasonId={}&{EPISODE_FIELDS}", safe_id(show_id)?, safe_id(season_id)?);
        let page = self.get(&route).await?;
        Ok(items(&page))
    }

    /// `GET /Shows/{id}/Episodes`: every episode of a show in one list, as clients ask for them.
    pub async fn episodes(&self, show_id: &str) -> Result<Vec<Value>, JellyfinError> {
        let page = self.get(&format!("Shows/{}/Episodes?{EPISODE_FIELDS}", safe_id(show_id)?)).await?;
        Ok(items(&page))
    }
}

/// Episodes come with their primary image's tag and shape, and the show's poster tag, so their pictures can be told
/// from the show's poster.
const EPISODE_FIELDS: &str =
    "Fields=PrimaryImageAspectRatio&EnableImages=true&EnableImageTypes=Primary&ImageTypeLimit=1&EnableUserData=false";

/// What an episode's own picture is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EpisodeImage {
    None,
    /// The very file the show's poster is (the same image tag).
    ShowPoster,
    /// Taller than wide: a poster, not a still.
    PosterShaped,
    Still,
}

pub fn episode_image(episode: &Value) -> EpisodeImage {
    let tag = field(episode, "ImageTags").and_then(|tags| field(tags, "Primary")).and_then(Value::as_str);
    let Some(tag) = tag.filter(|tag| !tag.is_empty()) else { return EpisodeImage::None };
    if field(episode, "SeriesPrimaryImageTag").and_then(Value::as_str) == Some(tag) {
        return EpisodeImage::ShowPoster;
    }
    match field(episode, "PrimaryImageAspectRatio").and_then(Value::as_f64) {
        Some(ratio) if ratio < 1.0 => EpisodeImage::PosterShaped,
        _ => EpisodeImage::Still,
    }
}

fn items(page: &Value) -> Vec<Value> {
    field(page, "Items").and_then(Value::as_array).cloned().unwrap_or_default()
}

/// A Jellyfin item ID (hexadecimal, maybe with dashes), so it is safe in a path.
fn safe_id(id: &str) -> Result<&str, JellyfinError> {
    if !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        Ok(id)
    } else {
        Err(JellyfinError::BadId(id.chars().take(40).collect()))
    }
}

/// A JSON object's field, whatever the case of its name (Jellyfin answers in PascalCase, some proxies don't).
pub fn field<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    value.as_object()?.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value)
}

/// The stored connection: `None` when no URL is set.
pub async fn stored_client(state: &AppState) -> Result<Option<JellyfinClient>, String> {
    let section = crate::app::read_section(state, "jellyfin").await.map_err(|error| error.message())?;
    let url = section["url"].as_str().unwrap_or_default().trim().to_string();
    if url.is_empty() {
        return Ok(None);
    }
    let key = crate::app::section_secret(state, "jellyfin", "apiKey").await.map_err(|error| error.message())?.unwrap_or_default();
    if key.is_empty() {
        return Err("Jellyfin needs an API key (Dashboard > API Keys in Jellyfin)".into());
    }
    JellyfinClient::new(&url, &key).map(Some)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TestBody {
    #[serde(default)]
    url: String,
    #[serde(default)]
    api_key: String,
}

/// `POST /api/v3/jellyfin/test`: tries a URL and key (`********` keeps the stored key) without saving them, and
/// reports Jellyfin's and Shokofin's versions and Shokofin's live link to Shoko.
pub async fn test(State(state): State<AppState>, Json(body): Json<TestBody>) -> Result<Json<Value>, ApiError> {
    let key = if body.api_key.trim() == MASK || body.api_key.trim().is_empty() {
        crate::app::section_secret(&state, "jellyfin", "apiKey").await?.unwrap_or_default()
    } else {
        body.api_key.trim().to_string()
    };
    if body.url.trim().is_empty() {
        return Err(ApiError::bad_request("Jellyfin needs a URL"));
    }
    if key.is_empty() {
        return Err(ApiError::bad_request("Jellyfin needs an API key (Dashboard > API Keys in Jellyfin)"));
    }
    let client = JellyfinClient::new(&body.url, &key).map_err(ApiError::bad_request)?;
    let (name, version) = client.system_info().await.map_err(|error| ApiError::bad_request(error.to_string()))?;
    let plugin = client.shokofin_plugin().await.map_err(|error| ApiError::bad_request(error.to_string()))?;
    let link = match &plugin {
        Some(_) => client.shokofin_signalr().await.ok(),
        None => None,
    };
    Ok(Json(json!({
        "serverName": name,
        "version": version,
        "shokofinVersion": plugin.as_ref().and_then(|plugin| field(plugin, "Version")).and_then(Value::as_str),
        "shokofinConnected": link.as_ref().map(link_connected),
    })))
}

/// `GET /api/v3/series/{id}/jellyfin`: what Jellyfin makes of a franchise. Its shows are found by the Shoko IDs
/// Shokofin puts on them (`Shoko Series`: the show's main series; `Shoko Group`: its group), matched against the
/// franchise's Shoko series and the group Shoko Group sync put it in. For each show, the season list and the episode
/// list as Jellyfin sends them to every client, so a client showing less can be told from Jellyfin having less.
pub async fn franchise_view(State(state): State<AppState>, Path(franchise_id): Path<i64>) -> Result<Json<Value>, ApiError> {
    state.store.franchise(franchise_id).await?.ok_or_else(ApiError::not_found)?;
    let client = stored_client(&state)
        .await
        .map_err(ApiError::bad_request)?
        .ok_or_else(|| ApiError::bad_request("Add Jellyfin in Settings > Connect first"))?;
    let mut entries = Vec::new();
    for entry in state.store.entries(franchise_id).await? {
        if let Some(anime) = state.store.anime(entry.aid).await? {
            entries.push(json!({ "aid": anime.aid, "title": anime.main_title, "shokoSeriesId": anime.shoko_series_id }));
        }
    }
    let series: std::collections::HashSet<String> =
        entries.iter().filter_map(|entry| entry["shokoSeriesId"].as_i64()).map(|id| id.to_string()).collect();
    let group = state.store.shoko_group_links().await?.get(&franchise_id).map(i64::to_string);
    let problem = |error: JellyfinError| ApiError::bad_request(format!("Jellyfin: {error}"));
    let provider = |show: &Value, key: &str| -> Option<String> {
        field(show, "ProviderIds").and_then(|ids| field(ids, key)).and_then(Value::as_str).map(str::to_string)
    };
    let matched: Vec<Value> = client
        .shows()
        .await
        .map_err(problem)?
        .into_iter()
        .filter(|show| {
            provider(show, "Shoko Series").is_some_and(|id| series.contains(&id))
                || (group.is_some() && provider(show, "Shoko Group") == group)
        })
        .take(20)
        .collect();
    // Seasons' own counts come only with a user; without one (no users, or a key that can't list them) they are left out.
    let user = client.some_user().await.ok().flatten();
    let mut shows = Vec::new();
    for show in &matched {
        let Some(id) = field(show, "Id").and_then(Value::as_str) else { continue };
        let seasons = client.seasons(id, user.as_deref()).await.map_err(problem)?;
        let episodes = client.episodes(id).await.map_err(problem)?;
        let missing = |episode: &Value| field(episode, "LocationType").and_then(Value::as_str) == Some("Virtual");
        let mut season_rows = Vec::new();
        let mut split = 0usize;
        let (mut no_image, mut poster) = (0usize, 0usize);
        for season in &seasons {
            let season_id = field(season, "Id").and_then(Value::as_str);
            let listed: Vec<&Value> =
                episodes.iter().filter(|episode| field(episode, "SeasonId").and_then(Value::as_str) == season_id).collect();
            // The season's own list, as Jellyfin's web client asks for it.
            let own = match season_id {
                Some(season_id) => client.season_episodes(id, season_id).await.map_err(problem)?,
                None => Vec::new(),
            };
            let own_missing = own.iter().filter(|episode| missing(episode)).count();
            let own_present = own.len() - own_missing;
            let listed_present = listed.len() - listed.iter().filter(|episode| missing(episode)).count();
            split += own_present.saturating_sub(listed_present);
            // The pictures of the episodes there are (missing ones have none to show).
            let kinds: Vec<EpisodeImage> = own.iter().filter(|episode| !missing(episode)).map(episode_image).collect();
            let count = |kind: EpisodeImage| kinds.iter().filter(|found| **found == kind).count();
            // The show's own poster is never an episode's picture. Another tall picture is one too many only in a
            // season of several episodes: a movie's one episode rightly has the movie's poster.
            let season_poster = count(EpisodeImage::ShowPoster) + if kinds.len() > 1 { count(EpisodeImage::PosterShaped) } else { 0 };
            no_image += count(EpisodeImage::None);
            poster += season_poster;
            season_rows.push(json!({
                "images": {
                    "episodes": kinds.len(),
                    "stills": count(EpisodeImage::Still),
                    "none": count(EpisodeImage::None),
                    "showPoster": count(EpisodeImage::ShowPoster),
                    "posterShaped": count(EpisodeImage::PosterShaped),
                    "poster": season_poster,
                },
                "name": field(season, "Name"),
                "number": field(season, "IndexNumber"),
                "childCount": field(season, "ChildCount"),
                "episodes": listed.len(),
                "missing": listed.iter().filter(|episode| missing(episode)).count(),
                "seasonEpisodes": own.len(),
                "seasonMissing": own_missing,
            }));
        }
        let mut by_number: std::collections::BTreeMap<Option<i64>, (usize, usize)> = std::collections::BTreeMap::new();
        for episode in &episodes {
            let slot = by_number.entry(field(episode, "ParentIndexNumber").and_then(Value::as_i64)).or_default();
            slot.0 += 1;
            if missing(episode) {
                slot.1 += 1;
            }
        }
        shows.push(json!({
            "id": id,
            "name": field(show, "Name"),
            "url": client.web_url(id),
            "shokoSeriesId": provider(show, "Shoko Series"),
            "shokoGroupId": provider(show, "Shoko Group"),
            "seasons": season_rows,
            // Episodes a season lists but the show's whole list leaves out: apps that load a show's episodes in one
            // go don't see them. Jellyfin keys the whole list on a show key saved on each episode, which goes stale
            // when episodes move between shows (a regrouping); Refresh Metadata with Replace all metadata saves it again.
            "notInShowList": split,
            // Episodes whose own picture is a poster (the show's, or poster-shaped), and those with none.
            "posterImages": poster,
            "noImages": no_image,
            "episodes": episodes.len(),
            "missing": episodes.iter().filter(|episode| missing(episode)).count(),
            "episodesBySeasonNumber": by_number
                .into_iter()
                .map(|(number, (count, missing))| json!({ "number": number, "episodes": count, "missing": missing }))
                .collect::<Vec<_>>(),
        }));
    }
    Ok(Json(json!({ "entries": entries, "shokoGroupId": group, "shows": shows })))
}

/// Whether Shokofin's live link to Shoko is up.
pub fn link_connected(status: &Value) -> bool {
    field(status, "IsActive").and_then(Value::as_bool).unwrap_or(false)
        || field(status, "State").and_then(Value::as_str) == Some("Connected")
}
