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

/// A Prowlarr indexer as last read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProwlarrIndexerRow {
    pub id: i64,
    pub name: String,
    pub protocol: String,
    pub priority: i64,
    pub enabled: bool,
    pub disabled_till: Option<String>,
    pub most_recent_failure: Option<String>,
    pub initial_failure: Option<String>,
    pub fetched_at: String,
}

/// Sonoko's own settings for an indexer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexerSettingRow {
    pub prowlarr_indexer_id: i64,
    pub enable_rss: bool,
    pub enable_automatic_search: bool,
    pub enable_interactive_search: bool,
    pub extra_categories_json: String,
    pub priority: i64,
}

impl IndexerSettingRow {
    /// The settings of an indexer nobody changed.
    pub fn default_for(id: i64) -> Self {
        Self {
            prowlarr_indexer_id: id,
            enable_rss: true,
            enable_automatic_search: true,
            enable_interactive_search: true,
            extra_categories_json: "[]".into(),
            priority: 25,
        }
    }
}

/// A download client as stored.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DownloadClientRow {
    pub id: i64,
    pub name: String,
    pub implementation: String,
    pub enable: bool,
    pub priority: i64,
    pub remove_completed_downloads: bool,
    pub remove_failed_downloads: bool,
    pub settings_json: String,
    pub secrets_enc: Option<String>,
    pub tags_json: String,
}

/// A path map as stored.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PathMapRow {
    pub id: i64,
    /// shoko | download_client
    pub service: String,
    pub download_client_id: Option<i64>,
    pub remote_prefix: String,
    pub local_prefix: String,
    pub checked_at: Option<String>,
}

const CLIENT_COLUMNS: &str = "id, name, implementation, enable, priority, remove_completed_downloads, remove_failed_downloads, settings_json, secrets_enc, tags_json";

fn client_row(row: &sqlx::sqlite::SqliteRow) -> DownloadClientRow {
    DownloadClientRow {
        id: row.get(0),
        name: row.get(1),
        implementation: row.get(2),
        enable: row.get(3),
        priority: row.get(4),
        remove_completed_downloads: row.get(5),
        remove_failed_downloads: row.get(6),
        settings_json: row.get(7),
        secrets_enc: row.get(8),
        tags_json: row.get(9),
    }
}

fn path_map_row(row: &sqlx::sqlite::SqliteRow) -> PathMapRow {
    PathMapRow {
        id: row.get(0),
        service: row.get(1),
        download_client_id: row.get(2),
        remote_prefix: row.get(3),
        local_prefix: row.get(4),
        checked_at: row.get(5),
    }
}

