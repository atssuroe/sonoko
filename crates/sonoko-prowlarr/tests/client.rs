//! The adapter against Prowlarr's answers (fixtures/prowlarr-v1).

use sonoko_prowlarr::{ProwlarrClient, ProwlarrError};
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!("{}/../../fixtures/prowlarr-v1/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

async fn prowlarr() -> MockServer {
    let server = MockServer::start().await;
    for (route, name) in [
        ("/prowlarr/api/v1/system/status", "system-status.json"),
        ("/prowlarr/api/v1/indexer", "indexer.json"),
        ("/prowlarr/api/v1/indexerstatus", "indexerstatus.json"),
    ] {
        Mock::given(method("GET"))
            .and(path(route))
            .and(header("X-Api-Key", "pk"))
            .respond_with(ResponseTemplate::new(200).set_body_raw(fixture(name), "application/json"))
            .mount(&server)
            .await;
    }
    Mock::given(method("GET")).respond_with(ResponseTemplate::new(401)).mount(&server).await;
    server
}

#[tokio::test]
async fn reads_status_indexers_and_their_back_off() {
    let server = prowlarr().await;
    // A URL base is kept.
    let client = ProwlarrClient::new(format!("{}/prowlarr", server.uri()).parse().unwrap(), "pk").unwrap();
    let status = client.status().await.unwrap();
    assert_eq!((status.app_name.as_str(), status.version.as_str()), ("Prowlarr", "1.29.2.4915"));
    let indexers = client.indexers().await.unwrap();
    assert_eq!(indexers.len(), 2);
    assert_eq!(
        (indexers[0].name.as_str(), indexers[0].protocol.as_str(), indexers[0].priority, indexers[0].enable),
        ("Example Usenet", "usenet", 10, true)
    );
    assert_eq!((indexers[1].protocol.as_str(), indexers[1].enable), ("torrent", false));
    let statuses = client.indexer_statuses().await.unwrap();
    assert_eq!((statuses[0].indexer_id, statuses[0].disabled_till.as_deref()), (2, Some("2026-12-17T01:00:00Z")));
}

#[tokio::test]
async fn a_wrong_key_is_reported_as_such() {
    let server = prowlarr().await;
    let client = ProwlarrClient::new(format!("{}/prowlarr", server.uri()).parse().unwrap(), "wrong").unwrap();
    assert!(matches!(client.status().await, Err(ProwlarrError::Unauthorized { status: 401 })));
}

#[tokio::test]
async fn searches_and_normalises_results() {
    use sonoko_prowlarr::SearchQuery;
    use wiremock::matchers::query_param;
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/search"))
        .and(query_param("query", "Kaiju Gakuen 05"))
        .and(query_param("type", "search"))
        .and(query_param("categories", "5070"))
        .and(header("X-Api-Key", "pk"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(fixture("search.json"), "application/json"))
        .mount(&server)
        .await;
    let client = ProwlarrClient::new(server.uri().parse().unwrap(), "pk").unwrap();
    let query = SearchQuery { query: "Kaiju Gakuen 05".into(), indexer_ids: vec![1, 2], categories: vec![5070] };
    let results = client.search(&query).await.unwrap();
    assert_eq!(results.len(), 3);
    let torrent = &results[0];
    assert_eq!((torrent.protocol.as_str(), torrent.seeders, torrent.indexer_id), ("torrent", Some(950), 2));
    assert_eq!(torrent.info_hash.as_deref(), Some("0123456789ABCDEF0123456789ABCDEF01234567"));
    assert_eq!(torrent.categories, vec![5070, 127_720]);
    assert!((torrent.age_minutes - 312.4).abs() < 0.01);
    assert_eq!(results[1].protocol, "usenet");
    let requested = &server.received_requests().await.unwrap()[0];
    let ids: Vec<String> =
        requested.url.query_pairs().filter(|(name, _)| name == "indexerIds").map(|(_, value)| value.into_owned()).collect();
    assert_eq!(ids, ["1", "2"]);
}

#[tokio::test]
async fn downloads_files_and_follows_redirects_to_magnets() {
    use sonoko_prowlarr::Download;
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/1/download"))
        .and(header("X-Api-Key", "pk"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(b"<nzb/>".to_vec()))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/2/download"))
        .respond_with(ResponseTemplate::new(302).insert_header("location", "/2/file"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/2/file"))
        .respond_with(ResponseTemplate::new(301).insert_header("location", "magnet:?xt=urn:btih:abc"))
        .mount(&server)
        .await;
    Mock::given(method("GET")).and(path("/3/download")).respond_with(ResponseTemplate::new(404)).mount(&server).await;
    let client = ProwlarrClient::new(server.uri().parse().unwrap(), "pk").unwrap();
    assert_eq!(client.download(&format!("{}/1/download?link=x", server.uri())).await.unwrap(), Download::File(b"<nzb/>".to_vec()));
    assert_eq!(client.download(&format!("{}/2/download", server.uri())).await.unwrap(), Download::Magnet("magnet:?xt=urn:btih:abc".into()));
    assert!(client.download(&format!("{}/3/download", server.uri())).await.is_err());
    assert_eq!(client.download("magnet:?xt=urn:btih:def").await.unwrap(), Download::Magnet("magnet:?xt=urn:btih:def".into()));
}

#[tokio::test]
async fn download_errors_never_carry_the_api_key() {
    // Prowlarr's download links carry its key in the query string.
    let client = ProwlarrClient::new("http://127.0.0.1:1/".parse().unwrap(), "pk").unwrap();
    let error = client.download("http://127.0.0.1:1/1/download?apikey=prowlarr-secret&link=abc").await.unwrap_err();
    assert!(matches!(error, ProwlarrError::Transport(_)));
    let text = error.to_string();
    assert!(!text.contains("prowlarr-secret") && !text.contains("apikey"), "{text}");
}
