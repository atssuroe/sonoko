//! Grabs, the blocklist and history (M4; bible, "Operations").

use sqlx::Row;
use sqlx::sqlite::SqliteRow;

use crate::{Result, Store, now};

/// Grab states that are over: the grab no longer needs polling or a hand-off.
/// `orphaned_language` and `orphaned_duplicate`: a hardlinked torrent whose library links were all removed by the
/// clean-up (wrong audio, or a duplicate), so only the download client holds its files.
/// `dumped`: the user sent its files to the dump folder.
pub const FINAL_GRAB_STATES: [&str; 9] =
    ["verified", "verified_other", "unrecognized", "failed", "removed", "imported", "orphaned_language", "orphaned_duplicate", "dumped"];

#[derive(Debug, Clone, PartialEq, Default)]
pub struct GrabRow {
    pub id: i64,
    pub franchise_id: Option<i64>,
    pub eids: Vec<i64>,
    pub release_title: String,
    /// usenet | torrent
    pub protocol: String,
    pub indexer_id: Option<i64>,
    pub indexer: Option<String>,
    pub guid: Option<String>,
    pub info_hash: Option<String>,
    pub size: i64,
    pub client_id: i64,
    pub client_item_id: Option<String>,
    /// grabbed | downloading | needs_target | import_blocked | placed | hashing | verified | verified_other | unrecognized | failed | removed | dumped
    pub state: String,
    pub target_folder_id: Option<i64>,
    pub placed_paths: Vec<String>,
    /// The size of each placed file, in the order of `placed_paths` (empty for grabs placed before it was kept).
    pub placed_sizes: Vec<i64>,
    pub shoko_file_ids: Vec<i64>,
    pub failure_reason: Option<String>,
    pub grabbed_at: Option<String>,
    pub completed_at: Option<String>,
    pub placed_at: Option<String>,
    pub verified_at: Option<String>,
    pub quality_id: Option<i64>,
    pub custom_format_score: i64,
    pub release_group: Option<String>,
    pub crc32: Option<String>,
    pub version: i64,
    pub trigger: String,
    pub client_status: Option<String>,
    pub progress: f64,
    pub size_left: Option<i64>,
    pub eta_seconds: Option<i64>,
    pub output_path: Option<String>,
    pub seeding: bool,
    pub last_progress_at: Option<String>,
    pub hashed_at: Option<String>,
    pub client_removed: bool,
    pub files_chosen: bool,
    /// ok | wrong | unknown: the audio rule checked against Shoko's media info after verification.
    pub audio_check: Option<String>,
    /// The audio tracks' languages Shoko reported.
    pub audio_tracks: Vec<String>,
    /// When its indexer says the release was published.
    pub published_at: Option<String>,
    /// When the client was first seen to have finished it.
    pub finished_at: Option<String>,
    /// Moved into Shoko's folder by its client, which seeds it from there (Move and keep seeding).
    pub seeds_in_place: bool,
}

const COLUMNS: &str = "id, franchise_id, eids_json, release_title, protocol, prowlarr_indexer_id, indexer, guid, info_hash, size,
    client_id, client_item_id, state, target_folder_id, placed_paths_json, shoko_file_ids_json, failure_reason, grabbed_at,
    completed_at, placed_at, verified_at, quality_id, custom_format_score, release_group, crc32, version, grab_trigger,
    client_status, progress, size_left, eta_seconds, output_path, seeding, last_progress_at, hashed_at, client_removed, files_chosen,
    audio_check, audio_tracks_json, placed_sizes_json, published_at, finished_at, seeds_in_place";

fn json_list<T: serde::de::DeserializeOwned>(text: Option<String>) -> Vec<T> {
    text.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}

