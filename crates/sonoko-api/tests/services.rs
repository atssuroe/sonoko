//! System > Status > Services: a row for every service, healthy or not, with Jellyfin and Shokofin checked through
//! Jellyfin's API.

mod common;

use common::api;
use serde_json::{Value, json};
use sonoko_api::AppState;
use sonoko_store::DownloadClientRow;
use wiremock::matchers::{header, method, path, query_param};
use wiremock::{Mock, MockGuard, MockServer, ResponseTemplate};

const SHOKOFIN: &str = "5216ccbf-d24a-4eb3-8a7e-7da4230b7052";

fn row<'a>(services: &'a Value, service: &str) -> &'a Value {
    services["services"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["service"] == service)
        .unwrap_or_else(|| panic!("no {service} row: {services}"))
}

fn texts(row: &Value, key: &str) -> Vec<String> {
    row[key]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item.as_str().map(str::to_string).unwrap_or_else(|| item["message"].as_str().unwrap().to_string()))
        .collect()
}

async fn check(state: &AppState) -> Value {
    let answer = api(state, "POST", "/api/v3/system/services/check", None).await;
    assert_eq!(answer.status.as_u16(), 200, "{}", answer.body);
    answer.body
}

/// A Jellyfin with Shokofin installed, answering only to the right key (anything else gets no answer it understands),
/// partway through a library scan.
async fn jellyfin() -> MockServer {
    let server = MockServer::start().await;
    let answers = [
        ("/System/Info", json!({ "ServerName": "Media", "Version": "10.11.11" })),
        ("/ScheduledTasks", json!([{ "Key": "RefreshLibrary", "State": "Running", "CurrentProgressPercentage": 43.2 }])),
        // Jellyfin writes plugin IDs without dashes.
        ("/Plugins", json!([{ "Name": "Shoko", "Version": "6.1.1.0", "Id": SHOKOFIN.replace('-', ""), "Status": "Active" }])),
        (
            &*Box::leak(format!("/Plugins/{SHOKOFIN}/Configuration").into_boxed_str()),
            json!({ "SignalR_AutoConnectEnabled": false, "SignalR_FileEvents": true, "DefaultLibraryStructure": "AniDB_Anime" }),
        ),
        ("/Shokofin/Host/Version", json!({ "Version": "6.0.1" })),
    ];
    for (route, body) in answers {
        Mock::given(method("GET"))
            .and(path(route))
            .and(header("Authorization", "MediaBrowser Token=\"jf-key\""))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .mount(&server)
            .await;
    }
    server
}

