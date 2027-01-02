//! Searching through Prowlarr (M3): interactive search in Sonarr's release shape, the query cache, and automatic
//! search commands that try to grab the best releases.

mod common;

use common::{api, finished_command, state};
use serde_json::{Value, json};
use sonoko_store::{AnimeRow, EpisodeRow, FileEpisodeRow, FileRow, LocationRow, RelationRow, TitleRow};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!("{}/../../fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

/// Kaiju Gakuen: season 1 (aid 1, 12 episodes) and season 2 (aid 2, 13 episodes). Season 1 episode 1 has a file.
async fn seed(state: &sonoko_api::AppState) {
    let mut tx = state.store.begin().await.unwrap();
    for (aid, title, start, eps) in [(1, "Kaiju Gakuen", "2020-01-05", 12), (2, "Kaiju Gakuen Ni", "2021-01-05", 13)] {
        let row = AnimeRow {
            aid,
            kind: "tv_series".into(),
            main_title: title.into(),
            eps_regular: Some(eps),
            start_date: Some(start.into()),
            end_date: Some(start.into()),
            restricted: false,
            description: None,
            poster_url: None,
            shoko_series_id: Some(aid + 10),
            titles: vec![TitleRow { kind: "official".into(), lang: "en".into(), title: format!("Monster School {aid}") }],
        };
        sonoko_store::upsert_anime(&mut tx, &row).await.unwrap();
        for number in 1..=eps {
            let episode = EpisodeRow {
                eid: aid * 100 + number,
                aid,
                ep_type: 1,
                ep_number: number,
                title_en: Some(format!("Episode {number}")),
                title_romaji: None,
                air_date: Some("2020-02-01".into()),
            };
            sonoko_store::upsert_episode(&mut tx, &episode).await.unwrap();
        }
    }
    for (aid, related_aid, kind) in [(1, 2, "sequel"), (2, 1, "prequel")] {
        sonoko_store::upsert_relation(&mut tx, &RelationRow { aid, related_aid, kind: kind.into() }).await.unwrap();
    }
    let file = FileRow {
        shoko_file_id: 5,
        size: 1_400_000_000,
        release_group: Some("SubsPlease".into()),
        group: None,
        crc32: Some("11112222".into()),
        ed2k: None,
        original_filename: None,
        version: Some(1),
        locations: vec![LocationRow {
            location_id: 5,
            managed_folder_id: 1,
            relative_path: "Kaiju Gakuen/[SubsPlease] Kaiju Gakuen - 01 (1080p) [11112222].mkv".into(),
            path: "/anime/Kaiju Gakuen/[SubsPlease] Kaiju Gakuen - 01 (1080p) [11112222].mkv".into(),
        }],
        episodes: vec![FileEpisodeRow { eid: 101, aid: 1, percent: 100, shoko_episode_id: Some(9) }],
    };
    sonoko_store::upsert_file(&mut tx, &file).await.unwrap();
    tx.commit().await.unwrap();
}

async fn prowlarr() -> MockServer {
    let server = MockServer::start().await;
    for (route, body) in [
        ("/api/v1/system/status", fixture("prowlarr-v1/system-status.json")),
        ("/api/v1/indexer", fixture("prowlarr-v1/indexer.json")),
        ("/api/v1/indexerstatus", "[]".to_string()),
        ("/api/v1/search", fixture("prowlarr-v1/search.json")),
    ] {
        Mock::given(method("GET"))
            .and(path(route))
            .respond_with(ResponseTemplate::new(200).set_body_raw(body, "application/json"))
            .mount(&server)
            .await;
    }
    server
}

async fn searches(server: &MockServer) -> Vec<String> {
    server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|request| request.url.path() == "/api/v1/search")
        .filter_map(|request| request.url.query_pairs().find(|(name, _)| name == "query").map(|(_, value)| value.into_owned()))
        .collect()
}

fn titles(releases: &Value) -> Vec<String> {
    releases.as_array().unwrap().iter().map(|release| release["release"]["title"].as_str().unwrap().to_string()).collect()
}