fn grab_row(row: &SqliteRow) -> GrabRow {
    GrabRow {
        id: row.get(0),
        franchise_id: row.get(1),
        eids: json_list(row.get(2)),
        release_title: row.get(3),
        protocol: row.get(4),
        indexer_id: row.get(5),
        indexer: row.get(6),
        guid: row.get(7),
        info_hash: row.get(8),
        size: row.get::<Option<i64>, _>(9).unwrap_or(0),
        client_id: row.get(10),
        client_item_id: row.get(11),
        state: row.get(12),
        target_folder_id: row.get(13),
        placed_paths: json_list(row.get(14)),
        shoko_file_ids: json_list(row.get(15)),
        failure_reason: row.get(16),
        grabbed_at: row.get(17),
        completed_at: row.get(18),
        placed_at: row.get(19),
        verified_at: row.get(20),
        quality_id: row.get(21),
        custom_format_score: row.get(22),
        release_group: row.get(23),
        crc32: row.get(24),
        version: row.get(25),
        trigger: row.get(26),
        client_status: row.get(27),
        progress: row.get(28),
        size_left: row.get(29),
        eta_seconds: row.get(30),
        output_path: row.get(31),
        seeding: row.get(32),
        last_progress_at: row.get(33),
        hashed_at: row.get(34),
        client_removed: row.get(35),
        files_chosen: row.get(36),
        audio_check: row.get(37),
        audio_tracks: json_list(row.get(38)),
        placed_sizes: json_list(row.get(39)),
        published_at: row.get(40),
        finished_at: row.get(41),
        seeds_in_place: row.get(42),
    }
}

/// What the latest poll found for a grab.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GrabProgress {
    pub client_status: String,
    pub progress: f64,
    pub size_left: Option<i64>,
    pub eta_seconds: Option<i64>,
    pub output_path: Option<String>,
    pub seeding: bool,
}

/// A history event as stored.
#[derive(Debug, Clone, PartialEq)]
pub struct HistoryRow {
    pub id: i64,
    pub at: String,
    pub event: String,
    pub franchise_id: Option<i64>,
    pub eid: Option<i64>,
    pub data_json: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BlockedRow {
    pub id: i64,
    pub franchise_id: Option<i64>,
    pub release_title: Option<String>,
    pub guid: Option<String>,
    pub info_hash: Option<String>,
    pub reason: Option<String>,
    pub added_at: Option<String>,
}

impl Store {
    /// Records a new grab (state `grabbed`) and answers its ID. The client's ID is set by [`Store::set_grab_client_item`].
    pub async fn insert_grab(&self, grab: &GrabRow) -> Result<i64> {
        let id = sqlx::query_scalar(
            "INSERT INTO grab (franchise_id, eids_json, release_title, protocol, prowlarr_indexer_id, indexer, guid, info_hash, size,
                               client_id, client_item_id, state, quality_id, custom_format_score, release_group, crc32, version,
                               grab_trigger, grabbed_at, last_progress_at, published_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'grabbed', ?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING id",
        )
        .bind(grab.franchise_id)
        .bind(serde_json::to_string(&grab.eids).expect("a list serializes"))
        .bind(&grab.release_title)
        .bind(&grab.protocol)
        .bind(grab.indexer_id)
        .bind(&grab.indexer)
        .bind(&grab.guid)
        .bind(&grab.info_hash)
        .bind(grab.size)
        .bind(grab.client_id)
        .bind(&grab.client_item_id)
        .bind(grab.quality_id)
        .bind(grab.custom_format_score)
        .bind(&grab.release_group)
        .bind(&grab.crc32)
        .bind(grab.version)
        .bind(&grab.trigger)
        .bind(now())
        .bind(now())
        .bind(&grab.published_at)
        .fetch_one(self.pool())
        .await?;
        Ok(id)
    }

    pub async fn set_grab_client_item(&self, id: i64, client_item_id: &str) -> Result<()> {
        sqlx::query("UPDATE grab SET client_item_id = ? WHERE id = ?").bind(client_item_id).bind(id).execute(self.pool()).await?;
        Ok(())
    }

    pub async fn grab(&self, id: i64) -> Result<Option<GrabRow>> {
        let row = sqlx::query(&format!("SELECT {COLUMNS} FROM grab WHERE id = ?")).bind(id).fetch_optional(self.pool()).await?;
        Ok(row.as_ref().map(grab_row))
    }

