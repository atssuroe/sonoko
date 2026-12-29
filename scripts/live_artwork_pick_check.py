#!/usr/bin/env python3
"""Chooses pictures through Sonoko on real Jellyfin, Shokofin and Shoko, and undoes it (docs/artwork.md, phase 2).

    SONOKO_BIN=<sonoko binary> python3 scripts/live_artwork_pick_check.py <working folder> <live-shoko.env> <structure>

For the structure (`anidb`, `groups` or `tmdb`), with one anime in two libraries and the films in a third: a picture
chosen in Sonoko must show at once on everything that shares it, stay after a scan and after "Replace existing images",
and undoing it must bring back what was there, which must stay through another replace. Pictures are told apart by their
width, as in live_artwork_check.py, whose needs this has too.
"""

import json
import os
import subprocess
import sys
import urllib.parse
import uuid

import live_artwork_check as live
import live_artwork_page_check as page_check
from live_artwork_check import S, SHOKO, Jellyfin, call, multipart, picture, poster, record, request, wait_idle
from live_artwork_page_check import ALL, ANIME, SONOKO, Sonoko, mark, rows

KINDS = {"primary": "Primary", "backdrop": "Backdrop", "logo": "Logo"}
_wide = [1300]


def wide(colour):
    """A backdrop (or logo) no other picture shares its width with."""
    _wide[0] += 2
    return picture(colour, _wide[0], 720), _wide[0]


class Chooser:
    def __init__(self, name, sonoko, jellyfin):
        self.name, self.sonoko, self.jellyfin = name, sonoko, jellyfin
        self.page = sonoko.artwork(jellyfin)

    def rows(self, kind, **wanted):
        return [r for r in rows(self.page) if r["kind"] == kind and all(r[k] == v for k, v in wanted.items())]

    def upload(self, item, slot, path, **more):
        boundary = uuid.uuid4().hex
        head = f'--{boundary}\r\nContent-Disposition: form-data; name="file"; filename="a.jpg"\r\nContent-Type: image/jpeg\r\n\r\n'
        data = head.encode() + open(path, "rb").read() + f"\r\n--{boundary}--\r\n".encode()
        query = urllib.parse.urlencode({"itemId": item["id"], "slot": slot, **more})
        headers = {"content-type": f"multipart/form-data; boundary={boundary}", **self.sonoko.auth}
        return call("POST", f"{SONOKO}/api/v3/series/{self.sonoko.id}/artwork/upload?{query}", headers, data=data)

    def choose(self, item, slot, uid):
        body = {"itemId": item["id"], "slot": slot, "uid": uid}
        return call("PUT", f"{SONOKO}/api/v3/series/{self.sonoko.id}/artwork/choice", self.sonoko.auth, body)

    def undo(self, result):
        return call("POST", f"{SONOKO}/api/v3/artwork/changes/{result['changes'][0]['id']}/undo", self.sonoko.auth)

    def widths(self, items, slot):
        return [self.jellyfin.width({"Id": i}, KINDS[slot]) for i in items]

    def refresh(self, items):
        """Replace all metadata and images, once Shokofin has forgotten Shoko's earlier answers."""
        wait_idle()
        for item in items:
            self.jellyfin.replace({"Id": item})
        live.time.sleep(25)

    def full(self, what, item, slot, path, width, sure_before=True):
        """The whole life of a choice: made, scanned over, refreshed over, undone, refreshed over again."""
        # Those whose library keeps this kind: by default no season keeps a backdrop.
        slots = {r["id"]: r["slots"] for r in rows(self.page)}
        items = [i for i in (item["id"], *item["sharedWith"]) if slot in slots[i]]
        before = self.widths(items, slot)
        made = self.upload(item, slot, path)
        now = self.widths(items, slot)
        gate = lambda message, ok, detail: record("gate", self.name, f"{what}: {message}", ok, detail)  # noqa: E731
        gate(f"shows at once on all {len(items)} that share it", now == [width] * len(items) and not made["failed"], f"{now}, want {width}")
        self.jellyfin.scan()
        now = self.widths(items, slot)
        gate("stays after a scan", now == [width] * len(items), str(now))
        self.refresh(items)
        now = self.widths(items, slot)
        gate("stays after Replace existing images", now == [width] * len(items), str(now))
        undone = self.undo(made)
        now = self.widths(items, slot)
        gate("undo brings back what was there", now == before and not undone["failed"], f"{now}, was {before}")
        self.refresh(items)
        now = self.widths(items, slot)
        record("gate" if sure_before else "note", self.name, f"{what}: and that stays after Replace existing images", now == before,
               f"{now}, was {before}")


