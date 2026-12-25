r"""Small test prints, so each fit can be checked before the big case parts are printed.

Run:  .venv\Scripts\python.exe cad\test_prints.py      (from the project folder)
Writes STLs (already lying flat for the bed) and a picture to "cad\test prints\".

Most pieces are cut straight out of the real case parts (enclosure.py), so a test that
fits means the full part will fit too. Re-run this after changing measurements.toml.
What each piece checks, and how to print it, is in "cad/test prints/README.md".
"""
import tempfile
from pathlib import Path

import trimesh
from build123d import *

import parts as P
import enclosure as E
import style as S
from render import render, Item

OUT = Path(__file__).parent / "test prints"
TMP = Path(tempfile.mkdtemp())
COL = {"white": (0.94, 0.94, 0.92), "black": (0.10, 0.10, 0.11)}


def flat(shape, how):
    """Lay a piece on the bed: 'up' as it sits in the case, 'flip' top face down,
    'front' its front (-y) face down, 'back' its back (+y) face down."""
    rot = {"up": Rot(0, 0, 0), "flip": Rot(180, 0, 0), "front": Rot(90, 0, 0), "back": Rot(-90, 0, 0)}[how]
    s = rot * shape
    bb = s.bounding_box()
    return Pos(-bb.center().X, -bb.center().Y, -bb.min.Z) * s


def cut(solid, x0, x1, y0, y1, z0, z1):
    return solid & E.box(x0, x1, y0, y1, z0, z1)


# --- pieces cut from the real parts ----------------------------------------------------
LIP_CORNER = (-E.W / 2 - 1, -E.W / 2 + 55, -E.D / 2 - 1, -E.D / 2 + 55)   # front-left corner


def lid_fit_base(base):
    """The top 8 mm of the base's front-left corner: the deck's lip drops inside it."""
    return cut(base, *LIP_CORNER, E.SPLIT - 8, E.SPLIT + 1)


def lid_fit_deck(lid):
    """The matching corner of the deck: its lip and the first 6 mm of wall above the split."""
    return cut(lid, *LIP_CORNER, E.SPLIT - E.LIP_H - 1, E.SPLIT + 6)


def pause_test(lid):
    """The deck round the pause button: its hole, guide sleeve and the bracket's bosses."""
    px, py = E.PAUSE["x"], E.PAUSE["y"]
    return cut(lid, px - 38, px + 38, py - 25, py + 25, E.BRACKET_TOP - 1, E.H + 1)


def dish_test(lid):
    """The deck round the token dish: the thin dish wall, the halo channel for the 24-LED
    ring and the dish's three screw bosses. The real token-dish.stl screws onto it."""
    d = E.DISH
    keep = E.cyl(56.0, E.H, d["cx"], d["cy"], E.Z_PLATE_TOP - 1) & E.box(-103, -9.5, -60, 90, 0, E.H + 1)
    return lid & keep


def usb_test(base):
    """A square of the front wall with the USB mount's hole and the ring its nut clamps on."""
    ux, uz = E.USB
    # standing up with a strip of floor, as the case prints: the hole is horizontal
    return cut(base, ux - 25, ux + 25, -E.D / 2 - 1, -E.D / 2 + 6, 0, uz + 22)


def power_test(base):
    """A square of the back wall with the power button's hole and bezel."""
    x, z = E.POWER
    return cut(base, x - 15, x + 15, E.D / 2 - 6, E.D / 2 + 1, z - 15, z + 15)


def reader_test(base, dish):
    """The floor under the token reader with its four posts, and the token slot standing at its
    real height on a column. The real reader-holder and reader-bars screw onto it, so this
    checks the reader against the slot as they sit in the closed case."""
    cx, cy = E.DISH["cx"], E.DISH["cy"]
    p = cut(base, cx - 31, cx + 31, 0.0, 36.0, 0, 20)
    bb = (dish & E.box(cx - 25, cx + 25, cy - 8, cy + 8, 0, E.Z_PLATE_BOT - 6)).bounding_box()
    # the slot's pocket cut from the dish, up to the floor the token's cheeks rest on
    p += cut(dish, bb.min.X, bb.max.X, bb.min.Y, bb.max.Y, 0, E.Z_PLATE_TOP)
    # the column fits through the open front of the holder's foot, and stays clear of its shelf
    y1 = E.token_reader_y() - E.READER["lip_t"] - 0.4
    return p + E.box(cx - 16.5, cx + 16.5, bb.min.Y, y1, E.FLOOR - 0.01, bb.min.Z + 0.01)


