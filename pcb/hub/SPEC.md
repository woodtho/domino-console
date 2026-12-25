# Domino LED hub PCB v1.1: specification

A small two-layer board that replaces the hand-wired 60 × 40 mm perfboard hub (build guide,
Part 14). It does exactly the same job: it takes the Pi's 3.3 V LED data signal, boosts it to a
clean 5 V with a 74AHCT125, and feeds 5 V, ground and data to the two LED rings.

**It drops straight into the existing case:** same size, same four corner holes over the base's
posts, and J1, J2 and J3 in exactly the perfboard's positions, so the printed case, the cables and
their lengths all stay as they are.

## What's on it

| Ref | Part | Value | Footprint | Notes |
|---|---|---|---|---|
| U1 | 74AHCT125 quad buffer, DIP-14 | SN74AHCT125N | DIP-14, 7.62 mm, in a socket | notch toward the Pi side (printed on the board) |
| (U1) | DIP-14 socket | | | solder the socket, push the chip in last |
| C1 | ceramic capacitor | 100 nF (104) | 3 holes: 2.54 mm **or** 5.08 mm lead spacing | either way round |
| C2 | electrolytic capacitor | 1000 µF, 10 V or more, 10 × 17 mm | radial, 10 mm, 5 mm legs | **stripe (−) toward the chip**; + is the square pad |
| R1 | resistor, ¼ W | 330 Ω (orange-orange-brown) | axial, 10.16 mm | in the LED data line (see below) |
| J1 | pin header 1×3, 2.54 mm | | vertical | from the Pi: GND, DATA, 5V |
| J2 | pin header 1×3, 2.54 mm | | vertical | 24-LED ring: 5V, GND, DATA |
| J3 | pin header 1×2, 2.54 mm | | vertical | 12-LED ring: GND, 5V |
| J4 | pin header 1×10, 2.54 mm | | vertical | **expansion** (optional): 2Y 2A 3Y 3A G 4Y 4A G 5V 5V |
| TP1-TP4 | test pads | | 2 mm round, 1 mm hole | DOUT, DIN, GND, 5V: nothing to fit |
| JA2-JA4 | solder-jumper links, closed | | on the board | hold the spare inputs at GND; cut one to use that input |
| R2 | resistor, ¼ W | 1 kΩ (brown-black-red) | axial, 7.62 mm | **optional**, power light |
| LED1 | LED, 3 mm, any colour | | 2.54 mm legs | **optional**, power light; flat side (−) to the square pad |
| H1-H4 | mounting holes | 2.2 mm, unplated | | M2 x 6 screws into the case's posts |

Everything needed is in the build guide's materials list. J4, R2 and LED1 are optional extras.

**R1 and the ring's resistor.** The original wiring puts the 330 Ω at the 24-LED ring's DIN pad.
On this board it sits on the board instead (in series with the buffer's output, which damps the
data line just as well over 20 cm). If the ring already has its 330 Ω soldered on, fit a wire
link (a clipped leg) in R1's two holes instead of a second resistor.

## Extras on v1.1

- **The panda,** drawn exactly as on the Domino tokens (`cad/style.py`): a white face with dark eye
  patches and nose, white eyes with bare-copper pupils (they come out shiny silver), and dark ears
  outlined in white. A small one on the top beside "DOMINO LED HUB v1.1", a bigger one on the back.
- **Test pads TP1-TP4,** in a row by J1, labelled: **DOUT** (5 V LED data after the chip), **DIN**
  (3.3 V data from the Pi), **GND** and **5V**. Probe them with the multimeter or a scope, or solder
  a wire loop through the hole. They make the build guide's checks quick: 5V to GND must not beep.
