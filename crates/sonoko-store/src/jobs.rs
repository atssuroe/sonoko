//! The persistent job queue and scheduled tasks. The runner is `sonoko-jobs`; this is only its storage.

use sqlx::Row;
use sqlx::sqlite::SqliteRow;

use crate::{Result, Store, now};

/// A job as stored.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobRow {
    pub id: i64,
    pub kind: String,
    pub lane: String,
    pub dedupe_key: Option<String>,
    pub payload_json: Option<String>,
    pub priority: i64,
    /// queued | running | completed | failed | cancelled
    pub status: String,
    pub run_after: Option<String>,
    /// How many times it has started.
    pub attempts: i64,
    pub last_error: Option<String>,
    /// manual | scheduled | event
    pub trigger: String,
    pub queued_at: Option<String>,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
    pub message: Option<String>,
}

impl JobRow {
    pub fn is_finished(&self) -> bool {
        matches!(self.status.as_str(), "completed" | "failed" | "cancelled")
    }
}

/// A job to queue.
#[derive(Debug, Clone, Default)]
pub struct NewJobRow {
    pub kind: String,
    pub lane: String,
    /// While a job with this key is unfinished, queuing another answers that one.
    pub dedupe_key: Option<String>,
    pub payload_json: Option<String>,
    pub priority: i64,
    pub run_after: Option<String>,
    pub trigger: String,
}

/// A scheduled task as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskRow {
    pub name: String,
    pub interval_minutes: i64,
    pub enabled: bool,
    pub last_started_at: Option<String>,
    pub last_ended_at: Option<String>,
    pub last_duration_ms: Option<i64>,
    pub next_run_at: String,
}

const JOB_COLUMNS: &str = "id, kind, lane, dedupe_key, payload_json, priority, status, run_after, attempts, last_error, trigger, \
                           queued_at, started_at, ended_at, message";

fn job_row(row: &SqliteRow) -> JobRow {
    JobRow {
        id: row.get(0),
        kind: row.get(1),
        lane: row.get(2),
        dedupe_key: row.get(3),
        payload_json: row.get(4),
        priority: row.get(5),
        status: row.get(6),
        run_after: row.get(7),
        attempts: row.get(8),
        last_error: row.get(9),
        trigger: row.get(10),
        queued_at: row.get(11),
        started_at: row.get(12),
        ended_at: row.get(13),
        message: row.get(14),
    }
}

fn task_row(row: &SqliteRow) -> TaskRow {
    TaskRow {
        name: row.get(0),
        interval_minutes: row.get(1),
        enabled: row.get(2),
        last_started_at: row.get(3),
        last_ended_at: row.get(4),
        last_duration_ms: row.get(5),
        next_run_at: row.get(6),
    }
}

const TASK_COLUMNS: &str = "name, interval_minutes, enabled, last_started_at, last_ended_at, last_duration_ms, next_run_at";

impl Store {
    /// Queues a job. Answers the job and whether it was an unfinished job with the same dedupe key instead.
    ///
    /// One statement, not a read and then a write in a transaction: in WAL mode a transaction that read first cannot
    /// write after another connection committed (SQLITE_BUSY_SNAPSHOT), which the busy timeout does not cover.
    pub async fn enqueue_job(&self, job: &NewJobRow) -> Result<(JobRow, bool)> {
        loop {
            let inserted = sqlx::query(&format!(
                "INSERT INTO job (kind, lane, dedupe_key, payload_json, priority, status, run_after, attempts, trigger, queued_at)
                 VALUES (?, ?, ?, ?, ?, 'queued', ?, 0, ?, ?) ON CONFLICT (dedupe_key) DO NOTHING RETURNING {JOB_COLUMNS}"
            ))
            .bind(&job.kind)
            .bind(&job.lane)
            .bind(&job.dedupe_key)
            .bind(&job.payload_json)
            .bind(job.priority)
            .bind(&job.run_after)
            .bind(&job.trigger)
            .bind(now())
            .fetch_optional(self.pool())
            .await?;
            if let Some(row) = inserted {
                return Ok((job_row(&row), false));
            }
            let existing = sqlx::query(&format!("SELECT {JOB_COLUMNS} FROM job WHERE dedupe_key = ?"))
                .bind(&job.dedupe_key)
                .fetch_optional(self.pool())
                .await?;
            // When the other job finished in between, its key is free again: try once more.
            if let Some(existing) = existing {
                return Ok((job_row(&existing), true));
            }
        }
    }

