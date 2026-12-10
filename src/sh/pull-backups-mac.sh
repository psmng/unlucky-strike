#!/bin/sh
# Copy the Raspberry Pi's daily database dumps (src/backups/daily-*.sql.gz)
# to this Mac, so a dead SD card does not take the backups with it.
# Run every day by launchd; install with sh/install-backup-pull-mac.sh
# (see docs/backup.md).
#
# Settings: ~/.config/unluckystrike/backup.env
#   PI=pi@192.168.0.10          ssh user@host of the Raspberry Pi
#   PI_PORT=22
#   PI_BACKUPS=/J-Framework/unlucky-strike/src/backups
#   DEST="$HOME/Backups/unluckystrike"
#   KEEP_DAYS=60                days of dumps kept on the Mac
set -eu

CONFIG="${UNLUCKYSTRIKE_BACKUP_CONFIG:-$HOME/.config/unluckystrike/backup.env}"
# shellcheck disable=SC1090
. "$CONFIG"
: "${PI:?PI is not set in $CONFIG}"
: "${PI_BACKUPS:?PI_BACKUPS is not set in $CONFIG}"
PI_PORT="${PI_PORT:-22}"
DEST="${DEST:-$HOME/Backups/unluckystrike}"
KEEP_DAYS="${KEEP_DAYS:-60}"

mkdir -p "$DEST"
echo "$(date '+%Y-%m-%d %H:%M:%S') pulling from $PI:$PI_BACKUPS"

# BatchMode: fail instead of asking for a password (needs an ssh key on the Pi).
rsync -a --partial --include='daily-*.sql.gz' --exclude='*' \
    -e "ssh -p $PI_PORT -o BatchMode=yes -o ConnectTimeout=20" \
    "$PI:$PI_BACKUPS/" "$DEST/"

# The Pi keeps 14 days; keep a longer history here.
find "$DEST" -maxdepth 1 -name 'daily-*.sql.gz' -mtime +"$KEEP_DAYS" -delete

newest=$(ls -1t "$DEST"/daily-*.sql.gz 2>/dev/null | head -n 1)
if [ -z "$newest" ]; then
    echo "no backups copied yet" >&2
    exit 1
fi
if ! gzip -t "$newest"; then
    echo "newest backup is damaged: $newest" >&2
    exit 1
fi
echo "ok: $(ls -1 "$DEST"/daily-*.sql.gz | wc -l | tr -d ' ') dumps, newest $(basename "$newest")"
