//! Activity (M4): the queue, history and blocklist in Sonarr's shapes for the ported UI, plus Sonoko's own actions
//! (pick a target folder, notify Shoko again) and the Duplicates page's data.

use std::collections::{BTreeMap, HashMap};

use axum::Json;
use axum::extract::{Path, Query, State};
use serde::Deserialize;
use serde_json::{Value, json};
use sonoko_store::{GrabRow, HistoryRow};

use crate::grab::history;
use crate::{ApiError, AppState};

fn quality_json(id: Option<i64>, version: i64) -> Value {
    let quality = id.and_then(|id| sonoko_parser::Quality::from_id(i32::try_from(id).ok()?)).unwrap_or(sonoko_parser::Quality::Unknown);
    json!({
        "quality": { "id": quality.id(), "name": quality.name(), "resolution": quality.resolution() },
        "revision": { "version": version, "real": 0, "isRepack": false },
    })
}

fn hms(seconds: i64) -> String {
    format!("{:02}:{:02}:{:02}", seconds / 3600, (seconds / 60) % 60, seconds % 60)
}

/// Sonarr's tracked-download state and status for a grab, with the bible's grab state in a message.
fn tracked(grab: &GrabRow) -> (&'static str, &'static str, Vec<Value>) {
    let message = |title: &str, text: String| vec![json!({ "title": title, "messages": [text] })];
    match grab.state.as_str() {
        // Sonoko: Seed, then move. The torrent seeds until the client stops it, then moves to Shoko.
        "grabbed" | "downloading" if grab.client_status.as_deref() == Some("completed") && grab.seeding => (
            "importPending",
            "ok",
            message("Seeding", "Seeding until the download client stops it at its seeding limits; then it moves to Shoko".into()),
        ),
        "grabbed" | "downloading" if grab.client_status.as_deref() == Some("completed") => {
            ("importPending", "ok", message("Hand-off", "Placing it in a Shoko managed folder".into()))
        }
        "grabbed" | "downloading" => ("downloading", "ok", Vec::new()),
        "placed" => ("importPending", "ok", message("Shoko", "Placed in a Shoko folder; waiting for Shoko to hash it".into())),
        "hashing" => ("importing", "ok", message("Shoko", "Shoko is identifying it".into())),
        "needs_target" => ("importBlocked", "warning", message("Hand-off", "No Shoko managed folder to place it in: pick one".into())),
        "import_blocked" => (
            "importBlocked",
            "warning",
            message(
                "Hand-off",
                format!("{}. Sonoko tries again every minute; the download is kept", grab.failure_reason.clone().unwrap_or_default()),
            ),
        ),
        "unrecognized" => (
            "importBlocked",
            "warning",
            message("Shoko", grab.failure_reason.clone().unwrap_or_else(|| "Shoko did not identify it".into())),
        ),
        "verified_other" => (
            "importBlocked",
            "warning",
            message(
                "Shoko",
                "Shoko linked it to none of the episodes it was grabbed for: check it in Shoko, or remove it from the queue".into(),
            ),
        ),
        "verified" => ("imported", "ok", Vec::new()),
        // Sonoko: a hardlinked torrent whose library links the clean-up removed; only the client has its files.
        "orphaned_language" => (
            "orphanedLanguage",
            "warning",
            message(
                "Orphaned (wrong language)",
                "Its files lacked the wanted audio, so their hardlinks left Shoko's library. Only the download client has a copy".into(),
            ),
        ),
        "orphaned_duplicate" => (
            "orphanedDuplicate",
            "warning",
            message(
                "Orphaned (duplicate)",
                "Shoko keeps better files of its episodes, so its hardlinks left the library. Only the download client has a copy".into(),
            ),
        ),
        _ => ("failed", "error", message("Failed", grab.failure_reason.clone().unwrap_or_default())),
    }
}

async fn client_names(state: &AppState) -> Result<HashMap<i64, String>, ApiError> {
    Ok(state.store.download_clients().await?.into_iter().map(|client| (client.id, client.name)).collect())
}

/// The UI's season (an entry's position) of each of these episodes. Only these: the queue is refreshed every few
/// seconds, and reading the whole catalog for it took seconds on a large library.
async fn seasons_of(state: &AppState, grabs: &[&GrabRow]) -> Result<HashMap<i64, i64>, ApiError> {
    let eids: Vec<i64> = grabs.iter().flat_map(|grab| grab.eids.iter().copied()).collect();
    Ok(sonoko_store::entry_positions(&mut *state.store.pool().acquire().await?, &eids).await?)
}

