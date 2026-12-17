-- A running job sets its dedupe_key aside in held_key, so work asked for while it runs queues anew (it may need what
-- changed since the job started). A retry takes the key back unless newer work holds it, so a failing task waiting
-- to retry is not queued again each interval.
ALTER TABLE job ADD COLUMN held_key TEXT;
