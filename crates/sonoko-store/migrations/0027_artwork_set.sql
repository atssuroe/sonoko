-- Whole MediUX sets (docs/artwork.md, phase 5): the pictures of one are applied, shown and undone together. A set's
-- picture that Shoko keeps has no `data`: a season's title cards would fill the database.
CREATE TABLE artwork_batch (
  id INTEGER PRIMARY KEY,
  at TEXT NOT NULL,
  -- Its name and who made it, for people.
  label TEXT NOT NULL,
  source TEXT NOT NULL,
  -- The site's kind and number of it, such as showSet and 31718.
  set_kind TEXT NOT NULL,
  set_id INTEGER NOT NULL
);
ALTER TABLE artwork_change ADD COLUMN batch_id INTEGER;
CREATE INDEX artwork_change_batch ON artwork_change (batch_id);
