//! Downloads (M4): grabbing to SABnzbd and qBittorrent, polling, the hand-off into a Shoko drop source,
//! verification from the mirror, and failures.

mod common;

use std::path::{Path, PathBuf};

use common::{api, finished_command, state};
use serde_json::{Value, json};
use sonoko_api::AppState;
use sonoko_store::{AnimeRow, DownloadClientRow, EpisodeRow, FileEpisodeRow, FileRow, FolderRow, LocationRow, RelationRow, TitleRow};
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!("{}/../../fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

/// A scratch folder for downloads and the Shoko drop source.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sonoko-downloads-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("drop")).unwrap();
    std::fs::create_dir_all(dir.join("downloads")).unwrap();
    dir
}

/// A video file of `megabytes` (sparse, so it costs no disk).
fn video(path: &Path, megabytes: u64) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::File::create(path).unwrap().set_len(megabytes * 1024 * 1024).unwrap();
}

/// Kaiju Gakuen (aid 1, 12 episodes) in a franchise; Shoko's drop source at `{dir}/drop`.
async fn seed(state: &AppState, dir: &Path) -> i64 {
    let mut tx = state.store.begin().await.unwrap();
    for (aid, title, start, eps) in [(1, "Kaiju Gakuen", "2020-01-05", 12), (2, "Kaiju Gakuen Ni", "2021-01-05", 13)] {
        let row = AnimeRow {
            aid,
            kind: "tv_series".into(),
            main_title: title.into(),
            eps_regular: Some(eps),
            start_date: Some(start.into()),
            end_date: Some(start.into()),
            restricted: false,
            description: None,
            poster_url: None,
            shoko_series_id: Some(aid + 10),
            titles: vec![TitleRow { kind: "official".into(), lang: "en".into(), title: format!("Monster School {aid}") }],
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
                air_date: Some("2020-02-01".into()),
            };
            sonoko_store::upsert_episode(&mut tx, &episode).await.unwrap();
        }
    }
    for (aid, related_aid, kind) in [(1, 2, "sequel"), (2, 1, "prequel")] {
        sonoko_store::upsert_relation(&mut tx, &RelationRow { aid, related_aid, kind: kind.into() }).await.unwrap();
    }
    let drop =
        FolderRow { id: 1, name: "Drop".into(), path: dir.join("drop").display().to_string(), drop_source: true, drop_destination: false };
    sonoko_store::replace_folders(&mut tx, &[drop]).await.unwrap();
    tx.commit().await.unwrap();
    let added = api(state, "POST", "/api/v3/series", Some(json!({ "aid": 1 }))).await;
    assert_eq!(added.status, 201, "{}", added.body);
    added.body["id"].as_i64().unwrap()
}

