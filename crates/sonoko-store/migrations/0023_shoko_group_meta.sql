-- A franchise's Shoko group as Shoko had it (Shoko group sync, when groups lead), so writing the franchise to another
-- Shoko loses nothing: the group's custom name and description, its preferred series, the user's tags, its default
-- images, and its subgroups with their own series. parent_id NULL is the franchise's top-level group; its series are
-- the franchise's anime that no subgroup holds.
CREATE TABLE shoko_group_meta (
  id INTEGER PRIMARY KEY,
  franchise_id INTEGER NOT NULL REFERENCES franchise (id) ON DELETE CASCADE,
  parent_id INTEGER REFERENCES shoko_group_meta (id) ON DELETE CASCADE,
  position INTEGER NOT NULL DEFAULT 0,
  -- NULL: Shoko's automatic name or description.
  name TEXT,
  description TEXT,
  preferred_aid INTEGER,
  user_tags_json TEXT NOT NULL DEFAULT '[]'
);
CREATE INDEX shoko_group_meta_franchise ON shoko_group_meta (franchise_id);

-- The anime whose series sit directly in a subgroup.
CREATE TABLE shoko_group_member (
  meta_id INTEGER NOT NULL REFERENCES shoko_group_meta (id) ON DELETE CASCADE,
  aid INTEGER NOT NULL,
  PRIMARY KEY (meta_id, aid)
);

-- A group's default image of a type. uid is Shoko's image ID, made from the image's source and resource ID, so it is
-- the same in any Shoko that has the image. An image a user uploaded is only in the Shoko it was uploaded to, so its
-- bytes are kept here (and so in Sonoko's backups) to upload again.
CREATE TABLE shoko_group_image (
  meta_id INTEGER NOT NULL REFERENCES shoko_group_meta (id) ON DELETE CASCADE,
  image_type TEXT NOT NULL,
  uid TEXT NOT NULL,
  source TEXT NOT NULL,
  resource_id TEXT NOT NULL,
  content_type TEXT NOT NULL DEFAULT '',
  data BLOB,
  PRIMARY KEY (meta_id, image_type)
);