fn rejection_codes(release: &Value) -> Vec<String> {
    release["decision"]["rejections"]
        .as_array()
        .unwrap()
        .iter()
        .map(|rejection| rejection["reason"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn interactive_search_decides_on_every_result() {
    let state = state().await;
    seed(&state).await;
    let added = api(&state, "POST", "/api/v3/series", Some(json!({ "aid": 1 }))).await;
    assert_eq!(added.status, 201, "{}", added.body);
    let series_id = added.body["id"].as_i64().unwrap();

    // Without Prowlarr, a clear message.
    let unset = api(&state, "GET", "/api/v3/release?episodeId=105", None).await;
    assert_eq!(unset.status, 400);
    assert!(unset.body["message"].as_str().unwrap().contains("Prowlarr is not set up"), "{}", unset.body);

    let server = prowlarr().await;
    let saved = api(&state, "PUT", "/api/v3/config/prowlarr", Some(json!({ "url": server.uri(), "apiKey": "pk" }))).await;
    assert_eq!(saved.status, 200, "{}", saved.body);

    let found = api(&state, "GET", "/api/v3/release?episodeId=105", None).await;
    assert_eq!(found.status, 200, "{}", found.body);
    let releases = found.body.as_array().unwrap();
    assert_eq!(releases.len(), 3, "{}", found.body);
    // The queries: the entry's titles with the episode number.
    let asked = searches(&server).await;
    assert_eq!(asked, ["Kaiju Gakuen 05", "Monster School 1 05"]);

    // The episode-5 releases are mapped and accepted; the season batch is for every episode, so not this search.
    let subsplease = releases.iter().find(|release| release["release"]["title"].as_str().unwrap().starts_with("[SubsPlease]")).unwrap();
    assert_eq!(subsplease["decision"]["approved"], true, "{subsplease}");
    assert_eq!(subsplease["mappedEpisodeInfo"][0]["id"], 105);
    // Entries are named, never numbered by their position in the franchise.
    assert_eq!(subsplease["mappedEpisodeInfo"][0]["seasonTitle"], "Kaiju Gakuen");
    assert_eq!(subsplease["mappedSeasonTitle"], "Kaiju Gakuen");
    let episode = api(&state, "GET", "/api/v3/episode?episodeIds=205", None).await.body;
    assert_eq!(episode[0]["seasonTitle"], "Kaiju Gakuen Ni", "{episode}");
    assert_eq!(subsplease["parsedInfo"]["releaseGroup"], "SubsPlease");
    assert_eq!(subsplease["parsedInfo"]["releaseHash"], "8E3A3B2C");
    assert_eq!(subsplease["parsedInfo"]["quality"]["quality"]["name"], "WEBDL-1080p");
    assert_eq!(subsplease["release"]["protocol"], "torrent");
    assert_eq!(subsplease["episodeRequested"], true);
    assert_eq!(subsplease["mappingConfidence"], 1.0);
    let batch = releases.iter().find(|release| release["release"]["title"].as_str().unwrap().starts_with("[Judas]")).unwrap();
    assert!(rejection_codes(batch).contains(&"batchForEpisodeSearch".to_string()), "{batch}");
    assert_eq!(batch["parsedInfo"]["fullSeason"], true);
    // Accepted first.
    assert_eq!(releases.last().unwrap()["decision"]["approved"], false, "{:?}", titles(&found.body));

    // A second search within 15 minutes is answered from the cache.
    let again = api(&state, "GET", "/api/v3/release?episodeId=105", None).await;
    assert_eq!(again.body.as_array().unwrap().len(), 3);
    assert_eq!(searches(&server).await.len(), 2);

    // The whole entry: batch queries, and the batch is accepted.
    let detail = api(&state, "GET", &format!("/api/v3/series/{series_id}"), None).await.body;
    let season = detail["seasons"].as_array().unwrap().iter().find(|season| season["aid"] == 1).unwrap()["seasonNumber"].as_i64().unwrap();
    let entry = api(&state, "GET", &format!("/api/v3/release?seriesId={series_id}&seasonNumber={season}"), None).await;
    assert_eq!(entry.status, 200, "{}", entry.body);
    assert!(searches(&server).await.contains(&"Kaiju Gakuen batch".to_string()));
    let batch =
        entry.body.as_array().unwrap().iter().find(|release| release["release"]["title"].as_str().unwrap().starts_with("[Judas]")).unwrap();
    assert_eq!(batch["decision"]["approved"], true, "{batch}");
    assert_eq!(batch["mappedEpisodeInfo"].as_array().unwrap().len(), 12);

    // Grabbing a release no search returned.
    let grab = api(&state, "POST", "/api/v3/release", Some(json!({ "guid": "x", "indexerId": 2 }))).await;
    assert_eq!(grab.status, 404);
    assert!(grab.body["message"].as_str().unwrap().contains("search again"));
    // A known one, with no download client set up.
    let guid = releases[0]["guid"].clone();
    let indexer = releases[0]["release"]["indexerId"].clone();
    let grab = api(&state, "POST", "/api/v3/release", Some(json!({ "guid": guid, "indexerId": indexer }))).await;
    assert_eq!(grab.status, 400);
    assert!(grab.body["message"].as_str().unwrap().contains("No enabled download client"), "{}", grab.body);
}

#[tokio::test]
async fn automatic_search_records_the_best_release() {
    let state = state().await;
    seed(&state).await;
    let added = api(&state, "POST", "/api/v3/series", Some(json!({ "aid": 1 }))).await;
    let series_id = added.body["id"].as_i64().unwrap();
    let server = prowlarr().await;
    api(&state, "PUT", "/api/v3/config/prowlarr", Some(json!({ "url": server.uri(), "apiKey": "pk" }))).await;

    let started = api(&state, "POST", "/api/v3/command", Some(json!({ "name": "EpisodeSearch", "episodeIds": [105] }))).await;
    assert_eq!(started.status, 201, "{}", started.body);
    let done = finished_command(&state, started.body["id"].as_i64().unwrap()).await;
    // Accepted releases are tried best first: usenet is preferred, then the torrent; with no client for either, the
    // command fails and says why. (Grabbing itself is tested in tests/downloads.rs.)
    assert_eq!(done["status"], "failed", "{done}");
    let text = done.to_string();
    assert!(
        text.contains("No enabled download client takes usenet releases")
            && text.contains("No enabled download client takes torrent releases"),
        "{text}"
    );
    assert!(text.find("Kaiju.Gakuen.S01E05.1080p.WEB.H264-VARYG") < text.find("[SubsPlease] Kaiju Gakuen - 05"), "{text}");
    assert_eq!(done["commandName"], "Episode Search");

    // A whole-series search covers season 1's missing episodes with the batch.
    let started = api(&state, "POST", "/api/v3/command", Some(json!({ "name": "SeriesSearch", "seriesId": series_id }))).await;
    let done = finished_command(&state, started.body["id"].as_i64().unwrap()).await;
    assert!(done.to_string().contains("[Judas] Kaiju Gakuen (Season 1)"), "{done}");
}

#[tokio::test]
async fn a_franchise_that_wants_english_audio_rejects_releases_without_a_sign_of_it() {
    let state = state().await;
    seed(&state).await;
    let added = api(&state, "POST", "/api/v3/series", Some(json!({ "aid": 1 }))).await;
    let series_id = added.body["id"].as_i64().unwrap();
    let server = prowlarr().await;
    api(&state, "PUT", "/api/v3/config/prowlarr", Some(json!({ "url": server.uri(), "apiKey": "pk" }))).await;
    // The name rule alone: no audio-track lookups (they would reach the real Anime Tosho).
    api(&state, "PUT", "/api/v3/settings/indexer", Some(json!({ "verifyAudioTracks": false }))).await;

    // Library default: any audio.
    let found = api(&state, "GET", "/api/v3/release?episodeId=105", None).await;
    let subsplease = |body: &Value| {
        body.as_array()
            .unwrap_or_else(|| panic!("not a list of releases: {body}"))
            .iter()
            .find(|release| release["release"]["title"].as_str().unwrap().starts_with("[SubsPlease]"))
            .unwrap()
            .clone()
    };
    assert_eq!(subsplease(&found.body)["decision"]["approved"], true);

    // This franchise wants English audio: a release with no dub sign is rejected, with the reason.
    let edited = api(&state, "PUT", &format!("/api/v3/series/{series_id}"), Some(json!({ "audioLanguage": "english" }))).await;
    assert_eq!(edited.status, 200, "{}", edited.body);
    assert_eq!(edited.body["audioLanguage"], "english");
    let found = api(&state, "GET", "/api/v3/release?episodeId=105", None).await;
    let release = subsplease(&found.body);
    assert_eq!(release["decision"]["approved"], false);
    assert!(rejection_codes(&release).contains(&"englishAudioMissing".to_string()), "{release}");
    assert!(release["decision"]["rejections"][0]["message"].as_str().unwrap().contains("No sign of English audio"), "{release}");

    // Back to the library's default, which is now English audio too; a bad value is refused.
    let edited = api(&state, "PUT", &format!("/api/v3/series/{series_id}"), Some(json!({ "audioLanguage": null }))).await;
    assert_eq!(edited.body["audioLanguage"], Value::Null);
    api(&state, "PUT", "/api/v3/settings/indexer", Some(json!({ "audioLanguage": "english" }))).await;
    let found = api(&state, "GET", "/api/v3/release?episodeId=105", None).await;
    assert_eq!(subsplease(&found.body)["decision"]["approved"], false);
    let bad = api(&state, "PUT", &format!("/api/v3/series/{series_id}"), Some(json!({ "audioLanguage": "french" }))).await;
    assert_eq!(bad.status, 400);
}

/// Layer two: a release's audio tracks, read from Anime Tosho's MediaInfo by its info hash, outweigh its name.
#[tokio::test]
async fn audio_tracks_from_anime_tosho_decide_over_the_name() {
    let state = state().await;
    seed(&state).await;
    let added = api(&state, "POST", "/api/v3/series", Some(json!({ "aid": 1 }))).await;
    let series_id = added.body["id"].as_i64().unwrap();
    let server = prowlarr().await;
    api(&state, "PUT", "/api/v3/config/prowlarr", Some(json!({ "url": server.uri(), "apiKey": "pk" }))).await;
    api(&state, "PUT", &format!("/api/v3/series/{series_id}"), Some(json!({ "audioLanguage": "english" }))).await;
    let subsplease = |body: &Value| {
        body.as_array()
            .unwrap()
            .iter()
            .find(|release| release["release"]["title"].as_str().unwrap().starts_with("[SubsPlease]"))
            .unwrap()
            .clone()
    };

    // Anime Tosho knows the SubsPlease torrent: its file has a Japanese and an English track.
    let tosho = MockServer::start().await;
    let torrent: Value = serde_json::from_str(&fixture("animetosho/torrent-dual-audio.json")).unwrap();
    Mock::given(method("GET"))
        .and(path("/json"))
        .and(wiremock::matchers::query_param("btih", "0123456789abcdef0123456789abcdef01234567"))
        .respond_with(ResponseTemplate::new(200).set_body_json(torrent))
        .mount(&tosho)
        .await;
    api(&state, "PUT", "/api/v3/settings/indexer", Some(json!({ "animeToshoUrl": tosho.uri() }))).await;
    let found = api(&state, "GET", "/api/v3/release?episodeId=105", None).await;
    let release = subsplease(&found.body);
    assert_eq!(release["decision"]["approved"], true, "an English track, though the name says nothing: {release}");
    assert_eq!(release["audioLanguages"], json!(["japanese", "english"]));
    assert_eq!(tosho.received_requests().await.unwrap().len(), 1, "one lookup: the release the rule was about");

    // Turned off, the name alone decides again.
    api(&state, "PUT", "/api/v3/settings/indexer", Some(json!({ "verifyAudioTracks": false }))).await;
    let found = api(&state, "GET", "/api/v3/release?episodeId=105", None).await;
    assert_eq!(subsplease(&found.body)["decision"]["approved"], false);
}

/// Layer four: a group whose files you already have in the franchise, with an English track in Shoko's media info,
/// counts as a dub group there.
#[tokio::test]
async fn groups_learn_from_the_audio_of_files_you_have() {
    let state = state().await;
    seed(&state).await;
    let added = api(&state, "POST", "/api/v3/series", Some(json!({ "aid": 1 }))).await;
    let series_id = added.body["id"].as_i64().unwrap();
    let server = prowlarr().await;
    api(&state, "PUT", "/api/v3/config/prowlarr", Some(json!({ "url": server.uri(), "apiKey": "pk" }))).await;
    api(&state, "PUT", &format!("/api/v3/series/{series_id}"), Some(json!({ "audioLanguage": "english" }))).await;
    // No Anime Tosho lookups here: the name, then your files.
    api(&state, "PUT", "/api/v3/settings/indexer", Some(json!({ "verifyAudioTracks": false }))).await;
    let subsplease = |body: &Value| {
        body.as_array()
            .unwrap_or_else(|| panic!("not a list of releases: {body}"))
            .iter()
            .find(|release| release["release"]["title"].as_str().unwrap().starts_with("[SubsPlease]"))
            .unwrap()
            .clone()
    };

    // Your SubsPlease file of episode 1 (Shoko file 5) has only a Japanese track: nothing learned.
    let shoko = MockServer::start().await;
    let japanese = Mock::given(method("GET"))
        .and(path("/api/v3/File/5"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "ID": 5, "MediaInfo": { "Audio": [{ "LanguageCode": "jpn" }] } })))
        .mount_as_scoped(&shoko)
        .await;
    api(&state, "PUT", "/api/v3/config/shoko", Some(json!({ "url": shoko.uri(), "apiKey": "shoko-key" }))).await;
    let found = api(&state, "GET", "/api/v3/release?episodeId=105", None).await;
    assert_eq!(subsplease(&found.body)["decision"]["approved"], false);
    drop(japanese);

    // A new Sonoko would read it afresh; here the cached answer is cleared by restarting the state.
    let state = {
        let fresh = common::state().await;
        seed(&fresh).await;
        let added = api(&fresh, "POST", "/api/v3/series", Some(json!({ "aid": 1 }))).await;
        let id = added.body["id"].as_i64().unwrap();
        api(&fresh, "PUT", "/api/v3/config/prowlarr", Some(json!({ "url": server.uri(), "apiKey": "pk" }))).await;
        api(&fresh, "PUT", &format!("/api/v3/series/{id}"), Some(json!({ "audioLanguage": "english" }))).await;
        api(&fresh, "PUT", "/api/v3/settings/indexer", Some(json!({ "verifyAudioTracks": false }))).await;
        api(&fresh, "PUT", "/api/v3/config/shoko", Some(json!({ "url": shoko.uri(), "apiKey": "shoko-key" }))).await;
        fresh
    };
    // It has an English track: SubsPlease counts as a dub group for this franchise, so its episode 5 is taken.
    Mock::given(method("GET"))
        .and(path("/api/v3/File/5"))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            json!({ "ID": 5, "MediaInfo": { "Audio": [{ "LanguageCode": "jpn" }, { "LanguageCode": "eng", "Language": "English" }] } }),
        ))
        .mount(&shoko)
        .await;
    let found = api(&state, "GET", "/api/v3/release?episodeId=105", None).await;
    let release = subsplease(&found.body);
    assert_eq!(release["decision"]["approved"], true, "{release}");

    // Turned off, the name alone decides again.
    api(&state, "PUT", "/api/v3/settings/indexer", Some(json!({ "learnDubGroups": false }))).await;
    let found = api(&state, "GET", "/api/v3/release?episodeId=105", None).await;
    assert_eq!(subsplease(&found.body)["decision"]["approved"], false);
}

