-- A finished grab taken off the queue by hand (Remove on Activity > Queue) without changing what it is: a download
-- Shoko already linked to other episodes, for example, whose files stay in Shoko.
ALTER TABLE grab ADD COLUMN dismissed INTEGER NOT NULL DEFAULT 0;
