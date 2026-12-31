//! Writes and reads for the library tables: franchises, entries, overrides and episode states.

use std::collections::{HashMap, HashSet};

use serde::Serialize;
use sqlx::{Row, SqliteConnection};

use crate::{Result, Store, now};

/// What the franchise engine needs from one mirrored anime.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimeFactsRow {
    pub aid: i64,
    pub kind: String,
    pub title: String,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub eps_regular: Option<i64>,
    pub shoko_series_id: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FranchiseRow {
    pub id: i64,
    pub anchor_aid: i64,
    pub title: String,
    pub title_override: Option<String>,
    pub sort_title: Option<String>,
    pub monitored: bool,
    pub monitor_new_entries: String,
    pub quality_profile_id: i64,
    pub target_folder_id: Option<i64>,
    pub sort_direction: Option<String>,
    pub policy_json: Option<String>,
    pub needs_review: bool,
    pub added_at: String,
    /// english | japanese | any; `None` follows the library's default.
    pub audio_language: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EntryRow {
    pub franchise_id: i64,
    pub aid: i64,
    pub kind: String,
    pub relation_badge: Option<String>,
    pub visibility: String,
    pub sort_date: Option<String>,
    pub approx_date: bool,
    pub sort_order: i64,
    pub season_number: Option<i64>,
    pub merged_into_aid: Option<i64>,
    pub monitored: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverrideRow {
    pub id: i64,
    pub franchise_id: i64,
    pub aid: Option<i64>,
    pub kind: String,
    pub payload_json: String,
    pub created_at: String,
    pub orphaned: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkRow {
    pub aid: i64,
    pub related_aid: i64,
    #[serde(rename = "type")]
    pub kind: String,
    /// The linked anime's title, when the mirror has it.
    pub related_title: Option<String>,
    /// The franchise holding the linked anime, if any.
    pub related_franchise_id: Option<i64>,
}

/// An episode of a franchise, joined with its mirror row and file coverage.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EpisodeView {
    pub eid: i64,
    pub aid: i64,
    pub franchise_id: i64,
    pub ep_type: i64,
    pub ep_number: i64,
    pub title_en: Option<String>,
    pub title_romaji: Option<String>,
    pub air_date: Option<String>,
    pub absolute_number: Option<i64>,
    pub monitored: bool,
    pub status: String,
    pub file_count: i64,
    pub shoko_episode_id: Option<i64>,
}

/// Counts for one franchise, for the library list.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FranchiseStats {
    pub entry_count: i64,
    /// Regular episodes that aired, on shown entries.
    pub episode_count: i64,
    /// Regular episodes on shown entries, aired or not.
    pub total_episode_count: i64,
    /// Regular episodes Shoko has a whole file for.
    pub episode_file_count: i64,
    pub monitored_missing: i64,
    pub size_on_disk: i64,
}

/// One entry's input to [`write_entries`].
#[derive(Debug, Clone, PartialEq)]
pub struct NewEntry {
    pub aid: i64,
    pub kind: String,
    pub relation_badge: Option<String>,
    pub hidden: bool,
    pub sort_date: Option<String>,
    pub approx_date: bool,
    pub season_number: Option<i64>,
    pub merged_into_aid: Option<i64>,
}

const FRANCHISE_COLUMNS: &str = "id, anchor_aid, title, title_override, sort_title, monitored, monitor_new_entries, quality_profile_id, \
     target_folder_id, sort_direction, policy_json, needs_review, added_at, audio_language";

fn franchise_from(row: &sqlx::sqlite::SqliteRow) -> FranchiseRow {
    FranchiseRow {
        id: row.get(0),
        anchor_aid: row.get(1),
        title: row.get(2),
        title_override: row.get(3),
        sort_title: row.get(4),
        monitored: row.get(5),
        monitor_new_entries: row.get(6),
        quality_profile_id: row.get(7),
        target_folder_id: row.get(8),
        sort_direction: row.get(9),
        policy_json: row.get(10),
        needs_review: row.get(11),
        added_at: row.get(12),
        audio_language: row.get(13),
    }
}

const ENTRY_COLUMNS: &str =
    "franchise_id, aid, kind, relation_badge, visibility, sort_date, approx_date, sort_order, season_number, merged_into_aid, monitored";

fn entry_from(row: &sqlx::sqlite::SqliteRow) -> EntryRow {
    EntryRow {
        franchise_id: row.get(0),
        aid: row.get(1),
        kind: row.get(2),
        relation_badge: row.get(3),
        visibility: row.get(4),
        sort_date: row.get(5),
        approx_date: row.get(6),
        sort_order: row.get(7),
        season_number: row.get(8),
        merged_into_aid: row.get(9),
        monitored: row.get(10),
    }
}

fn override_from(row: &sqlx::sqlite::SqliteRow) -> OverrideRow {
    OverrideRow {
        id: row.get(0),
        franchise_id: row.get(1),
        aid: row.get(2),
        kind: row.get(3),
        payload_json: row.get(4),
        created_at: row.get(5),
        orphaned: row.get(6),
    }
}

// ── Reads for the engine ────────────────────────────────────────────────────

pub async fn all_anime_facts(conn: &mut SqliteConnection) -> Result<Vec<AnimeFactsRow>> {
    let rows = sqlx::query("SELECT aid, type, main_title, start_date, end_date, eps_regular, shoko_series_id FROM anidb_anime")
        .fetch_all(&mut *conn)
        .await?;
    Ok(rows
        .iter()
        .map(|row| AnimeFactsRow {
            aid: row.get(0),
            kind: row.get(1),
            title: row.get(2),
            start_date: row.get(3),
            end_date: row.get(4),
            eps_regular: row.get(5),
            shoko_series_id: row.get(6),
        })
        .collect())
}

pub async fn all_relations(conn: &mut SqliteConnection) -> Result<Vec<(i64, i64, String)>> {
    let rows = sqlx::query("SELECT aid, related_aid, type FROM anidb_relation").fetch_all(&mut *conn).await?;
    Ok(rows.iter().map(|row| (row.get(0), row.get(1), row.get(2))).collect())
}

/// `(eid, aid, ep_number)` of every regular episode.
pub async fn regular_episodes(conn: &mut SqliteConnection) -> Result<Vec<(i64, i64, i64)>> {
    let rows = sqlx::query("SELECT eid, aid, ep_number FROM anidb_episode WHERE ep_type = 1").fetch_all(&mut *conn).await?;
    Ok(rows.iter().map(|row| (row.get(0), row.get(1), row.get(2))).collect())
}

/// Collected anime (with a Shoko series) that no franchise holds, oldest first.
pub async fn collected_unassigned(conn: &mut SqliteConnection) -> Result<Vec<i64>> {
    Ok(sqlx::query_scalar(
        "SELECT aid FROM anidb_anime WHERE shoko_series_id IS NOT NULL AND aid NOT IN (SELECT aid FROM franchise_entry)
         ORDER BY start_date IS NULL, start_date, aid",
    )
    .fetch_all(&mut *conn)
    .await?)
}

/// Franchises holding any of the anime, or an entry related to one of them.
pub async fn franchises_touching(conn: &mut SqliteConnection, aids: &[i64]) -> Result<Vec<i64>> {
    let mut found = Vec::new();
    for aid in aids {
        let ids: Vec<i64> = sqlx::query_scalar(
            "SELECT DISTINCT franchise_id FROM franchise_entry WHERE aid = ?1
               OR aid IN (SELECT related_aid FROM anidb_relation WHERE aid = ?1)
               OR aid IN (SELECT aid FROM anidb_relation WHERE related_aid = ?1)",
        )
        .bind(aid)
        .fetch_all(&mut *conn)
        .await?;
        found.extend(ids);
    }
    found.sort_unstable();
    found.dedup();
    Ok(found)
}

/// Every entry's franchise, by aid.
pub async fn entry_owners(conn: &mut SqliteConnection) -> Result<HashMap<i64, i64>> {
    let rows = sqlx::query("SELECT aid, franchise_id FROM franchise_entry").fetch_all(&mut *conn).await?;
    Ok(rows.iter().map(|row| (row.get(0), row.get(1))).collect())
}

pub async fn all_overrides(conn: &mut SqliteConnection) -> Result<Vec<OverrideRow>> {
    let rows = sqlx::query("SELECT id, franchise_id, aid, kind, payload_json, created_at, orphaned FROM franchise_override ORDER BY id")
        .fetch_all(&mut *conn)
        .await?;
    Ok(rows.iter().map(override_from).collect())
}

pub async fn franchise_row(conn: &mut SqliteConnection, id: i64) -> Result<Option<FranchiseRow>> {
    let row = sqlx::query(&format!("SELECT {FRANCHISE_COLUMNS} FROM franchise WHERE id = ?")).bind(id).fetch_optional(&mut *conn).await?;
    Ok(row.as_ref().map(franchise_from))
}

pub async fn entry_rows(conn: &mut SqliteConnection, franchise_id: i64) -> Result<Vec<EntryRow>> {
    let rows = sqlx::query(&format!("SELECT {ENTRY_COLUMNS} FROM franchise_entry WHERE franchise_id = ? ORDER BY sort_order"))
        .bind(franchise_id)
        .fetch_all(&mut *conn)
        .await?;
    Ok(rows.iter().map(entry_from).collect())
}

/// Of the given anime, those some Shoko file holds.
pub async fn aids_with_files(conn: &mut SqliteConnection, aids: &[i64]) -> Result<HashSet<i64>> {
    let mut found = HashSet::new();
    for aid in aids {
        let has: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM local_file_episode lfe JOIN local_file lf ON lf.shoko_file_id = lfe.shoko_file_id
                            WHERE lfe.aid = ?)",
        )
        .bind(aid)
        .fetch_one(&mut *conn)
        .await?;
        if has {
            found.insert(*aid);
        }
    }
    Ok(found)
}

