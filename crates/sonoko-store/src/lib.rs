//! Sonoko's SQLite database: one file in WAL mode, schema in `migrations/`.
//!
//! Queries are checked at run time against the migrated schema by the tests
//! in this crate. Every write that belongs together runs in one transaction.

mod artwork;
mod cleanup;
mod collections;
mod feeds;
mod grabs;
mod group_meta;
mod jobs;
mod layouts;
mod library;
mod links;
mod mirror;
mod notifications;
mod profiles;
mod schedule;
mod search;
mod secret;
mod settings;
mod ui;
mod users;

use std::path::Path;
use std::str::FromStr;
use std::time::Duration;

use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{Row, SqlitePool};
use thiserror::Error;
use time::OffsetDateTime;
use time::macros::format_description;

pub use artwork::*;
pub use cleanup::*;
pub use collections::*;
pub use feeds::*;
pub use grabs::*;
pub use group_meta::*;
pub use jobs::*;
pub use layouts::*;
pub use library::*;
pub use links::*;
pub use mirror::*;
pub use notifications::*;
pub use profiles::*;
pub use search::*;
pub use secret::*;
pub use settings::*;
pub use sqlx::{Error as SqlError, SqliteConnection, Transaction};
pub use ui::*;
pub use users::*;

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("database error: {0}")]
    Sql(#[from] sqlx::Error),
    #[error("database migration failed: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),
}

pub type Result<T, E = StoreError> = std::result::Result<T, E>;

static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// The current UTC time in the one format the database stores, which sorts as text:
/// `2026-12-16T09:30:00.000000Z`.
pub fn now() -> String {
    format_time(OffsetDateTime::now_utc())
}

/// Formats a time the way the database stores it.
pub fn format_time(at: OffsetDateTime) -> String {
    let format = format_description!("[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:6]Z");
    at.to_offset(time::UtcOffset::UTC).format(&format).expect("a UTC time always formats")
}

/// The database.
#[derive(Clone)]
pub struct Store {
    pool: SqlitePool,
}

impl Store {
    /// Opens (creating if needed) the database file and brings its schema up to date.
    pub async fn open(path: &Path) -> Result<Self> {
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .foreign_keys(true)
            .busy_timeout(Duration::from_secs(10));
        let pool = SqlitePoolOptions::new().max_connections(8).connect_with(options).await?;
        Self::migrated(pool).await
    }

    /// A private in-memory database, for tests.
    pub async fn open_in_memory() -> Result<Self> {
        let options = SqliteConnectOptions::from_str("sqlite::memory:")?.foreign_keys(true);
        // One connection: each in-memory connection would otherwise be its own empty database.
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .min_connections(1)
            .idle_timeout(None)
            .max_lifetime(None)
            .connect_with(options)
            .await?;
        Self::migrated(pool).await
    }

    async fn migrated(pool: SqlitePool) -> Result<Self> {
        MIGRATOR.run(&pool).await?;
        Ok(Self { pool })
    }

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// Starts a transaction that holds the write lock from the start (`BEGIN IMMEDIATE`). A deferred transaction that
    /// read first fails at its first write when another connection committed meanwhile (SQLITE_BUSY_SNAPSHOT in WAL
    /// mode), and the busy timeout cannot help; an immediate one waits for the lock instead.
    pub async fn begin(&self) -> Result<Transaction<'static, sqlx::Sqlite>> {
        Ok(self.pool.begin_with("BEGIN IMMEDIATE").await?)
    }

    /// The schema version: the number of the last migration applied.
    pub async fn schema_version(&self) -> Result<i64> {
        let version: Option<i64> =
            sqlx::query_scalar("SELECT MAX(version) FROM _sqlx_migrations WHERE success = 1").fetch_one(&self.pool).await?;
        Ok(version.unwrap_or(0))
    }

    /// The SQLite library version.
    pub async fn sqlite_version(&self) -> Result<String> {
        Ok(sqlx::query_scalar("SELECT sqlite_version()").fetch_one(&self.pool).await?)
    }

    /// A sync cursor's value.
    pub async fn cursor(&self, source: &str) -> Result<Option<String>> {
        Ok(sqlx::query_scalar("SELECT value FROM sync_cursor WHERE source = ?").bind(source).fetch_optional(&self.pool).await?)
    }

    /// Sets a sync cursor outside any transaction.
    pub async fn set_cursor(&self, source: &str, value: &str) -> Result<()> {
        let mut conn = self.pool.acquire().await?;
        set_cursor(&mut conn, source, value).await
    }

    /// Every sync cursor, by source.
    pub async fn cursors(&self) -> Result<Vec<(String, String, String)>> {
        let rows = sqlx::query("SELECT source, value, updated_at FROM sync_cursor ORDER BY source").fetch_all(&self.pool).await?;
        Ok(rows.into_iter().map(|row| (row.get(0), row.get(1), row.get(2))).collect())
    }
}