def hub_screw_test(base):
    """One corner post of the hub board: does an M2 screw cut its own thread and hold?"""
    px, py = E.PART["perf_pegs"]
    x, y = E.PERF[0] + px / 2, E.PERF[1] - py / 2
    return cut(base, x - 9, x + 9, y - 9, y + 9, 0, E.PCB_Z + 1)


# --- simple test blocks ---------------------------------------------------------------
def insert_test():
    """Heat-set insert holes: the size the case uses in the middle, 0.2 mm smaller on the
    left and 0.2 mm bigger on the right. M2.5 on the front row, M3 on the back row."""
    blk = Box(48, 26, 8, align=(Align.CENTER, Align.CENTER, Align.MIN))
    blk = fillet(blk.edges().filter_by(Axis.Z), 3.0)
    for row, key in ((-6.5, "m25"), (6.5, "m3")):
        d, depth = E.INSERT[key]
        for i, dd in enumerate((-0.2, 0.0, 0.2)):
            x = -15 + 15 * i
            blk -= Pos(x, row, 8 - depth) * Cylinder((d + dd) / 2, depth + 1, align=(Align.CENTER, Align.CENTER, Align.MIN))
    # one notch on the left end marks the "smaller" side
    blk -= Pos(-24, 0, 4) * Box(2, 3, 9)
    return blk


def coin_test():
    """A 34 mm puck with exactly the disc's coin pocket: practise the layer-13 pause and
    check the coin drops in flat, then the reader range through the same 1 mm floor."""
    d = P.DISC
    puck = Cylinder(17.0, 4.0, align=(Align.CENTER, Align.CENTER, Align.MIN))
    puck = chamfer(puck.edges().group_by(Axis.Z)[0], d["chamfer"])
    puck -= Pos(0, 0, d["floor"]) * Cylinder(P.POCKET_D / 2, P.POCKET_H, align=(Align.CENTER, Align.CENTER, Align.MIN))
    return puck


TESTS = [
    # (file, what, colour, how it lies, maker)
    ("01-coin-pocket", "coin pocket + pause", "black", "up", lambda s: coin_test()),
    ("02-token-slot", "token slot fit", "white", "up", lambda s: P.token_slot_test()),
    ("03-insert-holes", "heat-set inserts", "black", "up", lambda s: insert_test()),
    ("04-power-button", "power button hole", "black", "back", lambda s: power_test(s["base"])),
    ("05-usb-mount", "front USB mount", "black", "up", lambda s: usb_test(s["base"])),
    ("06-pause-button", "pause button + cap", "white", "flip", lambda s: pause_test(s["lid"])),
    ("07-token-reader", "token reader + slot", "black", "up", lambda s: reader_test(s["base"], s["dish"])),
    ("08-dish-and-halo", "dish, halo + LED ring", "white", "flip", lambda s: dish_test(s["lid"])),
    ("09-lid-fit-base", "deck-to-base fit: base corner", "black", "up", lambda s: lid_fit_base(s["base"])),
    ("10-lid-fit-deck", "deck-to-base fit: deck corner", "white", "flip", lambda s: lid_fit_deck(s["lid"])),
    ("11-hub-screw", "hub board screw", "black", "up", lambda s: hub_screw_test(s["base"])),
]


def main():
    OUT.mkdir(exist_ok=True)
    solids = {"base": E.base(), "lid": E.lid(), "dish": E.token_dish()}
    items = []
    rows = ([], [])                                     # small pieces in front, big ones behind
    for i, (name, what, colour, how, make) in enumerate(TESTS):
        part = flat(make(solids), how)
        export_stl(part, str(OUT / f"{name}.stl"))
        bb = part.bounding_box()
        print(f"{name}.stl  {what}: {bb.size.X:.0f} x {bb.size.Y:.0f} x {bb.size.Z:.1f} mm, solids {len(part.solids())}")
        f = TMP / f"{name}.stl"
        export_stl(part, str(f), tolerance=0.03, angular_tolerance=0.2)
        rows[0 if i < 5 or i == 10 else 1].append((trimesh.load(f, force="mesh"), COL[colour], bb.size.X))
    for r, (row, y) in enumerate(zip(rows, (-45.0, 60.0))):
        total = sum(w for _, _, w in row) + 14 * (len(row) - 1)
        x = -total / 2
        for m, c, w in row:
            items.append(Item(m, c, 0.35, (x + w / 2, y, 0)))
            x += w + 14
    img = render(items, size=(1800, 1100), elev=42, azim=-90, zoom=1.5)
    img.save(OUT / "test-prints.png")
    print("wrote", OUT / "test-prints.png")


if __name__ == "__main__":
    main()
