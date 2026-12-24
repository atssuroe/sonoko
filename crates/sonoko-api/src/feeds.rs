//! Torrent RSS feeds (Settings > Indexers > Torrent RSS Feeds): a feed's newest releases join RSS sync beside
//! Prowlarr's indexers, are decided on the same way, and are grabbed for monitored episodes of airing entries.
//!
//! A feed's address is sealed (a private tracker's carries a passkey): it reads back as `********`, with a hint
//! (scheme, host and path) to recognise it by. Releases from a feed carry the indexer ID `-1000 - feed id`, and their
//! `.torrent` is fetched straight from the feed's link, with no credentials but what the link itself holds.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Value, json};
use sonoko_decision::decide::{Protocol, ReleaseInfo};
use sonoko_rss::{FeedItem, RssClient};
use sonoko_store::TorrentFeedRow;

use crate::settings::MASK;
use crate::{ApiError, AppState};

/// Feed releases' indexer IDs count down from here: feed 1 is -1001.
pub const FEED_INDEXER_BASE: i64 = -1000;

pub fn feed_indexer_id(feed_id: i64) -> i64 {
    FEED_INDEXER_BASE - feed_id
}

/// The feed a release came from, by its indexer ID.
pub fn feed_of(indexer_id: i64) -> Option<i64> {
    (indexer_id < FEED_INDEXER_BASE).then(|| FEED_INDEXER_BASE - indexer_id)
}

/// How old a feed's seeder count must be to be believed: a brand-new upload shows 0 until the tracker catches up.
const SEEDERS_KNOWN_AFTER_MINUTES: f64 = 120.0;

/// The address without its query or credentials, to recognise it by.
fn url_hint(address: &str) -> String {
    match url::Url::parse(address) {
        Ok(url) => {
            let port = url.port().map(|port| format!(":{port}")).unwrap_or_default();
            let mut hint = format!("{}://{}{port}{}", url.scheme(), url.host_str().unwrap_or_default(), url.path());
            if url.query().is_some() {
                hint.push_str("?…");
            }
            hint
        }
        Err(_) => String::new(),
    }
}

