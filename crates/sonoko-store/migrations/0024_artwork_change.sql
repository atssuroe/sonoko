-- Pictures chosen on the Artwork page (docs/artwork.md, phase 2). Each change of one slot of one entry, with what it
-- takes to undo it. The newest applied change of a target and slot is the choice in force. `target` survives a new
-- Shoko (anidb:{aid}, anidb-ep:{eid}, tmdb:{kind}:{id}); entry_kind and entry_id are what it was in this one.
CREATE TABLE artwork_change (
  id INTEGER PRIMARY KEY,
  at TEXT NOT NULL,
  franchise_id INTEGER NOT NULL REFERENCES franchise (id) ON DELETE CASCADE,
  target TEXT NOT NULL,
  slot TEXT NOT NULL,
  entry_kind TEXT NOT NULL,
  entry_id TEXT NOT NULL,
  -- The image's ID in Shoko, made from its source and resource ID, so the same in every Shoko that has the image.
  uid TEXT NOT NULL,
  source TEXT NOT NULL,
  content_type TEXT NOT NULL,
  -- An image the user uploaded: only here and in the Shoko it went to, so backups must carry it.
  data BLOB,
  -- How Shoko had the slot: its preferred image, and the chosen image's own link (NULL: none; undo removes it).
  previous_uid TEXT,
  previous_link_json TEXT,
  -- The Jellyfin items it went to: [{id, name, kind, before: {hash, contentType} | null}]. The files are in the config
  -- folder's artwork/ by hash.
  items_json TEXT NOT NULL,
  -- pending (cut off half-way if it stays so), applied, undone
  state TEXT NOT NULL CHECK (state IN ('pending', 'applied', 'undone'))
);
CREATE INDEX artwork_change_target ON artwork_change (target, slot);
CREATE INDEX artwork_change_franchise ON artwork_change (franchise_id);
