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

## Inspired by Skiva

Domino was inspired by [Skiva](https://simedw.com/2026/12/10/skiva-retro-console/), the console Simon
Edwardsson built for their kids. The big ideas come from there: games as little records with an NFC
tag inside, an animal token for each child, lifting the disc to save, a ring of lights that counts down the
day's play time, and a parent giving extra time from a phone. Domino's case, circuit board and software were made
separately for this project; it isn't connected to or endorsed by Skiva. Thank you, Simon, for sharing it.

## The products I used

Each link searches Amazon.ca for the product by name, because listings come and go. They aren't affiliate
links. Sizes and quantities are in the [materials list](https://woodtho.github.io/domino-console/#materials).

| Part | What I bought |
|---|---|
| Raspberry Pi 5 kit (Pi, cooler, power supply, HDMI cable, 64 GB card) | [iRasptek Starter Kit for Raspberry Pi 5 RAM 4GB, 64GB Edition](https://www.amazon.ca/s?k=iRasptek+Starter+Kit+for+Raspberry+Pi+5+RAM+4GB+64GB+Edition) |
| NFC readers, pack of 3 | [ALMOCN 3PCS PN532 NFC NXP RFID Module V3 Kit](https://www.amazon.ca/s?k=ALMOCN+3PCS+PN532+NFC+NXP+RFID+Module+V3+Kit) |
| NFC coin tags, pack of 50 | [Emperoch 50 Pcs NFC Cards, Ntag 215, 25 mm Round](https://www.amazon.ca/s?k=Emperoch+50+Pcs+NFC+Cards+Ntag+215+25+mm+Round) |
| LED rings | [WS2812b Led Ring Addressable 8/16/24/35/45Leds 5050 RGB: one 24LED and one 12LED](https://www.amazon.ca/s?k=WS2812b+Led+Ring+Addressable+8%2F16%2F24%2F35%2F45Leds+5050+RGB) |
| LED signal chip, pack of 5 with sockets | [SN74AHCT125N, DIP-14](https://www.amazon.ca/s?k=SN74AHCT125N+DIP-14+socket) |
| Perfboard | [MECCANIXITY prototype board, 60 x 40 mm](https://www.amazon.ca/s?k=MECCANIXITY+prototype+PCB+board+60x40mm) |
| Pin headers | [Glarks 248Pcs 40 Pin Breakaway Pin Headers, 2.54mm](https://www.amazon.ca/s?k=Glarks+248Pcs+40+Pin+Breakaway+Pin+Headers+2.54mm) |
| Ceramic capacitors (for the 0.1 µF one) | [ALLECIN ceramic capacitor kit](https://www.amazon.ca/s?k=ALLECIN+ceramic+capacitor+assortment+kit+0.1uF) |
| Jumper wires | [10cm+20cm 240pcs Breadboard Jumper Wires Cable Kit](https://www.amazon.ca/s?k=10cm%2B20cm+240pcs+Breadboard+Jumper+Wires+Cable+Kit) |
| Push buttons, pack of 24 | [Gebildet 24pcs 12mm Momentary Push Button](https://www.amazon.ca/s?k=Gebildet+24pcs+12mm+Momentary+Push+Button) |
| Front USB ports | [2 Ports Dual USB 3.0 AUX Flush Mount Extension Cable, 3 Feet](https://www.amazon.ca/s?k=2+Ports+Dual+USB+3.0+AUX+Flush+Mount+Car+Mount+Extension+Cable+3+Feet) |
| Brass inserts, with soldering-iron tips | [INCLY 440PCS Brass Threaded Inserts M2-M6](https://www.amazon.ca/s?k=INCLY+440PCS+Brass+Threaded+Inserts+M2+M2.5+M3+M4+M5+M6) |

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