impl Store {
    /// Replaces the cached indexer list with what Prowlarr answered.
    pub async fn replace_prowlarr_indexers(&self, indexers: &[ProwlarrIndexerRow]) -> Result<()> {
        let mut tx = self.begin().await?;
        sqlx::query("DELETE FROM prowlarr_indexer").execute(&mut *tx).await?;
        for indexer in indexers {
            sqlx::query(
                "INSERT INTO prowlarr_indexer (id, name, protocol, priority, enabled, disabled_till, most_recent_failure, initial_failure, fetched_at)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(indexer.id)
            .bind(&indexer.name)
            .bind(&indexer.protocol)
            .bind(indexer.priority)
            .bind(indexer.enabled)
            .bind(&indexer.disabled_till)
            .bind(&indexer.most_recent_failure)
            .bind(&indexer.initial_failure)
            .bind(&indexer.fetched_at)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    pub async fn prowlarr_indexers(&self) -> Result<Vec<ProwlarrIndexerRow>> {
        let rows = sqlx::query(
            "SELECT id, name, protocol, priority, enabled, disabled_till, most_recent_failure, initial_failure, fetched_at
             FROM prowlarr_indexer ORDER BY priority, name",
        )
        .fetch_all(self.pool())
        .await?;
        Ok(rows
            .iter()
            .map(|row| ProwlarrIndexerRow {
                id: row.get(0),
                name: row.get(1),
                protocol: row.get(2),
                priority: row.get(3),
                enabled: row.get(4),
                disabled_till: row.get(5),
                most_recent_failure: row.get(6),
                initial_failure: row.get(7),
                fetched_at: row.get(8),
            })
            .collect())
    }

    /// Sonoko's settings for an indexer (the defaults when never changed).
    pub async fn indexer_setting(&self, id: i64) -> Result<IndexerSettingRow> {
        let row = sqlx::query(
            "SELECT prowlarr_indexer_id, enable_rss, enable_automatic_search, enable_interactive_search, extra_categories_json, priority
             FROM indexer_setting WHERE prowlarr_indexer_id = ?",
        )
        .bind(id)
        .fetch_optional(self.pool())
        .await?;
        Ok(row.map_or_else(
            || IndexerSettingRow::default_for(id),
            |row| IndexerSettingRow {
                prowlarr_indexer_id: row.get(0),
                enable_rss: row.get(1),
                enable_automatic_search: row.get(2),
                enable_interactive_search: row.get(3),
                extra_categories_json: row.get(4),
                priority: row.get(5),
            },
        ))
    }

    pub async fn set_indexer_setting(&self, setting: &IndexerSettingRow) -> Result<()> {
        sqlx::query(
            "INSERT INTO indexer_setting (prowlarr_indexer_id, enable_rss, enable_automatic_search, enable_interactive_search, extra_categories_json, priority)
             VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT (prowlarr_indexer_id) DO UPDATE SET enable_rss = excluded.enable_rss,
               enable_automatic_search = excluded.enable_automatic_search, enable_interactive_search = excluded.enable_interactive_search,
               extra_categories_json = excluded.extra_categories_json, priority = excluded.priority",
        )
        .bind(setting.prowlarr_indexer_id)
        .bind(setting.enable_rss)
        .bind(setting.enable_automatic_search)
        .bind(setting.enable_interactive_search)
        .bind(&setting.extra_categories_json)
        .bind(setting.priority)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    pub async fn download_clients(&self) -> Result<Vec<DownloadClientRow>> {
        let rows =
            sqlx::query(&format!("SELECT {CLIENT_COLUMNS} FROM download_client ORDER BY priority, name")).fetch_all(self.pool()).await?;
        Ok(rows.iter().map(client_row).collect())
    }

    pub async fn download_client(&self, id: i64) -> Result<Option<DownloadClientRow>> {
        let row =
            sqlx::query(&format!("SELECT {CLIENT_COLUMNS} FROM download_client WHERE id = ?")).bind(id).fetch_optional(self.pool()).await?;
        Ok(row.as_ref().map(client_row))
    }

    /// Adds (`id` 0) or replaces a download client; answers its ID, or `None` when the one to replace is gone.
    pub async fn save_download_client(&self, client: &DownloadClientRow) -> Result<Option<i64>> {
        if client.id == 0 {
            let id = sqlx::query_scalar(
                "INSERT INTO download_client (name, implementation, enable, priority, remove_completed_downloads, remove_failed_downloads,
                   settings_json, secrets_enc, tags_json, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING id",
            )
            .bind(&client.name)
            .bind(&client.implementation)
            .bind(client.enable)
            .bind(client.priority)
            .bind(client.remove_completed_downloads)
            .bind(client.remove_failed_downloads)
            .bind(&client.settings_json)
            .bind(&client.secrets_enc)
            .bind(&client.tags_json)
            .bind(now())
            .fetch_one(self.pool())
            .await?;
            return Ok(Some(id));
        }
        let done = sqlx::query(
            "UPDATE download_client SET name = ?, implementation = ?, enable = ?, priority = ?, remove_completed_downloads = ?,
               remove_failed_downloads = ?, settings_json = ?, secrets_enc = ?, tags_json = ? WHERE id = ?",
        )
        .bind(&client.name)
        .bind(&client.implementation)
        .bind(client.enable)
        .bind(client.priority)
        .bind(client.remove_completed_downloads)
        .bind(client.remove_failed_downloads)
        .bind(&client.settings_json)
        .bind(&client.secrets_enc)
        .bind(&client.tags_json)
        .bind(client.id)
        .execute(self.pool())
        .await?;
        Ok((done.rows_affected() > 0).then_some(client.id))
    }

    /// Removes a download client and its path maps.
    pub async fn delete_download_client(&self, id: i64) -> Result<bool> {
        Ok(sqlx::query("DELETE FROM download_client WHERE id = ?").bind(id).execute(self.pool()).await?.rows_affected() > 0)
    }

    /// The ID of the client with this name (ignoring case), if any.
    pub async fn download_client_named(&self, name: &str) -> Result<Option<i64>> {
        Ok(sqlx::query_scalar("SELECT id FROM download_client WHERE name = ?").bind(name).fetch_optional(self.pool()).await?)
    }

    pub async fn path_maps(&self) -> Result<Vec<PathMapRow>> {
        let rows = sqlx::query("SELECT id, service, download_client_id, remote_prefix, local_prefix, checked_at FROM path_map ORDER BY id")
            .fetch_all(self.pool())
            .await?;
        Ok(rows.iter().map(path_map_row).collect())
    }

    /// Adds (`id` 0) or replaces a path map, marking it checked now; answers its ID, or `None` when it is gone.
    pub async fn save_path_map(&self, map: &PathMapRow) -> Result<Option<i64>> {
        if map.id == 0 {
            let id = sqlx::query_scalar(
                "INSERT INTO path_map (service, download_client_id, remote_prefix, local_prefix, checked_at) VALUES (?, ?, ?, ?, ?) RETURNING id",
            )
            .bind(&map.service)
            .bind(map.download_client_id)
            .bind(&map.remote_prefix)
            .bind(&map.local_prefix)
            .bind(&map.checked_at)
            .fetch_one(self.pool())
            .await?;
            return Ok(Some(id));
        }
        let done = sqlx::query(
            "UPDATE path_map SET service = ?, download_client_id = ?, remote_prefix = ?, local_prefix = ?, checked_at = ? WHERE id = ?",
        )
        .bind(&map.service)
        .bind(map.download_client_id)
        .bind(&map.remote_prefix)
        .bind(&map.local_prefix)
        .bind(&map.checked_at)
        .bind(map.id)
        .execute(self.pool())
        .await?;
        Ok((done.rows_affected() > 0).then_some(map.id))
    }

    pub async fn delete_path_map(&self, id: i64) -> Result<bool> {
        Ok(sqlx::query("DELETE FROM path_map WHERE id = ?").bind(id).execute(self.pool()).await?.rows_affected() > 0)
    }

    /// Some files Shoko knows under a folder path (as Shoko sees it), for checking a path map with real files.
    pub async fn files_under(&self, prefix: &str, limit: i64) -> Result<Vec<String>> {
        let pattern = format!("{}%", prefix.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
        Ok(sqlx::query_scalar("SELECT path FROM local_file WHERE path LIKE ? ESCAPE '\\' ORDER BY id LIMIT ?")
            .bind(pattern)
            .bind(limit)
            .fetch_all(self.pool())
            .await?)
    }
}

#[cfg(test)]
mod connection_tests {
    use super::*;

    #[tokio::test]
    async fn indexers_clients_and_path_maps() {
        let store = Store::open_in_memory().await.unwrap();
        let indexer = ProwlarrIndexerRow {
            id: 3,
            name: "Example".into(),
            protocol: "torrent".into(),
            priority: 25,
            enabled: true,
            disabled_till: None,
            most_recent_failure: None,
            initial_failure: None,
            fetched_at: now(),
        };
        store.replace_prowlarr_indexers(std::slice::from_ref(&indexer)).await.unwrap();
        assert_eq!(store.prowlarr_indexers().await.unwrap(), vec![indexer]);
        assert_eq!(store.indexer_setting(3).await.unwrap(), IndexerSettingRow::default_for(3));
        let changed = IndexerSettingRow { enable_rss: false, priority: 5, ..IndexerSettingRow::default_for(3) };
        store.set_indexer_setting(&changed).await.unwrap();
        assert_eq!(store.indexer_setting(3).await.unwrap(), changed);

        let client = DownloadClientRow {
            name: "SAB".into(),
            implementation: "Sabnzbd".into(),
            enable: true,
            priority: 1,
            settings_json: "{}".into(),
            tags_json: "[]".into(),
            ..Default::default()
        };
        let id = store.save_download_client(&client).await.unwrap().unwrap();
        assert_eq!(store.download_client_named("sab").await.unwrap(), Some(id));
        let map = PathMapRow {
            service: "download_client".into(),
            download_client_id: Some(id),
            remote_prefix: "/downloads/".into(),
            local_prefix: "/data/downloads/".into(),
            ..Default::default()
        };
        store.save_path_map(&map).await.unwrap().unwrap();
        // A Shoko map has no client; a client map needs one.
        assert!(store.save_path_map(&PathMapRow { service: "shoko".into(), download_client_id: Some(id), ..map.clone() }).await.is_err());
        assert!(store.delete_download_client(id).await.unwrap());
        assert!(store.path_maps().await.unwrap().is_empty(), "a client's path maps go with it");
        assert!(store.files_under("/anime/", 5).await.unwrap().is_empty());
    }
}
