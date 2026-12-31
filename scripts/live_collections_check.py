#!/usr/bin/env python3
"""Makes a franchise's Jellyfin collection through Sonoko on real Jellyfin, Shokofin and Shoko (docs/app-notes.md,
"Franchise collections").

    SONOKO_BIN=<sonoko binary> python3 scripts/live_collections_check.py <working folder> <live-shoko.env> <structure>

For the structure (`anidb` or `tmdb`), with shows in one library and films in another, each anime in a Shoko group of its
own: the franchise becomes one collection holding them all, while each stays a show or film; it lasts through a scan and
a full refresh; nothing in it gets locked; Jellyfin's grouping settings show one tile for it; an anime split off leaves
it; and taking the collections away leaves every show, film and file. Needs what live_artwork_check.py does.
"""

import os
import subprocess
import sys

import live_artwork_check as live
import live_artwork_page_check as page_check
from live_artwork_check import JELLYFIN, SHOKO, S, Jellyfin, call, record, request, until
from live_artwork_keep_check import alone
from live_artwork_page_check import ALL, ANIME, FILMS, SONOKO, Sonoko

SYNC = "SyncFranchiseCollections"


def check(name, sonoko, series):
    alone(series)
    if name == "tmdb":
        live.link_tmdb({aid: series[aid] for aid in (990001, 990002)})
        for eid, (title, film) in FILMS.items():
            call("POST", f"{SHOKO}/api/v3/Series/{series[eid // 1000]}/TMDB/Movie", S, {"ID": film, "EpisodeID": eid})
            until(f"Shoko to read {title}", lambda film=film: request("GET", f"{SHOKO}/api/v3/TMDB/Movie/{film}", S)[0] == 200, 180, 3)
    live.wait_idle()
    jellyfin = Jellyfin(f"collections-{name}", {"DefaultLibraryOperationMode": "VFS", "SeparateMovies": True, "CollectionGrouping": "None",
                                                "DefaultLibraryStructure": live.STRUCTURES[name]}, ALL[:2])
    jellyfin.first_scans(name)
    sonoko.artwork(jellyfin)  # Tells Sonoko of this Jellyfin.
    gate = lambda what, now, want: record("gate", name, what, now == want, f"{now}, want {want}")  # noqa: E731

    def sync(**more):
        started = call("POST", f"{SONOKO}/api/v3/command", sonoko.auth, {"name": SYNC, **more})
        ended = until(SYNC, lambda: (lambda c: c if c["status"] not in ("queued", "started") else None)(
            call("GET", f"{SONOKO}/api/v3/command/{started['id']}", sonoko.auth)), 300, 1)
        print(f"     [{name}] {SYNC}: {ended['status']}, {ended.get('message')}", flush=True)
        return ended["status"]

    user = call("GET", f"{JELLYFIN}/Users", jellyfin.auth)[0]["Id"]
    preview = lambda: call("GET", f"{SONOKO}/api/v3/jellyfin/collections", sonoko.auth)  # noqa: E731
    sets = lambda: jellyfin.items("BoxSet")  # noqa: E731
    media = lambda: {i["Id"]: i for i in jellyfin.items("Series,Movie")}  # noqa: E731
    inside = lambda one: {i["Id"] for i in call("GET", f"{JELLYFIN}/Items?userId={user}&ParentId={one['Id']}&CollapseBoxSetItems=false", jellyfin.auth)["Items"]}  # noqa: E731
    files = lambda: sorted(os.path.join(folder, f) for folder, _, names in os.walk(live.LIBRARY) for f in names)  # noqa: E731

    before, kept = media(), files()
    seasons = {i["Id"]: i["SeriesId"] for i in jellyfin.items("Season")}
    for item in before.values():
        print(f"     [{name}] {item['Type']} {item['Name']!r} {item['ProviderIds']}")
    seen = preview()
    print(f"     [{name}] preview: {seen}")
    record("gate", name, "the preview names one collection to make", len(seen["create"]) == 1 and not seen["update"] and not seen["delete"], str(seen["create"]))
    gate("looking makes none", len(sets()), 0)
    gate("nothing is made while it is off", (sync(), len(sets())), ("completed", 0))

    call("PUT", f"{SONOKO}/api/v3/settings/collections", sonoko.auth, {"enabled": True})
    gate("a sync completes", sync(), "completed")
    made = sets()
    gate("there is one collection", len(made), 1)
    one = made[0]
    title = seen["create"][0]["title"]
    gate("named after the franchise", one["Name"], title)
    record("gate", name, "it holds every show and film", inside(one) == set(before), f"{len(inside(one))} of {len(before)}")
    record("gate", name, "it has Sonoko's mark", "SonokoFranchise" in one["ProviderIds"], str(one["ProviderIds"]))
    record("gate", name, "each is still a show or film, with its own seasons",
           {i: v["Type"] for i, v in media().items()} == {i: v["Type"] for i, v in before.items()}
           and {i["Id"]: i["SeriesId"] for i in jellyfin.items("Season")} == seasons, f"{len(before)} items, {len(seasons)} seasons")
    locked = lambda: [v["Name"] for i, v in before.items() if call("GET", f"{JELLYFIN}/Items/{i}?userId={user}", jellyfin.auth).get("LockData")]  # noqa: E731
    gate("none of them is locked", locked(), [])
    poster = jellyfin.width(one)
    record("gate", name, "it has a poster", poster is not None, str(poster))

    def same(what):
        now = sets()
        ok = len(now) == 1 and now[0]["Id"] == one["Id"] and now[0]["Name"] == title and "SonokoFranchise" in now[0]["ProviderIds"]
        record("gate", name, f"{what}, it is as it was", ok and inside(one) == set(before) and jellyfin.width(one) == poster,
               str([(s["Name"], s["ProviderIds"], len(inside(s)), jellyfin.width(s)) for s in now]))

    same("after a second sync" if sync() == "completed" else "after a failed sync")
    jellyfin.scan()
    same("after a scan")
    jellyfin.replace(one)
    live.time.sleep(25)
    now = sets()
    record("gate", name, "Replace all metadata and images leaves its name, mark and contents", [s["Name"] for s in now] == [title]
           and "SonokoFranchise" in now[0]["ProviderIds"] and inside(one) == set(before), str([(s["Name"], s["ProviderIds"]) for s in now]))
    gate("still none is locked", locked(), [])
    gate("a sync brings its poster back", (sync(), jellyfin.width(one)), ("completed", poster))

    # Renamed, with its contents.
    title = "Sonoko: Renamed / Again"
    call("PUT", f"{SONOKO}/api/v3/series/{sonoko.id}", sonoko.auth, {"titleOverride": title})
    sync()
    same("after a rename")
    jellyfin.scan()
    same("and a scan after that")

    # One tile for it in the libraries.
    config = call("GET", f"{JELLYFIN}/System/Configuration", jellyfin.auth)
    call("POST", f"{JELLYFIN}/System/Configuration", jellyfin.auth, {**config, "EnableGroupingMoviesIntoCollections": True, "EnableGroupingShowsIntoCollections": True})
    for library in call("GET", f"{JELLYFIN}/Library/VirtualFolders", jellyfin.auth):
        if library["Name"] not in ("Anime", "Films"):
            continue
        kind = "Series" if library["Name"] == "Anime" else "Movie"
        shown = call("GET", f"{JELLYFIN}/Items?userId={user}&ParentId={library['ItemId']}&Recursive=true&IncludeItemTypes={kind}", jellyfin.auth)["Items"]
        record("gate", name, f"with grouping on, the {library['Name']} library shows the one collection", [i["Id"] for i in shown] == [one["Id"]],
               str([(i["Type"], i["Name"]) for i in shown]))
    seen = preview()
    record("gate", name, "Sonoko sees the settings, and still nothing to do",
           seen["setup"]["groupsMovies"] and seen["setup"]["groupsShows"] and not (seen["create"] or seen["update"] or seen["delete"]), str(seen))

    # An anime split off leaves it.
    film = {i for i, v in before.items() if v["Type"] == "Movie" and v["ProviderIds"].get("Shoko Series") == str(series[990004])}
    call("POST", f"{SONOKO}/api/v3/series/{sonoko.id}/override", sonoko.auth, {"aid": 990004, "action": {"detach": {"cuts": []}}})
    gate("a sync after a split completes", sync(), "completed")
    shows = {i for i, v in before.items() if v["Type"] == "Series"}
    now = [inside(s) for s in sets()]
    print(f"     [{name}] {[(s['Name'], len(i)) for s, i in zip(sets(), now)]}")
    record("gate", name, "the split off film is in no collection with the shows", not any(i & shows and i & film for i in now), str(len(now)))
    record("gate", name, "and is still in its library", film and film <= set(media()))

    gate("taking them away completes", sync(remove=True), "completed")
    gate("no collection is left", len(sets()), 0)
    gate("every show and film is", set(media()) == set(before), True)
    gate("and every file", files() == kept, True)
    jellyfin.scan()
    gate("also after a scan", (set(media()) == set(before), len(sets())), (True, 0))


def main():
    os.makedirs(live.WORK, exist_ok=True)
    name = sys.argv[3]
    series, _ = live.fill_library(ANIME)
    page_check.mark("shokoSeries", series[990001], lambda path: live.prefer(f"Series/{series[990001]}", "Primary", path))
    sonoko = Sonoko(series)
    try:
        check(name, sonoko, series)
    except Exception as error:  # noqa: BLE001
        record("gate", name, "ran to the end", False, f"{type(error).__name__}: {error}")
        logs = subprocess.run(["docker", "logs", "--tail", "80", live.CONTAINER], capture_output=True, text=True)
        print(logs.stdout[-6000:] + logs.stderr[-2000:])
        with open(sonoko.log, encoding="utf-8", errors="replace") as handle:
            print("".join(handle.readlines()[-20:]))
    finally:
        sonoko.process.terminate()
        subprocess.run(["docker", "rm", "-f", live.CONTAINER], capture_output=True)
    live.summary()
    failed = [r for r in live.results if r[0] == "gate" and not r[3]]
    print(f"{len(live.results)} results, {len(failed)} gate checks failed")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