// ── Writes ──────────────────────────────────────────────────────────────────

/// A lower-case title without a leading article, for sorting.
pub fn sort_title(title: &str) -> String {
    let lower = title.trim().to_lowercase();
    for article in ["the ", "a ", "an "] {
        if let Some(rest) = lower.strip_prefix(article) {
            return rest.to_string();
        }
    }
    lower
}

pub async fn insert_franchise(
    conn: &mut SqliteConnection,
    anchor_aid: i64,
    title: &str,
    monitored: bool,
    monitor_new_entries: &str,
) -> Result<i64> {
    let id = sqlx::query_scalar(
        "INSERT INTO franchise (anchor_aid, title, sort_title, monitored, monitor_new_entries, quality_profile_id, added_at)
         VALUES (?, ?, ?, ?, ?, 1, ?) RETURNING id",
    )
    .bind(anchor_aid)
    .bind(title)
    .bind(sort_title(title))
    .bind(monitored)
    .bind(monitor_new_entries)
    .bind(now())
    .fetch_one(&mut *conn)
    .await?;
    Ok(id)
}

pub async fn update_franchise_layout(conn: &mut SqliteConnection, id: i64, title: &str, needs_review: bool) -> Result<()> {
    sqlx::query("UPDATE franchise SET title = ?, sort_title = ?, needs_review = ? WHERE id = ?")
        .bind(title)
        .bind(sort_title(title))
        .bind(needs_review)
        .bind(id)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// The fingerprint of what the franchise's last rebuild wrote.
pub async fn franchise_layout_hash(conn: &mut SqliteConnection, id: i64) -> Result<Option<String>> {
    Ok(sqlx::query_scalar("SELECT layout_hash FROM franchise WHERE id = ?").bind(id).fetch_optional(&mut *conn).await?.flatten())
}

pub async fn set_franchise_layout_hash(conn: &mut SqliteConnection, id: i64, hash: &str) -> Result<()> {
    sqlx::query("UPDATE franchise SET layout_hash = ? WHERE id = ?").bind(hash).bind(id).execute(&mut *conn).await?;
    Ok(())
}

/// `(count, sum of eids, sum of types)` of every episode of these anime: changes when an episode is added or removed.
pub async fn episodes_fingerprint(conn: &mut SqliteConnection, aids: &[i64]) -> Result<(i64, i64, i64)> {
    let aids = serde_json::to_string(aids).expect("ids serialize");
    let row = sqlx::query(
        "SELECT COUNT(*), COALESCE(SUM(eid), 0), COALESCE(SUM(ep_type), 0) FROM anidb_episode
         WHERE aid IN (SELECT value FROM json_each(?))",
    )
    .bind(aids)
    .fetch_one(&mut *conn)
    .await?;
    Ok((row.get(0), row.get(1), row.get(2)))
}

/// Each episode's entry position (the UI's season), for these episodes only.
pub async fn entry_positions(conn: &mut SqliteConnection, eids: &[i64]) -> Result<std::collections::HashMap<i64, i64>> {
    let eids = serde_json::to_string(eids).expect("ids serialize");
    let rows = sqlx::query(
        "SELECT e.eid, fe.sort_order FROM anidb_episode e JOIN franchise_entry fe ON fe.aid = e.aid
         WHERE e.eid IN (SELECT value FROM json_each(?))",
    )
    .bind(eids)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows.iter().map(|row| (row.get(0), row.get(1))).collect())
}

/// The user-editable fields of a franchise.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FranchiseEdit {
    pub monitored: Option<bool>,
    pub monitor_new_entries: Option<String>,
    /// `Some(None)` clears it.
    pub title_override: Option<Option<String>>,
    pub sort_direction: Option<Option<String>>,
    pub quality_profile_id: Option<i64>,
    /// `Some(None)` returns to the library's default.
    pub audio_language: Option<Option<String>>,
}

