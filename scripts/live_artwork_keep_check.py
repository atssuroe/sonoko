#!/usr/bin/env python3
"""Gives items pictures of their own through Sonoko on real Jellyfin, Shokofin and Shoko, and has it keep them there
(docs/artwork.md, phase 3).

    SONOKO_BIN=<sonoko binary> python3 scripts/live_artwork_keep_check.py <working folder> <live-shoko.env> <set>

`groups`: a show's poster, different from its first season's, through a regrouping Sonoko makes itself. `anidb` and
`tmdb`: shows, seasons, films and a collection. `strict`: a library on the real folders with a poster.jpg in the way.
Pictures are told apart by their width, as in live_artwork_check.py, whose needs this has too.
"""

import os
import shutil
import subprocess
import sys
import time
import urllib.parse

import live_artwork_check as live
import live_artwork_page_check as page_check
from live_artwork_check import S, SHOKO, Jellyfin, Stop, call, group_of, poster, record, request, until, wait_idle
from live_artwork_page_check import ALL, ANIME, SHOWS, SONOKO, Sonoko, mark
from live_artwork_pick_check import Chooser


class Keeper(Chooser):
    def own(self, item, path, slot="primary"):
        """Uploads a picture for an item alone."""
        return self.upload(item, slot, path, own="true")

    def share(self, item, slot="primary"):
        query = urllib.parse.urlencode({"itemId": item["id"], "slot": slot})
        return call("DELETE", f"{SONOKO}/api/v3/series/{self.sonoko.id}/artwork/choice?{query}", self.sonoko.auth)

    def command(self, name, **more):
        started = call("POST", f"{SONOKO}/api/v3/command", self.sonoko.auth, {"name": name, **more})

        def done():
            now = call("GET", f"{SONOKO}/api/v3/command/{started['id']}", self.sonoko.auth)
            return now if now["status"] not in ("queued", "started") else None

        ended = until(name, done, 300, 1)
        print(f"     [{self.name}] {name}: {ended['status']}, {ended.get('message')}", flush=True)
        if ended["status"] != "completed":
            raise Stop(f"{name} {ended['status']}")
        return ended.get("message") or ""

    def reread(self):
        self.page = self.sonoko.artwork(self.jellyfin)
        return self.page

    def health(self):
        return [h["message"] for h in call("GET", f"{SONOKO}/api/v3/health", self.sonoko.auth) if h["source"] == "Artwork"]

    def gate(self, message, now, want):
        record("gate", self.name, message, now == want, f"{now}, want {want}")


def show_of(at, aid, library="Anime"):
    return next(s for s in at.page["shows"] if s["library"] == library and s["place"]["main"] == f"anidb:{aid}")


def alone(series):
    for aid in series:
        if aid != 990001 and group_of(series[aid]) == group_of(series[990001]):
            page_check.regroup({f"Alone {aid}": (None, [series[aid]])})


