mod common;

use common::*;
use serde_json::json;
use sonoko_mirror::{MirrorKind, MirrorOptions, StatusBoard, apply_event, run_mirror};
use sonoko_shoko::ShokoEvent;
use sonoko_store::{MirrorCounts, Store};
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

#[tokio::test]
async fn a_full_mirror_fills_every_table() {
    let server = MockServer::start().await;
    mount_full_mirror(&server).await;
    let store = Store::open_in_memory().await.unwrap();
    let status = StatusBoard::new();
    let report = run_mirror(&client_for(&server.uri()), &store, &status, MirrorKind::Full, small_pages()).await.unwrap();
    assert!(!report.resumed);
    assert_eq!(report.pages, 7);

    assert_eq!(
        store.mirror_counts().await.unwrap(),
        MirrorCounts {
            anime: 3,
            anime_in_collection: 2,
            // 9003 → 9002 and 9004 → 9002 come from anime Shoko lists; 9004 is not cached, so its row is skipped.
            relations: 5,
            episodes: 7,
            files: 3,
            file_locations: 4,
            folders: 2,
            duplicate_episodes: 1,
        }
    );

    let anime = store.anime(9001).await.unwrap().unwrap();
    assert_eq!(anime.kind, "tv_series");
    assert_eq!(anime.shoko_series_id, Some(11));
    assert_eq!(anime.poster_url.as_deref(), Some("/api/v3/Image/8d2c51a8-0b7e-4e7f-a8a5-000000009001"));
    assert_eq!(
        anime.titles.iter().map(|t| (t.kind.as_str(), t.lang.as_str())).collect::<Vec<_>>(),
        vec![("main", "x-jat"), ("official", "en"), ("official", "ja")]
    );
    let movie = store.anime(9003).await.unwrap().unwrap();
    assert_eq!((movie.kind.as_str(), movie.start_date.as_deref(), movie.shoko_series_id), ("movie", Some("2027"), None));

    let relations: Vec<_> = store.relations_of(9002).await.unwrap().into_iter().map(|r| (r.related_aid, r.kind)).collect();
    assert_eq!(relations, vec![(9001, "prequel".to_string()), (9003, "side_story".to_string()), (9004, "sequel".to_string())]);
    assert_eq!(store.relations_of(9003).await.unwrap()[0].kind, "parent_story");

    let episodes = store.episodes_of(9001).await.unwrap();
    assert_eq!(episodes.iter().map(|e| (e.ep_type, e.ep_number)).collect::<Vec<_>>(), vec![(1, 1), (1, 2), (1, 3), (2, 1)]);
    assert_eq!(episodes[0].title_en.as_deref(), Some("The First Leg"));
    assert_eq!(episodes[0].title_romaji.as_deref(), Some("Daiichi Sou"));
    assert_eq!(episodes[2].title_en.as_deref(), Some("Anchor"));
    let specials: i64 = sqlx_count(&store, "SELECT eps_special FROM anidb_anime WHERE aid = 9001").await;
    assert_eq!(specials, 1);

    assert_eq!(store.file_paths(501).await.unwrap(), vec!["/data/anime/Hoshizora Relay/[Kobo] Hoshizora Relay - 01 [1A2B3C4D].mkv"]);
    assert_eq!(store.file_episodes(501).await.unwrap(), vec![(90011, 100)]);
    assert_eq!(store.shoko_episode_id(90011).await.unwrap(), Some(111));
    assert_eq!(store.duplicate_episodes().await.unwrap(), vec![(90011, 2)]);
    let (group, crc, version): (String, String, i64) = sqlx_row(&store).await;
    assert_eq!((group.as_str(), crc.as_str(), version), ("Kobo", "1A2B3C4D", 1));

    let folders = store.folders().await.unwrap();
    assert!(folders[0].drop_destination && folders[1].drop_source);

    let snapshot = status.snapshot();
    assert!(!snapshot.mirror.running);
    assert!(snapshot.mirror.last_completed_at.is_some());
    assert!(store.cursor("mirror.run").await.unwrap().is_none());
    assert!(store.cursor("mirror.completed_at").await.unwrap().is_some());
}

async fn sqlx_count(store: &Store, sql: &str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(store.pool()).await.unwrap()
}

async fn sqlx_row(store: &Store) -> (String, String, i64) {
    sqlx::query_as("SELECT release_group, crc32, version FROM local_file WHERE shoko_file_id = 501").fetch_one(store.pool()).await.unwrap()
}

