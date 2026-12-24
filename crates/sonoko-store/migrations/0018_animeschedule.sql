-- Which AnimeSchedule.net anime (by its route, the slug of its page) each AniDB anime is, learned from AnimeSchedule's
-- season lists and lookups. route NULL: AnimeSchedule was asked and has no anime for that AniDB ID (asked again later).
CREATE TABLE animeschedule_link (
  aid INTEGER PRIMARY KEY,
  route TEXT,
  checked_at TEXT NOT NULL
);
CREATE INDEX animeschedule_link_route ON animeschedule_link (route);
