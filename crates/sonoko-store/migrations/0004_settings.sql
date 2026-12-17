-- Settings that used to live in config.yaml or did not exist yet (M2): the connections to Shoko, Prowlarr and
-- the download clients, and path maps. Columns ending in `_enc` hold secrets sealed with SONOKO_SECRET_KEY
-- (`v1:` + base64 of nonce and AES-256-GCM ciphertext); NULL is an empty secret.

CREATE TABLE shoko_config (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  url TEXT NOT NULL,
  username TEXT NOT NULL DEFAULT '',
  password_enc TEXT,
  api_key_enc TEXT,
  device TEXT NOT NULL DEFAULT 'sonoko',
  updated_at TEXT NOT NULL
);

CREATE TABLE prowlarr_config (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  url TEXT NOT NULL,
  api_key_enc TEXT,
  updated_at TEXT NOT NULL
);

-- Sonoko's own settings for an indexer that Prowlarr manages (bible, "Indexers via Prowlarr": Connection).
CREATE TABLE indexer_setting (
  prowlarr_indexer_id INTEGER PRIMARY KEY,
  enable_rss INTEGER NOT NULL DEFAULT 1,
  enable_automatic_search INTEGER NOT NULL DEFAULT 1,
  enable_interactive_search INTEGER NOT NULL DEFAULT 1,
  extra_categories_json TEXT NOT NULL DEFAULT '[]',
  priority INTEGER NOT NULL DEFAULT 25
);

-- Prowlarr's indexers as last read (name, protocol, priority, enabled, failure back-off), for the read-only list.
CREATE TABLE prowlarr_indexer (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  protocol TEXT NOT NULL,          -- usenet | torrent
  priority INTEGER NOT NULL,
  enabled INTEGER NOT NULL,
  disabled_till TEXT,
  most_recent_failure TEXT,
  initial_failure TEXT,
  fetched_at TEXT NOT NULL
);

CREATE TABLE download_client (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL UNIQUE COLLATE NOCASE,
  implementation TEXT NOT NULL,    -- SABnzbd | QBittorrent
  enable INTEGER NOT NULL DEFAULT 1,
  priority INTEGER NOT NULL DEFAULT 1,
  remove_completed_downloads INTEGER NOT NULL DEFAULT 1,
  remove_failed_downloads INTEGER NOT NULL DEFAULT 1,
  settings_json TEXT NOT NULL,     -- the client's fields, without secrets
  secrets_enc TEXT,                -- its secret fields, a sealed JSON object
  tags_json TEXT NOT NULL DEFAULT '[]',
  created_at TEXT NOT NULL
);

-- remote_prefix (as Shoko or a client sees a path) -> local_prefix (as Sonoko sees it) (bible, "Path mapping").
CREATE TABLE path_map (
  id INTEGER PRIMARY KEY,
  service TEXT NOT NULL,           -- shoko | download_client
  download_client_id INTEGER REFERENCES download_client ON DELETE CASCADE,
  remote_prefix TEXT NOT NULL,
  local_prefix TEXT NOT NULL,
  checked_at TEXT,
  CHECK ((service = 'shoko') = (download_client_id IS NULL))
);