def groups(name, sonoko, series, posters):
    alone(series)
    jellyfin = Jellyfin(f"keep-{name}", {"DefaultLibraryOperationMode": "VFS", "SeparateMovies": True,
                                         "DefaultLibraryStructure": live.STRUCTURES["groups"]}, ALL)
    jellyfin.first_scans(name)
    at = Keeper(name, sonoko, jellyfin)
    show = show_of(at, 990001)
    path, sequel_width = poster("pink")
    at.own(show_of(at, 990002), path)
    record("gate", name, "each anime starts as a show of its own", len(show["seasons"]) == 1, str(len(show["seasons"])))
    path, width = poster("white")
    made = at.own(show, path)
    twin = show_of(at, 990001, "Anime again")
    at.gate("the show's own poster is on it in both libraries", at.widths([show["id"], twin["id"]], "primary"), [width] * 2)
    at.gate("and not on its season", at.widths([show["seasons"][0]["id"]], "primary"), [posters[990001]])
    record("gate", name, "nothing failed", not made["failed"], str(made["failed"]))

    # Sonoko regroups Shoko after its franchise.
    call("PUT", f"{SONOKO}/api/v3/settings/groups", sonoko.auth, {"groupSync": "franchises"})
    at.command("SyncShokoGroups")
    record("gate", name, "Sonoko's group sync put the anime in one group", len({group_of(series[aid]) for aid in series}) == 1)
    wait_idle()

    def regrouped():
        jellyfin.scan()
        return any(len([s for s in show["seasons"] if s["number"]]) >= 2 for show in at.reread()["shows"])

    until("Jellyfin to follow the regrouping", regrouped, 600, 30)
    now = next(s for s in at.page["shows"] if s["library"] == "Anime")
    print(f"     [{name}] show {show['id']} is now {now['id']}, about {now['place']}, own {now['own']}")
    before = at.widths([now["id"]], "primary")
    record("note", name, "Jellyfin still had the own poster after the regrouping", before == [width], str(before))
    at.command("CheckArtwork")
    at.reread()
    now = next(s for s in at.page["shows"] if s["library"] == "Anime")
    seasons = {s["aid"]: s for s in now["seasons"] if s["number"]}
    at.gate("GATE: after the regrouping the show has its own poster", at.widths([now["id"]], "primary"), [width])
    at.reread()
    at.gate("season 1 has the shared one", at.widths([seasons[990001]["id"]], "primary"), [posters[990001]])
    at.gate("season 2 has its own anime's", at.widths([seasons[990002]["id"]], "primary"), [posters[990002]])
    at.gate("the page marks it", now["own"].get("primary", {}).get("state"), "kept")

    record("gate", name, "a poster chosen for the sequel's own show isn't on this one", sequel_width not in at.widths([now["id"]], "primary"))

    # The other anime leads the group now: the show is made anew, about that one.
    group = group_of(series[990001])
    call("PUT", f"{SONOKO}/api/v3/settings/groups", sonoko.auth, {"groupSync": "off"})
    call("PUT", f"{SHOKO}/api/v3/Group/{group}", S, {"PreferredSeriesID": series[990002]})
    wait_idle()

    def led():
        jellyfin.scan()
        return any(s["place"]["main"] == "anidb:990002" for s in at.reread()["shows"])

    until("Jellyfin to show the other anime leading", led, 600, 30)
    old, now = now, next(s for s in at.page["shows"] if s["library"] == "Anime")
    print(f"     [{name}] show {old['id']} is now {now['id']}, about {now['place']}")
    record("gate", name, "Jellyfin made a new show", now["id"] != old["id"])
    # The sequel leads a show again, so the poster kept for it is found by it; ended, the show's own is next.
    at.command("CheckArtwork")
    at.gate("the poster kept for the anime now leading is on it", at.widths([now["id"]], "primary"), [sequel_width])
    at.reread()
    at.share(show_of(at, 990002))
    at.command("CheckArtwork")
    at.gate("without that, the show keeps the poster chosen before the change", at.widths([now["id"]], "primary"), [width])
    call("PUT", f"{SHOKO}/api/v3/Group/{group}", S, {"PreferredSeriesID": series[990001]})
    wait_idle()

    def led_back():
        jellyfin.scan()
        return any(s["place"]["main"] == "anidb:990001" for s in at.reread()["shows"])

    until("Jellyfin to show the first anime leading again", led_back, 600, 30)
    now = next(s for s in at.page["shows"] if s["library"] == "Anime")
    before = at.widths([now["id"]], "primary")
    record("note", name, "the show made anew has lost the poster", before != [width], str(before))
    at.command("CheckArtwork")
    at.gate("GATE: the check puts it on the show made anew", at.widths([now["id"]], "primary"), [width])
    now = show_of(at, 990001)

    # Lost to "Replace existing images", and back without anyone asking: after a scan, by the scheduled check.
    at.refresh([now["id"]])
    at.gate("Replace existing images takes it away", at.widths([now["id"]], "primary"), [posters[990001]])
    jellyfin.scan()
    began = time.time()
    back = jellyfin.becomes({"Id": now["id"]}, width, 420)
    record("gate", name, "the scheduled check puts it back after a scan", back[0], f"{back[1]} after {time.time() - began:.0f} s")
    at.refresh([now["id"]])
    at.command("CheckArtwork")
    at.gate("lost twice in a day, it is left", at.widths([now["id"]], "primary"), [posters[990001]])
    record("gate", name, "and System > Status says so", any("twice within a day" in m for m in at.health()), str(at.health()))

    path, width = poster("gray")
    at.own(now, path)
    at.gate("choosing again puts it on at once", at.widths([now["id"]], "primary"), [width])
    at.command("CheckArtwork")
    at.gate("and clears the warning", at.health(), [])
    at.share(now)
    at.gate("going back to the shared picture shows it", at.widths([now["id"]], "primary"), [posters[990001]])
    at.refresh([now["id"]])
    at.command("CheckArtwork")
    at.gate("and it stays", at.widths([now["id"]], "primary"), [posters[990001]])


def link_films(series):
    for eid, (_, film) in page_check.FILMS.items():
        call("POST", f"{SHOKO}/api/v3/Series/{series[eid // 1000]}/TMDB/Movie", S, {"ID": film, "EpisodeID": eid})
        until("Shoko to read the film", lambda film=film: request("GET", f"{SHOKO}/api/v3/TMDB/Movie/{film}", S)[0] == 200, 180, 3)
        mark("tmdbMovie", film, lambda path, film=film: live.prefer_tmdb("Movie", film, path))


