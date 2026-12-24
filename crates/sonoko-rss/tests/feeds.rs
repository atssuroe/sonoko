//! The reader against real feeds (fixtures/torrent-rss).

use sonoko_rss::{RssClient, RssError, parse};
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!("{}/../../fixtures/torrent-rss/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

#[test]
fn nyaa_items_carry_their_torrent_seeders_and_hash() {
    let items = parse(&fixture("nyaa.xml")).unwrap();
    assert_eq!(items.len(), 20);
    let first = &items[0];
    assert_eq!(first.title, "[SubsPlease] Tsuihou sareta Tensei Juukishi wa Game Chishiki de Musou suru - 26 (1080p) [D0930EA8].mkv");
    assert_eq!(first.torrent_url.as_deref(), Some("https://nyaa.si/download/2200721.torrent"));
    assert_eq!(first.info_url.as_deref(), Some("https://nyaa.si/view/2200721"));
    assert_eq!(first.guid, "https://nyaa.si/view/2200721");
    assert_eq!(first.info_hash.as_deref(), Some("58d924f3e278be37638d16c368f6c7e607be4c1e"));
    assert_eq!((first.seeders, first.leechers), (Some(0), Some(0)));
    assert_eq!(first.size, 1_395_864_371);
    assert_eq!(first.published.as_deref(), Some("2026-12-24T16:02:00Z"));
    assert!(items.iter().all(|item| item.torrent_url.is_some() && item.info_hash.is_some() && item.size > 0));
}

#[test]
fn subsplease_gives_magnets_or_nyaa_torrents() {
    let magnets = parse(&fixture("subsplease-magnet.xml")).unwrap();
    assert_eq!(magnets.len(), 20);
    let first = &magnets[0];
    assert!(first.magnet_url.as_deref().unwrap().starts_with("magnet:?xt=urn:btih:2OAUJV457GTGHNXAJGL2MGTTJFXSGSPU"));
    assert_eq!(first.torrent_url, None);
    assert_eq!(first.info_hash.as_deref(), Some("2OAUJV457GTGHNXAJGL2MGTTJFXSGSPU"));
    assert_eq!(first.size, 950_251_028);

    let torrents = parse(&fixture("subsplease-torrent.xml")).unwrap();
    assert_eq!(torrents.len(), 20);
    assert_eq!(torrents[0].torrent_url.as_deref(), Some("https://nyaa.si/view/2200730/torrent"));
    assert_eq!(torrents[0].info_hash.as_deref(), Some("2OAUJV457GTGHNXAJGL2MGTTJFXSGSPU"), "the guid is the hash");
    assert_eq!(torrents[0].published.as_deref(), Some("2026-12-24T08:04:32Z"));
}

#[test]
fn anime_tosho_takes_the_torrent_enclosure_not_the_nzb() {
    let items = parse(&fixture("animetosho.xml")).unwrap();
    assert_eq!(items.len(), 20);
    let first = &items[0];
    assert_eq!(first.title, "[Onalrie] Koori no Jouheki - S02E13 [1080p WEBRip AV1]");
    assert!(first.torrent_url.as_deref().unwrap().starts_with("https://storage.animetosho.net/legacy_tosho/storage/torrents/dee/"));
    assert_eq!(first.info_url.as_deref(), Some("https://animetosho.net/view/714264"));
    assert_eq!(first.size, 190_100_262);
    assert_eq!(first.info_hash, None, "the magnet is only in the description");
}

#[tokio::test]
async fn fetches_feeds_and_torrents() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rss"))
        .and(query_param("passkey", "secret"))
        .respond_with(ResponseTemplate::new(200).set_body_string(fixture("nyaa.xml")))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/a.torrent"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(b"d4:infoe".to_vec()))
        .mount(&server)
        .await;
    Mock::given(method("GET")).and(path("/gone")).respond_with(ResponseTemplate::new(404)).mount(&server).await;
    let client = RssClient::new();
    let items = client.fetch(&format!("{}/rss?passkey=secret", server.uri())).await.unwrap();
    assert_eq!(items.len(), 20);
    assert_eq!(client.download(&format!("{}/a.torrent", server.uri())).await.unwrap(), b"d4:infoe");
    let missing = client.fetch(&format!("{}/gone?passkey=secret", server.uri())).await.unwrap_err();
    assert!(matches!(missing, RssError::Status(404)));
    assert!(!missing.to_string().contains("secret"));
    assert!(matches!(client.fetch("file:///etc/passwd").await, Err(RssError::Scheme)));
}
