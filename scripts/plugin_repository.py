#!/usr/bin/env python3
"""Adds a plugin release to plugin/repository.json, the Shoko plugin repository manifest.

    python3 scripts/plugin_repository.py <repository.json> <archive.zip> <tag> <source revision> <archive url>

The release's version comes from the tag (v0.2.0 -> 0.2.0) and its Abstractions version from the plugin's csproj.
A release of the same version is replaced. Newest releases come first.
"""

import datetime
import hashlib
import json
import os
import re
import sys
import zipfile

manifest_path, archive, tag, revision, url = sys.argv[1:6]
version = tag.removeprefix("v")
csproj = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "plugin", "src", "Sonoko.Plugin", "Sonoko.Plugin.csproj")
abstraction = re.search(r'Include="Shoko.Abstractions" Version="([^"]+)"', open(csproj, encoding="utf-8").read()).group(1)

with open(archive, "rb") as handle:
    checksum = hashlib.sha256(handle.read()).hexdigest()
with zipfile.ZipFile(archive) as packed:
    unpacked = sum(entry.file_size for entry in packed.infolist())

with open(manifest_path, encoding="utf-8") as handle:
    packages = json.load(handle)
package = packages[0]
release = {
    "version": version,
    "tag": tag,
    "source_revision": revision,
    "released_at": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
    "channel": "Stable",
    "release_notes": f"See {url.split('/releases/download/')[0]}/releases/tag/{tag}",
    "archives": [
        {
            "runtime": "any",
            "abstraction": abstraction,
            "url": url,
            "checksum": f"sha256:{checksum}",
            "packed_size": os.path.getsize(archive),
            "unpacked_size": unpacked,
        }
    ],
}
others = [old for old in package["releases"] if old["version"] != version]
key = lambda entry: [int(part) for part in re.findall(r"\d+", entry["version"])]
package["releases"] = sorted(others + [release], key=key, reverse=True)
with open(manifest_path, "w", encoding="utf-8") as handle:
    json.dump(packages, handle, indent=2, ensure_ascii=False)
    handle.write("\n")
print(f"{package['name']} {version}: sha256:{checksum}, {len(package['releases'])} release(s)")
