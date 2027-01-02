//! The records behind link repair: changes, marks, and the files outside the library.

use sonoko_store::*;

#[tokio::test]
async fn changes_are_open_until_they_end() {
    let store = Store::open_in_memory().await.unwrap();
    let change = LinkChange { kind: "restore".into(), aid: 7, eid: 710, old_eids: vec![701], ..LinkChange::default() };
    let id = store.insert_link_change(&change).await.unwrap();
    for (state, open) in [("started", 1), ("moved", 1), ("waiting", 1), ("done", 0), ("undone", 0), ("failed", 0)] {
        store.set_link_change_state(id, state, None).await.unwrap();
        assert_eq!(store.open_link_changes().await.unwrap().len(), open, "{state}");
    }
    let saved = store.link_change(id).await.unwrap().unwrap();
    assert_eq!((saved.old_eids, saved.eid, saved.updated_at.is_empty()), (vec![701], 710, false));
}

/// A mark goes with the file's contents, and holds for the episode it was made for.
#[tokio::test]
async fn a_mark_is_kept_by_hash_and_size() {
    let store = Store::open_in_memory().await.unwrap();
    store.mark_link("AA11", 10, Some(701)).await.unwrap();
    store.mark_link("AA11", 10, Some(702)).await.unwrap();
    assert_eq!(store.link_marks().await.unwrap().into_values().collect::<Vec<_>>(), [702]);
    store.mark_link("AA11", 10, None).await.unwrap();
    assert!(store.link_marks().await.unwrap().is_empty());
}

/// Listing a file again keeps what is known of it, and an episode is held back while one file holds it back.
#[tokio::test]
async fn files_outside_the_library_hold_their_episodes() {
    let store = Store::open_in_memory().await.unwrap();
    let file = |path: &str, hold: &[i64]| DumpFile {
        folder: "dump".into(),
        path: path.into(),
        size: 5,
        modified_at: "2026-01-01T00:00:00Z".into(),
        hold_eids: hold.to_vec(),
        ..DumpFile::default()
    };
    let first = store.save_dump_file(&file("/dump/a.mkv", &[1, 2])).await.unwrap();
    store.save_dump_file(&file("/dump/b.mkv", &[2])).await.unwrap();
    assert_eq!(store.held_episodes().await.unwrap(), [1, 2].into());
    store.set_dump_file_ignored(first, true).await.unwrap();
    assert!(store.dump_file(first).await.unwrap().unwrap().ignored);
    store.delete_dump_file(first).await.unwrap();
    assert_eq!(store.held_episodes().await.unwrap(), [2].into());
}