    /// Grabs not yet in a final state, oldest first.
    pub async fn active_grabs(&self) -> Result<Vec<GrabRow>> {
        let finals = FINAL_GRAB_STATES.iter().map(|state| format!("'{state}'")).collect::<Vec<_>>().join(", ");
        let rows =
            sqlx::query(&format!("SELECT {COLUMNS} FROM grab WHERE state NOT IN ({finals}) ORDER BY id")).fetch_all(self.pool()).await?;
        Ok(rows.iter().map(grab_row).collect())
    }

    /// Every grab, newest first (for the queue's finished rows and tests).
    pub async fn recent_grabs(&self, limit: i64) -> Result<Vec<GrabRow>> {
        let rows = sqlx::query(&format!("SELECT {COLUMNS} FROM grab ORDER BY id DESC LIMIT ?")).bind(limit).fetch_all(self.pool()).await?;
        Ok(rows.iter().map(grab_row).collect())
    }

    /// Finished grabs still in their client: for "Remove completed". `unrecognized` ones too: their files reached
    /// Shoko, so what is left in the download folder of a usenet job is only its leftovers.
    pub async fn finished_grabs_on_client(&self, client_id: i64) -> Result<Vec<GrabRow>> {
        let rows = sqlx::query(&format!(
            "SELECT {COLUMNS} FROM grab WHERE client_id = ? AND client_removed = 0
               AND state IN ('verified', 'verified_other', 'unrecognized', 'orphaned_language', 'orphaned_duplicate', 'dumped') ORDER BY id"
        ))
        .bind(client_id)
        .fetch_all(self.pool())
        .await?;
        Ok(rows.iter().map(grab_row).collect())
    }

    /// The newest torrent grab still in its client whose files include this Shoko file: the other link of a file
    /// hardlinked into the library.
    pub async fn seeding_grab_of_file(&self, shoko_file_id: i64) -> Result<Option<GrabRow>> {
        let row = sqlx::query(&format!(
            "SELECT {COLUMNS} FROM grab WHERE protocol = 'torrent' AND client_removed = 0
               AND EXISTS (SELECT 1 FROM json_each(grab.shoko_file_ids_json) WHERE value = ?) ORDER BY id DESC LIMIT 1"
        ))
        .bind(shoko_file_id)
        .fetch_optional(self.pool())
        .await?;
        Ok(row.as_ref().map(grab_row))
    }

    /// Orphaned grabs still listed as in their client.
    pub async fn orphaned_grabs(&self) -> Result<Vec<GrabRow>> {
        let rows = sqlx::query(&format!(
            "SELECT {COLUMNS} FROM grab WHERE client_removed = 0 AND state IN ('orphaned_language', 'orphaned_duplicate') ORDER BY id"
        ))
        .fetch_all(self.pool())
        .await?;
        Ok(rows.iter().map(grab_row).collect())
    }

