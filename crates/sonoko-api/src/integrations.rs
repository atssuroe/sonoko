//! The services Sonoko hands work to, edited in the app (M2): Prowlarr (`/config/prowlarr`, the read-only `/indexer`
//! list with Sonoko's own settings), the download clients (`/downloadclient`, Sonarr's provider shape) and path maps
//! (`/pathmap`). Health findings for them are kept on a board that `/health` reads.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path as FsPath, PathBuf};
use std::sync::{Arc, RwLock};

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sonoko_clients::{ClientError, ClientSettings};
use sonoko_jobs::{JobError, JobResult};
use sonoko_mirror::{HealthCheck, HealthLevel};
use sonoko_prowlarr::{ProwlarrClient, ProwlarrError};
use sonoko_store::{DownloadClientRow, IndexerSettingRow, PathMapRow, ProwlarrConfigRow, ProwlarrIndexerRow, now};

use crate::settings::MASK;
use crate::{ApiError, AppState};

// ── Health board ────────────────────────────────────────────────────────────

/// Health findings by what produced them ("prowlarr", "clients", "pathmaps"), replaced as checks run.
#[derive(Clone, Default)]
pub struct HealthBoard {
    inner: Arc<RwLock<BTreeMap<String, Vec<HealthCheck>>>>,
}

impl HealthBoard {
    pub fn set(&self, key: &str, checks: Vec<HealthCheck>) {
        self.inner.write().expect("health lock").insert(key.to_string(), checks);
    }

    pub fn all(&self) -> Vec<HealthCheck> {
        self.inner.read().expect("health lock").values().flatten().cloned().collect()
    }
}

pub(crate) fn finding(source: &str, level: HealthLevel, message: impl Into<String>) -> HealthCheck {
    HealthCheck { source: source.into(), level, message: message.into() }
}

pub(crate) fn validation_failure(property: &str, message: impl Into<String>) -> ApiError {
    let mut error = ApiError::validation(vec![message.into()]);
    if let Some(first) = error.body.get_mut(0) {
        first["propertyName"] = json!(property);
    }
    error
}

// ── Prowlarr ────────────────────────────────────────────────────────────────

pub(crate) fn prowlarr_client(row: &ProwlarrConfigRow, state: &AppState) -> Result<Option<ProwlarrClient>, ApiError> {
    if row.url.trim().is_empty() {
        return Ok(None);
    }
    let url: url::Url = row.url.trim().parse().map_err(|_| validation_failure("url", format!("{} is not a URL", row.url)))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(validation_failure("url", "Prowlarr's URL must start with http:// or https://"));
    }
    let key = state.secrets.open_optional(row.api_key_enc.as_deref()).map_err(|error| ApiError::bad_request(error.to_string()))?;
    if key.is_empty() {
        return Err(validation_failure("apiKey", "Prowlarr needs its API key (Settings > General in Prowlarr)"));
    }
    ProwlarrClient::new(url, &key).map(Some).map_err(|error| ApiError::bad_request(error.to_string()))
}

async fn stored_prowlarr(state: &AppState) -> Result<ProwlarrConfigRow, ApiError> {
    Ok(state.store.prowlarr_config().await?.unwrap_or_default())
}

