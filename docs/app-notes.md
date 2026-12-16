# App notes: where the Rust app differs from the bible

The bible's Shoko section was checked against the Shoko Server v6.0.1 source (tag `v6.0.1`, commit `fc4bbfa`)
while building M0. These are the differences, and why.

## Shoko API

| Bible | Built | Why |
| --- | --- | --- |
| Sign in with `POST /api/auth {user, pass, device}` | `POST /api/v3/Auth/SignIn {User, Password, Device}`, or a pasted API key | The v3 route returns the token with its metadata; the legacy route still exists but is not used. On a 401 a signed-in token is renewed once; a pasted key is not. |
| `GET /api/v3/AniDB/BanStatus` for the health page | `GET /api/v3/Suspension`, providers named `AniDB …` | Shoko 6 reports pauses through its suspension service (HTTP, UDP and MyList separately, with reasons and resume times). The `suspension` hub feed keeps it live. |
| `inCollection=true` | `inCollection=True` | The parameter is an IncludeOnlyFilter (`True` = everything cached, `Only` = owned, `False` = not owned). |
| Mirror step 4: `GET /api/v3/Series` → `shoko_link` | Dropped | Every AniDB anime already carries `ShokoID`, stored as `anidb_anime.shoko_series_id`. |
| Delta sweep: `GET /api/v3/File` by update time after a reconnect | A full files re-sync (files and managed folders) after each reconnect | Shoko's file list cannot be sorted or filtered by update time. A full re-sync of everything still runs every 24 h (from the last one, not at 04:00; scheduling comes with the job table). |
| `?apikey=` on the SignalR URL, negotiate first | Straight WebSocket to `/signalr/aggregate?feeds=…&apikey=…` (SignalR "skip negotiation") | ASP.NET Core accepts it for the WebSocket transport, so no negotiate round trip and no long-polling fallback. A ping goes out every 15 s (Shoko drops clients silent for 60 s). |
| Feeds `file,release,metadata` | Also `managedfolder` and `suspension` | Folder changes and AniDB pauses arrive live instead of on the next poll. |
| Per-anime episodes from `/Series/AniDB/{aid}/Episode` | Same route with `includeMissing`, `includeUnaired`, `includeHidden` and `includeWatched` all `True` | The route hides missing, unaired and hidden episodes unless asked. |

Shoko sends every event's payload as a reference only: Sonoko re-reads the anime or file from Shoko each time, so
duplicate, late or reordered events are harmless.

## Schema

- **Times** are UTC text in one fixed format (`2026-12-16T09:30:00.000000Z`) so they sort as text, which the
  stale-row sweep relies on.
- **Partial dates** are stored as Shoko writes them (`2026`, `2026-10`, `2026-10-05`), not as `2026-10-??`.
- `anidb_anime.eps_special` is counted from the mirrored episodes (Shoko gives only the regular count).
- `anidb_episode.length_min` stays NULL: Shoko's API does not expose episode lengths. `shoko_episode_id` is learned
  from file cross-references.
- `anidb_title.kind` and `anidb_relation.type` use snake case (`title_card`, `parent_story`, `character`), the same
  names as the companion plugin.
- `anidb_relation.related_aid` has no foreign key: a relation may point at an anime Shoko has not cached yet.
  Relations and episodes *from* an anime the mirror does not hold are skipped (Shoko lists the reverse of every
  relation, including from uncached anime); they arrive with that anime's `series.added` event.
- `local_file` keeps one row per location, as in the bible, plus `managed_folder_id` and `relative_path`.
- `local_file_episode` is keyed by Shoko's file ID (`shoko_file_id`, not `local_file.id`), because every location
  of a file holds the same episodes. It also stores `aid`.
- Library tables have no foreign keys into the mirror, so rebuilding the mirror can never delete a franchise.
- Queries are checked at run time by the store's tests, not at compile time: sqlx's compile-time checks need a
  live database or a committed `.sqlx` cache in every build. Revisit when the query count grows.

## Configuration

- The Shoko connection (`shoko.url`, `shoko.api_key` or `shoko.username`/`password`) lives in `config.yaml` (mode
  0600) and `SONOKO_SHOKO_*` variables until the settings pages exist (M2). Then it moves into the database,
  encrypted with `SONOKO_SECRET_KEY`.
- `/ping` is open for container health checks. Every `/api` route needs the API key (`X-Api-Key` header or `apikey`
  query parameter).