    /// Records what a poll found; `last_progress_at` moves only when the progress does.
    pub async fn set_grab_progress(&self, id: i64, progress: &GrabProgress) -> Result<()> {
        sqlx::query(
            "UPDATE grab SET client_status = ?, size_left = ?, eta_seconds = ?, output_path = COALESCE(?, output_path), seeding = ?,
                             last_progress_at = CASE WHEN ? > progress + 0.0001 THEN ? ELSE last_progress_at END,
                             progress = ?
             WHERE id = ?",
        )
        .bind(&progress.client_status)
        .bind(progress.size_left)
        .bind(progress.eta_seconds)
        .bind(&progress.output_path)
        .bind(progress.seeding)
        .bind(progress.progress)
        .bind(now())
        .bind(progress.progress)
        .bind(id)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    /// Moves a grab to a state, stamping the time that state records and the failure reason when given.
    pub async fn set_grab_state(&self, id: i64, state: &str, reason: Option<&str>) -> Result<()> {
        let stamp = match state {
            "placed" => Some("placed_at"),
            "hashing" => Some("hashed_at"),
            "verified" | "verified_other" => Some("verified_at"),
            "needs_target" => Some("completed_at"),
            _ => None,
        };
        let mut sql = String::from("UPDATE grab SET state = ?, failure_reason = COALESCE(?, failure_reason)");
        if let Some(column) = stamp {
            sql.push_str(&format!(", {column} = COALESCE({column}, ?)"));
        }
        if matches!(state, "placed" | "needs_target") {
            sql.push_str(", completed_at = COALESCE(completed_at, ?)");
        }
        sql.push_str(" WHERE id = ?");
        let mut query = sqlx::query(&sql).bind(state).bind(reason);
        if stamp.is_some() {
            query = query.bind(now());
        }
        if matches!(state, "placed" | "needs_target") {
            query = query.bind(now());
        }
        query.bind(id).execute(self.pool()).await?;
        Ok(())
    }

    /// Back to `placed`, waiting afresh for Shoko (after notifying it again).
    pub async fn restart_verification(&self, id: i64) -> Result<()> {
        sqlx::query("UPDATE grab SET state = 'placed', placed_at = ?, failure_reason = NULL, shoko_file_ids_json = NULL WHERE id = ?")
            .bind(now())
            .bind(id)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// Records when the client was first seen to have finished the download.
    pub async fn set_grab_finished(&self, id: i64) -> Result<()> {
        sqlx::query("UPDATE grab SET finished_at = COALESCE(finished_at, ?) WHERE id = ?")
            .bind(now())
            .bind(id)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// Records that the client moved the torrent into Shoko's folder and seeds it from there.
    pub async fn set_grab_seeds_in_place(&self, id: i64) -> Result<()> {
        sqlx::query("UPDATE grab SET seeds_in_place = 1 WHERE id = ?").bind(id).execute(self.pool()).await?;
        Ok(())
    }

    /// The newest downloads Shoko identified, for Activity > Timings.
    pub async fn identified_grabs(&self, limit: i64) -> Result<Vec<GrabRow>> {
        let rows = sqlx::query(&format!(
            "SELECT {COLUMNS} FROM grab WHERE id IN (
                 SELECT id FROM (SELECT id, ROW_NUMBER() OVER (PARTITION BY release_title, eids_json ORDER BY verified_at, id) AS nth
                     FROM grab WHERE state IN ('verified', 'verified_other') AND verified_at IS NOT NULL) WHERE nth = 1)
             ORDER BY verified_at DESC LIMIT ?"
        ))
        .bind(limit)
        .fetch_all(self.pool())
        .await?;
        Ok(rows.iter().map(grab_row).collect())
    }

    pub async fn set_grab_target(&self, id: i64, folder_id: i64) -> Result<()> {
        sqlx::query("UPDATE grab SET target_folder_id = ? WHERE id = ?").bind(folder_id).bind(id).execute(self.pool()).await?;
        Ok(())
    }

    pub async fn set_grab_placed(&self, id: i64, folder_id: i64, paths: &[String], sizes: &[i64]) -> Result<()> {
        sqlx::query("UPDATE grab SET target_folder_id = ?, placed_paths_json = ?, placed_sizes_json = ? WHERE id = ?")
            .bind(folder_id)
            .bind(serde_json::to_string(paths).expect("a list serializes"))
            .bind(serde_json::to_string(sizes).expect("a list serializes"))
            .bind(id)
            .execute(self.pool())
            .await?;
        self.set_grab_state(id, "placed", None).await
    }

    /// Takes a finished grab off the queue without changing its state (Remove on Activity > Queue).
    pub async fn dismiss_grab(&self, id: i64) -> Result<()> {
        sqlx::query("UPDATE grab SET dismissed = 1 WHERE id = ?").bind(id).execute(self.pool()).await?;
        Ok(())
    }

    /// Grabs taken off the queue by hand.
    pub async fn dismissed_grabs(&self) -> Result<std::collections::HashSet<i64>> {
        let ids: Vec<i64> = sqlx::query_scalar("SELECT id FROM grab WHERE dismissed = 1").fetch_all(self.pool()).await?;
        Ok(ids.into_iter().collect())
    }

    /// Recent grabs Shoko linked to other episodes than they targeted, to judge again.
    pub async fn grabs_verified_other(&self) -> Result<Vec<GrabRow>> {
        let rows =
            sqlx::query(&format!("SELECT {COLUMNS} FROM grab WHERE state = 'verified_other' AND dismissed = 0 ORDER BY id DESC LIMIT 200"))
                .fetch_all(self.pool())
                .await?;
        Ok(rows.iter().map(grab_row).collect())
    }

    /// Records the audio check of a verified grab.
    pub async fn set_grab_audio(&self, id: i64, check: &str, tracks: &[String]) -> Result<()> {
        sqlx::query("UPDATE grab SET audio_check = ?, audio_tracks_json = ? WHERE id = ?")
            .bind(check)
            .bind(serde_json::to_string(tracks).expect("a list serializes"))
            .bind(id)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// Verified grabs whose files lacked the wanted audio and are still in Shoko.
    pub async fn wrong_audio_grabs(&self) -> Result<Vec<GrabRow>> {
        let rows = sqlx::query(&format!(
            "SELECT {COLUMNS} FROM grab WHERE audio_check = 'wrong'
               AND EXISTS (SELECT 1 FROM local_file lf WHERE lf.shoko_file_id IN (SELECT value FROM json_each(grab.shoko_file_ids_json)))
             ORDER BY id"
        ))
        .fetch_all(self.pool())
        .await?;
        Ok(rows.iter().map(grab_row).collect())
    }

    /// Verified grabs in the last `hours` whose audio is not known yet: checked again until Shoko has read their
    /// media info.
    pub async fn grabs_awaiting_audio(&self, hours: i64) -> Result<Vec<GrabRow>> {
        let since = crate::format_time(time::OffsetDateTime::now_utc() - time::Duration::hours(hours));
        let rows = sqlx::query(&format!(
            "SELECT {COLUMNS} FROM grab WHERE state IN ('verified', 'verified_other')
               AND (audio_check IS NULL OR audio_check = 'unknown') AND verified_at >= ? ORDER BY id"
        ))
        .bind(since)
        .fetch_all(self.pool())
        .await?;
        Ok(rows.iter().map(grab_row).collect())
    }

    pub async fn set_grab_shoko_files(&self, id: i64, files: &[i64]) -> Result<()> {
        sqlx::query("UPDATE grab SET shoko_file_ids_json = ? WHERE id = ?")
            .bind(serde_json::to_string(files).expect("a list serializes"))
            .bind(id)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    pub async fn set_grab_client_removed(&self, id: i64) -> Result<()> {
        sqlx::query("UPDATE grab SET client_removed = 1 WHERE id = ?").bind(id).execute(self.pool()).await?;
        Ok(())
    }

    /// Sets episodes' status, leaving those Shoko has a file for (`have`) as they are.
    /// Answers the episodes whose status changed.
    pub async fn set_episodes_status(&self, eids: &[i64], status: &str) -> Result<Vec<crate::EpisodeStatusChange>> {
        let mut tx = self.begin().await?;
        let mut changed = Vec::new();
        for eid in eids {
            let row = sqlx::query(
                "UPDATE episode_state SET status = ? WHERE eid = ? AND status <> 'have' AND status <> ? RETURNING eid, franchise_id, status",
            )
            .bind(status)
            .bind(eid)
            .bind(status)
            .fetch_optional(&mut *tx)
            .await?;
            if let Some(row) = row {
                changed.push(crate::EpisodeStatusChange { eid: row.get(0), franchise_id: row.get(1), status: row.get(2) });
            }
        }
        tx.commit().await?;
        Ok(changed)
    }

    // ── Verification: what the mirror knows of placed files ──

    /// Shoko files with a location at one of these paths (as Shoko sees them): (file, path, size).
    pub async fn files_at_paths(&self, paths: &[String]) -> Result<Vec<(i64, String, i64)>> {
        let mut out = Vec::new();
        for path in paths {
            let rows =
                sqlx::query("SELECT shoko_file_id, path, size FROM local_file WHERE path = ?").bind(path).fetch_all(self.pool()).await?;
            out.extend(rows.iter().map(|row| (row.get(0), row.get(1), row.get(2))));
        }
        Ok(out)
    }

    /// Shoko files of exactly this size first seen at or after a time: a placed file Shoko has already moved.
    pub async fn files_by_size_since(&self, size: i64, since: &str) -> Result<Vec<i64>> {
        Ok(sqlx::query_scalar("SELECT DISTINCT shoko_file_id FROM local_file WHERE size = ? AND synced_at >= ?")
            .bind(size)
            .bind(since)
            .fetch_all(self.pool())
            .await?)
    }

    /// The episodes Shoko linked these files to: (file, eid).
    pub async fn file_episode_links(&self, files: &[i64]) -> Result<Vec<(i64, i64)>> {
        let mut out = Vec::new();
        for file in files {
            let rows = sqlx::query("SELECT shoko_file_id, eid FROM local_file_episode WHERE shoko_file_id = ?")
                .bind(file)
                .fetch_all(self.pool())
                .await?;
            out.extend(rows.iter().map(|row| (row.get(0), row.get(1))));
        }
        Ok(out)
    }

    /// Where Shoko keeps an anime's files: (managed folder, path), newest first.
    pub async fn anime_file_locations(&self, aid: i64) -> Result<Vec<(Option<i64>, String)>> {
        let rows = sqlx::query(
            "SELECT DISTINCT lf.managed_folder_id, lf.path FROM local_file lf
             JOIN local_file_episode lfe ON lfe.shoko_file_id = lf.shoko_file_id WHERE lfe.aid = ? ORDER BY lf.id DESC",
        )
        .bind(aid)
        .fetch_all(self.pool())
        .await?;
        Ok(rows.iter().map(|row| (row.get(0), row.get(1))).collect())
    }

    /// Every file location holding these episodes: (Shoko file, location).
    pub async fn locations_for_episodes(&self, eids: &[i64]) -> Result<Vec<(i64, i64)>> {
        let mut out: Vec<(i64, i64)> = Vec::new();
        for eid in eids {
            let rows = sqlx::query(
                "SELECT lf.shoko_file_id, lf.shoko_location_id FROM local_file lf
                 JOIN local_file_episode lfe ON lfe.shoko_file_id = lf.shoko_file_id WHERE lfe.eid = ?",
            )
            .bind(eid)
            .fetch_all(self.pool())
            .await?;
            for row in &rows {
                let pair = (row.get(0), row.get(1));
                if !out.contains(&pair) {
                    out.push(pair);
                }
            }
        }
        Ok(out)
    }

    /// The anime an episode belongs to.
    pub async fn aid_of_episode(&self, eid: i64) -> Result<Option<i64>> {
        Ok(sqlx::query_scalar("SELECT aid FROM anidb_episode WHERE eid = ?").bind(eid).fetch_optional(self.pool()).await?)
    }

    // ── Re-search on delete ──

    /// Episodes that lost their last file at or before `before`, with their state: (eid, franchise, monitored, status).
    pub async fn lost_episodes(&self, before: &str) -> Result<Vec<(i64, i64, bool, String)>> {
        let rows = sqlx::query(
            "SELECT l.eid, es.franchise_id, es.monitored AND f.monitored, es.status FROM episode_lost l
             JOIN episode_state es ON es.eid = l.eid JOIN franchise f ON f.id = es.franchise_id
             WHERE l.lost_at <= ? ORDER BY l.eid",
        )
        .bind(before)
        .fetch_all(self.pool())
        .await?;
        Ok(rows.iter().map(|row| (row.get(0), row.get(1), row.get(2), row.get(3))).collect())
    }

    /// Forgets lost episodes once handled (or ones no longer in any franchise).
    pub async fn forget_lost(&self, eids: &[i64]) -> Result<()> {
        for eid in eids {
            sqlx::query("DELETE FROM episode_lost WHERE eid = ?").bind(eid).execute(self.pool()).await?;
        }
        sqlx::query("DELETE FROM episode_lost WHERE eid NOT IN (SELECT eid FROM episode_state)").execute(self.pool()).await?;
        Ok(())
    }

    pub async fn set_grab_files_chosen(&self, id: i64) -> Result<()> {
        sqlx::query("UPDATE grab SET files_chosen = 1 WHERE id = ?").bind(id).execute(self.pool()).await?;
        Ok(())
    }

    // ── Blocklist ──

    pub async fn add_blocklist(
        &self,
        franchise_id: Option<i64>,
        title: &str,
        guid: Option<&str>,
        info_hash: Option<&str>,
        reason: &str,
    ) -> Result<i64> {
        let id = sqlx::query_scalar(
            "INSERT INTO blocklist (franchise_id, release_title, guid, info_hash, reason, added_at) VALUES (?, ?, ?, ?, ?, ?) RETURNING id",
        )
        .bind(franchise_id)
        .bind(title)
        .bind(guid)
        .bind(info_hash)
        .bind(reason)
        .bind(now())
        .fetch_one(self.pool())
        .await?;
        Ok(id)
    }

    /// One page of the blocklist, newest first, and the total.
    pub async fn blocklist_page(&self, page: i64, page_size: i64) -> Result<(Vec<BlockedRow>, i64)> {
        let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM blocklist").fetch_one(self.pool()).await?;
        let rows = sqlx::query(
            "SELECT id, franchise_id, release_title, guid, info_hash, reason, added_at FROM blocklist ORDER BY id DESC LIMIT ? OFFSET ?",
        )
        .bind(page_size)
        .bind((page - 1).max(0) * page_size)
        .fetch_all(self.pool())
        .await?;
        Ok((
            rows.iter()
                .map(|row| BlockedRow {
                    id: row.get(0),
                    franchise_id: row.get(1),
                    release_title: row.get(2),
                    guid: row.get(3),
                    info_hash: row.get(4),
                    reason: row.get(5),
                    added_at: row.get(6),
                })
                .collect(),
            total,
        ))
    }

    pub async fn delete_blocklist(&self, ids: &[i64]) -> Result<u64> {
        let mut removed = 0;
        for id in ids {
            removed += sqlx::query("DELETE FROM blocklist WHERE id = ?").bind(id).execute(self.pool()).await?.rows_affected();
        }
        Ok(removed)
    }

    // ── History ──

    /// One page of history, newest first, optionally of some events or one franchise or episode, and the total.
    pub async fn history_page(
        &self,
        page: i64,
        page_size: i64,
        events: &[String],
        franchise_id: Option<i64>,
        eid: Option<i64>,
    ) -> Result<(Vec<HistoryRow>, i64)> {
        let mut filter = String::from(" WHERE 1 = 1");
        if !events.is_empty() {
            filter.push_str(&format!(" AND event IN ({})", vec!["?"; events.len()].join(", ")));
        }
        if franchise_id.is_some() {
            filter.push_str(" AND franchise_id = ?");
        }
        if eid.is_some() {
            filter.push_str(" AND (eid = ? OR data_json LIKE ?)");
        }
        let like = eid.map(|eid| format!("%\"eids\":[%{eid}%")).unwrap_or_default();
        let count_sql = format!("SELECT COUNT(*) FROM history{filter}");
        let total: i64 = bind_history(&count_sql, events, franchise_id, eid, &like).fetch_one(self.pool()).await?.get(0);
        let page_sql = format!(
            "SELECT id, at, event, franchise_id, eid, COALESCE(data_json, '{{}}') FROM history{filter} ORDER BY id DESC LIMIT {page_size} OFFSET {}",
            (page - 1).max(0) * page_size
        );
        let rows = bind_history(&page_sql, events, franchise_id, eid, &like).fetch_all(self.pool()).await?;
        Ok((
            rows.iter()
                .map(|row| HistoryRow {
                    id: row.get(0),
                    at: row.get(1),
                    event: row.get(2),
                    franchise_id: row.get(3),
                    eid: row.get(4),
                    data_json: row.get(5),
                })
                .collect(),
            total,
        ))
    }
}

/// Binds a history query's filters in the order `history_page` writes them.
fn bind_history<'q>(
    sql: &'q str,
    events: &'q [String],
    franchise_id: Option<i64>,
    eid: Option<i64>,
    like: &'q str,
) -> sqlx::query::Query<'q, sqlx::Sqlite, sqlx::sqlite::SqliteArguments<'q>> {
    let mut query = sqlx::query(sql);
    for event in events {
        query = query.bind(event.as_str());
    }
    if let Some(id) = franchise_id {
        query = query.bind(id);
    }
    if let Some(eid) = eid {
        query = query.bind(eid).bind(like);
    }
    query
}
