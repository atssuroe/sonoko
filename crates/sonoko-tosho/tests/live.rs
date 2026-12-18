//! Against the real Anime Tosho (`SONOKO_LIVE_TOSHO=1`): an AniDB episode lookup answers only that episode's
//! releases, and an anime lookup only that anime's, with the links Sonoko grabs from.

use sonoko_tosho::{DEFAULT_URL, ToshoClient, ToshoQuery};

/// One Piece (AniDB 69) and one of its AniDB episode IDs, both long tagged on Anime Tosho.
const AID: i64 = 69;
const EID: i64 = 972;

#[tokio::test]
async fn live_lookups_by_anidb_id() {
    if std::env::var("SONOKO_LIVE_TOSHO").as_deref() != Ok("1") {
        eprintln!("SONOKO_LIVE_TOSHO is not 1: skipped");
        return;
    }
    let client = ToshoClient::new(DEFAULT_URL.parse().unwrap()).unwrap();
    let episodes = client.search(&ToshoQuery::Episodes(vec![EID]), 1).await.unwrap();
    assert!(!episodes.is_empty(), "Anime Tosho knows releases of AniDB episode {EID}");
    assert!(episodes.iter().all(|entry| entry.anidb_eid == Some(EID) && entry.anidb_aid == Some(AID)), "{episodes:#?}");
    assert!(episodes.iter().all(|entry| entry.torrent_url.is_some() || entry.magnet_uri.is_some()));
    // One page: Anime Tosho can take over a minute for later pages of a series this long.
    let anime = client.search(&ToshoQuery::Anime(vec![AID]), 1).await.unwrap();
    assert_eq!(anime.len(), 75, "a full page");
    assert!(anime.iter().all(|entry| entry.anidb_aid == Some(AID)));
    assert!(client.search(&ToshoQuery::Episodes(vec![999_999_999]), 1).await.unwrap().is_empty());

    // A torrent's audio tracks, by its info hash.
    let hash = episodes.iter().find_map(|entry| entry.info_hash.clone()).expect("a torrent with a hash");
    let torrent = client.torrent(&sonoko_tosho::TorrentLookup::Hash(hash)).await.unwrap().expect("found by hash");
    let languages = torrent.audio_languages();
    assert!(languages.as_ref().is_none_or(|languages| !languages.is_empty()), "{languages:?}");
}
