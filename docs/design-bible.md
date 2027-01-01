# Sonoko design bible: an AniDB-native Shoko companion with Sonarr’s interface

Dec 16, 2026 · @Joe

> **This is the original specification.** It is kept as written, and the app has grown since. Where they differ, the app is right:
> see [app notes](app-notes.md), [plugin notes](plugin-notes.md) and [milestones](milestones.md). For what Sonoko does today, read
> [Using Sonoko](guide.md).
>
> The main changes since:
>
> - Sonoko writes to Jellyfin when asked: artwork, and franchise collections ([the Jellyfin guide](jellyfin.md)).
> - Torrents needn't be hardlinked. They can also be moved, seeded first, or moved while they go on seeding.
> - Releases also come from Anime Tosho by AniDB ID and from torrent RSS feeds, not only through Prowlarr.
> - An audio rule, seasonal anime and a calendar, library clean-up, Shoko group sync and Franchise Audit were added.

## Vision and scope

**Sonoko** (named after Sonoko Suzuki, Ran’s best friend in *Detective Conan*) is a lightweight companion to Shoko Server. It gives you Sonarr’s web interface for the anime Shoko manages. It shows what is missing, finds the right release through Prowlarr, and sends it to SABnzbd or qBittorrent. It then drops the finished file into the folder Shoko expects and waits for Shoko to confirm the import. Shows follow AniDB: each AniDB anime is one season-style panel, and AniDB relations chain the panels into a **franchise** ordered by air date. Sonoko is a single Rust binary serving a port of Sonarr’s React UI, licensed GPL-3.0.

### Who does what

| Service | Owns | So Sonoko never… |
| --- | --- | --- |
| Shoko Server | AniDB data (titles, anime, episodes, relations), file hashing and identification, renaming and relocation, missing and duplicate lists | talks to AniDB, hashes, identifies or renames files |
| Prowlarr | Indexers, their credentials and search | stores indexer credentials or scrapes indexers |
| SABnzbd / qBittorrent | Downloading, repair and unpacking, seeding | downloads anything itself |
| **Sonoko** | Franchise view, monitoring, release preferences, picking and grabbing releases, placing finished files into Shoko’s folders, tracking each grab until Shoko confirms it | — |

### Goals

1. **Sonarr’s interface, AniDB’s shape.** Port Sonarr’s React UI. Each AniDB entry is a collapsible season panel showing which episodes you have and need. The magnifying glass searches automatically using your release preferences. The person icon opens the Prowlarr results so you can pick one to grab.
2. **Shoko is the source of truth.** AniDB facts, file identity, missing episodes and duplicates all come from Shoko’s API. Sonoko keeps only a small local mirror so pages load fast.
3. **Close the loop on every grab.** Each grab moves through grabbed, downloading, placed in Shoko’s folder, then verified by Shoko. If Shoko doesn’t confirm it, the grab is flagged for review.
4. **Quick and light.** One static Rust binary and SQLite. No media tooling, no hashing, no metadata scraping.
5. **Agent-buildable.** Every component has defined interfaces, a data contract and acceptance criteria.

### Non-goals (v1)

- Talking to AniDB directly. Shoko does it, including AniDB’s rate limits and ban handling.
- Identifying, hashing, renaming or organising files, or writing `.nfo`, `.plexmatch` or artwork.
- Working without Shoko. If Shoko is unreachable, Sonoko stays read-only and grabs nothing.
- Managing indexers (Prowlarr’s job), import lists, TVDB/TMDB metadata, non-anime, or movie-only libraries. AniDB movies inside a franchise *are* in scope.
- Sonarr features with no job here: Preview Rename, Manage Episodes, Library Import, naming and media-management settings, metadata writers.

### Guiding principles

- **If Shoko can answer it, ask Shoko.** Sonoko adds only what Shoko doesn’t do: monitoring, release choice, grabbing and hand-off.
- **Never fight Shoko.** Sonoko only puts files into Shoko managed folders and lets Shoko’s renamer and relocation finish the job.
- **The franchise grouping is computed, then editable.** The engine proposes a layout. The user can reorder, hide, pin, detach or merge entries, and those overrides survive re-computation.
- **Absolute numbering first.** Release names use absolute numbers or AniDB-style numbers far more often than TVDB `SxxEyy`, so matching works in AniDB numbers internally.
- **Sonarr-familiar, not Sonarr-complete.** Wherever a function exists, it keeps Sonarr’s screen, icon and wording. Where it doesn’t, it is removed, not reinvented.

## Glossary and core concepts

Sonoko uses four nouns: **Franchise** (what Sonarr calls a series), **Entry** (one AniDB anime, shown as a season-style block), **Episode** (one AniDB episode) and **File**. Every other term below builds on those four.

| Term | Meaning | Sonarr equivalent | Key |
| --- | --- | --- | --- |
| Franchise | A group of AniDB anime joined by relations, shown as one show. The user monitors at this level. | Series | `franchise_id` (internal) |
| Entry | One AniDB anime inside a franchise, shown as one block. Blocks are ordered by air date. | Season | `aid` |
| Main line | Entries joined by Prequel/Sequel edges (TV, Web, long OVAs). They get season numbers used for absolute numbering and season-tagged search queries. Display order is unaffected. | Season numbers | — |
| Kind badge | TV, Movie, OVA, TV Special, Web, Music Video or Other, taken from the AniDB anime type | — | `kind` |
| Relation badge | Side story, Summary or Alt version, when that relation joined the entry | — | `relation_badge` |
| Extras | An entry’s own non-regular AniDB episodes, shown inside its block | Season 0, but per entry | — |
| Episode | One AniDB episode with a type and a number inside its entry. | Episode | `eid` |
| Episode type | AniDB type: 1 Regular, 2 Special (S), 3 Credit/OP-ED (C), 4 Trailer (T), 5 Parody (P), 6 Other (O). | Regular / Season 0 | `epno.type` |
| Absolute number | Running number of regular episodes across the main line (S2E1 of a 12+12 show is abs 13). Used to match releases that number continuously. | Absolute episode number | computed |
| AniDB file | AniDB’s record of one known release file (group, CRC, ed2k, size). | — | `fid` |
| Local file | A file on disk, linked to one or more episodes. | Episode file | `file_id` |
| Release group | AniDB group (e.g. SubsPlease, Erai-raws) used in preferences and matching. | Release group | `gid` |
| Shoko link | The mapping between a Sonoko franchise/entry/file and the Shoko group/series/file IDs. | — | `shoko_*_id` |
| Override | A user decision layered on the computed franchise (order, hide, pin, detach, main line, merge). | — | `override_id` |

### AniDB relation types

AniDB links anime with eleven relation types. Chained adds write both halves of a pair (Sequel↔Prequel, Side Story↔Parent Story, Summary↔Full Story), but the engine must still treat the graph as possibly one-sided.

| AniDB relation (from the entry’s side) | Joins the franchise by default? | Shown as |
| --- | --- | --- |
| Sequel / Prequel | Yes | Block in air-date order. TV/Web/long OVA also join the main line. |
| Side Story | Yes | Block in air-date order, “Side story” badge |
| Parent Story | Yes (walks up to the parent) | Block in air-date order |
| Summary | Yes | Block in air-date order, “Summary” badge |
| Full Story | Yes | Block in air-date order |
| Alternative Version | Configurable, default No | “Alt version” badge when joined, else its own franchise |
| Alternative Setting | No | Separate franchise, cross-linked |
| Same Setting | No | Separate franchise, cross-linked |
| Character (deprecated) / Other | No | Separate franchise, cross-linked |

### AniDB anime types

AniDB anime types are TV Series, OVA, Movie, Web, TV Special, Music Video and Other. The type sets the kind badge and the same-day tie-break order (TV Series first, Movie near the end). It also decides whether an entry can join the main line.

## System architecture

Sonoko is one process (a modular monolith) with one adapter per outside service. Domain modules never call Shoko, Prowlarr or a download client directly, and nothing in Sonoko calls AniDB. They go through the adapters, which own auth, retries, rate limits and version differences.

*Diagram: Sonoko reaches AniDB only through Shoko (System architecture · core modules, adapters and outside services)*

The franchise engine (highlighted) is the only module with no Sonarr equivalent. The other modules mirror Sonarr’s, re-keyed on AniDB IDs. Shoko and the download clients write to the same `/data` mount as Sonoko, so imports can use hardlinks and path maps stay simple.

### Request flows

| Flow | Path through the system |
| --- | --- |
| You import a series in Shoko | Shoko `SeriesAdded` → companion plugin queues the adjacent AniDB anime in Shoko → Shoko metadata events → Sonoko mirror → franchise engine |
| Add a franchise in Sonoko | UI → API → Shoko AniDB title search → plugin `franchise-graph` (or the mirror) → franchise engine → DB |
| Find a release | Magnifying glass or person icon → Prowlarr search → parser → decision engine → grab to SABnzbd or qBittorrent |
| Download completes | Client poll → hand-off: hardlink or move into a Shoko folder → `NotifyChangeDetected` → Shoko `release:saved` → grab **Verified** |
| Shoko finds, moves or deletes a file | SignalR event → mirror → episode status and duplicates |

## Franchise grouping engine

Each AniDB anime in a franchise is shown as its own block, laid out like a season in Sonarr. All blocks sit in one list ordered by air date: TV series, movies, OVAs, TV specials and web releases together, with no separate specials section. A movie that premiered while a show was airing follows that show. The user picks oldest-first or newest-first.

### Inputs

