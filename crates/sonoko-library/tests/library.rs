//! The library over an in-memory store: adding, syncing, merging, splitting, overrides and episode states.

use sonoko_franchise::OverrideAction;
use sonoko_library::{AddOptions, Added, Library};
use sonoko_store::*;

struct Anime {
    aid: i64,
    kind: &'static str,
    start: &'static str,
    eps: i64,
    collected: bool,
}

fn row(anime: &Anime) -> AnimeRow {
    AnimeRow {
        aid: anime.aid,
        kind: anime.kind.into(),
        main_title: format!("Anime {}", anime.aid),
        eps_regular: Some(anime.eps),
        start_date: Some(anime.start.into()),
        end_date: None,
        restricted: false,
        description: None,
        poster_url: None,
        shoko_series_id: anime.collected.then_some(anime.aid + 100),
        titles: vec![],
    }
}

async fn put_anime(store: &Store, anime: &Anime) {
    let mut tx = store.begin().await.unwrap();
    upsert_anime(&mut tx, &row(anime)).await.unwrap();
    for number in 1..=anime.eps {
        let episode = EpisodeRow {
            eid: anime.aid * 100 + number,
            aid: anime.aid,
            ep_type: 1,
            ep_number: number,
            title_en: None,
            title_romaji: None,
            air_date: Some("2000-01-01".into()),
        };
        upsert_episode(&mut tx, &episode).await.unwrap();
    }
    tx.commit().await.unwrap();
}

/// Both directions, as AniDB lists them.
async fn relate(store: &Store, aid: i64, related_aid: i64, kind: &str, reverse: &str) {
    let mut tx = store.begin().await.unwrap();
    upsert_relation(&mut tx, &RelationRow { aid, related_aid, kind: kind.into() }).await.unwrap();
    upsert_relation(&mut tx, &RelationRow { aid: related_aid, related_aid: aid, kind: reverse.into() }).await.unwrap();
    tx.commit().await.unwrap();
}

async fn unrelate(store: &Store, aid: i64, related_aid: i64) {
    sqlx::query("DELETE FROM anidb_relation WHERE (aid = ?1 AND related_aid = ?2) OR (aid = ?2 AND related_aid = ?1)")
        .bind(aid)
        .bind(related_aid)
        .execute(store.pool())
        .await
        .unwrap();
}

async fn give_file(store: &Store, file_id: i64, eid: i64) {
    let mut tx = store.begin().await.unwrap();
    let file = FileRow {
        shoko_file_id: file_id,
        size: 1000,
        release_group: None,
        group: None,
        crc32: None,
        version: Some(1),
        locations: vec![LocationRow {
            location_id: file_id,
            managed_folder_id: 1,
            relative_path: format!("{file_id}.mkv"),
            path: format!("/a/{file_id}.mkv"),
        }],
        episodes: vec![FileEpisodeRow { eid, aid: eid / 100, percent: 100, shoko_episode_id: None }],
    };
    upsert_file(&mut tx, &file).await.unwrap();
    tx.commit().await.unwrap();
}

fn tv(aid: i64, start: &'static str) -> Anime {
    Anime { aid, kind: "tv_series", start, eps: 12, collected: false }
}

async fn entry_aids(store: &Store, franchise_id: i64) -> Vec<i64> {
    store.entries(franchise_id).await.unwrap().into_iter().map(|entry| entry.aid).collect()
}

/// A two-season show with a movie and a side-story OVA.
async fn seed_show(store: &Store) {
    put_anime(store, &tv(1, "2010-01-01")).await;
    put_anime(store, &tv(2, "2011-01-01")).await;
    put_anime(store, &Anime { aid: 3, kind: "movie", start: "2012-01-01", eps: 1, collected: false }).await;
    put_anime(store, &Anime { aid: 4, kind: "ova", start: "2010-06-01", eps: 2, collected: false }).await;
    relate(store, 1, 2, "sequel", "prequel").await;
    relate(store, 2, 3, "sequel", "prequel").await;
    relate(store, 1, 4, "side_story", "parent_story").await;
}