    /// Takes the next due job of a lane (highest priority, then oldest) and marks it running. Its dedupe key is
    /// freed: work asked for while a job runs may need what changed since it started, so it queues anew.
    pub async fn claim_job(&self, lane: &str) -> Result<Option<JobRow>> {
        let at = now();
        let row = sqlx::query(&format!(
            "UPDATE job SET status = 'running', started_at = ?, attempts = attempts + 1, held_key = dedupe_key, dedupe_key = NULL
             WHERE id = (SELECT id FROM job WHERE lane = ? AND status = 'queued' AND (run_after IS NULL OR run_after <= ?)
                         ORDER BY priority DESC, id LIMIT 1)
             RETURNING {JOB_COLUMNS}"
        ))
        .bind(&at)
        .bind(lane)
        .bind(&at)
        .fetch_optional(self.pool())
        .await?;
        Ok(row.as_ref().map(job_row))
    }

    /// When the next queued job of a lane is due, if any is waiting (`None` with jobs due now means "now").
    pub async fn next_job_due(&self, lane: &str) -> Result<Option<String>> {
        Ok(sqlx::query_scalar("SELECT MIN(COALESCE(run_after, '')) FROM job WHERE lane = ? AND status = 'queued'")
            .bind(lane)
            .fetch_one(self.pool())
            .await?)
    }

    /// Ends a job: `completed`, `failed` or `cancelled`. Its dedupe key is freed.
    pub async fn finish_job(&self, id: i64, status: &str, message: Option<&str>) -> Result<Option<JobRow>> {
        let row = sqlx::query(&format!(
            "UPDATE job SET status = ?, ended_at = ?, message = ?, dedupe_key = NULL, held_key = NULL,
               last_error = CASE WHEN ? = 'failed' THEN ? ELSE last_error END
             WHERE id = ? RETURNING {JOB_COLUMNS}"
        ))
        .bind(status)
        .bind(now())
        .bind(message)
        .bind(status)
        .bind(message)
        .bind(id)
        .fetch_optional(self.pool())
        .await?;
        Ok(row.as_ref().map(job_row))
    }

    /// Puts a job that failed for now back in the queue, to run after `run_after`.
    pub async fn retry_job(&self, id: i64, error: &str, run_after: &str) -> Result<Option<JobRow>> {
        let row = sqlx::query(&format!(
            "UPDATE job SET status = 'queued', last_error = ?, run_after = ?, message = ?,
               dedupe_key = CASE WHEN EXISTS (SELECT 1 FROM job AS other WHERE other.dedupe_key = job.held_key) THEN NULL ELSE held_key END,
               held_key = NULL
             WHERE id = ? RETURNING {JOB_COLUMNS}"
        ))
        .bind(error)
        .bind(run_after)
        .bind(format!("Will retry: {error}"))
        .bind(id)
        .fetch_optional(self.pool())
        .await?;
        Ok(row.as_ref().map(job_row))
    }

    /// Cancels a queued job; `None` when it is not queued.
    pub async fn cancel_job(&self, id: i64) -> Result<Option<JobRow>> {
        let row = sqlx::query(&format!(
            "UPDATE job SET status = 'cancelled', ended_at = ?, dedupe_key = NULL, message = 'Cancelled'
             WHERE id = ? AND status = 'queued' RETURNING {JOB_COLUMNS}"
        ))
        .bind(now())
        .bind(id)
        .fetch_optional(self.pool())
        .await?;
        Ok(row.as_ref().map(job_row))
    }