/// Prowlarr answering the search fixture, with download links pointing back at itself.
async fn prowlarr(state: &AppState) -> MockServer {
    let server = MockServer::start().await;
    let mut search: Value =
        serde_json::from_str(&fixture("prowlarr-v1/search.json").replace("http://prowlarr.local", &server.uri())).unwrap();
    // A second torrent for episode 5, to fall back to.
    search.as_array_mut().unwrap().push(json!({
        "guid": "https://nyaa.example/view/1800002", "ageMinutes": 400.0, "size": 1400000000, "indexerId": 2, "indexer": "Example Torrents",
        "title": "[Erai-raws] Kaiju Gakuen - 05 [1080p][Multiple Subtitle]", "downloadUrl": format!("{}/3/download", server.uri()),
        "seeders": 300, "leechers": 2, "protocol": "torrent", "categories": [{ "id": 5070 }]
    }));
    let search = search.to_string();
    for (route, body) in [
        ("/api/v1/system/status", fixture("prowlarr-v1/system-status.json")),
        ("/api/v1/indexer", fixture("prowlarr-v1/indexer.json")),
        ("/api/v1/indexerstatus", "[]".to_string()),
        ("/api/v1/search", search),
    ] {
        Mock::given(method("GET"))
            .and(path(route))
            .respond_with(ResponseTemplate::new(200).set_body_raw(body, "application/json"))
            .mount(&server)
            .await;
    }
    Mock::given(method("GET"))
        .and(path("/1/download"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(b"<nzb>Kaiju</nzb>".to_vec()))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/2/download"))
        .respond_with(
            ResponseTemplate::new(302).insert_header("location", "magnet:?xt=urn:btih:0123456789ABCDEF0123456789ABCDEF01234567&dn=Kaiju"),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/3/download"))
        .respond_with(
            ResponseTemplate::new(302).insert_header("location", "magnet:?xt=urn:btih:fedcba9876543210fedcba9876543210fedcba98&dn=Erai"),
        )
        .mount(&server)
        .await;
    let saved = api(state, "PUT", "/api/v3/config/prowlarr", Some(json!({ "url": server.uri(), "apiKey": "pk" }))).await;
    assert_eq!(saved.status, 200, "{}", saved.body);
    server
}

async fn add_client(state: &AppState, implementation: &str, server: &MockServer, secrets: Value, extra: Value) -> i64 {
    let address: url::Url = server.uri().parse().unwrap();
    let mut settings = json!({ "host": address.host_str().unwrap(), "port": address.port().unwrap(), "useSsl": false, "urlBase": "", "tvCategory": "sonoko" });
    if let (Value::Object(settings), Value::Object(extra)) = (&mut settings, extra) {
        settings.extend(extra);
    }
    let row = DownloadClientRow {
        id: 0,
        name: implementation.into(),
        implementation: implementation.into(),
        enable: true,
        priority: 1,
        remove_completed_downloads: true,
        remove_failed_downloads: true,
        settings_json: settings.to_string(),
        secrets_enc: Some(state.secrets.seal(&secrets.to_string())),
        tags_json: "[]".into(),
    };
    state.store.save_download_client(&row).await.unwrap().unwrap()
}

async fn sab_answers(server: &MockServer, queue: Value, history: Value) {
    for (mode, body) in [("queue", queue), ("history", history)] {
        Mock::given(method("GET"))
            .and(path("/api"))
            .and(query_param("mode", mode))
            .and(query_param("cat", "sonoko"))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .mount(server)
            .await;
    }
    Mock::given(method("GET"))
        .and(path("/api"))
        .and(query_param("name", "delete"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "status": true })))
        .mount(server)
        .await;
}

async fn command(state: &AppState, body: Value) -> Value {
    let started = api(state, "POST", "/api/v3/command", Some(body)).await;
    assert_eq!(started.status, 201, "{}", started.body);
    finished_command(state, started.body["id"].as_i64().unwrap()).await
}

