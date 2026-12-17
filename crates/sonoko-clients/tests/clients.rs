//! The connection tests against the clients' answers (fixtures/sabnzbd-4, fixtures/qbittorrent-5).

use sonoko_clients::{ClientError, ClientSettings};
use wiremock::matchers::{body_string_contains, header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!("{}/../../fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn json(name: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw(fixture(name), "application/json")
}

#[tokio::test]
async fn sabnzbd_reports_its_version_and_whether_the_category_exists() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/sabnzbd/api"))
        .and(query_param("mode", "version"))
        .respond_with(json("sabnzbd-4/version.json"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/sabnzbd/api"))
        .and(query_param("mode", "get_cats"))
        .and(query_param("apikey", "sab-key"))
        .respond_with(json("sabnzbd-4/get-cats.json"))
        .mount(&server)
        .await;
    // SABnzbd 4.2 (as a live test found): HTTP 403 with plain text.
    Mock::given(method("GET"))
        .and(path("/sabnzbd/api"))
        .and(query_param("mode", "get_cats"))
        .and(query_param("apikey", "sab42-wrong"))
        .respond_with(ResponseTemplate::new(403).set_body_string("API Key Incorrect"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/sabnzbd/api"))
        .and(query_param("mode", "get_cats"))
        .respond_with(json("sabnzbd-4/bad-key.json"))
        .mount(&server)
        .await;
    let base: url::Url = format!("{}/sabnzbd", server.uri()).parse().unwrap();

    let ok = ClientSettings::Sabnzbd { base: base.clone(), api_key: "sab-key".into(), category: "sonoko".into() }.test().await.unwrap();
    assert_eq!((ok.version.as_str(), ok.category_exists), ("4.4.1", true));
    let missing = ClientSettings::Sabnzbd { base: base.clone(), api_key: "sab-key".into(), category: "anime".into() }.test().await.unwrap();
    assert!(!missing.category_exists);
    let wrong = ClientSettings::Sabnzbd { base: base.clone(), api_key: "nope".into(), category: "sonoko".into() }.test().await;
    assert!(matches!(wrong, Err(ClientError::Unauthorized(ref message)) if message == "API Key Incorrect"), "{wrong:?}");
    let wrong = ClientSettings::Sabnzbd { base, api_key: "sab42-wrong".into(), category: "sonoko".into() }.test().await;
    assert!(matches!(wrong, Err(ClientError::Unauthorized(ref message)) if message == "API Key Incorrect"), "{wrong:?}");
}

#[tokio::test]
async fn qbittorrent_signs_in_keeps_the_cookie_and_reads_categories() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v2/auth/login"))
        .and(body_string_contains("password=right"))
        .and(header("Referer", server.uri().as_str()))
        .respond_with(ResponseTemplate::new(200).insert_header("set-cookie", "SID=abc123; HttpOnly; path=/").set_body_string("Ok."))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/v2/auth/login"))
        .and(body_string_contains("password=old"))
        .respond_with(ResponseTemplate::new(200).set_body_string("Fails."))
        .mount(&server)
        .await;
    Mock::given(method("POST")).and(path("/api/v2/auth/login")).respond_with(ResponseTemplate::new(401)).mount(&server).await;
    for (route, name, kind) in [
        ("/api/v2/app/version", "qbittorrent-5/app-version.txt", "text/plain"),
        ("/api/v2/app/webapiVersion", "qbittorrent-5/app-webapiversion.txt", "text/plain"),
        ("/api/v2/torrents/categories", "qbittorrent-5/torrents-categories.json", "application/json"),
    ] {
        Mock::given(method("GET"))
            .and(path(route))
            .and(header("Cookie", "SID=abc123"))
            .respond_with(ResponseTemplate::new(200).set_body_raw(fixture(name), kind))
            .mount(&server)
            .await;
    }
    Mock::given(method("GET")).respond_with(ResponseTemplate::new(403)).mount(&server).await;
    let settings = |password: &str| ClientSettings::Qbittorrent {
        base: server.uri().parse().unwrap(),
        username: "admin".into(),
        password: password.into(),
        category: "sonoko".into(),
    };

    let ok = settings("right").test().await.unwrap();
    assert_eq!((ok.version.as_str(), ok.category_exists), ("v5.0.2 (WebUI API 2.11.2)", true));
    // Before 5.2 a wrong password is "Fails."; from 5.2 it is HTTP 401.
    assert!(matches!(settings("old").test().await, Err(ClientError::Unauthorized(_))));
    assert!(matches!(settings("other").test().await, Err(ClientError::Unauthorized(_))));
}

// ── Adding, listing and removing ────────────────────────────────────────────

use sonoko_clients::{AddOptions, DownloadClient, ItemStatus, Payload};

fn sab(server: &MockServer) -> DownloadClient {
    DownloadClient::new(ClientSettings::Sabnzbd {
        base: format!("{}/sabnzbd", server.uri()).parse().unwrap(),
        api_key: "sab-key".into(),
        category: "sonoko".into(),
    })
    .unwrap()
}

#[tokio::test]
async fn sabnzbd_adds_lists_and_removes() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/sabnzbd/api"))
        .and(query_param("mode", "addfile"))
        .and(query_param("cat", "sonoko"))
        .and(query_param("nzbname", "Kaiju.Gakuen.S01E05"))
        .and(query_param("priority", "1"))
        .and(body_string_contains("name=\"name\""))
        .and(body_string_contains("<nzb>"))
        .respond_with(json("sabnzbd-4/addfile.json"))
        .mount(&server)
        .await;
    for (mode, file) in [("queue", "sabnzbd-4/queue.json"), ("history", "sabnzbd-4/history.json")] {
        Mock::given(method("GET"))
            .and(path("/sabnzbd/api"))
            .and(query_param("mode", mode))
            .and(query_param("cat", "sonoko"))
            .respond_with(json(file))
            .mount(&server)
            .await;
    }
    Mock::given(method("GET"))
        .and(path("/sabnzbd/api"))
        .and(query_param("name", "delete"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(r#"{"status": true}"#, "application/json"))
        .mount(&server)
        .await;

    let client = sab(&server);
    assert_eq!(client.protocol(), "usenet");
    let options = AddOptions { title: "Kaiju.Gakuen.S01E05".into(), priority: 1, grab_id: 7, ..AddOptions::default() };
    let id = client.add(Payload::Nzb(b"<nzb></nzb>".to_vec()), &options).await.unwrap();
    assert_eq!(id, "SABnzbd_nzo_kyt1f0");
    assert!(matches!(client.add(Payload::Magnet("magnet:?xt=urn:btih:00".into()), &options).await, Err(ClientError::Unsupported(_))));

    let items = client.list().await.unwrap();
    assert_eq!(items.len(), 4);
    let downloading = &items[0];
    assert_eq!((downloading.status, downloading.progress, downloading.eta_seconds), (ItemStatus::Downloading, 0.5, Some(65)));
    assert_eq!(items[1].status, ItemStatus::Queued);
    let done = items.iter().find(|item| item.id == "SABnzbd_nzo_done01").unwrap();
    assert_eq!(
        (done.status, done.output_path.as_deref()),
        (ItemStatus::Completed, Some("/downloads/complete/sonoko/Kaiju.Gakuen.S01E04.1080p.WEB.H264-VARYG"))
    );
    let failed = items.iter().find(|item| item.id == "SABnzbd_nzo_fail01").unwrap();
    assert_eq!(failed.status, ItemStatus::Failed);
    assert!(failed.error.as_deref().unwrap().starts_with("Aborted"));

    client.remove("SABnzbd_nzo_kyt1f0", true).await.unwrap();
    let deletes: Vec<String> = server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|request| request.url.query().unwrap_or("").contains("name=delete"))
        .map(|request| request.url.query().unwrap().to_string())
        .collect();
    assert_eq!(deletes.len(), 2);
    assert!(deletes.iter().all(|query| query.contains("value=SABnzbd_nzo_kyt1f0") && query.contains("del_files=1")));
}

async fn qbit_server() -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v2/auth/login"))
        .respond_with(ResponseTemplate::new(200).insert_header("set-cookie", "SID=abc123; HttpOnly; path=/").set_body_string("Ok."))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v2/torrents/info"))
        .and(query_param("category", "sonoko"))
        .and(header("cookie", "SID=abc123"))
        .respond_with(json("qbittorrent-5/torrents-info.json"))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/v2/torrents/add"))
        .and(header("cookie", "SID=abc123"))
        .respond_with(ResponseTemplate::new(202))
        .mount(&server)
        .await;
    Mock::given(method("POST")).and(path("/api/v2/torrents/delete")).respond_with(ResponseTemplate::new(200)).mount(&server).await;
    server
}

fn qbit(server: &MockServer) -> DownloadClient {
    DownloadClient::new(ClientSettings::Qbittorrent {
        base: server.uri().parse().unwrap(),
        username: "admin".into(),
        password: "secret".into(),
        category: "sonoko".into(),
    })
    .unwrap()
}

#[tokio::test]
async fn qbittorrent_adds_torrents_and_magnets_with_the_hash_known_up_front() {
    let server = qbit_server().await;
    let client = qbit(&server);
    let options = AddOptions { title: "x".into(), grab_id: 7, ratio_limit: Some(1.5), ..AddOptions::default() };
    let torrent = b"d8:announce3:url4:infod4:name4:test12:piece lengthi16384eee".to_vec();
    let id = client.add(Payload::Torrent(torrent.clone()), &options).await.unwrap();
    assert_eq!(Some(id.clone()), sonoko_clients::torrent::info_hash(&torrent));
    let magnet =
        client.add(Payload::Magnet("magnet:?xt=urn:btih:0123456789ABCDEF0123456789ABCDEF01234567&dn=x".into()), &options).await.unwrap();
    assert_eq!(magnet, "0123456789abcdef0123456789abcdef01234567");
    let adds: Vec<String> = server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|request| request.url.path() == "/api/v2/torrents/add")
        .map(|request| String::from_utf8_lossy(&request.body).into_owned())
        .collect();
    assert_eq!(adds.len(), 2);
    for field in [
        "name=\"category\"\r\n\r\nsonoko",
        "name=\"tags\"\r\n\r\nsonoko,grab-7",
        "name=\"ratioLimit\"\r\n\r\n1.5",
        "name=\"stopped\"\r\n\r\nfalse",
    ] {
        assert!(adds[0].contains(field), "missing {field:?}");
    }
    assert!(adds[0].contains("name=\"torrents\"") && adds[1].contains("name=\"urls\""));
    // One sign-in for the session.
    let logins = server.received_requests().await.unwrap().iter().filter(|request| request.url.path() == "/api/v2/auth/login").count();
    assert_eq!(logins, 1);
}

#[tokio::test]
async fn qbittorrent_lists_with_mapped_states_and_removes() {
    let server = qbit_server().await;
    let client = qbit(&server);
    let items = client.list().await.unwrap();
    assert_eq!(items.len(), 3);
    assert_eq!((items[0].status, items[0].eta_seconds, items[0].seeds), (ItemStatus::Downloading, Some(120), Some(40)));
    assert_eq!((items[1].status, items[1].seeding, items[1].eta_seconds), (ItemStatus::Completed, true, None));
    assert_eq!(items[1].output_path.as_deref(), Some("/downloads/sonoko/[Judas] Kaiju Gakuen (Season 1)"));
    assert_eq!(items[2].status, ItemStatus::Failed);
    client.remove(&items[2].id, false).await.unwrap();
    let delete =
        server.received_requests().await.unwrap().into_iter().find(|request| request.url.path() == "/api/v2/torrents/delete").unwrap();
    assert_eq!(String::from_utf8_lossy(&delete.body), "hashes=fedcba9876543210fedcba9876543210fedcba98&deleteFiles=false");
}

#[tokio::test]
async fn qbittorrent_signs_in_again_when_the_session_expires() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v2/auth/login"))
        .respond_with(ResponseTemplate::new(200).insert_header("set-cookie", "SID=fresh; path=/").set_body_string("Ok."))
        .mount(&server)
        .await;
    // The first list is refused (an expired session); the second, after a new sign-in, answers.
    Mock::given(method("GET"))
        .and(path("/api/v2/torrents/info"))
        .respond_with(ResponseTemplate::new(403))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v2/torrents/info"))
        .respond_with(ResponseTemplate::new(200).set_body_string("[]"))
        .mount(&server)
        .await;
    let client = qbit(&server);
    assert!(client.list().await.unwrap().is_empty());
    let logins = server.received_requests().await.unwrap().iter().filter(|request| request.url.path() == "/api/v2/auth/login").count();
    assert_eq!(logins, 2);
}

#[tokio::test]
async fn qbittorrent_lists_and_chooses_a_torrents_files() {
    let server = qbit_server().await;
    let files = serde_json::json!([
        { "index": 0, "name": "Show/[Grp] Show - 01.mkv", "size": 1000, "progress": 0.5, "priority": 1 },
        { "index": 1, "name": "Show/[Grp] Show - 02.mkv", "size": 1000, "progress": 0.0, "priority": 0 },
        { "index": 2, "name": "Show/readme.txt", "size": 10, "progress": 1.0, "priority": 1 }
    ]);
    Mock::given(method("GET"))
        .and(path("/api/v2/torrents/files"))
        .and(query_param("hash", "abc"))
        .respond_with(ResponseTemplate::new(200).set_body_json(files))
        .mount(&server)
        .await;
    Mock::given(method("POST")).and(path("/api/v2/torrents/filePrio")).respond_with(ResponseTemplate::new(200)).mount(&server).await;
    let client = qbit(&server);
    let listed = client.files("abc").await.unwrap();
    assert_eq!(listed.iter().map(|file| (file.index, file.wanted)).collect::<Vec<_>>(), [(0, true), (1, false), (2, true)]);
    client.choose_files("abc", &[0, 1], &[2]).await.unwrap();
    let bodies: Vec<String> = server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|request| request.url.path() == "/api/v2/torrents/filePrio")
        .map(|request| String::from_utf8_lossy(&request.body).into_owned())
        .collect();
    assert_eq!(bodies, ["hash=abc&id=0%7C1&priority=1", "hash=abc&id=2&priority=0"]);
}

