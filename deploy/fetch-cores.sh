#!/usr/bin/env bash
# Download the libretro cores Domino uses (Linux aarch64 nightlies from the libretro
# buildbot) into a cores folder, as <name>_libretro.so.
#
#   deploy/fetch-cores.sh [--dest DIR] [--force]
#
# DIR defaults to $DISCD_DATA/cores, or /opt/domino/data/cores. Cores already there
# are kept unless --force is given. Each download is checked: the zip must hold exactly the
# expected .so, and it must be a 64-bit ARM ELF library.

set -euo pipefail

BASE_URL="https://buildbot.libretro.com/nightly/linux/aarch64/latest"
CORES=(fceumm snes9x gambatte mgba genesis_plus_gx pcsx_rearmed mupen64plus_next)
DEST="${DISCD_DATA:-/opt/domino/data}/cores"
FORCE=0

while [[ $# -gt 0 ]]; do
    case "$1" in
        --dest) DEST="${2:?--dest needs a folder}"; shift 2 ;;
        --force) FORCE=1; shift ;;
        -h|--help) sed -n '2,10p' "$0"; exit 0 ;;
        *) echo "unknown option: $1" >&2; exit 2 ;;
    esac
done

for tool in curl unzip; do
    command -v "$tool" >/dev/null || { echo "needs $tool (sudo apt install $tool)" >&2; exit 1; }
done

mkdir -p "$DEST"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

is_arm64_elf() {
    # ELF magic, 64-bit class (byte 4 = 2), little endian, e_machine 0xB7 (AArch64) at 18
    local f="$1" hdr
    hdr="$(od -An -tx1 -N20 "$f" | tr -d ' \n')"
    [[ "${hdr:0:8}" == 7f454c46 && "${hdr:8:2}" == 02 && "${hdr:36:4}" == b700 ]]
}

ok=0; skipped=0; failed=()
for core in "${CORES[@]}"; do
    so="${core}_libretro.so"
    if [[ "$core" == mupen64plus_next && -f "$DEST/.mupen64plus_next.gles3" ]]; then
        # built on the Pi for its GLES3 GPU (build-n64-core.sh); the buildbot's links desktop GL
        echo "  $so: Pi-built GLES3 version kept (rebuild with deploy/build-n64-core.sh --force)"
        skipped=$((skipped + 1))
        continue
    fi
    if [[ -f "$DEST/$so" && $FORCE -eq 0 ]]; then
        echo "  $so: already there (use --force to refresh)"
        skipped=$((skipped + 1))
        continue
    fi
    echo "  $so: downloading"
    zip="$TMP/$so.zip"
    if ! curl -fsSL --retry 3 --retry-delay 2 -o "$zip" "$BASE_URL/$so.zip"; then
        echo "    download failed" >&2; failed+=("$core"); continue
    fi
    listing="$(unzip -Z1 "$zip" 2>/dev/null || true)"
    if [[ "$listing" != "$so" ]]; then
        echo "    unexpected zip contents: ${listing:-<unreadable>}" >&2; failed+=("$core"); continue
    fi
    unzip -o -q "$zip" "$so" -d "$TMP"
    if ! is_arm64_elf "$TMP/$so"; then
        echo "    not a 64-bit ARM library" >&2; failed+=("$core"); continue
    fi
    install -m 644 "$TMP/$so" "$DEST/$so.new"
    mv -f "$DEST/$so.new" "$DEST/$so"
    ok=$((ok + 1))
done

echo "cores: $ok downloaded, $skipped kept, ${#failed[@]} failed -> $DEST"
if [[ ${#failed[@]} -gt 0 ]]; then
    echo "failed: ${failed[*]} (try again later; the buildbot is sometimes busy)" >&2
    exit 1
fi