#[tokio::test]
async fn adds_a_franchise_with_seasons_badges_and_episodes() {
    let store = Store::open_in_memory().await.unwrap();
    seed_show(&store).await;
    let library = Library::new(store.clone());

    let Added::Created(outcome) = library.add(2, AddOptions::default()).await.unwrap() else { panic!("not created") };
    assert!(outcome.created);
    let id = outcome.franchise_id;
    let franchise = store.franchise(id).await.unwrap().unwrap();
    assert_eq!(franchise.title, "Anime 1");
    assert_eq!(franchise.anchor_aid, 2);

    let entries = store.entries(id).await.unwrap();
    let summary: Vec<(i64, Option<i64>, Option<&str>)> =
        entries.iter().map(|entry| (entry.aid, entry.season_number, entry.relation_badge.as_deref())).collect();
    assert_eq!(summary, [(1, Some(1), None), (4, None, Some("side_story")), (2, Some(2), None), (3, None, None)]);
    assert!(entries.iter().all(|entry| entry.monitored));

    let episodes = store.franchise_episodes(id).await.unwrap();
    assert_eq!(episodes.len(), 12 + 2 + 12 + 1);
    let absolute: Vec<i64> = episodes.iter().filter(|episode| episode.aid == 2).filter_map(|episode| episode.absolute_number).collect();
    assert_eq!(absolute.first(), Some(&13));
    assert!(episodes.iter().all(|episode| episode.status == "missing"));

    // The same franchise from any of its anime.
    assert_eq!(library.add(3, AddOptions::default()).await.unwrap(), Added::Exists(id));
    assert_eq!(library.add(999, AddOptions::default()).await.unwrap(), Added::NotCached);
}

#[tokio::test]
async fn main_only_monitors_the_main_line_and_files_mark_episodes_had() {
    let store = Store::open_in_memory().await.unwrap();
    seed_show(&store).await;
    let library = Library::new(store.clone());
    let options = AddOptions { monitored: true, monitor_new_entries: "main_only".into() };
    let Added::Created(outcome) = library.add(1, options).await.unwrap() else { panic!() };
    let monitored: Vec<(i64, bool)> =
        store.entries(outcome.franchise_id).await.unwrap().iter().map(|entry| (entry.aid, entry.monitored)).collect();
    assert_eq!(monitored, [(1, true), (4, false), (2, true), (3, false)]);

    give_file(&store, 77, 101).await;
    library.refresh_status().await.unwrap();
    let episodes = store.franchise_episodes(outcome.franchise_id).await.unwrap();
    let first = episodes.iter().find(|episode| episode.eid == 101).unwrap();
    assert_eq!(first.status, "have");
    assert!(first.monitored);
    assert!(!episodes.iter().find(|episode| episode.eid == 401).unwrap().monitored);
}

#[tokio::test]
async fn sync_gives_collected_anime_one_franchise_each() {
    let store = Store::open_in_memory().await.unwrap();
    seed_show(&store).await;
    put_anime(&store, &Anime { aid: 2, kind: "tv_series", start: "2011-01-01", eps: 12, collected: true }).await;
    put_anime(&store, &Anime { aid: 50, kind: "tv_series", start: "2015-01-01", eps: 12, collected: true }).await;
    let library = Library::new(store.clone());

    let summary = library.recompute_all().await.unwrap();
    assert_eq!(summary.created.len(), 2);
    let franchises = store.franchises().await.unwrap();
    assert_eq!(franchises.len(), 2);
    assert_eq!(entry_aids(&store, store.franchise_of(2).await.unwrap().unwrap()).await, [1, 4, 2, 3]);

    // Running again changes nothing.
    let again = library.recompute_all().await.unwrap();
    assert!(again.created.is_empty());
    assert_eq!(store.franchises().await.unwrap().len(), 2);
}

#[tokio::test]
async fn a_new_relation_merges_franchises_into_the_older_one() {
    let store = Store::open_in_memory().await.unwrap();
    put_anime(&store, &tv(1, "2010-01-01")).await;
    put_anime(&store, &tv(2, "2011-01-01")).await;
    let library = Library::new(store.clone());
    let Added::Created(first) = library.add(1, AddOptions::default()).await.unwrap() else { panic!() };
    let Added::Created(second) = library.add(2, AddOptions { monitored: false, ..AddOptions::default() }).await.unwrap() else { panic!() };
    assert_ne!(first.franchise_id, second.franchise_id);

    relate(&store, 1, 2, "sequel", "prequel").await;
    let summary = library.anime_changed(&[2]).await.unwrap();
    assert_eq!(summary.merged, [second.franchise_id]);
    assert!(store.franchise(second.franchise_id).await.unwrap().is_none());
    assert_eq!(entry_aids(&store, first.franchise_id).await, [1, 2]);
    assert_eq!(store.franchise_episodes(first.franchise_id).await.unwrap().len(), 24);
}