#[tokio::test]
async fn an_interrupted_mirror_resumes_at_the_failed_page() {
    let server = MockServer::start().await;
    // The second episode page fails once.
    Mock::given(method("GET"))
        .and(path("/api/v3/Episode/AniDB"))
        .and(query_param("page", "2"))
        .respond_with(ResponseTemplate::new(503))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    mount_full_mirror(&server).await;
    let store = Store::open_in_memory().await.unwrap();
    let status = StatusBoard::new();
    let client = client_for(&server.uri());

    let error = run_mirror(&client, &store, &status, MirrorKind::Full, small_pages()).await.unwrap_err();
    assert!(error.to_string().contains("503"), "{error}");
    assert!(status.snapshot().mirror.last_error.is_some());
    assert_eq!(store.cursor("mirror.step").await.unwrap().as_deref(), Some("episodes:2:7"));
    let requests_before = server.received_requests().await.unwrap().len();

    let report = run_mirror(&client, &store, &status, MirrorKind::Full, small_pages()).await.unwrap();
    assert!(report.resumed);
    // Episodes page 2, files page 1, folders: nothing before the failed page is read again.
    assert_eq!(report.pages, 3);
    let requests: Vec<String> =
        server.received_requests().await.unwrap()[requests_before..].iter().map(|r| r.url.path().to_string()).collect();
    assert_eq!(requests, vec!["/api/v3/Episode/AniDB", "/api/v3/File", "/api/v3/ManagedFolder"]);
    assert_eq!(store.mirror_counts().await.unwrap().episodes, 7);
    assert!(status.snapshot().mirror.last_error.is_none());
}

#[tokio::test]
async fn a_second_mirror_removes_what_shoko_no_longer_has() {
    let server = MockServer::start().await;
    mount_full_mirror(&server).await;
    let store = Store::open_in_memory().await.unwrap();
    let status = StatusBoard::new();
    run_mirror(&client_for(&server.uri()), &store, &status, MirrorKind::Full, small_pages()).await.unwrap();

    // Shoko dropped the movie (and its episode and relations) and file 503.
    let later = MockServer::start().await;
    let one_page = |name: &str| {
        let mut body: serde_json::Value = serde_json::from_str(&fixture(name)).unwrap();
        body["Total"] = json!(2);
        ResponseTemplate::new(200).set_body_json(body)
    };
    Mock::given(method("GET"))
        .and(path("/api/v3/Series/AniDB"))
        .and(query_param("page", "1"))
        .respond_with(one_page("series-anidb-page-1.json"))
        .mount(&later)
        .await;
    let relations: serde_json::Value = serde_json::from_str(&fixture("series-anidb-relations-page-1.json")).unwrap();
    let kept: Vec<_> = relations["List"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["IDs"]["AniDB"] != 9003 && r["RelatedIDs"]["AniDB"] != 9003)
        .cloned()
        .collect();
    Mock::given(method("GET"))
        .and(path("/api/v3/Series/AniDB/Relations"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"Total": kept.len(), "List": kept})))
        .mount(&later)
        .await;
    mount_page(&later, "/api/v3/Episode/AniDB", 1, "episode-anidb-page-1.json").await;
    mount_page(&later, "/api/v3/Episode/AniDB", 2, "episode-anidb-page-2.json").await;
    let files: serde_json::Value = serde_json::from_str(&fixture("file-page-1.json")).unwrap();
    let kept_files: Vec<_> = files["List"].as_array().unwrap().iter().filter(|f| f["ID"] != 503).cloned().collect();
    Mock::given(method("GET"))
        .and(path("/api/v3/File"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"Total": 2, "List": kept_files})))
        .mount(&later)
        .await;
    Mock::given(method("GET")).and(path("/api/v3/ManagedFolder")).respond_with(ok("managedfolder.json")).mount(&later).await;

    let report = run_mirror(&client_for(&later.uri()), &store, &status, MirrorKind::Full, small_pages()).await.unwrap();
    assert!(report.removed >= 2, "{report:?}");
    let counts = store.mirror_counts().await.unwrap();
    assert_eq!((counts.anime, counts.episodes, counts.files, counts.duplicate_episodes), (2, 6, 2, 0));
    assert!(store.anime(9003).await.unwrap().is_none());
    assert!(store.relations_of(9002).await.unwrap().iter().all(|r| r.related_aid != 9003));
}

