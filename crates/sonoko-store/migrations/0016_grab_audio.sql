-- Layer three of the audio rule: what Shoko's media info said about a grabbed file's audio tracks once it was
-- verified. audio_check: ok | wrong | unknown (no media info yet); NULL before the check ran.
ALTER TABLE grab ADD COLUMN audio_check TEXT;
ALTER TABLE grab ADD COLUMN audio_tracks_json TEXT;
