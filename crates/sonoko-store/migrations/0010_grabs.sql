-- M4: what the queue shows between client polls, and what the hand-off needs (bible, "Download clients" and
-- "Hand-off to Shoko and import verification").
ALTER TABLE grab ADD COLUMN indexer TEXT;
ALTER TABLE grab ADD COLUMN quality_id INTEGER;
ALTER TABLE grab ADD COLUMN custom_format_score INTEGER NOT NULL DEFAULT 0;
ALTER TABLE grab ADD COLUMN release_group TEXT;
ALTER TABLE grab ADD COLUMN crc32 TEXT;
ALTER TABLE grab ADD COLUMN version SMALLINT NOT NULL DEFAULT 1;
ALTER TABLE grab ADD COLUMN grab_trigger TEXT NOT NULL DEFAULT 'manual';   -- manual | automatic
ALTER TABLE grab ADD COLUMN client_status TEXT;          -- the client's item status, as last polled
ALTER TABLE grab ADD COLUMN progress REAL NOT NULL DEFAULT 0;
ALTER TABLE grab ADD COLUMN size_left BIGINT;
ALTER TABLE grab ADD COLUMN eta_seconds INTEGER;
ALTER TABLE grab ADD COLUMN output_path TEXT;             -- the client's path, before path mapping
ALTER TABLE grab ADD COLUMN seeding BOOLEAN NOT NULL DEFAULT 0;
ALTER TABLE grab ADD COLUMN last_progress_at TEXT;        -- for stalled torrents
ALTER TABLE grab ADD COLUMN hashed_at TEXT;
ALTER TABLE grab ADD COLUMN client_removed BOOLEAN NOT NULL DEFAULT 0;
CREATE INDEX grab_state ON grab (state);
CREATE INDEX grab_client_item ON grab (client_id, client_item_id);
