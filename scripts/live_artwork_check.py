#!/usr/bin/env python3
"""Proves how artwork chosen in Shoko reaches Jellyfin through Shokofin (docs/artwork.md, phase 0).

    python3 scripts/live_artwork_check.py <working folder> <live-shoko.env> [structure ...]

Needs Docker, ffmpeg, and the Shoko that scripts/live-shoko.sh started with SHOKO_BUNDLE_PLUGINS=true. Starts a fresh
Jellyfin with Shokofin for each library structure (anidb, groups, tmdb) and for a library on real folders (strict),
and checks that a preferred image set in Shoko shows after a scan, after "Replace existing images" and after a
regrouping. Lines marked `gate` decide the exit code; lines marked `note` record how the parts behave.

The anime are the made-up ones of fixtures/shoko-live. The tmdb structure links them to a real two-season show, so it
reads TMDB through Shoko's own TMDB plugin. AniDB is never contacted.

Pictures are plain colours told apart by their width, which Jellyfin reports for each stored image.
"""

import base64
import hashlib
import json
import os
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
import uuid
import zipfile

OPENER = urllib.request.build_opener(urllib.request.ProxyHandler({}))  # Shoko and Jellyfin are local
JELLYFIN_IMAGE = os.environ.get("JELLYFIN_IMAGE", "jellyfin/jellyfin:12.4")
SHOKOFIN_URL = "https://github.com/ShokoAnime/Shokofin/releases/download/v6.1.1/shoko_6.1.1.0_for_12.y.z.zip"
SHOKOFIN_MD5 = "ccf1c4f4c199c15fb410025b83bbaa1b"
SHOKOFIN_ID = "5216ccbf-d24a-4eb3-8a7e-7da4230b7052"
JELLYFIN = "http://127.0.0.1:8096"
CONTAINER = "sonoko-live-jellyfin"
TMDB_QUERY = "Fawlty Towers"  # Two short seasons, and long finished, so its numbering will not change.
STRUCTURES = {"anidb": "AniDB_Anime", "groups": "Shoko_Groups", "tmdb": "TMDB_SeriesAndMovies", "strict": "AniDB_Anime"}

WORK = os.path.abspath(sys.argv[1])
live = dict(line.strip().split("=", 1) for line in open(sys.argv[2], encoding="utf-8") if "=" in line)
SHOKO, LIBRARY = live["SONOKO_LIVE_SHOKO_URL"], live["SONOKO_LIVE_SHOKO_LIBRARY"]
S = {"apikey": live["SONOKO_LIVE_SHOKO_KEY"]}
chosen = sys.argv[3:] or list(STRUCTURES)
results = []


class Stop(Exception):
    """The structure under test can't go on."""


def request(method, url, headers=None, body=None, data=None, timeout=120):
    if body is not None:
        data, headers = json.dumps(body).encode(), {"content-type": "application/json", **(headers or {})}
    message = urllib.request.Request(url, data=data, method=method, headers=headers or {})
    try:
        with OPENER.open(message, timeout=timeout) as response:
            return response.status, response.read()
    except urllib.error.HTTPError as error:
        return error.code, error.read()


def call(method, url, headers=None, body=None, **more):
    status, raw = request(method, url, headers, body, **more)
    if status >= 400:
        raise Stop(f"{method} {url.split('?')[0]} answered {status}: {raw[:400].decode(errors='replace')}")
    try:
        return json.loads(raw) if raw.strip() else None
    except ValueError:
        return None


def until(what, look, seconds=120, every=1.0):
    deadline = time.time() + seconds
    while time.time() < deadline:
        found = look()
        if found:
            return found
        time.sleep(every)
    raise Stop(f"timed out waiting for {what}")


def record(kind, structure, message, ok, detail=""):
    results.append((kind, structure, message, ok, detail))
    mark = {"gate": "ok  " if ok else "FAIL", "note": "yes " if ok else "no  "}[kind]
    print(f"{mark} [{structure}] {message}{f' ({detail})' if detail else ''}", flush=True)


def run(*command, **more):
    return subprocess.run(command, check=True, capture_output=True, text=True, **more).stdout


# ── Pictures and files ──────────────────────────────────────────────────────


