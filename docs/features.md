# Sonoko settings, and what each one does

This page lists every setting in Sonoko, page by page in the order of the sidebar, and what changing it does. The
[README](../README.md) explains what Sonoko is and walks through the first setup. [install.md](install.md) covers
folders and Docker, and the [reference](reference.md) lists the environment variables.

Defaults are given where they matter. "Automatic search" means a search Sonoko starts by itself or from a
**Search Monitored** button; "interactive search" means the list of releases you pick from by hand.

## Contents

- [Settings > Shoko](#settings--shoko)
  - [Shoko Groups](#shoko-groups)
- [Series > Franchise Audit](#series--franchise-audit)
- [Settings > Profiles](#settings--profiles)
- [Settings > Quality](#settings--quality)
- [Settings > Custom Formats](#settings--custom-formats)
- [Settings > Indexers](#settings--indexers)
- [Settings > Download Clients](#settings--download-clients)
- [Settings > Connect](#settings--connect)
- [Settings > Tags](#settings--tags)
- [Settings > General](#settings--general)
- [Settings > UI](#settings--ui)
- [A franchise's Edit window](#a-franchises-edit-window)
- [System > Status](#system--status)
- [System > Tasks](#system--tasks)
- [Add New and the Calendar](#add-new-and-the-calendar)
- [Buttons that start work](#buttons-that-start-work)

## Settings > Shoko

### Status

Read-only. Shows whether Shoko can be reached and its version, whether Sonoko is receiving Shoko's live events, the
version of the Sonoko plugin inside Shoko, and when Sonoko last copied Shoko's library.

### Connection

| Setting | Effect |
| --- | --- |
| **URL** | Shoko's address, such as `http://shoko:8111`. Saving reconnects at once and copies Shoko's library again. |
| **API Key** | A key made in Shoko **by an administrator**. Sonoko uses it for every request, and Shoko lets only administrators change groups and set or upload images. Leave it empty to sign in with a user instead. |
| **Username**, **Password** | A Shoko **administrator**, used when there is no API key. Deleting files, changing groups and setting images need admin rights. |
| **Device Name** | The name Shoko shows for Sonoko's sign-in (default `sonoko`). |
| **Test** | Checks the address and credentials without saving, and reports Shoko's version and whether the plugin is installed. |

The passwords and keys you save are locked with `SONOKO_SECRET_KEY` before they are stored.

### Plugin Repository

| Setting | Effect |
| --- | --- |
| **URL** | Read-only. The address to add in Shoko's **Settings > Plugins** so Shoko installs and updates the Sonoko plugin from Sonoko. Use the address Shoko reaches Sonoko at (such as `http://sonoko:8995/...`), not `localhost`. |
| **Versions Served** | The plugin versions Sonoko is offering. The Docker image carries the one that matches it. |

### Shoko Folders

Read-only. Shoko's managed folders, and which is the **Drop Source** (where Sonoko puts finished downloads) and which
are **Drop Destinations** (your library). Change these in Shoko.

### Path Maps

Each map translates a path Shoko reports into the path Sonoko sees for the same folder, for example `/anime/library`
→ `/data/anime/library`. Needed whenever Shoko's container and Sonoko's mount the folder at different paths. Sonoko
tests each map with real files when you save it. One map for the root of your library covers every destination folder
inside it. The library clean-up uses these maps to find files to move.

### Shoko Groups

Keeps Sonoko's franchises and Shoko's groups in step. Off by default.

| Setting | Effect |
| --- | --- |
| **Direction** | **Off**: nothing is synced. **Franchises drive Shoko groups**: each franchise's series go into one Shoko group, and recorded group details are written to it. **Shoko groups drive franchises**: each top-level Shoko group becomes one franchise, and its details are recorded; Shoko is only read. **Franchises place new series, then Shoko groups win**: a series Sonoko hasn't placed yet goes into its franchise's group; a series you move to another group in Shoko takes its franchise along, and the group's details are recorded. A saved direction syncs every 6 hours. |
| **Name Groups After Franchises** | When Sonoko writes groups: a group with no recorded name gets its franchise's name, as a custom name in Shoko. Off: such groups keep Shoko's automatic names. |
| **Preview Changes** | Lists what a sync in the selected direction would change, without changing anything: groups created or updated and the series moved, anime moved between franchises, and group details to write. |
| **Sync Now** | Runs a sync in the saved direction. |

How it works:

- **One group per series.** Shoko keeps a series in exactly one group, so an anime can't be in two groups at once. Groups
  can sit inside groups: Sonoko treats each top-level group as one franchise, and its subgroups as part of it.
- **Group details are kept.** When Shoko's groups lead, each franchise records everything set on its group: the custom
  name (which also becomes the franchise's title), the custom description, the preferred series, your tags on it,
  its preferred image of each type, and its subgroups, nested, with their series and their own details. When
  franchises lead, these are written back. A Shoko installed afresh (or a fresh Sonoko restored from a backup) gets
  its groups exactly as they were.
- **Only collected anime take part.** Entries Shoko doesn't have yet, such as an upcoming sequel, stay where AniDB's
  relations put them, so Sonoko keeps searching for them in the right franchise.
- **Series outside franchises are never moved**, and a group shared with them is never taken over.
- **Shoko regrouping everything** (its "recreate all groups") isn't mistaken for your moves: when most series Sonoko
  placed change groups at once, franchises stay as they are and the series are placed again.
- **Connecting to another Shoko** (a new URL) forgets which groups were synced; the recorded details stay and are
  written to the new Shoko.
- Images are kept by their ID in Shoko, which comes from their source, so the same TMDB or AniDB image is found in
  any Shoko once it has the anime's metadata (until then, a sync reports images waiting). An image you uploaded
  yourself exists only in the Shoko you uploaded it to: Sonoko keeps a copy in its database and uploads it again.
- Counts, sizes, dates and watched state aren't group settings in Shoko (it works them out from episodes and
  files), so they aren't part of the sync.
- Press **Preview Changes** before saving a direction: the first sync can move many series or anime.
- With Jellyfin, [Shoko Groups with Shokofin](shokofin.md) explains which settings make a franchise one show, a
  collection, or several shows.

## Series > Franchise Audit

Compares every franchise with what AniDB's relations alone would make of the library, and lists each series or movie that
is somewhere else. Opening the page checks; nothing is changed until you press a button.

| Column | Shows |
| --- | --- |
| **Now In** | The franchise it is in. |
| **AniDB Puts It In** | The franchise that holds most of what it belongs with, or a franchise of its own. |
| **Why** | The relations that connect it there, and what put it where it is: placed by hand, by Shoko Groups sync or in a merge; split off; a cut relation; or something it is related to was moved. |

- **Move** puts it where AniDB has it and removes the layout change that held it apart, so later AniDB updates reach it
  again. **Move All** does that for every one listed, one after another. Files are never touched. A franchise left empty
  is removed, with its settings.
- **Keep Here** takes it off the list. **Show Kept** lists those, and **List Again** undoes it. One you kept is listed
  again once it is in another franchise.
- The rules are the ones franchises are built with: sequels, prequels, side and parent stories, summaries and full stories
  join; alternative versions and shows that only share a setting or characters don't.
- AniDB has no list of franchises, so a wrong or missing relation there isn't found. Neither is a relation over an anime
  Shoko has no data on yet; the page says how many there are.
- When **Shoko groups drive franchises**, the page only lists: a sync would undo a move, so move the series in Shoko. When
  Shoko's groups win afterwards, a move here leaves Shoko's group as it was.
- **Compare with Shoko's Groups** lists the series whose group doesn't match their franchise: the same as **Preview
  Changes** with franchises leading.

## Settings > Profiles

### Quality Profiles

A quality profile decides which qualities a franchise accepts and when Sonoko stops upgrading. Each franchise uses
one.

| Setting | Effect |
| --- | --- |
| **Name** | Shown when you pick a profile for a franchise. |
| **Upgrades Allowed** | On: Sonoko replaces a file with a better one until the cutoff is reached. Off: the first acceptable release is kept. |
| **Upgrade Until** | The cutoff quality. Once an episode has a file at this quality, Sonoko stops looking for better ones. |
| **Qualities** | Tick the qualities to accept, and drag them into order: higher in the list is better. Grouped qualities count as equal. |
| **Minimum Custom Format Score** | Releases scoring below this (from your custom formats) are rejected. |
| **Upgrade Until Custom Format Score** | Once a file reaches this score, Sonoko stops upgrading for better formats. |

A profile used by a franchise can't be deleted, and neither can the last one.

### Delay Profiles

A delay makes Sonoko wait before grabbing, so a better release can turn up first.

| Setting | Effect |
| --- | --- |
| **Preferred Protocol** | Usenet or torrent first, when both have an equal release. |
| **Usenet Delay**, **Torrent Delay** | Minutes to wait after a release appears before grabbing it. |
| **Bypass if Highest Quality** | Grab at once when the release is already the profile's best quality. |
| **Bypass if Above Custom Format Score**, **Minimum Custom Format Score** | Grab at once when the release's custom format score reaches the minimum given. |
| **Tags** | Only franchises with a matching tag use this delay profile. The default profile (no tags) applies to the rest and can't be deleted. |

### Release Profiles

| Setting | Effect |
| --- | --- |
| **Name**, **Enable Profile** | A label, and whether the profile is used at all. |
| **Must Contain** | A release is only accepted if its name contains one of these terms. |
| **Must Not Contain** | A release containing any of these terms is rejected. |
| **Indexer** | Limit the profile to one indexer, or leave it for all. |
| **Tags**, **Excluded Tags** | Use the profile only for franchises with a matching tag, and never for franchises with an excluded tag. |
| **Reject Unaired Releases**, **Air Date Grace Period** | Kept from Sonarr's form; Sonoko doesn't use them. |

## Settings > Quality

### Quality Definitions

For each quality (480p, 720p, 1080p, and the source it came from), the smallest and largest size Sonoko accepts per
minute of video, and the preferred size. A release outside the range is rejected; between equal releases, the one
closest to the preferred size wins. Anime episodes' lengths come from AniDB.

## Settings > Custom Formats

A custom format gives releases a score when their name matches what you describe: a release group, a word such as
"BD", a codec, a resolution, and so on. Each quality profile gives every format a score, and the scores add up.

| Setting | Effect |
| --- | --- |
| **Name** | Shown in release lists and in profiles. |
| **Conditions** | What the release must match: release title (text or regular expression), release group, source, resolution, size, indexer flag, and others. Each can be required, or negated ("must not"). |
| **Include Custom Format when Renaming** | Kept from Sonarr's form; Sonoko never renames files, so it has no effect. |

Higher scores win between releases of equal quality, and the profile's minimum and cutoff scores apply. **Import from
Sonarr** brings your existing formats over.

## Settings > Indexers

### Prowlarr

| Setting | Effect |
| --- | --- |
| **URL** | Prowlarr's address, such as `http://prowlarr:9696`. |
| **API Key** | From Prowlarr's **Settings > General**. |

### Indexers

The indexers you set up in Prowlarr, listed by Sonoko. You don't add indexers here; you choose what each is used for:

| Setting | Effect |
| --- | --- |
| **RSS** | Used by RSS sync to catch new releases. |
| **Automatic Search** | Used when Sonoko searches by itself. Turn this off (and leave Interactive Search on) for indexers you only want to search by hand. |
| **Interactive Search** | Used when you open the release list for an episode. |
| **Priority** | Between two otherwise equal releases, the indexer with the lower number wins (1 to 50, default 25). |

### Torrent RSS Feeds

Your own torrent RSS feeds, such as a Nyaa search's RSS link, SubsPlease's feed, or a private tracker's. RSS sync
reads each enabled feed beside Prowlarr's RSS indexers and grabs its releases the same way: only for monitored
episodes of anime that are airing, and only releases your profiles, custom formats and audio rule accept. **RSS Sync**
(under Options) must be on. A feed's torrents reach Shoko by the **Torrents** setting in Settings > Download Clients,
like every other torrent.

| Setting | Effect |
| --- | --- |
| **Name** | Shown in the queue, history and release lists. |
| **Feed Address** | The RSS address. Kept encrypted, since a private tracker's address holds your passkey, and shown afterwards only as its site and path. Only `http` and `https` addresses are read. |
| **Enable** | Off: RSS sync skips the feed. |
| **Priority** | Like an indexer's priority: between otherwise equal releases, the lower number wins (1 to 50, default 25). |
| **Seed Ratio**, **Seed Time** | Seeding limits for this feed's torrents, which qBittorrent stops at. Empty (ratio) or 0 (minutes): the download client's Seed Ratio and Seed Time. |
| **Test** | Reads the feed now and lists its newest releases. |

The list shows when each feed was last read, how many releases it had, or why it failed. A release less than two
hours old counts as having unknown seeders, since a feed shows 0 until the tracker catches up; **Minimum Seeders**
judges older ones.

### Options

#### Release rules

| Setting | Effect |
| --- | --- |
| **Minimum Age** | Usenet only. Minutes a release must have been up before it is grabbed, so it has time to reach your provider. |
| **Retention** | Usenet only. Releases older than this many days are rejected. 0 means no limit. |
| **Maximum Size** | Releases larger than this (MB) are rejected. 0 means no limit. |
| **Minimum Seeders** | Torrents with fewer seeders are rejected (default 1). |

#### Automatic grabbing

| Setting | Effect |
| --- | --- |
| **RSS Sync Interval** | Minutes between RSS syncs (default 15). 0 stops RSS sync completely. |
| **RSS Sync** | Off by default. On: each RSS sync grabs new releases from RSS indexers for monitored episodes of airing entries. **Airing** follows the audio rule: for English audio, the dub's release times (from AnimeSchedule.net), so an anime that ended in Japan is still followed while its dub comes out, and for a year when no dub time is known; for the rest, the subbed release's. An entry counts for 30 days after its latest release. A release is taken up to a day before its episode's date, since AniDB's dates are Japan's. |
| **Re-search on Delete** | Off by default. On: when Shoko reports that a monitored episode's last file was deleted, Sonoko searches for it again. |
| **Automatic Grab Confidence** | How sure Sonoko must be that a release matches the right AniDB episodes before an automatic search grabs it (default 85). Less certain releases are still shown, marked, in interactive search. |
| **Batch Coverage** | A batch release is grabbed only when it holds at least this share (default 50 %) of the entry's monitored missing episodes; otherwise single episodes are preferred. |
| **Queries per Search** | The most text queries one search sends to Prowlarr (default 6). Each title and numbering style is one query; more finds more but costs more requests. |
| **Search All Missing Pause** | Seconds between the searches of Search All Missing (default 30, 5 to 3600). Shorter finishes sooner; longer is gentler on indexers with request limits. A change applies to a run already going. |

#### Audio language

| Setting | Effect |
| --- | --- |
| **Audio Language** | The audio rule for every franchise that has no rule of its own: **Any audio** (default), **English audio required** (a dub or dual audio), or **Japanese audio** (English-only dubs refused). Releases that break the rule are rejected with the reason, but you can still grab them by hand. Files in franchises with a rule are checked for wrong audio. |
| **Dub Terms** | Words, phrases or `/regex/i` patterns that mean "English audio" in a release name, such as "Dual Audio" or "English Dub". |
| **Dub Groups** | Release groups whose releases count as English audio even without a dub term in the name. |
| **Check Audio Tracks** | On by default. For franchises with a rule, Sonoko reads a release's real audio tracks from Anime Tosho before grabbing it. Known tracks outweigh the name. Releases Anime Tosho doesn't know fall back to the name. |
| **Learn Dub Groups From Your Files** | On by default. When a release's name shows no English audio, Sonoko checks your files from the same group in the same franchise; if Shoko found an English track in them, that group counts as a dub group for that franchise. |
| **Audio Check Scope** | Which library files are checked for the wanted audio, listed on Activity > Wrong Audio and moved for it. **Skip openings, endings and other extras** (default): files holding only openings, endings, trailers, parodies or other extras are never checked, listed or moved, since they are often only in Japanese. **Skip extras and specials**: specials too. **Check every file**. A file is skipped only when every episode it holds is of a skipped type. This doesn't change which releases are grabbed. |

#### Anime Tosho

| Setting | Effect |
| --- | --- |
| **Search Anime Tosho by AniDB ID** | Off by default. On: Sonoko also looks up wanted episodes on Anime Tosho by their exact AniDB anime and episode numbers, so releases match whatever they are called. Works without Prowlarr. |
| **URL** | Anime Tosho's feed address. No account or key is needed. |
| **Torrents** | Offer each release's torrent. |
| **Usenet** | Offer the NZB of releases Anime Tosho has copied to Usenet. |
| **Automatic Search** | Off by default. On: automatic searches (Search Monitored, Search All Missing, re-searches) use Anime Tosho too. Off: interactive search only. |
| **Priority** | Like an indexer's priority: between equal releases, the lower number wins (default 25). |

## Settings > Download Clients

### Download Clients

Add qBittorrent for torrents and SABnzbd for Usenet. Each client has:

| Setting | Effect |
| --- | --- |
| **Name** | Shown in the queue and history. |
| **Enable** | Off: Sonoko sends nothing to this client. |
| **Host**, **Port**, **Use SSL**, **URL Base** | The client's address. URL Base is only needed if the client sits under a path, as in `http://host:port/base/`. |
| **Username**, **Password** (qBittorrent) / **API Key** (SABnzbd) | The client's credentials, locked before they are stored. |
| **Category** | The client category Sonoko adds to and reads from (default `sonoko`). Create it in the client first. Items in this category that Sonoko didn't add show in the queue as unknown, and can be matched to episodes. |
| **Recent Priority**, **Older Priority** | The client priority for episodes that aired in the last 14 days, and for older ones. |
| **Initial State** (qBittorrent) | Start, Force Start, or add stopped. |
| **Sequential Order**, **First and Last First** (qBittorrent) | Download pieces in order, or the first and last pieces first. |
| **Seed Ratio**, **Seed Time** (qBittorrent) | Seeding limits Sonoko gives every torrent it adds: stop at this upload ratio (such as 1.0; empty for qBittorrent's own setting) or after this many minutes (0 for qBittorrent's own). qBittorrent stops the torrent at whichever comes first. A torrent RSS feed can set its own. Set qBittorrent's action at its limits (Options > BitTorrent > Seeding Limits) to **Stop torrent**, not Remove, so its files are still there to move. |
| **Content Layout** (qBittorrent) | How qBittorrent lays out a torrent's files. Leave it at **Original**: the hand-off expects files where the torrent puts them. |
| **Client Priority** | Between clients of the same type, 1 (highest) to 50. Clients with the same priority take turns. |
| **Tags** | Only franchises with a matching tag use this client. Empty: all franchises. |
| **Remove Completed** | Remove a download from the client once Shoko has identified it. Torrents are removed only after they finish seeding (their Seed Ratio or Seed Time, or the client's own limits). |
| **Remove Failed** | Remove a failed download from the client. |
| **Test** | Checks the address, credentials and category without saving. |

### Remote Path Mappings

Each map translates a path a download client reports into the path Sonoko sees, for example qBittorrent's
`/downloads` → `/data/downloads/torrents`. Needed whenever the client's container and Sonoko's mount the folder at
different paths. Sonoko tests each map with real files when you save it.

### Hand-off to Shoko

| Setting | Effect |
| --- | --- |
| **Torrents** | How every finished torrent reaches Shoko, from an indexer or a torrent RSS feed. **Hardlink** (default): imported as soon as it finishes; the file is hardlinked into Shoko's drop folder and the torrent keeps seeding without using extra space (it is copied instead if the folders are on different mounts), until its seeding limits stop it. **Move and keep seeding**: imported as soon as it finishes; qBittorrent moves the torrent into Shoko's folder itself and goes on seeding it from there, so there is one copy and the folders may be on different mounts. It needs qBittorrent 5.0 or later whose container has Shoko's drop folder and may write there, and a remote path mapping when qBittorrent sees that folder under another path; Sonoko checks this when you save. Leave renaming and moving on import off in Shoko, or the torrent loses its file (System > Status warns). The torrent leaves qBittorrent, without its files, when Remove Completed takes it after its seeding limits, or before its file is deleted or moved out of the library. **Move**: imported as soon as it finishes; the torrent is removed from qBittorrent and its files moved, so it stops seeding. **Seed, then move**: the torrent stays in qBittorrent and seeds until qBittorrent stops it at its seeding limits (Seed Ratio, Seed Time), then it is removed and moved; the queue shows it as **Seeding** until then. Without limits it seeds until you stop it by hand. Usenet downloads are always moved. |
| **Place Next to Existing Files** | Off by default. On: put a download in the Shoko folder that already holds most of that anime's files, instead of the drop folder. |
| **Shoko Identify Timeout** | Minutes to wait for Shoko to identify a placed file (default 120). After that the download is marked unrecognized and needs a look. |
| **Remove Replaced Files** | Off by default. On: once an upgrade has been identified by Shoko, the episode's other files are deleted through Shoko. |
| **Stalled Torrent Timeout** | Minutes a torrent may have no seeds and no progress before it counts as failed (default 360). |
| **Redownload Failed** | On by default. A failed download's release is blocklisted and its episodes are searched for again. |

### Library Clean-up

| Setting | Effect |
| --- | --- |
| **Wrong Audio Folder** | A folder in Sonoko's container, such as `/data/check/wronglanguage`. Files without the wanted audio are moved here, into a subfolder named after their franchise, and Shoko forgets them without deleting them. Empty: moving is off. |
| **Move Wrong Audio Automatically** | Off by default. On: files without the wanted audio move as soon as they are found, by Check Library Files and by the check after each download, not only from Activity > Wrong Audio. |
| **Duplicates Folder** | A folder in Sonoko's container, such as `/data/check/duplicates`, for extra copies of episodes, used the same way. |
| **Move Duplicates Automatically** | Off by default. On: Check Library Files keeps the best file of each episode (quality, then version, then size) and moves the others, but never a file that is the only copy of some episode. |

A file that is a hardlink of a torrent still in its client is never moved: Shoko removes only the library link, and
the client keeps its copy. If none of that torrent's files are left in Shoko, its download shows in the queue as
**Orphaned (wrong language)** or **Orphaned (duplicate)**. If a folder you enter doesn't exist in the container,
System > Status shows a warning.

## Settings > Connect

Notifications by **Webhook** (Sonarr's payload format, for scripts and other apps) or **Discord**.

| Setting | Effect |
| --- | --- |
| **Name** | Shown in the list. |
| **On Grab** | Notify when a release is sent to a download client. |
| **On Download** | Notify when Shoko has identified a downloaded file. |
| **On Manual Interaction Required** | Notify when a download needs you, for example when Shoko didn't recognize it. |
| **On Download Failure** | Notify when a download fails. |
| **On Health Issue** | Notify when a new health warning appears. |
| **Tags** | Only notify about franchises with a matching tag. |
| **URL**, **Method**, **Username**, **Password** (Webhook) | Where to send it, as POST or PUT, with optional basic sign-in. |
| **Webhook URL**, **Username**, **Avatar** (Discord) | The Discord channel webhook, and the name and picture the messages use. |

Failed sends are retried for timeouts and server errors, and never hold up a download.

### Jellyfin

Lets System > Status show how Jellyfin and its Shokofin plugin are doing, and adds the **Jellyfin** and **Artwork**
buttons to a franchise's page. Sonoko only changes pictures there (from
the Artwork page) and, if you turn them on, its own franchise collections.

| Setting | Effect |
| --- | --- |
| **URL** | Jellyfin's address as Sonoko reaches it, such as `http://jellyfin:8096`. |
| **API Key** | A key made in Jellyfin (Dashboard > API Keys), stored sealed. An administrator's key also lets Sonoko read Shokofin's settings and see running library scans; without one, those checks are left out. |
| **Test** | Checks the address and key without saving, and reports Jellyfin's version, whether Shokofin is installed, and whether its live link to Shoko is up. |

### Franchise Collections

A Jellyfin collection for each franchise, holding its shows and movies as they are. Off by default.

| Control | Effect |
| --- | --- |
| **Enable** | Syncs after each library scan, and at least once an hour. Off: the collections stay as they are. |
| **Preview Changes** | Lists what a sync would create, change and delete, and says whether Jellyfin and Shokofin are set up for it. Works while it is off. |
| **Sync Now** | Runs a sync. |
| **Remove All** | Deletes every collection Sonoko made. Shows, movies and files stay. Turn **Enable** off first. |

- **Which franchises:** those with two or more different shows or movies in the libraries Shokofin fills. One film in two
  libraries counts once, and both copies are in the collection.
- **Name and pictures:** the franchise's title, and the poster and backdrop of its first show. They follow the franchise
  until you change them in Jellyfin; then yours stay.
- **What it touches:** only collections it made, which it marks with a provider ID. Shows you add to one stay in it. If
  another collection already has a franchise's name, that franchise is left out and the sync says so.
- **Safety:** a scheduled sync that would delete more than three collections, and more than half of them, stops and asks
  you to look. Nothing is changed during a library scan, or when Jellyfin answers with no shows at all.
- **Deleted in Jellyfin:** a collection you delete there is made again. Turn the setting off to stop that.

Setting up Jellyfin and Shokofin for it: [recipe G](shokofin.md#g-collections-made-by-sonoko).

## Settings > Tags

Tags connect franchises to delay profiles, release profiles, download clients and notifications. This page lists
each tag and what uses it; unused tags can be deleted. Tags are added to franchises in their Edit window.

## Settings > General

### Security

| Setting | Effect |
| --- | --- |
| **Authentication Required** | **Enabled**: every browser must sign in. **Disabled for local addresses**: browsers on your own network get in without signing in. Sonoko judges the connection's own address, so behind a reverse proxy every visitor can look local: leave it Enabled there. |
| **Username**, **Current Password**, **New Password**, **Confirm Password** | Your sign-in. A new password needs at least 8 characters, and changing it signs other browsers out. |
| **API Key** | For scripts and other apps: send it as `X-Api-Key`. It is kept in `config.yaml`, and can also sign a browser in if you lose the password. Regenerating it makes the old key stop working. |

### Import from Sonarr

| Setting | Effect |
| --- | --- |
| **Sonarr URL**, **Sonarr API Key** | A running Sonarr to copy from. The key is used once and not kept. |
| **Or a Sonarr Backup** | A backup `.zip` from Sonarr's **System > Backup**, or its `sonarr.db`. Unlike the API, a backup carries the download clients' passwords and keys. |

Importing copies tags, quality definitions, custom formats, quality, release and delay profiles, and qBittorrent and
SABnzbd clients. Series are not copied: franchises come from Shoko. Running it again updates what it copied.

### AnimeSchedule.net

[AnimeSchedule.net](https://animeschedule.net) supplies **Add New**'s seasonal anime and the calendar's English dub
release times. It needs an application token: sign in there, create an application on the API tab of your account
settings (any redirect address will do; Sonoko does not use it), and copy its application token.

| Setting | Effect |
| --- | --- |
| **Application Token** | AnimeSchedule.net's application token. Kept encrypted, and shown as dots once saved. Without it, Add New shows no seasonal anime and the calendar uses AniDB air dates for every franchise. Saving it empty removes it. |
| **Subbed Episode Times** | Where the calendar takes subbed episodes' release times from: **Shoko's airing calendar** (the default; the times of the airing schedules Shoko knows) or **AnimeSchedule.net** (its English sub release times, or the Japanese airing when there is no separate sub). Franchises whose audio rule is English always use AnimeSchedule.net's dub times. An episode the chosen source does not list keeps its AniDB air date, shown as **Date only**. |

## Settings > UI

| Setting | Effect |
| --- | --- |
| **First Day of Week**, **Week Column Header** | How week-based views are laid out. |
| **Short Date Format**, **Long Date Format**, **Time Format** | How dates and times are shown. |
| **Time Zone** | The time zone the interface shows times in. Scheduled tasks follow the container's `TZ`. |
| **Show Relative Dates** | Show "Today", "Yesterday" and "in 2 hours" instead of dates. |
| **Theme** | A grid of previews: Sonoko's own **Light** and **Dark**, **Auto** to follow your device, or one of 51 colour themes, such as Tidewater, Nocturne, Fjord, Shinjuku Night, Moss Garden or Phosphor (five of them light: Café au Lait, Washi, Lotus Pond, Tape Deck and Ledger Light). **Monotone** is one cyan on deep teal, text included, in a monospace font. Press **Save** to apply. The sign-in page follows it too. |
| **Header Color** | The color of the bar at the top of the page. |
| **Enable Color-Impaired Mode** | Changes the colors that carry meaning so they are easier to tell apart. |
| **UI Language** | The interface language (needs a browser reload). |

## A franchise's Edit window

Opened from a franchise's page.

| Setting | Effect |
| --- | --- |
| **Monitored** | Off: Sonoko doesn't search for any of this franchise's episodes. |
| **Monitor new entries** | What to monitor when AniDB adds a new season or movie to the franchise: all new entries, new main-line seasons only, or none. |
| **Audio Language** | This franchise's audio rule, overriding the library default in Settings > Indexers > Options. **Library default**, **Any audio**, **English audio required** or **Japanese audio**. Also decides which of its files Check Library Files checks. |
| **Title** | Rename the franchise. Empty: the title of its first main-line entry. |
| **Tags** | Connects the franchise to tagged delay profiles, release profiles, clients and notifications. |

The **quality profile** is chosen when you add an anime in **Add New**, and can be changed for one or more franchises
at once from the Series page: switch on select mode, tick the franchises, and press **Edit**.

**Edit layout** on the franchise page changes how the franchise is grouped: hide an entry, put it on or off the main
line, change its order, cut a relation, split an entry into its own franchise, or pull one in. Each change is kept as
an override and survives later updates from AniDB. **Search aliases** add other names that searches should also try.

## System > Status

### Services

A row for every service Sonoko works with, working or not: its state, version, what's wrong (or what's fine), and
useful facts. The service's name links to its settings. The **Check Health** task checks every 15 minutes; the
refresh button checks at once.

| Service | What is checked |
| --- | --- |
| **Shoko** | It answers (version); its live events are connected; the Sonoko plugin is installed and enabled; AniDB isn't paused; when the library was last copied. |
| **Jellyfin** | It answers with the key (version, server name); whether a library scan is running. Shokofin holds back new files during a scan. |
| **Shokofin** | It's installed and active in Jellyfin (version); it reaches Shoko; its live link to Shoko is connected, without which new files reach Jellyfin only through library scans; **Auto Connect on Start** and **File Events** are on; its library structure (and whether that builds shows from groups while Shoko Groups sync is on). |
| **Prowlarr** | It answers (version); how many indexers are enabled; indexers paused after failures. |
| **SABnzbd**, **qBittorrent** | Each download client answers with its credentials (version) and has its category. Disabled clients are shown as such; a kind with no client is shown as not set up. |

Jellyfin and Shokofin are checked only when Jellyfin is set up in Settings > Connect. Their problems also appear under
**Health**.

## System > Tasks

Scheduled jobs. Each has a run button. The **Enabled** box appears on the jobs that can be switched off.

| Task | Runs | Effect |
| --- | --- | --- |
| **Shoko Full Re-sync** | Daily | Copies Shoko's whole library again, as a safety net for missed events. |
| **Housekeeping** | Daily | Clears old finished jobs and tidies the database. |
| **Backup** | Weekly | Backs up Sonoko's database (the last 4 are kept). Can be switched off. |
| **Indexer Status Refresh** | Every 15 minutes | Reads the indexer list and their status from Prowlarr. |
| **Check Health** | Every 15 minutes | Checks Shoko, Jellyfin and Shokofin, Prowlarr, download clients and path maps, and updates System > Status. |
| **Missing Episode Search** | Daily | Off at first. Searches for monitored missing episodes, those searched longest ago first. |
| **Download Client Poll** | Every minute | Follows downloads, hands finished ones to Shoko, and checks what Shoko identified. |
| **RSS Sync** | Every 5 minutes | Reads new releases from RSS indexers (grabbing only if RSS Sync is on in Settings > Indexers > Options). Can be switched off. |
| **Refresh Release Times** | Every 15 minutes | Marks episodes missing once their day comes, and every 3 hours reads when the dubbed or subbed episodes are released, for RSS sync and Activity > Timings. |
| **Re-search Deleted Episodes** | Every 5 minutes | Searches again for episodes whose files were deleted (if Re-search on Delete is on). Can be switched off. |
| **Check Library Files** | Every 6 hours | Reads the audio tracks of files in franchises with an audio rule (except those Audio Check Scope skips), then moves wrong-audio files and extra duplicates if the automatic moves are on. Can be switched off. |
| **Sync Shoko Groups** | Every 6 hours | Keeps franchises and Shoko's groups in step, in the direction set in Settings > Shoko > Shoko Groups (does nothing while that is Off). Can be switched off. |

## Add New and the Calendar

These are pages, not settings, but their choices change what they show.

| Where | Choice | Effect |
| --- | --- | --- |
| Series > Add New | **Subbed** / **Dubbed** | **Subbed** lists every anime of the season; **Dubbed** only those with an English dub, with the dub's first date. Until you pick one, it follows the library's audio rule (Settings > Indexers > Options): **Dubbed** when that is English. The browser remembers your pick. |
| Series > Add New | Season | The season shown: the next one, the current one, or one of the two years before. The current season is the default. |
| Series > Add New | A poster | Opens the usual add window for that anime. Anime already in your library are not listed: those in a franchise, those in Shoko's collection, and those AniDB lists as directly related to an anime in a franchise (a new sequel appears on the franchise's page instead). Searching by title or AniDB ID hides the posters while the search is shown. Season lists are kept for six hours. |
| Calendar | Week, month, day, forecast, agenda | Your franchises' episodes by release date. English-audio franchises show the dub's release (marked **Dub**) and leave out episodes with no dub date; the others show the time from **Subbed Episode Times**, or the AniDB date. **Filter** includes unmonitored franchises and episodes, specials, or only some tags. |

## Buttons that start work

| Where | Button | Effect |
| --- | --- | --- |
| A franchise's page | **Search Monitored** | Searches for every monitored missing episode of the franchise. |
| A franchise's page | **Jellyfin** | Shown only once Jellyfin has a URL and an API key (Settings > Connect). Lists the Jellyfin shows holding the franchise's anime, found by the Shoko series and group Shokofin puts on them, with each show's seasons: name, number, the season's own count, its episodes in the show's whole list (what apps that load a show in one go use) and in the season's own list (what Jellyfin's web client uses), missing ones counted apart, and the season numbers on the show's episodes. That's exactly what Jellyfin sends apps: if an app shows fewer seasons or episodes, the app leaves them out. When a season's own list has episodes the show's whole list lacks, the window says so and how to fix it in Jellyfin (Refresh Metadata with Replace all metadata on the show): apps that load a show in one go would otherwise show those seasons as empty. It also says what the episodes you have show as their picture: stills, the show's poster, another poster, or none. Episodes in TV seasons with a poster (Jellyfin stores it, so every app shows it) are flagged, with the fix: Refresh Metadata with Replace all metadata and Replace existing images. A movie's own poster on its one episode is expected and isn't flagged. Read-only. |
| A franchise's page | **Artwork** | Shown only once Jellyfin has a URL and an API key (Settings > Connect). Opens a page with the pictures Jellyfin shows for the franchise now: its shows, seasons, films and collections in every library Shokofin manages. Under each is the Shoko or TMDB entry its pictures come from, and the other items that take theirs from the same entry (a picture preferred in Shoko shows on all of them). It says which anime are merged into another's season, which aren't in Jellyfin, and warns when Shokofin's image settings ignore the preferred image set in Shoko. Made for Jellyfin 12 with Shokofin 6.1.1. **Press a picture** to choose another poster, backdrop or logo: one Shoko has, or your own (JPEG, PNG or WebP, up to 20 MB). Sonoko makes it the preferred image in Shoko, so Jellyfin keeps it through scans and refreshes, and sets it at once on everything with the same entry, in every library; the window lists what else changes first. Jellyfin keeps no backdrops for seasons unless told to, so none is offered there. **Show Episodes**, under a season, lists its episodes with the picture Jellyfin has for each, and marks those with none, a poster, or the same one as other episodes; press one to choose another. Jellyfin shows the season's or the show's poster for an episode with no picture, so those change when that poster does. **Fill Episode Pictures** gives them the picture Shoko has, or else TMDB's still if its token is set. **Fill Other Artwork** looks for the posters, backdrops, logos, thumbs and banners the franchise lacks, in Shoko and on the sites that are on, and fills only empty places; one Undo takes back what it brought in. **MediUX Sets** lists the sets MediUX has with posters or title cards for the franchise; open one to see each picture beside the one it would replace, tick what you want, and use it all at once. Title cards go on the episodes linked to the same TMDB episodes in Shoko. Pictures chosen one by one start unticked, and one Undo takes the whole set back. **Follow** a set to have its new or replaced pictures, and its cards for new episodes, added twice a day (System > Tasks > Follow Artwork Sets); it leaves alone what you chose or left unticked. A set that is part of a **boxset** offers the whole of it, for this franchise. **Thumbs, banners, clear art and discs** can be chosen too; Shokofin supplies none, so Sonoko keeps each one itself, for that item alone. Pictures can also come from **MediUX**, **TMDB**, **fanart.tv** and **TheTVDB**, each off until turned on in Settings > General > Artwork (MediUX needs no key; TMDB needs a Read Access Token and fanart.tv a personal key, both free; TheTVDB, for shows only and mostly useful for banners, needs a v4 key, and a subscriber PIN if the key is user-supported). Those sites count seasons TMDB's way, so the window says which TMDB season it took the anime for, by most of its episodes' links in Shoko, warns when fewer than 60% agree, and lets you pick another. Nothing is taken from them unless you choose it. **Only This One**, in the same window, gives an item a picture of its own instead: a show another poster than its first season, one film of a series another than the next, or a collection its own. Shoko can't hold those, so Sonoko keeps them, and the **Check Artwork** task puts them back when Jellyfin loses them: it looks every five minutes whether a library scan ended, and otherwise checks once an hour. A picture replaced twice within a day is left for a day and named in System > Status, as is a `poster.jpg` beside the videos that Jellyfin uses first. **Changes**, at the bottom, undoes the newest choice for each picture: Shoko and Jellyfin get back what they had. Needs a Shoko administrator's key (Settings > Shoko). |
| An episode or entry | **Search** / the person icon | Automatic search, or interactive search to pick a release yourself. |
| Calendar | **Search for Missing** | Searches for the missing episodes shown in the calendar's range that have already aired. |
| Calendar | **RSS Sync** | Reads the indexers' newest releases now. |
| Series page | **Search All Missing** | Works through every monitored missing episode in the library, one search at a time with the pause from Settings > Indexers > Options. Needs Anime Tosho with automatic search on, or an indexer with automatic search on. Press again to stop. |
| Activity > Queue | **Import Selected**, the person icon | Hands finished downloads to Shoko now. A torrent waiting to finish seeding (Seed, then move) stops waiting and moves; a blocked hand-off is tried again; an unrecognized download is sent to Shoko again, which then gets another identify timeout. For anything else (still downloading, needing a folder, linked to other episodes, orphaned, not grabbed by Sonoko) the window says what is needed instead, and offers **Remove from queue** (or **Remove All**) for finished downloads it can't move on: they leave the queue, their files stay where they are, and the download client keeps the download. |
| Activity > Queue | Remove, map, choose files | Remove a download (and optionally blocklist it), match an unknown download to episodes, or pick which files of a torrent to download. |
| Activity > Missing Artwork | **Check Now**, **Fill ...** (the kind shown) | Lists, for every library Shokofin fills, the episodes without a picture of their own and the shows, seasons, movies and collections without a poster, backdrop, logo, thumb or banner, as the last check found them. The check runs daily (System > Tasks > Check Missing Artwork) and only reports, unless **Fill Episode Pictures Daily** is on in Settings > General > Artwork. Filling takes the picture Shoko has for an episode, or else TMDB's still, which it also stores in Shoko (this needs an administrator's key). It leaves pictures that are an episode's own. Where neither has one, choose or upload one on the Artwork page. Posters, backdrops, logos, thumbs and banners are filled from Shoko and every site that is on, in the language set in Settings > General > Artwork, where each kind can also be filled daily. |
| Activity > Wrong Audio | **Keep**, **Move**, **Delete**, **Move All** | Keep a file off the list, move one or every file into the Wrong Audio Folder, or delete one through Shoko. |
| Activity > Timings | | How long each recent episode took from its release until Shoko identified it, step by step, with the typical (median) time of each step: published, found and grabbed, downloaded, handed to Shoko, identified. Franchises that want English audio count from the dub's release, the others from the subbed one; without a known time, from the release's publication. Downloads from before 0.1.34 have fewer steps. The page also lists the settings that add a wait, in Sonoko and in Jellyfin. |
| Activity > Duplicates | **Move**, **Delete**, **Move All** | Move one or every extra copy into the Duplicates Folder (Move All keeps the best copy of each episode and never the only copy), or delete one through Shoko. |
| System > Backup | Back up, restore | Make a backup now, or restore one (Sonoko restarts). |
