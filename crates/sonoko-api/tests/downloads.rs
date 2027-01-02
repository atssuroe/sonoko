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
    // A webhook for On Grab and On Verified.
    let hook = MockServer::start().await;
    Mock::given(method("POST")).and(path("/hook")).respond_with(ResponseTemplate::new(200)).mount(&hook).await;
    let connection = json!({ "name": "Hook", "implementation": "Webhook", "onGrab": true, "onDownload": true, "tags": [],
        "fields": [{ "name": "url", "value": format!("{}/hook", hook.uri()) }] });
    assert_eq!(api(&state, "POST", "/api/v3/notification?forceSave=true", Some(connection)).await.status, 201);

    // Everything the download goes through is published on the event bus.
    let mut bus = state.events.subscribe();
    let _bridges = sonoko_api::spawn_live_updates(state.clone());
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
        ed2k: None,
        original_filename: None,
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
    let mut kinds: Vec<String> = Vec::new();
    // Until a second passes with nothing new (the library's changes arrive through its bridge task).
    while let Ok(Ok(event)) = tokio::time::timeout(std::time::Duration::from_secs(1), bus.recv()).await {
        if event.kind() == "episode.status_changed" {
            let data = serde_json::to_value(&event).unwrap()["data"].clone();
            kinds.push(format!("episode.status_changed:{}", data["episodes"][0]["status"].as_str().unwrap()));
        } else {
            kinds.push(event.kind());
        }
    }
    let position = |kind: &str| kinds.iter().position(|seen| seen == kind).unwrap_or_else(|| panic!("no {kind} in {kinds:?}"));
    assert!(position("release.grabbed") < position("download.progress"));
    assert!(position("download.progress") < position("download.completed"));
    assert!(position("download.completed") < position("handoff.placed"));
    assert!(position("handoff.placed") < position("handoff.verified"));
    assert!(position("episode.status_changed:grabbed") < position("episode.status_changed:have"));

    // The webhook heard of the grab and of the verified file, with AniDB and Shoko IDs.
    let mut payloads: Vec<Value> = Vec::new();
    for _ in 0..100 {
        payloads = hook.received_requests().await.unwrap().iter().map(|request| serde_json::from_slice(&request.body).unwrap()).collect();
        if payloads.len() >= 2 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let of =
        |kind: &str| payloads.iter().find(|payload| payload["eventType"] == kind).unwrap_or_else(|| panic!("no {kind} in {payloads:?}"));
    let grabbed = of("Grab");
    assert_eq!(grabbed["release"]["releaseTitle"], "Kaiju.Gakuen.S01E05.1080p.WEB.H264-VARYG");
    assert_eq!((grabbed["downloadClient"].as_str(), grabbed["downloadId"].as_str()), (Some("Sabnzbd"), Some("SABnzbd_nzo_kyt1f0")));
    assert_eq!((grabbed["series"]["id"].as_i64(), grabbed["series"]["anidbId"].as_i64()), (Some(series), Some(1)));
    assert_eq!((grabbed["episodes"][0]["anidbEpisodeId"].as_i64(), grabbed["episodes"][0]["episodeNumber"].as_i64()), (Some(105), Some(5)));
    let verified = of("Download");
    assert_eq!(verified["shokoFileIds"], json!([77]));
    assert_eq!(verified["episodeFile"]["path"], placed.display().to_string());
    assert_eq!(payloads.len(), 2, "only the triggers asked for: {payloads:?}");

    // "Remove completed": the finished job leaves SABnzbd's history, and SABnzbd deletes what is left of it (the
    // sample): its video file is already in Shoko's folder.
    command(&state, json!({ "name": "ClientPoll" })).await;
    assert!(state.store.grab(grab.id).await.unwrap().unwrap().client_removed);
    let deletes: Vec<String> = sab
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter_map(|request| request.url.query().map(str::to_string))
        .filter(|query| query.contains("name=delete"))
        .collect();
    assert!(!deletes.is_empty() && deletes.iter().all(|query| query.contains("del_files=1")), "{deletes:?}");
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
        .unwrap_or_else(|| panic!("not a list of releases ({}): {}", found.status, found.body))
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
        ed2k: None,
        original_filename: None,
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
    // Linked to its episode 5 and an extra one: verified (a batch's extras are not a mistake), and off the queue.
    let grab = state.store.grab(grab.id).await.unwrap().unwrap();
    assert_eq!(grab.state, "verified");
    let queue = api(&state, "GET", "/api/v3/queue?page=1&pageSize=10", None).await.body;
    assert_eq!(queue["totalRecords"], 0, "{queue}");
    let history = api(&state, "GET", "/api/v3/history?page=1&pageSize=50", None).await.body;
    let events: Vec<&str> = history["records"].as_array().unwrap().iter().map(|record| record["sonokoEvent"].as_str().unwrap()).collect();
    assert!(events.contains(&"importVerified") && events.contains(&"needsTarget") && events.contains(&"grabbed"), "{events:?}");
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
        ed2k: None,
        original_filename: None,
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

// ── Follow-ups: RSS sync, re-search on delete, torrent files, unknown items ──

#[tokio::test]
async fn rss_sync_grabs_for_airing_entries_only_when_on() {
    let dir = scratch("rss");
    let state = state().await;
    seed(&state, &dir).await;
    let _prowlarr = prowlarr(&state).await;
    let sab = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api"))
        .and(query_param("mode", "addfile"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(fixture("sabnzbd-4/addfile.json"), "application/json"))
        .mount(&sab)
        .await;
    sab_answers(&sab, json!({ "queue": { "slots": [] } }), json!({ "history": { "slots": [] } })).await;
    add_client(&state, "Sabnzbd", &sab, json!({ "apiKey": "sab-key" }), json!({})).await;

    // Off by default.
    let off = command(&state, json!({ "name": "RssSync" })).await;
    assert!(off["message"].as_str().unwrap().contains("RSS sync is off"), "{off}");
    let on = api(&state, "PUT", "/api/v3/settings/indexer", Some(json!({ "enableRss": true }))).await;
    assert_eq!(on.status, 200, "{}", on.body);
    // Saving Prowlarr refreshes the indexers in the background: wait for that, so RSS sees them.
    let refreshed = command(&state, json!({ "name": "RefreshIndexers" })).await;
    assert_eq!(refreshed["status"], "completed", "{refreshed}");

    // Nothing of the show is airing (every episode aired in 2020): nothing grabbed.
    let quiet = command(&state, json!({ "name": "RssSync" })).await;
    assert_eq!(quiet["status"], "completed", "{quiet}");
    assert!(quiet["message"].as_str().unwrap().contains("0 accepted"), "{quiet}");
    assert!(state.store.recent_grabs(5).await.unwrap().is_empty());

    // Its last episode has not aired yet: the entry is airing, and the feed's releases for it are taken.
    sqlx::query("UPDATE anidb_episode SET air_date = '2099-01-01' WHERE eid = 112").execute(state.store.pool()).await.unwrap();
    state.library.refresh_status().await.unwrap();
    let synced = command(&state, json!({ "name": "RssSync" })).await;
    assert_eq!(synced["status"], "completed", "{synced}");
    let message = synced["message"].as_str().unwrap();
    assert!(message.contains("grabbed"), "{message}");
    let grab = state.store.recent_grabs(1).await.unwrap().remove(0);
    assert_eq!((grab.trigger.as_str(), grab.protocol.as_str()), ("rss", "usenet"));
    // Asked Prowlarr for the feed: a search with no query.
    let feed =
        _prowlarr.received_requests().await.unwrap().into_iter().filter(|request| request.url.path() == "/api/v1/search").last().unwrap();
    assert!(feed.url.query_pairs().any(|(name, value)| name == "query" && value.is_empty()), "{}", feed.url);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A date `days` from now, in UTC.
fn day(days: i64) -> String {
    (jiff::Timestamp::now() + jiff::SignedDuration::from_hours(24 * days)).to_string()[..10].to_string()
}

/// Prowlarr's feed holding one usenet release of this title, and a SABnzbd that takes it, with RSS sync on.
async fn feed_of(state: &AppState, title: &str) -> (MockServer, MockServer) {
    let prowlarr = MockServer::start().await;
    let release = json!([{ "guid": "feed-1", "ageMinutes": 30.0, "size": 1_400_000_000_i64, "indexerId": 1, "indexer": "Example Usenet",
        "title": title, "downloadUrl": format!("{}/1/download", prowlarr.uri()), "protocol": "usenet", "grabs": 3,
        "categories": [{ "id": 5070 }] }]);
    for (route, body) in [
        ("/api/v1/system/status", fixture("prowlarr-v1/system-status.json")),
        ("/api/v1/indexer", fixture("prowlarr-v1/indexer.json")),
        ("/api/v1/indexerstatus", "[]".to_string()),
        ("/api/v1/search", release.to_string()),
        ("/1/download", "<nzb>Kaiju</nzb>".to_string()),
    ] {
        Mock::given(method("GET"))
            .and(path(route))
            .respond_with(ResponseTemplate::new(200).set_body_raw(body, "application/json"))
            .mount(&prowlarr)
            .await;
    }
    let sab = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api"))
        .and(query_param("mode", "addfile"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(fixture("sabnzbd-4/addfile.json"), "application/json"))
        .mount(&sab)
        .await;
    sab_answers(&sab, json!({ "queue": { "slots": [] } }), json!({ "history": { "slots": [] } })).await;
    add_client(state, "Sabnzbd", &sab, json!({ "apiKey": "sab-key" }), json!({})).await;
    assert_eq!(api(state, "PUT", "/api/v3/settings/indexer", Some(json!({ "enableRss": true }))).await.status, 200);
    let saved = api(state, "PUT", "/api/v3/config/prowlarr", Some(json!({ "url": prowlarr.uri(), "apiKey": "pk" }))).await;
    assert_eq!(saved.status, 200, "{}", saved.body);
    command(state, json!({ "name": "RefreshIndexers" })).await;
    (prowlarr, sab)
}

async fn set_air_date(state: &AppState, eid: i64, date: &str) {
    sqlx::query("UPDATE anidb_episode SET air_date = ? WHERE eid = ?").bind(date).bind(eid).execute(state.store.pool()).await.unwrap();
}

/// AniDB's dates are Japan's: an episode shown there just after midnight is still "tomorrow" in UTC. Its release is
/// taken all the same, but not one for an episode days ahead.
#[tokio::test]
async fn rss_takes_a_release_whose_date_has_not_come_in_utc() {
    let dir = scratch("tomorrow");
    let state = state().await;
    seed(&state, &dir).await;
    let _servers = feed_of(&state, "[SubsPlease] Kaiju Gakuen - 11 (1080p)").await;
    set_air_date(&state, 111, &day(3)).await;
    set_air_date(&state, 112, "2099-01-01").await;
    state.library.refresh_status().await.unwrap();
    let early = command(&state, json!({ "name": "RssSync" })).await;
    assert!(early["message"].as_str().unwrap().contains("0 accepted"), "three days ahead: {early}");
    set_air_date(&state, 111, &day(1)).await;
    let synced = command(&state, json!({ "name": "RssSync" })).await;
    assert!(synced["message"].as_str().unwrap().contains("grabbed"), "{synced}");
    let grab = state.store.recent_grabs(1).await.unwrap().remove(0);
    assert_eq!(grab.eids, vec![111]);
    assert!(grab.published_at.is_some(), "its age says when it was published");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A REPACK is version 2 by its name, but AniDB (and so Shoko) calls its file version 1. That difference made every RSS
/// sync take it again as an upgrade of itself.
#[tokio::test]
async fn rss_takes_a_release_once() {
    let title = "[ToonsHub] Kaiju Gakuen S01E11 REPACK 1080p NF WEB-DL DUAL DDP5.1 H.264 (Dual-Audio, Multi-Subs)";
    let dir = scratch("once");
    let state = state().await;
    seed(&state, &dir).await;
    let _servers = feed_of(&state, title).await;
    set_air_date(&state, 111, &day(-1)).await;
    set_air_date(&state, 112, "2099-01-01").await;
    state.library.refresh_status().await.unwrap();
    let first = command(&state, json!({ "name": "RssSync" })).await;
    assert!(first["message"].as_str().unwrap().contains("grabbed"), "{first}");

    // Shoko has it: renamed, and version 1.
    let file = FileRow {
        shoko_file_id: 40,
        size: 1_400_000_000,
        release_group: Some("ToonsHub".into()),
        group: None,
        crc32: None,
        ed2k: None,
        original_filename: None,
        version: Some(1),
        locations: vec![LocationRow {
            location_id: 41,
            managed_folder_id: 1,
            relative_path: "[ToonsHub] Kaiju Gakuen - 11 [WEB-DL 1080p].mkv".into(),
            path: "/drop/[ToonsHub] Kaiju Gakuen - 11 [WEB-DL 1080p].mkv".into(),
        }],
        episodes: vec![FileEpisodeRow { eid: 111, aid: 1, percent: 100, shoko_episode_id: None }],
    };
    let mut tx = state.store.begin().await.unwrap();
    sonoko_store::upsert_file(&mut tx, &file).await.unwrap();
    tx.commit().await.unwrap();
    sqlx::query("UPDATE grab SET state = 'verified', shoko_file_ids_json = '[40]', verified_at = '2026-12-30T10:20:00.000000Z'")
        .execute(state.store.pool())
        .await
        .unwrap();
    state.library.refresh_status().await.unwrap();
    for _ in 0..2 {
        let again = command(&state, json!({ "name": "RssSync" })).await;
        assert!(again["message"].as_str().unwrap().contains("0 accepted"), "{again}");
    }
    assert_eq!(state.store.recent_grabs(10).await.unwrap().len(), 1);

    // Nor the same REPACK under another name: the file there is as new a version.
    sqlx::query("UPDATE grab SET guid = 'other', release_title = replace(release_title, ' (Dual-Audio, Multi-Subs)', '')")
        .execute(state.store.pool())
        .await
        .unwrap();
    let renamed = command(&state, json!({ "name": "RssSync" })).await;
    assert!(renamed["message"].as_str().unwrap().contains("0 accepted"), "{renamed}");

    // Without its file, it is still not taken a second time by itself.
    let mut tx = state.store.begin().await.unwrap();
    sonoko_store::delete_file(&mut tx, 40).await.unwrap();
    tx.commit().await.unwrap();
    sqlx::query("UPDATE grab SET guid = 'feed-1'").execute(state.store.pool()).await.unwrap();
    state.library.refresh_status().await.unwrap();
    let deleted = command(&state, json!({ "name": "RssSync" })).await;
    assert!(deleted["message"].as_str().unwrap().contains("0 accepted"), "{deleted}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// For English audio, the dub's release counts, not the Japanese one: an anime that ended in Japan months ago is still
/// taken while its dub comes out, and a Japanese-only release never is.
#[tokio::test]
async fn rss_follows_the_dub_for_english_audio() {
    for (title, audio, taken) in [
        ("Kaiju.Gakuen.S01E05.1080p.WEB.H264.English.Dubbed-VARYG", "english", true),
        ("Kaiju.Gakuen.S01E05.1080p.WEB.H264-VARYG", "english", false),
        // Without the rule, an anime that ended months ago is not airing.
        ("Kaiju.Gakuen.S01E05.1080p.WEB.H264.English.Dubbed-VARYG", "any", false),
    ] {
        let dir = scratch("dub");
        let state = state().await;
        let series = seed(&state, &dir).await;
        for eid in 101..=112 {
            set_air_date(&state, eid, &day(-120)).await;
        }
        state.library.refresh_status().await.unwrap();
        api(&state, "PUT", &format!("/api/v3/series/{series}"), Some(json!({ "audioLanguage": audio }))).await;
        let _servers = feed_of(&state, title).await;
        let synced = command(&state, json!({ "name": "RssSync" })).await;
        let message = synced["message"].as_str().unwrap();
        assert_eq!(message.contains("grabbed"), taken, "{title} for {audio}: {message}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Activity > Timings: the steps of a download, from the release its franchise's audio rule names.
#[tokio::test]
async fn timings_count_from_the_release_the_audio_rule_names() {
    let dir = scratch("timings");
    let state = state().await;
    let series = seed(&state, &dir).await;
    let row = sonoko_store::GrabRow {
        franchise_id: Some(series),
        eids: vec![105],
        release_title: "Kaiju 05 dub".into(),
        protocol: "usenet".into(),
        published_at: Some("2026-12-30T10:20:00.000000Z".into()),
        ..Default::default()
    };
    let id = state.store.insert_grab(&row).await.unwrap();
    sqlx::query(
        "UPDATE grab SET state = 'verified', grabbed_at = '2026-12-30T10:30:00.000000Z', finished_at = '2026-12-30T10:34:00.000000Z',
           placed_at = '2026-12-30T10:35:00.000000Z', verified_at = '2026-12-30T12:35:00.000000Z' WHERE id = ?",
    )
    .bind(id)
    .execute(state.store.pool())
    .await
    .unwrap();
    // The same release a day later counts once, the first time.
    let again = state.store.insert_grab(&row).await.unwrap();
    sqlx::query("UPDATE grab SET state = 'verified', grabbed_at = '2026-12-31T10:30:00.000000Z', verified_at = '2026-12-31T12:35:00.000000Z' WHERE id = ?")
        .bind(again)
        .execute(state.store.pool())
        .await
        .unwrap();
    state.store.keep_release_times("dub", &[(105, "2026-12-30T10:00:00Z".into(), "animeschedule")], None).await.unwrap();
    state.store.keep_release_times("sub", &[(105, "2026-12-30T04:20:00Z".into(), "shoko")], None).await.unwrap();
    let publish = |body: &Value| body["downloads"][0]["steps"][0].clone();
    let sub = api(&state, "GET", "/api/v3/timings", None).await.body;
    assert_eq!(
        (publish(&sub), sub["downloads"][0]["releaseKind"].as_str()),
        (json!({ "key": "publish", "seconds": 6 * 3600 }), Some("sub"))
    );
    api(&state, "PUT", &format!("/api/v3/series/{series}"), Some(json!({ "audioLanguage": "english" }))).await;
    let dub = api(&state, "GET", "/api/v3/timings", None).await.body;
    assert_eq!((publish(&dub), dub["downloads"][0]["releaseKind"].as_str()), (json!({ "key": "publish", "seconds": 1200 }), Some("dub")));
    assert_eq!(dub["total"], 155 * 60);
    assert_eq!(dub["downloads"][0]["episodeNumbers"], json!([5]));
    assert_eq!((dub["downloads"].as_array().unwrap().len(), &dub["downloads"][0]["entryTitle"]), (1, &json!("Kaiju Gakuen")));
    assert_eq!(dub["medians"].as_array().unwrap().last().unwrap(), &json!({ "key": "identify", "seconds": 7200, "count": 1 }));
    // RSS is off by default, dubs are wanted with no token for their times, and nothing else waits.
    let waits = api(&state, "GET", "/api/v3/timings/waits", None).await.body;
    let keys: Vec<&str> = waits.as_array().unwrap().iter().map(|wait| wait["key"].as_str().unwrap()).collect();
    assert_eq!(keys, ["rssOff", "dubTimes"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn an_episode_that_loses_its_file_is_searched_again() {
    let dir = scratch("lost");
    let state = state().await;
    let series = seed(&state, &dir).await;
    let file = FileRow {
        shoko_file_id: 40,
        size: 100,
        release_group: None,
        group: None,
        crc32: None,
        ed2k: None,
        original_filename: None,
        version: Some(1),
        locations: vec![LocationRow { location_id: 41, managed_folder_id: 1, relative_path: "a.mkv".into(), path: "/drop/a.mkv".into() }],
        episodes: vec![FileEpisodeRow { eid: 103, aid: 1, percent: 100, shoko_episode_id: None }],
    };
    let mut tx = state.store.begin().await.unwrap();
    sonoko_store::upsert_file(&mut tx, &file).await.unwrap();
    tx.commit().await.unwrap();
    state.library.refresh_status().await.unwrap();
    assert_eq!(episode_status(&state, series, 103).await, "have");

    // Shoko deletes it.
    let lose = || async {
        let mut tx = state.store.begin().await.unwrap();
        sonoko_store::delete_file(&mut tx, 40).await.unwrap();
        tx.commit().await.unwrap();
        state.library.refresh_status().await.unwrap();
        // Past the 10-minute grace.
        sqlx::query("UPDATE episode_lost SET lost_at = '2000-01-01T00:00:00Z'").execute(state.store.pool()).await.unwrap();
    };
    lose().await;
    assert_eq!(episode_status(&state, series, 103).await, "missing");
    // Off: forgotten, no search.
    let off = command(&state, json!({ "name": "DeletedEpisodeSearch" })).await;
    assert!(off["message"].as_str().unwrap().contains("off"), "{off}");
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM episode_lost").fetch_one(state.store.pool()).await.unwrap();
    assert_eq!(left, 0);

    // On: searched again.
    api(&state, "PUT", "/api/v3/settings/indexer", Some(json!({ "researchOnDelete": true }))).await;
    let mut tx = state.store.begin().await.unwrap();
    sonoko_store::upsert_file(&mut tx, &file).await.unwrap();
    tx.commit().await.unwrap();
    state.library.refresh_status().await.unwrap();
    lose().await;
    let on = command(&state, json!({ "name": "DeletedEpisodeSearch" })).await;
    assert!(on["message"].as_str().unwrap().contains("1 episode(s) lost their file"), "{on}");
    let searches = api(&state, "GET", "/api/v3/command", None).await.body;
    let search = searches.as_array().unwrap().iter().find(|command| command["name"] == "EpisodeSearch").expect("a search was queued");
    assert_eq!(search["body"]["episodeIds"], json!([103]));
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_batch_torrent_downloads_only_its_episodes_files() {
    let dir = scratch("files");
    let state = state().await;
    seed(&state, &dir).await;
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
    Mock::given(method("POST")).and(path("/api/v2/torrents/filePrio")).respond_with(ResponseTemplate::new(200)).mount(&qbit).await;
    add_client(&state, "QBittorrent", &qbit, json!({ "password": "pw" }), json!({ "username": "admin" })).await;

    // Grab the episode-5 torrent; it turns out to hold episodes 4 to 6 and extras.
    let found = api(&state, "GET", "/api/v3/release?episodeId=105", None).await;
    let release = found
        .body
        .as_array()
        .unwrap()
        .iter()
        .find(|release| release["release"]["title"].as_str().unwrap().starts_with("[SubsPlease]"))
        .unwrap()
        .clone();
    let grabbed =
        api(&state, "POST", "/api/v3/release", Some(json!({ "guid": release["guid"], "indexerId": release["release"]["indexerId"] })))
            .await;
    assert_eq!(grabbed.status, 200, "{}", grabbed.body);
    let hash = grabbed.body["downloadClientId"].as_str().unwrap().to_string();
    let base = dir.join("downloads/Kaiju");
    let files = json!([
        { "index": 0, "name": "Kaiju/[SubsPlease] Kaiju Gakuen - 04 (1080p).mkv", "size": 700_000_000, "progress": 1.0, "priority": 1 },
        { "index": 1, "name": "Kaiju/[SubsPlease] Kaiju Gakuen - 05 (1080p).mkv", "size": 700_000_000, "progress": 1.0, "priority": 1 },
        { "index": 2, "name": "Kaiju/[SubsPlease] Kaiju Gakuen - 06 (1080p).mkv", "size": 700_000_000, "progress": 1.0, "priority": 1 },
        { "index": 3, "name": "Kaiju/Sample/sample.mkv", "size": 10_000_000, "progress": 1.0, "priority": 1 }
    ]);
    Mock::given(method("GET"))
        .and(path("/api/v2/torrents/files"))
        .respond_with(ResponseTemplate::new(200).set_body_json(files.clone()))
        .up_to_n_times(1)
        .mount(&qbit)
        .await;
    let torrents = json!([{ "hash": hash, "name": "Kaiju", "state": "downloading", "progress": 0.1, "eta": 600, "size": 2100000000u64, "amount_left": 1890000000u64,
        "content_path": base.display().to_string(), "num_seeds": 9, "category": "sonoko" }]);
    let info = Mock::given(method("GET"))
        .and(path("/api/v2/torrents/info"))
        .respond_with(ResponseTemplate::new(200).set_body_json(torrents))
        .mount_as_scoped(&qbit)
        .await;
    command(&state, json!({ "name": "ClientPoll" })).await;
    let prio: Vec<String> = qbit
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|request| request.url.path() == "/api/v2/torrents/filePrio")
        .map(|request| String::from_utf8_lossy(&request.body).into_owned())
        .collect();
    assert_eq!(prio, [format!("hash={hash}&id=1&priority=1"), format!("hash={hash}&id=0%7C2%7C3&priority=0")]);
    let grab = state.store.recent_grabs(1).await.unwrap().remove(0);
    assert!(grab.files_chosen);

    // From now on the client reports the choice; the queue can show and change it.
    let mut chosen = files.clone();
    for (index, file) in chosen.as_array_mut().unwrap().iter_mut().enumerate() {
        file["priority"] = json!(if index == 1 { 1 } else { 0 });
    }
    Mock::given(method("GET"))
        .and(path("/api/v2/torrents/files"))
        .respond_with(ResponseTemplate::new(200).set_body_json(chosen))
        .mount(&qbit)
        .await;
    let listed = api(&state, "GET", &format!("/api/v3/queue/{}/files", grab.id), None).await.body;
    let wanted: Vec<bool> = listed.as_array().unwrap().iter().map(|file| file["wanted"].as_bool().unwrap()).collect();
    assert_eq!(wanted, [false, true, false, false]);
    let changed = api(&state, "PUT", &format!("/api/v3/queue/{}/files", grab.id), Some(json!({ "wanted": [1, 2] }))).await;
    assert_eq!(changed.status, 200, "{}", changed.body);
    assert_eq!(api(&state, "PUT", &format!("/api/v3/queue/{}/files", grab.id), Some(json!({ "wanted": [] }))).await.status, 400);
    drop(info);

    // Finished: only the chosen file is handed to Shoko, though the others are partly on disk.
    for name in [
        "[SubsPlease] Kaiju Gakuen - 04 (1080p).mkv",
        "[SubsPlease] Kaiju Gakuen - 05 (1080p).mkv",
        "[SubsPlease] Kaiju Gakuen - 06 (1080p).mkv",
    ] {
        video(&base.join(name), 45);
    }
    let torrents = json!([{ "hash": hash, "name": "Kaiju", "state": "stalledUP", "progress": 1.0, "eta": 8640000, "size": 2100000000u64, "amount_left": 0,
        "content_path": base.display().to_string(), "num_seeds": 9, "category": "sonoko" }]);
    let _info = Mock::given(method("GET"))
        .and(path("/api/v2/torrents/info"))
        .respond_with(ResponseTemplate::new(200).set_body_json(torrents))
        .mount_as_scoped(&qbit)
        .await;
    command(&state, json!({ "name": "ClientPoll" })).await;
    settle(&state).await;
    for _ in 0..200 {
        if state.store.grab(grab.id).await.unwrap().unwrap().state == "placed" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    let placed = state.store.grab(grab.id).await.unwrap().unwrap();
    assert_eq!(placed.state, "placed", "{placed:?}");
    assert_eq!(placed.placed_paths.len(), 1, "{:?}", placed.placed_paths);
    assert!(placed.placed_paths[0].ends_with("[SubsPlease] Kaiju Gakuen - 05 (1080p).mkv"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn an_unknown_queue_item_can_be_mapped_by_hand() {
    let dir = scratch("unknown");
    let state = state().await;
    let series = seed(&state, &dir).await;
    let sab = MockServer::start().await;
    let queue = json!({ "queue": { "slots": [{ "nzo_id": "SABnzbd_nzo_byhand", "filename": "Kaiju.Gakuen.S01E07.1080p.WEB.H264-VARYG", "status": "Downloading",
        "percentage": "30", "mb": "1300", "mbleft": "910", "timeleft": "0:05:00", "cat": "sonoko" }] } });
    sab_answers(&sab, queue, json!({ "history": { "slots": [] } })).await;
    let client = add_client(&state, "Sabnzbd", &sab, json!({ "apiKey": "sab-key" }), json!({})).await;
    command(&state, json!({ "name": "ClientPoll" })).await;

    let queue = api(&state, "GET", "/api/v3/queue?page=1&pageSize=10&includeUnknownSeriesItems=true", None).await.body;
    let unknown = &queue["records"][0];
    assert_eq!(
        (unknown["grabState"].as_str(), unknown["downloadId"].as_str(), unknown["downloadClientId"].as_i64()),
        (Some("unknown"), Some("SABnzbd_nzo_byhand"), Some(client))
    );

    // Sonoko suggests where it belongs, from its name.
    let suggestion =
        api(&state, "GET", &format!("/api/v3/queue/unknown/suggest?downloadClientId={client}&downloadId=SABnzbd_nzo_byhand"), None)
            .await
            .body;
    assert_eq!((suggestion["seriesId"].as_i64(), suggestion["episodeIds"].clone()), (Some(series), json!([107])));
    // Mapped to a series it is not in: refused.
    let wrong = api(
        &state,
        "POST",
        "/api/v3/queue/unknown/map",
        Some(json!({ "downloadClientId": client, "downloadId": "SABnzbd_nzo_byhand", "seriesId": 999, "episodeIds": [107] })),
    )
    .await;
    assert_eq!(wrong.status, 400);
    let mapped = api(
        &state,
        "POST",
        "/api/v3/queue/unknown/map",
        Some(json!({ "downloadClientId": client, "downloadId": "SABnzbd_nzo_byhand", "seriesId": series, "episodeIds": [107] })),
    )
    .await;
    assert_eq!(mapped.status, 200, "{}", mapped.body);
    let grab = state.store.grab(mapped.body["grabId"].as_i64().unwrap()).await.unwrap().unwrap();
    assert_eq!(
        (grab.trigger.as_str(), grab.client_item_id.as_deref(), grab.eids.clone()),
        ("mapped", Some("SABnzbd_nzo_byhand"), vec![107])
    );
    assert_eq!(episode_status(&state, series, 107).await, "grabbed");

    // Now followed like any grab, and no longer unknown.
    command(&state, json!({ "name": "ClientPoll" })).await;
    let grab = state.store.grab(grab.id).await.unwrap().unwrap();
    assert_eq!((grab.state.as_str(), grab.progress), ("downloading", 0.3));
    let queue = api(&state, "GET", "/api/v3/queue?page=1&pageSize=10&includeUnknownSeriesItems=true", None).await.body;
    assert_eq!(queue["totalRecords"], 1, "{queue}");
    assert_eq!(queue["records"][0]["grabState"], "downloading");
    let _ = std::fs::remove_dir_all(&dir);
}

/// With torrents set to move, a finished torrent is taken out of the client (its data kept) and moved into Shoko's
/// folder: no hardlink, nothing left in the download folder.
#[tokio::test]
async fn torrents_can_be_moved_instead_of_hardlinked() {
    let dir = scratch("move");
    let state = state().await;
    seed(&state, &dir).await;
    let _prowlarr = prowlarr(&state).await;
    let saved = api(&state, "PUT", "/api/v3/settings/handoff", Some(json!({ "torrentTransfer": "move" }))).await;
    assert_eq!(saved.status, 200, "{}", saved.body);
    let qbit = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v2/auth/login"))
        .respond_with(ResponseTemplate::new(200).insert_header("set-cookie", "SID=s; path=/").set_body_string("Ok."))
        .mount(&qbit)
        .await;
    for route in ["/api/v2/torrents/add", "/api/v2/torrents/delete"] {
        Mock::given(method("POST")).and(path(route)).respond_with(ResponseTemplate::new(200).set_body_string("Ok.")).mount(&qbit).await;
    }
    add_client(&state, "QBittorrent", &qbit, json!({ "password": "pw" }), json!({ "username": "admin" })).await;
    let found = api(&state, "GET", "/api/v3/release?episodeId=105", None).await;
    let release = found
        .body
        .as_array()
        .unwrap_or_else(|| panic!("not a list of releases ({}): {}", found.status, found.body))
        .iter()
        .find(|release| release["release"]["protocol"] == "torrent" && release["release"]["title"].as_str().unwrap().contains("- 05"))
        .unwrap()
        .clone();
    let grabbed =
        api(&state, "POST", "/api/v3/release", Some(json!({ "guid": release["guid"], "indexerId": release["release"]["indexerId"] })))
            .await;
    assert_eq!(grabbed.status, 200, "{}", grabbed.body);
    let grab = state.store.recent_grabs(1).await.unwrap().remove(0);
    let finished = dir.join("downloads/[SubsPlease] Kaiju Gakuen - 05 (1080p).mkv");
    video(&finished, 50);
    let torrents = json!([{ "hash": grab.client_item_id, "name": "x", "state": "stalledUP", "progress": 1.0, "eta": 8640000, "size": 52428800,
        "amount_left": 0, "content_path": finished.display().to_string(), "num_seeds": 3, "category": "sonoko" }]);
    Mock::given(method("GET"))
        .and(path("/api/v2/torrents/info"))
        .respond_with(ResponseTemplate::new(200).set_body_json(torrents))
        .mount(&qbit)
        .await;
    command(&state, json!({ "name": "ClientPoll" })).await;
    let mut placed = state.store.grab(grab.id).await.unwrap().unwrap();
    for _ in 0..200 {
        if placed.state == "placed" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        placed = state.store.grab(grab.id).await.unwrap().unwrap();
    }
    assert_eq!(placed.state, "placed", "{placed:?}");
    assert!(placed.client_removed, "taken out of the client");
    assert!(!finished.exists(), "moved, not hardlinked or copied");
    assert!(Path::new(&placed.placed_paths[0]).exists());
    let deleted =
        qbit.received_requests().await.unwrap().into_iter().find(|request| request.url.path() == "/api/v2/torrents/delete").unwrap();
    assert!(String::from_utf8_lossy(&deleted.body).contains("deleteFiles=true"), "taken out after the move, with what is left of its data");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A stand-in for qBittorrent 5 on real folders: it lists them, and moves a torrent's file when asked. `inside` is
/// where it sees `outside`, like a container with that folder mounted.
#[derive(Clone)]
struct FolderQbit {
    outside: PathBuf,
    inside: String,
    file: std::sync::Arc<std::sync::Mutex<PathBuf>>,
    hash: std::sync::Arc<std::sync::Mutex<String>>,
}

impl FolderQbit {
    fn out(&self, path: &str) -> Option<PathBuf> {
        let rest = path.strip_prefix(&self.inside)?;
        Some(self.outside.join(rest.trim_start_matches('/')))
    }
}

impl wiremock::Respond for FolderQbit {
    fn respond(&self, request: &wiremock::Request) -> ResponseTemplate {
        let form = |name: &str| {
            url::form_urlencoded::parse(&request.body).find(|(key, _)| key == name).map(|(_, value)| value.to_string()).unwrap_or_default()
        };
        match request.url.path() {
            "/api/v2/auth/login" => ResponseTemplate::new(200).insert_header("set-cookie", "SID=s; path=/").set_body_string("Ok."),
            "/api/v2/app/webapiVersion" => ResponseTemplate::new(200).set_body_string("2.11.2"),
            "/api/v2/app/getDirectoryContent" => {
                let asked = request.url.query_pairs().find(|(key, _)| key == "dirPath").unwrap().1.to_string();
                match self.out(&asked).and_then(|path| std::fs::read_dir(path).ok()) {
                    Some(entries) => {
                        let names: Vec<String> =
                            entries.map(|entry| format!("{asked}/{}", entry.unwrap().file_name().to_string_lossy())).collect();
                        ResponseTemplate::new(200).set_body_json(names)
                    }
                    None => ResponseTemplate::new(404).set_body_string("Directory does not exist"),
                }
            }
            "/api/v2/torrents/setLocation" => {
                let target = self.out(&form("location")).unwrap();
                std::fs::create_dir_all(&target).unwrap();
                let mut file = self.file.lock().unwrap();
                let moved = target.join(file.file_name().unwrap());
                std::fs::rename(&*file, &moved).unwrap();
                *file = moved;
                ResponseTemplate::new(200)
            }
            "/api/v2/torrents/info" => {
                let hash = self.hash.lock().unwrap().clone();
                if hash.is_empty() {
                    return ResponseTemplate::new(200).set_body_json(json!([]));
                }
                let file = self.file.lock().unwrap();
                let at = format!("{}/{}", self.inside, file.strip_prefix(&self.outside).unwrap().display());
                ResponseTemplate::new(200).set_body_json(json!([{ "hash": hash, "name": "x", "state": "stalledUP", "progress": 1.0,
                    "eta": 8640000, "size": 52428800, "amount_left": 0, "content_path": at, "num_seeds": 3, "category": "sonoko" }]))
            }
            _ => ResponseTemplate::new(200).set_body_string("Ok."),
        }
    }
}

/// Move and keep seeding: refused until qBittorrent sees Shoko's folder; then qBittorrent moves the finished torrent
/// there itself and keeps it, and it leaves the client, data kept, before its file leaves the library.
#[tokio::test]
async fn torrents_can_be_moved_by_the_client_and_go_on_seeding() {
    let dir = scratch("moveseed");
    let state = state().await;
    seed(&state, &dir).await;
    let _prowlarr = prowlarr(&state).await;
    let choose = json!({ "torrentTransfer": "moveAndSeed" });
    let none = api(&state, "PUT", "/api/v3/settings/handoff", Some(choose.clone())).await;
    assert_eq!(none.status, 400);
    assert!(none.body[0]["errorMessage"].as_str().unwrap().contains("needs an enabled qBittorrent"), "{}", none.body);

    let finished = dir.join("downloads/[SubsPlease] Kaiju Gakuen - 05 (1080p).mkv");
    video(&finished, 50);
    let fake = FolderQbit {
        outside: dir.clone(),
        inside: "/data".into(),
        file: std::sync::Arc::new(std::sync::Mutex::new(finished.clone())),
        hash: std::sync::Arc::default(),
    };
    let qbit = MockServer::start().await;
    Mock::given(wiremock::matchers::any()).respond_with(fake.clone()).mount(&qbit).await;
    let client = add_client(&state, "QBittorrent", &qbit, json!({ "password": "pw" }), json!({ "username": "admin" })).await;

    // qBittorrent has the folder under another path, and no path map says so.
    let blind = api(&state, "PUT", "/api/v3/settings/handoff", Some(choose.clone())).await;
    assert_eq!((blind.status.as_u16(), blind.body[0]["propertyName"].as_str()), (400, Some("torrentTransfer")), "{}", blind.body);
    assert!(blind.body[0]["errorMessage"].as_str().unwrap().contains("does not see Sonoko's"), "{}", blind.body);
    let map =
        json!({ "service": "download_client", "downloadClientId": client, "remotePath": "/data/", "localPath": dir.display().to_string() });
    let mapped = api(&state, "POST", "/api/v3/pathmap", Some(map)).await;
    assert_eq!(mapped.status, 201, "{}", mapped.body);
    let saved = api(&state, "PUT", "/api/v3/settings/handoff", Some(choose)).await;
    assert_eq!(saved.status, 200, "{}", saved.body);
    // Saving also starts the health check, which looks the same way and may be at it just now.
    let left = || std::fs::read_dir(dir.join("drop")).unwrap().count();
    for _ in 0..200 {
        if left() == 0 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    assert_eq!(left(), 0, "the check cleans up after itself");

    let found = api(&state, "GET", "/api/v3/release?episodeId=105", None).await;
    let release = found
        .body
        .as_array()
        .unwrap()
        .iter()
        .find(|release| release["release"]["protocol"] == "torrent" && release["release"]["title"].as_str().unwrap().contains("- 05"))
        .unwrap()
        .clone();
    let body = json!({ "guid": release["guid"], "indexerId": release["release"]["indexerId"] });
    assert_eq!(api(&state, "POST", "/api/v3/release", Some(body)).await.status, 200);
    let grab = state.store.recent_grabs(1).await.unwrap().remove(0);
    *fake.hash.lock().unwrap() = grab.client_item_id.clone().unwrap();
    command(&state, json!({ "name": "ClientPoll" })).await;
    let mut placed = state.store.grab(grab.id).await.unwrap().unwrap();
    for _ in 0..200 {
        if placed.state == "placed" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        placed = state.store.grab(grab.id).await.unwrap().unwrap();
    }
    assert_eq!(placed.state, "placed", "{placed:?}");
    assert!(placed.seeds_in_place && !placed.client_removed && placed.finished_at.is_some(), "{placed:?}");
    assert!(!finished.exists() && Path::new(&placed.placed_paths[0]).exists());
    assert!(placed.placed_paths[0].starts_with(&dir.join("drop").display().to_string()), "{placed:?}");
    assert_eq!(placed.placed_sizes, [50 * 1024 * 1024]);
    let deletions = async || {
        let requests = qbit.received_requests().await.unwrap();
        let bodies = requests.iter().filter(|request| request.url.path() == "/api/v2/torrents/delete");
        bodies.map(|request| String::from_utf8_lossy(&request.body).to_string()).collect::<Vec<_>>()
    };
    assert!(deletions().await.is_empty(), "it goes on seeding");

    // Its file is deleted from the library: the torrent goes first, without its data.
    let shoko = MockServer::start().await;
    Mock::given(method("DELETE")).respond_with(ResponseTemplate::new(200)).mount(&shoko).await;
    let connected = api(&state, "PUT", "/api/v3/config/shoko", Some(json!({ "url": shoko.uri(), "apiKey": "shoko-key" }))).await;
    assert_eq!(connected.status, 200, "{}", connected.body);
    let mut tx = state.store.begin().await.unwrap();
    let file = FileRow {
        shoko_file_id: 90,
        size: 52_428_800,
        release_group: None,
        group: None,
        crc32: None,
        ed2k: None,
        original_filename: None,
        version: Some(1),
        locations: vec![LocationRow {
            location_id: 91,
            managed_folder_id: 1,
            relative_path: "a.mkv".into(),
            path: placed.placed_paths[0].clone(),
        }],
        episodes: vec![FileEpisodeRow { eid: 105, aid: 1, percent: 100, shoko_episode_id: None }],
    };
    sonoko_store::upsert_file(&mut tx, &file).await.unwrap();
    tx.commit().await.unwrap();
    state.store.set_grab_shoko_files(grab.id, &[90]).await.unwrap();
    let removed = api(&state, "DELETE", "/api/v3/duplicates/location/91", None).await;
    assert_eq!(removed.status, 200, "{}", removed.body);
    let deleted = deletions().await;
    assert!(deleted.len() == 1 && deleted[0].contains("deleteFiles=false"), "{deleted:?}");
    assert!(state.store.grab(grab.id).await.unwrap().unwrap().client_removed);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Indexers set to interactive search only are never used by an automatic search, and a hand-off stopped by Sonoko's
/// own setup (a download path it cannot read) keeps the download: no blocklist, no removal, no search again. Once the
/// path works, the next poll hands it off.
#[tokio::test]
async fn interactive_only_indexers_and_a_path_problem_never_search_again() {
    let dir = scratch("blocked");
    let state = state().await;
    let series = seed(&state, &dir).await;
    let prowlarr = prowlarr(&state).await;
    let searches =
        || async { prowlarr.received_requests().await.unwrap().iter().filter(|request| request.url.path() == "/api/v1/search").count() };
    for _ in 0..200 {
        if api(&state, "GET", "/api/v3/indexer", None).await.body.as_array().is_some_and(|list| list.len() == 2) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    for id in [1, 2] {
        let edited = api(&state, "PUT", &format!("/api/v3/indexer/{id}"), Some(json!({ "enableAutomaticSearch": false }))).await;
        assert_eq!(edited.status, 202, "{}", edited.body);
    }

    // An automatic search with no indexer for it searches nothing (Prowlarr reads an empty list as every indexer).
    let done = command(&state, json!({ "name": "EpisodeSearch", "episodeIds": [105] })).await;
    assert_eq!(done["status"], "failed", "{done}");
    assert!(done.to_string().contains("No indexer is enabled for automatic search"), "{done}");
    assert_eq!(searches().await, 0, "Prowlarr was not asked");

    // A release grabbed by hand from an interactive search.
    let sab = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api"))
        .and(query_param("mode", "addfile"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(fixture("sabnzbd-4/addfile.json"), "application/json"))
        .mount(&sab)
        .await;
    sab_answers(&sab, serde_json::from_str(&fixture("sabnzbd-4/queue.json")).unwrap(), json!({ "history": { "slots": [] } })).await;
    add_client(&state, "Sabnzbd", &sab, json!({ "apiKey": "sab-key" }), json!({})).await;
    let found = api(&state, "GET", "/api/v3/release?episodeId=105", None).await;
    assert_eq!(found.status, 200, "{}", found.body);
    let release =
        found.body.as_array().unwrap().iter().find(|release| release["release"]["protocol"] == "usenet").expect("a usenet release").clone();
    let grabbed =
        api(&state, "POST", "/api/v3/release", Some(json!({ "guid": release["guid"], "indexerId": release["release"]["indexerId"] })))
            .await;
    assert_eq!(grabbed.status, 200, "{}", grabbed.body);
    let searched = searches().await;
    let grab = state.store.recent_grabs(1).await.unwrap().remove(0);

    // It finishes where Sonoko cannot read (a wrong path map): kept and waiting, nothing else happens.
    let finished = dir.join("downloads/complete/Kaiju.Gakuen.S01E05.1080p.WEB.H264-VARYG");
    sab.reset().await;
    let history = json!({ "history": { "slots": [{ "nzo_id": "SABnzbd_nzo_kyt1f0", "name": "Kaiju.Gakuen.S01E05.1080p.WEB.H264-VARYG", "status": "Completed",
        "bytes": 62914560, "storage": finished.display().to_string(), "fail_message": "" }] } });
    sab_answers(&sab, json!({ "queue": { "slots": [] } }), history).await;
    command(&state, json!({ "name": "ClientPoll" })).await;
    let mut blocked = state.store.grab(grab.id).await.unwrap().unwrap();
    for _ in 0..200 {
        if blocked.state == "import_blocked" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        blocked = state.store.grab(grab.id).await.unwrap().unwrap();
    }
    assert_eq!(blocked.state, "import_blocked", "{blocked:?}");
    assert!(blocked.failure_reason.as_deref().unwrap_or_default().contains("check the path maps"), "{blocked:?}");
    let blocklist = api(&state, "GET", "/api/v3/blocklist?page=1&pageSize=10", None).await.body;
    assert_eq!(blocklist["totalRecords"], 0, "not blocklisted: {blocklist}");
    assert_eq!(episode_status(&state, series, 105).await, "grabbed");
    assert_eq!(state.store.recent_grabs(5).await.unwrap().len(), 1, "nothing else grabbed");
    assert!(!sab.received_requests().await.unwrap().iter().any(|request| request.url.query().unwrap_or("").contains("name=delete")));
    let queue = api(&state, "GET", "/api/v3/queue?page=1&pageSize=10", None).await.body;
    assert_eq!(queue["records"][0]["trackedDownloadState"], "importBlocked", "{queue}");

    // The path works now: the next poll hands it off.
    video(&finished.join("Kaiju.Gakuen.S01E05.1080p.WEB.H264-VARYG.mkv"), 60);
    command(&state, json!({ "name": "ClientPoll" })).await;
    let mut placed = state.store.grab(grab.id).await.unwrap().unwrap();
    for _ in 0..200 {
        if placed.state == "placed" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        placed = state.store.grab(grab.id).await.unwrap().unwrap();
    }
    assert_eq!(placed.state, "placed", "{placed:?}");
    assert_eq!(searches().await, searched, "no search after the grab");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Anime Tosho, looked up by AniDB episode ID with no Prowlarr at all: a release whose title names no known show is
/// placed by its tags, and grabbing it fetches the `.torrent` from Anime Tosho without any credentials (falling back to
/// the magnet link when the file cannot be fetched).
#[tokio::test]
async fn anime_tosho_finds_and_grabs_by_anidb_id() {
    let dir = scratch("tosho");
    let state = state().await;
    let _series = seed(&state, &dir).await;
    let tosho = MockServer::start().await;
    let payload = dir.join("downloads/[NewGroup] Odd Title Nobody Knows - 05 [1080p].mkv");
    video(&payload, 1);
    let torrent = torrent_of(&payload);
    let entries = json!([
        { "id": 901, "title": "[NewGroup] Odd Title Nobody Knows - 05 [1080p]", "link": "https://animetosho.org/view/901",
          "timestamp": 1_797_366_638, "status": "complete", "torrent_url": format!("{}/storage/901.torrent", tosho.uri()),
          "magnet_uri": "magnet:?xt=urn:btih:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "nzb_url": format!("{}/nzb/901", tosho.uri()),
          "total_size": 1_400_000_000, "seeders": 40, "leechers": 1, "anidb_aid": 1, "anidb_eid": 105, "anidb_fid": null },
        { "id": 902, "title": "[OtherGroup] Kaiju Gakuen - 05 [1080p]", "link": "https://animetosho.org/view/902",
          "timestamp": 1_797_366_000, "status": "complete", "torrent_url": format!("{}/storage/gone.torrent", tosho.uri()),
          "magnet_uri": "magnet:?xt=urn:btih:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "total_size": 1_300_000_000, "seeders": 30,
          "anidb_aid": 1, "anidb_eid": 105 }
    ]);
    Mock::given(method("GET"))
        .and(path("/json"))
        .and(query_param("eids", "105"))
        .respond_with(ResponseTemplate::new(200).set_body_json(entries))
        .mount(&tosho)
        .await;
    Mock::given(method("GET"))
        .and(path("/storage/901.torrent"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(torrent))
        .mount(&tosho)
        .await;
    Mock::given(method("GET")).and(path("/storage/gone.torrent")).respond_with(ResponseTemplate::new(404)).mount(&tosho).await;

    // Off by default: without Prowlarr, nothing to search.
    assert_eq!(api(&state, "GET", "/api/v3/release?episodeId=105", None).await.status, 400);
    let saved =
        api(&state, "PUT", "/api/v3/settings/indexer", Some(json!({ "animeToshoEnabled": true, "animeToshoUrl": tosho.uri() }))).await;
    assert_eq!(saved.status, 200, "{}", saved.body);

    // Interactive searches only, unless turned on for automatic ones.
    let automatic = command(&state, json!({ "name": "EpisodeSearch", "episodeIds": [105] })).await;
    assert!(automatic.to_string().contains("No indexer is enabled for automatic search"), "{automatic}");
    assert!(!tosho.received_requests().await.unwrap().iter().any(|request| request.url.path() == "/json"), "Anime Tosho was not asked");

    let found = api(&state, "GET", "/api/v3/release?episodeId=105", None).await;
    assert_eq!(found.status, 200, "{}", found.body);
    let releases = found.body.as_array().unwrap();
    assert_eq!(releases.len(), 2, "torrents only by default: {}", found.body);
    let odd = releases.iter().find(|release| release["release"]["title"].as_str().unwrap().contains("Odd Title")).unwrap();
    assert_eq!(odd["release"]["indexer"], "Anime Tosho");
    assert_eq!(odd["release"]["indexerId"], -1);
    assert_eq!(odd["mappedEpisodeInfo"][0]["id"], 105, "{odd}");
    assert_eq!(odd["mappingConfidence"], 1.0);
    assert_eq!(odd["decision"]["approved"], true, "{odd}");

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
    add_client(&state, "QBittorrent", &qbit, json!({ "password": "pw" }), json!({ "username": "admin" })).await;

    let grabbed = api(&state, "POST", "/api/v3/release", Some(json!({ "guid": odd["guid"], "indexerId": -1 }))).await;
    assert_eq!(grabbed.status, 200, "{}", grabbed.body);
    let fetched = tosho.received_requests().await.unwrap();
    let file =
        fetched.iter().find(|request| request.url.path() == "/storage/901.torrent").expect("the torrent was fetched from Anime Tosho");
    assert!(!file.headers.contains_key("x-api-key"), "no credentials go to Anime Tosho");
    let added = qbit.received_requests().await.unwrap().into_iter().find(|request| request.url.path() == "/api/v2/torrents/add").unwrap();
    assert!(String::from_utf8_lossy(&added.body).contains("Odd Title Nobody Knows"), "the .torrent went to qBittorrent");

    // The torrent file is gone: the magnet link is used.
    let other = releases.iter().find(|release| release["release"]["title"].as_str().unwrap().contains("OtherGroup")).unwrap();
    let grabbed = api(&state, "POST", "/api/v3/release", Some(json!({ "guid": other["guid"], "indexerId": -1 }))).await;
    assert_eq!(grabbed.status, 200, "{}", grabbed.body);
    assert_eq!(grabbed.body["downloadClientId"], "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
    let _ = std::fs::remove_dir_all(&dir);
}

// ── Against a real qBittorrent ──────────────────────────────────────────────

/// A trackerless single-file torrent of `file` (bencoded by hand: info's keys in sorted order).
fn torrent_of(file: &Path) -> Vec<u8> {
    use sha1::{Digest, Sha1};
    fn bytes(out: &mut Vec<u8>, value: &[u8]) {
        out.extend(format!("{}:", value.len()).bytes());
        out.extend(value);
    }
    let data = std::fs::read(file).unwrap();
    let piece = 4 * 1024 * 1024;
    let pieces: Vec<u8> = data.chunks(piece).flat_map(|chunk| Sha1::digest(chunk).to_vec()).collect();
    let mut out = b"d4:infod".to_vec();
    bytes(&mut out, b"length");
    out.extend(format!("i{}e", data.len()).bytes());
    bytes(&mut out, b"name");
    bytes(&mut out, file.file_name().unwrap().to_string_lossy().as_bytes());
    bytes(&mut out, b"piece length");
    out.extend(format!("i{piece}e").bytes());
    bytes(&mut out, b"pieces");
    bytes(&mut out, &pieces);
    bytes(&mut out, b"private");
    out.extend(b"i1eee");
    out
}

/// The bible's torrent hand-off against a real qBittorrent (`SONOKO_LIVE_QBIT_*`, see `scripts/live-clients.sh`): the
/// search grabs a torrent whose file is already in qBittorrent's save path, qBittorrent checks it and seeds, and the
/// hand-off hardlinks it into the Shoko drop source while it keeps seeding.
#[tokio::test]
async fn a_live_qbittorrent_grab_reaches_shoko_and_seeds() {
    // One after the other: both use the same category.
    live_grab("hardlink").await;
    live_grab("moveAndSeed").await;
}

async fn live_grab(transfer: &str) {
    let (Ok(url), Ok(user), Ok(pass)) =
        (std::env::var("SONOKO_LIVE_QBIT_URL"), std::env::var("SONOKO_LIVE_QBIT_USER"), std::env::var("SONOKO_LIVE_QBIT_PASS"))
    else {
        eprintln!("skipped: SONOKO_LIVE_QBIT_URL is not set");
        return;
    };
    let base = url::Url::parse(&format!("{}/", url.trim_end_matches('/'))).unwrap();
    let category = "sonoko-e2e";
    // Set-up the adapter does not do: the category, and where qBittorrent saves.
    let http = reqwest::Client::new();
    let login = http.post(base.join("api/v2/auth/login").unwrap()).form(&[("username", &user), ("password", &pass)]).send().await.unwrap();
    let cookie = login
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .find_map(|value| value.split(';').next().filter(|pair| pair.contains("SID")).map(str::to_string))
        .unwrap_or_default();
    let call = |route: &str| http.post(base.join(route).unwrap()).header("cookie", &cookie);
    call("api/v2/torrents/createCategory").form(&[("category", category), ("savePath", "")]).send().await.unwrap();
    let save = http.get(base.join("api/v2/app/defaultSavePath").unwrap()).header("cookie", &cookie).send().await.unwrap();
    let save = PathBuf::from(save.text().await.unwrap().trim());

    let dir = scratch(&format!("live-qbit-{transfer}"));
    let state = state().await;
    let series = seed(&state, &dir).await;
    // Hardlinks need one file system: the drop source goes next to qBittorrent's downloads.
    let drop = save.join(format!("sonoko-drop-{transfer}-{}", std::process::id()));
    std::fs::create_dir_all(&drop).unwrap();
    let mut tx = state.store.begin().await.unwrap();
    let folder = FolderRow { id: 1, name: "Drop".into(), path: drop.display().to_string(), drop_source: true, drop_destination: false };
    sonoko_store::replace_folders(&mut tx, &[folder]).await.unwrap();
    tx.commit().await.unwrap();

    let title = format!("[Grp] Kaiju Gakuen - 07 (1080p) {transfer} {}", std::process::id());
    let file = save.join(format!("{title}.mkv"));
    let _ = std::fs::remove_file(&file);
    video(&file, 60);
    let torrent = torrent_of(&file);
    let prowlarr = MockServer::start().await;
    let release = json!([{ "guid": "live-7", "ageMinutes": 30.0, "size": 1_400_000_000_i64, "indexerId": 2, "indexer": "Example Torrents",
        "title": title, "downloadUrl": format!("{}/live/download", prowlarr.uri()), "seeders": 50, "leechers": 1, "protocol": "torrent",
        "categories": [{ "id": 5070 }] }]);
    for (route, body) in [
        ("/api/v1/system/status", fixture("prowlarr-v1/system-status.json")),
        ("/api/v1/indexer", fixture("prowlarr-v1/indexer.json")),
        ("/api/v1/indexerstatus", "[]".to_string()),
        ("/api/v1/search", release.to_string()),
    ] {
        Mock::given(method("GET"))
            .and(path(route))
            .respond_with(ResponseTemplate::new(200).set_body_raw(body, "application/json"))
            .mount(&prowlarr)
            .await;
    }
    Mock::given(method("GET"))
        .and(path("/live/download"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(torrent))
        .mount(&prowlarr)
        .await;
    assert_eq!(api(&state, "PUT", "/api/v3/config/prowlarr", Some(json!({ "url": prowlarr.uri(), "apiKey": "pk" }))).await.status, 200);
    let client = DownloadClientRow {
        id: 0,
        name: "qBittorrent".into(),
        implementation: "QBittorrent".into(),
        enable: true,
        priority: 1,
        remove_completed_downloads: true,
        remove_failed_downloads: true,
        settings_json: json!({ "host": base.host_str().unwrap(), "port": base.port().unwrap(), "useSsl": false, "urlBase": "",
            "username": user, "tvCategory": category, "contentLayout": 1 })
        .to_string(),
        secrets_enc: Some(state.secrets.seal(&json!({ "password": pass }).to_string())),
        tags_json: "[]".into(),
    };
    state.store.save_download_client(&client).await.unwrap().unwrap();
    let chosen = api(&state, "PUT", "/api/v3/settings/handoff", Some(json!({ "torrentTransfer": transfer }))).await;
    if chosen.status == 400 && chosen.body.to_string().contains("qBittorrent 5.0 or later") {
        eprintln!("skipped {transfer}: {}", chosen.body);
        return;
    }
    assert_eq!(chosen.status, 200, "{}", chosen.body);

    let done = command(&state, json!({ "name": "EpisodeSearch", "episodeIds": [107] })).await;
    assert!(done["message"].as_str().unwrap().contains("grabbed"), "{done}");
    let grab = state.store.recent_grabs(1).await.unwrap().remove(0);
    let mut placed = None;
    for _ in 0..60 {
        command(&state, json!({ "name": "ClientPoll" })).await;
        settle(&state).await;
        let now = state.store.grab(grab.id).await.unwrap().unwrap();
        assert_ne!(now.state, "failed", "{now:?}");
        if now.state == "placed" {
            placed = Some(now);
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    let placed = placed.expect("the grab was not placed");
    assert!(placed.seeding, "{placed:?}");
    let link = PathBuf::from(&placed.placed_paths[0]);
    assert!(link.starts_with(&drop) && link.file_name().unwrap().to_string_lossy().ends_with(".mkv"), "{link:?}");
    assert_eq!(link.parent().unwrap().file_name().unwrap().to_string_lossy(), format!("{} {title}", grab.id), "no .mkv on the folder");
    use std::os::unix::fs::MetadataExt;
    if transfer == "hardlink" {
        assert_eq!(std::fs::metadata(&link).unwrap().ino(), std::fs::metadata(&file).unwrap().ino(), "hardlinked, not copied or moved");
    } else {
        assert!(!file.exists() && link.is_file() && placed.seeds_in_place, "moved by qBittorrent: {placed:?}");
        let items =
            http.get(base.join("api/v2/torrents/info?category=sonoko-e2e").unwrap()).header("cookie", &cookie).send().await.unwrap();
        let items: Value = items.json().await.unwrap();
        let item = items.as_array().unwrap().iter().find(|item| item["hash"].as_str() == placed.info_hash.as_deref()).unwrap();
        assert_eq!(item["content_path"].as_str(), link.to_str());
        assert!(matches!(item["state"].as_str(), Some("uploading" | "stalledUP" | "queuedUP" | "forcedUP")), "seeding there: {item}");
    }
    assert_eq!(episode_status(&state, series, 107).await, "grabbed");

    call("api/v2/torrents/delete")
        .form(&[("hashes", placed.info_hash.clone().unwrap()), ("deleteFiles", "true".into())])
        .send()
        .await
        .unwrap();
    let _ = std::fs::remove_dir_all(&drop);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Layer three of the audio rule: a verified file whose audio tracks (from Shoko's media info) lack what its franchise
/// wants is flagged, never removed: a "wrong audio" history event and a health warning while the file stays in Shoko.
/// With no media info yet, it is checked again on later polls.
#[tokio::test]
async fn a_verified_file_without_the_wanted_audio_is_flagged() {
    let dir = scratch("audio");
    let state = state().await;
    let series = seed(&state, &dir).await;
    api(&state, "PUT", &format!("/api/v3/series/{series}"), Some(json!({ "audioLanguage": "english" }))).await;
    let shoko = MockServer::start().await;
    let media = |audio: Value| json!({ "ID": 77, "MediaInfo": { "Audio": audio } });
    let japanese_only = Mock::given(method("GET"))
        .and(path("/api/v3/File/77"))
        .and(query_param("include", "MediaInfo"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "ID": 77, "MediaInfo": null })))
        .mount_as_scoped(&shoko)
        .await;
    let saved = api(&state, "PUT", "/api/v3/config/shoko", Some(json!({ "url": shoko.uri(), "apiKey": "shoko-key" }))).await;
    assert_eq!(saved.status, 200, "{}", saved.body);

    // A grab Shoko verified, its file in the mirror.
    let mut tx = state.store.begin().await.unwrap();
    let file = FileRow {
        shoko_file_id: 77,
        size: 1000,
        release_group: None,
        group: None,
        crc32: None,
        ed2k: None,
        original_filename: None,
        version: Some(1),
        locations: vec![LocationRow { location_id: 77, managed_folder_id: 1, relative_path: "a.mkv".into(), path: "/drop/a.mkv".into() }],
        episodes: vec![FileEpisodeRow { eid: 105, aid: 1, percent: 100, shoko_episode_id: Some(5) }],
    };
    sonoko_store::upsert_file(&mut tx, &file).await.unwrap();
    tx.commit().await.unwrap();
    let grab = sonoko_store::GrabRow {
        franchise_id: Some(series),
        eids: vec![105],
        release_title: "[Group] Kaiju Gakuen - 05 [Dual Audio] (1080p)".into(),
        protocol: "torrent".into(),
        client_id: 1,
        trigger: "manual".into(),
        ..sonoko_store::GrabRow::default()
    };
    let id = state.store.insert_grab(&grab).await.unwrap();
    state.store.set_grab_shoko_files(id, &[77]).await.unwrap();
    state.store.set_grab_state(id, "verified", None).await.unwrap();

    // No media info yet: unknown, nothing flagged.
    command(&state, json!({ "name": "ClientPoll" })).await;
    let checked = state.store.grab(id).await.unwrap().unwrap();
    assert_eq!(checked.audio_check.as_deref(), Some("unknown"), "{checked:?}");
    drop(japanese_only);

    // Shoko has read it: a Japanese track only. Flagged on the next poll, with the tracks.
    Mock::given(method("GET"))
        .and(path("/api/v3/File/77"))
        .and(query_param("include", "MediaInfo"))
        .respond_with(ResponseTemplate::new(200).set_body_json(media(json!([{ "LanguageCode": "jpn", "Language": "Japanese" }]))))
        .mount(&shoko)
        .await;
    command(&state, json!({ "name": "ClientPoll" })).await;
    let checked = state.store.grab(id).await.unwrap().unwrap();
    assert_eq!((checked.audio_check.as_deref(), checked.audio_tracks.clone()), (Some("wrong"), vec!["japanese".to_string()]));
    let history = api(&state, "GET", "/api/v3/history?page=1&pageSize=20", None).await.body;
    assert!(history.to_string().contains("wrongAudio"), "{history}");
    let health = api(&state, "GET", "/api/v3/health", None).await.body;
    let warning = health.as_array().unwrap().iter().find(|check| check["source"] == "AudioLanguage").expect("a warning").clone();
    assert!(warning["message"].as_str().unwrap().contains("a.mkv"), "{warning}");
    assert!(warning["message"].as_str().unwrap().contains("Activity > Wrong Audio"), "{warning}");
    assert!(!shoko.received_requests().await.unwrap().iter().any(|request| request.method.as_str() == "DELETE"));

    // The file leaves Shoko (replaced by hand): the warning goes.
    let mut tx = state.store.begin().await.unwrap();
    sonoko_store::delete_file(&mut tx, 77).await.unwrap();
    tx.commit().await.unwrap();
    command(&state, json!({ "name": "ClientPoll" })).await;
    let health = api(&state, "GET", "/api/v3/health", None).await.body;
    assert!(!health.to_string().contains("AudioLanguage"), "{health}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A library file in the mirror at `path` (as Shoko sees it), holding the episodes.
async fn library_file(state: &AppState, id: i64, path: &Path, eids: &[i64]) {
    video(path, 1);
    let mut tx = state.store.begin().await.unwrap();
    let file = FileRow {
        shoko_file_id: id,
        size: 1024 * 1024,
        release_group: None,
        group: None,
        crc32: None,
        ed2k: None,
        original_filename: None,
        version: Some(1),
        locations: vec![LocationRow {
            location_id: id,
            managed_folder_id: 1,
            relative_path: path.file_name().unwrap().to_string_lossy().into(),
            path: path.display().to_string(),
        }],
        episodes: eids.iter().map(|eid| FileEpisodeRow { eid: *eid, aid: eid / 100, percent: 100, shoko_episode_id: Some(*eid) }).collect(),
    };
    sonoko_store::upsert_file(&mut tx, &file).await.unwrap();
    tx.commit().await.unwrap();
}

async fn set_handoff(state: &AppState, changes: Value) {
    let mut section = api(state, "GET", "/api/v3/settings/handoff", None).await.body;
    for (key, value) in changes.as_object().unwrap() {
        section[key] = value.clone();
    }
    let saved = api(state, "PUT", "/api/v3/settings/handoff", Some(section)).await;
    assert_eq!(saved.status, 200, "{}", saved.body);
}

/// Activity > Wrong Audio: the Check Library Files task reads the audio of every file in a franchise with an audio
/// rule (not only Sonoko's downloads); files without the wanted audio are listed, can be kept, and move into the
/// wrong-audio folder (by hand, or by the task when told to), with Shoko forgetting them but never deleting them.
#[tokio::test]
async fn files_without_the_wanted_audio_are_listed_and_moved_out_for_checking() {
    let dir = scratch("wrongaudio");
    let state = state().await;
    let series = seed(&state, &dir).await;
    api(&state, "PUT", &format!("/api/v3/series/{series}"), Some(json!({ "audioLanguage": "english" }))).await;
    let library = dir.join("library");
    // 81: Japanese only. 82: English with a region, as MediaInfo writes it. 83: no media info yet.
    library_file(&state, 81, &library.join("[A] Kaiju Gakuen - 01.mkv"), &[101]).await;
    library_file(&state, 82, &library.join("[B] Kaiju Gakuen - 02 [Dual Audio].mkv"), &[102]).await;
    library_file(&state, 83, &library.join("[C] Kaiju Gakuen - 03.mkv"), &[103]).await;
    library_file(&state, 84, &library.join("[D] Kaiju Gakuen - 04.mkv"), &[104]).await;
    // 88: the opening (an AniDB credit), Japanese only: exempt by default.
    let mut tx = state.store.begin().await.unwrap();
    let opening =
        EpisodeRow { eid: 150, aid: 1, ep_type: 3, ep_number: 1, title_en: Some("Opening".into()), title_romaji: None, air_date: None };
    sonoko_store::upsert_episode(&mut tx, &opening).await.unwrap();
    tx.commit().await.unwrap();
    library_file(&state, 88, &library.join("[A] Kaiju Gakuen - OP1.mkv"), &[150]).await;
    let shoko = MockServer::start().await;
    for (id, audio) in [
        (81, json!({ "Audio": [{ "LanguageCode": "ja-JP", "Language": "Japanese" }] })),
        (82, json!({ "Audio": [{ "LanguageCode": "en-US", "Language": "None" }, { "LanguageCode": "ja-JP", "Language": "Japanese" }] })),
        (83, Value::Null),
        (84, json!({ "Audio": [{ "LanguageCode": "jpn", "Language": "Japanese" }] })),
        (88, json!({ "Audio": [{ "LanguageCode": "jpn", "Language": "Japanese" }] })),
    ] {
        Mock::given(method("GET"))
            .and(path(format!("/api/v3/File/{id}")))
            .and(query_param("include", "MediaInfo"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "ID": id, "MediaInfo": audio })))
            .mount(&shoko)
            .await;
    }
    Mock::given(method("DELETE")).and(path("/api/v3/File/Location/81")).respond_with(ResponseTemplate::new(200)).mount(&shoko).await;
    Mock::given(method("DELETE")).and(path("/api/v3/File/Location/84")).respond_with(ResponseTemplate::new(200)).mount(&shoko).await;
    Mock::given(method("DELETE")).and(path("/api/v3/File/Location/88")).respond_with(ResponseTemplate::new(200)).mount(&shoko).await;
    api(&state, "PUT", "/api/v3/config/shoko", Some(json!({ "url": shoko.uri(), "apiKey": "shoko-key" }))).await;

    let done = command(&state, json!({ "name": "CheckLibraryFiles" })).await;
    assert!(done["message"].as_str().unwrap().starts_with("Read the audio of 3 file(s)"), "{done}");
    let listed = api(&state, "GET", "/api/v3/wrongaudio", None).await.body;
    let files: Vec<i64> = listed.as_array().unwrap().iter().map(|row| row["shokoFileId"].as_i64().unwrap()).collect();
    assert_eq!(files, [81, 84], "{listed}");
    assert_eq!(listed[0]["audioTracks"], json!(["japanese"]));
    assert_eq!(listed[0]["wanted"], "english");
    assert_eq!(listed[0]["seriesTitle"], "Kaiju Gakuen");
    let health = api(&state, "GET", "/api/v3/health", None).await.body;
    assert!(health.to_string().contains("2 file(s) lack the audio"), "{health}");

    // Kept: off the list; and back.
    api(&state, "PUT", "/api/v3/wrongaudio/84", Some(json!({ "kept": true }))).await;
    assert_eq!(api(&state, "GET", "/api/v3/wrongaudio", None).await.body.as_array().unwrap().len(), 1);
    api(&state, "PUT", "/api/v3/wrongaudio/84", Some(json!({ "kept": false }))).await;

    // Moving needs the folder, and the folder must exist; Move All says so too.
    let refused = command(&state, json!({ "name": "MoveWrongAudio" })).await;
    assert_eq!(refused["status"], "failed", "{refused}");
    assert!(refused["message"].as_str().unwrap().contains("Wrong Audio Folder"), "{refused}");
    let refused = api(&state, "POST", "/api/v3/wrongaudio/location/81/move", None).await;
    assert_eq!(refused.status, 400);
    assert!(refused.body["message"].as_str().unwrap().contains("Wrong Audio Folder"), "{}", refused.body);
    let quarantine = dir.join("wronglanguage");
    set_handoff(&state, json!({ "wrongAudioFolder": quarantine.display().to_string() })).await;
    let refused = api(&state, "POST", "/api/v3/wrongaudio/location/81/move", None).await;
    assert!(refused.body["message"].as_str().unwrap().contains("does not exist"), "{}", refused.body);
    std::fs::create_dir_all(&quarantine).unwrap();

    let moved = api(&state, "POST", "/api/v3/wrongaudio/location/81/move", None).await;
    assert_eq!(moved.status, 200, "{}", moved.body);
    let target = quarantine.join("Kaiju Gakuen").join("[A] Kaiju Gakuen - 01.mkv");
    assert_eq!(moved.body["path"], target.display().to_string());
    assert!(target.is_file() && !library.join("[A] Kaiju Gakuen - 01.mkv").exists());
    let forgot =
        shoko.received_requests().await.unwrap().into_iter().find(|request| request.method.as_str() == "DELETE").expect("Shoko asked");
    assert_eq!(forgot.url.path(), "/api/v3/File/Location/81");
    assert!(forgot.url.query().unwrap().contains("deleteFile=false"), "{:?}", forgot.url);
    let history = api(&state, "GET", "/api/v3/history?page=1&pageSize=20", None).await.body;
    assert!(history.to_string().contains("fileMoved"), "{history}");

    // Move All: everything left on the list.
    let done = command(&state, json!({ "name": "MoveWrongAudio" })).await;
    assert_eq!((done["status"].as_str(), done["message"].as_str()), (Some("completed"), Some("Moved 1 wrong-audio file(s)")), "{done}");
    assert!(quarantine.join("Kaiju Gakuen").join("[D] Kaiju Gakuen - 04.mkv").is_file());
    let done = command(&state, json!({ "name": "MoveWrongAudio" })).await;
    assert_eq!(done["message"], "Nothing to move", "{done}");

    // Told to, the task moves what it finds by itself.
    library_file(&state, 87, &library.join("[E] Kaiju Gakuen - 07.mkv"), &[107]).await;
    Mock::given(method("GET"))
        .and(path("/api/v3/File/87"))
        .and(query_param("include", "MediaInfo"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "ID": 87, "MediaInfo": { "Audio": [{ "LanguageCode": "jpn" }] } })))
        .mount(&shoko)
        .await;
    Mock::given(method("DELETE")).and(path("/api/v3/File/Location/87")).respond_with(ResponseTemplate::new(200)).mount(&shoko).await;
    set_handoff(&state, json!({ "moveWrongAudio": true })).await;
    let done = command(&state, json!({ "name": "CheckLibraryFiles" })).await;
    assert!(done["message"].as_str().unwrap().contains("moved 1 wrong-audio file(s)"), "{done}");
    assert!(quarantine.join("Kaiju Gakuen").join("[E] Kaiju Gakuen - 07.mkv").is_file());
    assert_eq!(api(&state, "GET", "/api/v3/wrongaudio", None).await.body, json!([]));
    let health = api(&state, "GET", "/api/v3/health", None).await.body;
    assert!(!health.to_string().contains("AudioLanguage"), "{health}");
    assert!(library.join("[A] Kaiju Gakuen - OP1.mkv").is_file(), "the opening is exempt, so it stayed");

    // Checking every file: the opening is read, and moves like any other.
    let mut section = api(&state, "GET", "/api/v3/settings/indexer", None).await.body;
    section["audioCheckScope"] = json!("all");
    assert_eq!(api(&state, "PUT", "/api/v3/settings/indexer", Some(section)).await.status, 200);
    let done = command(&state, json!({ "name": "CheckLibraryFiles" })).await;
    let message = done["message"].as_str().unwrap();
    assert!(message.starts_with("Read the audio of 1 file(s)") && message.contains("moved 1 wrong-audio file(s)"), "{done}");
    assert!(quarantine.join("Kaiju Gakuen").join("[A] Kaiju Gakuen - OP1.mkv").is_file());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Duplicates move into the duplicates folder by hand, or by the task, which keeps the best file of each episode and
/// never moves a file that is the only one of some episode.
#[tokio::test]
async fn duplicates_move_out_keeping_the_best_and_every_episode() {
    let dir = scratch("duplicatesmove");
    let state = state().await;
    seed(&state, &dir).await;
    let library = dir.join("library");
    // Episode 105 in three files: 1080p (best), 720p, and a 480p batch that alone holds episode 106.
    library_file(&state, 91, &library.join("[A] Kaiju Gakuen - 05 (1080p).mkv"), &[105]).await;
    library_file(&state, 92, &library.join("[B] Kaiju Gakuen - 05 (720p).mkv"), &[105]).await;
    library_file(&state, 93, &library.join("[C] Kaiju Gakuen - 05-06 (480p).mkv"), &[105, 106]).await;
    let shoko = MockServer::start().await;
    Mock::given(method("DELETE")).respond_with(ResponseTemplate::new(200)).mount(&shoko).await;
    Mock::given(method("GET")).respond_with(ResponseTemplate::new(404)).mount(&shoko).await;
    api(&state, "PUT", "/api/v3/config/shoko", Some(json!({ "url": shoko.uri(), "apiKey": "shoko-key" }))).await;
    let quarantine = dir.join("duplicates");
    std::fs::create_dir_all(&quarantine).unwrap();
    set_handoff(&state, json!({ "duplicatesFolder": quarantine.display().to_string() })).await;

    // Move All moves what "keep best" would, and nothing else.
    let done = command(&state, json!({ "name": "MoveDuplicates" })).await;
    assert_eq!((done["status"].as_str(), done["message"].as_str()), (Some("completed"), Some("Moved 1 duplicate file(s)")), "{done}");
    assert!(quarantine.join("Kaiju Gakuen").join("[B] Kaiju Gakuen - 05 (720p).mkv").is_file());
    assert!(library.join("[A] Kaiju Gakuen - 05 (1080p).mkv").is_file() && library.join("[C] Kaiju Gakuen - 05-06 (480p).mkv").is_file());

    // The task does the same when told to; nothing is left for it here.
    set_handoff(&state, json!({ "moveDuplicates": true })).await;
    let done = command(&state, json!({ "name": "CheckLibraryFiles" })).await;
    assert!(done["message"].as_str().unwrap().contains("moved 0 duplicate file(s)"), "{done}");
    library_file(&state, 94, &library.join("[D] Kaiju Gakuen - 05 (720p).mkv"), &[105]).await;
    let done = command(&state, json!({ "name": "CheckLibraryFiles" })).await;
    assert!(done["message"].as_str().unwrap().contains("moved 1 duplicate file(s)"), "{done}");
    assert!(quarantine.join("Kaiju Gakuen").join("[D] Kaiju Gakuen - 05 (720p).mkv").is_file());

    // By hand, any duplicate can go.
    let moved = api(&state, "POST", "/api/v3/duplicates/location/93/move", None).await;
    assert_eq!(moved.status, 200, "{}", moved.body);
    assert!(quarantine.join("Kaiju Gakuen").join("[C] Kaiju Gakuen - 05-06 (480p).mkv").is_file());
    assert_eq!(api(&state, "GET", "/api/v3/duplicates", None).await.body, json!([]));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The same file in two folders: listed, and Move All leaves the one in the folder that holds the most. The task leaves both.
#[tokio::test]
async fn identical_copies_are_listed_and_moved_by_hand_only() {
    let dir = scratch("copies");
    let state = state().await;
    seed(&state, &dir).await;
    let library = dir.join("library");
    let (show, season) = (library.join("Kaiju Gakuen"), library.join("Kaiju Gakuen/Season 1"));
    library_file(&state, 90, &season.join("[A] Kaiju Gakuen - 04 (1080p).mkv"), &[104]).await;
    for (id, name, eid) in [(91, "[A] Kaiju Gakuen - 05 (1080p).mkv", 105), (92, "[A] Kaiju Gakuen - 06 (1080p).mkv", 106)] {
        library_file(&state, id, &show.join(name), &[eid]).await;
        video(&season.join(name), 1);
        sqlx::query(
            "INSERT INTO local_file (shoko_file_id, shoko_location_id, managed_folder_id, relative_path, path, size, synced_at)
             VALUES (?, ?, 1, '', ?, 1048576, '')",
        )
        .bind(id)
        .bind(id + 100)
        .bind(season.join(name).display().to_string())
        .execute(state.store.pool())
        .await
        .unwrap();
    }
    let shoko = MockServer::start().await;
    Mock::given(method("DELETE")).respond_with(ResponseTemplate::new(200)).mount(&shoko).await;
    Mock::given(method("GET")).respond_with(ResponseTemplate::new(404)).mount(&shoko).await;
    api(&state, "PUT", "/api/v3/config/shoko", Some(json!({ "url": shoko.uri(), "apiKey": "shoko-key" }))).await;
    let quarantine = dir.join("duplicates");
    std::fs::create_dir_all(&quarantine).unwrap();
    set_handoff(&state, json!({ "duplicatesFolder": quarantine.display().to_string(), "moveDuplicates": true })).await;

    let listed = api(&state, "GET", "/api/v3/duplicates", None).await.body;
    assert_eq!(listed.as_array().unwrap().len(), 2, "{listed}");
    let files = &listed[0]["files"];
    assert_eq!((files[0]["locationId"].as_i64(), files[0]["keep"].as_bool()), (Some(191), Some(true)), "{files}");
    assert_eq!((files[1]["locationId"].as_i64(), files[1]["copy"].as_bool()), (Some(91), Some(true)), "{files}");

    let task = command(&state, json!({ "name": "CheckLibraryFiles" })).await;
    assert!(task["message"].as_str().unwrap().contains("moved 0 duplicate file(s)"), "{task}");
    assert!(show.join("[A] Kaiju Gakuen - 05 (1080p).mkv").is_file());

    let done = command(&state, json!({ "name": "MoveDuplicates" })).await;
    assert_eq!(done["message"], "Moved 2 identical copies", "{done}");
    for name in ["[A] Kaiju Gakuen - 05 (1080p).mkv", "[A] Kaiju Gakuen - 06 (1080p).mkv"] {
        assert!(season.join(name).is_file() && !show.join(name).exists());
        assert!(quarantine.join("Kaiju Gakuen").join(name).is_file());
    }
    assert_eq!(api(&state, "GET", "/api/v3/duplicates", None).await.body, json!([]));
    assert_eq!(command(&state, json!({ "name": "MoveDuplicates" })).await["message"], "Nothing to move");
    let _ = std::fs::remove_dir_all(&dir);
}

/// In hardlink mode, a library file that is a hardlink of a torrent still in its client is not moved: Shoko removes
/// the library link, and the client keeps its copy. Once none of the torrent's files is left in Shoko, its download
/// shows in Activity as orphaned.
#[tokio::test]
async fn hardlinked_files_are_unlinked_not_moved_and_their_download_is_orphaned() {
    let dir = scratch("hardlinkclean");
    let state = state().await;
    let series = seed(&state, &dir).await;
    api(&state, "PUT", &format!("/api/v3/series/{series}"), Some(json!({ "audioLanguage": "english" }))).await;
    let (downloads, library) = (dir.join("downloads/Kaiju Batch"), dir.join("library"));
    for (id, eid) in [(85, 105), (86, 106)] {
        let name = format!("[J] Kaiju Gakuen - {:02}.mkv", eid - 100);
        library_file(&state, id, &library.join(&name), &[eid]).await;
        std::fs::create_dir_all(&downloads).unwrap();
        std::fs::hard_link(library.join(&name), downloads.join(&name)).unwrap();
    }
    let grab = sonoko_store::GrabRow {
        franchise_id: Some(series),
        eids: vec![105, 106],
        release_title: "[J] Kaiju Gakuen - 05-06 (1080p)".into(),
        protocol: "torrent".into(),
        client_id: 1,
        client_item_id: Some("abc123".into()),
        trigger: "manual".into(),
        ..sonoko_store::GrabRow::default()
    };
    let id = state.store.insert_grab(&grab).await.unwrap();
    state.store.set_grab_shoko_files(id, &[85, 86]).await.unwrap();
    state.store.set_grab_state(id, "verified", None).await.unwrap();
    let shoko = MockServer::start().await;
    Mock::given(method("DELETE")).respond_with(ResponseTemplate::new(200)).mount(&shoko).await;
    api(&state, "PUT", "/api/v3/config/shoko", Some(json!({ "url": shoko.uri(), "apiKey": "shoko-key" }))).await;
    // No wrong-audio folder is needed to remove a link.

    let first = api(&state, "POST", "/api/v3/wrongaudio/location/85/move", None).await;
    assert_eq!(first.status, 200, "{}", first.body);
    assert_eq!(first.body, json!({ "moved": false, "unlinked": true, "orphaned": false }));
    let deleted = shoko.received_requests().await.unwrap().into_iter().find(|request| request.method.as_str() == "DELETE").unwrap();
    assert_eq!(deleted.url.path(), "/api/v3/File/Location/85");
    assert!(deleted.url.query().unwrap().contains("deleteFile=true"), "{:?}", deleted.url);
    assert!(downloads.join("[J] Kaiju Gakuen - 05.mkv").is_file(), "the client's copy stays");
    assert_eq!(state.store.grab(id).await.unwrap().unwrap().state, "verified", "one of its files is still in Shoko");

    let last = api(&state, "POST", "/api/v3/wrongaudio/location/86/move", None).await;
    assert_eq!(last.body, json!({ "moved": false, "unlinked": true, "orphaned": true }));
    assert_eq!(state.store.grab(id).await.unwrap().unwrap().state, "orphaned_language");
    let queue = api(&state, "GET", "/api/v3/queue?page=1&pageSize=20", None).await.body;
    let row = queue["records"].as_array().unwrap().iter().find(|record| record["id"] == id).expect("in the queue").clone();
    assert_eq!((row["trackedDownloadState"].as_str(), row["trackedDownloadStatus"].as_str()), (Some("orphanedLanguage"), Some("warning")));
    assert!(row["statusMessages"].to_string().contains("Only the download client has a copy"), "{row}");
    let history = api(&state, "GET", "/api/v3/history?page=1&pageSize=20", None).await.body;
    assert!(history.to_string().contains("hardlinkRemoved"), "{history}");

    // Gone from the client: gone from the queue.
    state.store.set_grab_client_removed(id).await.unwrap();
    let queue = api(&state, "GET", "/api/v3/queue?page=1&pageSize=20", None).await.body;
    assert!(!queue["records"].as_array().unwrap().iter().any(|record| record["id"] == id), "{queue}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A torrent RSS feed (Settings > Indexers > Torrent RSS Feeds): RSS sync grabs its release for an airing episode,
/// qBittorrent gets the feed's seed ratio and the client's seed time, and with Seed, then move the torrent stays in
/// the client while it seeds and moves to Shoko once qBittorrent stops it.
#[tokio::test]
async fn a_torrent_feed_grab_seeds_to_its_limits_then_moves() {
    let dir = scratch("feed");
    let state = state().await;
    seed(&state, &dir).await;
    for (section, body) in [("indexer", json!({ "enableRss": true })), ("handoff", json!({ "torrentTransfer": "seedThenMove" }))] {
        let saved = api(&state, "PUT", &format!("/api/v3/settings/{section}"), Some(body)).await;
        assert_eq!(saved.status, 200, "{}", saved.body);
    }
    // The finished download, and its .torrent on the feed.
    let finished = dir.join("downloads/[SubsPlease] Kaiju Gakuen - 11 (1080p).mkv");
    video(&finished, 50);
    let torrent = torrent_of(&finished);
    let feed = MockServer::start().await;
    let published = (jiff::Timestamp::now() - jiff::SignedDuration::from_hours(3)).strftime("%a, %d %b %Y %H:%M:%S +0000").to_string();
    let rss = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><rss xmlns:nyaa="https://nyaa.si/xmlns/nyaa" version="2.0"><channel><title>Feed</title>
        <item><title>[SubsPlease] Kaiju Gakuen - 11 (1080p).mkv</title><link>{base}/download/1.torrent</link>
        <guid isPermaLink="true">{base}/view/1</guid><pubDate>{published}</pubDate><nyaa:seeders>40</nyaa:seeders>
        <nyaa:size>1.3 GiB</nyaa:size></item>
        <item><title>[SubsPlease] Some Other Show - 03 (1080p) [00000000].mkv</title><link>{base}/download/2.torrent</link>
        <guid isPermaLink="true">{base}/view/2</guid><pubDate>{published}</pubDate><nyaa:size>1.3 GiB</nyaa:size></item>
        </channel></rss>"#,
        base = feed.uri()
    );
    Mock::given(method("GET"))
        .and(path("/rss"))
        .and(query_param("passkey", "secret"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(rss, "application/rss+xml"))
        .mount(&feed)
        .await;
    Mock::given(method("GET"))
        .and(path("/download/1.torrent"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(torrent, "application/x-bittorrent"))
        .mount(&feed)
        .await;

    // The feed's address is sealed and never read back.
    let address = format!("{}/rss?passkey=secret", feed.uri());
    let added =
        api(&state, "POST", "/api/v3/torrentfeed", Some(json!({ "name": "Nyaa", "url": address, "priority": 5, "seedRatio": 2.0 }))).await;
    assert_eq!(added.status, 201, "{}", added.body);
    let id = added.body["id"].as_i64().unwrap();
    let listed = api(&state, "GET", "/api/v3/torrentfeed", None).await.body;
    assert_eq!(listed[0]["url"], "********");
    assert!(listed[0]["urlHint"].as_str().unwrap().ends_with("/rss?…"), "{listed}");
    assert!(!listed.to_string().contains("secret"));
    let stored = state.store.torrent_feed(id).await.unwrap().unwrap();
    assert!(!stored.url_enc.contains("secret"));
    let tested = api(&state, "POST", "/api/v3/torrentfeed/test", Some(json!({ "id": id, "name": "Nyaa", "url": "********" }))).await;
    assert_eq!((tested.status.as_u16(), tested.body["count"].as_i64()), (200, Some(2)), "{}", tested.body);
    let refused = api(&state, "POST", "/api/v3/torrentfeed", Some(json!({ "name": "Local", "url": "file:///etc/passwd" }))).await;
    assert_eq!(refused.status, 400);

    let qbit = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v2/auth/login"))
        .respond_with(ResponseTemplate::new(200).insert_header("set-cookie", "SID=s; path=/").set_body_string("Ok."))
        .mount(&qbit)
        .await;
    for route in ["/api/v2/torrents/add", "/api/v2/torrents/delete"] {
        Mock::given(method("POST")).and(path(route)).respond_with(ResponseTemplate::new(200).set_body_string("Ok.")).mount(&qbit).await;
    }
    add_client(
        &state,
        "QBittorrent",
        &qbit,
        json!({ "password": "pw" }),
        json!({ "username": "admin", "seedRatio": "1.0", "seedTime": 720 }),
    )
    .await;

    // The last episode has not aired yet, so the entry is airing and the feed's release for episode 11 is taken.
    sqlx::query("UPDATE anidb_episode SET air_date = '2099-01-01' WHERE eid = 112").execute(state.store.pool()).await.unwrap();
    state.library.refresh_status().await.unwrap();
    let synced = command(&state, json!({ "name": "RssSync" })).await;
    assert_eq!(synced["status"], "completed", "{synced}");
    assert!(synced["message"].as_str().unwrap().contains("grabbed"), "{synced}");
    let grab = state.store.recent_grabs(1).await.unwrap().remove(0);
    assert_eq!((grab.indexer.as_deref(), grab.trigger.as_str(), grab.eids.clone()), (Some("Nyaa"), "rss", vec![111]));
    let add = qbit.received_requests().await.unwrap().into_iter().find(|request| request.url.path() == "/api/v2/torrents/add").unwrap();
    let form = String::from_utf8_lossy(&add.body).to_string();
    let field = |name: &str| {
        form.split(&format!("name=\"{name}\"\r\n\r\n")).nth(1).map(|rest| rest.split("\r\n").next().unwrap_or_default().to_string())
    };
    assert_eq!(field("ratioLimit").as_deref(), Some("2"), "the feed's ratio");
    assert_eq!(field("seedingTimeLimit").as_deref(), Some("720"), "the client's seed time");
    assert_eq!(state.store.torrent_feed(id).await.unwrap().unwrap().last_count, Some(2));

    // Finished and seeding: it waits in the client.
    let answer = |status: &str| {
        json!([{ "hash": grab.client_item_id, "name": "x", "state": status, "progress": 1.0, "eta": 8640000, "size": 52428800,
            "amount_left": 0, "content_path": finished.display().to_string(), "num_seeds": 3, "category": "sonoko" }])
    };
    let seeding = Mock::given(method("GET"))
        .and(path("/api/v2/torrents/info"))
        .respond_with(ResponseTemplate::new(200).set_body_json(answer("stalledUP")))
        .mount_as_scoped(&qbit)
        .await;
    command(&state, json!({ "name": "ClientPoll" })).await;
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let waiting = state.store.grab(grab.id).await.unwrap().unwrap();
    assert_eq!((waiting.state.as_str(), waiting.seeding), ("downloading", true), "{waiting:?}");
    assert!(finished.exists() && !waiting.client_removed);
    let queue = api(&state, "GET", "/api/v3/queue", None).await.body;
    assert!(queue.to_string().contains("Seeding until the download client stops it"), "{queue}");
    drop(seeding);

    // qBittorrent stopped it at its limits: it leaves the client and moves to Shoko.
    Mock::given(method("GET"))
        .and(path("/api/v2/torrents/info"))
        .respond_with(ResponseTemplate::new(200).set_body_json(answer("stoppedUP")))
        .mount(&qbit)
        .await;
    command(&state, json!({ "name": "ClientPoll" })).await;
    let mut placed = state.store.grab(grab.id).await.unwrap().unwrap();
    for _ in 0..200 {
        if placed.state == "placed" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        placed = state.store.grab(grab.id).await.unwrap().unwrap();
    }
    assert_eq!(placed.state, "placed", "{placed:?}");
    assert!(placed.client_removed && !finished.exists());
    assert!(Path::new(&placed.placed_paths[0]).exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A batch is verified only once Shoko has every file it placed, not on the first one; files Shoko has already moved
/// out of the drop source are found by their size. Then "Remove completed" has SABnzbd delete the job's leftovers.
#[tokio::test]
async fn a_batch_is_verified_once_shoko_has_every_file() {
    let dir = scratch("batch-verify");
    let state = state().await;
    let series = seed(&state, &dir).await;
    let sab = MockServer::start().await;
    let finished = dir.join("downloads/complete/Kaiju.Gakuen.01-03.1080p");
    let names = ["Kaiju.Gakuen.E01.1080p.mkv", "Kaiju.Gakuen.E02.1080p.mkv", "Kaiju.Gakuen.E03.1080p.mkv"];
    for (index, name) in names.iter().enumerate() {
        video(&finished.join(name), 50 + index as u64);
    }
    video(&finished.join("sample.mkv"), 5);
    std::fs::write(finished.join("Kaiju.nfo"), "nfo").unwrap();
    let history = json!({ "history": { "slots": [{ "nzo_id": "SABnzbd_nzo_batch", "name": "Kaiju.Gakuen.01-03.1080p", "status": "Completed",
        "bytes": 160_000_000, "storage": finished.display().to_string(), "fail_message": "" }] } });
    sab_answers(&sab, json!({ "queue": { "slots": [] } }), history).await;
    let client_id = add_client(&state, "Sabnzbd", &sab, json!({ "apiKey": "k" }), json!({})).await;
    let row = sonoko_store::GrabRow {
        franchise_id: Some(series),
        eids: vec![101, 102, 103],
        release_title: "Kaiju.Gakuen.01-03.1080p".into(),
        protocol: "usenet".into(),
        size: 160_000_000,
        client_id,
        client_item_id: Some("SABnzbd_nzo_batch".into()),
        trigger: "manual".into(),
        ..Default::default()
    };
    let id = state.store.insert_grab(&row).await.unwrap();
    state.store.set_grab_state(id, "downloading", None).await.unwrap();

    // Finished: every video file moves to the drop source, with its size kept.
    command(&state, json!({ "name": "ClientPoll" })).await;
    let mut grab = state.store.grab(id).await.unwrap().unwrap();
    for _ in 0..200 {
        if grab.state == "placed" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        grab = state.store.grab(id).await.unwrap().unwrap();
    }
    assert_eq!(grab.state, "placed", "{grab:?}");
    assert_eq!(grab.placed_paths.len(), 3);
    let mb = |n: i64| n * 1024 * 1024;
    assert_eq!(grab.placed_sizes, vec![mb(50), mb(51), mb(52)]);
    assert!(finished.join("sample.mkv").exists(), "leftovers stay until the job is cleaned up");

    // Shoko has hashed and linked the first file only: the grab waits for the rest.
    let shoko_file = |id: i64, path: &str, size: i64, eid: i64| FileRow {
        shoko_file_id: id,
        size,
        release_group: None,
        group: None,
        crc32: None,
        ed2k: None,
        original_filename: None,
        version: Some(1),
        locations: vec![LocationRow { location_id: id, managed_folder_id: 1, relative_path: "x.mkv".into(), path: path.into() }],
        episodes: vec![FileEpisodeRow { eid, aid: 1, percent: 100, shoko_episode_id: Some(eid) }],
    };
    let mut tx = state.store.begin().await.unwrap();
    sonoko_store::upsert_file(&mut tx, &shoko_file(601, &grab.placed_paths[0], mb(50), 101)).await.unwrap();
    tx.commit().await.unwrap();
    command(&state, json!({ "name": "ClientPoll" })).await;
    let waiting = state.store.grab(id).await.unwrap().unwrap();
    assert_eq!((waiting.state.as_str(), waiting.shoko_file_ids.clone()), ("hashing", vec![601]));

    // Shoko finishes the other two and moves them to the series' folder before Sonoko sees them at the drop path.
    let mut tx = state.store.begin().await.unwrap();
    sonoko_store::upsert_file(&mut tx, &shoko_file(602, "/library/Kaiju Gakuen/Kaiju Gakuen - 02.mkv", mb(51), 102)).await.unwrap();
    sonoko_store::upsert_file(&mut tx, &shoko_file(603, "/library/Kaiju Gakuen/Kaiju Gakuen - 03.mkv", mb(52), 103)).await.unwrap();
    tx.commit().await.unwrap();
    command(&state, json!({ "name": "ClientPoll" })).await;
    let verified = state.store.grab(id).await.unwrap().unwrap();
    assert_eq!((verified.state.as_str(), verified.shoko_file_ids.clone()), ("verified", vec![601, 602, 603]));
    for eid in [101, 102, 103] {
        assert_ne!(episode_status(&state, series, eid).await, "missing", "episode {eid}");
    }

    // "Remove completed": SABnzbd deletes the job with what is left of it.
    command(&state, json!({ "name": "ClientPoll" })).await;
    assert!(state.store.grab(id).await.unwrap().unwrap().client_removed);
    let deletes: Vec<String> = sab
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter_map(|request| request.url.query().map(str::to_string))
        .filter(|query| query.contains("name=delete"))
        .collect();
    assert!(deletes.iter().any(|query| query.contains("mode=history") && query.contains("del_files=1")), "{deletes:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A torrent already finished when Sonoko first sees its file list keeps every file: choosing files then would only
/// leave the others behind in the download folder.
#[tokio::test]
async fn a_finished_torrent_hands_off_every_video_file() {
    let dir = scratch("finished-torrent");
    let state = state().await;
    seed(&state, &dir).await;
    let _prowlarr = prowlarr(&state).await;
    let qbit = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v2/auth/login"))
        .respond_with(ResponseTemplate::new(200).insert_header("set-cookie", "SID=s; path=/").set_body_string("Ok."))
        .mount(&qbit)
        .await;
    for route in ["/api/v2/torrents/add", "/api/v2/torrents/filePrio", "/api/v2/torrents/delete"] {
        Mock::given(method("POST")).and(path(route)).respond_with(ResponseTemplate::new(200).set_body_string("Ok.")).mount(&qbit).await;
    }
    add_client(&state, "QBittorrent", &qbit, json!({ "password": "pw" }), json!({ "username": "admin" })).await;
    let found = api(&state, "GET", "/api/v3/release?episodeId=105", None).await;
    let release = found
        .body
        .as_array()
        .unwrap()
        .iter()
        .find(|release| release["release"]["title"].as_str().unwrap().starts_with("[SubsPlease]"))
        .unwrap()
        .clone();
    let grabbed =
        api(&state, "POST", "/api/v3/release", Some(json!({ "guid": release["guid"], "indexerId": release["release"]["indexerId"] })))
            .await;
    assert_eq!(grabbed.status, 200, "{}", grabbed.body);
    let hash = grabbed.body["downloadClientId"].as_str().unwrap().to_string();
    let base = dir.join("downloads/Kaiju");
    let names = [
        "[SubsPlease] Kaiju Gakuen - 04 (1080p).mkv",
        "[SubsPlease] Kaiju Gakuen - 05 (1080p).mkv",
        "[SubsPlease] Kaiju Gakuen - 06 (1080p).mkv",
    ];
    let files: Vec<Value> = names
        .iter()
        .enumerate()
        .map(
            |(index, name)| json!({ "index": index, "name": format!("Kaiju/{name}"), "size": 700_000_000, "progress": 1.0, "priority": 1 }),
        )
        .collect();
    for name in names {
        video(&base.join(name), 45);
    }
    Mock::given(method("GET"))
        .and(path("/api/v2/torrents/files"))
        .respond_with(ResponseTemplate::new(200).set_body_json(files))
        .mount(&qbit)
        .await;
    let torrents = json!([{ "hash": hash, "name": "Kaiju", "state": "stalledUP", "progress": 1.0, "eta": 8640000, "size": 2100000000u64, "amount_left": 0,
        "content_path": base.display().to_string(), "num_seeds": 9, "category": "sonoko" }]);
    Mock::given(method("GET"))
        .and(path("/api/v2/torrents/info"))
        .respond_with(ResponseTemplate::new(200).set_body_json(torrents))
        .mount(&qbit)
        .await;
    command(&state, json!({ "name": "ClientPoll" })).await;
    settle(&state).await;
    let grab = state.store.recent_grabs(1).await.unwrap().remove(0);
    let mut placed = state.store.grab(grab.id).await.unwrap().unwrap();
    for _ in 0..200 {
        if placed.state == "placed" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        placed = state.store.grab(grab.id).await.unwrap().unwrap();
    }
    assert_eq!(placed.state, "placed", "{placed:?}");
    assert_eq!(placed.placed_paths.len(), 3, "{:?}", placed.placed_paths);
    let requests = qbit.received_requests().await.unwrap();
    assert!(!requests.iter().any(|request| request.url.path() == "/api/v2/torrents/filePrio"), "no files left out");
    // Hardlinked: the torrent keeps its files and stays in the client to seed.
    assert!(!requests.iter().any(|request| request.url.path() == "/api/v2/torrents/delete"));
    assert!(names.iter().all(|name| base.join(name).exists()));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Import on the queue: with Seed, then move, a finished torrent still seeding waits in the client; Import hands it to
/// Shoko now. A download Sonoko did not grab, and one that is gone, get an answer saying so.
#[tokio::test]
async fn import_hands_a_seeding_torrent_to_shoko_now() {
    let dir = scratch("import");
    let state = state().await;
    seed(&state, &dir).await;
    let _prowlarr = prowlarr(&state).await;
    let saved = api(&state, "PUT", "/api/v3/settings/handoff", Some(json!({ "torrentTransfer": "seedThenMove" }))).await;
    assert_eq!(saved.status, 200, "{}", saved.body);
    let qbit = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v2/auth/login"))
        .respond_with(ResponseTemplate::new(200).insert_header("set-cookie", "SID=s; path=/").set_body_string("Ok."))
        .mount(&qbit)
        .await;
    for route in ["/api/v2/torrents/add", "/api/v2/torrents/delete"] {
        Mock::given(method("POST")).and(path(route)).respond_with(ResponseTemplate::new(200).set_body_string("Ok.")).mount(&qbit).await;
    }
    add_client(&state, "QBittorrent", &qbit, json!({ "password": "pw" }), json!({ "username": "admin" })).await;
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
    let grab = state.store.recent_grabs(1).await.unwrap().remove(0);
    let finished = dir.join("downloads/[SubsPlease] Kaiju Gakuen - 05 (1080p).mkv");
    video(&finished, 50);
    let torrents = json!([{ "hash": grab.client_item_id, "name": "x", "state": "uploading", "progress": 1.0, "eta": 8640000, "size": 52428800,
        "amount_left": 0, "content_path": finished.display().to_string(), "num_seeds": 3, "category": "sonoko" }]);
    Mock::given(method("GET"))
        .and(path("/api/v2/torrents/info"))
        .respond_with(ResponseTemplate::new(200).set_body_json(torrents))
        .mount(&qbit)
        .await;
    command(&state, json!({ "name": "ClientPoll" })).await;
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert_eq!(state.store.grab(grab.id).await.unwrap().unwrap().state, "downloading", "waiting while it seeds");

    let imported = api(&state, "POST", "/api/v3/queue/import", Some(json!({ "ids": [grab.id, -4, 9999] }))).await;
    assert_eq!(imported.status, 200, "{}", imported.body);
    let results = imported.body.as_array().unwrap();
    assert_eq!(results[0]["ok"], true, "{}", imported.body);
    assert!(results[0]["message"].as_str().unwrap().contains("Stopped waiting"), "{}", imported.body);
    assert_eq!((results[1]["ok"].as_bool(), results[2]["ok"].as_bool()), (Some(false), Some(false)));
    assert!(results[1]["message"].as_str().unwrap().contains("map it"), "{}", imported.body);
    let mut placed = state.store.grab(grab.id).await.unwrap().unwrap();
    for _ in 0..200 {
        if placed.state == "placed" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        placed = state.store.grab(grab.id).await.unwrap().unwrap();
    }
    assert_eq!(placed.state, "placed", "{placed:?}");
    assert!(placed.client_removed && !finished.exists());

    // Placed: Import now has nothing to start until Shoko answers, except telling Shoko again.
    let again = api(&state, "POST", "/api/v3/queue/import", Some(json!({ "ids": [grab.id] }))).await;
    assert_eq!(again.body[0]["ok"], false, "Shoko is not connected in this test: {}", again.body);
    assert!(again.body[0]["message"].as_str().unwrap().contains("Shoko is not connected"), "{}", again.body);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A download Shoko linked to none of the episodes it was grabbed for stays on the queue with a warning until removed:
/// Remove (the x, or Remove in Import's window) takes it off without touching its files, which are in Shoko. One
/// marked so before extras counted as fine is judged again on the next poll.
#[tokio::test]
async fn a_download_linked_elsewhere_can_be_removed_from_the_queue() {
    let dir = scratch("elsewhere");
    let state = state().await;
    seed(&state, &dir).await;
    let row = |title: &str, eids: Vec<i64>| sonoko_store::GrabRow {
        franchise_id: Some(1),
        eids,
        release_title: title.into(),
        protocol: "torrent".into(),
        client_id: 1,
        ..sonoko_store::GrabRow::default()
    };
    let wrong = state.store.insert_grab(&row("Kaiju Gakuen Promo", vec![105])).await.unwrap();
    let batch = state.store.insert_grab(&row("Kaiju Gakuen S01 [Batch]", vec![105])).await.unwrap();
    for (id, file) in [(wrong, 71), (batch, 72)] {
        state.store.set_grab_shoko_files(id, &[file]).await.unwrap();
        state.store.set_grab_state(id, "verified_other", None).await.unwrap();
    }
    let mut tx = state.store.begin().await.unwrap();
    for (file, eid) in [(71, 112), (72, 105)] {
        let file = FileRow {
            shoko_file_id: file,
            size: 1000,
            release_group: None,
            group: None,
            crc32: None,
            ed2k: None,
            original_filename: None,
            version: Some(1),
            locations: vec![LocationRow {
                location_id: file,
                managed_folder_id: 1,
                relative_path: format!("{file}.mkv"),
                path: format!("/drop/{file}.mkv"),
            }],
            episodes: vec![
                FileEpisodeRow { eid, aid: 1, percent: 100, shoko_episode_id: None },
                FileEpisodeRow { eid: 106, aid: 1, percent: 100, shoko_episode_id: None },
            ],
        };
        sonoko_store::upsert_file(&mut tx, &file).await.unwrap();
    }
    tx.commit().await.unwrap();
    // The poll judges both again: the batch has its episode 5 and is verified; the promo has none of its episodes.
    command(&state, json!({ "name": "ClientPoll" })).await;
    assert_eq!(state.store.grab(batch).await.unwrap().unwrap().state, "verified");
    assert_eq!(state.store.grab(wrong).await.unwrap().unwrap().state, "verified_other");
    let queue = api(&state, "GET", "/api/v3/queue?page=1&pageSize=10", None).await.body;
    let ids: Vec<i64> = queue["records"].as_array().unwrap().iter().map(|record| record["id"].as_i64().unwrap()).collect();
    assert_eq!(ids, [wrong], "{queue}");

    let imported = api(&state, "POST", "/api/v3/queue/import", Some(json!({ "ids": [wrong] }))).await.body;
    assert_eq!((imported[0]["ok"].as_bool(), imported[0]["removable"].as_bool()), (Some(false), Some(true)), "{imported}");
    let removed = api(&state, "DELETE", &format!("/api/v3/queue/{wrong}?removeFromClient=false&blocklist=false"), None).await;
    assert_eq!(removed.status, 200, "{}", removed.body);
    let queue = api(&state, "GET", "/api/v3/queue?page=1&pageSize=10", None).await.body;
    assert_eq!(queue["totalRecords"], 0, "{queue}");
    let kept = state.store.grab(wrong).await.unwrap().unwrap();
    assert_eq!(kept.state, "verified_other", "its files are in Shoko: only the queue forgets it");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A seeding torrent sent to the dump folder: the file gets a second name there, and the torrent keeps its own and seeds on.
/// Neither RSS nor automatic search takes the episode while the file is there; asking for another release does.
#[tokio::test]
async fn a_set_aside_torrent_seeds_on_and_its_episode_is_left_alone() {
    use std::os::unix::fs::MetadataExt;
    let dir = scratch("setaside");
    let state = state().await;
    let series = seed(&state, &dir).await;
    let _prowlarr = prowlarr(&state).await;
    std::fs::create_dir_all(dir.join("dump")).unwrap();
    set_handoff(&state, json!({ "dumpFolder": dir.join("dump").display().to_string(), "torrentTransfer": "hardlink" })).await;
    let qbit = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v2/auth/login"))
        .respond_with(ResponseTemplate::new(200).insert_header("set-cookie", "SID=s; path=/").set_body_string("Ok."))
        .mount(&qbit)
        .await;
    for route in ["/api/v2/torrents/add", "/api/v2/torrents/delete"] {
        Mock::given(method("POST")).and(path(route)).respond_with(ResponseTemplate::new(200).set_body_string("Ok.")).mount(&qbit).await;
    }
    add_client(&state, "QBittorrent", &qbit, json!({ "password": "pw" }), json!({ "username": "admin" })).await;
    let found = api(&state, "GET", "/api/v3/release?episodeId=105", None).await;
    let release = found
        .body
        .as_array()
        .unwrap()
        .iter()
        .find(|release| release["release"]["protocol"] == "torrent" && release["release"]["title"].as_str().unwrap().contains("- 05"));
    let release = release.unwrap();
    let body = json!({ "guid": release["guid"], "indexerId": release["release"]["indexerId"] });
    assert_eq!(api(&state, "POST", "/api/v3/release", Some(body)).await.status, 200);
    let grab = state.store.recent_grabs(1).await.unwrap().remove(0);
    let seeding = dir.join("downloads/[SubsPlease] Kaiju Gakuen - 05 (1080p).mkv");
    // Before it shows as finished: the poll would hand it to Shoko.
    sqlx::query("UPDATE grab SET state = 'orphaned_duplicate', client_status = 'completed', output_path = ? WHERE id = ?")
        .bind(seeding.display().to_string())
        .bind(grab.id)
        .execute(state.store.pool())
        .await
        .unwrap();
    video(&seeding, 50);
    let torrents = json!([{ "hash": grab.client_item_id, "name": "x", "state": "uploading", "progress": 1.0, "eta": 8640000, "size": 52428800,
        "amount_left": 0, "content_path": seeding.display().to_string(), "num_seeds": 3, "category": "sonoko" }]);
    Mock::given(method("GET"))
        .and(path("/api/v2/torrents/info"))
        .respond_with(ResponseTemplate::new(200).set_body_json(torrents))
        .mount(&qbit)
        .await;
    let preview = api(&state, "POST", "/api/v3/queue/dump", Some(json!({ "ids": [grab.id], "preview": true }))).await.body;
    assert_eq!((preview["items"][0]["keepsSeeding"].as_bool(), preview["items"][0]["skip"].is_null()), (Some(true), true), "{preview}");
    let removed = |requests: Vec<wiremock::Request>| requests.iter().any(|request| request.url.path() == "/api/v2/torrents/delete");
    let again = async |seeds_in_place: bool| {
        sqlx::query("UPDATE grab SET state = 'orphaned_duplicate', seeds_in_place = ? WHERE id = ?")
            .bind(seeds_in_place)
            .bind(grab.id)
            .execute(state.store.pool())
            .await
            .unwrap();
        let queued = api(&state, "POST", "/api/v3/queue/dump", Some(json!({ "ids": [grab.id] }))).await.body;
        finished_command(&state, queued["id"].as_i64().unwrap()).await
    };
    // With no way into the dump folder, a torrent that would have to stop seeding goes on.
    std::fs::write(dir.join("dump/Kaiju Gakuen"), "").unwrap();
    let blocked = again(true).await;
    assert_eq!(blocked["status"], "failed", "{blocked}");
    assert!(seeding.is_file() && !removed(qbit.received_requests().await.unwrap()));
    std::fs::remove_file(dir.join("dump/Kaiju Gakuen")).unwrap();

    // Twice, as after a restart half way: there is one copy.
    again(false).await;
    let done = again(false).await;
    assert_eq!(std::fs::read_dir(dir.join("dump/Kaiju Gakuen")).unwrap().count(), 1);
    assert_eq!(
        (done["status"].as_str(), done["message"].as_str()),
        (Some("completed"), Some("Sent 1 download(s) to the dump folder")),
        "{done}"
    );
    let set_aside = dir.join("dump/Kaiju Gakuen").join(seeding.file_name().unwrap());
    assert_eq!(std::fs::metadata(&set_aside).unwrap().ino(), std::fs::metadata(&seeding).unwrap().ino(), "one file, two names");
    assert!(!removed(qbit.received_requests().await.unwrap()), "it seeds on");
    assert_eq!(state.store.grab(grab.id).await.unwrap().unwrap().state, "dumped");
    assert_eq!(episode_status(&state, series, 105).await, "missing");

    // Left alone by RSS (the entry is airing) and by a search Sonoko starts itself.
    api(&state, "PUT", "/api/v3/settings/indexer", Some(json!({ "enableRss": true }))).await;
    command(&state, json!({ "name": "RefreshIndexers" })).await;
    sqlx::query("UPDATE anidb_episode SET air_date = '2099-01-01' WHERE eid = 112").execute(state.store.pool()).await.unwrap();
    state.library.refresh_status().await.unwrap();
    let synced = command(&state, json!({ "name": "RssSync" })).await;
    assert_eq!(synced["status"], "completed", "{synced}");
    let again = |grabs: Vec<sonoko_store::GrabRow>| grabs.iter().filter(|grab| grab.eids.contains(&105)).count();
    assert_eq!(again(state.store.recent_grabs(50).await.unwrap()), 1, "{synced}");
    command(&state, json!({ "name": "EpisodeSearch", "episodeIds": [105], "trigger": "redownload" })).await;
    assert_eq!(again(state.store.recent_grabs(50).await.unwrap()), 1);
    // Asked for by the user, it is searched.
    command(&state, json!({ "name": "EpisodeSearch", "episodeIds": [105] })).await;
    assert_eq!(again(state.store.recent_grabs(50).await.unwrap()), 2);
    let _ = std::fs::remove_dir_all(&dir);
}
