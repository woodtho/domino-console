# Domino: printed parts

Everything is printed in **two colours of PLA+: black and white**. The case is a white top
deck on a black base; the records are black; the animal tokens are two-colour prints.
The design language (radii, edges, slots, animal marks) lives in `style.py` and is shared
with the TV art (`discd/src/screens.rs`), so the case, tokens and screens match.

```
.venv\Scripts\python.exe cad\parts.py          # disc, tokens, slot test   (~10 s)
.venv\Scripts\python.exe cad\enclosure.py      # case parts + collision check (~1 min)
.venv\Scripts\python.exe cad\preview_case.py   # case renders (~2 min each)
.venv\Scripts\python.exe cad\preview.py        # parts render
```

STLs land in `cad/out/`, already oriented for the bed. Renders: `case-hero.png`,
`case-back.png`, `case-exploded.png`, `case-inside.png`, `parts.png`.

**Bed:** the deck and base are 218 x 190 mm: a **220 x 220 mm bed** or larger (turn the
skirt/brim off, or use a 200 x 220+ area). Everything else is small.

## Parts

| File | Colour | Qty | On the bed | Supports | Pauses / swaps (0.2 mm layers) |
|---|---|---|---|---|---|
| `case-lid.stl` | WHITE | 1 | top face down (as exported) | none | - |
| `case-base.stl` | BLACK | 1 | floor down | none (the rear port window bridges 44 mm: bridging on) | - |
| `well-floor.stl` | BLACK | 1 | disc side down | none | - |
| `token-dish.stl` | WHITE | 1 | top face down | none | - |
| `pause-cap.stl` | BLACK | 1 | top ("II") down; the flange is a 45 deg cone | none | - |
| `button-bracket.stl` | BLACK | 1 | flat | none | - |
| `ring-clamps.stl` | WHITE | 1 (a left and right pair) | flat, raised curve up | none | - |
| `halo-clamp.stl` | WHITE | 1 | flat | none | - |
| `reader-holder.stl` | BLACK | 1 | foot down | none | - |
| `reader-bars.stl` | BLACK | 1 (two the same) | flat | none | - |
| `disc-stop.stl` | BLACK | 1 | plate down, lip up | none | - |
| `game-disc.stl` | BLACK | one per game | label up | none | **layer 13**: drop in the NFC coin |
| `token-panda.stl` | WHITE body | one per player | face up | none | **layer 13** coin, **layer 26** swap to BLACK |
| `token-bear.stl` | BLACK body | | face up | none | **layer 13** coin, **layer 26** swap to WHITE |
| `token-bunny.stl` | WHITE body | | face up | none | **layer 13** coin, **layer 26** swap to BLACK |
| `token-cat.stl` | BLACK body (a black cat) | | face up | none | **layer 13** coin, **layer 26** swap to WHITE |
| `token-dog.stl` | WHITE body | | face up | none | **layer 13** coin, **layer 26** swap to BLACK |
| `token-bird.stl` | BLACK body | | face up | none | **layer 13** coin, **layer 26** swap to WHITE |
| `token-slot-test.stl` | either | 1 | open end up | none | - (more fit tests in `test prints/`) |

At a coin pause: a dab of glue stick in the pocket, press the coin in flat, resume.
(In Cura: *Extensions > Post Processing > Modify G-Code > Pause at height*, by layer.)

Suggested settings: 0.2 mm layers, 3 walls, 4 top / 4 bottom layers, 20 % gyroid infill.
The deck and base want 25 % infill for stiffness.

## Sizes

- Case: **218 x 190 x 74 mm**. Black base 52 mm, white deck 22 mm with a broad 6 mm
  soft edge. Corner radius 24 mm. Walls 2.8 mm.
- Record: **100 mm**, 4 mm thick, label recess for a **2" (50.8 mm) round sticker**.
  The well is 103 mm with two finger dips; the record sits 2 mm below the deck.
- Tokens: head 54 mm across, 5 mm thick, 1 mm raised features; the tab goes 29 mm into
  the slot and the whole coin ends up below the dish. Six animals, three of each colour:
  panda, bunny and dog are white with black features; bear, cat and bird are black with
  white features. The dog's floppy ears make it 64 mm wide; they hang 11 mm above the dish.
- Pause button: **36 mm** cap, rises 2.5 mm above the deck, 1.5 mm press to click.
- Tag to reader: token 3.2 mm, disc 3.7 mm (PN532 reads 25 mm NTAG215 coins to ~10 mm).

## Hardware

