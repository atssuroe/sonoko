//! Helpers shared by the settings tests.
#![allow(dead_code)]

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use serde_json::Value;
use sonoko_api::{AppInfo, AppState, router};
use sonoko_library::Library;
use sonoko_mirror::StatusBoard;
use sonoko_store::Store;
use tower::ServiceExt;

pub const KEY: &str = "secret-key";

pub async fn state() -> AppState {
    let store = Store::open_in_memory().await.unwrap();
    let info = AppInfo { version: "0.2.0".into(), start_time: "2026-12-17T09:00:00.000000Z".into(), ..Default::default() };
    let media = std::env::temp_dir().join(format!("sonoko-settings-media-{}", std::process::id()));
    AppState::new(store.clone(), Library::new(store), StatusBoard::new(), info, KEY, media)
}

pub struct Answer {
    pub status: StatusCode,
    pub body: Value,
}

pub async fn api(state: &AppState, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let mut request = Request::builder().method(method).uri(uri).header("X-Api-Key", KEY);
    let body = match body {
        Some(body) => {
            request = request.header(header::CONTENT_TYPE, "application/json");
            Body::from(body.to_string())
        }
        None => Body::empty(),
    };
    let response = router(state.clone()).oneshot(request.body(body).unwrap()).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 24).await.unwrap();
    Answer { status, body: serde_json::from_slice(&bytes).unwrap_or(Value::Null) }
}

/// A JSON fixture recorded from Shoko.
pub fn shoko_fixture(name: &str) -> Value {
    let path = format!("{}/../../fixtures/shoko-v6.0.1/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}
