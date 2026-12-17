//! Connect (bible, "Notifications"): outbound notifications for five events — On Grab, On Verified, On
//! Unrecognized, On Download Failure and On Health Issue — sent to a generic webhook (Sonarr's payload, plus AniDB
//! and Shoko IDs) or to Discord. Media-server rescans are left to Shoko.
//!
//! The notifier listens on the event bus and queues a `SendNotification` job per notification that wants the event,
//! so a send survives a restart and is retried with back-off while the service is down. The API is Sonarr's provider
//! shape, at `/api/v3/notification` and `/api/v3/connection` (the path the ported UI uses).

use std::collections::{HashMap, HashSet};

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sonoko_jobs::{JobContext, JobError, JobResult, Lane, NewJob};
use sonoko_mirror::{HealthCheck, HealthLevel};
use sonoko_notify::{Discord, Embed, EmbedField, NotifyError, Webhook, WebhookMethod, colors};
use sonoko_store::{GrabRow, NotificationRow};
use tokio::sync::broadcast;
use tokio::task::JoinHandle;
use url::Url;

use crate::events::{Event, Published};
use crate::integrations::{ClientField, IdList, SaveQuery, field, fields_json, validation_failure};
use crate::settings::MASK;
use crate::{ApiError, AppState};

// ── Kinds ───────────────────────────────────────────────────────────────────

struct NotificationKind {
    implementation: &'static str,
    implementation_name: &'static str,
    info_link: &'static str,
    fields: Vec<ClientField>,
}

fn kinds() -> Vec<NotificationKind> {
    vec![
        NotificationKind {
            implementation: "Webhook",
            implementation_name: "Webhook",
            info_link: "https://wiki.servarr.com/sonarr/supported#webhook",
            fields: vec![
                ClientField {
                    help: Some("Sonoko sends Sonarr's webhook payload, with AniDB and Shoko IDs added"),
                    ..field("url", "Webhook URL", "url", || json!(""))
                },
                ClientField { options: &[(1, "POST"), (2, "PUT")], ..field("method", "Method", "select", || json!(1)) },
                field("username", "Username", "textbox", || json!("")),
                ClientField { secret: true, ..field("password", "Password", "password", || json!("")) },
            ],
        },
        NotificationKind {
            implementation: "Discord",
            implementation_name: "Discord",
            info_link: "https://wiki.servarr.com/sonarr/supported#discord",
            fields: vec![
                ClientField {
                    help: Some("The channel's webhook: Server Settings, Integrations, Webhooks"),
                    ..field("webHookUrl", "Webhook URL", "url", || json!(""))
                },
                ClientField {
                    help: Some("The name to post as; the webhook's own when empty"),
                    ..field("username", "Username", "textbox", || json!(""))
                },
                ClientField {
                    help: Some("The picture to post with; the webhook's own when empty"),
                    ..field("avatar", "Avatar", "url", || json!(""))
                },
            ],
        },
    ]
}

fn kind_of(implementation: &str) -> Option<NotificationKind> {
    kinds().into_iter().find(|kind| kind.implementation.eq_ignore_ascii_case(implementation))
}

/// The field holding the address, which a failed test is reported on.
fn url_field(implementation: &str) -> &'static str {
    if implementation == "Discord" { "webHookUrl" } else { "url" }
}

// ── Resources ───────────────────────────────────────────────────────────────

/// The triggers Sonoko has, as Sonarr's flags: On Verified is Sonarr's `onDownload`, On Unrecognized its
/// `onManualInteractionRequired`; `onDownloadFailure` is Sonoko's own.
fn triggers(resource: &mut Value, row: &NotificationRow) {
    let flags = [
        ("onGrab", row.on_grab, true),
        ("onDownload", row.on_verified, true),
        ("onManualInteractionRequired", row.on_unrecognized, true),
        ("onDownloadFailure", row.on_download_failure, true),
        ("onHealthIssue", row.on_health_issue, true),
        ("onUpgrade", false, false),
        ("onImportComplete", false, false),
        ("onRename", false, false),
        ("onSeriesAdd", false, false),
        ("onSeriesDelete", false, false),
        ("onEpisodeFileDelete", false, false),
        ("onEpisodeFileDeleteForUpgrade", false, false),
        ("onHealthRestored", false, false),
        ("onApplicationUpdate", false, false),
    ];
    for (name, on, supported) in flags {
        resource[name] = json!(on);
        let mut supports = String::from("supportsO");
        supports.push_str(&name[1..]);
        resource[supports] = json!(supported);
    }
    resource["includeHealthWarnings"] = json!(row.include_health_warnings);
}

