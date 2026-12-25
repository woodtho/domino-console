# Installing Domino on the Raspberry Pi 5

This folder turns a Raspberry Pi 5 into the console: discd starts on boot, full screen on
the TV, with no desktop and no text on screen. Wire the hardware first (see `WIRING.md`).

| File | What it does |
|---|---|
| `setup-pi.sh` | one-time setup (safe to re-run): packages, SDL3, Rust, build, boot overlays, quiet boot, `disc` user, cores, service |
| `fetch-cores.sh` | downloads the seven libretro cores (Linux aarch64) |
| `build-n64-core.sh` | builds the N64 core on the Pi for its GPU (GLES3); setup runs it, ~10-15 min |
| `discd.service` | the systemd service (`/etc/systemd/system/discd.service`) |
| `discd.toml.example` | settings: readers, LEDs, CEC, dashboard, core options |
| `update.sh` | rebuild or install a new discd, restart, roll back if it won't start |
| `backup-saves.sh` | back up saves, time ledgers and the player/disc list |
| `WIRING.md` | every pin, the level shifter, buttons, checklist |

> **Port 80 (since 2026-12-25):** nginx now answers on port 80 and passes everything to the
> dashboard, which listens on **8081** (`dashboard_port = 8081` in discd.toml); `/speak` goes to
> the word checklist side project (`Documents\CDI Checklist`, its `deploy/front-door.sh` says how
> to undo it). http://domino.local/ opens the dashboard as before.

## 1. Flash Raspberry Pi OS Lite

1. On a PC, open **Raspberry Pi Imager**. Choose *Raspberry Pi 5*, then
   *Raspberry Pi OS (other) → Raspberry Pi OS Lite (64-bit)*, then the microSD card.
   The card that came with the kit works; this wipes it.
2. In the settings (*Edit settings*):
   - Hostname: `domino` (setup also sets this).
   - Username and password for yourself (for example `parent`). Not `disc`: that name is
     taken by the service user.
   - Your Wi-Fi network and country.
   - Services: **enable SSH** (password, or your public key).
3. Write the card, put it in the Pi, connect the TV to **HDMI0** (the port next to USB-C),
   and power on. The first boot takes a minute or two.

## 2. Run the setup

From a PC on the same network:

```
ssh parent@domino.local
sudo apt install -y git
git clone <this repository> ~/domino     # or copy the folder: scp -r "Domino" parent@domino.local:~/domino
cd ~/domino
sudo bash deploy/setup-pi.sh
```

It takes 15-30 minutes, most of it building discd (and SDL3, if Raspberry Pi OS has no
`libsdl3-dev` package). At the end it asks to reboot. After the reboot the console starts on
the TV by itself.

What it sets up:
- I2C1 (GPIO2/3, disc reader) and I2C2 (GPIO4/5, token reader), SPI0 (GPIO10, LEDs), and
  the pause button as the Pause key on GPIO17. Changes go in a marked block at the end of
  `/boot/firmware/config.txt`; the old file is kept as `config.txt.bak.<date>`.
- No boot messages, rainbow splash or login prompt on the TV (SSH still works).
- Game sound over HDMI (`/etc/asound.conf`).
- The name `domino.local` on the network (avahi).
- A `disc` service user with access to video, input, I2C, SPI, GPIO and audio only.
- `/opt/domino/bin/discd` and the data folder `/opt/domino/data`:

```
/opt/domino/data/
  discd.toml      settings (from discd.toml.example; edit, then restart)
  console.toml    players and discs (written on first start; the dashboard edits it)
  cores/          libretro cores (*_libretro.so)
  games/          your game files
  saves/<player>/ save states, battery saves, today's play time
  system/         BIOS files (optional; the PS1 core runs most games without one)
```

## 3. Copy games over

Games are files you've made from your own cartridges and discs. Copy them into
`/opt/domino/data/games` from your PC:

```
scp -r data/games parent@domino.local:~/games
ssh parent@domino.local 'sudo mv ~/games/* /opt/domino/data/games/ && sudo chown disc:disc /opt/domino/data/games/* && rmdir ~/games'
```

That copies the whole PC library (about 2.4 GB, so give it 10-20 minutes over Wi-Fi).

(Copying to your home folder first and moving with sudo means you don't need write access
to the data folder. Not `/tmp`: on current Raspberry Pi OS it lives in memory, is cleared on
reboot and holds only about 2 GB.) On Windows, WinSCP does the same with drag and drop.

Then open the dashboard, **http://domino.local/**, to give each disc and token its
game or player: put the disc on the well (or the token in its slot) and the dashboard shows
its tag, ready to assign.

File types: NES `.nes`, SNES `.sfc .smc`, Game Boy `.gb .gbc`, GBA `.gba`, Mega Drive
`.md .gen .smd`, PlayStation `.cue .chd .pbp`, N64 `.n64 .z64 .v64`.

