-- Pictures of an item's own (docs/artwork.md, phase 3): kept by Sonoko alone, for an item that shares its Shoko entry with
-- others, and put back when Jellyfin loses them. The table is made anew because a change went with its franchise, and
-- joining two franchises deletes one: now it follows its anime. Nothing refers to the table.
CREATE TABLE artwork_change_new (
  id INTEGER PRIMARY KEY,
  at TEXT NOT NULL,
  -- Where it was made. The franchise it belongs to is the one holding `aid`, when there is one.
  franchise_id INTEGER REFERENCES franchise (id) ON DELETE SET NULL,
  aid INTEGER,
  -- 0: the entry's, kept by Shoko as its preferred image. 1: some items' own, kept here only; `target` then says which
  -- items: {show|season|specials|movie|collection}:{the entry's key as below}, never a Jellyfin ID.
  own INTEGER NOT NULL DEFAULT 0,
  -- Chosen for a show or collection of several anime, so it stays with that when another anime comes to lead it.
  wide INTEGER NOT NULL DEFAULT 0,
  target TEXT NOT NULL,
  slot TEXT NOT NULL,
  entry_kind TEXT NOT NULL,
  entry_id TEXT NOT NULL,
  -- Empty for an upload that never went to Shoko (own = 1).
  uid TEXT NOT NULL,
  source TEXT NOT NULL,
  content_type TEXT NOT NULL,
  -- An upload's bytes, and those of every picture of an item's own: it is put back from here.
  data BLOB,
  previous_uid TEXT,
  previous_link_json TEXT,
  items_json TEXT NOT NULL,
  state TEXT NOT NULL CHECK (state IN ('pending', 'applied', 'undone'))
);
INSERT INTO artwork_change_new (id, at, franchise_id, aid, target, slot, entry_kind, entry_id, uid, source, content_type, data,
                                previous_uid, previous_link_json, items_json, state)
  SELECT id, at, franchise_id, CASE WHEN target LIKE 'anidb:%' THEN CAST(substr(target, 7) AS INTEGER) END, target, slot,
         entry_kind, entry_id, uid, source, content_type, data, previous_uid, previous_link_json, items_json, state
  FROM artwork_change;
DROP TABLE artwork_change;
ALTER TABLE artwork_change_new RENAME TO artwork_change;
CREATE INDEX artwork_change_target ON artwork_change (target, slot);
CREATE INDEX artwork_change_franchise ON artwork_change (franchise_id);
CREATE INDEX artwork_change_aid ON artwork_change (aid);

-- The Jellyfin items a picture of their own was put on. Jellyfin's image tag tells whether it is still there.
CREATE TABLE artwork_put (
  change_id INTEGER NOT NULL REFERENCES artwork_change (id) ON DELETE CASCADE,
  jellyfin_id TEXT NOT NULL,
  tag TEXT,
  -- When it was last found replaced on this item. Twice within a day, and Sonoko leaves it.
  lost_at TEXT,
  PRIMARY KEY (change_id, jellyfin_id)
);
