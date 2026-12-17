-- The account that signs in to the web UI (bible, "Security": forms login, bcrypt). One account, as in Sonarr.
CREATE TABLE app_user (
  id INTEGER PRIMARY KEY,
  username TEXT NOT NULL UNIQUE COLLATE NOCASE,
  password_hash TEXT NOT NULL,          -- bcrypt
  created_at TEXT NOT NULL,
  changed_at TEXT NOT NULL
);
