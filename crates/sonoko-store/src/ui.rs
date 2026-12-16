//! What the web UI keeps: settings sections, tags and custom filters.

use std::collections::HashMap;

use serde::Serialize;
use sqlx::Row;

use crate::{Result, Store, now};

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TagRow {
    pub id: i64,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CustomFilterRow {
    pub id: i64,
    pub kind: String,
    pub label: String,
    pub filters_json: String,
}

impl Store {
    /// A settings section as stored, or `None` when it was never saved.
    pub async fn setting(&self, section: &str) -> Result<Option<String>> {
        Ok(sqlx::query_scalar("SELECT value_json FROM setting WHERE section = ?").bind(section).fetch_optional(self.pool()).await?)
    }

    pub async fn set_setting(&self, section: &str, value_json: &str) -> Result<()> {
        sqlx::query(
            "INSERT INTO setting (section, value_json, updated_at) VALUES (?, ?, ?)
             ON CONFLICT (section) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
        )
        .bind(section)
        .bind(value_json)
        .bind(now())
        .execute(self.pool())
        .await?;
        Ok(())
    }

    pub async fn tags(&self) -> Result<Vec<TagRow>> {
        let rows = sqlx::query("SELECT id, label FROM tag ORDER BY label").fetch_all(self.pool()).await?;
        Ok(rows.iter().map(|row| TagRow { id: row.get(0), label: row.get(1) }).collect())
    }

    /// Adds a tag, or answers the one with that label (ignoring case).
    pub async fn add_tag(&self, label: &str) -> Result<TagRow> {
        sqlx::query("INSERT INTO tag (label) VALUES (?) ON CONFLICT (label) DO NOTHING").bind(label).execute(self.pool()).await?;
        let row = sqlx::query("SELECT id, label FROM tag WHERE label = ?").bind(label).fetch_one(self.pool()).await?;
        Ok(TagRow { id: row.get(0), label: row.get(1) })
    }

    /// Renames a tag; `false` when there is none.
    pub async fn rename_tag(&self, id: i64, label: &str) -> Result<bool> {
        Ok(sqlx::query("UPDATE tag SET label = ? WHERE id = ?").bind(label).bind(id).execute(self.pool()).await?.rows_affected() > 0)
    }

    pub async fn delete_tag(&self, id: i64) -> Result<bool> {
        Ok(sqlx::query("DELETE FROM tag WHERE id = ?").bind(id).execute(self.pool()).await?.rows_affected() > 0)
    }

    /// Tag IDs by franchise.
    pub async fn franchise_tags(&self) -> Result<HashMap<i64, Vec<i64>>> {
        let rows = sqlx::query("SELECT franchise_id, tag_id FROM franchise_tag ORDER BY tag_id").fetch_all(self.pool()).await?;
        let mut tags: HashMap<i64, Vec<i64>> = HashMap::new();
        for row in rows {
            tags.entry(row.get(0)).or_default().push(row.get(1));
        }
        Ok(tags)
    }

    /// Replaces a franchise's tags; unknown tag IDs are skipped.
    pub async fn set_franchise_tags(&self, franchise_id: i64, tags: &[i64]) -> Result<()> {
        let mut tx = self.begin().await?;
        sqlx::query("DELETE FROM franchise_tag WHERE franchise_id = ?").bind(franchise_id).execute(&mut *tx).await?;
        for tag in tags {
            sqlx::query("INSERT OR IGNORE INTO franchise_tag (franchise_id, tag_id) SELECT ?, id FROM tag WHERE id = ?")
                .bind(franchise_id)
                .bind(tag)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    pub async fn custom_filters(&self) -> Result<Vec<CustomFilterRow>> {
        let rows = sqlx::query("SELECT id, type, label, filters_json FROM custom_filter ORDER BY id").fetch_all(self.pool()).await?;
        Ok(rows
            .iter()
            .map(|row| CustomFilterRow { id: row.get(0), kind: row.get(1), label: row.get(2), filters_json: row.get(3) })
            .collect())
    }

    /// Adds a custom filter (`id` = `None`) or replaces one. Answers its ID, or `None` when the one to replace is gone.
    pub async fn save_custom_filter(&self, id: Option<i64>, kind: &str, label: &str, filters_json: &str) -> Result<Option<i64>> {
        match id {
            None => {
                let done = sqlx::query("INSERT INTO custom_filter (type, label, filters_json) VALUES (?, ?, ?)")
                    .bind(kind)
                    .bind(label)
                    .bind(filters_json)
                    .execute(self.pool())
                    .await?;
                Ok(Some(done.last_insert_rowid()))
            }
            Some(id) => {
                let done = sqlx::query("UPDATE custom_filter SET type = ?, label = ?, filters_json = ? WHERE id = ?")
                    .bind(kind)
                    .bind(label)
                    .bind(filters_json)
                    .bind(id)
                    .execute(self.pool())
                    .await?;
                Ok((done.rows_affected() > 0).then_some(id))
            }
        }
    }

    pub async fn delete_custom_filter(&self, id: i64) -> Result<bool> {
        Ok(sqlx::query("DELETE FROM custom_filter WHERE id = ?").bind(id).execute(self.pool()).await?.rows_affected() > 0)
    }
}
