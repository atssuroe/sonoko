-- When each episode is out, by audience: the English dub, or the subbed (Japanese) release (docs/app-notes.md,
-- "Release times"). Kept, so RSS sync and Activity > Timings need no calendar service to answer.
CREATE TABLE episode_release (
  eid INTEGER NOT NULL,
  kind TEXT NOT NULL,                  -- dub | sub
  released_at TEXT NOT NULL,
  source TEXT NOT NULL,                -- shoko | animeschedule
  updated_at TEXT NOT NULL,
  PRIMARY KEY (eid, kind)
);
CREATE INDEX episode_release_at ON episode_release (released_at);

-- When the grabbed release was published, as its indexer said, and when its download finished.
ALTER TABLE grab ADD COLUMN published_at TEXT;
ALTER TABLE grab ADD COLUMN finished_at TEXT;
-- Move and keep seeding: qBittorrent seeds the library's own file, so the torrent goes before the file does.
ALTER TABLE grab ADD COLUMN seeds_in_place BOOLEAN NOT NULL DEFAULT 0;