def kinds(name, sonoko, series, posters):
    if name == "tmdb":
        show, seasons = live.link_tmdb({aid: series[aid] for aid in (990001, 990002)})
        link_films(series)
        mark("tmdbShow", show, lambda path: live.prefer_tmdb("Series", show, path))
        for number in (1, 2):
            mark("tmdbSeason", seasons[number], lambda path, number=number: live.prefer_tmdb("Season", seasons[number], path))
    else:
        alone(series)
    jellyfin = Jellyfin(f"keep-{name}", {"DefaultLibraryOperationMode": "VFS", "SeparateMovies": True, "CollectionGrouping": "Movies",
                                         "DefaultLibraryStructure": live.STRUCTURES[name]}, ALL[:2])
    jellyfin.first_scans(name)
    at = Keeper(name, sonoko, jellyfin)
    until("the shows and films to have posters", lambda: all(
        r["images"].get("primary") for r in page_check.rows(at.reread()) if r["kind"] != "collection" and r["number"] != 0), 120, 5)
    everything = {r["id"]: at.widths([r["id"]], "primary")[0] for r in page_check.rows(at.page)}
    show = show_of(at, 990001)
    films = [m for m in at.page["movies"] if name == "tmdb" or m["about"] == 990005]
    chosen = [show, next(s for s in show["seasons"] if s["number"] == 1), films[0], *at.page["collections"][:1]]
    bare = [r["name"] for r in page_check.rows(at.page) if not r["images"].get("primary")]
    print(f"     [{name}] without a poster of any kind: {bare}")
    if name == "anidb":
        record("gate", name, "both films of one series share its pictures", len(films) == 2 and films[1]["id"] in films[0]["sharedWith"])
        record("gate", name, "there is a collection", len(at.page["collections"]) >= 1)
    want = dict(everything)
    for item, colour in zip(chosen, ("white", "gray", "brown", "navy")):
        print(f"     [{name}] {item['kind']} {item['name']!r}: {item['place']}, shares with {len(item['sharedWith'])}")
        path, want[item["id"]] = poster(colour)
        at.own(item, path)
    look = lambda: {i: at.widths([i], "primary")[0] for i in everything}  # noqa: E731
    differ = lambda: [(i, w, want[i]) for i, w in look().items() if w != want[i]]  # noqa: E731
    at.gate(f"{len(chosen)} items have their own posters, and nothing else changed", differ(), [])
    jellyfin.scan()
    at.command("CheckArtwork")
    at.gate("the same after a scan and a check", differ(), [])
    at.refresh([item["id"] for item in chosen])
    lost = differ()
    record("note", name, "Replace existing images took them all away", len(lost) == len(chosen), str(len(lost)))
    jellyfin.scan()
    at.command("CheckArtwork")
    at.gate("a check puts them all back", differ(), [])
    for item in chosen:
        at.share(item)
    want.update(everything)
    at.gate("and each goes back to the shared picture", differ(), [])


def strict(name, sonoko, series, posters):
    alone(series)
    folder = os.path.join(live.LIBRARY, "Sonoko Shiken 990001")
    beside, beside_width = poster("black")
    shutil.copy(beside, os.path.join(folder, "poster.jpg"))
    jellyfin = Jellyfin(f"keep-{name}", {"DefaultLibraryOperationMode": "Strict", "DefaultLibraryStructure": live.STRUCTURES["anidb"]}, SHOWS)
    jellyfin.first_scans(name)
    at = Keeper(name, sonoko, jellyfin)
    show = show_of(at, 990001)
    at.gate("Jellyfin shows the file beside the videos", at.widths([show["id"]], "primary"), [beside_width])
    at.gate("the page names it", (show["inTheWay"] or {}).get("primary"), os.path.join(folder, "poster.jpg"))
    path, width = poster("white")
    at.own(show, path)
    jellyfin.scan()
    now = at.widths([show["id"]], "primary")
    record("note", name, "the own poster is lost at the next scan", now == [beside_width], str(now))
    at.command("CheckArtwork")
    record("gate", name, "System > Status names the file", any("poster.jpg is in the way" in m for m in at.health()), str(at.health()))

    # What it advises: let Jellyfin save beside the videos.
    library = call("GET", f"{live.JELLYFIN}/Library/VirtualFolders", jellyfin.auth)[0]
    options = {**library["LibraryOptions"], "SaveLocalMetadata": True}
    call("POST", f"{live.JELLYFIN}/Library/VirtualFolders/LibraryOptions", jellyfin.auth, {"Id": library["ItemId"], "LibraryOptions": options})
    at.command("CheckArtwork")
    at.gate("with Save artwork into media folders on, the check puts it back", at.widths([show["id"]], "primary"), [width])
    at.gate("and the warning goes", at.health(), [])
    print(f"     [{name}] files now: {sorted(os.listdir(folder))}")
    jellyfin.scan()
    at.gate("and it stays after a scan", at.widths([show["id"]], "primary"), [width])
    at.refresh([show["id"]])
    now = at.widths([show["id"]], "primary")
    record("note", name, "and after Replace existing images", now == [width], str(now))


def main():
    os.makedirs(live.WORK, exist_ok=True)
    name = sys.argv[3]
    series, _ = live.fill_library(ANIME)
    posters = {}
    for aid, _ in ANIME:
        mark("shokoSeries", series[aid], lambda path, aid=aid: live.prefer(f"Series/{series[aid]}", "Primary", path))
        posters[aid] = max(page_check.widths)
    sonoko = Sonoko(series)
    try:
        {"groups": groups, "anidb": kinds, "tmdb": kinds, "strict": strict}[name](name, sonoko, series, posters)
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
