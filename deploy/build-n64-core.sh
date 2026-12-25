#!/usr/bin/env bash
# Build the N64 core (mupen64plus-next) for the Pi 5's GPU: OpenGL ES 3 through Mesa.
#
#   bash deploy/build-n64-core.sh --dest /opt/domino/data/cores [--force]
#
# Why: the buildbot's generic aarch64 build links desktop OpenGL (libGL.so.1). discd can
# drive that too, but the Pi's driver is happiest with GLES, which is what the console was
# designed around. This builds platform=rpi5_64-mesa with FORCE_GLES3=1 (Cortex-A76
# tuning, the aarch64 dynarec, -lGLESv2) from a pinned commit, checks the result really
# links GLES, and swaps it in over mupen64plus_next_libretro.so. Takes ~10-15 minutes.
# Needs: build-essential git libgles-dev libegl-dev zlib1g-dev (setup-pi.sh installs them).

set -euo pipefail

REPO_URL="https://github.com/libretro/mupen64plus-libretro-nx.git"
COMMIT="8623e490a8773fcb6c10f424cebbdb0ac44e88ea"   # develop, 2026-11-24
DEST="${DISCD_DATA:-/opt/domino/data}/cores"
FORCE=0
SRC="${XDG_CACHE_HOME:-$HOME/.cache}/domino/mupen64plus-libretro-nx"

while [[ $# -gt 0 ]]; do
    case "$1" in
        --dest) DEST="$2"; shift 2 ;;
        --force) FORCE=1; shift ;;
        -h|--help) sed -n '2,12p' "$0"; exit 0 ;;
        *) echo "unknown option: $1" >&2; exit 2 ;;
    esac
done

OUT="$DEST/mupen64plus_next_libretro.so"
MARK="$DEST/.mupen64plus_next.gles3"     # records which commit the installed core came from

if [[ $FORCE -eq 0 && -f "$OUT" && -f "$MARK" && "$(cat "$MARK")" == "$COMMIT" ]]; then
    echo "N64 core (GLES3, $COMMIT) already installed"
    exit 0
fi
[[ "$(uname -m)" == aarch64 ]] || { echo "build this on the Pi (aarch64)" >&2; exit 1; }

echo "==> fetching mupen64plus-libretro-nx @ ${COMMIT:0:12}"
mkdir -p "$(dirname "$SRC")"
if [[ ! -d "$SRC/.git" ]]; then
    git clone --filter=blob:none "$REPO_URL" "$SRC"
fi
git -C "$SRC" fetch --quiet origin "$COMMIT" || git -C "$SRC" fetch --quiet origin
git -C "$SRC" checkout --quiet --force "$COMMIT"
git -C "$SRC" submodule update --init --recursive --quiet || true

echo "==> building (platform=rpi5_64-mesa, GLES3); this takes a while"
make -C "$SRC" clean >/dev/null 2>&1 || true
make -C "$SRC" -j"$(nproc)" platform=rpi5_64-mesa FORCE_GLES3=1

BUILT="$SRC/mupen64plus_next_libretro.so"
[[ -f "$BUILT" ]] || { echo "build finished but $BUILT is missing" >&2; exit 1; }

# it must be a 64-bit ARM library that links GLES, not desktop GL
file "$BUILT" | grep -q "ARM aarch64" || { echo "built core is not aarch64" >&2; exit 1; }
NEEDED="$(readelf -d "$BUILT" | awk '/NEEDED/ {print $5}' | tr -d '[]')"
echo "$NEEDED" | grep -q '^libGLESv2' || { echo "built core doesn't link libGLESv2:"; echo "$NEEDED"; exit 1; } >&2
if echo "$NEEDED" | grep -q '^libGL\.so'; then
    echo "built core links desktop libGL; refusing to install it" >&2
    exit 1
fi

mkdir -p "$DEST"
install -m 644 "$BUILT" "$OUT.new"
mv -f "$OUT.new" "$OUT"
echo "$COMMIT" > "$MARK"
echo "==> installed $OUT (GLES3)"
