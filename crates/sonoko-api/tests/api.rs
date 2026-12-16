use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::Value;
use sonoko_api::{AppInfo, AppState, router};
use sonoko_mirror::StatusBoard;
use sonoko_store::{FolderRow, Store};
use tower::ServiceExt;

async fn state(url_base: &str) -> AppState {
    let store = Store::open_in_memory().await.unwrap();
    let mut tx = store.begin().await.unwrap();
    sonoko_store::replace_folders(
        &mut tx,
        &[FolderRow { id: 1, name: "Anime".into(), path: "/data/anime/".into(), drop_source: false, drop_destination: true }],
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let status = StatusBoard::new();
    status.update(|status| status.configured = true);
    AppState {
        store,
        status,
        info: Arc::new(AppInfo {
            version: "0.1.0".into(),
            start_time: "2026-12-16T09:00:00.000000Z".into(),
            app_data: "/config".into(),
            url_base: url_base.into(),
        }),
        api_key: Arc::from("secret-key"),
    }
}

async fn get(state: &AppState, uri: &str, key: Option<&str>) -> (StatusCode, Value) {
    let mut request = Request::builder().uri(uri);
    if let Some(key) = key {
        request = request.header("X-Api-Key", key);
    }
    let response = router(state.clone()).oneshot(request.body(Body::empty()).unwrap()).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

#[tokio::test]
async fn ping_is_open_and_the_api_needs_the_key() {
    let state = state("").await;
    assert_eq!(get(&state, "/ping", None).await, (StatusCode::OK, serde_json::json!({"status": "OK"})));
    assert_eq!(get(&state, "/api/v3/system/status", None).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(get(&state, "/api/v3/system/status", Some("wrong")).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(get(&state, "/api/v3/health?apikey=secret-key", None).await.0, StatusCode::OK);
    assert_eq!(get(&state, "/api/v3/nothing", Some("secret-key")).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn system_status_reports_the_app_shoko_and_the_mirror() {
    let state = state("").await;
    let (status, body) = get(&state, "/api/v3/system/status", Some("secret-key")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["appName"], "Sonoko");
    assert_eq!(body["version"], "0.1.0");
    assert_eq!(body["databaseType"], "sqLite");
    assert_eq!(body["schemaVersion"], 1);
    assert!(body["databaseVersion"].as_str().unwrap().starts_with('3'));
    assert_eq!(body["shoko"]["configured"], true);
    assert_eq!(body["shoko"]["reachable"], false);
    assert_eq!(body["mirror"]["folders"], 1);
}

#[tokio::test]
async fn health_lists_the_shoko_findings() {
    let state = state("").await;
    let (_, body) = get(&state, "/api/v3/health", Some("secret-key")).await;
    assert_eq!(body[0]["source"], "ShokoConnection");
    assert_eq!(body[0]["type"], "error");
}

#[tokio::test]
async fn folders_and_the_url_base() {
    let state = state("/sonoko").await;
    let (status, body) = get(&state, "/sonoko/api/v3/shoko/folder", Some("secret-key")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body[0]["dropDestination"], true);
    assert_eq!(get(&state, "/sonoko/ping", None).await.0, StatusCode::OK);
    assert_eq!(get(&state, "/api/v3/shoko/folder", Some("secret-key")).await.0, StatusCode::NOT_FOUND);
}
