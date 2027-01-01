//! Pictures chosen on the Artwork page (see migrations 0024, 0025, 0027 and 0028).

use sqlx::Row;
use sqlx::sqlite::SqliteRow;

use crate::{Result, Store, now};

/// One change of a picture. `data` (an upload's bytes) is only written, and read by what needs it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ArtworkChange {
    pub id: i64,
    pub at: String,
    /// The franchise holding `aid`, else the one it was made in. 0 when both are gone.
    pub franchise_id: i64,
    pub aid: Option<i64>,
    /// Some items' own picture, which only Sonoko keeps.
    pub own: bool,
    /// Chosen for a show or collection of several anime.
    pub wide: bool,
    pub target: String,
    pub slot: String,
    pub entry_kind: String,
    pub entry_id: String,
    pub uid: String,
    pub source: String,
    pub content_type: String,
    pub data: Option<Vec<u8>>,
    pub previous_uid: Option<String>,
    pub previous_link_json: Option<String>,
    pub items_json: String,
    pub state: String,
    /// The set it was applied with.
    pub batch: Option<i64>,
    /// The site's ID of a set's picture.
    pub remote_id: Option<String>,
}

/// A set being followed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FollowedSet {
    pub id: i64,
    pub label: String,
    pub set_kind: String,
    pub set_id: i64,
    /// 0 when its franchise is gone.
    pub franchise_id: i64,
    pub declined_json: String,
}

/// A set applied, and what became of its pictures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtworkBatch {
    pub id: i64,
    pub at: String,
    pub label: String,
    /// Its pictures by slot, and how many there are.
    pub slots: Vec<(String, i64)>,
    /// Those still in force, which undo puts back.
    pub standing: i64,
    pub undone: i64,
    pub follow: bool,
    /// Pictures Sonoko filled in, not a set.
    pub fill: bool,
}

/// The franchise a change belongs to now.
const FRANCHISE: &str =
    "COALESCE((SELECT entry.franchise_id FROM franchise_entry AS entry WHERE entry.aid = artwork_change.aid), franchise_id, 0)";
/// A column added here belongs in the index `artwork_change_listed` too, or the lists read through every picture again.
const COLUMNS: &str = "aid, own, wide, target, slot, entry_kind, entry_id, uid, source, content_type, previous_uid, previous_link_json, items_json, state, batch_id, remote_id";

/// What [`change`] reads.
fn columns() -> String {
    format!("id, at, {FRANCHISE}, {COLUMNS}")
}

/// The choices in force, newest first: all, or only items' own. From the index alone, as they are read for every picture
/// that is set and the rows hold the pictures.
fn standing_sql(own: bool) -> String {
    format!(
        "SELECT {} FROM artwork_change INDEXED BY artwork_change_listed WHERE {}state <> 'undone'
             AND id = (SELECT MAX(id) FROM artwork_change AS other WHERE other.target = artwork_change.target
                       AND other.slot = artwork_change.slot AND other.state <> 'undone') ORDER BY id DESC",
        columns(),
        if own { "own = 1 AND " } else { "" }
    )
}

/// An item with a picture of its own, as Sonoko last left it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtworkPut {
    pub change_id: i64,
    pub jellyfin_id: String,
    pub tag: Option<String>,
    pub lost_at: Option<String>,
}

fn change(row: &SqliteRow) -> ArtworkChange {
    ArtworkChange {
        id: row.get(0),
        at: row.get(1),
        franchise_id: row.get(2),
        aid: row.get(3),
        own: row.get(4),
        wide: row.get(5),
        target: row.get(6),
        slot: row.get(7),
        entry_kind: row.get(8),
        entry_id: row.get(9),
        uid: row.get(10),
        source: row.get(11),
        content_type: row.get(12),
        data: None,
        previous_uid: row.get(13),
        previous_link_json: row.get(14),
        items_json: row.get(15),
        state: row.get(16),
        batch: row.get(17),
        remote_id: row.get(18),
    }
}

