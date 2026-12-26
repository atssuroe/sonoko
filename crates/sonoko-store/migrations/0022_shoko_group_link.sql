-- Which Shoko group Sonoko keeps each franchise's series in, when Shoko group sync is on (Settings > Shoko).
CREATE TABLE shoko_group_link (
  franchise_id INTEGER PRIMARY KEY REFERENCES franchise (id) ON DELETE CASCADE,
  shoko_group_id INTEGER NOT NULL,
  synced_at TEXT NOT NULL
);

-- With "franchises place new series, then Shoko groups win", the top-level Shoko group each franchise anime's series
-- was in after the last sync: a series found elsewhere later was moved in Shoko, and its franchise follows. The series ID
-- tells a move from another Shoko (a fresh install numbers its series and groups anew).
CREATE TABLE shoko_series_placement (
  aid INTEGER PRIMARY KEY,
  shoko_series_id INTEGER NOT NULL,
  shoko_group_id INTEGER NOT NULL,
  placed_at TEXT NOT NULL
);
