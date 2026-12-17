//! Connection settings kept in the database (M2). Secrets arrive and leave sealed: see [`crate::SecretBox`].

use sqlx::Row;

use crate::{Result, Store, now};

/// The Shoko connection as stored.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ShokoConfigRow {
    pub url: String,
    pub username: String,
    pub password_enc: Option<String>,
    pub api_key_enc: Option<String>,
    pub device: String,
    pub updated_at: String,
}

/// The Prowlarr connection as stored.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProwlarrConfigRow {
    pub url: String,
    pub api_key_enc: Option<String>,
    pub updated_at: String,
}

impl Store {
    pub async fn shoko_config(&self) -> Result<Option<ShokoConfigRow>> {
        let row = sqlx::query("SELECT url, username, password_enc, api_key_enc, device, updated_at FROM shoko_config WHERE id = 1")
            .fetch_optional(self.pool())
            .await?;
        Ok(row.map(|row| ShokoConfigRow {
            url: row.get(0),
            username: row.get(1),
            password_enc: row.get(2),
            api_key_enc: row.get(3),
            device: row.get(4),
            updated_at: row.get(5),
        }))
    }

    /// Saves the Shoko connection (`updated_at` is set here).
    pub async fn set_shoko_config(&self, config: &ShokoConfigRow) -> Result<()> {
        sqlx::query(
            "INSERT INTO shoko_config (id, url, username, password_enc, api_key_enc, device, updated_at) VALUES (1, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (id) DO UPDATE SET url = excluded.url, username = excluded.username, password_enc = excluded.password_enc,
               api_key_enc = excluded.api_key_enc, device = excluded.device, updated_at = excluded.updated_at",
        )
        .bind(&config.url)
        .bind(&config.username)
        .bind(&config.password_enc)
        .bind(&config.api_key_enc)
        .bind(&config.device)
        .bind(now())
        .execute(self.pool())
        .await?;
        Ok(())
    }

    pub async fn prowlarr_config(&self) -> Result<Option<ProwlarrConfigRow>> {
        let row = sqlx::query("SELECT url, api_key_enc, updated_at FROM prowlarr_config WHERE id = 1").fetch_optional(self.pool()).await?;
        Ok(row.map(|row| ProwlarrConfigRow { url: row.get(0), api_key_enc: row.get(1), updated_at: row.get(2) }))
    }

    pub async fn set_prowlarr_config(&self, config: &ProwlarrConfigRow) -> Result<()> {
        sqlx::query(
            "INSERT INTO prowlarr_config (id, url, api_key_enc, updated_at) VALUES (1, ?, ?, ?)
             ON CONFLICT (id) DO UPDATE SET url = excluded.url, api_key_enc = excluded.api_key_enc, updated_at = excluded.updated_at",
        )
        .bind(&config.url)
        .bind(&config.api_key_enc)
        .bind(now())
        .execute(self.pool())
        .await?;
        Ok(())
    }

    /// Every sealed secret in the database, for checking at start that the key still opens them.
    pub async fn sealed_secrets(&self) -> Result<Vec<(String, String)>> {
        let rows = sqlx::query(
            "SELECT 'Shoko password', password_enc FROM shoko_config WHERE password_enc IS NOT NULL
             UNION ALL SELECT 'Shoko API key', api_key_enc FROM shoko_config WHERE api_key_enc IS NOT NULL
             UNION ALL SELECT 'Prowlarr API key', api_key_enc FROM prowlarr_config WHERE api_key_enc IS NOT NULL
             UNION ALL SELECT 'download client ' || name, secrets_enc FROM download_client WHERE secrets_enc IS NOT NULL",
        )
        .fetch_all(self.pool())
        .await?;
        Ok(rows.into_iter().map(|row| (row.get(0), row.get(1))).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SecretBox;

    #[tokio::test]
    async fn shoko_and_prowlarr_settings_round_trip_with_sealed_secrets() {
        let store = Store::open_in_memory().await.unwrap();
        assert_eq!(store.shoko_config().await.unwrap(), None);
        let secrets = SecretBox::new(&SecretBox::generate_key_text()).unwrap();
        let config = ShokoConfigRow {
            url: "http://shoko:8111".into(),
            username: "admin".into(),
            password_enc: secrets.seal_optional("pw"),
            api_key_enc: None,
            device: "sonoko".into(),
            updated_at: String::new(),
        };
        store.set_shoko_config(&config).await.unwrap();
        let stored = store.shoko_config().await.unwrap().unwrap();
        assert_eq!((stored.url.as_str(), stored.username.as_str()), ("http://shoko:8111", "admin"));
        assert_eq!(secrets.open_optional(stored.password_enc.as_deref()).unwrap(), "pw");
        assert!(!stored.updated_at.is_empty());

        store
            .set_prowlarr_config(&ProwlarrConfigRow {
                url: "http://prowlarr:9696".into(),
                api_key_enc: Some(secrets.seal("k")),
                ..Default::default()
            })
            .await
            .unwrap();
        let sealed = store.sealed_secrets().await.unwrap();
        assert_eq!(sealed.iter().map(|(what, _)| what.as_str()).collect::<Vec<_>>(), ["Shoko password", "Prowlarr API key"]);
        assert!(sealed.iter().all(|(_, value)| secrets.open(value).is_ok()));
    }
}
