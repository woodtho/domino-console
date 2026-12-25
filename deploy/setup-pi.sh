#!/usr/bin/env bash
# Domino: turn a fresh Raspberry Pi 5 (Raspberry Pi OS Lite 64-bit) into the console.
#
#   git clone <this repo> ~/domino      (or copy the folder over)
#   cd ~/domino && sudo bash deploy/setup-pi.sh
#
# Safe to run again: every step checks before it changes anything. It:
#   1. installs packages (SDL3 from apt, or builds it from source if apt has none)
#   2. installs Rust for the user who ran sudo, and builds discd --release
#   3. turns on I2C1 + I2C2 (the two NFC readers), SPI0 (the LEDs), the pause button
#      (gpio-key, KEY_PAUSE on GPIO17), HDMI audio, and a quiet boot with no text on the TV
#   4. creates the `disc` service user and /opt/domino/{bin,data}
#   5. fetches the libretro cores (and builds the N64 one for the Pi's GLES3 GPU), copies
#      the game library (data/library.toml, data/covers) and fills in any game without
#      details (`discd library`), installs discd.service and starts it on boot
# Pins are listed in deploy/WIRING.md; settings in /opt/domino/data/discd.toml.

set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PREFIX=/opt/domino
SERVICE_USER=disc
BOOT=/boot/firmware
CONFIG_TXT="$BOOT/config.txt"
CMDLINE_TXT="$BOOT/cmdline.txt"
SDL_MIN="3.4.0"                     # discd is built against SDL 3.4 (sdl3-sys 0.7)
SDL_TAG="release-3.4.22"            # built from source only if apt has nothing new enough
PAUSE_GPIO=17                       # header pin 11 (see WIRING.md)
HOSTNAME_WANTED=domino        # the dashboard is at http://domino.local/
REBOOT_NEEDED=0

step() { printf '\n\033[1m==> %s\033[0m\n' "$*"; }
note() { printf '    %s\n' "$*"; }
die()  { printf '\033[31merror:\033[0m %s\n' "$*" >&2; exit 1; }

[[ $EUID -eq 0 ]] || die "run with sudo: sudo bash $0"
BUILD_USER="${SUDO_USER:-}"
[[ -n "$BUILD_USER" && "$BUILD_USER" != root ]] || die "run as a normal user with sudo (not as root), so Rust is installed for that user"
BUILD_HOME="$(getent passwd "$BUILD_USER" | cut -d: -f6)"
[[ -f "$CONFIG_TXT" ]] || die "$CONFIG_TXT not found: is this Raspberry Pi OS (Bookworm or later)?"
[[ "$(uname -m)" == aarch64 ]] || die "needs 64-bit Raspberry Pi OS (uname -m is $(uname -m))"
as_user() { sudo -u "$BUILD_USER" -H bash -lc "$*"; }

# ------------------------------------------------------------------------------------
step "1/7 Packages"
export DEBIAN_FRONTEND=noninteractive
apt-get update -q
PKGS=(build-essential pkg-config cec-utils i2c-tools git curl unzip ca-certificates alsa-utils file avahi-daemon
      libgles-dev libegl-dev zlib1g-dev binutils    # building the GLES3 N64 core
      bluez rfkill)                                 # pairing Bluetooth controllers
apt-get install -y -q "${PKGS[@]}"

version_ok() { [[ -n "${1:-}" ]] && dpkg --compare-versions "$1" ge "$SDL_MIN"; }
export PKG_CONFIG_PATH="/usr/local/lib/pkgconfig:${PKG_CONFIG_PATH:-}"
HAVE_SDL="$(pkg-config --modversion sdl3 2>/dev/null || true)"
APT_SDL="$(apt-cache policy libsdl3-dev 2>/dev/null | awk '/Candidate:/ {print $2}' | sed 's/^[0-9]*://; s/[-+~].*//')"
[[ "$APT_SDL" == "(none)" ]] && APT_SDL=""
if version_ok "$HAVE_SDL"; then
    note "SDL3 $HAVE_SDL already installed"
elif version_ok "$APT_SDL"; then
    apt-get install -y -q libsdl3-dev
    note "SDL3 from apt ($(pkg-config --modversion sdl3))"
