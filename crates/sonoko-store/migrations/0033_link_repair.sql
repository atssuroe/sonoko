-- Wrong links between files and episodes, and the files set aside in the dump and duplicates folders.

-- A file is known to Shoko by its ED2K hash and size; its ID changes when it leaves and comes back. The name it was
-- released under tells the episode when Shoko has renamed it. Both fill in with the next sync.
ALTER TABLE local_file ADD COLUMN ed2k TEXT;
ALTER TABLE local_file ADD COLUMN original_filename TEXT;

-- Links the user says are right, which the detection would doubt.
CREATE TABLE link_mark (
  ed2k TEXT NOT NULL,
  size INTEGER NOT NULL,
  eid INTEGER NOT NULL,
  marked_at TEXT NOT NULL,
  PRIMARY KEY (ed2k, size)
);

-- Every change made to a link, and every file brought back into the library, written down before it is made.
CREATE TABLE link_change (
  id INTEGER PRIMARY KEY,
  kind TEXT NOT NULL,                       -- relink | restore (from the duplicates folder) | import (from the dump folder)
  state TEXT NOT NULL,                      -- started | moved | waiting | done | failed | undone
  shoko_file_id INTEGER,
  ed2k TEXT,
  size INTEGER NOT NULL,
  franchise_id INTEGER,
  aid INTEGER NOT NULL,
  eid INTEGER NOT NULL,                     -- the episode approved
  old_eids_json TEXT NOT NULL DEFAULT '[]', -- the episodes Shoko linked before
  name TEXT NOT NULL,
  source_path TEXT,                         -- where the file came from, as Sonoko sees it
  target_path TEXT,                         -- where it went, as Sonoko sees it
  shoko_path TEXT,                          -- where it went, as Shoko sees it
  folder_id INTEGER,                        -- the Shoko folder it went into
  modified_at TEXT,                         -- the file's own time when approved
  old_release_json TEXT,                    -- Shoko's release record before; NULL when it had none
  new_release_json TEXT,                    -- NULL until one was saved
  origin_json TEXT,                         -- the dump_file row it came from, for putting it back
  error TEXT,
  created_at TEXT NOT NULL,
  moved_at TEXT,
  updated_at TEXT NOT NULL
);
CREATE INDEX link_change_open ON link_change (state) WHERE state IN ('started', 'moved', 'waiting');

-- The video files in the dump and duplicates folders. A row goes when its file does.
CREATE TABLE dump_file (
  id INTEGER PRIMARY KEY,
  folder TEXT NOT NULL,                     -- dump | duplicates
  path TEXT NOT NULL UNIQUE,                -- as Sonoko sees it
  size INTEGER NOT NULL,
  modified_at TEXT NOT NULL,
  added_at TEXT NOT NULL,
  grab_id INTEGER,
  franchise_id INTEGER,
  original_path TEXT,                       -- where the library had it, as Shoko saw it
  origin_eids_json TEXT NOT NULL DEFAULT '[]', -- what it was grabbed for, or what Shoko had it linked to
  aid INTEGER,
  eid INTEGER,
  confidence TEXT,                          -- high | low | user (chosen by hand)
  reason TEXT,
  evidence_json TEXT,
  identified_at TEXT,                       -- NULL: to be identified at the next check
  checked_at TEXT,
  result TEXT,
  hold_eids_json TEXT NOT NULL DEFAULT '[]', -- episodes automatic search leaves alone while the file is here
  ignored BOOLEAN NOT NULL DEFAULT 0
);

-- An anime whose episodes change may place its files elsewhere. Choices made by hand stay.
CREATE TRIGGER dump_file_episode_added AFTER INSERT ON anidb_episode BEGIN
  UPDATE dump_file SET identified_at = NULL WHERE confidence IS NOT 'user' AND aid = NEW.aid;
END;
CREATE TRIGGER dump_file_episode_changed AFTER UPDATE ON anidb_episode
  WHEN OLD.ep_number IS NOT NEW.ep_number OR OLD.ep_type IS NOT NEW.ep_type OR OLD.aid IS NOT NEW.aid
    OR OLD.title_en IS NOT NEW.title_en OR OLD.title_romaji IS NOT NEW.title_romaji BEGIN
  UPDATE dump_file SET identified_at = NULL WHERE confidence IS NOT 'user' AND aid IN (OLD.aid, NEW.aid);
END;
CREATE TRIGGER dump_file_episode_gone AFTER DELETE ON anidb_episode BEGIN
  UPDATE dump_file SET identified_at = NULL WHERE confidence IS NOT 'user' AND aid = OLD.aid;
  UPDATE dump_file SET identified_at = NULL, aid = NULL, eid = NULL, confidence = NULL WHERE eid = OLD.eid;
END;