#[tokio::test]
async fn a_lost_relation_splits_collected_anime_into_a_new_franchise() {
    let store = Store::open_in_memory().await.unwrap();
    put_anime(&store, &tv(1, "2010-01-01")).await;
    put_anime(&store, &tv(2, "2011-01-01")).await;
    put_anime(&store, &tv(3, "2012-01-01")).await;
    relate(&store, 1, 2, "sequel", "prequel").await;
    relate(&store, 2, 3, "sequel", "prequel").await;
    let library = Library::new(store.clone());
    let options = AddOptions { monitored: false, monitor_new_entries: "none".into() };
    let Added::Created(outcome) = library.add(1, options).await.unwrap() else { panic!() };
    let id = outcome.franchise_id;
    give_file(&store, 9, 301).await;

    unrelate(&store, 2, 3).await;
    library.anime_changed(&[2, 3]).await.unwrap();
    assert_eq!(entry_aids(&store, id).await, [1, 2]);
    let split = store.franchise_of(3).await.unwrap().expect("anime 3 has files, so it keeps a franchise");
    assert_ne!(split, id);
    let split = store.franchise(split).await.unwrap().unwrap();
    assert!(!split.monitored);
    assert_eq!(split.monitor_new_entries, "none");
}

#[tokio::test]
async fn a_lost_relation_drops_uncollected_anime() {
    let store = Store::open_in_memory().await.unwrap();
    put_anime(&store, &tv(1, "2010-01-01")).await;
    put_anime(&store, &tv(2, "2011-01-01")).await;
    relate(&store, 1, 2, "sequel", "prequel").await;
    let library = Library::new(store.clone());
    let Added::Created(outcome) = library.add(1, AddOptions::default()).await.unwrap() else { panic!() };

    unrelate(&store, 1, 2).await;
    let recomputed = library.recompute(outcome.franchise_id).await.unwrap().unwrap();
    assert_eq!(recomputed.removed, [2]);
    assert_eq!(store.franchise_of(2).await.unwrap(), None);
    assert_eq!(store.franchise_episodes(outcome.franchise_id).await.unwrap().len(), 12);
}

#[tokio::test]
async fn overrides_change_the_layout_and_detach_makes_a_franchise() {
    let store = Store::open_in_memory().await.unwrap();
    seed_show(&store).await;
    put_anime(&store, &Anime { aid: 4, kind: "ova", start: "2010-06-01", eps: 2, collected: true }).await;
    let library = Library::new(store.clone());
    let Added::Created(outcome) = library.add(1, AddOptions::default()).await.unwrap() else { panic!() };
    let id = outcome.franchise_id;

    library.add_override(id, None, OverrideAction::Title { text: "Star Relay".into() }).await.unwrap();
    assert_eq!(store.franchise(id).await.unwrap().unwrap().title, "Star Relay");

    let hide = library.add_override(id, Some(3), OverrideAction::Hide {}).await.unwrap();
    let movie = store.entries(id).await.unwrap().into_iter().find(|entry| entry.aid == 3).unwrap();
    assert_eq!(movie.visibility, "hidden");
    assert!(library.delete_override(hide).await.unwrap());
    let movie = store.entries(id).await.unwrap().into_iter().find(|entry| entry.aid == 3).unwrap();
    assert_eq!(movie.visibility, "shown");

    // Bad overrides are refused.
    assert!(library.add_override(id, Some(999), OverrideAction::Hide {}).await.is_err());
    assert!(library.add_override(id, None, OverrideAction::Detach { cuts: vec![] }).await.is_err());

    library.add_override(id, Some(4), OverrideAction::Detach { cuts: vec![] }).await.unwrap();
    assert_eq!(entry_aids(&store, id).await, [1, 2, 3]);
    let own = store.franchise_of(4).await.unwrap().expect("a collected detached anime gets its own franchise");
    assert_ne!(own, id);
    assert_eq!(entry_aids(&store, own).await, [4]);
    // A full recompute keeps both.
    library.recompute_all().await.unwrap();
    assert_eq!(entry_aids(&store, id).await, [1, 2, 3]);
    assert_eq!(entry_aids(&store, own).await, [4]);
}

#[tokio::test]
async fn pin_keeps_an_unrelated_anime_and_preview_saves_nothing() {
    let store = Store::open_in_memory().await.unwrap();
    put_anime(&store, &tv(1, "2010-01-01")).await;
    put_anime(&store, &tv(9, "2020-01-01")).await;
    let library = Library::new(store.clone());

    let layout = library.preview(1).await.unwrap();
    assert_eq!(layout.entries.len(), 1);
    assert!(store.franchises().await.unwrap().is_empty());

    let Added::Created(outcome) = library.add(1, AddOptions::default()).await.unwrap() else { panic!() };
    library.add_override(outcome.franchise_id, Some(9), OverrideAction::Pin {}).await.unwrap();
    assert_eq!(entry_aids(&store, outcome.franchise_id).await, [1, 9]);
    assert_eq!(library.add(9, AddOptions::default()).await.unwrap(), Added::Exists(outcome.franchise_id));
}

