#!/usr/bin/env bash
# Update the console's software on the Pi.
#
#   sudo bash deploy/update.sh            rebuild from this repo (git pull first if it's a clone)
#   sudo bash deploy/update.sh path/to/discd   install a discd binary built elsewhere (aarch64)
#
# The new binary is checked, swapped in atomically, and the service restarted; the old one
# is kept as discd.prev (sudo bash deploy/update.sh --rollback puts it back).

set -euo pipefail

PREFIX=/opt/domino
BIN="$PREFIX/bin/discd"
step() { printf '\n\033[1m==> %s\033[0m\n' "$*"; }
die()  { printf '\033[31merror:\033[0m %s\n' "$*" >&2; exit 1; }

[[ $EUID -eq 0 ]] || die "run with sudo"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$SCRIPT_DIR/.." && pwd)"

if [[ "${1:-}" == "--rollback" ]]; then
    [[ -x "$BIN.prev" ]] || die "no previous version at $BIN.prev"
    step "Rolling back"
    cp -f "$BIN" "$BIN.rollback-from" 2>/dev/null || true
    mv -f "$BIN.prev" "$BIN"
    systemctl restart discd
    echo "restored the previous discd"
    exit 0
fi

if [[ -n "${1:-}" ]]; then
    NEW="$(realpath "$1")"
else
    [[ -d "$REPO/discd" ]] || die "no discd source next to this script; pass a binary instead"
    BUILD_USER="${SUDO_USER:-}"
    [[ -n "$BUILD_USER" && "$BUILD_USER" != root ]] || die "run as a normal user with sudo, or pass a binary"
    if [[ -d "$REPO/.git" ]]; then
        step "git pull"
        sudo -u "$BUILD_USER" -H git -C "$REPO" pull --ff-only
    fi
    step "Building discd --release"
    sudo -u "$BUILD_USER" -H bash -lc "cd '$REPO/discd' && PKG_CONFIG_PATH=/usr/local/lib/pkgconfig:\${PKG_CONFIG_PATH:-} \$HOME/.cargo/bin/cargo build --release"
    NEW="$REPO/discd/target/release/discd"
fi

[[ -x "$NEW" ]] || die "$NEW is not an executable"
file "$NEW" | grep -q "ARM aarch64" || die "$NEW is not a 64-bit ARM program"

step "Installing"
install -o root -g root -m 755 "$NEW" "$BIN.new"
[[ -x "$BIN" ]] && cp -f "$BIN" "$BIN.prev"
mv -f "$BIN.new" "$BIN"
# keep the service file and helper scripts current too, when updating from the repo
if [[ -f "$SCRIPT_DIR/discd.service" ]] && ! cmp -s "$SCRIPT_DIR/discd.service" /etc/systemd/system/discd.service; then
    install -m 644 "$SCRIPT_DIR/discd.service" /etc/systemd/system/discd.service
    systemctl daemon-reload
    echo "updated discd.service"
fi
for s in update.sh backup-saves.sh; do
    [[ -f "$SCRIPT_DIR/$s" ]] && install -m 755 "$SCRIPT_DIR/$s" "$PREFIX/bin/$s"
done

step "Restarting (the running game saves first)"
systemctl restart discd
sleep 2
if systemctl is-active --quiet discd; then
    echo "discd is running the new version"
else
    echo "discd did not start; rolling back" >&2
    [[ -x "$BIN.prev" ]] && mv -f "$BIN.prev" "$BIN" && systemctl restart discd
    journalctl -u discd -n 30 --no-pager >&2
    exit 1
fi
