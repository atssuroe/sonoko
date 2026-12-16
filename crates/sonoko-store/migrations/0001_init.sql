-- Sonoko schema v1: the three layers of the design bible's data model.
-- Shoko mirror: facts read from Shoko, never edited, rebuildable at any time.
-- Library: franchises, monitoring and overrides (filled from M1 on).
-- Operations: grabs, jobs, history and sync cursors.
-- Times are UTC text in one fixed format (see sonoko_store::now), so they sort as text.

-- ── Shoko mirror ────────────────────────────────────────────────────────────

CREATE TABLE anidb_anime (
  aid INTEGER PRIMARY KEY,
  type TEXT NOT NULL,                  -- tv_series | ova | movie | web | tv_special | music_video | other
  main_title TEXT NOT NULL,
  eps_regular INTEGER,                 -- NULL = unknown / still airing
  eps_special INTEGER,                 -- counted from the mirrored episodes
  start_date TEXT, end_date TEXT,      -- partial dates as Shoko writes them: 2026, 2026-10, 2026-10-05
  restricted BOOLEAN NOT NULL DEFAULT 0,
  description TEXT,
  poster_url TEXT,                     -- route of the poster in Shoko's image API
  shoko_series_id INTEGER,             -- NULL = cached by Shoko but not in the collection
  synced_at TEXT NOT NULL
);
CREATE INDEX anidb_anime_shoko_series ON anidb_anime (shoko_series_id);

CREATE TABLE anidb_title (
  aid INTEGER NOT NULL REFERENCES anidb_anime ON DELETE CASCADE,
  kind TEXT NOT NULL,                  -- main | official | short | synonym | title_card | kanji_reading | none
  lang TEXT NOT NULL,
  title TEXT NOT NULL,
  PRIMARY KEY (aid, kind, lang, title)
);

-- Both directions, as Shoko lists them. related_aid may name an anime Shoko has not cached yet, so it has no foreign key.
CREATE TABLE anidb_relation (
  aid INTEGER NOT NULL REFERENCES anidb_anime ON DELETE CASCADE,
  related_aid INTEGER NOT NULL,
  type TEXT NOT NULL,                  -- sequel | prequel | side_story | parent_story | summary | full_story
                                       -- | alternative_version | alternative_setting | same_setting | character | other
  synced_at TEXT NOT NULL,
  PRIMARY KEY (aid, related_aid, type)
);
CREATE INDEX anidb_relation_related ON anidb_relation (related_aid);

CREATE TABLE anidb_episode (
  eid INTEGER PRIMARY KEY,
  aid INTEGER NOT NULL REFERENCES anidb_anime ON DELETE CASCADE,
  ep_type SMALLINT NOT NULL,           -- 1 regular 2 special 3 credit 4 trailer 5 parody 6 other
  ep_number INTEGER NOT NULL,
  title_en TEXT, title_romaji TEXT, air_date TEXT,
  length_min INTEGER,                  -- Shoko's API does not expose it; stays NULL for now
  shoko_episode_id INTEGER,            -- learned from file cross-references
  synced_at TEXT NOT NULL,
  UNIQUE (aid, ep_type, ep_number)
);

CREATE TABLE anidb_group (gid INTEGER PRIMARY KEY, name TEXT, short_name TEXT);

CREATE TABLE shoko_folder (
  id INTEGER PRIMARY KEY, name TEXT, path TEXT NOT NULL,
  drop_source BOOLEAN NOT NULL DEFAULT 0, drop_destination BOOLEAN NOT NULL DEFAULT 0,
  synced_at TEXT NOT NULL
);

-- One row per Shoko file location.
CREATE TABLE local_file (
  id INTEGER PRIMARY KEY,
  shoko_file_id INTEGER NOT NULL,
  shoko_location_id INTEGER NOT NULL UNIQUE,
  managed_folder_id INTEGER,
  relative_path TEXT,
  path TEXT NOT NULL,                  -- absolute path as Shoko sees it (path maps apply later)
  size BIGINT NOT NULL,
  release_group TEXT, crc32 TEXT, version SMALLINT,
  quality TEXT, custom_format_score INTEGER,   -- filled by the parser (later milestones)
  synced_at TEXT NOT NULL
);
CREATE INDEX local_file_shoko_file ON local_file (shoko_file_id);

-- Which AniDB episodes a Shoko file holds. Keyed by Shoko's file ID: every location of a file holds the same episodes.
CREATE TABLE local_file_episode (
  shoko_file_id INTEGER NOT NULL,
  eid INTEGER NOT NULL,
  aid INTEGER NOT NULL,
  percent SMALLINT NOT NULL DEFAULT 100,
  synced_at TEXT NOT NULL,
  PRIMARY KEY (shoko_file_id, eid)
);
CREATE INDEX local_file_episode_eid ON local_file_episode (eid);

