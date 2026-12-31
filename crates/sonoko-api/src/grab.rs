//! Grabbing (M4; bible, "Grab path"): the release is fetched from Prowlarr and handed to a download client. The
//! client's ID for it (SABnzbd's `nzo_id`, or the torrent's info hash, worked out before the add) is stored with the
//! grab, which the queue then follows to the hand-off.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::State;
use serde::Deserialize;
use serde_json::{Value, json};
use sonoko_clients::{AddOptions, DownloadClient, Payload};
use sonoko_decision::decide::{Decision, Protocol};
use sonoko_prowlarr::Download;
use sonoko_store::{DownloadClientRow, GrabRow};

use crate::events::{Event, GrabRef};
use crate::{ApiError, AppState};

/// How long search results can be grabbed by guid (Sonarr keeps them 30 minutes).
const KEEP_FOR: Duration = Duration::from_secs(30 * 60);

/// When a decision was made, and the decision.
type Remembered = (Instant, Decision);

/// Decisions from recent searches, by (guid, indexer), so `POST /release` can grab one.
#[derive(Clone, Default)]
pub struct ReleaseCache {
    inner: Arc<Mutex<HashMap<(String, i64), Remembered>>>,
}

impl ReleaseCache {
    pub fn remember(&self, decisions: &[Decision]) {
        let mut inner = self.inner.lock().expect("release cache lock");
        inner.retain(|_, (at, _)| at.elapsed() < KEEP_FOR);
        for decision in decisions {
            inner.insert((decision.release.guid.clone(), decision.release.indexer_id), (Instant::now(), decision.clone()));
        }
    }

    fn get(&self, guid: &str, indexer_id: i64) -> Option<Decision> {
        let inner = self.inner.lock().expect("release cache lock");
        inner.get(&(guid.to_string(), indexer_id)).filter(|(at, _)| at.elapsed() < KEEP_FOR).map(|(_, decision)| decision.clone())
    }
}

/// The client a release goes to: the one asked for, else the enabled client for its protocol with the lowest
/// priority number.
async fn choose_client(state: &AppState, protocol: Protocol, wanted: Option<i64>) -> Result<DownloadClientRow, ApiError> {
    let implementation = match protocol {
        Protocol::Usenet => "Sabnzbd",
        Protocol::Torrent => "QBittorrent",
    };
    let mut clients: Vec<DownloadClientRow> =
        state.store.download_clients().await?.into_iter().filter(|client| client.implementation == implementation).collect();
    if let Some(id) = wanted {
        return clients
            .into_iter()
            .find(|client| client.id == id)
            .ok_or_else(|| ApiError::bad_request(format!("Download client {id} does not take {} releases", protocol.name())));
    }
    clients.retain(|client| client.enable);
    clients.sort_by_key(|client| (client.priority, client.id));
    clients.into_iter().next().ok_or_else(|| {
        ApiError::bad_request(format!(
            "No enabled download client takes {} releases: add one in Settings > Download Clients",
            protocol.name()
        ))
    })
}

pub(crate) async fn client_for(state: &AppState, row: &DownloadClientRow) -> Result<DownloadClient, ApiError> {
    let settings = crate::integrations::client_settings(state, row).map_err(ApiError::bad_request)?;
    DownloadClient::new(settings).map_err(|error| ApiError::internal(error.to_string()))
}

/// A torrent's seeding limits: the torrent RSS feed's own, else the download client's Seed Ratio and Seed Time (both
/// optional; 0 or empty means none). The client stops the torrent once either is reached.
pub(crate) async fn seed_limits(state: &AppState, indexer_id: i64, client: &DownloadClientRow) -> (Option<f64>, Option<i64>) {
    let (feed_ratio, feed_time) = crate::feeds::seed_limits(state, indexer_id).await;
    let values: serde_json::Map<String, Value> = serde_json::from_str(&client.settings_json).unwrap_or_default();
    let client_ratio = match values.get("seedRatio") {
        Some(Value::String(text)) => text.trim().parse::<f64>().ok(),
        Some(value) => value.as_f64(),
        None => None,
    };
    let client_time = values.get("seedTime").and_then(Value::as_i64);
    let ratio = feed_ratio.or(client_ratio).filter(|ratio| *ratio > 0.0);
    let time = feed_time.or(client_time).filter(|minutes| *minutes > 0);
    (ratio, time)
}

/// When a release was published, from its age. Indexers with no date report an age of 0 or less.
fn published_at(age_minutes: f64) -> Option<String> {
    #[allow(clippy::cast_possible_truncation)]
    let seconds = (age_minutes * 60.0) as i64;
    (seconds > 0).then(|| sonoko_store::format_time(time::OffsetDateTime::now_utc() - time::Duration::seconds(seconds)))
}

