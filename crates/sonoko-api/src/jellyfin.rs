//! What Sonoko reads from Jellyfin and the Shokofin plugin inside it, through `sonoko-jellyfin`: the stored connection,
//! its test, and the franchise page's Jellyfin view.
//!
//! The connection is the `jellyfin` settings section (Settings > Connect > Jellyfin): a URL and an API key made in
//! Jellyfin (Dashboard > API Keys), sealed when stored.

use axum::Json;
use axum::extract::{Path, State};
use serde::Deserialize;
use serde_json::{Value, json};
use sonoko_jellyfin::{EpisodeImage, JellyfinError, episode_image};
pub use sonoko_jellyfin::{JellyfinClient, field, link_connected};

use crate::settings::MASK;
use crate::{ApiError, AppState};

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
