#!/bin/sh
set -eu
umask 077

cd /home/johyukjun/Desktop/deploy/unlucky-strike/src
log_dir=/home/johyukjun/Desktop/deploy/logs
mkdir -p "$log_dir"

today=$(date +%F)
docker-compose logs --no-color --timestamps --since=24h \
  > "$log_dir/compose-$today.log" 2>&1

find "$log_dir" -type f -name 'compose-*.log' -mtime +6 -delete