- `seed_aid`: the anime the user added, or a Shoko series’ AniDB ID during import.
- The cached relation graph: rows of `(aid, related_aid, type)` mirrored from Shoko, or fetched in one \`franchise-graph\` call when the companion plugin is installed.
- Cached anime facts: type, episode counts per type, start/end dates, titles, restricted flag.
- `FranchisePolicy` (global, overridable per franchise): which relation types join, size caps, tie-break order.
- The user’s overrides for any `aid` in scope.

### Algorithm

1. **Closure.** Breadth-first walk from `seed_aid` over *joining* edges: Sequel, Prequel, Parent Story, Side Story, Summary and Full Story, plus Alternative Version if the policy allows it. Follow each edge in both directions, because AniDB data can be one-sided. Related anime Shoko hasn’t cached are requested through Shoko (plugin \`fetch\`, or the refresh route) and join when they arrive.
2. **Guard rails.** Side Story and Summary edges are followed only one hop out from a prequel/sequel entry (`side_story_depth`, default 1). The walk stops at `max_entries` (default 80) and flags the franchise `needs_review`.
3. **Order by air time.** Each entry’s sort key is `(start_date, kind_rank, aid)`. `kind_rank` is TV Series 0, Web 1, OVA 2, TV Special 3, Movie 4, Music Video 5, Other 6, so when two entries start the same day the show comes first.
4. **Run rule.** An entry that premieres while another entry is airing (its start date falls inside that entry’s start–end range) is placed right after that entry. A movie released mid-season therefore follows its show and never lands between two blocks it doesn’t belong to. Start-date order already gives this in most cases. The rule makes it hold for same-day starts and for partial dates.
5. **Partial and missing dates.** A partial date (`2026-10-??`) sorts as the first day it could be and shows an “approx.” marker. Entries with no date yet (announced sequels) go after every dated entry.
6. **Main line (numbering only).** The prequel→sequel chain among TV Series, Web and OVAs with at least `ova_min_eps` regular episodes is the *main line*. Its entries get `season_number` 1..N in chain order. The number is used for `S02E05`-style search queries, absolute episode numbers and “monitor main line only”. It does **not** change display order.
7. **Badges.** Every block shows a kind badge (TV, Movie, OVA, TV Special, Web, Music Video, Other) from the AniDB anime type. If it is joined by Side Story, Summary or Alternative Version, it also shows a relation badge.
8. **Absolute numbers.** Walk the main line in chain order and give each regular episode (type 1) a running `absolute_number`.
9. **Apply overrides** in creation order. An override that points at an `aid` no longer in scope is kept but marked `orphaned`.
10. **Reconcile identity.** Match the computed layout to the stored franchise by its `anchor_aid`. When a recompute splits one franchise in two, the part holding the anchor keeps the ID and the other part becomes a new franchise with the same monitoring. A merge keeps the older ID. Both raise `franchise.restructured`.
11. **Diff and emit.** New entries inherit the franchise’s “monitor new entries” setting. Removed entries are soft-deleted if they have no files. Entries with files go to a `detached` state for review.

```pseudo
function buildFranchise(seed, graph, facts, policy, overrides):
  scope   = closure(seed, graph, joiningTypes(policy), policy.side_story_depth, policy.max_entries)
  ordered = sortBy(scope, e -> (startDate(e), kindRank(facts[e].type), e))
  ordered = applyRunRule(ordered, facts)            # mid-run premieres follow the airing entry
  main    = prequelSequelChain(scope, policy.main_line_types)
  layout  = Layout(blocks = ordered, seasonNumbers = enumerate(main, start=1))
  layout.absolute = runningRegularCount(main, facts)
  return applyOverrides(layout, overrides)
```

### Example (illustrative, fictional franchise)

| Block (oldest first) | Kind | Aired | Main-line season number |
| --- | --- | --- | --- |
| Example | TV | Apr–Sep 2020 | 1 |
| Example: The Movie | Movie | Aug 2020, during the TV run | — |
| Example OVA | OVA, 2 eps | Mar 2021 | — |
| Example 2nd Season | TV | Oct–Dec 2021 | 2 |
| Example Final (announced) | TV | no date yet | 3 |

Newest-first shows the same five blocks in reverse order.

### Inside a block

- The header shows the entry title, kind and relation badges, air range, an episode progress bar, a monitor toggle, and Search / Interactive search buttons, like a Sonarr season header.
- The episode table lists the entry’s regular episodes. Its own AniDB extras (specials S1…, credits C1…, trailers, parodies, others) follow in a collapsible **Extras** group inside the same block, never in a franchise-wide specials section.
- Columns are sortable. The episode order follows the block sort direction unless the user clicks a column header.

### Sort direction

- A single toggle on the franchise page switches **Newest first** and **Oldest first**.
- The default comes from Settings → UI (`franchise_sort`, default newest first, as in Sonarr). The last choice is remembered per franchise in `franchise.sort_direction`, where `NULL` means “use the default”.
- The API returns blocks in ascending `sort_order`. The front-end reverses them, so sort direction never changes stored data.

### Policy settings

| Setting | Default | Effect |
| --- | --- | --- |
| `join_alt_version` | false | Alternative Versions join the franchise with a relation badge instead of starting their own |
| `main_line_types` | TV Series, Web, OVA(≥ `ova_min_eps`) | Anime types that can join the main line |
| `ova_min_eps` | 6 | Regular-episode count for an OVA to join the main line |
| `kind_rank` | TV, Web, OVA, TV Special, Movie, Music Video, Other | Same-day tie-break order |
| `side_story_depth` | 1 | How far Side Story / Summary edges are followed |
| `max_entries` | 80 | Size cap before the franchise is flagged for review |

### User overrides

Overrides are stored per `aid`, never per position, so they survive new entries and re-sorting.

| Override | Example use |
| --- | --- |
| `order(aid, after_aid)` | Fix a wrong position caused by a bad AniDB air date |
| `main_line(aid, on\|off)` | Give a long OVA a season number, or take a recap off the main line |
| `merge_display(aid, into_aid)` | Show a split cour (“Part 2”) inside the previous block |
| `hide(aid)` | Drop music videos or recaps from view and monitoring |
| `pin(aid, franchise_id)` | Keep a spin-off inside the parent franchise |
| `detach(aid)` | Give a side story its own franchise |
| `cut_edge(aid, related_aid)` | Ignore a bad AniDB relation without editing AniDB |
| `title(franchise_id, text)` | Rename the franchise |

### Re-run triggers

The engine re-runs for a franchise when any of these happen:

- A cached anime in scope is refreshed and its relations or dates changed. This is how a newly announced sequel appears on its own.
- The user changes an override or the policy.
- A Shoko `metadata:series.*` event arrives for an anime in scope.
- A nightly sweep re-checks franchises with airing or upcoming entries.

### Optional TVDB/TMDB view

Some users want to compare with how Plex or Jellyfin number things. A read-only “TVDB view” can show the franchise using Shoko’s TMDB cross-references, or the community AniDB→TVDB mapping list. It never changes monitoring, search, ordering or numbering, which always stay AniDB-native.

## Data model

The schema has three layers. The **Shoko mirror** holds the AniDB and file facts Sonoko reads from Shoko. It is never edited by the user and can be rebuilt from Shoko at any time. The **library** holds franchises, monitoring and overrides. **Operations** covers grabs, the queue, jobs and sync cursors. Storage is a single SQLite file (WAL mode), to keep Sonoko light. Keys are AniDB IDs wherever one exists.

### Shoko mirror

```sql
CREATE TABLE anidb_anime (
  aid INTEGER PRIMARY KEY,
  type TEXT NOT NULL,                  -- tv_series | ova | movie | web | tv_special | music_video | other
  main_title TEXT NOT NULL,
  eps_regular INTEGER, eps_special INTEGER,   -- NULL = unknown / still airing
  start_date TEXT, end_date TEXT,      -- partial dates allowed: 2026-10-??
  restricted BOOLEAN NOT NULL DEFAULT 0,
  description TEXT, poster_url TEXT,   -- poster served through Shoko's image API
  shoko_series_id INTEGER,             -- NULL = cached by Shoko but not in the collection
  synced_at TIMESTAMP NOT NULL
);
CREATE TABLE anidb_title    (aid INTEGER, kind TEXT, lang TEXT, title TEXT, PRIMARY KEY (aid, kind, lang, title));
CREATE TABLE anidb_relation (aid INTEGER, related_aid INTEGER, type TEXT, PRIMARY KEY (aid, related_aid, type));
CREATE TABLE anidb_episode (
  eid INTEGER PRIMARY KEY, aid INTEGER NOT NULL REFERENCES anidb_anime,
  ep_type SMALLINT NOT NULL,           -- 1 regular 2 special 3 credit 4 trailer 5 parody 6 other
  ep_number INTEGER NOT NULL,
  title_en TEXT, title_romaji TEXT, air_date TEXT, length_min INTEGER,
  shoko_episode_id INTEGER, synced_at TIMESTAMP NOT NULL,
  UNIQUE (aid, ep_type, ep_number)
);
CREATE TABLE anidb_group  (gid INTEGER PRIMARY KEY, name TEXT, short_name TEXT);
CREATE TABLE shoko_folder (id INTEGER PRIMARY KEY, name TEXT, path TEXT NOT NULL,
                           drop_source BOOLEAN, drop_destination BOOLEAN, synced_at TIMESTAMP);