def picture(colour, width, height):
    path = os.path.join(WORK, f"{colour}-{width}x{height}.jpg")
    if not os.path.exists(path):
        run("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", f"color={colour}:s={width}x{height}", "-frames:v", "1", path)
    return path


_width = [1000]


def poster(colour):
    """A new poster no other picture shares its width with."""
    _width[0] += 2
    return picture(colour, _width[0], 1500), _width[0]


def multipart(path):
    boundary = uuid.uuid4().hex
    head = f'--{boundary}\r\nContent-Disposition: form-data; name="file"; filename="image.jpg"\r\nContent-Type: image/jpeg\r\n\r\n'
    data = head.encode() + open(path, "rb").read() + f"\r\n--{boundary}--\r\n".encode()
    return {"content-type": f"multipart/form-data; boundary={boundary}", **S}, data


def prefer(entity, kind, path):
    """Uploads a picture as a Shoko entity's preferred one (`Series/1`, `Episode/2`, `Group/3`)."""
    headers, data = multipart(path)
    call("POST", f"{SHOKO}/api/v3/{entity}/Images/{kind}/Upload?preferred=true", headers, data=data)


def prefer_tmdb(kind, entity_id, path):
    """The same for a TMDB entity, through Shoko's image links."""
    headers, data = multipart(path)
    image = call("POST", f"{SHOKO}/api/v3/Image/Management/Upload", headers, data=data)
    link = {"ImageID": image["UID"], "ImageType": "Primary", "IsPreferred": True, "IsDesired": True}
    call("POST", f"{SHOKO}/api/v3/Image/Management/CrossReference/Entity/TMDB/{kind}/{entity_id}", S, link)


def fill_library(anime=((990001, 3), (990002, 2))):
    """A small video per episode, hashed by Shoko and linked to the made-up episodes. Answers Shoko's IDs."""
    videos = sum(count for _, count in anime)
    for aid, _ in anime:
        call("POST", f"{SHOKO}/api/v3/Series/AniDB/{aid}/Refresh?cacheOnly=true&createSeriesEntry=true&immediate=true", S)
    series = until("the series in Shoko", lambda: (lambda found: found if len(found) == len(anime) else None)(
        {s["IDs"]["AniDB"]: s["IDs"]["ID"] for s in call("GET", f"{SHOKO}/api/v3/Series?pageSize=20&includeMissing=true", S)["List"]}))
    episodes = {}
    for aid, count in anime:
        listed = call("GET", f"{SHOKO}/api/v3/Series/{series[aid]}/Episode?pageSize=20&includeMissing=true", S)["List"]
        for episode in listed:
            episodes[episode["IDs"]["AniDB"]] = episode["IDs"]["ID"]
        folder = os.path.join(LIBRARY, f"Sonoko Shiken {aid}")
        os.makedirs(folder, exist_ok=True)
        for number in range(1, count + 1):
            path = os.path.join(folder, f"Sonoko Shiken {aid} - {number:02}.mkv")
            if not os.path.exists(path):
                size = f"{320 + 16 * number}x{240 + 16 * (aid - 990001)}"
                run("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", f"testsrc=s={size}:d=8:r=10", "-c:v", "libx264", path + ".part.mkv")
                os.rename(path + ".part.mkv", path)
    for folder in call("GET", f"{SHOKO}/api/v3/ManagedFolder", S):
        request("GET", f"{SHOKO}/api/v3/ManagedFolder/{folder['ID']}/Scan", S)

    def hashed():
        files = call("GET", f"{SHOKO}/api/v3/File?pageSize=50&include=AbsolutePaths", S)["List"]
        found = {}
        for file in files:
            for location in file["Locations"]:
                name = os.path.basename(location["RelativePath"])
                if any(h["Type"] == "ED2K" for h in file["Hashes"]):
                    found[name] = file["ID"]
        return found if len([n for n in found if n.startswith("Sonoko Shiken")]) == videos else None

    for name, file_id in until("Shoko to hash the files", hashed, 300, 3).items():
        aid, number = int(name.split()[2]), int(name.split(" - ")[1].split(".")[0])
        call("POST", f"{SHOKO}/api/v3/File/{file_id}/Link", S, {"EpisodeIDs": [episodes[aid * 1000 + number]]})
    return series, episodes


def group_of(series_id):
    return call("GET", f"{SHOKO}/api/v3/Series/{series_id}", S)["IDs"]["ParentGroup"]


