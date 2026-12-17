-- Connect: outbound notifications (bible, "Notifications"). Webhook or Discord, for five events.
CREATE TABLE notification (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL UNIQUE COLLATE NOCASE,
  implementation TEXT NOT NULL,         -- Webhook | Discord
  on_grab INTEGER NOT NULL DEFAULT 0,
  on_verified INTEGER NOT NULL DEFAULT 0,
  on_unrecognized INTEGER NOT NULL DEFAULT 0,
  on_download_failure INTEGER NOT NULL DEFAULT 0,
  on_health_issue INTEGER NOT NULL DEFAULT 0,
  include_health_warnings INTEGER NOT NULL DEFAULT 0,
  settings_json TEXT NOT NULL,          -- its fields, without secrets
  secrets_enc TEXT,                     -- its secret fields, a sealed JSON object
  tags_json TEXT NOT NULL DEFAULT '[]', -- when set, only franchises with one of these tags
  created_at TEXT NOT NULL
);
