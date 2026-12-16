//! Sonoko's HTTP API. Routes live under `/api/v3` and follow Sonarr's shapes
//! where Sonarr has the same resource, so the ported UI works unchanged.
//!
//! Every `/api` route needs the API key, sent as the `X-Api-Key` header or the
//! `apikey` query parameter. `/ping` is open, for container health checks, and
//! so is `/`, the read-only franchise view, which holds no data itself.

mod series;

use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::Html;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use serde::Serialize;
use serde_json::json;
use sonoko_library::Library;
use sonoko_mirror::{Fetcher, StatusBoard};
use sonoko_shoko::ShokoClient;
use sonoko_store::Store;
use tower_http::trace::TraceLayer;

/// Facts about this process, fixed at start.
#[derive(Debug, Clone)]
pub struct AppInfo {
    pub version: String,
    pub start_time: String,
    pub app_data: String,
    pub url_base: String,
}

#[derive(Clone)]
pub struct AppState {
    pub store: Store,
    pub library: Library,
    /// Shoko, when configured: for AniDB search.
    pub shoko: Option<Arc<ShokoClient>>,
    /// Asks Shoko for anime it has not cached, when configured.
    pub fetcher: Option<Fetcher>,
    pub status: StatusBoard,
    pub info: Arc<AppInfo>,
    pub api_key: Arc<str>,
}

/// The whole HTTP app, mounted under the URL base.
pub fn router(state: AppState) -> Router {
    let api = Router::new()
        .route("/api/v3/system/status", get(system_status))
        .route("/api/v3/health", get(health))
        .route("/api/v3/shoko/folder", get(shoko_folders))
        .route("/api/v3/series", get(series::list).post(series::add))
        .route("/api/v3/series/lookup", get(series::lookup))
        .route("/api/v3/series/preview", get(series::preview))
        .route("/api/v3/series/{id}", get(series::get_one).put(series::edit).delete(series::delete))
        .route("/api/v3/series/{id}/recompute", post(series::recompute))
        .route("/api/v3/series/{id}/override", get(series::overrides).post(series::add_override))
        .route("/api/v3/override/{id}", delete(series::delete_override))
        .route("/api/v3/episode", get(series::episodes))
        .route("/api/v3/episode/monitor", put(series::monitor_episodes))
        .route_layer(middleware::from_fn_with_state(state.clone(), require_api_key));
    let app = Router::new().route("/ping", get(ping)).route("/", get(view)).merge(api).fallback(not_found).with_state(state.clone());
    let base = state.info.url_base.trim_end_matches('/');
    // `nest` answers `/base` but not `/base/`; the view is served at both.
    let app = if base.is_empty() { app } else { Router::new().route(&format!("{base}/"), get(view)).nest(base, app) };
    app.layer(TraceLayer::new_for_http())
}

async fn require_api_key(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let from_header = request.headers().get("x-api-key").and_then(|value| value.to_str().ok()).map(str::to_string);
    let from_query = request
        .uri()
        .query()
        .and_then(|query| query.split('&').find_map(|pair| pair.strip_prefix("apikey=").map(|value| value.to_string())));
    let given = from_header.or(from_query);
    match given {
        Some(key) if constant_time_eq(key.as_bytes(), state.api_key.as_bytes()) => next.run(request).await,
        _ => (StatusCode::UNAUTHORIZED, [(header::WWW_AUTHENTICATE, "ApiKey")], Json(json!({ "message": "Unauthorized" }))).into_response(),
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

async fn ping() -> Json<serde_json::Value> {
    Json(json!({ "status": "OK" }))
}

/// The read-only franchise view. It asks for the API key and reads everything through the API.
async fn view() -> Html<&'static str> {
    Html(include_str!("view.html"))
}

async fn not_found() -> Response {
    (StatusCode::NOT_FOUND, Json(json!({ "message": "NotFound" }))).into_response()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SystemStatus {
    app_name: &'static str,
    instance_name: &'static str,
    version: String,
    start_time: String,
    app_data: String,
    url_base: String,
    os_name: &'static str,
    runtime_name: &'static str,
    database_type: &'static str,
    database_version: String,
    schema_version: i64,
    authentication: &'static str,
    shoko: sonoko_mirror::ShokoStatus,
    mirror: sonoko_store::MirrorCounts,
}

/// An error answer: `{"message": ...}` plus any extra fields.
struct ApiError {
    status: StatusCode,
    body: serde_json::Map<String, serde_json::Value>,
}

impl ApiError {
    fn new(status: StatusCode, message: impl Into<String>) -> Self {
        let mut body = serde_json::Map::new();
        body.insert("message".into(), json!(message.into()));
        Self { status, body }
    }

    fn with(mut self, key: &str, value: serde_json::Value) -> Self {
        self.body.insert(key.into(), value);
        self
    }

    fn not_found() -> Self {
        Self::new(StatusCode::NOT_FOUND, "NotFound")
    }

    fn bad_request(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, message)
    }

    fn internal(message: impl Into<String>) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, message)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        if self.status.is_server_error() {
            tracing::error!(error = ?self.body.get("message"), "API request failed");
        }
        (self.status, Json(serde_json::Value::Object(self.body))).into_response()
    }
}

impl From<sonoko_store::StoreError> for ApiError {
    fn from(error: sonoko_store::StoreError) -> Self {
        ApiError::internal(error.to_string())
    }
}

impl From<sonoko_store::SqlError> for ApiError {
    fn from(error: sonoko_store::SqlError) -> Self {
        ApiError::internal(error.to_string())
    }
}

async fn system_status(State(state): State<AppState>) -> Result<Json<SystemStatus>, ApiError> {
    let database_version = state.store.sqlite_version().await?;
    Ok(Json(SystemStatus {
        app_name: "Sonoko",
        instance_name: "Sonoko",
        version: state.info.version.clone(),
        start_time: state.info.start_time.clone(),
        app_data: state.info.app_data.clone(),
        url_base: state.info.url_base.clone(),
        os_name: std::env::consts::OS,
        runtime_name: "rust",
        database_type: "sqLite",
        database_version,
        schema_version: state.store.schema_version().await?,
        authentication: "apikey",
        shoko: state.status.snapshot(),
        mirror: state.store.mirror_counts().await?,
    }))
}

async fn health(State(state): State<AppState>) -> Json<Vec<sonoko_mirror::HealthCheck>> {
    Json(state.status.health())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FolderResource {
    id: i64,
    name: String,
    path: String,
    drop_source: bool,
    drop_destination: bool,
}

async fn shoko_folders(State(state): State<AppState>) -> Result<Json<Vec<FolderResource>>, ApiError> {
    let folders = state.store.folders().await?;
    Ok(Json(
        folders
            .into_iter()
            .map(|folder| FolderResource {
                id: folder.id,
                name: folder.name,
                path: folder.path,
                drop_source: folder.drop_source,
                drop_destination: folder.drop_destination,
            })
            .collect(),
    ))
}
