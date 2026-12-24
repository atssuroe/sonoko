-- Torrent RSS feeds (Settings > Indexers > Torrent RSS Feeds), read by RSS sync beside Prowlarr's indexers.
-- url_enc: the feed's address, sealed (a private tracker's feed address carries a passkey).
-- seed_ratio, seed_time (minutes): seeding limits for torrents grabbed from the feed; NULL uses the download client's.
CREATE TABLE torrent_feed (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  url_enc TEXT NOT NULL,
  enable INTEGER NOT NULL DEFAULT 1,
  priority INTEGER NOT NULL DEFAULT 25,
  seed_ratio REAL,
  seed_time INTEGER,
  last_checked_at TEXT,
  last_count INTEGER,
  last_error TEXT
);