pub async fn edit_franchise(conn: &mut SqliteConnection, id: i64, edit: &FranchiseEdit) -> Result<()> {
    if let Some(monitored) = edit.monitored {
        sqlx::query("UPDATE franchise SET monitored = ? WHERE id = ?").bind(monitored).bind(id).execute(&mut *conn).await?;
    }
    if let Some(mode) = &edit.monitor_new_entries {
        sqlx::query("UPDATE franchise SET monitor_new_entries = ? WHERE id = ?").bind(mode).bind(id).execute(&mut *conn).await?;
    }
    if let Some(title) = &edit.title_override {
        sqlx::query("UPDATE franchise SET title_override = ? WHERE id = ?").bind(title).bind(id).execute(&mut *conn).await?;
    }
    if let Some(direction) = &edit.sort_direction {
        sqlx::query("UPDATE franchise SET sort_direction = ? WHERE id = ?").bind(direction).bind(id).execute(&mut *conn).await?;
    }
    if let Some(profile) = edit.quality_profile_id {
        sqlx::query("UPDATE franchise SET quality_profile_id = ? WHERE id = ?").bind(profile).bind(id).execute(&mut *conn).await?;
    }
    if let Some(language) = &edit.audio_language {
        sqlx::query("UPDATE franchise SET audio_language = ? WHERE id = ?").bind(language).bind(id).execute(&mut *conn).await?;
    }
    Ok(())
}

/// Builds a franchise from another of its anime from now on.
pub async fn set_franchise_anchor(conn: &mut SqliteConnection, id: i64, aid: i64) -> Result<()> {
    sqlx::query("UPDATE franchise SET anchor_aid = ? WHERE id = ?").bind(aid).bind(id).execute(&mut *conn).await?;
    Ok(())
}

/// Removes every pin of an anime, in whichever franchise.
pub async fn delete_pins_of(conn: &mut SqliteConnection, aid: i64) -> Result<()> {
    sqlx::query("DELETE FROM franchise_override WHERE aid = ? AND kind = 'pin'").bind(aid).execute(&mut *conn).await?;
    Ok(())
}

/// Removes a franchise with its entries, links, episode states and overrides. Files are never touched.
pub async fn delete_franchise(conn: &mut SqliteConnection, id: i64) -> Result<bool> {
    sqlx::query("DELETE FROM franchise_override WHERE franchise_id = ?").bind(id).execute(&mut *conn).await?;
    let done = sqlx::query("DELETE FROM franchise WHERE id = ?").bind(id).execute(&mut *conn).await?;
    Ok(done.rows_affected() > 0)
}

/// Replaces a franchise's entries with the computed ones, in display order.
///
/// Entries already there keep their monitoring; new ones get `monitored_for_new`. Entries no longer computed are
/// removed (the library gives collected ones a franchise of their own). Answers the removed aids.
pub async fn write_entries(
    conn: &mut SqliteConnection,
    franchise_id: i64,
    entries: &[NewEntry],
    monitored_for_new: impl Fn(&NewEntry) -> bool,
) -> Result<Vec<i64>> {
    let existing: HashMap<i64, EntryRow> = entry_rows(conn, franchise_id).await?.into_iter().map(|row| (row.aid, row)).collect();
    let computed: HashSet<i64> = entries.iter().map(|entry| entry.aid).collect();
    let mut removed: Vec<i64> = existing.keys().copied().filter(|aid| !computed.contains(aid)).collect();
    removed.sort_by_key(|aid| existing[aid].sort_order);
    for aid in &removed {
        sqlx::query("DELETE FROM franchise_entry WHERE franchise_id = ? AND aid = ?")
            .bind(franchise_id)
            .bind(aid)
            .execute(&mut *conn)
            .await?;
    }
    for (index, entry) in entries.iter().enumerate() {
        let monitored = existing.get(&entry.aid).map(|row| row.monitored).unwrap_or_else(|| monitored_for_new(entry));
        sqlx::query(
            "INSERT INTO franchise_entry (franchise_id, aid, kind, relation_badge, visibility, sort_date, approx_date, sort_order, season_number, merged_into_aid, monitored)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT (franchise_id, aid) DO UPDATE SET kind = excluded.kind, relation_badge = excluded.relation_badge,
               visibility = excluded.visibility, sort_date = excluded.sort_date, approx_date = excluded.approx_date,
               sort_order = excluded.sort_order, season_number = excluded.season_number, merged_into_aid = excluded.merged_into_aid",
        )
        .bind(franchise_id)
        .bind(entry.aid)
        .bind(&entry.kind)
        .bind(&entry.relation_badge)
        .bind(if entry.hidden { "hidden" } else { "shown" })
        .bind(&entry.sort_date)
        .bind(entry.approx_date)
        .bind(index as i64 + 1)
        .bind(entry.season_number)
        .bind(entry.merged_into_aid)
        .bind(monitored)
        .execute(&mut *conn)
        .await?;
    }
    Ok(removed)
}

