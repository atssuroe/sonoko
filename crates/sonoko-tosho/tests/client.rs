use serde_json::json;
use sonoko_tosho::{ToshoClient, ToshoQuery};
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn entry(id: i64, eid: i64) -> serde_json::Value {
    json!({
        "id": id, "title": format!("[Group] Show - {id:02} [1080p]"), "link": format!("https://animetosho.org/view/{id}"),
        "timestamp": 1_797_366_638, "status": "complete", "info_hash": "e17f9f5ed85cef2dfb164eed9fc633192288b910",
        "magnet_uri": "magnet:?xt=urn:btih:e17f9f5ed85cef2dfb164eed9fc633192288b910", "torrent_url": "https://example.invalid/a.torrent",
        "nzb_url": format!("https://feed.animetosho.net/nzb/{id}"), "total_size": 1_514_898_039, "seeders": 232, "leechers": 15,
        "anidb_aid": 69, "anidb_eid": eid, "anidb_fid": null, "extra_field": true
    })
}

#[tokio::test]
async fn looks_up_episodes_by_anidb_id_and_pages() {
    let server = MockServer::start().await;
    let first: Vec<_> = (1..=75).map(|id| entry(id, 972)).collect();
    Mock::given(method("GET"))
        .and(path("/json"))
        .and(query_param("eids", "972,973"))
        .and(query_param("page", "2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([entry(76, 973), entry(1, 972)])))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/json"))
        .and(query_param("eids", "972,973"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!(first)))
        .mount(&server)
        .await;
    let client = ToshoClient::new(server.uri().parse().unwrap()).unwrap();
    let found = client.search(&ToshoQuery::Episodes(vec![972, 973]), 3).await.unwrap();
    assert_eq!(found.len(), 76, "two pages, the repeat dropped");
    assert_eq!(found[75].anidb_eid, Some(973));
    assert!(found[0].complete());
    let one_page = client.search(&ToshoQuery::Episodes(vec![972, 973]), 1).await.unwrap();
    assert_eq!(one_page.len(), 75);
}

#[tokio::test]
async fn nothing_found_and_errors() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/json"))
        .and(query_param("aids", "1"))
        .respond_with(ResponseTemplate::new(404).set_body_json(json!({"error": "not found"})))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/json"))
        .and(query_param("aids", "2"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&server)
        .await;
    let client = ToshoClient::new(server.uri().parse().unwrap()).unwrap();
    assert!(client.search(&ToshoQuery::Anime(vec![1]), 2).await.unwrap().is_empty());
    let error = client.search(&ToshoQuery::Anime(vec![2]), 2).await.unwrap_err();
    assert!(error.to_string().contains("503"), "{error}");
}

#[tokio::test]
async fn a_network_failure_says_why() {
    // Nothing listens on port 1: the message names the cause, not only "error sending request".
    let client = ToshoClient::new("http://127.0.0.1:1/".parse().unwrap()).unwrap();
    let error = client.search(&ToshoQuery::Episodes(vec![1]), 1).await.unwrap_err().to_string();
    assert!(error.starts_with("could not reach Anime Tosho: error sending request"), "{error}");
    assert!(error.to_lowercase().contains("connect"), "the cause is given: {error}");
    assert!(!error.contains("127.0.0.1:1/json"), "no URL: {error}");
}

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!("{}/../../fixtures/animetosho/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

#[test]
fn audio_tracks_come_from_the_mediainfo_report() {
    let torrent: sonoko_tosho::ToshoTorrent = serde_json::from_str(&fixture("torrent-dual-audio.json")).unwrap();
    assert_eq!(torrent.audio_languages(), Some(vec!["japanese".to_string(), "english".to_string()]), "subtitle tracks are not audio");
    let report = "General\nFormat : Matroska\n\nAudio\nFormat : AAC\n\nAudio #2\nLanguage : Japanese\n";
    assert_eq!(sonoko_tosho::audio_languages(report), ["unknown", "japanese"]);
    let unprocessed = sonoko_tosho::ToshoTorrent { id: 1, files: vec![] };
    assert_eq!(unprocessed.audio_languages(), None, "nothing known yet");
}

#[tokio::test]
async fn a_torrent_is_found_by_hash_or_id() {
    use sonoko_tosho::TorrentLookup;
    let server = MockServer::start().await;
    let body: serde_json::Value = serde_json::from_str(&fixture("torrent-dual-audio.json")).unwrap();
    Mock::given(method("GET"))
        .and(path("/json"))
        .and(query_param("show", "torrent"))
        .and(query_param("btih", "e17f9f5ed85cef2dfb164eed9fc633192288b910"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body.clone()))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/json"))
        .and(query_param("id", "712404"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/json"))
        .and(query_param("show", "torrent"))
        .respond_with(ResponseTemplate::new(404).set_body_json(json!({ "error": "Requested torrent not found" })))
        .mount(&server)
        .await;
    let client = ToshoClient::new(server.uri().parse().unwrap()).unwrap();
    let by_hash = client.torrent(&TorrentLookup::Hash("E17F9F5ED85CEF2DFB164EED9FC633192288B910".into())).await.unwrap().unwrap();
    assert_eq!(by_hash.id, 712404);
    assert!(by_hash.audio_languages().unwrap().contains(&"english".to_string()));
    assert!(client.torrent(&TorrentLookup::Id(712404)).await.unwrap().is_some());
    assert!(client.torrent(&TorrentLookup::Hash("00".repeat(20))).await.unwrap().is_none());
}
