# Domino

![The Domino console: a white deck on a black base, with a game disc in the well and the panda token in its slot](docs/img/case-hero.jpg)

**[Read the build guide](https://woodtho.github.io/domino-console/)** · [Download it as a PDF](https://woodtho.github.io/domino-console/Domino-Build-Guide.pdf)

A black-and-white games console for a child. Stand your animal token in the slot and the TV
wakes; drop a game disc (a little record) into the well and the game starts where you left
off. Lift the disc and it saves. A ring of lights counts down the day's play time. A parent
can give extra time from a phone.

Raspberry Pi 5 inside; NES, SNES, Game Boy / Color, GBA, Mega Drive, PlayStation and N64
through libretro cores, run by our own front-end (`discd`, Rust + SDL3). Printed in two
colours, black and white PLA+.

| | |
|---|---|
| `cad/` | The case, discs, animal tokens and pause cap (build123d). Print guide: `cad/README.md`. Renders: `cad/out/*.png`. |
| `discd/` | The console software: libretro host, the room screens, session and time limits, NFC readers, LEDs, TV control, the parent dashboard. |
| `deploy/` | Pi setup script, systemd service, cores download, wiring (`deploy/WIRING.md`), install guide (`deploy/README.md`). |
| `pcb/hub/` | The optional hub circuit board: KiCad files, Gerbers and `SPEC.md`. |
| `docs/` | The build guide (web page and PDF), made by `cad/build_guide_pdf.py` and `cad/build_web_guide.py`. `docs/GUIDE.md` is everyday use, for parents. |

## Build and try it on a PC

Needs Rust (GNU toolchain on Windows, plus WinLibs MinGW for `dlltool`/`as`).

```
cd discd
cargo build --release
cargo test
cd ..
discd\target\release\discd.exe            # the console; F5 = token, 1-9 = discs, P = pause
discd\target\release\discd.exe screens    # render every screen to data\screens
discd\target\release\discd.exe selftest 240pee.nes
```

On Windows, also unpack the SDL3 MinGW development package
([SDL releases](https://github.com/libsdl-org/SDL/releases)) into `third_party/SDL3`.

No games, console BIOS files or emulator cores are included. `deploy/fetch-cores.sh` downloads the
cores on the Pi; the games are your own, copied from your own cartridges and discs.

**Status:** the software runs on a Pi 5. The case and hub board are checked on the computer (no
collisions, clean design-rule check), but the newest parts haven't all been test-printed yet, so print the
fit tests in `cad/test prints/` first.

On the Pi, `deploy/setup-pi.sh` does everything (see `deploy/README.md`).
