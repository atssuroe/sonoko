#!/usr/bin/env python3
"""Checks Sonoko and its companion plugin against the real Shoko that scripts/live-shoko.sh started.

    python3 scripts/live_shoko_check.py <sonoko binary> <working folder> <live-shoko.env>

Starts the binary with a fresh database, then checks, in order: the connection (version, plugin, event feeds), the
plugin's routes and franchise walk, the franchise Sonoko builds, what it waits for, a file dropped into Shoko's drop
source reaching the mirror, and a file linked to an episode in Shoko marking that episode had. Exits non-zero on
the first failure, with Sonoko's log.
"""

import json
import os
import shutil
import subprocess
import sys
import time
import urllib.error
import urllib.request

OPENER = urllib.request.build_opener(urllib.request.ProxyHandler({}))  # everything here is local
SONOKO_PORT = 18997


def call(method, url, headers=None, body=None):
    data = None if body is None else json.dumps(body).encode()
    request = urllib.request.Request(url, data=data, method=method, headers={"content-type": "application/json", **(headers or {})})
    try:
        with OPENER.open(request, timeout=30) as response:
            text = response.read().decode()
            return response.status, (json.loads(text) if text.strip() else None)
    except urllib.error.HTTPError as error:
        return error.code, error.read().decode()


def until(what, look, seconds=90):
    deadline = time.time() + seconds
    while time.time() < deadline:
        found = look()
        if found:
            return found
        time.sleep(1)
    fail(f"timed out waiting for {what}")


def fail(message):
    print(f"FAIL {message}", file=sys.stderr)
    log = os.path.join(WORK, "sonoko.log")
    if os.path.exists(log):
        print("--- Sonoko's log (last lines)", file=sys.stderr)
        with open(log, encoding="utf-8", errors="replace") as handle:
            print("".join(handle.readlines()[-40:]), file=sys.stderr)
    sys.exit(1)


def check(condition, message, detail=""):
    if not condition:
        fail(f"{message} {detail}".strip())
    print(f"ok   {message}")


binary, WORK, env_file = sys.argv[1], os.path.abspath(sys.argv[2]), sys.argv[3]
live = dict(line.strip().split("=", 1) for line in open(env_file, encoding="utf-8") if "=" in line)
shoko, shoko_key, drop = live["SONOKO_LIVE_SHOKO_URL"], live["SONOKO_LIVE_SHOKO_KEY"], live["SONOKO_LIVE_SHOKO_DROP"]
S = {"apikey": shoko_key}

