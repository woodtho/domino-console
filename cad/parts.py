r"""Game disc (a mini record) and player tokens (animals) for the Domino.

Run:  .venv\Scripts\python.exe cad\parts.py      (from the project folder)
Writes STLs to cad\out\ and prints the layers to pause at.

The NFC coin's size comes from measurements.toml (with every other bought part); the
printer's layer heights are in PRINT below.

Parts (black and white PLA+ only)
- game-disc.stl         BLACK. A 100 mm record: raised centre label with a recess for a 2"
                        (50.8 mm) round sticker, a finely grooved field with two smooth
                        track gaps, and a rounded rim that small fingers can lift. The NFC
                        coin sits under the label (pause to drop it in).
- token-<animal>.stl    One per animal: panda, bear, bunny, cat (black), dog, bird. A flat animal head on a
                        tab; the tab (with the NFC coin inside) slides into the console's
                        slot so the animal stands facing her. Printed in the body colour,
                        with a filament swap for the raised features (style.py).
- token-slot-test.stl   A small block with the console's token slot, to check the fit.
"""
from pathlib import Path
from math import sqrt
from build123d import *

import style
import measurements

OUT = Path(__file__).parent / "out"
OUT.mkdir(exist_ok=True)

# --- bought parts (measurements.toml) -------------------------------------------
_coin = measurements.get("nfc_coin")      # sizes live in measurements.toml
TAG = dict(dia=_coin["diameter"], thick=_coin["thickness"])
TAG_CLEAR = dict(dia=1.0, thick=0.6)     # pocket = tag + clearance (26.0 across, 1.4 mm deep, open until layer 13)
POCKET_D = TAG["dia"] + TAG_CLEAR["dia"]
POCKET_H = TAG["thick"] + TAG_CLEAR["thick"]

# --- printer ------------------------------------------------------------------
PRINT = dict(first_layer=0.2, layer=0.2)

# --- game disc (record) ---------------------------------------------------------
DISC = dict(
    dia=100.0,
    floor=1.0,                 # plastic under the tag (reader side): thin for range
    label_dia=58.0, label_h=4.0,           # raised centre label plateau
    sticker_dia=52.0, sticker_depth=0.4,   # recess for a 2" (50.8 mm) round sticker
    field_h=3.0,               # grooved area, lower than the label like a real record
    groove_w=0.5, groove_pitch=1.0, groove_depth=0.3,
    gaps=(38.0, 43.0),         # radii of the smooth bands between "tracks"
    gap_w=1.8,
    bead_w=3.2, bead_h=3.8,    # rounded rim: a little proud, easy to lift
    chamfer=0.5,               # bottom edge, hides elephant's foot
)

# --- player tokens --------------------------------------------------------------
TOKEN = dict(
    thick=5.0,                 # body thickness; also the tab thickness that goes in the slot
    face_h=style.FEATURE_H,    # raised features (filament swap at z = thick)
    floor=1.0,                 # plastic under the tag
    tab_w=30.0,                # tag pocket (26.0) + 2.0 mm walls
    tab_wall=2.0,              # plastic below the tag at the tab's tip
    head_r=27.0,
)

SLOT_CLEAR = 1.1               # slot = tab + this, in width and thickness (0.5 printed snug: 2026-12-23)


def pocket_top(floor):
    return floor + POCKET_H


def pause_layer(z):
    """1-based number of the first layer that starts at height z (Cura 'pause at layer')."""
    fl, lh = PRINT["first_layer"], PRINT["layer"]
    return 2 + round((z - fl) / lh)


def cyl(r, h, z=0.0):
    return Pos(0, 0, z) * Cylinder(r, h, align=(Align.CENTER, Align.CENTER, Align.MIN))


def ring(r_in, r_out, h, z=0.0):
    return cyl(r_out, h, z) - cyl(r_in, h + 2, z - 1)


# ------------------------------------------------------------------------------
def disc():
    d = DISC
    R = d["dia"] / 2
    r_label = d["label_dia"] / 2

    body = cyl(R, d["field_h"])
    body = chamfer(body.edges().group_by(Axis.Z)[0], d["chamfer"])
    lab = cyl(r_label, d["label_h"])
    lab = fillet(lab.edges().group_by(Axis.Z)[-1], 0.6)
    body += lab
    bead = ring(R - d["bead_w"], R, d["bead_h"])
    bead = fillet(bead.edges().group_by(Axis.Z)[-1], 1.2)
    body += bead

    # grooves: concentric rings in the field, skipping the track gaps
    r_lo, r_hi = r_label + 1.2, R - d["bead_w"] - 1.0
    z = d["field_h"] - d["groove_depth"]
    grooves = None
    r = r_lo
    while r + d["groove_w"] <= r_hi:
        in_gap = any(abs(r + d["groove_w"] / 2 - g) < d["gap_w"] / 2 for g in d["gaps"])
        if not in_gap:
            g = ring(r, r + d["groove_w"], d["groove_depth"] + 1, z)
            grooves = g if grooves is None else grooves + g
        r += d["groove_pitch"]
    body -= grooves

    body -= cyl(POCKET_D / 2, POCKET_H, d["floor"])
    body -= cyl(d["sticker_dia"] / 2, d["sticker_depth"] + 1, d["label_h"] - d["sticker_depth"])
    return body