CREATE TABLE local_file (                              -- one row per Shoko file location
  id INTEGER PRIMARY KEY, shoko_file_id INTEGER NOT NULL, shoko_location_id INTEGER NOT NULL UNIQUE,
  path TEXT NOT NULL, size BIGINT NOT NULL, release_group TEXT, crc32 TEXT, version SMALLINT,
  quality TEXT, custom_format_score INTEGER, synced_at TIMESTAMP NOT NULL
);
CREATE TABLE local_file_episode (file_id INTEGER, eid INTEGER, percent SMALLINT DEFAULT 100, PRIMARY KEY (file_id, eid));
```

### Library

```sql
CREATE TABLE franchise (
  id INTEGER PRIMARY KEY, anchor_aid INTEGER NOT NULL UNIQUE,
  title TEXT NOT NULL, title_override TEXT, sort_title TEXT,
  monitored BOOLEAN NOT NULL DEFAULT 1,
  monitor_new_entries TEXT NOT NULL DEFAULT 'all',   -- none | main_only | all
  quality_profile_id INTEGER NOT NULL,
  target_folder_id INTEGER,             -- Shoko managed folder override; NULL = default placement rules
  sort_direction TEXT,                  -- NULL = user default | newest_first | oldest_first
  policy_json TEXT,                     -- per-franchise FranchisePolicy overrides
  needs_review BOOLEAN NOT NULL DEFAULT 0, added_at TIMESTAMP NOT NULL
);
CREATE TABLE franchise_entry (
  franchise_id INTEGER NOT NULL REFERENCES franchise ON DELETE CASCADE,
  aid INTEGER NOT NULL UNIQUE REFERENCES anidb_anime,  -- an anime belongs to one franchise
  kind TEXT NOT NULL,                   -- tv | web | ova | tv_special | movie | music_video | other
  relation_badge TEXT,                  -- side_story | summary | alt_version | NULL
  visibility TEXT NOT NULL DEFAULT 'shown',  -- shown | hidden | detached
  sort_date TEXT,                       -- start date used for ordering (partial dates allowed)
  sort_order INTEGER NOT NULL,          -- 1..N ascending by air time, after the run rule and overrides
  season_number INTEGER,                -- main-line index (absolute numbering, search queries); NULL off the main line
  merged_into_aid INTEGER,              -- display merge of split cours
  monitored BOOLEAN NOT NULL,
  PRIMARY KEY (franchise_id, aid)
);
CREATE TABLE franchise_override (
  id INTEGER PRIMARY KEY, franchise_id INTEGER, aid INTEGER, kind TEXT NOT NULL,
  payload_json TEXT NOT NULL, created_at TIMESTAMP NOT NULL, orphaned BOOLEAN DEFAULT 0
);
CREATE TABLE episode_state (
  eid INTEGER PRIMARY KEY REFERENCES anidb_episode,
  franchise_id INTEGER NOT NULL, absolute_number INTEGER,
  monitored BOOLEAN NOT NULL,
  status TEXT NOT NULL,                 -- unaired | missing | grabbed | have | ignored
  last_searched_at TIMESTAMP
);
```

### Operations

```sql
CREATE TABLE grab (
  id INTEGER PRIMARY KEY, franchise_id INTEGER, eids_json TEXT NOT NULL,
  release_title TEXT NOT NULL, protocol TEXT NOT NULL,          -- usenet | torrent
  prowlarr_indexer_id INTEGER, guid TEXT, info_hash TEXT, size BIGINT,
  client_id INTEGER NOT NULL, client_item_id TEXT,              -- SAB nzo_id or qBit info hash
  state TEXT NOT NULL,   -- grabbed | downloading | needs_target | placed | hashing | verified
                         -- | verified_other | unrecognized | failed | removed
  target_folder_id INTEGER, placed_paths_json TEXT,             -- where Sonoko put each file
  shoko_file_ids_json TEXT,                                     -- filled in by release:saved
  failure_reason TEXT, grabbed_at TIMESTAMP, completed_at TIMESTAMP,
  placed_at TIMESTAMP, verified_at TIMESTAMP
);
CREATE TABLE blocklist (id INTEGER PRIMARY KEY, franchise_id INTEGER, release_title TEXT, guid TEXT,
                        info_hash TEXT, reason TEXT, added_at TIMESTAMP);
CREATE TABLE history (id INTEGER PRIMARY KEY, at TIMESTAMP, event TEXT, franchise_id INTEGER, eid INTEGER, data_json TEXT);
CREATE TABLE job (id INTEGER PRIMARY KEY, kind TEXT, dedupe_key TEXT UNIQUE, payload_json TEXT,
                  priority SMALLINT, status TEXT, run_after TIMESTAMP, attempts SMALLINT, last_error TEXT);
