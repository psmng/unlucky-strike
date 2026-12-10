#!/bin/sh
# Dump the whole PostgreSQL database before each deploy (run from src/).
# Keeps the 14 most recent dumps in src/backups/.
set -eu
mkdir -p backups
stamp=$(date +%Y%m%d-%H%M%S)
docker compose exec -T db sh -c 'pg_dump -U "$POSTGRES_USER" -d "$POSTGRES_DB" --no-owner' \
  | gzip > "backups/db-$stamp.sql.gz"
ls -1t backups/db-*.sql.gz | tail -n +15 | xargs -r rm -f
echo "backup: backups/db-$stamp.sql.gz"
