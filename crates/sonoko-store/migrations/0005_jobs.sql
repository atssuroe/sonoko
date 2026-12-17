-- The job table's runner (M2, bible "Jobs, scheduling and events"): each job runs in a worker lane, and keeps when
-- it was queued, started and ended and what it reported. A finished job's dedupe_key is cleared, so the same work
-- can be queued again. Scheduled tasks enqueue a job named after themselves when due.

ALTER TABLE job ADD COLUMN lane TEXT NOT NULL DEFAULT 'engine';
ALTER TABLE job ADD COLUMN trigger TEXT NOT NULL DEFAULT 'manual';   -- manual | scheduled | event
ALTER TABLE job ADD COLUMN queued_at TEXT;
ALTER TABLE job ADD COLUMN started_at TEXT;
ALTER TABLE job ADD COLUMN ended_at TEXT;
ALTER TABLE job ADD COLUMN message TEXT;
-- status: queued | running | completed | failed | cancelled

CREATE INDEX job_due ON job (lane, status, run_after);
CREATE INDEX job_ended ON job (ended_at);

CREATE TABLE scheduled_task (
  name TEXT PRIMARY KEY,               -- also the kind of job it queues
  interval_minutes INTEGER NOT NULL,
  enabled INTEGER NOT NULL DEFAULT 1,
  last_started_at TEXT,
  last_ended_at TEXT,
  last_duration_ms INTEGER,
  next_run_at TEXT NOT NULL
);
