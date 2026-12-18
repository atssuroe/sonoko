-- Indexes a real library needed (hundreds of anime, tens of thousands of episodes and files).

-- An anime's episodes: franchise views and statistics join on it, and deleting an anime cascades through it.
CREATE INDEX anidb_episode_aid ON anidb_episode (aid);
-- Whether an anime has any file.
CREATE INDEX local_file_episode_aid ON local_file_episode (aid);
