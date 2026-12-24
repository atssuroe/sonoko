# Installing Sonoko

The [README](../README.md#setting-it-up) has the short version. This page goes into more detail:
- which folders Sonoko needs, and why
- a complete Docker Compose file with Shoko and qBittorrent
- what to do when your apps see folders under different paths
- running Sonoko without Docker

## The folders Sonoko needs

Sonoko doesn't have its own media folders. It learns every path from Shoko and your downloader. But it has to be
able to *see* a few folders:

| Folder | Who sets it | What Sonoko does there |
| --- | --- | --- |
| **Finished downloads** | Your downloader (qBittorrent's save path, SABnzbd's completed folder) | Reads the video files when a download finishes. |
| **Shoko's drop folder** | Shoko (a managed folder with **Drop Source** turned on) | Puts each finished download in its own new folder here. Shoko takes over from there. |
| **Your library** | Shoko (a managed folder with **Drop Destination** turned on) | Nothing, unless you use the clean-up feature: then it can move files *out* of here. |
| **Check folders** (optional) | You, in Sonoko's **Settings > Download Clients > Library Clean-up** | Moves files without the audio you want, or extra copies of episodes, here for you to check. |

These are the only places Sonoko writes. It never renames files in your library or decides where they go. Shoko
does that.

### Where each folder goes in Sonoko's container

| Inside Sonoko | Mount your… | Matching setting elsewhere |
| --- | --- | --- |
| `/data/downloads/torrents` | qBittorrent download folder | qBittorrent's save path for the `sonoko` category |
| `/data/downloads/usenet` | SABnzbd completed downloads folder | SABnzbd's completed download folder |
| `/data/anime/drop` | Shoko drop folder | The Shoko managed folder marked **Drop Source** |
| `/data/anime/library` | Root of your Shoko library | The folder holding your Shoko **Drop Destination** folders |
| `/data/check/wronglanguage` | Folder for files with the wrong audio | Sonoko's **Wrong Audio Folder** (optional) |
| `/data/check/duplicates` | Folder for extra copies of episodes | Sonoko's **Duplicates Folder** (optional) |

Mount the **root** of your Shoko library rather than each destination folder. Then one mount and one path map cover
every destination folder inside it, including ones you add later.

There are two ways to mount these. Pick one.

### Option A: one mount per folder

Each folder is mounted on its own line. This is the easiest way to fit Sonoko around apps you already run, because
every folder can live wherever it already is.

```yaml
services:
  sonoko:
    image: ghcr.io/atssuroe/sonoko:latest
    environment:
      - PUID=1000
      - PGID=1000
      - TZ=Europe/London
      - SONOKO_SECRET_KEY=<32 or more random characters: openssl rand -base64 32>
    volumes:
      - ./sonoko:/config
      - /srv/qbittorrent/downloads:/data/downloads/torrents   # qBittorrent's download folder
      - /srv/sabnzbd/complete:/data/downloads/usenet          # SABnzbd's completed folder
      - /srv/anime/drop:/data/anime/drop                      # Shoko's drop (source) folder
      - /srv/anime/library:/data/anime/library                # the root of your Shoko library
      - /srv/check/wronglanguage:/data/check/wronglanguage    # files removed for audio language issues
      - /srv/check/duplicates:/data/check/duplicates          # duplicates moved out of the library
    ports:
      - 8995:8995
    restart: unless-stopped

  shoko:
    image: ghcr.io/shokoanime/server:latest
    environment:
      - PUID=1000
      - PGID=1000
      - TZ=Europe/London
    volumes:
      - ./shoko:/home/shoko/.shoko
      - /srv/anime/drop:/anime/drop          # managed folder: Drop Source
      - /srv/anime/library:/anime/library    # destination folders live inside this one
    ports:
      - 8111:8111
    restart: unless-stopped

  qbittorrent:
    image: lscr.io/linuxserver/qbittorrent:latest
    environment:
      - PUID=1000
      - PGID=1000
      - TZ=Europe/London
    volumes:
      - ./qbittorrent:/config
      - /srv/qbittorrent/downloads:/downloads   # save path for the "sonoko" category
    ports:
      - 8080:8080
    restart: unless-stopped
```

Here each app sees the same folders under its own paths, so Sonoko needs **path maps** to translate them:

| In Sonoko | Path the app reports | Where Sonoko sees it |
| --- | --- | --- |
| **Settings > Download Clients > Remote Path Mappings** (qBittorrent) | `/downloads` | `/data/downloads/torrents` |
| **Settings > Download Clients > Remote Path Mappings** (SABnzbd) | its completed folder, such as `/complete` | `/data/downloads/usenet` |
| **Settings > Shoko > Path Maps** | `/anime/drop` | `/data/anime/drop` |
| **Settings > Shoko > Path Maps** | `/anime/library` | `/data/anime/library` |

The check folders need no path map, because only Sonoko uses them.

**The trade-off: no hardlinks.** Linux treats every mount line as its own mount, even when the folders are on the
same drive, and it can't hardlink or instantly move a file from one mount to another. So with Option A:

- a finished torrent is **copied** into Shoko's drop folder. It takes twice the space, and the torrent keeps seeding
  from its own copy.
- moving a file into a check folder is a copy followed by a delete, which is slow for big files.

If that matters to you, use Option B.

### Option B: one shared mount (keeps hardlinks)

Put all the folders under one parent folder on one drive, and mount that parent once, at the same path, in every app:

```text
/srv/data                      (mounted as /data in every container)
├── downloads
│   ├── torrents               qBittorrent saves here (its "sonoko" category)
│   └── usenet                 SABnzbd's completed folder
├── anime
│   ├── drop                   Shoko managed folder: Drop Source
│   └── library                Shoko destination folders live inside this one
└── check
    ├── wronglanguage          Sonoko: files without the audio you want
    └── duplicates             Sonoko: extra copies of episodes
```

```yaml
    volumes:
      - ./sonoko:/config
      - /srv/data:/data     # the same line for Shoko, qBittorrent and SABnzbd
```

Every app now sees the same paths (`/data/downloads/torrents`, `/data/anime/drop`, …), so you need **no path maps**.
Torrents are hardlinked into the drop folder, so they keep seeding without using extra space, and moves to the check
folders are instant.

### Reaching the other apps

When Sonoko, Shoko and your downloader are in one Compose file, they share a Docker network and can reach each other
by name:

- In Sonoko's **Settings > Shoko**, use `http://shoko:8111`.
- In **Settings > Download Clients**, use the host `qbittorrent`.
- In Shoko, the plugin repository address is `http://sonoko:8995/plugin/repository.json`.

Images are on GitHub's registry, `ghcr.io/atssuroe/sonoko`, for regular PCs (amd64) and ARM boards (arm64).

### Users and permissions

Sonoko runs as the user `PUID:PGID`, never as root. That user must be able to:

- read your finished downloads,
- write in Shoko's drop folder,
- and, to use the clean-up feature, move files out of your library and write in the check folders.

Sonoko keeps its database, `config.yaml` and its backups in `/config`.

### Setting up the check folders

1. Make the folders on your computer and mount them at `/data/check/wronglanguage` and `/data/check/duplicates`
   (Option A), or make them inside your shared folder (Option B).
2. In Sonoko, open **Settings > Download Clients > Library Clean-up**. Enter `/data/check/wronglanguage` and
   `/data/check/duplicates`.
3. Choose whether Sonoko moves files there automatically, or only when you press **Move** on Activity > Wrong Audio
   or Activity > Duplicates.

If a check folder you entered doesn't exist inside the container, System > Status shows a warning.

When Sonoko moves a file, it goes into `<check folder>/<franchise name>/`. Shoko is told to forget the file, but
the file itself is kept. One exception: if the file is a hardlink of a torrent that's still seeding, Sonoko only
removes the library link. The downloader keeps its copy, so nothing ends up in the check folder.

## When the paths don't match

Sometimes your apps see the same folder under different paths. Maybe Shoko already runs on another machine and calls
its folder `/share/Anime`. That's fine. Mount the folder anywhere in Sonoko's container, then add a **path map**.

A path map says: "the path this app reports" → "where Sonoko sees it". For example, `/share/Anime/` → `/data/anime/`.

- For Shoko's paths, add the map in **Settings > Shoko**.
- For a downloader's paths, add it in **Settings > Download Clients > Remote Path Mappings**.

Sonoko tests each map with a real file when you save it. If it can't reach a folder later, the health page tells
you. The clean-up feature uses the Shoko path map too, to find files in your library.

## Running without Docker

Each [release](https://github.com/atssuroe/sonoko/releases) has a ready-made Linux program for x86_64 and aarch64.
Unpack it and run:

```bash
./sonoko --config-dir ./config
```

Or build it yourself:

```bash
cd ui && yarn install --frozen-lockfile && yarn build && cd ..
cargo run --release -p sonoko -- --config-dir ./config
```

Without Docker, the plugin isn't built in. To let Shoko install it from Sonoko, put the
`Sonoko-Plugin-v<version>-any.zip` file from the same release into `config/plugin/`.

## The first start

- Sonoko writes `config/config.yaml` with a new API key.
- Open the web page, make your account, and point Sonoko at Shoko in **Settings > Shoko**. You can also set the
  `SONOKO_SHOKO_*` variables, which are saved into the database every time Sonoko starts.
- Set `SONOKO_SECRET_KEY` to 32 or more random characters (`openssl rand -base64 32`). Sonoko uses it to lock the
  passwords and API keys it saves. Without it, Sonoko makes `config/secret.key` and shows a warning. A key stored
  right next to the database doesn't protect much.

All environment variables are listed in the [reference](reference.md#environment-variables).