CREATE TABLE sync_cursor (source TEXT PRIMARY KEY, value TEXT, updated_at TIMESTAMP);  -- shoko.files, shoko.signalr
```

The configuration tables (`quality_profile`, `quality_definition`, `custom_format`, `release_profile`, `delay_profile`, `download_client`, `prowlarr_config`, `shoko_config`, `path_map`, `notification`, `tag`) follow Sonarr’s shapes, so the ported UI and Sonarr exports work unchanged. Secrets (API keys, passwords) are stored encrypted with a key from `SONOKO_SECRET_KEY`.

### Invariants

- One `aid` belongs to at most one franchise (`franchise_entry.aid UNIQUE`).
- `sort_order` is dense from 1 over a franchise’s entries and ascending by air time. Sort direction is applied only when displaying.
- An entry whose `sort_date` falls inside another entry’s start–end range has a higher `sort_order` than that entry (the run rule), unless an `order` override says otherwise.
- `season_number` is set only for main-line entries and is dense from 1 in prequel→sequel order.
- `episode_state.status = have` exactly when at least one `local_file_episode` row covers the `eid` at 100%, or the partial-file rows for it add up to 100%.
- A duplicate is an `eid` with two or more covering files. It is computed by a view (`v_duplicate_episode`), never stored, so it can’t drift.

## Shoko Server integration

Shoko is Sonoko’s only source for AniDB data and for what each file on disk is. Sonoko mirrors what it needs from Shoko’s REST API, keeps that mirror current through Shoko’s SignalR events, and asks Shoko to fetch anything it hasn’t cached. The target is **Shoko Server v6.x, REST API v3**. The routes below were checked against the v6.0.1 tag (2026-12-05) and current `master`.

### Connection and auth

- Settings: base URL, a Shoko **admin** user, and a device name (`sonoko`). Admin is needed for the full episode list, AniDB refresh requests and the change-notify call.
- Get a token with `POST /api/auth` `{user, pass, device}`, or paste a token made in Shoko. Send it as the `apikey` header, and as `?apikey=` on the SignalR URL.
- Health check: `GET /api/v3/Init/Version`, plus `GET /api/v3/AniDB/BanStatus` so Shoko’s AniDB ban state shows on Sonoko’s health page.
- If Shoko is unreachable, Sonoko serves the last mirror read-only, pauses grabs and imports, and shows a banner.
- All calls go through a `ShokoClient` adapter with one method per use case. Version-specific routes stay inside it.

### AniDB data, through Shoko

| Need | Shoko call |
| --- | --- |
| Find an anime to add, including ones you don’t own | `GET /api/v3/Series/AniDB/Search?query=<q>&includeTitles=true` searches Shoko’s own copy of the AniDB title dump. `local=false` limits results to anime not in the collection. |
| Anime and episodes Shoko already has | `GET /api/v3/Series/AniDB?inCollection=true&includeRestricted=true` (every cached anime, owned or not), `GET /api/v3/Series/AniDB/{aid}/Episode` |
| An anime Shoko hasn’t fetched (a new sequel, a show you don’t own) | `POST /api/v3/Series/AniDB/{aid}/Refresh?downloadRelations=true&createSeriesEntry=false`. With the companion plugin installed, \`POST /api/plugin/sonoko/v1/fetch\` does this instead (next section). Shoko fetches it under its own AniDB rate limits. Sonoko waits for the `metadata:series.*` event, then reads it. |
| Relations | `GET /api/v3/Series/AniDB/Relations` (all, both directions), or `GET /api/v3/Series/AniDB/{aid}/Relations` |
| Release groups | `GET /api/v3/AniDB/ReleaseGroup` |

### Initial mirror

The initial mirror runs on first connection and again from **Settings → Shoko → Re-sync**. Every step pages through results and resumes from `sync_cursor` if interrupted.

| Step | Shoko call | Writes to |
| --- | --- | --- |
| 1. AniDB anime | `GET /api/v3/Series/AniDB?inCollection=true&includeRestricted=true&pageSize=250&page=n` | `anidb_anime`, `anidb_title` |
| 2. Relations | `GET /api/v3/Series/AniDB/Relations?pageSize=100&page=n` | `anidb_relation` |
| 3. Episodes | `GET /api/v3/Episode/AniDB?pageSize=1000&page=n` | `anidb_episode` |
| 4. Shoko series map | `GET /api/v3/Series?pageSize=0` → `IDs.Shoko` ↔ `IDs.AniDB` | `shoko_link` |
| 5. Files and locations | `GET /api/v3/File?pageSize=1000&include=XRefs,AbsolutePaths,ReleaseInfo` | `local_file`, `local_file_episode` |
| 6. Managed folders | `GET /api/v3/ManagedFolder` (drop source / destination flags, paths) | `shoko_folder` |
| 7. Franchises | Run the franchise engine for every collected anime not yet in a franchise | `franchise`, `franchise_entry`, `episode_state` |

When step 7 finds a relation to an anime Shoko hasn’t cached, it queues one Shoko refresh request for it. Shoko spreads those out within AniDB’s limits. The franchise gains the entry when Shoko’s event arrives, so the initial sync never waits on them.

### Live sync

Sonoko holds an open SignalR connection to `/signalr/aggregate?feeds=file,release,metadata`. Messages arrive as `<feed>:<event>`.

| Shoko event | Sonoko action |
| --- | --- |
| `file:detected` | Link the file to the waiting grab if the path matches its placed path |
| `file:hashed` | Mark the grab “Shoko hashing done” |
| `release:saved` | Fetch `GET /api/v3/File/{id}?include=XRefs,ReleaseInfo,AbsolutePaths` and upsert its file→episode links. Covered episodes become `have`. A grab waiting on this file becomes **verified**. |
| `release:removed` | Drop the file→episode links. Monitored episodes with no file left become `missing`. |
| `file:relocated` | Update `local_file.path`. Shoko moved it into its final folder. |
| `file:deleted` | Remove the `local_file` row and recompute episode status |
| `metadata:series.*` / `metadata:episode.*` | Refresh that anime or episode from Shoko. Re-run the franchise engine if relations or dates changed. |

If the socket drops, Sonoko reconnects with back-off and runs a **delta sweep** (`GET /api/v3/File` by update time back to `sync_cursor['shoko.files']`). A full re-sync also runs nightly (default 04:00).

### Missing and duplicates

- **Missing.** `GET /api/v3/MissingEpisodes/Series` and `GET /api/v3/MissingEpisodes/Series/{seriesID}/Episodes` give Shoko’s missing list for series you own. Entries with no Shoko series yet (a sequel you have none of) count every aired regular episode as missing. Shoko decides whether a file exists. Sonoko decides whether a missing episode is *wanted* (monitored).
- **Duplicates.** `GET /api/v3/DuplicateFiles/Series` and `GET /api/v3/DuplicateFiles/Series/{seriesID}/Episodes?includeReleaseInfo=true&includeMediaInfo=true` feed the Duplicates page and the duplicate badge on episode rows. The page shows each file with its group, quality, Sonoko’s custom-format score, and which file Shoko would keep.
- **Cleanup is never automatic.** The user picks “Keep best by Sonoko score” or “Keep Shoko’s choice” (`GET /api/v3/DuplicateFiles/FileLocationsToAutoRemove`). Deletion goes through Shoko (`DELETE /api/v3/File/Location/{locationID}`), so Shoko’s database stays consistent.

### Path mapping

Shoko, Sonoko and the download clients often run in different containers. A **path map** table (`remote_prefix → local_prefix`, per service) translates Shoko paths and client save paths into paths Sonoko can see. Setup checks every map with a real file round-trip before it is saved.

## Shoko companion plugin (Shoko.Plugin.Sonoko)

A small Shoko Server plugin makes sure Shoko already holds the AniDB data for every anime adjacent to what you import. When a series is added or its AniDB data refreshes, the plugin walks that anime’s AniDB relations. It filters them to the same relation types the franchise engine uses, and asks Shoko’s own AniDB service to fetch any related anime Shoko hasn’t cached. Sonoko then finds complete franchises in Shoko and never has to request AniDB data itself. The plugin is the one part not written in Rust, because Shoko v6 plugins are .NET 10 assemblies built against `Shoko.Abstractions`.

### Why not Shoko’s built-in setting

Shoko has **Always Download Related Anime** with a **Max Relation Depth** of 0–5 (default off, depth 1). It follows *every* relation type, including Other, Same Setting and Alternative Setting, so one import can pull in a whole loosely related universe. It also can’t tell Sonoko what it fetched. The plugin follows only franchise-joining relations, reports what it queued, and logs each decision. Leave the built-in setting off when the plugin is installed.

### Behaviour

1. **Trigger.** Subscribe to `IMetadataService.SeriesAdded` and `SeriesUpdated`. Act on new series, and on updates whose reason is an AniDB refresh. Ignore user-data and image-only updates.
2. **Walk.** From the series’ AniDB anime, read `ISeries.RelatedSeries` (each entry carries a `RelationType`). Follow only the enabled types: Sequel, Prequel, Side Story, Parent Story, Summary and Full Story by default, plus Alternative Version if enabled. Prequel/sequel chains are followed up to `chain_depth` hops (default 5, max 10). Side-story and summary edges are followed `side_depth` hops (default 1).
3. **Fetch.** For each related `aid` Shoko hasn’t cached, or has cached but is older than `stale_days` (default 30), call `IAnidbService.ScheduleRefreshOfAnimeByID(aid, AnidbRefreshMethod.Default)`. Never add `DownloadRelations` (it would follow every relation type) or `CreateShokoSeries` (it would add series you don’t own). Shoko’s queue applies AniDB’s rate limits.
4. **Guard rails.** Keep an in-memory and persisted set of requested `aid`s so nothing is queued twice within `stale_days`. Stop walking a component at `max_per_import` (default 40) requests and log a warning. While `IAnidbService` reports an HTTP ban (`BanOccurred`/`BanExpired`), pause and resume afterwards.
5. **Backfill.** A one-off scheduled action walks every series already in the collection, at low priority, so an existing library gets the same coverage. It can be re-run from the plugin’s settings page.
6. **Log.** Use the injected `ILogger<SonokoPlugin>` so every decision appears in Shoko’s log with the prefix `[Sonoko]`. That covers each walk (seed `aid`, edges followed and skipped by type), each refresh queued, each skip (already cached, depth limit, ban) and backfill progress. Info level shows one line per import. Debug shows every edge.

### Endpoints for Sonoko

The plugin registers its own controller under `/api/plugin/sonoko/v1`, authenticated with the same Shoko API key:

| Route | Returns | Used by Sonoko for |
| --- | --- | --- |
| `GET /status` | Plugin version, enabled settings, queue counts (requested, pending, done in the last 24 h), last backfill time, ban pause state | Detecting the plugin. Health page. |
| `GET /franchise-graph?aid=<aid>` | The filtered relation closure around `aid` in one response: nodes (`aid`, type, titles, start/end dates, regular and special episode counts, cached flag, Shoko series ID if owned) and typed edges | Building or re-building a franchise in one call instead of paging all relations |
| `POST /fetch?aid=<aid>` | 202 Accepted, after queuing that anime and its filtered neighbours | “Add franchise” for a show Shoko has never seen |
| `GET /pending` | `aid`s queued but not yet fetched, with queue time | Showing “waiting for AniDB data” on franchise pages |

### Settings (Shoko plugin settings page)

Enabled relation types, `chain_depth`, `side_depth`, `stale_days`, `max_per_import`, include Alternative Version, run backfill now, and a dry-run switch that logs what it would fetch without queuing anything.

### How Sonoko uses it

- At connect, Sonoko calls `GET /api/plugin/sonoko/v1/status`. If the plugin is present, the franchise engine reads `franchise-graph` and new-franchise adds go through `POST /fetch`.
- Without the plugin, Sonoko falls back to the REST calls in the Shoko section (`Series/AniDB/Relations` paging plus `Series/AniDB/{aid}/Refresh`). Features are the same. Initial sync is slower and the franchises fill in later.
- The plugin version and Sonoko’s expected range are checked at connect. A mismatch shows a health warning, not an error.

### Acceptance criteria

- Importing a series whose AniDB anime has a prequel, a sequel and an unrelated “Other” relation queues exactly the prequel and sequel.
- Re-importing the same series within `stale_days` queues nothing new and logs “already requested”.
- With dry-run on, no refresh is queued and the log lists what would have been.
- `franchise-graph` for a 5-entry fixture franchise returns 5 nodes and their typed edges in one response under 200 ms on a 1,500-series database.

## Indexers via Prowlarr

Sonoko talks to one Prowlarr instance and never to an indexer directly. Prowlarr keeps the indexer credentials, capability data and per-indexer limits. Sonoko asks it to search, reads the results, and sends the chosen release’s Prowlarr-proxied download link to its own download client.

### Connection

- Settings: Prowlarr URL and API key, sent as the `X-Api-Key` header.
- Health check: `GET /api/v1/system/status`, plus `GET /api/v1/indexer` and `GET /api/v1/indexerstatus` every 15 min to cache indexer name, protocol, priority, enabled flag and failure back-off. The indexer list in Sonoko is read-only. Indexers are managed in Prowlarr.
- Per indexer, Sonoko stores local settings only: *use for RSS*, *use for automatic search*, *use for interactive search*, extra category IDs, and a priority tiebreak.

### Search calls

| Purpose | Call |
| --- | --- |
| Free-text search across many indexers | `GET /api/v1/search?query=<q>&type=search&indexerIds=<ids>&categories=5070&limit=100` |
| Usenet-only or torrent-only | `indexerIds=-1` (all usenet) or `indexerIds=-2` (all torrents) |
| RSS / recent releases, per indexer | `GET /{indexerId}/api?t=search&cat=5070&apikey=<key>` (Newznab/Torznab feed with no query) |

Category **5070 (TV/Anime)** is the default. Users can add 5000 (TV) and 2000 (Movies) per indexer for indexers that file anime there. Results are normalised into a `ReleaseCandidate`: `guid`, `title`, `size`, `protocol`, `indexerId`, `downloadUrl`, `magnetUrl`, `infoHash`, `publishDate`, `seeders`, `leechers`, `categories`, `infoUrl`.

### Building anime queries

Anime indexers rarely support TVDB/TMDB ID search, so Sonoko searches by text. One search request becomes a small set of queries built from the entry’s titles and AniDB numbers:

1. **Titles.** The main romaji title, the official English title, and up to 2 short titles or synonyms that indexers actually use. Each franchise has an editable “search aliases” list, filled first from what matched before.
2. **Single episode.** `"<title> <NN>"` with the episode number zero-padded to 2 digits (3 when the entry has 100+ episodes). Parsing filters the results, so `- NN` and `E NN` forms don’t need their own queries.
3. **Later seasons.** Both the AniDB-native number (`"<S2 title> 05"`) and the absolute number (`"<franchise title> 17"`), plus `"<franchise title> S2 05"` when the franchise policy says groups use season tags.
4. **Season / batch.** `"<title> batch"`, `"<title> 01-12"` and `"<title>"` with no number. Used when several episodes of one entry are missing, or the entry has finished airing.
5. **Specials.** `"<title> OVA"`, `"<title> special"`, `"<title> movie"` for movie, OVA and special entries, plus the entry’s own title.

Fan-out is capped at 6 queries per search request (`max_queries_per_search`). Identical `(query, indexerIds, categories)` tuples are cached for 15 min so automatic and interactive searches don’t double-hit indexers.

### Search actions

The two Sonarr icons work the same way at every level:

| Where | Magnifying glass (automatic) | Person icon (interactive) |
| --- | --- | --- |
| Episode row | Search that episode and grab the best release that passes the profile | Show the Prowlarr results for that episode and let you pick one to grab |
| Entry panel header | Search every monitored missing episode in that entry. A batch is preferred when it covers at least `batch_min_coverage` of them. | Show results for the whole entry, batches and singles |
| Franchise toolbar: **Search Monitored** | Every monitored missing episode in the franchise | — |
| Wanted → Missing | Selected rows, or all | — |

The interactive search modal keeps Sonarr’s columns: protocol, age, title, indexer, size, peers, languages, quality, custom-format score, rejections (hover lists each reason) and a grab button. Releases mapped with low confidence carry an “uncertain” marker. A release can still be grabbed even if it was rejected, as in Sonarr.

### Automatic grabbing (optional, off by default)

- **RSS sync.** Every `rss_interval` (default 15 min) Sonoko pulls each RSS-enabled indexer’s feed through Prowlarr and grabs releases for monitored entries that are currently airing.
- **Missing sweep.** Once a day, searches up to `missing_sweep_batch` (default 25) monitored missing episodes, oldest search first.
- **Re-search on delete.** If Shoko reports a monitored episode’s last file deleted, search it again.

All three use the same decision engine as the magnifying glass. Each has its own switch in Settings → Indexers.

### Grab path

Sonoko downloads the NZB or `.torrent` from `downloadUrl` (which points at Prowlarr) and hands it to the client:

- **NZB:** fetch the bytes and send them to SABnzbd with `addfile`. That gives Sonoko a fixed `nzo_id` and a copy of the NZB for retry.
- **Torrent file:** fetch the bytes, compute the info hash locally, then upload to qBittorrent. Torrent-URL adds are processed asynchronously from qBittorrent 5.2 on (HTTP 202), so uploading the bytes is the only way to know the hash at grab time.
- **Magnet:** send the magnet URI. The hash is read from the `xt` parameter.

Indexer failures (HTTP 429/5xx, Prowlarr reporting the indexer disabled) are recorded on the cached indexer row. Sonoko skips that indexer until Prowlarr’s back-off ends.

## Release parsing and decision engine

Every release title goes through three stages: **parse** (string → structured fields), **map** (fields → franchise, entry and AniDB episode IDs, with a confidence score) and **decide** (accept or reject against the profile, with reasons). All three are pure functions with golden-file tests. Each rejection reason is shown in interactive search, like Sonarr.

### Parse

The parser is ported from Sonarr’s `Parser`, `QualityParser` and `LanguageParser` (149 regexes, run with `fancy-regex`). Anime-specific token rules are added for groups, CRCs, version tags and batch markers. It returns:

| Field | Examples it must handle |
| --- | --- |
| `group` | `[SubsPlease]`, `-VARYG` suffix, `(Erai-raws)` |
| `title_raw` | everything before the episode token, with dots and underscores turned into spaces |
| `episodes` | `05`, `- 05`, `E05`, `#05`, `05v2`, `05-06`, `01~12`, `S02E05`, `2x05`, `Ep.105` |
| `season_hint` | `S2`, `Season 2`, `2nd Season`, `II`, `Part 2`, `Cour 2` |
| `special_hint` | `OVA`, `OAD`, `SP`, `Special`, `Movie`, `NCOP`, `NCED`, `Recap`, `05.5` |
| `version` | `v2`, `v3` (later versions replace earlier ones from the same group) |
| `batch` | `Batch`, `Complete`, `01-12`, `[BD]` with no episode token |
| `resolution` | 480p, 576p, 720p, 1080p, 2160p, 1920x1080 |
| `source` | BD/BluRay/BDRip, WEB/WEB-DL/WEBRip, streaming tags (CR, ADN, NF, AMZN, B-Global, HIDIVE), TV/HDTV, DVD |
| `video` | x264/AVC, x265/HEVC, AV1, 10bit/Hi10P |
| `audio` | AAC, FLAC, Opus, AC3, EAC3, DTS, `Dual Audio`, `Multi-Audio` |
| `subs` | `Multi-Subs`, `ENG`, `[Eng Sub]`, `Raw`, `Hardsub` |
| `crc32` | `[1A2B3C4D]` |
| `flags` | `Uncensored`, `REPACK`, `PROPER`, `END`, `Remux` |