    /// After a restart: jobs left running were cut off, so they go back in the queue. Answers how many.
    pub async fn requeue_running_jobs(&self) -> Result<u64> {
        let done = sqlx::query(
            "UPDATE job SET status = 'queued', message = 'Interrupted by a restart',
               dedupe_key = CASE WHEN EXISTS (SELECT 1 FROM job AS other WHERE other.dedupe_key = job.held_key) THEN NULL ELSE held_key END,
               held_key = NULL
             WHERE status = 'running'",
        )
        .execute(self.pool())
        .await?;
        Ok(done.rows_affected())
    }

    pub async fn job(&self, id: i64) -> Result<Option<JobRow>> {
        let row = sqlx::query(&format!("SELECT {JOB_COLUMNS} FROM job WHERE id = ?")).bind(id).fetch_optional(self.pool()).await?;
        Ok(row.as_ref().map(job_row))
    }

    /// Every unfinished job and the most recent finished ones, oldest first.
    pub async fn recent_jobs(&self, finished: i64) -> Result<Vec<JobRow>> {
        let rows = sqlx::query(&format!(
            "SELECT {JOB_COLUMNS} FROM job WHERE status IN ('queued', 'running')
             UNION ALL SELECT * FROM (SELECT {JOB_COLUMNS} FROM job WHERE status NOT IN ('queued', 'running') ORDER BY id DESC LIMIT ?)
             ORDER BY id"
        ))
        .bind(finished)
        .fetch_all(self.pool())
        .await?;
        Ok(rows.iter().map(job_row).collect())
    }

    /// Deletes jobs that ended before `before`. Answers how many.
    pub async fn prune_jobs(&self, before: &str) -> Result<u64> {
        Ok(sqlx::query("DELETE FROM job WHERE ended_at IS NOT NULL AND ended_at < ?")
            .bind(before)
            .execute(self.pool())
            .await?
            .rows_affected())
    }

    /// Deletes history older than `before`. Answers how many rows.
    pub async fn prune_history(&self, before: &str) -> Result<u64> {
        Ok(sqlx::query("DELETE FROM history WHERE at < ?").bind(before).execute(self.pool()).await?.rows_affected())
    }

