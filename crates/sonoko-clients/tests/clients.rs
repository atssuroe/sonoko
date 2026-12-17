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
    let wrong = ClientSettings::Sabnzbd { base, api_key: "nope".into(), category: "sonoko".into() }.test().await;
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
