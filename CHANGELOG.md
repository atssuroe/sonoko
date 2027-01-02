# Changelog

## [Unreleased]

## [0.1.36] - 2027-01-02

### Added

- **Wrong Links** (Activity > Duplicates): files that share an episode with another file but seem to hold a different one, by the
  numbering of the files beside them and the titles in their names. **Fix Link** corrects the link in Shoko. Nothing moves.
- **Activity > Dump Folder**: lists the files in the duplicates folder and in a new dump folder, and checks which of them are
  episodes you miss. **Restore** and **Import** bring a file into the library and link it to its episode.
- **Send to Dump Folder** (Activity > Queue): sets finished downloads aside, out of Shoko's sight. Automatic search leaves their
  episodes alone while the files are there. It shows what will move, and what stays and why, before anything does.
- **Undo** for a fixed link, a restore or an import, in Activity > History.
- Interactive search shows files for the episode that are **already on disk**, above the indexers' results.

### Fixed

- **A file linked to the wrong episode could be moved out as a duplicate**, though it was the only copy of the episode it really
  holds. Now no file of an episode moves, is deleted, or is removed as replaced while the link of one of them is in doubt.
- **The original could be kept over its v2 or REPACK**, as Shoko calls both version 1. The higher of Shoko's version and the
  name's now counts.
- Moving a file out of the library never writes over another, also when the other appears during the move.
- A download handed to Shoko just as the download client was being read could be marked as downloading again, or as removed.

## [0.1.35] - 2027-01-01

### Fixed

- **The same release could be downloaded again at every RSS sync.** A REPACK counts as version 2 by its name, but AniDB calls
  its file version 1, so Sonoko kept taking it as an upgrade of itself. Custom format scores could do the same, since files in
  the library counted as scoring 0. Files are now judged by the release they came from, and Sonoko never takes the same
  release twice for an episode by itself. Pick it by hand to download it again.
- A release already in the queue could be grabbed a second time when it had a custom format score.
- **Timings** named the franchise instead of the anime, could show a time below zero for a release that came out early, and
  counted repeated downloads each time.
- **Filling in missing artwork held up other tasks**, such as Check Health and the release times, for as long as it ran.
  Artwork tasks now have a queue of their own.
- Filling in artwork got slower with every picture, as Sonoko read all the earlier ones again each time.
- Activity > Duplicates said Move All moves every file listed. It moves the extra copies only, and now says so.
- **Downloads in a folder of their own, such as batches, could be copied into the library again every minute.** Where Sonoko may
  not remove files from the download client's folder, it copied the first one, failed with "Permission denied", and started
  over. It now copies each file once, goes on with the rest, and leaves clearing the download to its client.
- A season's batch named like a movie was taken for the movie by itself. It now needs picking by hand.
- **Activity > Duplicates** missed files that are in two folders, which Shoko lists. They are listed now, and Move All moves the
  spare ones. Move Duplicates Automatically leaves them alone.
- Move All left an extra copy of an episode when AniDB also has that episode as a part of a film. It goes now, when the copy that
  stays holds that part too.
- **History** was blank when none of the entries on the page had an episode.
- **Missing Artwork** put every episode Jellyfin has no show for in one huge row.
- **System > Status** lists the disk space, which was always empty.
- Overviews no longer show AniDB's link codes.

### Changed

- The documentation is rewritten: a new front page, guides to using Sonoko and to Jellyfin, artwork and collections, and
  every setting and task. Six new animations show the features added since 0.1.17.

## [0.1.34] - 2026-12-31

### Added

- **Move and keep seeding** (Settings > Download Clients > Torrents): qBittorrent moves a finished torrent into Shoko's folder
  itself and goes on seeding it there. Shoko gets the file at once, there is one copy, and the folders can be on different
  drives. Needs qBittorrent 5.0 or later that can write to Shoko's folder; Sonoko checks that when you choose it.
- **Timings** (Activity > Timings): how long recent episodes took from release to being identified by Shoko, step by step,
  and which settings make them wait.

### Changed

- RSS sync goes by the release each franchise's audio rule names. For English audio that is the dub, so an anime that ended
  in Japan is still followed while its dub comes out. Before, its releases were refused 30 days after the last Japanese
  episode.
- A download about to finish, or just handed to Shoko, is checked every 10 seconds instead of every minute.

### Fixed

- RSS sync refused a new episode's release until AniDB's date for it, which is Japan's, had also begun in UTC. That could
  take about nine hours, or longer when nothing else made Sonoko look at its episodes again.

