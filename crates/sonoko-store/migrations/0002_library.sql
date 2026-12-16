-- M1: what the franchise engine stores besides the bible's library tables.

ALTER TABLE franchise_entry ADD COLUMN approx_date BOOLEAN NOT NULL DEFAULT 0;

-- Relations from an entry to anime outside the franchise, shown as cross-links.
CREATE TABLE franchise_link (
  franchise_id INTEGER NOT NULL REFERENCES franchise ON DELETE CASCADE,
  aid INTEGER NOT NULL,
  related_aid INTEGER NOT NULL,
  type TEXT NOT NULL,
  PRIMARY KEY (franchise_id, aid, related_aid, type)
);

-- Anime Sonoko asked Shoko to fetch, so the same anime is not asked for again within a week.
CREATE TABLE fetch_request (
  aid INTEGER PRIMARY KEY,
  requested_at TEXT NOT NULL,
  via TEXT NOT NULL                    -- plugin | refresh
);

CREATE INDEX franchise_override_franchise ON franchise_override (franchise_id);
CREATE INDEX episode_state_franchise ON episode_state (franchise_id);
