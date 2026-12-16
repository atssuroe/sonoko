use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::Value;
use sonoko_api::{AppInfo, AppState, router};
use sonoko_library::Library;
use sonoko_mirror::StatusBoard;
use sonoko_store::{AnimeRow, EpisodeRow, FileEpisodeRow, FileRow, FolderRow, LocationRow, RelationRow, Store, TitleRow};
use tower::ServiceExt;

async fn state(url_base: &str) -> AppState {
    let store = Store::open_in_memory().await.unwrap();
    let mut tx = store.begin().await.unwrap();
    sonoko_store::replace_folders(
        &mut tx,
        &[FolderRow { id: 1, name: "Anime".into(), path: "/data/anime/".into(), drop_source: false, drop_destination: true }],
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let status = StatusBoard::new();
    status.update(|status| status.configured = true);
    AppState {
        library: Library::new(store.clone()),
        store,
        shoko: None,
        fetcher: None,
        status,
        info: Arc::new(AppInfo {
            version: "0.1.0".into(),
            start_time: "2026-12-16T09:00:00.000000Z".into(),
            app_data: "/config".into(),
            url_base: url_base.into(),
        }),
        api_key: Arc::from("secret-key"),
    }
}

async fn get(state: &AppState, uri: &str, key: Option<&str>) -> (StatusCode, Value) {
    let mut request = Request::builder().uri(uri);
    if let Some(key) = key {
        request = request.header("X-Api-Key", key);
    }
    let response = router(state.clone()).oneshot(request.body(Body::empty()).unwrap()).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

#[tokio::test]
async fn ping_is_open_and_the_api_needs_the_key() {
    let state = state("").await;
    assert_eq!(get(&state, "/ping", None).await, (StatusCode::OK, serde_json::json!({"status": "OK"})));
    assert_eq!(get(&state, "/api/v3/system/status", None).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(get(&state, "/api/v3/system/status", Some("wrong")).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(get(&state, "/api/v3/health?apikey=secret-key", None).await.0, StatusCode::OK);
    assert_eq!(get(&state, "/api/v3/nothing", Some("secret-key")).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn system_status_reports_the_app_shoko_and_the_mirror() {
    let state = state("").await;
    let (status, body) = get(&state, "/api/v3/system/status", Some("secret-key")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["appName"], "Sonoko");
    assert_eq!(body["version"], "0.1.0");
    assert_eq!(body["databaseType"], "sqLite");
    assert_eq!(body["schemaVersion"], 2);
    assert!(body["databaseVersion"].as_str().unwrap().starts_with('3'));
    assert_eq!(body["shoko"]["configured"], true);
    assert_eq!(body["shoko"]["reachable"], false);
    assert_eq!(body["mirror"]["folders"], 1);
}

#[tokio::test]
async fn health_lists_the_shoko_findings() {
    let state = state("").await;
    let (_, body) = get(&state, "/api/v3/health", Some("secret-key")).await;
    assert_eq!(body[0]["source"], "ShokoConnection");
    assert_eq!(body[0]["type"], "error");
}

#[tokio::test]
async fn folders_and_the_url_base() {
    let state = state("/sonoko").await;
    let (status, body) = get(&state, "/sonoko/api/v3/shoko/folder", Some("secret-key")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body[0]["dropDestination"], true);
    assert_eq!(get(&state, "/sonoko/ping", None).await.0, StatusCode::OK);
    assert_eq!(get(&state, "/api/v3/shoko/folder", Some("secret-key")).await.0, StatusCode::NOT_FOUND);
}

async fn send(state: &AppState, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let mut request = Request::builder().method(method).uri(uri).header("X-Api-Key", "secret-key");
    let body = match body {
        Some(body) => {
            request = request.header("content-type", "application/json");
            Body::from(body.to_string())
        }
        None => Body::empty(),
    };
    let response = router(state.clone()).oneshot(request.body(body).unwrap()).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

/// A two-season show (1, 2) with a side-story OVA (3); anime 2 has a file for its first episode.
async fn seed_show(state: &AppState) {
    let store = &state.store;
    let mut tx = store.begin().await.unwrap();
    for (aid, kind, start, eps) in [(1, "tv_series", "2010-01-01", 2), (2, "tv_series", "2011-04", 2), (3, "ova", "2010-06-01", 1)] {
        let row = AnimeRow {
            aid,
            kind: kind.into(),
            main_title: format!("Show {aid}"),
            eps_regular: Some(eps),
            start_date: Some(start.into()),
            end_date: Some(start.into()),
            restricted: false,
            description: None,
            poster_url: None,
            shoko_series_id: Some(aid + 10),
            titles: vec![TitleRow { kind: "official".into(), lang: "en".into(), title: format!("Star Relay {aid}") }],
        };
        sonoko_store::upsert_anime(&mut tx, &row).await.unwrap();
        for number in 1..=eps {
            let episode = EpisodeRow {
                eid: aid * 100 + number,
                aid,
                ep_type: 1,
                ep_number: number,
                title_en: Some(format!("Episode {number}")),
                title_romaji: None,
                air_date: Some("2011-01-01".into()),
            };
            sonoko_store::upsert_episode(&mut tx, &episode).await.unwrap();
        }
    }
    for (aid, related_aid, kind) in [(1, 2, "sequel"), (2, 1, "prequel"), (1, 3, "side_story"), (3, 1, "parent_story"), (2, 77, "sequel")] {
        sonoko_store::upsert_relation(&mut tx, &RelationRow { aid, related_aid, kind: kind.into() }).await.unwrap();
    }
    let file = FileRow {
        shoko_file_id: 5,
        size: 4096,
        release_group: None,
        group: None,
        crc32: None,
        version: Some(1),
        locations: vec![LocationRow {
            location_id: 5,
            managed_folder_id: 1,
            relative_path: "a.mkv".into(),
            path: "/data/anime/a.mkv".into(),
        }],
        episodes: vec![FileEpisodeRow { eid: 201, aid: 2, percent: 100, shoko_episode_id: Some(9) }],
    };
    sonoko_store::upsert_file(&mut tx, &file).await.unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn series_are_franchises_with_entries_as_seasons() {
    let state = state("").await;
    seed_show(&state).await;

    // Lookup finds the mirror's anime by any title; preview shows the layout without saving.
    let (status, found) = send(&state, "GET", "/api/v3/series/lookup?term=relay%202", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(found[0]["aid"], 2);
    assert_eq!(found[0]["cached"], true);
    let (_, preview) = send(&state, "GET", "/api/v3/series/preview?aid=2", None).await;
    assert_eq!(preview["title"], "Show 1");
    assert_eq!(preview["missing"], serde_json::json!([77]));
    assert_eq!(preview["seasons"].as_array().unwrap().len(), 3);
    assert_eq!(send(&state, "GET", "/api/v3/series", None).await.1, serde_json::json!([]));

    let (status, created) =
        send(&state, "POST", "/api/v3/series", Some(serde_json::json!({ "anidbId": 2, "monitorNewEntries": "main_only" }))).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let id = created["id"].as_i64().unwrap();
    assert_eq!(created["title"], "Show 1");
    assert_eq!(created["seriesType"], "anime");
    assert_eq!(created["year"], 2010);
    let seasons = created["seasons"].as_array().unwrap();
    let summary: Vec<(i64, i64, Value, Value, bool)> = seasons
        .iter()
        .map(|season| {
            (
                season["seasonNumber"].as_i64().unwrap(),
                season["aid"].as_i64().unwrap(),
                season["mainLineSeason"].clone(),
                season["relationBadge"].clone(),
                season["monitored"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            (1, 1, serde_json::json!(1), Value::Null, true),
            (2, 3, Value::Null, serde_json::json!("side_story"), false),
            (3, 2, serde_json::json!(2), Value::Null, true)
        ]
    );
    assert_eq!(seasons[2]["airRange"]["approx"], true);
    assert_eq!(seasons[2]["statistics"]["episodeFileCount"], 1);
    assert_eq!(created["statistics"]["episodeFileCount"], 1);
    assert_eq!(created["statistics"]["totalEpisodeCount"], 5);
    assert_eq!(created["statistics"]["sizeOnDisk"], 4096);
    assert_eq!(created["links"].as_array().unwrap().len(), 0, "an uncached sequel is missing, not a link");

    let (status, again) = send(&state, "POST", "/api/v3/series", Some(serde_json::json!({ "aid": 1 }))).await;
    assert_eq!((status, again["seriesId"].as_i64()), (StatusCode::CONFLICT, Some(id)));
    assert_eq!(send(&state, "POST", "/api/v3/series", Some(serde_json::json!({ "aid": 999 }))).await.0, StatusCode::NOT_FOUND);
    assert_eq!(
        send(&state, "POST", "/api/v3/series", Some(serde_json::json!({ "aid": 1, "monitorNewEntries": "some" }))).await.0,
        StatusCode::BAD_REQUEST
    );

    // Episodes carry their season (entry position) and absolute numbers along the main line.
    let (_, episodes) = send(&state, "GET", &format!("/api/v3/episode?seriesId={id}"), None).await;
    let episodes = episodes.as_array().unwrap();
    assert_eq!(episodes.len(), 5);
    let first_of_two = episodes.iter().find(|episode| episode["eid"] == 201).unwrap();
    assert_eq!(first_of_two["seasonNumber"], 3);
    assert_eq!(first_of_two["absoluteEpisodeNumber"], 3);
    assert_eq!(first_of_two["hasFile"], true);
    assert_eq!(first_of_two["status"], "have");

    let (status, _) =
        send(&state, "PUT", "/api/v3/episode/monitor", Some(serde_json::json!({ "episodeIds": [201, 202], "monitored": false }))).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let (_, episodes) = send(&state, "GET", &format!("/api/v3/episode?seriesId={id}"), None).await;
    assert!(episodes.as_array().unwrap().iter().filter(|episode| episode["aid"] == 2).all(|episode| episode["monitored"] == false));

    // Edits: a title override, unmonitoring a season, the sort direction.
    let edit = serde_json::json!({ "titleOverride": "Star Relay", "sortDirection": "desc", "seasons": [{ "seasonNumber": 1, "monitored": false }] });
    let (status, edited) = send(&state, "PUT", &format!("/api/v3/series/{id}"), Some(edit)).await;
    assert_eq!(status, StatusCode::OK, "{edited}");
    assert_eq!(edited["title"], "Star Relay");
    assert_eq!(edited["sortDirection"], "desc");
    assert_eq!(edited["seasons"][0]["monitored"], false);
    let (_, edited) = send(&state, "PUT", &format!("/api/v3/series/{id}"), Some(serde_json::json!({ "titleOverride": null }))).await;
    assert_eq!(edited["title"], "Show 1");

    // Overrides.
    let (status, added) =
        send(&state, "POST", &format!("/api/v3/series/{id}/override"), Some(serde_json::json!({ "aid": 3, "action": { "hide": {} } })))
            .await;
    assert_eq!(status, StatusCode::CREATED, "{added}");
    assert_eq!(added["kind"], "hide");
    let (_, detail) = send(&state, "GET", &format!("/api/v3/series/{id}"), None).await;
    assert_eq!(detail["seasons"][1]["hidden"], true);
    let (status, refused) =
        send(&state, "POST", &format!("/api/v3/series/{id}/override"), Some(serde_json::json!({ "aid": 42, "action": { "hide": {} } })))
            .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{refused}");
    let (_, list) = send(&state, "GET", &format!("/api/v3/series/{id}/override"), None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    let override_id = list[0]["id"].as_i64().unwrap();
    assert_eq!(send(&state, "DELETE", &format!("/api/v3/override/{override_id}"), None).await.0, StatusCode::OK);
    assert_eq!(send(&state, "DELETE", &format!("/api/v3/override/{override_id}"), None).await.0, StatusCode::NOT_FOUND);

    let (status, recomputed) = send(&state, "POST", &format!("/api/v3/series/{id}/recompute"), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(recomputed["seasons"][1]["hidden"], false);

    let (_, list) = send(&state, "GET", "/api/v3/series", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["statistics"]["seasonCount"], 3);

    assert_eq!(send(&state, "DELETE", &format!("/api/v3/series/{id}"), None).await.0, StatusCode::OK);
    assert_eq!(send(&state, "GET", &format!("/api/v3/series/{id}"), None).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_view_is_served_without_the_key_and_holds_no_data() {
    let state = state("/sonoko").await;
    let response = router(state.clone()).oneshot(Request::builder().uri("/sonoko/").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20).await.unwrap();
    let page = String::from_utf8(bytes.to_vec()).unwrap();
    assert!(page.contains("<title>Sonoko</title>"));
    assert!(!page.contains("secret-key"));
    assert_eq!(get(&state, "/sonoko/api/v3/series", None).await.0, StatusCode::UNAUTHORIZED);
}
