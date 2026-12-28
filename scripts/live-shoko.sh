#!/usr/bin/env bash
# Builds and starts a real Shoko Server 6.0.1 with Sonoko's companion plugin, for scripts/live_shoko_check.py.
# AniDB is never contacted: the anime come from Shoko's own AniDB cache (fixtures/shoko-live, made up).
#
#   scripts/live-shoko.sh start <dir>   build (once), start, set up; writes <dir>/live-shoko.env
#   scripts/live-shoko.sh stop <dir>
#
# SHOKO_BUNDLE_PLUGINS=true bundles the plugins official builds carry, TMDB's among them (needs the network).
# SHOKO_SRC=<checkout> builds from that folder instead of cloning ShokoServer at SHOKO_TAG (default v6.0.1).
set -euo pipefail

mode=${1:?start or stop}
dir=$(mkdir -p "${2:?a working folder}" && cd "$2" && pwd)
repo=$(cd "$(dirname "$0")/.." && pwd)
port=8111
api="http://127.0.0.1:$port/api"

if [ "$mode" = stop ]; then
  [ -f "$dir/shoko.pid" ] && kill "$(cat "$dir/shoko.pid")" 2>/dev/null || true
  exit 0
fi
[ "$mode" = start ] || { echo "unknown mode: $mode" >&2; exit 2; }

if [ ! -f "$dir/build/Shoko.CLI.dll" ]; then
  src=${SHOKO_SRC:-$dir/src}
  if [ -z "${SHOKO_SRC:-}" ] && [ ! -d "$src" ]; then
    git clone -q --depth 1 --branch "${SHOKO_TAG:-v6.0.1}" https://github.com/ShokoAnime/ShokoServer.git "$src"
  fi
  # A copy, so the build leaves the checkout alone.
  rm -rf "$dir/build-src" && mkdir -p "$dir/build-src"
  (cd "$src" && tar --exclude=.git -cf - .) | (cd "$dir/build-src" && tar xf -)
  dotnet build -c Release -r linux-x64 -f net10.0 -o "$dir/build" "$dir/build-src/Shoko.CLI/Shoko.CLI.csproj" \
    "/p:ShokoBundleReleasedPlugins=${SHOKO_BUNDLE_PLUGINS:-false}" > "$dir/build.log" 2>&1 || { tail -30 "$dir/build.log"; exit 1; }
fi

dotnet build "$repo/plugin/Sonoko.Plugin.slnx" -c Release > "$dir/plugin-build.log" 2>&1 || { tail -30 "$dir/plugin-build.log"; exit 1; }
home=$dir/home
rm -rf "$home" "$dir/drop" "$dir/library"
mkdir -p "$home/plugins/Sonoko" "$home/Anime_HTTP" "$dir/drop" "$dir/library"
cp "$repo"/plugin/src/Sonoko.Plugin/bin/Release/net10.0/* "$home/plugins/Sonoko/"
cp "$repo"/fixtures/shoko-live/AnimeDoc_*.xml "$home/Anime_HTTP/"

(cd "$dir/build" && SHOKO_HOME=$home exec dotnet Shoko.CLI.dll > "$dir/shoko.log" 2>&1) &
echo $! > "$dir/shoko.pid"

wait_for() { # <what> <grep pattern> <url>
  for _ in $(seq 1 120); do
    curl -sf --noproxy '*' "$3" 2>/dev/null | grep -q "$2" && return 0
    sleep 1
  done
  echo "Shoko did not get to: $1" >&2
  tail -30 "$dir/shoko.log" >&2
  exit 1
}
json() { curl -sf --noproxy '*' -H "content-type: application/json" "$@"; }

wait_for "setup" '"Waiting"' "$api/v3/Init/Status"
# Shoko will not start without AniDB credentials; these are placeholders. AniDB itself is pointed at a closed local
# port, so it is never contacted, even where the network allows it: Shoko falls back to its AniDB cache, and a test
# never sends a made-up login to AniDB.
nowhere=http://127.0.0.1:9
json -X PATCH -d "[
  {\"op\":\"replace\",\"path\":\"/AniDb/Username\",\"value\":\"sonoko-test\"},
  {\"op\":\"replace\",\"path\":\"/AniDb/Password\",\"value\":\"not-a-real-password\"},
  {\"op\":\"replace\",\"path\":\"/AniDb/HTTPServerUrl\",\"value\":\"$nowhere\"},
  {\"op\":\"replace\",\"path\":\"/AniDb/UDPServerAddress\",\"value\":\"127.0.0.1\"},
  {\"op\":\"replace\",\"path\":\"/AniDb/UDPServerPort\",\"value\":9},
  {\"op\":\"replace\",\"path\":\"/AniDb/ImageCdnUrl\",\"value\":\"$nowhere/\"},
  {\"op\":\"replace\",\"path\":\"/AniDb/TitleCacheUrl\",\"value\":\"$nowhere/anime-titles.xml.gz\"}
]" "$api/v3/Settings" > /dev/null
json -d '{"Username":"admin","Password":"shoko-admin"}' "$api/v3/Init/DefaultUser" > /dev/null
curl -sf --noproxy '*' -X POST "$api/v3/Init/CompleteSetup" > /dev/null
wait_for "started" '"Started"' "$api/v3/Init/Status"

key=$(json -d '{"user":"admin","pass":"shoko-admin","device":"sonoko-live"}' "$api/auth" | python3 -c 'import json,sys; print(json.load(sys.stdin)["apikey"])')
for folder in "Drop:$dir/drop:Source" "Library:$dir/library:Destination"; do
  IFS=: read -r name path kind <<< "$folder"
  json -H "apikey: $key" -d "{\"Name\":\"$name\",\"Path\":\"$path\",\"DropFolderType\":\"$kind\",\"WatchForNewFiles\":true}" \
    "$api/v3/ManagedFolder" > /dev/null
done
# The first anime, from the cache, as a series; the plugin then asks Shoko for its sequel (also in the cache).
json -X POST -H "apikey: $key" "$api/v3/Series/AniDB/990001/Refresh?cacheOnly=true&createSeriesEntry=true&immediate=true" > /dev/null

cat > "$dir/live-shoko.env" <<ENV
SONOKO_LIVE_SHOKO_URL=http://127.0.0.1:$port
SONOKO_LIVE_SHOKO_KEY=$key
SONOKO_LIVE_SHOKO_DROP=$dir/drop
SONOKO_LIVE_SHOKO_LIBRARY=$dir/library
ENV
echo "Shoko $(curl -s --noproxy '*' "$api/v3/Init/Version" | python3 -c 'import json,sys; print(json.load(sys.stdin)["Server"]["Version"])') is up on $port; variables in $dir/live-shoko.env"