### Game details and covers

The game shelf on the TV and the dashboard show each game's title, a line about it, the
year, how many can play, and its box art. These live in `data/library.toml` and
`data/covers/`. `setup-pi.sh` copies both from this folder (when you copied the whole
project over) and keeps anything already on the console. Games copied after setup need
their details too. Run this once they're in (games that already have details are
skipped; it needs the internet):

```
sudo -u disc DISCD_DATA=/opt/domino/data /opt/domino/bin/discd library
```

Or copy the PC's files over the same way as the games:

```
scp -r data/library.toml data/covers parent@domino.local:/tmp/
ssh parent@domino.local 'sudo mv /tmp/library.toml /opt/domino/data/ && sudo mkdir -p /opt/domino/data/covers && sudo mv /tmp/covers/* /opt/domino/data/covers/ && sudo chown -R disc:disc /opt/domino/data/library.toml /opt/domino/data/covers && rmdir /tmp/covers'
```

`discd library --refresh` downloads everything again. A game it can't find is listed at the
end. To fix one, write its database name (No-Intro or Redump, e.g.
`match = "Pokemon Card GB2 - GR Dan Sanjou! (Japan)"`) under that game in `library.toml`,
then run it again.

## 4. Everyday commands

```
systemctl status discd            is it running?
journalctl -u discd -f            live log
sudo systemctl restart discd      restart (the running game saves first)
sudo systemctl stop discd         stop, for example to edit console.toml by hand
```

The back power button does a clean shutdown: discd saves the game, then the Pi powers off.
Press it again to start.

## 5. Updating

On the Pi, in the repository folder:

```
sudo bash deploy/update.sh            git pull (if it's a clone), rebuild, install, restart
sudo bash deploy/update.sh --rollback put the previous version back
```

Or build elsewhere and install the binary: `sudo bash deploy/update.sh path/to/discd`. If the
new version doesn't start, update.sh puts the old one back by itself and shows the log.
New cores: `sudo bash deploy/fetch-cores.sh --dest /opt/domino/data/cores --force`. The
Pi-built N64 core is kept. To rebuild it:
`bash deploy/build-n64-core.sh --dest ~/.cache/domino/cores --force && sudo bash deploy/setup-pi.sh`
(setup copies it into place and restarts discd).

## 6. Backups

Save states, battery saves, today's play times and the player/disc list:

```
/opt/domino/bin/backup-saves.sh                      to ~/domino-backups, keeps 14
/opt/domino/bin/backup-saves.sh /mnt/usb --keep 30   somewhere else
```

Nightly at 03:30:

```
echo '30 3 * * * root /opt/domino/bin/backup-saves.sh /var/backups/domino' | sudo tee /etc/cron.d/domino-backup
```

To restore: `sudo systemctl stop discd`, then
`sudo tar -xzf <backup>.tar.gz -C /opt/domino/data`,
`sudo chown -R disc:disc /opt/domino/data`, and `sudo systemctl start discd`.

## Troubleshooting

| Symptom | Check |
|---|---|
| Nothing on the TV | `journalctl -u discd -n 50`; is the TV on HDMI0? |
| No sound | `speaker-test -c2 -t wav -l1`; TV volume; `/etc/asound.conf` points at `vc4hdmi0` |
| A reader does nothing | `i2cdetect -y 1` / `i2cdetect -y 2` should show `24`; DIP switches 1 ON, 2 OFF |
| LEDs flicker or show random colours | the 74AHCT125 path (not a BSS138 board), 330 Ω near the ring, 1000 µF cap, shared GND |
| Pause button does nothing | `sudo evtest`: the PAUSE device should print KEY_PAUSE |
| TV doesn't wake | CEC must be enabled in the TV's menu (Anynet+, Bravia Sync, SimpLink...); `cec-ctl -d /dev/cec0 -S` |
| `domino.local` not found | use the Pi's IP (`hostname -I`); some Android phones don't do `.local` |

### Bluetooth controllers

Pair them from the dashboard's **Controllers** tab (no SSH needed). Setup installs BlueZ,
puts the `disc` user in the `bluetooth` group (BlueZ's D-Bus policy only lets that group
pair), sets `JustWorksRepairing = always` in `/etc/bluetooth/main.conf`, and installs
`/etc/udev/rules.d/99-domino-controllers.rules`. That rule gives the `input` group
raw HID access to Sony, Nintendo, Microsoft, 8BitDo and Valve controllers, so SDL can use
light bars, player lights and rumble.

If pairing doesn't work: `systemctl status bluetooth`, `rfkill list` (Bluetooth must not be
blocked), and `journalctl -u discd | grep -i bluetooth`. By hand, as a fallback:
`bluetoothctl`, then `scan on`, `pair <MAC>`, `trust <MAC>`, `connect <MAC>`.
