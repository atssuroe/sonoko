//! Wrong links between files and episodes: what the detection reads, the user's marks, the journal of changes, and the
//! files in the dump and duplicates folders.

use std::collections::{HashMap, HashSet};

use sqlx::Row;
use sqlx::sqlite::SqliteRow;

use crate::{Result, Store, now};

/// A file with what its link is judged by: its path, its names and the episodes it is linked to (episode, percent).
#[derive(Debug, Clone, PartialEq)]
pub struct LinkedFile {
    pub shoko_file_id: i64,
    pub path: String,
    pub size: i64,
    pub ed2k: Option<String>,
    pub original_filename: Option<String>,
    pub episodes: Vec<(i64, i64)>,
}

/// How many episodes have several files, each way of counting: for comparing with Shoko's own count.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SharedCounts {
    /// Episodes linked to two or more files, parts of episodes included. Shoko counts these.
    pub linked: i64,
    /// Episodes that two or more files hold whole. Activity > Duplicates lists these.
    pub whole: i64,
}

/// A change to a link, or a file brought back into the library.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LinkChange {
    pub id: i64,
    /// relink | restore | import
    pub kind: String,
    /// started | moved | waiting | done | failed | undone
    pub state: String,
    pub shoko_file_id: Option<i64>,
    pub ed2k: Option<String>,
    pub size: i64,
    pub franchise_id: Option<i64>,
    pub aid: i64,
    pub eid: i64,
    pub old_eids: Vec<i64>,
    pub name: String,
    pub source_path: Option<String>,
    pub target_path: Option<String>,
    pub shoko_path: Option<String>,
    pub folder_id: Option<i64>,
    pub modified_at: Option<String>,
    pub old_release_json: Option<String>,
    pub new_release_json: Option<String>,
    pub origin_json: Option<String>,
    pub error: Option<String>,
    pub created_at: String,
    pub moved_at: Option<String>,
    pub updated_at: String,
}

const CHANGE: &str = "id, kind, state, shoko_file_id, ed2k, size, franchise_id, aid, eid, old_eids_json, name, source_path, target_path,
    shoko_path, folder_id, modified_at, old_release_json, new_release_json, origin_json, error, created_at, moved_at, updated_at";

fn list(text: String) -> Vec<i64> {
    serde_json::from_str(&text).unwrap_or_default()
}

fn json(eids: &[i64]) -> String {
    serde_json::to_string(eids).expect("a list serializes")
}

fn change_row(row: &SqliteRow) -> LinkChange {
    LinkChange {
        id: row.get(0),
        kind: row.get(1),
        state: row.get(2),
        shoko_file_id: row.get(3),
        ed2k: row.get(4),
        size: row.get(5),
        franchise_id: row.get(6),
        aid: row.get(7),
        eid: row.get(8),
        old_eids: list(row.get(9)),
        name: row.get(10),
        source_path: row.get(11),
        target_path: row.get(12),
        shoko_path: row.get(13),
        folder_id: row.get(14),
        modified_at: row.get(15),
        old_release_json: row.get(16),
        new_release_json: row.get(17),
        origin_json: row.get(18),
        error: row.get(19),
        created_at: row.get(20),
        moved_at: row.get(21),
        updated_at: row.get(22),
    }
}

/// A video file in the dump or duplicates folder.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct DumpFile {
    pub id: i64,
    /// dump | duplicates
    pub folder: String,
    pub path: String,
    pub size: i64,
    pub modified_at: String,
    pub added_at: String,
    pub grab_id: Option<i64>,
    pub franchise_id: Option<i64>,
    pub original_path: Option<String>,
    pub origin_eids: Vec<i64>,
    pub aid: Option<i64>,
    pub eid: Option<i64>,
    /// high | low | user
    pub confidence: Option<String>,
    pub reason: Option<String>,
    pub evidence_json: Option<String>,
    pub identified_at: Option<String>,
    pub checked_at: Option<String>,
    pub result: Option<String>,
    pub hold_eids: Vec<i64>,
    pub ignored: bool,
}

const DUMP: &str = "id, folder, path, size, modified_at, added_at, grab_id, franchise_id, original_path, origin_eids_json, aid, eid,
    confidence, reason, evidence_json, identified_at, checked_at, result, hold_eids_json, ignored";