pub async fn replace_links(conn: &mut SqliteConnection, franchise_id: i64, links: &[(i64, i64, String)]) -> Result<()> {
    sqlx::query("DELETE FROM franchise_link WHERE franchise_id = ?").bind(franchise_id).execute(&mut *conn).await?;
    for (aid, related_aid, kind) in links {
        sqlx::query("INSERT OR IGNORE INTO franchise_link (franchise_id, aid, related_aid, type) VALUES (?, ?, ?, ?)")
            .bind(franchise_id)
            .bind(aid)
            .bind(related_aid)
            .bind(kind)
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}

/// Marks exactly the given overrides of a franchise as orphaned.
pub async fn flag_orphans(conn: &mut SqliteConnection, franchise_id: i64, orphaned: &[i64]) -> Result<()> {
    sqlx::query("UPDATE franchise_override SET orphaned = 0 WHERE franchise_id = ?").bind(franchise_id).execute(&mut *conn).await?;
    for id in orphaned {
        sqlx::query("UPDATE franchise_override SET orphaned = 1 WHERE id = ? AND franchise_id = ?")
            .bind(id)
            .bind(franchise_id)
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}

pub async fn insert_override(
    conn: &mut SqliteConnection,
    franchise_id: i64,
    aid: Option<i64>,
    kind: &str,
    payload_json: &str,
) -> Result<i64> {
    Ok(sqlx::query_scalar(
        "INSERT INTO franchise_override (franchise_id, aid, kind, payload_json, created_at) VALUES (?, ?, ?, ?, ?) RETURNING id",
    )
    .bind(franchise_id)
    .bind(aid)
    .bind(kind)
    .bind(payload_json)
    .bind(now())
    .fetch_one(&mut *conn)
    .await?)
}

/// Removes an override; answers its franchise.
pub async fn delete_override(conn: &mut SqliteConnection, id: i64) -> Result<Option<i64>> {
    Ok(sqlx::query_scalar("DELETE FROM franchise_override WHERE id = ? RETURNING franchise_id").bind(id).fetch_optional(&mut *conn).await?)
}

/// The anime the user keeps where they are although AniDB has them elsewhere, each with that franchise.
pub async fn audit_kept(conn: &mut SqliteConnection) -> Result<HashMap<i64, i64>> {
    let rows = sqlx::query("SELECT aid, franchise_id FROM franchise_audit_kept").fetch_all(&mut *conn).await?;
    Ok(rows.iter().map(|row| (row.get(0), row.get(1))).collect())
}

/// Keeps an anime in the franchise it is in now, for the audit; or lists it again.
pub async fn set_audit_kept(conn: &mut SqliteConnection, aid: i64, keep: bool) -> Result<()> {
    if keep {
        sqlx::query(
            "INSERT OR REPLACE INTO franchise_audit_kept (aid, franchise_id, kept_at)
             SELECT aid, franchise_id, ?2 FROM franchise_entry WHERE aid = ?1",
        )
        .bind(aid)
        .bind(now())
        .execute(&mut *conn)
        .await?;
    } else {
        sqlx::query("DELETE FROM franchise_audit_kept WHERE aid = ?").bind(aid).execute(&mut *conn).await?;
    }
    Ok(())
}

/// Hands every override of one franchise to another (after a merge).
pub async fn move_overrides(conn: &mut SqliteConnection, from: i64, to: i64) -> Result<()> {
    sqlx::query("UPDATE franchise_override SET franchise_id = ? WHERE franchise_id = ?").bind(to).bind(from).execute(&mut *conn).await?;
    Ok(())
}

/// Brings a franchise's episode states in line with its entries: one row per episode of a shown or hidden entry,
/// with the absolute numbers given. New rows are monitored when their entry is, the episode is regular and the entry
/// is shown; existing rows keep their monitoring.
pub async fn write_episode_states(conn: &mut SqliteConnection, franchise_id: i64, absolute: &HashMap<i64, i64>) -> Result<()> {
    sqlx::query(
        "DELETE FROM episode_state WHERE franchise_id = ?1 AND eid NOT IN (
           SELECT e.eid FROM anidb_episode e JOIN franchise_entry fe ON fe.aid = e.aid
           WHERE fe.franchise_id = ?1 AND fe.visibility <> 'detached')",
    )
    .bind(franchise_id)
    .execute(&mut *conn)
    .await?;
    // An episode moving between franchises takes its row along.
    sqlx::query(
        "INSERT INTO episode_state (eid, franchise_id, monitored, status)
         SELECT e.eid, fe.franchise_id, fe.monitored AND e.ep_type = 1 AND fe.visibility = 'shown', 'missing'
         FROM anidb_episode e JOIN franchise_entry fe ON fe.aid = e.aid
         WHERE fe.franchise_id = ?1 AND fe.visibility <> 'detached'
         ON CONFLICT (eid) DO UPDATE SET franchise_id = excluded.franchise_id",
    )
    .bind(franchise_id)
    .execute(&mut *conn)
    .await?;
    // The absolute numbers in one statement per 400 episodes, not one per episode.
    sqlx::query("UPDATE episode_state SET absolute_number = NULL WHERE franchise_id = ?").bind(franchise_id).execute(&mut *conn).await?;
    let pairs: Vec<(i64, i64)> = absolute.iter().map(|(eid, number)| (*eid, *number)).collect();
    for chunk in pairs.chunks(400) {
        let values = chunk.iter().map(|_| "(?, ?)").collect::<Vec<_>>().join(", ");
        let sql = format!(
            "WITH numbers (eid, number) AS (VALUES {values})
             UPDATE episode_state SET absolute_number = numbers.number FROM numbers
             WHERE episode_state.eid = numbers.eid AND episode_state.franchise_id = ?"
        );
        let mut query = sqlx::query(&sql);
        for (eid, number) in chunk {
            query = query.bind(eid).bind(number);
        }
        query.bind(franchise_id).execute(&mut *conn).await?;
    }
    Ok(())
}

/// Recomputes every episode's status from the mirror: `have` when Shoko's files hold it whole (alone or in parts),
/// `unaired` when it has no air date yet or airs after `today` (`YYYY-MM-DD`), else `missing`. `grabbed` and
/// `ignored` are kept until a file arrives.
/// An episode whose status changed.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EpisodeStatusChange {
    pub eid: i64,
    pub franchise_id: i64,
    pub status: String,
}

/// How much of each episode the files Shoko has cover (percent), computed once for the whole library. A file counts
/// while it has a location (`local_file`).
/// Each episode's share covered by files Shoko has, limited to the episodes `scope` allows (`es.` is `episode_state`).
fn cover(scope: &str) -> String {
    format!(
        "cover AS MATERIALIZED (
           SELECT lfe.eid, SUM(lfe.percent) AS percent FROM local_file_episode lfe
           WHERE EXISTS (SELECT 1 FROM local_file lf WHERE lf.shoko_file_id = lfe.shoko_file_id)
             AND EXISTS (SELECT 1 FROM episode_state es WHERE es.eid = lfe.eid AND {scope})
           GROUP BY lfe.eid)"
    )
}

/// Recomputes every episode's status from the files Shoko has and its air date, and answers the episodes whose status
/// changed. One pass over the library: an earlier form, a subquery per episode, took seconds on a large one and held
/// the database's write lock meanwhile.
pub async fn refresh_episode_status(conn: &mut SqliteConnection, today: &str) -> Result<Vec<EpisodeStatusChange>> {
    refresh_status_where(conn, today, "1 = 1").await
}

/// The same for one franchise's episodes only: what a franchise rebuild runs inside its write transaction, so the
/// lock is held for that franchise's episodes, not the whole library's (which held it for minutes during a full
/// re-sync of a large library, one franchise after another).
pub async fn refresh_franchise_status(conn: &mut SqliteConnection, today: &str, franchise_id: i64) -> Result<Vec<EpisodeStatusChange>> {
    refresh_status_where(conn, today, &format!("es.franchise_id = {franchise_id}")).await
}

