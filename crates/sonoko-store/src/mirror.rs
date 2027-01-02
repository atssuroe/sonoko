//! Writes and reads for the Shoko mirror tables.

use serde::Serialize;
use sqlx::{Row, SqliteConnection};

use crate::{Result, Store, now};

/// An AniDB anime as the mirror stores it.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimeRow {
    pub aid: i64,
    pub kind: String,
    pub main_title: String,
    pub eps_regular: Option<i64>,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub restricted: bool,
    pub description: Option<String>,
    pub poster_url: Option<String>,
    pub shoko_series_id: Option<i64>,
    pub titles: Vec<TitleRow>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct TitleRow {
    pub kind: String,
    pub lang: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelationRow {
    pub aid: i64,
    pub related_aid: i64,
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EpisodeRow {
    pub eid: i64,
    pub aid: i64,
    pub ep_type: i64,
    pub ep_number: i64,
    pub title_en: Option<String>,
    pub title_romaji: Option<String>,
    pub air_date: Option<String>,
}

/// A Shoko file with all its locations and the episodes it holds.
#[derive(Debug, Clone, PartialEq)]
pub struct FileRow {
    pub shoko_file_id: i64,
    pub size: i64,
    pub release_group: Option<String>,
    pub group: Option<GroupRow>,
    pub crc32: Option<String>,
    pub ed2k: Option<String>,
    /// The name it was released under, when Shoko's release record has it.
    pub original_filename: Option<String>,
    pub version: Option<i64>,
    pub locations: Vec<LocationRow>,
    pub episodes: Vec<FileEpisodeRow>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LocationRow {
    pub location_id: i64,
    pub managed_folder_id: i64,
    pub relative_path: String,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FileEpisodeRow {
    pub eid: i64,
    pub aid: i64,
    pub percent: i64,
    pub shoko_episode_id: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GroupRow {
    pub gid: i64,
    pub name: Option<String>,
    pub short_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FolderRow {
    pub id: i64,
    pub name: String,
    pub path: String,
    pub drop_source: bool,
    pub drop_destination: bool,
}

/// How much the mirror holds.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MirrorCounts {
    pub anime: i64,
    pub anime_in_collection: i64,
    pub relations: i64,
    pub episodes: i64,
    pub files: i64,
    pub file_locations: i64,
    pub folders: i64,
    pub duplicate_episodes: i64,
}

/// Inserts or updates an anime and replaces its titles.
pub async fn upsert_anime(conn: &mut SqliteConnection, anime: &AnimeRow) -> Result<()> {
    let synced_at = now();
    sqlx::query(
        "INSERT INTO anidb_anime (aid, type, main_title, eps_regular, start_date, end_date, restricted, description, poster_url, shoko_series_id, synced_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (aid) DO UPDATE SET
           type = excluded.type, main_title = excluded.main_title, eps_regular = excluded.eps_regular,
           start_date = excluded.start_date, end_date = excluded.end_date, restricted = excluded.restricted,
           description = excluded.description, poster_url = excluded.poster_url,
           shoko_series_id = excluded.shoko_series_id, synced_at = excluded.synced_at",
    )
    .bind(anime.aid)
    .bind(&anime.kind)
    .bind(&anime.main_title)
    .bind(anime.eps_regular)
    .bind(&anime.start_date)
    .bind(&anime.end_date)
    .bind(anime.restricted)
    .bind(&anime.description)
    .bind(&anime.poster_url)
    .bind(anime.shoko_series_id)
    .bind(&synced_at)
    .execute(&mut *conn)
    .await?;
    sqlx::query("DELETE FROM anidb_title WHERE aid = ?").bind(anime.aid).execute(&mut *conn).await?;
    for title in &anime.titles {
        sqlx::query("INSERT OR IGNORE INTO anidb_title (aid, kind, lang, title) VALUES (?, ?, ?, ?)")
            .bind(anime.aid)
            .bind(&title.kind)
            .bind(&title.lang)
            .bind(&title.title)
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}

/// Removes an anime with its titles, relations and episodes.
pub async fn delete_anime(conn: &mut SqliteConnection, aid: i64) -> Result<bool> {
    let done = sqlx::query("DELETE FROM anidb_anime WHERE aid = ?").bind(aid).execute(&mut *conn).await?;
    Ok(done.rows_affected() > 0)
}

/// Inserts or refreshes a relation. Relations from an anime the mirror does not hold are skipped
/// (Shoko lists the reverse of every relation, including from anime it has not cached); answers whether it was kept.
pub async fn upsert_relation(conn: &mut SqliteConnection, relation: &RelationRow) -> Result<bool> {
    let done = sqlx::query(
        "INSERT INTO anidb_relation (aid, related_aid, type, synced_at)
         SELECT ?1, ?2, ?3, ?4 WHERE EXISTS (SELECT 1 FROM anidb_anime WHERE aid = ?1)
         ON CONFLICT (aid, related_aid, type) DO UPDATE SET synced_at = excluded.synced_at",
    )
    .bind(relation.aid)
    .bind(relation.related_aid)
    .bind(&relation.kind)
    .bind(now())
    .execute(&mut *conn)
    .await?;
    Ok(done.rows_affected() > 0)
}

/// Replaces every relation from one anime.
pub async fn replace_relations(conn: &mut SqliteConnection, aid: i64, relations: &[RelationRow]) -> Result<()> {
    sqlx::query("DELETE FROM anidb_relation WHERE aid = ?").bind(aid).execute(&mut *conn).await?;
    for relation in relations.iter().filter(|relation| relation.aid == aid) {
        upsert_relation(conn, relation).await?;
    }
    Ok(())
}

/// Inserts or updates an episode. Episodes of an anime the mirror does not hold are skipped; answers whether it was kept.
pub async fn upsert_episode(conn: &mut SqliteConnection, episode: &EpisodeRow) -> Result<bool> {
    // AniDB can renumber: free the (aid, type, number) slot if another episode held it.
    sqlx::query("DELETE FROM anidb_episode WHERE aid = ? AND ep_type = ? AND ep_number = ? AND eid <> ?")
        .bind(episode.aid)
        .bind(episode.ep_type)
        .bind(episode.ep_number)
        .bind(episode.eid)
        .execute(&mut *conn)
        .await?;
    let done = sqlx::query(
        "INSERT INTO anidb_episode (eid, aid, ep_type, ep_number, title_en, title_romaji, air_date, synced_at)
         SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8 WHERE EXISTS (SELECT 1 FROM anidb_anime WHERE aid = ?2)
         ON CONFLICT (eid) DO UPDATE SET
           aid = excluded.aid, ep_type = excluded.ep_type, ep_number = excluded.ep_number,
           title_en = excluded.title_en, title_romaji = excluded.title_romaji,
           air_date = excluded.air_date, synced_at = excluded.synced_at",
    )
    .bind(episode.eid)
    .bind(episode.aid)
    .bind(episode.ep_type)
    .bind(episode.ep_number)
    .bind(&episode.title_en)
    .bind(&episode.title_romaji)
    .bind(&episode.air_date)
    .bind(now())
    .execute(&mut *conn)
    .await?;
    Ok(done.rows_affected() > 0)
}

/// Replaces every episode of one anime.
pub async fn replace_episodes(conn: &mut SqliteConnection, aid: i64, episodes: &[EpisodeRow]) -> Result<()> {
    let started = now();
    for episode in episodes.iter().filter(|episode| episode.aid == aid) {
        upsert_episode(conn, episode).await?;
    }
    sqlx::query("DELETE FROM anidb_episode WHERE aid = ? AND synced_at < ?").bind(aid).bind(&started).execute(&mut *conn).await?;
    count_specials(conn, Some(aid)).await
}

/// Recounts `eps_special` from the mirrored episodes, for one anime or all.
pub async fn count_specials(conn: &mut SqliteConnection, aid: Option<i64>) -> Result<()> {
    sqlx::query(
        "UPDATE anidb_anime SET eps_special = (SELECT COUNT(*) FROM anidb_episode e WHERE e.aid = anidb_anime.aid AND e.ep_type = 2)
         WHERE ?1 IS NULL OR aid = ?1",
    )
    .bind(aid)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Inserts or replaces a Shoko file: its locations and the episodes it holds. A file with no location left is removed.
pub async fn upsert_file(conn: &mut SqliteConnection, file: &FileRow) -> Result<()> {
    if file.locations.is_empty() {
        return delete_file(conn, file.shoko_file_id).await;
    }
    let synced_at = now();
    if let Some(group) = &file.group {
        sqlx::query(
            "INSERT INTO anidb_group (gid, name, short_name) VALUES (?, ?, ?)
             ON CONFLICT (gid) DO UPDATE SET name = excluded.name, short_name = excluded.short_name",
        )
        .bind(group.gid)
        .bind(&group.name)
        .bind(&group.short_name)
        .execute(&mut *conn)
        .await?;
    }
    for location in &file.locations {
        sqlx::query(
            "INSERT INTO local_file (shoko_file_id, shoko_location_id, managed_folder_id, relative_path, path, size, release_group, crc32, version, synced_at, ed2k, original_filename)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (shoko_location_id) DO UPDATE SET
               shoko_file_id = excluded.shoko_file_id, managed_folder_id = excluded.managed_folder_id,
               relative_path = excluded.relative_path, path = excluded.path, size = excluded.size,
               release_group = excluded.release_group, crc32 = excluded.crc32, version = excluded.version,
               synced_at = excluded.synced_at, ed2k = excluded.ed2k, original_filename = excluded.original_filename",
        )
        .bind(file.shoko_file_id)
        .bind(location.location_id)
        .bind(location.managed_folder_id)
        .bind(&location.relative_path)
        .bind(&location.path)
        .bind(file.size)
        .bind(&file.release_group)
        .bind(&file.crc32)
        .bind(file.version)
        .bind(&synced_at)
        .bind(&file.ed2k)
        .bind(&file.original_filename)
        .execute(&mut *conn)
        .await?;
    }
    // Locations this file no longer has.
    sqlx::query("DELETE FROM local_file WHERE shoko_file_id = ? AND synced_at < ?")
        .bind(file.shoko_file_id)
        .bind(&synced_at)
        .execute(&mut *conn)
        .await?;

    sqlx::query("DELETE FROM local_file_episode WHERE shoko_file_id = ?").bind(file.shoko_file_id).execute(&mut *conn).await?;
    for episode in &file.episodes {
        sqlx::query(
            "INSERT INTO local_file_episode (shoko_file_id, eid, aid, percent, synced_at) VALUES (?, ?, ?, ?, ?)
             ON CONFLICT (shoko_file_id, eid) DO UPDATE SET percent = MIN(100, local_file_episode.percent + excluded.percent)",
        )
        .bind(file.shoko_file_id)
        .bind(episode.eid)
        .bind(episode.aid)
        .bind(episode.percent)
        .bind(&synced_at)
        .execute(&mut *conn)
        .await?;
        if let Some(shoko_episode_id) = episode.shoko_episode_id {
            sqlx::query("UPDATE anidb_episode SET shoko_episode_id = ? WHERE eid = ?")
                .bind(shoko_episode_id)
                .bind(episode.eid)
                .execute(&mut *conn)
                .await?;
        }
    }
    Ok(())
}

/// Removes a Shoko file with all its locations and episode links.
pub async fn delete_file(conn: &mut SqliteConnection, shoko_file_id: i64) -> Result<()> {
    sqlx::query("DELETE FROM local_file WHERE shoko_file_id = ?").bind(shoko_file_id).execute(&mut *conn).await?;
    sqlx::query("DELETE FROM local_file_episode WHERE shoko_file_id = ?").bind(shoko_file_id).execute(&mut *conn).await?;
    Ok(())
}

/// Removes one location. When it was the file's last, the file's episode links go too.
pub async fn delete_location(conn: &mut SqliteConnection, shoko_file_id: i64, location_id: i64) -> Result<()> {
    sqlx::query("DELETE FROM local_file WHERE shoko_location_id = ?").bind(location_id).execute(&mut *conn).await?;
    let left: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM local_file WHERE shoko_file_id = ?").bind(shoko_file_id).fetch_one(&mut *conn).await?;
    if left == 0 {
        sqlx::query("DELETE FROM local_file_episode WHERE shoko_file_id = ?").bind(shoko_file_id).execute(&mut *conn).await?;
    }
    Ok(())
}

/// Replaces every managed folder.
pub async fn replace_folders(conn: &mut SqliteConnection, folders: &[FolderRow]) -> Result<()> {
    let synced_at = now();
    for folder in folders {
        sqlx::query(
            "INSERT INTO shoko_folder (id, name, path, drop_source, drop_destination, synced_at) VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT (id) DO UPDATE SET name = excluded.name, path = excluded.path, drop_source = excluded.drop_source,
               drop_destination = excluded.drop_destination, synced_at = excluded.synced_at",
        )
        .bind(folder.id)
        .bind(&folder.name)
        .bind(&folder.path)
        .bind(folder.drop_source)
        .bind(folder.drop_destination)
        .bind(&synced_at)
        .execute(&mut *conn)
        .await?;
    }
    sqlx::query("DELETE FROM shoko_folder WHERE synced_at < ?").bind(&synced_at).execute(&mut *conn).await?;
    Ok(())
}

/// The mirror tables a full sync step refreshes, for sweeping rows the step did not see.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MirrorTable {
    Anime,
    Relations,
    Episodes,
    Files,
}

/// Removes rows of a table not refreshed since `before`: what Shoko no longer has. Answers how many went.
pub async fn sweep_stale(conn: &mut SqliteConnection, table: MirrorTable, before: &str) -> Result<u64> {
    let statements: &[&str] = match table {
        MirrorTable::Anime => &["DELETE FROM anidb_anime WHERE synced_at < ?"],
        MirrorTable::Relations => &["DELETE FROM anidb_relation WHERE synced_at < ?"],
        MirrorTable::Episodes => &["DELETE FROM anidb_episode WHERE synced_at < ?"],
        MirrorTable::Files => &["DELETE FROM local_file WHERE synced_at < ?", "DELETE FROM local_file_episode WHERE synced_at < ?"],
    };
    let mut removed = 0;
    for statement in statements {
        removed += sqlx::query(statement).bind(before).execute(&mut *conn).await?.rows_affected();
    }
    Ok(removed)
}

impl Store {
    /// Row counts of the mirror tables.
    pub async fn mirror_counts(&self) -> Result<MirrorCounts> {
        let row = sqlx::query(
            "SELECT
               (SELECT COUNT(*) FROM anidb_anime),
               (SELECT COUNT(*) FROM anidb_anime WHERE shoko_series_id IS NOT NULL),
               (SELECT COUNT(*) FROM anidb_relation),
               (SELECT COUNT(*) FROM anidb_episode),
               (SELECT COUNT(DISTINCT shoko_file_id) FROM local_file),
               (SELECT COUNT(*) FROM local_file),
               (SELECT COUNT(*) FROM shoko_folder),
               (SELECT COUNT(*) FROM v_duplicate_episode)",
        )
        .fetch_one(self.pool())
        .await?;
        Ok(MirrorCounts {
            anime: row.get(0),
            anime_in_collection: row.get(1),
            relations: row.get(2),
            episodes: row.get(3),
            files: row.get(4),
            file_locations: row.get(5),
            folders: row.get(6),
            duplicate_episodes: row.get(7),
        })
    }

    /// One mirrored anime with its titles.
    pub async fn anime(&self, aid: i64) -> Result<Option<AnimeRow>> {
        let Some(row) = sqlx::query(
            "SELECT aid, type, main_title, eps_regular, start_date, end_date, restricted, description, poster_url, shoko_series_id
             FROM anidb_anime WHERE aid = ?",
        )
        .bind(aid)
        .fetch_optional(self.pool())
        .await?
        else {
            return Ok(None);
        };
        let titles = sqlx::query("SELECT kind, lang, title FROM anidb_title WHERE aid = ? ORDER BY kind, lang, title")
            .bind(aid)
            .fetch_all(self.pool())
            .await?
            .into_iter()
            .map(|title| TitleRow { kind: title.get(0), lang: title.get(1), title: title.get(2) })
            .collect();
        Ok(Some(AnimeRow {
            aid: row.get(0),
            kind: row.get(1),
            main_title: row.get(2),
            eps_regular: row.get(3),
            start_date: row.get(4),
            end_date: row.get(5),
            restricted: row.get(6),
            description: row.get(7),
            poster_url: row.get(8),
            shoko_series_id: row.get(9),
            titles,
        }))
    }

    /// Relations from one anime, ordered.
    pub async fn relations_of(&self, aid: i64) -> Result<Vec<RelationRow>> {
        let rows = sqlx::query("SELECT aid, related_aid, type FROM anidb_relation WHERE aid = ? ORDER BY related_aid, type")
            .bind(aid)
            .fetch_all(self.pool())
            .await?;
        Ok(rows.into_iter().map(|row| RelationRow { aid: row.get(0), related_aid: row.get(1), kind: row.get(2) }).collect())
    }

    /// Episodes of one anime, by type and number.
    pub async fn episodes_of(&self, aid: i64) -> Result<Vec<EpisodeRow>> {
        let rows = sqlx::query(
            "SELECT eid, aid, ep_type, ep_number, title_en, title_romaji, air_date FROM anidb_episode WHERE aid = ? ORDER BY ep_type, ep_number",
        )
        .bind(aid)
        .fetch_all(self.pool())
        .await?;
        Ok(rows
            .into_iter()
            .map(|row| EpisodeRow {
                eid: row.get(0),
                aid: row.get(1),
                ep_type: row.get(2),
                ep_number: row.get(3),
                title_en: row.get(4),
                title_romaji: row.get(5),
                air_date: row.get(6),
            })
            .collect())
    }

    /// The Shoko episode ID learned for an AniDB episode.
    pub async fn shoko_episode_id(&self, eid: i64) -> Result<Option<i64>> {
        Ok(sqlx::query_scalar("SELECT shoko_episode_id FROM anidb_episode WHERE eid = ?")
            .bind(eid)
            .fetch_optional(self.pool())
            .await?
            .flatten())
    }

    /// Paths of a Shoko file's locations, ordered by location ID.
    pub async fn file_paths(&self, shoko_file_id: i64) -> Result<Vec<String>> {
        Ok(sqlx::query_scalar("SELECT path FROM local_file WHERE shoko_file_id = ? ORDER BY shoko_location_id")
            .bind(shoko_file_id)
            .fetch_all(self.pool())
            .await?)
    }

    /// AniDB episodes a Shoko file holds, with the share of each, ordered by episode.
    pub async fn file_episodes(&self, shoko_file_id: i64) -> Result<Vec<(i64, i64)>> {
        let rows = sqlx::query("SELECT eid, percent FROM local_file_episode WHERE shoko_file_id = ? ORDER BY eid")
            .bind(shoko_file_id)
            .fetch_all(self.pool())
            .await?;
        Ok(rows.into_iter().map(|row| (row.get(0), row.get(1))).collect())
    }

    /// Episodes held whole by two or more files.
    pub async fn duplicate_episodes(&self) -> Result<Vec<(i64, i64)>> {
        let rows = sqlx::query("SELECT eid, file_count FROM v_duplicate_episode ORDER BY eid").fetch_all(self.pool()).await?;
        Ok(rows.into_iter().map(|row| (row.get(0), row.get(1))).collect())
    }

    /// Every managed folder, by ID.
    pub async fn folders(&self) -> Result<Vec<FolderRow>> {
        let rows = sqlx::query("SELECT id, name, path, drop_source, drop_destination FROM shoko_folder ORDER BY id")
            .fetch_all(self.pool())
            .await?;
        Ok(rows
            .into_iter()
            .map(|row| FolderRow {
                id: row.get(0),
                name: row.get(1),
                path: row.get(2),
                drop_source: row.get(3),
                drop_destination: row.get(4),
            })
            .collect())
    }
}

/// Removes one episode and recounts its anime's specials.
pub async fn delete_episode(conn: &mut SqliteConnection, eid: i64) -> Result<()> {
    let aid: Option<i64> =
        sqlx::query_scalar("DELETE FROM anidb_episode WHERE eid = ? RETURNING aid").bind(eid).fetch_optional(&mut *conn).await?;
    if let Some(aid) = aid {
        count_specials(conn, Some(aid)).await?;
    }
    Ok(())
}
