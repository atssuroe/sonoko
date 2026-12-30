#!/usr/bin/env python3
"""Takes pictures, and whole sets, from MediUX through Sonoko, with real Shoko, Shokofin and Jellyfin (docs/artwork.md, phase 4).

    SONOKO_BIN=<sonoko binary> python3 scripts/live_artwork_sources_check.py <working folder> <live-shoko.env> tmdb

MediUX is the one site that needs no key. The made-up anime are linked to real TMDB titles, as in
live_artwork_keep_check.py. It asks MediUX for a few titles once.
"""

import os
import subprocess
import sys
import urllib.parse

import live_artwork_check as live
import live_artwork_page_check as page_check
from live_artwork_check import Jellyfin, call, record, wait_idle
from live_artwork_keep_check import Keeper, link_films
from live_artwork_page_check import ALL, ANIME, SONOKO, Sonoko, mark
from live_artwork_pick_check import KINDS

KINDS.update({"still": "Primary", "thumb": "Thumb", "banner": "Banner"})


class Taker(Keeper):
    def sources(self, item, slot="primary"):
        query = urllib.parse.urlencode({"itemId": item["id"], "slot": slot})
        return call("GET", f"{SONOKO}/api/v3/series/{self.sonoko.id}/artwork/sources?{query}", self.sonoko.auth)

    def take(self, item, image, slot="primary"):
        body = {"itemId": item["id"], "slot": slot, "own": False, "remote": {"source": "mediux", "id": image["id"]}}
        return call("PUT", f"{SONOKO}/api/v3/series/{self.sonoko.id}/artwork/choice", self.sonoko.auth, body)


def run(name, sonoko, series):
    show, seasons = live.link_tmdb({aid: series[aid] for aid in (990001, 990002)})
    mark("tmdbShow", show, lambda path: live.prefer_tmdb("Series", show, path))
    link_films(series)
    jellyfin = Jellyfin(f"sources-{name}", {"DefaultLibraryOperationMode": "VFS", "SeparateMovies": True, "CollectionGrouping": "Movies",
                                            "DefaultLibraryStructure": live.STRUCTURES["anidb"]}, ALL[:2])
    jellyfin.first_scans(name)
    at = Taker(name, sonoko, jellyfin)

    call("PUT", f"{SONOKO}/api/v3/settings/artwork", sonoko.auth, {"mediux": True})
    tests = call("POST", f"{SONOKO}/api/v3/artwork/sources/test", sonoko.auth)
    record("gate", name, "MediUX answers", tests == [{"name": "MediUX", "error": None}], str(tests))

    # Each anime is the season its episodes are linked to in Shoko.
    for aid, number in ((990001, 1), (990002, 2)):
        item = next(s for s in at.page["shows"] if s["about"] == aid and s["library"] == "Anime")
        found = at.sources(item)
        season = found["season"] or {}
        print(f"     [{name}] {aid}: { {k: v for k, v in season.items() if k != 'seasons'} }")
        at.gate(f"{aid} is taken for TMDB season {number}, for certain", (season.get("number"), season.get("certain")), (number, True))
        record("note", name, f"MediUX has posters for {aid}", bool(found["sources"][2]["images"]), str(len(found["sources"][2]["images"])))
        at.gate("the sites without a key are off", [s["state"] for s in found["sources"]], ["off", "off", "ok", "off"])

    # A picture of a film, which MediUX is likely to have.
    offers = [(film, at.sources(film)["sources"][2]["images"]) for film in at.page["movies"]]
    print(f"     [{name}] films: {[(film['name'], film['entry'], len(images)) for film, images in offers]}")
    film, images = next(((film, images) for film, images in offers if images), (None, []))
    record("gate", name, "MediUX has a poster for one of the films", film is not None)
    if not film:
        return
    image = next((i for i in images if i["width"] not in (None, *page_check.widths)), images[0])
    print(f"     [{name}] {film['name']}: {image}")
    seen = subprocess.run(["curl", "-s", "-o", "/dev/null", "-w", "%{http_code} %{content_type}",
                           f"{SONOKO}{image['url']}?apikey={sonoko.auth['X-Api-Key']}"], capture_output=True, text=True).stdout
    at.gate("its preview comes through Sonoko", seen.split(" ")[0], "200")
    result = at.take(film, image)
    at.gate("nothing failed", result["failed"], [])
    record("gate", name, "Changes says where it is from", result["changes"][0]["source"].startswith("MediUX ("), result["changes"][0]["source"])
    at.gate("Jellyfin shows it", at.widths([film["id"]], "primary"), [image["width"]])
    wait_idle()
    jellyfin.scan()
    at.gate("it stays after a scan", at.widths([film["id"]], "primary"), [image["width"]])
    at.refresh([film["id"]])
    at.gate("and after Replace existing images", at.widths([film["id"]], "primary"), [image["width"]])


    sets(name, sonoko, at)
    fill(name, sonoko, at)


