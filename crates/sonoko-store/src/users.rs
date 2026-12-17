//! The web UI's account. The password is stored as the bcrypt hash the caller makes.

use sqlx::Row;

use crate::{Result, Store, now};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserRow {
    pub id: i64,
    pub username: String,
    pub password_hash: String,
}

impl Store {
    /// The account, if one was made.
    pub async fn user(&self) -> Result<Option<UserRow>> {
        let row = sqlx::query("SELECT id, username, password_hash FROM app_user ORDER BY id LIMIT 1").fetch_optional(self.pool()).await?;
        Ok(row.map(|row| UserRow { id: row.get(0), username: row.get(1), password_hash: row.get(2) }))
    }

    /// Makes the account unless one exists; `None` when it does.
    pub async fn create_user(&self, username: &str, password_hash: &str) -> Result<Option<UserRow>> {
        let mut tx = self.begin().await?;
        let exists: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM app_user").fetch_one(&mut *tx).await?;
        if exists > 0 {
            return Ok(None);
        }
        let at = now();
        let id =
            sqlx::query_scalar("INSERT INTO app_user (username, password_hash, created_at, changed_at) VALUES (?, ?, ?, ?) RETURNING id")
                .bind(username)
                .bind(password_hash)
                .bind(&at)
                .bind(&at)
                .fetch_one(&mut *tx)
                .await?;
        tx.commit().await?;
        Ok(Some(UserRow { id, username: username.to_string(), password_hash: password_hash.to_string() }))
    }

    pub async fn update_user(&self, id: i64, username: &str, password_hash: &str) -> Result<bool> {
        let done = sqlx::query("UPDATE app_user SET username = ?, password_hash = ?, changed_at = ? WHERE id = ?")
            .bind(username)
            .bind(password_hash)
            .bind(now())
            .bind(id)
            .execute(self.pool())
            .await?;
        Ok(done.rows_affected() > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn one_account() {
        let store = Store::open_in_memory().await.unwrap();
        assert_eq!(store.user().await.unwrap(), None);
        let user = store.create_user("ayaka", "$2b$hash").await.unwrap().unwrap();
        assert!(store.create_user("other", "x").await.unwrap().is_none());
        assert!(store.update_user(user.id, "Ayaka", "$2b$new").await.unwrap());
        assert_eq!(store.user().await.unwrap().unwrap().password_hash, "$2b$new");
    }
}
