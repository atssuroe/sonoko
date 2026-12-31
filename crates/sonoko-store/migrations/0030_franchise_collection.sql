-- Jellyfin collections Sonoko made for its franchises (docs/app-notes.md, "Franchise collections").
CREATE TABLE franchise_collection (
  jellyfin_id TEXT PRIMARY KEY,
  -- No reference: the collection of a franchise that is gone still has to be taken out of Jellyfin.
  franchise_id INTEGER NOT NULL,
  -- The name it was given: another one now is the user's.
  name TEXT NOT NULL,
  -- The items Sonoko put in it, by Jellyfin's IDs: only those are ever taken out.
  placed_json TEXT NOT NULL DEFAULT '[]',
  -- Per kind of picture, where it was taken from and the tag it got: another tag now is the user's picture.
  pictures_json TEXT NOT NULL DEFAULT '{}',
  made_at TEXT NOT NULL
);
