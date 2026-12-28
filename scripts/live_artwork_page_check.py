#!/usr/bin/env python3
"""Checks what Sonoko's Artwork page says against real Jellyfin, Shokofin and Shoko (docs/artwork.md, phase 1).

    SONOKO_BIN=<sonoko binary> python3 scripts/live_artwork_page_check.py <working folder> <live-shoko.env> <set>

Every Shoko and TMDB entry of a made-up franchise (two seasons, a film, a film in two parts) gets a preferred poster
whose width no other has. The width Jellyfin reports for an item then tells which entry its picture really came from,
whatever Sonoko thinks. For each Shokofin setup, every item must be on the page, with that entry, and marked as sharing
it with exactly the items showing the same picture.

A set is a list of setups that can use one Shoko: `anidb`, `groups` or `tmdb`. Needs what live_artwork_check.py does;
`tmdb` also reads one real show and three real films from TMDB, through Shoko.
"""

import os
import re
import subprocess
import sys
import time

import live_artwork_check as live
from live_artwork_check import S, SHOKO, Jellyfin, Stop, call, group_of, poster, prefer, prefer_tmdb, record, request, until

SONOKO = "http://127.0.0.1:18996"
ANIME = ((990001, 3), (990002, 2), (990004, 2), (990005, 2))  # and how many files; 990004's second is a special
FILMS = {990004001: ("12 Angry Men", 389), 990005001: ("Paddington", 116149), 990005002: ("Paddington 2", 346648)}
SHOWS = (("Anime", "tvshows"),)
ALL = (("Anime", "tvshows"), ("Films", "movies"), ("Anime again", "tvshows"))

widths = {}  # the width of each entry's poster → the entry, as the page writes it


def mark(kind, entry_id, put):
    path, width = poster(("red", "green", "blue", "orange", "purple", "yellow")[len(widths) % 6])
    put(path)
    widths[width] = (kind, str(entry_id))


class Sonoko:
    def __init__(self, series):
        folder = os.path.join(live.WORK, "sonoko")
        os.makedirs(folder, exist_ok=True)
        environment = {**os.environ, "SONOKO_CONFIG_DIR": folder, "SONOKO_PORT": SONOKO.rsplit(":", 1)[1],
                       "SONOKO_SHOKO_URL": SHOKO, "SONOKO_SHOKO_API_KEY": S["apikey"]}
        self.log = os.path.join(folder, "sonoko.log")
        self.process = subprocess.Popen([os.environ["SONOKO_BIN"]], env=environment, stdout=open(self.log, "w"), stderr=subprocess.STDOUT)
        config = os.path.join(folder, "config.yaml")
        until("Sonoko's config", lambda: os.path.exists(config))
        self.auth = {"X-Api-Key": until("the API key", lambda: next(
            (line.split(":", 1)[1].strip() for line in open(config, encoding="utf-8") if line.startswith("api_key:")), None))}

        def franchise():
            try:
                listed = call("GET", f"{SONOKO}/api/v3/series", self.auth)
            except OSError:
                return None
            return next((s for s in listed if {e["aid"] for e in s["seasons"]} >= set(series)), None)

        self.id = until("one franchise with the films in it", franchise)["id"]

    def artwork(self, jellyfin):
        key = jellyfin.auth["Authorization"].split('"')[1]
        call("PUT", f"{SONOKO}/api/v3/settings/jellyfin", self.auth, {"url": live.JELLYFIN, "apiKey": key})
        return call("GET", f"{SONOKO}/api/v3/series/{self.id}/artwork", self.auth)


def rows(page):
    """Every item on the page."""
    for show in page["shows"]:
        yield show
        yield from show["seasons"]
    yield from page["movies"]
    yield from page["collections"]


def compare(name, sonoko, jellyfin, least):
    """Holds the page against Jellyfin. `least`: how many of each kind there must be, so an empty library can't pass."""
    expected = {i["Id"] for i in jellyfin.items("Series,Season,Movie,BoxSet")
                if i["Type"] == "Season" or any(key.startswith("Shoko") for key in i["ProviderIds"])}

    def look():
        page = sonoko.artwork(jellyfin)
        found = {row["id"]: (row, widths.get(jellyfin.width({"Id": row["id"]}))) for row in rows(page)}
        wrong = [i for i, (row, real) in found.items() if (row["entry"]["kind"], str(row["entry"]["id"])) != real] if all(
            row["entry"] for row, _ in found.values()) else list(found)
        return page, found, wrong

    deadline = time.time() + 90  # Collections get their pictures a little after the scan.
    page, found, wrong = look()
    while wrong and time.time() < deadline:
        time.sleep(5)
        page, found, wrong = look()

    kinds = {}
    for row, _ in found.values():
        kinds[row["kind"]] = kinds.get(row["kind"], 0) + 1
    print(f"     [{name}] {page['structure']}: {kinds}, warnings {page['warnings']}")
    for item_id, (row, real) in found.items():
        said = tuple(row["entry"].values()) if row["entry"] else None
        print(f"     [{name}]   {row['kind']} {row['number'] if row['number'] is not None else ''} {row['name']!r}: page {said}, Jellyfin {real}"
              f"{'   <-- differs' if item_id in wrong else ''}")
    record("gate", name, "the setup built what it should", all(kinds.get(k, 0) >= n for k, n in least.items()), f"{kinds}, want {least}")
    record("gate", name, "every item Shokofin made is on the page", set(found) == expected, f"{len(found)} of {len(expected)}")
    record("gate", name, "every picture comes from the entry the page names", found and not wrong, f"{len(found) - len(wrong)} of {len(found)}")
    same = {i: {j for j, (_, other) in found.items() if j != i and other == real} for i, (_, real) in found.items()}
    unlike = [i for i, (row, _) in found.items() if set(row["sharedWith"]) != same[i]]
    shared = sum(1 for others in same.values() if others)
    record("gate", name, "it marks exactly the items showing the same picture", not unlike, f"{shared} share, {len(unlike)} wrong")
    record("gate", name, "every anime is found in Jellyfin", all(a["inJellyfin"] for a in page["anime"] if a["shokoSeriesId"]), str(
        [a["title"] for a in page["anime"] if not a["inJellyfin"]]))
    return page


