//! Connection settings kept in the database: `/config/shoko`.

mod common;

use axum::http::StatusCode;
use common::{api, shoko_fixture, state};
use serde_json::json;
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

#[tokio::test]
async fn shoko_settings_are_saved_sealed_and_never_sent_back() {
    let state = state().await;
    let empty = api(&state, "GET", "/api/v3/config/shoko", None).await.body;
    assert_eq!((empty["url"].as_str(), empty["apiKey"].as_str(), empty["configured"].as_bool()), (Some(""), Some(""), Some(false)));

    // Settings need credentials, and a real URL.
    let refused = api(&state, "PUT", "/api/v3/config/shoko", Some(json!({ "url": "http://shoko:8111", "apiKey": "" }))).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);
    let refused = api(&state, "PUT", "/api/v3/config/shoko", Some(json!({ "url": "shoko", "apiKey": "k" }))).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);

    let saved = api(&state, "PUT", "/api/v3/config/shoko", Some(json!({ "url": "http://shoko:8111/", "apiKey": "shoko-key" }))).await;
    assert_eq!(saved.status, StatusCode::OK);
    assert_eq!(saved.body["url"], "http://shoko:8111");
    assert_eq!(saved.body["apiKey"], "********");
    assert_eq!(saved.body["password"], "");
    assert_eq!(saved.body["configured"], true);
    assert!(state.shoko.client().is_some());

    // In the database the key is sealed.
    let row = state.store.shoko_config().await.unwrap().unwrap();
    let sealed = row.api_key_enc.clone().unwrap();
    assert!(sealed.starts_with("v1:") && !sealed.contains("shoko-key"));
    assert_eq!(state.secrets.open(&sealed).unwrap(), "shoko-key");

    // Sending the mask back keeps the key; the device can change.
    let kept =
        api(&state, "PUT", "/api/v3/config/shoko", Some(json!({ "url": "http://shoko:8111", "apiKey": "********", "device": "box" })))
            .await;
    assert_eq!((kept.status, kept.body["device"].as_str()), (StatusCode::OK, Some("box")));
    assert_eq!(
        state.secrets.open(state.store.shoko_config().await.unwrap().unwrap().api_key_enc.as_deref().unwrap()).unwrap(),
        "shoko-key"
    );

    // An empty URL disconnects.
    let off = api(&state, "PUT", "/api/v3/config/shoko", Some(json!({ "url": "", "apiKey": "********" }))).await;
    assert_eq!((off.status, off.body["configured"].as_bool()), (StatusCode::OK, Some(false)));
    assert!(state.shoko.client().is_none());
}

#[tokio::test]
async fn testing_shoko_settings_signs_in_and_reads_the_version_without_saving() {
    let shoko = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v3/Init/Version"))
        .respond_with(ResponseTemplate::new(200).set_body_json(shoko_fixture("init-version.json")))
        .mount(&shoko)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/plugin/sonoko/v1/status"))
        .and(header("apikey", "good-key"))
        .respond_with(ResponseTemplate::new(200).set_body_json(shoko_fixture("plugin-status.json")))
        .mount(&shoko)
        .await;
    Mock::given(method("GET")).and(path("/api/plugin/sonoko/v1/status")).respond_with(ResponseTemplate::new(401)).mount(&shoko).await;

    let state = state().await;
    let good = api(&state, "POST", "/api/v3/config/shoko/test", Some(json!({ "url": shoko.uri(), "apiKey": "good-key" }))).await;
    assert_eq!(good.status, StatusCode::OK, "{}", good.body);
    assert_eq!(good.body["version"], shoko_fixture("init-version.json")["Server"]["Version"]);
    assert_eq!(good.body["plugin"]["enabled"], true);

    let bad = api(&state, "POST", "/api/v3/config/shoko/test", Some(json!({ "url": shoko.uri(), "apiKey": "bad-key" }))).await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
    assert!(bad.body["message"].as_str().unwrap().contains("credentials"), "{}", bad.body);
    assert!(state.store.shoko_config().await.unwrap().is_none());
}
