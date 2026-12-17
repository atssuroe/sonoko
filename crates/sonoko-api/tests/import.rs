//! The one-time settings import from Sonarr, against a fake Sonarr serving fixtures/sonarr-v3.

mod common;

use axum::http::StatusCode;
use common::{api, state};
use serde_json::{Value, json};
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

async fn sonarr() -> MockServer {
    let server = MockServer::start().await;
    for route in
        ["system/status", "tag", "qualitydefinition", "customformat", "qualityprofile", "releaseprofile", "delayprofile", "downloadclient"]
    {
        let file = format!("{}/../../fixtures/sonarr-v3/{}.json", env!("CARGO_MANIFEST_DIR"), route.replace('/', "-"));
        Mock::given(method("GET"))
            .and(path(format!("/api/v3/{route}")))
            .and(header("X-Api-Key", "sonarr-key"))
            .respond_with(ResponseTemplate::new(200).set_body_raw(std::fs::read_to_string(file).unwrap(), "application/json"))
            .mount(&server)
            .await;
    }
    Mock::given(method("GET")).respond_with(ResponseTemplate::new(401)).mount(&server).await;
    server
}

fn named<'a>(list: &'a Value, name: &str) -> &'a Value {
    list.as_array().unwrap().iter().find(|item| item["name"] == name).unwrap_or_else(|| panic!("no {name} in {list}"))
}

#[tokio::test]
async fn imports_sonarrs_settings_once_and_updates_on_a_second_run() {
    let sonarr = sonarr().await;
    let state = state().await;
    let wrong = api(&state, "POST", "/api/v3/config/sonarr/import", Some(json!({ "url": sonarr.uri(), "apiKey": "nope" }))).await;
    assert_eq!(wrong.status, StatusCode::BAD_REQUEST);

    let first = api(&state, "POST", "/api/v3/config/sonarr/import", Some(json!({ "url": sonarr.uri(), "apiKey": "sonarr-key" }))).await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.body);
    let summary = &first.body;
    assert_eq!(summary["sonarrVersion"], "4.0.11.2680");
    assert_eq!((summary["tags"].as_i64(), summary["qualityDefinitions"].as_i64()), (Some(2), Some(2)));
    // "10bit" matches a shipped format by name and replaces it.
    assert_eq!(summary["customFormats"], json!({ "added": 1, "updated": 1, "skipped": 0 }));
    assert_eq!(summary["qualityProfiles"], json!({ "added": 1, "updated": 0, "skipped": 0 }));
    assert_eq!(summary["releaseProfiles"]["added"], 1);
    assert_eq!(summary["delayProfiles"], json!({ "added": 1, "updated": 1, "skipped": 0 }));
    assert_eq!(summary["downloadClients"], json!({ "added": 2, "updated": 0, "skipped": 1 }));
    let warnings: Vec<&str> = summary["warnings"].as_array().unwrap().iter().map(|warning| warning.as_str().unwrap()).collect();
    assert!(warnings.iter().any(|warning| warning.contains("Transmission")), "{warnings:?}");
    assert!(warnings.iter().any(|warning| warning.contains("indexer restriction")), "{warnings:?}");
    assert!(warnings.iter().any(|warning| warning.contains("SABnzbd: enter its API key")), "{warnings:?}");

    // The profile's scores point at the formats as Sonoko numbered them.
    let formats = api(&state, "GET", "/api/v3/customformat", None).await.body;
    let tier = named(&formats, "Anime Web Tier 01")["id"].as_i64().unwrap();
    let ten_bit = named(&formats, "10bit");
    assert_eq!(ten_bit["specifications"][0]["fields"][0]["value"], "10[.-]?bit");
    let profiles = api(&state, "GET", "/api/v3/qualityprofile", None).await.body;
    let anime = named(&profiles, "Anime");
    let score = |format: i64| {
        anime["formatItems"].as_array().unwrap().iter().find(|item| item["format"] == format).unwrap()["score"].as_i64().unwrap()
    };
    assert_eq!((score(tier), score(ten_bit["id"].as_i64().unwrap())), (1500, 10));
    assert_eq!((anime["cutoff"].as_i64(), anime["upgradeAllowed"].as_bool()), (Some(7), Some(true)));

    // Definitions, tags, delay and release profiles.
    let definitions = api(&state, "GET", "/api/v3/qualitydefinition", None).await.body;
    let web = definitions.as_array().unwrap().iter().find(|definition| definition["quality"]["id"] == 3).unwrap();
    assert_eq!((web["title"].as_str(), web["maxSize"].as_f64()), (Some("WEB 1080p"), Some(120.0)));
    let tags = api(&state, "GET", "/api/v3/tag", None).await.body;
    let anime_tag = named(
        &tags.as_array().unwrap().iter().map(|tag| json!({ "name": tag["label"], "id": tag["id"] })).collect::<Value>(),
        "anime",
    )["id"]
        .clone();
    let releases = api(&state, "GET", "/api/v3/releaseprofile", None).await.body;
    assert_eq!((releases[0]["tags"].clone(), releases[0]["indexerId"].as_i64()), (json!([anime_tag]), Some(0)));
    let delays = api(&state, "GET", "/api/v3/delayprofile", None).await.body;
    assert_eq!(delays.as_array().unwrap().len(), 2);
    assert_eq!(delays[0]["usenetDelay"], 120);
    assert_eq!(delays[1]["preferredProtocol"], "torrent");

    // Clients come in disabled until their secrets are entered, with Sonarr's other settings.
    let clients = api(&state, "GET", "/api/v3/downloadclient", None).await.body;
    let qbit = named(&clients, "qBit");
    assert_eq!(
        (qbit["enable"].as_bool(), qbit["removeCompletedDownloads"].as_bool(), qbit["tags"].clone()),
        (Some(false), Some(false), json!([anime_tag]))
    );
    let field = |client: &Value, name: &str| {
        client["fields"].as_array().unwrap().iter().find(|field| field["name"] == name).unwrap()["value"].clone()
    };
    assert_eq!((field(qbit, "host"), field(qbit, "username"), field(qbit, "password")), (json!("qbittorrent"), json!("admin"), json!("")));

    // A second run updates instead of duplicating.
    let second =
        api(&state, "POST", "/api/v3/config/sonarr/import", Some(json!({ "url": sonarr.uri(), "apiKey": "sonarr-key" }))).await.body;
    assert_eq!(second["customFormats"], json!({ "added": 0, "updated": 2, "skipped": 0 }));
    assert_eq!(second["qualityProfiles"], json!({ "added": 0, "updated": 1, "skipped": 0 }));
    assert_eq!(second["releaseProfiles"]["skipped"], 1);
    assert_eq!(second["delayProfiles"]["skipped"], 1);
    assert_eq!(second["downloadClients"]["updated"], 2);
    assert_eq!(api(&state, "GET", "/api/v3/qualityprofile", None).await.body.as_array().unwrap().len(), 3);
}