## [0.1.33] - 2026-12-30

### Added

- **Franchise Collections** (Settings > Connect): a Jellyfin collection for each franchise with two or more shows or movies
  there, so each stays a show or movie of its own instead of a season. Shoko's groups aren't involved. Preview Changes shows
  what would be made, Sync Now makes it, and it then follows your franchises. Off by default. Only collections Sonoko made
  are changed or deleted.

### Fixed

- With Jellyfin set to group shows into collections, the franchise page's Jellyfin view could miss the shows in them.

## [0.1.32] - 2026-12-30

### Added

- **Franchise Audit** (Series > Franchise Audit): compares every franchise with AniDB's relations and lists the series and
  movies that are somewhere else, with where AniDB puts them, the relation, and why they are where they are. **Move** puts
  one back, **Move All** all of them, and **Keep Here** takes one off the list. It can also list the series whose Shoko
  group doesn't match their franchise.

### Fixed

- Moving one anime with files to another franchise, as **Shoko Groups** sync does when Shoko's groups lead, could merge
  the two whole franchises.

## [0.1.31] - 2026-12-29

### Added

- **Pictures from TheTVDB**, for shows that only have a banner there. Turn it on with a v4 API key in Settings > General >
  Artwork; a user-supported key also needs a subscriber PIN. It offers banners, posters, backdrops, logos and clear art
  for shows, and filling in missing artwork uses it too. The show's TVDB ID comes from Shoko, or from TMDB when Shoko has
  none. It has not been tried with a real key yet: use **Test** after saving yours.

## [0.1.30] - 2026-12-29

### Added

- **Missing posters, backdrops, logos, thumbs and banners can be filled in**, from Shoko and the sites turned on in
  Settings > General > Artwork. Activity > Missing Artwork fills one kind in every library, **Fill Other Artwork** on an
  Artwork page fills them for one franchise, and each kind has a daily setting, off at first. Only empty places are
  filled, and nothing is taken for an anime whose TMDB season is uncertain. What the sites supply for a franchise has
  one Undo under **Changes**; pictures Shoko already had are only passed on to Jellyfin.
- **Language of Filled Artwork**, English or Japanese, for what is filled in.

## [0.1.29] - 2026-12-29

**Make a backup before updating.** This version changes the database, and 0.1.28 won't open it afterwards.

### Added

- **Whole MediUX sets**: **MediUX Sets** on a franchise's Artwork page lists the sets with posters or title cards for it,
  with their makers. Open one to see each picture beside the one it would replace, tick those you want, and use them all
  at once. Title cards go on the episodes Shoko links to the same TMDB episodes. Pictures you chose one by one start
  unticked, and so do posters for a season Sonoko isn't sure of.
- A set is one line under **Changes**, and one Undo puts back everything it replaced.
- **Follow** a set, and twice a day Sonoko adds what its maker adds or replaces, and the set's title cards for episodes
  new in Jellyfin. It only adds kinds you used from the set, and never over a picture you chose or one you left unticked.
  The **Follow Artwork Sets** task in System > Tasks does it, and can be run at any time.
- **Boxsets**: a set that is part of one says so, and the whole boxset can be opened and used for the franchise at once.

## [0.1.28] - 2026-12-29

### Added

- **Episode pictures on the Artwork page.** Show Episodes, under a season, lists each episode with the picture Jellyfin
  has for it, and says which have none, a poster, or the same one as other episodes. Press one to choose another from
  Shoko, TMDB or MediUX, or upload your own.
- **Thumbs, banners, clear art and disc art** for shows, seasons, movies and collections. Shokofin gives Jellyfin none of
  these, so Sonoko keeps the ones you choose and the **Check Artwork** task puts them back when Jellyfin loses them.
- **Activity > Missing Artwork** lists every episode without a picture of its own, and every show, season, movie and
  collection without a poster, backdrop, logo, thumb or banner, in all Shokofin libraries. It is checked once a day (the
  **Check Missing Artwork** task) or with Check Now.
- **Fill Episode Pictures**, there and on each Artwork page, gives episodes without a picture of their own the one Shoko
  has, or else TMDB's still if its token is set. Settings > General > Artwork can have the daily check do this.

### Changed

- The Artwork page says why an episode can seem to change with a poster: Jellyfin shows the season's or show's poster for
  an episode that has no picture.

### Fixed

- **fanart.tv works with just a personal key.** 0.1.27 wrongly asked for a project key as well.

## [0.1.27] - 2026-12-29

