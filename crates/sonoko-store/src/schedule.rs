//! Links to other services: AniDB anime to AnimeSchedule.net's anime (seasonal lists, calendar), and franchises to
//! the Shoko groups Sonoko keeps their series in.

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

    /// Every kept release time of a kind (`dub` or `sub`), by episode.
    pub async fn release_times(&self, kind: &str) -> Result<HashMap<i64, String>> {
        let rows = sqlx::query("SELECT eid, released_at FROM episode_release WHERE kind = ?").bind(kind).fetch_all(self.pool()).await?;
        Ok(rows.iter().map(|row| (row.get(0), row.get(1))).collect())
    }

    /// Keeps release times of a kind: `(episode, time, source)`. With `window` (the times a complete timetable
    /// covered), episodes kept in it that the timetable no longer has there are dropped: they were put off.
    pub async fn keep_release_times(&self, kind: &str, times: &[(i64, String, &str)], window: Option<(&str, &str)>) -> Result<()> {
        let mut tx = self.begin().await?;
        if let Some((from, to)) = window {
            sqlx::query("DELETE FROM episode_release WHERE kind = ? AND released_at >= ? AND released_at <= ?")
                .bind(kind)
                .bind(from)
                .bind(to)
                .execute(&mut *tx)
                .await?;
        }
        for (eid, at, source) in times {
            sqlx::query(
                "INSERT INTO episode_release (eid, kind, released_at, source, updated_at) VALUES (?, ?, ?, ?, ?)
                 ON CONFLICT (eid, kind) DO UPDATE SET released_at = excluded.released_at, source = excluded.source, updated_at = excluded.updated_at",
            )
            .bind(eid)
            .bind(kind)
            .bind(at)
            .bind(source)
            .bind(now())
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// The Shoko group each franchise was last synced to.
    pub async fn shoko_group_links(&self) -> Result<HashMap<i64, i64>> {
        let rows = sqlx::query("SELECT franchise_id, shoko_group_id FROM shoko_group_link").fetch_all(self.pool()).await?;
        Ok(rows.iter().map(|row| (row.get(0), row.get(1))).collect())
    }

    pub async fn set_shoko_group_link(&self, franchise_id: i64, group_id: i64) -> Result<()> {
        sqlx::query(
            "INSERT INTO shoko_group_link (franchise_id, shoko_group_id, synced_at) VALUES (?, ?, ?)
             ON CONFLICT (franchise_id) DO UPDATE SET shoko_group_id = excluded.shoko_group_id, synced_at = excluded.synced_at",
        )
        .bind(franchise_id)
        .bind(group_id)
        .bind(now())
        .execute(self.pool())
        .await?;
        Ok(())
    }

    /// Where each anime's Shoko series was after the last group sync: aid to (Shoko series, top-level Shoko group).
    pub async fn shoko_series_placements(&self) -> Result<HashMap<i64, (i64, i64)>> {
        let rows = sqlx::query("SELECT aid, shoko_series_id, shoko_group_id FROM shoko_series_placement").fetch_all(self.pool()).await?;
        Ok(rows.iter().map(|row| (row.get(0), (row.get(1), row.get(2)))).collect())
    }

    /// Replaces every recorded placement.
    pub async fn set_shoko_series_placements(&self, placements: &HashMap<i64, (i64, i64)>) -> Result<()> {
        let mut tx = self.pool().begin().await?;
        sqlx::query("DELETE FROM shoko_series_placement").execute(&mut *tx).await?;
        let at = now();
        for (aid, (series, group)) in placements {
            sqlx::query("INSERT INTO shoko_series_placement (aid, shoko_series_id, shoko_group_id, placed_at) VALUES (?, ?, ?, ?)")
                .bind(aid)
                .bind(series)
                .bind(group)
                .bind(&at)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Forgets which Shoko groups franchises were synced to and where series were placed: they name another Shoko's
    /// groups once Sonoko connects to a different one. The recorded group details stay; they are written to the new one.
    pub async fn forget_shoko_groups(&self) -> Result<()> {
        sqlx::query("DELETE FROM shoko_group_link").execute(self.pool()).await?;
        sqlx::query("DELETE FROM shoko_series_placement").execute(self.pool()).await?;
        Ok(())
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
