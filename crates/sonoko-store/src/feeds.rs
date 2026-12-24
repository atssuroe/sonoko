//! Torrent RSS feeds.

use sqlx::Row;

use crate::{Result, Store, now};

#[derive(Debug, Clone, PartialEq, Default)]
pub struct TorrentFeedRow {
    pub id: i64,
    pub name: String,
    /// The address, sealed.
    pub url_enc: String,
    pub enable: bool,
    pub priority: i64,
    pub seed_ratio: Option<f64>,
    /// Minutes.
    pub seed_time: Option<i64>,
    pub last_checked_at: Option<String>,
    pub last_count: Option<i64>,
    pub last_error: Option<String>,
}

const COLUMNS: &str = "id, name, url_enc, enable, priority, seed_ratio, seed_time, last_checked_at, last_count, last_error";

fn from_row(row: &sqlx::sqlite::SqliteRow) -> TorrentFeedRow {
    TorrentFeedRow {
        id: row.get(0),
        name: row.get(1),
        url_enc: row.get(2),
        enable: row.get(3),
        priority: row.get(4),
        seed_ratio: row.get(5),
        seed_time: row.get(6),
        last_checked_at: row.get(7),
        last_count: row.get(8),
        last_error: row.get(9),
    }
}

impl Store {
    pub async fn torrent_feeds(&self) -> Result<Vec<TorrentFeedRow>> {
        let rows =
            sqlx::query(&format!("SELECT {COLUMNS} FROM torrent_feed ORDER BY name COLLATE NOCASE, id")).fetch_all(self.pool()).await?;
        Ok(rows.iter().map(from_row).collect())
    }

    pub async fn torrent_feed(&self, id: i64) -> Result<Option<TorrentFeedRow>> {
        let row = sqlx::query(&format!("SELECT {COLUMNS} FROM torrent_feed WHERE id = ?")).bind(id).fetch_optional(self.pool()).await?;
        Ok(row.as_ref().map(from_row))
    }

    /// Saves a feed: a new one when `id` is 0. Answers its ID.
    pub async fn save_torrent_feed(&self, feed: &TorrentFeedRow) -> Result<i64> {
        if feed.id == 0 {
            let result =
                sqlx::query("INSERT INTO torrent_feed (name, url_enc, enable, priority, seed_ratio, seed_time) VALUES (?, ?, ?, ?, ?, ?)")
                    .bind(&feed.name)
                    .bind(&feed.url_enc)
                    .bind(feed.enable)
                    .bind(feed.priority)
                    .bind(feed.seed_ratio)
                    .bind(feed.seed_time)
                    .execute(self.pool())
                    .await?;
            return Ok(result.last_insert_rowid());
        }
        sqlx::query("UPDATE torrent_feed SET name = ?, url_enc = ?, enable = ?, priority = ?, seed_ratio = ?, seed_time = ? WHERE id = ?")
            .bind(&feed.name)
            .bind(&feed.url_enc)
            .bind(feed.enable)
            .bind(feed.priority)
            .bind(feed.seed_ratio)
            .bind(feed.seed_time)
            .bind(feed.id)
            .execute(self.pool())
            .await?;
        Ok(feed.id)
    }

    pub async fn delete_torrent_feed(&self, id: i64) -> Result<bool> {
        Ok(sqlx::query("DELETE FROM torrent_feed WHERE id = ?").bind(id).execute(self.pool()).await?.rows_affected() > 0)
    }

    /// Records a read of the feed: how many items it had, or why it failed.
    pub async fn set_torrent_feed_checked(&self, id: i64, count: Option<i64>, error: Option<&str>) -> Result<()> {
        sqlx::query("UPDATE torrent_feed SET last_checked_at = ?, last_count = ?, last_error = ? WHERE id = ?")
            .bind(now())
            .bind(count)
            .bind(error)
            .bind(id)
            .execute(self.pool())
            .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn feeds_are_saved_checked_and_deleted() {
        let store = Store::open_in_memory().await.unwrap();
        let mut feed = TorrentFeedRow {
            name: "Nyaa".into(),
            url_enc: "sealed".into(),
            enable: true,
            priority: 25,
            seed_ratio: Some(1.5),
            ..Default::default()
        };
        feed.id = store.save_torrent_feed(&feed).await.unwrap();
        store.set_torrent_feed_checked(feed.id, Some(75), None).await.unwrap();
        feed.seed_time = Some(1440);
        store.save_torrent_feed(&feed).await.unwrap();
        let read = store.torrent_feed(feed.id).await.unwrap().unwrap();
        assert_eq!((read.seed_ratio, read.seed_time, read.last_count), (Some(1.5), Some(1440), Some(75)));
        assert!(store.delete_torrent_feed(feed.id).await.unwrap());
        assert!(store.torrent_feeds().await.unwrap().is_empty());
    }
}
