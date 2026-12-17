//! Contract test against a real Prowlarr (bible, "Work-order guidance": fixtures first, then live services). Runs
//! when `SONOKO_LIVE_PROWLARR_URL` and `SONOKO_LIVE_PROWLARR_KEY` are set, and skips otherwise.
//!
//! Prowlarr gets one indexer, its built-in Torznab one, pointed at a mock Torznab feed this test serves; so the
//! search and the download run through Prowlarr's own code, and nothing reaches a real indexer. Prowlarr must be able
//! to reach this machine's 127.0.0.1 (run it on the same host, or a container on the host network).

use serde_json::{Value, json};
use sonoko_prowlarr::{Download, ProwlarrClient, ProwlarrError, SearchQuery};
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

const TITLE: &str = "[SubsPlease] Sonoko Shiken - 01 (1080p) [AAAA0001].mkv";
const TORRENT: &[u8] = b"d4:infod6:lengthi1e4:name5:a.mkv12:piece lengthi16384e6:pieces20:aaaaaaaaaaaaaaaaaaaaee";

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

const CAPS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<caps>
  <server title="Sonoko mock" />
  <limits default="100" max="100" />
  <searching>
    <search available="yes" supportedParams="q" />
    <tv-search available="yes" supportedParams="q,season,ep" />
    <movie-search available="no" supportedParams="q" />
  </searching>
  <categories>
    <category id="5000" name="TV"><subcat id="5070" name="TV/Anime" /></category>
  </categories>
</caps>"#;

fn feed(server: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:torznab="http://torznab.com/schemas/2015/feed">
  <channel>
    <title>Sonoko mock</title>
    <item>
      <title>{TITLE}</title>
      <guid>{server}/view/1</guid>
      <comments>{server}/view/1</comments>
      <link>{server}/dl/1.torrent</link>
      <pubDate>Tue, 15 Dec 2026 10:00:00 +0000</pubDate>
      <size>1450000000</size>
      <enclosure url="{server}/dl/1.torrent" length="1450000000" type="application/x-bittorrent" />
      <torznab:attr name="category" value="5070" />
      <torznab:attr name="seeders" value="820" />
      <torznab:attr name="peers" value="830" />
    </item>
  </channel>
</rss>"#
    )
}

#[tokio::test]
async fn live_prowlarr() {
    let (Some(url), Some(key)) = (env("SONOKO_LIVE_PROWLARR_URL"), env("SONOKO_LIVE_PROWLARR_KEY")) else {
        eprintln!("skipped: SONOKO_LIVE_PROWLARR_URL is not set");
        return;
    };
    let base: url::Url = format!("{}/", url.trim_end_matches('/')).parse().unwrap();

    let wrong = ProwlarrClient::new(base.clone(), "not-the-key").unwrap();
    assert!(matches!(wrong.status().await, Err(ProwlarrError::Unauthorized { .. })));
    let client = ProwlarrClient::new(base.clone(), &key).unwrap();
    let status = client.status().await.unwrap();
    assert_eq!(status.app_name, "Prowlarr");
    eprintln!("Prowlarr {}", status.version);

    // The mock Torznab feed.
    let feed_server = MockServer::start().await;
    for t in ["search", "tvsearch"] {
        Mock::given(method("GET"))
            .and(path("/api"))
            .and(query_param("t", t))
            .respond_with(ResponseTemplate::new(200).set_body_raw(feed(&feed_server.uri()), "application/rss+xml"))
            .mount(&feed_server)
            .await;
    }
    Mock::given(method("GET"))
        .and(path("/api"))
        .and(query_param("t", "caps"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(CAPS, "application/xml"))
        .mount(&feed_server)
        .await;
    Mock::given(method("GET"))
        .and(path("/dl/1.torrent"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(TORRENT, "application/x-bittorrent"))
        .mount(&feed_server)
        .await;

    // Prowlarr's built-in Torznab indexer, pointed at it.
    let http = reqwest::Client::new();
    let call = |method: reqwest::Method, route: &str| http.request(method, base.join(route).unwrap()).header("X-Api-Key", &key);
    // Leftovers of an earlier run that failed half-way.
    let existing: Vec<Value> = call(reqwest::Method::GET, "api/v1/indexer").send().await.unwrap().json().await.unwrap();
    for old in existing.iter().filter(|indexer| indexer["name"].as_str().is_some_and(|name| name.starts_with("Sonoko mock"))) {
        call(reqwest::Method::DELETE, &format!("api/v1/indexer/{}", old["id"])).send().await.unwrap();
    }
    let schema: Vec<Value> = call(reqwest::Method::GET, "api/v1/indexer/schema").send().await.unwrap().json().await.unwrap();
    let mut indexer = schema.into_iter().find(|kind| kind["implementation"] == "Torznab").expect("Prowlarr has a Torznab indexer");
    let name = format!("Sonoko mock {}", std::process::id());
    indexer["name"] = json!(name);
    indexer["enable"] = json!(true);
    indexer["appProfileId"] = json!(1);
    indexer["priority"] = json!(25);
    for field in indexer["fields"].as_array_mut().unwrap() {
        match field["name"].as_str().unwrap_or_default() {
            "baseUrl" => field["value"] = json!(feed_server.uri()),
            "apiPath" => field["value"] = json!("/api"),
            "apiKey" => field["value"] = json!("mock"),
            _ => {}
        }
    }
    let added = call(reqwest::Method::POST, "api/v1/indexer?forceSave=true").json(&indexer).send().await.unwrap();
    let added_status = added.status();
    let added: Value = added.json().await.unwrap();
    assert!(added_status.is_success(), "{added_status}: {added}");
    let id = added["id"].as_i64().unwrap();

    {
        let listed = client.indexers().await.unwrap();
        let ours = listed.iter().find(|indexer| indexer.id == id).expect("listed");
        assert_eq!((ours.name.as_str(), ours.protocol.as_str(), ours.enable), (name.as_str(), "torrent", true));
        client.indexer_statuses().await.unwrap();

        let found =
            client.search(&SearchQuery { query: "Sonoko Shiken 01".into(), indexer_ids: vec![id], categories: vec![5070] }).await.unwrap();
        let release = found.iter().find(|release| release.title == TITLE).unwrap_or_else(|| panic!("not found in {found:?}"));
        assert_eq!(
            (release.protocol.as_str(), release.size, release.seeders, release.indexer_id),
            ("torrent", 1_450_000_000, Some(820), id)
        );
        assert!(release.categories.contains(&5070), "{release:?}");
        // The link points back at Prowlarr, which fetches the file from the indexer.
        let link = release.download_url.clone().expect("a download link");
        match client.download(&link).await.unwrap() {
            Download::File(bytes) => assert_eq!(bytes, TORRENT),
            other => panic!("{other:?}"),
        }
    }
    call(reqwest::Method::DELETE, &format!("api/v1/indexer/{id}")).send().await.unwrap();
}
