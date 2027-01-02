//! Prowlarr, the indexer list, download clients and path maps, against fake services.

mod common;

use axum::http::StatusCode;
use common::{api, finished_command, state};
use serde_json::{Value, json};
use sonoko_store::{FileRow, FolderRow, LocationRow};
use wiremock::matchers::{header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!("{}/../../fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn in_an_hour() -> String {
    sonoko_store::format_time(time::OffsetDateTime::now_utc() + time::Duration::hours(1))
}

async fn wait_for_task(state: &sonoko_api::AppState, name: &str) {
    let jobs = api(state, "GET", "/api/v3/command", None).await.body;
    for job in jobs.as_array().unwrap().iter().filter(|job| job["name"] == name) {
        finished_command(state, job["id"].as_i64().unwrap()).await;
    }
}

#[tokio::test]
async fn prowlarr_settings_feed_the_read_only_indexer_list_and_health() {
    let prowlarr = MockServer::start().await;
    for (route, body) in [
        ("/api/v1/system/status", fixture("prowlarr-v1/system-status.json")),
        ("/api/v1/indexer", fixture("prowlarr-v1/indexer.json")),
        // The tracker is backing off for another hour.
        (
            "/api/v1/indexerstatus",
            json!([{ "id": 1, "indexerId": 2, "disabledTill": in_an_hour(), "mostRecentFailure": null, "initialFailure": null }])
                .to_string(),
        ),
    ] {
        Mock::given(method("GET"))
            .and(path(route))
            .and(header("X-Api-Key", "pk"))
            .respond_with(ResponseTemplate::new(200).set_body_raw(body, "application/json"))
            .mount(&prowlarr)
            .await;
    }
    Mock::given(method("GET")).respond_with(ResponseTemplate::new(401)).mount(&prowlarr).await;
    let state = state().await;

    let missing_key = api(&state, "PUT", "/api/v3/config/prowlarr", Some(json!({ "url": prowlarr.uri(), "apiKey": "" }))).await;
    assert_eq!((missing_key.status, missing_key.body[0]["propertyName"].as_str()), (StatusCode::BAD_REQUEST, Some("apiKey")));
    let wrong = api(&state, "POST", "/api/v3/config/prowlarr/test", Some(json!({ "url": prowlarr.uri(), "apiKey": "nope" }))).await;
    assert_eq!((wrong.status, wrong.body[0]["propertyName"].as_str()), (StatusCode::BAD_REQUEST, Some("apiKey")));
    let tested = api(&state, "POST", "/api/v3/config/prowlarr/test", Some(json!({ "url": prowlarr.uri(), "apiKey": "pk" }))).await;
    assert_eq!(tested.body, json!({ "version": "1.29.2.4915", "indexers": 2 }));

    let saved = api(&state, "PUT", "/api/v3/config/prowlarr", Some(json!({ "url": prowlarr.uri(), "apiKey": "pk" }))).await;
    assert_eq!((saved.status, saved.body["apiKey"].as_str()), (StatusCode::OK, Some("********")));
    // Saving refreshes the indexer list.
    wait_for_task(&state, "RefreshIndexers").await;
    let indexers = api(&state, "GET", "/api/v3/indexer", None).await.body;
    let names: Vec<&str> = indexers.as_array().unwrap().iter().map(|indexer| indexer["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Example Usenet", "Example Tracker"]);
    assert_eq!((indexers[1]["protocol"].as_str(), indexers[1]["prowlarrEnabled"].as_bool()), (Some("torrent"), Some(false)));
    let health = api(&state, "GET", "/api/v3/health", None).await.body;
    let warning = health.as_array().unwrap().iter().find(|check| check["source"] == "IndexerStatus").unwrap();
    assert_eq!(warning["message"], "Indexers unavailable due to failures: Example Tracker");

    // Sonoko's own settings for an indexer.
    let edited =
        api(&state, "PUT", "/api/v3/indexer/1", Some(json!({ "enableRss": false, "priority": 5, "extraCategories": [5070] }))).await;
    assert_eq!(edited.status, StatusCode::ACCEPTED);
    assert_eq!((edited.body["enableRss"].as_bool(), edited.body["priority"].as_i64()), (Some(false), Some(5)));
    assert_eq!(api(&state, "PUT", "/api/v3/indexer/1", Some(json!({ "priority": 99 }))).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(api(&state, "PUT", "/api/v3/indexer/9", Some(json!({}))).await.status, StatusCode::NOT_FOUND);

    // Clearing the URL clears the list.
    api(&state, "PUT", "/api/v3/config/prowlarr", Some(json!({ "url": "" }))).await;
    assert_eq!(api(&state, "GET", "/api/v3/indexer", None).await.body, json!([]));
}

fn field<'a>(resource: &'a Value, name: &str) -> &'a Value {
    resource["fields"].as_array().unwrap().iter().find(|field| field["name"] == name).unwrap_or_else(|| panic!("no field {name}"))
}

