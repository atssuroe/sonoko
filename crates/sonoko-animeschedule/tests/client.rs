//! The client against recorded answers (fixtures/animeschedule-v3).

use sonoko_animeschedule::{AirType, AnimeScheduleClient, AnimeScheduleError, Season};
use wiremock::matchers::{header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn fixture(name: &str) -> serde_json::Value {
    let path = format!("{}/../../fixtures/animeschedule-v3/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[tokio::test]
async fn a_season_lists_anime_with_their_anidb_ids_and_posters() {
    let server = MockServer::start().await;
    let mut second = fixture("anime-fall-2026-page-1.json");
    second["page"] = 2.into();
    second["anime"] = second["anime"].as_array().unwrap()[..2].to_vec().into();
    second["totalAmount"] = 20.into();
    let mut first = fixture("anime-fall-2026-page-1.json");
    first["totalAmount"] = 20.into();
    // Page 2 repeats two of page 1's anime: they are listed once.
    Mock::given(method("GET"))
        .and(path("/anime"))
        .and(query_param("page", "2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(second))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/anime"))
        .and(query_param("years", "2026"))
        .and(query_param("seasons", "fall"))
        .and(query_param("page", "1"))
        .and(header("authorization", "Bearer secret-token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(first))
        .mount(&server)
        .await;
    let client = AnimeScheduleClient::new(server.uri().parse().unwrap(), Some("secret-token".into())).unwrap();
    let season = client.season(2026, Season::Fall, false, 5).await.unwrap();
    assert_eq!(season.len(), 18);
    let sword = &season[0];
    assert_eq!((sword.route.as_str(), sword.anidb_id()), ("tensei-shitara-ken-deshita-2", Some(17789)));
    assert_eq!(sword.names.english.as_deref(), Some("Reincarnated as a Sword 2"));
    assert!(sword.poster_url().unwrap().starts_with("https://img.animeschedule.net/production/assets/public/img/anime/"));
    assert!(season.iter().all(|anime| anime.anidb_id().is_some()));
}

#[tokio::test]
async fn the_dub_season_asks_for_dubbed_anime() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/anime"))
        .and(query_param("dub-exists", "1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(fixture("anime-fall-2026-dub-page-1.json")))
        .mount(&server)
        .await;
    let client = AnimeScheduleClient::new(server.uri().parse().unwrap(), Some("t".into())).unwrap();
    let page = client.season_page(2026, Season::Fall, true, 1).await.unwrap();
    assert_eq!((page.total_amount, page.anime.len()), (45, 18));
    assert!(page.anime.iter().all(|anime| anime.has_dub()));
}

#[tokio::test]
async fn timetables_give_episode_times_and_runs() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/timetables/dub"))
        .and(query_param("tz", "UTC"))
        .and(query_param("year", "2026"))
        .and(query_param("week", "51"))
        .respond_with(ResponseTemplate::new(200).set_body_json(fixture("timetables-dub-2026-51.json")))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/timetables/sub"))
        .respond_with(ResponseTemplate::new(401).insert_header("error", "Unauthorized. Use private endpoint."))
        .mount(&server)
        .await;
    let client = AnimeScheduleClient::new(server.uri().parse().unwrap(), Some("t".into())).unwrap();
    let week = client.timetable(AirType::Dub, 2026, 51).await.unwrap();
    assert_eq!(week.len(), 43);
    assert!(week.iter().all(|entry| entry.air_type.as_deref() == Some("dub") && entry.episode_date.ends_with('Z')));
    let single = week.iter().find(|entry| entry.subtracted_episode_number.is_none()).unwrap();
    assert_eq!(single.episode_numbers(), single.episode_number..=single.episode_number);
    let refused = client.timetable(AirType::Sub, 2026, 51).await.unwrap_err();
    assert!(matches!(refused, AnimeScheduleError::Unauthorized { status: 401 }), "{refused}");
}

#[tokio::test]
async fn one_anime_by_route() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/anime/psyren"))
        .respond_with(ResponseTemplate::new(200).set_body_json(fixture("anime-psyren.json")))
        .mount(&server)
        .await;
    let client = AnimeScheduleClient::new(server.uri().parse().unwrap(), None).unwrap();
    assert_eq!(client.anime("psyren").await.unwrap().anidb_id(), Some(19765));
    assert!(client.anime("../secret").await.is_err());
}

#[tokio::test]
async fn anime_are_found_by_anidb_id_and_no_match_is_empty() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/anime"))
        .and(query_param("anidb-ids", "19765"))
        .and(query_param("mt", "any"))
        .respond_with(ResponseTemplate::new(200).set_body_json(fixture("anime-by-anidb-ids.json")))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/anime"))
        .respond_with(ResponseTemplate::new(404).set_body_string("Couldn't find anime with these parameters."))
        .mount(&server)
        .await;
    let client = AnimeScheduleClient::new(server.uri().parse().unwrap(), Some("t".into())).unwrap();
    let found = client.by_anidb_ids(&[19765, 17789, 1]).await.unwrap();
    let ids: Vec<_> = found.iter().map(|anime| anime.anidb_id().unwrap()).collect();
    assert_eq!(ids, [17789, 19765, 1]);
    assert!(client.by_anidb_ids(&[5]).await.unwrap().is_empty());
    assert!(client.season(2031, Season::Winter, true, 3).await.unwrap().is_empty());
}
