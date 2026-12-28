<p align="center">
  <img src="docs/assets/banner.jpg" alt="Sonoko: Sonarr's interface for the anime Shoko manages, organised into franchises the AniDB way" width="100%">
</p>

<p align="center">
  <a href="https://github.com/atssuroe/sonoko/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/atssuroe/sonoko?label=release&color=f4c34f"></a>
  <a href="https://github.com/atssuroe/sonoko/pkgs/container/sonoko"><img alt="Docker image" src="https://img.shields.io/badge/docker-ghcr.io%2Fatssuroe%2Fsonoko-2b3150?logo=docker&logoColor=white"></a>
  <a href="https://github.com/atssuroe/sonoko/actions/workflows/app.yml"><img alt="Tests" src="https://img.shields.io/github/actions/workflow/status/atssuroe/sonoko/app.yml?branch=main&label=tests"></a>
  <a href="https://github.com/atssuroe/sonoko/actions/workflows/live.yml"><img alt="Live tests" src="https://img.shields.io/github/actions/workflow/status/atssuroe/sonoko/live.yml?branch=main&label=live%20tests"></a>
  <a href="LICENSE"><img alt="License: GPL-3.0" src="https://img.shields.io/badge/license-GPL--3.0-f7a8c4"></a>
</p>

**Sonoko** finds and downloads anime for your [Shoko Server](https://github.com/ShokoAnime/ShokoServer) library.
It looks and works like Sonarr, but it understands how anime is really organized.

Shoko is great at knowing what you already have. Sonoko adds the missing half: it notices what you *don't* have,
finds it, downloads it, and hands it to Shoko.

**Keywords:** anime · Shoko · AniDB · Sonarr · Prowlarr · Anime Tosho · qBittorrent · SABnzbd · self-hosted ·
media automation · Docker · Rust

## Contents

- [The idea in one minute](#the-idea-in-one-minute)
- [Who does what: Shoko and Sonoko](#who-does-what-shoko-and-sonoko)
- [Everything Sonoko can do](#everything-sonoko-can-do)
- [What you need](#what-you-need)
- [Setting it up](#setting-it-up)
- [Settings worth knowing](#settings-worth-knowing)
- [Words used here](#words-used-here)
- [More documentation](#more-documentation)

## The idea in one minute

Sonarr was made for TV shows. It sorts every show into numbered seasons, the way TV listings do. Anime doesn't fit
that well. A sequel often has its own name. A movie can sit between two seasons. A recap or side story belongs to
the series but isn't really "season 3".

[AniDB](https://anidb.net), the anime database Shoko uses, tracks how each anime relates to the others: this is
the sequel of that, this is a side story of that. Sonoko uses those links to group related anime into one
**franchise**. A series, its sequels, its movies and its side stories all show up together, in the order they came
out.

Each franchise looks like a show in Sonarr. Each anime inside it (a season, a movie, an OVA) looks like a season.
From there it works the way Sonarr users expect: pick what you want, search, download.

## Who does what: Shoko and Sonoko

https://github.com/user-attachments/assets/26d9e7e4-0611-4028-84c9-b7accb011fbd

<p align="center"><sub>Press play for the 51-second overview. The same story follows below, one step at a time.</sub></p>

#### 1. Why seasons don't fit anime

<img src="docs/assets/slides/slide-1.gif" alt="Why seasons don't fit anime. Television-style seasons misrepresent anime: sequels carry their own titles, films sit between seasons, and recaps or side stories are not new seasons. AniDB records how each title relates to the others, and Sonoko uses those relations instead of season numbers." width="100%">

Television-style seasons misrepresent anime: sequels carry their own titles, films sit between seasons, and recaps or side stories are not new seasons. AniDB records how each title relates to the others, and Sonoko uses those relations instead of season numbers.

#### 2. Related titles become one franchise

<img src="docs/assets/slides/slide-2.gif" alt="Related titles become one franchise. AniDB relations (sequel, prequel, side story, summary, full story) link titles together. Loosely related titles, such as those sharing only a setting, are excluded. The result is one franchise, ordered by release date." width="100%">

AniDB relations (sequel, prequel, side story, summary, full story) link titles together. Loosely related titles, such as those sharing only a setting, are excluded. The result is one franchise, ordered by release date.

#### 3. A clear division of responsibility

<img src="docs/assets/slides/slide-3.gif" alt="A clear division of responsibility. Shoko identifies and organises files. The Sonoko plugin, running inside Shoko, retrieves franchise relations from AniDB. Sonoko tracks missing episodes, selects releases, manages downloads and maintains the library." width="100%">

Shoko identifies and organises files. The Sonoko plugin, running inside Shoko, retrieves franchise relations from AniDB. Sonoko tracks missing episodes, selects releases, manages downloads and maintains the library.

#### 4. From missing episode to complete

<img src="docs/assets/slides/slide-4.gif" alt="From missing episode to complete. Sonoko detects a missing episode, indexers return releases, Sonoko selects the best one, the download client retrieves it, Shoko identifies and files it, and Sonoko marks the episode complete." width="100%">

Sonoko detects a missing episode, indexers return releases, Sonoko selects the best one, the download client retrieves it, Shoko identifies and files it, and Sonoko marks the episode complete.

#### 5. Audio language preferences

<img src="docs/assets/slides/slide-5.gif" alt="Audio language preferences. Choose any audio, English audio required, or Japanese audio, for the whole library or a single franchise. Each release is checked against the rule before it is grabbed: a dual-audio tag or a known dub group is accepted, and a release whose audio tracks are Japanese only is rejected when English is required." width="100%">

Choose **Any audio**, **English audio required** (a dub or dual audio) or **Japanese audio** (English-only dubs refused), for the whole library or for a single franchise. Each release is checked against the rule before it is grabbed, using dub terms, dual-audio tags, known dub groups, audio tracks read from Anime Tosho, and dub groups learned from your own files.

#### 6. Library maintenance

<img src="docs/assets/slides/slide-6.gif" alt="Library maintenance. Sonoko reads each file's audio tracks from Shoko. Files that break the audio rule, and lower-quality duplicates, can be moved to review folders. Hardlinked torrents are unlinked instead, so the download client keeps its copy." width="100%">

Sonoko reads each file's audio tracks from Shoko. Files that break the audio rule, and lower-quality duplicates, can be moved to review folders. Hardlinked torrents are unlinked instead, so the download client keeps its copy.

Shoko and Sonoko divide the work:

| | Responsible for |
| --- | --- |
| **Shoko Server** | Hashing and identifying every file with AniDB, organising the library, and holding anime metadata and media information. |
| **Sonoko plugin** (runs inside Shoko) | Retrieving the related anime a franchise needs from AniDB, while skipping loosely related titles. |
| **Sonoko** | Tracking monitored and missing episodes, searching indexers, selecting releases, sending downloads, handing files to Shoko, and maintaining the library. |
| **Connected services** | Prowlarr and Anime Tosho list releases; qBittorrent or SABnzbd download them; AniDB supplies anime data. |

A missing episode moves through the system in six steps:

1. **Sonoko** detects a monitored episode that is not in the library.
2. **Prowlarr and Anime Tosho** return the available releases.
3. **Sonoko** selects the best release by episode match, quality, custom formats and audio language.
4. **qBittorrent or SABnzbd** downloads it, and Sonoko places the finished file in Shoko's drop folder.
5. **Shoko** hashes the file, identifies it with AniDB and files it into the library.
6. **Sonoko** marks the episode complete, updates its history and verifies the audio tracks.

Sonoko never renames your files or decides where they live in your library. That stays Shoko's job.

## Everything Sonoko can do

### Your library

- **Franchises.** Every anime in Shoko joins a franchise built from AniDB's sequel, prequel, side story, parent
  story, summary and full story links. Looser links ("same setting", "shares a character") are left out, so a
  franchise stays one story.
- **No made-up season numbers.** Each part of a franchise is listed by name, in air-date order.
- **Movies in parts.** A movie split into parts shows both as the whole movie and as its parts.
- **Fix the layout yourself.** If you disagree with how a franchise is grouped, you can hide an anime, move it,
  split it off into its own franchise, pull one in, put it on or off the main line, or rename the franchise. Your
  changes are kept.
- **Add New.** Before you add an anime, Sonoko shows which franchise it would join.
- **This season's anime.** Add New also shows a grid of the season's posters, subbed or dubbed, from
  AnimeSchedule.net. Pick another season from the list. Anything already in your library, or related to a franchise
  you have, is left out. Select a poster to add it.
- **Monitoring.** Choose which franchises, seasons and episodes you want. Choose whether new seasons and movies are
  watched for automatically when AniDB adds them.
- **What you have and what you're missing.** Each franchise, season and episode shows what you have, what is
  downloading and what is still missing. This comes from Shoko. Sonoko never scans your drives itself.
- **Search aliases.** Add other names for a franchise, so searches find releases that use a different title.

### Finding releases

- **Prowlarr.** Uses the indexers (search sites) you set up in Prowlarr, for torrents and Usenet. You choose which
  ones are used for RSS, automatic search and interactive search.
- **Torrent RSS feeds.** Add your own feeds, such as a Nyaa search, SubsPlease or a private tracker. Each RSS sync
  reads them and grabs new releases of the anime you track, with your quality and audio rules.
- **Anime Tosho by AniDB ID.** Optional, and free with no account. Sonoko looks up wanted episodes on Anime Tosho by
  their exact AniDB numbers, so it finds the right release whatever it's called. This works even without Prowlarr.
- **Interactive search.** See every release found, with the reasons each one was accepted or turned down, and grab
  whichever you like.
- **Automatic search.** Sonoko can find releases without you:
  - **RSS sync** checks for new releases every few minutes.
  - **Missing Episode Search** searches once a day for monitored episodes you still lack.
  - **Re-search on delete** looks again when an episode's file is deleted from Shoko.
  - These three are off until you turn them on (see [Settings worth knowing](#settings-worth-knowing)).
  - **Search All Missing**, a button on the Series page, works through every missing episode at a pace you set, so
    sites with request limits don't get flooded.
- **Built for anime names.** Sonoko's release-name reader understands anime naming: absolute episode numbers, fansub
  groups, batches, CRC codes, and version numbers like `v2`.

### Picking the right release

- **Sonarr's tools.** Quality definitions, quality profiles, custom formats, release profiles and delay profiles all
  work as they do in Sonarr.
- **Upgrades.** Sonoko replaces a file with a better one until it reaches your profile's cutoff.
- **Batches.** A release holding many episodes is taken when it covers enough of what you're missing.
- **Safety checks.** Minimum seeders, size limits, release age, and how sure Sonoko must be that a release is the
  right episode before grabbing it on its own.
- **Blocklist.** A release that failed is blocked, so it isn't grabbed again.
- **Audio language.** For the whole library, or per franchise, choose:
  - **Any audio**,
  - **English audio required** (a dub or dual audio), or
  - **Japanese audio** (turns down English-only dubs).

  Sonoko reads dub words and known dub groups in release names. It can check a release's real audio tracks on Anime
  Tosho before grabbing it. It learns which groups make dubs from files you already have.

### Downloading and handing off to Shoko

- **qBittorrent and SABnzbd**, each with a category just for Sonoko.
- **Hardlink or move.** A finished torrent can be **hardlinked** into Shoko's drop folder as soon as it finishes, so
  it keeps seeding, or **moved** there and removed from qBittorrent. Or it can **seed first, then move**: it stays in
  qBittorrent until its seeding limits are reached, then moves. Usenet downloads are always moved.
- **Seeding limits.** Set a seed ratio and seed time on qBittorrent, or per feed. qBittorrent stops each torrent at
  its limits.
- **Picks the right files** out of torrents that hold many, such as batches. You can also choose them by hand.
- **Downloads added by hand** in Sonoko's category show in the queue, and you can match them to episodes.
- **Done means done.** An episode only counts as downloaded once Shoko has identified the file.
- **Failed downloads** are blocklisted and searched for again. Stalled torrents count as failed after a while.
- **Path maps** fix things when your apps see the same folder under different paths.
- **Shoko groups** (optional): franchises can arrange Shoko's groups, Shoko's groups can reshape franchises, or
  franchises place new series and your moves in Shoko win. Everything set on a group (name, description, preferred
  series, tags, images, subgroups) is kept with its franchise, so a fresh Shoko gets its groups back as they were.

### Library clean-up

- **Activity > Wrong Audio** lists every file in your library whose audio doesn't match its franchise's audio rule.
  This includes files Sonoko didn't download. The Check Library Files task reads each file's audio tracks from
  Shoko.
- **Activity > Duplicates** lists episodes you have in more than one file, and marks the best one to keep.
- For each file you can **keep** it, **delete** it, or **move** it into a check folder. **Move All** moves every
  file on the page at once.
- **Check folders.** Set a wrong-audio folder and a duplicates folder. A moved file goes into
  `<folder>/<franchise name>/`, and Shoko forgets about it without deleting it. You can then look at Shoko and your
  library before deciding what to do with the file. Sonoko does nothing more with it.
- **Automatic clean-up** (optional). Sonoko can move wrong-audio files and extra duplicates for you. It always keeps
  the best copy of each episode. It never moves a file that is the only copy of some episode.
- **Hardlinks.** If a file is a hardlink of a torrent that is still seeding, Sonoko only removes the library link.
  qBittorrent keeps its copy. Once none of that torrent's files are left in Shoko, its download shows as **Orphaned
  (wrong language)** or **Orphaned (duplicate)** in the queue.

### Keeping track

- **Queue, History and Blocklist** pages, like Sonarr's.
- **Calendar.** Your franchises' upcoming and recent episodes by week, month or agenda. Franchises you want in
  English show the dub's release time. The others show subbed times from Shoko or AnimeSchedule.net, or the AniDB
  air date.
- **Health checks** warn you when something needs attention: Shoko can't be reached, a folder is missing, files lack
  the wanted audio, and so on.
- **Notifications** by webhook or Discord when something is grabbed, downloaded or fails, when you need to step in,
  or when there's a health issue.
- **System > Tasks** shows every scheduled job. You can run a job now or switch the optional ones off.

### Running it

- **Import from Sonarr.** Bring over your tags, quality settings, custom formats, profiles and download clients from
  a running Sonarr or from a Sonarr backup file.
- **Backups.** Sonoko backs up its database every week, and you can restore a backup from the app.
- **Sign-in** with a username and password, plus an API key for scripts.
- **Themes**: Sonoko's own light and dark, or 51 colour themes such as Monotone, Tidewater, Nocturne and Shinjuku Night,
  picked from previews in Settings > UI.
- **Reverse proxy friendly**, with an optional URL base like `/sonoko`.
- **Serves the Shoko plugin.** Shoko can install and update the plugin straight from Sonoko, without going to GitHub.
- **Small and simple.** One program with the web interface built in, in a Docker image for regular PCs (amd64) and
  ARM boards (arm64).

## What you need

| You need | What it's for | Notes |
| --- | --- | --- |
| **Shoko Server 6.0 or newer** | Everything | Shoko needs a folder set as **Drop Source**. Shoko 5 is not supported. |
| **Docker**, or a Linux computer | Running Sonoko | Ready-made Linux programs for x86_64 and aarch64 are on each [release](https://github.com/atssuroe/sonoko/releases). |
| **Prowlarr**, **Anime Tosho**, or both | Finding releases | Anime Tosho needs no account. It just has to be reachable at `feed.animetosho.net`. |
| **qBittorrent** or **SABnzbd** | Downloading | Tested with qBittorrent 4.6 and 5.3, and SABnzbd 4.2 and 5.2. |
| **Shared folders** | Moving files around | Sonoko must see the downloader's finished downloads and Shoko's drop folder. |
| **An AnimeSchedule.net token** (optional) | Seasonal anime on Add New, and dub dates on the calendar | Free. Create an application on the API tab of your AnimeSchedule.net account settings and paste its token in Settings > General. |

The Sonoko plugin is strongly recommended. Without it, Sonoko asks Shoko about related anime one at a time, so
franchises fill in slowly. The audio checks need Shoko to have read your files' media info, which it does on its
own. Checking a release's audio *before* downloading it needs Anime Tosho.

## Setting it up

### Step 1: Plan your folders

Sonoko doesn't need media folders of its own: it learns paths from Shoko and your downloader. It does need to *see*
the folders those apps use:

| Folder | Matching setting elsewhere |
| --- | --- |
| Torrent downloads | qBittorrent's save path for the `sonoko` category |
| Usenet downloads | SABnzbd's completed download folder |
| Drop folder | The Shoko managed folder marked **Drop Source** |
| Library | The root folder holding your Shoko **Drop Destination** folders |
| Wrong-audio check folder (optional) | Sonoko's **Wrong Audio Folder**: files removed from Shoko for audio language issues |
| Duplicates check folder (optional) | Sonoko's **Duplicates Folder**: extra copies moved out of the Shoko library |

You only need the torrent folder if you use qBittorrent, the Usenet folder if you use SABnzbd, and the check folders
if you use the clean-up feature.

There are two ways to give Sonoko these folders. **Option 1 keeps hardlinks; choose it if you download torrents and
want them to keep seeding without using double the space.**

### Step 2: Start Sonoko

#### Option 1: Hardlinks (one mount of the common root)

A **hardlink** gives the same file a second name, so a torrent keeps seeding from the download folder while Shoko
uses the copy in your library, and the file takes up space only once. Sonoko makes the hardlink, and Linux can only
hardlink within **one mount on one drive**. So mount the **highest folder that contains both your downloads and your
library** into Sonoko once, and point Sonoko at the folders inside it.

For example, if everything lives under `/mnt/media` on your computer:

```text
/mnt/media                     (mounted in Sonoko as /data)
├── downloads
│   ├── torrents               qBittorrent's download folder
│   └── usenet                 SABnzbd's completed folder
├── anime
│   ├── drop                   Shoko's drop (source) folder
│   └── library                the root of your Shoko library
└── check
    ├── wronglanguage          files removed for audio language issues
    └── duplicates             duplicates moved out of the library
```

```yaml
services:
  sonoko:
    image: ghcr.io/atssuroe/sonoko:latest
    environment:
      - PUID=1000                     # the user Sonoko runs as
      - PGID=1000
      - TZ=Europe/London              # your time zone
      - SONOKO_SECRET_KEY=change-me   # 32+ random characters: openssl rand -base64 32
    volumes:
      - ./sonoko:/config              # Sonoko's database and settings
      - /mnt/media:/data              # the common root of your downloads and library
    ports:
      - 8995:8995
    restart: unless-stopped
```

Your folders don't have to be laid out like the example. Whatever is inside the common root shows up under `/data`
at the same place: `/mnt/media/torrents` becomes `/data/torrents`, and so on. Put the check folders inside the same
root too, so moving a file there is instant.

Hardlinks need the downloads and the library on the **same drive** on your computer. If they are on different
drives, no mount can hardlink between them: use Option 2, and Sonoko copies finished torrents instead.

#### Option 2: Separate mounts (one per folder)

Mount each folder on its own line. This fits around folders you already have, wherever they are. Replace each path
on the left of a `:` with the real folder on your computer:

```yaml
services:
  sonoko:
    image: ghcr.io/atssuroe/sonoko:latest
    environment:
      - PUID=1000                     # the user Sonoko runs as
      - PGID=1000
      - TZ=Europe/London              # your time zone
      - SONOKO_SECRET_KEY=change-me   # 32+ random characters: openssl rand -base64 32
    volumes:
      - ./sonoko:/config                                         # Sonoko's database and settings
      - /path/to/qbittorrent/downloads:/data/downloads/torrents  # qBittorrent's download folder
      - /path/to/sabnzbd/complete:/data/downloads/usenet         # SABnzbd's completed folder
      - /path/to/shoko/drop:/data/anime/drop                     # Shoko's drop (source) folder
      - /path/to/shoko/library:/data/anime/library               # the root of your Shoko library
      - /path/to/check/wronglanguage:/data/check/wronglanguage   # files removed for audio language issues
      - /path/to/check/duplicates:/data/check/duplicates         # duplicates moved out of the library
    ports:
      - 8995:8995
    restart: unless-stopped
```

Linux treats every mount line as its own mount, even when the folders are on the same drive, and it can't hardlink
or instantly move a file from one mount to another. So with Option 2, finished torrents are **copied** into Shoko's
drop folder (using twice the space), and moving a file to a check folder is a copy followed by a delete.

#### For both options

`SONOKO_SECRET_KEY` locks the passwords and API keys Sonoko saves. Make it long and random, and keep a copy
somewhere safe. The user `PUID:PGID` must be able to read your downloads and write in Shoko's folders and the check
folders.

**Map the other apps' folders in Sonoko.** qBittorrent, SABnzbd and Shoko report paths the way *their* containers see
them, which is usually different from where Sonoko sees the same folder. A **path map** translates each one. You add
them in the steps that follow; with the example folders above:

| App | The path it reports (example) | Where Sonoko sees it | Where to add the map |
| --- | --- | --- | --- |
| qBittorrent | `/downloads` | `/data/downloads/torrents` | Settings > Download Clients > Remote Path Mappings |
| SABnzbd | `/complete` | `/data/downloads/usenet` | Settings > Download Clients > Remote Path Mappings |
| Shoko (drop folder) | `/anime/drop` | `/data/anime/drop` | Settings > Shoko > Path Maps |
| Shoko (library root) | `/anime/library` | `/data/anime/library` | Settings > Shoko > Path Maps |

Mapping the **root** of your library, not each destination folder, means one path map covers every destination
folder inside it, including ones you add later. The check folders need no path map: only Sonoko uses them. If an app
happens to report a folder at exactly the path Sonoko sees it, that folder needs no map either.

[docs/install.md](docs/install.md) has complete examples with Shoko and qBittorrent, and how to run Sonoko without
Docker.

### Step 3: Make your account and connect Shoko

1. Open `http://<your server>:8995` and create your account.
2. Go to **Settings > Shoko**. Enter Shoko's address (for example `http://shoko:8111`) and an API key made in Shoko
   **by an administrator**, or an administrator's username and password. Other users may not change groups or images.
3. Press **Test**, then **Save**. Sonoko copies what Shoko knows and builds your franchises. On a big collection
   this takes a minute or two.

### Step 4: Install the plugin in Shoko, from Sonoko

1. In Sonoko's **Settings > Shoko**, copy the address under **Plugin Repository**. It looks like
   `http://<sonoko>:8995/plugin/repository.json`.

   Use the address *Shoko* can reach Sonoko at. If both run on the same Docker network, that's
   `http://sonoko:8995/plugin/repository.json`, not `localhost`.
2. In Shoko's web page, open **Settings > Plugins**. Add a plugin repository with that address, and install
   **Sonoko** from it. Restart Shoko when it asks.
3. In Shoko's AniDB settings, turn off **Always download related anime**. The plugin does a better job: it fetches
   only the related anime that belong to the same story.
4. Back in Sonoko, **Settings > Shoko > Status** shows the plugin's version once Shoko has loaded it.

When you update Sonoko, Shoko offers the matching plugin update. Not using Docker? First put the
`Sonoko-Plugin-v<version>-any.zip` file from a [release](https://github.com/atssuroe/sonoko/releases) into the
`plugin` folder inside Sonoko's config folder. (Shoko can also get the plugin from GitHub instead:
`https://raw.githubusercontent.com/atssuroe/sonoko/main/plugin/repository.json`.)

### Step 5: Tell Sonoko where to find releases

- **Prowlarr:** in **Settings > Indexers**, enter Prowlarr's address and API key. Sonoko lists your Prowlarr
  indexers. Choose which ones are used for RSS, automatic search and interactive search.
- **Anime Tosho:** in **Settings > Indexers > Options**, turn on **Search Anime Tosho by AniDB ID**. Choose whether
  automatic searches may use it too.
- **Torrent RSS feeds:** in **Settings > Indexers > Torrent RSS Feeds**, add a feed's address and press **Test**.
  Feeds are read by RSS sync, so turn on **RSS Sync** in the options.

### Step 6: Add your downloader

In **Settings > Download Clients**, add qBittorrent or SABnzbd. Give it a category just for Sonoko (`sonoko`), then
press **Test**. If the downloader sees folders under different paths than Sonoko does, add a path map on the same
page.

### Step 7: Set up the clean-up folders (optional)

1. Make the two folders on your computer: inside the common root (Option 1), or mounted at
   `/data/check/wronglanguage` and `/data/check/duplicates` (Option 2).
2. In **Settings > Download Clients > Library Clean-up**, enter them as Sonoko sees them: `/data/check/wronglanguage`
   and `/data/check/duplicates`.
3. Move files whenever you like with **Move All** on Activity > Wrong Audio and Activity > Duplicates (or one file
   at a time with the folder icon on its row). To have Sonoko move them without asking, turn on **Move Wrong Audio
   Automatically** and/or **Move Duplicates Automatically**: the Check Library Files task (System > Tasks) then moves
   what it finds every time it runs.

Files that land in these folders are yours to check. Sonoko doesn't touch them again.

### Step 8: Start downloading

Open a franchise, pick the parts you want, and press **Search Monitored**. Or press **Search All Missing** on the
Series page to work through your whole library. Grabs show up in **Activity > Queue**, and move to **History** once
Shoko has identified the file.

## Settings worth knowing

The most useful settings are below. [docs/features.md](docs/features.md) explains every setting in Sonoko.

| Where | Setting | What it does |
| --- | --- | --- |
| Settings > Indexers > Options | **RSS Sync**, **Re-search on Delete** | Turn on automatic grabbing from new releases, and searching again when a file is deleted. |
| Settings > Indexers > Options | **Audio Language** | The audio rule for the whole library. A franchise's **Edit** window can set its own. Files are only checked for wrong audio when a rule is set. |
| Settings > Indexers > Options | **Dub Terms**, **Dub Groups** | Words and release groups that mean "English audio" in a release name. |
| Settings > Indexers > Options | **Check Audio Tracks**, **Learn Dub Groups From Your Files** | Check real audio tracks on Anime Tosho before grabbing, and learn dub groups from your own files. |
| Settings > Indexers > Options | **Audio Check Scope** | Leave openings, endings and other extras (and, if you like, specials) out of the wrong-audio checks and moves. On by default. |
| Settings > Indexers > Options | **Search All Missing Pause** | Seconds between searches when you use Search All Missing (5 to 3600). |
| Settings > Indexers > Options | **Automatic Grab Confidence**, **Minimum Seeders**, **Batch Coverage** | How careful automatic grabs are. |
| Settings > Download Clients | **Torrents: Hardlink, Move, or Seed, then move** | Import at once and keep seeding (hardlink), import at once and stop seeding (move), or seed to the limits and then move. |
| Settings > Download Clients | **Seed Ratio**, **Seed Time** (qBittorrent) | When qBittorrent stops seeding Sonoko's torrents. A torrent RSS feed can set its own. |
| Settings > Indexers | **Torrent RSS Feeds** | Your own torrent feeds, read by RSS sync. |
| Settings > Download Clients | **Remove Replaced Files** | Delete the old file through Shoko after an upgrade arrives. |
| Settings > Download Clients | **Library Clean-up** | The check folders, and whether files move there automatically. |
| Settings > General | **Import from Sonarr** | Copy your Sonarr settings in one step. |
| Settings > General | **AnimeSchedule.net** | The token for Add New's seasonal anime and the calendar's dub dates, and where subbed episode times come from. |
| Settings > Connect | **Notifications** | Webhook or Discord. |
| Settings > Connect | **Jellyfin** | Lets System > Status show Jellyfin's and Shokofin's state, including whether new files reach Jellyfin without library scans, and adds an **Artwork** page to each franchise: the pictures Jellyfin shows, and where each comes from. |
| Settings > Shoko | **Shoko Groups** | Off by default. Which leads: franchises, Shoko's groups, or franchises for new series and Shoko afterwards. |
| System > Tasks | **Enabled** | Switch scheduled jobs on or off: Missing Episode Search (off at first), RSS Sync, Re-search Deleted Episodes, Backup, Check Library Files and Sync Shoko Groups. |

## Words used here

- **AniDB:** the online anime database Shoko uses to identify episodes and find out how anime are related.
- **Franchise:** a group of related anime that tell one story, such as a series with its sequels and movies.
- **Indexer:** a site that lists releases you can download. Prowlarr manages your indexers in one place.
- **Release:** one uploaded copy of an episode or batch, made by a particular group, at a particular quality.
- **Drop folder (Drop Source):** the Shoko folder where new files arrive. Shoko identifies them and files them into
  your library (the Drop Destination).
- **Hardlink:** a second name for the same file on the same drive. Both names share the space, so a torrent can keep
  seeding from one while Shoko uses the other.
- **Seeding:** sharing a finished torrent with other people.
- **Media info:** details Shoko reads from inside a video file, including its audio tracks and their languages.
- **Path map:** a rule like "what Shoko calls `/share/Anime`, Sonoko sees as `/data/anime`".

## More documentation

- [Every setting explained](docs/features.md): each setting, page by page, and what it does
- [Install in detail](docs/install.md): folders, path maps, a full Docker Compose file, running without Docker
- [Reference](docs/reference.md): how it works inside, environment variables, the API, building from source
- [The Shoko plugin](docs/plugin.md): what it fetches, its settings and its API
- [Shoko Groups with Shokofin](docs/shokofin.md): franchises as Jellyfin shows or collections, in every configuration
- [Changelog](CHANGELOG.md) · [Design](docs/design-bible.md) · [Milestones](docs/milestones.md)

## Status

Sonoko is young (version 0.1) and changes quickly. The [changelog](CHANGELOG.md) lists every release. Automatic
tests run it against real copies of Shoko Server 6.0.1, qBittorrent 4.6 and 5.3, SABnzbd 4.2 and 5.2, Prowlarr 3.1,
Sonarr 4.0 and Anime Tosho. Please report problems in [Issues](https://github.com/atssuroe/sonoko/issues).

## License

GPL-3.0. Sonoko ports code and test data from Sonarr, which makes it a derivative work. The web UI in `ui/` is
Sonarr's front end (copyright Mark McDowall, Keivan Beigi, Taloth Saldono and Sonarr contributors), changed for
Sonoko; `ui/UPSTREAM.md` records the upstream commit and what changed. Sonoko is not affiliated with Sonarr, Shoko or
AniDB.