#[tokio::test]
async fn a_changing_total_restarts_the_step_instead_of_removing_rows() {
    let server = MockServer::start().await;
    // Page 2 of the anime first reports one more anime than page 1 did.
    let mut grown: serde_json::Value = serde_json::from_str(&fixture("series-anidb-page-2.json")).unwrap();
    grown["Total"] = json!(4);
    Mock::given(method("GET"))
        .and(path("/api/v3/Series/AniDB"))
        .and(query_param("page", "2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(grown))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    mount_full_mirror(&server).await;
    let store = Store::open_in_memory().await.unwrap();
    let report = run_mirror(&client_for(&server.uri()), &store, &StatusBoard::new(), MirrorKind::Full, small_pages()).await.unwrap();
    // Restarted once on the grown total (4), then again when it settled back to 3.
    assert_eq!(report.restarts, 2, "{report:?}");
    assert_eq!(store.mirror_counts().await.unwrap().anime, 3);
}

#[tokio::test]
async fn a_files_resync_reads_only_files_and_folders() {
    let server = MockServer::start().await;
    mount_full_mirror(&server).await;
    let store = Store::open_in_memory().await.unwrap();
    let report =
        run_mirror(&client_for(&server.uri()), &store, &StatusBoard::new(), MirrorKind::Files, MirrorOptions::default()).await.unwrap();
    assert_eq!(report.pages, 2);
    let paths: Vec<String> = server.received_requests().await.unwrap().iter().map(|r| r.url.path().to_string()).collect();
    assert_eq!(paths, vec!["/api/v3/File", "/api/v3/ManagedFolder"]);
    assert!(store.cursor("resync.completed_at").await.unwrap().is_some());
    assert!(store.cursor("mirror.completed_at").await.unwrap().is_none());
}

#[tokio::test]
async fn live_events_update_the_mirror() {
    let server = MockServer::start().await;
    mount_full_mirror(&server).await;
    Mock::given(method("GET")).and(path("/api/v3/Series/AniDB/9004")).respond_with(ok("series-anidb-9004.json")).mount(&server).await;
    Mock::given(method("GET"))
        .and(path("/api/v3/Series/AniDB/9004/Relations"))
        .respond_with(ok("series-anidb-9004-relations.json"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v3/Series/AniDB/9004/Episode"))
        .respond_with(ok("series-anidb-9004-episode.json"))
        .mount(&server)
        .await;
    Mock::given(method("GET")).and(path("/api/v3/File/502")).respond_with(ok("file-502-moved.json")).mount(&server).await;
    Mock::given(method("GET")).and(path("/api/v3/File/999")).respond_with(ResponseTemplate::new(404)).mount(&server).await;
    Mock::given(method("GET")).and(path("/api/v3/Series/AniDB/9003")).respond_with(ResponseTemplate::new(404)).mount(&server).await;
    let client = client_for(&server.uri());
    let store = Store::open_in_memory().await.unwrap();
    let status = StatusBoard::new();
    run_mirror(&client, &store, &status, MirrorKind::Full, small_pages()).await.unwrap();

    // Shoko fetched the sequel the plugin asked for.
    apply_event(&client, &store, &status, ShokoEvent::AnimeChanged { aid: 9004, reason: "Added".into(), removed: false }).await.unwrap();
    assert_eq!(store.anime(9004).await.unwrap().unwrap().start_date.as_deref(), Some("2027-04"));
    assert_eq!(store.relations_of(9004).await.unwrap()[0].related_aid, 9002);
    assert_eq!(store.episodes_of(9004).await.unwrap().len(), 1);

    // Shoko moved file 502 out of the drop folder.
    apply_event(&client, &store, &status, ShokoEvent::FileChanged { file_id: 502, subject: "file:relocated".into() }).await.unwrap();
    assert_eq!(store.file_paths(502).await.unwrap(), vec!["/data/anime/Hoshizora Relay/Hoshizora Relay - 02.mkv"]);

    // Shoko deleted file 503: episode 1 is no longer a duplicate.
    apply_event(&client, &store, &status, ShokoEvent::FileLocationDeleted { file_id: 503, location_id: 704 }).await.unwrap();
    assert!(store.duplicate_episodes().await.unwrap().is_empty());

    // A file Shoko no longer knows is dropped; an anime Shoko no longer has is removed.
    apply_event(&client, &store, &status, ShokoEvent::FileChanged { file_id: 999, subject: "release:removed".into() }).await.unwrap();
    apply_event(&client, &store, &status, ShokoEvent::AnimeChanged { aid: 9003, reason: "Updated".into(), removed: false }).await.unwrap();
    assert!(store.anime(9003).await.unwrap().is_none());
    apply_event(&client, &store, &status, ShokoEvent::AnimeChanged { aid: 9004, reason: "Removed".into(), removed: true }).await.unwrap();
    assert!(store.anime(9004).await.unwrap().is_none());
    apply_event(&client, &store, &status, ShokoEvent::EpisodeChanged { aid: 9001, eid: 90019, reason: "Removed".into(), removed: true })
        .await
        .unwrap();
    assert_eq!(store.episodes_of(9001).await.unwrap().len(), 3);

    // Suspensions and feeds reach the status board.
    let suspensions: Vec<sonoko_shoko::models::SuspensionProviderStatus> = serde_json::from_str(&fixture("suspension.json")).unwrap();
    apply_event(&client, &store, &status, ShokoEvent::Suspensions(suspensions.clone())).await.unwrap();
    assert_eq!(status.snapshot().anidb.len(), 2);
    let mut lifted = suspensions[1].clone();
    lifted.is_suspended = false;
    apply_event(&client, &store, &status, ShokoEvent::SuspensionChanged(lifted)).await.unwrap();
    assert!(status.snapshot().anidb.iter().all(|provider| !provider.is_suspended));
    apply_event(&client, &store, &status, ShokoEvent::FeedsJoined(vec!["file".into()])).await.unwrap();
    assert_eq!(status.snapshot().signalr_feeds, vec!["file"]);
}
