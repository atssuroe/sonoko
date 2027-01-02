# App notes: how the app works, and where it differs from the bible

For developers. [Using Sonoko](guide.md) describes the same features for users. The first sections compare the app with the
[design bible](design-bible.md); the later ones cover what the bible doesn't have. Artwork has
[a document of its own](artwork.md).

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

## Franchises

- **Seasons are entries.** In the API a franchise is a Sonarr `series` and each entry a `season`, numbered by
  position (oldest first). The main-line index, the "season" in a season-tagged release, is `mainLineSeason`.
  Entry and episode fields Sonarr lacks are added beside its own (`aid`, `kind`, `relationBadge`, `airRange`,
  `absoluteEpisodeNumber`, `status`, ...).
- **Policy.** The engine's defaults are the global policy until the settings pages exist; a franchise's
  `policy_json`, when set, replaces them for that franchise.
- **Detach** stores the relations it cuts, and those cuts apply everywhere, so the detached anime stays out of
  the franchise however it is reached. A **pin** keeps an anime in its franchise and out of every other.
- **Identity.** A franchise is found again by its `anchor_aid`. When anime of two franchises meet, the older
  franchise (lower ID) survives and takes the other's overrides; an anime that a recompute pulls in from outside the
  surviving franchise's own closure is pinned there, so it stays. An entry that leaves a franchise is deleted; if it
  has files it gets a franchise of its own with the old one's monitoring, instead of the bible's "detached" state.
- **New entries** are monitored by the franchise's "monitor new entries" mode (`all`, `main_only`, `none`);
  hidden entries never are. Existing entries keep their monitoring through recomputes.
- **Fetching missing relations** goes through the companion plugin's `fetch` route when the plugin is enabled,
  else `POST /api/v3/Series/AniDB/{aid}/Refresh` with `downloadRelations` and `createSeriesEntry` off (that needs an
  admin key). Requests are recorded in `fetch_request` and not repeated within 7 days, skipped while AniDB is
  paused, and capped at 50 per pass.
- **Recomputes** read the whole mirror's anime, relations and regular episodes each time and are serialized by
  one lock. Events are batched until the feed is quiet for 2 s.

## Web UI

- The UI is Sonarr's React front end (see `ui/UPSTREAM.md`). It is built into `ui/dist` and embedded in the
  binary; `SONOKO_UI_DIR` serves a folder instead. A binary built without `ui/dist` serves the small read-only page
  from M1 at `/`, which asks for the API key itself.
- Sonarr's current UI talks to `/api/v5`; Sonoko keeps the bible's `/api/v3`, and `fetchJson.ts` points there.
  Fields only v5 sends (`seasonTypes`, `seasonType`) are optional in the UI's types.
- **Sign-in** (the bible's forms login): one account, bcrypt-hashed in `app_user`, made on the first visit to
  `/login` ("create your account"), as Sonarr v4 asks for one. The `SonokoAuth` cookie is
  `v2.<subject>.<expires>.<mac>`, signed with a key derived from `SONOKO_SECRET_KEY` and covering the account's
  password hash, so it needs no storage, survives restarts, and a password change signs other browsers out
  (HttpOnly, SameSite=Lax, 30 days with "remember me", else up to 7). The API key can still sign a browser in ("Use
  the API key" on the sign-in page): it opens the whole API anyway, and it recovers a lost password. The cookie opens
  the pages, `initialize.json` and posters; `initialize.json` then gives the page the API key, and every `/api` call
  sends it as `X-Api-Key`. The cookie alone does not open `/api`, so the API needs no CSRF token.
- **Disabled for local addresses** (opt-in, Settings > General) skips sign-in for loopback, private and link-local
  addresses, judged by the connection's own address: `X-Forwarded-For` is not trusted, so behind a reverse proxy
  every visitor may look local. The API still needs the key.
- **The API key** can be regenerated in Settings > General (`POST /config/auth/apikey`); it is saved to
  `config.yaml`, scripts need the new one, and browsers stay signed in. `/config/auth` changes the account (the
  current password is needed) and the local-address setting.
- **Live updates** use a small SignalR hub at `/signalr/messages`, the protocol Sonarr's UI speaks, instead of the
  bible's `/api/v3/ws`. It sends `series` updates and removals from the library's change events (batched for
  300 ms), `series` `sync` when many changed at once or messages were missed, and `command` updates.
- **Commands are jobs.** `POST /command` queues a job of the command's name in the persistent `job` table
  (`sonoko-jobs`), and `/command` lists the unfinished jobs and the last 100 finished ones in Sonarr's command shape
  (`running` reads as `started`). The hub sends a `command` update at each change. `DELETE /command/{id}` cancels a
  queued one. A command Sonoko has no job for is recorded as failed. Jobs so far: `RefreshSeries`,
  `ShokoFullResync`, `Housekeeping` and `Backup`.
- **Retries.** A job's handler says whether a failure is worth retrying (Shoko unreachable) or final (no such
  franchise). Retries back off 30 s, 1 min, 2 min … up to 1 h, at most 8 attempts, as the bible says; the command
  reads `queued` with "Will retry: …" in between. A restart puts jobs that were running back in the queue.
- **Scheduled tasks** are rows in `scheduled_task`; a due task queues a job of its name (deduped, so a slow run is
  not queued twice). Running one by hand records its last run too. The bible's tasks that exist so far: Shoko full
  re-sync (24 h, first at 04:00 UTC: the service's own daily timer is gone, and the job asks the connected service
  for a full mirror so it never races the event feed), Database backup (7 days, keep 4) and Housekeeping (24 h:
  finished jobs after 7 days, history after 180). `PUT /system/task/{id}` with `{interval, enabled}` changes one
  (Sonarr has no such route; the bible says tasks are editable). Daily tasks follow the time zone in `TZ` (else the
  system's, else UTC; the zone data is built into the binary, so a minimal container needs no zoneinfo): the Shoko
  re-sync runs at 04:00 local time, also across daylight-saving changes, while its interval stays a day. Changing a
  daily task to another interval makes it run every interval from then on. `/system/status` shows the zone.
- **Qualities** keep Sonarr's 22 IDs and default sizes (MB per minute), so Sonarr profiles and exports carry
  over, but are weighted in the bible's ladder order, which puts WEB-720p and BD-720p below HDTV-1080p (Sonarr ranks
  HDTV-1080p lower). Sonarr's extra qualities slot in beside their peers (WEB 480p and BD-480p/576p around DVD, Raw-HD
  after HDTV-1080p, HDTV-2160p before WEB-2160p). The ladder lives in `sonoko-decision`; only titles and sizes are
  stored when changed.
- **Profiles and custom formats** are stored as Sonarr-shaped JSON (`sonoko-decision`'s types) and served on
  Sonarr's routes with Sonarr's validation messages. Differences: a profile's custom-format scores are filled in
  rather than refused when formats are missing or extra (an import from another instance just works); custom-format
  `fields` are accepted as Sonarr's list or as the export object, so TRaSH JSON pastes in; regexes are checked with
  `fancy-regex` (.NET-like look-around), matched ignoring case as Sonarr does.
- **Defaults on a new database:** the bible's ten custom formats (regexes written for Sonoko; "Bad Release Groups"
  is a placeholder to edit), an "Any" profile (ID 1, every franchise's default) and an "HD-1080p" profile (WEB and
  BD 1080p, upgrades on, cutoff BD-1080p). Raw/Hardsub and Bad Release Groups score -10000 in both; the rest start at
  0. Sonarr's default delay profile (no delay, usenet preferred, always last) cannot be deleted or tagged.
- **Sonoko's custom-format conditions:** "AniDB Group" (`AnidbGroupSpecification`, a list of AniDB group IDs) and
  "Known to Shoko" (`GroupCrcKnownSpecification`, no fields), as the bible's `anidb_group_in` and `group_crc_known`.
  The decision engine matches them (M3): AniDB group names and short names come from the mirrored `anidb_group`
  table, and known files from Shoko's files with a group and CRC.
- A franchise's quality profile is set with `qualityProfileId` on `PUT /series/{id}`, the series editor and
  `POST /series`. A profile that franchises use cannot be deleted, nor can the last one.
- **Prowlarr** (`/config/prowlarr`): saving refreshes the indexer list at once; the `RefreshIndexers` task re-reads
  it every 15 minutes with each indexer's back-off, and `/health` warns about indexers backing off and when none is
  enabled. `/indexer` is the read-only list, in Sonoko's own shape (not Sonarr's `IndexerResource`, which describes
  an indexer Sonarr itself manages), with the bible's local settings (RSS, automatic and interactive search, extra
  categories, a 1–50 priority tiebreak) editable through `PUT /indexer/{id}`.
