-- Profiles and custom formats (M2), kept as Sonarr-shaped JSON (sonoko-decision's types) so Sonarr and TRaSH exports
-- round-trip. Names that must be unique are copied into `name`. Quality definitions keep only what the user changed
-- from the built-in ladder (title and sizes, MB per minute).

CREATE TABLE quality_profile (id INTEGER PRIMARY KEY, name TEXT UNIQUE COLLATE NOCASE, body_json TEXT NOT NULL);
CREATE TABLE custom_format (id INTEGER PRIMARY KEY, name TEXT UNIQUE COLLATE NOCASE, body_json TEXT NOT NULL);
CREATE TABLE release_profile (id INTEGER PRIMARY KEY, name TEXT UNIQUE COLLATE NOCASE, body_json TEXT NOT NULL);
CREATE TABLE delay_profile (id INTEGER PRIMARY KEY, name TEXT UNIQUE COLLATE NOCASE, body_json TEXT NOT NULL);

CREATE TABLE quality_definition (
  quality_id INTEGER PRIMARY KEY,
  title TEXT NOT NULL,
  min_size REAL,
  max_size REAL,
  preferred_size REAL
);
