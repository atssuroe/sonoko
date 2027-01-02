//! Reads for searching and deciding (M3): everything the decision engine looks at, in a few queries.

use sqlx::Row;

use crate::{Result, Store, now};

/// An episode of a franchise entry, with its state.
#[derive(Debug, Clone, PartialEq)]
pub struct CatalogEpisode {
    pub franchise_id: i64,
    pub aid: i64,
    pub eid: i64,
    pub ep_type: i64,
    pub ep_number: i64,
    pub absolute_number: Option<i64>,
    pub monitored: bool,
    /// unaired | missing | grabbed | have | ignored
    pub status: String,
    pub length_min: Option<i64>,
    pub air_date: Option<String>,
    pub last_searched_at: Option<String>,
}

/// A file Shoko has, per episode it holds.
#[derive(Debug, Clone, PartialEq)]
pub struct FileOnDisk {
    pub eid: i64,
    pub aid: i64,
    pub shoko_file_id: i64,
    pub path: String,
    pub size: i64,
    pub release_group: Option<String>,
    pub crc32: Option<String>,
    pub version: Option<i64>,
    /// How much of the episode it holds; less than 100 for a part of it.
    pub percent: i64,
}

/// A grab not yet finished.
#[derive(Debug, Clone, PartialEq)]
pub struct OpenGrab {
    pub id: i64,
    pub franchise_id: Option<i64>,
    pub eids_json: String,
    pub release_title: String,
    pub state: String,
    pub custom_format_score: i64,
}