def separate(series):
    """Each series in a group of its own."""
    if group_of(series[990001]) == group_of(series[990002]):
        call("POST", f"{SHOKO}/api/v3/Group", S, {"SeriesIDs": [series[990002]]})


def link_tmdb(series):
    """Links both anime to seasons 1 and 2 of one TMDB show. Answers the show's ID and its seasons' IDs."""
    query = urllib.parse.quote(TMDB_QUERY)
    show = next(s for s in call("GET", f"{SHOKO}/api/v3/TMDB/Show/Online/Search?query={query}", S)["List"] if s["Title"] == TMDB_QUERY)["ID"]
    for aid in series:
        call("POST", f"{SHOKO}/api/v3/Series/{series[aid]}/TMDB/Show", S, {"ID": show})

    def ready():
        status, raw = request("GET", f"{SHOKO}/api/v3/TMDB/Show/{show}/Episode?pageSize=100", S)
        listed = json.loads(raw)["List"] if status == 200 else []
        return {(e["SeasonNumber"], e["EpisodeNumber"]): e for e in listed} if len(listed) >= 12 else None

    by_number = until("Shoko to read the TMDB show", ready, 180, 3)
    for aid, season, count in ((990001, 1, 3), (990002, 2, 2)):
        mapping = [{"AniDBID": aid * 1000 + n, "TmdbID": by_number[season, n]["ID"]} for n in range(1, count + 1)]
        call("POST", f"{SHOKO}/api/v3/Series/{series[aid]}/TMDB/Show/CrossReferences/Episode", S, {"Mapping": mapping})
    seasons = {s["SeasonNumber"]: s["ID"] for s in call("GET", f"{SHOKO}/api/v3/TMDB/Show/{show}/Season?pageSize=20", S)["List"]}
    return show, seasons


# ── Jellyfin ────────────────────────────────────────────────────────────────


