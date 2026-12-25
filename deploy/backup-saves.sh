#!/usr/bin/env bash
# Back up everything that can't be re-downloaded: save states, battery saves, today's
# time ledgers, console.toml (players and discs) and discd.toml.
#
#   deploy/backup-saves.sh [DEST_DIR] [--keep N]
#
# Writes DEST_DIR/domino-YYYYmmdd-HHMMSS.tar.gz (default DEST_DIR: ~/domino-backups)
# and keeps the newest N backups (default 14). Games and cores are not included.
# Restore:  sudo systemctl stop discd
#           sudo tar -xzf <backup> -C /opt/domino/data && sudo chown -R disc:disc /opt/domino/data
#           sudo systemctl start discd
# Nightly, as root:  echo '30 3 * * * root /opt/domino/bin/backup-saves.sh /var/backups/domino' | sudo tee /etc/cron.d/domino-backup

set -euo pipefail

DATA="${DISCD_DATA:-/opt/domino/data}"
DEST="$HOME/domino-backups"
KEEP=14
while [[ $# -gt 0 ]]; do
    case "$1" in
        --keep) KEEP="${2:?--keep needs a number}"; shift 2 ;;
        -h|--help) sed -n '2,13p' "$0"; exit 0 ;;
        *) DEST="$1"; shift ;;
    esac
done
[[ "$KEEP" =~ ^[0-9]+$ && "$KEEP" -ge 1 ]] || { echo "--keep must be a positive number" >&2; exit 2; }
[[ -d "$DATA" ]] || { echo "no data folder at $DATA" >&2; exit 1; }

mkdir -p "$DEST"
items=()
for f in saves console.toml discd.toml; do
    [[ -e "$DATA/$f" ]] && items+=("$f")
done
[[ ${#items[@]} -gt 0 ]] || { echo "nothing to back up in $DATA" >&2; exit 1; }

out="$DEST/domino-$(date +%Y%m%d-%H%M%S).tar.gz"
# save files are replaced by rename, never half-written, so a live backup is consistent
tar -czf "$out.part" -C "$DATA" --exclude='*.tmp' "${items[@]}"
mv -f "$out.part" "$out"
echo "backed up ${items[*]} -> $out ($(du -h "$out" | cut -f1))"

# keep the newest $KEEP
mapfile -t old < <(ls -1t "$DEST"/domino-*.tar.gz 2>/dev/null | tail -n +$((KEEP + 1)))
if [[ ${#old[@]} -gt 0 ]]; then
    rm -f -- "${old[@]}"
    echo "removed ${#old[@]} old backup(s)"
fi
