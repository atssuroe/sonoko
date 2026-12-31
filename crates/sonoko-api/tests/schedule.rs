//! AnimeSchedule.net in Sonoko: the token setting, Add New's seasonal anime and the calendar, against recorded answers
//! (fixtures/animeschedule-v3) served by a stand-in.

mod common;

use common::{Answer, api};
use serde_json::{Value, json};
use sonoko_api::{AppState, ScheduleState};
use sonoko_store::{AnimeRow, EpisodeRow, RelationRow, TitleRow};
use wiremock::matchers::{header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn fixture(name: &str) -> Value {
    let path = format!("{}/../../fixtures/animeschedule-v3/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

async fn state_with(server: &MockServer) -> AppState {
    let mut state = common::state().await;
    state.schedule = ScheduleState::new(format!("{}/", server.uri()).parse().unwrap());
    state
}

async fn save_token(state: &AppState, token: &str) -> Answer {
    api(state, "PUT", "/api/v3/settings/schedule", Some(json!({ "animeScheduleToken": token }))).await
}

/// An episode: (type, number, air date).
type Episode<'a> = (i64, i64, &'a str);
/// An anime: (aid, its episodes, in Shoko's collection).
type Seeded<'a> = (i64, Vec<Episode<'a>>, bool);

/// Puts anime, their episodes and AniDB relations in the mirror.
async fn seed(state: &AppState, anime: &[Seeded<'_>], relations: &[(i64, i64)]) {
    let mut tx = state.store.begin().await.unwrap();
    for (aid, episodes, collected) in anime {
        let row = AnimeRow {
            aid: *aid,
            kind: "tv_series".into(),
            main_title: format!("Anime {aid}"),
            eps_regular: Some(episodes.iter().filter(|(kind, _, _)| *kind == 1).count() as i64),
            start_date: Some("2026-10-01".into()),
            end_date: None,
            restricted: false,
            description: None,
            poster_url: None,
            shoko_series_id: collected.then_some(aid + 100_000),
            titles: vec![TitleRow { kind: "main".into(), lang: "x-jat".into(), title: format!("Anime {aid}") }],
        };
        sonoko_store::upsert_anime(&mut tx, &row).await.unwrap();
        for (kind, number, date) in episodes {
            let episode = EpisodeRow {
                eid: aid * 1000 + kind * 100 + number,
                aid: *aid,
                ep_type: *kind,
                ep_number: *number,
                title_en: Some(format!("Episode {number}")),
                title_romaji: None,
                air_date: Some((*date).into()),
            };
            sonoko_store::upsert_episode(&mut tx, &episode).await.unwrap();
        }
    }
    for (aid, related_aid) in relations {
        sonoko_store::upsert_relation(&mut tx, &RelationRow { aid: *aid, related_aid: *related_aid, kind: "sequel".into() }).await.unwrap();
    }
    tx.commit().await.unwrap();
}

async fn add_franchise(state: &AppState, aid: i64, audio: &str) -> i64 {
    let added = api(state, "POST", "/api/v3/series", Some(json!({ "aid": aid, "monitorNewEntries": "all" }))).await;
    assert_eq!(added.status, 201, "{}", added.body);
    let id = added.body["id"].as_i64().unwrap();
    let edited = api(state, "PUT", &format!("/api/v3/series/{id}"), Some(json!({ "audioLanguage": audio }))).await;
    assert_eq!(edited.status, 200, "{}", edited.body);
    id
}

#[tokio::test]
async fn the_token_is_sealed_and_never_read_back() {
    let server = MockServer::start().await;
    let state = state_with(&server).await;
    let empty = api(&state, "GET", "/api/v3/settings/schedule", None).await.body;
    assert_eq!((empty["animeScheduleToken"].as_str(), empty["subSchedule"].as_str()), (Some(""), Some("shoko")));

    let saved = save_token(&state, " the-token ").await;
    assert_eq!(saved.body["animeScheduleToken"], "********");
    let stored = state.store.setting("schedule").await.unwrap().unwrap();
    assert!(!stored.contains("the-token"), "the token is stored sealed: {stored}");

    // `********` keeps it; another setting saved alongside does not disturb it.
    api(&state, "PUT", "/api/v3/settings/schedule", Some(json!({ "animeScheduleToken": "********", "subSchedule": "animeschedule" })))
        .await;
    Mock::given(method("GET"))
        .and(path("/anime"))
        .and(header("authorization", "Bearer the-token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "page": 1, "totalAmount": 0, "anime": [] })))
        .expect(1)
        .mount(&server)
        .await;
    let season = api(&state, "GET", "/api/v3/season?year=2026&season=fall", None).await;
    assert_eq!(season.status, 200, "{}", season.body);
    assert_eq!(api(&state, "GET", "/api/v3/settings/schedule", None).await.body["subSchedule"], "animeschedule");

    // Empty clears it, and the season list then says where to add one.
    save_token(&state, "").await;
    let refused = api(&state, "GET", "/api/v3/season?year=2026&season=spring", None).await;
    assert_eq!(refused.status, 400);
    assert!(refused.body["message"].as_str().unwrap().contains("Settings > General"), "{}", refused.body);
}

#[tokio::test]
async fn the_season_leaves_out_what_the_library_has() {
    let server = MockServer::start().await;
    let state = state_with(&server).await;
    save_token(&state, "tok").await;
    let mut page = fixture("anime-fall-2026-page-1.json");
    page["totalAmount"] = 18.into();
    Mock::given(method("GET"))
        .and(path("/anime"))
        .and(query_param("years", "2026"))
        .and(query_param("seasons", "fall"))
        .and(query_param("dub-exists", "1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(fixture("anime-fall-2026-dub-page-1.json")))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/anime"))
        .and(query_param("years", "2026"))
        .and(query_param("seasons", "fall"))
        .respond_with(ResponseTemplate::new(200).set_body_json(page))
        .expect(1)
        .mount(&server)
        .await;
    // 17789 is in Shoko's collection; 900 is in a franchise and AniDB lists 19444 as its sequel; 20077 is in the
    // mirror but nowhere in the library.
    seed(&state, &[(17789, vec![], true), (900, vec![(1, 1, "2020-01-01")], false), (20077, vec![], false)], &[(900, 19444)]).await;
    add_franchise(&state, 900, "any").await;

    let answer = api(&state, "GET", "/api/v3/season?year=2026&season=fall&audio=sub", None).await;
    assert_eq!(answer.status, 200, "{}", answer.body);
    let body = &answer.body;
    assert_eq!((body["season"].as_str(), body["audio"].as_str(), body["inLibrary"].as_i64()), (Some("fall"), Some("sub"), Some(2)));
    let anime = body["anime"].as_array().unwrap();
    assert_eq!(anime.len(), 16);
    let aids: Vec<i64> = anime.iter().map(|anime| anime["aid"].as_i64().unwrap()).collect();
    assert!(!aids.contains(&17789) && !aids.contains(&19444));
    let overgeared = anime.iter().find(|anime| anime["aid"] == 20077).unwrap();
    assert_eq!(overgeared["cached"], true);
    assert_eq!(overgeared["route"], "overgeared");
    assert_eq!(overgeared["kind"], "tv");
    assert!(overgeared["images"][0]["url"].as_str().unwrap().starts_with("/MediaCover/animeschedule/anime/"));
    assert_eq!(anime.iter().filter(|anime| anime["cached"] == true).count(), 1);

    // The list is kept: asking again does not ask AnimeSchedule (the mock expects one call).
    assert_eq!(api(&state, "GET", "/api/v3/season?year=2026&season=fall", None).await.body["anime"].as_array().unwrap().len(), 16);
    // Every anime's AniDB link was recorded, for the calendar.
    assert_eq!(state.store.schedule_links().await.unwrap()[&20077].0.as_deref(), Some("overgeared"));

    let dub = api(&state, "GET", "/api/v3/season?year=2026&season=fall&audio=dub", None).await.body;
    assert_eq!(dub["audio"], "dub");
    let sword = dub["anime"].as_array().unwrap().iter().find(|anime| anime["route"] == "overgeared").unwrap();
    assert_eq!(sword["premiere"], "2026-09-27", "the dub's premiere");

    assert_eq!(api(&state, "GET", "/api/v3/season?season=monsoon", None).await.status, 400);
    assert_eq!(api(&state, "GET", "/api/v3/season?audio=raw", None).await.status, 400);
}

#[tokio::test]
async fn the_calendar_follows_the_dub_or_the_sub_schedule() {
    let server = MockServer::start().await;
    let state = state_with(&server).await;
    save_token(&state, "tok").await;
    api(&state, "PUT", "/api/v3/settings/schedule", Some(json!({ "subSchedule": "animeschedule" }))).await;
    for (air_type, name) in [("dub", "timetables-dub-2026-51.json"), ("sub", "timetables-sub-2026-51.json")] {
        Mock::given(method("GET"))
            .and(path(format!("/timetables/{air_type}")))
            .and(query_param("year", "2026"))
            .and(query_param("week", "51"))
            .and(query_param("tz", "UTC"))
            .respond_with(ResponseTemplate::new(200).set_body_json(fixture(name)))
            .mount(&server)
            .await;
    }
    Mock::given(method("GET"))
        .and(path("/anime"))
        .and(query_param("mt", "any"))
        .respond_with(ResponseTemplate::new(200).set_body_json(fixture("anime-by-anidb-ids.json")))
        .expect(1)
        .mount(&server)
        .await;
    // PSYREN (19765) follows the English dub; Reincarnated as a Sword 2 (17789) the sub. Japanese dates are weekly.
    let weekly = |first: &str, count: i64| -> Vec<(i64, i64, String)> {
        let first = jiff::civil::Date::strptime("%Y-%m-%d", first).unwrap();
        (1..=count).map(|n| (1, n, first.checked_add(jiff::Span::new().days(7 * (n - 1))).unwrap().to_string())).collect()
    };
    let psyren = weekly("2026-10-20", 10);
    let mut sword = weekly("2026-09-30", 12);
    sword.push((2, 1, "2026-12-18".into()));
    let owned: Vec<Seeded> = vec![
        (19765, psyren.iter().map(|(k, n, d)| (*k, *n, d.as_str())).collect(), false),
        (17789, sword.iter().map(|(k, n, d)| (*k, *n, d.as_str())).collect(), false),
    ];
    seed(&state, &owned, &[]).await;
    add_franchise(&state, 19765, "english").await;
    add_franchise(&state, 17789, "japanese").await;

    let uri = "/api/v3/calendar?start=2026-12-14T00:00:00.000Z&end=2026-12-20T23:59:59.000Z&includeSpecials=true&includeUnmonitored=true";
    let answer = api(&state, "GET", uri, None).await;
    assert_eq!(answer.status, 200, "{}", answer.body);
    let items: Vec<(i64, i64, String, bool, String, bool)> = answer
        .body
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            (
                item["aid"].as_i64().unwrap(),
                item["episodeNumber"].as_i64().unwrap(),
                item["airDateUtc"].as_str().unwrap().to_string(),
                item["airTimeKnown"].as_bool().unwrap(),
                item["airSource"].as_str().unwrap().to_string(),
                item["dub"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        items,
        [
            // The dub of episode 7; episode 9's Japanese airing (Dec 15) is not the dub's, so it is left out.
            (19765, 7, "2026-12-14T14:30:00Z".into(), true, "animeschedule".into(), true),
            (17789, 12, "2026-12-16T15:30:00Z".into(), true, "animeschedule".into(), false),
            // A special (unmonitored by default) that no timetable lists keeps its AniDB date.
            (17789, 1, "2026-12-18T12:00:00Z".into(), false, "anidb".into(), false),
        ]
    );
    let first = &answer.body[0];
    assert!(first["seriesId"].as_i64().is_some() && first["seasonTitle"] == "Anime 19765");

    // Lookups are kept: the second read asks AnimeSchedule for no anime (the mock expects one lookup).
    assert_eq!(api(&state, "GET", uri, None).await.body.as_array().unwrap().len(), 3);
    assert_eq!(api(&state, "GET", "/api/v3/calendar?start=2026-01-01T00:00:00Z&end=2026-12-31T00:00:00Z", None).await.status, 400);
}

#[tokio::test]
async fn without_a_token_the_calendar_shows_anidb_dates() {
    let server = MockServer::start().await;
    let state = state_with(&server).await;
    seed(&state, &[(19765, vec![(1, 1, "2026-12-15"), (1, 2, "2026-12-22")], false)], &[]).await;
    add_franchise(&state, 19765, "english").await;
    let answer = api(&state, "GET", "/api/v3/calendar?start=2026-12-14T00:00:00Z&end=2026-12-20T23:59:59Z", None).await;
    assert_eq!(answer.status, 200, "{}", answer.body);
    let items = answer.body.as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!((items[0]["airDateUtc"].as_str(), items[0]["airSource"].as_str()), (Some("2026-12-15T12:00:00Z"), Some("anidb")));
}

/// The release times RSS sync and the timings go by: the dub's for a franchise that wants English audio, the subbed
/// release's for the others. One taken off the timetable is forgotten.
#[tokio::test]
async fn release_times_are_kept_for_the_audio_each_franchise_wants() {
    let server = MockServer::start().await;
    let state = state_with(&server).await;
    save_token(&state, "tok").await;
    api(&state, "PUT", "/api/v3/settings/schedule", Some(json!({ "subSchedule": "animeschedule" }))).await;
    let at = |hours: i64| (jiff::Timestamp::now() + jiff::SignedDuration::from_hours(hours)).strftime("%Y-%m-%dT%H:%M:00Z").to_string();
    let (dub, sub) = (at(30), at(-20));
    let entry = |route: &str, number: i64, date: &str, kind: &str| {
        let name = if kind == "dub" { "timetables-dub-2026-51.json" } else { "timetables-sub-2026-51.json" };
        let mut entry = fixture(name)[0].clone();
        entry["route"] = route.into();
        entry["episodeNumber"] = number.into();
        entry["episodeDate"] = date.into();
        entry
    };
    let mounted = Mock::given(method("GET"))
        .and(path("/timetables/dub"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([entry("psyren", 7, &dub, "dub")])))
        .mount_as_scoped(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/timetables/sub"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!([entry("psyren", 9, &sub, "sub"), entry("tensei-shitara-ken-deshita-2", 12, &sub, "sub")])),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/anime"))
        .respond_with(ResponseTemplate::new(200).set_body_json(fixture("anime-by-anidb-ids.json")))
        .mount(&server)
        .await;
    let episodes: Vec<Episode> = (1..=12).map(|number| (1, number, "2026-10-20")).collect();
    seed(&state, &[(19765, episodes.clone(), false), (17789, episodes, false)], &[]).await;
    add_franchise(&state, 19765, "english").await;
    add_franchise(&state, 17789, "japanese").await;
    // Called directly: the registered job would read the real AnimeSchedule, not this stand-in.
    let done = sonoko_api::refresh_release_times(&state).await.unwrap();
    assert_eq!(done, "Release times: 1 dubbed, 1 subbed episode(s)");
    let eid = |aid: i64, number: i64| aid * 1000 + 100 + number;
    // Not the subbed release of the anime that wants the dub.
    assert_eq!(state.store.release_times("dub").await.unwrap(), [(eid(19765, 7), dub.clone())].into());
    assert_eq!(state.store.release_times("sub").await.unwrap(), [(eid(17789, 12), sub.clone())].into());
    drop(mounted);
    let _none = Mock::given(method("GET"))
        .and(path("/timetables/dub"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount_as_scoped(&server)
        .await;
    // The timetable is kept for an hour, so a fresh reader stands in for one read later.
    let mut later = state.clone();
    later.schedule = ScheduleState::new(format!("{}/", server.uri()).parse().unwrap());
    sonoko_api::refresh_release_times(&later).await.unwrap();
    assert!(state.store.release_times("dub").await.unwrap().is_empty(), "put off: forgotten");
    assert_eq!(state.store.release_times("sub").await.unwrap().len(), 1);
}
