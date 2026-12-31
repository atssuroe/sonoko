# The Shoko plugin

`Sonoko` is a plugin for Shoko Server 6. It makes sure Shoko has AniDB's data on every anime that belongs with what you import, so
franchises are complete without fetching unrelated anime.

To install it, see [Installing Sonoko](install.md#4-install-the-plugin-in-shoko).

## What it does

When Shoko adds a series, or refreshes one from AniDB, the plugin follows that anime's relations and asks Shoko's own AniDB
queue for the ones Shoko lacks.

| Followed | Not followed |
| --- | --- |
| Sequel, prequel, side story, parent story, summary, full story | Same setting, alternative setting, character, other |
| Alternative version, if you turn it on | |

Shoko's own **Always download related anime** follows everything, which can pull in whole unrelated series. Turn it off when you use
the plugin.

The plugin doesn't change files, groups or watched states. Without it, Sonoko still works: it asks Shoko for missing anime one
at a time, which takes longer.

## Settings

In Shoko, under the plugin's own settings:

| Setting | Default | Effect |
| --- | --- | --- |
| **Enabled** | On | Follow relations on imports and refreshes. Sonoko can still ask for a franchise when off. |
| **Dry run** | Off | Write what would be fetched to the log, and fetch nothing. |
| **Relations to follow** | The six above | Which relations count. |
| **Chain depth** | 5 (0 to 10) | How many sequels or prequels away from the imported anime to go. |
| **Side depth** | 1 (0 to 3) | The same for side stories, parent stories, summaries and full stories. |
| **Stale after (days)** | 30 | Refresh related anime older than this, and never ask twice within it. |
| **Max requests per import** | 40 | Stop after this many from one import, with a warning in the log. |

## If a franchise stays incomplete

- **System > Status** in Sonoko shows whether AniDB is paused. Shoko stops asking for a while when AniDB tells it to.
- The plugin's decisions are in Shoko's log, marked `[Sonoko]`: one line per import, and every relation at Debug level.
- AniDB may not relate the anime. Add it with **Pin into franchise** under [Edit layout](guide.md#changing-a-franchise).

## API

Sonoko talks to the plugin under `/api/plugin/sonoko/v1`, with a Shoko API key in the `apikey` header. `status`, `franchise-graph` and
`pending` take any user's key. The rest need an administrator's.

| Route | Returns |
| --- | --- |
| `GET /status` | Plugin and API version, settings, queue counts, the last backfill, AniDB's pauses, the size of the relation index |
| `GET /franchise-graph?aid=<aid>` | The related anime around one: `nodes` (type, titles, dates, episode counts, whether Shoko has it), typed `edges`, and `links` that weren't followed. Prequel and sequel chains are followed to the end. Also takes `sideDepth` and `alternativeVersion` |
| `POST /fetch?aid=<aid>` | 202. Queues that anime and its relatives, even if Shoko has never seen it |
| `GET /pending` | Anime asked for and not there yet, oldest first |
| `GET /recent`, `GET` and `PUT /settings`, `POST /backfill` | Recent requests, the settings, and a walk over everything you already have |

Dates may be partial, such as `2026-10-??`. Types use snake case, such as `side_story` and `tv_series`.

## Build

```bash
cd plugin
dotnet test Sonoko.Plugin.slnx
```

To pack the zip Shoko installs:

```bash
cd plugin && dotnet tool restore && cd src/Sonoko.Plugin
dotnet shoko-build --configuration Release --tag v0.1.0 --output ../../dist/Sonoko-{tag}-{runtime}.zip --url https://example.invalid/{tag}
```

`Sonoko.Plugin.Core` holds the logic, without Shoko types or I/O, so most of it is tested without a server. `Sonoko.Plugin` connects it
to Shoko. [Plugin notes](plugin-notes.md) say where it differs from the design.
