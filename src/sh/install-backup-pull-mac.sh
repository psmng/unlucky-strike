#!/bin/sh
# One-time setup on the Mac: copy the Pi's daily DB dumps here every day.
#   sh src/sh/install-backup-pull-mac.sh
# Asks for the Pi's ssh address and backup folder, saves them in
# ~/.config/unluckystrike/backup.env, installs a launchd job that runs
# pull-backups-mac.sh at 09:30, 13:30 and 21:30 (a run missed while the Mac
# sleeps happens on wake; copies are incremental, so extra runs cost nothing),
# then runs it once. Safe to run again to change the settings.
set -eu

here=$(CDPATH= cd "$(dirname "$0")" && pwd)
app_dir="$HOME/Library/Application Support/unluckystrike"
config_dir="$HOME/.config/unluckystrike"
config="$config_dir/backup.env"
label="com.unluckystrike.pull-backups"
plist="$HOME/Library/LaunchAgents/$label.plist"
log="$HOME/Library/Logs/unluckystrike-backup.log"

[ "$(uname)" = "Darwin" ] || { echo "This script is for macOS." >&2; exit 1; }

PI="" PI_PORT="22" PI_BACKUPS="" DEST="$HOME/Backups/unluckystrike" KEEP_DAYS="60"
# shellcheck disable=SC1090
[ -f "$config" ] && . "$config"

ask() { # ask <prompt> <current value>
    printf '%s [%s]: ' "$1" "$2" >&2
    read -r answer
    printf '%s' "${answer:-$2}"
}
PI=$(ask "Pi ssh address (user@host)" "$PI")
PI_PORT=$(ask "Pi ssh port" "$PI_PORT")
PI_BACKUPS=$(ask "Backup folder on the Pi (…/unlucky-strike/src/backups)" "$PI_BACKUPS")
DEST=$(ask "Folder on this Mac" "$DEST")
KEEP_DAYS=$(ask "Days to keep on this Mac" "$KEEP_DAYS")

mkdir -p "$config_dir" "$app_dir" "$HOME/Library/LaunchAgents" "$DEST"
umask 077
cat > "$config" <<EOF
PI="$PI"
PI_PORT="$PI_PORT"
PI_BACKUPS="$PI_BACKUPS"
DEST="$DEST"
KEEP_DAYS="$KEEP_DAYS"
EOF
umask 022
cp "$here/pull-backups-mac.sh" "$app_dir/pull-backups.sh"
chmod 755 "$app_dir/pull-backups.sh"

# The job runs without a terminal, so ssh must log in with a key.
if ! ssh -p "$PI_PORT" -o BatchMode=yes -o ConnectTimeout=10 "$PI" true 2>/dev/null; then
    echo "ssh to $PI needs a password. Setting up a key (enter the Pi password once):"
    [ -f "$HOME/.ssh/id_ed25519" ] || ssh-keygen -t ed25519 -N "" -f "$HOME/.ssh/id_ed25519"
    ssh-copy-id -i "$HOME/.ssh/id_ed25519.pub" -p "$PI_PORT" "$PI"
fi

cat > "$plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>$label</string>
  <key>ProgramArguments</key>
  <array><string>/bin/sh</string><string>$app_dir/pull-backups.sh</string></array>
  <key>StartCalendarInterval</key>
  <array>
    <dict><key>Hour</key><integer>9</integer><key>Minute</key><integer>30</integer></dict>
    <dict><key>Hour</key><integer>13</integer><key>Minute</key><integer>30</integer></dict>
    <dict><key>Hour</key><integer>21</integer><key>Minute</key><integer>30</integer></dict>
  </array>
  <key>StandardOutPath</key><string>$log</string>
  <key>StandardErrorPath</key><string>$log</string>
</dict>
</plist>
EOF

launchctl bootout "gui/$(id -u)/$label" 2>/dev/null || true
launchctl bootstrap "gui/$(id -u)" "$plist"
echo "Installed $label. Log: $log"
echo "Running it once now:"
/bin/sh "$app_dir/pull-backups.sh"