def life(name, sonoko, settings, series, unpreferred):
    jellyfin = Jellyfin(f"pick-{name}", {"DefaultLibraryOperationMode": "VFS", "SeparateMovies": True, **settings}, ALL)
    jellyfin.first_scans(name)
    at = Chooser(name, sonoko, jellyfin)
    season = next(s for s in at.rows("season") if s["library"] == "Anime" and s["number"] == (2 if name != "anidb" else 1)
                  and (name == "tmdb" or s["aid"] == 990002))
    show = next(s for s in at.page["shows"] if s["library"] == "Anime")
    print(f"     [{name}] season {season['entry']} shared {len(season['sharedWith'])}, show {show['entry']} shared {len(show['sharedWith'])}")
    record("gate", name, "the season is in both libraries", len(season["sharedWith"]) >= 1)
    if name != "tmdb":
        now = at.widths([season["id"]], "primary")
        record("note", name, "with nothing preferred, the season shows the one poster it has", now == [unpreferred], str(now))

    # A season with no preferred image before: undo must leave no trace of the upload.
    at.full("a season's poster", season, "primary", *poster("white"))
    # A show, whose entry had a preferred poster.
    at.full("a show's poster", show, "primary", *poster("gray"))
    # Kinds that had none.
    at.full("a show's backdrop", show, "backdrop", *wide("teal"))
    at.full("a show's logo", show, "logo", *wide("pink"))
    film = at.rows("movie")[0]
    at.full(f"a film's poster ({film['entry']['kind']})", film, "primary", *poster("brown"))

    # Picking one Shoko already has, over another choice, and undoing both.
    items = [show["id"], *show["sharedWith"]]
    before = at.widths(items, "primary")
    first = at.upload(show, "primary", poster("navy")[0])
    first_width = at.widths(items, "primary")[0]
    query = urllib.parse.urlencode({"itemId": show["id"], "slot": "primary"})
    offered = call("GET", f"{SONOKO}/api/v3/series/{sonoko.id}/artwork/candidates?{query}", sonoko.auth)
    record("gate", name, "the choices list the preferred one first", len(offered) >= 2 and offered[0]["preferred"], f"{len(offered)} offered")
    # An image in Shoko and on the entry, but not preferred: the poster undo put back is one.
    other = next(o for o in offered if not o["preferred"] and o["available"])
    second = at.choose(show, "primary", other["uid"])
    now = at.widths(items, "primary")
    record("gate", name, "an image Shoko has can be chosen", now == [other["width"]] * len(items), f"{now}, want {other['width']}")
    status, _ = request("POST", f"{SONOKO}/api/v3/artwork/changes/{first['changes'][0]['id']}/undo", sonoko.auth)
    record("gate", name, "an older change can't be undone under a newer one", status == 409, str(status))
    at.undo(second)
    now = at.widths(items, "primary")
    record("gate", name, "undoing the newer brings back the older choice", now == [first_width] * len(items), str(now))
    at.undo(first)
    now = at.widths(items, "primary")
    record("gate", name, "and undoing that, the first picture", now == before, str(now))


def not_admin(name, series):
    """What Shoko answers a user who may not change images."""
    call("POST", f"{SHOKO}/api/v3/User", S, {"Username": "viewer", "Password": "viewer-pass", "IsAdmin": False})
    key = call("POST", f"{SHOKO}/api/auth", None, {"user": "viewer", "pass": "viewer-pass", "device": "ci"})["apikey"]
    status, _ = request("GET", f"{SHOKO}/api/v3/Image/Management/CrossReference/Entity/Shoko/Series/{series}", {"apikey": key})
    record("gate", name, "Shoko refuses another user's key with 403, which Sonoko explains", status == 403, str(status))


def main():
    os.makedirs(live.WORK, exist_ok=True)
    name = sys.argv[3]
    series, episodes = live.fill_library(ANIME)
    for aid, _ in ANIME:
        if aid != 990002:
            mark("shokoSeries", series[aid], lambda path, aid=aid: live.prefer(f"Series/{series[aid]}", "Primary", path))
    # The second anime has a poster, but none is preferred.
    path, unpreferred = poster("olive")
    headers, data = multipart(path)
    call("POST", f"{SHOKO}/api/v3/Series/{series[990002]}/Images/Primary/Upload?preferred=false", headers, data=data)
    if name == "tmdb":
        show, seasons = live.link_tmdb({aid: series[aid] for aid in (990001, 990002)})
        mark("tmdbShow", show, lambda path: live.prefer_tmdb("Series", show, path))
        mark("tmdbSeason", seasons[2], lambda path: live.prefer_tmdb("Season", seasons[2], path))
        for eid, (_, film) in page_check.FILMS.items():
            call("POST", f"{SHOKO}/api/v3/Series/{series[eid // 1000]}/TMDB/Movie", S, {"ID": film, "EpisodeID": eid})

            def ready(film=film):
                status, raw = request("GET", f"{SHOKO}/api/v3/TMDB/Movie/{film}", S)
                return json.loads(raw) if status == 200 else None

            live.until("Shoko to read the film", ready, 180, 3)
            mark("tmdbMovie", film, lambda path, film=film: live.prefer_tmdb("Movie", film, path))
    elif name == "groups":
        page_check.regroup({"Sonoko shows": (None, [series[990001], series[990002]])})
    else:
        live.separate(series)
    settings = {"DefaultLibraryStructure": live.STRUCTURES[name]}
    sonoko = Sonoko(series)
    try:
        life(name, sonoko, settings, series, unpreferred)
        not_admin(name, series[990001])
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
