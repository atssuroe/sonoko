//! Live sync: what each Shoko event does to the mirror.
//!
//! Every handler re-reads the current state from Shoko instead of trusting the
//! event's payload, so applying an event twice, late or out of order is safe.

use sonoko_shoko::{ShokoClient, ShokoEvent};
use sonoko_store::Store;
use tracing::{debug, trace};

use crate::map;
use crate::mirror::MirrorError;
use crate::status::StatusBoard;

/// Applies one event to the mirror and the status board.
pub async fn apply_event(client: &ShokoClient, store: &Store, status: &StatusBoard, event: ShokoEvent) -> Result<(), MirrorError> {
    match event {
        ShokoEvent::FeedsJoined(feeds) => status.update(|status| status.signalr_feeds = feeds),
        ShokoEvent::AnimeChanged { aid, removed: true, .. } => {
            debug!(aid, "Shoko removed an anime");
            let mut tx = store.begin().await?;
            sonoko_store::delete_anime(&mut tx, aid).await?;
            tx.commit().await?;
        }
        ShokoEvent::AnimeChanged { aid, reason, .. } => {
            debug!(aid, reason, "Shoko changed an anime");
            refresh_anime(client, store, aid).await?;
        }
        ShokoEvent::EpisodeChanged { aid, eid, reason, removed } => {
            debug!(aid, eid, reason, "Shoko changed an episode");
            if removed {
                remove_episode(store, eid).await?;
            } else if store.anime(aid).await?.is_some() {
                let episodes = client.anime_episodes(aid).await?.unwrap_or_default();
                let rows: Vec<_> = episodes.iter().map(map::episode_row).collect();
                let mut tx = store.begin().await?;
                sonoko_store::replace_episodes(&mut tx, aid, &rows).await?;
                tx.commit().await?;
            } else {
                refresh_anime(client, store, aid).await?;
            }
        }
        ShokoEvent::FileChanged { file_id, subject } => {
            debug!(file_id, subject, "Shoko changed a file");
            let file = client.file(file_id).await?;
            let mut tx = store.begin().await?;
            match file {
                Some(file) => sonoko_store::upsert_file(&mut tx, &map::file_row(&file)).await?,
                None => sonoko_store::delete_file(&mut tx, file_id).await?,
            }
            tx.commit().await?;
        }
        ShokoEvent::FileLocationDeleted { file_id, location_id } => {
            debug!(file_id, location_id, "Shoko deleted a file location");
            let mut tx = store.begin().await?;
            sonoko_store::delete_location(&mut tx, file_id, location_id).await?;
            tx.commit().await?;
        }
        ShokoEvent::FoldersChanged => {
            let folders: Vec<_> = client.managed_folders().await?.iter().map(map::folder_row).collect();
            let mut tx = store.begin().await?;
            sonoko_store::replace_folders(&mut tx, &folders).await?;
            tx.commit().await?;
        }
        ShokoEvent::Suspensions(all) => status.set_suspensions(all),
        ShokoEvent::SuspensionChanged(changed) => status.update_suspension(changed),
        ShokoEvent::Ignored(name) => trace!(name, "ignored Shoko event"),
    }
    Ok(())
}

/// Re-reads one anime, its relations and its episodes from Shoko (or removes it when Shoko no longer has it).
pub async fn refresh_anime(client: &ShokoClient, store: &Store, aid: i64) -> Result<(), MirrorError> {
    let Some(anime) = client.anidb_anime(aid).await? else {
        let mut tx = store.begin().await?;
        sonoko_store::delete_anime(&mut tx, aid).await?;
        tx.commit().await?;
        return Ok(());
    };
    let relations: Vec<_> = client.anime_relations(aid).await?.unwrap_or_default().iter().filter_map(map::relation_row).collect();
    let episodes: Vec<_> = client.anime_episodes(aid).await?.unwrap_or_default().iter().map(map::episode_row).collect();
    let mut tx = store.begin().await?;
    sonoko_store::upsert_anime(&mut tx, &map::anime_row(&anime)).await?;
    sonoko_store::replace_relations(&mut tx, aid, &relations).await?;
    sonoko_store::replace_episodes(&mut tx, aid, &episodes).await?;
    tx.commit().await?;
    Ok(())
}

async fn remove_episode(store: &Store, eid: i64) -> Result<(), MirrorError> {
    let mut tx = store.begin().await?;
    sonoko_store::delete_episode(&mut tx, eid).await?;
    tx.commit().await?;
    Ok(())
}
