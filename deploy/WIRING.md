# Domino wiring

Everything connects to the Raspberry Pi 5's 40-pin header, except the power button (J2 pads)
and the controllers (USB). These pins match `deploy/setup-pi.sh` (the boot overlays) and
`discd.toml` (`[hardware]`). If you change a pin, change all three.

## Pin map (Pi 5 header)

Pin 1 (square pad) is at the end of the header farthest from the USB ports; odd pins are
the row nearer the middle of the board, even pins the row along the edge.

| Header pin | Pi name | Goes to | Notes |
|---|---|---|---|
| 1 | 3V3 | Disc reader VCC | PN532 #1 runs on 3.3 V, so its I2C lines are 3.3 V too |
| 3 | GPIO2 / I2C1 SDA | Disc reader SDA | `/dev/i2c-1` (`dtparam=i2c_arm=on`). The Pi has 1.8 kΩ pull-ups here |
| 5 | GPIO3 / I2C1 SCL | Disc reader SCL | |
| 6 | GND | Disc reader GND | |
| 7 | GPIO4 / I2C2 SDA | Token reader SDA | `/dev/i2c-2` (`dtoverlay=i2c2-pi5,pins_4_5`; on the Pi 5 these pins are I2C2, not I2C3). No Pi pull-ups on this bus: the PN532 board's own (4.7 kΩ) do the job; if `i2cdetect -y 2` finds nothing, add 4.7 kΩ from SDA and SCL to 3V3 |
| 29 | GPIO5 / I2C2 SCL | Token reader SCL | |
| 17 | 3V3 | Token reader VCC | |
| 20 | GND | Token reader GND | |
| 19 | GPIO10 / SPI0 MOSI | 74AHCT125 pin 2 (1A) | LED data. `dtparam=spi=on`, `/dev/spidev0.0`. SPI0 also claims GPIO8/9/11 (pins 24/21/23): leave them free |
| 2 | 5V | 74AHCT125 pin 14, LED rings 5V | through the hub board |
| 14 | GND | 74AHCT125 pin 7, LED rings GND | through the hub board |
| 11 | GPIO17 | Pause button (one leg) | `dtoverlay=gpio-key,gpio=17,...,keycode=119`: the button is the Pause key, pull-up inside the Pi |
| 9 | GND | Pause button (other leg) | |
| J2 pads | PWR BTN | Power button | not on the 40-pin header: two pads by the RTC battery connector, see below |
| USB 3.0 ×2 (blue) | | Front USB flush mount | the controllers |
| HDMI0 (next to USB-C) | | TV | `/dev/cec0` and ALSA card `vc4hdmi0` both belong to HDMI0: use this port |

Check the buses after the first boot with `i2cdetect -l` (expect `i2c-1` and `i2c-2`), then
`i2cdetect -y 1` and `i2cdetect -y 2`: each should show a device at **0x24** (the PN532).

## NFC readers (PN532 V3, red board)

- Set both boards to **I2C**: DIP switch **1 = ON, 2 = OFF**.
- Use the 4-pin I2C header: GND, VCC, SDA, SCL (order is printed on the board).
- A PN532 always answers at address 0x24, which is why each reader needs its own bus.
- Disc reader: slides into the rails under the well floor, antenna side up; plug edge
  toward the middle of the case. Token reader: stands upright in its holder behind the
  slot, 4-pin edge at the bottom, flat side to the token; straight header, pins out the back.

## LEDs: 74AHCT125 level shifter on the hub board

The Pi's 3.3 V data signal is too weak for WS2812B LEDs running on 5 V; the 74AHCT125
lifts it to a clean 5 V.

```
74AHCT125 (DIP-14, in its socket)          top view, notch at the top
                     .--__--.
     GND --- 1OE  1 |        | 14 VCC --- 5V   (0.1 µF ceramic from pin 14 to pin 7)
  GPIO10 --- 1A   2 |        | 13 4OE --- 5V
  330 Ω  --- 1Y   3 |        | 12 4A  --- GND
     5V  --- 2OE  4 |        | 11 4Y      (n/c)
     GND --- 2A   5 |        | 10 3OE --- 5V
   (n/c) --- 2Y   6 |        |  9 3A  --- GND
     GND --- GND  7 |        |  8 3Y      (n/c)
                     '------'
```

- **1Y (pin 3) → 330 Ω → DIN of the 24-LED ring.** Put the resistor close to the ring.
- 24-ring **DOUT → DIN of the 12-ring.** That makes one 36-LED chain: LEDs 0-23 are the
  time ring, 24-35 the player ring.
- **1000 µF** electrolytic (10 x 17 mm) across the LED 5V/GND on the hub board, where the
  ring power wires leave it (stripe to GND). It stands upright; the case allows for it there.
- Both rings take 5V and GND from the hub board. discd caps brightness at
  `led_brightness = 0.3`: 36 LEDs at full white would draw over 2 A, more than the Pi's 5 V
  pins should give.
- The 3× BSS138 boards are only for bench tests: their weak pull-ups make WS2812 timing flaky.

## Buttons

- **Pause:** a 12 mm momentary button under the big pause cap. One leg to GPIO17 (pin 11),
  the other to GND (pin 9). No resistor: the overlay turns on the Pi's pull-up. It shows up
  as the keyboard's Pause key, and discd treats it as the pause button.
- **Power:** a 12 mm momentary button in the back wall, wired to the Pi 5's **J2** header:
  two pads next to the RTC battery connector (J5), near the USB-C end. Solder two wires
  (or a 2-pin header) to J2. Press when off: the Pi boots. Short press when on: a clean
  shutdown (systemd stops discd first, so the running game is saved). Hold for 5 s: hard off.

## Power

The official 27 W USB-C supply only. On weaker supplies the Pi 5 limits USB current, and
the controllers and LEDs draw from it.

## Whole system

```
                         Raspberry Pi 5
                 .-----------------------------.
  PN532 disc ----| 1 3V3   3 SDA1   5 SCL1  6 GND|
  (I2C, 0x24)    |                              |
  PN532 token ---|17 3V3   7 SDA3  29 SCL3 20 GND|
  (I2C, 0x24)    |                              |
                 |19 MOSI ---> 74AHCT125 1A      |       hub board
                 | 2 5V   ---> VCC + LED 5V      |  .-----------------------.
                 |14 GND  ---> GND + LED GND     |  | 74AHCT125   1000 µF   |
                 |                              |  | 1Y -330R-> 24-ring DIN|
                 |11 GPIO17 --- pause button --- 9 GND                     |
                 |                              |  | 24-ring DOUT -> 12-ring DIN
                 | J2 ------ power button       |  '-----------------------'
                 | USB3 x2 -- front USB ports -- controllers
                 | HDMI0  --- TV (picture, sound, CEC)
                 | USB-C  --- 27 W supply (back wall)
                 '-----------------------------'
```

## First power-on checklist

1. `i2cdetect -y 1` and `i2cdetect -y 2` both show `24`.
2. `ls /dev/spidev0.0 /dev/cec0` both exist.
3. `sudo evtest` lists a "PAUSE" device; pressing the button prints `KEY_PAUSE`.
4. `cec-ctl -d /dev/cec0 --playback -S` lists the TV.
5. `speaker-test -c2 -t wav -l1` plays through the TV.
6. `journalctl -u discd -f` shows the readers found, then the console starts on the TV.