The parser test corpus starts with Sonarr’s 1,691 parser test cases, ported as insta snapshot files. It grows with an anime-specific set of at least 2,000 real release titles and a new case for every parse bug reported.

### Map to AniDB episodes

1. **Title → candidates.** Normalise `title_raw`: lower-case, fold accents, unify punctuation, drop season suffixes. Look it up in an alias index built from `anidb_title`, the franchise search aliases and **learned aliases** (title strings that led to a confirmed import). This gives zero or more `(franchise, entry)` candidates with a title score.
2. **Entry choice.** If the title matched an entry-specific title (the S2 entry’s own AniDB title), use that entry. If it matched the franchise title, use `season_hint`. With no hint, treat the number as **absolute** and walk the main line.
3. **Number → episode.**
   - A number that fits the chosen entry’s regular range maps to `(aid, type 1, n)`.
   - A number past that range, with no season hint, is tried as absolute across the main line. Example: `Title 17` with S1 = 12 episodes maps to S2 ep 5.
   - A `special_hint` maps to type 2 or a movie/OVA entry. `NCOP`/`NCED` map to type 3 and are ignored unless the user monitors credits.
   - Decimal numbers (`05.5`) map to the special that sits after ep 5 in Shoko’s or AniDB’s special placement, if known. Otherwise the release needs manual mapping.
4. **Group-and-CRC shortcut.** If `group` + `crc32` match a file Shoko already has (a mirrored `local_file` row), the release is a copy of a known file. Map it to the same `eid`s with confidence 1.0, and skip it unless it would replace a different file.
5. **Confidence.** Combine title score, how the number was resolved (native > season hint > absolute) and hash match into 0–1. Automatic grabs need ≥ `auto_grab_confidence` (default 0.85). Lower-confidence matches show only in interactive search, marked “uncertain”.

### Quality ladder (default)

Unknown → SDTV → DVD → HDTV-720p → WEB-720p → BD-720p → HDTV-1080p → WEB-1080p → BD-1080p → BD-1080p Remux → WEB-2160p → BD-2160p → BD-2160p Remux. Each quality has a size range in MB per minute of runtime. Runtime comes from the AniDB episode `length`, with a default of 24 min.

### Decision specifications

A release must pass every check, evaluated in this order so the cheapest rejections come first:

1. Not on the blocklist (`guid`, info hash, or exact title within the franchise).
2. Mapped with enough confidence to at least one monitored episode.
3. Not already grabbed or in a client queue for the same episodes at equal or better score.
4. Protocol allowed by the profile, and past any **delay profile** (e.g. wait 2 h for usenet or a preferred group).
5. Quality allowed by the profile and size within the per-minute range for that quality.
6. Release profile rules pass: *must contain*, *must not contain*, *ignored groups*.
7. Torrents: at least `min_seeders` (default 1). Usenet: within indexer retention.
8. Custom format score at or above the profile’s minimum.
9. **Upgrade rule.** If the episode already has a file, the new release must beat it on quality rank, then custom format score, then version (v2 beats v1 from the same group). The file must also still be below the profile cutoff, unless it is a same-group version bump.
10. **Batch rule.** A batch is accepted when it covers at least `batch_min_coverage` (default 50%) of the entry’s monitored missing episodes and doesn’t replace better existing files. Otherwise singles are preferred.

Among accepted releases the engine picks the best one by: quality → custom format score → protocol preference → indexer priority → seeders (torrent) or age (usenet, newer first) → size closest to the quality’s preferred size.

### Custom formats

Custom formats use Sonarr’s JSON shape (name, specifications: release title regex, release group, source, resolution, language, size). They can be imported from Sonarr exports or TRaSH Guides anime profiles. Sonoko adds two AniDB-aware conditions:

- `anidb_group_in`: the parsed group resolves to one of these AniDB `gid`s. This lets preferred-group lists survive name variants.
- `group_crc_known`: the release’s group and CRC match a file Shoko has already identified, which rewards releases Shoko will recognise straight away.

Defaults shipped: Dual Audio, 10bit, AV1, HEVC, BD Remux, WEB streaming source tags, Uncensored, v2+, Raw/Hardsub (negative), and Bad Release Groups (negative, user-editable).

### Acceptance criteria

- 99% of the corpus parses to the expected `group`, `episodes`, `resolution` and `source`.
- Absolute-number mapping is right for a fixture franchise of three entries (12 + 13 + 12 episodes) with and without season hints.
- Every rejection has a human-readable reason string shown in interactive search.

## Download clients: SABnzbd and qBittorrent

Both clients sit behind one `DownloadClient` interface, so the queue, import and failure logic is written once. Each grab is tracked by a client-side ID that Sonoko knows at the moment of the grab: SABnzbd’s `nzo_id` or the torrent info hash. Items are scoped to a Sonoko **category** so the app never touches downloads it didn’t start.

```pseudo
interface DownloadClient:
  test() -> Health                          # version, auth, category exists, paths visible
  add(release: ReleasePayload, opts) -> ClientItemId
  list() -> [ClientItem]                    # only items in Sonoko's category
  get(id) -> ClientItem
  remove(id, delete_data: bool)
  mark_failed(id)                           # SAB: move to failed history; qBit: remove + blocklist
  output_path(id) -> Path                   # after completion, before path mapping

ClientItem { id, name, status, progress, size, eta, output_path, error, seeding_done }
status  in { queued, downloading, paused, post_processing, completed, failed, warning, seeding }
```

### SABnzbd

| Concern | API (`/sabnzbd/api?apikey=…&output=json`) |
| --- | --- |
| Health | `mode=version` (no key), `mode=get_cats` to check the category exists |
| Add | `mode=addfile` (multipart, field `name`) with `cat=<sonoko cat>`, `nzbname=<release title>`, `priority`, `pp=-1`. The response holds `nzo_ids[0]`. |
| Queue | `mode=queue&cat=<cat>`: `nzo_id`, `status` (Downloading, Queued, Paused, Propagating, Fetching), `percentage`, `mb`, `mbleft`, `timeleft` |
| History | `mode=history&cat=<cat>`: `status` (Completed, Failed, Verifying, Repairing, Extracting, Moving, Running, …), `storage` (final path), `fail_message` |
| Remove | `mode=queue&name=delete&value=<nzo_id>&del_files=1`, or `mode=history&name=delete&value=<nzo_id>&archive=0` |