**Make a backup before updating** (System > Backup > Backup Now, and keep a copy outside Sonoko). This version changes
the database, and 0.1.26 won't open it afterwards: going back needs the backup.

### Added

- **Artwork page**, from a franchise's toolbar, for Jellyfin 12 libraries made by Shokofin (Jellyfin's URL and API key
  in Settings > Connect). It shows the pictures Jellyfin has for the franchise's shows, seasons, movies and collections,
  and which items share their pictures.
- **Choose a poster, backdrop or logo**: press a picture, then take one Shoko has or upload your own. The choice reaches
  the anime in every library, and stays after scans and "Replace existing images". Each choice can be undone under
  **Changes**. This needs an **administrator's** key in Settings > Shoko.
- **Only This One** gives one show, season, movie or collection its own picture, such as a show poster that differs from
  season 1's. The **Check Artwork** task puts it back when Jellyfin loses it: within minutes of a scan, or within an hour.
- **Pictures from MediUX, TMDB and fanart.tv**, each off until turned on in Settings > General > Artwork. MediUX needs no
  key, TMDB a Read Access Token, and fanart.tv a project key. The window says which TMDB season it took the anime for,
  warns when that is unsure, and lets you pick another. TMDB and fanart.tv have not been tried with real keys yet: use
  **Test** there.
- System > Status warns when a `poster.jpg` beside the videos is in the way of a chosen picture, when something keeps
  replacing one, and when Shokofin's settings ignore Shoko's preferred images.

### Known limits

- Episode stills and banners can't be chosen yet.
- Not tried yet: large libraries, and Shokofin's Lax mode.

## [0.1.26] - 2026-12-28

### Added

- **The franchise page's Jellyfin window checks episode pictures**: per season, how many of the episodes you have show
  a still, the show's poster, another poster, or nothing. Episodes in TV seasons whose picture is a poster are flagged,
  with the fix in Jellyfin (Refresh Metadata with Replace all metadata and Replace existing images); a movie's own
  poster on its one episode isn't.

## [0.1.25] - 2026-12-28

### Added

- **The franchise page's Jellyfin window checks each season's own list** against the show's whole episode list, and
  warns when seasons' episodes are missing from the whole list. That happens after a regrouping, when episodes keep an
  old show's key, and makes apps that load a show in one go (Moonfin's Frost layout, for one) show only some seasons.
  The warning names the fix in Jellyfin: Refresh Metadata with Replace all metadata on the show. Seasons' own counts
  now show too.

## [0.1.24] - 2026-12-27

### Added

- **Jellyfin** button on a franchise's page, once Jellyfin has a URL and an API key (Settings > Connect): the Jellyfin
  shows holding the franchise's anime, with each show's seasons and episodes exactly as Jellyfin sends them to every
  app, missing episodes counted apart. Shows whether an app that shows fewer seasons is leaving them out, or Jellyfin
  has fewer.

## [0.1.23] - 2026-12-27

### Fixed

- **Settings > Tags gave an error** as soon as any tag existed: the page read lists Sonoko's tag details didn't send.
  Tag details now list every use of a tag (franchises, download clients, notifications, release and delay profiles),
  so a tag in use is no longer shown as unused, and the page treats a missing list as empty.
- **A franchise's expand arrows didn't line up**: each was centered in the space its title left, so longer titles
  pushed it right. The arrows now sit at the right end, beside the entry's buttons, in one column.

### Removed

- **Auto Tagging** on Settings > Tags, which came with Sonarr's interface. Sonoko has no auto-tagging, so its Add
  Auto Tag window could not save, and a tag's details window asked for auto tags that don't exist.

## [0.1.22] - 2026-12-27

### Added

- **System > Status > Services**: a row for every service Sonoko works with, working or not: Shoko, Jellyfin, the
  Shokofin plugin, Prowlarr and each download client (SABnzbd, qBittorrent), with its state, version and what is
  wrong. For Shokofin it shows whether its live link to Shoko is up (without it, new files reach Jellyfin only through
  library scans), whether Auto Connect on Start and File Events are on, and whether Shoko is reachable; for Jellyfin,
  whether a library scan is running, which holds back new files. Checked every 15 minutes by Check Health, or at once
  with the refresh button. Jellyfin's and Shokofin's problems also appear under Health.
- **Settings > Connect > Jellyfin**: Jellyfin's address and an API key (sealed), with Test. Sonoko only reads from
  Jellyfin.
- **Shoko Groups with Shokofin** (`docs/shokofin.md`): which Sonoko, Shoko and Shokofin settings make a franchise one
  Jellyfin show, a collection, or several shows, with recipes and troubleshooting.