/// A search right after the Prowlarr settings are saved, before the background refresh has stored the indexer list,
/// reads the list then instead of reporting that no indexer is enabled.
#[tokio::test]
async fn a_search_before_the_indexer_list_arrives_reads_it_first() {
    let state = state().await;
    seed(&state).await;
    api(&state, "POST", "/api/v3/series", Some(json!({ "aid": 1 }))).await;
    let server = prowlarr().await;
    api(&state, "PUT", "/api/v3/config/prowlarr", Some(json!({ "url": server.uri(), "apiKey": "pk" }))).await;
    // Let the background refresh finish, then empty the list: as if it had not run yet.
    for _ in 0..200 {
        if state.store.prowlarr_indexers().await.unwrap().len() == 2 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    sqlx::query("DELETE FROM prowlarr_indexer").execute(state.store.pool()).await.unwrap();
    assert!(state.store.prowlarr_indexers().await.unwrap().is_empty());
    let found = api(&state, "GET", "/api/v3/release?episodeId=105", None).await;
    assert_eq!(found.status, 200, "{}", found.body);
    assert_eq!(found.body.as_array().unwrap().len(), 3, "{}", found.body);
}

/// Search All Missing: refused until something can search automatically; then each step searches one entry (or one
/// episode) and queues the next; it can be stopped.
#[tokio::test]
async fn search_all_missing_needs_an_automatic_indexer_and_works_through_entries() {
    let state = state().await;
    seed(&state).await;
    api(&state, "POST", "/api/v3/series", Some(json!({ "aid": 1 }))).await;
    let server = prowlarr().await;
    api(&state, "PUT", "/api/v3/config/prowlarr", Some(json!({ "url": server.uri(), "apiKey": "pk" }))).await;
    api(&state, "PUT", "/api/v3/settings/indexer", Some(json!({ "verifyAudioTracks": false }))).await;
    for _ in 0..200 {
        if state.store.prowlarr_indexers().await.unwrap().len() == 2 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    for id in [1, 2] {
        api(&state, "PUT", &format!("/api/v3/indexer/{id}"), Some(json!({ "enableAutomaticSearch": false }))).await;
    }

    // Interactive-only indexers and no Anime Tosho: refused, and the status says why.
    let refused = api(&state, "POST", "/api/v3/command", Some(json!({ "name": "MissingCatchup" }))).await;
    assert_eq!(refused.status, 400, "{}", refused.body);
    assert!(refused.body["message"].as_str().unwrap().contains("automatic search on for at least one Prowlarr indexer"));
    let status = api(&state, "GET", "/api/v3/catchup", None).await.body;
    assert_eq!((status["available"].as_bool(), status["running"].as_bool()), (Some(false), Some(false)), "{status}");

    // One indexer for automatic search: it runs. The first step takes the first due episode's entry, Kaiju Gakuen,
    // and searches its 11 missing episodes at once.
    api(&state, "PUT", "/api/v3/indexer/1", Some(json!({ "enableAutomaticSearch": true }))).await;
    let started = api(&state, "POST", "/api/v3/command", Some(json!({ "name": "MissingCatchup" }))).await;
    assert_eq!(started.status, 201, "{}", started.body);
    let again = api(&state, "POST", "/api/v3/command", Some(json!({ "name": "MissingCatchup" }))).await;
    assert_eq!(again.status, 400, "one run at a time: {}", again.body);
    let done = common::finished_command(&state, started.body["id"].as_i64().unwrap()).await;
    assert!(done["message"].as_str().unwrap().contains("11 searched, 13 to go"), "{done}");
    let status = api(&state, "GET", "/api/v3/catchup", None).await.body;
    assert_eq!((status["running"].as_bool(), status["remaining"].as_i64()), (Some(true), Some(13)), "{status}");
    assert_eq!(status["run"]["total"], 24);
    let queries: Vec<String> = server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|request| request.url.path() == "/api/v1/search")
        .filter_map(|request| request.url.query_pairs().find(|(name, _)| name == "query").map(|(_, value)| value.into_owned()))
        .collect();
    assert!(queries.iter().any(|query| query.contains("batch")), "an entry search looks for batches: {queries:?}");
    assert!(
        server.received_requests().await.unwrap().iter().all(|request| !request.url.query().unwrap_or("").contains("indexerIds=2")),
        "only the automatic indexer"
    );

    // Stopped: the next step ends at once.
    let stopped = api(&state, "DELETE", "/api/v3/catchup", None).await.body;
    assert_eq!(stopped["running"], false, "{stopped}");
}
