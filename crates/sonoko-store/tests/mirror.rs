use sonoko_store::*;

fn anime(aid: i64) -> AnimeRow {
    AnimeRow {
        aid,
        kind: "tv_series".into(),
        main_title: format!("Anime {aid}"),
        eps_regular: Some(12),
        start_date: Some("2026-10".into()),
        end_date: None,
        restricted: false,
        description: None,
        poster_url: None,
        shoko_series_id: None,
        titles: vec![TitleRow { kind: "main".into(), lang: "x-jat".into(), title: format!("Anime {aid}") }],
    }
}

fn episode(eid: i64, aid: i64, ep_type: i64, ep_number: i64) -> EpisodeRow {
    EpisodeRow { eid, aid, ep_type, ep_number, title_en: None, title_romaji: None, air_date: None }
}

fn file(id: i64, locations: &[i64], episodes: &[(i64, i64)]) -> FileRow {
    FileRow {
        shoko_file_id: id,
        size: 1000,
        release_group: Some("Group".into()),
        group: Some(GroupRow { gid: 7, name: Some("Group".into()), short_name: Some("G".into()) }),
        crc32: Some("ABCD1234".into()),
        ed2k: None,
        original_filename: None,
        version: Some(1),
        locations: locations
            .iter()
            .map(|&location_id| LocationRow {
                location_id,
                managed_folder_id: 1,
                relative_path: format!("f{location_id}.mkv"),
                path: format!("/data/f{location_id}.mkv"),
            })
            .collect(),
        episodes: episodes
            .iter()
            .map(|&(eid, percent)| FileEpisodeRow { eid, aid: 1, percent, shoko_episode_id: Some(eid + 1000) })
            .collect(),
    }
}

/// The number of migrations: the schema version a new database reaches.
fn migrations() -> i64 {
    std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/migrations")).unwrap().count() as i64
}

#[tokio::test]
async fn migrates_and_counts_an_empty_mirror() {
    let store = Store::open_in_memory().await.unwrap();
    assert_eq!(store.schema_version().await.unwrap(), migrations());
    assert_eq!(store.mirror_counts().await.unwrap(), MirrorCounts::default());
}