/// `scope` is a condition on `es` (`episode_state`), built here from integers only.
async fn refresh_status_where(conn: &mut SqliteConnection, today: &str, scope: &str) -> Result<Vec<EpisodeStatusChange>> {
    let cover = cover(scope);
    // Movies and OVAs listed both whole and in parts: the layout that is there covers the other (crate::layouts).
    let rows = sqlx::query(&format!(
        "WITH {cover}
         SELECT e.eid, e.aid, e.title_en, COALESCE(c.percent, 0) >= 100
         FROM anidb_episode e
         JOIN anidb_anime a ON a.aid = e.aid AND a.type IN ('movie', 'ova')
         JOIN episode_state es ON es.eid = e.eid
         LEFT JOIN cover c ON c.eid = e.eid
         WHERE e.ep_type = 1 AND {scope}"
    ))
    .fetch_all(&mut *conn)
    .await?;
    let episodes: Vec<crate::LayoutEpisode> =
        rows.iter().map(|row| crate::LayoutEpisode { eid: row.get(0), aid: row.get(1), title: row.get(2), had: row.get(3) }).collect();
    let covered = crate::covered(&episodes);
    sqlx::query("CREATE TEMP TABLE IF NOT EXISTS layout_cover (eid INTEGER PRIMARY KEY)").execute(&mut *conn).await?;
    sqlx::query("DELETE FROM temp.layout_cover").execute(&mut *conn).await?;
    for eid in &covered {
        sqlx::query("INSERT INTO temp.layout_cover (eid) VALUES (?)").bind(eid).execute(&mut *conn).await?;
    }

    // Episodes about to lose their last file, for "re-search on delete".
    sqlx::query(&format!(
        "WITH {cover}
         INSERT INTO episode_lost (eid, lost_at)
         SELECT es.eid, ?1 FROM episode_state es LEFT JOIN cover c ON c.eid = es.eid
         WHERE {scope} AND es.status = 'have' AND COALESCE(c.percent, 0) < 100
           AND es.eid NOT IN (SELECT eid FROM temp.layout_cover)
         ON CONFLICT (eid) DO NOTHING"
    ))
    .bind(crate::now())
    .execute(&mut *conn)
    .await?;
    let sql = format!(
        "WITH {cover},
         wanted AS MATERIALIZED (
           SELECT es.eid, CASE
               WHEN COALESCE(c.percent, 0) >= 100 OR lc.eid IS NOT NULL THEN 'have'
               WHEN es.status IN ('grabbed', 'ignored') THEN es.status
               WHEN e.air_date IS NULL OR e.air_date > ?1 THEN 'unaired'
               ELSE 'missing' END AS status
           FROM episode_state es LEFT JOIN cover c ON c.eid = es.eid LEFT JOIN anidb_episode e ON e.eid = es.eid
             LEFT JOIN temp.layout_cover lc ON lc.eid = es.eid
           WHERE {scope})
         UPDATE episode_state SET status = wanted.status FROM wanted
         WHERE wanted.eid = episode_state.eid AND episode_state.status <> wanted.status
         RETURNING episode_state.eid, episode_state.franchise_id, episode_state.status"
    );
    let rows = sqlx::query(&sql).bind(today).fetch_all(&mut *conn).await?;
    Ok(rows.iter().map(|row| EpisodeStatusChange { eid: row.get(0), franchise_id: row.get(1), status: row.get(2) }).collect())
}

pub async fn set_episode_monitored(conn: &mut SqliteConnection, eids: &[i64], monitored: bool) -> Result<u64> {
    let mut changed = 0;
    for eid in eids {
        changed += sqlx::query("UPDATE episode_state SET monitored = ? WHERE eid = ?")
            .bind(monitored)
            .bind(eid)
            .execute(&mut *conn)
            .await?
            .rows_affected();
    }
    Ok(changed)
}

pub async fn set_entry_monitored(conn: &mut SqliteConnection, franchise_id: i64, aid: i64, monitored: bool) -> Result<bool> {
    let done = sqlx::query("UPDATE franchise_entry SET monitored = ? WHERE franchise_id = ? AND aid = ?")
        .bind(monitored)
        .bind(franchise_id)
        .bind(aid)
        .execute(&mut *conn)
        .await?;
    if done.rows_affected() > 0 {
        sqlx::query(
            "UPDATE episode_state SET monitored = ? WHERE franchise_id = ? AND eid IN (SELECT eid FROM anidb_episode WHERE aid = ? AND ep_type = 1)",
        )
        .bind(monitored)
        .bind(franchise_id)
        .bind(aid)
        .execute(&mut *conn)
        .await?;
    }
    Ok(done.rows_affected() > 0)
}