impl Store {
    /// Records a change about to be made, as pending. Answers its ID.
    pub async fn add_artwork_change(&self, change: &ArtworkChange) -> Result<i64> {
        Ok(sqlx::query(
            "INSERT INTO artwork_change (at, franchise_id, aid, own, wide, target, slot, entry_kind, entry_id, uid, source, content_type, data,
                                         previous_uid, previous_link_json, items_json, batch_id, remote_id, state)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'pending')",
        )
        .bind(now())
        .bind(change.franchise_id)
        .bind(change.aid)
        .bind(change.own)
        .bind(change.wide)
        .bind(&change.target)
        .bind(&change.slot)
        .bind(&change.entry_kind)
        .bind(&change.entry_id)
        .bind(&change.uid)
        .bind(&change.source)
        .bind(&change.content_type)
        .bind(&change.data)
        .bind(&change.previous_uid)
        .bind(&change.previous_link_json)
        .bind(&change.items_json)
        .bind(change.batch)
        .bind(&change.remote_id)
        .execute(self.pool())
        .await?
        .last_insert_rowid())
    }

    pub async fn set_artwork_change_state(&self, id: i64, state: &str) -> Result<()> {
        sqlx::query("UPDATE artwork_change SET state = ? WHERE id = ?").bind(state).bind(id).execute(self.pool()).await?;
        Ok(())
    }

    /// Forgets a change that never took place.
    pub async fn delete_artwork_change(&self, id: i64) -> Result<()> {
        sqlx::query("DELETE FROM artwork_change WHERE id = ?").bind(id).execute(self.pool()).await?;
        Ok(())
    }

    pub async fn artwork_change(&self, id: i64) -> Result<Option<ArtworkChange>> {
        let sql = format!("SELECT {} FROM artwork_change WHERE id = ?", columns());
        Ok(sqlx::query(&sql).bind(id).fetch_optional(self.pool()).await?.as_ref().map(change))
    }

    /// The newest change of a slot that still stands: the choice in force, and the only one that can be undone.
    pub async fn standing_artwork_change(&self, target: &str, slot: &str) -> Result<Option<i64>> {
        Ok(sqlx::query_scalar("SELECT MAX(id) FROM artwork_change WHERE target = ? AND slot = ? AND state <> 'undone'")
            .bind(target)
            .bind(slot)
            .fetch_one(self.pool())
            .await?)
    }

    /// The pictures of items' own that stand, newest first.
    pub async fn own_artwork(&self) -> Result<Vec<ArtworkChange>> {
        Ok(sqlx::query(&standing_sql(true)).fetch_all(self.pool()).await?.iter().map(change).collect())
    }

    /// The choice that stood for the same slot before this one, if it still would.
    pub async fn artwork_change_before(&self, change_made: &ArtworkChange) -> Result<Option<ArtworkChange>> {
        let sql = format!(
            "SELECT {} FROM artwork_change WHERE target = ? AND slot = ? AND id < ? AND state <> 'undone' ORDER BY id DESC LIMIT 1",
            columns()
        );
        let query = sqlx::query(&sql).bind(&change_made.target).bind(&change_made.slot).bind(change_made.id);
        Ok(query.fetch_optional(self.pool()).await?.as_ref().map(change))
    }

    pub async fn add_artwork_batch(&self, label: &str, source: &str, set_kind: &str, set_id: i64) -> Result<i64> {
        let sql = "INSERT INTO artwork_batch (at, label, source, set_kind, set_id) VALUES (?, ?, ?, ?, ?)";
        let query = sqlx::query(sql).bind(now()).bind(label).bind(source).bind(set_kind).bind(set_id);
        Ok(query.execute(self.pool()).await?.last_insert_rowid())
    }

    /// The batches of pictures Sonoko filled in by itself (`set_kind` `fill`).
    pub async fn artwork_fills(&self) -> Result<Vec<i64>> {
        Ok(sqlx::query_scalar("SELECT id FROM artwork_batch WHERE set_kind = 'fill'").fetch_all(self.pool()).await?)
    }

    pub async fn delete_artwork_batch(&self, id: i64) -> Result<()> {
        sqlx::query("DELETE FROM artwork_batch WHERE id = ?").bind(id).execute(self.pool()).await?;
        Ok(())
    }

    /// A set's changes that stand, newest first: undone in that order each finds what it left.
    pub async fn artwork_batch_standing(&self, id: i64) -> Result<Vec<i64>> {
        let sql = "SELECT id FROM artwork_change WHERE batch_id = ? AND state <> 'undone'
             AND id = (SELECT MAX(id) FROM artwork_change AS other WHERE other.target = artwork_change.target
                       AND other.slot = artwork_change.slot AND other.state <> 'undone') ORDER BY id DESC";
        Ok(sqlx::query_scalar(sql).bind(id).fetch_all(self.pool()).await?)
    }

    /// Follows a set, or stops. `declined`: the places to leave alone, when that is said anew.
    pub async fn follow_artwork_batch(&self, id: i64, follow: bool, declined: Option<&str>) -> Result<bool> {
        let sql = "UPDATE artwork_batch SET follow = ?, declined_json = COALESCE(?, declined_json) WHERE id = ?";
        Ok(sqlx::query(sql).bind(follow).bind(declined).bind(id).execute(self.pool()).await?.rows_affected() > 0)
    }

    /// The sets being followed, oldest first: the later one has the last word.
    pub async fn followed_artwork(&self) -> Result<Vec<FollowedSet>> {
        let sql = format!(
            "SELECT id, label, set_kind, set_id, declined_json,
                    COALESCE((SELECT {FRANCHISE} FROM artwork_change WHERE batch_id = artwork_batch.id ORDER BY id DESC LIMIT 1), 0)
             FROM artwork_batch WHERE follow = 1 ORDER BY id"
        );
        let rows = sqlx::query(&sql).fetch_all(self.pool()).await?;
        Ok(rows
            .iter()
            .map(|row| FollowedSet {
                id: row.get(0),
                label: row.get(1),
                set_kind: row.get(2),
                set_id: row.get(3),
                declined_json: row.get(4),
                franchise_id: row.get(5),
            })
            .collect())
    }

    /// The slots a set was used for.
    pub async fn artwork_batch_slots(&self, id: i64) -> Result<Vec<String>> {
        Ok(sqlx::query_scalar("SELECT DISTINCT slot FROM artwork_change WHERE batch_id = ?").bind(id).fetch_all(self.pool()).await?)
    }

    pub async fn artwork_batch_label(&self, id: i64) -> Result<Option<String>> {
        Ok(sqlx::query_scalar("SELECT label FROM artwork_batch WHERE id = ?").bind(id).fetch_optional(self.pool()).await?)
    }

    /// The sets applied to a franchise, newest first.
    pub async fn artwork_batches(&self, franchise_id: i64, limit: i64) -> Result<Vec<ArtworkBatch>> {
        let sql = format!(
            "SELECT DISTINCT batch.id, batch.at, batch.label, batch.follow, batch.set_kind = 'fill' FROM artwork_batch AS batch JOIN artwork_change ON batch_id = batch.id
             WHERE {FRANCHISE} = ? ORDER BY batch.id DESC LIMIT ?"
        );
        let mut batches = Vec::new();
        for row in sqlx::query(&sql).bind(franchise_id).bind(limit).fetch_all(self.pool()).await? {
            let id: i64 = row.get(0);
            let slots = sqlx::query("SELECT slot, COUNT(*), SUM(state = 'undone') FROM artwork_change WHERE batch_id = ? GROUP BY slot")
                .bind(id)
                .fetch_all(self.pool())
                .await?;
            batches.push(ArtworkBatch {
                id,
                at: row.get(1),
                label: row.get(2),
                standing: self.artwork_batch_standing(id).await?.len() as i64,
                undone: slots.iter().map(|row| row.get::<i64, _>(2)).sum(),
                follow: row.get(3),
                fill: row.get(4),
                slots: slots.iter().map(|row| (row.get(0), row.get(1))).collect(),
            });
        }
        Ok(batches)
    }

    /// Every choice in force, newest first.
    pub async fn standing_artwork(&self) -> Result<Vec<ArtworkChange>> {
        Ok(sqlx::query(&standing_sql(false)).fetch_all(self.pool()).await?.iter().map(change).collect())
    }

    /// The TMDB show and season set by hand for an anime.
    pub async fn anime_tmdb_season(&self, aid: i64) -> Result<Option<(i64, i64)>> {
        let row = sqlx::query("SELECT tmdb_show_id, season_number FROM anime_tmdb_season WHERE aid = ?").bind(aid);
        Ok(row.fetch_optional(self.pool()).await?.map(|row| (row.get(0), row.get(1))))
    }

    /// Sets it, or with `None` leaves it to the episodes again.
    pub async fn set_anime_tmdb_season(&self, aid: i64, season: Option<(i64, i64)>) -> Result<()> {
        match season {
            Some((show, number)) => {
                sqlx::query("INSERT OR REPLACE INTO anime_tmdb_season (aid, tmdb_show_id, season_number) VALUES (?, ?, ?)")
                    .bind(aid)
                    .bind(show)
                    .bind(number)
            }
            None => sqlx::query("DELETE FROM anime_tmdb_season WHERE aid = ?").bind(aid),
        }
        .execute(self.pool())
        .await?;
        Ok(())
    }

    /// Whether any choice that Shoko keeps stands.
    pub async fn has_shared_artwork(&self) -> Result<bool> {
        Ok(sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM artwork_change WHERE own = 0 AND state <> 'undone')")
            .fetch_one(self.pool())
            .await?)
    }

    /// A change's picture, when Sonoko has it.
    pub async fn artwork_data(&self, id: i64) -> Result<Option<Vec<u8>>> {
        Ok(sqlx::query_scalar("SELECT data FROM artwork_change WHERE id = ?").bind(id).fetch_optional(self.pool()).await?.flatten())
    }

    /// Notes that a picture's show or collection holds several anime now.
    pub async fn widen_artwork_change(&self, id: i64) -> Result<()> {
        sqlx::query("UPDATE artwork_change SET wide = 1 WHERE id = ?").bind(id).execute(self.pool()).await?;
        Ok(())
    }

    /// Ends every choice standing for a slot of a target.
    pub async fn end_artwork_changes(&self, target: &str, slot: &str) -> Result<()> {
        sqlx::query("UPDATE artwork_change SET state = 'undone' WHERE target = ? AND slot = ?")
            .bind(target)
            .bind(slot)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    pub async fn artwork_puts(&self) -> Result<Vec<ArtworkPut>> {
        let rows = sqlx::query("SELECT change_id, jellyfin_id, tag, lost_at FROM artwork_put").fetch_all(self.pool()).await?;
        Ok(rows
            .iter()
            .map(|row| ArtworkPut { change_id: row.get(0), jellyfin_id: row.get(1), tag: row.get(2), lost_at: row.get(3) })
            .collect())
    }

    pub async fn set_artwork_put(&self, put: &ArtworkPut) -> Result<()> {
        sqlx::query(
            "INSERT INTO artwork_put (change_id, jellyfin_id, tag, lost_at) VALUES (?, ?, ?, ?)
             ON CONFLICT (change_id, jellyfin_id) DO UPDATE SET tag = excluded.tag, lost_at = excluded.lost_at",
        )
        .bind(put.change_id)
        .bind(&put.jellyfin_id)
        .bind(&put.tag)
        .bind(&put.lost_at)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    pub async fn delete_artwork_put(&self, change_id: i64, jellyfin_id: &str) -> Result<()> {
        sqlx::query("DELETE FROM artwork_put WHERE change_id = ? AND jellyfin_id = ?")
            .bind(change_id)
            .bind(jellyfin_id)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// The anime of each Shoko series Sonoko knows, by the series' ID.
    pub async fn anime_by_shoko_series(&self) -> Result<std::collections::HashMap<i64, i64>> {
        let sql = "SELECT shoko_series_id, aid FROM anidb_anime WHERE shoko_series_id IS NOT NULL";
        Ok(sqlx::query(sql).fetch_all(self.pool()).await?.iter().map(|row| (row.get(0), row.get(1))).collect())
    }

    /// The AniDB episode of a Shoko episode.
    pub async fn episode_by_shoko_episode(&self, shoko_episode_id: i64) -> Result<Option<i64>> {
        Ok(sqlx::query_scalar("SELECT eid FROM anidb_episode WHERE shoko_episode_id = ?")
            .bind(shoko_episode_id)
            .fetch_optional(self.pool())
            .await?)
    }

    /// A franchise's changes made one by one, newest first, each with whether it is the one standing for its slot.
    pub async fn artwork_changes(&self, franchise_id: i64, limit: i64) -> Result<Vec<(ArtworkChange, bool)>> {
        let sql = format!(
            "SELECT {}, state <> 'undone' AND id = (SELECT MAX(id) FROM artwork_change AS other
                 WHERE other.target = artwork_change.target AND other.slot = artwork_change.slot AND other.state <> 'undone')
             FROM artwork_change WHERE {FRANCHISE} = ? AND batch_id IS NULL ORDER BY id DESC LIMIT ?",
            columns()
        );
        let rows = sqlx::query(&sql).bind(franchise_id).bind(limit).fetch_all(self.pool()).await?;
        Ok(rows.iter().map(|row| (change(row), row.get(19))).collect())
    }

    /// Drops changes older than `before` that no longer stand. Answers how many, and the item lists of all that stay (which
    /// name the kept picture files).
    pub async fn prune_artwork_changes(&self, before: &str) -> Result<(u64, Vec<String>)> {
        let removed = sqlx::query(
            "DELETE FROM artwork_change WHERE at < ? AND (state = 'undone' OR id <> (SELECT MAX(id) FROM artwork_change AS other
                 WHERE other.target = artwork_change.target AND other.slot = artwork_change.slot AND other.state <> 'undone'))",
        )
        .bind(before)
        .execute(self.pool())
        .await?
        .rows_affected();
        Ok((removed, sqlx::query_scalar("SELECT items_json FROM artwork_change").fetch_all(self.pool()).await?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(target: &str) -> ArtworkChange {
        ArtworkChange {
            franchise_id: 1,
            own: true,
            target: target.into(),
            slot: "logo".into(),
            entry_kind: "anidb".into(),
            entry_id: "1".into(),
            source: "TMDB".into(),
            content_type: "image/png".into(),
            data: Some(vec![7; 300_000]),
            items_json: "[]".into(),
            ..Default::default()
        }
    }

    /// The lists are read for every picture set, so they must not read through the pictures, which are in the same rows.
    #[tokio::test]
    async fn the_lists_of_chosen_pictures_never_read_the_pictures() {
        let store = Store::open_in_memory().await.unwrap();
        sqlx::query("INSERT INTO franchise (id, anchor_aid, title, quality_profile_id, added_at) VALUES (1, 1, 'Show', 1, 'now')")
            .execute(store.pool())
            .await
            .unwrap();
        let first = store.add_artwork_change(&picture("show:anidb:1")).await.unwrap();
        let second = store.add_artwork_change(&picture("show:anidb:1")).await.unwrap();
        let other = store.add_artwork_change(&picture("show:anidb:2")).await.unwrap();
        let ids = |changes: Vec<ArtworkChange>| changes.iter().map(|change| change.id).collect::<Vec<_>>();
        assert_eq!(ids(store.own_artwork().await.unwrap()), [other, second], "the newest of each, newest first");
        store.set_artwork_change_state(second, "undone").await.unwrap();
        assert_eq!(ids(store.own_artwork().await.unwrap()), [other, first]);
        assert_eq!(ids(store.standing_artwork().await.unwrap()), [other, first]);

        for sql in [standing_sql(true), standing_sql(false)] {
            let plan: Vec<(i64, i64, i64, String)> =
                sqlx::query_as(&format!("EXPLAIN QUERY PLAN {sql}")).fetch_all(store.pool()).await.unwrap();
            let of_changes: Vec<&String> =
                plan.iter().map(|(.., step)| step).filter(|step| step.contains("artwork_change") || step.contains("other")).collect();
            assert!(of_changes.len() == 2 && of_changes.iter().all(|step| step.contains("COVERING INDEX")), "{plan:?}");
        }
    }
}