## [0.1.21] - 2026-12-26

### Added

- **Shoko Groups** (Settings > Shoko, off by default): keep franchises and Shoko's groups in step, in the direction
  you choose. Franchises drive groups; Shoko's groups drive franchises; or franchises place new series and your moves
  in Shoko win. When groups lead, each franchise records everything set on its group: custom name (also the
  franchise's title) and description, preferred series, your tags, preferred images (with a copy of images you
  uploaded), and nested subgroups with their series. When franchises lead, these are written back, so a Shoko installed
  afresh gets its groups exactly as they were. **Preview Changes** shows what a sync would do; the **Sync Shoko
  Groups** task runs every 6 hours.

### Fixed

- **Remove did nothing for a download Shoko had linked to other episodes**: it stayed on the queue for good, whether
  removed with the x or Remove Selected. Removing it now takes it off the queue; its files stay in Shoko.
- **Batches with extras were flagged "linked to other episodes".** A download counted as linked elsewhere as soon as
  Shoko linked any episode it wasn't grabbed for, so a season pack with openings, endings or specials, or a whole
  season grabbed for one episode, was flagged although Shoko had imported what was wanted. It now counts as imported
  when Shoko linked at least one of its episodes; only a download linked to none of them is flagged. Downloads
  flagged before are judged again on the next queue poll.
- **Import's window offers Remove from queue** (and Remove All) for finished downloads it can't move on, rather than
  only saying to remove them.

## [0.1.20] - 2026-12-25

### Added

- **Monotone**, a theme after qui's Perpetuity: one cyan on deep teal, text included, solid cyan buttons and selected
  items with dark text, and the whole interface in a monospace font. Themes can now set their own font
  (`ui/scripts/build-themes.py`).

### Fixed

- **Import Selected** and the person icon on the queue opened Sonarr's manual import, which Sonoko never had, so they
  always answered "No video files were found", under a "Multiple Queue Items" title even for one item. They now
  import into Shoko: a finished download is handed off now (a torrent waiting to finish seeding with Seed, then move
  stops waiting), a blocked hand-off is tried again, and an unrecognized download is sent to Shoko again. A window
  lists what happened to each item, or what it needs instead. The person icon also shows for torrents waiting to
  finish seeding.

## [0.1.19] - 2026-12-24

### Fixed

- **Batches are followed to the last file.** A season pack or batch was marked imported as soon as Shoko had
  identified its first file, and its other episodes went back to missing (and could be searched again). Sonoko now
  waits until Shoko has every file it placed, finding the ones Shoko has already moved by their size.
- **No more leftovers from usenet jobs.** With Remove Completed on, SABnzbd now deletes a finished job's folder (its
  samples, `.nfo` and `.par2` files) when the job leaves its history, since its video files are already in Shoko's
  folder. Jobs Shoko did not identify are cleaned up too.
- **No more leftovers from moved torrents.** With Move or Seed, then move, a torrent now leaves qBittorrent after its
  files are in Shoko's folder, and qBittorrent deletes what is left of it. A hand-off that stops half way keeps the
  torrent in qBittorrent. Hardlinked torrents are unchanged: they keep seeding and keep their files.
- **A torrent that finished before Sonoko chose its files keeps them all**, and every video file in it goes to
  Shoko, instead of one episode's file with the rest left in the download folder.

### Changed

- Hand-offs, verification and unrecognized downloads are written to the log, not only to history, and a warning is
  logged when a hardlink was not possible and the file was copied.

## [0.1.18] - 2026-12-24

### Added

- **Torrent RSS feeds** (Settings > Indexers > Torrent RSS Feeds): add a Nyaa search's RSS link, SubsPlease's feed, a
  private tracker's or any other torrent RSS feed. RSS sync reads each enabled feed beside Prowlarr's RSS indexers
  and grabs new releases for monitored episodes of airing anime, decided by your profiles, custom formats and audio
  rule. A feed's address is kept encrypted, since a private tracker's holds a passkey. **Test** lists its newest
  releases, and the list shows when each feed was last read.
- **Seeding limits**: qBittorrent clients get a **Seed Ratio** and **Seed Time**, given to every torrent Sonoko adds,
  and a feed can set its own. qBittorrent stops each torrent at its limits; with Remove Completed on, Sonoko then
  takes it out of qBittorrent.
