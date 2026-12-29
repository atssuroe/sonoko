-- The TMDB season an anime is, set by hand where most of its episodes point to another (docs/artwork.md, phase 4).
CREATE TABLE anime_tmdb_season (
  aid INTEGER PRIMARY KEY,
  tmdb_show_id INTEGER NOT NULL,
  season_number INTEGER NOT NULL
);
