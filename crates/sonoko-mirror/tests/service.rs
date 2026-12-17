//! The background service against a fake Shoko that serves the fixtures and a real WebSocket hub.

mod common;

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, Request};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use common::*;
use sonoko_library::Library;
use sonoko_mirror::{ServiceOptions, ShokoLink, ShokoService, StatusBoard};
use sonoko_store::Store;

fn json(body: String) -> Response {
    ([("content-type", "application/json")], body).into_response()
}

async fn rest(Query(query): Query<std::collections::HashMap<String, String>>, request: Request) -> Response {
    let page = query.get("page").map(String::as_str).unwrap_or("1");
    let name = match (request.uri().path(), page) {
        ("/api/v3/Init/Version", _) => "init-version.json",
        ("/api/v3/Suspension", _) => "suspension.json",
        ("/api/plugin/sonoko/v1/status", _) => "plugin-status.json",
        ("/api/v3/Series/AniDB", "1") => "series-anidb-page-1.json",
        ("/api/v3/Series/AniDB", "2") => "series-anidb-page-2.json",
        ("/api/v3/Series/AniDB/Relations", _) => "series-anidb-relations-page-1.json",
        ("/api/v3/Episode/AniDB", "1") => "episode-anidb-page-1.json",
        ("/api/v3/Episode/AniDB", "2") => "episode-anidb-page-2.json",
        ("/api/v3/File", _) => "file-page-1.json",
        ("/api/v3/ManagedFolder", _) => "managedfolder.json",
        ("/api/v3/Series/AniDB/9004", _) => "series-anidb-9004.json",
        ("/api/v3/Series/AniDB/9004/Relations", _) => "series-anidb-9004-relations.json",
        ("/api/v3/Series/AniDB/9004/Episode", _) => "series-anidb-9004-episode.json",
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    if request.headers().get("apikey").and_then(|key| key.to_str().ok()) != Some("test-key") {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    json(fixture(name))
}

async fn hub(Query(query): Query<std::collections::HashMap<String, String>>, upgrade: WebSocketUpgrade) -> Response {
    assert_eq!(query.get("apikey").map(String::as_str), Some("test-key"));
    assert_eq!(query.get("feeds").map(String::as_str), Some("metadata,file,release,managedfolder,suspension"));
    upgrade.on_upgrade(serve_hub)
}

fn record(target: &str, argument: serde_json::Value) -> Message {
    Message::text(format!("{}\u{1e}", serde_json::json!({"type": 1, "target": target, "arguments": [argument]})))
}

async fn serve_hub(mut socket: WebSocket) {
    let Some(Ok(Message::Text(handshake))) = socket.recv().await else { return };
    assert!(handshake.as_str().starts_with("{\"protocol\":\"json\""));
    socket.send(Message::text("{}\u{1e}")).await.unwrap();
    socket.send(record("feed.joined", serde_json::json!(["metadata", "file", "release", "managedfolder", "suspension"]))).await.unwrap();
    let suspensions: serde_json::Value = serde_json::from_str(&fixture("suspension.json")).unwrap();
    socket.send(record("suspension:connected", suspensions)).await.unwrap();
    let added: serde_json::Value = serde_json::from_str(&fixture("signalr-series-added-9004.json")).unwrap();
    socket.send(record("metadata:series.added", added["arguments"][0].clone())).await.unwrap();
    // Keep the connection open, answering nothing, until the client goes.
    while let Some(Ok(_)) = socket.recv().await {}
}

#[tokio::test]
async fn the_service_mirrors_then_follows_events() {
    let app = Router::new().route("/signalr/aggregate", get(hub)).fallback(rest);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let store = Store::open_in_memory().await.unwrap();
    let status = StatusBoard::new();
    let options = ServiceOptions { mirror: small_pages(), settle: Duration::from_millis(50), ..ServiceOptions::default() };
    let service =
        ShokoService::new(Arc::new(client_for(&format!("http://{address}"))), Library::new(store.clone()), status.clone(), options);
    let task = service.spawn();

    // The full mirror runs first and builds the franchise; then the queued "series added" event brings in 9004,
    // which joins it once the feed settles.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
    while store.franchise_of(9004).await.unwrap().is_none() {
        assert!(tokio::time::Instant::now() < deadline, "9004 never joined a franchise; status: {:?}", status.snapshot());
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    task.abort();

    let franchises = store.franchises().await.unwrap();
    assert_eq!(franchises.len(), 1);
    let mut aids: Vec<i64> = store.entries(franchises[0].id).await.unwrap().iter().map(|entry| entry.aid).collect();
    aids.sort_unstable();
    assert_eq!(aids, [9001, 9002, 9003, 9004]);

    let counts = store.mirror_counts().await.unwrap();
    assert_eq!((counts.anime, counts.files, counts.folders), (4, 3, 2));
    let snapshot = status.snapshot();
    assert!(snapshot.reachable && snapshot.signalr_connected, "{snapshot:?}");
    assert_eq!(snapshot.version.as_deref(), Some("6.0.1.0"));
    assert_eq!(snapshot.plugin.as_ref().and_then(|plugin| plugin.version.as_deref()), Some("0.1.0"));
    assert_eq!(snapshot.signalr_feeds.len(), 5);
    assert_eq!(snapshot.anidb.iter().filter(|provider| provider.is_suspended).count(), 1);
    assert!(snapshot.mirror.last_completed_at.is_some());
    let sources: Vec<String> = status.health().into_iter().map(|check| check.source).collect();
    assert_eq!(sources, vec!["AniDbSuspension"]);
}

#[tokio::test]
async fn an_unreachable_shoko_shows_on_the_status_board() {
    // Nothing listens on this port.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    let store = Store::open_in_memory().await.unwrap();
    let status = StatusBoard::new();
    let task = ShokoService::new(
        Arc::new(client_for(&format!("http://{address}"))),
        Library::new(store),
        status.clone(),
        ServiceOptions::default(),
    )
    .spawn();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
    while status.snapshot().last_error.is_none() {
        assert!(tokio::time::Instant::now() < deadline);
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    task.abort();
    let snapshot = status.snapshot();
    assert!(snapshot.configured && !snapshot.reachable);
    assert_eq!(status.health()[0].source, "ShokoConnection");
}

#[tokio::test]
async fn without_the_event_feed_the_first_mirror_still_runs() {
    // The fake serves REST only: the hub route answers 404, so the WebSocket cannot open.
    let app = Router::new().fallback(rest);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let store = Store::open_in_memory().await.unwrap();
    let status = StatusBoard::new();
    let options = ServiceOptions { mirror: small_pages(), ..ServiceOptions::default() };
    let task =
        ShokoService::new(Arc::new(client_for(&format!("http://{address}"))), Library::new(store.clone()), status.clone(), options).spawn();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
    while status.snapshot().signalr_error.is_none() {
        assert!(tokio::time::Instant::now() < deadline, "{:?}", status.snapshot());
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    task.abort();
    let snapshot = status.snapshot();
    assert!(snapshot.reachable && !snapshot.signalr_connected, "{snapshot:?}");
    assert!(snapshot.mirror.last_completed_at.is_some());
    assert_eq!(store.mirror_counts().await.unwrap().anime, 3);
    let events = status.health().into_iter().find(|check| check.source == "ShokoEvents").unwrap();
    assert!(events.message.contains("WebSocket"), "{}", events.message);
}

#[tokio::test]
async fn a_full_resync_runs_inside_the_connected_service_when_asked() {
    let app = Router::new().route("/signalr/aggregate", get(hub)).fallback(rest);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let store = Store::open_in_memory().await.unwrap();
    let status = StatusBoard::new();
    let options = ServiceOptions { mirror: small_pages(), settle: Duration::from_millis(50), ..ServiceOptions::default() };
    let link = ShokoLink::new(Library::new(store.clone()), status.clone(), options);
    assert_eq!(link.full_resync().await, Err("Shoko is not configured".into()));
    let settings = sonoko_shoko::ShokoSettings {
        base_url: format!("http://{address}").parse().unwrap(),
        auth: sonoko_shoko::ShokoAuth::ApiKey("test-key".into()),
        device: "sonoko".into(),
    };
    link.connect(Some(settings), true).unwrap();

    // Wait for the first mirror and the feed.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
    while !(status.snapshot().signalr_connected && status.snapshot().mirror.last_completed_at.is_some()) {
        assert!(tokio::time::Instant::now() < deadline, "{:?}", status.snapshot());
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let first = status.snapshot().mirror.last_completed_at.unwrap();
    tokio::time::sleep(Duration::from_millis(5)).await;
    tokio::time::timeout(Duration::from_secs(15), link.full_resync()).await.unwrap().unwrap();
    let snapshot = status.snapshot();
    assert!(snapshot.mirror.last_completed_at.unwrap() > first);
    assert_eq!(snapshot.mirror.kind.as_deref(), Some("full"));
    assert!(snapshot.signalr_connected);

    // Disconnecting stops the service.
    link.connect(None, true).unwrap();
    assert!(!status.snapshot().configured);
    assert_eq!(link.full_resync().await, Err("Shoko is not configured".into()));
}
