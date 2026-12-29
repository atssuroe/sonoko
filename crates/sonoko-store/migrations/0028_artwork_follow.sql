-- Following a MediUX set (docs/artwork.md, phase 5): its new pictures, and its pictures for what is new in Jellyfin, are
-- added to what was applied with it.
ALTER TABLE artwork_batch ADD COLUMN follow INTEGER NOT NULL DEFAULT 0;
-- The places left unticked when it was applied, as ["entry kind:entry id:slot", ...]: never filled by following.
ALTER TABLE artwork_batch ADD COLUMN declined_json TEXT NOT NULL DEFAULT '[]';
-- The site's ID of a set's picture, to tell a replaced one.
ALTER TABLE artwork_change ADD COLUMN remote_id TEXT;