| What | Qty | Where |
|---|---|---|
| Heat-set insert M2.5 | 4 | Pi standoffs (base) |
| Heat-set insert M3 | 26 | 4 corner columns, 4 well bosses, 3 dish bosses, 2 pause bosses (deck); 4 clamp posts (token dish); 4 reader-holder posts (base); 4 in the reader holder; 1 (well floor) |
| M2.5 x 6 screw | 4 | Pi |
| M3 x 10 screw | 4 | base into the deck's corner columns, from underneath |
| M3 x 6 screw | 20 | well floor (4), token dish (3), small ring's clamps (4), reader bars (4), reader holder (4), disc reader stop (1) |
| M2 x 6 screw (head 4 mm or less) | 4 | hub board, straight into the plastic posts |
| M3 x 8 screw | 2 | button bracket |
| 12 mm panel push button | 2 | pause (in the bracket), power (rear wall) |
| Rubber feet, 12.7 mm | 4 | recesses under the base |

Inserts at 190-210 C (PLA+ goes soft above that and the insert tilts).

Clearances: this printer makes round holes about 0.6 mm small across (fit tests,
2026-12-23), so holes for bought parts are about 1.2 mm over the part's size: M3 screws
3.8 mm, the 12 mm buttons 12.5 mm, the USB mount 30.4 mm, the pause cap 37.4 mm for 36. The
token slot is the tab + 1.1 mm, so a child can drop a token in easily.

## Assembly order

1. Inserts into the base (Pi, reader holder posts), the deck (columns, bosses), the token dish (4
   clamp posts), the reader holder (4) and the well floor (1).
2. Pause: drop the cap into its hole from **underneath** the deck (its flange keeps it
   captive), push the 12 mm button through the bracket, tighten its nut, screw the
   bracket onto the two bosses. Press the cap: it should click and spring back.
3. With the deck upside down: the 24-LED ring over the dish's thin wall, LEDs into the
   halo channel under the deck, wires toward the front; lay `halo-clamp` on its back, gap to
   the front. The 12-LED ring into the channel
   under the token dish (LEDs up, wires along its front groove): its centre hole goes
   over the four small ribs on the slot pocket's ends, which centre it; screw the two `ring-clamps`
   to the dish's posts (4 x M3 x 6), raised curve against the ring. Dish onto its three bosses: its
   screws squeeze the halo clamp and the big ring against the deck. Disc reader into the
   rails under the well floor, then screw `disc-stop` to the post at the rails' open end (M3 x 6)
   so it can't slide back out. Floor onto its four bosses.
4. Pi on its standoffs; token reader into `reader-holder` from the back (4-pin edge at the
   bottom, flat side forward, straight pins out the back), the two `reader-bars` over its side
   edges (4 x M3 x 6), then the holder onto its four posts (4 x M3 x 6); hub board onto its
   posts (4 x M2 x 6); front USB mount through its round hole (nut inside).
   Coil the USB cables in front, zip-tie them to the floor anchors.
5. Lower the deck onto the base (the lip locates it), turn it over, four M3 x 10 screws.

`enclosure.py` checks every bought part, plug, wire bend, the cable coil, a record in the
well and a token in the slot against the printed parts: it must report `collisions: none`.
Bought-part sizes live in `measurements.toml`: measure yours, change the number there and re-run
the script. Each section says whether its numbers came from calipers, a photo or a listing.

## The pause and power buttons (12 mm momentary)

Sizes used (in `measurements.toml`, measured with calipers 2026-12-22):
11.3 mm thread (12.5 mm hole), a 14.2 mm flange 2.2 mm thick that sits on the panel, a 9.1 mm
actuator standing 3.2 mm above the flange, and 25.8 mm under the panel (19.9 mm body plus
5.9 mm solder tabs). The lock nut is about 15.5 mm across its corners (from the photo).
The deck's button bracket and the rear wall are 3.0 and 2.8 mm thick, inside the button's
5 mm panel limit.

The pause cap's stem ends in a 1 mm cup that sits over the actuator, so a press always
lands square. The cup's rim has 2.2 mm to go before it reaches the button's flange; the switch
clicks at about 1.5 mm. Below the bracket there's 20 mm of room above the floor for the
wires. The power button's flange sits in the 1 mm bezel on the rear wall, so it and the
actuator stand about 4 mm proud.

With the button screwed into the bracket, the cap should rest on the actuator, not hang on
its flange: lift the cap gently and it should be free to rise about 0.5 mm before the flange
stops it.