#[tokio::test]
async fn edit_and_delete() {
    let store = Store::open_in_memory().await.unwrap();
    put_anime(&store, &tv(1, "2010-01-01")).await;
    let library = Library::new(store.clone());
    let Added::Created(outcome) = library.add(1, AddOptions::default()).await.unwrap() else { panic!() };
    let edit = FranchiseEdit { title_override: Some(Some("Renamed".into())), ..FranchiseEdit::default() };
    assert!(library.edit(outcome.franchise_id, edit).await.unwrap());
    assert_eq!(store.franchise(outcome.franchise_id).await.unwrap().unwrap().title, "Renamed");
    assert!(library.delete(outcome.franchise_id).await.unwrap());
    assert!(!library.delete(outcome.franchise_id).await.unwrap());
    assert_eq!(store.franchise_of(1).await.unwrap(), None);
}

#[tokio::test]
async fn a_franchise_waits_for_uncached_anime_that_would_join() {
    let store = Store::open_in_memory().await.unwrap();
    seed_show(&store).await;
    // Relations to anime Shoko has not cached: a sequel (would join), "other" and an alternative version (would not).
    relate(&store, 3, 50, "sequel", "prequel").await;
    relate(&store, 1, 60, "other", "other").await;
    relate(&store, 2, 70, "alternative_version", "alternative_version").await;
    let library = Library::new(store.clone());
    let Added::Created(outcome) = library.add(1, AddOptions::default()).await.unwrap() else { panic!("not created") };
    let id = outcome.franchise_id;
    assert_eq!(outcome.missing, [50]);

    let waiting = library.waiting(id).await.unwrap();
    assert_eq!(waiting.len(), 1, "{waiting:?}");
    assert_eq!((waiting[0].aid, waiting[0].from_aid, waiting[0].relation.as_str()), (50, 3, "sequel"));
    assert_eq!(waiting[0].requested_at, None);
    assert!(library.waiting(9999).await.unwrap().is_empty());

    // Once Shoko has it, it joins and nothing is waited for.
    put_anime(&store, &tv(50, "2013-01-01")).await;
    relate(&store, 3, 50, "sequel", "prequel").await;
    library.recompute(id).await.unwrap();
    assert!(entry_aids(&store, id).await.contains(&50));
    assert!(library.waiting(id).await.unwrap().is_empty());
}

/// A rebuild that would write the same layout writes nothing (no write lock), and one with something new writes it.
#[tokio::test]
async fn an_unchanged_franchise_is_not_rewritten() {
    let store = Store::open_in_memory().await.unwrap();
    seed_show(&store).await;
    let library = Library::new(store.clone());
    let Added::Created(outcome) = library.add(1, AddOptions::default()).await.unwrap() else { panic!("not created") };
    let id = outcome.franchise_id;
    let absolute = |store: Store| async move {
        sqlx::query_scalar::<_, Option<i64>>("SELECT absolute_number FROM episode_state WHERE eid = 212")
            .fetch_one(store.pool())
            .await
            .unwrap()
    };
    assert_eq!(absolute(store.clone()).await, Some(24));

    // Tamper with what a rebuild writes: an unchanged rebuild leaves it, so nothing was written.
    sqlx::query("UPDATE episode_state SET absolute_number = NULL WHERE eid = 212").execute(store.pool()).await.unwrap();
    library.recompute_all().await.unwrap();
    assert_eq!(absolute(store.clone()).await, None, "an unchanged franchise is skipped");

    // A new episode changes the fingerprint: the franchise is written again.
    let mut tx = store.begin().await.unwrap();
    let episode =
        EpisodeRow { eid: 213, aid: 2, ep_type: 1, ep_number: 13, title_en: None, title_romaji: None, air_date: Some("2000-01-01".into()) };
    upsert_episode(&mut tx, &episode).await.unwrap();
    tx.commit().await.unwrap();
    library.recompute(id).await.unwrap();
    assert_eq!(absolute(store.clone()).await, Some(24));
    let new_state: Option<i64> =
        sqlx::query_scalar("SELECT absolute_number FROM episode_state WHERE eid = 213").fetch_one(store.pool()).await.unwrap();
    assert_eq!(new_state, Some(25));

    // A files-only re-sync refreshes status without rebuilding.
    give_file(&store, 1, 101).await;
    library.files_synced().await.unwrap();
    let had: String = sqlx::query_scalar("SELECT status FROM episode_state WHERE eid = 101").fetch_one(store.pool()).await.unwrap();
    assert_eq!(had, "have");
}
