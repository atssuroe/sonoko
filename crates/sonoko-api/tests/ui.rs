//! The web UI's side of the server: sign-in, the session cookie, `initialize.json`, the app shell and its files,
//! the resources Sonarr's UI loads first, commands, the SignalR hub and posters.

use std::path::PathBuf;
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use sonoko_api::{AppInfo, AppState, UiSource, router, spawn_live_updates, ui};
use sonoko_library::{AddOptions, Library};
use sonoko_mirror::StatusBoard;
use sonoko_store::{AnimeRow, Store};
use tokio_tungstenite::tungstenite::Message;
use tower::ServiceExt;

const KEY: &str = "secret-key";

/// A folder that looks like a front-end build.
fn fake_build(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sonoko-ui-{name}-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    std::fs::write(
        dir.join("index.html"),
        r#"<html><head><link href="/Content/theme.css"><script>window.Sonarr = { urlBase: '__URL_BASE__' }; var theme = '_THEME_';</script>__MINI_PROFILER__</head><body><script src="/assets/app.js"></script></body></html>"#,
    )
    .unwrap();
    std::fs::write(dir.join("login.html"), r#"<html><body><img src="/Content/Images/logo.svg"><form method="POST"></form></body></html>"#)
        .unwrap();
    std::fs::write(dir.join("assets/app.js"), "console.log('app');").unwrap();
    std::fs::create_dir_all(dir.join("Content")).unwrap();
    std::fs::write(dir.join("Content/manifest.json"), r#"{"name":"__INSTANCE_NAME__","start_url":"__URL_BASE__/"}"#).unwrap();
    dir
}

async fn state(url_base: &str, ui: UiSource) -> AppState {
    let store = Store::open_in_memory().await.unwrap();
    let info = AppInfo {
        version: "0.2.0".into(),
        start_time: "2026-12-16T09:00:00.000000Z".into(),
        app_data: "/config".into(),
        url_base: url_base.into(),
        ..Default::default()
    };
    let media = std::env::temp_dir().join(format!("sonoko-media-{}-{}", url_base.replace('/', ""), std::process::id()));
    let mut state = AppState::new(store.clone(), Library::new(store), StatusBoard::new(), info, KEY, media);
    state.ui = ui;
    sonoko_api::seed_defaults(&state.store).await.unwrap();
    sonoko_api::start_jobs(&state).await.unwrap();
    state
}

struct Answer {
    status: StatusCode,
    headers: axum::http::HeaderMap,
    body: String,
}

impl Answer {
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or(Value::Null)
    }

    fn location(&self) -> &str {
        self.headers.get(header::LOCATION).and_then(|value| value.to_str().ok()).unwrap_or("")
    }
}

async fn call(state: &AppState, method: &str, uri: &str, headers: &[(&str, &str)], body: Option<(&str, String)>) -> Answer {
    let mut request = Request::builder().method(method).uri(uri);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let body = match body {
        Some((kind, body)) => {
            request = request.header(header::CONTENT_TYPE, kind);
            Body::from(body)
        }
        None => Body::empty(),
    };
    let response = router(state.clone()).oneshot(request.body(body).unwrap()).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 24).await.unwrap();
    Answer { status, headers, body: String::from_utf8_lossy(&bytes).into_owned() }
}

async fn api(state: &AppState, method: &str, uri: &str, body: Option<Value>) -> Answer {
    call(state, method, uri, &[("X-Api-Key", KEY)], body.map(|body| ("application/json", body.to_string()))).await
}

fn cookie(state: &AppState) -> String {
    format!("{}={}", ui::COOKIE, sonoko_api::auth::key_session_token(state))
}

#[tokio::test]
async fn without_a_build_the_basic_view_is_served() {
    let state = state("", UiSource::Dir("/nonexistent".into())).await;
    let answer = call(&state, "GET", "/", &[], None).await;
    assert_eq!(answer.status, StatusCode::OK);
    assert!(answer.body.contains("<title>Sonoko</title>"));
    assert!(!answer.body.contains(KEY));
    // The sign-in page still works, without the build's styling.
    assert!(call(&state, "GET", "/login", &[], None).await.body.contains("name=\"apiKey\""));
}