fn prowlarr_resource(row: &ProwlarrConfigRow) -> Value {
    json!({
        "id": 1,
        "url": row.url,
        "apiKey": if row.api_key_enc.is_some() { MASK } else { "" },
        "updatedAt": (!row.updated_at.is_empty()).then(|| row.updated_at.clone()),
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProwlarrBody {
    url: String,
    api_key: String,
}

impl Default for ProwlarrBody {
    fn default() -> Self {
        Self { url: String::new(), api_key: MASK.into() }
    }
}

fn merged_prowlarr(state: &AppState, stored: &ProwlarrConfigRow, body: ProwlarrBody) -> ProwlarrConfigRow {
    ProwlarrConfigRow {
        url: body.url.trim().trim_end_matches('/').to_string(),
        api_key_enc: if body.api_key == MASK { stored.api_key_enc.clone() } else { state.secrets.seal_optional(body.api_key.trim()) },
        updated_at: String::new(),
    }
}

fn prowlarr_problem(error: &ProwlarrError) -> ApiError {
    match error {
        ProwlarrError::Unauthorized { .. } => validation_failure("apiKey", error.to_string()),
        _ => validation_failure("url", error.to_string()),
    }
}

pub async fn get_prowlarr(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    Ok(Json(prowlarr_resource(&stored_prowlarr(&state).await?)))
}

/// Saves the Prowlarr connection (an empty URL clears it) and refreshes the indexer list.
pub async fn put_prowlarr(State(state): State<AppState>, Json(body): Json<ProwlarrBody>) -> Result<Json<Value>, ApiError> {
    let row = merged_prowlarr(&state, &stored_prowlarr(&state).await?, body);
    prowlarr_client(&row, &state)?;
    state.store.set_prowlarr_config(&row).await?;
    if row.url.is_empty() {
        state.store.replace_prowlarr_indexers(&[]).await?;
        state.health.set("prowlarr", Vec::new());
    } else {
        let _ = state.jobs.run_task_now("RefreshIndexers").await;
    }
    Ok(Json(prowlarr_resource(&stored_prowlarr(&state).await?)))
}

/// Tries settings without saving them.
pub async fn test_prowlarr(State(state): State<AppState>, Json(body): Json<ProwlarrBody>) -> Result<Json<Value>, ApiError> {
    let row = merged_prowlarr(&state, &stored_prowlarr(&state).await?, body);
    let client = prowlarr_client(&row, &state)?.ok_or_else(|| validation_failure("url", "Prowlarr needs a URL"))?;
    let status = client.status().await.map_err(|error| prowlarr_problem(&error))?;
    let indexers = client.indexers().await.map_err(|error| prowlarr_problem(&error))?;
    Ok(Json(json!({ "version": status.version, "indexers": indexers.len() })))
}

/// The `RefreshIndexers` job: re-reads Prowlarr's indexers and their back-off (bible: every 15 minutes).
pub async fn refresh_indexers(state: &AppState) -> JobResult {
    let row = stored_prowlarr(state).await.map_err(|_| JobError::Retry("cannot read the Prowlarr settings".into()))?;
    let client = match prowlarr_client(&row, state) {
        Ok(Some(client)) => client,
        Ok(None) => {
            state.health.set("prowlarr", Vec::new());
            return Ok("Prowlarr is not configured".into());
        }
        Err(_) => {
            state.health.set("prowlarr", vec![finding("ProwlarrConnection", HealthLevel::Error, "The Prowlarr settings are incomplete")]);
            return Err(JobError::Fail("the Prowlarr settings are incomplete".into()));
        }
    };
    let read = async { Ok::<_, ProwlarrError>((client.indexers().await?, client.indexer_statuses().await?)) };
    let (indexers, statuses) = match read.await {
        Ok(found) => found,
        Err(error) => {
            state
                .health
                .set("prowlarr", vec![finding("ProwlarrConnection", HealthLevel::Error, format!("Prowlarr is unavailable: {error}"))]);
            // A wrong key stays wrong until someone fixes it; anything else may pass.
            return Err(if matches!(error, ProwlarrError::Unauthorized { .. }) {
                JobError::Fail(error.to_string())
            } else {
                JobError::Retry(error.to_string())
            });
        }
    };
    let at = now();
    let rows: Vec<ProwlarrIndexerRow> = indexers
        .iter()
        .map(|indexer| {
            let status = statuses.iter().find(|status| status.indexer_id == indexer.id);
            ProwlarrIndexerRow {
                id: indexer.id,
                name: indexer.name.clone(),
                protocol: indexer.protocol.clone(),
                priority: indexer.priority,
                enabled: indexer.enable,
                disabled_till: status.and_then(|status| status.disabled_till.clone()),
                most_recent_failure: status.and_then(|status| status.most_recent_failure.clone()),
                initial_failure: status.and_then(|status| status.initial_failure.clone()),
                fetched_at: at.clone(),
            }
        })
        .collect();
    state.store.replace_prowlarr_indexers(&rows).await.map_err(|error| JobError::Retry(error.to_string()))?;
    let mut checks = Vec::new();
    let now = time::OffsetDateTime::now_utc();
    let backing_off: Vec<&str> = rows
        .iter()
        .filter(|row| row.disabled_till.as_deref().and_then(sonoko_store::parse_time).is_some_and(|till| till > now))
        .map(|row| row.name.as_str())
        .collect();
    if !backing_off.is_empty() {
        checks.push(finding(
            "IndexerStatus",
            HealthLevel::Warning,
            format!("Indexers unavailable due to failures: {}", backing_off.join(", ")),
        ));
    }
    if rows.iter().all(|row| !row.enabled) {
        checks.push(finding("IndexerSearch", HealthLevel::Warning, "No indexers are enabled in Prowlarr"));
    }
    state.health.set("prowlarr", checks);
    Ok(format!("Read {} indexers from Prowlarr", rows.len()))
}

// ── Indexers ────────────────────────────────────────────────────────────────

fn indexer_resource(indexer: &ProwlarrIndexerRow, setting: &IndexerSettingRow) -> Value {
    json!({
        "id": indexer.id,
        "name": indexer.name,
        "protocol": indexer.protocol,
        "prowlarrPriority": indexer.priority,
        "prowlarrEnabled": indexer.enabled,
        "disabledTill": indexer.disabled_till,
        "mostRecentFailure": indexer.most_recent_failure,
        "fetchedAt": indexer.fetched_at,
        "enableRss": setting.enable_rss,
        "enableAutomaticSearch": setting.enable_automatic_search,
        "enableInteractiveSearch": setting.enable_interactive_search,
        "extraCategories": serde_json::from_str::<Value>(&setting.extra_categories_json).unwrap_or_else(|_| json!([])),
        "priority": setting.priority,
        "tags": [],
    })
}

pub async fn list_indexers(State(state): State<AppState>) -> Result<Json<Vec<Value>>, ApiError> {
    let mut all = Vec::new();
    for indexer in state.store.prowlarr_indexers().await? {
        let setting = state.store.indexer_setting(indexer.id).await?;
        all.push(indexer_resource(&indexer, &setting));
    }
    Ok(Json(all))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexerBody {
    enable_rss: Option<bool>,
    enable_automatic_search: Option<bool>,
    enable_interactive_search: Option<bool>,
    extra_categories: Option<Vec<i64>>,
    priority: Option<i64>,
}

/// Changes Sonoko's own settings for an indexer; the indexer itself is managed in Prowlarr.
pub async fn edit_indexer(State(state): State<AppState>, Path(id): Path<i64>, Json(body): Json<IndexerBody>) -> Result<Response, ApiError> {
    let indexer = state.store.prowlarr_indexers().await?.into_iter().find(|indexer| indexer.id == id).ok_or_else(ApiError::not_found)?;
    let mut setting = state.store.indexer_setting(id).await?;
    if let Some(priority) = body.priority {
        if !(1..=50).contains(&priority) {
            return Err(validation_failure("priority", "The priority is between 1 and 50"));
        }
        setting.priority = priority;
    }
    setting.enable_rss = body.enable_rss.unwrap_or(setting.enable_rss);
    setting.enable_automatic_search = body.enable_automatic_search.unwrap_or(setting.enable_automatic_search);
    setting.enable_interactive_search = body.enable_interactive_search.unwrap_or(setting.enable_interactive_search);
    if let Some(categories) = body.extra_categories {
        setting.extra_categories_json = json!(categories).to_string();
    }
    state.store.set_indexer_setting(&setting).await?;
    Ok((StatusCode::ACCEPTED, Json(indexer_resource(&indexer, &setting))).into_response())
}

// ── Download clients ────────────────────────────────────────────────────────

/// A client field: name, label, type, default, help, and whether it is a secret.
pub(crate) struct ClientField {
    pub(crate) name: &'static str,
    pub(crate) label: &'static str,
    pub(crate) kind: &'static str,
    pub(crate) default: fn() -> Value,
    pub(crate) help: Option<&'static str>,
    pub(crate) options: &'static [(i64, &'static str)],
    pub(crate) secret: bool,
    pub(crate) advanced: bool,
}

pub(crate) const fn field(name: &'static str, label: &'static str, kind: &'static str, default: fn() -> Value) -> ClientField {
    ClientField { name, label, kind, default, help: None, options: &[], secret: false, advanced: false }
}

const SAB_PRIORITIES: &[(i64, &str)] = &[(-100, "Default"), (-2, "Paused"), (-1, "Low"), (0, "Normal"), (1, "High"), (2, "Force")];
const QBIT_PRIORITIES: &[(i64, &str)] = &[(0, "Last"), (1, "First")];

/// A kind of download client.
struct ClientKind {
    implementation: &'static str,
    implementation_name: &'static str,
    protocol: &'static str,
    info_link: &'static str,
    fields: Vec<ClientField>,
}

fn client_kinds() -> Vec<ClientKind> {
    let category = ClientField {
        help: Some("Sonoko only adds to and reads from this category. Create it in the client first."),
        ..field("tvCategory", "Category", "textbox", || json!("sonoko"))
    };
    vec![
        ClientKind {
            implementation: "Sabnzbd",
            implementation_name: "SABnzbd",
            protocol: "usenet",
            info_link: "https://wiki.servarr.com/sonarr/supported#sabnzbd",
            fields: vec![
                field("host", "Host", "textbox", || json!("localhost")),
                field("port", "Port", "number", || json!(8080)),
                field("useSsl", "Use SSL", "checkbox", || json!(false)),
                ClientField {
                    help: Some("A prefix for SABnzbd's address, as in http://[host]:[port]/[urlBase]/api"),
                    advanced: true,
                    ..field("urlBase", "URL Base", "textbox", || json!(""))
                },
                ClientField { secret: true, ..field("apiKey", "API Key", "textbox", || json!("")) },
                ClientField { help: category.help, ..field("tvCategory", "Category", "textbox", || json!("sonoko")) },
                ClientField {
                    options: SAB_PRIORITIES,
                    help: Some("For episodes that aired in the last 14 days"),
                    ..field("recentTvPriority", "Recent Priority", "select", || json!(-100))
                },
                ClientField {
                    options: SAB_PRIORITIES,
                    help: Some("For episodes that aired more than 14 days ago"),
                    ..field("olderTvPriority", "Older Priority", "select", || json!(-100))
                },
            ],
        },
        ClientKind {
            implementation: "QBittorrent",
            implementation_name: "qBittorrent",
            protocol: "torrent",
            info_link: "https://wiki.servarr.com/sonarr/supported#qbittorrent",
            fields: vec![
                field("host", "Host", "textbox", || json!("localhost")),
                field("port", "Port", "number", || json!(8080)),
                field("useSsl", "Use SSL", "checkbox", || json!(false)),
                ClientField {
                    help: Some("A prefix for qBittorrent's address, as in http://[host]:[port]/[urlBase]/api"),
                    advanced: true,
                    ..field("urlBase", "URL Base", "textbox", || json!(""))
                },
                field("username", "Username", "textbox", || json!("")),
                ClientField { secret: true, ..field("password", "Password", "password", || json!("")) },
                category,
                ClientField { options: QBIT_PRIORITIES, ..field("recentTvPriority", "Recent Priority", "select", || json!(0)) },
                ClientField { options: QBIT_PRIORITIES, ..field("olderTvPriority", "Older Priority", "select", || json!(0)) },
                ClientField {
                    options: &[(0, "Start"), (1, "Force Start"), (2, "Stop")],
                    ..field("initialState", "Initial State", "select", || json!(0))
                },
                ClientField { advanced: true, ..field("sequentialOrder", "Sequential Order", "checkbox", || json!(false)) },
                ClientField { advanced: true, ..field("firstAndLast", "First and Last First", "checkbox", || json!(false)) },
                // Sonoko: seeding limits for the torrents Sonoko adds (a torrent RSS feed can set its own).
                ClientField {
                    help: Some("Stop seeding at this upload ratio, such as 1.0. Empty: qBittorrent's own setting"),
                    ..field("seedRatio", "Seed Ratio", "textbox", || json!(""))
                },
                ClientField {
                    help: Some("Stop seeding after this many minutes. 0: qBittorrent's own setting"),
                    ..field("seedTime", "Seed Time", "number", || json!(0))
                },
                ClientField {
                    options: &[(0, "Default"), (1, "Original"), (2, "Subfolder")],
                    help: Some("The bible's hand-off expects Original: files where the torrent puts them"),
                    ..field("contentLayout", "Content Layout", "select", || json!(1))
                },
            ],
        },
    ]
}

fn client_kind(implementation: &str) -> Option<ClientKind> {
    client_kinds().into_iter().find(|kind| kind.implementation.eq_ignore_ascii_case(implementation))
}

pub(crate) fn fields_json(fields: &[ClientField], values: &Map<String, Value>, secrets: &Map<String, Value>) -> Vec<Value> {
    fields
        .iter()
        .enumerate()
        .map(|(order, def)| {
            let value = if def.secret {
                json!(if secrets.get(def.name).and_then(Value::as_str).is_some_and(|secret| !secret.is_empty()) { MASK } else { "" })
            } else {
                values.get(def.name).cloned().unwrap_or_else(def.default)
            };
            let mut field = json!({
                "order": order,
                "name": def.name,
                "label": def.label,
                "value": value,
                "type": def.kind,
                "advanced": def.advanced,
                "privacy": if def.secret { if def.name == "apiKey" { "apiKey" } else { "password" } } else if def.name == "username" { "userName" } else { "normal" },
                "isFloat": false,
            });
            if let Some(help) = def.help {
                field["helpText"] = json!(help);
            }
            if !def.options.is_empty() {
                let options: Vec<Value> = def.options.iter().enumerate().map(|(order, (value, name))| json!({ "value": value, "name": name, "order": order })).collect();
                field["selectOptions"] = json!(options);
            }
            field
        })
        .collect()
}

fn client_resource(state: &AppState, row: &DownloadClientRow) -> Value {
    let kind = client_kind(&row.implementation).expect("stored clients have a known kind");
    let values: Map<String, Value> = serde_json::from_str(&row.settings_json).unwrap_or_default();
    let secrets: Map<String, Value> = row
        .secrets_enc
        .as_deref()
        .and_then(|sealed| state.secrets.open(sealed).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    json!({
        "id": row.id,
        "name": row.name,
        "enable": row.enable,
        "protocol": kind.protocol,
        "priority": row.priority,
        "removeCompletedDownloads": row.remove_completed_downloads,
        "removeFailedDownloads": row.remove_failed_downloads,
        "fields": fields_json(&kind.fields, &values, &secrets),
        "implementationName": kind.implementation_name,
        "implementation": kind.implementation,
        "configContract": format!("{}Settings", kind.implementation),
        "infoLink": kind.info_link,
        "tags": serde_json::from_str::<Value>(&row.tags_json).unwrap_or_else(|_| json!([])),
        "presets": [],
    })
}

pub async fn client_schema() -> Json<Vec<Value>> {
    Json(
        client_kinds()
            .iter()
            .map(|kind| {
                json!({
                    "id": 0,
                    "name": null,
                    "enable": true,
                    "protocol": kind.protocol,
                    "priority": 1,
                    "removeCompletedDownloads": true,
                    "removeFailedDownloads": true,
                    "fields": fields_json(&kind.fields, &Map::new(), &Map::new()),
                    "implementationName": kind.implementation_name,
                    "implementation": kind.implementation,
                    "configContract": format!("{}Settings", kind.implementation),
                    "infoLink": kind.info_link,
                    "tags": [],
                    "presets": [],
                })
            })
            .collect(),
    )
}

/// A client resource from the UI, laid over the stored client (secrets sent as `********` are kept).
pub(crate) fn client_row(
    state: &AppState,
    id: i64,
    body: &Value,
    stored: Option<&DownloadClientRow>,
) -> Result<DownloadClientRow, ApiError> {
    let implementation = body["implementation"].as_str().unwrap_or_default();
    let kind = client_kind(implementation)
        .ok_or_else(|| ApiError::validation(vec![format!("Sonoko supports SABnzbd and qBittorrent, not {implementation}")]))?;
    let name = body["name"].as_str().unwrap_or_default().trim().to_string();
    if name.is_empty() {
        return Err(validation_failure("name", "A download client needs a name"));
    }
    let mut given: HashMap<String, Value> = HashMap::new();
    for field in body["fields"].as_array().into_iter().flatten() {
        if let Some(name) = field["name"].as_str() {
            given.insert(name.to_string(), field["value"].clone());
        }
    }
    let stored_secrets: Map<String, Value> = stored
        .and_then(|row| row.secrets_enc.as_deref())
        .and_then(|sealed| state.secrets.open(sealed).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    let mut values = Map::new();
    let mut secrets = Map::new();
    for def in &kind.fields {
        let value = given.get(def.name).cloned().unwrap_or_else(def.default);
        if def.secret {
            let text = value.as_str().unwrap_or_default();
            let kept = if text == MASK { stored_secrets.get(def.name).cloned().unwrap_or(json!("")) } else { json!(text.trim()) };
            if kept.as_str().is_some_and(|secret| !secret.is_empty()) {
                secrets.insert(def.name.to_string(), kept);
            }
        } else {
            values.insert(def.name.to_string(), value);
        }
    }
    let host = values["host"].as_str().unwrap_or_default().trim().to_string();
    if host.is_empty() {
        return Err(validation_failure("host", "The host is required"));
    }
    values.insert("host".into(), json!(host));
    if !values["port"].as_i64().is_some_and(|port| (1..=65535).contains(&port)) {
        return Err(validation_failure("port", "The port is a number from 1 to 65535"));
    }
    if values["tvCategory"].as_str().is_none_or(|category| category.trim().is_empty()) {
        return Err(validation_failure("tvCategory", "Sonoko needs its own category, so it never touches other downloads"));
    }
    if let Some(ratio) = values.get("seedRatio").map(|ratio| ratio.as_str().map(str::to_string).unwrap_or_else(|| ratio.to_string())) {
        let ratio = ratio.trim().to_string();
        if !ratio.is_empty() && !ratio.parse::<f64>().is_ok_and(|ratio| (0.0..=1000.0).contains(&ratio)) {
            return Err(validation_failure("seedRatio", "The seed ratio is a number such as 1.5, or empty"));
        }
        values.insert("seedRatio".into(), json!(ratio));
    }
    if values.get("seedTime").is_some_and(|minutes| !minutes.as_i64().is_some_and(|minutes| minutes >= 0)) {
        return Err(validation_failure("seedTime", "The seed time is a number of minutes, 0 for none"));
    }
    let priority = body["priority"].as_i64().unwrap_or(1);
    if !(1..=50).contains(&priority) {
        return Err(validation_failure("priority", "The priority is between 1 and 50"));
    }
    Ok(DownloadClientRow {
        id,
        name,
        implementation: kind.implementation.to_string(),
        enable: body["enable"].as_bool().unwrap_or(true),
        priority,
        remove_completed_downloads: body["removeCompletedDownloads"].as_bool().unwrap_or(true),
        remove_failed_downloads: body["removeFailedDownloads"].as_bool().unwrap_or(true),
        settings_json: Value::Object(values).to_string(),
        secrets_enc: (!secrets.is_empty()).then(|| state.secrets.seal(&Value::Object(secrets).to_string())),
        tags_json: json!(body["tags"].as_array().cloned().unwrap_or_default()).to_string(),
    })
}

/// How the adapter reaches a stored client.
pub(crate) fn client_settings(state: &AppState, row: &DownloadClientRow) -> Result<ClientSettings, String> {
    let values: Map<String, Value> = serde_json::from_str(&row.settings_json).map_err(|error| error.to_string())?;
    let secrets: Map<String, Value> = match &row.secrets_enc {
        Some(sealed) => {
            serde_json::from_str(&state.secrets.open(sealed).map_err(|error| error.to_string())?).map_err(|error| error.to_string())?
        }
        None => Map::new(),
    };
    let text = |map: &Map<String, Value>, key: &str| map.get(key).and_then(Value::as_str).unwrap_or_default().trim().to_string();
    let scheme = if values.get("useSsl").and_then(Value::as_bool).unwrap_or(false) { "https" } else { "http" };
    let port = values.get("port").and_then(Value::as_i64).unwrap_or(8080);
    let url_base = text(&values, "urlBase");
    let url_base = url_base.trim_matches('/');
    let address = if url_base.is_empty() {
        format!("{scheme}://{}:{port}/", text(&values, "host"))
    } else {
        format!("{scheme}://{}:{port}/{url_base}/", text(&values, "host"))
    };
    let base: url::Url = address.parse().map_err(|_| format!("{address} is not a valid address"))?;
    let category = text(&values, "tvCategory");
    Ok(match row.implementation.as_str() {
        "Sabnzbd" => ClientSettings::Sabnzbd { base, api_key: text(&secrets, "apiKey"), category },
        _ => ClientSettings::Qbittorrent { base, username: text(&values, "username"), password: text(&secrets, "password"), category },
    })
}

/// Tests a client; answers what it found, or Sonarr's validation failure.
pub(crate) async fn test_client_row(state: &AppState, row: &DownloadClientRow) -> Result<sonoko_clients::ClientHealth, ApiError> {
    let settings = client_settings(state, row).map_err(|problem| validation_failure("host", problem))?;
    let health = settings.test().await.map_err(|error| match &error {
        ClientError::Unauthorized(_) => {
            validation_failure(if row.implementation == "Sabnzbd" { "apiKey" } else { "password" }, error.to_string())
        }
        _ => validation_failure("host", error.to_string()),
    })?;
    if !health.category_exists {
        return Err(validation_failure(
            "tvCategory",
            format!("The category {} does not exist in {}: create it there first", health.category, row.name),
        ));
    }
    Ok(health)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveQuery {
    #[serde(default)]
    force_save: bool,
    /// What Sonarr's UI sends when the same settings are saved again after a failed test.
    #[serde(default)]
    skip_testing: bool,
}

impl SaveQuery {
    pub(crate) fn force(&self) -> bool {
        self.force_save || self.skip_testing
    }
}

async fn save_client(state: &AppState, id: i64, body: &Value, force: bool) -> Result<DownloadClientRow, ApiError> {
    let stored = if id == 0 { None } else { Some(state.store.download_client(id).await?.ok_or_else(ApiError::not_found)?) };
    let row = client_row(state, id, body, stored.as_ref())?;
    if let Some(other) = state.store.download_client_named(&row.name).await?
        && other != id
    {
        return Err(validation_failure("name", format!("A download client called {} exists", row.name)));
    }
    // As Sonarr: an enabled client is tested before it is saved, unless the user saves anyway.
    if row.enable && !force {
        test_client_row(state, &row).await?;
    }
    let id = state.store.save_download_client(&row).await?.ok_or_else(ApiError::not_found)?;
    let _ = state.jobs.run_task_now("CheckHealth").await;
    state.store.download_client(id).await?.ok_or_else(ApiError::not_found)
}

pub async fn list_clients(State(state): State<AppState>) -> Result<Json<Vec<Value>>, ApiError> {
    Ok(Json(state.store.download_clients().await?.iter().map(|row| client_resource(&state, row)).collect()))
}

pub async fn get_client(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<Value>, ApiError> {
    let row = state.store.download_client(id).await?.ok_or_else(ApiError::not_found)?;
    Ok(Json(client_resource(&state, &row)))
}

pub async fn add_client(
    State(state): State<AppState>,
    Query(query): Query<SaveQuery>,
    Json(body): Json<Value>,
) -> Result<Response, ApiError> {
    let row = save_client(&state, 0, &body, query.force()).await?;
    Ok((StatusCode::CREATED, Json(client_resource(&state, &row))).into_response())
}

pub async fn edit_client(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(query): Query<SaveQuery>,
    Json(body): Json<Value>,
) -> Result<Response, ApiError> {
    let row = save_client(&state, id, &body, query.force()).await?;
    Ok((StatusCode::ACCEPTED, Json(client_resource(&state, &row))).into_response())
}

pub async fn delete_client(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<Value>, ApiError> {
    if state.store.delete_download_client(id).await? {
        let _ = state.jobs.run_task_now("CheckHealth").await;
        Ok(Json(json!({})))
    } else {
        Err(ApiError::not_found())
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientBulk {
    ids: Vec<i64>,
    enable: Option<bool>,
    priority: Option<i64>,
    remove_completed_downloads: Option<bool>,
    remove_failed_downloads: Option<bool>,
    tags: Option<Vec<i64>>,
    /// add | remove | replace
    apply_tags: Option<String>,
}

/// `PUT /downloadclient/bulk`: the Manage Clients dialog.
pub async fn edit_clients(State(state): State<AppState>, Json(body): Json<ClientBulk>) -> Result<Response, ApiError> {
    if let Some(priority) = body.priority
        && !(1..=50).contains(&priority)
    {
        return Err(validation_failure("priority", "The priority is between 1 and 50"));
    }
    let mut changed = Vec::new();
    for mut row in state.store.download_clients().await?.into_iter().filter(|row| body.ids.contains(&row.id)) {
        row.enable = body.enable.unwrap_or(row.enable);
        row.priority = body.priority.unwrap_or(row.priority);
        row.remove_completed_downloads = body.remove_completed_downloads.unwrap_or(row.remove_completed_downloads);
        row.remove_failed_downloads = body.remove_failed_downloads.unwrap_or(row.remove_failed_downloads);
        if let Some(tags) = &body.tags {
            let mut now: Vec<i64> = serde_json::from_str(&row.tags_json).unwrap_or_default();
            match body.apply_tags.as_deref() {
                Some("remove") => now.retain(|tag| !tags.contains(tag)),
                Some("replace") => now = tags.clone(),
                _ => now.extend(tags.iter().filter(|tag| !now.contains(tag)).copied().collect::<Vec<_>>()),
            }
            row.tags_json = json!(now).to_string();
        }
        state.store.save_download_client(&row).await?;
        changed.push(client_resource(&state, &row));
    }
    let _ = state.jobs.run_task_now("CheckHealth").await;
    Ok((StatusCode::ACCEPTED, Json(json!(changed))).into_response())
}

#[derive(Debug, Deserialize)]
pub struct IdList {
    pub(crate) ids: Vec<i64>,
}

pub async fn delete_clients(State(state): State<AppState>, Json(body): Json<IdList>) -> Result<Json<Value>, ApiError> {
    for id in body.ids {
        state.store.delete_download_client(id).await?;
    }
    let _ = state.jobs.run_task_now("CheckHealth").await;
    Ok(Json(json!({})))
}

/// `POST /downloadclient/test`: tests a client as the form holds it, without saving.
pub async fn test_client(State(state): State<AppState>, Json(body): Json<Value>) -> Result<Json<Value>, ApiError> {
    let id = body["id"].as_i64().unwrap_or(0);
    let stored = if id == 0 { None } else { state.store.download_client(id).await? };
    let row = client_row(&state, id, &body, stored.as_ref())?;
    let health = test_client_row(&state, &row).await?;
    Ok(Json(json!(health)))
}

/// `POST /downloadclient/testall`.
pub async fn test_all_clients(State(state): State<AppState>) -> Result<Json<Vec<Value>>, ApiError> {
    let mut results = Vec::new();
    for row in state.store.download_clients().await? {
        let outcome = test_client_row(&state, &row).await;
        let failures = match &outcome {
            Ok(_) => json!([]),
            Err(error) => error.body.clone(),
        };
        results.push(json!({ "id": row.id, "isValid": outcome.is_ok(), "validationFailures": failures }));
    }
    Ok(Json(results))
}

// ── Path maps ───────────────────────────────────────────────────────────────

/// A prefix with exactly one trailing separator, so `/data` and `/data/` are the same map.
fn prefix(path: &str) -> String {
    let path = path.trim();
    let separator = if path.contains('\\') && !path.contains('/') { '\\' } else { '/' };
    format!("{}{separator}", path.trim_end_matches(['/', '\\']))
}

/// Translates a path through a map: `None` when the path is not under the remote prefix.
pub fn map_path(remote_prefix: &str, local_prefix: &str, path: &str) -> Option<PathBuf> {
    let rest = path.strip_prefix(remote_prefix).or_else(|| (format!("{path}/") == remote_prefix).then_some(""))?;
    Some(FsPath::new(local_prefix).join(rest.replace('\\', "/")))
}

/// The bible's check before a map is saved: the local side exists, and real paths cross it. For Shoko, Shoko's
/// managed folders under the remote prefix must exist locally, with a few of their files; for a client, Sonoko must
/// be able to write and delete a file in the local folder.
async fn check_path_map(state: &AppState, map: &PathMapRow) -> Result<String, String> {
    let local = FsPath::new(&map.local_prefix);
    if !local.is_dir() {
        return Err(format!("{} is not a folder Sonoko can see", map.local_prefix));
    }
    if map.service == "shoko" {
        let folders = state.store.folders().await.map_err(|error| error.to_string())?;
        let under: Vec<_> = folders.iter().filter(|folder| prefix(&folder.path).starts_with(&map.remote_prefix)).collect();
        if under.is_empty() {
            let known: Vec<&str> = folders.iter().map(|folder| folder.path.as_str()).collect();
            return Err(if known.is_empty() {
                "Sonoko knows none of Shoko's managed folders yet; wait for the mirror".into()
            } else {
                format!("None of Shoko's managed folders is under {}. They are: {}", map.remote_prefix, known.join(", "))
            });
        }
        let mut files_checked = 0;
        for folder in &under {
            let mapped = map_path(&map.remote_prefix, &map.local_prefix, &prefix(&folder.path)).ok_or("unreachable")?;
            if !mapped.is_dir() {
                return Err(format!("Shoko's folder {} maps to {}, which Sonoko cannot see", folder.path, mapped.display()));
            }
            for file in state.store.files_under(&prefix(&folder.path), 3).await.map_err(|error| error.to_string())? {
                let mapped = map_path(&map.remote_prefix, &map.local_prefix, &file).ok_or("unreachable")?;
                if !mapped.is_file() {
                    return Err(format!("Shoko's file {file} maps to {}, which does not exist", mapped.display()));
                }
                files_checked += 1;
            }
        }
        Ok(format!("{} Shoko folders and {files_checked} files found through the map", under.len()))
    } else {
        let probe = local.join(format!(".sonoko-path-check-{}", rand_suffix()));
        tokio::fs::write(&probe, b"sonoko").await.map_err(|error| format!("Sonoko cannot write in {}: {error}", local.display()))?;
        let _ = tokio::fs::remove_file(&probe).await;
        Ok(format!("Sonoko can write in {}", local.display()))
    }
}

pub(crate) fn rand_suffix() -> String {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|elapsed| elapsed.subsec_nanos()).unwrap_or(0);
    format!("{}-{nanos}", std::process::id())
}

fn path_map_resource(map: &PathMapRow) -> Value {
    json!({
        "id": map.id,
        "service": if map.service == "shoko" { "shoko" } else { "downloadClient" },
        "downloadClientId": map.download_client_id,
        "remotePath": map.remote_prefix,
        "localPath": map.local_prefix,
        "checkedAt": map.checked_at,
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PathMapBody {
    service: String,
    download_client_id: Option<i64>,
    remote_path: String,
    local_path: String,
}

async fn save_path_map(state: &AppState, id: i64, body: PathMapBody, force: bool) -> Result<PathMapRow, ApiError> {
    let service = match body.service.as_str() {
        "shoko" => "shoko",
        "downloadClient" | "download_client" => "download_client",
        _ => return Err(validation_failure("service", "A path map is for shoko or a downloadClient")),
    };
    let client = if service == "download_client" {
        let id = body.download_client_id.ok_or_else(|| validation_failure("downloadClientId", "Choose the download client"))?;
        state
            .store
            .download_client(id)
            .await?
            .ok_or_else(|| validation_failure("downloadClientId", format!("There is no download client {id}")))?;
        Some(id)
    } else {
        None
    };
    if body.remote_path.trim().is_empty() || body.local_path.trim().is_empty() {
        return Err(validation_failure("remotePath", "Both paths are required"));
    }
    let local = prefix(&body.local_path);
    if !FsPath::new(&local).is_absolute() {
        return Err(validation_failure("localPath", "The local path must be absolute"));
    }
    let mut map = PathMapRow {
        id,
        service: service.into(),
        download_client_id: client,
        remote_prefix: prefix(&body.remote_path),
        local_prefix: local,
        checked_at: None,
    };
    let clash = state.store.path_maps().await?.into_iter().any(|other| {
        other.id != id
            && other.service == map.service
            && other.download_client_id == map.download_client_id
            && other.remote_prefix == map.remote_prefix
    });
    if clash {
        return Err(validation_failure("remotePath", "That remote path is mapped already"));
    }
    match check_path_map(state, &map).await {
        Ok(_) => map.checked_at = Some(now()),
        Err(problem) if !force => return Err(validation_failure("localPath", problem)),
        Err(_) => {}
    }
    let id = state.store.save_path_map(&map).await?.ok_or_else(ApiError::not_found)?;
    map.id = id;
    let _ = state.jobs.run_task_now("CheckHealth").await;
    Ok(map)
}

pub async fn list_path_maps(State(state): State<AppState>) -> Result<Json<Vec<Value>>, ApiError> {
    Ok(Json(state.store.path_maps().await?.iter().map(path_map_resource).collect()))
}

pub async fn add_path_map(
    State(state): State<AppState>,
    Query(query): Query<SaveQuery>,
    Json(body): Json<PathMapBody>,
) -> Result<Response, ApiError> {
    let map = save_path_map(&state, 0, body, query.force()).await?;
    Ok((StatusCode::CREATED, Json(path_map_resource(&map))).into_response())
}

pub async fn edit_path_map(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(query): Query<SaveQuery>,
    Json(body): Json<PathMapBody>,
) -> Result<Response, ApiError> {
    if !state.store.path_maps().await?.iter().any(|map| map.id == id) {
        return Err(ApiError::not_found());
    }
    let map = save_path_map(&state, id, body, query.force()).await?;
    Ok((StatusCode::ACCEPTED, Json(path_map_resource(&map))).into_response())
}

pub async fn delete_path_map(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<Value>, ApiError> {
    if state.store.delete_path_map(id).await? { Ok(Json(json!({}))) } else { Err(ApiError::not_found()) }
}

// ── The health job ──────────────────────────────────────────────────────────

/// What stops Move and keep seeding: no qBittorrent, or one that does not see Shoko's drop folder.
pub(crate) async fn seed_in_place_problems(state: &AppState) -> Result<Vec<String>, ApiError> {
    let maps = state.store.path_maps().await?;
    let folders = state.store.folders().await?;
    let clients: Vec<_> =
        state.store.download_clients().await?.into_iter().filter(|row| row.enable && row.implementation == "QBittorrent").collect();
    if clients.is_empty() {
        return Ok(vec!["Move and keep seeding needs an enabled qBittorrent".into()]);
    }
    let Some(folder) = folders.iter().filter(|folder| folder.drop_source).min_by_key(|folder| folder.id) else {
        return Ok(vec!["Shoko has no drop source folder to move torrents into".into()]);
    };
    let root = crate::handoff::to_local(&maps, "shoko", None, &folder.path);
    let mut problems = Vec::new();
    for row in clients {
        let seen = match crate::grab::client_for(state, &row).await {
            Ok(client) => crate::handoff::client_sees(&client, &maps, row.id, &root).await,
            Err(error) => Err(error.message()),
        };
        if let Err(problem) = seen {
            problems.push(format!("{}: {problem}", row.name));
        }
    }
    Ok(problems)
}

/// Whether Shoko renames or moves files on import, which breaks a torrent seeding them. Kept as a warning, since the
/// download itself still reaches the library.
async fn renaming_warning(state: &AppState) -> Option<String> {
    let what = match state.shoko.client()?.relocates_on_import().await.ok()? {
        (true, true) => "renames and moves",
        (true, false) => "renames",
        (false, true) => "moves",
        (false, false) => return None,
    };
    Some(format!("Shoko {what} files on import, so torrents set to Move and keep seeding stop seeding once Shoko knows them"))
}

/// The `CheckHealth` job: every service checked for System > Status (enabled clients reachable with their category,
/// Jellyfin and Shokofin among them), and every path map resolving (bible, "Observability").
pub async fn check_health(state: &AppState) -> JobResult {
    let store_error = |error: sonoko_store::StoreError| JobError::Retry(error.to_string());
    let mut client_checks = Vec::new();
    let clients = state.store.download_clients().await.map_err(store_error)?;
    let services = crate::services::refresh(state).await;
    for row in services.iter().filter(|row| matches!(row.service, "sabnzbd" | "qbittorrent")) {
        if row.state == crate::services::ServiceState::Error {
            client_checks.push(finding("DownloadClientCheck", HealthLevel::Error, format!("{}: {}", row.name, row.message)));
        }
    }
    if clients.iter().all(|row| !row.enable) {
        client_checks.push(finding("DownloadClientCheck", HealthLevel::Warning, "No download client is enabled"));
    }
    state.health.set("clients", client_checks);
    let mut map_checks = Vec::new();
    for map in state.store.path_maps().await.map_err(store_error)? {
        if let Err(problem) = check_path_map(state, &map).await {
            map_checks.push(finding(
                "PathMapCheck",
                HealthLevel::Error,
                format!("The path map {} → {}: {problem}", map.remote_prefix, map.local_prefix),
            ));
        }
    }
    let handoff = crate::handoff::settings(state).await.map_err(|error| JobError::Retry(error.message()))?;
    if handoff.seed_in_place {
        let problems = seed_in_place_problems(state).await.map_err(|error| JobError::Retry(error.message()))?;
        map_checks.extend(problems.into_iter().map(|problem| finding("PathMapCheck", HealthLevel::Error, problem)));
        map_checks.extend(renaming_warning(state).await.map(|warning| finding("ShokoRenameCheck", HealthLevel::Warning, warning)));
    }
    state.health.set("pathmaps", map_checks);
    Ok(format!("Checked {} services and the path maps", services.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefixes_and_mapping() {
        assert_eq!(prefix("/data/anime"), "/data/anime/");
        assert_eq!(prefix("/data/anime//"), "/data/anime/");
        assert_eq!(prefix(r"D:\Anime"), r"D:\Anime\");
        assert_eq!(map_path("/anime/", "/data/anime/", "/anime/Show/01.mkv"), Some(PathBuf::from("/data/anime/Show/01.mkv")));
        assert_eq!(map_path(r"D:\Anime\", "/mnt/anime/", r"D:\Anime\Show\01.mkv"), Some(PathBuf::from("/mnt/anime/Show/01.mkv")));
        assert_eq!(map_path("/anime/", "/data/anime/", "/animex/01.mkv"), None);
        assert_eq!(map_path("/anime/", "/data/anime/", "/anime"), Some(PathBuf::from("/data/anime/")));
    }
}
