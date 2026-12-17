//! Mapping an unknown queue item by hand (bible, "Queue polling": "An item in the category with no `grab` row
//! (added by hand) is shown as unknown and can be mapped by hand"). Mapping makes it a grab like any other: the queue
//! follows it, hands it to Shoko and verifies it.

use axum::Json;
use axum::extract::{Query, State};
use serde::Deserialize;
use serde_json::{Value, json};
use sonoko_clients::ClientItem;
use sonoko_store::GrabRow;

use crate::{ApiError, AppState};

/// An unknown item by its client and ID.
fn find(state: &AppState, client_id: i64, download_id: &str) -> Option<(String, ClientItem)> {
    let unknown = state.queue.unknown.lock().expect("queue lock");
    unknown
        .iter()
        .find(|(id, _, item)| *id == client_id && item.id.eq_ignore_ascii_case(download_id))
        .map(|(_, name, item)| (name.clone(), item.clone()))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemQuery {
    download_client_id: i64,
    download_id: String,
}

/// `GET /queue/unknown/suggest`: where Sonoko would map the item, read from its name as a release title would be.
pub async fn suggest(State(state): State<AppState>, Query(query): Query<ItemQuery>) -> Result<Json<Value>, ApiError> {
    let (_, item) = find(&state, query.download_client_id, &query.download_id)
        .ok_or_else(|| ApiError::not_found_message("No such unknown item: refresh the queue"))?;
    let Some(parsed) = sonoko_parser::parse_release(&item.name) else {
        return Ok(Json(json!({ "title": item.name })));
    };
    let loaded = crate::search::load(&state, false).await?;
    let mapping = sonoko_decision::map::map_release(&loaded.context.catalog, &parsed).into_iter().next();
    Ok(Json(json!({
        "title": item.name,
        "seriesId": mapping.as_ref().map(|mapping| mapping.franchise_id),
        "episodeIds": mapping.as_ref().map(|mapping| mapping.eids.clone()).unwrap_or_default(),
        "confidence": mapping.as_ref().map(|mapping| mapping.confidence),
        "quality": parsed.quality.quality.name(),
    })))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MapBody {
    download_client_id: i64,
    download_id: String,
    series_id: i64,
    episode_ids: Vec<i64>,
}

/// `POST /queue/unknown/map`: adopts the item as a grab of these episodes.
pub async fn map(State(state): State<AppState>, Json(body): Json<MapBody>) -> Result<Json<Value>, ApiError> {
    let (client_name, item) = find(&state, body.download_client_id, &body.download_id)
        .ok_or_else(|| ApiError::not_found_message("No such unknown item: refresh the queue"))?;
    if body.episode_ids.is_empty() {
        return Err(ApiError::bad_request("Choose the episodes it holds"));
    }
    for eid in &body.episode_ids {
        if state.store.franchise_of_episode(*eid).await? != Some(body.series_id) {
            return Err(ApiError::bad_request(format!("Episode {eid} is not in that series")));
        }
    }
    let row =
        state.store.download_client(body.download_client_id).await?.ok_or_else(|| ApiError::bad_request("Its download client is gone"))?;
    let protocol = if row.implementation == "Sabnzbd" { "usenet" } else { "torrent" };
    let parsed = sonoko_parser::parse_release(&item.name);
    let quality = parsed.as_ref().map_or_else(|| sonoko_parser::parse_quality(&item.name), |parsed| parsed.quality);
    let grab = GrabRow {
        franchise_id: Some(body.series_id),
        eids: body.episode_ids.clone(),
        release_title: item.name.clone(),
        protocol: protocol.into(),
        info_hash: (protocol == "torrent").then(|| item.id.to_lowercase()),
        size: item.size,
        client_id: row.id,
        client_item_id: Some(item.id.clone()),
        quality_id: Some(quality.quality.id().into()),
        release_group: parsed.as_ref().and_then(|parsed| parsed.group.clone()),
        crc32: parsed.as_ref().and_then(|parsed| parsed.crc32.clone()),
        version: i64::from(quality.revision.version),
        trigger: "mapped".into(),
        ..GrabRow::default()
    };
    let id = state.store.insert_grab(&grab).await?;
    state.events.episodes_changed(state.store.set_episodes_status(&body.episode_ids, "grabbed").await?);
    if let Some(grabbed) = state.store.grab(id).await? {
        state.events.publish(crate::events::Event::ReleaseGrabbed {
            grab: crate::events::GrabRef::from(&grabbed),
            quality: Some(quality.quality.name().to_string()),
            download_client: client_name.clone(),
            trigger: "mapped".into(),
        });
    }
    state.queue.unknown.lock().expect("queue lock").retain(|(client, _, known)| !(*client == row.id && known.id == item.id));
    crate::grab::history(
        &state,
        "grabbed",
        Some(body.series_id),
        &body.episode_ids,
        json!({ "grabId": id, "releaseTitle": item.name, "downloadClient": client_name, "downloadClientId": item.id, "eids": body.episode_ids, "trigger": "mapped", "quality": quality.quality.name() }),
    )
    .await;
    crate::queue::poll_soon(&state).await;
    crate::queue::notify(&state).await;
    Ok(Json(json!({ "grabId": id })))
}