#[tokio::test]
async fn signing_in_with_the_api_key_opens_the_app() {
    let state = state("/sonoko", UiSource::Dir(fake_build("sign-in"))).await;

    // Pages need the session; the app's files do not.
    let page = call(&state, "GET", "/sonoko/series/some-show-3?x=1", &[], None).await;
    assert_eq!(page.status, StatusCode::SEE_OTHER);
    assert_eq!(page.location(), "/sonoko/login?returnUrl=/sonoko/series/some-show-3%3Fx%3D1");
    assert_eq!(call(&state, "GET", "/sonoko/", &[], None).await.location(), "/sonoko/login");
    let script = call(&state, "GET", "/sonoko/assets/app.js", &[], None).await;
    assert_eq!(script.status, StatusCode::OK);
    assert!(script.headers[header::CONTENT_TYPE].to_str().unwrap().contains("javascript"));
    assert!(script.headers[header::CACHE_CONTROL].to_str().unwrap().contains("immutable"));
    assert_eq!(call(&state, "GET", "/sonoko/assets/missing.js", &[], None).await.status, StatusCode::NOT_FOUND);
    let manifest = call(&state, "GET", "/sonoko/Content/manifest.json", &[], None).await.json();
    assert_eq!(manifest, json!({ "name": "Sonoko", "start_url": "/sonoko/" }));
    assert_eq!(call(&state, "GET", "/sonoko/assets/../index.html", &[], None).await.status, StatusCode::NOT_FOUND);
    assert_eq!(call(&state, "GET", "/sonoko/initialize.json", &[], None).await.status, StatusCode::UNAUTHORIZED);

    let login = call(&state, "GET", "/sonoko/login", &[], None).await;
    assert!(login.body.contains(r#"src="/sonoko/Content/Images/logo.svg""#), "{}", login.body);

    let wrong = call(
        &state,
        "POST",
        "/sonoko/login?returnUrl=/sonoko/series",
        &[],
        Some(("application/x-www-form-urlencoded", "apiKey=nope".into())),
    )
    .await;
    assert_eq!(wrong.status, StatusCode::SEE_OTHER);
    assert_eq!(wrong.location(), "/sonoko/login?loginFailed=true&returnUrl=/sonoko/series");
    assert!(wrong.headers.get(header::SET_COOKIE).is_none());

    let form = format!("apiKey={KEY}&rememberMe=true");
    let right =
        call(&state, "POST", "/sonoko/login?returnUrl=/sonoko/series", &[], Some(("application/x-www-form-urlencoded", form.clone())))
            .await;
    assert_eq!(right.location(), "/sonoko/series");
    let set = right.headers[header::SET_COOKIE].to_str().unwrap();
    assert!(set.starts_with(&cookie(&state)), "{set}");
    assert!(set.contains("HttpOnly") && set.contains("Path=/sonoko") && set.contains("Max-Age="), "{set}");
    // Never back to another site.
    let away =
        call(&state, "POST", "/sonoko/login?returnUrl=//evil.example/x", &[], Some(("application/x-www-form-urlencoded", form))).await;
    assert_eq!(away.location(), "/sonoko/");

    let with = [("Cookie", cookie(&state))];
    let with: Vec<(&str, &str)> = with.iter().map(|(name, value)| (*name, value.as_str())).collect();
    let shell = call(&state, "GET", "/sonoko/series/some-show-3", &with, None).await;
    assert_eq!(shell.status, StatusCode::OK);
    assert!(shell.body.contains(r#"href="/sonoko/Content/theme.css""#));
    assert!(shell.body.contains(r#"src="/sonoko/assets/app.js""#));
    assert!(shell.body.contains("urlBase: '/sonoko'") && shell.body.contains("var theme = 'auto'"));
    assert!(!shell.body.contains("__MINI_PROFILER__") && !shell.body.contains(KEY));

    let init = call(&state, "GET", "/sonoko/initialize.json", &with, None).await.json();
    assert_eq!(init["apiKey"], KEY);
    assert_eq!(init["apiRoot"], "/sonoko/api/v3");
    assert_eq!(init["urlBase"], "/sonoko");
    assert_eq!(init["instanceName"], "Sonoko");

    // The cookie does not open the API: that takes the key.
    assert_eq!(call(&state, "GET", "/sonoko/api/v3/series", &with, None).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(api(&state, "GET", "/sonoko/api/v3/nothing", None).await.json()["message"], "NotFound");

    let out = call(&state, "GET", "/sonoko/logout", &with, None).await;
    assert_eq!(out.location(), "/sonoko/login");
    assert!(out.headers[header::SET_COOKIE].to_str().unwrap().contains("Max-Age=0"));
}

#[tokio::test]
async fn the_resources_the_ui_loads_first() {
    let state = state("", UiSource::Dir("/nonexistent".into())).await;

    let strings = api(&state, "GET", "/api/v3/localization", None).await.json();
    assert_eq!(strings["strings"]["AddNew"], "Add New");
    assert_eq!(api(&state, "GET", "/api/v3/localization/language", None).await.json()["identifier"], "en");
    assert!(
        api(&state, "GET", "/api/v3/language", None).await.json().as_array().unwrap().iter().any(|language| language["name"] == "Japanese")
    );
    assert_eq!(api(&state, "GET", "/api/v3/qualityprofile", None).await.json()[0]["id"], 1);
    for empty in ["/api/v3/indexerFlag", "/api/v3/command", "/api/v3/customFilter", "/api/v3/tag"] {
        assert_eq!(api(&state, "GET", empty, None).await.json(), json!([]), "{empty}");
    }
    let drives = api(&state, "GET", "/api/v3/diskspace", None).await.json();
    assert!(drives.as_array().unwrap().iter().all(|drive| drive["totalSpace"].as_u64() >= drive["freeSpace"].as_u64()), "{drives}");
    assert_eq!(api(&state, "GET", "/api/v3/queue/status", None).await.json()["totalCount"], 0);
    let status = api(&state, "GET", "/api/v3/system/status", None).await.json();
    assert_eq!(status["appName"], "Sonoko");
    assert!(status["migrationVersion"].as_i64().unwrap() >= 3);

    // Settings sections: defaults, then saved fields; unknown fields are ignored and wrong types refused.
    let ui = api(&state, "GET", "/api/v3/settings/ui", None).await.json();
    assert_eq!((ui["id"].as_i64(), ui["theme"].as_str(), ui["franchiseSort"].as_str()), (Some(1), Some("auto"), Some("desc")));
    let saved = api(&state, "PUT", "/api/v3/settings/ui", Some(json!({ "id": 1, "theme": "dark", "bogus": 1 }))).await.json();
    assert_eq!(saved["theme"], "dark");
    assert!(saved.get("bogus").is_none());
    assert_eq!(api(&state, "GET", "/api/v3/settings/ui", None).await.json()["theme"], "dark");
    assert_eq!(api(&state, "PUT", "/api/v3/settings/ui", Some(json!({ "theme": 3 }))).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(api(&state, "GET", "/api/v3/settings/metadata", None).await.json()["preferredMetadataLanguage"], 1);
    assert_eq!(api(&state, "GET", "/api/v3/settings/nothing", None).await.status, StatusCode::NOT_FOUND);

    // Tags.
    let tag = api(&state, "POST", "/api/v3/tag", Some(json!({ "label": " Seasonal " }))).await;
    assert_eq!(tag.status, StatusCode::CREATED);
    let tag_id = tag.json()["id"].as_i64().unwrap();
    assert_eq!(tag.json()["label"], "seasonal");
    assert_eq!(api(&state, "POST", "/api/v3/tag", Some(json!({ "label": "SEASONAL" }))).await.json()["id"].as_i64(), Some(tag_id));
    assert_eq!(
        api(&state, "PUT", &format!("/api/v3/tag/{tag_id}"), Some(json!({ "id": tag_id, "label": "airing" }))).await.status,
        StatusCode::ACCEPTED
    );
    assert_eq!(api(&state, "GET", "/api/v3/tag/detail", None).await.json()[0]["label"], "airing");
    // The details list every use, each list always present (the Tags page reads them all).
    let profile =
        json!({ "name": "Airing only", "enabled": true, "required": ["1080p"], "ignored": [], "tags": [tag_id], "excludedTags": [] });
    let added = api(&state, "POST", "/api/v3/releaseprofile", Some(profile)).await;
    assert_eq!(added.status, StatusCode::CREATED, "{}", added.json());
    let detail = api(&state, "GET", "/api/v3/tag/detail", None).await.json()[0].clone();
    for key in [
        "seriesIds",
        "delayProfileIds",
        "importListIds",
        "notificationIds",
        "restrictionIds",
        "excludedReleaseProfileIds",
        "indexerIds",
        "downloadClientIds",
        "autoTagIds",
    ] {
        assert!(detail[key].is_array(), "{key} missing: {detail}");
    }
    assert_eq!(detail["restrictionIds"], json!([added.json()["id"]]), "{detail}");
    api(&state, "DELETE", &format!("/api/v3/releaseprofile/{}", added.json()["id"]), None).await;
    assert_eq!(api(&state, "DELETE", &format!("/api/v3/tag/{tag_id}"), None).await.status, StatusCode::OK);
    assert_eq!(api(&state, "POST", "/api/v3/tag", Some(json!({ "label": "" }))).await.status, StatusCode::BAD_REQUEST);

    // Custom filters.
    let filter = json!({ "type": "series", "label": "Missing", "filters": [{ "key": "missing", "value": true, "type": "equal" }] });
    let saved = api(&state, "POST", "/api/v3/customFilter", Some(filter)).await.json();
    let filter_id = saved["id"].as_i64().unwrap();
    assert_eq!(saved["filters"][0]["key"], "missing");
    let edited = json!({ "type": "series", "label": "Still missing", "filters": [] });
    assert_eq!(api(&state, "PUT", &format!("/api/v3/customFilter/{filter_id}"), Some(edited)).await.json()["label"], "Still missing");
    assert_eq!(api(&state, "GET", "/api/v3/customFilter", None).await.json().as_array().unwrap().len(), 1);
    assert_eq!(api(&state, "DELETE", &format!("/api/v3/customFilter/{filter_id}"), None).await.status, StatusCode::OK);
    assert_eq!(
        api(&state, "PUT", "/api/v3/customFilter/999", Some(json!({ "type": "series", "label": "x", "filters": [] }))).await.status,
        StatusCode::NOT_FOUND
    );
}

async fn seed_anime(state: &AppState, aid: i64, title: &str, poster: Option<&str>) {
    let mut tx = state.store.begin().await.unwrap();
    let row = AnimeRow {
        aid,
        kind: "tv_series".into(),
        main_title: title.into(),
        eps_regular: Some(1),
        start_date: Some("2020-04-01".into()),
        end_date: Some("2020-06-30".into()),
        restricted: false,
        description: Some(format!("About {title}.")),
        poster_url: poster.map(str::to_string),
        shoko_series_id: Some(aid + 1000),
        titles: vec![],
    };
    sonoko_store::upsert_anime(&mut tx, &row).await.unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn refresh_runs_as_a_command_and_series_carry_sonarr_fields() {
    let state = state("", UiSource::Dir("/nonexistent".into())).await;
    seed_anime(&state, 7, "Hoshizora Relay", Some("/api/v3/Image/abc")).await;
    let sonoko_library::Added::Created(outcome) = state.library.add(7, AddOptions::default()).await.unwrap() else { panic!() };
    let id = outcome.franchise_id;

    let series = api(&state, "GET", &format!("/api/v3/series/{id}"), None).await.json();
    assert_eq!(series["titleSlug"], format!("hoshizora-relay-{id}"));
    assert_eq!(series["overview"], "About Hoshizora Relay.");
    assert_eq!(series["year"], 2020);
    assert_eq!(series["status"], "ended");
    assert_eq!(series["images"][0]["url"], "/MediaCover/anime/7/poster.jpg");
    assert_eq!(series["seasons"][0]["images"][0]["coverType"], "poster");
    assert_eq!(series["tags"], json!([]));

    // Tags through PUT, as Sonarr's editor sends them.
    let tag = api(&state, "POST", "/api/v3/tag", Some(json!({ "label": "keep" }))).await.json()["id"].as_i64().unwrap();
    let edited =
        api(&state, "PUT", &format!("/api/v3/series/{id}"), Some(json!({ "tags": [tag, 999], "monitorNewItems": "none" }))).await.json();
    assert_eq!(edited["tags"], json!([tag]));
    assert_eq!(edited["monitorNewEntries"], "none");

    let started = api(&state, "POST", "/api/v3/command", Some(json!({ "name": "RefreshSeries", "seriesId": id }))).await;
    assert_eq!(started.status, StatusCode::CREATED);
    let command_id = started.json()["id"].as_i64().unwrap();
    let mut command = Value::Null;
    for _ in 0..100 {
        command = api(&state, "GET", &format!("/api/v3/command/{command_id}"), None).await.json();
        if !matches!(command["status"].as_str(), Some("queued" | "started")) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(command["status"], "completed", "{command}");
    assert_eq!(command["message"], "Recomputed (Shoko is not configured)");

    let other = api(&state, "POST", "/api/v3/command", Some(json!({ "name": "RenameFiles" }))).await.json();
    assert_eq!(other["status"], "failed");
    assert_eq!(api(&state, "GET", "/api/v3/command", None).await.json().as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn posters_come_from_shoko_and_are_kept() {
    let shoko = wiremock::MockServer::start().await;
    wiremock::Mock::given(wiremock::matchers::method("GET"))
        .and(wiremock::matchers::path("/api/v3/Image/abc"))
        .respond_with(wiremock::ResponseTemplate::new(200).insert_header("content-type", "image/png").set_body_bytes(vec![1u8, 2, 3]))
        .expect(1)
        .mount(&shoko)
        .await;
    let state = state("/p", UiSource::Dir("/nonexistent".into())).await;
    let _ = std::fs::remove_dir_all(&state.media_dir);
    let settings = sonoko_shoko::ShokoSettings {
        base_url: shoko.uri().parse().unwrap(),
        auth: sonoko_shoko::ShokoAuth::ApiKey("shoko-key".into()),
        device: "sonoko".into(),
    };
    state.shoko.connect(Some(settings), false).unwrap();
    seed_anime(&state, 7, "Hoshizora Relay", Some("/api/v3/Image/abc")).await;
    seed_anime(&state, 8, "No Poster", None).await;

    assert_eq!(call(&state, "GET", "/p/MediaCover/anime/7/poster-250.jpg", &[], None).await.status, StatusCode::UNAUTHORIZED);
    let with = cookie(&state);
    for _ in 0..2 {
        let image = call(&state, "GET", "/p/MediaCover/anime/7/poster-250.jpg", &[("Cookie", &with)], None).await;
        assert_eq!(image.status, StatusCode::OK);
        assert_eq!(image.headers[header::CONTENT_TYPE], "image/png");
        assert_eq!(image.body.as_bytes(), [1, 2, 3]);
    }
    let by_key = call(&state, "GET", &format!("/p/MediaCover/anime/7/poster.jpg?apikey={KEY}"), &[], None).await;
    assert_eq!(by_key.status, StatusCode::OK);
    assert_eq!(call(&state, "GET", "/p/MediaCover/anime/8/poster.jpg", &[("Cookie", &with)], None).await.status, StatusCode::NOT_FOUND);
    // Fetched once (the mock expects one call), then read from disk.
    shoko.verify().await;
    let _ = std::fs::remove_dir_all(&state.media_dir);
}

#[tokio::test]
async fn the_hub_sends_library_changes_to_the_browser() {
    let state = state("", UiSource::Dir("/nonexistent".into())).await;
    seed_anime(&state, 7, "Hoshizora Relay", None).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = router(state.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let _updates = spawn_live_updates(state.clone());

    let http = reqwest::Client::new();
    let refused = http.post(format!("http://{address}/signalr/messages/negotiate?negotiateVersion=1")).send().await.unwrap();
    assert_eq!(refused.status(), 401);
    let negotiated: Value = http
        .post(format!("http://{address}/signalr/messages/negotiate?negotiateVersion=1&access_token={KEY}"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(negotiated["availableTransports"][0]["transport"], "WebSockets");
    let token = negotiated["connectionToken"].as_str().unwrap();

    let url = format!("ws://{address}/signalr/messages?id={token}&access_token={KEY}");
    let (mut socket, _) = tokio_tungstenite::connect_async(url).await.unwrap();
    socket.send(Message::text("{\"protocol\":\"json\",\"version\":1}\u{1e}")).await.unwrap();
    let mut next = async || -> Value {
        loop {
            let message = tokio::time::timeout(Duration::from_secs(5), socket.next()).await.expect("a message").unwrap().unwrap();
            if let Message::Text(text) = message {
                return serde_json::from_str(text.trim_end_matches('\u{1e}')).unwrap();
            }
        }
    };
    assert_eq!(next().await, json!({}));
    let hello = next().await;
    assert_eq!(hello["arguments"][0]["name"], "version");
    assert_eq!(hello["arguments"][0]["body"]["version"], "0.2.0");

    state.library.add(7, AddOptions::default()).await.unwrap();
    let mut seen = Vec::new();
    for _ in 0..4 {
        let message = next().await;
        let body = &message["arguments"][0];
        seen.push((body["name"].as_str().unwrap_or("").to_string(), body["body"]["action"].as_str().unwrap_or("").to_string()));
        if body["name"] == "series" && body["body"]["action"] == "updated" {
            assert_eq!(body["body"]["resource"]["title"], "Hoshizora Relay");
            assert_eq!(body["version"], 5);
            return;
        }
    }
    panic!("no series update: {seen:?}");
}

#[tokio::test]
async fn sonarrs_save_routes_edit_franchises() {
    let state = state("", UiSource::Dir("/nonexistent".into())).await;
    seed_anime(&state, 7, "Hoshizora Relay", None).await;
    seed_anime(&state, 9, "Kumo no Mukou", None).await;
    let mut ids = Vec::new();
    for aid in [7, 9] {
        let sonoko_library::Added::Created(outcome) = state.library.add(aid, AddOptions::default()).await.unwrap() else { panic!() };
        ids.push(outcome.franchise_id);
    }

    // PUT /series with the id in the body, as Sonarr's UI saves.
    let saved =
        api(&state, "PUT", "/api/v3/series", Some(json!({ "id": ids[0], "titleOverride": "Relay", "sortDirection": "asc" }))).await.json();
    assert_eq!((saved["title"].as_str(), saved["sortDirection"].as_str()), (Some("Relay"), Some("asc")));
    assert_eq!(api(&state, "PUT", "/api/v3/series", Some(json!({ "monitored": false }))).await.status, StatusCode::BAD_REQUEST);

    // One entry's monitoring.
    let toggled =
        api(&state, "PUT", &format!("/api/v3/series/{}/season", ids[0]), Some(json!({ "seasonNumber": 1, "monitored": false }))).await;
    assert_eq!(toggled.json()["seasons"][0]["monitored"], false, "{}", toggled.body);

    // The editor: tags added, then replaced, monitoring for several franchises at once.
    let tag = api(&state, "POST", "/api/v3/tag", Some(json!({ "label": "keep" }))).await.json()["id"].as_i64().unwrap();
    let other = api(&state, "POST", "/api/v3/tag", Some(json!({ "label": "other" }))).await.json()["id"].as_i64().unwrap();
    let edited = api(
        &state,
        "PUT",
        "/api/v3/series/editor",
        Some(json!({ "seriesIds": ids, "tags": [tag], "applyTags": "add", "monitored": false })),
    )
    .await
    .json();
    assert!(edited.as_array().unwrap().iter().all(|series| series["tags"] == json!([tag]) && series["monitored"] == false), "{edited}");
    let replaced =
        api(&state, "PUT", "/api/v3/series/editor", Some(json!({ "seriesIds": [ids[1], 999], "tags": [other], "applyTags": "replace" })))
            .await
            .json();
    assert_eq!(replaced.as_array().unwrap().len(), 1);
    assert_eq!(replaced[0]["tags"], json!([other]));

    // RefreshSeries for several franchises at once.
    let started = api(&state, "POST", "/api/v3/command", Some(json!({ "name": "RefreshSeries", "seriesIds": ids }))).await.json();
    let command_id = started["id"].as_i64().unwrap();
    let mut command = Value::Null;
    for _ in 0..100 {
        command = api(&state, "GET", &format!("/api/v3/command/{command_id}"), None).await.json();
        if !matches!(command["status"].as_str(), Some("queued" | "started")) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(command["status"], "completed", "{command}");

    // Deleting several at once.
    assert_eq!(api(&state, "DELETE", "/api/v3/series/editor", Some(json!({ "seriesIds": ids }))).await.status, StatusCode::OK);
    assert_eq!(api(&state, "GET", "/api/v3/series", None).await.json(), json!([]));
}

/// The next JSON message on an event socket, skipping pings.
async fn next_event(socket: &mut tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>) -> Value {
    loop {
        let message = tokio::time::timeout(Duration::from_secs(5), socket.next()).await.expect("an event").unwrap().unwrap();
        if let Message::Text(text) = message {
            return serde_json::from_str(&text).unwrap();
        }
    }
}

#[tokio::test]
async fn the_event_socket_streams_typed_events() {
    let state = state("", UiSource::Dir("/nonexistent".into())).await;
    seed_anime(&state, 7, "Hoshizora Relay", None).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = router(state.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let _updates = spawn_live_updates(state.clone());

    // The API key is needed.
    assert!(tokio_tungstenite::connect_async(format!("ws://{address}/api/v3/ws")).await.is_err());
    let (mut all, _) = tokio_tungstenite::connect_async(format!("ws://{address}/api/v3/ws?apikey={KEY}")).await.unwrap();
    let (mut some, _) =
        tokio_tungstenite::connect_async(format!("ws://{address}/api/v3/ws?apikey={KEY}&types=episode.*,franchise.added")).await.unwrap();
    let hello = next_event(&mut all).await;
    assert_eq!(hello["type"], "hello");
    assert!(hello["data"]["types"].as_array().unwrap().iter().any(|kind| kind == "handoff.verified"));
    assert_eq!(next_event(&mut some).await["data"]["filter"], json!(["episode.*", "franchise.added"]));

    // Adding a franchise: added and updated (its episodes start missing, so no status changes).
    state.library.add(7, AddOptions::default()).await.unwrap();
    let mut kinds = Vec::new();
    while kinds.len() < 2 {
        let event = next_event(&mut all).await;
        assert!(event["at"].is_string());
        kinds.push(event["type"].as_str().unwrap().to_string());
    }
    kinds.sort();
    assert_eq!(kinds, ["franchise.added", "franchise.updated"], "{kinds:?}");
    // The filtered socket gets only what it asked for: not franchise.updated.
    assert_eq!(next_event(&mut some).await["type"], "franchise.added");
    state.events.episodes_changed(vec![sonoko_store::EpisodeStatusChange { eid: 701, franchise_id: 1, status: "grabbed".into() }]);
    let changed = next_event(&mut some).await;
    assert_eq!((changed["type"].as_str(), changed["data"]["episodes"][0]["eid"].as_i64()), (Some("episode.status_changed"), Some(701)));
    assert_eq!(next_event(&mut all).await["type"], "episode.status_changed");

    // Anything published reaches the socket, in its shape.
    state.events.publish(sonoko_api::events::Event::DownloadFailed {
        grab: sonoko_api::events::GrabRef {
            grab_id: 3,
            franchise_id: Some(1),
            eids: vec![701],
            release_title: "x".into(),
            protocol: "torrent".into(),
        },
        reason: "stalled".into(),
    });
    let failed = next_event(&mut all).await;
    assert_eq!(
        (failed["type"].as_str(), failed["data"]["grabId"].as_i64(), failed["data"]["reason"].as_str()),
        (Some("download.failed"), Some(3), Some("stalled"))
    );
}

#[tokio::test]
async fn shoko_and_health_changes_are_published() {
    let state = state("", UiSource::Dir("/nonexistent".into())).await;
    let _updates = spawn_live_updates(state.clone());
    let mut events = state.events.subscribe();
    state.status.update(|status| {
        status.configured = true;
        status.reachable = true;
        status.mirror.running = true;
        status.mirror.step = Some("files".into());
    });
    let mut kinds = Vec::new();
    while !(kinds.contains(&"shoko.reachable".to_string())
        && kinds.contains(&"shoko.sync_progress".to_string())
        && kinds.contains(&"health.changed".to_string()))
    {
        let event = tokio::time::timeout(Duration::from_secs(6), events.recv()).await.expect("an event").unwrap();
        kinds.push(event.kind());
    }
    state.status.update(|status| {
        status.reachable = false;
        status.last_error = Some("connection refused".into());
    });
    loop {
        let event = tokio::time::timeout(Duration::from_secs(6), events.recv()).await.expect("an event").unwrap();
        if event.kind() == "shoko.unreachable" {
            assert_eq!(serde_json::to_value(&event).unwrap()["data"]["error"], "connection refused");
            break;
        }
    }
}