    /// Adds a scheduled task unless it exists (a stored task keeps its interval and next run).
    pub async fn ensure_task(&self, name: &str, interval_minutes: i64, next_run_at: &str) -> Result<()> {
        sqlx::query("INSERT INTO scheduled_task (name, interval_minutes, next_run_at) VALUES (?, ?, ?) ON CONFLICT (name) DO NOTHING")
            .bind(name)
            .bind(interval_minutes)
            .bind(next_run_at)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    pub async fn tasks(&self) -> Result<Vec<TaskRow>> {
        let rows = sqlx::query(&format!("SELECT {TASK_COLUMNS} FROM scheduled_task ORDER BY name")).fetch_all(self.pool()).await?;
        Ok(rows.iter().map(task_row).collect())
    }

    pub async fn task(&self, name: &str) -> Result<Option<TaskRow>> {
        let row = sqlx::query(&format!("SELECT {TASK_COLUMNS} FROM scheduled_task WHERE name = ?"))
            .bind(name)
            .fetch_optional(self.pool())
            .await?;
        Ok(row.as_ref().map(task_row))
    }

    /// Enabled tasks due at `at`.
    pub async fn due_tasks(&self, at: &str) -> Result<Vec<TaskRow>> {
        let rows =
            sqlx::query(&format!("SELECT {TASK_COLUMNS} FROM scheduled_task WHERE enabled = 1 AND next_run_at <= ? ORDER BY next_run_at"))
                .bind(at)
                .fetch_all(self.pool())
                .await?;
        Ok(rows.iter().map(task_row).collect())
    }

    /// The earliest next run of an enabled task.
    pub async fn next_task_due(&self) -> Result<Option<String>> {
        Ok(sqlx::query_scalar("SELECT MIN(next_run_at) FROM scheduled_task WHERE enabled = 1").fetch_one(self.pool()).await?)
    }

    pub async fn set_task_next_run(&self, name: &str, next_run_at: &str) -> Result<()> {
        sqlx::query("UPDATE scheduled_task SET next_run_at = ? WHERE name = ?").bind(next_run_at).bind(name).execute(self.pool()).await?;
        Ok(())
    }

    pub async fn task_started(&self, name: &str, at: &str) -> Result<()> {
        sqlx::query("UPDATE scheduled_task SET last_started_at = ? WHERE name = ?").bind(at).bind(name).execute(self.pool()).await?;
        Ok(())
    }

    pub async fn task_ended(&self, name: &str, at: &str, duration_ms: i64) -> Result<()> {
        sqlx::query("UPDATE scheduled_task SET last_ended_at = ?, last_duration_ms = ? WHERE name = ?")
            .bind(at)
            .bind(duration_ms)
            .bind(name)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// Changes a task's interval and whether it runs; `false` when there is no such task.
    pub async fn edit_task(&self, name: &str, interval_minutes: i64, enabled: bool, next_run_at: &str) -> Result<bool> {
        let done = sqlx::query("UPDATE scheduled_task SET interval_minutes = ?, enabled = ?, next_run_at = ? WHERE name = ?")
            .bind(interval_minutes)
            .bind(enabled)
            .bind(next_run_at)
            .bind(name)
            .execute(self.pool())
            .await?;
        Ok(done.rows_affected() > 0)
    }

    /// Marks a job finished inside a backup copy: the backup job itself is running while the copy is made, and a
    /// restore would otherwise find it cut off and run it again.
    pub async fn finish_job_in_copy(path: &std::path::Path, id: i64, message: &str) -> Result<()> {
        let options = sqlx::sqlite::SqliteConnectOptions::new().filename(path);
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect_with(options).await?;
        sqlx::query("UPDATE job SET status = 'completed', ended_at = ?, message = ?, dedupe_key = NULL, held_key = NULL WHERE id = ?")
            .bind(now())
            .bind(message)
            .bind(id)
            .execute(&pool)
            .await?;
        pool.close().await;
        Ok(())
    }

    /// Copies the database into `path` (SQLite's `VACUUM INTO`), consistent even while Sonoko writes.
    pub async fn backup_to(&self, path: &std::path::Path) -> Result<()> {
        // On an in-memory database (tests) SQLite writes the copy into memory too, so only a file database makes a file.
        sqlx::query("VACUUM INTO ?").bind(path.display().to_string()).execute(self.pool()).await?;
        Ok(())
    }
}

/// Parses a time in the database's format.
pub fn parse_time(text: &str) -> Option<time::OffsetDateTime> {
    time::OffsetDateTime::parse(text, &time::format_description::well_known::Rfc3339).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(kind: &str, key: Option<&str>) -> NewJobRow {
        NewJobRow {
            kind: kind.into(),
            lane: "engine".into(),
            dedupe_key: key.map(str::to_string),
            trigger: "manual".into(),
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn jobs_dedupe_claim_retry_and_finish() {
        let store = Store::open_in_memory().await.unwrap();
        let (first, deduped) = store.enqueue_job(&job("A", Some("a"))).await.unwrap();
        assert!(!deduped);
        let (again, deduped) = store.enqueue_job(&job("A", Some("a"))).await.unwrap();
        assert!(deduped);
        assert_eq!(again.id, first.id);
        let mut urgent = job("B", None);
        urgent.priority = 5;
        let (urgent, _) = store.enqueue_job(&urgent).await.unwrap();

        // Priority first.
        let claimed = store.claim_job("engine").await.unwrap().unwrap();
        assert_eq!((claimed.id, claimed.status.as_str(), claimed.attempts), (urgent.id, "running", 1));
        assert!(store.claim_job("other").await.unwrap().is_none());

        // A retry waits until it is due, and takes its key back.
        let mut keyed = job("K", Some("k"));
        keyed.lane = "keyed".into();
        let (keyed, _) = store.enqueue_job(&keyed).await.unwrap();
        store.claim_job("keyed").await.unwrap().unwrap();
        let (again_while_running, deduped) = store.enqueue_job(&NewJobRow { lane: "keyed".into(), ..job("K", Some("k")) }).await.unwrap();
        assert!(!deduped, "work asked for while the job runs queues anew");
        store.cancel_job(again_while_running.id).await.unwrap();
        let retried = store
            .retry_job(keyed.id, "down", &crate::format_time(time::OffsetDateTime::now_utc() + time::Duration::hours(1)))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(retried.dedupe_key.as_deref(), Some("k"));
        assert!(
            store.enqueue_job(&NewJobRow { lane: "keyed".into(), ..job("K", Some("k")) }).await.unwrap().1,
            "the waiting retry dedupes"
        );
        store.cancel_job(keyed.id).await.unwrap();

        let later = crate::format_time(time::OffsetDateTime::now_utc() + time::Duration::hours(1));
        store.retry_job(urgent.id, "busy", &later).await.unwrap();
        let next = store.claim_job("engine").await.unwrap().unwrap();
        assert_eq!(next.id, first.id);
        assert!(store.claim_job("engine").await.unwrap().is_none());
        assert_eq!(store.next_job_due("engine").await.unwrap().as_deref(), Some(later.as_str()));

        // Running freed the key.
        let done = store.finish_job(first.id, "completed", Some("ok")).await.unwrap().unwrap();
        assert!(done.is_finished() && done.dedupe_key.is_none() && done.ended_at.is_some());
        assert!(!store.enqueue_job(&job("A", Some("a"))).await.unwrap().1);

        // A restart puts running jobs back.
        store.claim_job("engine").await.unwrap().unwrap();
        assert_eq!(store.requeue_running_jobs().await.unwrap(), 1);
        assert_eq!(store.recent_jobs(10).await.unwrap().len(), 5);
        let cancelled = store.cancel_job(urgent.id).await.unwrap().unwrap();
        assert_eq!(cancelled.status, "cancelled");
        assert_eq!(store.prune_jobs("9999").await.unwrap(), 4);
    }

    #[tokio::test]
    async fn tasks_keep_their_schedule() {
        let store = Store::open_in_memory().await.unwrap();
        store.ensure_task("Housekeeping", 1440, "2026-01-01T00:00:00.000000Z").await.unwrap();
        store.ensure_task("Housekeeping", 60, "2030-01-01T00:00:00.000000Z").await.unwrap();
        let task = store.task("Housekeeping").await.unwrap().unwrap();
        assert_eq!((task.interval_minutes, task.next_run_at.as_str()), (1440, "2026-01-01T00:00:00.000000Z"));
        assert_eq!(store.due_tasks(&now()).await.unwrap().len(), 1);
        store.set_task_next_run("Housekeeping", "2999-01-01T00:00:00.000000Z").await.unwrap();
        assert!(store.due_tasks(&now()).await.unwrap().is_empty());
        assert!(store.edit_task("Housekeeping", 720, false, "2026-01-01T00:00:00.000000Z").await.unwrap());
        assert!(store.due_tasks(&now()).await.unwrap().is_empty());
        assert_eq!(store.next_task_due().await.unwrap(), None);
        assert!(parse_time("2026-12-17T00:00:00.000000Z").is_some());
    }
}

#[cfg(test)]
mod backup_tests {
    use super::*;

    #[tokio::test]
    async fn backs_up_into_a_file() {
        let source = std::env::temp_dir().join(format!("sonoko-backup-source-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&source);
        let store = Store::open(&source).await.unwrap();
        let path = std::env::temp_dir().join(format!("sonoko-backup-test-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        store.backup_to(&path).await.unwrap();
        assert!(path.exists(), "no file at {}", path.display());
        std::fs::remove_file(&path).unwrap();
    }
}
