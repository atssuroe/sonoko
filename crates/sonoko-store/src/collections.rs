//! Jellyfin collections Sonoko made for its franchises.

use sqlx::Row;

use crate::{Result, Store, now};

#[derive(Debug, Clone, PartialEq, Default)]
pub struct FranchiseCollection {
    pub jellyfin_id: String,
    pub franchise_id: i64,
    /// The name Sonoko gave it.
    pub name: String,
    /// The items Sonoko put in it.
    pub placed: Vec<String>,
    /// `{kind: {from, tag}}`.
    pub pictures_json: String,
}

impl Store {
    pub async fn franchise_collections(&self) -> Result<Vec<FranchiseCollection>> {
        let rows =
            sqlx::query("SELECT jellyfin_id, franchise_id, name, placed_json, pictures_json FROM franchise_collection ORDER BY rowid")
                .fetch_all(self.pool())
                .await?;
        Ok(rows
            .iter()
            .map(|row| FranchiseCollection {
                jellyfin_id: row.get(0),
                franchise_id: row.get(1),
                name: row.get(2),
                placed: serde_json::from_str(row.get(3)).unwrap_or_default(),
                pictures_json: row.get(4),
            })
            .collect())
    }

    pub async fn save_franchise_collection(&self, one: &FranchiseCollection) -> Result<()> {
        sqlx::query(
            "INSERT INTO franchise_collection (jellyfin_id, franchise_id, name, placed_json, pictures_json, made_at) VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT (jellyfin_id) DO UPDATE SET franchise_id = excluded.franchise_id, name = excluded.name,
               placed_json = excluded.placed_json, pictures_json = excluded.pictures_json",
        )
        .bind(&one.jellyfin_id)
        .bind(one.franchise_id)
        .bind(&one.name)
        .bind(serde_json::to_string(&one.placed).expect("IDs serialize"))
        .bind(&one.pictures_json)
        .bind(now())
        .execute(self.pool())
        .await?;
        Ok(())
    }

    pub async fn forget_franchise_collection(&self, jellyfin_id: &str) -> Result<()> {
        sqlx::query("DELETE FROM franchise_collection WHERE jellyfin_id = ?").bind(jellyfin_id).execute(self.pool()).await?;
        Ok(())
    }
}
