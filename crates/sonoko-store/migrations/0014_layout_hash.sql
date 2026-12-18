-- A fingerprint of what a franchise rebuild last wrote (its layout, monitoring mode and its entries' episodes), so a
-- rebuild that would write the same takes no write lock at all.
ALTER TABLE franchise ADD COLUMN layout_hash TEXT;