def setup(name, sonoko, settings, least, libraries=SHOWS, after=None):
    """One Shokofin setup on a fresh Jellyfin."""
    try:
        jellyfin = Jellyfin("page-" + re.sub(r"\W+", "-", name), {"DefaultLibraryOperationMode": "VFS", **settings}, libraries)
        jellyfin.first_scans(name)
        page = compare(name, sonoko, jellyfin, least)
        if after:
            after(name, jellyfin, page)
    except Exception as error:  # noqa: BLE001 - one setup failing must not hide the others
        record("gate", name, "ran to the end", False, f"{type(error).__name__}: {error}")
        logs = subprocess.run(["docker", "logs", "--tail", "80", live.CONTAINER], capture_output=True, text=True)
        print(logs.stdout[-8000:] + logs.stderr[-2000:])
        with open(sonoko.log, encoding="utf-8", errors="replace") as handle:
            print("".join(handle.readlines()[-20:]))
    finally:
        subprocess.run(["docker", "rm", "-f", live.CONTAINER], capture_output=True)


def tag(series_id, name):
    """Puts a Shokofin tag (a per-series setting) on a Shoko series."""
    made = call("POST", f"{SHOKO}/api/v3/Tag/User", S, {"Name": f"Shokofin/{name}"})
    call("POST", f"{SHOKO}/api/v3/Series/{series_id}/Tags/User", S, {"IDs": [made["ID"]]})


def regroup(groups):
    """Puts series into groups: `{name: (parent's name, [series IDs])}`, parents first. Answers the groups' IDs."""
    made = {}
    for name, (parent, series) in groups.items():
        body = {"SeriesIDs": series, "Name": name, "HasCustomName": True}
        if parent:
            body["ParentGroupID"] = made[parent]
        made[name] = call("POST", f"{SHOKO}/api/v3/Group", S, body)["IDs"]["ID"]
    return made


def anidb(sonoko, series, episodes):
    structure = {"DefaultLibraryStructure": "AniDB_Anime"}
    for aid in series:
        if aid != 990001 and group_of(series[aid]) == group_of(series[990001]):
            regroup({f"Alone {aid}": (None, [series[aid]])})
    setup("anidb: films as shows", sonoko, structure, {"show": 4, "season": 5})
    setup("anidb: film library, collections by series", sonoko,
          {**structure, "SeparateMovies": True, "CollectionGrouping": "Movies"}, {"show": 2, "movie": 3, "collection": 1}, ALL[:2])
    setup("anidb: strict", sonoko, {**structure, "DefaultLibraryOperationMode": "Strict"}, {"show": 2})
    setup("anidb: lax", sonoko, {**structure, "DefaultLibraryOperationMode": "Lax"}, {"show": 2})