class Jellyfin:
    def __init__(self, name, settings, libraries=(("Anime", "tvshows"),)):
        self.dir = os.path.join(WORK, f"jellyfin-{name}")
        plugin = os.path.join(self.dir, "config", "plugins", "Shoko_6.1.1.12")
        os.makedirs(plugin)
        os.makedirs(os.path.join(self.dir, "cache"))
        archive = os.path.join(WORK, "shokofin.zip")
        if not os.path.exists(archive):
            run("curl", "-sfL", "-o", archive, SHOKOFIN_URL)
        if hashlib.md5(open(archive, "rb").read()).hexdigest() != SHOKOFIN_MD5:
            raise SystemExit("Shokofin's archive does not match its published checksum")
        with zipfile.ZipFile(archive) as opened:
            opened.extractall(plugin)
        subprocess.run(["docker", "rm", "-f", CONTAINER], capture_output=True)
        run("docker", "run", "-d", "--name", CONTAINER, "--network", "host", "-v", f"{self.dir}/config:/config",
            "-v", f"{self.dir}/cache:/cache", "-v", f"{LIBRARY}:{LIBRARY}", JELLYFIN_IMAGE)
        client = 'MediaBrowser Client="sonoko-live", Device="ci", DeviceId="ci", Version="1"'
        until("Jellyfin to start", lambda: self.up(client), 180, 2)
        call("POST", f"{JELLYFIN}/Startup/Configuration", {"Authorization": client},
             {"ServerName": "live", "UICulture": "en-US", "MetadataCountryCode": "US", "PreferredMetadataLanguage": "en"})
        call("GET", f"{JELLYFIN}/Startup/User", {"Authorization": client})
        call("POST", f"{JELLYFIN}/Startup/User", {"Authorization": client}, {"Name": "admin", "Password": "jellyfin-admin"})
        call("POST", f"{JELLYFIN}/Startup/Complete", {"Authorization": client})
        session = call("POST", f"{JELLYFIN}/Users/AuthenticateByName", {"Authorization": client}, {"Username": "admin", "Pw": "jellyfin-admin"})
        user = {"Authorization": f'{client}, Token="{session["AccessToken"]}"'}
        call("POST", f"{JELLYFIN}/Auth/Keys?app=sonoko-live", user)
        key = call("GET", f"{JELLYFIN}/Auth/Keys", user)["Items"][0]["AccessToken"]
        self.auth = {"Authorization": f'MediaBrowser Token="{key}"'}  # An API key, as Sonoko has.
        self.version = call("GET", f"{JELLYFIN}/System/Info", self.auth)["Version"]
        found = [p for p in call("GET", f"{JELLYFIN}/Plugins", self.auth) if p["Id"].replace("-", "") == SHOKOFIN_ID.replace("-", "")]
        if not found or found[0]["Status"] != "Active":
            raise Stop(f"Shokofin did not load: {found}")
        self.configure(Url=SHOKO, ApiKey=S["apikey"], **settings)
        fetchers = [{"Type": kind, "MetadataFetchers": ["Shoko"], "MetadataFetcherOrder": ["Shoko"],
                     "ImageFetchers": ["Shoko"], "ImageFetcherOrder": ["Shoko"]} for kind in ("Series", "Season", "Episode", "Movie")]
        options = {"LibraryOptions": {"EnableRealtimeMonitor": False, "SaveLocalMetadata": False, "TypeOptions": fetchers}}
        path = urllib.parse.quote(LIBRARY)
        for library, kind in libraries:
            query = f"name={urllib.parse.quote(library)}&collectionType={kind}&paths={path}&refreshLibrary=false"
            call("POST", f"{JELLYFIN}/Library/VirtualFolders?{query}", self.auth, options)

    @staticmethod
    def up(client):
        try:
            status, _ = request("GET", f"{JELLYFIN}/Startup/Configuration", {"Authorization": client}, timeout=5)
            return status == 200
        except OSError:
            return False

    def configure(self, **changes):
        route = f"{JELLYFIN}/Plugins/{SHOKOFIN_ID}/Configuration"
        settings = call("GET", route, self.auth)
        settings.update(changes)
        call("POST", route, self.auth, settings)
        kept = call("GET", route, self.auth)
        for name, value in changes.items():
            if name != "ApiKey" and kept.get(name) != value:
                raise Stop(f"Shokofin did not take {name}={value}: {kept.get(name)}")

    def task(self):
        return next(t for t in call("GET", f"{JELLYFIN}/ScheduledTasks", self.auth) if t["Key"] == "RefreshLibrary")

    def scan(self):
        before = (self.task().get("LastExecutionResult") or {}).get("StartTimeUtc")
        call("POST", f"{JELLYFIN}/Library/Refresh", self.auth)
        until("the library scan", lambda: (lambda t: t["State"] == "Idle" and (t.get("LastExecutionResult") or {}).get("StartTimeUtc") not in (None, before))(self.task()), 300, 2)
        time.sleep(3)

    def folders(self):
        return [path for library in call("GET", f"{JELLYFIN}/Library/VirtualFolders", self.auth) for path in library["Locations"]]

    def settled(self):
        """Whether every library Shokofin builds folders for has been switched to them."""
        mode = call("GET", f"{JELLYFIN}/Plugins/{SHOKOFIN_ID}/Configuration", self.auth)["DefaultLibraryOperationMode"]
        return mode != "VFS" or all("/Shokofin/" in folder for folder in self.folders())

    def first_scans(self, name):
        """Scans until the new library has shows.

        Shokofin sets a new library up after a scan ends. It learns that by polling once a second, so it can miss the
        scan of an empty library, and then waits until it has been idle for a minute.
        """
        for scans in range(1, 6):
            self.scan()
            print(f"     [{name}] scan {scans}: folders {self.folders()}, {len(self.items('Series'))} shows", flush=True)
            if self.items("Episode") and self.settled():
                self.scan()  # And one with everything in place.
                return
            if scans > 1:
                wait_idle()

    def items(self, kinds):
        # Without the flag, items in a collection are answered as the collection.
        query = f"Recursive=true&CollapseBoxSetItems=false&IncludeItemTypes={kinds}&Fields=ProviderIds,Path,ParentId&SortBy=SortName"
        return call("GET", f"{JELLYFIN}/Items?{query}", self.auth)["Items"]

    def layout(self):
        """The shows by name order, each with its numbered seasons."""
        seasons = self.items("Season")
        shows = self.items("Series")
        for show in shows:
            show["seasons"] = {s.get("IndexNumber"): s for s in seasons if s.get("SeriesId") == show["Id"] and s.get("IndexNumber")}
        return shows

    def width(self, item, kind="Primary"):
        images = call("GET", f"{JELLYFIN}/Items/{item['Id']}/Images", self.auth) or []
        return next((i.get("Width") for i in images if i["ImageType"] == kind), None)

    def push(self, item, path):
        body = base64.b64encode(open(path, "rb").read())
        call("POST", f"{JELLYFIN}/Items/{item['Id']}/Images/Primary", {"content-type": "image/jpeg", **self.auth}, data=body)

    def replace(self, item):
        """Refresh Metadata with Replace all metadata and Replace existing images."""
        query = "metadataRefreshMode=FullRefresh&imageRefreshMode=FullRefresh&replaceAllMetadata=true&replaceAllImages=true"
        call("POST", f"{JELLYFIN}/Items/{item['Id']}/Refresh?{query}", self.auth)

    def becomes(self, item, width, seconds=60):
        """Whether an item's poster gets this width in time, and what it is at the end."""
        deadline = time.time() + seconds
        now = self.width(item)
        while now != width and time.time() < deadline:
            time.sleep(2)
            now = self.width(item)
        return now == width, now


