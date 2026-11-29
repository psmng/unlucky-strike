#!/bin/sh
set -eu
umask 077

script_dir=$(CDPATH= cd "$(dirname "$0")" && pwd)
compose_dir=$(CDPATH= cd "$script_dir/.." && pwd)
repo_dir=$(CDPATH= cd "$compose_dir/.." && pwd)
log_dir="$repo_dir/../logs"

if ! docker compose version >/dev/null 2>&1; then
    printf '%s\n' "Docker Compose v2 (docker compose) is required." >&2
    exit 1
fi

mkdir -p "$log_dir"

today=$(date +%F)
cd "$compose_dir"
docker compose logs --no-color --timestamps --since=24h \
  > "$log_dir/compose-$today.log" 2>&1

find "$log_dir" -type f -name 'compose-*.log' -mtime +6 -delete