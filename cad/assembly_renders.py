r"""Step-by-step assembly views for the build guide: cad\out\assembly\*.png

Run:  .venv\Scripts\python.exe cad\assembly_renders.py      (from the project folder, several minutes)

Uses the same printed solids as the STLs and the bought-part shapes from enclosure.keepouts(),
drawn with cad/render.py. In each view the parts added in that step are orange, parts added
earlier are grey (the Pi green), printed parts are their real black or white.
"""
import sys
from pathlib import Path

import numpy as np
import trimesh

import enclosure as E
from preview_case import mesh, WHITE, BLACK, COL
from render import render, Item

OUT = Path(__file__).parent / "out" / "assembly"
ONLY = set(sys.argv[1:])     # optional: render just these views (names as in the file names)
NEW = (0.90, 0.50, 0.18)
OLD = (0.62, 0.62, 0.62)
PI = (0.30, 0.55, 0.42)

DECK_KO = ["pause button nut", "pause button + wires", "pause button flange", "pause button actuator",
           "24-LED ring", "12-LED ring", "disc reader", "disc reader stop screw"]


def flip(m):
    """Turn a deck part upside down (about the case's front-back axis), as it lies on the bench."""
    m = m.copy()
    m.apply_transform(trimesh.transformations.rotation_matrix(np.pi, (0, 1, 0)))
    return m


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    print("building...")
    solids = {k: f() for k, f in E.SOLIDS.items()}
    M = {k: mesh(v, k) for k, v in solids.items()}
    ko = {k: mesh(v, f"ko-{i}") for i, (k, v) in enumerate(E.keepouts().items())}
    print("bought parts:", ", ".join(ko))

    def printed(k, f=None):
        m = M[k] if f is None else f(M[k])
        return Item(m, COL[E.COLOURS[k]], 0.3 if E.COLOURS[k] == "white" else 0.35)

    def bought(names, colour, f=None):
        return [Item(ko[n] if f is None else f(ko[n]), colour, 0.25) for n in names if n in ko]

    # ---- deck, upside down on the bench
    pause = ["pause button nut", "pause button + wires", "pause button flange", "pause button actuator"]
    rings = ["24-LED ring", "12-LED ring"]
    reader = ["disc reader", "disc reader stop screw"]
    screws = ["ring clamp screws"]
    # the 24-LED ring sits in the deck's halo channel under its C-shaped clamp; the 12-LED ring is
    # clamped to the token dish, so it's shown on the dish, never floating in the deck
    deck_steps = [
        ("deck-1-inserts", [printed("lid", flip)], []),
        ("deck-2-pause", [printed("lid", flip), printed("pause_cap", flip), printed("button_bracket", flip)],
         [(pause, NEW)]),
        ("deck-3-big-ring", [printed("lid", flip), printed("pause_cap", flip), printed("button_bracket", flip)],
         [(pause, OLD), (["24-LED ring"], NEW)]),
        ("deck-3a-halo-clamp", [printed("lid", flip), printed("pause_cap", flip), printed("button_bracket", flip),
                                Item(flip(M["halo_clamp"]), NEW, 0.3)],
         [(pause, OLD), (["24-LED ring"], OLD)]),
    ]
    for name, its, groups in deck_steps:
        if ONLY and name not in ONLY:
            continue
        its = list(its)
        for names, c in groups:
            its += bought(names, c, flip)
        render(its, size=(1500, 1050), elev=62, azim=-70, zoom=1.12).save(OUT / f"{name}.png")
        print(name)
    # the small ring on the token dish, close up (dish upside down, as it's fitted)
    if not ONLY or "deck-3b-dish-ring" in ONLY:
        render([printed("token_dish", flip)] + bought(["12-LED ring"], NEW, flip),
               size=(1500, 1050), elev=58, azim=-70, zoom=1.05).save(OUT / "deck-3b-dish-ring.png")
        print("deck-3b-dish-ring")
    if not ONLY or "deck-3c-dish-clamps" in ONLY:
        render([printed("token_dish", flip), Item(flip(M["ring_clamps"]), NEW, 0.3)]
               + bought(["12-LED ring"] + screws, OLD, flip),
               size=(1500, 1050), elev=58, azim=-70, zoom=1.05).save(OUT / "deck-3c-dish-clamps.png")
        print("deck-3c-dish-clamps")
    # the disc reader in its rails, and the tab that stops it sliding out (floor upside down)
    if not ONLY or "deck-5a-disc-stop" in ONLY:
        render([printed("well_floor", flip), Item(flip(M["disc_stop"]), NEW, 0.3)]
               + bought(["disc reader"], OLD, flip) + bought(["disc reader stop screw"], NEW, flip),
               size=(1500, 1050), elev=52, azim=35, zoom=1.05).save(OUT / "deck-5a-disc-stop.png")
        print("deck-5a-disc-stop")
    # the token reader on the bench, seen from behind: into its holder, then the bars
    for name, extra in [("reader-1-holder", bought(["token reader"], NEW)),
                        ("reader-2-bars", bought(["token reader"], OLD) + [Item(M["reader_bars"], NEW, 0.35)]
                         + bought(["token reader screws"], OLD))]:
        if not ONLY or name in ONLY:
            render([printed("reader_holder")] + extra, size=(1500, 1050), elev=24, azim=55, zoom=1.0).save(OUT / f"{name}.png")
            print(name)
    # the dish and the floor themselves are the new parts in steps 4 and 5: draw them again in orange
    for name, part, groups in [("deck-4-dish-new", "token_dish", [(pause, OLD), (rings + screws, OLD)]),
                               ("deck-5-floor-new", "well_floor", [(pause, OLD), (rings + screws, OLD), (reader, NEW)])]:
        if ONLY and name not in ONLY:
            continue
        its = [printed("lid", flip), printed("pause_cap", flip), printed("button_bracket", flip),
               printed("halo_clamp", flip), printed("ring_clamps", flip)]
        if part == "well_floor":
            its += [printed("token_dish", flip), printed("disc_stop", flip)]
        its.append(Item(flip(M[part]), NEW, 0.3))
        for names, c in groups:
            its += bought(names, c, flip)
        render(its, size=(1500, 1050), elev=62, azim=-70, zoom=1.12).save(OUT / f"{name}.png")
        print(name)

    # ---- base, right way up
    pi = ["Pi 5 + cooler"]
    tok = ["token reader", "token reader screws", "reader holder screws"]
    hub = ["hub board + wires", "hub board screws"]
    usb = ["front USB body", "front USB nut"]
    pwr = ["power button flange", "power button nut", "power button + wires"]
    base_steps = [
        ("base-1-empty", []),
        ("base-2-pi", [(pi, NEW)]),
        ("base-3-token-reader", [(pi, PI), (tok, NEW)]),
        ("base-4-hub-usb-power", [(pi, PI), (tok, OLD), (hub + usb + pwr, NEW)]),
        ("base-5-cables", [(pi, PI), (tok, OLD), (hub + usb + pwr, OLD),
                           (["USB cable coil", "USB cables to Pi", "GPIO plugs + wires", "token reader plug + wires"], NEW)]),
    ]
    for name, groups in base_steps:
        if ONLY and name not in ONLY:
            continue
        its = [printed("base")]
        if any(names is tok for names, _ in groups):
            its += [printed("reader_holder"), printed("reader_bars")]
        for names, c in groups:
            its += bought(names, c)
        render(its, size=(1500, 1050), elev=55, azim=-55, zoom=1.15).save(OUT / f"{name}.png")
        print(name)
    # the back, to show the power button from outside
    if not ONLY or "base-6-back" in ONLY:
        render([printed("base")] + bought(pwr, NEW), size=(1500, 1050), elev=18, azim=118, zoom=1.15).save(
            OUT / "base-6-back.png")
        print("base-6-back")
    if ONLY and "close-1-lower" not in ONLY:
        return
    # closing: the deck lowered over the base
    its = [printed("base"), printed("reader_holder"), printed("reader_bars")] + bought(pi, PI) + bought(tok + hub + usb + pwr, OLD)
    lift = 70.0
    for k in ("lid", "pause_cap", "button_bracket", "token_dish", "well_floor", "ring_clamps", "halo_clamp", "disc_stop"):
        its.append(Item(M[k], COL[E.COLOURS[k]], 0.3, (0, 0, lift)))
    its += [Item(ko[n], OLD, 0.25, (0, 0, lift)) for n in pause + rings + screws + reader if n in ko]
    render(its, size=(1500, 1150), elev=20, azim=-58, zoom=1.0).save(OUT / "close-1-lower.png")
    print("close-1-lower")


if __name__ == "__main__":
    main()