#[tokio::test]
async fn opens_a_file_database_in_wal_mode() {
    let dir = std::env::temp_dir().join(format!("sonoko-store-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("sonoko.db");
    let store = Store::open(&path).await.unwrap();
    let mode: String = sqlx::query_scalar("PRAGMA journal_mode").fetch_one(store.pool()).await.unwrap();
    assert_eq!(mode, "wal");
    drop(store);
    // Opening again re-runs no migration.
    let again = Store::open(&path).await.unwrap();
    assert_eq!(again.schema_version().await.unwrap(), migrations());
    again.pool().close().await;
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn anime_upsert_replaces_titles_and_delete_cascades() {
    let store = Store::open_in_memory().await.unwrap();
    let mut tx = store.begin().await.unwrap();
    let mut row = anime(1);
    upsert_anime(&mut tx, &row).await.unwrap();
    row.titles = vec![TitleRow { kind: "official".into(), lang: "en".into(), title: "Star Relay".into() }];
    row.main_title = "Renamed".into();
    upsert_anime(&mut tx, &row).await.unwrap();
    upsert_episode(&mut tx, &episode(10, 1, 1, 1)).await.unwrap();
    upsert_relation(&mut tx, &RelationRow { aid: 1, related_aid: 2, kind: "sequel".into() }).await.unwrap();
    tx.commit().await.unwrap();

    assert_eq!(store.anime(1).await.unwrap().unwrap(), row);

    let mut tx = store.begin().await.unwrap();
    assert!(delete_anime(&mut tx, 1).await.unwrap());
    tx.commit().await.unwrap();
    assert_eq!(store.mirror_counts().await.unwrap(), MirrorCounts::default());
}

#[tokio::test]
async fn skips_relations_and_episodes_of_unknown_anime() {
    let store = Store::open_in_memory().await.unwrap();
    let mut tx = store.begin().await.unwrap();
    upsert_anime(&mut tx, &anime(1)).await.unwrap();
    assert!(upsert_relation(&mut tx, &RelationRow { aid: 1, related_aid: 99, kind: "sequel".into() }).await.unwrap());
    assert!(!upsert_relation(&mut tx, &RelationRow { aid: 99, related_aid: 1, kind: "prequel".into() }).await.unwrap());
    assert!(!upsert_episode(&mut tx, &episode(5, 99, 1, 1)).await.unwrap());
    tx.commit().await.unwrap();
    let counts = store.mirror_counts().await.unwrap();
    assert_eq!((counts.relations, counts.episodes), (1, 0));
}

#[tokio::test]
async fn renumbered_episode_frees_its_slot_and_specials_are_counted() {
    let store = Store::open_in_memory().await.unwrap();
    let mut tx = store.begin().await.unwrap();
    upsert_anime(&mut tx, &anime(1)).await.unwrap();
    upsert_episode(&mut tx, &episode(10, 1, 1, 1)).await.unwrap();
    // AniDB gave number 1 to a new episode.
    upsert_episode(&mut tx, &episode(11, 1, 1, 1)).await.unwrap();
    replace_episodes(&mut tx, 1, &[episode(11, 1, 1, 1), episode(12, 1, 2, 1), episode(13, 1, 2, 2)]).await.unwrap();
    tx.commit().await.unwrap();
    let eids: Vec<i64> = store.episodes_of(1).await.unwrap().iter().map(|e| e.eid).collect();
    assert_eq!(eids, vec![11, 12, 13]);
    let specials: i64 = sqlx::query_scalar("SELECT eps_special FROM anidb_anime WHERE aid = 1").fetch_one(store.pool()).await.unwrap();
    assert_eq!(specials, 2);
}

#[tokio::test]
async fn file_upsert_tracks_locations_links_and_duplicates() {
    let store = Store::open_in_memory().await.unwrap();
    let mut tx = store.begin().await.unwrap();
    upsert_anime(&mut tx, &anime(1)).await.unwrap();
    upsert_episode(&mut tx, &episode(10, 1, 1, 1)).await.unwrap();
    upsert_file(&mut tx, &file(500, &[1, 2], &[(10, 100)])).await.unwrap();
    upsert_file(&mut tx, &file(501, &[3], &[(10, 100)])).await.unwrap();
    // A file split over two parts adds up to a whole episode.
    upsert_file(&mut tx, &file(502, &[4], &[(11, 50), (11, 50)])).await.unwrap();
    tx.commit().await.unwrap();

    assert_eq!(store.file_paths(500).await.unwrap(), vec!["/data/f1.mkv", "/data/f2.mkv"]);
    assert_eq!(store.file_episodes(502).await.unwrap(), vec![(11, 100)]);
    assert_eq!(store.shoko_episode_id(10).await.unwrap(), Some(1010));
    assert_eq!(store.duplicate_episodes().await.unwrap(), vec![(10, 2)]);

    // One location of 500 goes: the file still holds the episode.
    let mut tx = store.begin().await.unwrap();
    delete_location(&mut tx, 500, 1).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(store.file_paths(500).await.unwrap(), vec!["/data/f2.mkv"]);
    assert_eq!(store.duplicate_episodes().await.unwrap(), vec![(10, 2)]);

    // Its last location goes: the links go with it.
    let mut tx = store.begin().await.unwrap();
    delete_location(&mut tx, 500, 2).await.unwrap();
    tx.commit().await.unwrap();
    assert!(store.file_episodes(500).await.unwrap().is_empty());
    assert!(store.duplicate_episodes().await.unwrap().is_empty());

    // A re-read file that moved replaces its old location.
    let mut tx = store.begin().await.unwrap();
    upsert_file(&mut tx, &file(501, &[9], &[(10, 100)])).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(store.file_paths(501).await.unwrap(), vec!["/data/f9.mkv"]);
    let counts = store.mirror_counts().await.unwrap();
    assert_eq!((counts.files, counts.file_locations), (2, 2));
}

#[tokio::test]
async fn sweep_removes_only_rows_older_than_the_run() {
    let store = Store::open_in_memory().await.unwrap();
    let mut tx = store.begin().await.unwrap();
    upsert_anime(&mut tx, &anime(1)).await.unwrap();
    tx.commit().await.unwrap();
    let run_started = now();
    let mut tx = store.begin().await.unwrap();
    upsert_anime(&mut tx, &anime(2)).await.unwrap();
    assert_eq!(sweep_stale(&mut tx, MirrorTable::Anime, &run_started).await.unwrap(), 1);
    tx.commit().await.unwrap();
    assert!(store.anime(1).await.unwrap().is_none());
    assert!(store.anime(2).await.unwrap().is_some());
}

#[tokio::test]
async fn folders_and_cursors() {
    let store = Store::open_in_memory().await.unwrap();
    let mut tx = store.begin().await.unwrap();
    let library = FolderRow { id: 1, name: "Library".into(), path: "/data/anime".into(), drop_source: false, drop_destination: true };
    let drop = FolderRow { id: 2, name: "Drop".into(), path: "/data/drop".into(), drop_source: true, drop_destination: false };
    replace_folders(&mut tx, &[library.clone(), drop]).await.unwrap();
    replace_folders(&mut tx, std::slice::from_ref(&library)).await.unwrap();
    set_cursor(&mut tx, "mirror.step", "anime:2").await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(store.folders().await.unwrap(), vec![library]);
    assert_eq!(store.cursor("mirror.step").await.unwrap().as_deref(), Some("anime:2"));
    store.set_cursor("mirror.step", "files:1").await.unwrap();
    assert_eq!(store.cursor("mirror.step").await.unwrap().as_deref(), Some("files:1"));
}

#[test]
fn times_sort_as_text() {
    let early = format_time(time::macros::datetime!(2026-12-16 09:00:00.5 UTC));
    let late = format_time(time::macros::datetime!(2026-12-16 09:00:05 UTC));
    assert_eq!(early, "2026-12-16T09:00:00.500000Z");
    assert!(early < late);
}
