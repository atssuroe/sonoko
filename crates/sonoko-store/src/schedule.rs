//! Links between AniDB anime and AnimeSchedule.net's anime, for the seasonal lists and the calendar.

use std::collections::HashMap;

use sqlx::Row;

use crate::{Result, Store, now};

impl Store {
    /// Records that an AniDB anime is AnimeSchedule's `route` (`None`: AnimeSchedule has none for it).
    pub async fn set_schedule_link(&self, aid: i64, route: Option<&str>) -> Result<()> {
        sqlx::query(
            "INSERT INTO animeschedule_link (aid, route, checked_at) VALUES (?, ?, ?)
             ON CONFLICT (aid) DO UPDATE SET route = excluded.route, checked_at = excluded.checked_at",
        )
        .bind(aid)
        .bind(route)
        .bind(now())
        .execute(self.pool())
        .await?;
        Ok(())
    }

    /// Every recorded link: AniDB anime to (route, when it was checked).
    pub async fn schedule_links(&self) -> Result<HashMap<i64, (Option<String>, String)>> {
        let rows = sqlx::query("SELECT aid, route, checked_at FROM animeschedule_link").fetch_all(self.pool()).await?;
        Ok(rows.iter().map(|row| (row.get(0), (row.get(1), row.get(2)))).collect())
    }

    /// Every pair of related anime, in both directions as AniDB lists them: `(aid, related_aid)`.
    pub async fn relation_pairs(&self) -> Result<Vec<(i64, i64)>> {
        Ok(crate::all_relations(&mut *self.pool().acquire().await?).await?.into_iter().map(|(aid, related, _)| (aid, related)).collect())
    }
}

#[cfg(test)]
mod tests {
    use crate::Store;

    #[tokio::test]
    async fn links_are_kept_and_replaced() {
        let store = Store::open_in_memory().await.unwrap();
        store.set_schedule_link(19765, Some("psyren")).await.unwrap();
        store.set_schedule_link(1, None).await.unwrap();
        store.set_schedule_link(19765, Some("psyren-2")).await.unwrap();
        let links = store.schedule_links().await.unwrap();
        assert_eq!(links[&19765].0.as_deref(), Some("psyren-2"));
        assert_eq!(links[&1].0, None);
    }
}