-- An episode held whole by two or more Shoko files. Computed, never stored.
CREATE VIEW v_duplicate_episode AS
  SELECT eid, COUNT(DISTINCT shoko_file_id) AS file_count
  FROM local_file_episode
  WHERE percent >= 100 AND shoko_file_id IN (SELECT shoko_file_id FROM local_file)
  GROUP BY eid
  HAVING COUNT(DISTINCT shoko_file_id) >= 2;

-- ── Library ─────────────────────────────────────────────────────────────────
-- No foreign keys into the mirror: the mirror is rebuilt from Shoko and must never take library rows with it.

CREATE TABLE franchise (
  id INTEGER PRIMARY KEY, anchor_aid INTEGER NOT NULL UNIQUE,
  title TEXT NOT NULL, title_override TEXT, sort_title TEXT,
  monitored BOOLEAN NOT NULL DEFAULT 1,
  monitor_new_entries TEXT NOT NULL DEFAULT 'all',   -- none | main_only | all
  quality_profile_id INTEGER NOT NULL,
  target_folder_id INTEGER,             -- Shoko managed folder override; NULL = default placement rules
  sort_direction TEXT,                  -- NULL = user default | newest_first | oldest_first
  policy_json TEXT,                     -- per-franchise FranchisePolicy overrides
  needs_review BOOLEAN NOT NULL DEFAULT 0, added_at TEXT NOT NULL
);

CREATE TABLE franchise_entry (
  franchise_id INTEGER NOT NULL REFERENCES franchise ON DELETE CASCADE,
  aid INTEGER NOT NULL UNIQUE,          -- an anime belongs to one franchise
  kind TEXT NOT NULL,                   -- tv | web | ova | tv_special | movie | music_video | other
  relation_badge TEXT,                  -- side_story | summary | alt_version | NULL
  visibility TEXT NOT NULL DEFAULT 'shown',  -- shown | hidden | detached
  sort_date TEXT,
  sort_order INTEGER NOT NULL,
  season_number INTEGER,
  merged_into_aid INTEGER,
  monitored BOOLEAN NOT NULL,
  PRIMARY KEY (franchise_id, aid)
);

CREATE TABLE franchise_override (
  id INTEGER PRIMARY KEY, franchise_id INTEGER, aid INTEGER, kind TEXT NOT NULL,
  payload_json TEXT NOT NULL, created_at TEXT NOT NULL, orphaned BOOLEAN NOT NULL DEFAULT 0
);

CREATE TABLE episode_state (
  eid INTEGER PRIMARY KEY,
  franchise_id INTEGER NOT NULL REFERENCES franchise ON DELETE CASCADE,
  absolute_number INTEGER,
  monitored BOOLEAN NOT NULL,
  status TEXT NOT NULL,                 -- unaired | missing | grabbed | have | ignored
  last_searched_at TEXT
);

-- ── Operations ──────────────────────────────────────────────────────────────

CREATE TABLE grab (
  id INTEGER PRIMARY KEY, franchise_id INTEGER, eids_json TEXT NOT NULL,
  release_title TEXT NOT NULL, protocol TEXT NOT NULL,          -- usenet | torrent
  prowlarr_indexer_id INTEGER, guid TEXT, info_hash TEXT, size BIGINT,
  client_id INTEGER NOT NULL, client_item_id TEXT,
  state TEXT NOT NULL,
  target_folder_id INTEGER, placed_paths_json TEXT,
  shoko_file_ids_json TEXT,
  failure_reason TEXT, grabbed_at TEXT, completed_at TEXT,
  placed_at TEXT, verified_at TEXT
);

CREATE TABLE blocklist (id INTEGER PRIMARY KEY, franchise_id INTEGER, release_title TEXT, guid TEXT,
                        info_hash TEXT, reason TEXT, added_at TEXT);

CREATE TABLE history (id INTEGER PRIMARY KEY, at TEXT NOT NULL, event TEXT NOT NULL, franchise_id INTEGER, eid INTEGER, data_json TEXT);
CREATE INDEX history_at ON history (at);

CREATE TABLE job (id INTEGER PRIMARY KEY, kind TEXT NOT NULL, dedupe_key TEXT UNIQUE, payload_json TEXT,
                  priority SMALLINT NOT NULL DEFAULT 0, status TEXT NOT NULL, run_after TEXT,
                  attempts SMALLINT NOT NULL DEFAULT 0, last_error TEXT);

CREATE TABLE sync_cursor (source TEXT PRIMARY KEY, value TEXT NOT NULL, updated_at TEXT NOT NULL);
