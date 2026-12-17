-- Follow-ups to M4: re-search on delete, and torrent file choice.

-- Episodes whose last file went (status `have` → not `have`), for "re-search on delete". Handled rows are deleted.
CREATE TABLE episode_lost (
  eid INTEGER PRIMARY KEY,
  lost_at TEXT NOT NULL
);

-- Whether the files of a multi-file torrent were chosen (automatically or by hand).
ALTER TABLE grab ADD COLUMN files_chosen BOOLEAN NOT NULL DEFAULT 0;
