-- The size of each file a hand-off placed, in the order of placed_paths_json. Verification finds a placed file that
-- Shoko has already moved out of the drop source by its size, so every file of a batch can be followed, not only one.
ALTER TABLE grab ADD COLUMN placed_sizes_json TEXT NOT NULL DEFAULT '[]';
