#!/usr/bin/env python3
"""Takes pictures from MediUX through Sonoko, with real Shoko, Shokofin and Jellyfin (docs/artwork.md, phase 4).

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
        at.gate("the sites without a key are off", [s["state"] for s in found["sources"]], ["off", "off", "ok"])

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