pub async fn add_history(conn: &mut SqliteConnection, event: &str, franchise_id: Option<i64>, data_json: &str) -> Result<()> {
    sqlx::query("INSERT INTO history (at, event, franchise_id, data_json) VALUES (?, ?, ?, ?)")
        .bind(now())
        .bind(event)
        .bind(franchise_id)
        .bind(data_json)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// When Sonoko last asked Shoko to fetch an anime.
pub async fn fetch_requested_at(conn: &mut SqliteConnection, aid: i64) -> Result<Option<String>> {
    Ok(sqlx::query_scalar("SELECT requested_at FROM fetch_request WHERE aid = ?").bind(aid).fetch_optional(&mut *conn).await?)
}

pub async fn record_fetch_request(conn: &mut SqliteConnection, aid: i64, via: &str) -> Result<()> {
    sqlx::query(
        "INSERT INTO fetch_request (aid, requested_at, via) VALUES (?, ?, ?)
         ON CONFLICT (aid) DO UPDATE SET requested_at = excluded.requested_at, via = excluded.via",
    )
    .bind(aid)
    .bind(now())
    .bind(via)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

// ── Reads for the API ───────────────────────────────────────────────────────

impl Store {
    pub async fn franchises(&self) -> Result<Vec<FranchiseRow>> {
        let rows =
            sqlx::query(&format!("SELECT {FRANCHISE_COLUMNS} FROM franchise ORDER BY sort_title, id")).fetch_all(self.pool()).await?;
        Ok(rows.iter().map(franchise_from).collect())
    }

    pub async fn franchise(&self, id: i64) -> Result<Option<FranchiseRow>> {
        franchise_row(&mut *self.pool().acquire().await?, id).await
    }

    pub async fn entries(&self, franchise_id: i64) -> Result<Vec<EntryRow>> {
        entry_rows(&mut *self.pool().acquire().await?, franchise_id).await
    }

    pub async fn all_entries(&self) -> Result<Vec<EntryRow>> {
        let rows = sqlx::query(&format!("SELECT {ENTRY_COLUMNS} FROM franchise_entry ORDER BY franchise_id, sort_order"))
            .fetch_all(self.pool())
            .await?;
        Ok(rows.iter().map(entry_from).collect())
    }

    pub async fn franchise_of(&self, aid: i64) -> Result<Option<i64>> {
        Ok(sqlx::query_scalar("SELECT franchise_id FROM franchise_entry WHERE aid = ?").bind(aid).fetch_optional(self.pool()).await?)
    }

    pub async fn overrides(&self, franchise_id: i64) -> Result<Vec<OverrideRow>> {
        let rows = sqlx::query("SELECT id, franchise_id, aid, kind, payload_json, created_at, orphaned FROM franchise_override WHERE franchise_id = ? ORDER BY id")
            .bind(franchise_id)
            .fetch_all(self.pool())
            .await?;
        Ok(rows.iter().map(override_from).collect())
    }

    pub async fn links(&self, franchise_id: i64) -> Result<Vec<LinkRow>> {
        let rows = sqlx::query(
            "SELECT l.aid, l.related_aid, l.type, a.main_title, fe.franchise_id
             FROM franchise_link l LEFT JOIN anidb_anime a ON a.aid = l.related_aid LEFT JOIN franchise_entry fe ON fe.aid = l.related_aid
             WHERE l.franchise_id = ? ORDER BY l.aid, l.related_aid, l.type",
        )
        .bind(franchise_id)
        .fetch_all(self.pool())
        .await?;
        Ok(rows
            .iter()
            .map(|row| LinkRow {
                aid: row.get(0),
                related_aid: row.get(1),
                kind: row.get(2),
                related_title: row.get(3),
                related_franchise_id: row.get(4),
            })
            .collect())
    }

    /// Counts per franchise, by franchise ID. `today` is `YYYY-MM-DD`.
    pub async fn franchise_stats(&self) -> Result<HashMap<i64, FranchiseStats>> {
        let rows = sqlx::query(
            "SELECT fe.franchise_id,
               COUNT(DISTINCT CASE WHEN fe.visibility = 'shown' THEN fe.aid END),
               SUM(CASE WHEN fe.visibility = 'shown' AND e.ep_type = 1 AND es.status <> 'unaired' THEN 1 ELSE 0 END),
               SUM(CASE WHEN fe.visibility = 'shown' AND e.ep_type = 1 THEN 1 ELSE 0 END),
               SUM(CASE WHEN fe.visibility = 'shown' AND e.ep_type = 1 AND es.status = 'have' THEN 1 ELSE 0 END),
               SUM(CASE WHEN fe.visibility = 'shown' AND es.monitored AND es.status = 'missing' THEN 1 ELSE 0 END)
             FROM franchise_entry fe
             LEFT JOIN anidb_episode e ON e.aid = fe.aid
             LEFT JOIN episode_state es ON es.eid = e.eid
             GROUP BY fe.franchise_id",
        )
        .fetch_all(self.pool())
        .await?;
        let mut stats: HashMap<i64, FranchiseStats> = rows
            .iter()
            .map(|row| {
                (
                    row.get::<i64, _>(0),
                    FranchiseStats {
                        entry_count: row.get(1),
                        episode_count: row.get::<Option<i64>, _>(2).unwrap_or(0),
                        total_episode_count: row.get::<Option<i64>, _>(3).unwrap_or(0),
                        episode_file_count: row.get::<Option<i64>, _>(4).unwrap_or(0),
                        monitored_missing: row.get::<Option<i64>, _>(5).unwrap_or(0),
                        size_on_disk: 0,
                    },
                )
            })
            .collect();
        let sizes = sqlx::query(
            "SELECT fe.franchise_id, SUM(f.size) FROM (
               SELECT DISTINCT lfe.shoko_file_id, lfe.aid FROM local_file_episode lfe
             ) x
             JOIN franchise_entry fe ON fe.aid = x.aid
             JOIN (SELECT shoko_file_id, MAX(size) AS size FROM local_file GROUP BY shoko_file_id) f ON f.shoko_file_id = x.shoko_file_id
             GROUP BY fe.franchise_id",
        )
        .fetch_all(self.pool())
        .await?;
        for row in sizes {
            if let Some(entry) = stats.get_mut(&row.get::<i64, _>(0)) {
                entry.size_on_disk = row.get::<Option<i64>, _>(1).unwrap_or(0);
            }
        }
        Ok(stats)
    }

    /// A franchise's episodes, by entry order then type and number.
    pub async fn franchise_episodes(&self, franchise_id: i64) -> Result<Vec<EpisodeView>> {
        let rows = sqlx::query(
            "SELECT e.eid, e.aid, es.franchise_id, e.ep_type, e.ep_number, e.title_en, e.title_romaji, e.air_date,
                    es.absolute_number, es.monitored, es.status,
                    (SELECT COUNT(*) FROM local_file_episode lfe
                     WHERE lfe.eid = e.eid AND EXISTS (SELECT 1 FROM local_file lf WHERE lf.shoko_file_id = lfe.shoko_file_id)),
                    e.shoko_episode_id
             FROM episode_state es JOIN anidb_episode e ON e.eid = es.eid JOIN franchise_entry fe ON fe.aid = e.aid AND fe.franchise_id = es.franchise_id
             WHERE es.franchise_id = ? ORDER BY fe.sort_order, e.ep_type, e.ep_number",
        )
        .bind(franchise_id)
        .fetch_all(self.pool())
        .await?;
        Ok(rows
            .iter()
            .map(|row| EpisodeView {
                eid: row.get(0),
                aid: row.get(1),
                franchise_id: row.get(2),
                ep_type: row.get(3),
                ep_number: row.get(4),
                title_en: row.get(5),
                title_romaji: row.get(6),
                air_date: row.get(7),
                absolute_number: row.get(8),
                monitored: row.get(9),
                status: row.get(10),
                file_count: row.get(11),
                shoko_episode_id: row.get(12),
            })
            .collect())
    }
}

impl Store {
    /// What the engine knows of every mirrored anime, by aid.
    pub async fn anime_facts(&self) -> Result<HashMap<i64, AnimeFactsRow>> {
        let mut conn = self.pool().acquire().await?;
        Ok(all_anime_facts(&mut conn).await?.into_iter().map(|row| (row.aid, row)).collect())
    }

    /// Mirrored anime whose main title or any other title contains `term` (case-insensitive for ASCII), best first.
    pub async fn search_anime(&self, term: &str, limit: i64) -> Result<Vec<AnimeFactsRow>> {
        let escaped = term.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
        let pattern = format!("%{escaped}%");
        let rows = sqlx::query(
            "SELECT aid, type, main_title, start_date, end_date, eps_regular, shoko_series_id FROM anidb_anime a
             WHERE a.main_title LIKE ?1 ESCAPE '\\'
                OR EXISTS (SELECT 1 FROM anidb_title t WHERE t.aid = a.aid AND t.title LIKE ?1 ESCAPE '\\')
             ORDER BY a.main_title LIKE ?2 ESCAPE '\\' DESC, a.shoko_series_id IS NULL, a.start_date, a.aid
             LIMIT ?3",
        )
        .bind(&pattern)
        .bind(format!("{escaped}%"))
        .bind(limit)
        .fetch_all(self.pool())
        .await?;
        Ok(rows
            .iter()
            .map(|row| AnimeFactsRow {
                aid: row.get(0),
                kind: row.get(1),
                title: row.get(2),
                start_date: row.get(3),
                end_date: row.get(4),
                eps_regular: row.get(5),
                shoko_series_id: row.get(6),
            })
            .collect())
    }
}

/// Counts for one entry of a franchise (regular episodes only).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EntryStats {
    /// Episodes that aired.
    pub aired: i64,
    pub total: i64,
    /// Episodes Shoko has a whole file for.
    pub have: i64,
    pub monitored: i64,
    pub monitored_missing: i64,
    pub size_on_disk: i64,
    /// The latest air date on or before today.
    pub previous_airing: Option<String>,
    /// The earliest air date after today.
    pub next_airing: Option<String>,
}