fn resource(state: &AppState, feed: &TorrentFeedRow) -> Value {
    let address = state.secrets.open(&feed.url_enc).unwrap_or_default();
    json!({
        "id": feed.id,
        "name": feed.name,
        "url": MASK,
        "urlHint": url_hint(&address),
        "enable": feed.enable,
        "priority": feed.priority,
        "seedRatio": feed.seed_ratio,
        "seedTime": feed.seed_time,
        "lastCheckedAt": feed.last_checked_at,
        "lastCount": feed.last_count,
        "lastError": feed.last_error,
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedBody {
    #[serde(default)]
    pub id: Option<i64>,
    pub name: String,
    pub url: String,
    #[serde(default = "yes")]
    pub enable: bool,
    #[serde(default = "default_priority")]
    pub priority: i64,
    #[serde(default)]
    pub seed_ratio: Option<f64>,
    #[serde(default)]
    pub seed_time: Option<i64>,
}

fn yes() -> bool {
    true
}

fn default_priority() -> i64 {
    25
}

/// The feed's address from a body: `********` keeps the stored one.
fn address(state: &AppState, body_url: &str, stored: Option<&TorrentFeedRow>) -> Result<String, ApiError> {
    let given = body_url.trim();
    if given == MASK {
        let stored = stored.ok_or_else(|| ApiError::bad_request("Enter the feed's address"))?;
        return state
            .secrets
            .open(&stored.url_enc)
            .map_err(|_| ApiError::bad_request("The stored address cannot be opened: enter it again"));
    }
    let url = url::Url::parse(given).map_err(|_| ApiError::bad_request("The feed's address is not a URL"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(ApiError::bad_request("The feed's address must start with http:// or https://"));
    }
    Ok(given.to_string())
}

fn checked(body: &FeedBody) -> Result<(), ApiError> {
    if body.name.trim().is_empty() {
        return Err(ApiError::bad_request("Name the feed"));
    }
    if !(1..=50).contains(&body.priority) {
        return Err(ApiError::bad_request("The priority is 1 to 50"));
    }
    if body.seed_ratio.is_some_and(|ratio| !(0.0..=1000.0).contains(&ratio)) {
        return Err(ApiError::bad_request("The seed ratio is 0 to 1000"));
    }
    if body.seed_time.is_some_and(|minutes| !(0..=5_256_000).contains(&minutes)) {
        return Err(ApiError::bad_request("The seed time is 0 to 5256000 minutes"));
    }
    Ok(())
}

pub async fn list(State(state): State<AppState>) -> Result<Json<Vec<Value>>, ApiError> {
    Ok(Json(state.store.torrent_feeds().await?.iter().map(|feed| resource(&state, feed)).collect()))
}

pub async fn add(State(state): State<AppState>, Json(body): Json<FeedBody>) -> Result<Response, ApiError> {
    checked(&body)?;
    let address = address(&state, &body.url, None)?;
    let row = TorrentFeedRow {
        id: 0,
        name: body.name.trim().to_string(),
        url_enc: state.secrets.seal(&address),
        enable: body.enable,
        priority: body.priority,
        seed_ratio: body.seed_ratio,
        seed_time: body.seed_time,
        ..TorrentFeedRow::default()
    };
    let id = state.store.save_torrent_feed(&row).await?;
    let saved = state.store.torrent_feed(id).await?.ok_or_else(ApiError::not_found)?;
    Ok((StatusCode::CREATED, Json(resource(&state, &saved))).into_response())
}

pub async fn edit(State(state): State<AppState>, Path(id): Path<i64>, Json(body): Json<FeedBody>) -> Result<Json<Value>, ApiError> {
    checked(&body)?;
    let stored = state.store.torrent_feed(id).await?.ok_or_else(ApiError::not_found)?;
    let address = address(&state, &body.url, Some(&stored))?;
    let row = TorrentFeedRow {
        name: body.name.trim().to_string(),
        url_enc: state.secrets.seal(&address),
        enable: body.enable,
        priority: body.priority,
        seed_ratio: body.seed_ratio,
        seed_time: body.seed_time,
        ..stored
    };
    state.store.save_torrent_feed(&row).await?;
    let saved = state.store.torrent_feed(id).await?.ok_or_else(ApiError::not_found)?;
    Ok(Json(resource(&state, &saved)))
}

pub async fn delete(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<Value>, ApiError> {
    if !state.store.delete_torrent_feed(id).await? {
        return Err(ApiError::not_found());
    }
    Ok(Json(json!({})))
}

/// `POST /api/v3/torrentfeed/test`: reads the feed (the stored address when `url` is `********` and `id` is given)
/// and answers how many releases it holds, with the newest titles.
pub async fn test(State(state): State<AppState>, Json(body): Json<FeedBody>) -> Result<Json<Value>, ApiError> {
    let stored = match body.id {
        Some(id) if id > 0 => state.store.torrent_feed(id).await?,
        _ => None,
    };
    let address = address(&state, &body.url, stored.as_ref())?;
    let items =
        RssClient::new().fetch(&address).await.map_err(|error| ApiError::bad_request(format!("Could not read the feed: {error}")))?;
    if items.is_empty() {
        return Err(ApiError::bad_request("The feed holds no torrent releases"));
    }
    let titles: Vec<&str> = items.iter().take(5).map(|item| item.title.as_str()).collect();
    Ok(Json(json!({ "count": items.len(), "titles": titles })))
}

/// A feed item as a release Sonoko decides on.
pub(crate) fn release_info(feed: &TorrentFeedRow, item: FeedItem, now: jiff::Timestamp) -> ReleaseInfo {
    let age_minutes = item
        .published
        .as_deref()
        .and_then(|published| published.parse::<jiff::Timestamp>().ok())
        .map(|published| ((now.as_second() - published.as_second()) as f64 / 60.0).max(0.0))
        .unwrap_or(0.0);
    let info_hash = item.info_hash.as_deref().and_then(|hash| sonoko_clients::torrent::magnet_hash(&format!("magnet:?xt=urn:btih:{hash}")));
    let fresh = age_minutes < SEEDERS_KNOWN_AFTER_MINUTES;
    ReleaseInfo {
        guid: format!("feed{}:{}", feed.id, item.guid),
        title: item.title,
        size: item.size,
        protocol: Protocol::Torrent,
        indexer_id: feed_indexer_id(feed.id),
        indexer: feed.name.clone(),
        indexer_priority: feed.priority,
        age_minutes,
        seeders: item.seeders.filter(|_| !fresh),
        leechers: item.leechers.filter(|_| !fresh),
        download_url: item.torrent_url,
        magnet_url: item.magnet_url,
        info_hash,
        info_url: item.info_url,
        publish_date: item.published,
        categories: Vec::new(),
        indexer_flags: 0,
        anidb_aid: None,
        anidb_eid: None,
        audio_languages: None,
    }
}

/// Reads every enabled feed for RSS sync: their releases, and a note for each feed that failed.
pub(crate) async fn read_all(state: &AppState) -> Result<(Vec<ReleaseInfo>, Vec<String>, usize), ApiError> {
    let feeds: Vec<TorrentFeedRow> = state.store.torrent_feeds().await?.into_iter().filter(|feed| feed.enable).collect();
    let client = RssClient::new();
    let now = jiff::Timestamp::now();
    let mut releases = Vec::new();
    let mut failures = Vec::new();
    for feed in &feeds {
        let address = match state.secrets.open(&feed.url_enc) {
            Ok(address) => address,
            Err(_) => {
                let reason = "its address cannot be opened: enter it again";
                state.store.set_torrent_feed_checked(feed.id, None, Some(reason)).await?;
                failures.push(format!("{}: {reason}", feed.name));
                continue;
            }
        };
        match client.fetch(&address).await {
            Ok(items) => {
                state.store.set_torrent_feed_checked(feed.id, Some(items.len() as i64), None).await?;
                releases.extend(items.into_iter().map(|item| release_info(feed, item, now)));
            }
            Err(error) => {
                let reason = error.to_string();
                state.store.set_torrent_feed_checked(feed.id, None, Some(&reason)).await?;
                failures.push(format!("{}: {reason}", feed.name));
            }
        }
    }
    Ok((releases, failures, feeds.len()))
}

/// The seeding limits for a torrent grabbed from a feed, where the feed sets its own.
pub(crate) async fn seed_limits(state: &AppState, indexer_id: i64) -> (Option<f64>, Option<i64>) {
    let Some(feed_id) = feed_of(indexer_id) else { return (None, None) };
    match state.store.torrent_feed(feed_id).await {
        Ok(Some(feed)) => (feed.seed_ratio, feed.seed_time),
        _ => (None, None),
    }
}

/// Fetches a feed release's `.torrent` (or answers its magnet link).
pub(crate) async fn download(release: &ReleaseInfo) -> Result<sonoko_prowlarr::Download, ApiError> {
    if let Some(link) = release.download_url.as_deref().filter(|link| !link.starts_with("magnet:")) {
        match RssClient::new().download(link).await {
            Ok(bytes) => return Ok(sonoko_prowlarr::Download::File(bytes)),
            Err(error) => {
                if let Some(magnet) = &release.magnet_url {
                    tracing::warn!(%error, "could not fetch the torrent from the feed; using its magnet link");
                    return Ok(sonoko_prowlarr::Download::Magnet(magnet.clone()));
                }
                return Err(ApiError::bad_request(format!("Could not fetch the torrent from {}: {error}", release.indexer)));
            }
        }
    }
    let magnet = release
        .magnet_url
        .clone()
        .or_else(|| release.download_url.clone())
        .ok_or_else(|| ApiError::bad_request("The release has no download link"))?;
    Ok(sonoko_prowlarr::Download::Magnet(magnet))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hints_leave_out_passkeys() {
        assert_eq!(url_hint("https://tracker.example/rss?passkey=abc"), "https://tracker.example/rss?…");
        assert_eq!(url_hint("https://user:pw@nyaa.si/rss"), "https://nyaa.si/rss");
        assert_eq!(url_hint("http://192.168.1.5:9117/feed"), "http://192.168.1.5:9117/feed");
        assert_eq!(feed_of(feed_indexer_id(7)), Some(7));
        assert_eq!(feed_of(-1), None);
        assert_eq!(feed_of(3), None);
    }

    #[test]
    fn a_fresh_upload_has_no_seeder_count_yet() {
        let feed = TorrentFeedRow { id: 2, name: "Nyaa".into(), priority: 10, ..Default::default() };
        let now: jiff::Timestamp = "2026-12-24T17:00:00Z".parse().unwrap();
        let item = |published: &str| FeedItem {
            title: "[Group] Show - 01 (1080p).mkv".into(),
            guid: "https://nyaa.si/view/1".into(),
            torrent_url: Some("https://nyaa.si/download/1.torrent".into()),
            info_hash: Some("2OAUJV457GTGHNXAJGL2MGTTJFXSGSPU".into()),
            seeders: Some(0),
            published: Some(published.into()),
            ..FeedItem::default()
        };
        let fresh = release_info(&feed, item("2026-12-24T16:30:00Z"), now);
        assert_eq!((fresh.seeders, fresh.age_minutes, fresh.indexer_id), (None, 30.0, -1002));
        assert_eq!(fresh.guid, "feed2:https://nyaa.si/view/1");
        assert_eq!(fresh.info_hash.as_deref(), Some("d38144d79df9a663b6e04997a61a73496f2349f4"));
        let old = release_info(&feed, item("2026-12-24T12:00:00Z"), now);
        assert_eq!(old.seeders, Some(0));
    }
}