Priority mapping: *recently aired* → High (1), *backlog* → Normal (0), *upgrade* → Low (-1). These can be overridden per client.

Status mapping: Queued/Paused → `queued`/`paused`. Downloading/Fetching/Propagating → `downloading`. Verifying/Repairing/Extracting/Moving/Running → `post_processing`. Completed → `completed` (path = `storage`). Failed → `failed` (reason = `fail_message`).

### qBittorrent

| Concern | API (`/api/v2/…`) |
| --- | --- |
| Auth | `POST auth/login` with `Referer`/`Origin` set to the WebUI host. Keep whatever session cookie the server returns (`SID` or `QBT_SID_<port>`) and re-login on 403. A login failure returns 401 from v5.2.0. |
| Health | `app/version`, `app/webapiVersion`, `torrents/categories` |
| Add | `POST torrents/add` (multipart) with `torrents=<bytes>` or `urls=<magnet>`, `category=<cat>`, `tags=sonoko,grab-<grab_id>`, `stopped=false`, optional `savepath`, `contentLayout=Original`, `ratioLimit` / `seedingTimeLimit` from client settings. Accept 200 and 202 (5.2+). Treat 409/415 as failure. |
| List | `torrents/info?category=<cat>` (or `hashes=h1\|h2`): `hash`, `state`, `progress`, `eta`, `content_path`, `save_path`, `ratio`, `seeding_time` |
| Files | `torrents/files?hash=` to choose video files in a multi-file torrent |
| Remove | `POST torrents/delete` with \`hashes=\<h>&deleteFiles=true |

State mapping: `metaDL`, `queuedDL`, `stoppedDL` → `queued`/`paused`. `downloading`, `forcedDL`, `stalledDL` → `downloading`. `checkingDL`/`checkingUP`/`moving` → `post_processing`. `uploading`, `stalledUP`, `queuedUP`, `stoppedUP`, `forcedUP` → `completed` + `seeding`. `error`, `missingFiles` → `failed`.

**Seeding policy.** Completed torrents are imported by **hardlink** (or copy when hardlinks are impossible) so seeding can continue. Sonoko removes a torrent only when the client’s ratio or seeding-time limit is met *and* the import succeeded, and only if “Remove completed” is on for that client.

### Queue polling and failure handling

- Poll each client every `client_poll` (default 30 s while anything is active, 5 min when idle). Each poll reconciles client items with `grab` rows by ID.
- An item in the category with no `grab` row (added by hand) is shown as **unknown** and can be mapped by hand.
- **Stalled torrents.** No progress for `stall_timeout` (default 6 h) with 0 seeds marks the grab `failed: stalled`.
- **On failure:** blocklist the release (`guid` + info hash), remove it from the client (delete data for usenet; torrents per setting), write history, and re-run a search for the same episodes if “redownload failed” is on (default on).
- A grab that disappears from the client without completing is marked `removed`. Its episodes go back to `missing`, with no blocklist entry.

### Acceptance criteria

- Both adapters pass one shared contract test suite against real containers (SABnzbd 4.x/5.x, qBittorrent 4.6 and 5.x) in CI.
- A grab’s client ID is known and stored before the add call returns, for every payload type (NZB, `.torrent`, magnet).

## Hand-off to Shoko and import verification

Sonoko’s work on a grab ends only when Shoko confirms the file. It places each finished download in a Shoko managed folder, tells Shoko to look, and tracks the grab until Shoko has linked the file to the expected AniDB episodes. Sonoko never renames or organises files. Shoko’s renamer and relocation rules decide the final name and place.

### Where the file goes

Sonoko picks the target folder from these rules, in order:

1. **Franchise override.** A managed folder chosen in the franchise’s Edit dialog.
2. **Shoko drop source** (default). A managed folder Shoko flags as Drop Source (`GET /api/v3/ManagedFolder`). Shoko identifies the file, then relocates it to its destination folder using your Shoko rules.
3. **Next to existing files** (option). If Shoko already has files of that AniDB anime, use the folder holding most of them, taken from the mirrored file locations. Shoko identifies the file in place.

If no rule gives a folder (no drop source and no existing files), the grab waits in **needs target** and the queue asks you to pick a managed folder. Inside a drop source, each grab gets its own sub-folder (`<grab id> <release title>/`) so batch files stay together until Shoko moves them.

### Steps after a download completes

1. **Collect.** Map the client’s output path through the path map and list video files (`.mkv .mp4 .avi .m2ts .webm`). Skip samples (under 40 MB or `sample` in the name) and `NCOP`/`NCED` extras unless monitored.
2. **Sanity check.** Parse each filename and compare it with the grab’s episodes. This only catches plainly wrong downloads, such as a different show. Shoko’s hash match is the final word.
3. **Transfer.** Torrents use a hardlink (copy if hardlinks are impossible), so seeding continues even after Shoko moves the file. Usenet downloads are moved.
4. **Notify.** Call `POST /api/v3/ManagedFolder/NotifyChangeDetected` with `{"path": "<absolute path>", "updateMylist": true}` so Shoko picks the file up straight away.
5. **Verify.** Follow Shoko’s events for that path until the grab reaches a final state (below).

### Grab states

| State | Meaning | Episode row status icon |
| --- | --- | --- |
| Grabbed | Sent to SABnzbd or qBittorrent | Clock |
| Downloading | In the client, with progress | Download arrow with % |
| Needs target | No managed folder could be chosen | Folder with a question mark |
| Placed | In a Shoko folder, notify sent | Hourglass |
| Hashing | Shoko sent `file:hashed` | Spinning hourglass |
| **Verified** | Shoko sent `release:saved` linking the file to the grab’s episodes | Green check. Tooltip: group, quality, Shoko file ID, final path. |
| Verified, other episodes | Shoko linked the file to episodes the grab didn’t target | Yellow check, plus an entry in Review |
| Unrecognized | No `release:saved` within `shoko_identify_timeout` (default 2 h). Shoko may still be waiting on AniDB. | Red question mark. Actions: notify again, open in Shoko, blocklist and search again. |
| Failed | Client failure, or the CRC in the name doesn’t match | Red X |

### Upgrades and replaced files

When a verified file is an upgrade, the old file is left alone by default. The episode shows the duplicate badge, and the Duplicates page pre-selects “Keep best”. The option **Remove replaced file after verification** (default off) deletes the old file through Shoko (`DELETE /api/v3/File/Location/{locationID}`).

### Acceptance criteria

- A grab placed in the drop source reaches Verified with no user action once Shoko identifies it.
- A file Shoko links to different episodes than the grab targeted is flagged, never silently accepted.
- Sonoko writes no file outside a Shoko managed folder.

## Jobs, scheduling and events

All background work runs as rows in the persistent `job` table, processed by an in-process worker pool. Jobs survive restarts, are de-duplicated by `dedupe_key`, and retry with exponential back-off (30 s → 1 h, at most 8 attempts). Each external service has its own concurrency lane so a slow AniDB queue never blocks imports.

### Worker lanes

| Lane | Concurrency | Jobs |
| --- | --- | --- |
| `shoko` | 2 | initial mirror pages, file refresh, re-sync, notify, fetch requests |
| `indexer` | 3 | Prowlarr search, optional RSS pull |
| `client` | 2 | add, poll, remove |
| `handoff` | 2 | collect, transfer, verify timeouts |
| `engine` | 1 | franchise recompute, episode-state refresh |
| `housekeeping` | 1 | cleanup, backups, log rotation |
| `artwork` | 1 | checking, filling in and setting artwork |

### Scheduled tasks (defaults, editable under System → Tasks)

| Task | Interval |
| --- | --- |
| Download client poll | 30 s while anything is active, 5 min when idle |
| Verification timeout check | 5 min |
| Shoko full re-sync | 24 h at 04:00 |
| Indexer status refresh | 15 min |
| RSS sync (optional, off by default) | 15 min |
| Missing sweep (optional, off by default) | 24 h |
| Database backup | 7 days (keep 4) |
| Housekeeping (orphan rows, history over 180 days) | 24 h |

### Internal events

Modules publish typed events on an in-process bus, and the UI gets them over the WebSocket at `/api/v3/ws`. The core events are `franchise.added`, `franchise.restructured`, `entry.added`, `episode.status_changed`, `release.grabbed`, `download.progress`, `download.completed`, `download.failed`, `handoff.placed`, `handoff.verified`, `handoff.unrecognized`, `shoko.sync_progress`, `shoko.unreachable`, `health.changed`.

### Notifications

Outbound notifications are limited to On Grab, On Verified, On Unrecognized, On Download Failure and On Health Issue. They go out as a generic webhook (Sonarr-compatible payload plus AniDB and Shoko IDs) or to Discord. Media-server rescans are left to Shoko.

## Web UI (ported from Sonarr) and API

The front-end is Sonarr’s React + TypeScript UI, ported wholesale, rebranded, and stripped of pages Sonoko has no job for. To keep the port cheap, the backend serves **Sonarr-shaped API resources** wherever a concept matches. A franchise is served as Sonarr’s `series` resource, each AniDB entry as one of its `seasons`, and AniDB episodes as `episode` resources. Extra fields (`aid`, `eid`, `kind`, `relationBadge`, `airRange`, `grabState`) are added rather than renaming Sonarr’s. Most Sonarr components then work with small changes.

### Franchise page, mapped from Sonarr’s series page

| Sonarr element | In Sonoko |
| --- | --- |
| Header chips: runtime, rating, genre, years, path, size, quality profile, Monitored, status, language, network, Links, Tags | The same chips. Network becomes the AniDB studio. Path shows the Shoko folder(s) holding the files. Footer reads “Metadata is provided by AniDB via Shoko”. |
| Toolbar: **Refresh & Scan** | **Refresh from Shoko**: re-mirror this franchise and re-run the franchise engine |
| **Search Monitored** | Unchanged: automatic search for every monitored missing episode |
| **Preview Rename**, **Manage Episodes** | Removed, because Shoko owns files. Replaced by **Open in Shoko**. |
| **History**, **Series Monitoring**, **Edit**, **Delete** | History of grabs and verifications. Monitoring options: all, future, missing, main line only, none. Edit adds the target-folder override and the Layout editor. Delete removes the franchise from Sonoko only and never touches files. |
| **Collapse All** | Kept, next to the new **Newest first / Oldest first** toggle |
| Season panel: “Season 1” with a “0 + 1 / 12” badge | Entry panel: AniDB title, kind badge (TV, Movie, OVA…), air range. Badge = files Shoko verified + downloading / aired regular episodes. |
| Panel icons: search, person, preview rename, manage episodes, history | Search (automatic), person (interactive), history. Rename and manage are removed. |
| Episode row: bookmark, #, title, “Series Finale” badge, air date, status, row search and person icons | The same. # is the AniDB episode number, with an optional absolute-number column. Status uses the grab-state icons (missing, downloading %, placed, verified ✓, unrecognized). A duplicate badge shows when Shoko reports more than one file. |

### Pages

| Sonarr page | Sonoko |
| --- | --- |
| Series | **Kept** as the franchise library (poster, overview and table views) |
| Add New | **Kept.** Searches Shoko’s AniDB titles and previews the franchise layout before adding. |
| Library Import | **Removed.** The initial Shoko mirror replaces it. |
| Calendar | **Kept**, from AniDB air dates |
| Activity: Queue, History, Blocklist | **Kept.** The queue shows grab states up to Verified, and a target picker for “needs target”. |
| Wanted: Missing, Cutoff Unmet | **Kept.** Missing comes from Shoko plus monitoring. |
| — | **New: Duplicates** (from Shoko) and **Review** (unrecognized imports, other-episode matches, restructured franchises, orphaned overrides) |
| Settings | **Kept:** Profiles, Quality, Custom Formats, Indexers (Prowlarr, read-only list), Download Clients, Shoko, UI, General. **Removed:** Media Management, Metadata, Import Lists. **Connect** is cut to webhook and Discord. |
| System | **Kept:** Status, Tasks, Logs, Updates, plus Shoko, plugin and AniDB-ban health |

### REST resources

| Resource | Routes (under `/api/v3`, Sonarr-compatible where noted) |
| --- | --- |
| Franchises (Sonarr `series`) | `GET/POST /series`, `GET/PUT/DELETE /series/{id}`, `GET /series/lookup?term=` (proxied to Shoko’s AniDB search), `POST /series/{id}/recompute` |
| Overrides | `GET/POST /series/{id}/override`, `DELETE /override/{id}` |
| Episodes | `GET /episode?seriesId=`, `PUT /episode/monitor` |
| Search and grab | `POST /command` (`EpisodeSearch`, `SeasonSearch`, `SeriesSearch`, `MissingEpisodeSearch`), `GET /release?episodeId=` or `?seasonAid=` (interactive), `POST /release` (grab) |
| Queue and history | `GET /queue`, `DELETE /queue/{id}?blocklist=`, `POST /queue/{id}/target`, `POST /queue/{id}/renotify`, `GET /history`, `GET/DELETE /blocklist` |
| Wanted, calendar | `GET /wanted/missing`, `GET /wanted/cutoff`, `GET /calendar` |
| Duplicates and review | `GET /duplicates`, `POST /duplicates/resolve`, `GET /review` |
| Profiles | `/qualityprofile`, `/qualitydefinition`, `/customformat`, `/releaseprofile`, `/delayprofile`, `/tag` |
| Integrations | `/config/prowlarr`, `/config/shoko`, `/downloadclient`, `/indexer` (read-only), `/shoko/folder`, `/pathmap` |
| System | `/system/status`, `/health`, `/system/task`, `/log`, `/system/backup` |

Authentication uses an `X-Api-Key` header or a session cookie. Live updates go over a WebSocket at `/api/v3/ws`. An OpenAPI 3.1 file is generated from the code.

## Configuration, security and deployment

Sonoko ships as one small Docker image: a static Rust binary plus the built Sonarr-derived front-end. There is no `ffprobe`, no hashing tool and no metadata scraper, because Shoko does all of that. It runs as a non-root user and keeps all state in `/config`. The companion plugin ships separately as a Shoko plugin package.

### Language and Sonarr code reuse

Sonoko is a new Rust codebase that *ports* the useful parts of Sonarr rather than forking it. Sonarr’s biggest savings (its release parser, 1,691 parser test cases, quality and custom-format definitions, and its React front-end components) carry over to any language. The parts that would need a C# fork are the ones most tied to TVDB seasons. Porting any Sonarr code or test data makes Sonoko a derivative work, which is why it is GPL-3.0.

Measured on Sonarr `develop` (2026-12-07). “Tied to the TVDB model” counts files that reference `SeasonNumber`, `TvdbId`, scene mappings or the `Series` type. It is a grep count, so treat it as approximate.

| Sonarr area | Size (non-blank lines, C#) | Files tied to the TVDB model | Value to Sonoko |
| --- | --- | --- | --- |
| Release parser (titles, quality, language) | 3,738 lines, 149 regexes | 11 of 29 | **High.** Port the regexes and the 1,691 parser test cases (172 of them absolute-numbered anime). |
| Qualities, profiles, custom formats | 2,620 | 4 of 57 | **High.** Port definitions and the JSON schema so Sonarr/TRaSH exports import as-is. |
| Decision engine | 2,902 lines, 39 specifications | 29 of 54 | **Medium.** Reuse the list and order of checks. Rewrite them against AniDB episodes. |
| SABnzbd + qBittorrent clients | 2,835 | 1 of 35 | **Medium.** The APIs are small, but Sonarr’s code records years of client quirks. |
| Series / season / episode model | 3,064 | 31 of 46 | **None.** Replaced by the franchise engine. |
| Media files, organizer, import | 8,486 | 43 of 131 | **Low.** Sonoko’s import pipeline (Shoko hand-off) is different. |
| Database layer and migrations | 12,787 | 61 of 289 | **None.** Different schema. |
| Front-end (React + TypeScript) | 78,419 | — | **Very high: ported wholesale.** Queue, history, settings forms, interactive search and tables port into Sonoko’s React UI whatever the backend language. |

About 96,000 lines of Sonarr’s core are C#. Roughly half of Sonoko’s design (Shoko sync, companion plugin, franchise engine, AniDB-number mapping, Shoko hand-off) has no Sonarr equivalent in any option.

| Option | What you get on day one | What it costs | Verdict |
| --- | --- | --- | --- |
| Fork Sonarr (C#) | A running app: UI, clients, profiles, queue, history, notifications | Re-keying Series/Season/Episode on AniDB runs through the database, decision engine, media files, notifications, API and front-end. Upstream merges get harder over time. C# instead of your current toolchain. | Fastest first demo, slowest route to the AniDB-native design |
| **Rust, porting from Sonarr** (chosen) | Parser regexes: all 144 compile unchanged in `fancy-regex` (tested). Plus the test corpus, quality/CF definitions and React components. | Adapters, engine and database written fresh | Matches your current toolchain. One static binary, low memory. The compiler catches mistakes coding agents make. |
| Python, porting from Sonarr | The same ports. 142 of 144 regexes compile with the `regex` module (stdlib `re` rejects .NET named groups). | The same fresh work. More runtime errors reach testing. Larger image. | Fastest to iterate on, but off your toolchain |

The standard Rust `regex` crate compiled only 33 of the 144 patterns, because Sonarr relies on look-around (83 lines with look-behind and 107 with look-ahead in `Parser.cs`). The parser crate therefore uses `fancy-regex` for ported patterns and `regex` for new ones.

### Backend stack

| Concern | Choice |
| --- | --- |
| Language / runtime | Rust stable (2024 edition), tokio |
| Web framework | axum + tower-http, serving the built front-end as static files |
| Database | sqlx with compile-time-checked queries on SQLite (WAL). `sqlx migrate`. |
| HTTP client | reqwest (rustls), with per-host connection limits |
| Shoko live events | tokio-tungstenite plus a small SignalR JSON-hub client: negotiate, handshake, then messages separated by the 0x1E record character |
| Release-name regexes | fancy-regex for the ported Sonarr patterns, regex for new ones |
| Torrent info hash | lava\_torrent or a small bencode parser, for hashing `.torrent` bytes before upload |
| API docs | utoipa → OpenAPI 3.1 |
| Front-end | Sonarr’s React + TypeScript app, built with its existing toolchain and embedded in the binary |
| Companion plugin | C# on .NET 10 against `Shoko.Abstractions` (separate repository and release) |
| Testing | cargo test, insta snapshots for parser golden files, testcontainers for SABnzbd, qBittorrent and Shoko contract tests |

The backend is a Cargo workspace with one crate per section of this document: `sonoko-franchise`, `sonoko-shoko`, `sonoko-prowlarr`, `sonoko-clients`, `sonoko-parser`, `sonoko-decision`, `sonoko-handoff`, `sonoko-jobs` and `sonoko-api`, plus the `sonoko` binary. Only adapter crates depend on reqwest, so the dependency graph itself enforces “no network calls outside adapters”. The franchise, parser and decision crates have no I/O dependencies at all.

### Container

```yaml
services:
  sonoko:
    image: ghcr.io/<owner>/sonoko:latest
    environment:
      - PUID=1000
      - PGID=1000
      - TZ=America/New_York
      - SONOKO_SECRET_KEY=<32+ random bytes, base64>
    volumes:
      - ./sonoko:/config
      - /mnt/data:/data          # one shared mount for downloads + library so hardlinks work
    ports:
      - 8995:8995
    restart: unless-stopped
