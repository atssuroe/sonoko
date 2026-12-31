-- The Franchise Audit: anime the user keeps in a franchise although AniDB's relations have them elsewhere. Once an anime
-- is in another franchise, it is listed again.
CREATE TABLE franchise_audit_kept (
  aid INTEGER PRIMARY KEY,
  franchise_id INTEGER NOT NULL REFERENCES franchise ON DELETE CASCADE,
  kept_at TEXT NOT NULL
);