async fn link(server: &MockServer, connected: bool) -> MockGuard {
    let body = json!({ "IsUsable": true, "IsActive": connected, "State": if connected { "Connected" } else { "Disconnected" } });
    Mock::given(method("GET"))
        .and(path("/Shokofin/SignalR/Status"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount_as_scoped(server)
        .await
}

#[tokio::test]
async fn every_service_has_a_row_even_when_nothing_is_set_up() {
    let state = common::state().await;
    let services = api(&state, "GET", "/api/v3/system/services", None).await.body;
    assert!(services["checkedAt"].is_string(), "{services}");
    for service in ["shoko", "jellyfin", "shokofin", "prowlarr", "sabnzbd", "qbittorrent"] {
        assert_eq!(row(&services, service)["state"], "notConfigured", "{service}: {services}");
    }
    assert!(row(&services, "jellyfin")["message"].as_str().unwrap().contains("Settings > Connect"));
}

#[tokio::test]
async fn jellyfin_and_shokofin_are_checked_through_jellyfin() {
    let state = common::state().await;
    let server = jellyfin().await;
    let saved = api(&state, "PUT", "/api/v3/settings/jellyfin", Some(json!({ "url": server.uri(), "apiKey": "jf-key" }))).await;
    assert_eq!((saved.status.as_u16(), saved.body["apiKey"].as_str()), (200, Some("********")), "the key reads back masked");

    let down = link(&server, false).await;
    let tested = api(&state, "POST", "/api/v3/jellyfin/test", Some(json!({ "url": server.uri(), "apiKey": "********" }))).await;
    assert_eq!(tested.status.as_u16(), 200, "{}", tested.body);
    assert_eq!((tested.body["version"].as_str(), tested.body["shokofinVersion"].as_str()), (Some("10.11.11"), Some("6.1.1.0")));
    assert_eq!(tested.body["shokofinConnected"], false);

    let services = check(&state).await;
    let jellyfin = row(&services, "jellyfin");
    assert_eq!((jellyfin["state"].as_str(), jellyfin["version"].as_str()), (Some("warning"), Some("10.11.11")), "{jellyfin}");
    assert!(jellyfin["message"].as_str().unwrap().contains("library scan is running (43%)"), "{jellyfin}");
    let shokofin = row(&services, "shokofin");
    assert_eq!((shokofin["state"].as_str(), shokofin["version"].as_str()), (Some("error"), Some("6.1.1.0")), "{shokofin}");
    assert!(shokofin["message"].as_str().unwrap().contains("live link to Shoko is disconnected"), "{shokofin}");
    assert!(texts(shokofin, "issues").iter().any(|issue| issue.contains("Auto Connect on Start is off")), "{shokofin}");
    let details = texts(shokofin, "details");
    assert!(
        details.contains(&"Reaches Shoko 6.0.1".to_string()) && details.contains(&"Library structure: AniDB anime".to_string()),
        "{details:?}"
    );
    // Shokofin's problems are on Health too.
    let health = api(&state, "GET", "/api/v3/health", None).await.body;
    assert!(health.as_array().unwrap().iter().any(|check| check["source"] == "ShokofinCheck" && check["type"] == "error"), "{health}");

    // Once Shokofin's link is up, only the settings warning is left.
    drop(down);
    let _up = link(&server, true).await;
    let services = check(&state).await;
    let shokofin = row(&services, "shokofin");
    assert_eq!(shokofin["state"], "warning", "{shokofin}");
    assert!(texts(shokofin, "details").iter().any(|detail| detail.starts_with("Live link to Shoko: connected")));
}

#[tokio::test]
async fn a_refused_key_is_reported_on_both_rows() {
    let state = common::state().await;
    let server = MockServer::start().await;
    Mock::given(method("GET")).respond_with(ResponseTemplate::new(401)).mount(&server).await;
    api(&state, "PUT", "/api/v3/settings/jellyfin", Some(json!({ "url": server.uri(), "apiKey": "wrong" }))).await;
    let services = check(&state).await;
    assert_eq!(row(&services, "jellyfin")["state"], "error");
    assert!(row(&services, "jellyfin")["message"].as_str().unwrap().contains("refused the API key"), "{services}");
    assert_eq!(row(&services, "shokofin")["state"], "error");
    let tested = api(&state, "POST", "/api/v3/jellyfin/test", Some(json!({ "url": server.uri(), "apiKey": "wrong" }))).await;
    assert_eq!(tested.status.as_u16(), 400);
}

#[tokio::test]
async fn download_clients_and_prowlarr_show_their_versions() {
    let state = common::state().await;
    let sab = MockServer::start().await;
    for (mode, body) in [("version", json!({ "version": "4.4.1" })), ("get_cats", json!({ "categories": ["sonoko"] }))] {
        Mock::given(method("GET"))
            .and(path("/api"))
            .and(query_param("mode", mode))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .mount(&sab)
            .await;
    }
    let address: url::Url = sab.uri().parse().unwrap();
    let settings = json!({ "host": address.host_str().unwrap(), "port": address.port().unwrap(), "useSsl": false, "urlBase": "", "tvCategory": "sonoko" });
    let client = DownloadClientRow {
        id: 0,
        name: "My SABnzbd".into(),
        implementation: "Sabnzbd".into(),
        enable: true,
        priority: 1,
        remove_completed_downloads: true,
        remove_failed_downloads: true,
        settings_json: settings.to_string(),
        secrets_enc: Some(state.secrets.seal(&json!({ "apiKey": "sab-key" }).to_string())),
        tags_json: "[]".into(),
    };
    state.store.save_download_client(&client).await.unwrap();
    let prowlarr = MockServer::start().await;
    for (route, body) in [
        ("/api/v1/system/status", json!({ "appName": "Prowlarr", "version": "1.30.2" })),
        ("/api/v1/indexer", json!([])),
        ("/api/v1/indexerstatus", json!([])),
    ] {
        Mock::given(method("GET")).and(path(route)).respond_with(ResponseTemplate::new(200).set_body_json(body)).mount(&prowlarr).await;
    }
    api(&state, "PUT", "/api/v3/config/prowlarr", Some(json!({ "url": prowlarr.uri(), "apiKey": "pk" }))).await;

    let services = check(&state).await;
    let sab = row(&services, "sabnzbd");
    assert_eq!(
        (sab["name"].as_str(), sab["state"].as_str(), sab["version"].as_str()),
        (Some("My SABnzbd"), Some("ok"), Some("4.4.1")),
        "{sab}"
    );
    assert_eq!(row(&services, "qbittorrent")["state"], "notConfigured", "no qBittorrent client is set up");
    let prowlarr = row(&services, "prowlarr");
    assert_eq!((prowlarr["state"].as_str(), prowlarr["version"].as_str()), (Some("ok"), Some("1.30.2")), "{prowlarr}");
}
