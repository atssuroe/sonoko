#!/usr/bin/env bash
# Starts a real qBittorrent and SABnzbd for the live contract tests (crates/sonoko-clients/tests/live.rs) and
# writes the variables those tests read to <dir>/live.env.
#
#   scripts/live-clients.sh apt <dir>      Ubuntu's qbittorrent-nox and sabnzbdplus (installed if missing)
#   scripts/live-clients.sh docker <dir>   linuxserver.io images (QBIT_IMAGE, SAB_IMAGE); downloads go to /downloads
#   scripts/live-clients.sh stop <dir>
#
# Then: set -a; . <dir>/live.env; set +a; cargo test -p sonoko-clients --test live
set -euo pipefail

mode=${1:?apt, docker or stop}
dir=$(mkdir -p "${2:?a working folder}" && cd "$2" && pwd)
qbit_port=18991
sab_port=18992
sab_key=0123456789abcdef0123456789abcdef

if [ "$mode" = stop ]; then
  [ -f "$dir/pids" ] && xargs -r kill < "$dir/pids" 2>/dev/null || true
  docker rm -f sonoko-live-qbit sonoko-live-sab >/dev/null 2>&1 || true
  exit 0
fi

if [ "$mode" = docker ]; then
  downloads=/downloads
  [ -w "$downloads" ] || { sudo mkdir -p "$downloads" && sudo chown "$(id -u):$(id -g)" "$downloads"; }
else
  downloads=$dir/downloads
fi
mkdir -p "$downloads" "$dir/qbit/qBittorrent/config" "$dir/sab"

# qBittorrent: user admin, password adminadmin (PBKDF2, as qBittorrent stores it), no CSRF or host checks.
hash=$(python3 - <<'PY'
import base64, hashlib, os
salt = os.urandom(16)
key = hashlib.pbkdf2_hmac("sha512", b"adminadmin", salt, 100000, 64)
print(f"{base64.b64encode(salt).decode()}:{base64.b64encode(key).decode()}")
PY
)
cat > "$dir/qbit/qBittorrent/config/qBittorrent.conf" <<CONF
[LegalNotice]
Accepted=true

[BitTorrent]
Session\DefaultSavePath=$downloads/qbit
Session\Port=36881

[Preferences]
WebUI\Port=$qbit_port
WebUI\Username=admin
WebUI\Password_PBKDF2="@ByteArray($hash)"
WebUI\LocalHostAuth=true
WebUI\HostHeaderValidation=false
WebUI\CSRFProtection=false
CONF

cat > "$dir/sab/sabnzbd.ini" <<INI
__version__ = 19
[misc]
api_key = $sab_key
nzb_key = fedcba9876543210fedcba9876543210
host = 0.0.0.0
port = $sab_port
download_dir = $downloads/sab/incomplete
complete_dir = $downloads/sab/complete
check_new_rel = 0
auto_browser = 0
host_whitelist = ,
inet_exposure = 4
[categories]
[[*]]
name = *
[[sonoko]]
name = sonoko
dir = sonoko
INI


# Registries rate-limit now and then: pull with a few tries before running.
pull() {
  for wait in 0 15 30 60; do
    sleep "$wait"
    docker pull -q "$1" > /dev/null && return 0
  done
  echo "could not pull $1" >&2
  return 1
}

if [ "$mode" = apt ]; then
  command -v qbittorrent-nox >/dev/null && command -v sabnzbdplus >/dev/null ||
    sudo apt-get install -y -q qbittorrent-nox sabnzbdplus python3-sabctools
  : > "$dir/pids"
  qbittorrent-nox --profile="$dir/qbit" > "$dir/qbit.log" 2>&1 &
  echo $! >> "$dir/pids"
  # sabnzbdplus needs the Python its sabctools module was built for.
  python=python3
  for candidate in python3 python3.12 python3.13; do
    if command -v "$candidate" >/dev/null && "$candidate" -c "import sabctools.sabctools" 2>/dev/null; then python=$candidate; break; fi
  done
  (cd "$dir" && exec "$python" -OO "$(command -v sabnzbdplus)" -f "$dir/sab/sabnzbd.ini" -b 0 > "$dir/sab.log" 2>&1) &
  echo $! >> "$dir/pids"
elif [ "$mode" = docker ]; then
  ids="-e PUID=$(id -u) -e PGID=$(id -g) -e TZ=Etc/UTC"
  # The image runs qBittorrent with its configuration in /config/qBittorrent/qBittorrent.conf (older images:
  # /config/qBittorrent/config/qBittorrent.conf, the --profile layout); both get the file.
  mkdir -p "$dir/qbit-config/qBittorrent/config"
  cp "$dir/qbit/qBittorrent/config/qBittorrent.conf" "$dir/qbit-config/qBittorrent/qBittorrent.conf"
  cp "$dir/qbit/qBittorrent/config/qBittorrent.conf" "$dir/qbit-config/qBittorrent/config/qBittorrent.conf"
  pull "${QBIT_IMAGE:-lscr.io/linuxserver/qbittorrent:latest}"
  pull "${SAB_IMAGE:-lscr.io/linuxserver/sabnzbd:latest}"
  # shellcheck disable=SC2086
  docker run -d --name sonoko-live-qbit $ids -e WEBUI_PORT=$qbit_port -p $qbit_port:$qbit_port \
    -v "$dir/qbit-config:/config" -v "$downloads:$downloads" "${QBIT_IMAGE:-lscr.io/linuxserver/qbittorrent:latest}" >/dev/null
  # shellcheck disable=SC2086
  docker run -d --name sonoko-live-sab $ids -p $sab_port:$sab_port \
    -v "$dir/sab:/config" -v "$downloads:$downloads" "${SAB_IMAGE:-lscr.io/linuxserver/sabnzbd:latest}" >/dev/null
else
  echo "unknown mode: $mode" >&2
  exit 2
fi

for _ in $(seq 1 90); do
  # Signed in when a session cookie comes back (qBittorrent 4 also answers "Ok.", 5.2 and later may not).
  if curl -s -D - -o /dev/null --noproxy '*' -d "username=admin&password=adminadmin" "http://127.0.0.1:$qbit_port/api/v2/auth/login" |
    grep -qi '^set-cookie: \(QBT_\)\?SID' &&
    curl -sf --noproxy '*' "http://127.0.0.1:$sab_port/api?mode=version&output=json" | grep -q version; then
    cat > "$dir/live.env" <<ENV
SONOKO_LIVE_QBIT_URL=http://127.0.0.1:$qbit_port
SONOKO_LIVE_QBIT_USER=admin
SONOKO_LIVE_QBIT_PASS=adminadmin
SONOKO_LIVE_SAB_URL=http://127.0.0.1:$sab_port
SONOKO_LIVE_SAB_KEY=$sab_key
ENV
    echo "qBittorrent on $qbit_port and SABnzbd on $sab_port are up; variables in $dir/live.env"
    exit 0
  fi
  sleep 2
done
echo "the clients did not come up" >&2
curl -s -i --noproxy '*' -d "username=admin&password=adminadmin" "http://127.0.0.1:$qbit_port/api/v2/auth/login" || true
curl -s -i --noproxy '*' "http://127.0.0.1:$sab_port/api?mode=version&output=json" || true
tail -20 "$dir"/*.log 2>/dev/null || true
[ "$mode" = docker ] && docker logs sonoko-live-qbit 2>&1 | tail -20 && docker logs sonoko-live-sab 2>&1 | tail -20
exit 1
