//! The sites' answers, from `fixtures/artwork-sites`.

use std::time::Duration;

use sonoko_artwork::{Access, Answer, ArtworkClient, Image, Kind, Of, SetKind, Sites, Source, SourceError, Title, TvdbSession};
use wiremock::matchers::{body_json, header, header_exists, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const SHOW: Title = Title::Show { tmdb: 4400, tvdb: Some(990400) };

fn fixture(name: &str) -> ResponseTemplate {
    let text = std::fs::read_to_string(format!("{}/../../fixtures/artwork-sites/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap();
    ResponseTemplate::new(200).set_body_raw(text, "application/json")
}

fn client(server: &MockServer) -> ArtworkClient {
    let site = |name: &str| format!("{}/{name}/", server.uri()).parse().unwrap();
    let sites = Sites {
        tmdb: site("tmdb"),
        tmdb_images: site("tmdb-images"),
        fanart: site("fanart"),
        mediux: site("mediux"),
        mediux_images: site("mediux-images"),
        tvdb: site("tvdb"),
    };
    let access = Access {
        tmdb_token: Some("token".into()),
        fanart_key: Some("project".into()),
        fanart_personal_key: Some("personal".into()),
        mediux: true,
        tvdb_key: Some("tvdb".into()),
        tvdb_pin: Some("1234".into()),
    };
    ArtworkClient::new(sites, access, TvdbSession::default())
}

async fn images(client: &ArtworkClient, source: Source, title: &Title) -> Vec<Image> {
    match client.images(source, title, None).await.unwrap() {
        Answer::Found { found, .. } => found,
        Answer::Unchanged => panic!("nothing was known"),
    }
}

#[tokio::test]
async fn tmdb_images_have_an_address_and_no_vectors() {
    let server = MockServer::start().await;
    let route = Mock::given(method("GET")).and(path("/tmdb/tv/4400/season/2/images")).and(header("authorization", "Bearer token"));
    route.respond_with(fixture("tmdb-images.json")).expect(1).mount(&server).await;
    let found = images(&client(&server), Source::Tmdb, &Title::Season { show: 4400, number: 2, id: 44002 }).await;
    let ids: Vec<(&str, Kind, Option<&str>)> =
        found.iter().map(|image| (image.id.as_str(), image.kind, image.language.as_deref())).collect();
    let expected = [
        ("posterOne.jpg", Kind::Poster, Some("en")),
        ("posterTwo.jpg", Kind::Poster, None),
        ("backdropOne.jpg", Kind::Backdrop, None),
        ("logoOne.png", Kind::Logo, Some("ja")),
    ];
    assert_eq!(ids, expected);
    assert_eq!(found[0].url.path(), "/tmdb-images/original/posterOne.jpg");
    assert_eq!(found[0].preview.path(), "/tmdb-images/w342/posterOne.jpg");
}

#[tokio::test]
async fn fanart_goes_by_tvdb_and_only_to_its_own_pictures() {
    let server = MockServer::start().await;
    let route = Mock::given(path("/fanart/tv/990400")).and(header("api-key", "project")).and(header("client-key", "personal"));
    route.respond_with(fixture("fanart-tv.json")).expect(1).mount(&server).await;
    let client = client(&server);
    let found = images(&client, Source::Fanart, &SHOW).await;
    let ids: Vec<(&str, Option<i64>)> = found.iter().map(|image| (image.id.as_str(), image.season)).collect();
    assert_eq!(ids, [("101", None), ("111", Some(1)), ("112", Some(2)), ("121", None), ("131", None), ("141", None)]);
    assert_eq!(found[0].preview.as_str(), "https://assets.fanart.tv/preview/tv/990400/tvposter/amber-field-1.jpg");
    assert_eq!((found[2].width, found[2].language.clone()), (Some(1000), None));
    // Without a TVDB ID there is nothing to ask.
    assert_eq!(images(&client, Source::Fanart, &Title::Show { tmdb: 4400, tvdb: None }).await, []);
}

#[tokio::test]
async fn mediux_names_its_makers_and_is_asked_politely() {
    let server = MockServer::start().await;
    let known = Mock::given(path("/mediux/shows/4400/assets")).and(header("if-none-match", "\"one\""));
    known.respond_with(ResponseTemplate::new(304)).with_priority(1).mount(&server).await;
    let route = Mock::given(path("/mediux/shows/4400/assets")).and(header_exists("user-agent"));
    route.respond_with(fixture("mediux-show-assets.json").insert_header("etag", "\"one\"")).mount(&server).await;
    let client = client(&server);
    let Answer::Found { found, etag } = client.images(Source::Mediux, &SHOW, None).await.unwrap() else { panic!() };
    assert_eq!(found.len(), 2, "no vector logo");
    assert_eq!(found[0].creator.as_deref(), Some("madeup"));
    assert_eq!(found[0].url.path(), "/mediux-images/assets/original/00000000-0000-4000-8000-000000000001.jpg");
    assert_eq!(found[1].url.path(), "/mediux-images/assets/jpg/00000000-0000-4000-8000-000000000002.jpg", "AVIF as JPEG");
    assert!(matches!(client.images(Source::Mediux, &SHOW, etag.as_deref()).await.unwrap(), Answer::Unchanged));
    let sent = &server.received_requests().await.unwrap()[0];
    assert!(sent.headers["user-agent"].to_str().unwrap().contains("github.com/atssuroe/sonoko"));
    assert!(sent.headers.get("authorization").is_none() && sent.url.query().is_none());
}

#[tokio::test]
async fn problems_are_told_apart() {
    let server = MockServer::start().await;
    Mock::given(path("/tmdb/movie/1/images")).respond_with(ResponseTemplate::new(401)).mount(&server).await;
    let slow = ResponseTemplate::new(429).insert_header("retry-after", "10");
    Mock::given(path("/mediux/movies/1/assets")).respond_with(slow).mount(&server).await;
    let client = client(&server);
    let movie = Title::Movie(1);
    let refused = client.images(Source::Tmdb, &movie, None).await.unwrap_err();
    assert!(matches!(refused, SourceError::Unauthorized { status: 401, .. }));
    assert!(!refused.to_string().contains("token"));
    let slower = client.images(Source::Mediux, &movie, None).await.unwrap_err();
    assert!(matches!(slower, SourceError::Slower { wait, .. } if wait == Duration::from_secs(10)));
    assert_eq!(images(&client, Source::Fanart, &movie).await, [], "a title it doesn't have");
}

#[tokio::test]
async fn one_fanart_key_of_either_kind_is_enough() {
    let server = MockServer::start().await;
    Mock::given(path("/fanart/movies/550")).respond_with(ResponseTemplate::new(200)).mount(&server).await;
    let sites = Sites { fanart: format!("{}/fanart/", server.uri()).parse().unwrap(), ..Sites::default() };
    let personal = Access { fanart_personal_key: Some("personal".into()), ..Access::default() };
    let project = Access { fanart_key: Some("project".into()), ..Access::default() };
    assert!(!Access::default().has(Source::Fanart));
    for access in [personal, project] {
        assert!(access.has(Source::Fanart));
        ArtworkClient::new(sites.clone(), access, TvdbSession::default()).test(Source::Fanart).await.unwrap();
    }
    let sent = server.received_requests().await.unwrap();
    let keys: Vec<_> = sent.iter().map(|sent| (sent.headers.get("client-key").is_some(), sent.headers.get("api-key").is_some())).collect();
    assert_eq!(keys, [(true, false), (false, true)], "no empty key is sent beside the real one");
}

#[tokio::test]
async fn an_episodes_pictures_are_its_own_on_tmdb_and_its_seasons_on_mediux() {
    let server = MockServer::start().await;
    for (route, name) in [
        ("/tmdb/tv/4400/season/1/episode/3/images", "tmdb-episode-images.json"),
        ("/mediux/seasons/44001/assets", "mediux-season-assets.json"),
    ] {
        Mock::given(method("GET")).and(path(route)).respond_with(fixture(name)).expect(1).mount(&server).await;
    }
    let client = client(&server);
    let episode = Title::Episode { show: 4400, season: 1, number: 3 };
    let found = images(&client, Source::Tmdb, &episode).await;
    assert_eq!(found.iter().map(|image| (image.id.as_str(), image.kind)).collect::<Vec<_>>(), [("stillOne.jpg", Kind::Still)]);
    let found = images(&client, Source::Mediux, &Title::Season { show: 4400, number: 1, id: 44001 }).await;
    assert_eq!(found.iter().map(|image| (image.kind, image.episode)).collect::<Vec<_>>(), [(Kind::Still, Some(3))]);
    assert_eq!(found[0].url.path(), "/mediux-images/assets/jpg/00000000-0000-4000-8000-000000000013.jpg");
    for source in [Source::Mediux, Source::Fanart] {
        assert_eq!(images(&client, source, &episode).await, [], "neither is asked");
    }
}

#[tokio::test]
async fn a_mediux_set_says_what_each_picture_is_of() {
    let server = MockServer::start().await;
    for (route, name) in [
        ("/mediux/shows/4400/sets", "mediux-show-sets.json"),
        ("/mediux/show-set/990001", "mediux-show-set.json"),
        ("/mediux/collection-set/990002", "mediux-collection-set.json"),
        ("/mediux/boxsets/990003", "mediux-boxset.json"),
    ] {
        Mock::given(method("GET")).and(path(route)).respond_with(fixture(name)).expect(1).mount(&server).await;
    }
    let client = client(&server);
    let Answer::Found { found, .. } = client.sets(SetKind::Show, 4400, None).await.unwrap() else { panic!() };
    assert_eq!((found[0].id, found[0].creator.as_str(), found[0].downloads), (990001, "madeup", 42));
    let Answer::Found { found: Some(set), .. } = client.set(SetKind::Show, 990001, None).await.unwrap() else { panic!() };
    assert_eq!((set.boxset, set.sets), (Some(990003), 1));
    let of: Vec<(Of, Kind)> = set.pictures.iter().map(|(of, image)| (*of, image.kind)).collect();
    let card = |number| (Of::Episode { show: 4400, season: 1, number }, Kind::Still);
    let season = |number| (Of::Season { show: 4400, number }, Kind::Poster);
    let show = Of::Show(4400);
    assert_eq!(of, [(show, Kind::Poster), (show, Kind::Thumb), season(1), card(1), card(2), card(9), season(2)]);
    assert!(set.pictures[3].1.url.path().ends_with(".jpg"), "no AVIF");
    let Answer::Found { found: Some(set), .. } = client.set(SetKind::Collection, 990002, None).await.unwrap() else { panic!() };
    assert_eq!(set.pictures.iter().map(|(of, _)| *of).collect::<Vec<_>>(), [Of::Collection(70), Of::Movie(55)]);
    let Answer::Found { found: Some(boxset), .. } = client.set(SetKind::Boxset, 990003, None).await.unwrap() else { panic!() };
    assert_eq!((boxset.sets, boxset.pictures.len(), boxset.boxset), (2, 9, None), "both sets' pictures");
    assert!(boxset.pictures.iter().all(|(_, image)| image.creator.as_deref() == Some("madeup")), "named once, for all");
    let Answer::Found { found, .. } = client.set(SetKind::Movie, 1, None).await.unwrap() else { panic!() };
    assert_eq!(found, None, "one that is gone");
}

#[tokio::test]
async fn tvdb_signs_in_once_and_again_when_its_token_is_over() {
    let server = MockServer::start().await;
    let keys = serde_json::json!({ "apikey": "tvdb", "pin": "1234" });
    let login = Mock::given(method("POST")).and(path("/tvdb/login")).and(body_json(keys));
    login.respond_with(fixture("tvdb-login.json")).expect(2).mount(&server).await;
    let types = Mock::given(path("/tvdb/artwork/types")).and(header("authorization", "Bearer month"));
    types.respond_with(fixture("tvdb-artwork-types.json")).mount(&server).await;
    let show = || Mock::given(method("GET")).and(path("/tvdb/series/990400/artworks")).and(header("authorization", "Bearer month"));
    show().respond_with(fixture("tvdb-series-artworks.json")).up_to_n_times(2).mount(&server).await;
    show().respond_with(ResponseTemplate::new(401)).up_to_n_times(1).mount(&server).await;
    show().respond_with(fixture("tvdb-series-artworks.json")).mount(&server).await;

    let client = client(&server);
    let found = images(&client, Source::Tvdb, &SHOW).await;
    let ids: Vec<(&str, Kind, Option<&str>)> =
        found.iter().map(|image| (image.id.as_str(), image.kind, image.language.as_deref())).collect();
    // The best liked first; no icon, season's banner, folder or other site's picture.
    let expected = [
        ("7002", Kind::Banner, Some("en")),
        ("7003", Kind::Poster, Some("en")),
        ("7004", Kind::Backdrop, None),
        ("7001", Kind::Banner, Some("ja")),
        ("7005", Kind::Logo, None),
    ];
    assert_eq!(ids, expected);
    assert_eq!(found[0].preview.path(), "/banners/graphical/990400-g2_t.jpg");
    assert_eq!(found[2].preview, found[2].url, "it has no smaller one");
    assert_eq!((found[0].width, found[0].height), (Some(758), Some(140)));
    // Films, seasons and shows without a TVDB ID aren't asked for.
    for title in [Title::Movie(1), Title::Season { show: 4400, number: 1, id: 1 }, Title::Show { tmdb: 4400, tvdb: None }] {
        assert_eq!(images(&client, Source::Tvdb, &title).await, []);
    }
    for _ in 0..2 {
        assert_eq!(images(&client, Source::Tvdb, &SHOW).await.len(), 5);
    }
    let urls: Vec<String> = server.received_requests().await.unwrap().iter().map(|sent| sent.url.to_string()).collect();
    assert!(urls.iter().all(|url| !url.contains("1234") && !url.contains('?')), "keys stay out of addresses: {urls:?}");
}

#[tokio::test]
async fn tvdb_refusing_the_key_is_said_without_it() {
    let server = MockServer::start().await;
    Mock::given(path("/tvdb/login")).respond_with(ResponseTemplate::new(401)).expect(2).mount(&server).await;
    let client = client(&server);
    for refused in [client.test(Source::Tvdb).await.unwrap_err(), client.images(Source::Tvdb, &SHOW, None).await.unwrap_err()] {
        assert!(matches!(refused, SourceError::Unauthorized { .. }));
        assert!(refused.to_string().contains("TheTVDB") && !refused.to_string().contains("1234"));
    }
}

#[tokio::test]
async fn tmdb_knows_a_shows_tvdb_id() {
    let server = MockServer::start().await;
    let route = Mock::given(path("/tmdb/tv/4400/external_ids")).and(header("authorization", "Bearer token"));
    route.respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({ "id": 4400, "tvdb_id": 990400 }))).mount(&server).await;
    let known = ResponseTemplate::new(200).set_body_json(serde_json::json!({ "id": 4401, "tvdb_id": null }));
    Mock::given(path("/tmdb/tv/4401/external_ids")).respond_with(known).mount(&server).await;
    let client = client(&server);
    for (show, tvdb) in [(4400, Some(990400)), (4401, None)] {
        assert!(matches!(client.tvdb_id(show, None).await.unwrap(), Answer::Found { found, .. } if found == tvdb));
    }
}