- **Seed, then move** (Settings > Download Clients > Torrents): a finished torrent seeds until qBittorrent stops it
  at its limits, then moves to Shoko. **Hardlink** still imports as soon as a torrent finishes and keeps it seeding,
  and **Move** still moves it at once, for torrents from feeds and indexers alike.

## [0.1.17] - 2026-12-24

### Added

- **Seasonal anime on Add New.** A **Subbed / Dubbed** switch and a season list sit above the search bar, and below it
  a grid of the season's posters from [AnimeSchedule.net](https://animeschedule.net). Select one to add it. Anime
  already in your library are left out: those in a franchise, in Shoko's collection, or related by AniDB to an anime
  in a franchise. **Dubbed** shows only anime with an English dub. It needs an AnimeSchedule.net application token
  (Settings > General > AnimeSchedule.net).
- **The calendar** (sidebar > Calendar): your franchises' episodes by week, month, day, forecast or agenda. Franchises
  whose audio rule is English follow AnimeSchedule.net's dub release times. The others take subbed times from
  Shoko's airing calendar or AnimeSchedule.net (**Subbed Episode Times**), and fall back to the AniDB air date.
- `SONOKO_ANIMESCHEDULE_URL` points Sonoko at another address for AnimeSchedule.net's API (for a relay or a test
  stand-in).

## [0.1.16] - 2026-12-24

### Changed

- **A new logo**: the character's laughing face in Sonoko's navy badge with the pink ring and petal. The header,
  sign-in page, browser and phone icons, the README banner, the social preview and the plugin's icon in Shoko all use
  it.

## [0.1.15] - 2026-12-24

### Added

- **50 colour themes** in Settings > UI, picked from a grid of previews, beside Sonoko's own Light, Dark and Auto:
  from Tidewater, Nocturne, Fjord and Shinjuku Night to Phosphor, Vaporwave and Void, five of them light (Café au
  Lait, Washi, Lotus Pond, Tape Deck, Ledger Light). Each is a small palette that `ui/scripts/build-themes.py` turns
  into every colour the interface uses, so pages, forms, alerts, buttons and the header all follow it, and the
  sign-in page too.

