# Reference

For people who script Sonoko, run it in unusual ways, or work on it.

- [How it works](#how-it-works)
- [Environment variables](#environment-variables)
- [API](#api)
- [Commands](#commands)
- [Build and test](#build-and-test)
- [The code](#the-code)

## How it works

```text
AniDB ── Shoko Server ──(copy + live events)── Sonoko ── Prowlarr, Anime Tosho, RSS feeds
              │  ▲                               │  └─── qBittorrent, SABnzbd
              │  └──(finished files, groups)─────┘
              └── Shokofin ── Jellyfin ──(artwork, collections)── Sonoko
```

- **The copy.** Sonoko keeps what Shoko knows in its own SQLite database: every anime Shoko has data on, with titles, relations
  and episodes, plus files and managed folders. The first copy can be interrupted and goes on where it stopped. After that Sonoko
  follows Shoko's live events, checks files again after each reconnect, and copies everything once a day.
- **Franchises** are computed from that copy, and your overrides are applied on top. Related anime Shoko lacks are asked for
  through [the plugin](plugin.md).
- **Jobs.** Searches, syncs and scheduled tasks run in a queue kept in the database, so a restart loses none.
- **Files.** Sonoko writes only in Shoko's managed folders and the check folders. An episode counts as there when Shoko links a
  file to it.

## Environment variables

| Variable | Sets |
| --- | --- |
| `SONOKO_CONFIG_DIR` | The config folder. Default: `/config` if it exists, else `./config` |
| `SONOKO_PORT`, `SONOKO_BIND_ADDRESS`, `SONOKO_URL_BASE` | Where Sonoko listens |
| `SONOKO_LOG_LEVEL`, `SONOKO_LOG_FORMAT` | `info`, `debug` and so on; `text` or `json` |
| `SONOKO_SECRET_KEY` | The key that locks stored secrets. At least 32 characters |
| `SONOKO_SHOKO_URL`, `SONOKO_SHOKO_API_KEY` | The Shoko connection, saved at start |
| `SONOKO_SHOKO_USERNAME`, `SONOKO_SHOKO_PASSWORD`, `SONOKO_SHOKO_DEVICE` | A Shoko login instead of a key |
| `SONOKO_UI_DIR` | Serve the web UI from this folder instead of the built-in copy |
| `SONOKO_PLUGIN_DIR` | A folder of plugin zips to offer Shoko. `<config>/plugin` is read too |
| `SONOKO_ANIMESCHEDULE_URL` | Another address for AnimeSchedule.net's API, such as a relay |

`config.yaml` in the config folder holds the same listening and log settings, and the API key made on first start.

## API

Sonoko's API has Sonarr's shape where that fits. Franchises are its series and entries its seasons. Send the key from **Settings >
General** as an `X-Api-Key` header. All paths below start with `/api/v3`.

### Library

| Route | Does |
| --- | --- |
| `GET`, `POST /series`; `GET`, `PUT`, `DELETE /series/{id}` | Franchises. Adding: `{"aid": 1234, "monitorNewEntries": "all"}` (`all`, `main_only` or `none`). Removing never touches files |
| `PUT`, `DELETE /series/editor` | Change or remove several |
| `PUT /series/{id}/season` | Monitor one entry |
| `GET /series/lookup?term=`, `GET /series/preview?aid=` | Find anime; see the franchise one would join |
| `GET`, `PUT /series/{id}/searchalias` | Extra names for searches |
| `GET /season` | A season's anime from AnimeSchedule.net |
| `GET /episode?seriesId=`, `PUT /episode/monitor` | Episodes; monitor some |
| `GET /calendar` | Episodes by date, following the audio rule |

### Layout

| Route | Does |
| --- | --- |
| `GET`, `POST /series/{id}/override`; `DELETE /override/{id}` | Overrides, such as `{"aid": 12, "action": {"hide": {}}}`. Actions: `order`, `main_line`, `merge_display`, `hide`, `pin`, `detach`, `cut_edge`, `title` |
| `POST /series/{id}/recompute` | Build a franchise again now |
| `GET /franchise/audit`; `POST /franchise/audit/restore`; `PUT /franchise/audit/keep` | Franchise Audit: the list, Move, Keep Here |
| `GET /shoko/groups/preview` | What a Shoko Groups sync would change |

### Finding and downloading

| Route | Does |
| --- | --- |
| `GET`, `POST /release` | Interactive search; grab a release |
| `GET /queue`, `/queue/status`, `/queue/details`; `DELETE /queue/{id}`, `/queue/bulk` | The queue |
| `POST /queue/import` | Import Selected |
| `PUT /queue/{id}/target`, `POST /queue/{id}/notify`, `GET`, `PUT /queue/{id}/files` | Choose a Shoko folder; tell Shoko again; choose a torrent's files |
| `GET /queue/unknown/suggest`, `POST /queue/unknown/map` | Match a download added by hand |
| `GET /history`, `/history/series`, `/history/episode` | History |
| `GET /blocklist`; `DELETE /blocklist/{id}`, `/blocklist/bulk` | The blocklist |
| `GET`, `DELETE /catchup` | Search All Missing: progress; stop |
| `GET /timings`, `/timings/waits` | Activity > Timings, and the settings that add a wait |

### Clean-up

| Route | Does |
| --- | --- |
| `GET /wrongaudio`; `PUT /wrongaudio/{id}` | Files without the wanted audio; keep one |
| `GET /duplicates` | Episodes with more than one file |
| `DELETE /wrongaudio/location/{id}`, `/duplicates/location/{id}` | Delete a file through Shoko |
| `POST /wrongaudio/location/{id}/move`, `/duplicates/location/{id}/move` | Move it to its check folder |
| `GET /links/suspects`; `PUT /links/{fileId}` | Files that seem linked to the wrong episode; mark a link as correct |
| `POST /links/{fileId}/fix` | Link a file to another episode in Shoko |
| `GET /dumpfolder`; `PUT /dumpfolder/{id}` | Files in the dump and duplicates folders; choose a file's episode, ignore it, or end its search hold |
| `POST`, `DELETE /dumpfolder/check` | Check files against the episodes you miss; stop |
| `POST /dumpfolder/restore` | Bring files into the library |
| `POST /links/changes/{id}/undo` | Undo a fixed link, a restore or an import |
| `POST /queue/dump` | Send downloads to the dump folder, or preview that |

### Jellyfin and artwork

| Route | Does |
| --- | --- |
| `GET /series/{id}/jellyfin` | What Jellyfin has for a franchise |
| `GET /series/{id}/artwork`, and `/candidates`, `/sources` under it | The Artwork page, the pictures to choose from, and the sites asked |
| `PUT`, `DELETE /series/{id}/artwork/choice`; `POST /series/{id}/artwork/upload` | Use or clear a picture; upload one |
| `POST /artwork/changes/{id}/undo` | Undo a change |
| `GET /series/{id}/artwork/sets`, `/series/{id}/artwork/sets/{kind}/{set}`; `PUT /artwork/sets/{batch}/follow` | MediUX sets; follow one |
| `PUT /artwork/season/{aid}` | Which TMDB season an anime is |
| `GET /artwork/missing` | Activity > Missing Artwork |
| `GET /jellyfin/collections` | What a collection sync would change |

### Settings

| Route | Does |
| --- | --- |
| `GET`, `PUT /config/shoko`, `/config/prowlarr`, `/config/auth` | Connections and sign-in. Secrets read as `********` |
| `GET`, `PUT /settings/{section}` | The other settings pages |
| `POST /config/shoko/test`, `/config/prowlarr/test`, `/jellyfin/test`, `/artwork/sources/test` | Test a connection |
| `/downloadclient`, `/connection`, `/torrentfeed`, `/indexer`, `/pathmap` | Clients, notifications, feeds, indexers and path maps. Saving a client tests it, unless `?forceSave=true` |
| `/qualityprofile`, `/qualitydefinition`, `/customformat`, `/releaseprofile`, `/delayprofile`, `/tag`, `/customFilter` | As in Sonarr |
| `POST /config/sonarr/import`, `/config/sonarr/import/backup` | Import from Sonarr by address and key, or from a backup |

### System

| Route | Does |
| --- | --- |
| `GET /system/status`, `/health` | Version, connections, findings |
| `GET /system/services`, `POST /system/services/check` | System > Status; check now |
| `GET /system/task`; `PUT /system/task/{id}` | Tasks. `{"interval": 60, "enabled": true}` changes one |
| `GET /system/backup`; `DELETE /system/backup/{id}`; `POST /system/backup/restore/{id}`, `/system/backup/restore/upload` | Backups |
| `POST /system/restart` | Restart |
| `GET /plugin` | The plugin version this Sonoko offers Shoko |
| `GET /ws` | Live updates, as a WebSocket |

Outside `/api/v3`: `GET /ping` needs no key, and `GET /plugin/repository.json` is the plugin repository for Shoko.

## Commands

`POST /api/v3/command` queues a job, such as `{"name": "SeriesSearch", "seriesId": 1}`. `GET /command/{id}` follows it, and `DELETE`
cancels one that hasn't started.

| For | Names |
| --- | --- |
| Searching | `EpisodeSearch`, `SeasonSearch`, `SeriesSearch`, `MissingEpisodeSearch`, `MissingCatchup`, `DeletedEpisodeSearch`, `RssSync` |
| Downloads | `ClientPoll`, `HandOff`, `RefreshReleaseTimes` |
| Library | `RefreshSeries`, `ShokoFullResync`, `SyncShokoGroups`, `CheckLibraryFiles`, `MoveWrongAudio`, `MoveDuplicates` |
| Jellyfin | `SyncFranchiseCollections`, `CheckArtwork`, `CheckMissingArtwork`, `FillArtwork`, `ApplyArtworkSet`, `FollowArtworkSets`, `UndoArtworkSet` |
| System | `Housekeeping`, `Backup`, `RefreshIndexers`, `CheckHealth` |

## Build and test

You need Rust 1.88 or later, Node 22 with Yarn 1, and .NET 10 for the plugin. The web UI is built first and goes into the program:

```bash
cd ui && yarn install --frozen-lockfile && yarn build && cd ..
cargo build --release -p sonoko
```

The checks each change must pass:

```bash
cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
cd ui && yarn typecheck && yarn lint && yarn stylelint && yarn build
cd plugin && dotnet test Sonoko.Plugin.slnx
```

To work on the UI, start Sonoko and then `cd ui && yarn start`, and open `http://localhost:8996`. It passes requests on to
`SONOKO_URL`, by default `http://localhost:8995`. `SONOKO_UI_DIR=ui/dist` makes a running program serve a fresh `yarn build`.

## The code

| Folder | Holds |
| --- | --- |
| `crates/sonoko` | The program: start-up, config, the built-in UI |
| `crates/sonoko-api` | The HTTP API and the jobs behind it |
| `crates/sonoko-franchise`, `-parser`, `-decision` | The logic for franchises, release names and picking, without I/O |
| `crates/sonoko-store`, `-library`, `-mirror`, `-jobs` | The database, franchises in it, the copy of Shoko, the job queue |
| `crates/sonoko-shoko`, `-prowlarr`, `-tosho`, `-rss`, `-clients`, `-sonarr`, `-jellyfin`, `-artwork`, `-animeschedule`, `-notify` | One adapter for each kind of outside service |
| `ui` | Sonarr's React UI with Sonoko's pages |
| `plugin` | The Shoko plugin, in C# |
| `fixtures` | Recorded and hand-written answers the adapters are tested against |

More for developers: the [design bible](design-bible.md), where the [app](app-notes.md) and [plugin](plugin-notes.md) differ from it,
the [artwork design](artwork.md), and the [milestones](milestones.md).
