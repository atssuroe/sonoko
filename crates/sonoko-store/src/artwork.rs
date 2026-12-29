//! Pictures chosen on the Artwork page (see migration 0024).

use sqlx::Row;
use sqlx::sqlite::SqliteRow;

use crate::{Result, Store, now};

/// One change of a picture. `data` (an upload's bytes) is only written, and read by what needs it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ArtworkChange {
    pub id: i64,
    pub at: String,
    pub franchise_id: i64,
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
}

const COLUMNS: &str = "id, at, franchise_id, target, slot, entry_kind, entry_id, uid, source, content_type, previous_uid, previous_link_json, items_json, state";

fn change(row: &SqliteRow) -> ArtworkChange {
    ArtworkChange {
        id: row.get(0),
        at: row.get(1),
        franchise_id: row.get(2),
        target: row.get(3),
        slot: row.get(4),
        entry_kind: row.get(5),
        entry_id: row.get(6),
        uid: row.get(7),
        source: row.get(8),
        content_type: row.get(9),
        data: None,
        previous_uid: row.get(10),
        previous_link_json: row.get(11),
        items_json: row.get(12),
        state: row.get(13),
    }
}

impl Store {
    /// Records a change about to be made, as pending. Answers its ID.
    pub async fn add_artwork_change(&self, change: &ArtworkChange) -> Result<i64> {
        Ok(sqlx::query(
            "INSERT INTO artwork_change (at, franchise_id, target, slot, entry_kind, entry_id, uid, source, content_type, data,
                                         previous_uid, previous_link_json, items_json, state)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'pending')",
        )
        .bind(now())
        .bind(change.franchise_id)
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
        let sql = format!("SELECT {COLUMNS} FROM artwork_change WHERE id = ?");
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

    /// A franchise's changes, newest first, each with whether it is the one standing for its slot.
    pub async fn artwork_changes(&self, franchise_id: i64, limit: i64) -> Result<Vec<(ArtworkChange, bool)>> {
        let sql = format!(
            "SELECT {COLUMNS}, state <> 'undone' AND id = (SELECT MAX(id) FROM artwork_change AS other
                 WHERE other.target = artwork_change.target AND other.slot = artwork_change.slot AND other.state <> 'undone')
             FROM artwork_change WHERE franchise_id = ? ORDER BY id DESC LIMIT ?"
        );
        let rows = sqlx::query(&sql).bind(franchise_id).bind(limit).fetch_all(self.pool()).await?;
        Ok(rows.iter().map(|row| (change(row), row.get(14))).collect())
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
