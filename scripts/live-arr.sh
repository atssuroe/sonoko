#!/usr/bin/env bash
# Starts a real Prowlarr (and, with Docker, Sonarr v4) for the live tests: crates/sonoko-prowlarr/tests/live.rs and
# crates/sonoko-api/tests/live_sonarr.rs. Writes the variables they read to <dir>/live-arr.env.
#
#   scripts/live-arr.sh release <dir>   Prowlarr's own Linux build from GitHub (PROWLARR_VERSION); no Sonarr
#   scripts/live-arr.sh docker <dir>    linuxserver.io images (PROWLARR_IMAGE, SONARR_IMAGE), on the host network
#   scripts/live-arr.sh stop <dir>
#
# The tests serve mock indexer feeds on 127.0.0.1, so Prowlarr must run on this host or on its network.
set -euo pipefail

mode=${1:?release, docker or stop}
dir=$(mkdir -p "${2:?a working folder}" && cd "$2" && pwd)
key=0123456789abcdef0123456789abcdef

if [ "$mode" = stop ]; then
  [ -f "$dir/pids" ] && xargs -r kill < "$dir/pids" 2>/dev/null || true
  docker rm -f sonoko-live-prowlarr sonoko-live-sonarr > /dev/null 2>&1 || true
  exit 0
fi

config() { # <folder> <port>
  mkdir -p "$1"
  cat > "$1/config.xml" <<XML
<Config>
  <BindAddress>*</BindAddress>
  <Port>$2</Port>
  <ApiKey>$key</ApiKey>
  <AuthenticationMethod>External</AuthenticationMethod>
  <AuthenticationRequired>DisabledForLocalAddresses</AuthenticationRequired>
  <AnalyticsEnabled>False</AnalyticsEnabled>
  <UpdateMechanism>Docker</UpdateMechanism>
  <LogLevel>info</LogLevel>
</Config>
XML
}


# Registries rate-limit now and then: pull with a few tries before running.
pull() {
  for wait in 0 15 30 60; do
    sleep "$wait"
    docker pull -q "$1" > /dev/null && return 0
  done
  echo "could not pull $1" >&2
  return 1
}

sonarr=""
case "$mode" in
  release)
    version=${PROWLARR_VERSION:-3.1.0.5799}
    if [ ! -x "$dir/Prowlarr/Prowlarr" ]; then
      curl -fsSL -o "$dir/prowlarr.tar.gz" \
        "https://github.com/Prowlarr/Prowlarr/releases/download/v$version/Prowlarr.master.$version.linux-core-x64.tar.gz"
      tar -xzf "$dir/prowlarr.tar.gz" -C "$dir"
    fi
    config "$dir/prowlarr" 9696
    "$dir/Prowlarr/Prowlarr" -nobrowser -data="$dir/prowlarr" > "$dir/prowlarr.log" 2>&1 &
    echo $! > "$dir/pids"
    ;;
  docker)
    config "$dir/prowlarr" 9696
    config "$dir/sonarr" 8989
    ids="-e PUID=$(id -u) -e PGID=$(id -g) -e TZ=Etc/UTC"
    pull "${PROWLARR_IMAGE:-lscr.io/linuxserver/prowlarr:latest}"
    pull "${SONARR_IMAGE:-lscr.io/linuxserver/sonarr:latest}"
    # shellcheck disable=SC2086
    docker run -d --name sonoko-live-prowlarr --network host $ids -v "$dir/prowlarr:/config" \
      "${PROWLARR_IMAGE:-lscr.io/linuxserver/prowlarr:latest}" > /dev/null
    # shellcheck disable=SC2086
    docker run -d --name sonoko-live-sonarr --network host $ids -v "$dir/sonarr:/config" \
      "${SONARR_IMAGE:-lscr.io/linuxserver/sonarr:latest}" > /dev/null
    sonarr=http://127.0.0.1:8989
    ;;
  *) echo "unknown mode: $mode" >&2; exit 2 ;;
esac

up() { curl -sf --noproxy '*' -H "X-Api-Key: $key" "$1/api/$2/system/status" > /dev/null; }
for _ in $(seq 1 120); do
  if up http://127.0.0.1:9696 v1 && { [ -z "$sonarr" ] || up "$sonarr" v3; }; then
    {
      echo "SONOKO_LIVE_PROWLARR_URL=http://127.0.0.1:9696"
      echo "SONOKO_LIVE_PROWLARR_KEY=$key"
      if [ -n "$sonarr" ]; then
        echo "SONOKO_LIVE_SONARR_URL=$sonarr"
        echo "SONOKO_LIVE_SONARR_KEY=$key"
      fi
    } > "$dir/live-arr.env"
    echo "${sonarr:+Sonarr and }Prowlarr: up; variables in $dir/live-arr.env"
    exit 0
  fi
  sleep 2
done
echo "they did not come up" >&2
tail -30 "$dir"/*.log 2>/dev/null || true
[ "$mode" = docker ] && { docker logs sonoko-live-prowlarr 2>&1 | tail -30; docker logs sonoko-live-sonarr 2>&1 | tail -30; }
exit 1
