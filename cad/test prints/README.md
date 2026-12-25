# Test prints

Small pieces to check every fit before printing the big case parts (the deck and base
take many hours each). Most are cut straight out of the real case parts, so if a test
fits, the full part will too.

![The test pieces as they lie on the bed](test-prints.png)

Print them in PLA+ with the case settings: 0.2 mm layers, 3 walls, 4 top / 4 bottom
layers, 20 % gyroid. **Turn Generate Support off** in Cura (it fills the coin pocket with
support hatching, so the coin won't go in). Every STL is already lying the right way up for the bed.
Rebuild them after changing `cad/measurements.toml`:

```
.venv\Scripts\python.exe cad\test_prints.py
```

Start with 01-03 (quick, and they check the printer's own sizing), then the rest.

| # | File | Colour | You'll need | What to check |
|---|------|--------|-------------|---------------|
| 01 | `01-coin-pocket.stl` | black | one NFC coin | **Pause at layer 13** and drop the coin in: it should sit flat, below the top of the pocket. After the print, hold it on a reader: it's the same 1 mm floor as a disc. |
| 02 | `02-token-slot.stl` | either | a printed token | The token's tab slides in without forcing and drops about 29 mm until the cheeks rest on top. It should be easy enough for a child: drop it in with no aiming or pushing. (`SLOT_CLEAR` in `cad/parts.py` is 1.1 mm; 0.5 printed snug.) |
| 03 | `03-insert-holes.stl` | black | M2.5 and M3 heat-set inserts | Front row M2.5, back row M3. Middle hole = the size the case uses; left (notched end) 0.2 mm smaller, right 0.2 mm bigger. Iron at 190-210 °C: the insert should go in straight and grip. If the left or right hole works better, tell me. |
| 04 | `04-power-button.stl` | black | a push button and its nut | A slice of the back wall. The button goes through the 12.5 mm hole (no forcing), its flange sits in the round bezel, and the nut tightens from behind. |
| 05 | `05-usb-mount.stl` | black | the front USB mount and nut | A slice of the front wall, standing up as the case prints. The mount's collar goes through the 30.4 mm hole, the plate sits flat on the outside, and the nut tightens against the raised ring inside (not on the end of the collar). |
| 06 | `06-pause-button.stl` | white | `cad/out/pause-cap.stl`, `button-bracket.stl`, a push button, 2 M3 inserts, 2 M3 x 8 screws | The deck round the pause button. Drop the cap in from underneath, fit the button in the bracket, screw the bracket on. Press the cap: it should **click** and spring back, with no rubbing. |
| 07 | `07-token-reader.stl` | black | `cad/out/reader-holder.stl`, `reader-bars.stl`, an NFC reader with its straight 4-pin header soldered, 8 M3 inserts, 8 M3 x 6 screws, a printed token | The piece of floor under the token reader, with the token slot at its real height. Put the reader in the holder from the back (4-pin edge down, flat side forward) and screw the two bars over its side edges: no rattle, and the bars touch only bare board. Slide the holder onto the posts from the back, under the slot, and screw it down. Nothing on the reader should touch the slot. Drop a token in; once the reader is wired, check it reads. |
| 08 | `08-dish-and-halo.stl` | white | `cad/out/token-dish.stl`, `ring-clamps.stl`, `halo-clamp.stl`, both LED rings, 7 M3 inserts, 7 M3 x 6 screws | The deck round the token dish (largest test, ~94 x 112 mm). The 24-LED ring slides over the thin dish wall and its LEDs sit in the halo groove; the 12-LED ring's centre hole goes over the four small ribs on the slot pocket and the two ring clamps screw it to the dish; the halo clamp goes between the big ring and the dish, and the dish's three screws tighten it. Shake it: neither ring should rattle or turn. **Light the rings**: the LEDs should show as soft dots through the white plastic. |
| 09 | `09-lid-fit-base.stl` | black | test 10 | The top 8 mm of the base's front-left corner. |
| 10 | `10-lid-fit-deck.stl` | white | test 09 | The matching corner of the deck, printed top down. Its lip should drop into 09 with a little play and no forcing, and the outsides should line up. Too tight or too loose: change `FIT` in `cad/enclosure.py` (0.45 mm each side). Print these before the full base and deck, which take many hours each. |
| 11 | `11-hub-screw.stl` | black | an M2 x 6 screw (and the hub board, if you have it) | One corner post of the hub board. The screw should cut its own thread, pull the board down and hold. Splits or won't bite: change `HUB_SCREW` in `cad/enclosure.py`. |

Tell me what you find, with a photo if something doesn't fit, and I'll adjust the
design.