/// A grab as a queue record.
fn queue_record(grab: &GrabRow, clients: &HashMap<i64, String>, seasons: &HashMap<i64, i64>) -> Value {
    let mut by_season: BTreeMap<i64, i64> = BTreeMap::new();
    for eid in &grab.eids {
        *by_season.entry(seasons.get(eid).copied().unwrap_or(0)).or_default() += 1;
    }
    let season_list: Vec<Value> = by_season
        .into_iter()
        .map(|(season, count)| json!({ "seasonNumber": season, "episodeCount": count, "episodesWithFilesCount": 0 }))
        .collect();
    let (tracked_state, tracked_status, messages) = tracked(grab);
    // From the client's own progress: its sizes can differ from the indexer's.
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    let size_left =
        if grab.client_status.is_some() { (grab.size as f64 * (1.0 - grab.progress.clamp(0.0, 1.0))).round() as i64 } else { grab.size };
    json!({
        "id": grab.id,
        "seriesId": grab.franchise_id,
        "episodeIds": grab.eids,
        "episodeId": grab.eids.first(),
        "title": grab.release_title,
        "size": grab.size,
        "sizeleft": size_left,
        "sizeLeft": size_left,
        "timeleft": grab.eta_seconds.map(hms),
        "timeLeft": grab.eta_seconds.map(hms),
        "estimatedCompletionTime": grab.eta_seconds.map(|seconds| jiff::Timestamp::now().checked_add(jiff::SignedDuration::from_secs(seconds)).map(|at| at.to_string()).unwrap_or_default()),
        "added": grab.grabbed_at,
        "status": grab.client_status.clone().unwrap_or_else(|| "queued".into()),
        "trackedDownloadStatus": tracked_status,
        "trackedDownloadState": tracked_state,
        "statusMessages": messages,
        "errorMessage": grab.failure_reason,
        "downloadId": grab.client_item_id,
        "protocol": grab.protocol,
        "downloadClient": clients.get(&grab.client_id).cloned().unwrap_or_default(),
        "downloadClientHasPostImportCategory": false,
        "indexer": grab.indexer,
        "outputPath": grab.output_path,
        "quality": quality_json(grab.quality_id, grab.version),
        "customFormats": [],
        "customFormatScore": grab.custom_format_score,
        "languages": [{ "id": 8, "name": "Japanese" }],
        "episodesWithFilesCount": 0,
        "isFullSeason": grab.eids.len() > 2,
        "seasons": season_list,
        // Sonoko: the bible's grab state and the hand-off.
        "grabState": grab.state,
        "progress": grab.progress,
        "targetFolderId": grab.target_folder_id,
        "placedPaths": grab.placed_paths,
        "shokoFileIds": grab.shoko_file_ids,
    })
}

/// Grabs the queue shows: everything not finished, and finished ones that need a look.
async fn queue_grabs(state: &AppState) -> Result<Vec<GrabRow>, ApiError> {
    let mut grabs = state.store.active_grabs().await?;
    let dismissed = state.store.dismissed_grabs().await?;
    for grab in state.store.recent_grabs(200).await? {
        if dismissed.contains(&grab.id) {
            continue;
        }
        let orphaned = matches!(grab.state.as_str(), "orphaned_language" | "orphaned_duplicate") && !grab.client_removed;
        if (orphaned || matches!(grab.state.as_str(), "unrecognized" | "verified_other")) && !grabs.iter().any(|have| have.id == grab.id) {
            grabs.push(grab);
        }
    }
    grabs.sort_by_key(|grab| std::cmp::Reverse(grab.id));
    Ok(grabs)
}

