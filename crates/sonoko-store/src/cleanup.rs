//! The library clean-up: each Shoko file's audio tracks (for Activity > Wrong Audio), and what is needed to move a
//! file out of the library.

use sqlx::Row;

use crate::{Result, Store};

/// A Shoko file's audio tracks as last read.
#[derive(Debug, Clone, PartialEq)]
pub struct FileAudio {
    pub shoko_file_id: i64,
    pub tracks: Vec<String>,
    pub kept: bool,
}

/// One location of a file in the library, as Shoko sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct LibraryLocation {
    pub shoko_file_id: i64,
    pub location_id: i64,
    pub path: String,
    pub size: i64,
}

impl Store {
    /// Records a file's audio tracks, keeping the user's "keep" choice.
    pub async fn set_file_audio(&self, shoko_file_id: i64, tracks: &[String]) -> Result<()> {
        sqlx::query(
            "INSERT INTO file_audio (shoko_file_id, tracks_json, checked_at) VALUES (?, ?, ?)
             ON CONFLICT (shoko_file_id) DO UPDATE SET tracks_json = excluded.tracks_json, checked_at = excluded.checked_at",
        )
        .bind(shoko_file_id)
        .bind(serde_json::to_string(tracks).expect("a list serializes"))
        .bind(crate::now())
        .execute(self.pool())
        .await?;
        Ok(())
    }

    /// Keeps a file the audio rule would flag (or flags it again).
    pub async fn keep_file_audio(&self, shoko_file_id: i64, kept: bool) -> Result<bool> {
        let done = sqlx::query("UPDATE file_audio SET kept = ? WHERE shoko_file_id = ?")
            .bind(kept)
            .bind(shoko_file_id)
            .execute(self.pool())
            .await?;
        Ok(done.rows_affected() > 0)
    }

    /// The audio of the files still in the library.
    pub async fn file_audio(&self) -> Result<Vec<FileAudio>> {
        let rows = sqlx::query(
            "SELECT fa.shoko_file_id, fa.tracks_json, fa.kept FROM file_audio fa
             WHERE EXISTS (SELECT 1 FROM local_file lf WHERE lf.shoko_file_id = fa.shoko_file_id) ORDER BY fa.shoko_file_id",
        )
        .fetch_all(self.pool())
        .await?;
        Ok(rows
            .iter()
            .map(|row| FileAudio {
                shoko_file_id: row.get(0),
                tracks: serde_json::from_str(&row.get::<String, _>(1)).unwrap_or_default(),
                kept: row.get(2),
            })
            .collect())
    }

    /// Library files whose audio has not been read, with the franchises their episodes belong to, oldest first.
    pub async fn files_without_audio(&self) -> Result<Vec<(i64, Vec<i64>)>> {
        let rows = sqlx::query(
            "SELECT lfe.shoko_file_id, group_concat(DISTINCT fe.franchise_id) FROM local_file_episode lfe
             JOIN franchise_entry fe ON fe.aid = lfe.aid
             WHERE NOT EXISTS (SELECT 1 FROM file_audio fa WHERE fa.shoko_file_id = lfe.shoko_file_id)
               AND EXISTS (SELECT 1 FROM local_file lf WHERE lf.shoko_file_id = lfe.shoko_file_id)
             GROUP BY lfe.shoko_file_id ORDER BY lfe.shoko_file_id",
        )
        .fetch_all(self.pool())
        .await?;
        Ok(rows
            .iter()
            .map(|row| {
                let franchises: Option<String> = row.get(1);
                let ids = franchises.unwrap_or_default().split(',').filter_map(|id| id.parse().ok()).collect();
                (row.get(0), ids)
            })
            .collect())
    }

    /// Every library file's franchises (those its episodes belong to), by Shoko file ID.
    pub async fn file_franchises(&self) -> Result<std::collections::HashMap<i64, Vec<i64>>> {
        let rows = sqlx::query(
            "SELECT DISTINCT lfe.shoko_file_id, fe.franchise_id FROM local_file_episode lfe JOIN franchise_entry fe ON fe.aid = lfe.aid
             ORDER BY lfe.shoko_file_id, fe.franchise_id",
        )
        .fetch_all(self.pool())
        .await?;
        let mut out: std::collections::HashMap<i64, Vec<i64>> = std::collections::HashMap::new();
        for row in &rows {
            out.entry(row.get(0)).or_default().push(row.get(1));
        }
        Ok(out)
    }

    /// Every library file's AniDB episode types (1 regular, 2 special, 3 credit, 4 trailer, 5 parody, 6 other), by
    /// Shoko file ID. An episode Sonoko has no record of counts as regular.
    pub async fn file_episode_types(&self) -> Result<std::collections::HashMap<i64, Vec<i64>>> {
        let rows = sqlx::query(
            "SELECT lfe.shoko_file_id, COALESCE(ae.ep_type, 1) FROM local_file_episode lfe
             LEFT JOIN anidb_episode ae ON ae.eid = lfe.eid ORDER BY lfe.shoko_file_id",
        )
        .fetch_all(self.pool())
        .await?;
        let mut out: std::collections::HashMap<i64, Vec<i64>> = std::collections::HashMap::new();
        for row in &rows {
            out.entry(row.get(0)).or_default().push(row.get(1));
        }
        Ok(out)
    }

    /// A file location in the library.
    pub async fn library_location(&self, location_id: i64) -> Result<Option<LibraryLocation>> {
        let row = sqlx::query("SELECT shoko_file_id, shoko_location_id, path, size FROM local_file WHERE shoko_location_id = ?")
            .bind(location_id)
            .fetch_optional(self.pool())
            .await?;
        Ok(row.map(|row| LibraryLocation { shoko_file_id: row.get(0), location_id: row.get(1), path: row.get(2), size: row.get(3) }))
    }

    /// Every location of a file in the library.
    pub async fn file_locations(&self, shoko_file_id: i64) -> Result<Vec<LibraryLocation>> {
        let rows = sqlx::query(
            "SELECT shoko_file_id, shoko_location_id, path, size FROM local_file WHERE shoko_file_id = ? ORDER BY shoko_location_id",
        )
        .bind(shoko_file_id)
        .fetch_all(self.pool())
        .await?;
        Ok(rows
            .iter()
            .map(|row| LibraryLocation { shoko_file_id: row.get(0), location_id: row.get(1), path: row.get(2), size: row.get(3) })
            .collect())
    }

    /// Every place of every file, by file.
    pub async fn all_locations(&self) -> Result<std::collections::HashMap<i64, Vec<LibraryLocation>>> {
        let rows = sqlx::query("SELECT shoko_file_id, shoko_location_id, path, size FROM local_file ORDER BY shoko_location_id")
            .fetch_all(self.pool())
            .await?;
        let mut all: std::collections::HashMap<i64, Vec<LibraryLocation>> = std::collections::HashMap::new();
        for row in &rows {
            let location = LibraryLocation { shoko_file_id: row.get(0), location_id: row.get(1), path: row.get(2), size: row.get(3) };
            all.entry(location.shoko_file_id).or_default().push(location);
        }
        Ok(all)
    }

    /// Forgets a location Sonoko moved out of the library, before Shoko's own event says so.
    pub async fn forget_location(&self, shoko_file_id: i64, location_id: i64) -> Result<()> {
        crate::mirror::delete_location(&mut *self.pool().acquire().await?, shoko_file_id, location_id).await
    }
}
