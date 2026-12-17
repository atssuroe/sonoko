#!/bin/sh
# Runs Sonoko as PUID:PGID (default 1000:1000), owning /config, never as root.
set -eu

PUID=${PUID:-1000}
PGID=${PGID:-1000}
if [ "$(id -u)" = "0" ]; then
  if [ "$PUID" = "0" ] || [ "$PGID" = "0" ]; then
    echo "Sonoko does not run as root: set PUID and PGID to another user" >&2
    exit 1
  fi
  mkdir -p "$SONOKO_CONFIG_DIR"
  # Only what is not already theirs, so a large /config is not walked on every start.
  find "$SONOKO_CONFIG_DIR" \( ! -user "$PUID" -o ! -group "$PGID" \) -exec chown "$PUID:$PGID" {} + 2>/dev/null || true
  exec su-exec "$PUID:$PGID" "$@"
fi
exec "$@"
