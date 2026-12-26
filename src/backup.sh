#!/bin/sh
# Dump the whole PostgreSQL database before each deploy (run from src/).
# Keeps the 3 most recent dumps in src/backups/: enough to get back to the
# state before a bad deploy even after two more deploys to fix it. Older states
# come from the daily dumps (sh/daily-backup.sh, 14 days).
# The deploy waits for this, so it compresses lightly (gzip -1: about four
# times as fast, a third larger); the daily dumps are the small ones.
# A failed dump stops the deploy and removes nothing.
set -eu
KEEP=3
mkdir -p backups
file="backups/db-$(date +%Y%m%d-%H%M%S).sql.gz"
tmp="$file.tmp"
trap 'rm -f "$tmp"' EXIT
# Compressed inside the container: its bash has pipefail, so a pg_dump that
# fails halfway is an error here (this script's sh may not have it).
docker compose exec -T db bash -c 'set -o pipefail; pg_dump -U "$POSTGRES_USER" -d "$POSTGRES_DB" --no-owner | gzip -1' > "$tmp"
gzip -t "$tmp"
mv "$tmp" "$file"
ls -1t backups/db-*.sql.gz | tail -n +$((KEEP + 1)) | xargs -r rm -f
echo "backup: $file"
