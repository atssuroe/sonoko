#!/usr/bin/env python3
"""Episodes' pictures, thumbs and banners through Sonoko on real Jellyfin, Shokofin and Shoko (docs/artwork.md).

    SONOKO_BIN=<sonoko binary> python3 scripts/live_artwork_episodes_check.py <working folder> <live-shoko.env> <anidb|tmdb>

What an episode without a still shows and what a new poster does to it, choosing one, filling in the missing ones, and
keeping the kinds Shokofin doesn't supply. Pictures are told apart by their width, as in live_artwork_check.py, whose
needs this has too. Each has a colour of its own: two alike would count as the same picture.
"""

import os
import subprocess
import sys

import live_artwork_check as live
import live_artwork_page_check as page_check
from live_artwork_check import JELLYFIN, S, SHOKO, Jellyfin, call, multipart, poster, record, until
from live_artwork_keep_check import Keeper, alone, show_of
from live_artwork_page_check import ANIME, SHOWS, SONOKO, Sonoko
from live_artwork_pick_check import KINDS, wide

KINDS.update({"still": "Primary", "thumb": "Thumb", "banner": "Banner"})


class Viewer(Keeper):
    def season(self, aid):
        """The season an anime's episodes are in."""
        self.reread()
        seasons = [s for show in self.page["shows"] for s in show["seasons"] if s["number"]]
        return next(s for s in seasons if aid in (s["aid"], *s["anime"]))

    def states(self, aid):
        """Each episode's picture: `ok`, or what is wrong with it."""
        found = {}
        for episode in self.season(aid)["stills"]:
            shown = episode["images"].get("still")
            found[episode["number"]] = shown[0].get("state", "ok") if shown else "none"
        return found

    def fill(self, **more):
        started = call("POST", f"{SONOKO}/api/v3/command", self.sonoko.auth, {"name": "CheckMissingArtwork", **more})
        ended = until("the check", lambda: (lambda now: now if now["status"] not in ("queued", "started") else None)(
            call("GET", f"{SONOKO}/api/v3/command/{started['id']}", self.sonoko.auth)), 300, 1)
        print(f"     [{self.name}] {more}: {ended['status']}, {ended.get('message')}", flush=True)
        return call("GET", f"{SONOKO}/api/v3/artwork/missing", self.sonoko.auth)

    def raw(self, item):
        return call("GET", f"{JELLYFIN}/Items?Ids={item}", self.jellyfin.auth)["Items"][0]


def upload_preferred(source, kind, entity_id, path):
    """A picture made an episode's preferred backdrop in Shoko, without Jellyfin hearing of it."""
    headers, data = multipart(path)
    image = call("POST", f"{SHOKO}/api/v3/Image/Management/Upload", headers, data=data)
    link = {"ImageID": image["UID"], "ImageType": "Backdrop", "IsPreferred": True, "IsDesired": True}
    call("POST", f"{SHOKO}/api/v3/Image/Management/CrossReference/Entity/{source}/{kind}/{entity_id}", S, link)