shutil.rmtree(WORK, ignore_errors=True)
os.makedirs(WORK)
environment = {
    **os.environ,
    "SONOKO_CONFIG_DIR": WORK,
    "SONOKO_PORT": str(SONOKO_PORT),
    "SONOKO_SHOKO_URL": shoko,
    "SONOKO_SHOKO_API_KEY": shoko_key,
}
process = subprocess.Popen([binary], env=environment, stdout=open(os.path.join(WORK, "sonoko.log"), "w"), stderr=subprocess.STDOUT)
try:
    base = f"http://127.0.0.1:{SONOKO_PORT}/api/v3"
    until("Sonoko's config", lambda: os.path.exists(os.path.join(WORK, "config.yaml")))
    key = until("the API key", lambda: next((line.split(":", 1)[1].strip() for line in open(os.path.join(WORK, "config.yaml")) if line.startswith("api_key:")), None))
    H = {"X-Api-Key": key}

    # The connection.
    def connected():
        status, body = call("GET", f"{base}/system/status", H)
        return body if status == 200 and body["shoko"]["reachable"] and body["shoko"]["signalrConnected"] and body["shoko"]["pluginChecked"] else None

    status = until("Sonoko to connect to Shoko", connected)["shoko"]
    check(status["version"].startswith("6."), "Shoko's version is read", status["version"])
    check((status["plugin"] or {}).get("plugin") == "sonoko", "the companion plugin is detected", str(status["plugin"]))
    check({"file", "metadata", "release"} <= set(status["signalrFeeds"]), "the event feeds are joined", str(status["signalrFeeds"]))

    # The plugin, in Shoko.
    plugin = f"{shoko}/api/plugin/sonoko/v1"
    code, _ = call("GET", f"{plugin}/status")
    check(code == 401, "the plugin wants an API key", str(code))
    code, body = call("GET", f"{plugin}/status", S)
    check(code == 200 and body["apiVersion"] == 1 and body["index"]["ready"], "the plugin's status", str(body))

    def walked():
        code, graph = call("GET", f"{plugin}/franchise-graph?aid=990001", S)
        cached = sorted(node["aid"] for node in graph["nodes"] if node["cached"]) if code == 200 else []
        return graph if cached == [990001, 990002] else None

    graph = until("the plugin to fetch the sequel", walked)
    check({"aid": 990001, "relatedAid": 990002, "type": "sequel"} in graph["edges"], "the plugin followed the sequel", str(graph["edges"]))

    # The franchise Sonoko builds, and what it waits for.
    def franchise():
        code, series = call("GET", f"{base}/series", H)
        found = [s for s in series if s.get("anchorAid") in (990001, 990002)] if code == 200 else []
        return found[0] if found and len(found[0]["seasons"]) == 2 else None

    series = until("the franchise", franchise)
    check([s["aid"] for s in series["seasons"]] == [990001, 990002], "one franchise with both entries", str(series["seasons"]))
    code, detail = call("GET", f"{base}/series/{series['id']}", H)
    waiting = [(w["aid"], w["fromAid"], w["relation"]) for w in detail.get("waitingFor", [])]
    check(waiting == [(990003, 990002, "sequel")], "it waits for the uncached sequel", str(waiting))
    code, episodes = call("GET", f"{base}/episode?seriesId={series['id']}", H)
    check(len(episodes) == 5 and all(e["status"] == "missing" for e in episodes), "five episodes, all missing", str(len(episodes)))

    # A file in the drop source: Shoko hashes it, and the mirror gets it from the event feed.
    folder = os.path.join(drop, "1 [Grp] Sonoko Shiken - 01 (1080p)")
    os.makedirs(folder, exist_ok=True)
    with open(os.path.join(folder, "[Grp] Sonoko Shiken - 01 (1080p).mkv"), "wb") as handle:
        handle.write(os.urandom(48 * 1024 * 1024))

    def hashed():
        code, files = call("GET", f"{shoko}/api/v3/File?pageSize=10", S)
        listed = [f for f in files["List"] if any(h["Type"] == "ED2K" for h in f["Hashes"])] if code == 200 else []
        return listed[0] if listed else None

    shoko_file = until("Shoko to hash the file", hashed)
    mirror = until("the mirror to have the file", lambda: (lambda b: b if b["mirror"]["files"] >= 1 else None)(call("GET", f"{base}/system/status", H)[1]))
    check(mirror["mirror"]["fileLocations"] >= 1, "the file reached Sonoko's mirror", str(mirror["mirror"]))

    # Linked to episode 1 in Shoko (a saved release, as AniDB identification would make): the episode is had.
    code, series_list = call("GET", f"{shoko}/api/v3/Series?pageSize=10", S)
    shoko_series = next(s["IDs"]["ID"] for s in series_list["List"] if s["IDs"]["AniDB"] == 990001)
    code, shoko_episodes = call("GET", f"{shoko}/api/v3/Series/{shoko_series}/Episode?pageSize=10&includeMissing=true", S)
    first = next(e["IDs"]["ID"] for e in shoko_episodes["List"] if e["IDs"]["AniDB"] == 990001001)
    code, _ = call("POST", f"{shoko}/api/v3/File/{shoko_file['ID']}/Link", S, {"EpisodeIDs": [first]})
    check(code == 200, "Shoko linked the file to episode 1", str(code))

    def had():
        code, episodes = call("GET", f"{base}/episode?seriesId={series['id']}", H)
        return [e["id"] for e in episodes if e["status"] == "have"] if code == 200 else None

    check(until("episode 1 to be had", had) == [990001001], "Sonoko marks episode 1 had, and only it")
    print("all checks passed")
finally:
    process.terminate()
    process.wait(timeout=20)
