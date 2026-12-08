#!/bin/bash
# Daily PostgreSQL dump, run by the `backup` service in docker-compose.yml
# (postgres:19 image, so pg_dump matches the server version).
#
# Writes /backups/daily-YYYYMMDD-HHMMSS.sql.gz (src/backups on the host) every
# day at BACKUP_AT_UTC (default 19:30 UTC = 04:30 KST, after the 03:00 KST data
# jobs) and keeps BACKUP_KEEP_DAYS days of them. If the newest daily dump is
# more than a day old when the service starts (the Pi was off at that time),
# one is taken right away. Deploy-time dumps (db-*.sql.gz, backup.sh) are
# separate and untouched. The Mac copies daily dumps off the SD card with
# sh/pull-backups-mac.sh.
set -euo pipefail

AT="${BACKUP_AT_UTC:-19:30}"
KEEP_DAYS="${BACKUP_KEEP_DAYS:-14}"
DIR=/backups
export PGPASSWORD="${POSTGRES_PASSWORD:-}"

trap 'exit 0' TERM INT

dump() {
    local stamp tmp
    stamp=$(date -u +%Y%m%d-%H%M%S)
    tmp="$DIR/.daily-$stamp.sql.gz.tmp"
    if pg_dump -h db -U "$POSTGRES_USER" -d "$POSTGRES_DB" --no-owner | gzip > "$tmp" && gzip -t "$tmp"; then
        chmod 644 "$tmp"
        mv "$tmp" "$DIR/daily-$stamp.sql.gz"
        echo "backup: daily-$stamp.sql.gz ($(du -h "$DIR/daily-$stamp.sql.gz" | cut -f1))"
    else
        rm -f "$tmp"
        echo "backup failed" >&2
    fi
    find "$DIR" -maxdepth 1 -name 'daily-*.sql.gz' -mtime +"$((KEEP_DAYS - 1))" -delete
}

mkdir -p "$DIR"

# Catch up after downtime: no daily dump in the last 24 hours.
if [ -z "$(find "$DIR" -maxdepth 1 -name 'daily-*.sql.gz' -mmin -1440 -print -quit)" ]; then
    sleep 60 & wait $!   # let the database finish starting
    dump
fi

while :; do
    now=$(date -u +%s)
    next=$(date -u -d "today $AT" +%s)
    if [ "$next" -le "$now" ]; then
        next=$(date -u -d "tomorrow $AT" +%s)
    fi
    sleep "$((next - now))" & wait $!
    dump
done
