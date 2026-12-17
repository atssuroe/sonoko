//! Connect: the notifications as stored.

use sqlx::Row;

use crate::{Result, Store, now};

/// A notification as stored.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NotificationRow {
    pub id: i64,
    pub name: String,
    /// Webhook | Discord
    pub implementation: String,
    pub on_grab: bool,
    pub on_verified: bool,
    pub on_unrecognized: bool,
    pub on_download_failure: bool,
    pub on_health_issue: bool,
    pub include_health_warnings: bool,
    pub settings_json: String,
    pub secrets_enc: Option<String>,
    pub tags_json: String,
}

const COLUMNS: &str = "id, name, implementation, on_grab, on_verified, on_unrecognized, on_download_failure, on_health_issue,
  include_health_warnings, settings_json, secrets_enc, tags_json";

fn notification_row(row: &sqlx::sqlite::SqliteRow) -> NotificationRow {
    NotificationRow {
        id: row.get(0),
        name: row.get(1),
        implementation: row.get(2),
        on_grab: row.get(3),
        on_verified: row.get(4),
        on_unrecognized: row.get(5),
        on_download_failure: row.get(6),
        on_health_issue: row.get(7),
        include_health_warnings: row.get(8),
        settings_json: row.get(9),
        secrets_enc: row.get(10),
        tags_json: row.get(11),
    }
}

impl Store {
    pub async fn notifications(&self) -> Result<Vec<NotificationRow>> {
        let rows = sqlx::query(&format!("SELECT {COLUMNS} FROM notification ORDER BY name")).fetch_all(self.pool()).await?;
        Ok(rows.iter().map(notification_row).collect())
    }

    pub async fn notification(&self, id: i64) -> Result<Option<NotificationRow>> {
        let row = sqlx::query(&format!("SELECT {COLUMNS} FROM notification WHERE id = ?")).bind(id).fetch_optional(self.pool()).await?;
        Ok(row.as_ref().map(notification_row))
    }

    /// The ID of the notification with this name (ignoring case), if any.
    pub async fn notification_named(&self, name: &str) -> Result<Option<i64>> {
        Ok(sqlx::query_scalar("SELECT id FROM notification WHERE name = ?").bind(name).fetch_optional(self.pool()).await?)
    }

    /// Adds (`id` 0) or replaces a notification; answers its ID, or `None` when the one to replace is gone.
    pub async fn save_notification(&self, row: &NotificationRow) -> Result<Option<i64>> {
        let query = if row.id == 0 {
            sqlx::query_scalar(
                "INSERT INTO notification (name, implementation, on_grab, on_verified, on_unrecognized, on_download_failure,
                   on_health_issue, include_health_warnings, settings_json, secrets_enc, tags_json, created_at)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING id",
            )
        } else {
            sqlx::query_scalar(
                "UPDATE notification SET name = ?, implementation = ?, on_grab = ?, on_verified = ?, on_unrecognized = ?,
                   on_download_failure = ?, on_health_issue = ?, include_health_warnings = ?, settings_json = ?, secrets_enc = ?,
                   tags_json = ? WHERE id = ? RETURNING id",
            )
        };
        let query = query
            .bind(&row.name)
            .bind(&row.implementation)
            .bind(row.on_grab)
            .bind(row.on_verified)
            .bind(row.on_unrecognized)
            .bind(row.on_download_failure)
            .bind(row.on_health_issue)
            .bind(row.include_health_warnings)
            .bind(&row.settings_json)
            .bind(&row.secrets_enc)
            .bind(&row.tags_json);
        let query = if row.id == 0 { query.bind(now()) } else { query.bind(row.id) };
        Ok(query.fetch_optional(self.pool()).await?)
    }

    pub async fn delete_notification(&self, id: i64) -> Result<bool> {
        Ok(sqlx::query("DELETE FROM notification WHERE id = ?").bind(id).execute(self.pool()).await?.rows_affected() > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn notifications_are_added_edited_and_deleted() {
        let store = Store::open_in_memory().await.unwrap();
        let mut row = NotificationRow {
            name: "Hook".into(),
            implementation: "Webhook".into(),
            on_grab: true,
            settings_json: "{}".into(),
            tags_json: "[]".into(),
            ..NotificationRow::default()
        };
        let id = store.save_notification(&row).await.unwrap().unwrap();
        row.id = id;
        assert_eq!(store.notification(id).await.unwrap(), Some(row.clone()));
        assert_eq!(store.notification_named("hook").await.unwrap(), Some(id));
        row.on_health_issue = true;
        row.secrets_enc = Some("sealed".into());
        assert_eq!(store.save_notification(&row).await.unwrap(), Some(id));
        assert_eq!(store.notifications().await.unwrap(), vec![row.clone()]);
        assert!(store.delete_notification(id).await.unwrap());
        assert_eq!(store.save_notification(&row).await.unwrap(), None);
        assert!(store.notifications().await.unwrap().is_empty());
    }
}