/// Sets a sync cursor inside a transaction, so it moves together with the rows it covers.
pub async fn set_cursor(conn: &mut SqliteConnection, source: &str, value: &str) -> Result<()> {
    sqlx::query(
        "INSERT INTO sync_cursor (source, value, updated_at) VALUES (?, ?, ?)
         ON CONFLICT (source) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
    )
    .bind(source)
    .bind(value)
    .bind(now())
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Removes a sync cursor.
pub async fn delete_cursor(conn: &mut SqliteConnection, source: &str) -> Result<()> {
    sqlx::query("DELETE FROM sync_cursor WHERE source = ?").bind(source).execute(&mut *conn).await?;
    Ok(())
}

/// The schema version this build's migrations reach.
pub fn latest_schema_version() -> i64 {
    MIGRATOR.iter().map(|migration| migration.version).max().unwrap_or(0)
}

/// Where a restore waits to be applied at the next start.
pub fn staged_restore_path(db_path: &Path) -> std::path::PathBuf {
    let mut name = db_path.file_name().map(|name| name.to_os_string()).unwrap_or_default();
    name.push(".restore");
    db_path.with_file_name(name)
}

/// Checks that a file is a Sonoko database this build can open: SQLite, intact, with Sonoko's tables, and a schema
/// no newer than this build's. Answers its schema version.
pub async fn check_backup(path: &Path) -> std::result::Result<i64, String> {
    let options = SqliteConnectOptions::new().filename(path).read_only(true).create_if_missing(false);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .map_err(|_| "the file is not a SQLite database".to_string())?;
    let check = async {
        let integrity: String = sqlx::query_scalar("PRAGMA integrity_check")
            .fetch_one(&pool)
            .await
            .map_err(|_| "the file is not a SQLite database".to_string())?;
        if integrity != "ok" {
            return Err(format!("the database is damaged ({integrity})"));
        }
        let version: Option<i64> = sqlx::query_scalar("SELECT MAX(version) FROM _sqlx_migrations WHERE success = 1")
            .fetch_one(&pool)
            .await
            .map_err(|_| "this is not a Sonoko database".to_string())?;
        let has_franchises: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'franchise'")
            .fetch_one(&pool)
            .await
            .map_err(|error| error.to_string())?;
        let version = version.filter(|_| has_franchises == 1).ok_or("this is not a Sonoko database")?;
        if version > latest_schema_version() {
            return Err(format!("the backup comes from a newer Sonoko (schema {version}; this build knows {})", latest_schema_version()));
        }
        Ok(version)
    };
    let outcome = check.await;
    pool.close().await;
    outcome
}

/// Puts a staged restore in place of the database before it is opened. The database it replaces is kept beside it
/// as `<name>.before-restore-<time>` (with its WAL files). Answers where the old one went, if a restore was applied.
pub fn apply_staged_restore(db_path: &Path) -> std::io::Result<Option<std::path::PathBuf>> {
    let staged = staged_restore_path(db_path);
    if !staged.exists() {
        return Ok(None);
    }
    let stamp = format_time(OffsetDateTime::now_utc()).replace([':', '.'], "-");
    let file_name = db_path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_else(|| "sonoko.db".into());
    let kept = db_path.with_file_name(format!("{file_name}.before-restore-{stamp}"));
    if db_path.exists() {
        std::fs::rename(db_path, &kept)?;
    }
    for suffix in ["-wal", "-shm"] {
        let side = db_path.with_file_name(format!("{file_name}{suffix}"));
        if side.exists() {
            std::fs::rename(&side, kept.with_file_name(format!("{}{suffix}", kept.file_name().unwrap_or_default().to_string_lossy())))?;
        }
    }
    std::fs::rename(&staged, db_path)?;
    Ok(Some(kept))
}

#[cfg(test)]
mod restore_tests {
    use super::*;

    #[tokio::test]
    async fn a_backup_is_checked_staged_and_applied_at_start() {
        let dir = std::env::temp_dir().join(format!("sonoko-restore-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("sonoko.db");
        let store = Store::open(&db).await.unwrap();
        store.add_tag("from-backup").await.unwrap();
        let backup = dir.join("backup.db");
        store.backup_to(&backup).await.unwrap();
        store.add_tag("after-backup").await.unwrap();
        store.pool().close().await;

        assert_eq!(check_backup(&backup).await, Ok(latest_schema_version()));
        std::fs::write(dir.join("junk.db"), b"not a database").unwrap();
        assert!(check_backup(&dir.join("junk.db")).await.is_err());

        // Nothing staged: nothing happens.
        assert_eq!(apply_staged_restore(&db).unwrap(), None);
        std::fs::copy(&backup, staged_restore_path(&db)).unwrap();
        let kept = apply_staged_restore(&db).unwrap().unwrap();
        assert!(kept.exists() && !staged_restore_path(&db).exists());
        let restored = Store::open(&db).await.unwrap();
        let labels: Vec<String> = restored.tags().await.unwrap().into_iter().map(|tag| tag.label).collect();
        assert_eq!(labels, ["from-backup"]);
        restored.pool().close().await;
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