/// SABnzbd's priority (bible): recently aired → high, upgrade → low, else normal.
async fn priority(state: &AppState, eids: &[i64]) -> i64 {
    let Ok(episodes) = state.store.catalog_episodes().await else { return 0 };
    let mine: Vec<_> = episodes.iter().filter(|episode| eids.contains(&episode.eid)).collect();
    if mine.iter().any(|episode| episode.status == "have") {
        return -1;
    }
    let fortnight_ago =
        jiff::Timestamp::now().checked_sub(jiff::SignedDuration::from_hours(14 * 24)).map(|at| at.to_string()).unwrap_or_default();
    // Recent by the release the franchise's audio rule names: a new dub of an old episode is recent too.
    let dubbed = match mine.first() {
        Some(episode) => {
            crate::search::audio_rule(state, episode.franchise_id).await.is_ok_and(|rule| crate::releases::kind_of(rule) == "dub")
        }
        None => false,
    };
    let dubs = if dubbed { state.store.release_times("dub").await.unwrap_or_default() } else { HashMap::new() };
    let recent = mine.iter().any(|episode| {
        episode.air_date.as_deref().is_some_and(|date| date >= &fortnight_ago[..10])
            || dubs.get(&episode.eid).is_some_and(|at| at.as_str() >= fortnight_ago.as_str())
    });
    i64::from(recent)
}

/// Grabs a decided release: fetches it, adds it to a client, records the grab and history, and marks its episodes
/// grabbed. `eids` overrides the mapping's episodes.
pub async fn grab(
    state: &AppState,
    decision: &Decision,
    eids: Option<Vec<i64>>,
    client_id: Option<i64>,
    trigger: &str,
) -> Result<GrabRow, ApiError> {
    let release = &decision.release;
    let mapping = decision.mapping.as_ref();
    let eids = eids.filter(|eids| !eids.is_empty()).or_else(|| mapping.map(|mapping| mapping.eids.clone())).unwrap_or_default();
    if eids.is_empty() {
        return Err(ApiError::bad_request("The release is not mapped to any episode: choose the episodes to grab it for"));
    }
    let franchise_id = match mapping {
        Some(mapping) => Some(mapping.franchise_id),
        None => state.store.franchise_of_episode(eids[0]).await?,
    };
    let client_row = choose_client(state, release.protocol, client_id).await?;
    let client = client_for(state, &client_row).await?;
    let link = release
        .download_url
        .clone()
        .or_else(|| release.magnet_url.clone())
        .ok_or_else(|| ApiError::bad_request("The release has no download link"))?;
    let download = if crate::feeds::feed_of(release.indexer_id).is_some() {
        // Straight from the torrent RSS feed's link: no credentials but what the link holds.
        crate::feeds::download(release).await?
    } else if release.indexer_id == crate::search::TOSHO_INDEXER_ID {
        // Straight from Anime Tosho, with no credentials: never through Prowlarr, whose API key must not leave it.
        tosho_download(state, release, &link).await?
    } else {
        let prowlarr = crate::search::prowlarr(state).await?;
        prowlarr
            .download(&link)
            .await
            .map_err(|error| ApiError::bad_request(format!("Could not fetch the release from Prowlarr: {error}")))?
    };
    let payload = match (release.protocol, download) {
        (Protocol::Usenet, Download::File(bytes)) => Payload::Nzb(bytes),
        (Protocol::Usenet, Download::Magnet(_)) => {
            return Err(ApiError::bad_request("Prowlarr answered a magnet link for a usenet release"));
        }
        (Protocol::Torrent, Download::File(bytes)) if bytes.starts_with(b"magnet:") => {
            Payload::Magnet(String::from_utf8_lossy(&bytes).trim().to_string())
        }
        (Protocol::Torrent, Download::File(bytes)) => Payload::Torrent(bytes),
        (Protocol::Torrent, Download::Magnet(uri)) => Payload::Magnet(uri),
    };
    let info_hash = match &payload {
        Payload::Torrent(bytes) => sonoko_clients::torrent::info_hash(bytes),
        Payload::Magnet(uri) => sonoko_clients::torrent::magnet_hash(uri),
        Payload::Nzb(_) => None,
    };
    if release.protocol == Protocol::Torrent && info_hash.is_none() {
        return Err(ApiError::bad_request("Prowlarr's file is not a valid torrent"));
    }
    let parsed = decision.parsed.as_ref();
    let row = GrabRow {
        franchise_id,
        eids: eids.clone(),
        release_title: release.title.clone(),
        protocol: release.protocol.name().into(),
        indexer_id: Some(release.indexer_id),
        indexer: Some(release.indexer.clone()),
        guid: Some(release.guid.clone()),
        info_hash: info_hash.clone(),
        size: release.size,
        client_id: client_row.id,
        // Known before the add for torrents.
        client_item_id: info_hash.clone(),
        quality_id: Some(decision.quality.quality.id().into()),
        custom_format_score: decision.custom_format_score,
        release_group: parsed.and_then(|parsed| parsed.group.clone()),
        crc32: parsed.and_then(|parsed| parsed.crc32.clone()),
        version: i64::from(decision.quality.revision.version),
        trigger: trigger.into(),
        published_at: published_at(release.age_minutes),
        ..GrabRow::default()
    };
    let id = state.store.insert_grab(&row).await?;
    let (ratio_limit, seeding_time_limit) =
        if release.protocol == Protocol::Torrent { seed_limits(state, release.indexer_id, &client_row).await } else { (None, None) };
    let options =
        AddOptions { title: release.title.clone(), priority: priority(state, &eids).await, grab_id: id, ratio_limit, seeding_time_limit };
    let client_item = match client.add(payload, &options).await {
        Ok(item) => item,
        Err(error) => {
            let reason = format!("{} refused the release: {error}", client_row.name);
            state.store.set_grab_state(id, "failed", Some(&reason)).await?;
            history(state, "grabFailed", franchise_id, &eids, json!({ "releaseTitle": release.title, "grabId": id, "reason": reason }))
                .await;
            return Err(ApiError::bad_request(reason));
        }
    };
    state.store.set_grab_client_item(id, &client_item).await?;
    state.events.episodes_changed(state.store.set_episodes_status(&eids, "grabbed").await?);
    if let Some(grabbed) = state.store.grab(id).await? {
        state.events.publish(Event::ReleaseGrabbed {
            grab: GrabRef::from(&grabbed),
            quality: Some(decision.quality.quality.name().to_string()),
            download_client: client_row.name.clone(),
            trigger: trigger.to_string(),
        });
    }
    history(
        state,
        "grabbed",
        franchise_id,
        &eids,
        json!({
            "grabId": id,
            "releaseTitle": release.title,
            "guid": release.guid,
            "indexer": release.indexer,
            "protocol": release.protocol.name(),
            "quality": decision.quality.quality.name(),
            "customFormatScore": decision.custom_format_score,
            "downloadClient": client_row.name,
            "downloadClientId": client_item,
            "eids": eids,
            "trigger": trigger,
            "size": release.size,
        }),
    )
    .await;
    // Follow it from now on.
    crate::queue::poll_soon(state).await;
    crate::queue::notify(state).await;
    Ok(state.store.grab(id).await?.unwrap_or(row))
}

