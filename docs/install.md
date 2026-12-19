# Installing Sonoko

The short version is in the [README](../README.md#getting-it-working). This page has the details: which folders Sonoko needs,
a full Docker Compose file with Shoko and qBittorrent, path maps, and running without Docker.

## With Docker

Images for amd64 and arm64 are on GitHub's registry: `ghcr.io/atssuroe/sonoko`.

**Which folders Sonoko needs.** Sonoko has no folder names of its own: it learns every path from the other services.
It needs to see two kinds of folder:

- **Where your download client puts finished downloads.** SABnzbd and qBittorrent report each finished download's
  path, and Sonoko reads the video files from there.
- **Shoko's drop source** (a managed folder with "Drop Source" set in Shoko). Sonoko puts each finished download
  into a new subfolder of it, and Shoko takes it from there: it hashes and identifies the file, and moves it into your
  library if you set that up. Sonoko never writes anywhere else.

Sonoko looks for them under **the paths Shoko and the client report**, so the simplest setup mounts them at the same
paths in every container. And keep them **on one mount**: a torrent is hardlinked into the drop source so it can keep
seeding, and a hardlink only works within one mount (otherwise Sonoko copies the file, which takes twice the space).

A layout that works, with everything under one host folder, `/mnt/data`:

```text
/mnt/data
├── downloads
│   ├── torrents      qBittorrent's save path (its "sonoko" category)
│   └── usenet        SABnzbd's completed folder
└── anime
    ├── drop          Shoko managed folder: Drop Source
    └── library       Shoko managed folder: Drop Destination (your collection)
```

Mount `/mnt/data` at `/data` in **all** of them, and set the paths inside each app as they look in its container
(`/data/downloads/torrents`, `/data/anime/drop`, …):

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
      - /mnt/data:/data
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
      - /mnt/data:/data           # managed folders: /data/anime/drop, /data/anime/library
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
      - /mnt/data:/data           # save path: /data/downloads/torrents
    ports:
      - 8080:8080
    restart: unless-stopped
```

(SABnzbd the same way, with its completed folder at `/data/downloads/usenet`.) Then, in Sonoko, point **Settings >
Shoko** at `http://shoko:8111` and add the client under **Settings > Download Clients** with the host `qbittorrent`.

**If the paths cannot match** (Shoko already runs elsewhere, say, with its folders under `/share/Anime`), mount them
anywhere in Sonoko and add a path map, "the path it reports" → "where Sonoko sees it", such as `/share/Anime/` →
`/data/anime/`: Shoko's under **Settings > Shoko**, a download client's under **Settings > Download Clients >
Remote Path Mappings**.
Sonoko checks each map with a real file when you save it, and its health page says when a folder cannot be reached.

Sonoko runs as `PUID:PGID` (never root), and that user needs to read the downloads and write in the drop source. It
keeps its database, `config.yaml` and backups in `/config`.

Without Docker, each [release](https://github.com/atssuroe/sonoko/releases) has a static Linux binary (x86_64 and aarch64): unpack it and run
`./sonoko --config-dir ./config`. Or build it:

```bash
cd ui && yarn install --frozen-lockfile && yarn build && cd ..
cargo run --release -p sonoko -- --config-dir ./config
```

The first start writes `config/config.yaml` with a new API key. Open the web UI, make your account, and point Sonoko at Shoko
under **Settings > Shoko** (or set the `SONOKO_SHOKO_*` variables, which are saved into the database at every start).
Set `SONOKO_SECRET_KEY` to 32 or more random characters (`openssl rand -base64 32`): Sonoko seals the passwords and
API keys it stores with it. Without it, Sonoko makes `config/secret.key` and warns, since a key next to the database
protects little.

All environment variables are listed in the [reference](reference.md#environment-variables).