else
    note "apt's SDL3 is ${APT_SDL:-missing}; discd needs $SDL_MIN or newer"
    note "building SDL3 $SDL_TAG from source (KMS/DRM + ALSA, no desktop)"
    apt-get install -y -q cmake ninja-build libdrm-dev libgbm-dev libegl-dev libgles-dev \
        libasound2-dev libudev-dev libdbus-1-dev libibus-1.0-dev libevdev-dev
    SRC="$(mktemp -d)"
    git clone --depth 1 --branch "$SDL_TAG" https://github.com/libsdl-org/SDL.git "$SRC/SDL"
    cmake -S "$SRC/SDL" -B "$SRC/build" -G Ninja -DCMAKE_BUILD_TYPE=Release \
        -DCMAKE_INSTALL_PREFIX=/usr/local -DSDL_TESTS=OFF -DSDL_EXAMPLES=OFF \
        -DSDL_KMSDRM=ON -DSDL_X11=OFF -DSDL_WAYLAND=OFF -DSDL_PULSEAUDIO=OFF \
        -DSDL_PIPEWIRE=OFF -DSDL_ALSA=ON -DSDL_OPENGLES=ON \
        -DSDL_UNIX_CONSOLE_BUILD=ON -DSDL_INSTALL=ON
    # SDL_UNIX_CONSOLE_BUILD: no X11/Wayland on purpose (KMS/DRM only); without it SDL's
    # configure stops with "could not find X11 or Wayland development libraries"
    cmake --build "$SRC/build"
    cmake --install "$SRC/build"
    ldconfig
    rm -rf "$SRC"
    note "SDL3 installed to /usr/local ($(pkg-config --modversion sdl3))"
    version_ok "$(pkg-config --modversion sdl3)" || die "built SDL3 but pkg-config still reports an old version"
fi

step "    Network name: $HOSTNAME_WANTED.local"
CURRENT_HOST="$(hostname)"
if [[ "$CURRENT_HOST" != "$HOSTNAME_WANTED" ]]; then
    hostnamectl set-hostname "$HOSTNAME_WANTED"
    # keep sudo from complaining: point the Debian 127.0.1.1 line at the new name
    if grep -qE '^127\.0\.1\.1[[:space:]]' /etc/hosts; then
        sed -i -E "s/^127\.0\.1\.1[[:space:]].*/127.0.1.1\t$HOSTNAME_WANTED/" /etc/hosts
    else
        printf '127.0.1.1\t%s\n' "$HOSTNAME_WANTED" >> /etc/hosts
    fi
    REBOOT_NEEDED=1
    note "renamed $CURRENT_HOST -> $HOSTNAME_WANTED"
else
    note "already $HOSTNAME_WANTED"
fi
systemctl enable --now avahi-daemon.service >/dev/null 2>&1 || note "could not start avahi-daemon"
systemctl restart avahi-daemon.service >/dev/null 2>&1 || true

# ------------------------------------------------------------------------------------
step "2/7 Rust for $BUILD_USER, and build discd"
if [[ ! -x "$BUILD_HOME/.cargo/bin/cargo" ]]; then
    as_user "curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal"
else
    as_user "\$HOME/.cargo/bin/rustup update stable --no-self-update" || note "rustup update failed; using the installed toolchain"
fi
as_user "cd '$REPO/discd' && PKG_CONFIG_PATH=/usr/local/lib/pkgconfig:\${PKG_CONFIG_PATH:-} \$HOME/.cargo/bin/cargo build --release"
BIN="$REPO/discd/target/release/discd"
[[ -x "$BIN" ]] || die "build finished but $BIN is missing"