def check(name, sonoko, series):
    if name == "tmdb":
        live.link_tmdb({aid: series[aid] for aid in (990001, 990002)})
    else:
        alone(series)
        # The other anime has a backdrop and no stills.
        backdrop, _ = wide("teal")
        live.prefer(f"Series/{series[990002]}", "Backdrop", backdrop)
    live.wait_idle()
    jellyfin = Jellyfin(f"episodes-{name}", {"DefaultLibraryOperationMode": "VFS", "SeparateMovies": True,
                                             "DefaultLibraryStructure": live.STRUCTURES[name]}, SHOWS)
    jellyfin.first_scans(name)
    at = Viewer(name, sonoko, jellyfin)
    show = show_of(at, 990001)
    states = at.states(990001)
    print(f"     [{name}] episodes: {states}")
    record("gate", name, "the page lists the season's episodes", sorted(states) == [1, 2, 3], str(states))
    if name == "tmdb":
        record("note", name, "Shoko had TMDB's stills for them", set(states.values()) == {"ok"}, str(states))
    else:
        at.gate("episodes nobody has a still for are said to have none", set(states.values()), {"none"})
        other = at.states(990002)
        at.gate("episodes given their series' backdrop are told apart", other, {1: "repeated", 2: "repeated"})

    # The user's case: a new poster, and episodes that seem to change with it.
    episodes = {e["number"]: e for e in at.season(990001)["stills"]}
    before = at.widths([e["id"] for e in episodes.values()], "still")
    path, width = poster("white")
    at.upload(show, "primary", path)
    at.gate("a new poster is on the show", at.widths([show["id"]], "primary"), [width])
    at.gate("and on no episode", at.widths([e["id"] for e in episodes.values()], "still"), before)
    if name == "anidb":
        item, parent = at.raw(episodes[1]["id"]), at.raw(show["id"])
        record("gate", name, "but Jellyfin tells apps to show the poster for one without a picture",
               not item["ImageTags"].get("Primary") and item.get("SeriesPrimaryImageTag") == parent["ImageTags"]["Primary"],
               f"{item['ImageTags']} {item.get('SeriesPrimaryImageTag')}")

    # Choosing one.
    path, first = wide("orange")
    made = at.upload(episodes[1], "still", path)
    at.gate("a still chosen for episode 1 is on it", at.widths([episodes[1]["id"]], "still"), [first])
    record("gate", name, "nothing failed", not made["failed"], str(made["failed"]))
    at.gate("and on no other", at.widths([episodes[2]["id"], episodes[3]["id"]], "still"), before[1:])
    at.refresh([episodes[1]["id"]])
    at.gate("it stays after Replace existing images", at.widths([episodes[1]["id"]], "still"), [first])

    # Filling in: Shoko gets one Jellyfin doesn't know of.
    entry = episodes[2]["entry"]
    path, second = wide("purple")
    upload_preferred("Shoko" if entry["kind"] == "shokoEpisode" else "TMDB", "Episode", entry["id"], path)
    if before[1] is not None:
        call("DELETE", f"{JELLYFIN}/Items/{episodes[2]['id']}/Images/Primary", jellyfin.auth)
    report = at.fill()
    ours = lambda report: sorted(e["number"] for e in report["episodes"] if e["showId"] == show["id"] and e["season"] == 1)  # noqa: E731
    record("gate", name, "the check names episode 2", 2 in ours(report) and 1 not in ours(report), str(ours(report)))
    at.gate("and changes nothing", at.widths([episodes[2]["id"]], "still"), [None])
    report = at.fill(fill=True, seriesId=sonoko.id)
    at.gate("filling gives it Shoko's picture", at.widths([episodes[2]["id"]], "still"), [second])
    at.gate("and leaves the chosen one", at.widths([episodes[1]["id"]], "still"), [first])
    at.gate("what is left is named", ours(report), [3] if before[2] is None else [])
    record("gate", name, "no problem was met", not report["problem"], str(report["problem"]))
    at.refresh([episodes[2]["id"]])
    at.gate("it stays after Replace existing images", at.widths([episodes[2]["id"]], "still"), [second])
    undone = at.undo(made)
    at.gate("undo gives episode 1 what it had", at.widths([episodes[1]["id"]], "still"), [before[0]])
    record("gate", name, "nothing failed in that", not undone["failed"], str(undone["failed"]))

    # The kinds Shokofin doesn't supply.
    want = {}
    for slot, colour in (("thumb", "brown"), ("banner", "navy")):
        path, want[slot] = wide(colour)
        at.upload(show, slot, path)
    look = lambda: {slot: at.widths([show["id"]], slot)[0] for slot in want}  # noqa: E731
    at.gate("a thumb and a banner are on the show", look(), want)
    at.gate("the season has neither", at.widths([at.season(990001)["id"]], "thumb"), [None])
    at.refresh([show["id"]])
    record("note", name, "Replace existing images takes them away", look() != want, str(look()))
    jellyfin.scan()
    at.command("CheckArtwork")
    at.gate("the check has both in place", look(), want)
    at.reread()
    at.share(show_of(at, 990001), "banner")
    at.gate("one taken off is gone", look(), {**want, "banner": None})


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