fn open_secrets(state: &AppState, row: &NotificationRow) -> Map<String, Value> {
    row.secrets_enc
        .as_deref()
        .and_then(|sealed| state.secrets.open(sealed).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn resource(state: &AppState, row: &NotificationRow) -> Value {
    let kind = kind_of(&row.implementation).expect("stored notifications have a known kind");
    let values: Map<String, Value> = serde_json::from_str(&row.settings_json).unwrap_or_default();
    let mut resource = json!({
        "id": row.id,
        "name": row.name,
        "enable": true,
        "fields": fields_json(&kind.fields, &values, &open_secrets(state, row)),
        "implementationName": kind.implementation_name,
        "implementation": kind.implementation,
        "configContract": format!("{}Settings", kind.implementation),
        "infoLink": kind.info_link,
        "link": kind.info_link,
        "tags": serde_json::from_str::<Value>(&row.tags_json).unwrap_or_else(|_| json!([])),
        "presets": [],
    });
    triggers(&mut resource, row);
    resource
}

pub async fn schema() -> Json<Vec<Value>> {
    Json(
        kinds()
            .iter()
            .map(|kind| {
                let mut resource = json!({
                    "id": 0,
                    "name": null,
                    "enable": true,
                    "fields": fields_json(&kind.fields, &Map::new(), &Map::new()),
                    "implementationName": kind.implementation_name,
                    "implementation": kind.implementation,
                    "configContract": format!("{}Settings", kind.implementation),
                    "infoLink": kind.info_link,
                    "link": kind.info_link,
                    "tags": [],
                    "presets": [],
                });
                // A new notification starts with every trigger on, as in Sonarr.
                let all = NotificationRow {
                    on_grab: true,
                    on_verified: true,
                    on_unrecognized: true,
                    on_download_failure: true,
                    on_health_issue: true,
                    ..NotificationRow::default()
                };
                triggers(&mut resource, &all);
                resource["onGrab"] = json!(false);
                resource["onDownload"] = json!(false);
                resource["onManualInteractionRequired"] = json!(false);
                resource["onDownloadFailure"] = json!(false);
                resource["onHealthIssue"] = json!(false);
                resource
            })
            .collect(),
    )
}

fn http_url(text: &str) -> Option<Url> {
    Url::parse(text.trim()).ok().filter(|url| matches!(url.scheme(), "http" | "https") && url.host_str().is_some())
}

/// A notification resource from the UI, laid over the stored one (secrets sent as `********` are kept).
fn row_from(state: &AppState, id: i64, body: &Value, stored: Option<&NotificationRow>) -> Result<NotificationRow, ApiError> {
    let implementation = body["implementation"].as_str().unwrap_or_default();
    let kind = kind_of(implementation)
        .ok_or_else(|| ApiError::validation(vec![format!("Sonoko sends to a webhook or to Discord, not {implementation}")]))?;
    let name = body["name"].as_str().unwrap_or_default().trim().to_string();
    if name.is_empty() {
        return Err(validation_failure("name", "A connection needs a name"));
    }
    let given: HashMap<&str, &Value> =
        body["fields"].as_array().into_iter().flatten().filter_map(|field| Some((field["name"].as_str()?, &field["value"]))).collect();
    let stored_secrets = stored.map(|row| open_secrets(state, row)).unwrap_or_default();
    let mut values = Map::new();
    let mut secrets = Map::new();
    for def in &kind.fields {
        let value = given.get(def.name).map(|value| (*value).clone()).unwrap_or_else(def.default);
        if def.secret {
            let text = value.as_str().unwrap_or_default();
            let kept = if text == MASK { stored_secrets.get(def.name).cloned().unwrap_or(json!("")) } else { json!(text) };
            if kept.as_str().is_some_and(|secret| !secret.is_empty()) {
                secrets.insert(def.name.to_string(), kept);
            }
        } else {
            let value = match value {
                Value::String(text) => json!(text.trim()),
                other => other,
            };
            values.insert(def.name.to_string(), value);
        }
    }
    let address = url_field(kind.implementation);
    if http_url(values[address].as_str().unwrap_or_default()).is_none() {
        return Err(validation_failure(address, "Give the full address, starting with http:// or https://"));
    }
    if kind.implementation == "Discord"
        && let Some(avatar) = values["avatar"].as_str().filter(|avatar| !avatar.is_empty())
        && http_url(avatar).is_none()
    {
        return Err(validation_failure("avatar", "The avatar is the address of a picture, starting with http:// or https://"));
    }
    let flag = |name: &str| body[name].as_bool().unwrap_or(false);
    Ok(NotificationRow {
        id,
        name,
        implementation: kind.implementation.to_string(),
        on_grab: flag("onGrab"),
        on_verified: flag("onDownload"),
        on_unrecognized: flag("onManualInteractionRequired"),
        on_download_failure: flag("onDownloadFailure"),
        on_health_issue: flag("onHealthIssue"),
        include_health_warnings: flag("includeHealthWarnings"),
        settings_json: Value::Object(values).to_string(),
        secrets_enc: (!secrets.is_empty()).then(|| state.secrets.seal(&Value::Object(secrets).to_string())),
        tags_json: json!(body["tags"].as_array().cloned().unwrap_or_default()).to_string(),
    })
}

// ── Routes ──────────────────────────────────────────────────────────────────

async fn test_row(state: &AppState, row: &NotificationRow) -> Result<(), ApiError> {
    send(state, row, &Notice::Test).await.map_err(|error| validation_failure(url_field(&row.implementation), error.to_string()))
}

async fn save(state: &AppState, id: i64, body: &Value, force: bool) -> Result<NotificationRow, ApiError> {
    let stored = if id == 0 { None } else { Some(state.store.notification(id).await?.ok_or_else(ApiError::not_found)?) };
    let row = row_from(state, id, body, stored.as_ref())?;
    if let Some(other) = state.store.notification_named(&row.name).await?
        && other != id
    {
        return Err(validation_failure("name", format!("A connection called {} exists", row.name)));
    }
    // As Sonarr: a connection is tested before it is saved, unless the user saves anyway.
    if !force {
        test_row(state, &row).await?;
    }
    let id = state.store.save_notification(&row).await?.ok_or_else(ApiError::not_found)?;
    state.store.notification(id).await?.ok_or_else(ApiError::not_found)
}

pub async fn list(State(state): State<AppState>) -> Result<Json<Vec<Value>>, ApiError> {
    Ok(Json(state.store.notifications().await?.iter().map(|row| resource(&state, row)).collect()))
}

pub async fn get_one(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<Value>, ApiError> {
    let row = state.store.notification(id).await?.ok_or_else(ApiError::not_found)?;
    Ok(Json(resource(&state, &row)))
}

pub async fn add(State(state): State<AppState>, Query(query): Query<SaveQuery>, Json(body): Json<Value>) -> Result<Response, ApiError> {
    let row = save(&state, 0, &body, query.force()).await?;
    Ok((StatusCode::CREATED, Json(resource(&state, &row))).into_response())
}

pub async fn edit(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(query): Query<SaveQuery>,
    Json(body): Json<Value>,
) -> Result<Response, ApiError> {
    let row = save(&state, id, &body, query.force()).await?;
    Ok((StatusCode::ACCEPTED, Json(resource(&state, &row))).into_response())
}

pub async fn delete(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<Value>, ApiError> {
    if state.store.delete_notification(id).await? { Ok(Json(json!({}))) } else { Err(ApiError::not_found()) }
}

pub async fn delete_many(State(state): State<AppState>, Json(body): Json<IdList>) -> Result<Json<Value>, ApiError> {
    for id in body.ids {
        state.store.delete_notification(id).await?;
    }
    Ok(Json(json!({})))
}

/// `POST /notification/test`: sends a test message with the form's settings, without saving.
pub async fn test(State(state): State<AppState>, Json(body): Json<Value>) -> Result<Json<Value>, ApiError> {
    let id = body["id"].as_i64().unwrap_or(0);
    let stored = if id == 0 { None } else { state.store.notification(id).await? };
    let row = row_from(&state, id, &body, stored.as_ref())?;
    test_row(&state, &row).await?;
    Ok(Json(json!({})))
}

/// `POST /notification/testall`.
pub async fn test_all(State(state): State<AppState>) -> Result<Json<Vec<Value>>, ApiError> {
    let mut results = Vec::new();
    for row in state.store.notifications().await? {
        let outcome = test_row(&state, &row).await;
        let failures = match &outcome {
            Ok(()) => json!([]),
            Err(error) => error.body.clone(),
        };
        results.push(json!({ "id": row.id, "isValid": outcome.is_ok(), "validationFailures": failures }));
    }
    Ok(Json(results))
}

// ── What is sent ────────────────────────────────────────────────────────────

/// One thing to notify about, as the job keeps it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub(crate) enum Notice {
    Grab { grab_id: i64, download_client: String, trigger: String },
    Verified { grab_id: i64, shoko_file_ids: Vec<i64>, other_eids: Vec<i64> },
    Unrecognized { grab_id: i64, reason: String },
    DownloadFailure { grab_id: i64, reason: String },
    Health { source: String, level: String, message: String },
    Test,
}

impl Notice {
    fn grab_id(&self) -> Option<i64> {
        match self {
            Notice::Grab { grab_id, .. }
            | Notice::Verified { grab_id, .. }
            | Notice::Unrecognized { grab_id, .. }
            | Notice::DownloadFailure { grab_id, .. } => Some(*grab_id),
            Notice::Health { .. } | Notice::Test => None,
        }
    }

    /// Whether this notification wants it.
    fn wanted_by(&self, row: &NotificationRow) -> bool {
        match self {
            Notice::Grab { .. } => row.on_grab,
            Notice::Verified { .. } => row.on_verified,
            Notice::Unrecognized { .. } => row.on_unrecognized,
            Notice::DownloadFailure { .. } => row.on_download_failure,
            Notice::Health { level, .. } => row.on_health_issue && (level == "error" || row.include_health_warnings),
            Notice::Test => true,
        }
    }

    /// For the job's de-duplication.
    fn key(&self) -> String {
        match self {
            Notice::Health { source, message, .. } => format!("health:{source}:{message}"),
            other => format!(
                "{}:{}",
                serde_json::to_value(other).ok().and_then(|value| value["kind"].as_str().map(str::to_string)).unwrap_or_default(),
                other.grab_id().unwrap_or(0)
            ),
        }
    }
}

/// The notices for a published event (health is compared separately: see [`new_findings`]).
fn notice_for(event: &Event) -> Option<Notice> {
    Some(match event {
        Event::ReleaseGrabbed { grab, download_client, trigger, .. } => {
            Notice::Grab { grab_id: grab.grab_id, download_client: download_client.clone(), trigger: trigger.clone() }
        }
        Event::HandoffVerified { grab, shoko_file_ids, other_eids } => {
            Notice::Verified { grab_id: grab.grab_id, shoko_file_ids: shoko_file_ids.clone(), other_eids: other_eids.clone() }
        }
        Event::HandoffUnrecognized { grab, reason } => Notice::Unrecognized { grab_id: grab.grab_id, reason: reason.clone() },
        Event::DownloadFailed { grab, reason } => Notice::DownloadFailure { grab_id: grab.grab_id, reason: reason.clone() },
        _ => return None,
    })
}

fn level_name(level: HealthLevel) -> Option<&'static str> {
    match level {
        HealthLevel::Warning => Some("warning"),
        HealthLevel::Error => Some("error"),
        HealthLevel::Ok | HealthLevel::Notice => None,
    }
}

/// Warnings and errors in `now` that were not in `before`.
fn new_findings(before: &[HealthCheck], now: &[HealthCheck]) -> Vec<Notice> {
    let seen: HashSet<(&str, &str)> = before.iter().map(|check| (check.source.as_str(), check.message.as_str())).collect();
    now.iter()
        .filter(|check| !seen.contains(&(check.source.as_str(), check.message.as_str())))
        .filter_map(|check| {
            Some(Notice::Health { source: check.source.clone(), level: level_name(check.level)?.into(), message: check.message.clone() })
        })
        .collect()
}

/// What the payloads say about a grab: its franchise, episodes and client.
struct GrabFacts {
    grab: GrabRow,
    series: Value,
    series_title: String,
    series_url: Option<String>,
    episodes: Vec<Value>,
    episode_lines: Vec<String>,
    client_name: String,
    client_type: String,
}

async fn grab_facts(state: &AppState, grab_id: i64) -> Result<Option<GrabFacts>, ApiError> {
    let Some(grab) = state.store.grab(grab_id).await? else { return Ok(None) };
    let mut series = Value::Null;
    let mut series_title = String::new();
    let mut series_url = None;
    let mut episodes = Vec::new();
    let mut episode_lines = Vec::new();
    if let Some(franchise_id) = grab.franchise_id
        && let Some(detail) = crate::series::series_detail(state, franchise_id).await?
    {
        let entries = state.store.entries(franchise_id).await?;
        let position: HashMap<i64, i64> = entries.iter().map(|entry| (entry.aid, entry.sort_order)).collect();
        series = json!({
            "id": detail.id,
            "title": detail.title,
            "titleSlug": detail.title_slug,
            "path": detail.path,
            "tvdbId": detail.tvdb_id,
            "tvMazeId": detail.tv_maze_id,
            "tmdbId": detail.tmdb_id,
            "imdbId": "",
            "type": detail.series_type,
            "year": detail.year,
            "genres": detail.genres,
            "images": detail.images,
            "tags": detail.tags,
            "anidbId": detail.anchor_aid,
            "anidbIds": entries.iter().map(|entry| entry.aid).collect::<Vec<_>>(),
            "shokoUrl": detail.shoko_url,
        });
        series_title = detail.title.clone();
        series_url = detail.shoko_url.clone();
        for episode in state.store.franchise_episodes(franchise_id).await? {
            if !grab.eids.contains(&episode.eid) {
                continue;
            }
            let season = position.get(&episode.aid).copied().unwrap_or(0);
            let title = episode.title_en.clone().or(episode.title_romaji.clone());
            episode_lines.push(format!(
                "S{season:02}E{:02}{}",
                episode.ep_number,
                title.as_deref().map(|title| format!(" - {title}")).unwrap_or_default()
            ));
            episodes.push(json!({
                "id": episode.eid,
                "episodeNumber": episode.ep_number,
                "seasonNumber": season,
                "absoluteEpisodeNumber": episode.absolute_number,
                "title": title,
                "airDate": episode.air_date,
                "seriesId": franchise_id,
                "tvdbId": 0,
                "anidbId": episode.aid,
                "anidbEpisodeId": episode.eid,
                "shokoEpisodeId": episode.shoko_episode_id,
            }));
        }
    }
    if episodes.is_empty() {
        episode_lines = grab.eids.iter().map(|eid| format!("AniDB episode {eid}")).collect();
        episodes = grab.eids.iter().map(|eid| json!({ "id": eid, "anidbEpisodeId": eid })).collect();
    }
    let client = state.store.download_client(grab.client_id).await?;
    Ok(Some(GrabFacts {
        series,
        series_title,
        series_url,
        episodes,
        episode_lines,
        client_name: client.as_ref().map(|client| client.name.clone()).unwrap_or_default(),
        client_type: client.map(|client| client.implementation).unwrap_or_default(),
        grab,
    }))
}

fn quality_name(grab: &GrabRow) -> String {
    grab.quality_id
        .and_then(|id| sonoko_parser::Quality::from_id(i32::try_from(id).ok()?))
        .unwrap_or(sonoko_parser::Quality::Unknown)
        .name()
        .to_string()
}

fn download_id(grab: &GrabRow) -> Option<String> {
    grab.info_hash.as_ref().map(|hash| hash.to_uppercase()).or_else(|| grab.client_item_id.clone())
}

fn size_text(bytes: i64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut size = bytes.max(0) as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit < UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 { format!("{bytes} B") } else { format!("{size:.1} {}", UNITS[unit]) }
}

fn release_json(grab: &GrabRow) -> Value {
    json!({
        "quality": quality_name(grab),
        "qualityVersion": grab.version,
        "releaseGroup": grab.release_group,
        "releaseTitle": grab.release_title,
        "indexer": grab.indexer,
        "size": grab.size,
        "customFormatScore": grab.custom_format_score,
        "customFormats": [],
    })
}

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// The webhook's payload: Sonarr's, with AniDB and Shoko IDs.
fn webhook_payload(notice: &Notice, facts: Option<&GrabFacts>) -> Value {
    let mut payload = match (notice, facts) {
        (Notice::Grab { trigger, .. }, Some(facts)) => json!({
            "eventType": "Grab",
            "series": facts.series,
            "episodes": facts.episodes,
            "release": release_json(&facts.grab),
            "downloadClient": facts.client_name,
            "downloadClientType": facts.client_type,
            "downloadId": download_id(&facts.grab),
            "trigger": trigger,
        }),
        (Notice::Verified { shoko_file_ids, other_eids, .. }, Some(facts)) => {
            let files: Vec<Value> = facts
                .grab
                .placed_paths
                .iter()
                .map(|path| {
                    json!({
                        "path": path,
                        "relativePath": file_name(path),
                        "quality": quality_name(&facts.grab),
                        "qualityVersion": facts.grab.version,
                        "releaseGroup": facts.grab.release_group,
                    })
                })
                .collect();
            json!({
                "eventType": "Download",
                "series": facts.series,
                "episodes": facts.episodes,
                "episodeFile": files.first(),
                "episodeFiles": files,
                "isUpgrade": false,
                "release": release_json(&facts.grab),
                "downloadClient": facts.client_name,
                "downloadClientType": facts.client_type,
                "downloadId": download_id(&facts.grab),
                "shokoFileIds": shoko_file_ids,
                "otherAnidbEpisodeIds": other_eids,
            })
        }
        (Notice::Unrecognized { reason, .. }, Some(facts)) => json!({
            "eventType": "ManualInteractionRequired",
            "series": facts.series,
            "episodes": facts.episodes,
            "downloadInfo": {
                "quality": quality_name(&facts.grab),
                "qualityVersion": facts.grab.version,
                "title": facts.grab.release_title,
                "size": facts.grab.size,
            },
            "downloadClient": facts.client_name,
            "downloadClientType": facts.client_type,
            "downloadId": download_id(&facts.grab),
            "downloadStatus": "warning",
            "downloadStatusMessages": [{ "title": facts.grab.release_title, "messages": [reason] }],
        }),
        (Notice::DownloadFailure { reason, .. }, Some(facts)) => json!({
            "eventType": "DownloadFailure",
            "series": facts.series,
            "episodes": facts.episodes,
            "quality": quality_name(&facts.grab),
            "qualityVersion": facts.grab.version,
            "releaseTitle": facts.grab.release_title,
            "downloadClient": facts.client_name,
            "downloadClientType": facts.client_type,
            "downloadId": download_id(&facts.grab),
            "message": reason,
        }),
        (Notice::Health { source, level, message }, _) => json!({
            "eventType": "Health",
            "level": level,
            "message": message,
            "type": source,
            "wikiUrl": "",
        }),
        _ => json!({
            "eventType": "Test",
            "series": { "id": 1, "title": "Test Title", "path": "", "tvdbId": 0, "anidbId": 1, "anidbIds": [1] },
            "episodes": [{
                "id": 123, "episodeNumber": 1, "seasonNumber": 1, "title": "Test title", "seriesId": 1,
                "tvdbId": 0, "anidbId": 1, "anidbEpisodeId": 123,
            }],
        }),
    };
    if let Some(facts) = facts {
        payload["grabId"] = json!(facts.grab.id);
    }
    payload["instanceName"] = json!("Sonoko");
    payload["applicationUrl"] = json!("");
    payload
}

/// The Discord embed.
fn discord_embed(notice: &Notice, facts: Option<&GrabFacts>) -> Embed {
    let mut embed = Embed { timestamp: Some(sonoko_store::now()), ..Embed::default() };
    if let Some(facts) = facts {
        embed.title = if facts.series_title.is_empty() { facts.grab.release_title.clone() } else { facts.series_title.clone() };
        embed.url = facts.series_url.clone();
        embed.fields.push(EmbedField::new("Episodes", facts.episode_lines.join("\n"), false));
    }
    let release = |facts: &GrabFacts| EmbedField::new("Release", facts.grab.release_title.clone(), false);
    match (notice, facts) {
        (Notice::Grab { .. }, Some(facts)) => {
            embed.description = Some("Episode grabbed".into());
            embed.color = colors::STANDARD;
            embed.fields.extend([
                EmbedField::new("Quality", quality_name(&facts.grab), true),
                EmbedField::new("Group", facts.grab.release_group.clone().unwrap_or_default(), true),
                EmbedField::new("Size", size_text(facts.grab.size), true),
                EmbedField::new("Indexer", facts.grab.indexer.clone().unwrap_or_default(), true),
                EmbedField::new("Client", facts.client_name.clone(), true),
                release(facts),
            ]);
        }
        (Notice::Verified { shoko_file_ids, other_eids, .. }, Some(facts)) => {
            embed.color = if other_eids.is_empty() { colors::SUCCESS } else { colors::WARNING };
            embed.description = Some(if other_eids.is_empty() {
                "Verified in Shoko".into()
            } else {
                format!("Verified in Shoko, but linked to other episodes too (AniDB {})", join(other_eids))
            });
            embed.fields.extend([
                EmbedField::new("Quality", quality_name(&facts.grab), true),
                EmbedField::new("Shoko files", join(shoko_file_ids), true),
                release(facts),
            ]);
        }
        (Notice::Unrecognized { reason, .. }, Some(facts)) => {
            embed.color = colors::WARNING;
            embed.description = Some("Shoko did not recognise the files".into());
            embed.fields.extend([EmbedField::new("Reason", reason.clone(), false), release(facts)]);
        }
        (Notice::DownloadFailure { reason, .. }, Some(facts)) => {
            embed.color = colors::DANGER;
            embed.description = Some("Download failed".into());
            embed.fields.extend([
                EmbedField::new("Reason", reason.clone(), false),
                EmbedField::new("Client", facts.client_name.clone(), true),
                release(facts),
            ]);
        }
        (Notice::Health { source, level, message }, _) => {
            embed.title = format!("Health issue: {source}");
            embed.description = Some(message.clone());
            embed.color = if level == "error" { colors::DANGER } else { colors::WARNING };
        }
        _ => {
            embed.title = "Test message".into();
            embed.description = Some("This is a test message from Sonoko".into());
            embed.color = colors::SUCCESS;
        }
    }
    embed
}

fn join(ids: &[i64]) -> String {
    ids.iter().map(i64::to_string).collect::<Vec<_>>().join(", ")
}

/// Sends a notice through a notification.
pub(crate) async fn send(state: &AppState, row: &NotificationRow, notice: &Notice) -> Result<(), NotifyError> {
    let facts = match notice.grab_id() {
        Some(grab_id) => grab_facts(state, grab_id).await.ok().flatten(),
        None => None,
    };
    let values: Map<String, Value> = serde_json::from_str(&row.settings_json).unwrap_or_default();
    let text = |name: &str| values.get(name).and_then(Value::as_str).filter(|text| !text.is_empty()).map(str::to_string);
    let address = text(url_field(&row.implementation)).unwrap_or_default();
    let url = Url::parse(&address)?;
    if row.implementation == "Discord" {
        let discord = Discord { url, username: text("username"), avatar: text("avatar") };
        discord.send(None, &[discord_embed(notice, facts.as_ref())]).await
    } else {
        let secrets = open_secrets(state, row);
        let webhook = Webhook {
            url,
            method: if values.get("method").and_then(Value::as_i64) == Some(2) { WebhookMethod::Put } else { WebhookMethod::Post },
            username: text("username"),
            password: secrets.get("password").and_then(Value::as_str).map(str::to_string),
        };
        webhook.send(&webhook_payload(notice, facts.as_ref())).await
    }
}

// ── The notifier ────────────────────────────────────────────────────────────

const JOB: &str = "SendNotification";

/// Queues a send for every notification that wants the notice (and, for a grab's, whose tags match its franchise).
async fn dispatch(state: &AppState, notice: Notice, franchise_id: Option<i64>) {
    let rows = match state.store.notifications().await {
        Ok(rows) => rows,
        Err(error) => {
            tracing::warn!(%error, "could not read the connections");
            return;
        }
    };
    let mut franchise_tags: Option<Vec<i64>> = None;
    for row in rows.iter().filter(|row| notice.wanted_by(row)) {
        let tags: Vec<i64> = serde_json::from_str(&row.tags_json).unwrap_or_default();
        if !tags.is_empty() && !matches!(notice, Notice::Health { .. }) {
            if franchise_tags.is_none() {
                let all = state.store.franchise_tags().await.unwrap_or_default();
                franchise_tags = Some(franchise_id.and_then(|id| all.get(&id).cloned()).unwrap_or_default());
            }
            if !franchise_tags.as_ref().is_some_and(|have| have.iter().any(|tag| tags.contains(tag))) {
                continue;
            }
        }
        let job = NewJob::new(JOB)
            .payload(json!({ "notificationId": row.id, "notice": notice }))
            .dedupe(format!("notify:{}:{}", row.id, notice.key()))
            .trigger("event");
        if let Err(error) = state.jobs.enqueue(job).await {
            tracing::warn!(%error, notification = row.id, "could not queue a notification");
        }
    }
}

async fn listen(state: AppState, mut events: broadcast::Receiver<Published>, mut health: Vec<HealthCheck>) {
    loop {
        let published = match events.recv().await {
            Ok(published) => published,
            Err(broadcast::error::RecvError::Lagged(missed)) => {
                tracing::warn!(missed, "the notifier fell behind the event bus");
                continue;
            }
            Err(broadcast::error::RecvError::Closed) => return,
        };
        if let Event::HealthChanged { checks } = &published.event {
            for notice in new_findings(&health, checks) {
                dispatch(&state, notice, None).await;
            }
            health = checks.clone();
        } else if let Some(notice) = notice_for(&published.event) {
            let franchise_id = match &published.event {
                Event::ReleaseGrabbed { grab, .. }
                | Event::HandoffVerified { grab, .. }
                | Event::HandoffUnrecognized { grab, .. }
                | Event::DownloadFailed { grab, .. } => grab.franchise_id,
                _ => None,
            };
            dispatch(&state, notice, franchise_id).await;
        }
    }
}

/// Starts the notifier. It subscribes before this returns, and the health findings it starts from are today's, so
/// issues present at start-up are not sent again.
pub fn spawn(state: AppState) -> JoinHandle<()> {
    let events = state.events.subscribe();
    let health = crate::health_checks(&state);
    tokio::spawn(listen(state, events, health))
}

async fn run(state: &AppState, context: &JobContext) -> JobResult {
    let id = context.payload["notificationId"].as_i64().ok_or_else(|| JobError::Fail("no notification named".into()))?;
    let notice: Notice =
        serde_json::from_value(context.payload["notice"].clone()).map_err(|error| JobError::Fail(format!("unreadable notice: {error}")))?;
    let Some(row) = state.store.notification(id).await.map_err(|error| JobError::Retry(error.to_string()))? else {
        return Ok("The connection was deleted; nothing sent".into());
    };
    match send(state, &row, &notice).await {
        Ok(()) => Ok(format!("Sent to {}", row.name)),
        Err(error) if error.is_temporary() => Err(JobError::Retry(format!("{}: {error}", row.name))),
        Err(error) => Err(JobError::Fail(format!("{}: {error}", row.name))),
    }
}

pub fn register(state: &AppState) {
    let job_state = state.clone();
    state.jobs.register(JOB, Lane::Notify, move |context: JobContext| {
        let state = job_state.clone();
        async move { run(&state, &context).await }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(source: &str, level: HealthLevel, message: &str) -> HealthCheck {
        HealthCheck { source: source.into(), level, message: message.into() }
    }

    #[test]
    fn only_new_warnings_and_errors_are_health_issues() {
        let before = vec![check("Prowlarr", HealthLevel::Error, "down")];
        let now = vec![
            check("Prowlarr", HealthLevel::Error, "down"),
            check("Client", HealthLevel::Warning, "slow"),
            check("Shoko", HealthLevel::Notice, "fyi"),
        ];
        assert_eq!(
            new_findings(&before, &now),
            vec![Notice::Health { source: "Client".into(), level: "warning".into(), message: "slow".into() }]
        );
        let warning = Notice::Health { source: "Client".into(), level: "warning".into(), message: "slow".into() };
        let row = NotificationRow { on_health_issue: true, ..NotificationRow::default() };
        assert!(!warning.wanted_by(&row));
        assert!(warning.wanted_by(&NotificationRow { include_health_warnings: true, ..row }));
    }

    #[test]
    fn notices_round_trip_through_the_job_payload() {
        let notice = Notice::Verified { grab_id: 3, shoko_file_ids: vec![9], other_eids: vec![] };
        let value = serde_json::to_value(&notice).unwrap();
        assert_eq!(value, json!({ "kind": "verified", "grabId": 3, "shokoFileIds": [9], "otherEids": [] }));
        assert_eq!(serde_json::from_value::<Notice>(value).unwrap(), notice);
        assert_eq!(notice.key(), "verified:3");
        assert_eq!(size_text(1536), "1.5 KiB");
        assert_eq!(size_text(12), "12 B");
    }
}