/// Waits for queued hand-offs (they run in their own lane).
async fn settle(state: &AppState) {
    for _ in 0..200 {
        let busy = state
            .store
            .active_grabs()
            .await
            .unwrap()
            .iter()
            .any(|grab| grab.state == "downloading" && grab.client_status.as_deref() == Some("completed"));
        if !busy {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
}

async fn episode_status(state: &AppState, series: i64, eid: i64) -> String {
    let episodes = api(state, "GET", &format!("/api/v3/episode?seriesId={series}"), None).await.body;
    episodes.as_array().unwrap().iter().find(|episode| episode["id"] == eid).unwrap()["status"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn a_usenet_grab_goes_from_search_to_verified() {
    let dir = scratch("usenet");
    let state = state().await;
    let series = seed(&state, &dir).await;
    let _prowlarr = prowlarr(&state).await;
    let sab = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api"))
        .and(query_param("mode", "addfile"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(fixture("sabnzbd-4/addfile.json"), "application/json"))
        .mount(&sab)
        .await;
    sab_answers(&sab, serde_json::from_str(&fixture("sabnzbd-4/queue.json")).unwrap(), json!({ "history": { "slots": [] } })).await;
    let client_id = add_client(&state, "Sabnzbd", &sab, json!({ "apiKey": "sab-key" }), json!({})).await;

    // The episode search grabs the best release (usenet is preferred).
    let done = command(&state, json!({ "name": "EpisodeSearch", "episodeIds": [105] })).await;
    assert_eq!(done["status"], "completed", "{done}");
    assert!(done["message"].as_str().unwrap().contains("grabbed 'Kaiju.Gakuen.S01E05.1080p.WEB.H264-VARYG'"), "{done}");
    let grab = state.store.recent_grabs(1).await.unwrap().remove(0);
    // The grab asks for a poll at once, so it may already be downloading.
    assert!(matches!(grab.state.as_str(), "grabbed" | "downloading"), "{grab:?}");
    assert_eq!((grab.client_item_id.as_deref(), grab.client_id), (Some("SABnzbd_nzo_kyt1f0"), client_id));
    assert_eq!((grab.eids.clone(), grab.trigger.as_str(), grab.protocol.as_str()), (vec![105], "automatic", "usenet"));
    assert_eq!(episode_status(&state, series, 105).await, "grabbed");
    let added = sab
        .received_requests()
        .await
        .unwrap()
        .into_iter()
        .find(|request| request.url.query().unwrap_or("").contains("mode=addfile"))
        .unwrap();
    assert!(String::from_utf8_lossy(&added.body).contains("<nzb>Kaiju</nzb>"));
    assert!(added.url.query().unwrap().contains("nzbname=Kaiju.Gakuen.S01E05.1080p.WEB.H264-VARYG"));

    // Downloading.
    let polled = command(&state, json!({ "name": "ClientPoll" })).await;
    assert_eq!(polled["status"], "completed", "{polled}");
    let grab = state.store.grab(grab.id).await.unwrap().unwrap();
    assert_eq!((grab.state.as_str(), grab.progress), ("downloading", 0.5));

    // Finished: SABnzbd's history holds it; the hand-off moves it into the drop source.
    let finished = dir.join("downloads/complete/Kaiju.Gakuen.S01E05.1080p.WEB.H264-VARYG");
    video(&finished.join("Kaiju.Gakuen.S01E05.1080p.WEB.H264-VARYG.mkv"), 60);
    video(&finished.join("sample.mkv"), 60);
    sab.reset().await;
    let history = json!({ "history": { "slots": [{ "nzo_id": "SABnzbd_nzo_kyt1f0", "name": "Kaiju.Gakuen.S01E05.1080p.WEB.H264-VARYG", "status": "Completed",
        "bytes": 62914560, "storage": finished.display().to_string(), "fail_message": "" }] } });
    sab_answers(&sab, json!({ "queue": { "slots": [] } }), history).await;
    command(&state, json!({ "name": "ClientPoll" })).await;
    settle(&state).await;
    let grab = state.store.grab(grab.id).await.unwrap().unwrap();
    assert_eq!(grab.state, "placed", "{grab:?}");
    let placed = dir
        .join("drop")
        .join(format!("{} Kaiju.Gakuen.S01E05.1080p.WEB.H264-VARYG", grab.id))
        .join("Kaiju.Gakuen.S01E05.1080p.WEB.H264-VARYG.mkv");
    assert_eq!(grab.placed_paths, vec![placed.display().to_string()]);
    assert!(placed.exists(), "moved into the drop source");
    assert!(!finished.join("Kaiju.Gakuen.S01E05.1080p.WEB.H264-VARYG.mkv").exists(), "usenet downloads move");
    assert!(
        !dir.join("drop").join(format!("{} Kaiju.Gakuen.S01E05.1080p.WEB.H264-VARYG", grab.id)).join("sample.mkv").exists(),
        "samples stay behind"
    );

    // Shoko finds it (the mirror records the file), then links it to the episode: verified.
    let file = |episodes: Vec<FileEpisodeRow>| FileRow {
        shoko_file_id: 77,
        size: 62_914_560,
        release_group: Some("VARYG".into()),
        group: None,
        crc32: Some("AABBCCDD".into()),
        version: Some(1),
        locations: vec![LocationRow {
            location_id: 78,
            managed_folder_id: 1,
            relative_path: "x.mkv".into(),
            path: placed.display().to_string(),
        }],
        episodes,
    };
    let mut tx = state.store.begin().await.unwrap();
    sonoko_store::upsert_file(&mut tx, &file(vec![])).await.unwrap();
    tx.commit().await.unwrap();
    command(&state, json!({ "name": "ClientPoll" })).await;
    assert_eq!(state.store.grab(grab.id).await.unwrap().unwrap().state, "hashing");
    let mut tx = state.store.begin().await.unwrap();
    sonoko_store::upsert_file(&mut tx, &file(vec![FileEpisodeRow { eid: 105, aid: 1, percent: 100, shoko_episode_id: Some(5) }]))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    command(&state, json!({ "name": "ClientPoll" })).await;
    let grab = state.store.grab(grab.id).await.unwrap().unwrap();
    assert_eq!((grab.state.as_str(), grab.shoko_file_ids.clone()), ("verified", vec![77]));
    assert_eq!(episode_status(&state, series, 105).await, "have");
    let events: Vec<String> = state.store.recent_history(20).await.unwrap().into_iter().map(|(event, _)| event).collect();
    for event in ["grabbed", "downloading", "placed", "importVerified"] {
        assert!(events.contains(&event.to_string()), "{event} missing from {events:?}");
    }
    // "Remove completed": the finished job leaves SABnzbd's history.
    command(&state, json!({ "name": "ClientPoll" })).await;
    assert!(state.store.grab(grab.id).await.unwrap().unwrap().client_removed);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn failures_blocklist_and_search_again_and_torrents_seed_on() {
    let dir = scratch("torrent");
    let state = state().await;
    let series = seed(&state, &dir).await;
    let _prowlarr = prowlarr(&state).await;
    let qbit = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v2/auth/login"))
        .respond_with(ResponseTemplate::new(200).insert_header("set-cookie", "SID=s; path=/").set_body_string("Ok."))
        .mount(&qbit)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/v2/torrents/add"))
        .respond_with(ResponseTemplate::new(200).set_body_string("Ok."))
        .mount(&qbit)
        .await;
    Mock::given(method("POST")).and(path("/api/v2/torrents/delete")).respond_with(ResponseTemplate::new(200)).mount(&qbit).await;
    add_client(&state, "QBittorrent", &qbit, json!({ "password": "pw" }), json!({ "username": "admin" })).await;

    // Interactive search, then grab the torrent by guid: Prowlarr redirects to a magnet; the hash is known up front.
    let found = api(&state, "GET", "/api/v3/release?episodeId=105", None).await;
    let release = found
        .body
        .as_array()
        .unwrap()
        .iter()
        .find(|release| release["release"]["protocol"] == "torrent" && release["release"]["title"].as_str().unwrap().contains("- 05"))
        .unwrap()
        .clone();
    let grabbed =
        api(&state, "POST", "/api/v3/release", Some(json!({ "guid": release["guid"], "indexerId": release["release"]["indexerId"] })))
            .await;
    assert_eq!(grabbed.status, 200, "{}", grabbed.body);
    assert_eq!(grabbed.body["downloadClientId"], "0123456789abcdef0123456789abcdef01234567");
    let grab = state.store.recent_grabs(1).await.unwrap().remove(0);
    assert_eq!((grab.trigger.as_str(), grab.info_hash.as_deref()), ("manual", Some("0123456789abcdef0123456789abcdef01234567")));
    // A release not in the cache.
    assert_eq!(api(&state, "POST", "/api/v3/release", Some(json!({ "guid": "nope", "indexerId": 2 }))).await.status, 404);

    // qBittorrent reports missing files: failed, blocklisted, removed, and the episode searched again.
    let failed_path = dir.join("downloads/[SubsPlease] Kaiju Gakuen - 05 (1080p) [8E3A3B2C].mkv");
    let finished = dir.join("downloads/[Erai-raws] Kaiju Gakuen - 05 [1080p][Multiple Subtitle].mkv");
    let torrents = json!([{ "hash": "0123456789abcdef0123456789abcdef01234567", "name": "x", "state": "missingFiles", "progress": 0.2, "eta": 8640000,
        "size": 1468006400, "amount_left": 1000, "content_path": failed_path.display().to_string(), "num_seeds": 3, "category": "sonoko" }]);
    let info = Mock::given(method("GET"))
        .and(path("/api/v2/torrents/info"))
        .respond_with(ResponseTemplate::new(200).set_body_json(torrents))
        .mount_as_scoped(&qbit)
        .await;
    command(&state, json!({ "name": "ClientPoll" })).await;
    let failed = state.store.grab(grab.id).await.unwrap().unwrap();
    assert_eq!((failed.state.as_str(), failed.failure_reason.as_deref()), ("failed", Some("qBittorrent reports missingFiles")));
    let blocklist = api(&state, "GET", "/api/v3/blocklist?page=1&pageSize=10", None).await.body;
    assert_eq!(blocklist["totalRecords"], 1, "{blocklist}");
    assert_eq!(blocklist["records"][0]["sourceTitle"], grab.release_title);
    let deleted =
        qbit.received_requests().await.unwrap().into_iter().find(|request| request.url.path() == "/api/v2/torrents/delete").unwrap();
    assert!(String::from_utf8_lossy(&deleted.body).contains("deleteFiles=true"));
    drop(info);
    // The search again ran: the failed release is blocklisted, the usenet one has no client, so the other torrent.
    for _ in 0..200 {
        if state.store.recent_grabs(5).await.unwrap().len() > 1 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    let again = state.store.recent_grabs(1).await.unwrap().remove(0);
    assert_eq!(again.release_title, "[Erai-raws] Kaiju Gakuen - 05 [1080p][Multiple Subtitle]", "{again:?}");
    assert_eq!(again.trigger, "automatic");

    // A seeding torrent is hardlinked, not moved, and stays in the client.
    let hash = again.client_item_id.clone().unwrap();
    video(&finished, 50);
    let torrents = json!([{ "hash": hash, "name": "x", "state": "stalledUP", "progress": 1.0, "eta": 8640000, "size": 52428800, "amount_left": 0,
        "content_path": finished.display().to_string(), "num_seeds": 3, "category": "sonoko" }]);
    let _info = Mock::given(method("GET"))
        .and(path("/api/v2/torrents/info"))
        .respond_with(ResponseTemplate::new(200).set_body_json(torrents))
        .mount_as_scoped(&qbit)
        .await;
    command(&state, json!({ "name": "ClientPoll" })).await;
    settle(&state).await;
    let placed = state.store.grab(again.id).await.unwrap().unwrap();
    assert_eq!(placed.state, "placed", "{placed:?}");
    assert!(finished.exists(), "the torrent's file stays for seeding");
    let link = Path::new(&placed.placed_paths[0]);
    assert!(link.exists());
    {
        use std::os::unix::fs::MetadataExt;
        assert_eq!(std::fs::metadata(link).unwrap().ino(), std::fs::metadata(&finished).unwrap().ino(), "hardlinked");
    }
    let _ = series;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn without_a_managed_folder_a_grab_waits_for_a_target() {
    let dir = scratch("target");
    let state = state().await;
    seed(&state, &dir).await;
    // No drop source.
    let mut tx = state.store.begin().await.unwrap();
    let folder = FolderRow {
        id: 2,
        name: "Library".into(),
        path: dir.join("library").display().to_string(),
        drop_source: false,
        drop_destination: true,
    };
    sonoko_store::replace_folders(&mut tx, &[folder]).await.unwrap();
    tx.commit().await.unwrap();
    let _prowlarr = prowlarr(&state).await;
    let sab = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api"))
        .and(query_param("mode", "addfile"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(fixture("sabnzbd-4/addfile.json"), "application/json"))
        .mount(&sab)
        .await;
    let finished = dir.join("downloads/done");
    video(&finished.join("Kaiju.Gakuen.S01E05.1080p.WEB.H264-VARYG.mkv"), 45);
    let history = json!({ "history": { "slots": [{ "nzo_id": "SABnzbd_nzo_kyt1f0", "name": "x", "status": "Completed", "bytes": 1, "storage": finished.display().to_string() }] } });
    sab_answers(&sab, json!({ "queue": { "slots": [] } }), history).await;
    add_client(&state, "Sabnzbd", &sab, json!({ "apiKey": "sab-key" }), json!({})).await;
    command(&state, json!({ "name": "EpisodeSearch", "episodeIds": [105] })).await;
    command(&state, json!({ "name": "ClientPoll" })).await;
    for _ in 0..200 {
        if state.store.recent_grabs(1).await.unwrap()[0].state == "needs_target" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    let grab = state.store.recent_grabs(1).await.unwrap().remove(0);
    assert_eq!(grab.state, "needs_target");
    // Picking a folder in the queue hands it off there.
    let picked = api(&state, "PUT", &format!("/api/v3/queue/{}/target", grab.id), Some(json!({ "managedFolderId": 2 }))).await;
    assert_eq!(picked.status, 200, "{}", picked.body);
    for _ in 0..200 {
        if state.store.grab(grab.id).await.unwrap().unwrap().state == "placed" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    let grab = state.store.grab(grab.id).await.unwrap().unwrap();
    assert_eq!(grab.state, "placed", "{grab:?}");
    assert!(grab.placed_paths[0].starts_with(&dir.join("library").display().to_string()));

    // The queue shows it waiting on Shoko.
    let queue = api(&state, "GET", "/api/v3/queue?page=1&pageSize=10", None).await.body;
    assert_eq!(queue["totalRecords"], 1, "{queue}");
    let record = &queue["records"][0];
    assert_eq!(
        (record["grabState"].as_str(), record["trackedDownloadState"].as_str(), record["episodeIds"].clone()),
        (Some("placed"), Some("importPending"), json!([105]))
    );
    assert_eq!(api(&state, "GET", "/api/v3/queue/status", None).await.body["count"], 1);

    // Shoko links the file to episode 6 as well as 5: flagged, not silently accepted.
    let file = FileRow {
        shoko_file_id: 90,
        size: 47_185_920,
        release_group: Some("VARYG".into()),
        group: None,
        crc32: None,
        version: Some(1),
        locations: vec![LocationRow {
            location_id: 91,
            managed_folder_id: 2,
            relative_path: "x.mkv".into(),
            path: grab.placed_paths[0].clone(),
        }],
        episodes: vec![
            FileEpisodeRow { eid: 105, aid: 1, percent: 100, shoko_episode_id: None },
            FileEpisodeRow { eid: 106, aid: 1, percent: 100, shoko_episode_id: None },
        ],
    };
    let mut tx = state.store.begin().await.unwrap();
    sonoko_store::upsert_file(&mut tx, &file).await.unwrap();
    tx.commit().await.unwrap();
    command(&state, json!({ "name": "ClientPoll" })).await;
    let grab = state.store.grab(grab.id).await.unwrap().unwrap();
    assert_eq!(grab.state, "verified_other");
    let queue = api(&state, "GET", "/api/v3/queue?page=1&pageSize=10", None).await.body;
    assert_eq!(
        (queue["records"][0]["trackedDownloadState"].as_str(), queue["records"][0]["trackedDownloadStatus"].as_str()),
        (Some("importBlocked"), Some("warning"))
    );
    let history = api(&state, "GET", "/api/v3/history?page=1&pageSize=50", None).await.body;
    let events: Vec<&str> = history["records"].as_array().unwrap().iter().map(|record| record["sonokoEvent"].as_str().unwrap()).collect();
    assert!(events.contains(&"importOtherEpisodes") && events.contains(&"needsTarget") && events.contains(&"grabbed"), "{events:?}");
    let grabbed = history["records"].as_array().unwrap().iter().find(|record| record["eventType"] == "grabbed").unwrap();
    assert_eq!(
        (grabbed["sourceTitle"].as_str(), grabbed["quality"]["quality"]["name"].as_str()),
        (Some("Kaiju.Gakuen.S01E05.1080p.WEB.H264-VARYG"), Some("WEBDL-1080p"))
    );
    let for_episode = api(&state, "GET", "/api/v3/history/episode?episodeId=105", None).await.body;
    assert!(!for_episode.as_array().unwrap().is_empty());

    // A second file for episode 5 makes it a duplicate; the better one is marked to keep.
    let second = FileRow {
        shoko_file_id: 92,
        size: 1000,
        release_group: Some("Other".into()),
        group: None,
        crc32: None,
        version: Some(1),
        locations: vec![LocationRow {
            location_id: 93,
            managed_folder_id: 2,
            relative_path: "y.mkv".into(),
            path: "/library/Kaiju Gakuen - 05 [480p].mkv".into(),
        }],
        episodes: vec![FileEpisodeRow { eid: 105, aid: 1, percent: 100, shoko_episode_id: None }],
    };
    let mut tx = state.store.begin().await.unwrap();
    sonoko_store::upsert_file(&mut tx, &second).await.unwrap();
    tx.commit().await.unwrap();
    let duplicates = api(&state, "GET", "/api/v3/duplicates", None).await.body;
    let five = duplicates.as_array().unwrap().iter().find(|entry| entry["eid"] == 105).unwrap();
    assert_eq!(five["files"].as_array().unwrap().len(), 2);
    assert_eq!((five["files"][0]["shokoFileId"].clone(), five["files"][0]["keep"].clone()), (json!(90), json!(true)));
    let _ = std::fs::remove_dir_all(&dir);
}