/// What the UI shows of an anime beyond the engine's facts.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AnimeMedia {
    pub description: Option<String>,
    /// The poster's route in Shoko's image API.
    pub poster_url: Option<String>,
    pub shoko_series_id: Option<i64>,
}

impl Store {
    /// Counts for every entry, by `(franchise_id, aid)`. `today` is `YYYY-MM-DD`.
    pub async fn entry_stats(&self, today: &str) -> Result<HashMap<(i64, i64), EntryStats>> {
        let rows = sqlx::query(
            "SELECT fe.franchise_id, fe.aid,
               SUM(CASE WHEN es.status <> 'unaired' THEN 1 ELSE 0 END),
               COUNT(es.eid),
               SUM(CASE WHEN es.status = 'have' THEN 1 ELSE 0 END),
               SUM(CASE WHEN es.monitored THEN 1 ELSE 0 END),
               SUM(CASE WHEN es.monitored AND es.status = 'missing' THEN 1 ELSE 0 END),
               MAX(CASE WHEN e.air_date <= ?1 THEN e.air_date END),
               MIN(CASE WHEN e.air_date > ?1 THEN e.air_date END)
             FROM franchise_entry fe
             JOIN anidb_episode e ON e.aid = fe.aid AND e.ep_type = 1
             JOIN episode_state es ON es.eid = e.eid AND es.franchise_id = fe.franchise_id
             GROUP BY fe.franchise_id, fe.aid",
        )
        .bind(today)
        .fetch_all(self.pool())
        .await?;
        let mut stats: HashMap<(i64, i64), EntryStats> = rows
            .iter()
            .map(|row| {
                (
                    (row.get(0), row.get(1)),
                    EntryStats {
                        aired: row.get::<Option<i64>, _>(2).unwrap_or(0),
                        total: row.get(3),
                        have: row.get::<Option<i64>, _>(4).unwrap_or(0),
                        monitored: row.get::<Option<i64>, _>(5).unwrap_or(0),
                        monitored_missing: row.get::<Option<i64>, _>(6).unwrap_or(0),
                        size_on_disk: 0,
                        previous_airing: row.get(7),
                        next_airing: row.get(8),
                    },
                )
            })
            .collect();
        let sizes = sqlx::query(
            "SELECT fe.franchise_id, fe.aid, SUM(f.size) FROM (SELECT DISTINCT shoko_file_id, aid FROM local_file_episode) x
             JOIN franchise_entry fe ON fe.aid = x.aid
             JOIN (SELECT shoko_file_id, MAX(size) AS size FROM local_file GROUP BY shoko_file_id) f ON f.shoko_file_id = x.shoko_file_id
             GROUP BY fe.franchise_id, fe.aid",
        )
        .fetch_all(self.pool())
        .await?;
        for row in sizes {
            stats.entry((row.get(0), row.get(1))).or_default().size_on_disk = row.get::<Option<i64>, _>(2).unwrap_or(0);
        }
        Ok(stats)
    }

    /// Description, poster and Shoko series of every mirrored anime.
    pub async fn anime_media(&self) -> Result<HashMap<i64, AnimeMedia>> {
        let rows = sqlx::query("SELECT aid, description, poster_url, shoko_series_id FROM anidb_anime").fetch_all(self.pool()).await?;
        Ok(rows
            .iter()
            .map(|row| (row.get(0), AnimeMedia { description: row.get(1), poster_url: row.get(2), shoko_series_id: row.get(3) }))
            .collect())
    }
}

#[cfg(test)]
mod refresh_tests {
    use super::*;

    /// A franchise rebuild refreshes its own episodes only, inside its write transaction: the rest of the library is
    /// left for the one whole refresh after the batch.
    #[tokio::test]
    async fn a_franchise_refresh_touches_only_that_franchise() {
        let store = Store::open_in_memory().await.unwrap();
        let mut tx = store.begin().await.unwrap();
        for id in [1_i64, 2] {
            sqlx::query("INSERT INTO franchise (id, anchor_aid, title, quality_profile_id, added_at) VALUES (?, ?, 'x', 1, 'now')")
                .bind(id)
                .bind(id)
                .execute(&mut *tx)
                .await
                .unwrap();
            sqlx::query("INSERT INTO anidb_anime (aid, type, main_title, synced_at) VALUES (?, 'tv_series', 'x', 'now')")
                .bind(id)
                .execute(&mut *tx)
                .await
                .unwrap();
            for n in 1..=3_i64 {
                let eid = id * 100 + n;
                sqlx::query(
                    "INSERT INTO anidb_episode (eid, aid, ep_type, ep_number, air_date, synced_at) VALUES (?, ?, 1, ?, '2020-01-01', 'now')",
                )
                .bind(eid)
                .bind(id)
                .bind(n)
                .execute(&mut *tx)
                .await
                .unwrap();
                sqlx::query("INSERT INTO episode_state (eid, franchise_id, monitored, status) VALUES (?, ?, 1, 'unaired')")
                    .bind(eid)
                    .bind(id)
                    .execute(&mut *tx)
                    .await
                    .unwrap();
                sqlx::query(
                    "INSERT INTO local_file (shoko_file_id, shoko_location_id, path, size, synced_at) VALUES (?, ?, 'p', 1, 'now')",
                )
                .bind(eid)
                .bind(eid)
                .execute(&mut *tx)
                .await
                .unwrap();
                sqlx::query("INSERT INTO local_file_episode (shoko_file_id, eid, aid, percent, synced_at) VALUES (?, ?, ?, 100, 'now')")
                    .bind(eid)
                    .bind(eid)
                    .bind(id)
                    .execute(&mut *tx)
                    .await
                    .unwrap();
            }
        }
        tx.commit().await.unwrap();
        let mut conn = store.pool().acquire().await.unwrap();
        let changes = refresh_franchise_status(&mut conn, "2026-12-18", 2).await.unwrap();
        assert_eq!(changes.len(), 3);
        assert!(changes.iter().all(|change| change.franchise_id == 2 && change.status == "have"), "{changes:?}");
        let rest = refresh_episode_status(&mut conn, "2026-12-18").await.unwrap();
        assert!(rest.iter().all(|change| change.franchise_id == 1), "franchise 1 was left for the whole refresh: {rest:?}");
        assert_eq!(rest.len(), 3);
    }