def sets(name, sonoko, at):
    """A whole set of the show both anime are seasons of, posters and title cards, applied and undone."""
    artwork = f"{SONOKO}/api/v3/series/{sonoko.id}/artwork"
    at.reread()
    found = call("GET", f"{artwork}/sets", sonoko.auth)
    listed = [{k: v for k, v in s.items() if k != "cover"} for s in found["sets"]]
    print(f"     [{name}] {len(listed)} sets for {found['episodes']} episodes: {listed[:6]}")
    record("gate", name, "MediUX has sets for the franchise", bool(listed))
    record("note", name, "some have title cards", any(s["titleCards"] for s in listed), str(sum(1 for s in listed if s["titleCards"])))
    if not listed:
        return
    chosen = max(listed, key=lambda s: (s["titleCards"], s["posters"]))
    seen = call("GET", f"{artwork}/sets/{chosen['kind']}/{chosen['id']}", sonoko.auth)
    print(f"     [{name}] {seen['title']!r} by {seen['creator']}: {[(p['itemId'][:6], p['slot'], p['own'], p['width'], len(p['on'])) for p in seen['picks']]}")
    record("gate", name, "its pictures have places", bool(seen["picks"]), f"{len(seen['picks'])} of {seen['pictures']}")
    films = [p for p in seen["picks"] if p["picked"]]
    print(f"     [{name}] already chosen by hand: {len(films)}")

    look = lambda: {(i, p["slot"]): at.widths([i], p["slot"])[0] for p in seen["picks"] for i in p["on"]}  # noqa: E731
    want = {(i, p["slot"]): p["width"] for p in seen["picks"] for i in p["on"]}
    before = look()
    ticked = [{"itemId": p["itemId"], "slot": p["slot"]} for p in seen["picks"]]
    at.command("ApplyArtworkSet", seriesId=sonoko.id, setKind=chosen["kind"], setId=chosen["id"], picks=ticked, follow=True)
    wrong = lambda now, want: {k: (now[k], want[k]) for k in want if now[k] != want[k]}  # noqa: E731
    at.gate(f"all {len(want)} places show the set", wrong(look(), want), {})
    changes = at.reread()["changes"]
    at.gate("Changes has it as one line", [c.get("batch") is not None for c in changes[:2]], [True, False])
    at.jellyfin.scan()
    at.gate("they stay after a scan", wrong(look(), want), {})
    at.refresh(sorted({i for i, _ in want}))
    at.command("CheckArtwork")
    at.gate("and after Replace existing images and a check", wrong(look(), want), {})
    at.gate("it is followed", changes[0]["follow"], True)
    said = at.command("FollowArtworkSets")
    at.gate("and has nothing new yet", (said, wrong(look(), want)), ("Nothing new in 1 followed set", {}))

    # Which sets are in a boxset only the sets say.
    for one in listed[:12]:
        boxset = call("GET", f"{artwork}/sets/{one['kind']}/{one['id']}", sonoko.auth)["boxset"]
        if boxset:
            whole = call("GET", f"{artwork}/sets/boxset/{boxset}", sonoko.auth)
            print(f"     [{name}] boxset {boxset}: {whole['title']!r} by {whole['creator']}, {whole['sets']} sets, {whole['pictures']} pictures")
            record("gate", name, "a boxset opens, with places for its pictures", whole["sets"] > 0 and bool(whole["picks"]), str(len(whole["picks"])))
            break
    else:
        record("note", name, "one of the sets is in a boxset", False)
    at.command("UndoArtworkSet", batchId=changes[0]["batch"])
    at.gate("undone, it isn't followed", at.reread()["changes"][0]["follow"], False)
    at.gate("undo puts everything back", wrong(look(), before), {})