def groups(sonoko, series, episodes):
    structure = {"DefaultLibraryStructure": "Shoko_Groups"}
    one, two, film, parts = (series[aid] for aid, _ in ANIME)
    # Nested: the shows' group and the two-parter's are inside the one holding the film.
    made = regroup({"Sonoko nested": (None, [film]), "Sonoko shows": ("Sonoko nested", [one, two]), "Sonoko parts": ("Sonoko nested", [parts])})
    for group in made.values():
        mark("shokoGroup", group, lambda path, group=group: prefer(f"Group/{group}", "Primary", path))
    setup("groups: nested, three libraries, shared collections", sonoko,
          {**structure, "SeparateMovies": True, "CollectionGrouping": "Shared", "CollectionMinSizeOfTwo": False},
          {"show": 2, "season": 4, "movie": 3, "collection": 1}, ALL)

    def ignored(name, jellyfin, page):
        images = call("GET", f"{live.JELLYFIN}/Plugins/{live.SHOKOFIN_ID}/Configuration", jellyfin.auth)["Image"]
        images["ShokoSeason"]["Enabled"] = True
        jellyfin.configure(Image=images)
        page = sonoko.artwork(jellyfin)
        show = next(s for s in page["shows"] if len(s["seasons"]) > 1)
        record("gate", name, "with Use preferred off for seasons, it says so of the seasons only",
               show["preferred"] == "on" and {s["preferred"] for s in show["seasons"]} == {"off"}, str([show["preferred"]] + [s["preferred"] for s in show["seasons"]]))
        record("gate", name, "and warns, naming the setting", {"kind": "preferredOff", "detail": ["ShokoSeason"]} in page["warnings"], str(page["warnings"]))

    # Everything in one group: the films become seasons.
    regroup({"Sonoko all": (None, [one, two, film, parts])})
    setup("groups: films as seasons", sonoko, structure, {"show": 1, "season": 5}, after=ignored)

    def merged(name, jellyfin, page):
        seasons = [s for show in page["shows"] for s in show["seasons"] if set(s["anime"]) >= {990001, 990002}]
        record("gate", name, "it says which anime are merged into the season", len(seasons) == 1 and seasons[0]["aid"] == 990001, str(
            [(s["number"], s["aid"], s["anime"]) for show in page["shows"] for s in show["seasons"]]))

    tag(one, "Merge/Group/A/Target")
    tag(two, "Merge/Group/A/Source")
    setup("groups: two anime merged", sonoko, {**structure, "SeasonMerging_Enabled": True}, {"show": 1, "season": 4}, after=merged)


def tmdb(sonoko, series, episodes):
    structure = {"DefaultLibraryStructure": "TMDB_SeriesAndMovies"}
    show, seasons = live.link_tmdb({aid: series[aid] for aid in (990001, 990002)})
    mark("tmdbShow", show, lambda path: prefer_tmdb("Series", show, path))
    for number in (1, 2):
        mark("tmdbSeason", seasons[number], lambda path, number=number: prefer_tmdb("Season", seasons[number], path))
    collections = set()
    for eid, (title, film) in FILMS.items():
        call("POST", f"{SHOKO}/api/v3/Series/{series[eid // 1000]}/TMDB/Movie", S, {"ID": film, "EpisodeID": eid})

        def ready(film=film):
            status, raw = request("GET", f"{SHOKO}/api/v3/TMDB/Movie/{film}", S)
            return live.json.loads(raw) if status == 200 else None

        read = until(f"Shoko to read {title}", ready, 180, 3)
        if read["Title"] != title:
            raise Stop(f"TMDB film {film} is {read['Title']}, not {title}")
        mark("tmdbMovie", film, lambda path, film=film: prefer_tmdb("Movie", film, path))
        # Linked, the film's own episode has TMDB's posters, so Shokofin reads the episode's.
        mark("shokoEpisode", episodes[eid], lambda path, eid=eid: prefer(f"Episode/{episodes[eid]}", "Primary", path))
        collections.add(read.get("CollectionID"))
    for collection in filter(None, collections):
        mark("tmdbCollection", collection, lambda path, collection=collection: prefer_tmdb("Collection", collection, path))
    setup("tmdb: films as shows", sonoko, structure, {"show": 3, "season": 4})
    setup("tmdb: film library, collections by series", sonoko,
          {**structure, "SeparateMovies": True, "CollectionGrouping": "Movies"}, {"show": 1, "movie": 3, "collection": 1}, ALL[:2])
    setup("tmdb: Shoko's pictures for shows, shared collections", sonoko,
          {**structure, "TmdbStructureUseShokoMetadata": True, "SeparateMovies": True, "CollectionGrouping": "Shared", "CollectionMinSizeOfTwo": False},
          {"show": 1, "movie": 3, "collection": 1}, ALL[:2])
    # One library mixing structures: the second season's anime alone follows TMDB.
    tag(series[990002], "Structure/TMDB")
    setup("mixed: one anime in the TMDB structure", sonoko, {"DefaultLibraryStructure": "Shoko_Groups", "SeparateMovies": True},
          {"show": 2, "movie": 3}, ALL[:2])


def main():
    os.makedirs(live.WORK, exist_ok=True)
    chosen = {"anidb": anidb, "groups": groups, "tmdb": tmdb}[sys.argv[3]]
    series, episodes = live.fill_library(ANIME)
    for aid, _ in ANIME:
        mark("shokoSeries", series[aid], lambda path, aid=aid: prefer(f"Series/{series[aid]}", "Primary", path))
    # Part 1 has a poster of its own; part 2 takes its series'.
    if sys.argv[3] != "tmdb":
        part = episodes[990005001]
        mark("shokoEpisode", part, lambda path: prefer(f"Episode/{part}", "Primary", path))
    sonoko = Sonoko(series)
    try:
        chosen(sonoko, series, episodes)
    except Exception as error:  # noqa: BLE001
        record("gate", sys.argv[3], "ran to the end", False, f"{type(error).__name__}: {error}")
    finally:
        sonoko.process.terminate()
    live.summary()
    failed = [r for r in live.results if r[0] == "gate" and not r[3]]
    print(f"{len(live.results)} results, {len(failed)} gate checks failed")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
