-- The audio tracks Shoko's media info lists for each Shoko file, read for files in franchises with an audio rule, so
-- Activity > Wrong Audio can list every file in the library without the wanted audio, not only Sonoko's downloads.
-- tracks_json: the languages as Sonoko reads them; kept: the user chose to keep the file anyway.
CREATE TABLE file_audio (
  shoko_file_id INTEGER PRIMARY KEY,
  tracks_json TEXT NOT NULL,
  checked_at TEXT NOT NULL,
  kept INTEGER NOT NULL DEFAULT 0
);

-- What the grab checks already read (one list per grab, for each of its files).
INSERT OR IGNORE INTO file_audio (shoko_file_id, tracks_json, checked_at)
  SELECT CAST(files.value AS INTEGER), grab.audio_tracks_json, COALESCE(grab.verified_at, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
  FROM grab, json_each(grab.shoko_file_ids_json) AS files
  WHERE grab.audio_check IN ('ok', 'wrong') AND grab.audio_tracks_json IS NOT NULL;
