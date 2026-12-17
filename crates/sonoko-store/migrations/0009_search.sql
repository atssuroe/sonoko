-- M3: searching (bible, "Building anime queries" and "Map to AniDB episodes").

-- Titles indexers use for a franchise: typed in by the user, or learned from releases that matched.
CREATE TABLE search_alias (
  franchise_id INTEGER NOT NULL REFERENCES franchise ON DELETE CASCADE,
  alias TEXT NOT NULL COLLATE NOCASE,
  learned BOOLEAN NOT NULL DEFAULT 0,
  added_at TEXT NOT NULL,
  PRIMARY KEY (franchise_id, alias)
);