    /// A real library's size: the status refresh is one pass, not a query per episode (which took seconds and held
    /// the write lock, so the job lanes hit "database is locked").
    #[tokio::test]
    async fn refreshing_a_large_library_is_quick_and_right() {
        let store = Store::open_in_memory().await.unwrap();
        sqlx::query("INSERT INTO franchise (id, anchor_aid, title, quality_profile_id, added_at) VALUES (1, 1, 'x', 1, 'now')")
            .execute(store.pool())
            .await
            .unwrap();
        let (anime, per) = (1000_i64, 20_i64);
        let mut tx = store.begin().await.unwrap();
        for aid in 1..=anime {
            sqlx::query("INSERT INTO anidb_anime (aid, type, main_title, synced_at) VALUES (?, 'tv_series', 'x', 'now')")
                .bind(aid)
                .execute(&mut *tx)
                .await
                .unwrap();
            for n in 1..=per {
                let eid = aid * 100 + n;
                // Half aired long ago, half not yet.
                let aired = if n % 2 == 0 { "2020-01-01" } else { "2999-01-01" };
                sqlx::query("INSERT INTO anidb_episode (eid, aid, ep_type, ep_number, air_date, synced_at) VALUES (?, ?, 1, ?, ?, 'now')")
                    .bind(eid)
                    .bind(aid)
                    .bind(n)
                    .bind(aired)
                    .execute(&mut *tx)
                    .await
                    .unwrap();
                sqlx::query("INSERT INTO episode_state (eid, franchise_id, monitored, status) VALUES (?, 1, 1, 'missing')")
                    .bind(eid)
                    .execute(&mut *tx)
                    .await
                    .unwrap();
                // Every third episode has a whole file; every fifth half of one.
                let percent = if n % 3 == 0 {
                    Some(100)
                } else if n % 5 == 0 {
                    Some(50)
                } else {
                    None
                };
                if let Some(percent) = percent {
                    sqlx::query(
                        "INSERT INTO local_file (shoko_file_id, shoko_location_id, path, size, synced_at) VALUES (?, ?, 'p', 1, 'now')",
                    )
                    .bind(eid)
                    .bind(eid)
                    .execute(&mut *tx)
                    .await
                    .unwrap();
                    sqlx::query("INSERT INTO local_file_episode (shoko_file_id, eid, aid, percent, synced_at) VALUES (?, ?, ?, ?, 'now')")
                        .bind(eid)
                        .bind(eid)
                        .bind(aid)
                        .bind(percent)
                        .execute(&mut *tx)
                        .await
                        .unwrap();
                }
            }
        }
        tx.commit().await.unwrap();

        let mut conn = store.pool().acquire().await.unwrap();
        let started = std::time::Instant::now();
        let changes = refresh_episode_status(&mut conn, "2026-12-18").await.unwrap();
        let took = started.elapsed();
        assert!(took < std::time::Duration::from_secs(3), "the refresh took {took:?}");
        let count = |status: &'static str| changes.iter().filter(|change| change.status == status).count() as i64;
        // Per anime: n = 3, 6, …, 18 have a file (6); the rest that are odd have not aired (9 - 3 odd haves = 7).
        assert_eq!(count("have"), anime * 6);
        assert_eq!(count("unaired"), anime * 7);
        assert_eq!(changes.len() as i64, anime * 13, "the 7 aired ones without a whole file stay missing");
        // Nothing changes the second time.
        assert!(refresh_episode_status(&mut conn, "2026-12-18").await.unwrap().is_empty());

        // A file goes: its episode is noted as lost and becomes missing (n = 6 aired long ago).
        sqlx::query("DELETE FROM local_file WHERE shoko_file_id = 106").execute(&mut *conn).await.unwrap();
        let changes = refresh_episode_status(&mut conn, "2026-12-18").await.unwrap();
        assert_eq!(changes.iter().map(|change| (change.eid, change.status.as_str())).collect::<Vec<_>>(), [(106, "missing")]);
        let lost: Vec<i64> = sqlx::query_scalar("SELECT eid FROM episode_lost").fetch_all(&mut *conn).await.unwrap();
        assert_eq!(lost, [106]);
    }

    /// A movie AniDB lists whole and in two parts: the complete movie's file covers the parts (and the parts would
    /// cover it), as in Shoko.
    #[tokio::test]
    async fn a_complete_movie_covers_its_parts() {
        let store = Store::open_in_memory().await.unwrap();
        let pool = store.pool();
        for sql in [
            "INSERT INTO franchise (id, anchor_aid, title, quality_profile_id, added_at) VALUES (1, 7, 'x', 1, 'now')",
            "INSERT INTO anidb_anime (aid, type, main_title, synced_at) VALUES (7, 'movie', 'The Cat Returns', 'now')",
            "INSERT INTO anidb_anime (aid, type, main_title, synced_at) VALUES (8, 'tv_series', 'A Show', 'now')",
        ] {
            sqlx::query(sql).execute(pool).await.unwrap();
        }
        for (eid, aid, n, title) in [
            (701, 7, 1, "Complete Movie"),
            (702, 7, 2, "Part 1 of 2"),
            (703, 7, 3, "Part 2 of 2"),
            (801, 8, 1, "Complete Movie"),
            (802, 8, 2, "Part 1 of 2"),
        ] {
            sqlx::query("INSERT INTO anidb_episode (eid, aid, ep_type, ep_number, title_en, air_date, synced_at) VALUES (?, ?, 1, ?, ?, '2002-07-20', 'now')")
                .bind(eid)
                .bind(aid)
                .bind(n)
                .bind(title)
                .execute(pool)
                .await
                .unwrap();
            sqlx::query("INSERT INTO episode_state (eid, franchise_id, monitored, status) VALUES (?, 1, 1, 'missing')")
                .bind(eid)
                .execute(pool)
                .await
                .unwrap();
        }
        for (file, eid, aid) in [(1, 701, 7), (2, 801, 8)] {
            sqlx::query("INSERT INTO local_file (shoko_file_id, shoko_location_id, path, size, synced_at) VALUES (?, ?, 'p', 1, 'now')")
                .bind(file)
                .bind(file)
                .execute(pool)
                .await
                .unwrap();
            sqlx::query("INSERT INTO local_file_episode (shoko_file_id, eid, aid, percent, synced_at) VALUES (?, ?, ?, 100, 'now')")
                .bind(file)
                .bind(eid)
                .bind(aid)
                .execute(pool)
                .await
                .unwrap();
        }
        let mut conn = pool.acquire().await.unwrap();
        let mut had: Vec<i64> = refresh_episode_status(&mut conn, "2026-12-18")
            .await
            .unwrap()
            .into_iter()
            .filter(|change| change.status == "have")
            .map(|change| change.eid)
            .collect();
        had.sort();
        // The movie's parts are covered; a TV series' episodes never are, whatever their titles.
        assert_eq!(had, [701, 702, 703, 801]);

        // Without the complete movie, the parts are missing again, and none of them counts as lost but the movie.
        sqlx::query("DELETE FROM local_file WHERE shoko_file_id = 1").execute(&mut *conn).await.unwrap();
        let mut missing: Vec<i64> = refresh_episode_status(&mut conn, "2026-12-18")
            .await
            .unwrap()
            .into_iter()
            .filter(|change| change.status == "missing")
            .map(|change| change.eid)
            .collect();
        missing.sort();
        assert_eq!(missing, [701, 702, 703]);
        let lost: Vec<i64> = sqlx::query_scalar("SELECT eid FROM episode_lost ORDER BY eid").fetch_all(&mut *conn).await.unwrap();
        assert_eq!(lost, [701, 702, 703]);
    }
}