fn set_field(resource: &mut Value, name: &str, value: Value) {
    for field in resource["fields"].as_array_mut().unwrap() {
        if field["name"] == name {
            field["value"] = value.clone();
        }
    }
}

#[tokio::test]
async fn download_clients_are_tested_before_saving_and_keep_their_secrets() {
    let sab = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api"))
        .and(query_param("mode", "version"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(fixture("sabnzbd-4/version.json"), "application/json"))
        .mount(&sab)
        .await;
    Mock::given(method("GET"))
        .and(path("/api"))
        .and(query_param("mode", "get_cats"))
        .and(query_param("apikey", "sab-key"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(fixture("sabnzbd-4/get-cats.json"), "application/json"))
        .mount(&sab)
        .await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(fixture("sabnzbd-4/bad-key.json"), "application/json"))
        .mount(&sab)
        .await;
    let address = url::Url::parse(&sab.uri()).unwrap();
    let state = state().await;

    let schema = api(&state, "GET", "/api/v3/downloadclient/schema", None).await.body;
    let kinds: Vec<&str> = schema.as_array().unwrap().iter().map(|kind| kind["implementation"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["Sabnzbd", "QBittorrent"]);
    assert_eq!(field(&schema[1], "contentLayout")["value"], 1);
    let mut client = schema[0].clone();
    client["name"] = json!("SABnzbd");
    set_field(&mut client, "host", json!(address.host_str().unwrap()));
    set_field(&mut client, "port", json!(address.port().unwrap()));
    set_field(&mut client, "apiKey", json!("wrong-key"));

    // A failing test refuses the save; saving anyway works.
    let refused = api(&state, "POST", "/api/v3/downloadclient", Some(client.clone())).await;
    assert_eq!((refused.status, refused.body[0]["propertyName"].as_str()), (StatusCode::BAD_REQUEST, Some("apiKey")), "{}", refused.body);
    set_field(&mut client, "apiKey", json!("sab-key"));
    set_field(&mut client, "tvCategory", json!("anime"));
    let no_category = api(&state, "POST", "/api/v3/downloadclient/test", Some(client.clone())).await;
    assert_eq!(no_category.body[0]["propertyName"], "tvCategory");
    set_field(&mut client, "tvCategory", json!("sonoko"));
    let tested = api(&state, "POST", "/api/v3/downloadclient/test", Some(client.clone())).await;
    assert_eq!((tested.status, tested.body["version"].as_str()), (StatusCode::OK, Some("4.4.1")));
    let created = api(&state, "POST", "/api/v3/downloadclient", Some(client.clone())).await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let id = created.body["id"].as_i64().unwrap();
    assert_eq!(field(&created.body, "apiKey")["value"], "********");
    assert_eq!(created.body["protocol"], "usenet");

    // The key is sealed in the database; sending the mask back keeps it.
    let row = state.store.download_client(id).await.unwrap().unwrap();
    assert!(!row.settings_json.contains("sab-key") && row.secrets_enc.as_deref().is_some_and(|sealed| !sealed.contains("sab-key")));
    let mut edited = created.body.clone();
    edited["priority"] = json!(3);
    let saved = api(&state, "PUT", &format!("/api/v3/downloadclient/{id}"), Some(edited)).await;
    assert_eq!((saved.status, saved.body["priority"].as_i64()), (StatusCode::ACCEPTED, Some(3)), "{}", saved.body);
    let all = api(&state, "POST", "/api/v3/downloadclient/testall", None).await.body;
    assert_eq!(all, json!([{ "id": id, "isValid": true, "validationFailures": [] }]));

    // Names are unique; a qBittorrent client saved anyway shows up unhealthy.
    let duplicate = api(&state, "POST", "/api/v3/downloadclient?forceSave=true", Some(client)).await;
    assert_eq!(duplicate.status, StatusCode::BAD_REQUEST);
    let mut qbit = schema[1].clone();
    qbit["name"] = json!("qBittorrent");
    set_field(&mut qbit, "host", json!("127.0.0.1"));
    set_field(&mut qbit, "port", json!(9));
    let forced = api(&state, "POST", "/api/v3/downloadclient?forceSave=true", Some(qbit)).await;
    assert_eq!(forced.status, StatusCode::CREATED, "{}", forced.body);
    wait_for_task(&state, "CheckHealth").await;
    let health = api(&state, "GET", "/api/v3/health", None).await.body;
    let unhealthy: Vec<&str> = health
        .as_array()
        .unwrap()
        .iter()
        .filter(|check| check["source"] == "DownloadClientCheck")
        .map(|check| check["message"].as_str().unwrap())
        .collect();
    assert_eq!(unhealthy.len(), 1, "{health}");
    assert!(unhealthy[0].starts_with("qBittorrent: "));

    // The Manage Clients dialog, and Sonarr's "save anyway" (skipTesting).
    let bulk =
        api(&state, "PUT", "/api/v3/downloadclient/bulk", Some(json!({ "ids": [id], "enable": false, "tags": [3], "applyTags": "add" })))
            .await;
    assert_eq!((bulk.body[0]["enable"].as_bool(), bulk.body[0]["tags"].clone()), (Some(false), json!([3])));
    let mut broken = schema[1].clone();
    broken["name"] = json!("Other qBit");
    set_field(&mut broken, "port", json!(9));
    assert_eq!(api(&state, "POST", "/api/v3/downloadclient", Some(broken.clone())).await.status, StatusCode::BAD_REQUEST);
    let anyway = api(&state, "POST", "/api/v3/downloadclient?skipTesting=true", Some(broken)).await;
    assert_eq!(anyway.status, StatusCode::CREATED);
    let other = anyway.body["id"].as_i64().unwrap();
    assert_eq!(api(&state, "DELETE", "/api/v3/downloadclient/bulk", Some(json!({ "ids": [other] }))).await.status, StatusCode::OK);

    assert_eq!(api(&state, "DELETE", &format!("/api/v3/downloadclient/{id}"), None).await.status, StatusCode::OK);
    let unsupported =
        api(&state, "POST", "/api/v3/downloadclient", Some(json!({ "name": "x", "implementation": "Transmission", "fields": [] }))).await;
    assert_eq!(unsupported.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn path_maps_are_checked_with_real_folders_and_files() {
    let state = state().await;
    let root = std::path::PathBuf::from(&state.info.app_data).join("mounts");
    let local = root.join("anime");
    std::fs::create_dir_all(local.join("Hoshizora Relay")).unwrap();
    // Shoko sees its folder as /media/anime; Sonoko sees it under the test folder.
    let mut tx = state.store.begin().await.unwrap();
    sonoko_store::replace_folders(
        &mut tx,
        &[FolderRow { id: 1, name: "Anime".into(), path: "/media/anime/".into(), drop_source: false, drop_destination: true }],
    )
    .await
    .unwrap();
    let file = FileRow {
        shoko_file_id: 501,
        size: 10,
        release_group: None,
        group: None,
        crc32: None,
        ed2k: None,
        original_filename: None,
        version: None,
        locations: vec![LocationRow {
            location_id: 1,
            managed_folder_id: 1,
            relative_path: "Hoshizora Relay/01.mkv".into(),
            path: "/media/anime/Hoshizora Relay/01.mkv".into(),
        }],
        episodes: vec![],
    };
    sonoko_store::upsert_file(&mut tx, &file).await.unwrap();
    tx.commit().await.unwrap();

    let body = |remote: &str, local: &std::path::Path| json!({ "service": "shoko", "remotePath": remote, "localPath": local.display().to_string() });
    // The file Shoko knows is not there yet.
    let refused = api(&state, "POST", "/api/v3/pathmap", Some(body("/media/anime", &local))).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);
    assert!(refused.body[0]["errorMessage"].as_str().unwrap().contains("01.mkv"), "{}", refused.body);
    std::fs::write(local.join("Hoshizora Relay/01.mkv"), b"x").unwrap();
    let created = api(&state, "POST", "/api/v3/pathmap", Some(body("/media/anime", &local))).await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    assert_eq!(created.body["remotePath"], "/media/anime/");
    assert!(created.body["checkedAt"].is_string());
    let wrong = api(&state, "POST", "/api/v3/pathmap", Some(body("/srv/other", &local))).await;
    assert!(wrong.body[0]["errorMessage"].as_str().unwrap().contains("None of Shoko's managed folders"), "{}", wrong.body);
    let duplicate = api(&state, "POST", "/api/v3/pathmap?forceSave=true", Some(body("/media/anime/", &local))).await;
    assert_eq!(duplicate.status, StatusCode::BAD_REQUEST);

    // A client map needs a client, and a folder Sonoko can write in.
    let client =
        json!({ "service": "downloadClient", "downloadClientId": 7, "remotePath": "/downloads", "localPath": root.display().to_string() });
    assert_eq!(api(&state, "POST", "/api/v3/pathmap", Some(client)).await.body[0]["propertyName"], "downloadClientId");

    // A map that stops resolving shows on the health page.
    std::fs::remove_file(local.join("Hoshizora Relay/01.mkv")).unwrap();
    api(&state, "POST", "/api/v3/command", Some(json!({ "name": "CheckHealth" }))).await;
    wait_for_task(&state, "CheckHealth").await;
    let health = api(&state, "GET", "/api/v3/health", None).await.body;
    assert!(health.as_array().unwrap().iter().any(|check| check["source"] == "PathMapCheck"), "{health}");
    let id = created.body["id"].as_i64().unwrap();
    assert_eq!(api(&state, "DELETE", &format!("/api/v3/pathmap/{id}"), None).await.status, StatusCode::OK);
}