/// A grab Shoko has, or could not identify.
#[derive(Debug, Clone, PartialEq)]
pub struct DownloadedGrab {
    pub eids: Vec<i64>,
    pub release_title: String,
    pub guid: Option<String>,
    pub info_hash: Option<String>,
    pub shoko_file_ids: Vec<i64>,
    pub version: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BlocklistRow {
    pub franchise_id: Option<i64>,
    pub release_title: Option<String>,
    pub guid: Option<String>,
    pub info_hash: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SearchAliasRow {
    pub franchise_id: i64,
    pub alias: String,
    pub learned: bool,
}

/// Grab states that are over: neither queued nor downloading.
const FINISHED_GRAB_STATES: &str = "'failed', 'removed', 'verified', 'imported', 'dumped'";

/// The episodes a catch-up run covers, and which of them are still due since it began (`?1`).
const CATCHUP_FROM: &str = "episode_state es JOIN anidb_episode e ON e.eid = es.eid JOIN franchise f ON f.id = es.franchise_id";
const CATCHUP_DUE: &str = "es.monitored = 1 AND f.monitored = 1 AND es.status = 'missing' AND e.ep_type <= 2
     AND (es.last_searched_at IS NULL OR es.last_searched_at < ?1)";

impl Store {
    /// AniDB titles of every anime in a franchise that indexers might use, best first for each anime: the main
    /// title, official ones (English first), short titles, synonyms.
    pub async fn entry_titles(&self) -> Result<Vec<(i64, String)>> {
        let rows = sqlx::query(
            "SELECT aid, title FROM (
               SELECT a.aid, a.main_title AS title, -1 AS rank FROM anidb_anime a JOIN franchise_entry fe ON fe.aid = a.aid
               UNION ALL
               SELECT t.aid, t.title,
                      CASE t.kind WHEN 'main' THEN 0 WHEN 'official' THEN (CASE t.lang WHEN 'en' THEN 1 ELSE 2 END)
                                  WHEN 'short' THEN 3 ELSE 4 END
               FROM anidb_title t JOIN franchise_entry fe ON fe.aid = t.aid
               WHERE t.kind IN ('main', 'official', 'short', 'synonym')
                 AND (t.kind = 'main' OR t.lang IS NULL OR t.lang IN ('x-jat', 'en', 'ja', 'x-other'))
             ) ORDER BY aid, rank, title",
        )
        .fetch_all(self.pool())
        .await?;
        let mut out: Vec<(i64, String)> = Vec::new();
        for row in &rows {
            let (aid, title): (i64, String) = (row.get(0), row.get(1));
            if !out.iter().any(|(have_aid, have)| *have_aid == aid && have.eq_ignore_ascii_case(&title)) {
                out.push((aid, title));
            }
        }
        Ok(out)
    }

    /// Every franchise entry's episodes with their state, by franchise, entry order, type and number.
    pub async fn catalog_episodes(&self) -> Result<Vec<CatalogEpisode>> {
        let rows = sqlx::query(
            "SELECT es.franchise_id, e.aid, e.eid, e.ep_type, e.ep_number, es.absolute_number, es.monitored, es.status,
                    e.length_min, e.air_date, es.last_searched_at
             FROM episode_state es JOIN anidb_episode e ON e.eid = es.eid
             JOIN franchise_entry fe ON fe.aid = e.aid AND fe.franchise_id = es.franchise_id
             ORDER BY es.franchise_id, fe.sort_order, e.ep_type, e.ep_number",
        )
        .fetch_all(self.pool())
        .await?;
        Ok(rows
            .iter()
            .map(|row| CatalogEpisode {
                franchise_id: row.get(0),
                aid: row.get(1),
                eid: row.get(2),
                ep_type: row.get(3),
                ep_number: row.get(4),
                absolute_number: row.get(5),
                monitored: row.get(6),
                status: row.get(7),
                length_min: row.get(8),
                air_date: row.get(9),
                last_searched_at: row.get(10),
            })
            .collect())
    }

    /// Up to `limit` Shoko files of a release group in a franchise (group names compared without case), newest first.
    pub async fn group_files_in_franchise(&self, franchise_id: i64, group: &str, limit: i64) -> Result<Vec<i64>> {
        Ok(sqlx::query_scalar(
            "SELECT DISTINCT lf.shoko_file_id FROM local_file lf
             JOIN local_file_episode lfe ON lfe.shoko_file_id = lf.shoko_file_id
             JOIN episode_state es ON es.eid = lfe.eid
             WHERE es.franchise_id = ? AND lf.release_group = ? COLLATE NOCASE
             ORDER BY lf.shoko_file_id DESC LIMIT ?",
        )
        .bind(franchise_id)
        .bind(group)
        .bind(limit)
        .fetch_all(self.pool())
        .await?)
    }

    /// Every file Shoko has, once per episode it holds (the first location of each file).
    pub async fn files_on_disk(&self) -> Result<Vec<FileOnDisk>> {
        let rows = sqlx::query(
            "SELECT lfe.eid, lfe.aid, lf.shoko_file_id, lf.path, lf.size, lf.release_group, lf.crc32, lf.version, lfe.percent
             FROM local_file_episode lfe
             JOIN local_file lf ON lf.id = (SELECT MIN(id) FROM local_file WHERE shoko_file_id = lfe.shoko_file_id)",
        )
        .fetch_all(self.pool())
        .await?;
        Ok(rows
            .iter()
            .map(|row| FileOnDisk {
                eid: row.get(0),
                aid: row.get(1),
                shoko_file_id: row.get(2),
                path: row.get(3),
                size: row.get(4),
                release_group: row.get(5),
                crc32: row.get(6),
                version: row.get(7),
                percent: row.get(8),
            })
            .collect())
    }

    /// Grabs still queued or downloading.
    pub async fn open_grabs(&self) -> Result<Vec<OpenGrab>> {
        let rows = sqlx::query(&format!(
            "SELECT id, franchise_id, eids_json, release_title, state, custom_format_score FROM grab WHERE state NOT IN ({FINISHED_GRAB_STATES})"
        ))
        .fetch_all(self.pool())
        .await?;
        Ok(rows
            .iter()
            .map(|row| OpenGrab {
                id: row.get(0),
                franchise_id: row.get(1),
                eids_json: row.get(2),
                release_title: row.get(3),
                state: row.get(4),
                custom_format_score: row.get(5),
            })
            .collect())
    }

    /// Every release that was downloaded and handed to Shoko, oldest first, each once per set of episodes.
    pub async fn downloaded_grabs(&self) -> Result<Vec<DownloadedGrab>> {
        let rows = sqlx::query(
            "SELECT eids_json, release_title, guid, info_hash, shoko_file_ids_json, MAX(version) FROM grab
             WHERE state IN ('verified', 'verified_other', 'unrecognized', 'imported', 'orphaned_language', 'orphaned_duplicate', 'dumped')
             GROUP BY eids_json, release_title, guid, info_hash, shoko_file_ids_json ORDER BY MAX(id)",
        )
        .fetch_all(self.pool())
        .await?;
        let list = |text: Option<String>| text.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
        Ok(rows
            .iter()
            .map(|row| DownloadedGrab {
                eids: list(row.get(0)),
                release_title: row.get(1),
                guid: row.get(2),
                info_hash: row.get(3),
                shoko_file_ids: list(row.get(4)),
                version: row.get::<Option<i64>, _>(5).unwrap_or(1),
            })
            .collect())
    }

    pub async fn blocklist(&self) -> Result<Vec<BlocklistRow>> {
        let rows = sqlx::query("SELECT franchise_id, release_title, guid, info_hash FROM blocklist").fetch_all(self.pool()).await?;
        Ok(rows
            .iter()
            .map(|row| BlocklistRow { franchise_id: row.get(0), release_title: row.get(1), guid: row.get(2), info_hash: row.get(3) })
            .collect())
    }

    /// AniDB groups: (gid, name, short name).
    pub async fn anidb_groups(&self) -> Result<Vec<(i64, Option<String>, Option<String>)>> {
        let rows = sqlx::query("SELECT gid, name, short_name FROM anidb_group").fetch_all(self.pool()).await?;
        Ok(rows.iter().map(|row| (row.get(0), row.get(1), row.get(2))).collect())
    }

    pub async fn search_aliases(&self) -> Result<Vec<SearchAliasRow>> {
        let rows = sqlx::query("SELECT franchise_id, alias, learned FROM search_alias ORDER BY franchise_id, learned DESC, added_at")
            .fetch_all(self.pool())
            .await?;
        Ok(rows.iter().map(|row| SearchAliasRow { franchise_id: row.get(0), alias: row.get(1), learned: row.get(2) }).collect())
    }

    /// Replaces a franchise's typed-in aliases; learned ones stay.
    pub async fn set_search_aliases(&self, franchise_id: i64, aliases: &[String]) -> Result<()> {
        let mut tx = self.begin().await?;
        sqlx::query("DELETE FROM search_alias WHERE franchise_id = ? AND learned = 0").bind(franchise_id).execute(&mut *tx).await?;
        for alias in aliases.iter().map(|alias| alias.trim()).filter(|alias| !alias.is_empty()) {
            sqlx::query("INSERT INTO search_alias (franchise_id, alias, learned, added_at) VALUES (?, ?, 0, ?) ON CONFLICT DO UPDATE SET learned = 0")
                .bind(franchise_id)
                .bind(alias)
                .bind(now())
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Remembers a title that led to a confirmed import (M4 calls this).
    pub async fn learn_search_alias(&self, franchise_id: i64, alias: &str) -> Result<()> {
        sqlx::query("INSERT INTO search_alias (franchise_id, alias, learned, added_at) VALUES (?, ?, 1, ?) ON CONFLICT DO NOTHING")
            .bind(franchise_id)
            .bind(alias.trim())
            .bind(now())
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// Marks episodes as searched now.
    pub async fn mark_searched(&self, eids: &[i64]) -> Result<()> {
        let at = now();
        let mut tx = self.begin().await?;
        for eid in eids {
            sqlx::query("UPDATE episode_state SET last_searched_at = ? WHERE eid = ?").bind(&at).bind(eid).execute(&mut *tx).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// The next episode a catch-up run searches: monitored, missing, regular or special, in a monitored franchise,
    /// and not searched since the run began (`started_at`); never searched first, then searched longest ago.
    /// Answers `(franchise_id, aid, eid)`.
    pub async fn catchup_next(&self, started_at: &str) -> Result<Option<(i64, i64, i64)>> {
        let row = sqlx::query(&format!(
            "SELECT es.franchise_id, e.aid, es.eid FROM {CATCHUP_FROM} WHERE {CATCHUP_DUE}
             ORDER BY es.last_searched_at IS NOT NULL, es.last_searched_at, es.eid LIMIT 1"
        ))
        .bind(started_at)
        .fetch_optional(self.pool())
        .await?;
        Ok(row.map(|row| (row.get(0), row.get(1), row.get(2))))
    }

    /// The episodes of an entry a catch-up run still has to search.
    pub async fn catchup_entry(&self, started_at: &str, franchise_id: i64, aid: i64) -> Result<Vec<i64>> {
        Ok(sqlx::query_scalar(&format!(
            "SELECT es.eid FROM {CATCHUP_FROM} WHERE {CATCHUP_DUE} AND es.franchise_id = ?2 AND e.aid = ?3 ORDER BY es.eid"
        ))
        .bind(started_at)
        .bind(franchise_id)
        .bind(aid)
        .fetch_all(self.pool())
        .await?)
    }

    /// How many episodes a catch-up run still has to search.
    pub async fn catchup_remaining(&self, started_at: &str) -> Result<i64> {
        Ok(sqlx::query_scalar(&format!("SELECT COUNT(*) FROM {CATCHUP_FROM} WHERE {CATCHUP_DUE}"))
            .bind(started_at)
            .fetch_one(self.pool())
            .await?)
    }

    /// Queued (and due) or running jobs of these kinds.
    pub async fn busy_jobs(&self, kinds: &[&str]) -> Result<i64> {
        Ok(sqlx::query_scalar(
            "SELECT COUNT(*) FROM job WHERE kind IN (SELECT value FROM json_each(?1))
               AND (status = 'running' OR (status = 'queued' AND (run_after IS NULL OR run_after <= ?2)))",
        )
        .bind(serde_json::to_string(kinds).expect("names serialize"))
        .bind(now())
        .fetch_one(self.pool())
        .await?)
    }

    /// The franchise an episode is in.
    pub async fn franchise_of_episode(&self, eid: i64) -> Result<Option<i64>> {
        Ok(sqlx::query_scalar("SELECT franchise_id FROM episode_state WHERE eid = ?").bind(eid).fetch_optional(self.pool()).await?)
    }

    /// The newest history events: (event, data).
    pub async fn recent_history(&self, limit: i64) -> Result<Vec<(String, String)>> {
        let rows = sqlx::query("SELECT event, COALESCE(data_json, '') FROM history ORDER BY id DESC LIMIT ?")
            .bind(limit)
            .fetch_all(self.pool())
            .await?;
        Ok(rows.iter().map(|row| (row.get(0), row.get(1))).collect())
    }

    /// Records a history event outside a transaction.
    pub async fn record_history(&self, event: &str, franchise_id: Option<i64>, eid: Option<i64>, data_json: &str) -> Result<()> {
        sqlx::query("INSERT INTO history (at, event, franchise_id, eid, data_json) VALUES (?, ?, ?, ?, ?)")
            .bind(now())
            .bind(event)
            .bind(franchise_id)
            .bind(eid)
            .bind(data_json)
            .execute(self.pool())
            .await?;
        Ok(())
    }
}
