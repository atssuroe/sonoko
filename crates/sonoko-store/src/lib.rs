//! Sonoko's SQLite database: one file in WAL mode, schema in `migrations/`.
//!
//! Queries are checked at run time against the migrated schema by the tests
//! in this crate. Every write that belongs together runs in one transaction.

mod jobs;
mod library;
mod mirror;
mod profiles;
mod secret;
mod settings;
mod ui;

use std::path::Path;
use std::str::FromStr;
use std::time::Duration;

use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{Row, SqlitePool};
use thiserror::Error;
use time::OffsetDateTime;
use time::macros::format_description;

pub use jobs::*;
pub use library::*;
pub use mirror::*;
pub use profiles::*;
pub use secret::*;
pub use settings::*;
pub use sqlx::{Error as SqlError, SqliteConnection, Transaction};
pub use ui::*;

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