- **Download clients** use Sonarr's provider shape and its field names (`host`, `port`, `useSsl`, `urlBase`,
  `apiKey`, `tvCategory`, …), so the settings page and Sonarr's own exports fit. Only SABnzbd and qBittorrent exist.
  As in Sonarr, an enabled client is tested before it is saved (version, credentials, category present) unless
  `?forceSave=true`. The category must exist in the client (Sonoko does not create it). Secret fields are sealed as
  one JSON object.
- **Path maps** (`/pathmap`, `{service: shoko | downloadClient, downloadClientId, remotePath, localPath}`) are
  checked before saving, as the bible asks: the local folder must exist; for Shoko every managed folder under the
  remote path must exist locally, with up to three of Shoko's own files in each; for a client Sonoko writes and
  deletes a probe file in the local folder (a round trip through the client itself comes with M4's hand-off).
  `?forceSave=true` saves a failing map.
- The **CheckHealth** task (15 min, and after saving a client or path map) tests every enabled client and path map
  and puts its findings on `/health`.
- **Importing from Sonarr** (`POST /config/sonarr/import` with `{url, apiKey}`, not stored), or from a Sonarr backup
  (`POST /config/sonarr/import/backup`, form field `backup`: Sonarr's backup `.zip` or its `sonarr.db`). The backup is
  read with Sonarr's table layout and storage formats (`fixtures/sonarr-v3/backup.sql`) into the API's shapes, so one
  mapping serves both; unlike the API, a backup carries the clients' secrets, so its clients arrive enabled. It copies tags (by label), quality
  definitions (titles and sizes), custom formats and quality profiles (by name, so a second run updates them;
  profiles' scores follow the formats to their new IDs), release profiles (an indexer restriction is dropped:
  indexers come from Prowlarr), delay profiles (Sonarr's default replaces Sonoko's; tagged ones are added) and
  SABnzbd and qBittorrent clients. Sonarr sends secrets as `********`, so imported clients arrive disabled until
  their key or password is entered, and each keeps Sonarr's category with a warning to give Sonoko its own. The
  answer counts what was added, updated and skipped, with warnings.
- **Job dedupe** merges only waiting work: a job sets its key aside while it runs, so a change made meanwhile is
  checked by a fresh run, and takes the key back if it goes back to the queue to retry.
- **Backups** are SQLite `VACUUM INTO` copies (`.db`, not Sonarr's `.zip`) in `Backups/scheduled` or
  `Backups/manual` under the config folder, four of each kept. `/system/backup` lists and deletes them, and
  `/backup/{kind}/{file}` downloads one with the session cookie.
- **Restoring** (System > Backup, or `POST /system/backup/restore/{id}` and `/restore/upload` with a `.db` file):
  the file must be an intact Sonoko database no newer than this build. It is staged as `sonoko.db.restore`, and the
  UI then asks for a restart (`POST /system/restart`, also in the header's menu). Sonoko stops cleanly and starts
  itself again in the same process (on Unix it re-executes, so a container's PID 1 keeps running), puts the staged
  file in place before opening the database, and keeps the one it replaced as `sonoko.db.before-restore-<time>`.
  Sonarr's Shutdown stays out: the supervisor owns stopping.
- **Posters** come from Shoko's image route for the lead anime of a franchise (and each entry's own), cached in
  `MediaCover/anime/{aid}.img` under the config folder.
- Settings sections `ui` and `metadata` are kept in the `setting` table with Sonarr's defaults; `ui` adds
  `franchiseSort` (`desc` or `asc`), the franchise page's default entry order.
- **The Layout editor** only writes overrides through `POST /series/{id}/override` and `DELETE /override/{id}`,
  one call at a time, in order. There is no "move to first" override, so moving the second entry up places the
  first one after it. Toggles undo by removing the override that set them when there is one (main line, hide,
  show inside), and add an override otherwise. Reset order removes every `order` override.
- **Settings pages:** Sonarr's Download Clients page drops its "Completed Download Handling" options (the hand-off to
  Shoko replaces Sonarr's imports) and its remote path mappings (Sonoko's path maps take their place). Indexers, Shoko and General are Sonoko's own pages. Sonarr's Quality page in this version sets only
  titles (sizes are per quality inside each profile); the decision engine reads a profile's sizes first, then the
  quality definitions.
- **Commands in the UI:** a fast job can finish, and its SignalR update arrive, before the answer to the request
  that queued it. Sonarr's UI dropped such an update (it only changed commands already listed) and then kept the
  stale "queued" state, so buttons spun; `Commands/useCommands.ts` now keeps the newer state.
- Routes for pages Sonoko does not have yet (`queue/details`, `indexer`, `downloadclient`, `episodeFile`, …) answer
  with empty lists so Sonarr's components load.

## Configuration

- The Shoko connection lives in the database (`shoko_config`), edited in Settings > Shoko or through
  `/api/v3/config/shoko`. A `shoko` section left in an M0/M1 `config.yaml` is moved into the database at start and
  removed from the file. `SONOKO_SHOKO_*` variables are laid over the stored settings at every start, so a
  container's environment wins over edits made in the app.
- **Secrets** (API keys, passwords) are sealed with AES-256-GCM. The key is the SHA-256 of `SONOKO_SECRET_KEY` (any
  text of 32+ characters). The bible has no fallback; Sonoko makes `secret.key` in the config folder when the
  variable is unset, so a first start works, and shows a health notice. A secret that the key cannot open (the
  key changed) is reported at start and on the health page, and must be entered again.
- Changing the Shoko settings reconnects at once: the old background service stops and a new one starts; a mirror
  that was running resumes from its cursor.
- `/ping` is open for container health checks. Every `/api` route needs the API key (`X-Api-Key` header or `apikey`
  query parameter); the web UI signs in with the same key (see Web UI).

## Search and decisions (M3)

- **The parser is Sonarr's, regexes and all.** `crates/sonoko-parser/src/sonarr_patterns.rs` is generated: change
  `crates/sonoko-parser/tools/extract_sonarr_patterns.py` and run it against Sonarr's `Parser.cs`, `ParserCommon.cs`, `QualityParser.cs`
  and `ReleaseGroupParser.cs`, never edit the output. `tools/extract_sonarr_tests.py` regenerates
  `fixtures/sonarr-parser` from Sonarr's fixtures, skipping cases Sonarr has commented out.
  `SONOKO_PARSER_FAILURES=1 cargo test -p sonoko-parser` lists failing cases.
- **Where Sonoko reads titles differently from Sonarr** (anime layer only; `parse_title` stays Sonarr's): a run of
  digits with no `S..E..` or `NxNN` token is an absolute number (`One Piece - 1085`); a resolution without a source
  word in a title that opens with `[Group]` or `(Group)` is WEB-DL; a leading `(Group)` names the group.
- **The default "Raw/Hardsub" format** first matched `Erai-raws`; it now skips words joined by a hyphen. A stored
  copy still holding the first pattern exactly is corrected at start; an edited one is left alone.
- **Episode searches reject batches** (`batchForEpisodeSearch`), as Sonarr's single-episode search does; search the
  entry to take one. A release for episodes the search did not ask for is shown with `episodeNotRequested`.
- **Interactive search marks low-confidence mappings "Uncertain" and still allows them; automatic search rejects
  them** below `autoGrabConfidence` (Settings → Indexers → Options, default 85%).
- **Categories:** one search asks the chosen indexers for 5070 plus every indexer's extra categories together, since
  Prowlarr takes one category list per request.
- **Automatic searches grab** (since M4) their picks best first; a release that cannot be grabbed gives way to the
  next accepted one for the same episodes. A search that grabs nothing fails its command (no retry: a missing client
  will not appear by retrying). Old `releaseApproved` history rows are from M3, when searches only recorded.

## Downloads and the hand-off (M4)

- **Grab states** are the bible's: `grabbed`, `downloading`, `needs_target`, `placed`, `hashing`, `verified`,
  `verified_other`, `unrecognized`, `failed`, `removed`. The queue maps them onto Sonarr's tracked-download states
  (`downloading`, `importPending`, `importing`, `importBlocked`, `imported`, `failed`) so Sonarr's Queue page draws
  them, and carries `grabState` for Sonoko's own views.
- **Polling:** the task runs every minute (task intervals are whole minutes; the bible's 30 s is not possible there),
  and a grab asks for a poll at once. One poll runs at a time. Hand-offs are their own jobs (`HandOff`) in the
  hand-off lane, so a long copy does not hold up polling.
- **Paths:** a client's output path goes through that client's path map; Shoko's folder paths through the Shoko path
  map; the path Shoko is told is the Shoko map read backwards. With no maps, paths are taken as they are.
- **Verification without new events:** the mirror already re-reads a file on `file:hashed` and `release:saved`, so
  the poll reads the mirror. Each placed file is found by its placed path; if Shoko moved it before the poll saw it,
  by its exact size (kept per file in `placed_sizes_json`) among files seen since it was placed and not taken by
  another placed file (only when that finds one file, or one the grab already had). A grab is verified only once
  every placed file is found and linked, so a batch is not verified on its first file. At the identify timeout, what
  Shoko has linked is verified and the rest of the grab's episodes go back to missing (`complete: false` in history).
- **Leftovers:** "Remove completed" deletes a usenet job's data with it (SABnzbd `del_files=1`): its video files were
  moved to Shoko, so only samples, `.nfo` and `.par2` files are left. Unrecognized usenet jobs are removed the same way.
  A moved torrent (Move, or Seed, then move) leaves qBittorrent after its video files are in Shoko's folder, not
  before, and with its data (`deleteFiles=true`): what is left is only what was not handed off. If a handed-off file
  is somehow still in the download folder, the data is kept. The clients do the deleting, so Sonoko still writes
  nothing outside a Shoko managed folder. Hardlinked torrents are unchanged: they keep their data.
- **Logs:** hand-offs, blocked and failed hand-offs, verification, unrecognized downloads and copies made where a
  hardlink was not possible are logged, besides history.
- **Removing from the queue:** Sonarr's dialog's "Change category" is not something Sonoko does; it leaves the item
  in the client, as "Ignore" does. Removing a verified grab only takes it out of the client.
- **Settings:** the hand-off options are the settings section `handoff` (`placeNextToExisting`,
  `shokoIdentifyTimeout` and `stallTimeout` in minutes, `removeReplacedFiles`, `redownloadFailed`), on the Download
  Clients page.
- **History** rows carry Sonoko's event in `sonokoEvent`; `eventType` uses Sonarr's names where one fits
  (`grabbed`, `downloadFolderImported` for verified, `downloadFailed`, `downloadIgnored` for removed), and Sonoko's
  own otherwise, which the History page draws with their own icons.

## Automatic grabbing, torrent files, unknown items (after M4)

- **RSS sync asks Prowlarr for a search with no query**: Prowlarr passes it to each indexer as a newest-releases
  request. RSS-enabled indexers are the ones with "RSS" ticked in Settings → Indexers; the feature switch is
  `enableRss` in the `indexer` settings section, separate from those per-indexer switches. Both are named
  `enableRss`, so a page script that clicks by field name must say which one it means.
- **"Airing"** for RSS sync goes by the release its franchise's audio rule names; see "Release times".
- **Re-search on delete** is recorded where it is certain: in the episode status refresh, the moment an episode stops
  being covered by Shoko's files. It does not fire when Sonoko itself deletes a replaced or duplicate file, because the
  episode still has a file then.
- **Torrent file choice** is made once per grab (`files_chosen`), on the first poll after the file list arrives (a
  magnet link fetches it first), and only while the torrent is still downloading: a torrent already finished keeps
  every file, and the hand-off takes all its video files. By hand, at least one file must stay chosen.
- **Unknown items show by default**: this Sonarr UI's queue sends `includeUnknownSeriesItems` only for its "Exclude
  unknown" filter, so `/queue` includes them unless told not to. An item is unknown when no grab, however old, has
  its client ID. Mapping is refused for episodes outside the chosen franchise.
- **`useEpisodes` takes over a page's episode list**: a modal that needs another series' episodes inside a page that
  has its own (the queue) fetches `/episode` directly, or the two lists overwrite each other in a render loop.

## Event bus (`/api/v3/ws`)

- **Message shape:** `{"type": "download.progress", "at": "2026-12-17T12:00:00.000000Z", "data": {...}}`. Grab
  events carry `grabId`, `franchiseId`, `eids`, `releaseTitle` and `protocol` in `data`, plus their own fields
  (`progress`, `sizeLeft`, `etaSeconds`, `clientStatus`; `reason`; `folder`, `paths`; `shokoFileIds`, `otherEids`).
  `episode.status_changed` carries `episodes: [{eid, franchiseId, status}]`.
- **Filters:** `?types=` takes exact names and `prefix.*` families, comma-separated.
- **Order and loss:** events go out in the order published; a client too slow for the 1024-event buffer gets
  `{"type": "lagged", "data": {"missed": n}}` and should reload what it shows.
- **The bridges start with `spawn_live_updates`** (the binary calls it). They subscribe to the library, and take
  their first look at the Shoko status and health, before it returns, so nothing after that is missed.
- **`download.progress`** is published on every poll for each downloading grab (about once a minute), not as a
  stream of bytes.

## Connect (notifications)

- **Paths:** the ported UI calls `/api/v3/connection`; Sonarr's own clients use `/api/v3/notification`. Both serve
  the same resource.
- **Health:** a finding is "new" when its source and message were not in the previous health list. Restored health
  is not sent (the bible has no On Health Restored).
- **Retries:** a send is a `SendNotification` job, de-duplicated per connection and event, so a slow or failing
  service never holds up a grab or the hand-off. HTTP 408, 429 and 5xx are retried; other refusals fail at once and
  show in System > Tasks' queue with the service's answer.
- **Payload extras:** `downloadId` is the torrent hash in capitals (as Sonarr sends it) or the SABnzbd job ID;
  `episodeFile.path` is where Sonoko placed the file in Shoko's drop source. Images point at Sonoko's own
  `/MediaCover` addresses, which only work inside the network.

## Live client tests

- **Running them here:** `scripts/live-clients.sh apt /tmp/live`, then `set -a; . /tmp/live/live.env; set +a` and
  `cargo test -p sonoko-clients --test live` (and `-p sonoko-api --test downloads live`). `scripts/live-clients.sh
  stop /tmp/live` stops them. Without the variables the tests print "skipped" and pass.
- **Same machine:** the tests write files into qBittorrent's default save path, so qBittorrent must see the same
  paths (the Docker mode mounts `/downloads` at `/downloads`). The end-to-end test puts its drop source there too,
  because hardlinks need one file system.
- **Ubuntu's `sabnzbdplus`** needs the Python its `sabctools` module was built for (3.12 on 24.04); the script picks
  an interpreter that can import it.
- **qBittorrent's password** is written into its config as PBKDF2 (as qBittorrent stores it), so no temporary
  password has to be read from its log.
- **A real Shoko:** `scripts/live-shoko.sh start /tmp/shoko` (clones and builds ShokoServer v6.0.1 the first time;
  `SHOKO_SRC=<checkout>` builds from a local one), then `python3 scripts/live_shoko_check.py target/debug/sonoko
  /tmp/sonoko-live /tmp/shoko/live-shoko.env`, and `scripts/live-shoko.sh stop /tmp/shoko`. It needs the .NET 10 SDK.
  Shoko will not finish its setup without AniDB credentials, so placeholders are set; AniDB is never contacted, and
  anime come from Shoko's AniDB cache (`Anime_HTTP/AnimeDoc_<aid>.xml`).

## Security review (before v0.1.0)

Against the bible's "Security" list:

- **Authentication by default:** the first visit makes the account (forms sign-in, bcrypt); "disabled for local
  addresses" is opt-in. The API key is made on first run and can be regenerated.
- **Secrets** (Shoko, Prowlarr, clients, the webhook password) are sealed with AES-GCM and come back as `********`.
- **CSRF:** every `/api` route needs the API key in `X-Api-Key` or `?apikey=`; the session cookie alone opens only
  pages, `initialize.json` and backup downloads (all `GET`), and the cookie is `HttpOnly; SameSite=Lax`. A page on
  another site cannot set the header, so it cannot change anything. SignalR and `/api/v3/ws` take the key too.
- **CORS:** no route sends `Access-Control-Allow-Origin` (tested).
- **Keys in URLs:** SABnzbd's key and Prowlarr's download links carry an API key in the URL, and a reqwest error
  names its URL. Every adapter now drops the URL from transport and decoding errors, so the key never reaches a
  message, the UI, history or the log (tested for SABnzbd and Prowlarr). History stores release titles, never links.
- **Path safety:** the hand-off resolves each target folder (links followed) and refuses one that is not inside the
  Shoko managed folder it was meant for (tested with a symlink). Backups are only read or deleted by names listed
  from the backup folder.
- **Outbound calls** go only to the configured Shoko, Prowlarr, clients and Connect targets, and Anime Tosho when it
  is turned on; no AniDB, no telemetry.

## Movies listed whole and in parts

AniDB lists some movies and OVAs both whole ("Complete Movie") and split ("Part 1 of 2", "Part 2 of 2"), all as
regular episodes, and Shoko imports either. Sonoko follows Shoko's rule (`AnimeSeriesService.EpisodeList`): for a
movie or OVA, regular episodes are grouped by their English title with any "Part N of M" taken out (a whole-work
stand-in such as "Complete Movie" names the work itself), and when a group's complete episode has a file, or all the
parts of one split do, every episode of the group counts as had (`crate::layouts` in `sonoko-store`). So the other
layout is neither shown as missing nor searched for. TV series are never grouped this way.

## Anime Tosho by AniDB ID

The bible routes every indexer through Prowlarr. Anime Tosho is the one exception, at the user's request: Prowlarr
passes text only, while Anime Tosho tags most releases with the AniDB anime, episode and file they hold and can be
asked for them by ID (`feed.animetosho.net/json?eids=…` and `?aids=…`, also in its Torznab `t=caps`).

- **Off by default.** Settings → Indexers → Options: `animeToshoEnabled`, `animeToshoUrl`, `animeToshoTorrent` (on),
  `animeToshoUsenet` (off) and `animeToshoPriority` (25) in the `indexer` settings section. It works with or without
  Prowlarr.
- **Lookups.** A search asks for the wanted episodes by `eids`, and for an entry search or several episodes also by
  the anime's `aids` (batches are usually tagged with the anime only). Two pages of 75 per lookup, cached for 15
  minutes like Prowlarr's queries. The job's message lists them (`Anime Tosho: AniDB episode 972`).
- **Results** become releases from the indexer "Anime Tosho" (indexer ID `-1`): a torrent each, and an NZB once Anime
  Tosho has mirrored it to Usenet (when turned on). Their guids are `animetosho:{id}:torrent` and `…:nzb`.
- **Mapping by ID** (`map_by_ids` in `sonoko-decision`, `Resolved::AniDbId`): Anime Tosho's tags are guessed by its
  own script, so the title's numbers are read inside the tagged entry as a check. Agreeing, or with no tagged
  episode, the title's episodes are taken with confidence 1.0; with only the tag to go on, the tagged episode at 0.9;
  when the title reads as other episodes of the entry, or as another anime with confidence 0.9 or more, the tag still
  wins but at 0.6, so it is shown as uncertain and never grabbed automatically. A tag for an anime not in the library
  is ignored and the title decides.
- **Grabs** fetch the `.torrent` or NZB from Anime Tosho's own links with no credentials (Prowlarr's API key is only
  ever sent to Prowlarr), and fall back to the magnet link when the torrent cannot be fetched. Torrent files are
  served from `storage.animetosho.net`.
- **Not yet:** RSS sync stays with Prowlarr (Anime Tosho can be added there as an ordinary indexer for that).
- **Tests:** `crates/sonoko-tosho/tests/client.rs` (paging, nothing found, errors), `tests/decide.rs` in
  `sonoko-decision` (placing by tags, disagreement), `anime_tosho_finds_and_grabs_by_anidb_id` in
  `sonoko-api/tests/downloads.rs` (no Prowlarr, no credentials sent, magnet fallback), and
  `SONOKO_LIVE_TOSHO=1 cargo test -p sonoko-tosho --test live` against the real feed.

## Franchise rebuilds and the write lock

- **After a sync:** a full sync rebuilds every franchise (`recompute_all`); a files-only sync only gives collected
  anime without a franchise one and refreshes episode status (`files_synced`), since files never change a layout.
- **Unchanged rebuilds write nothing:** each rebuild fingerprints its layout, monitoring mode and its entries'
  episodes (count and sums of IDs and types), stored in `franchise.layout_hash` (migration 0014). A match rolls the
  transaction back before any write, so it never takes the write lock.
- **A rebuild refreshes its own franchise's episode status** inside its write; the whole library's refresh runs once
  after a batch. Between rebuilds in a batch, a 20 ms pause lets job lanes and scheduled tasks waiting on the lock in
  (SQLite's busy handler polls, and a stream of back-to-back transactions starved it past the 10 s timeout).

## Audio language rule

- **Where:** `franchise.audio_language` (migration 0015): `english`, `japanese`, `any`, or NULL for the library's
  default, which is `audioLanguage` in the `indexer` settings section with `dubTerms` and `dubGroups`.
- **Check 11** in the decision engine (`sonoko-decision`, `language.rs`): English audio needs a sign in the release
  name (a dub term, a dual- or multi-audio tag, or a dub group); Japanese audio refuses a release with a dub sign
  and no dual-audio sign. Rejections are permanent (`englishAudioMissing`, `englishDubOnly`), so automatic searches
  and RSS skip them and interactive search shows why.
- **Layer two, the tracks themselves** (`check_audio` in `search.rs`, used by searches and RSS): for releases a
  search would take, or rejected only for audio, in franchises with a rule, Sonoko asks Anime Tosho
  (`json?show=torrent&id=` for its own results, `&btih=` by info hash for any other torrent) and reads the `Audio`
  sections' `Language` lines from each video file's MediaInfo report (`sonoko_tosho::audio_languages`). The
  languages go on the release (`audio_languages`), and check 11 decides by them when known: the wanted language
  must be among them (`audioTracksWithoutEnglish`, `audioTracksWithoutJapanese`); a track with no language leaves the
  name to decide. At most 15 releases per search, 4 at a time; answers are cached 24 h (1 h for "not known yet");
  failed lookups are not cached. `verifyAudioTracks` (default on) in the `indexer` section; Anime Tosho's URL is
  `animeToshoUrl` whether or not it is searched. Usenet releases without an info hash are not checked.
- **Layer three, after import** (`check_imported_audio` in `handoff.rs`): when a grab is verified, Sonoko asks
  Shoko for each of its files with `GET /api/v3/File/{id}?include=MediaInfo` and reads the audio streams'
  `LanguageCode` (`eng`, `jpn`, `unk`), through the same `tracks_verdict` as layer two. The grab records
  `audio_check` (`ok`, `wrong`, `unknown`) and the tracks (migration 0016). `wrong` adds a `wrongAudio` history event
  and the `AudioLanguage` health warning, which lists flagged grabs whose files are still in Shoko and clears when
  they leave. `unknown` (no media info yet) is checked again each poll for six hours after verification. Nothing is
  ever deleted or blocklisted by it.
- **Layer four, learning from your files** (`learn_dub_groups` in `search.rs`, after layer two, in searches and
  RSS): for releases rejected only by `englishAudioMissing` whose tracks are not known, Sonoko takes the release
  group and the franchise, finds up to 3 of your Shoko files of that group in it (`group_files_in_franchise`), and
  reads their audio with `GET /api/v3/File/{id}?include=MediaInfo`. An English track in any of them adds the group to
  that franchise's `english_groups` (`Rules`), which check 11 counts as English evidence beside the library's dub
  groups, and those releases are decided again. Up to 10 groups per search; each file's tracks are cached for 7 days
  (1 h when Shoko has no media info yet). `learnDubGroups` (default on) in the `indexer` section.

## Search All Missing

- **`MissingCatchup`** (`catchup.rs`): the command starts a run (`begin`: refused unless `available`, one run at a
  time) recorded in the `catchup` settings section (start time, total, searched, grabbed, last outcome). Each job
  is one step in the indexer lane: it takes the next due episode (`catchup_next`: monitored, missing, regular or
  special, in a monitored franchise, not searched since the run began; never searched first), searches its entry
  when more than one of the entry's episodes is due, else the episode (`run_automatic`), marks them searched
  whatever happened, and queues the next step after `catchupPause` seconds (5 to 3600, default 30) with the dedupe
  key `catchup`. A step waits while an `EpisodeSearch`, `SeasonSearch`, `SeriesSearch`, `MissingEpisodeSearch` or
  `RssSync` job is due or running. It ends when nothing is due, when stopped (`DELETE /api/v3/catchup`), or when
  nothing can search automatically any more.
- **`available`**: Anime Tosho turned on with `animeToshoAutomatic`, or an enabled Prowlarr indexer with
  `enableAutomaticSearch`. `GET /api/v3/catchup` reports it with the reason, and the run's progress.

## Plugin repository

Sonoko serves the companion plugin as a Shoko plugin repository at `/plugin/repository.json` (`plugin.rs`), so a
private fork or an offline network needs nothing from GitHub. The package's details and the `Shoko.Abstractions`
version are constants, which a unit test compares with `plugin/repository.json` and the plugin's csproj. Archives come
from `SONOKO_PLUGIN_DIR` (the image's own build) and then `<config>/plugin`; a version in both is taken from the
first, files that are not zips are left out, and only the archives the manifest lists download. The manifest and
archives are open, like `/ping`: Shoko sends no Sonoko API key, and the archive is the same public build. The page
address shown in Settings > Shoko is the browser's; the help text says to use the name Shoko reaches Sonoko by.
`GET /api/v3/plugin` (with the key) lists the versions served and the folders looked in.

## Switching tasks off

`GET /system/task` marks each task `canDisable`; `PUT /system/task/{id}` refuses `enabled: false` for the rest. The
optional ones are Missing Episode Search, RSS Sync, Re-search Deleted Episodes and Backup (`OPTIONAL_TASKS` in
`jobs.rs`). The others keep downloads moving (Download Client Poll), the library in step with Shoko, the indexer list
and health current, or the database tidy. RSS sync and automatic search also have their own switches in Settings >
Indexers; the task switch stops the schedule, not the feature. System > Tasks shows the checkbox only where it applies.

## Library clean-up (Wrong Audio, clean-up folders)

- **Audio of every file.** `file_audio` (migration 0017) holds each Shoko file's audio-track languages, read by the
  Check Library Files task for files in a franchise whose audio rule is not "any" (up to 2000 a run, 10 ms apart) and
  by the hand-off's layer-three check for Sonoko's downloads. The migration copies what the grab checks had recorded.
  The list is worked out when asked: a file is wrong when its tracks are all known and lack the language its first
  franchise wants, and it has not been kept. A rule change applies at once; a franchise changed to a rule reads its
  files on the next run.
- **Language tags.** Shoko's `LanguageCode` is MediaInfo's own tag (`MediaContainer.Stream.Language`, ISO 639-1 with
  an optional region), and `Language` its `TitleLanguage` name, `None` when the tag has a region Shoko cannot map.
  Sonoko reads the part before `-` or `_`, then the name. `tracks_verdict` reads stored tracks through
  `track_language`, so lists recorded as `en-us` before the fix count as English without a re-read.
- **Moving.** The Shoko path map gives the file as Sonoko sees it; it goes to `<folder>/<franchise title>/<name>`
  (`name (2)` when taken) by rename, or copy and remove across file systems. Then `DELETE /File/Location/{id}` with
  `deleteFile=false&deleteFolder=true`: Shoko forgets the location, and an empty folder left behind goes. Sonoko
  forgets it in its mirror at once, without waiting for Shoko's event. If Shoko refuses, the file has moved and the
  answer says so.
- **Hardlinks.** Before moving, a file with more than one link whose Shoko file belongs to a torrent grab still in its
  client (`client_removed = 0`) is a hardlink import: Shoko deletes the location (`deleteFile=true`), which removes
  only the library link. When none of the grab's Shoko files has a location left, the grab becomes
  `orphaned_language` or `orphaned_duplicate` (final states). The queue lists orphaned grabs until a client poll no
  longer finds them, and "Remove completed" removes them from the client like verified ones once seeding is done. A
  moved (not hardlinked) torrent import has one link and moves like any file.
- **Automatic duplicates.** `duplicate_moves` takes the Duplicates page's "keep best" (quality weight, version,
  size) and moves a file only when it is kept in no episode and every episode it covers is a duplicated one that keeps
  another file, so a batch that alone holds an episode stays.
- **Parts of episodes.** An episode of a show that AniDB also has as a part of a film is linked to both, the film at less
  than 100%. That part doesn't keep an extra copy in the library when the file kept in its place holds as much of it. Files that
  hold only a part of an episode are never the one to keep.
- **Identical copies.** One Shoko file with several locations is what Shoko's own Duplicate Files page lists. Each
  location is a row; the one in the folder with the most files is kept. Only Move All moves the others, and only after
  checking that the kept one is there and is not the same file under another path.
- **Health.** The AudioLanguage warning names files (not grabs) and points to Activity > Wrong Audio; a CleanupFolder
  warning appears when a configured folder does not exist in the container.
- **Move All.** The pages' Move All runs the `MoveWrongAudio` or `MoveDuplicates` job (housekeeping lane, one of each
  at a time): every file on the Wrong Audio list, or `duplicate_moves`' plan. Without the folder, or with a folder the
  container lacks, the job fails before moving anything; when every move fails it fails with the first reason, and a
  partial run completes with the failures counted in its message.
- **Audio Check Scope.** `audioCheckScope` in the indexer section: `skipExtras` (default), `skipExtrasAndSpecials`
  or `all`. A file is exempt when every episode it holds has an exempt AniDB type (3 credit, 4 trailer, 5 parody, 6
  other; plus 2 special); an episode Sonoko has no record of counts as regular. Exempt files are not read by Check
  Library Files, never listed, never moved, and left out of the hand-off check (a grab of only exempt files is
  marked `exempt`). It applies to the library clean-up only; the decision engine's audio rule is unchanged.

## Wrong links and the dump folder (0.1.36)

Shoko is the source of truth for links, except that the user can correct one here. Sonoko never corrects one by itself.

- **Detection** (`sonoko_decision::links`, pure; cases in its `tests/links/`). Two signs place a file: the episode title in its
  name, and the offset between the numbers in the names and AniDB's among the ten nearest files of the same folder, season and
  kind. The offset counts when at least three agree and they are 80% of those compared. With fewer than three files beside it, all
  the anime's files numbered alike are asked. With no offset known, a number equal to the linked episode's confirms the link, and
  nothing proposes another. Titles of specials never propose. A file whose name and original name point to different episodes
  needs review. Nothing is stored but the user's marks (`link_mark`, by hash and size).
- **The guard.** While a file's link is in doubt, no file of its episode leaves the library: not by Move All, the automatic move,
  one move, Delete, or Remove Replaced Files. Identical copies are not affected. A file on its way back is in doubt until it is
  on its episode.
- **Counts.** Sonoko's duplicates are episodes held whole by two files. Shoko also counts files that hold a part, so its number is
  higher. `/links/suspects` gives both.
- **Relinking** saves the whole release record with one cross reference, to the chosen episode, and `PreventRescan`. The reference
  has the four fields Shoko reads, not the old one's `IDs`. Undo sends the old record as it was, or deletes the new one when there
  was none. Every change is written to `link_change` before Shoko is asked. Success means Shoko, read again, has that episode and
  no other; else the old record goes back.
- **Shoko that deletes by itself.** Saving a record runs Shoko's release management. With both `AutoDeleteOnImport` and
  `AllowDeletion` on it may delete other files, so Sonoko refuses to relink or restore until one is off.
- **Rescans.** `PreventRescan` stops only Shoko's scheduled rescans (`TryScheduleRescanForVideo`, `ScanForMissingReleaseInfoJob`). Rescan
  on a file, series or group, and Rehash, search with `force` and save what AniDB answers over the fixed link. So does an AniDB
  notice that the file moved. Sonoko cannot prevent that, and says so on the page and in the guide. A search at AniDB that was already queued can replace the record, so a
  file that came back with no link waits two minutes for it first.
- **The dump folder** must not overlap Shoko's folders, the other two, or where downloads finish, after links and `..` are resolved.
  This is checked when it is set and before each move.
- **Checking** identifies a file once per path, size and time, and looks up the library each time. It never hashes. Files changed in
  the last 20 seconds are listed and not checked. Order of evidence: the user's choice, the detection above, the release mapper,
  then the episode a download was grabbed for, sure only when the name has its number. The episodes Shoko had a moved file on are
  never evidence.
- **Coming back** (`restore.rs`): `started`, `moved`, `waiting`, `done`. Each step can be repeated, so a restart goes on from any.
  After the move nothing moves the file away again by itself: what fails then is `waiting` with the reason, to try again or undo.
  One link or file changes at a time: the next file moves once Shoko has the one before it, or its time to be identified is up.
  Undo puts the old link back and then moves the file; if the move fails, the link that was put right is saved again.
- **Sending from the queue** (`queue_dump.rs`) moves the files and then clears the client, as the hand-off does, and not the other way
  around: a move that fails leaves the download whole. Only a torrent seeding from Shoko's own folder is taken out first. When some
  files fail, the others are in the dump folder and the download stays in the queue, where it may still be handed to Shoko.
- **The hold.** A file in the dump folder holds back its episodes in RSS and in searches Sonoko starts. A batch that covers a held
  episode is not taken. Searches the user starts are not held back. Unsetting the folder drops its list; the holds come back from
  History (`sentToDump`) when it is set again.
- **The poll** takes a download's hand-off lock and reads it again before it acts, since it may have left the queue after the client
  was asked.

## Colour themes

`ui/scripts/build-themes.py` holds 51 palettes (background, sidebar, card, border, text, muted text, accent; optionally
header and success, danger and warning colours, a monospace `font`, and `vars` the theme sets itself) and derives the rest (hover, strong border, soft and faint text, deep
accent). It reads Sonoko's own dark and light blocks in `Styles/Themes/themes.css` as templates, swaps each literal
colour for its palette expression (`var(--t-*)` or a `color-mix` of them), and writes one shared block per kind plus a
`--t-*` block per theme into the generated section of `themes.css`, and the picker's list into
`Styles/Themes/palettes.ts`. Overlays on artwork and the torrent, Usenet and purple markers keep their colours. The
`theme` UI setting is the theme's ID; `data-theme` carries it (Auto resolves to light or dark), the sign-in page sets
it the same way, and `themeKind()` answers light or dark for the few places that pick an image by it. Every theme has its own name; where its colours follow a published colour
scheme (Catppuccin, Dracula, Nord, Gruvbox, Tokyo Night, Rosé Pine, Kanagawa, Everforest, Monokai, One Dark, Darcula,
Flexoki, Miasma), a comment in the script says which. The rest were sampled from a reference screenshot.

A theme's `font: 'mono'` sets `--themeFontFamily` (read by `body` in `scaffolding.css`, falling back to Inter) and
`--defaultFontFamily`. `vars` are written after the palette, so they win over the shared block: Monotone uses them for
solid cyan primary buttons and a solid cyan active sidebar item, with dark text (`--sidebarActiveColor`, falling back
to `--ink`) and a dark backing behind the item's count badge (`--sidebarActiveStatusBackgroundColor`).

## Seasonal anime and the calendar (AnimeSchedule.net)

`crates/sonoko-animeschedule` reads AnimeSchedule.net's API v3 with an application token (a bearer token; the
recorded answers are in `fixtures/animeschedule-v3`). Without a token the season lists still answer, but they leave out
each anime's `websites.anidb`, and the timetables answer 401, so Sonoko asks for the token before showing anything.
The token is a sealed field of the `schedule` settings section (`SECRET_FIELDS` in `app.rs`): it reads back as
`********`, and `********` in a body keeps it.

`GET /api/v3/season?year=&season=&audio=sub|dub` reads up to 12 pages of 18 (`dub-exists=1` for dubbed), kept six hours
per (year, season, audio). It leaves out anime without an AniDB link and anime the library has (`library_anime`: in a
franchise entry, with a Shoko series, or with an AniDB relation in either direction to a franchise entry's anime).
Each answer is shaped like Add New's lookup result, so a poster opens the same add window. Every season read records
the anime's route against its AniDB ID in `animeschedule_link`. Posters go through `/MediaCover/animeschedule/{path}`
(signed-in browsers only; only `anime/...` paths), kept on disk like Shoko's.

`GET /api/v3/calendar?start=&end=` (Sonarr's calendar page) starts every regular episode (and special, with
`includeSpecials`) from its AniDB air date at noon UTC (`airTimeKnown: false`; the UI shows "Date only"). English-audio
franchises then take AnimeSchedule.net's dub timetable for each ISO week of the range and keep only episodes it lists
(`dub: true`); if a week cannot be read they fall back to AniDB dates. The others take Shoko's
`AiringSchedule/Calendar` (original and subtitled airings, preferred one per episode, any series Shoko knows) or
AnimeSchedule.net's sub timetable, per `subSchedule`. Timetable entries carry only the route: the franchise anime that
may air in the range are looked up by AniDB ID (`/anime?anidb-ids=…&mt=any`, 18 a request, at most 90 a request,
"not found" believed for 7 days) and remembered in `animeschedule_link`. Timetables are kept one hour. The range is at
most 120 days. AnimeSchedule.net's terms ask for a visible credit; Add New shows one under the posters.

## Torrent RSS feeds and seeding limits

`crates/sonoko-rss` reads RSS 2.0 torrent feeds with `roxmltree` (documents with a DTD are refused), matching elements
by local name, so Nyaa's `nyaa:*`, SubsPlease's `subsplease:size` and plain enclosures all work (recordings in
`fixtures/torrent-rss`). The `.torrent` is a bittorrent enclosure or a `<link>` that looks like a download
(`.torrent`, `/torrent`, `/download/`); a `magnet:` link or enclosure is kept too; the info hash comes from a
namespaced `infoHash`, the magnet link, or a hash-shaped `<guid>` (base32 is converted when the release is built).
Feeds are read with a size cap, and errors never carry the address.

Feeds live in `torrent_feed` with the address sealed (`url_enc`); the API shows `********` and a hint without query or
credentials. RSS sync (`rss.rs`) reads enabled feeds beside Prowlarr's RSS indexers; it fails (and retries) only when
every source failed, and names the unread ones in its message. Feed releases carry indexer ID `-1000 - feed id`
(`feeds::feed_of`), a guid prefixed `feed{id}:`, the feed's priority, and no seeder count while under two hours old
(feeds show 0 until the tracker catches up). `grab.rs` fetches their `.torrent` straight from the link (falling back to
the magnet link), never through Prowlarr.

Seeding limits go to qBittorrent with each add (`ratioLimit`, `seedingTimeLimit`): the feed's own, else the client's
`seedRatio` (text; empty for none) and `seedTime` (minutes; 0 for none). With `torrentTransfer: seedThenMove`, the
queue (`queue::waits_to_move`) holds a finished torrent while qBittorrent reports it seeding; once it is stopped
(`stoppedUP`/`pausedUP`), the hand-off moves its files, then removes it from the client with what is left of its
data, as Move does. The queue shows it as "Seeding" meanwhile. Hardlink and Move are unchanged and apply to feed torrents as to any
other.

## Release times

`sonoko-api/src/releases.rs` answers when an episode is out for the audience its franchise's audio rule names: the
English dub (AnimeSchedule.net's dub timetable) for English audio, else the subbed release (Shoko's airing calendar or
AnimeSchedule.net). The calendar reads times for its range. The task `RefreshReleaseTimes` keeps those from a week back
(35 days on its first run after a start) to two weeks ahead in `episode_release`, one row per episode and kind. When a
timetable was read in full, rows in that window it no longer has are dropped. Every run (15 min) also refreshes
episode statuses: nothing else turns `unaired` into `missing` when a day simply passes.

RSS sync (`airing_wanted`) uses them so:

- An entry is airing with an unaired regular episode, or one released (by its rule) or aired in the last 30 days. For
  English audio, also with a missing episode aired in Japan within a year whose dub time is unknown.
- An `unaired` episode is wanted when its release time or AniDB date is at most 24 hours ahead. AniDB dates episodes by
  Japan's calendar, so a late-night broadcast is still "tomorrow" in UTC. Further ahead stays refused: such a release is
  more likely another season's episode of that number.

## Move and keep seeding

`torrentTransfer: moveAndSeed`. The hand-off asks qBittorrent to move the finished torrent (`torrents/setLocation`) to
the folder it would have placed the files in, waits up to 15 s, and records the files where they arrive
(`grab.seeds_in_place`). A longer move shows as post-processing, and a later poll finishes the hand-off. Before every
move, `client_sees` makes a folder in Shoko's drop folder and looks for it in qBittorrent's own listing
(`app/getDirectoryContent`, WebUI API 2.11): without that, a missing path map would have qBittorrent move files to a
path inside its own container. The same check runs when the setting is chosen and with the health checks, which also warn
when Shoko renames or moves files on import (`GET /api/v3/Settings`, `Plugins.Renamer`).

The torrent holds the library's only copy, so `handoff::stop_seeding` takes it out of the client, keeping the data,
before Sonoko deletes or moves such a file. A file deleted in Shoko itself leaves qBittorrent reporting missing files.

## Close polling

The clients are polled every 60 s. While a download is within 3 minutes of its end (or past 95%) and moving, is
finished and not handed off, or was placed less than 15 minutes ago, `queue::follow_closely` polls every 10 s in between,
outside the job list. These polls tell the browsers about the queue only.

## Timings

`GET /timings` works out each step from the grab's own times: `published_at` (from the release's age when grabbed) and
`finished_at` are kept from 0.1.34 on. `GET /timings/waits` lists the settings that add a wait.
A release downloaded more than once for the same episodes counts once, the first time.

## Downloads Sonoko may not remove

A client running as another user makes a batch's folder one that Sonoko can read but not take files out of: a rename and a
delete in it are refused. `transfer` then copies each file, checks it is whole, and the hand-off goes on. The client
clears the download: SABnzbd with "Remove completed", and for torrents set to Move, when the torrent is taken out. Until
0.1.34 the hand-off stopped at the first file after copying it, and the retry each minute copied it again.

## Never the same release twice

`already_downloaded` refuses a release that was downloaded for the same episode before (by guid, info hash or title), in
every search; picking it by hand still works. It is a stop for the whole class of upgrade loops: 0.1.34 and earlier took a
REPACK at every RSS sync, since its name says version 2 and AniDB, and so Shoko, says version 1. A file in the library is
now judged by the release it came from (quality, version, custom format score), and by its name only when Sonoko didn't
download it. An episode with several files is judged by its best.

## Shoko group sync

`sonoko-api/src/groups.rs` (task `SyncShokoGroups`, every 6 hours, a no-op while `groupSync` in settings section
`groups` is `off`, the default). It reads every Shoko series (`/api/v3/Series`: `IDs.ParentGroup`, `TopLevelGroup`,
`AniDB`) and every group (`/api/v3/Group?topLevelOnly=false&includeEmpty=true`), and works per top-level group,
because Shoko keeps a series in exactly one group.

- **franchises**: `push_plan` gives each franchise one top-level group: the one it was synced to (`shoko_group_link`)
  if still pure, else the pure group holding most of its series, else a new one. "Pure" means every series in it is
  the franchise's, so series outside franchises are never moved and their groups never taken. Writes go through
  `POST/PUT /api/v3/Group` (`GroupWrite`); Shoko removes groups left empty.
- **groups**: `pull_plan` pairs groups with franchises greedily (most series, then the largest share of the
  franchise). The group's other anime move with `Library::move_anime` (a pin; if the anime anchored the franchise it
  leaves, that franchise is re-anchored on its next entry, or removed when it has none, so the two never merge back),
  and a group left without a franchise splits its first anime off (`Library::split_anime`, a detach) and moves the
  rest to it.
- **hybrid**: `shoko_series_placement` keeps each anime's Shoko series and top-level group after a sync. Anime whose
  same series is now in another group are pulled; then series not placed before are pushed. If more than half of
  the known series moved (and at least 4), it's taken as Shoko regrouping and nothing is pulled. A different series
  ID for an anime means another Shoko, not a move.

Group details (`groups/details.rs`, migration `0023`): when groups lead, `record` stores each franchise's group tree in
`shoko_group_meta`/`shoko_group_member`/`shoko_group_image`: custom name and description (only when Shoko marks them
custom), preferred series as an aid, the user's tags (`/Group/{id}/UserData`), the preferred image of each type
(`/Group/{id}/Images`, `Preferred` is the group's own link) by `UID`, and subgroups with the aids directly in them. A
custom group name also becomes the franchise's title override. When franchises lead, `plan` compares the recorded
tree with Shoko as it is and `apply` writes only the differences: series moved into or out of subgroups, missing
subgroups created under their parent (one holding only subgroups starts with a borrowed series), names, descriptions,
preferred series, tags, and images via `PUT /Group/{id}/Images/{type}/Default`. Shoko makes image UIDs from source and
resource ID, so they carry across Shoko installs; a `User` image (uploaded, resource ID is its MD5) is stored as a
BLOB, since Sonoko's backups are the database alone, and uploaded again (`.../Upload?preferred=true`) on a 404. A
non-uploaded image Shoko lacks is reported as waiting and tried next sync. Without recorded details, subgroups are left
alone. Saving a different Shoko URL clears links and placements (`forget_shoko_groups`), not the details.
`tests/groups.rs` covers each direction, the regroup guard, and a round trip from one Shoko through a fresh Sonoko to a
fresh Shoko against a stateful stand-in, then checks that a second sync writes nothing.

## Franchise Audit

`sonoko_franchise::audit` (pure) takes the engine's own closure for every anime in the library, without overrides and
without the size limit, and joins closures that meet, as franchises that meet are merged. Each group is paired with one
franchise: the pairs sharing the most anime first, then the franchise whose anchor is of the group, then the older. What
sits elsewhere is out of place; a group with no franchise belongs in one of its own.

`Library::audit` adds titles and the reason (a pin, a detach, a cut edge, or none of its own); `Library::audit_restore`
moves one anime. To a franchise: `move_anime`, then the detaches, cuts and pins that are spent are deleted, each only if
every franchise it touches would hold the same anime without it. To one of its own: the pin goes, and only if that isn't
enough is it detached. Kept ones are in `franchise_audit_kept` (migration 0029), with the franchise they are kept in.
Routes: `GET /api/v3/franchise/audit`, `POST .../restore`, `PUT .../keep`. A move is refused while Shoko's groups lead.

An anime that leaves a franchise while pinned to another isn't given one of its own on the way (`home_removed`): that one
took in its relations and merged both franchises.

## Franchise collections

`sonoko-api/src/collections.rs` (task `SyncFranchiseCollections`, every 5 minutes, which does nothing unless Jellyfin has
scanned since or an hour has passed; off by default). Items are given to franchises by the Shoko series Shokofin names on
them, a show also by its seasons'; in the TheMovieDb structure, anime no item names are found by the TMDB seasons and films
Shoko links them to.

- **Whose:** a collection is Sonoko's by the provider ID `SonokoFranchise` (the anchor's AniDB ID) or a row in
  `franchise_collection` (migration 0030). The mark finds them again for a fresh database or a merged franchise. The row
  holds what Sonoko put in, the name it gave and the pictures it set, so anything else is the user's and stays.
- **Deleting:** Jellyfin's `DELETE /Items/{id}` deletes files. `JellyfinClient::delete_collection` reads the item first and
  refuses anything but a `BoxSet`, whose folder holds only its own metadata.
- **Locking:** collections are made locked, so no metadata site renames them. An update sends the lock back unchanged: a
  changed one would go to every show in the collection.
- **Contents go in last:** on the real Jellyfin, a collection made with its items and then labelled came out empty. So it
  is made empty, labelled, filled, and read back, and what is missing goes in again. The same after a rename.
- **Asking as a user:** with an API key alone Jellyfin answers no single item, and says a collection is empty.
- **Names:** Jellyfin keeps a collection in a folder named after it, so a second one of the same name would be the first. A
  taken name is reported, never reused.
- **Reading:** lists of shows ask with `CollapseBoxSetItems=false`, or Jellyfin's grouping would answer the collection.

`scripts/live_collections_check.py` checks it on real Jellyfin, Shokofin and Shoko (workflow `collections`).

## Services on System > Status

`services.rs` builds one row per service (`ServiceStatus`: state `ok`, `disabled`, `notConfigured`, `warning` or
`error`, the worst issue as the message, other issues and plain details) and keeps the last check on a `ServiceBoard`.
`CheckHealth` calls `services::refresh` (and takes download-client findings from its rows, so clients are tested once);
`GET /api/v3/system/services` serves the last check (checking first if none has run) and `POST .../check` checks now.
Services are checked concurrently, each within 20 seconds.

The adapter crate `sonoko-jellyfin` talks to Jellyfin with the key in `Authorization: MediaBrowser Token="..."`, never in the URL, and drops
URLs from transport errors. It reads `System/Info`, `ScheduledTasks` (`RefreshLibrary` running), `Plugins` (Shokofin
by its plugin ID `5216ccbf-…`, compared without dashes, as Jellyfin writes IDs that way),
`Plugins/{id}/Configuration` (`SignalR_AutoConnectEnabled`, `SignalR_FileEvents`, `DefaultLibraryStructure`), and
Shokofin's own `Shokofin/SignalR/Status` (`IsActive`/`State`) and `Shokofin/Host/Version` (HTTP 502 when Shokofin
can't reach Shoko). Field names are matched without regard to case. Scheduled tasks and plugin settings need an
administrator's key; with another key those checks are skipped. The connection is the `jellyfin` settings section
with `apiKey` sealed (`SECRET_FIELDS`). Endpoints were taken from Shokofin 6.1.1's controllers; Jellyfin's are its
standard API.

The franchise page's Jellyfin view (`GET /api/v3/series/{id}/jellyfin`, `jellyfin::franchise_view`) reads every show
(`/Items?IncludeItemTypes=Series&Fields=ProviderIds`) and keeps those whose `Shoko Series` is one of the franchise's
Shoko series, or whose `Shoko Group` is the group Shoko Group sync linked the franchise to. For each, it reads
`/Shows/{id}/Seasons` (with `ChildCount`) and `/Shows/{id}/Episodes`, the calls apps make, and counts episodes per
season by `SeasonId`, per `ParentIndexNumber`, and `LocationType: Virtual` (missing) apart. This view
doesn't map seasons back to entries; the Artwork page does, by the IDs Shokofin 6.1.1 puts on them. The UI shows the button only when the
`jellyfin` section has a URL and a stored key (`apiKey` reads back as `********`).

The view also reads each season's own list (`/Shows/{id}/Episodes?seasonId=`) and compares it with the show's whole
list. Jellyfin builds a season's list from the episodes under the season's folder (`AncestorWithPresentationUniqueKey`,
unless "display specials within seasons" is on) but the whole list from episodes carrying the show's
`SeriesPresentationUniqueKey`, saved on each episode. After Shokofin moves episodes into another show (a regrouping),
they can keep the old key: the web client, which asks per season, still shows them, while apps that load the whole list
(Moonfin's Frost layout builds its season picker from it) don't. `notInShowList` counts the present episodes a season
lists beyond its share of the whole list; Replace all metadata on the show saves the episodes again. Seasons are asked
for with an administrator's user ID (`/Users`) so they carry `ChildCount`; with an API key and no user, Jellyfin includes
missing episodes in every list.

Episode pictures in the view come from the same episode lists, asked for with `EnableImages=true`,
`EnableImageTypes=Primary` and `Fields=PrimaryImageAspectRatio`. An episode's picture is the show's poster when its
`ImageTags.Primary` equals its `SeriesPrimaryImageTag` (Jellyfin's tag names an image file, so the same tag is the same
file), poster-shaped when `PrimaryImageAspectRatio` is under 1, a still otherwise, and none without a tag. Only present
episodes are counted. Poster-shaped pictures count as a problem only in seasons of more than one episode: Shokofin
gives a movie's one episode the movie's poster. Apps such as Moonfin can also be set to show the show's art for every
episode; that setting isn't visible to Jellyfin.

The Artwork page (`GET /api/v3/series/{id}/artwork`, `artwork.rs`; design in `docs/artwork.md`) reads every show, season
and film of the libraries whose metadata downloaders name Shokofin (`Shoko`), and every collection, a thousand at a
time. `CollapseBoxSetItems=false` matters: without it Jellyfin answers items in a collection as the collection. Which
entry supplies each item's pictures is worked out by `sonoko_decision::artwork` (pure), from Shokofin's labels and a
few answers from Shoko (a TMDB season's show, a film's collection, a group's main series, whether a film's episode has
a poster). An answer that is missing leaves the entry unknown; it is never guessed. Two things the labels don't say:

- A show's label is its first season's, so in the TheMovieDb structure the TMDB show is looked up from it.
- The Specials season has no label. Shokofin gives it season 1's pictures.

A franchise's items are matched by the Shoko series on them. An anime found on none is looked for by the TMDB seasons
and films Shoko links it to (a TMDB season names only one of the anime in it), and in shows of the franchise's Shoko
groups by the series on their episodes (merged anime). Which "Use preferred" setting applies can't always be told: a
show of one season looks the same in the AniDB Anime and Shoko Group structures, and each anime can override the
library's. When the two settings differ the answer is `unsure`.

Choosing a picture (`artwork_change.rs`, phase 2) goes through Shoko's image links
(`Image/Management/CrossReference`), which work alike for Shoko's and TMDB's entries, instead of the per-series
`Default` routes the design names: a link also says how the image stood before, so undo leaves no trace of an upload.
Differences from the design:

- One table, `artwork_change`, instead of `artwork_choice` and `artwork_applied`: the newest change of a slot that isn't
  undone *is* the choice. Uploads' bytes are in it, so backups carry them. The Jellyfin pictures a change replaced are
  files in the config folder's `artwork/`, by hash; they aren't in backups. Changes that no longer stand go after 180
  days with the history, and the files only they named go with them.
- Undo is on the Artwork page (`POST /api/v3/artwork/changes/{id}/undo`), and History only shows the events. It refuses
  when a newer choice stands, or when Shoko's preferred image was changed by something else.
- A choice goes only to items whose library fetches that kind of image. Jellyfin's default for seasons is no backdrop;
  one set there is dropped at the next refresh.
- A new backdrop takes the first one's place: Jellyfin adds it last, then it is swapped with the first, which goes.
- Banners are not offered: Shokofin doesn't list them as supported.
- A page read stays good for the choices made on it for 15 minutes. Reading one takes every item of the libraries.

A picture of an item's own (`artwork_keep.rs`, phase 3) is a row of the same table with `own` set and its bytes in
`data`. Differences from the design:

- Its key is what the item is chiefly about, whatever the library's structure: `show:anidb:{aid}`, also `season:`,
  `specials:`, `movie:` and `collection:`, not the franchise's anchor. A show whose leading anime changed is still found,
  by the anime it holds, when the picture was chosen for (or has since been on) a show of several (`wide`). A poster
  chosen for a sequel's own show stays off the show it joins, and returns if they part.
- A change belongs to the franchise holding its anime now (`aid`), so joining franchises, which deletes one, loses nothing.
- One job, `CheckArtwork`, every five minutes: it does something when Jellyfin's last scan ended after the last check, or
  an hour has passed. There is no nightly run, no step after a group sync (the scan that follows does it). It never runs
  during a scan.
- All artwork jobs share the `artwork` lane, one at a time. They were in the housekeeping lane until a fill of thousands of
  pictures held up the health check, release times and collections for as long as it ran. `CheckArtwork` still waits for a
  fill.
- The lists of chosen pictures (`own_artwork`, `standing_artwork`) are read from the index `artwork_change_listed` alone.
  They are read for every picture set, and the rows hold the pictures' bytes. A column added to those lists goes in the index
  too.
- `artwork_put` has the image tag Jellyfin gave each picture. Another tag is a loss, the second within a day is left, and
  tried again a day after the first.
- Where Shokofin ignores the preferred image, choices are not made the item's own by themselves: the window offers it.
- An uploaded picture of an item's own doesn't go to Shoko, so it needs no administrator's key.
- Thumb, clear art and disc can't be chosen yet, nor art for anime Jellyfin doesn't have.

Other sites (`sonoko-artwork`, `artwork_sources.rs`, phase 4). Differences from the design:

- MediUX documents its API as open for reading (<https://docs.mediux.io/api/>), so nothing had to be asked for. Sonoko
  names itself, sends `If-None-Match`, asks one thing at a time and keeps to `Retry-After`. Its IDs are TMDB's: AURA
  passes them as they are.
- fanart.tv takes a personal key alone, so that is what Sonoko asks for. A project key is optional, and Sonoko has none
  of its own.
- TheTVDB (v4) signs in with a key and, for a user-supported one, a PIN; the token is good for a month and is kept in
  memory, for the keys it was made with. Its picture types are read from `/artwork/types` by name. It is asked for whole
  shows only: it numbers seasons its own way, and films have no TVDB ID in Shoko. A show without one in Shoko gets it from
  TMDB (`/tv/{id}/external_ids`), for fanart.tv too, when TMDB's token is set.
- Candidates come from two routes, `/artwork/candidates` (Shoko) and `/artwork/sources` (the others, side by side), so a
  slow site holds nothing up. Answers are kept six hours in memory.
- A chosen picture is uploaded to Shoko and its bytes are kept in the database like an upload's, rather than downloaded
  again: a site may drop it.
- A season set by hand is one of the show Shoko links the anime to (`anime_tmdb_season`). A wrong show is put right in
  Shoko. Setting it is dropped when Shoko links another show.
- A picture is only fetched if the site offers it for that item when it is chosen; the browser never sends an address.
- Not made: sorting by language or size, and the approved TMDB logo its terms ask for beside the notice on System >
  Status.

Episodes' pictures and missing artwork (`artwork_missing.rs`):

- An episode's slot is `still`: `Primary` in Jellyfin, `Backdrop` on the Shoko or TMDB episode. `thumb`, `banner`, `art`
  and `disc` are never shared (`Slot::shared`), so a choice for them is always the item's own.
- `sonoko_jellyfin::episode_images` says what each episode's picture is. `Repeated` goes by the blurhash, over episodes
  with different Shoko IDs, so one episode in two files doesn't count.
- `CheckMissingArtwork` reads lists only, unless it fills. It fills when told to (`fill`, and `seriesId` for one
  franchise), or daily with `artwork.fillEpisodes`. What it found is kept as the setting row `artworkMissing`, which no
  settings route serves; `GET /api/v3/artwork/missing` does.
- TMDB numbers are read with `alternateOrderingID=default`: Shoko otherwise numbers episodes in the preferred ordering.
- TMDB has no thumbs, so its backdrops with a language (a title on them) are offered for one. MediUX has title cards only
  in a season's answer.

Whole MediUX sets (`artwork_sets.rs`, migration 0027):

- The list of sets comes from the pictures MediUX lists for each title, as each names its set; `/{title}/{id}/sets` only
  adds names and downloads. A set itself is asked for when it is opened.
- `plan` puts one picture on each Shoko entry: a season's before its show's. An item that would then show another's gets a
  picture of its own (`own`). A show that is one anime, and a later season on TMDB, takes that season's poster.
- The page sends only what was ticked. The `ApplyArtworkSet` job works the plan out again, and stops when the first
  picture is refused, or when MediUX asks for a pause.
- A set's changes share a `batch_id`. Those Shoko keeps have no `data`, unlike a single upload: a season's title cards
  would fill the database. `UndoArtworkSet` undoes the ones still standing, newest first.

Following a set (`FollowArtworkSets`, twice a day, migration 0028) works the plan out again and keeps what is new: a place
with no choice in force, or one holding another picture of the same set (`remote_id`). Places left unticked are kept in
`declined_json` by Shoko entry, not Jellyfin ID. What it adds joins the set's batch, so Undo takes it too, and stops the
following. A boxset is a set whose pictures are its sets' (`SetKind::Boxset`); MediUX names a boxset only in its member
sets, so it is offered from there.

Filling the other kinds (`FillArtwork`, `artwork_fill.rs`; the rules are `sonoko_decision::artwork_pick`):

- A run lists the libraries once (`artwork::Listed`) and builds every franchise's page from that; following sets does too.
- A place that shares its entry takes Shoko's picture, or else what an item with the same entry already shows, straight
  into Jellyfin. Only when neither has one is a new picture brought in, as that would change the others.
- Language goes before site, and sites keep their own order, so the same answers give the same pick. fanart.tv is asked
  first for logos, thumbs and banners, TMDB for posters and backdrops. TheTVDB comes after the
  community sites.
- Brought-in pictures are an `artwork_batch` with `set_kind` `fill`. A followed set may replace them. Places looked for in
  vain are kept in the setting row `artworkFillTried`, and the daily run leaves them for 30 days.

Pictures go to the browser through `/MediaCover/jellyfin/{item}/{kind}/{index}` and `/MediaCover/shoko/{uid}`, with the same sign-in check as
posters, so Jellyfin's address and key stay in Sonoko.