# ------------------------------------------------------------------------------
def token_layout():
    """Positions (mm) of the token's parts. Origin = middle of the tab's tip."""
    t = TOKEN
    pocket_cy = t["tab_wall"] + POCKET_D / 2
    pocket_top_y = pocket_cy + POCKET_D / 2
    # The head's circle must be wider than the slot only above the tag, so the
    # whole tag goes into the slot (next to the reader).
    slot_half = (t["tab_w"] + SLOT_CLEAR) / 2
    rise = sqrt(t["head_r"] ** 2 - slot_half ** 2)
    head_cy = pocket_top_y + 1.5 + rise
    stop_y = head_cy - rise
    return dict(pocket_cy=pocket_cy, head_cy=head_cy, stop_y=stop_y, pocket_top=pocket_top_y)


def token_sketches(animal="panda"):
    """(outline, features, body colour, feature colour) of a token, origin at the tab tip."""
    t, L = TOKEN, token_layout()
    hc = L["head_cy"]
    outline, feats, body_c, feat_c = style.ANIMALS[animal](t["head_r"])
    tab = Pos(0, hc / 2) * RectangleRounded(t["tab_w"], hc, 3.0)
    shape = tab + Pos(0, hc) * outline
    try:
        shape = offset(offset(shape, 2.0), -2.0)       # soften where the tab meets the head
    except (RuntimeError, ValueError):
        # some outlines (the bunny's ears) break the offset: soften just the joint instead,
        # using the head's circle, clipped to the area round where the tab meets it
        base = tab + Pos(0, hc) * Circle(t["head_r"])
        joint = Pos(0, L["stop_y"] / 2 + 1.5) * Rectangle(t["tab_w"] + 8, L["stop_y"] + 3)
        try:
            shape = shape + (offset(offset(base, 2.0), -2.0) & joint)
        except (RuntimeError, ValueError):
            pass
    return shape, Pos(0, hc) * feats, body_c, feat_c


def token(animal="panda"):
    t = TOKEN
    outline, feats, _, _ = token_sketches(animal)
    body = extrude(outline, t["thick"])
    try:
        body = chamfer(body.edges().group_by(Axis.Z)[0], 0.4)
    except Exception:
        pass
    try:
        body = fillet(body.edges().group_by(Axis.Z)[-1], 1.0)
    except Exception:
        pass
    body += Pos(0, 0, t["thick"]) * extrude(feats, t["face_h"])
    L = token_layout()
    body -= Pos(0, L["pocket_cy"], t["floor"]) * Cylinder(
        POCKET_D / 2, POCKET_H, align=(Align.CENTER, Align.CENTER, Align.MIN))
    # lead-in chamfer on the tab's tip so it finds the slot easily
    try:
        tip = body.edges().filter_by(Axis.X).group_by(Axis.Y)[0]
        body = chamfer(tip, 0.8)
    except Exception:
        pass
    return body


def token_features(animal="panda"):
    """Just the raised features (for two-colour renders)."""
    _, feats, _, _ = token_sketches(animal)
    return Pos(0, 0, TOKEN["thick"]) * extrude(feats, TOKEN["face_h"])


def token_slot_test():
    """A block with the token slot, to test the fit. The token should drop in until the
    head's cheeks rest on the top, with the whole tag below the surface."""
    t, L = TOKEN, token_layout()
    depth = L["stop_y"] + 2.0
    w, th = t["tab_w"] + SLOT_CLEAR, t["thick"] + SLOT_CLEAR
    block = Box(w + 12, th + 12, depth + 2.4, align=(Align.CENTER, Align.CENTER, Align.MIN))
    block = fillet(block.edges().filter_by(Axis.Z), 4.0)
    slot = Pos(0, 0, 2.4) * Box(w, th, depth + 1, align=(Align.CENTER, Align.CENTER, Align.MIN))
    block -= slot
    return chamfer(block.edges().group_by(Axis.Z)[-1], style.EDGE_BREAK)


ANIMAL_NAMES = tuple(style.ANIMALS)


if __name__ == "__main__":
    L = token_layout()
    parts = [("game-disc", disc())] + [(f"token-{a}", token(a)) for a in ANIMAL_NAMES] + [
        ("token-slot-test", token_slot_test())]
    for name, part in parts:
        export_stl(part, str(OUT / f"{name}.stl"))
        bb = part.bounding_box()
        print(f"{name}: {bb.size.X:.1f} x {bb.size.Y:.1f} x {bb.size.Z:.1f} mm, solids: {len(part.solids())}")
    print(f"disc:   BLACK. Pause at layer {pause_layer(pocket_top(DISC['floor']))} to drop in the tag "
          f"(pocket top z={pocket_top(DISC['floor']):.1f})")
    for a in ANIMAL_NAMES:
        _, _, body_c, feat_c = style.ANIMALS[a](TOKEN["head_r"])
        print(f"token-{a}: {body_c.upper()} body, pause at layer {pause_layer(pocket_top(TOKEN['floor']))} "
              f"for the tag, then layer {pause_layer(TOKEN['thick'])} to swap to {feat_c.upper()}")
    print(f"tokens go {L['stop_y']:.1f} mm into the slot; tag top is at {L['pocket_top']:.1f} mm")
