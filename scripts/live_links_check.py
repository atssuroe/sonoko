#!/usr/bin/env python3
"""Checks Wrong Links and bringing files back against the real Shoko that scripts/live-shoko.sh started.

    python3 scripts/live_links_check.py <sonoko binary> <working folder> <live-shoko.env>

Four made-up files are put in Shoko's library folder and linked, the one named 03 to episode 1 by mistake. Then, in order: the
mistake is found and its episode's files cannot be deleted, the link is fixed in Shoko and undone. Last, the file is moved out with its wrong link, as versions before 0.1.36 did, brought back to the right
episode, and sent out again. Nothing may happen while Shoko deletes files by itself. Not checked: Shoko's Rescan, which asks
AniDB, and AniDB is never contacted here. Exits non-zero on the first failure.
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
SONOKO_PORT = 18998
FIRST, THIRD = 990001001, 990001003
DELETES = ["/ReleaseComparisonPreferences/AutoDeleteOnImport", "/ReleaseComparisonPreferences/AllowDeletion"]


def call(method, url, headers=None, body=None):
    data = None if body is None else json.dumps(body).encode()
    request = urllib.request.Request(url, data=data, method=method, headers={"content-type": "application/json", **(headers or {})})
    try:
        with OPENER.open(request, timeout=30) as response:
            text = response.read().decode()
            return response.status, (json.loads(text) if text.strip() else None)
    except urllib.error.HTTPError as error:
        text = error.read().decode()
        try:
            return error.code, json.loads(text)
        except ValueError:
            return error.code, text


def until(what, look, seconds=90):
    deadline = time.time() + seconds
    while time.time() < deadline:
        found = look()
        if found:
            return found
        time.sleep(0.5)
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
shoko, library = live["SONOKO_LIVE_SHOKO_URL"] + "/api/v3", live["SONOKO_LIVE_SHOKO_LIBRARY"]
S = {"apikey": live["SONOKO_LIVE_SHOKO_KEY"]}

shutil.rmtree(WORK, ignore_errors=True)
duplicates = os.path.join(WORK, "duplicates", "Sonoko Shiken")
os.makedirs(duplicates)
environment = {
    **os.environ,
    "SONOKO_CONFIG_DIR": WORK,
    "SONOKO_PORT": str(SONOKO_PORT),
    "SONOKO_SHOKO_URL": live["SONOKO_LIVE_SHOKO_URL"],
    "SONOKO_SHOKO_API_KEY": live["SONOKO_LIVE_SHOKO_KEY"],
}


def name(number, quality="1080p"):
    return f"[Links] Sonoko Shiken - {number:02} [BD {quality}].mkv"


def in_shoko(file_name):
    """A file as Shoko has it, once it is hashed."""
    code, files = call("GET", f"{shoko}/File?pageSize=100&include=XRefs", S)
    for file in files["List"] if code == 200 else []:
        if any(place["RelativePath"].endswith(file_name) for place in file["Locations"]) and any(h["Type"] == "ED2K" for h in file["Hashes"]):
            return file
    return None


def links(file_id):
    """The episodes a file is linked to, as Shoko says."""
    _, file = call("GET", f"{shoko}/File/{file_id}?include=XRefs", S)
    return sorted(episode["AniDB"] for series in file.get("SeriesIDs") or [] for episode in series["EpisodeIDs"])


process = subprocess.Popen([binary], env=environment, stdout=open(os.path.join(WORK, "sonoko.log"), "w"), stderr=subprocess.STDOUT)
try:
    base = f"http://127.0.0.1:{SONOKO_PORT}/api/v3"
    config = os.path.join(WORK, "config.yaml")
    until("Sonoko's config", lambda: os.path.exists(config))
    key = until("the API key", lambda: next((line.split(":", 1)[1].strip() for line in open(config) if line.startswith("api_key:")), None))
    H = {"X-Api-Key": key}
    until("the series", lambda: any(s.get("anchorAid") in (990001, 990002) for s in call("GET", f"{base}/series", H)[1] or []))

    # Four files, the third episode's linked to the first.
    folder = os.path.join(library, "Sonoko Shiken")
    os.makedirs(folder, exist_ok=True)
    wanted = {name(1): 1, name(2): 2, name(2, "720p"): 2, name(3): 1}
    for file_name in wanted:
        with open(os.path.join(folder, file_name), "wb") as handle:
            handle.write(os.urandom(12 * 1024 * 1024))
    _, series_list = call("GET", f"{shoko}/Series?pageSize=10", S)
    series = next(s["IDs"]["ID"] for s in series_list["List"] if s["IDs"]["AniDB"] == 990001)
    _, episodes = call("GET", f"{shoko}/Series/{series}/Episode?pageSize=10&includeMissing=true", S)
    episodes = {e["IDs"]["AniDB"]: e["IDs"]["ID"] for e in episodes["List"]}
    ids = {}
    for file_name, number in wanted.items():
        ids[file_name] = until(f"Shoko to hash {file_name}", lambda: in_shoko(file_name))["ID"]
        code, answer = call("POST", f"{shoko}/File/{ids[file_name]}/Link", S, {"EpisodeIDs": [episodes[990001000 + number]]})
        check(code == 200, f"Shoko linked {file_name} to episode {number}", str(answer))
    wrong = ids[name(3)]

    # Found, and guarded.
    def suspects():
        code, found = call("GET", f"{base}/links/suspects", H)
        return [row for row in found["records"] if row["fileId"] == wrong] if code == 200 else None

    row = until("Wrong Links to list the file", suspects)[0]
    check((row["proposed"] or {}).get("eid") == THIRD and row["confidence"] == "high", "the wrong link is found", json.dumps(row))
    _, file = call("GET", f"{shoko}/File/{ids[name(1)]}", S)
    code, answer = call("DELETE", f"{base}/duplicates/location/{file['Locations'][0]['ID']}", H)
    check(code == 409, "no file of its episode can be deleted", f"{code} {answer}")

    # Fixed, unless Shoko would delete files for it.
    _, before = call("GET", f"{shoko}/ReleaseInfo/File/{wrong}", S)
    body = {"eid": THIRD, "currentEid": FIRST, "size": row["size"], "ed2k": row["ed2k"]}

    def deleting(on):
        patch = [{"op": "replace", "path": path, "value": on} for path in DELETES]
        code, answer = call("PATCH", f"{shoko}/Settings", S, patch)
        check(code == 200, f"Shoko's own deleting is {'on' if on else 'off'}", str(answer))

    deleting(True)
    code, answer = call("POST", f"{base}/links/{wrong}/fix", H, body)
    check(code == 400 and links(wrong) == [FIRST], "nothing is fixed while Shoko deletes files by itself", f"{code} {answer}")
    deleting(False)
    code, fixed = call("POST", f"{base}/links/{wrong}/fix", H, body)
    check(code == 200 and links(wrong) == [THIRD], "the link is fixed in Shoko", f"{code} {fixed} {links(wrong)}")
    _, after = call("GET", f"{shoko}/ReleaseInfo/File/{wrong}", S)
    kept = [field for field in before if field not in ("CrossReferences", "PreventRescan", "Updated", "ID") and before[field] != after.get(field)]
    check(not kept, "the rest of the release record is as it was", str({field: (before[field], after.get(field)) for field in kept}))

    code, answer = call("POST", f"{base}/links/changes/{fixed['changeId']}/undo", H, {})
    check(code == 200 and links(wrong) == [FIRST], "undo puts the old link back", f"{code} {answer} {links(wrong)}")

    # Moved out with its wrong link, which Shoko remembers, and brought back.
    _, file = call("GET", f"{shoko}/File/{wrong}", S)
    home, away = os.path.join(folder, name(3)), os.path.join(duplicates, name(3))
    shutil.move(home, away)
    code, answer = call("DELETE", f"{shoko}/File/Location/{file['Locations'][0]['ID']}?deleteFile=false&deleteFolder=false", S)
    until("Shoko to forget the file", lambda: in_shoko(name(3)) is None)
    code, handoff = call("GET", f"{base}/settings/handoff", H)
    code, answer = call("PUT", f"{base}/settings/handoff", H, {**handoff, "duplicatesFolder": os.path.dirname(duplicates)})
    check(code in (200, 202), "the duplicates folder is set", f"{code} {answer}")
    os.utime(away, (time.time() - 60, time.time() - 60))  # not one that is still being written
    until("Sonoko to forget the file", lambda: not any(row["fileId"] == wrong for row in call("GET", f"{base}/links/suspects", H)[1]["records"]))

    def listed():
        _, answer = call("GET", f"{base}/dumpfolder", H)
        return next((row for row in answer["records"] if row["name"] == name(3)), None)

    def checked():
        call("POST", f"{base}/dumpfolder/check", H, {"folder": "duplicates"})
        time.sleep(1)
        row = listed()
        return row if row and row["result"] else None

    row = until("the file to be checked", checked)
    check(row["result"] == "wanted" and row["episode"]["eid"] == THIRD, "the file outside the library is wanted", json.dumps(row))
    code, answer = call("POST", f"{base}/dumpfolder/restore", H, {"items": [{"id": row["id"], "eid": THIRD}]})
    check(code == 200 and answer[0]["ok"], "it is being brought back", str(answer))

    def restored():
        code, history = call("GET", f"{base}/history?page=1&pageSize=20", H)
        return next((event for event in history["records"] if event["eventType"] == "fileRestored"), None)

    event = until("it to be back", restored, 180)
    back = in_shoko(name(3))
    check(os.path.exists(home) and not os.path.exists(away), "it is where it was")
    check(links(back["ID"]) == [THIRD], "Shoko has it on the right episode", str(links(back["ID"])))

    undo = f"{base}/links/changes/{event['data']['changeId']}/undo"
    code, answer = call("POST", undo, H, {})
    check(code == 409 and os.path.exists(home), "the only file of an episode is not sent out unasked", f"{code} {answer}")
    code, answer = call("POST", undo, H, {"onlyCopy": True})
    check(code == 200 and os.path.exists(away) and not os.path.exists(home), "undo sends it out again", f"{code} {answer}")
    print("all checks passed")
finally:
    process.terminate()
    process.wait(timeout=20)