def wait_idle():
    """Long enough for Shokofin to go idle, which drops what it remembers of Shoko's answers."""
    time.sleep(75)


# ── The checks ──────────────────────────────────────────────────────────────


def check(name, series, episodes):
    structure = STRUCTURES[name]
    separate(series)
    posters = {}
    if name == "tmdb":
        show_id, season_ids = link_tmdb(series)
        targets = {"show": ("Series", show_id), 1: ("Season", season_ids[1]), 2: ("Season", season_ids[2])}
        for target, colour in (("show", "red"), (1, "green"), (2, "blue")):
            path, posters[target] = poster(colour)
            prefer_tmdb(*targets[target], path)
    else:
        for aid, colour in ((990001, "red"), (990002, "blue")):
            path, posters[aid] = poster(colour)
            prefer(f"Series/{series[aid]}", "Primary", path)
    still = picture("orange", 1282, 720)
    prefer(f"Episode/{episodes[990001001]}", "Backdrop", still)

    jellyfin = Jellyfin(name, {"DefaultLibraryStructure": structure, "DefaultLibraryOperationMode": "Strict" if name == "strict" else "VFS"})
    print(f"     [{name}] Jellyfin {jellyfin.version}, {structure}", flush=True)
    jellyfin.first_scans(name)
    shows = jellyfin.layout()
    for show in shows:
        print(f"     [{name}] show {show['Name']!r} {show['ProviderIds']}")
        for number, season in sorted(show["seasons"].items()):
            print(f"     [{name}]   season {number} {season['Name']!r} {season['ProviderIds']}")
    if not shows:
        raise Stop("Jellyfin has no shows after five scans")

    def show_of(aid):
        return next((s for s in shows if s["ProviderIds"].get("Shoko Series") == str(series[aid])), None)

    if name == "tmdb":
        show = shows[0]
        record("note", name, "the show's label names its first season, not the TMDB show", show["ProviderIds"].get("Custom") == f"shoko://series/t{season_ids[1]}", f"{show['ProviderIds'].get('Custom')}, show {show_id}")
        record("gate", name, "one show with two seasons", len(shows) == 1 and set(show["seasons"]) >= {1, 2}, f"{len(shows)} shows")
        label = {n: s["ProviderIds"].get("Custom") for n, s in show["seasons"].items()}
        record("gate", name, "seasons are labelled with their TMDB season", all(label.get(n) == f"shoko://series/t{season_ids[n]}" for n in (1, 2)), str(label))
        expected = [(show, posters["show"], "the show"), (show["seasons"][1], posters[1], "season 1"), (show["seasons"][2], posters[2], "season 2")]
    else:
        first, second = show_of(990001), show_of(990002)
        if not first or not second:
            raise Stop("a show per anime was expected before regrouping")
        labels = [s["ProviderIds"].get("Custom") for s in (first, second)]
        record("gate", name, "shows are labelled with their Shoko series", labels == [f"shoko://series/{series[a]}" for a in (990001, 990002)], str(labels))
        expected = [(first, posters[990001], "the first show"), (second, posters[990002], "the second show")]
        if 1 in first["seasons"]:
            expected.append((first["seasons"][1], posters[990001], "the first show's season 1 (shared entry)"))

    for item, width, what in expected:
        ok, now = jellyfin.becomes(item, width, 10)
        record("gate", name, f"after a scan, {what} has the preferred poster", ok, f"{now}, want {width}")

    first_episode = next((e for e in jellyfin.items("Episode") if e["ProviderIds"].get("Shoko Episode") == str(episodes[990001001])), None)
    if first_episode:
        record("note", name, "an episode's preferred backdrop is its still", jellyfin.width(first_episode) == 1282, str(jellyfin.width(first_episode)))

    # An image pushed straight to Jellyfin: kept by a scan, lost to a replace.
    top, top_width, _ = expected[0]
    path, pushed = poster("white")
    jellyfin.push(top, path)
    record("gate", name, "a poster pushed with an API key shows at once", *jellyfin.becomes(top, pushed, 10))
    jellyfin.scan()
    record("gate", name, "a scan keeps the pushed poster", jellyfin.width(top) == pushed, str(jellyfin.width(top)))
    jellyfin.replace(top)
    ok, now = jellyfin.becomes(top, top_width)
    record("gate", name, "Replace existing images brings the preferred poster back", ok, f"{now}, want {top_width}")
    for item, width, what in expected[1:]:
        ok, now = jellyfin.becomes(item, width, 10)
        record("gate", name, f"after it, {what} still has the preferred poster", ok, f"{now}, want {width}")

    # A new choice in Shoko: at once, and once Shokofin has forgotten the old answer.
    path, changed = poster("purple")
    if name == "tmdb":
        prefer_tmdb(*targets["show"], path)
    else:
        prefer(f"Series/{series[990001]}", "Primary", path)
    jellyfin.replace(top)
    ok, now = jellyfin.becomes(top, changed, 25)
    record("note", name, "a new choice shows on an immediate Replace existing images", ok, str(now))
    if not ok:
        wait_idle()
        jellyfin.replace(top)
        ok, now = jellyfin.becomes(top, changed)
    record("gate", name, "a new choice shows on Replace existing images", ok, f"{now}, want {changed}")

    if name == "groups":
        regroup(jellyfin, series, changed, posters[990002])
    elif name in ("anidb", "tmdb"):
        # These structures don't follow Shoko's groups, so a regrouping must leave every picture alone.
        join(series)
        wait_idle()
        jellyfin.scan()
        jellyfin.scan()
        record("gate", name, "regrouping in Shoko leaves the shows as they were", {s["Id"] for s in jellyfin.layout()} == {s["Id"] for s in shows})
        for item, width, what in expected:
            want = changed if width == top_width else width
            jellyfin.replace(item)
            ok, now = jellyfin.becomes(item, want, 30)
            record("gate", name, f"after regrouping and a replace, {what} has its preferred poster", ok, f"{now}, want {want}")
    if name == "strict":
        sidecar(jellyfin, top, changed)
    if name in ("anidb", "groups"):
        preferred_off(name, jellyfin, series)


