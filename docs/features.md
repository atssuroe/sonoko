# Every setting

Each setting and scheduled task in Sonoko, page by page in the order of the sidebar, with its default where that matters.
[Using Sonoko](guide.md) explains how the parts work together, and [Installing Sonoko](install.md) walks through the first setup.

*Automatic search* means a search in which Sonoko picks the release: one it starts itself, **Search Monitored**, or the
magnifying glass. *Interactive search* is the list you pick from.

**Settings:** [Shoko](#settings--shoko) · [Profiles](#settings--profiles) · [Quality](#settings--quality) ·
[Custom Formats](#settings--custom-formats) · [Indexers](#settings--indexers) ·
[Download Clients](#settings--download-clients) · [Connect](#settings--connect) · [Tags](#settings--tags) ·
[General](#settings--general) · [UI](#settings--ui)

**Pages:** [A franchise](#a-franchises-page) · [Add New and Calendar](#add-new-and-the-calendar) ·
[Franchise Audit](#series--franchise-audit) · [Activity](#activity) · [Status](#system--status) · [Tasks](#system--tasks) ·
[Backup](#system--backup)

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

- **Press Preview Changes before saving a direction.** The first sync can move many series or anime.
- **One group per series.** Shoko keeps a series in exactly one group. Sonoko treats each top-level group as one franchise,
  with its subgroups as part of it.
- **Group details are kept.** When Shoko's groups lead, each franchise records its group's name, description, preferred series,
  your tags, preferred pictures and nested subgroups. When franchises lead, these are written back, also to a new Shoko.
- **Only collected anime take part.** An upcoming sequel stays where AniDB's relations put it, so Sonoko keeps looking for it.
- **Series outside franchises are never moved**, and a group shared with them is never taken over.
- **Shoko's "recreate all groups" isn't mistaken for your moves.** When most series change groups at once, franchises stay as
  they are and the series are placed again.
- **A picture you uploaded** exists only in the Shoko you uploaded it to. Sonoko keeps a copy and uploads it again. Other
  pictures are found again once the new Shoko has the anime's metadata.
- With Jellyfin, [the Shokofin guide](shokofin.md) shows which direction gives which layout.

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
| **Reject Unaired Releases**, **Air Date Grace Period** | From Sonarr's form. Sonoko doesn't use them. |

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
| **Include Custom Format when Renaming** | From Sonarr's form. Sonoko never renames files, so it has no effect. |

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
| **RSS Sync** | Off by default. On: each sync grabs new releases for monitored episodes of anime that are [airing](guide.md#what-counts-as-airing), by the release your audio language names. |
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

### Path Maps

Each map translates a path a download client reports into the path Sonoko sees, for example qBittorrent's
`/downloads` → `/data/downloads/torrents`. Needed whenever the client's container and Sonoko's mount the folder at
different paths. Sonoko tests each map with real files when you save it.

### Hand-off to Shoko

| Setting | Effect |
| --- | --- |
| **Torrents** | How finished torrents reach Shoko's folder. The choices are below. |
| **Place Next to Existing Files** | Off by default. On: put a download in the Shoko folder that already holds most of that anime's files, instead of the drop folder. |
| **Shoko Identify Timeout** | Minutes to wait for Shoko to identify a placed file (default 120). After that the download is marked unrecognized and needs a look. |
| **Remove Replaced Files** | Off by default. On: once an upgrade has been identified by Shoko, the episode's other files are deleted through Shoko. |
| **Stalled Torrent Timeout** | Minutes a torrent may have no seeds and no progress before it counts as failed (default 360). |
| **Redownload Failed** | On by default. A failed download's release is blocklisted and its episodes are searched for again. |

**Torrents** has four choices. They apply to torrents from indexers and from RSS feeds alike. Usenet downloads are always moved.

| Choice | Shoko gets the file | Seeding | Details |
| --- | --- | --- | --- |
| **Hardlink** (default) | At once | Goes on until its limits | The file is hardlinked into Shoko's folder and uses no extra space. In different mounts or on different drives it is copied instead. |
| **Move and keep seeding** | At once | Goes on from Shoko's folder, until its limits | qBittorrent moves the torrent itself. Needs qBittorrent 5.0 or later that can write to Shoko's drop folder, and a path map if it sees that folder elsewhere; both are checked when you save. Keep renaming and moving on import off in Shoko. The torrent leaves qBittorrent before Sonoko deletes or moves its file. |
| **Move** | At once | Stops | The torrent is removed from qBittorrent and its files are moved. |
| **Seed, then move** | After seeding | Until its limits, then stops | The queue shows it as Seeding. Without a **Seed Ratio** or **Seed Time** it seeds until you stop it. |

### Library Clean-up

| Setting | Effect |
| --- | --- |
| **Wrong Audio Folder** | A folder in Sonoko's container, such as `/data/check/wronglanguage`. Files without the wanted audio are moved here, into a subfolder named after their franchise, and Shoko forgets them without deleting them. Empty: moving is off. |
| **Move Wrong Audio Automatically** | Off by default. On: files without the wanted audio move as soon as they are found, by Check Library Files and by the check after each download, not only from Activity > Wrong Audio. |
| **Duplicates Folder** | A folder in Sonoko's container, such as `/data/check/duplicates`, for extra copies of episodes, used the same way. |
| **Move Duplicates Automatically** | Off by default. On: Check Library Files keeps the best file of each episode (quality, then version, then size) and moves the others, but never a file that is the only copy of some episode, or of an episode with a file that may be linked wrongly. |
| **Dump Folder** | A folder in Sonoko's container, such as `/data/check/dump`, for downloads you set aside with **Send to Dump Folder**, and for files you put there by hand. It can't be inside a folder Shoko watches, hold one, or overlap the other two or the download folder. |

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
| **On Unrecognized** | Notify when Shoko didn't identify a download, so it needs a look. |
| **On Download Failure** | Notify when a download fails. |
| **On Health Issue** | Notify when a new health warning appears. |
| **Tags** | Only notify about franchises with a matching tag. |
| **URL**, **Method**, **Username**, **Password** (Webhook) | Where to send it, as POST or PUT, with optional basic sign-in. |
| **Webhook URL**, **Username**, **Avatar** (Discord) | The Discord channel webhook, and the name and picture the messages use. |

Failed sends are retried for timeouts and server errors, and never hold up a download.

### Jellyfin

Connects Jellyfin, for artwork, franchise collections and System > Status. [The Jellyfin guide](jellyfin.md) explains what you
can do with it.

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

[The Jellyfin guide](jellyfin.md#franchise-collections) has the setup and the details.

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

### Artwork

Sites the Artwork page can take pictures from, besides Shoko. Each is off until you turn it on or give it a key.

| Setting | Effect |
| --- | --- |
| **MediUX** | Off by default. Posters, title cards and sets from the MediUX community. Needs no key. |
| **TMDB Read Access Token** | The long token from your TMDB account settings, not the shorter API key. |
| **fanart.tv Personal Key** | From your fanart.tv account. It is all you need there. |
| **fanart.tv Project Key** | Optional. Only for people who have one. |
| **TheTVDB API Key** | A v4 key. For shows only, mostly useful for banners. |
| **TheTVDB Subscriber PIN** | Only for a user-supported key, which needs a TheTVDB subscription. |
| **Test** | Checks a site with what you entered. |
| **Fill Episode Pictures Daily** | Off by default. Each day, gives episodes without a picture of their own the one Shoko has, or else TMDB's still. |
| **Fill Posters Daily**, and the same for backdrops, logos, thumbs and banners | Off by default. Each day, looks for these where Jellyfin has none. A picture is never replaced, and nothing is taken for an anime whose TMDB season is uncertain. |
| **Language of Filled Artwork** | English (default) or Japanese. Without one in that language, one without words or in the other is used. |

Keys are stored encrypted and never shown again.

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

## A franchise's page

| Button | Effect |
| --- | --- |
| **Search Monitored** | Searches for every monitored missing episode of the franchise. |
| **Edit layout** | Changes [how the franchise is built](guide.md#changing-a-franchise). |
| **Jellyfin** | Lists the Jellyfin shows holding its anime, with seasons, episode counts and episode pictures, and flags problems. Read-only. |
| **Artwork** | Opens the page to [see and choose pictures](jellyfin.md#choose-artwork). |
| **Edit** | Opens the window below. |
| Magnifying glass, person icon | On an entry or episode: automatic search, or interactive search. |

**Jellyfin** and **Artwork** appear once Jellyfin is set up in Settings > Connect.

### The Edit window

| Setting | Effect |
| --- | --- |
| **Monitored** | Off: Sonoko searches for none of its episodes. |
| **Monitor new entries** | What to monitor when AniDB adds a season or film: all new entries, new main-line seasons only, or none. |
| **Audio Language** | This franchise's audio rule: **Library default**, **Any audio**, **English audio required** or **Japanese audio**. |
| **Title** | Renames the franchise. Empty: the title of its first main-line entry. |
| **Tags** | Connects the franchise to tagged profiles, clients and notifications. |

The **quality profile** is chosen in **Add New**. To change it later, turn on select mode on the Series page, tick the franchises,
and press **Edit**.

## Add New and the Calendar

| Where | Choice | Effect |
| --- | --- | --- |
| Series > Add New | **Subbed** / **Dubbed** | All of a season's anime, or those with an English dub and the dub's first date. It starts from your library's audio rule, and the browser remembers your pick. |
| Series > Add New | Season | The next season, the current one, or one of the two years before. |
| Series > Add New | A poster | Opens the add window. Anime you have, or that belong to a franchise you have, aren't listed. |
| Calendar | Week, month, day, forecast, agenda | Episodes by release date. English-audio franchises show the dub's (marked **Dub**) and leave out episodes with no dub date. An episode without a known time shows **Date only**. |
| Calendar | **Filter** | Includes unmonitored episodes or specials, or only some tags. |
| Calendar | **Search for Missing**, **RSS Sync** | Searches for the missing episodes shown that have aired; reads the newest releases now. |
| Series page | **Search All Missing** | Works through every monitored missing episode, with the pause set in Settings > Indexers. Needs an indexer or Anime Tosho with automatic search on. Press again to stop. |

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

## Activity

| Page | What you can do |
| --- | --- |
| **Queue** | Follow downloads. **Import Selected** hands finished ones to Shoko now: a torrent waiting to seed stops waiting, a blocked hand-off is tried again, and one Shoko didn't identify is sent again. Remove a download, and blocklist it if you like. Match downloads you added yourself to episodes, or choose which files of a torrent to download. **Send to Dump Folder** sets finished downloads aside for later. |
| **History** | See what happened to each download, and each artwork change. **Undo** a fixed link, a restore or an import. |
| **Blocklist** | See releases that failed or that you refused. Remove one to allow it again. |
| **Duplicates** | **Move** or **Delete** extra copies. **Move All** keeps the best copy of each episode and never takes the only one. **Wrong Links** lists files that seem linked to the wrong episode: **Fix Link**, **Choose Episode**, or mark the link correct. |
| **Dump Folder** | See the files in the dump folder and the duplicates folder, check which are episodes you miss, and bring them into the library. |
| **Wrong Audio** | **Keep**, **Move** or **Delete** files without the wanted audio, or **Move All**. |
| **Missing Artwork** | See what Jellyfin has no picture for, in every Shokofin library, and fill one kind at a time. **Check Now** looks again. |
| **Timings** | See [how long each step took](guide.md#how-long-it-takes), and which settings add a wait. Downloads from before 0.1.34 show fewer steps. |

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

Every scheduled job, with a button to run it now. Those marked *optional* have an **Enabled** box.

| Task | Runs | Effect |
| --- | --- | --- |
| **Shoko Full Re-sync** | Daily | Copies everything Shoko knows again, in case an event was missed. |
| **Housekeeping** | Daily | Clears old finished jobs and tidies the database. |
| **Backup** | Weekly, optional | Backs up the database. The last four are kept. |
| **Indexer Status Refresh** | Every 15 minutes | Reads the indexers and their state from Prowlarr. |
| **Check Health** | Every 15 minutes | Checks every service and path map, for System > Status. |
| **Missing Episode Search** | Daily, optional, off at first | Searches for monitored missing episodes, those searched longest ago first. |
| **Download Client Poll** | Every minute | Follows downloads, hands finished ones to Shoko, and checks what Shoko identified. When a download is about to finish, or Shoko has just been handed a file, it looks every 10 seconds. |
| **RSS Sync** | Every 5 minutes, optional | Reads new releases when the **RSS Sync Interval** has passed. Grabs only if **RSS Sync** is on in Settings > Indexers. |
| **Refresh Release Times** | Every 15 minutes | Marks episodes missing once their day comes. Every 3 hours, reads when dubbed and subbed episodes are released. |
| **Re-search Deleted Episodes** | Every 5 minutes, optional | Searches again for deleted episodes, if **Re-search on Delete** is on. |
| **Check Library Files** | Every 6 hours, optional | Reads the audio of files in franchises with an audio rule, and does the automatic clean-up moves you turned on. |
| **Sync Shoko Groups** | Every 6 hours, optional | Keeps franchises and Shoko's groups in step, in the direction you chose. |
| **Check Artwork** | Every 5 minutes, optional | Puts back pictures only Sonoko keeps, after a library scan, or at least once an hour. |
| **Check Missing Artwork** | Daily, optional | Finds what has no picture, and fills episodes if that is on. |
| **Follow Artwork Sets** | Twice a day, optional | Adds new and replaced pictures from the MediUX sets you follow. |
| **Fill Missing Artwork** | Daily, optional | Fills the other kinds of picture you turned on. |
| **Sync Franchise Collections** | Every 5 minutes, optional | Updates the collections in Jellyfin after a library scan, or at least once an hour, if **Franchise Collections** is on. |

## System > Backup

Make a backup now, download one, or restore one. Sonoko restarts after a restore. Keep a copy outside Sonoko's folder, together
with your `SONOKO_SECRET_KEY`.