- **Expansion header J4** along the front edge. The 74AHCT125 has four buffers and Domino uses
  one; the other three now go to J4 as three 3.3 V-in → 5 V-out channels (2A→2Y, 3A→3Y, 4A→4Y),
  with 5V and GND, for a third LED strip, another 5 V device, or anything a Pi pin can't drive
  directly. Each spare input is held at GND by a closed link (JA2 on the back, JA3 and JA4 on the
  top), so nothing floats while J4 is unused. To use a channel: cut its link with a craft knife
  (check with the multimeter that it no longer beeps to GND), then feed the input from a Pi GPIO.
  For an LED strip, put a 330 Ω in series with the Y output. Leave J4 unfitted if you don't need it.
- **Power light (optional):** R2 (1 kΩ) and a 3 mm LED, lit whenever the board has 5V. Fit them
  if you have them; the board works the same without.

The case check (`cad/enclosure.py` keep-outs) confirms J4 with plugs on it (23 mm tall) and the
LED clear everything in the base, including the pause button.

## Circuit

The perfboard hub's circuit (`cad/wiring_page.py` checks that one), plus R1, with buffers 2-4
switched on and brought out to J4:

| Net | Connects |
|---|---|
| **+5V** | J1 5V, J2 5V, J3 5V, U1 pin 14 (VCC), C1, C2 +, J4 pins 9-10, TP4, R2 |
| **GND** | J1 GND, J2 GND, J3 GND, U1 pin 7, U1 pins 1, 4, 10, 13 (all four OE: every buffer on), C1, C2 −, J4 pins 5 and 8, TP3, LED1 −, JA2-JA4 |
| **DATA_IN** | J1 DATA (Pi GPIO10, 3.3 V) → U1 pin 2 (1A), TP2 |
| **DATA_BUF** | U1 pin 3 (1Y, 5 V) → R1, TP1 |
| **LED_DATA** | R1 → J2 DATA (→ the 24-LED ring's DIN) |
| **EXP_2A / 2Y** | U1 pin 5 → J4 pin 2 (and JA2 to GND) / U1 pin 6 → J4 pin 1 |
| **EXP_3A / 3Y** | U1 pin 9 → J4 pin 4 (and JA3 to GND) / U1 pin 8 → J4 pin 3 |
| **EXP_4A / 4Y** | U1 pin 12 → J4 pin 7 (and JA4 to GND) / U1 pin 11 → J4 pin 6 |
| **PWR_LED** | R2 → LED1 + |

## Board

| | |
|---|---|
| Size | 60.0 × 40.0 mm, 1 mm corner radius, 1.6 mm thick |
| Mounting | 4 × 2.2 mm unplated holes, centres 2.5 mm in from each edge (55 × 35 mm apart) |
| Layers | 2 copper layers; ground fill on both sides |
| Tracks | 5V: 0.8 mm (0.5-0.6 mm into the chip's pins); data: 0.3 mm; clearance ≥ 0.25 mm |
| Holes | component holes 0.8-1.0 mm; vias 0.35 mm drill / 0.7 mm pad |
| Current | the LEDs draw at most about 0.65 A at discd's 30 % brightness cap; 0.8 mm of 1 oz copper carries well over 2 A |
| Heights | tallest part C2, 17 mm; the case leaves room for it at the back right. Solder side sits 5 mm above the floor on the standoffs: trim every leg to about 1.5 mm |
| Silkscreen | every pin labelled (5V / G / D, the J4 channels, the test pads), part values, C2's stripe side, U1's notch, "BACK" and "PI SIDE ->" matching the build guide's drawings; the panda on both sides; a short J4 how-to on the back |

## Ordering at PCBWay

Upload `domino-hub-gerbers.zip` at pcbway.com → *PCB Instant Quote* → *Quick-order PCB*
(it reads the size and layers from the files). Then set:

| Option | Choose | Why |
|---|---|---|
| Board type | Single pieces | |
| Different design in panel | 1 | |
| Size | 60 × 40 mm (filled in from the files) | |
| Quantity | 5 (the minimum) | spares cost almost nothing |
| Layers | 2 | |
| Material | FR-4, TG130-140 | standard |
| Thickness | 1.6 mm | the case's posts and screws assume it |
| Min track/spacing | 6/6 mil | the board's finest is 10/10 mil, so the cheapest option applies |
| Min hole size | 0.3 mm | |
| Solder mask | Green (cheapest, fastest) | any colour works; black looks smart but makes the labels harder to read |
| Silkscreen | White | |
| Edge connector | No | |
| Surface finish | HASL lead-free | (HASL with lead is a little cheaper; either solders easily) |
| Via process | Tenting vias | |
| Finished copper | 1 oz | |
| Remove product No. | **Specify a location** | the board has "WayWayWay" on the bottom, where PCBWay prints its order number (free) |
| Assembly | none (bare boards) | |

The panda's silver pupils need no extra option: they're simply openings in the solder mask.

Expect about US$5-10 for 5 boards plus shipping (usually DHL or a cheaper "global
direct" option), and about a week door to door.

## Building it

1. Socket in first (notch toward "PI SIDE"), then R1, C1, the three headers J1-J3 (short ends
   through the board), J4 if you want the expansion header, R2 and LED1 if you're fitting the
   power light (LED's flat side to the square pad), and C2 last (stripe toward the chip, pushed
   right down).
2. Solder from the bottom: about 30 joints (about 45 with J4 and the light). Trim the legs to
   about 1.5 mm. Don't touch the JA links.
3. Test with the multimeter (chip out): test pad **5V** to test pad **GND** must **not** beep; nor
   J2 5V to J2 GND, nor J3 5V to J3 GND.
4. Push the 74AHCT125 in, notch toward the Pi side.
5. Set it on the four posts, top up, J1 toward the Pi, exactly where the perfboard went
   (build guide Part 20), and screw it down with four M2 x 6 screws.
6. Plug in cables 3, 4 and 5 exactly as before (J1 GND / DATA / 5V, J2 5V / GND / DATA,
   J3 GND / 5V: the labels are printed beside each pin). At power-up the power light comes on,
   and with a multimeter on DC volts, test pad 5V reads about 5 V.

## Files

| File | What |
|---|---|
| `make_hub_pcb.py` | builds the board in KiCad from code (run with KiCad's Python) |
| `domino-hub.kicad_pcb` | the KiCad board: open it to look round or change it |
| `domino-hub-gerbers.zip` | **upload this to PCBWay**: copper, mask, silkscreen, outline and drill files |
| `drc-report.txt` | KiCad's design-rule check: 0 violations, 0 unconnected pads, 0 footprint errors |
| `check_nets.py` | checks every pin's net on the saved board against the circuit table above (it matches) |
| `gerbers/` | the unzipped manufacturing files, plus drill maps (PDF) for checking |
| `domino.pretty/`, `fp-lib-table`, `domino-hub.kicad_pro` | the custom 3-hole C1 footprint and the KiCad project that finds it |
| `domino-hub-bom.csv` | parts list |
| `render-top.png`, `render-bottom.png`, `render-3d.png` | KiCad 3D renders of the finished board |

Rebuild everything after a change (KiCad 10, installed for this user):

```
set K=%LOCALAPPDATA%\Programs\KiCad\10.0\bin
"%K%\python.exe" make_hub_pcb.py
"%K%\kicad-cli.exe" pcb drc --severity-all --refill-zones --save-board -o drc-report.txt domino-hub.kicad_pcb
"%K%\python.exe" check_nets.py
"%K%\kicad-cli.exe" pcb export gerbers -o gerbers/ -l F.Cu,B.Cu,F.Silkscreen,B.Silkscreen,F.Mask,B.Mask,Edge.Cuts --subtract-soldermask domino-hub.kicad_pcb
"%K%\kicad-cli.exe" pcb export drill -o gerbers/ --excellon-separate-th --generate-map domino-hub.kicad_pcb
```

then zip the `.g*` and `.drl` files from `gerbers/` as `domino-hub-gerbers.zip`.