/// Fetches an Anime Tosho release: its `.torrent` or NZB, falling back to the magnet link when the torrent cannot be
/// fetched.
async fn tosho_download(state: &AppState, release: &sonoko_decision::decide::ReleaseInfo, link: &str) -> Result<Download, ApiError> {
    if link.starts_with("magnet:") {
        return Ok(Download::Magnet(link.to_string()));
    }
    let section = crate::app::read_section(state, "indexer").await?;
    let url = section["animeToshoUrl"].as_str().unwrap_or(sonoko_tosho::DEFAULT_URL).trim().to_string();
    let tosho = crate::search::tosho_client(&url).map_err(ApiError::bad_request)?;
    match tosho.download(link).await {
        Ok(bytes) => Ok(Download::File(bytes)),
        Err(error) => match (&release.protocol, &release.magnet_url) {
            (Protocol::Torrent, Some(magnet)) => {
                tracing::warn!(%error, "could not fetch the torrent from Anime Tosho; using its magnet link");
                Ok(Download::Magnet(magnet.clone()))
            }
            _ => Err(ApiError::bad_request(format!("Could not fetch the release from Anime Tosho: {error}"))),
        },
    }
}

/// Records a history event, logging (not failing) when it cannot be written.
pub(crate) async fn history(state: &AppState, event: &str, franchise_id: Option<i64>, eids: &[i64], data: Value) {
    if let Err(error) = state.store.record_history(event, franchise_id, eids.first().copied(), &data.to_string()).await {
        tracing::warn!(%error, event, "could not record history");
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrabBody {
    guid: String,
    indexer_id: i64,
    #[serde(default)]
    r#override: Option<OverrideBody>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct OverrideBody {
    episode_ids: Vec<i64>,
    download_client_id: Option<i64>,
}

/// `POST /release`: grabs a release from a recent search, even a rejected one (as in Sonarr).
pub async fn post_release(State(state): State<AppState>, Json(body): Json<GrabBody>) -> Result<Json<Value>, ApiError> {
    let decision = state
        .releases
        .get(&body.guid, body.indexer_id)
        .ok_or_else(|| ApiError::not_found_message("Couldn't find the release in the cache: search again"))?;
    let override_body = body.r#override.unwrap_or_default();
    let grabbed = grab(&state, &decision, Some(override_body.episode_ids), override_body.download_client_id, "manual").await?;
    Ok(Json(json!({ "guid": body.guid, "indexerId": body.indexer_id, "grabId": grabbed.id, "downloadClientId": grabbed.client_item_id })))
}