- **Audio Check Scope** (Settings > Indexers > Options): which library files are checked for the wanted audio, listed
  on Activity > Wrong Audio and moved for it. **Skip openings, endings and other extras** (the default), **Skip
  extras and specials**, or **Check every file**. Openings and endings are often only in Japanese, so they were
  listed as wrong audio and could be moved. A file is skipped only when every episode it holds is of a skipped
  type (AniDB's credit, trailer, parody and other types; specials too with the second choice). Releases are still
  judged by the audio rule as before.

## [0.1.14] - 2026-12-24

### Added

- **Move All** on Activity > Wrong Audio and Activity > Duplicates. One button moves every file on the list into its
  check folder, as a background job (Move Wrong Audio, Move Duplicates), with the result shown on the page and in
  System > Tasks. Duplicates keep the best copy of each episode, and a file that is the only copy of some episode
  never moves; hardlinks of torrents still seeding are only unlinked. The button stays disabled, with a link to the
  setting, until the folder is set.
- **Audio language slide** in the README, and setup instructions with two ways to mount folders: one mount of the
  common root (keeps hardlinks) or one mount per folder.

## [0.1.13] - 2026-12-24

### Fixed

- **Files with English audio flagged as lacking it.** Shoko passes MediaInfo's language tag through as it is, and
  that can carry a region (`en-US`, `ja-JP`); Sonoko only knew `en` and `eng`, so a dual-audio file could be called
  Japanese-only. Regions are understood now, tracks already recorded are read again the same way, and the health
  warning drops the files it wrongly named.

### Added

- **Activity > Wrong Audio.** Every file in the library whose audio tracks (from Shoko's media info) lack what its
  franchise's audio rule wants, not only Sonoko's own downloads: the new Check Library Files task (System > Tasks,
  every 6 hours) reads the audio of each file in a franchise with a rule. Keep a file to take it off the list, delete
  it through Shoko, or move it out for checking.
- **Clean-up folders.** Settings > Download Clients > Library Clean-up names a wrong-audio folder and a duplicates
  folder in Sonoko's container (mount `/wronglanguage` and `/duplicates`, say). Moving puts a file under
  `<folder>/<franchise>/` and has Shoko forget it without deleting it, so you can check Shoko and your library before
  deciding what becomes of it. Duplicates has a Move button too. With **Move Wrong Audio Automatically** or **Move
  Duplicates Automatically** on, Check Library Files does the moving; duplicates keep the best file of each episode,
  and a file that is the only one of some episode never moves.
- **Hardlinks are unlinked, not moved.** A library file that is a hardlink of a torrent still in its client is only
  removed from the library through Shoko; the client keeps its copy. When none of the torrent's files is left in
  Shoko, its download shows in Activity > Queue as **Orphaned (wrong language)** or **Orphaned (duplicate)** until it
  leaves the client.

## [0.1.12] - 2026-12-19

### Added

- **Switch scheduled tasks on and off** on System > Tasks. Missing Episode Search (off by default), RSS Sync,
  Re-search Deleted Episodes and Backup have an **Enabled** checkbox. Until now Missing Episode Search could only be
  turned on through the API. The tasks Sonoko needs to work (the Shoko re-sync, the download client poll, health
  checks and the rest) cannot be switched off.

## [0.1.11] - 2026-12-19

### Added

- **Sonoko serves the plugin to Shoko.** Add `http://<sonoko>:8995/plugin/repository.json` as a plugin repository in
  Shoko, and Shoko installs and updates the plugin from Sonoko, without reaching GitHub. The Docker image builds and
  carries the plugin of its own version; without Docker, drop a release's plugin zip into the config folder's
  `plugin` folder. Settings > Shoko shows the address with a copy button, and the versions served. The GitHub
  repository keeps working as before.

## [0.1.10] - 2026-12-19

### Fixed

- **"Invalid date" on System > Tasks.** A task switched off (Missing Episode Search is, until turned on) has no next
  run, which the page tried to show as a date. It now reads "Disabled", and keeps showing the task's interval.

### Added

- **Search All Missing Pause** under Settings > Indexers > Options: seconds between its searches, 5 to 3600
  (default 30). A change applies to a run already going.

- **Search All Missing.** A button on the Series page's toolbar works through every monitored missing episode, never
  searched first, then searched longest ago. Where an entry has several missing episodes it searches the entry once
  (batches included); otherwise the episode. It pauses between searches (30 seconds by default, Search All Missing
  Pause), waits while another search or RSS sync is queued or running, and applies every
  rule an automatic search does (quality, audio, blocklist, delay). Progress shows on System > Tasks and on the
  button ("Stop Searching (N to go)"), which stops it. It is only available with automatic search on for at least
  one enabled Prowlarr indexer, or Anime Tosho turned on with its Automatic Search switch; otherwise the button is
  disabled and says why, and the server refuses the command.

## [0.1.9] - 2026-12-19

### Fixed

- **A search right after saving the Prowlarr settings could say no indexer is enabled.** Sonoko reads Prowlarr's
  indexer list in the background after the settings are saved; a search before that finished found no indexers and,
  since 0.1.6, reported that none was enabled. It now reads the list first when it has none.

### Added

- **Audio rule, layer four: learning from your files.** When a release's name shows no English audio and Anime
  Tosho cannot tell its tracks, Sonoko looks at your files in the same franchise from the same release group. If
  Shoko's media info shows an English track in one of them, that group counts as a dub group for the franchise (only
  that one) and the release is decided again. It reads up to three files for each of up to ten groups per search,
  and remembers each file's tracks for a week. "Learn Dub Groups From Your Files" under Settings > Indexers > Options
  turns it off.

## [0.1.8] - 2026-12-19

### Added

- **Audio rule, layer three: checked after import.** Once Shoko verifies a grabbed file, Sonoko reads its audio
  tracks from Shoko's media info and checks them against the franchise's audio rule. A file without the wanted audio
  is flagged, never removed: a "wrong audio" event in History with the tracks found, and a warning on System > Status
  for as long as the file stays in Shoko (it clears when you delete or replace the file). When Shoko has not read
  the file's media info yet, Sonoko checks again on later polls, for up to six hours.

## [0.1.7] - 2026-12-19

### Added

- **Audio rule, layer two: the audio tracks themselves.** For franchises with an audio rule, Sonoko reads a
  release's actual audio tracks from Anime Tosho's MediaInfo before taking it, found by Anime Tosho's own ID or by the
  torrent's info hash (so releases found through Prowlarr are covered too, when Anime Tosho mirrors them). Known
  tracks outweigh the name: a release with an English track passes the English rule without a dub term, and one
  named "Dual Audio" with only a Japanese track is rejected. Releases Anime Tosho does not know, or has not processed
  yet, keep the name rule. Interactive search shows the tracks ("Audio: japanese, english"). It checks the best 15
  releases a search would take, four at a time, and remembers the answers for a day. "Check Audio Tracks" under
  Settings > Indexers > Options turns it off.

## [0.1.6] - 2026-12-18

### Added

- **Audio language rule.** Each franchise can require English audio, Japanese audio, or any (Edit window), with a
  library default under Settings > Indexers > Options. "English audio required" takes only releases whose name
  shows English audio: a dub or dual-audio term from an editable list, a dual- or multi-audio tag, or a group on the
  dub-group list. A release that says nothing about its audio is rejected, since most subbed releases say nothing
  either. "Japanese audio" refuses English-only dubs and accepts dual audio. Rejected releases show the reason in
  interactive search and can still be grabbed by hand; automatic searches and RSS never take them.

- **Move torrents instead of hardlinking them.** Settings > Download Clients > Hand-off to Shoko > Torrents:
  "Hardlink" (the default) keeps torrents seeding; "Move" takes a finished torrent out of the download client (its
  data kept) and moves its files into Shoko's folder, as usenet downloads are.

### Fixed

- **Indexers set to interactive search only were used by automatic searches.** With no indexer enabled for
  automatic search, Sonoko sent Prowlarr an empty indexer list, which Prowlarr reads as "every indexer". So a search
  again after a failed download, or Search Monitored, used indexers meant for interactive search only. Now nothing
  is searched, and the job says no indexer is enabled for automatic search.
- **Anime Tosho joined automatic searches.** It has its own switch now, "Automatic Search" under Settings > Indexers
  > Options, off by default: interactive searches only.
- **A path problem no longer costs the release.** When the hand-off cannot read the download (a wrong path map) or
  write to Shoko's folder, the download was marked failed: blocklisted, deleted from the client and searched again.
  Now it waits as "import blocked": kept in the client, not blocklisted, not searched again, and handed off on the
  next poll once the path works. Problems with the release itself (no video files, a sample, the wrong show or a CRC
  mismatch) still fail it.
- **One hand-off per download at a time.** Two hand-offs of the same download could run together (a poll queued it
  again while it ran); the second found the files already moved and marked a placed download blocked.

## [0.1.5] - 2026-12-18

### Fixed

- **Network errors say why.** "could not reach Anime Tosho: error sending request" (and the same for Prowlarr, Shoko,
  Sonarr and download clients) now goes on with the cause: a DNS failure, a refused or timed-out connection, or a TLS
  problem. A search that fails the same way for every query says so once.
- **The queue no longer reads the whole catalog.** Each refresh of the Queue page read every episode of the library
  (seconds on a large one, every minute) to name the entries of a few downloads; it now reads those episodes only.
- **Entry names in the entry search window.** Its title names the entry rather than "Season 4", and the footer reads
  "154 episodes" rather than "154 episodes in season". A failed search shows Sonoko's message as it is.

## [0.1.4] - 2026-12-18

### Fixed

- **"database is locked" after every Shoko sync on a large library (still in 0.1.3).** After each sync, even the
  routine files-only one, Sonoko rebuilt every franchise back to back, and the stream of short writes kept job lanes
  and scheduled tasks from ever getting the database. Now a files-only sync rebuilds no franchise (files never change
  a layout; episode status is refreshed once), a rebuild that would write the same layout writes nothing at all, and
  a batch pauses briefly between franchises so waiting work gets in.

## [0.1.3] - 2026-12-18

### Added

- **Anime Tosho by AniDB ID.** Settings > Indexers > Options can turn on Anime Tosho, which Sonoko asks for wanted
  episodes by their AniDB anime and episode IDs rather than by title. Its releases are placed by those IDs, checked
  against the title (a disagreement is shown as uncertain and not grabbed automatically). Torrents by default, NZBs
  optionally; it works without Prowlarr. No account or API key is needed.

### Fixed

- **"database is locked" during a re-sync of a large library.** Rebuilding each franchise refreshed the episode
  status of the whole library inside that franchise's write, so a full re-sync held the database's write lock for
  minutes and job lanes and scheduled tasks failed with "database is locked". A rebuild now refreshes its own
  franchise's episodes only (the whole library is refreshed once, after the batch), and absolute numbers are written
  in one statement instead of one per episode.
- **Searching an entry with its own name.** An entry such as "Dragon Ball Super: Beerus" in the Dragon Ball franchise
  is now searched by its own title only (`Dragon Ball Super Beerus 04`). Before, Sonoko also searched franchise-wide
  numbers like `Dragon Ball S33 04` and an absolute number counted from the first Dragon Ball. Those are kept only for
  entries that are a season of the franchise's own show (`Overlord III`, `Title 2nd Season`).
- **Punctuation in search queries.** Titles are searched without punctuation (`Super: Beerus` becomes
  `Super Beerus`, `Re:Zero` becomes `Re Zero`), since indexers match words.
- **No season numbers.** A franchise's entries are not seasons, so no page shows a season number any more: the
  franchise page's entries drop "Season N", the episode window reads "Dragon Ball / Dragon Ball Super: Beerus / 04"
  rather than "33x04", and the queue, history, interactive search, manual grab, unknown-item mapping and queued
  searches name the entry ("Dragon Ball Super: Beerus · 04"). The layout editor marks main-line entries "Main line".
  Episodes and releases from the API carry `seasonTitle` for this. Search jobs list the queries they sent.

## [0.1.2] - 2026-12-18

### Fixed

- **Movies listed whole and in parts.** AniDB lists some movies (and OVAs) as "Complete Movie" next to "Part 1 of 2"
  and "Part 2 of 2", and Shoko imports either. With the complete movie, the parts no longer show as missing (nor are
  searched for), and with all the parts, the complete movie no longer does, as in Shoko.

### Changed

- The loading screen shows Sonoko's logo and lines of its own, in place of Sonarr's logo and jokes.
- The plugin is versioned with the app (0.1.2, no changes of its own).

## [0.1.1] - 2026-12-18

### Fixed

- **"Database is locked" on large libraries.** Recomputing episode statuses ran a subquery per episode against every
  file, which took up to 18 seconds on a real library and held SQLite's write lock meanwhile, so scheduled tasks and
  job lanes timed out. It is now one pass (0.15 s for 60,000 episodes), and two missing indexes are added.

### Changed

- The new anime-themed logo in the app: the header, the sign-in page and the browser icons.
- The plugin is versioned with the app (0.1.1, no changes of its own).

## [0.1.0] - 2026-12-17

The first release: Sonoko, and its Shoko companion plugin, as the design bible describes them.

### Sonoko

- **Shoko mirror:** Shoko's AniDB anime (owned or not), relations, episodes, files and managed folders, kept in step
  through Shoko's SignalR events, with a full re-sync after reconnects and daily.
- **Franchises:** collected anime grouped along AniDB's sequel, prequel and side-story relations and ordered by air
  date, the main line numbered as seasons; a layout editor with overrides; "waiting for AniDB data" while Shoko
  fetches related anime.
- **Sonarr's web UI**, ported: the library, franchise pages with entries as season panels, Add New with a preview,
  Activity (queue, history, blocklist, duplicates), Settings and System.
- **Settings in the app:** Shoko, Prowlarr, SABnzbd and qBittorrent, path maps, quality definitions and profiles,
  custom formats, release and delay profiles; an import from Sonarr (from a running Sonarr or a backup file);
  secrets sealed with AES-GCM.
- **Search and decisions:** Sonarr's release parser ported with an anime layer, mapping releases to AniDB episodes
  with a confidence, ten decision checks, interactive and automatic search through Prowlarr.
- **Downloads:** grabs to SABnzbd and qBittorrent, the queue with failure handling and re-search, the hand-off into a
  Shoko drop source (torrents hardlinked and left seeding), and verification as Shoko recognises the file
  ("verified, other episodes" flagged).
- **After the bible's milestones:** RSS sync and re-search on delete (both off by default), choosing files in a
  multi-file torrent, mapping unknown queue items by hand, the internal event bus and `/api/v3/ws`, and Connect
  (webhook and Discord) for On Grab, On Verified, On Unrecognized, On Download Failure and On Health Issue.
- **Jobs:** a persistent job queue with worker lanes and back-off, scheduled tasks, backups and restore.
- **Security:** an account required by default, a rotatable API key, no CORS for other origins, API keys kept out of
  error messages and logs, file writes checked to stay inside Shoko's managed folders.

### Shoko companion plugin (Shoko Server 6.0)

- Fetches the AniDB anime related to what you import, following only franchise relations (sequel, prequel, side
  story, parent story, summary, full story; alternative version if you turn it on), through Shoko's own AniDB queue.
- `/api/plugin/sonoko/v1`: status, the franchise graph around an anime, fetch requests, and what is pending.

### Tested against

Real Shoko Server 6.0.1 (built from its tag, with the plugin), qBittorrent 4.6 and 5.3, SABnzbd 4.2 and 5.2,
Prowlarr 3.1 and Sonarr 4.0, in CI. Not yet: AniDB identifying files (tests never contact AniDB), Shoko v5.
