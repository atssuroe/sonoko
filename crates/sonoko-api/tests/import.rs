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

/// A Sonarr backup zip, built from fixtures/sonarr-v3/backup.sql.
async fn sonarr_backup(dir: &std::path::Path) -> Vec<u8> {
    use std::io::Write;
    let db = dir.join("sonarr.db");
    let _ = std::fs::remove_file(&db);
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(&db).create_if_missing(true);
    let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect_with(options).await.unwrap();
    let sql = std::fs::read_to_string(format!("{}/../../fixtures/sonarr-v3/backup.sql", env!("CARGO_MANIFEST_DIR"))).unwrap();
    sqlx::raw_sql(&sql).execute(&pool).await.unwrap();
    pool.close().await;
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    zip.start_file("config.xml", zip::write::SimpleFileOptions::default()).unwrap();
    zip.write_all(b"<Config></Config>").unwrap();
    zip.start_file("sonarr.db", zip::write::SimpleFileOptions::default()).unwrap();
    zip.write_all(&std::fs::read(&db).unwrap()).unwrap();
    zip.finish().unwrap().into_inner()
}

async fn upload_backup(state: &sonoko_api::AppState, bytes: Vec<u8>) -> (StatusCode, Value) {
    use tower::ServiceExt;
    let boundary = "sonoko-boundary";
    let mut body = format!("--{boundary}\r\nContent-Disposition: form-data; name=\"backup\"; filename=\"sonarr_backup.zip\"\r\nContent-Type: application/zip\r\n\r\n").into_bytes();
    body.extend(bytes);
    body.extend(format!("\r\n--{boundary}--\r\n").into_bytes());
    let request = axum::http::Request::builder()
        .method("POST")
        .uri("/api/v3/config/sonarr/import/backup")
        .header("X-Api-Key", common::KEY)
        .header("Content-Type", format!("multipart/form-data; boundary={boundary}"))
        .body(axum::body::Body::from(body))
        .unwrap();
    let response = sonoko_api::router(state.clone()).oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 24).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

#[tokio::test]
async fn a_sonarr_backup_imports_with_its_secrets() {
    let state = state().await;
    let dir = std::path::PathBuf::from(&state.info.app_data);
    let (status, refused) = upload_backup(&state, b"not a backup".to_vec()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{refused}");

    let (status, summary) = upload_backup(&state, sonarr_backup(&dir).await).await;
    assert_eq!(status, StatusCode::OK, "{summary}");
    assert_eq!(summary["customFormats"], json!({ "added": 1, "updated": 1, "skipped": 0 }));
    assert_eq!(summary["qualityProfiles"]["added"], 1);
    assert_eq!(summary["delayProfiles"], json!({ "added": 1, "updated": 1, "skipped": 0 }));
    assert_eq!(summary["downloadClients"], json!({ "added": 2, "updated": 0, "skipped": 1 }));
    let warnings = summary["warnings"].to_string();
    assert!(!warnings.contains("enter its"), "a backup has the secrets: {warnings}");

    // The clients come in enabled, with their secrets sealed.
    let clients = api(&state, "GET", "/api/v3/downloadclient", None).await.body;
    let qbit = named(&clients, "qBit");
    assert_eq!(qbit["enable"], true);
    let password = qbit["fields"].as_array().unwrap().iter().find(|field| field["name"] == "password").unwrap();
    assert_eq!(password["value"], "********");
    let row = state.store.download_client(qbit["id"].as_i64().unwrap()).await.unwrap().unwrap();
    assert!(state.secrets.open(row.secrets_enc.as_deref().unwrap()).unwrap().contains("real-qbit-pass"));

    // A condition kept its required flag; the profile's items and scores carried over.
    let formats = api(&state, "GET", "/api/v3/customformat", None).await.body;
    assert_eq!(named(&formats, "10bit")["specifications"][1]["required"], true);
    let anime = named(&api(&state, "GET", "/api/v3/qualityprofile", None).await.body, "Anime").clone();
    let tier = named(&formats, "Anime Web Tier 01")["id"].clone();
    assert!(anime["formatItems"].as_array().unwrap().iter().any(|item| item["format"] == tier && item["score"] == 1500));
}