#[tokio::test]
async fn errors_never_carry_the_api_key() {
    // SABnzbd's key travels in the URL: an unreachable client must not echo it.
    let base: url::Url = "http://127.0.0.1:1/".parse().unwrap();
    let error = ClientSettings::Sabnzbd { base: base.clone(), api_key: "sab-secret-key".into(), category: "sonoko".into() }
        .test()
        .await
        .unwrap_err()
        .to_string();
    assert!(!error.contains("sab-secret-key"), "{error}");
    let client =
        sonoko_clients::DownloadClient::new(ClientSettings::Sabnzbd { base, api_key: "sab-secret-key".into(), category: "sonoko".into() })
            .unwrap();
    let error = client.list().await.unwrap_err().to_string();
    assert!(!error.contains("sab-secret-key") && !error.contains("apikey"), "{error}");
    // A body that is not JSON (the decode error names the URL too).
    let server = MockServer::start().await;
    Mock::given(method("GET")).respond_with(ResponseTemplate::new(200).set_body_string("<html>")).mount(&server).await;
    let base: url::Url = server.uri().parse().unwrap();
    let error =
        ClientSettings::Sabnzbd { base, api_key: "sab-secret-key".into(), category: "sonoko".into() }.test().await.unwrap_err().to_string();
    assert!(!error.contains("sab-secret-key"), "{error}");
}
