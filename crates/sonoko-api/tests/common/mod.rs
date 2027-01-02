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

/// A state with its own config folder (for backups), and the jobs running.
pub async fn state() -> AppState {
    state_with(sonoko_api::SourcesState::default()).await
}

/// `sources`: a stand-in for the artwork sites. The jobs keep the state they start with, so it can't be put in later.
pub async fn state_with(sources: sonoko_api::SourcesState) -> AppState {
    state_tuned(|state| state.artwork_sources = sources).await
}

/// `tune`: changes to the state before its jobs start with it.
pub async fn state_tuned(tune: impl FnOnce(&mut AppState)) -> AppState {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("sonoko-api-settings-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // A file database: backups (VACUUM INTO) of an in-memory one stay in memory.
    let store = Store::open(&dir.join("sonoko.db")).await.unwrap();
    let info = AppInfo {
        version: "0.2.0".into(),
        start_time: "2026-12-17T09:00:00.000000Z".into(),
        app_data: dir.display().to_string(),
        ..Default::default()
    };
    let mut state = AppState::new(store.clone(), Library::new(store), StatusBoard::new(), info, KEY, dir.join("MediaCover"));
    tune(&mut state);
    sonoko_api::seed_defaults(&state.store).await.unwrap();
    sonoko_api::start_jobs(&state).await.unwrap();
    state
}

/// Waits for a command to end, and answers it.
pub async fn finished_command(state: &AppState, id: i64) -> Value {
    for _ in 0..250 {
        let command = api(state, "GET", &format!("/api/v3/command/{id}"), None).await.body;
        if !matches!(command["status"].as_str(), Some("queued" | "started")) {
            return command;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    panic!("command {id} did not finish");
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