def join(series):
    """Puts the second anime in the first one's Shoko group, and answers the group."""
    group = group_of(series[990001])
    call("PUT", f"{SHOKO}/api/v3/Group/{group}", S, {"SeriesIDs": [series[990002]]})
    if group_of(series[990002]) != group:
        raise Stop("Shoko did not move the series")
    return group


def regroup(jellyfin, series, first_width, second_width):
    """Both anime in one Shoko group, as Sonoko's group sync makes: one show, and new items for its seasons."""
    name = "groups"
    old = {s["Id"] for s in jellyfin.items("Series,Season")}
    group = join(series)
    path, group_width = poster("yellow")
    prefer(f"Group/{group}", "Primary", path)
    wait_idle()
    jellyfin.scan()
    jellyfin.scan()
    shows = jellyfin.layout()
    seasons = shows[0]["seasons"] if shows else {}
    print(f"     [{name}] regrouped: {[(s['Name'], sorted(s['seasons'])) for s in shows]}")
    record("gate", name, "regrouping makes one show with two seasons", len(shows) == 1 and set(seasons) >= {1, 2}, f"{len(shows)} shows, seasons {sorted(seasons)}")
    if 2 not in seasons:
        return
    record("note", name, "the regrouped season is a new Jellyfin item", seasons[2]["Id"] not in old)
    ok, now = jellyfin.becomes(seasons[2], second_width, 10)
    record("gate", name, "the regrouped season has its preferred poster, with nothing pushed", ok, f"{now}, want {second_width}")
    now = jellyfin.width(shows[0])
    record("gate", name, "the regrouped show has its main series' poster", now == first_width, f"{now}, want {first_width}")
    record("note", name, "Shoko's group poster is used for the show", now == group_width, str(now))


