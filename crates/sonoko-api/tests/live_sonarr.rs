//! The Sonarr import against a real Sonarr v4 (bible, "Work-order guidance": fixtures first, then live services).
//! Runs when `SONOKO_LIVE_SONARR_URL` and `SONOKO_LIVE_SONARR_KEY` are set, and skips otherwise.
//!
//! The test gives Sonarr a tag, a custom format and a delay profile of its own, imports, and checks what arrived
//! next to Sonarr's defaults (its quality definitions and profiles).

mod common;

use common::{api, state};
use serde_json::{Value, json};

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

#[tokio::test]
async fn live_sonarr_import() {
    let (Some(url), Some(key)) = (env("SONOKO_LIVE_SONARR_URL"), env("SONOKO_LIVE_SONARR_KEY")) else {
        eprintln!("skipped: SONOKO_LIVE_SONARR_URL is not set");
        return;
    };
    let base = format!("{}/api/v3", url.trim_end_matches('/'));
    let http = reqwest::Client::new();
    let post = |route: &str, body: Value| http.post(format!("{base}/{route}")).header("X-Api-Key", &key).json(&body).send();

    // Sonarr's own settings for the import to carry over (left from an earlier run is fine: they are found by name).
    let tag: Value = post("tag", json!({ "label": "sonoko-live" })).await.unwrap().json().await.unwrap();
    let tag_id = tag["id"].as_i64().unwrap_or(0);
    let format = json!({
        "name": "Sonoko live: SubsPlease",
        "includeCustomFormatWhenRenaming": false,
        "specifications": [{
            "name": "Group", "implementation": "ReleaseGroupSpecification", "negate": false, "required": true,
            "fields": [{ "name": "value", "value": "^SubsPlease$" }]
        }]
    });
    let made = post("customformat", format).await.unwrap();
    assert!(made.status().is_success() || made.status().as_u16() == 400, "{}", made.status());
    if tag_id > 0 {
        let delay = json!({ "enableUsenet": true, "enableTorrent": true, "preferredProtocol": "torrent", "usenetDelay": 60,
            "torrentDelay": 0, "bypassIfHighestQuality": true, "order": 1, "tags": [tag_id] });
        post("delayprofile", delay).await.unwrap();
    }

    let state = state().await;
    let wrong = api(&state, "POST", "/api/v3/config/sonarr/import", Some(json!({ "url": url, "apiKey": "not-the-key" }))).await;
    assert_eq!(wrong.status, 400, "{}", wrong.body);
    let imported = api(&state, "POST", "/api/v3/config/sonarr/import", Some(json!({ "url": url, "apiKey": key }))).await;
    assert_eq!(imported.status, 200, "{}", imported.body);
    let body = imported.body;
    eprintln!("Sonarr {}: {body}", body["sonarrVersion"]);
    assert!(body["sonarrVersion"].as_str().unwrap().starts_with('4'), "{body}");
    assert!(body["qualityDefinitions"].as_i64().unwrap() >= 10, "{body}");
    assert!(body["tags"].as_i64().unwrap() >= 1, "{body}");
    let profiles = &body["qualityProfiles"];
    assert!(profiles["added"].as_i64().unwrap() + profiles["updated"].as_i64().unwrap() >= 5, "Sonarr's default profiles: {body}");

    let formats = api(&state, "GET", "/api/v3/customformat", None).await.body;
    assert!(
        formats.as_array().unwrap().iter().any(|format| format["name"] == "Sonoko live: SubsPlease"),
        "the custom format arrived: {formats}"
    );
    let names: Vec<String> = api(&state, "GET", "/api/v3/qualityprofile", None)
        .await
        .body
        .as_array()
        .unwrap()
        .iter()
        .map(|profile| profile["name"].as_str().unwrap_or_default().to_string())
        .collect();
    assert!(names.iter().any(|name| name == "HD-1080p"), "{names:?}");
    let delays = api(&state, "GET", "/api/v3/delayprofile", None).await.body;
    assert!(delays.as_array().unwrap().iter().any(|delay| delay["usenetDelay"] == 60), "{delays}");
}