```

`/config` holds `sonoko.db`, `config.yaml` (bootstrap settings only: port, URL base, log level, auth method), logs and backups. All other settings live in the database and are edited in the UI. Posters are proxied from Shoko’s image API, not stored.

### Security

- **Authentication is required by default** (forms login, bcrypt). “Disabled for local addresses” is opt-in. The API key is generated on first run and can be rotated.
- Secrets for Prowlarr, SABnzbd, qBittorrent and Shoko are encrypted at rest (AES-GCM, key from `SONOKO_SECRET_KEY`) and never returned by the API. The UI shows `********` and only accepts new values.
- Outbound calls go only to the configured Shoko, Prowlarr, SABnzbd and qBittorrent hosts. There are no AniDB calls and no telemetry.
- Download URLs from Prowlarr contain its API key. They are never logged in full and are redacted in history.
- CSRF protection on cookie sessions. Strict CORS (same origin) by default.
- Path safety: every file write is resolved and checked to sit inside a Shoko managed folder known from the mirror.

### Observability

- Structured JSON logs with request IDs, rotated daily (keep 14). Debug and trace levels can be switched at runtime.
- A `/health` endpoint plus UI health checks: Shoko reachable with SignalR connected, companion plugin present and in the expected version range, Shoko’s AniDB ban state, Prowlarr reachable, every client reachable with its category present, a Shoko drop source configured, path maps resolving.
- An optional Prometheus `/metrics` endpoint: queue depth per lane, grabs, verifications, unrecognized imports and failures.

### Importing settings from Sonarr

A one-time import reads a Sonarr backup or the Sonarr API. It copies quality profiles and definitions, custom formats, release profiles, delay profiles, download clients and tags. Series are not imported, because franchises come from Shoko.

## Roadmap and milestones

Build the Shoko mirror, the companion plugin and the franchise view (M0–M1) before any search or download code. That proves the AniDB-native layout on your real Shoko collection while it is still cheap to change. Each milestone ends at a gate that must pass before the next starts, so a coding agent can take one milestone per work order.

*Diagram: The Shoko mirror and franchise view come before any downloading (Roadmap · 5 milestones with exit gates)*

M1 is highlighted because it carries the most design risk. If the franchise layouts look wrong on a real Shoko collection, fix the engine and policy defaults before M2.

### Work-order guidance for coding agents

- Give one milestone per agent session, with this document and the gate criteria as the definition of done.
- Every adapter (AniDB, Shoko, Prowlarr, SABnzbd, qBittorrent) is written against recorded fixtures first, then against live containers in CI.
- The franchise engine and parser are pure functions. Write their golden-file tests before the implementation.
- No milestone may add a direct network call outside its adapter package. The crate dependency graph enforces this.

### Future features

These are planned but not scheduled. Each needs its own design pass before a milestone takes it.

#### Seeding what Shoko already has (reverse hardlinks)

Re-seed files that are already in Shoko's collection from the torrent they came from (or a matching one), without downloading them again, and use the torrent's piece hashes to find and repair damaged files.

1. **Find the torrent.** For an episode Shoko has, find a release whose files match it: Shoko's ED2K and CRC hashes and file sizes, the release group and CRC in the file name, Anime Tosho's AniDB file ID (`anidb_fid`), or a torrent the user picks. Fetch its `.torrent` file; a magnet link is not enough, since the file list and piece hashes are needed before anything is added.
2. **Add it stopped.** Add the torrent to the download client paused, with its category and save path, so the client does not start downloading into empty files.
3. **Hardlink Shoko's files into the download path.** For each file in the torrent, hardlink the matching file from Shoko's managed folder into the torrent's save path. Shoko may have renamed the file or put it in a different folder: then point the torrent at the hardlink's name instead, by renaming the file inside the client (qBittorrent's `renameFile`, or `setLocation` for the whole torrent) rather than renaming Shoko's file. Files the torrent holds that Shoko lacks (extras, other episodes of a batch) are left for the client to download, or deselected.
4. **Recheck.** Have the client recheck the torrent against its piece hashes.
5. **Repair by finishing the download.** If the recheck finds damaged or missing pieces, resume the torrent so the client downloads only those pieces, repairing the file in place. Because the file is a hardlink, the repair also fixes Shoko's copy. Tell Shoko to rehash the file afterwards, so its hashes and AniDB match stay correct. If too much is damaged (a threshold), ask before downloading.
6. **Seed under a chosen policy**, per franchise or globally:
   - **Ratio or seeding-time limit, then dissolve:** seed until a ratio or a time is reached, then remove the torrent from the client and delete the hardlink in the download path. Shoko's file is untouched.
   - **Leave it dormant:** stop the torrent after the recheck (and any repair) but keep it, with its hardlinks, in the client, so it can be resumed or rechecked later.

Constraints:

- Hardlinks need the download path and Shoko's managed folder on the same filesystem. Otherwise the feature is unavailable for that folder; it never copies, since a copy would double the disk use and the repair would not reach Shoko's file.
- It only applies when torrents are hardlinked. With "Torrents: Move" set, it is turned off, since the user has chosen not to keep files in the download client.
- A repair changes a file in Shoko's collection, so it must be visible: the queue shows each file's recheck result and any repair, and history records them.
- Cross-seeding the same files under other trackers' torrents is out of scope here, but would build on the same steps.

## Risks and open questions

The biggest risk is dependence on Shoko’s API and plugin interfaces, which change between major versions. Version probes, one adapter per Shoko major version and contract tests pinned to Shoko tags keep that contained. The second biggest is matching release names to AniDB numbering. A large test corpus and Shoko’s verification step keep that honest.

### Risks

| Risk | Impact | Mitigation |
| --- | --- | --- |
| Shoko is unreachable | No grabs or hand-offs | Read-only mode with a banner. Queued work resumes when Shoko returns. |
| Shoko REST routes change between majors (v5 → v6 changed routes) | Sync breaks after a Shoko upgrade | Version probe at connect, `ShokoClient` adapter per major version, contract tests pinned to Shoko tags |
| `Shoko.Abstractions` changes break the plugin | Adjacent anime stop being fetched | Plugin built per Shoko release with a declared compatible range. Sonoko falls back to the REST refresh route. |
| Large universes produce unwieldy franchises | Confusing UI, wrong monitoring | Plugin relation filter and `max_per_import`, `side_story_depth`, review flag, layout editor |
| AniDB splits cours into separate anime | Users expect TVDB-style seasons | Display-merge override, absolute numbering underneath |
| Release groups number later seasons inconsistently | Wrong episode grabbed | Confidence threshold, learned aliases, Shoko verification flags “verified, other episodes” |
| Shoko relocates a file a torrent is still seeding | Seeding breaks | Torrents are always hardlinked into Shoko’s folder, never moved |
| Containers see different paths | Hand-offs fail | Path maps checked with a real file round-trip at setup, plus health checks |
| qBittorrent async adds (202) hide the info hash | Grab can’t be tracked | Always upload `.torrent` bytes and hash them locally, tag `grab-<id>` as a backup lookup |
| Sonarr front-end keeps evolving upstream | Port drifts from upstream | Port once from a pinned commit, keep Sonarr-shaped API resources, cherry-pick fixes deliberately |

### Open questions

Answered while building:

| Question | Answer |
| --- | --- |
| 1. Automatic grabbing | Off until turned on |
| 2. Default target folder | Shoko's drop folder. **Place Next to Existing Files** is a setting |
| 3. Minimum Shoko version | 6.0 |
| 4. Alternative versions | Kept separate. The plugin can fetch them if told to |
| 5. Replaced files | **Remove Replaced Files** is a setting, off by default |
| 6. Multi-user | One account |
| 7. Plugin distribution | From this repository, and from Sonoko itself |

As first asked:

1. **Automatic grabbing.** RSS sync, the daily missing sweep and re-search-on-delete are off by default, so v1 only grabs when you click. Should any be on by default?
2. **Default target folder.** Shoko drop source (Shoko relocates by your renamer) or next to existing files?
3. **Minimum Shoko version.** Support v6.x only, or also v5.3.x through a second adapter? (The plugin would need a separate build for v5.)
4. **Alternative Versions.** Join remakes and re-tellings to the original franchise by default, with an “Alt version” badge, or keep them separate as proposed?
5. **Replaced files.** Should “Remove replaced file after verification” default to on?
6. **Multi-user.** Is one admin user enough for v1?
7. **Plugin distribution.** Ship the plugin from the same repository as Sonoko, or separately through Shoko’s plugin repository?

## Sources

- [Shoko Server source](https://github.com/ShokoAnime/ShokoServer): API v3 controllers, SignalR feeds, `Shoko.Abstractions` plugin interfaces (`IMetadataService`, `IAnidbService`, `AnidbRefreshMethod`) and AniDB settings, checked at tags v6.0.1 and v5.3.3 and at `master`
- [Sonarr source](https://github.com/Sonarr/Sonarr) (`develop`, 2026-12-07): parser, decision engine, front-end sizes and regex tests measured for the reuse table
- [AniDB relations](https://wiki.anidb.net/Content:Relations): relation types and definitions
- [AniDB UDP API Definition](https://wiki.anidb.net/UDP_API_Definition): episode type codes
- [Prowlarr search](https://wiki.servarr.com/prowlarr/search): `/api/v1/search` parameters and per-indexer Newznab/Torznab endpoints
- [SABnzbd API (5.2)](https://sabnzbd.org/wiki/configuration/5.2/api): addurl/addfile, queue, history, delete
- [qBittorrent WebUI API (5.0)](<https://github.com/qbittorrent/qBittorrent/wiki/WebUI-API-(qBittorrent-5.0)>): auth, `torrents/add` (including 5.2 response codes), `torrents/info`, `torrents/delete`
