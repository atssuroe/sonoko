-- What the web UI keeps: settings sections (Sonarr's /settings/{section} resources, stored as JSON),
-- tags and saved custom filters.

CREATE TABLE setting (
  section TEXT PRIMARY KEY,            -- ui | metadata | ...
  value_json TEXT NOT NULL,
  updated_at TEXT NOT NULL
);

CREATE TABLE tag (id INTEGER PRIMARY KEY, label TEXT NOT NULL UNIQUE COLLATE NOCASE);

CREATE TABLE franchise_tag (
  franchise_id INTEGER NOT NULL REFERENCES franchise ON DELETE CASCADE,
  tag_id INTEGER NOT NULL REFERENCES tag ON DELETE CASCADE,
  PRIMARY KEY (franchise_id, tag_id)
);

CREATE TABLE custom_filter (
  id INTEGER PRIMARY KEY,
  type TEXT NOT NULL,                  -- the UI's filter key, e.g. series
  label TEXT NOT NULL,
  filters_json TEXT NOT NULL
);
