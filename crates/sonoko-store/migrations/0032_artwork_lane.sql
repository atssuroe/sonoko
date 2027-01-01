-- Artwork jobs have a lane of their own, so a long fill no longer holds up the health check and the other tasks of the
-- housekeeping lane. Those already waiting move there with it.
UPDATE job SET lane = 'artwork'
  WHERE status IN ('queued', 'running')
    AND kind IN ('FillArtwork', 'CheckArtwork', 'CheckMissingArtwork', 'ApplyArtworkSet', 'UndoArtworkSet', 'FollowArtworkSets');

-- The list of chosen pictures is read for each picture that is set. The pictures themselves are in the same rows, before
-- most other columns, so reading a row means reading through its picture. These have all the list needs without them.
DROP INDEX artwork_change_target;
CREATE INDEX artwork_change_target ON artwork_change (target, slot, state);
CREATE INDEX artwork_change_listed ON artwork_change (id, state, own, at, franchise_id, aid, wide, target, slot, entry_kind, entry_id, uid,
                                                      source, content_type, previous_uid, previous_link_json, items_json, batch_id, remote_id);