# ------------------------------------------------------------------------------------
step "3/7 Boot configuration ($CONFIG_TXT)"
BEGIN="# --- domino begin (managed by deploy/setup-pi.sh) ---"
END="# --- domino end ---"
BLOCK="$BEGIN
[all]
# display: KMS driver (the default on current Pi OS), HDMI audio, HDMI-CEC on
dtoverlay=vc4-kms-v3d
hdmi_ignore_cec_init=1
# NFC readers: I2C1 on GPIO2/3 (disc), I2C2 on GPIO4/5 (token). On the Pi 5, GPIO4/5 are
# I2C2; the old i2c3,pins_4_5 maps to i2c3-pi5 on GPIO6/7 and blocks SPI0's CE1 (GPIO7)
dtparam=i2c_arm=on
dtoverlay=i2c2-pi5,pins_4_5
# LEDs: SPI0 MOSI on GPIO10 (through the 74AHCT125)
dtparam=spi=on
# pause button: GPIO$PAUSE_GPIO to GND, appears as the keyboard's Pause key (KEY_PAUSE = 119)
dtoverlay=gpio-key,gpio=$PAUSE_GPIO,active_low=1,gpio_pull=up,keycode=119,label=PAUSE
# no rainbow splash; the Active Cooler fan runs on the firmware's default curve
disable_splash=1
$END"
if grep -qF "$BEGIN" "$CONFIG_TXT"; then
    CURRENT="$(sed -n "/^${BEGIN//\//\\/}\$/,/^${END//\//\\/}\$/p" "$CONFIG_TXT")"
    if [[ "$CURRENT" != "$BLOCK" ]]; then
        cp "$CONFIG_TXT" "$CONFIG_TXT.bak.$(date +%Y%m%d%H%M%S)"
        # drop the old block, then append the new one
        sed -i "/^${BEGIN//\//\\/}\$/,/^${END//\//\\/}\$/d" "$CONFIG_TXT"
        printf '\n%s\n' "$BLOCK" >> "$CONFIG_TXT"
        REBOOT_NEEDED=1
        note "updated the domino block"
    else
        note "already set"
    fi
else
    cp "$CONFIG_TXT" "$CONFIG_TXT.bak.$(date +%Y%m%d%H%M%S)"
    printf '\n%s\n' "$BLOCK" >> "$CONFIG_TXT"
    REBOOT_NEEDED=1
    note "added the domino block"
fi
# dtparam=i2c_arm only enables the bus; /dev/i2c-* needs the i2c-dev module (raspi-config
# would add it to /etc/modules). Load it on every boot, and now.
echo i2c-dev > /etc/modules-load.d/domino-i2c.conf
modprobe i2c-dev || true

step "    Quiet boot ($CMDLINE_TXT)"
CMDLINE="$(tr -d '\n' < "$CMDLINE_TXT")"
NEW="$CMDLINE"
NEW="$(sed -E 's/(^| )console=tty1( |$)/\1console=tty3\2/' <<<"$NEW")"
for tok in quiet splash loglevel=0 logo.nologo vt.global_cursor_default=0 consoleblank=0; do
    key="${tok%%=*}"
    if [[ " $NEW " != *" $key="* && " $NEW " != *" $key "* ]]; then
        NEW="$NEW $tok"
    fi
done
if [[ "$NEW" != "$CMDLINE" ]]; then
    cp "$CMDLINE_TXT" "$CMDLINE_TXT.bak.$(date +%Y%m%d%H%M%S)"
    printf '%s\n' "$NEW" > "$CMDLINE_TXT"
    REBOOT_NEEDED=1
    note "boot messages moved off the TV"
else
    note "already quiet"
fi
# no login prompt on the TV: the console owns the screen
if systemctl is-enabled getty@tty1.service >/dev/null 2>&1; then
    systemctl disable getty@tty1.service
    note "disabled the login prompt on tty1 (ssh still works)"
fi

step "    HDMI audio as the default ALSA device"
ASOUND=/etc/asound.conf
ASOUND_CONTENT='# managed by deploy/setup-pi.sh: game sound goes to the TV over HDMI
pcm.!default {
    type plug
    slave.pcm "hdmi:CARD=vc4hdmi0,DEV=0"
}
ctl.!default {
    type hw
    card vc4hdmi0
}'
if [[ ! -f "$ASOUND" ]] || ! cmp -s <(printf '%s\n' "$ASOUND_CONTENT") "$ASOUND"; then
    [[ -f "$ASOUND" ]] && cp "$ASOUND" "$ASOUND.bak.$(date +%Y%m%d%H%M%S)"
    printf '%s\n' "$ASOUND_CONTENT" > "$ASOUND"
    note "wrote $ASOUND"
else
    note "already set"
fi

# ------------------------------------------------------------------------------------
step "4/7 Service user '$SERVICE_USER' and $PREFIX"
if ! id "$SERVICE_USER" >/dev/null 2>&1; then
    useradd --system --home-dir "$PREFIX" --no-create-home --shell /usr/sbin/nologin "$SERVICE_USER"
    note "created user $SERVICE_USER"
fi
# BlueZ only lets the "bluetooth" group drive it (the dashboard's Controllers page)
getent group bluetooth >/dev/null || groupadd --system bluetooth
for g in video render input i2c spi gpio audio bluetooth; do
    if getent group "$g" >/dev/null; then
        usermod -aG "$g" "$SERVICE_USER"
    else
        note "group $g doesn't exist here (skipped)"
    fi
done
install -d -o root -g root -m 755 "$PREFIX" "$PREFIX/bin"
install -d -o "$SERVICE_USER" -g "$SERVICE_USER" -m 755 \
    "$PREFIX/data" "$PREFIX/data/cores" "$PREFIX/data/games" "$PREFIX/data/saves" "$PREFIX/data/system"
if [[ ! -f "$PREFIX/data/discd.toml" ]]; then
    install -o "$SERVICE_USER" -g "$SERVICE_USER" -m 644 "$REPO/deploy/discd.toml.example" "$PREFIX/data/discd.toml"
    note "installed a starter $PREFIX/data/discd.toml"
elif grep -q '^token_i2c *= *"/dev/i2c-3"' "$PREFIX/data/discd.toml"; then
    # older installs pointed the token reader at I2C3; on the Pi 5 GPIO4/5 are I2C2
    sed -i 's|^token_i2c *= *"/dev/i2c-3"|token_i2c = "/dev/i2c-2"|' "$PREFIX/data/discd.toml"
    note "token reader moved to /dev/i2c-2 in discd.toml"
fi
# the game library made on the PC (titles, blurbs, facts, box art) comes along with this
# folder; what's already on the console is kept
install -d -o "$SERVICE_USER" -g "$SERVICE_USER" -m 755 "$PREFIX/data/covers"
if [[ -f "$REPO/data/library.toml" && ! -f "$PREFIX/data/library.toml" ]]; then
    install -o "$SERVICE_USER" -g "$SERVICE_USER" -m 644 "$REPO/data/library.toml" "$PREFIX/data/library.toml"
    note "installed the game library (library.toml)"
fi
if [[ -d "$REPO/data/covers" ]]; then
    n=0
    for f in "$REPO/data/covers"/*.png; do
        [[ -e "$f" ]] || continue
        dest="$PREFIX/data/covers/$(basename "$f")"
        [[ -e "$dest" ]] && continue
        install -o "$SERVICE_USER" -g "$SERVICE_USER" -m 644 "$f" "$dest"
        n=$((n + 1))
    done
    [[ $n -gt 0 ]] && note "installed $n box-art covers"
fi

# ------------------------------------------------------------------------------------
step "    Bluetooth controllers"
rfkill unblock bluetooth 2>/dev/null || true
systemctl enable --now bluetooth.service >/dev/null 2>&1 || note "couldn't start bluetooth.service (check: systemctl status bluetooth)"
# re-pairing a controller that was paired with something else in between "just works"
MAIN_CONF=/etc/bluetooth/main.conf
if [[ -f "$MAIN_CONF" ]] && ! grep -q '^JustWorksRepairing *= *always' "$MAIN_CONF"; then
    [[ -f "$MAIN_CONF.domino.bak" ]] || cp "$MAIN_CONF" "$MAIN_CONF.domino.bak"
    if grep -q '^#\?JustWorksRepairing' "$MAIN_CONF"; then
        sed -i 's/^#\?JustWorksRepairing.*/JustWorksRepairing = always/' "$MAIN_CONF"
    else
        sed -i '/^\[General\]/a JustWorksRepairing = always' "$MAIN_CONF"
    fi
    systemctl restart bluetooth.service >/dev/null 2>&1 || true
    note "BlueZ: JustWorksRepairing = always"
fi
# full controller support for SDL (light bars, player lights, rumble): raw HID access for group input
install -o root -g root -m 644 "$REPO/deploy/99-domino-controllers.rules" /etc/udev/rules.d/99-domino-controllers.rules
udevadm control --reload-rules
udevadm trigger --subsystem-match=hidraw || true
# Switch Pro controllers and Joy-Con: SDL drives them itself over hidraw (with retries). The
# kernel's hid_nintendo times out on the Pi's shared Bluetooth/Wi-Fi radio ("Failed to get
# joycon info; ret=-110") and then leaves the controller with no driver: paired, but dead.
cat > /etc/modprobe.d/domino-controllers.conf <<'EOF'
# Domino: SDL drives Switch Pro controllers and Joy-Con itself (see deploy/setup-pi.sh)
blacklist hid_nintendo
EOF
modprobe -r hid_nintendo 2>/dev/null || true
note "controllers pair from the dashboard: Controllers tab"

# ------------------------------------------------------------------------------------
step "5/7 Install discd"
install -o root -g root -m 755 "$BIN" "$PREFIX/bin/discd.new"
mv -f "$PREFIX/bin/discd.new" "$PREFIX/bin/discd"
install -o root -g root -m 755 "$REPO/deploy/update.sh" "$PREFIX/bin/update.sh"
install -o root -g root -m 755 "$REPO/deploy/backup-saves.sh" "$PREFIX/bin/backup-saves.sh"
note "$PREFIX/bin/discd"

# ------------------------------------------------------------------------------------
step "6/7 Libretro cores"
bash "$REPO/deploy/fetch-cores.sh" --dest "$PREFIX/data/cores"     || note "some cores failed to download: run $REPO/deploy/fetch-cores.sh --dest $PREFIX/data/cores again later"
# the N64 core is rebuilt for the Pi's GPU (GLES3); the buildbot's links desktop GL
N64_CACHE="$BUILD_HOME/.cache/domino/cores"
if as_user "bash '$REPO/deploy/build-n64-core.sh' --dest '$N64_CACHE'"; then
    install -m 644 "$N64_CACHE/mupen64plus_next_libretro.so" "$PREFIX/data/cores/mupen64plus_next_libretro.so"
    install -m 644 "$N64_CACHE/.mupen64plus_next.gles3" "$PREFIX/data/cores/.mupen64plus_next.gles3"
    note "N64 core built for the GPU (GLES3)"
else
    note "the GLES3 N64 core didn't build; the buildbot one (desktop GL) stays. Retry: bash deploy/build-n64-core.sh"
fi
chown -R "$SERVICE_USER:$SERVICE_USER" "$PREFIX/data/cores"

# details and covers for any game that hasn't got them yet (games already done are skipped;
# needs the internet, so a failure here isn't fatal: run it again later)
if compgen -G "$PREFIX/data/games/*" >/dev/null; then
    sudo -u "$SERVICE_USER" env DISCD_DATA="$PREFIX/data" "$PREFIX/bin/discd" library \
        || note "some game details didn't download: sudo -u $SERVICE_USER DISCD_DATA=$PREFIX/data $PREFIX/bin/discd library"
fi

# ------------------------------------------------------------------------------------
step "7/7 systemd service"
install -o root -g root -m 644 "$REPO/deploy/discd.service" /etc/systemd/system/discd.service
systemctl daemon-reload
systemctl enable discd.service
note "discd starts on every boot; logs: journalctl -u discd -f"

printf '\n\033[1mDone.\033[0m\n'
note "Games go in $PREFIX/data/games (owned by $SERVICE_USER)."
note "Parent dashboard: http://$HOSTNAME_WANTED.local/ once discd is running."
if [[ $REBOOT_NEEDED -eq 1 ]]; then
    note "Boot settings changed: reboot to apply (sudo reboot)."
    if [[ -t 0 ]]; then
        read -r -p "    Reboot now? [y/N] " ans
        [[ "${ans:-}" =~ ^[Yy]$ ]] && reboot
    fi
else
    systemctl restart discd.service
    note "discd restarted."
fi