def fill(name, sonoko, at):
    """Missing posters, backdrops, logos and thumbs filled in from Shoko and MediUX, and what was brought in undone."""
    slots = ("primary", "backdrop", "logo", "thumb")
    # Some are taken away, so there are always several to fill that Shoko has: whether Jellyfin has its backdrop and logo by
    # now depends on when Shoko got them.
    show = at.reread()["shows"][0]
    for kind in ("Primary", "Backdrop", "Logo"):
        for _ in range(20):  # It can have several backdrops.
            if at.widths([show["id"]], kind.lower())[0] is None:
                break
            call("DELETE", f"{live.JELLYFIN}/Items/{show['id']}/Images/{kind}", at.jellyfin.auth)
    look = lambda: {(r["id"], s): at.widths([r["id"]], s)[0] for r in page_check.rows(at.page) for s in slots if s in r["slots"]}  # noqa: E731
    at.reread()
    before = look()
    print(f"     [{name}] missing: {sum(1 for w in before.values() if w is None)} of {len(before)}")
    at.command("FillArtwork", slots=list(slots), seriesId=sonoko.id)
    after = look()
    at.gate("no picture that was there changed", {k: (w, after[k]) for k, w in before.items() if w is not None and after[k] != w}, {})
    record("gate", name, "the poster Shoko has is back", after[(show["id"], "primary")] is not None, str(after[(show["id"], "primary")]))
    given = [k for k, w in before.items() if w is None and after[k] is not None]
    print(f"     [{name}] filled {len(given)}: {sorted(s for _, s in given)}")
    record("gate", name, "others were filled too", len(given) > 1, str(len(given)))
    said = at.command("FillArtwork", slots=list(slots), seriesId=sonoko.id)
    record("gate", name, "a second run finds nothing more to do", said.startswith("Filled in 0") and look() == after, said)
    batch = next((c for c in at.reread()["changes"] if c.get("fill")), None)
    # Shoko may have had them all, from TMDB.
    record("note", name, "MediUX supplied some", batch is not None)
    if batch:
        at.command("UndoArtworkSet", batchId=batch["batch"])
        now = look()
        at.gate("and undo takes only that away", {k: (w, now[k]) for k, w in before.items() if w is not None and now[k] != w}, {})
        record("gate", name, "it did take some away", sum(1 for w in now.values() if w is None) > sum(1 for w in after.values() if w is None))


def main():
    os.makedirs(live.WORK, exist_ok=True)
    name = sys.argv[3]
    series, _ = live.fill_library(ANIME)
    for aid, _ in ANIME:
        mark("shokoSeries", series[aid], lambda path, aid=aid: live.prefer(f"Series/{series[aid]}", "Primary", path))
    sonoko = Sonoko(series)
    try:
        run(name, sonoko, series)
    except Exception as error:  # noqa: BLE001
        record("gate", name, "ran to the end", False, f"{type(error).__name__}: {error}")
        with open(sonoko.log, encoding="utf-8", errors="replace") as handle:
            print("".join(handle.readlines()[-30:]))
    finally:
        sonoko.process.terminate()
        subprocess.run(["docker", "rm", "-f", live.CONTAINER], capture_output=True)
    live.summary()
    failed = [r for r in live.results if r[0] == "gate" and not r[3]]
    print(f"{len(live.results)} results, {len(failed)} gate checks failed")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
