#!/bin/sh
# Dump the whole PostgreSQL database before each deploy (run from src/).
# Keeps the 14 most recent dumps in src/backups/. The deploy waits for this, so
# it compresses lightly (gzip -1: about four times as fast, a third larger);
# the daily dumps (sh/daily-backup.sh) are the small ones.
set -eu
mkdir -p backups
stamp=$(date +%Y%m%d-%H%M%S)
docker compose exec -T db sh -c 'pg_dump -U "$POSTGRES_USER" -d "$POSTGRES_DB" --no-owner' \
  | gzip -1 > "backups/db-$stamp.sql.gz"
ls -1t backups/db-*.sql.gz | tail -n +15 | xargs -r rm -f
echo "backup: backups/db-$stamp.sql.gz"