fn dump_row(row: &SqliteRow) -> DumpFile {
    DumpFile {
        id: row.get(0),
        folder: row.get(1),
        path: row.get(2),
        size: row.get(3),
        modified_at: row.get(4),
        added_at: row.get(5),
        grab_id: row.get(6),
        franchise_id: row.get(7),
        original_path: row.get(8),
        origin_eids: list(row.get(9)),
        aid: row.get(10),
        eid: row.get(11),
        confidence: row.get(12),
        reason: row.get(13),
        evidence_json: row.get(14),
        identified_at: row.get(15),
        checked_at: row.get(16),
        result: row.get(17),
        hold_eids: list(row.get(18)),
        ignored: row.get(19),
    }
}

impl Store {
    // ── What the detection reads ──

    /// The anime with an episode that two or more files hold whole.
    pub async fn anime_with_shared_episodes(&self) -> Result<Vec<i64>> {
        Ok(sqlx::query_scalar("SELECT DISTINCT e.aid FROM v_duplicate_episode d JOIN anidb_episode e ON e.eid = d.eid ORDER BY e.aid")
            .fetch_all(self.pool())
            .await?)
    }

    pub async fn shared_counts(&self) -> Result<SharedCounts> {
        let linked = sqlx::query_scalar(
            "SELECT COUNT(*) FROM (SELECT eid FROM local_file_episode
               WHERE shoko_file_id IN (SELECT shoko_file_id FROM local_file)
               GROUP BY eid HAVING COUNT(DISTINCT shoko_file_id) >= 2)",
        )
        .fetch_one(self.pool())
        .await?;
        let whole = sqlx::query_scalar("SELECT COUNT(*) FROM v_duplicate_episode").fetch_one(self.pool()).await?;
        Ok(SharedCounts { linked, whole })
    }

    /// Every file with a link to an episode of this anime, each with all its links (the first location of each file).
    pub async fn linked_files(&self, aid: i64) -> Result<Vec<LinkedFile>> {
        let rows = sqlx::query(
            "SELECT lf.shoko_file_id, lf.path, lf.size, lf.ed2k, lf.original_filename, lfe.eid, lfe.percent
             FROM local_file_episode lfe
             JOIN local_file lf ON lf.id = (SELECT MIN(id) FROM local_file WHERE shoko_file_id = lfe.shoko_file_id)
             WHERE lfe.shoko_file_id IN (SELECT o.shoko_file_id FROM local_file_episode o JOIN anidb_episode e ON e.eid = o.eid WHERE e.aid = ?)
             ORDER BY lf.shoko_file_id, lfe.eid",
        )
        .bind(aid)
        .fetch_all(self.pool())
        .await?;
        let mut out: Vec<LinkedFile> = Vec::new();
        for row in &rows {
            let link = (row.get(5), row.get(6));
            let id: i64 = row.get(0);
            if let Some(file) = out.last_mut().filter(|file| file.shoko_file_id == id) {
                file.episodes.push(link);
                continue;
            }
            out.push(LinkedFile {
                shoko_file_id: id,
                path: row.get(1),
                size: row.get(2),
                ed2k: row.get(3),
                original_filename: row.get(4),
                episodes: vec![link],
            });
        }
        Ok(out)
    }

    /// The anime a file's episodes belong to.
    pub async fn anime_of_file(&self, shoko_file_id: i64) -> Result<Vec<i64>> {
        Ok(sqlx::query_scalar(
            "SELECT DISTINCT e.aid FROM local_file_episode lfe JOIN anidb_episode e ON e.eid = lfe.eid WHERE lfe.shoko_file_id = ?",
        )
        .bind(shoko_file_id)
        .fetch_all(self.pool())
        .await?)
    }

    /// The files that hold the whole of an episode.
    pub async fn whole_files(&self, eid: i64) -> Result<Vec<i64>> {
        Ok(sqlx::query_scalar(
            "SELECT DISTINCT lfe.shoko_file_id FROM local_file_episode lfe JOIN local_file lf ON lf.shoko_file_id = lfe.shoko_file_id
             WHERE lfe.eid = ? AND lfe.percent >= 100 ORDER BY lfe.shoko_file_id",
        )
        .bind(eid)
        .fetch_all(self.pool())
        .await?)
    }

    /// One AniDB episode.
    pub async fn episode(&self, eid: i64) -> Result<Option<crate::EpisodeRow>> {
        let Some(aid) = self.aid_of_episode(eid).await? else { return Ok(None) };
        Ok(self.episodes_of(aid).await?.into_iter().find(|episode| episode.eid == eid))
    }

    /// An episode's franchise, whether it is monitored, and its status.
    pub async fn episode_wanted(&self, eid: i64) -> Result<Option<(i64, bool, String)>> {
        let row = sqlx::query(
            "SELECT es.franchise_id, es.monitored AND f.monitored, es.status FROM episode_state es
             JOIN franchise f ON f.id = es.franchise_id WHERE es.eid = ?",
        )
        .bind(eid)
        .fetch_optional(self.pool())
        .await?;
        Ok(row.map(|row| (row.get(0), row.get(1), row.get(2))))
    }

    // ── Marks ──

    /// Marks a file's link as right (`Some(eid)`), or clears the mark.
    pub async fn mark_link(&self, ed2k: &str, size: i64, eid: Option<i64>) -> Result<()> {
        let query = match eid {
            Some(eid) => sqlx::query(
                "INSERT INTO link_mark (ed2k, size, eid, marked_at) VALUES (?, ?, ?, ?)
                 ON CONFLICT (ed2k, size) DO UPDATE SET eid = excluded.eid, marked_at = excluded.marked_at",
            )
            .bind(ed2k)
            .bind(size)
            .bind(eid)
            .bind(now()),
            None => sqlx::query("DELETE FROM link_mark WHERE ed2k = ? AND size = ?").bind(ed2k).bind(size),
        };
        query.execute(self.pool()).await?;
        Ok(())
    }

    /// The marked links: (hash, size) → episode.
    pub async fn link_marks(&self) -> Result<HashMap<(String, i64), i64>> {
        let rows = sqlx::query("SELECT ed2k, size, eid FROM link_mark").fetch_all(self.pool()).await?;
        Ok(rows.iter().map(|row| ((row.get(0), row.get(1)), row.get(2))).collect())
    }

    /// Records a file's hash, for one mirrored before hashes were kept.
    pub async fn set_file_hash(&self, shoko_file_id: i64, ed2k: &str) -> Result<()> {
        sqlx::query("UPDATE local_file SET ed2k = ? WHERE shoko_file_id = ?").bind(ed2k).bind(shoko_file_id).execute(self.pool()).await?;
        Ok(())
    }

    // ── The journal ──

    pub async fn insert_link_change(&self, change: &LinkChange) -> Result<i64> {
        Ok(sqlx::query_scalar(
            "INSERT INTO link_change (kind, state, shoko_file_id, ed2k, size, franchise_id, aid, eid, old_eids_json, name, source_path,
                                      target_path, shoko_path, folder_id, modified_at, old_release_json, origin_json, created_at, updated_at)
             VALUES (?, 'started', ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING id",
        )
        .bind(&change.kind)
        .bind(change.shoko_file_id)
        .bind(&change.ed2k)
        .bind(change.size)
        .bind(change.franchise_id)
        .bind(change.aid)
        .bind(change.eid)
        .bind(json(&change.old_eids))
        .bind(&change.name)
        .bind(&change.source_path)
        .bind(&change.target_path)
        .bind(&change.shoko_path)
        .bind(change.folder_id)
        .bind(&change.modified_at)
        .bind(&change.old_release_json)
        .bind(&change.origin_json)
        .bind(now())
        .bind(now())
        .fetch_one(self.pool())
        .await?)
    }

    pub async fn link_change(&self, id: i64) -> Result<Option<LinkChange>> {
        let row = sqlx::query(&format!("SELECT {CHANGE} FROM link_change WHERE id = ?")).bind(id).fetch_optional(self.pool()).await?;
        Ok(row.as_ref().map(change_row))
    }

    /// The newest changes.
    pub async fn link_changes(&self, limit: i64) -> Result<Vec<LinkChange>> {
        let rows =
            sqlx::query(&format!("SELECT {CHANGE} FROM link_change ORDER BY id DESC LIMIT ?")).bind(limit).fetch_all(self.pool()).await?;
        Ok(rows.iter().map(change_row).collect())
    }

    /// Changes not finished: begun, moved, or waiting for Shoko.
    pub async fn open_link_changes(&self) -> Result<Vec<LinkChange>> {
        let rows = sqlx::query(&format!("SELECT {CHANGE} FROM link_change WHERE state IN ('started', 'moved', 'waiting') ORDER BY id"))
            .fetch_all(self.pool())
            .await?;
        Ok(rows.iter().map(change_row).collect())
    }

    /// Moves a change on, stamping when the file moved, with why it stopped (cleared when it goes on).
    pub async fn set_link_change_state(&self, id: i64, state: &str, error: Option<&str>) -> Result<()> {
        sqlx::query(
            "UPDATE link_change SET state = ?1, error = ?2, updated_at = ?3,
                moved_at = CASE WHEN ?1 = 'moved' THEN COALESCE(moved_at, ?3) ELSE moved_at END WHERE id = ?4",
        )
        .bind(state)
        .bind(error)
        .bind(now())
        .bind(id)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    /// Starts a change's wait for Shoko afresh.
    pub async fn restart_link_change(&self, id: i64) -> Result<()> {
        sqlx::query("UPDATE link_change SET state = 'moved', error = NULL, moved_at = ?1, updated_at = ?1 WHERE id = ?2")
            .bind(now())
            .bind(id)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// Records which file a change turned out to be, and what Shoko had on it before.
    pub async fn set_link_change_file(
        &self,
        id: i64,
        shoko_file_id: i64,
        ed2k: &str,
        old_eids: &[i64],
        old_release: Option<&str>,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE link_change SET shoko_file_id = ?, ed2k = ?, old_eids_json = ?, old_release_json = ?, updated_at = ? WHERE id = ?",
        )
        .bind(shoko_file_id)
        .bind(ed2k)
        .bind(json(old_eids))
        .bind(old_release)
        .bind(now())
        .bind(id)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    /// Records the release a change is about to save.
    pub async fn set_link_change_release(&self, id: i64, new_release: &str) -> Result<()> {
        sqlx::query("UPDATE link_change SET new_release_json = ?, updated_at = ? WHERE id = ?")
            .bind(new_release)
            .bind(now())
            .bind(id)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// Records where a change puts its file.
    pub async fn set_link_change_target(&self, id: i64, target: &str, shoko_path: &str) -> Result<()> {
        sqlx::query("UPDATE link_change SET target_path = ?, shoko_path = ?, updated_at = ? WHERE id = ?")
            .bind(target)
            .bind(shoko_path)
            .bind(now())
            .bind(id)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    // ── The dump and duplicates folders ──

    pub async fn dump_files(&self) -> Result<Vec<DumpFile>> {
        let rows = sqlx::query(&format!("SELECT {DUMP} FROM dump_file ORDER BY folder, path")).fetch_all(self.pool()).await?;
        Ok(rows.iter().map(dump_row).collect())
    }

    pub async fn dump_file(&self, id: i64) -> Result<Option<DumpFile>> {
        let row = sqlx::query(&format!("SELECT {DUMP} FROM dump_file WHERE id = ?")).bind(id).fetch_optional(self.pool()).await?;
        Ok(row.as_ref().map(dump_row))
    }

    /// Adds a file to the inventory, or brings its size and time up to date: one that changed is to be identified again.
    /// What is known of where it came from is kept unless `file` says more.
    pub async fn save_dump_file(&self, file: &DumpFile) -> Result<i64> {
        Ok(sqlx::query_scalar(
            "INSERT INTO dump_file (folder, path, size, modified_at, added_at, grab_id, franchise_id, original_path, origin_eids_json,
                                    aid, eid, confidence, reason, evidence_json, identified_at, hold_eids_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
             ON CONFLICT (path) DO UPDATE SET
               folder = excluded.folder,
               identified_at = CASE WHEN size = excluded.size AND modified_at = excluded.modified_at THEN identified_at END,
               checked_at = CASE WHEN size = excluded.size AND modified_at = excluded.modified_at THEN checked_at END,
               result = CASE WHEN size = excluded.size AND modified_at = excluded.modified_at THEN result END,
               confidence = CASE WHEN size = excluded.size AND modified_at = excluded.modified_at THEN confidence END,
               size = excluded.size, modified_at = excluded.modified_at,
               grab_id = COALESCE(excluded.grab_id, grab_id), franchise_id = COALESCE(excluded.franchise_id, franchise_id),
               original_path = COALESCE(excluded.original_path, original_path),
               origin_eids_json = CASE WHEN excluded.origin_eids_json <> '[]' THEN excluded.origin_eids_json ELSE origin_eids_json END,
               hold_eids_json = CASE WHEN excluded.hold_eids_json <> '[]' THEN excluded.hold_eids_json ELSE hold_eids_json END
             RETURNING id",
        )
        .bind(&file.folder)
        .bind(&file.path)
        .bind(file.size)
        .bind(&file.modified_at)
        .bind(if file.added_at.is_empty() { now() } else { file.added_at.clone() })
        .bind(file.grab_id)
        .bind(file.franchise_id)
        .bind(&file.original_path)
        .bind(json(&file.origin_eids))
        .bind(file.aid)
        .bind(file.eid)
        .bind(&file.confidence)
        .bind(&file.reason)
        .bind(&file.evidence_json)
        .bind(&file.identified_at)
        .bind(json(&file.hold_eids))
        .fetch_one(self.pool())
        .await?)
    }

    /// Records what a check made of a file: its franchise, episode and why.
    pub async fn set_dump_file_episode(&self, file: &DumpFile) -> Result<()> {
        sqlx::query(
            "UPDATE dump_file SET franchise_id = ?, aid = ?, eid = ?, confidence = ?, reason = ?, evidence_json = ?, identified_at = ?
             WHERE id = ?",
        )
        .bind(file.franchise_id)
        .bind(file.aid)
        .bind(file.eid)
        .bind(&file.confidence)
        .bind(&file.reason)
        .bind(&file.evidence_json)
        .bind(now())
        .bind(file.id)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    pub async fn set_dump_file_result(&self, id: i64, result: &str) -> Result<()> {
        sqlx::query("UPDATE dump_file SET result = ?, checked_at = ? WHERE id = ?")
            .bind(result)
            .bind(now())
            .bind(id)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    pub async fn set_dump_file_ignored(&self, id: i64, ignored: bool) -> Result<()> {
        sqlx::query("UPDATE dump_file SET ignored = ? WHERE id = ?").bind(ignored).bind(id).execute(self.pool()).await?;
        Ok(())
    }

    /// Sets which episodes automatic search leaves alone while the file is in its folder (none: search them again).
    pub async fn set_dump_file_hold(&self, id: i64, eids: &[i64]) -> Result<()> {
        sqlx::query("UPDATE dump_file SET hold_eids_json = ? WHERE id = ?").bind(json(eids)).bind(id).execute(self.pool()).await?;
        Ok(())
    }

    pub async fn delete_dump_file(&self, id: i64) -> Result<()> {
        sqlx::query("DELETE FROM dump_file WHERE id = ?").bind(id).execute(self.pool()).await?;
        Ok(())
    }

    /// The episodes automatic search leaves alone: a file sent to the dump folder holds them.
    pub async fn held_episodes(&self) -> Result<HashSet<i64>> {
        let eids: Vec<i64> = sqlx::query_scalar("SELECT DISTINCT held.value FROM dump_file, json_each(dump_file.hold_eids_json) AS held")
            .fetch_all(self.pool())
            .await?;
        Ok(eids.into_iter().collect())
    }

    /// The newest `fileMoved` or `sentToDump` event whose file went to this path: (franchise, data).
    pub async fn moved_to(&self, path: &str) -> Result<Option<(Option<i64>, String)>> {
        let row = sqlx::query(
            "SELECT franchise_id, data_json FROM history WHERE event IN ('fileMoved', 'sentToDump') AND json_extract(data_json, '$.to') = ?
             ORDER BY id DESC LIMIT 1",
        )
        .bind(path)
        .fetch_optional(self.pool())
        .await?;
        Ok(row.map(|row| (row.get(0), row.get(1))))
    }
}
