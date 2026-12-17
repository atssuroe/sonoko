//! Profiles, custom formats and quality definitions. Bodies are JSON the caller owns (sonoko-decision's types).

use sqlx::Row;

use crate::{Result, Store};

/// A table of JSON objects, each with an ID and an optional unique name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsonTable {
    QualityProfile,
    CustomFormat,
    ReleaseProfile,
    DelayProfile,
}

impl JsonTable {
    fn name(self) -> &'static str {
        match self {
            JsonTable::QualityProfile => "quality_profile",
            JsonTable::CustomFormat => "custom_format",
            JsonTable::ReleaseProfile => "release_profile",
            JsonTable::DelayProfile => "delay_profile",
        }
    }
}

/// A quality definition the user changed.
#[derive(Debug, Clone, PartialEq)]
pub struct QualityDefinitionRow {
    pub quality_id: i64,
    pub title: String,
    pub min_size: Option<f64>,
    pub max_size: Option<f64>,
    pub preferred_size: Option<f64>,
}

impl Store {
    /// Every object, by ID.
    pub async fn json_rows(&self, table: JsonTable) -> Result<Vec<(i64, String)>> {
        let rows = sqlx::query(&format!("SELECT id, body_json FROM {} ORDER BY id", table.name())).fetch_all(self.pool()).await?;
        Ok(rows.into_iter().map(|row| (row.get(0), row.get(1))).collect())
    }

    pub async fn json_row(&self, table: JsonTable, id: i64) -> Result<Option<String>> {
        Ok(sqlx::query_scalar(&format!("SELECT body_json FROM {} WHERE id = ?", table.name())).bind(id).fetch_optional(self.pool()).await?)
    }

    /// The ID of the object with this name (ignoring case), if any.
    pub async fn json_row_named(&self, table: JsonTable, name: &str) -> Result<Option<i64>> {
        Ok(sqlx::query_scalar(&format!("SELECT id FROM {} WHERE name = ?", table.name())).bind(name).fetch_optional(self.pool()).await?)
    }

    /// Adds an object (with `id` when given) and answers its ID. `body` is made from the new ID.
    pub async fn insert_json_row(
        &self,
        table: JsonTable,
        id: Option<i64>,
        name: Option<&str>,
        body: impl Fn(i64) -> String,
    ) -> Result<i64> {
        let mut tx = self.begin().await?;
        let new_id = sqlx::query(&format!("INSERT INTO {} (id, name, body_json) VALUES (?, ?, '{{}}')", table.name()))
            .bind(id)
            .bind(name)
            .execute(&mut *tx)
            .await?
            .last_insert_rowid();
        sqlx::query(&format!("UPDATE {} SET body_json = ? WHERE id = ?", table.name()))
            .bind(body(new_id))
            .bind(new_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(new_id)
    }

    /// Replaces an object; `false` when there is none.
    pub async fn update_json_row(&self, table: JsonTable, id: i64, name: Option<&str>, body: &str) -> Result<bool> {
        let done = sqlx::query(&format!("UPDATE {} SET name = ?, body_json = ? WHERE id = ?", table.name()))
            .bind(name)
            .bind(body)
            .bind(id)
            .execute(self.pool())
            .await?;
        Ok(done.rows_affected() > 0)
    }

    pub async fn delete_json_row(&self, table: JsonTable, id: i64) -> Result<bool> {
        let done = sqlx::query(&format!("DELETE FROM {} WHERE id = ?", table.name())).bind(id).execute(self.pool()).await?;
        Ok(done.rows_affected() > 0)
    }

    pub async fn quality_definitions(&self) -> Result<Vec<QualityDefinitionRow>> {
        let rows = sqlx::query("SELECT quality_id, title, min_size, max_size, preferred_size FROM quality_definition")
            .fetch_all(self.pool())
            .await?;
        Ok(rows
            .iter()
            .map(|row| QualityDefinitionRow {
                quality_id: row.get(0),
                title: row.get(1),
                min_size: row.get(2),
                max_size: row.get(3),
                preferred_size: row.get(4),
            })
            .collect())
    }

    pub async fn set_quality_definition(&self, definition: &QualityDefinitionRow) -> Result<()> {
        sqlx::query(
            "INSERT INTO quality_definition (quality_id, title, min_size, max_size, preferred_size) VALUES (?, ?, ?, ?, ?)
             ON CONFLICT (quality_id) DO UPDATE SET title = excluded.title, min_size = excluded.min_size,
               max_size = excluded.max_size, preferred_size = excluded.preferred_size",
        )
        .bind(definition.quality_id)
        .bind(&definition.title)
        .bind(definition.min_size)
        .bind(definition.max_size)
        .bind(definition.preferred_size)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    /// How many franchises use a quality profile.
    pub async fn franchises_with_profile(&self, profile_id: i64) -> Result<i64> {
        Ok(sqlx::query_scalar("SELECT COUNT(*) FROM franchise WHERE quality_profile_id = ?")
            .bind(profile_id)
            .fetch_one(self.pool())
            .await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn json_rows_round_trip_with_unique_names() {
        let store = Store::open_in_memory().await.unwrap();
        let id = store.insert_json_row(JsonTable::CustomFormat, None, Some("HEVC"), |id| format!("{{\"id\":{id}}}")).await.unwrap();
        assert_eq!(store.json_row(JsonTable::CustomFormat, id).await.unwrap().unwrap(), format!("{{\"id\":{id}}}"));
        assert_eq!(store.json_row_named(JsonTable::CustomFormat, "hevc").await.unwrap(), Some(id));
        assert!(store.insert_json_row(JsonTable::CustomFormat, None, Some("Hevc"), |_| "{}".into()).await.is_err());
        let fixed = store.insert_json_row(JsonTable::QualityProfile, Some(1), Some("Any"), |_| "{}".into()).await.unwrap();
        assert_eq!(fixed, 1);
        assert!(store.update_json_row(JsonTable::CustomFormat, id, Some("x265"), "{\"a\":1}").await.unwrap());
        assert_eq!(store.json_rows(JsonTable::CustomFormat).await.unwrap(), vec![(id, "{\"a\":1}".to_string())]);
        assert!(store.delete_json_row(JsonTable::CustomFormat, id).await.unwrap());
        assert!(!store.delete_json_row(JsonTable::CustomFormat, id).await.unwrap());
        assert_eq!(store.franchises_with_profile(1).await.unwrap(), 0);

        let definition = QualityDefinitionRow {
            quality_id: 7,
            title: "BD 1080p".into(),
            min_size: Some(5.0),
            max_size: None,
            preferred_size: Some(90.0),
        };
        store.set_quality_definition(&definition).await.unwrap();
        assert_eq!(store.quality_definitions().await.unwrap(), vec![definition]);
    }
}