def sidecar(jellyfin, show, preferred):
    """Real folders: a poster.jpg beside the videos."""
    folder = show["Path"]
    path, width = poster("black")
    target = os.path.join(folder, "poster.jpg")
    with open(path, "rb") as source, open(target, "wb") as copy:
        copy.write(source.read())
    try:
        jellyfin.replace(show)
        ok, now = jellyfin.becomes(show, width, 40)
        record("note", "strict", "a poster.jpg beside the videos wins over the preferred poster", ok, str(now))
        pushed_path, pushed = poster("gray")
        jellyfin.push(show, pushed_path)
        jellyfin.scan()
        now = jellyfin.width(show)
        record("note", "strict", "a pushed poster survives a scan beside a poster.jpg", now == pushed, f"{now}, pushed {pushed}, file {width}")
    finally:
        os.remove(target)


def preferred_off(name, jellyfin, series):
    """Shokofin's own image settings for one kind, which start with Use preferred off."""
    images = call("GET", f"{JELLYFIN}/Plugins/{SHOKOFIN_ID}/Configuration", jellyfin.auth)["Image"]
    kind = "AnidbAnime" if name == "anidb" else "ShokoSeries"
    record("note", name, f"Use preferred is on by default, and off in {kind}", images["Default"]["UsePreferred"] and not images[kind]["UsePreferred"])
    show = next(s for s in jellyfin.layout() if s["ProviderIds"].get("Shoko Series") == str(series[990001]))
    # Several uploads are on the series by now: prefer the one Shoko lists last, so list order can't pass for it.
    listed = call("GET", f"{SHOKO}/api/v3/Series/{series[990001]}/Images", S)["Posters"]
    call("PUT", f"{SHOKO}/api/v3/Series/{series[990001]}/Images/Primary/Default", S, {"ID": listed[-1]["UID"]})
    images[kind]["Enabled"] = True
    jellyfin.configure(Image=images)
    wait_idle()
    jellyfin.replace(show)
    time.sleep(25)
    off = jellyfin.width(show)
    images[kind]["UsePreferred"] = True
    jellyfin.configure(Image=images)
    wait_idle()
    jellyfin.replace(show)
    time.sleep(25)
    on = jellyfin.width(show)
    record("note", name, "turning Use preferred off changes the picture", off != on, f"off {off}, on {on}")


def summary():
    lines = ["## Artwork through Shokofin", "", "| Structure | Check | Kind | Result | Detail |", "| --- | --- | --- | --- | --- |"]
    for kind, structure, message, ok, detail in results:
        outcome = ("pass" if ok else "**FAIL**") if kind == "gate" else ("yes" if ok else "no")
        lines.append(f"| {structure} | {message} | {kind} | {outcome} | {detail} |")
    target = os.environ.get("GITHUB_STEP_SUMMARY")
    if target:
        with open(target, "a", encoding="utf-8") as handle:
            handle.write("\n".join(lines) + "\n")


def main():
    os.makedirs(WORK, exist_ok=True)
    series, episodes = fill_library()
    print(f"     Shoko series {series}")
    for name in chosen:
        try:
            check(name, series, episodes)
        except Exception as error:  # noqa: BLE001 - one structure failing must not hide the others
            record("gate", name, "ran to the end", False, f"{type(error).__name__}: {error}")
            logs = subprocess.run(["docker", "logs", "--tail", "60", CONTAINER], capture_output=True, text=True)
            print(logs.stdout[-6000:] + logs.stderr[-3000:])
        finally:
            subprocess.run(["docker", "rm", "-f", CONTAINER], capture_output=True)
    summary()
    failed = [r for r in results if r[0] == "gate" and not r[3]]
    print(f"{len(results)} results, {len(failed)} gate checks failed")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