fn unknown_records(state: &AppState) -> Vec<Value> {
    let unknown = state.queue.unknown.lock().expect("queue lock").clone();
    unknown
        .iter()
        .enumerate()
        .map(|(index, (client_id, client, item))| {
            json!({
                "id": -(i64::try_from(index).unwrap_or(0) + 1),
                "downloadClientId": client_id,
                "title": item.name,
                "size": item.size,
                "sizeleft": item.left,
                "sizeLeft": item.left,
                "timeleft": item.eta_seconds.map(hms),
                "timeLeft": item.eta_seconds.map(hms),
                "status": format!("{:?}", item.status).to_lowercase(),
                "trackedDownloadStatus": "warning",
                "trackedDownloadState": "downloading",
                "statusMessages": [{ "title": "Unknown", "messages": ["Not grabbed by Sonoko: in Sonoko's category, but added by hand"] }],
                "downloadId": item.id,
                "downloadClient": client,
                "episodeIds": [],
                "seasons": [],
                "quality": quality_json(None, 1),
                "customFormats": [],
                "customFormatScore": 0,
                "languages": [],
                "protocol": if item.id.starts_with("SABnzbd") { "usenet" } else { "torrent" },
                "grabState": "unknown",
            })
        })
        .collect()
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Paging {
    #[serde(default = "first_page")]
    page: i64,
    #[serde(default = "page_size")]
    page_size: i64,
    /// Absent means included: the UI's "All" filter sends nothing, "Exclude unknown" sends `false`.
    #[serde(default)]
    include_unknown_series_items: Option<bool>,
    #[serde(default)]
    sort_key: Option<String>,
    #[serde(default)]
    sort_direction: Option<String>,
    #[serde(default)]
    series_id: Option<i64>,
    #[serde(default)]
    episode_id: Option<i64>,
    #[serde(default)]
    event_type: Option<String>,
}

fn first_page() -> i64 {
    1
}

fn page_size() -> i64 {
    20
}

fn paged(paging: &Paging, total: usize, records: Vec<Value>) -> Value {
    json!({
        "page": paging.page,
        "pageSize": paging.page_size,
        "sortKey": paging.sort_key.clone().unwrap_or_else(|| "timeleft".into()),
        "sortDirection": paging.sort_direction.clone().unwrap_or_else(|| "ascending".into()),
        "totalRecords": total,
        "records": records,
    })
}

/// `GET /queue`.
pub async fn queue(State(state): State<AppState>, Query(paging): Query<Paging>) -> Result<Json<Value>, ApiError> {
    let clients = client_names(&state).await?;
    let grabs = queue_grabs(&state).await?;
    let seasons = seasons_of(&state, &grabs.iter().collect::<Vec<_>>()).await?;
    let mut records: Vec<Value> = grabs.iter().map(|grab| queue_record(grab, &clients, &seasons)).collect();
    if paging.include_unknown_series_items.unwrap_or(true) {
        records.extend(unknown_records(&state));
    }
    let total = records.len();
    let size = usize::try_from(paging.page_size.max(1)).unwrap_or(20);
    let start = usize::try_from((paging.page - 1).max(0)).unwrap_or(0) * size;
    let page: Vec<Value> = records.into_iter().skip(start).take(size).collect();
    Ok(Json(paged(&paging, total, page)))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetailsQuery {
    series_id: Option<i64>,
    #[serde(default)]
    episode_ids: Option<String>,
}

/// `GET /queue/details`: the queue for a franchise or some episodes (unpaged), for episode rows' status icons.
pub async fn details(State(state): State<AppState>, Query(query): Query<DetailsQuery>) -> Result<Json<Vec<Value>>, ApiError> {
    let clients = client_names(&state).await?;
    let grabs = queue_grabs(&state).await?;
    let seasons = seasons_of(&state, &grabs.iter().collect::<Vec<_>>()).await?;
    let wanted: Vec<i64> = query.episode_ids.as_deref().unwrap_or("").split(',').filter_map(|id| id.trim().parse().ok()).collect();
    Ok(Json(
        grabs
            .iter()
            .filter(|grab| query.series_id.is_none_or(|id| grab.franchise_id == Some(id)))
            .filter(|grab| wanted.is_empty() || grab.eids.iter().any(|eid| wanted.contains(eid)))
            .map(|grab| queue_record(grab, &clients, &seasons))
            .collect(),
    ))
}

/// `GET /queue/status`: the counts the sidebar badge shows.
pub async fn status(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    status_value(&state).await.map(Json)
}

pub(crate) async fn status_value(state: &AppState) -> Result<Value, ApiError> {
    let grabs = queue_grabs(state).await?;
    let unknown = state.queue.unknown.lock().expect("queue lock").len();
    let errors = grabs.iter().any(|grab| tracked(grab).1 == "error");
    let warnings = grabs.iter().any(|grab| tracked(grab).1 == "warning");
    Ok(json!({
        "totalCount": grabs.len() + unknown, "count": grabs.len(), "unknownCount": unknown,
        "errors": errors, "warnings": warnings, "unknownErrors": false, "unknownWarnings": unknown > 0,
    }))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoveQuery {
    #[serde(default = "yes")]
    remove_from_client: bool,
    #[serde(default)]
    blocklist: bool,
    #[serde(default)]
    skip_redownload: bool,
    /// Sonarr's newer form: none | blocklistAndSearch | blocklistOnly | doNotBlocklist.
    #[serde(default)]
    blocklist_method: Option<String>,
    /// Sonarr's newer form: removeFromClient | changeCategory | ignore. Sonoko does not change categories, so that
    /// leaves the item in the client, as ignore does.
    #[serde(default)]
    removal_method: Option<String>,
}

fn yes() -> bool {
    true
}

async fn remove_one(state: &AppState, id: i64, options: &RemoveQuery) -> Result<(), ApiError> {
    let grab = state.store.grab(id).await?.ok_or_else(ApiError::not_found)?;
    let (blocklist, search) = match options.blocklist_method.as_deref() {
        Some("blocklistAndSearch") => (true, true),
        Some("blocklistOnly") => (true, false),
        Some(_) => (false, false),
        None => (options.blocklist, options.blocklist && !options.skip_redownload),
    };
    let remove_from_client = match options.removal_method.as_deref() {
        Some(method) => method == "removeFromClient",
        None => options.remove_from_client,
    };
    if remove_from_client
        && let (Some(item), Some(row)) = (grab.client_item_id.as_deref(), state.store.download_client(grab.client_id).await?)
        && !grab.client_removed
    {
        let client = crate::grab::client_for(state, &row).await?;
        client
            .remove(item, grab.protocol == "usenet")
            .await
            .map_err(|error| ApiError::bad_request(format!("{} did not remove it: {error}", row.name)))?;
        state.store.set_grab_client_removed(id).await?;
    }
    if blocklist {
        state
            .store
            .add_blocklist(
                grab.franchise_id,
                &grab.release_title,
                grab.guid.as_deref(),
                grab.info_hash.as_deref(),
                "Removed from the queue and blocklisted",
            )
            .await?;
    }
    if matches!(grab.state.as_str(), "verified" | "verified_other") {
        // Its files are in Shoko: it only leaves the queue.
        state.store.dismiss_grab(id).await?;
    } else {
        state.store.set_grab_state(id, "removed", Some("Removed from the queue")).await?;
        state.events.episodes_changed(state.store.set_episodes_status(&grab.eids, "missing").await?);
    }
    history(
        state,
        "downloadRemoved",
        grab.franchise_id,
        &grab.eids,
        json!({ "grabId": id, "releaseTitle": grab.release_title, "blocklisted": blocklist }),
    )
    .await;
    if search && !grab.eids.is_empty() {
        let job = sonoko_jobs::NewJob::new("EpisodeSearch").payload(json!({ "episodeIds": grab.eids }));
        let _ = state.jobs.enqueue(job).await;
    }
    crate::queue::notify(state).await;
    Ok(())
}

/// `DELETE /queue/{id}`.
pub async fn remove(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(options): Query<RemoveQuery>,
) -> Result<Json<Value>, ApiError> {
    remove_one(&state, id, &options).await?;
    Ok(Json(json!({})))
}

#[derive(Debug, Deserialize)]
pub struct Ids {
    ids: Vec<i64>,
}

/// `DELETE /queue/bulk`.
pub async fn remove_bulk(
    State(state): State<AppState>,
    Query(options): Query<RemoveQuery>,
    Json(body): Json<Ids>,
) -> Result<Json<Value>, ApiError> {
    for id in body.ids {
        remove_one(&state, id, &options).await?;
    }
    Ok(Json(json!({})))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetBody {
    managed_folder_id: i64,
}

/// `PUT /queue/{id}/target`: a grab waiting for a target goes to this managed folder.
pub async fn set_target(State(state): State<AppState>, Path(id): Path<i64>, Json(body): Json<TargetBody>) -> Result<Json<Value>, ApiError> {
    let grab = state.store.grab(id).await?.ok_or_else(ApiError::not_found)?;
    if grab.state != "needs_target" {
        return Err(ApiError::bad_request("Only a download waiting for a target can be given one"));
    }
    if !state.store.folders().await?.iter().any(|folder| folder.id == body.managed_folder_id) {
        return Err(ApiError::bad_request("No such Shoko managed folder"));
    }
    state.store.set_grab_target(id, body.managed_folder_id).await?;
    crate::queue::poll_soon(&state).await;
    let grab = state.store.grab(id).await?.ok_or_else(ApiError::not_found)?;
    Ok(Json(queue_record(&grab, &client_names(&state).await?, &seasons_of(&state, &[&grab]).await?)))
}

/// `POST /queue/{id}/notify`: tells Shoko about an unrecognized download's files again and waits once more.
pub async fn notify_again(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<Value>, ApiError> {
    let grab = state.store.grab(id).await?.ok_or_else(ApiError::not_found)?;
    if !matches!(grab.state.as_str(), "unrecognized" | "placed" | "hashing") {
        return Err(ApiError::bad_request("Only a placed download can be sent to Shoko again"));
    }
    send_to_shoko_again(&state, &grab).await?;
    Ok(Json(json!({})))
}

/// Tells Shoko about a placed download's files again, and restarts the wait for Shoko to identify them.
async fn send_to_shoko_again(state: &AppState, grab: &GrabRow) -> Result<(), ApiError> {
    let shoko = state.shoko.client().ok_or_else(|| ApiError::bad_request("Shoko is not connected"))?;
    for path in &grab.placed_paths {
        shoko.notify_change_detected(path).await.map_err(|error| ApiError::bad_request(format!("Shoko refused: {error}")))?;
    }
    state.store.restart_verification(grab.id).await?;
    history(state, "shokoNotified", grab.franchise_id, &grab.eids, json!({ "grabId": grab.id, "paths": grab.placed_paths })).await;
    Ok(())
}

#[derive(Debug, Deserialize)]
pub struct ImportBody {
    pub ids: Vec<i64>,
}

/// What importing one queue item did: started something (`ok`), or why there is nothing to do.
async fn import_one(state: &AppState, id: i64) -> Result<(bool, String, String, bool), ApiError> {
    if id <= 0 {
        return Ok((false, String::new(), "Not grabbed by Sonoko: map it to episodes first (the person icon)".into(), false));
    }
    let Some(grab) = state.store.grab(id).await? else { return Ok((false, String::new(), "No longer in the queue".into(), false)) };
    let finished = grab.client_status.as_deref() == Some("completed") || grab.client_removed;
    let (ok, message) = match grab.state.as_str() {
        "grabbed" | "downloading" if !finished => (false, "Still downloading: it is handed to Shoko once it finishes".into()),
        // Finished: waiting to seed (Seed, then move) or between polls. Now, whatever it is waiting for.
        "grabbed" | "downloading" => {
            crate::queue::queue_hand_off(state, grab.id).await;
            (
                true,
                if grab.seeding { "Stopped waiting for it to finish seeding: handing it to Shoko now" } else { "Handing it to Shoko now" }
                    .into(),
            )
        }
        "import_blocked" => {
            crate::queue::queue_hand_off(state, grab.id).await;
            (true, "Trying the hand-off again".into())
        }
        "unrecognized" | "placed" | "hashing" => {
            send_to_shoko_again(state, &grab).await?;
            (true, "Told Shoko about its files again; waiting for Shoko to identify them once more".into())
        }
        "needs_target" => (false, "Choose a Shoko folder for it first (from its status)".into()),
        "verified_other" => (
            false,
            "Shoko already has it, but linked to none of the episodes it was grabbed for: check the links in Shoko, or remove it from the queue".into(),
        ),
        "verified" => (false, "Already in Shoko".into()),
        "orphaned_language" | "orphaned_duplicate" => {
            (false, "Its files left Shoko's library on purpose (clean-up); only the download client has them".into())
        }
        _ => (false, "Nothing to import".into()),
    };
    // What can leave the queue from here: anything finished that Import cannot move on.
    let removable = !ok
        && matches!(
            grab.state.as_str(),
            "verified" | "verified_other" | "unrecognized" | "orphaned_language" | "orphaned_duplicate" | "needs_target"
        );
    Ok((ok, grab.release_title, message, removable))
}

/// `POST /queue/import` with `{ ids }`: Sonoko's Import for queue items. A finished download is handed to Shoko now
/// (a torrent waiting to finish seeding stops waiting), a blocked hand-off is tried again, and an unrecognized one is
/// sent to Shoko again. For anything else, the answer says what is needed instead.
pub async fn import(State(state): State<AppState>, Json(body): Json<ImportBody>) -> Result<Json<Value>, ApiError> {
    let mut results = Vec::new();
    for id in body.ids {
        let (ok, title, message, removable) = match import_one(&state, id).await {
            Ok(outcome) => outcome,
            Err(error) => (false, String::new(), error.message(), false),
        };
        results.push(json!({ "id": id, "title": title, "ok": ok, "message": message, "removable": removable }));
    }
    crate::queue::poll_soon(&state).await;
    Ok(Json(json!(results)))
}

// ── History ─────────────────────────────────────────────────────────────────

/// Sonoko's events, named as Sonarr's UI knows them where they match.
fn event_type(event: &str) -> &str {
    match event {
        "importVerified" => "downloadFolderImported",
        "downloadRemoved" => "downloadIgnored",
        other => other,
    }
}

/// The grabs a page of history names, so each event shows its grab's quality and client.
async fn grabs_named(state: &AppState, rows: &[HistoryRow]) -> Result<HashMap<i64, GrabRow>, ApiError> {
    let mut grabs = HashMap::new();
    for row in rows {
        let id = serde_json::from_str::<Value>(&row.data_json).ok().and_then(|data| data["grabId"].as_i64());
        if let Some(id) = id
            && !grabs.contains_key(&id)
            && let Some(grab) = state.store.grab(id).await?
        {
            grabs.insert(id, grab);
        }
    }
    Ok(grabs)
}

fn history_record(row: &HistoryRow, grabs: &HashMap<i64, GrabRow>) -> Value {
    let mut data: Value = serde_json::from_str(&row.data_json).unwrap_or(Value::Null);
    let grab = data["grabId"].as_i64().and_then(|id| grabs.get(&id));
    if let (Some(grab), Value::Object(fields)) = (grab, &mut data) {
        fields.entry("downloadClientId").or_insert_with(|| json!(grab.client_item_id));
        fields.entry("indexer").or_insert_with(|| json!(grab.indexer));
        fields.entry("releaseGroup").or_insert_with(|| json!(grab.release_group));
        fields.entry("protocol").or_insert_with(|| json!(grab.protocol));
    }
    let eid = row.eid.or_else(|| data["eids"][0].as_i64());
    let quality_id = data["quality"]
        .as_str()
        .and_then(|name| sonoko_parser::Quality::ALL.into_iter().find(|quality| quality.name() == name))
        .map(|quality| i64::from(quality.id()))
        .or_else(|| grab.and_then(|grab| grab.quality_id));
    // Sonarr's UI shows `data` as strings.
    let strings: serde_json::Map<String, Value> = data
        .as_object()
        .map(|fields| {
            fields
                .iter()
                .map(|(key, value)| (key.clone(), Value::String(value.as_str().map_or_else(|| value.to_string(), str::to_string))))
                .collect()
        })
        .unwrap_or_default();
    json!({
        "id": row.id,
        "date": row.at,
        "eventType": event_type(&row.event),
        "sonokoEvent": row.event,
        "seriesId": row.franchise_id,
        "episodeId": eid,
        "sourceTitle": data["releaseTitle"].as_str().unwrap_or(&row.event),
        "downloadId": data["downloadClientId"],
        "quality": quality_json(quality_id, grab.map_or(1, |grab| grab.version)),
        "customFormats": [],
        "customFormatScore": data["customFormatScore"].as_i64().or(grab.map(|grab| grab.custom_format_score)).unwrap_or(0),
        "languages": [],
        "qualityCutoffNotMet": false,
        "data": strings,
    })
}

/// The UI's event-type filter (Sonarr's numbers) as Sonoko's events.
fn events_for(filter: Option<&str>) -> Vec<String> {
    let names: &[&str] = match filter {
        Some("1") => &["grabbed"],
        Some("3") => &["importVerified", "importOtherEpisodes"],
        Some("4") => &["downloadFailed", "grabFailed", "unrecognized"],
        Some("7") => &["downloadRemoved"],
        _ => &[],
    };
    names.iter().map(|name| (*name).to_string()).collect()
}

/// `GET /history`.
pub async fn history_page(State(state): State<AppState>, Query(paging): Query<Paging>) -> Result<Json<Value>, ApiError> {
    let (rows, total) = state
        .store
        .history_page(
            paging.page,
            paging.page_size.clamp(1, 1000),
            &events_for(paging.event_type.as_deref()),
            paging.series_id,
            paging.episode_id,
        )
        .await?;
    let grabs = grabs_named(&state, &rows).await?;
    let records = rows.iter().map(|row| history_record(row, &grabs)).collect();
    Ok(Json(paged(&paging, usize::try_from(total).unwrap_or(0), records)))
}

/// `GET /history/series` and `/history/episode`: unpaged, newest first.
pub async fn history_for(State(state): State<AppState>, Query(paging): Query<Paging>) -> Result<Json<Vec<Value>>, ApiError> {
    let (rows, _) =
        state.store.history_page(1, 500, &events_for(paging.event_type.as_deref()), paging.series_id, paging.episode_id).await?;
    let grabs = grabs_named(&state, &rows).await?;
    Ok(Json(rows.iter().map(|row| history_record(row, &grabs)).collect()))
}

// ── Blocklist ───────────────────────────────────────────────────────────────

/// `GET /blocklist`.
pub async fn blocklist(State(state): State<AppState>, Query(paging): Query<Paging>) -> Result<Json<Value>, ApiError> {
    let (rows, total) = state.store.blocklist_page(paging.page, paging.page_size.clamp(1, 1000)).await?;
    let records = rows
        .iter()
        .map(|row| {
            json!({
                "id": row.id,
                "seriesId": row.franchise_id,
                "episodeIds": [],
                "sourceTitle": row.release_title,
                "title": row.release_title,
                "date": row.added_at,
                "protocol": if row.info_hash.is_some() { "torrent" } else { "usenet" },
                "message": row.reason,
                "quality": quality_json(row.release_title.as_deref().map(|title| i64::from(sonoko_parser::parse_quality(title).quality.id())), 1),
                "customFormats": [],
                "languages": [],
            })
        })
        .collect();
    Ok(Json(paged(&paging, usize::try_from(total).unwrap_or(0), records)))
}

/// `DELETE /blocklist/{id}`.
pub async fn unblock(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<Value>, ApiError> {
    if state.store.delete_blocklist(&[id]).await? == 0 {
        return Err(ApiError::not_found());
    }
    Ok(Json(json!({})))
}

/// `DELETE /blocklist/bulk`.
pub async fn unblock_bulk(State(state): State<AppState>, Json(body): Json<Ids>) -> Result<Json<Value>, ApiError> {
    state.store.delete_blocklist(&body.ids).await?;
    Ok(Json(json!({})))
}

// ── Duplicates ──────────────────────────────────────────────────────────────

/// `GET /duplicates`: episodes held by two or more files, each file with its group, quality, Sonoko's custom-format
/// score and whether it is the one to keep by score (bible, "Missing and duplicates").
pub async fn duplicates(State(state): State<AppState>) -> Result<Json<Vec<Value>>, ApiError> {
    Ok(Json(duplicate_groups(&state).await?))
}

/// The places of a file that is in several, the one to keep first: in the folder holding the most files,
/// so a series stays together, then the first folder by name.
pub(crate) fn places_to_keep(all: &HashMap<i64, Vec<sonoko_store::LibraryLocation>>) -> HashMap<i64, Vec<sonoko_store::LibraryLocation>> {
    let folder = |path: &str| path.rsplit_once(['/', '\\']).map_or(String::new(), |(folder, _)| folder.to_string());
    let mut held: HashMap<String, usize> = HashMap::new();
    for location in all.values().flatten() {
        *held.entry(folder(&location.path)).or_default() += 1;
    }
    let several = all.iter().filter(|(_, places)| places.len() > 1);
    several
        .map(|(file, places)| {
            let mut places = places.clone();
            places.sort_by_key(|place| {
                let folder = folder(&place.path);
                (std::cmp::Reverse(held[&folder]), folder, place.location_id)
            });
            (*file, places)
        })
        .collect()
}

/// The duplicated episodes, each with its files best first and the best marked `keep`. A file that is in several places has
/// a row for each; all but the one to keep are marked `copy`. Files that hold only a part of an episode don't count.
pub(crate) async fn duplicate_groups(state: &AppState) -> Result<Vec<Value>, ApiError> {
    let locations = state.store.all_locations().await?;
    let several = places_to_keep(&locations);
    let mut files: HashMap<i64, Vec<sonoko_store::FileOnDisk>> = HashMap::new();
    for file in state.store.files_on_disk().await?.into_iter().filter(|file| file.percent >= 100) {
        files.entry(file.eid).or_default().push(file);
    }
    let mut duplicated: std::collections::BTreeSet<i64> = state.store.duplicate_episodes().await?.into_iter().map(|(eid, _)| eid).collect();
    duplicated
        .extend(files.iter().filter(|(_, files)| files.iter().any(|file| several.contains_key(&file.shoko_file_id))).map(|(eid, _)| *eid));
    let episodes: HashMap<i64, sonoko_store::CatalogEpisode> =
        state.store.catalog_episodes().await?.into_iter().map(|episode| (episode.eid, episode)).collect();
    let doubtful = crate::links::doubts(state).await?;
    let mut out = Vec::new();
    for eid in duplicated {
        let mut list: Vec<Value> = Vec::new();
        for file in files.get(&eid).into_iter().flatten() {
            let Some(places) = several.get(&file.shoko_file_id).or_else(|| locations.get(&file.shoko_file_id)) else { continue };
            for (at, place) in places.iter().enumerate() {
                let name = place.path.rsplit(['/', '\\']).next().unwrap_or(&place.path).to_string();
                let parsed = sonoko_parser::parse_release(&name);
                let quality = parsed.as_ref().map_or_else(|| sonoko_parser::parse_quality(&name), |parsed| parsed.quality);
                list.push(json!({
                    "shokoFileId": file.shoko_file_id,
                    "locationId": place.location_id,
                    "path": place.path,
                    "size": file.size,
                    "releaseGroup": file.release_group.clone().or_else(|| parsed.as_ref().and_then(|parsed| parsed.group.clone())),
                    "quality": quality.quality.name(),
                    "qualityId": quality.quality.id(),
                    "version": file.version.unwrap_or(1).max(i64::from(quality.revision.version)).max(sonoko_decision::links::name_version(&name)),
                    "copy": at > 0,
                    "suspect": doubtful.contains(&file.shoko_file_id),
                }));
            }
        }
        // "Keep best by Sonoko score": highest quality, then version, then size.
        list.sort_by_key(|file| {
            (
                file["copy"].as_bool(),
                std::cmp::Reverse((
                    sonoko_decision::quality::ladder_step(file["qualityId"].as_i64().unwrap_or(0)).map_or(0, |step| step.weight),
                    file["version"].as_i64().unwrap_or(1),
                    file["size"].as_i64().unwrap_or(0),
                )),
                file["shokoFileId"].as_i64(),
            )
        });
        if let Some(first) = list.first_mut() {
            first["keep"] = json!(true);
        }
        let episode = episodes.get(&eid);
        out.push(json!({
            "eid": eid,
            "seriesId": episode.map(|episode| episode.franchise_id),
            "aid": episode.map(|episode| episode.aid),
            "episodeNumber": episode.map(|episode| episode.ep_number),
            // Sonoko: a file here may be linked to the wrong episode, so none of them leaves until that is settled.
            "checkLink": list.iter().any(|file| file["suspect"] == true),
            "files": list,
        }));
    }
    Ok(out)
}

/// `DELETE /duplicates/location/{id}`: deletes one file location through Shoko (never automatic).
pub async fn delete_location(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<Value>, ApiError> {
    let shoko = state.shoko.client().ok_or_else(|| ApiError::bad_request("Shoko is not connected"))?;
    let location = state.store.library_location(id).await?;
    if let Some(location) = &location {
        crate::links::guard(&state, location.shoko_file_id).await?;
        crate::handoff::stop_seeding(&state, location.shoko_file_id).await;
    }
    shoko.delete_file_location(id).await.map_err(|error| ApiError::bad_request(format!("Shoko did not delete it: {error}")))?;
    if let Some(location) = &location {
        // Gone from the list at once, before Shoko's event says so.
        state.store.forget_location(location.shoko_file_id, id).await?;
    }
    history(&state, "duplicateRemoved", None, &[], json!({ "locationId": id, "path": location.map(|location| location.path) })).await;
    Ok(Json(json!({})))
}
