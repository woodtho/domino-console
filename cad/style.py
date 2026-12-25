"""The Domino design language, shared by every printed part.

Two colours only: WHITE and BLACK PLA+. Big soft radii, one edge treatment, one slot
size, and one set of animal marks. The same marks (same proportions, same colours) are
drawn by the on-screen art in discd/src/screens.rs, so token, case and TV all match.

Animal marks are 2D sketches centred on the head, sized by head radius r, y up.
Each returns (outline, features, body_colour, feature_colour): the token is printed in
body_colour, with a filament swap to feature_colour for the raised features.
"""
from math import radians
from build123d import *

# --- colours --------------------------------------------------------------------
WHITE = "white"
BLACK = "black"

# --- proportions ------------------------------------------------------------------
CORNER_R = 24.0        # plan-view corner radius of the case
SOFT_EDGE = 6.0        # the case's top edge: a broad 45 deg chamfer (prints cleanly face down)
EDGE_BREAK = 0.6       # every other outside edge: a small chamfer
REVEAL = 1.0           # the groove where the white deck meets the black base
SLOT_W = 3.0           # every vent and grille slot
SLOT_PITCH = 6.0
GROOVE = (1.0, 0.6)    # decorative ring grooves: width, depth
FEATURE_H = 1.0        # raised two-colour features on tokens and emblems


def _u(sk_list):
    out = sk_list[0]
    for s in sk_list[1:]:
        out += s
    return out


def _round(sk, k):
    """Round the inside corners of a sketch (grow then shrink)."""
    return offset(offset(sk, k), -k)


def panda(r):
    ears = [Pos(sx * 0.74 * r, 0.70 * r) * Circle(0.36 * r) for sx in (-1, 1)]
    head = Circle(r)
    outline = _round(_u([head] + ears), 0.08 * r)
    feats = []
    for sx in (-1, 1):
        # black ears with a thin white gap where they meet the head
        feats.append(Pos(sx * 0.74 * r, 0.70 * r) * Circle(0.36 * r - 0.05 * r) - Circle(r + 0.06 * r))
        patch = Pos(sx * 0.38 * r, 0.02 * r) * Rot(0, 0, sx * 35) * Ellipse(0.24 * r, 0.33 * r)
        eye = Pos(sx * 0.36 * r, 0.06 * r) * Circle(0.105 * r)
        pupil = Pos(sx * 0.37 * r, 0.05 * r) * Circle(0.05 * r)
        feats.append(patch - eye + pupil)
    feats.append(Pos(0, -0.26 * r) * Ellipse(0.13 * r, 0.09 * r))
    return outline, _u(feats), WHITE, BLACK


def bear(r):
    ears = [Pos(sx * 0.72 * r, 0.72 * r) * Circle(0.34 * r) for sx in (-1, 1)]
    outline = _round(_u([Circle(r)] + ears), 0.08 * r)
    feats = []
    for sx in (-1, 1):
        feats.append(Pos(sx * 0.70 * r, 0.70 * r) * Circle(0.17 * r))
        feats.append(Pos(sx * 0.36 * r, 0.08 * r) * Circle(0.10 * r) - Pos(sx * 0.37 * r, 0.07 * r) * Circle(0.05 * r))
    muzzle = Pos(0, -0.30 * r) * Ellipse(0.40 * r, 0.30 * r)
    nose = Pos(0, -0.20 * r) * Ellipse(0.13 * r, 0.09 * r)
    feats.append(muzzle - nose)
    return outline, _u(feats), BLACK, WHITE


def bunny(r):
    ears = [Pos(sx * 0.34 * r, 1.10 * r) * Rot(0, 0, -sx * 8) * Ellipse(0.20 * r, 0.60 * r) for sx in (-1, 1)]
    outline = _round(_u([Circle(r)] + ears), 0.08 * r)
    feats = []
    for sx in (-1, 1):
        feats.append(Pos(sx * 0.34 * r, 1.12 * r) * Rot(0, 0, -sx * 8) * Ellipse(0.08 * r, 0.42 * r))
        feats.append(Pos(sx * 0.36 * r, 0.04 * r) * Circle(0.10 * r))
    feats.append(Pos(0, -0.20 * r) * Ellipse(0.10 * r, 0.07 * r))
    return outline, _u(feats), WHITE, BLACK


