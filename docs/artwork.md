# Sonoko artwork: design for Shokofin libraries on Jellyfin 12

> This is the design, and what tests on real software showed. To use the feature, read [the Jellyfin guide](jellyfin.md).

Written on December 28, 2026, before the feature was built; released in 0.1.27 to 0.1.31. All five phases are built. What came out
otherwise is under each phase in the [build plan](#build-plan). The `artwork` workflow runs the live checks
(`scripts/live_artwork_*.py`).

## Scope

Artwork is a feature of Sonoko: each franchise has an **Artwork** page that shows what Jellyfin displays, offers better images, and keeps your choices in place. It covers libraries run by Shokofin on Jellyfin 12, under every Shokofin setting.

**In scope**

- Shows, seasons, episodes, movies and collections that Shokofin creates.
- Images from Shoko, MediUX, fanart.tv, TMDB, TheTVDB and your own uploads.
- Picking one image, applying a matched set, or filling gaps automatically.

**Out of scope**

- Libraries not run by Shokofin, and Youtarr. [PosterView](https://github.com/bamcel/poster-view) covers ordinary libraries.
- A separate app or container.
- A new Jellyfin plugin.

## How it works

Shoko already stores a preferred image for each entry, and Shokofin already puts that image first when Jellyfin asks. So Sonoko saves your choice in Shoko, then pushes the same picture to Jellyfin so you see it at once.

Source (MediUX, fanart.tv, TMDB, Shoko or an upload) → Sonoko (keeps the choice by AniDB ID) → Shoko (preferred
image) → Shokofin (offers it first) → Jellyfin 12. Sonoko also pushes the same bytes straight to Jellyfin.

A scan, a “Replace existing images” refresh or a regrouping sends Jellyfin back to Shokofin, which returns your choice. That is why no new plugin is needed.

There is one gap, and the design turns on it: **some Jellyfin items share a single Shoko entry**, so Shoko cannot hold different pictures for them. Sonoko keeps those exceptions itself and pushes them again when they are lost.

## Working with every Shokofin setting

Sonoko does not need separate code for each Shokofin setup. Shokofin writes on every item which Shoko entry it came from, and Sonoko follows that label.

### The label to read

| Jellyfin item | Provider ID | Value |
| --- | --- | --- |
| Show, season | `Custom` | `shoko://series/{id}` |
| Movie, episode | `Shoko Episode` | `{id}` |
| Collection made from a series | `ShokoSeries` | `{id}` |
| Collection made from a group | `ShokoGroup` | `{group id}` |

The first character of `{id}` names the kind of entry: a digit is a Shoko series or episode, `t` is a TMDB season or episode, `T` is a TMDB movie, and `Ʇ` is a TMDB collection. Per-series overrides in Shokofin need no special handling, because each item carries its own answer.

**A show in TheMovieDb structure is the exception.** Its label names its first season (`t6770`), yet its pictures come from the TMDB show (`2207`). So for a show whose label starts with `t`, Sonoko reads `GET /api/v3/TMDB/Season/{id}` and uses its `ShowID`. Following the label as it stands would change season 1 instead.

### Which entry supplies each picture

| Jellyfin item | AniDB Anime or Shoko Group structure | TheMovieDb structure |
| --- | --- | --- |
| Show | Its **main series** | TMDB show, or the main Shoko series if “use Shoko metadata” is on |
| Season | Its series | TMDB season |
| Specials season | The first season’s entry | The first season’s entry |
| Episode | Shoko episode | TMDB episode |
| Movie | Shoko episode; the series if the episode has no poster | TMDB movie |
| Collection | The series, or the group’s main series | TMDB movie or collection, or the group’s main entry |

Two consequences need care:

- **Shoko’s group images are never used.** Sonoko already records and restores them, but Shokofin does not read them. They appear only in Shoko’s own web interface.
- **A show shares its entry with its main season** in the first two structures. With one preferred poster, both would show the same picture. TheMovieDb structure mostly avoids this.

### Shared entries

Sonoko groups Jellyfin items by the entry behind them. When two or more share one, the artwork page says so and offers a choice:

| Choice | Where it is stored | How it survives |
| --- | --- | --- |
| Same picture for all (default) | Shoko’s preferred image | Shokofin returns it |
| A different picture for this item | Sonoko only, called an **override** | Sonoko pushes it again after a scan, refresh or regrouping |

### What each setting changes

| Shokofin setting | Effect | Handling |
| --- | --- | --- |
| Library structure (AniDB Anime, Shoko Group, TheMovieDb) | Changes which entry feeds each item | Follow the label |
| Per-series structure | Mixed structures in one library | Follow the label, item by item |
| Season ordering, specials placement | Seasons change number | Nothing: choices are not tied to numbers |
| Season merging | Several anime become one season | Only the main anime’s art shows. List the others as “merged into season N”. |
| Alternate episodes | One series fills two seasons | A shared entry |
| Separate movies, movie libraries | Films leave the show | Read movies as well as shows |
| Collections | Adds collections | Read collections; they always share an entry |
| Two libraries over the same files | The same anime appears twice | A shared entry, and each copy is pushed |
| Image settings per kind | “Use preferred” can be off | See below |

**“Use preferred” must be on.** It is on in Shokofin’s default image settings. But Shokofin has 14 per-kind image settings, and each starts with it **off** when enabled. Sonoko works out which setting applies to each item. Where it is off, Sonoko names the setting to change and treats choices as overrides until then.

### Library modes

| Mode | What differs | Handling |
| --- | --- | --- |
| Virtual file system | The generated folders hold no artwork files | Works as designed. Keep Jellyfin’s **Save artwork into media folders** off, because Shokofin cleans those folders. |
| Strict or Lax (real folders) | A `poster.jpg` beside the video wins at every refresh | Turn **Save artwork into media folders** on. Jellyfin then replaces that file when Sonoko pushes. If it is off, Sonoko shows which file is in the way. |

This second case matters if Shoko Scraper starts writing artwork into the same folders. Let one of the two manage each library.

## Sonoko’s existing checks

The checks were a sound base but did not yet cover every setup when this was written. They were written for shows in the Shoko Group structure and need the changes below. Read from Sonoko 0.1.26.

| Check today | Keep | Needs |
| --- | --- | --- |
| Jellyfin and Shokofin status: versions, live link, running scan | All of it | A warning when Jellyfin is older than 12, or “Use preferred” is off |
| Finding a franchise’s shows (`franchise_view`) | Matching by Shoko series | It asks Jellyfin for **shows only**. Add movies and collections. |
| Matching a show by its main series | As a first pass | Match by **season** too. In TheMovieDb structure, one show can hold anime from two franchises, and the label on the show names only one. |
| Matching by Shoko group | As a hint | Sonoko keeps the top-level group, while Shokofin labels the group directly holding the series. They differ when groups are nested. |
| Limit of 20 shows | — | Page instead. AniDB Anime structure can pass 20 in a long franchise. |
| Episode picture check (still, poster, none) | All of it | Run it on the page, with a fix button per season |
| Episodes missing from the show’s list | All of it | Show it first: art pushed to a stale item is wasted |
| Group details: preferred images, saved uploads | The method | Do the same for series, episodes and TMDB entries |
| Group sync | All of it | After a sync, wait for Jellyfin’s scan, then re-check overrides |

The group code already solves one hard problem: an image you uploaded exists only in that Shoko, so Sonoko keeps the bytes and can upload it to a fresh one. Series artwork reuses that.

## Artwork sources

Shoko’s own images come first because they need no matching. The others need the anime’s TMDB or TVDB ID, which Shoko supplies.

| Source | Looks up by | Offers | Matched sets | Key |
| --- | --- | --- | --- | --- |
| Shoko | Series, episode or TMDB entry | Poster, backdrop, banner, logo | No | Already connected; must be an admin key |
| MediUX | TMDB ID | Poster, backdrop, logo, season posters, title cards | Yes | None for reading |
| fanart.tv | TVDB ID for shows, TMDB ID for films | Poster, background, logo, banner, season poster | No | Personal key; a project key is optional |
| TheTVDB | TVDB ID, shows only | Banner, poster, backdrop, logo, clear art | No | v4 key; a subscriber PIN for a user-supported key |
| TMDB | TMDB ID | Poster, backdrop, logo, season poster, episode still | No | API token |
| Upload | — | Any slot, from a file or an address | No | — |

### Matching an anime to a TMDB season

MediUX, fanart.tv and TMDB count seasons TMDB’s way. Sonoko asks Shoko for `GET /api/v3/Series/{id}/TMDB/Show/CrossReferences/Episode` and picks the TMDB season holding most of the anime’s episodes.

- Under 60% agreement, the match is marked uncertain and never used automatically.
- Two anime inside one TMDB season are both offered that season’s poster, and marked.
- Films use `GET /api/v3/Series/{id}/TMDB/Movie`.
- You can correct a match by hand. The correction is kept by AniDB ID.

### MediUX

MediUX’s own app, [AURA](https://github.com/mediux-team/AURA), is the best reference for its API at `https://api.mediux.io`.

| Need | Request |
| --- | --- |
| Sets for a title | `/shows/{tmdb}/sets`, `/movies/{tmdb}/sets`, `/collections/{tmdb}/sets` |
| One set | `/show-set/{id}`, `/movie-set/{id}`, `/collection-set/{id}` |
| Loose images | `/shows/{tmdb}/assets`, `/seasons/{id}/assets` |
| Changed sets | `/feeds/media-sets`, one page per UTC day, 14 days kept |
| Image addresses | `/config` |

Send `If-None-Match`, obey `Retry-After`, and identify as Sonoko. Do not reuse AURA’s sign-in client ID. MediUX’s [API documentation](https://docs.mediux.io/api/) says reading public artwork needs no account, key or token.

### fanart.tv, TMDB and TheTVDB

- fanart.tv: `https://webservice.fanart.tv/v3.2/tv/{tvdb}` and `/movies/{tmdb}`, with keys in the `api-key` and `client-key` headers. Either is enough. A [personal key](https://medium.com/fanart-tv/what-are-fanart-tv-personal-api-keys-472f60222856) cuts the wait for new images from 7 days to 48 hours.
- TMDB: `/tv/{id}/images`, `/tv/{id}/season/{n}/images`, `/tv/{id}/season/{n}/episode/{e}/images` and `/movie/{id}/images`. TMDB allows [around 40 requests a second](https://developer.themoviedb.org/docs/rate-limiting); use at most 10. Add its required credit to Sonoko’s About page.
- TheTVDB: [version 4](https://thetvdb.github.io/v4-api/): `POST /login` gives a token for a month, `/artwork/types` names the picture types, and `/series/{tvdb}/artworks` has the pictures. Its credit goes on System > Status and beside its key. Tested on made-up answers only, as it needs a key.

## Choosing, applying and keeping artwork

Your own pick beats a set, and a set beats automatic selection.

### Slots

| Slot | Kept by Shoko | Notes |
| --- | --- | --- |
| Poster | Yes | 2:3, at least 500 × 750 |
| Backdrop | Yes, one preferred | 16:9, at least 1280 × 720 |
| Logo | Yes | Transparent |
| Episode still | Yes, as the episode’s **backdrop** | Shoko has no separate still type, and Shokofin reads it this way |
| Thumb, banner, clear art, disc | No | Always an override. Shokofin returns banners without listing them as supported, so Sonoko doesn’t rely on that. |

**Films need one extra rule.** When a Shoko episode has its own poster, Shokofin stops borrowing the series’ logo and backdrop. So a film that is the only one in its series is set on the **series**. For a series holding several films, set the poster on the episode, and copy the logo and backdrop with it.

### Three ways to choose

1. **Pick.** Open a slot, compare images from every source, apply one.
2. **Set.** Choose a MediUX set and see every slot it would fill beside the current picture. Untick any you don’t want. Slots you picked start unticked. “Follow” applies later additions.
3. **Automatic.** Off until you turn it on. Fills empty slots only, unless told to replace untracked images. A preview always comes first.

Automatic selection drops images of the wrong shape, size or language, then scores the rest: source order 40, language 25, matches the franchise’s other art 20, votes 10, resolution 5. Equal scores break on image ID, so results repeat. Tune the weights on real franchises.

### Applying a choice

1. Download the image and check its type, shape and size.
2. Save the choice in Sonoko, marked pending.
3. If it goes to Shoko: use the image’s existing ID, or upload it, then make it preferred.
4. Push the same bytes to each Jellyfin item it covers.
5. Read back the new image tag, mark the slot applied, and record the previous picture for undo.

| Target | Shoko 6 request |
| --- | --- |
| Series, image already in Shoko | `PUT /api/v3/Series/{id}/Images/{type}/Default` with `{"ID": uid}` |
| Series, new image | `POST /api/v3/Series/{id}/Images/{type}/Upload?preferred=true` |
| Episode | The same two under `/api/v3/Episode/{id}` |
| TMDB show, season, episode, film | `POST /api/v3/Image/Management/Upload`, then `POST /api/v3/Image/Management/CrossReference/Entity/TMDB/{kind}/{id}` with `IsPreferred: true` |

Shoko’s kinds are Series, Season, Episode, Movie and Collection; a TMDB show is a Series.

Pushing to Jellyfin uses `POST /Items/{id}/Images/{type}`. The body is **base64 text**, while `Content-Type` names the real image type. New backdrops are always added at the end, so replacing them means deleting from the last one down, then uploading in order.

**Do not trust Shokofin straight after a change.** It remembers Shoko’s answers until it has been idle for about a minute, and for up to two hours while busy. In the proof, “Replace existing images” straight after a change brought back the old poster. This is why Sonoko pushes directly instead of asking Jellyfin to refresh.

### Keeping it in place

| When | Sonoko does |
| --- | --- |
| A Jellyfin scan finishes | Compares image tags for franchises with choices. Pushes again where they differ. |
| Group sync changes a franchise | Waits for the scan, then checks that franchise first |
| Nightly, 04:30 | Checks everything in bulk, without a call per item |
| The same slot is lost twice in a day | Stops, and reports it on the Health page. Another tool may be changing it. |
| Shoko is replaced | Uploads and prefers every choice again, as group sync does now |

Pushes run two at a time, and pause during a scan. Your last regrouping rebuilt about 2,500 series over a day, so checks must read lists, not single items.

## Code, data and routes

The feature adds two crates and one migration. Everything else extends code Sonoko already has.

### Code

| Where | Change |
| --- | --- |
| `sonoko-jellyfin` (new adapter) | Move the client out of `sonoko-api/src/jellyfin.rs`. Add movies, collections, image list, upload and delete. This also settles a rule break: `CLAUDE.md` allows network calls only in adapter crates. |
| `sonoko-artwork` (new adapter) | MediUX, fanart.tv and TMDB, one module each, all returning the same candidate type |
| `sonoko-shoko` | Series, episode and TMDB image lists; set preferred; upload; TMDB cross-references |
| `sonoko-decision` | Pure scoring, and grouping of items that share an entry |
| `sonoko-api/src/artwork.rs` | Routes, applying, keeping |
| `sonoko-jobs` | A new `Artwork` lane, two jobs at a time |
| `ui/frontend/src/Series/Franchise/` | The Artwork page |

Add both new crates to the adapter list in `CLAUDE.md`.

### Data

Choices are keyed by things that survive a new Shoko or a regrouping. Jellyfin IDs are only ever looked up.

| Target | Key |
| --- | --- |
| Anime (series or season) | `anidb:{aid}` |
| Anime episode or film | `anidb-ep:{eid}` |
| TMDB entry | `tmdb:{kind}:{id}` |
| Override on a franchise’s show or collection | `show:franchise:{anchor aid}`, `collection:franchise:{anchor aid}` |
| Override on a single-anime show | `show:anidb:{aid}` |

```sql
-- 0024_artwork.sql
CREATE TABLE artwork_choice (
  target TEXT NOT NULL,                 -- a key from the table above
  slot TEXT NOT NULL,                   -- poster, backdrop, logo, banner, still, thumb, art, disc
  position INTEGER NOT NULL DEFAULT 0,
  store TEXT NOT NULL CHECK (store IN ('shoko','override')),
  origin TEXT NOT NULL CHECK (origin IN ('pick','set','auto')),
  source TEXT NOT NULL, source_ref TEXT, set_ref TEXT, creator TEXT,
  shoko_uid TEXT,                       -- the image's ID in Shoko, once it is there
  content_hash TEXT NOT NULL, content_type TEXT NOT NULL,
  data BLOB,                            -- your uploads only; others are downloaded again
  created_at TEXT NOT NULL,
  PRIMARY KEY (target, slot, position));

CREATE TABLE artwork_applied (
  jellyfin_id TEXT NOT NULL, slot TEXT NOT NULL, position INTEGER NOT NULL DEFAULT 0,
  target TEXT NOT NULL, content_hash TEXT NOT NULL, image_tag TEXT,
  state TEXT NOT NULL CHECK (state IN ('pending','applied','changed','blocked')),
  detail TEXT, lost_at TEXT, updated_at TEXT NOT NULL,
  PRIMARY KEY (jellyfin_id, slot, position));

CREATE TABLE artwork_set_follow (
  target TEXT NOT NULL, set_ref TEXT NOT NULL, last_seen_at TEXT, PRIMARY KEY (target, set_ref));

CREATE TABLE anime_tmdb_season (
  aid INTEGER PRIMARY KEY, tmdb_show_id INTEGER NOT NULL, season_number INTEGER NOT NULL,
  agreement REAL, manual INTEGER NOT NULL DEFAULT 0);
```

Uploads go in the database so Sonoko’s backups carry them, as group images do. Downloads and previous pictures sit in `/config/artwork` by hash. Undo entries use the existing `history` table.

### Routes

| Route under `/api/v3` | Purpose |
| --- | --- |
| `GET /series/{id}/artwork` | Items, entries behind them, shared entries, current pictures, choices, warnings |
| `GET /artwork/candidates?target=&slot=` | Images from every source |
| `GET /artwork/sets?target=`, `POST /artwork/sets/preview` | Sets, and what one would change |
| `PUT` or `DELETE /artwork/choice` | Make or drop a choice |
| `POST /artwork/upload` | Your own image |
| `POST /series/{id}/artwork/auto?dryRun=true` | Preview or run automatic selection |
| `POST /history/{id}/undo` | Put the previous picture back |
| `GET /artwork/image/{hash}`, `GET /jellyfin/image/{item}/{slot}` | Pictures through Sonoko, so no key reaches the browser |

## Interface

The page opens from an **Artwork** button beside the franchise page’s existing **Jellyfin** button. It uses Sonoko’s components and themes unchanged.

- **Top:** the franchise, its Shokofin structure, and any warning such as “preferred images are off for seasons”.
- **Show and collection art:** each slot as Jellyfin shows it now, with a mark for picked, from a set, automatic, pending or changed. Marks pair a colour with an icon and a tooltip.
- **One row per Jellyfin season or film**, in Sonoko’s order. Rows appear under each show if the franchise is split over several.
- **Shared entries** carry a link icon and the “same picture” or “different picture” switch.
- **Entries Jellyfin lacks** stay listed and greyed out. Art can be chosen now and applied when they arrive.
- **Expanding a season** shows its episode stills, with posters flagged by the existing check.
- **Choices open below the selected row.** The current and new pictures can be compared side by side.

Elsewhere in Sonoko:

| Page | Addition |
| --- | --- |
| Series index | Filters for missing art and changed art, and a bulk “fill missing art” |
| Settings: new **Artwork** page | Source keys, order, languages, automatic rule, test buttons |
| Settings: Connect | Jellyfin’s existing entry, now noting that the key can change pictures |
| Activity: History | Artwork changes, with undo |
| System: Health | Lost overrides, files in the way, wrong Shokofin settings |

## Build plan

Each phase is one Sonoko milestone with a gate. Phase 0 passed on December 28, 2026, on real Shoko 6.0.1, Jellyfin 12.4 and Shokofin 6.1.1. Phase 1 passed the same day, and phases 2 and 3 on December 29. Phase 4 followed the same day, with its gate partly passed.

| Phase | Build | Gate |
| --- | --- | --- |
| 0. Proof | Extend `scripts/live-shoko.sh` with Jellyfin 12.4 and Shokofin 6.1.1. Set a preferred poster by hand. | It appears after a scan, after “Replace existing images”, and after a regrouping, in all three structures |
| 1. See | `sonoko-jellyfin`, wider item matching, entry labels, read-only Artwork page | Correct entry and shared-entry marks for every case in the test matrix; no writes |
| 2. Pick | Shoko images, upload, apply, undo, history | A season poster changes, survives a refresh, and undo restores the old one |
| 3. Keep | Overrides, checks after scans, health warnings | A show poster different from season 1’s survives a Sonoko regrouping |
| 4. Sources | TMDB, fanart.tv, MediUX, season matching | Candidates from all four sources for one matched anime; an uncertain match is never used automatically |
| 5. Sets and rules | Set preview, follow, automatic selection, bulk fill | A set never touches a picked slot; two previews give identical results |

### What phase 0 showed

A poster preferred in Shoko reached Jellyfin and stayed in all three structures, after a scan, after “Replace existing images” and after a regrouping. The test uses two made-up anime with five episodes and runs on GitHub from the branch `artwork-phase-0`.

| Finding | What it means for Sonoko |
| --- | --- |
| After a Shoko regrouping, Jellyfin made a new season item, and it had the right poster with nothing pushed | Choices kept in Shoko need no repair. Only overrides do. |
| A pushed poster survives a scan, but “Replace existing images” removes it | Overrides must be checked and pushed again, as planned |
| A show and its season 1 do share one poster outside TheMovieDb structure | As decided |
| Shoko’s group poster is ignored | As designed |
| Turning on a per-kind image setting with “Use preferred” off loses the choice | The warning is needed |
| In Strict mode, a `poster.jpg` beside the videos wins, and a pushed poster is lost at the next scan | The “file in the way” warning is needed |
| An episode’s preferred backdrop becomes its still, outside TheMovieDb structure | As designed |

**Not tested yet:** films, collections, Lax mode, logos and banners, stills in TheMovieDb structure, merged seasons, Shokofin’s live events, and “Save artwork into media folders”. The test matrix covers these from phase 1.

### What phase 1 showed

The Artwork page names the right entry for every picture in eleven setups, checked on December 28, 2026 against real Shoko 6.0.1, Jellyfin 12.4 and Shokofin 6.1.1. Every entry had a poster of its own width, so Jellyfin itself showed where each picture came from.

| Covered on real software | Setups |
| --- | --- |
| Structures | AniDB Anime, Shoko Group, TheMovieDb, and one library mixing two |
| Modes | Virtual file system for all; Strict and Lax for AniDB Anime |
| Films | As shows, as seasons, and in a film library |
| Collections | By series and by group |
| Groups | Nested groups, two anime merged into one season, one anime in two libraries |
| Settings | “Use Shoko metadata” for TheMovieDb shows, and “Use preferred” off for one kind |

**Not tested yet:** Strict and Lax modes with the other two structures, alternate episodes (unit tests only), a large library, and logos, banners and episode stills.

### What phase 2 showed

Posters, backdrops and logos chosen in Sonoko show at once in Jellyfin, stay after a scan and after “Replace existing images”, and undo brings back what was there. This passed on December 29, 2026 in all three structures, with one anime in two libraries.

| Finding | What Sonoko does |
| --- | --- |
| Jellyfin keeps no backdrops for seasons unless its library says so. One set there vanished at the next refresh. | Offers and sets only the kinds each library keeps |
| With nothing preferred before, an uploaded picture left in Shoko could still be picked by Shokofin after undo | Undo also removes the upload from the entry |
| Shoko answers 403 to a key that isn’t an administrator’s | Says so, and names Settings: Shoko |

**Not tested yet:** collections, Strict and Lax modes, a large library, and pictures Shoko has yet to download. Episode stills and banners can’t be chosen yet, nor a separate poster for each film of one Shoko series.

### What phase 3 showed

An item can have a picture of its own, and Sonoko puts it back when Jellyfin loses it. A show’s poster, different from season 1’s, survived a regrouping made by Sonoko’s group sync, and a change of leading anime that made Jellyfin build a new show. This passed on December 29, 2026.

| Finding | What Sonoko does |
| --- | --- |
| In the group sync test, Jellyfin kept the same show and its poster. With another anime leading the group it built a new show, without the poster. | Finds the show by its anime and puts the poster on the new one |
| A sequel’s show, joined to its predecessor’s, would have brought its poster along | Passes a poster on only when it was on a show of several anime |
| After a scan, the scheduled check put a lost poster back in about 2 and 4 minutes | Looks every five minutes whether a scan ended |
| With “Save artwork into media folders” on, a pushed poster stays after a scan in Strict mode. Jellyfin **deletes the `poster.jpg`** that was there and writes `folder.jpg` and `tvshow.nfo`. | Names the file in the way. The choice is yours. |
| “Replace existing images” still replaces the poster there | Puts it back at the next check |

Also covered: seasons, collections, and one film of a two-film series, in AniDB Anime and TheMovieDb structures.

**Not tested yet:** Lax mode, backdrops and logos of an item’s own (only the posters, live), a large library, and two real losses more than a day apart. Thumb, clear art and disc can’t be chosen yet.

### What phase 4 showed

The picture window offers pictures from Shoko, MediUX, TMDB and fanart.tv, and says which TMDB season it took the anime for. On December 29, 2026 a poster from the real MediUX went through Shoko to Jellyfin and stayed after a scan and after “Replace existing images”.

**The gate is only partly passed.** It asks for all four sources, and TMDB and fanart.tv need keys the tests don’t have. Both were tested against made-up answers only.

| Finding | What Sonoko does |
| --- | --- |
| MediUX documents reading as open to anyone, without a key or account | Turns it on with one checkbox, names itself, and waits when asked to |
| MediUX’s IDs are TMDB’s: shows, seasons and films were all found by them | Asks by the IDs Shoko has |
| Two anime linked to seasons 1 and 2 of one TMDB show were each matched to theirs, at 100% | Offers that season’s posters first |
| Under 60% agreement the season is uncertain (tested with made-up links) | Warns, and lets you pick the season. Nothing is ever chosen by itself. |

**Not done or tested:** real answers from TMDB and fanart.tv, MediUX backdrops and logos, collections, and picking a season on a real Shoko. TMDB’s terms ask for its logo beside the notice on System > Status, which still has to be added before a public release.

### What episodes, thumbs and banners showed

Asked for on December 29, 2026, after a new show poster seemed to turn up on every episode. In a real Jellyfin it reached no episode. Jellyfin tells apps to show the season’s or the show’s poster for an episode without a picture (`DtoService.cs`), so those episodes change with it.

| Finding | What Sonoko does |
| --- | --- |
| Episodes without a still show a poster | Lists every episode with its own picture, or none, on the Artwork page |
| With no still, but a backdrop on the series, Shokofin gives every episode that backdrop | Marks episodes with the same picture, by the blurhash Jellyfin keeps of each |
| A still is a backdrop on the Shoko or TMDB episode | Prefers it there, so it stays after “Replace existing images” |
| Jellyfin drops thumbs and banners on “Replace existing images”, and Shokofin has none to give | Keeps them as overrides, and the Check Artwork task puts them back |
| A still Shoko gets after Jellyfin’s scan doesn’t reach Jellyfin by itself | **Check Missing Artwork** finds it, and gives it if told to fill |

Filling is the first of phase 5’s rules, for episodes alone: Shoko’s picture first, then TMDB’s first still, which is made Shoko’s preferred image for the episode. It never replaces a picture that is the episode’s own, and is off in the daily check until turned on.

Filling with a real TMDB token was confirmed in use on December 29, 2026, and MediUX’s title cards by the live tests.

**Not done or tested:** fanart.tv’s thumbs, banners, clear art and discs, and MediUX’s thumbs, were tested on made-up answers only. A `-thumb.jpg` beside a video, which Jellyfin uses first in Strict and Lax mode, isn’t looked for. Filled pictures can’t be undone as one change; choose another on the episode instead.

### What phase 5 showed

Whole MediUX sets, asked for on December 29, 2026 with title cards in mind. On real software that evening, a set of three posters and five title cards from the real MediUX went onto two anime linked to two seasons of one TMDB show. It stayed after a scan and after “Replace existing images”, and one undo put everything back.

| Finding | What Sonoko does |
| --- | --- |
| MediUX’s pictures name their set, title cards included | Lists sets with what each has for this franchise, without opening every one |
| Most sets have no name of their own (“Set #2094”) | Shows the maker, the downloads and a cover |
| A set has a poster for the show and for season 1, which share an entry in Shoko | Gives the season the shared one, and the show one of its own |
| A set for a TMDB show holds seasons and episodes the franchise lacks (8 of 16 pictures fitted) | Offers only what has a place |

Followed sets are looked at twice a day. New and replaced pictures are added, and cards for episodes Jellyfin has since got, but never over another choice or where one was turned down. This was tested with a made-up set that grows; on the real MediUX only that nothing is added when nothing is new.

Missing posters, backdrops, logos, thumbs and banners can be filled in too. Simpler rules than planned do it: the shape and size must fit, the language decides, then the site’s own order. There is no scoring against the franchise’s other art, and no preview; only empty places are filled, and each franchise’s are undone together.

TheTVDB was added in 0.1.31, for shows that only have a banner there. It was tested on made-up answers, not with a real key.

[Franchise collections](jellyfin.md#franchise-collections), added in 0.1.33, aren't part of this design. They are described in the
[app notes](app-notes.md#franchise-collections).

### Test matrix

Phase 1 and later run against a small made-up library in each of these setups:

- Structure: AniDB Anime, Shoko Group, TheMovieDb, and one library mixing them by per-series setting.
- Mode: virtual file system, Strict, Lax.
- Films: inside shows, separated, and in a movie library, each with collections on and off.
- Merging: off, and two anime merged into one season.
- Nested Shoko groups, and one anime in two libraries.
- Image settings: default, and one kind enabled with “Use preferred” off.

Not every combination is worth running. Cover each line at least once, and all three structures in both virtual and Strict modes.

### Risks

| Risk | Response |
| --- | --- |
| Your Jellyfin follows `latest`, and version 13 is in development | Pin a 12.x tag. Sonoko warns on versions it was not tested with. |
| Shoko announces every image change. With Shokofin’s **Metadata Events** on, a bulk fill could set off many Jellyfin refreshes. | Work in small batches, and suggest turning those events off during a bulk fill |
| Overrides vanish between a regrouping and Sonoko’s next check | Accepted: the shared picture shows until the scan ends |
| Shokofin changes how it picks images | The live tests in phase 0 catch it. Pin the tested version in the docs. |
| MediUX changes or limits its public API, which it calls pre-release | Reading it is open to any app today, with no key. It is one module, so it can be adapted or removed |

**A cleaner fix for shared entries** would be for Shokofin to use a Shoko group’s preferred image for the show. That is a small change to suggest to the Shokofin project. If accepted, most overrides, and Sonoko’s existing group images, would start working on their own.

### Decided

- A show and its first season start with the same poster. A different picture for either is an override.
- Choosing art for an anime changes it in every library showing that anime, because they share the Shoko entry.
- Sonoko’s Shoko key must belong to a Shoko **administrator**. Say so wherever a user would look: beside the key on Settings: Shoko, at the top of Settings: Artwork, in the install guide, and in the artwork guide. If Shoko answers 401 or 403 when setting an image, the Artwork page names this as the reason.

## Sources

Source code was read on December 28, 2026.

- [Sonoko](https://github.com/atssuroe/sonoko) 0.1.26, commit `6908784`: Jellyfin checks, group sync, group details, Shoko client
- [Shokofin](https://github.com/ShokoAnime/Shokofin) commit `3261aff`: image choice, item labels, structures, collections. The image, label and settings code is identical in release 6.1.1.
- [Shoko Server](https://github.com/ShokoAnime/ShokoServer) tag `v6.0.1`: image, preferred image and cross-reference routes
- [Jellyfin](https://github.com/jellyfin/jellyfin) tag `v12.4` and the development branch: image upload, saving and refresh order
- [AURA](https://github.com/mediux-team/AURA) commit `ec0cb34`: MediUX requests
- [Jellyfin fanart plugin](https://github.com/jellyfin/jellyfin-plugin-fanart) commit `933264e`: fanart.tv version 3.2 address and image types
- [fanart.tv on personal keys](https://medium.com/fanart-tv/what-are-fanart-tv-personal-api-keys-472f60222856)
- TMDB: [rate limiting](https://developer.themoviedb.org/docs/rate-limiting)
- [PosterView](https://github.com/bamcel/poster-view)