def cat(r):
    """A black cat: pointed ears with white insides, white almond eyes with slit pupils."""
    def tri(pts):
        return Polygon(*[(x * r, y * r) for x, y in pts])
    # build the right ear (tips rounded: shrink, then grow), mirror it for the left
    ear = offset(offset(tri([(0.26, 0.70), (0.95, 0.36), (0.82, 1.14)]), -0.07 * r), 0.07 * r)
    inner = _round(tri([(0.46, 0.78), (0.82, 0.58), (0.77, 0.97)]), 0.02 * r)
    outline = Circle(r) + ear + mirror(ear, Plane.YZ)
    outline = outline.clean()
    try:
        outline = _round(outline, 0.05 * r)
    except RuntimeError:
        pass
    feats = [inner, mirror(inner, Plane.YZ)]
    for sx in (-1, 1):
        eye = Pos(sx * 0.36 * r, 0.04 * r) * Ellipse(0.10 * r, 0.14 * r)
        slit = Pos(sx * 0.36 * r, 0.04 * r) * Ellipse(0.032 * r, 0.10 * r)
        feats.append(eye - slit)
    feats.append(Pos(0, -0.22 * r) * Ellipse(0.09 * r, 0.06 * r))
    for dx, dy in ((-0.16, 0.76), (0.0, 0.80), (0.16, 0.76)):
        feats.append(Pos(dx * r, dy * r) * SlotOverall(0.22 * r, 0.07 * r, rotation=90))
    return outline, _u(feats), BLACK, WHITE


def dog(r):
    """A white puppy: long floppy black ears, a black patch round one eye, a big round nose."""
    ears = [Pos(sx * 0.86 * r, 0.12 * r) * Rot(0, 0, sx * 20) * Ellipse(0.28 * r, 0.56 * r) for sx in (-1, 1)]
    outline = _round(_u([Circle(r)] + ears), 0.08 * r)
    feats = []
    for sx in (-1, 1):
        # the ears lie over the sides of the head: black, a little inside the outline
        feats.append(Pos(sx * 0.86 * r, 0.12 * r) * Rot(0, 0, sx * 20) * Ellipse(0.23 * r, 0.51 * r))
    # her left eye (viewer's left) sits in a patch; the other is a plain dot
    patch = Pos(-0.36 * r, 0.10 * r) * Rot(0, 0, -15) * Ellipse(0.23 * r, 0.27 * r)
    eye = Pos(-0.36 * r, 0.06 * r) * Circle(0.105 * r)
    pupil = Pos(-0.35 * r, 0.05 * r) * Circle(0.05 * r)
    feats.append(patch - eye + pupil)
    feats.append(Pos(0.36 * r, 0.06 * r) * Circle(0.09 * r))
    feats.append(Pos(0, -0.24 * r) * Ellipse(0.17 * r, 0.115 * r))
    # mouth: a short line down from the nose, then a smile either side
    feats.append(Pos(0, -0.40 * r) * SlotOverall(0.18 * r, 0.055 * r, rotation=90))
    for sx in (-1, 1):
        feats.append(Pos(sx * 0.09 * r, -0.455 * r) * SlotOverall(0.21 * r, 0.055 * r, rotation=sx * 28))
    return outline, _u(feats), WHITE, BLACK


def bird(r):
    """A round black bird: a three-feather crest, white ringed eyes and a white beak."""
    crest = [Pos(0, 1.10 * r) * Ellipse(0.12 * r, 0.30 * r)] + [
        Pos(sx * 0.24 * r, 1.02 * r) * Rot(0, 0, -sx * 32) * Ellipse(0.11 * r, 0.25 * r) for sx in (-1, 1)]
    outline = _round(_u([Circle(r)] + crest), 0.06 * r)
    feats = []
    for sx in (-1, 1):
        eye = Pos(sx * 0.36 * r, 0.12 * r) * Circle(0.13 * r)
        pupil = Pos(sx * 0.35 * r, 0.11 * r) * Circle(0.065 * r)
        feats.append(eye - pupil)
        # soft cheeks
        feats.append(Pos(sx * 0.56 * r, -0.20 * r) * Ellipse(0.10 * r, 0.065 * r))
    beak = Polygon((-0.17 * r, -0.08 * r), (0.17 * r, -0.08 * r), (0, -0.36 * r))
    feats.append(offset(offset(beak, -0.04 * r), 0.04 * r))
    return outline, _u(feats), BLACK, WHITE


ANIMALS = dict(panda=panda, bear=bear, bunny=bunny, cat=cat, dog=dog, bird=bird)


def slot(length, rotation=0):
    """The one vent/grille slot."""
    return SlotOverall(length, SLOT_W, rotation=rotation)
