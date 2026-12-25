r"""Domino enclosure, version 3: black and white.

Run:  .venv\Scripts\python.exe cad\enclosure.py      (from the project folder)
Writes to cad\out\ (all PLA+, two colours only):
  case-lid.stl        WHITE  the top deck: record well, token dish, the big pause button's
                             sleeve, a debossed panda mark and the rear exhaust grille. Its
                             corner columns reach the base floor; screws go in from below.
                             Print upside down (top face on the bed).
  case-base.stl       BLACK  the lower shell: Pi standoffs, posts for the token reader's holder and
                             the hub board, cable-tie anchors, round front USB mount, side and floor vents,
                             rear ports and power button. Print floor down.
  well-floor.stl      BLACK  floor of the record well; the disc reader slides into rails under it
  token-dish.stl      WHITE  floor of the token dish: the slot, and LED channels under a thin
                             skin so the 12-LED ring shows through as soft dots (the 24-LED ring is a halo
                             under the deck round the dish)
  pause-cap.stl       BLACK  the 36 mm pause button: captive in the deck, presses a 12 mm button
  button-bracket.stl  BLACK  holds the 12 mm button under the pause cap (2 x M3 into the deck)
  ring-clamps.stl     WHITE  a left and right pair that screw the 12-LED ring to the token dish
  halo-clamp.stl      WHITE  a flat C that clamps the 24-LED ring between the deck and the dish
  reader-holder.stl   BLACK  stands the token reader behind the slot; screws to posts on the base floor
  reader-bars.stl     BLACK  two bars that clamp the token reader's board into its holder
  disc-stop.stl       BLACK  a tab screwed under the well floor so the disc reader can't slide out
and checks that nothing inside collides: the bought parts, their plugs and the room their
wires need to bend, the USB cable coil, a disc in the well and a token in its slot.

Sizes of the bought parts come from measurements.toml (calipers where measured, otherwise
datasheets and listings). Edit that file, not PART below.

Top view (front = -Y, where she sits):

      .---------------------------------------------------------.
     /     |  |  |  |  |  |  |  grille  |  |  |  |  |  |  |       \    rear: HDMI + USB-C,
    |          ______                         ________             |        power button
    |        /  dish  \                     /  record  \           |
    |       |  (token) |                   |    well    |          |
    |        \________/                     \__________/           |
    |   (panda)               ( II )                                |
     \__________________________________________[ USB  USB ]______/     front: USB mount
"""
from pathlib import Path
from math import cos, sin, radians, sqrt
from build123d import *

import parts as P
import style as S
import measurements

OUT = Path(__file__).parent / "out"
OUT.mkdir(exist_ok=True)

# --- bought parts (from measurements.toml) ----------------------------------------
_pi, _nfc, _btn = (measurements.get(k) for k in ("raspberry_pi", "nfc_reader", "push_button"))
_led, _usb, _perf = (measurements.get(k) for k in ("led_rings", "usb_panel", "perfboard"))
PART = dict(
    pi=tuple(_pi["board"]),
    pi_holes=tuple(_pi["holes"]),
    pi_ports=dict(usbc=_pi["port_usbc"], hdmi0=_pi["port_hdmi0"], hdmi1=_pi["port_hdmi1"]),
    pi_gpio=tuple(_pi["gpio"]),
    pi_top=_pi["height_above"],
    pi_jacks=(tuple(_pi["jack_x"]), tuple(_pi["jack_y"]), _pi["jack_height"]),
    pn532=(_nfc["width"], _nfc["height"], _nfc["thickness"]),
    pn532_parts=_nfc["parts_height"],
    pn532_hole_d=_nfc["hole_diameter"],
    pn532_hole_inset=_nfc["hole_inset"],
    ring24=tuple(_led["ring24"]),
    ring12=tuple(_led["ring12"]),
    ring_pcb=_led["pcb"], led_h=_led["led_height"], led_w=_led["led_width"],
    led_circle24=_led["led_circle24"], led_circle12=_led["led_circle12"],
    button_thread=_btn["thread"],
    button_hole=_btn["thread"] + 1.2,       # printed holes come out small; +0.7 printed tight (2026-12-23)
    button_flange_d=_btn["flange_diameter"],
    button_flange_h=_btn["flange_height"],
    button_cap_d=_btn["cap_diameter"],
    button_cap_h=_btn["cap_height"],
    button_body=_btn["body_with_flange"] - _btn["flange_height"],   # under the flange
    button_tabs=_btn["terminals"],
    button_widest=_btn["nut_corners"],
    button_nut_t=_btn["nut_thickness"],
    button_panel_max=_btn["thread_length"] - _btn["nut_thickness"],
    button_click=_btn["press_to_click"],
    usb_plate=(_usb["front_plate"], _usb["plate_thickness"]),
    usb_lip=(_usb["lip"], _usb["lip_thickness"]),
    usb_hole=_usb["lip"] + 1.2,             # the lip goes through; +0.6 printed as a press fit (2026-12-23)
    usb_thread=(_usb["thread"], _usb["thread_length"]),
    usb_nut=(_usb["nut_corners"], _usb["nut_thickness"]),
    usb_depth=_usb["depth"],
    usb_bend=_usb["cable_bend"],
    perfboard=tuple(_perf["board"]), perf_pegs=tuple(_perf["peg_spacing"]),
    cap=(measurements.get("capacitor")["diameter"], measurements.get("capacitor")["height"]),
)
PART["button_above"] = PART["button_flange_h"] + PART["button_cap_h"]   # actuator top above the panel
PART["button_depth"] = PART["button_body"] + PART["button_tabs"]       # under the panel, to the tabs' tips
WIRE = dict(dupont=14.0, header=8.5, bend=10.0)
INSERT = dict(m25=(3.4, 4.5), m3=(4.1, 6.0))   # heat-set insert hole (dia, depth)
# This printer makes round holes about 0.6 mm small across (2026-12-23 fit tests: the USB
# hole at lip + 0.6 and the button hole at thread + 0.7 both came out tight), so every
# printed hole a bought part must pass through gets about 1.2 mm over the part's size.
M3_CLEAR = 3.8                # M3 screw clearance hole (prints about 3.2-3.4)
M3_HEAD = (7.0, 3.4)          # counterbore for an M3 socket head (5.5 x 3.0): dia, depth

# --- shell ----------------------------------------------------------------------
W, D, H = 218.0, 190.0, 74.0
SPLIT = 52.0                  # height of the black base; the white deck is above
WALLT, FLOOR = 2.8, 3.0
LID = WALLT                   # the deck's top skin (the shell is offset by WALLT)
FIT, LIP_H, LIP_T = 0.45, 5.0, 1.4  # FIT: gap each side between the deck's lip and the base wall
LIP_LEAD = 0.6                # chamfer on the lip's bottom outer edge, so it finds the base
WALL_DROP = 6.0               # how deep the well and dish sit below the deck
PLATE = 2.4                   # well floor and dish plate thickness
WELL = dict(cx=45.0, cy=14.0, dia=P.DISC["dia"] + 3.0, notch_r=11.0,
            boss_r=57.0, boss_angles=(30, 150, 210, 330))
DISH = dict(cx=-56.0, cy=14.0, dia=71.6, boss_r=50.5, boss_angles=(90, 215, 325))
# dia 71.6: the dish's 1.2 mm wall is then 74.0 across, 1.0 under the halo ring's 75.0 hole
# boss_r: the dish's screw posts sit outside the 24-LED halo ring; the angles keep them
# off the left wall and the record well, and leave the front (270) open for the ring's wires
DISH_WALL = 1.2               # the dish's wall: thin, so the 75 mm halo ring slides over it
SKIN = 0.8                    # white plastic left over each LED, so it shows as a soft dot
PAUSE = dict(x=0.0, y=-62.0, cap_d=36.0, hole_d=37.4, sleeve=10.0, rise=2.5,
             flange_d=41.0, stem_d=14.0, cup_depth=1.0, boss_dx=27.0)
# cup_depth: the cup's rim must stay clear of the button's flange through the whole press
EMBLEM = dict(x=-80.0, y=-66.0, r=8.5)
POWER = (-70.0, 30.0)         # rear wall: x, z
USB = (55.0, 24.0)            # front wall: x, z
PI_SD_EDGE_X = W / 2 - 20.0
STANDOFF = 5.0
PERF = (-62.0, -52.0)         # hub board: level shifter + connectors
# hub board: M2 x 6 screws through its 2.2 mm holes, straight into the standoffs' plastic
# (2.1 mm holes print about 1.6, right for an M2 thread to cut into)
HUB_SCREW = dict(post_r=3.0, hole_d=2.1, depth=5.5)

Z_LID = H - LID               # underside of the deck's top
Z_PLATE_TOP = H - WALL_DROP   # top of the well floor / dish plate
Z_PLATE_BOT = Z_PLATE_TOP - PLATE
CRUSH = 0.1                   # crush ribs squeeze each NFC reader board by this much
# Token reader: a separate holder, screwed to four posts on the base floor. The board stands with
# its 4-pin edge (the 40.6 mm one) at the bottom and its flat side to the token; the parts, up to
# 4 mm tall, and the straight pins face the open back. Two bars clamp its side edges.
READER = dict(side=0.3, lip=1.5, lip_t=1.4, post_w=9.0, post_d=6.9, post_top=55.0,
              screw_x=25.1, screw_z=(31.0, 52.0), bar_t=2.4, bar_z=(24.0, 59.0), bar_over=2.0,
              foot=(30.0, 4.5, 33.5, 2.6), foot_screws=((25.0, 9.0), (25.0, 29.5)), lift=5.0,
              hole_depth=5.8, pin_up=5.9)
DISC_RIB = 0.3                # ribs under the well floor: the disc reader sits this far below it
# disc reader stop: after the board slides in, a small tab screwed to a post under the well floor
# blocks its plug end (x, y from the well's centre; lip: the part that stands behind the board)
DISC_STOP = dict(post=(-27.5, 26.5), post_r=4.2, post_h=4.4, hole_depth=5.8, plate=2.4,
                 lip=(13.5, 19.0), lip_t=2.4, gap=0.15)
# 12-LED ring: ribs on the slot pocket's ends centre its hole and keep it in place while the
# clamps go on
RING12_RIB = dict(y=3.0, w=0.8, below=1.5)
# Both LED rings are clamped with screws (2026-12-25; before, only those ribs held the small one).
# SQUEEZE: how much each clamp is oversize, so tightening the screws grips the ring's board.
SQUEEZE = 0.1
# Small ring: two mirrored clamps under the dish, each on two M3 posts outside the ring. Angles
# are degrees round the dish for the right-hand one: it stops short of the wires at the front
# (270) and of the token reader behind the slot pocket.
CLAMP12 = dict(a0=-60.0, a1=5.0, screws=(-50.0, -8.0), screw_r=30.0, post_r=4.2, post_h=4.4,
               r0=19.5, r1=24.0, r_out=34.4, plate=2.4, hole_depth=5.8)
# Big ring: a flat C between its board and the dish's arms; the dish's own three screws pull it up.
CLAMP24 = dict(r0=37.7, r1=45.0, gap=34.0)      # gap: degrees left open at the front for the wires
PI_PORT_EDGE_Y = D / 2 - WALLT - 1.1
PCB_Z = FLOOR + STANDOFF      # underside of the Pi's board

# pause button heights (at rest the cap sits on the button's actuator)
CAP_TOP = H + PAUSE["rise"]
SLEEVE_BOT = Z_LID - PAUSE["sleeve"]
FLANGE_TOP = SLEEVE_BOT - 0.5
STEM_BOT = FLANGE_TOP - 4.5                      # bottom rim of the stem's centring cup
CONTACT = STEM_BOT + PAUSE["cup_depth"]           # where the cup rests on the actuator
BRACKET_TOP = CONTACT - PART["button_above"]      # the bracket is the button's panel
BRACKET_T = 3.0
assert BRACKET_T <= PART["button_panel_max"], "bracket too thick for the button's thread"


def at(x, y, z=0.0):
    return Pos(x, y, z)


def cyl(r, h, x=0.0, y=0.0, z=0.0):
    return at(x, y, z) * Cylinder(r, h, align=(Align.CENTER, Align.CENTER, Align.MIN))


def box(x0, x1, y0, y1, z0, z1):
    return at((x0 + x1) / 2, (y0 + y1) / 2, z0) * Box(
        x1 - x0, y1 - y0, z1 - z0, align=(Align.CENTER, Align.CENTER, Align.MIN))


def polar(cx, cy, r, a):
    return cx + r * cos(radians(a)), cy + r * sin(radians(a))


def union(items):
    items = list(items)
    out = items[0]
    for it in items[1:]:
        out += it
    return out


def wall_slot(x, y, z, length, normal, vertical=False):
    """A style slot cut through a wall whose normal is 'x' or 'y'."""
    sk = S.slot(length, rotation=90 if vertical else 0)
    if normal == "x":
        return at(x, y, z) * Rot(0, 90, 0) * Rot(0, 0, 90) * extrude(sk, 6, both=True)
    return at(x, y, z) * Rot(90, 0, 0) * extrude(sk, 6, both=True)


# --- outlines ---------------------------------------------------------------------
def well_hole_2d():
    w = WELL
    r = w["dia"] / 2
    notches = [at(*polar(0, 0, r, a)) * Circle(w["notch_r"]) for a in (90, 270)]
    return at(w["cx"], w["cy"]) * union([Circle(r)] + notches)


def dish_hole_2d():
    return at(DISH["cx"], DISH["cy"]) * Circle(DISH["dia"] / 2)


def floor_plate_2d(hole2d, cx, cy, boss_r, angles):
    lobes = [at(*polar(cx, cy, boss_r, a)) * Circle(5.0) for a in angles]
    arms = [at(cx, cy) * Rot(0, 0, a) * Pos(boss_r / 2, 0) * Rectangle(boss_r, 10.0) for a in angles]
    return union([offset(hole2d, 2.6)] + lobes + arms)


def ring24_z():
    """(bottom, top) of the halo ring's board: its top against the deck's underside."""
    return Z_LID - PART["ring_pcb"], Z_LID


def pi_hole_xy():
    hx0, hx1, hy0, hy1 = PART["pi_holes"]
    return [(PI_SD_EDGE_X - hx, PI_PORT_EDGE_Y - hy) for hx in (hx0, hx1) for hy in (hy0, hy1)]


def corners():
    """Screw columns: tucked into each rounded corner, close to the wall."""
    cx, cy = W / 2 - S.CORNER_R, D / 2 - S.CORNER_R
    k = (S.CORNER_R - WALLT - 5.5) / sqrt(2)      # overlaps the lid's lip: merged, not tangent
    return [(sx * (cx + k), sy * (cy + k)) for sx in (-1, 1) for sy in (-1, 1)]


def pause_boss_xy():
    return [(PAUSE["x"] + s * PAUSE["boss_dx"], PAUSE["y"]) for s in (-1, 1)]


def disc_reader_z():
    """(bottom, top) of the disc reader's board, pressed against the well floor's ribs.
    The board is CRUSH thinner here so the ribs' squeeze doesn't count as a collision."""
    top = Z_PLATE_BOT - DISC_RIB
    return top - PART["pn532"][2] + CRUSH, top


# --- token reader holder (screws to the base floor, behind the slot) --------------
def token_reader_y():
    """y of the PN532's front face: just behind the slot pocket's back wall."""
    slot_t = P.TOKEN["thick"] + P.SLOT_CLEAR
    return DISH["cy"] + slot_t / 2 + 1.2 + 0.5


def token_reader_size():
    """(width, height) of the token reader's board as it stands: 4-pin edge at the bottom."""
    bw, bh, _ = PART["pn532"]
    return bh, bw


def token_reader_z():
    top = Z_PLATE_BOT - PART["ring_pcb"] - 0.6
    return top - token_reader_size()[1], top


def reader_foot_xy():
    return [(DISH["cx"] + s * x, y) for s in (-1, 1) for x, y in READER["foot_screws"]]


def reader_holder():
    """The token reader's holder, a separate part. The board goes in from the open back, onto a
    shelf and against two front lips; the clamp bars screw to the side posts behind it."""
    r = READER
    w, _ = token_reader_size()
    y0 = token_reader_y()
    z0, z1 = token_reader_z()
    zf = FLOOR + r["lift"]
    x_in, x_edge = w / 2 - r["lip"], w / 2 + r["side"]
    y_lip = y0 - r["lip_t"]
    y_back = y0 + PART["pn532"][2] - SQUEEZE                 # just short of the board's back: the bars grip
    fx, fy0, fy1, ft = r["foot"]
    p = box(-fx, fx, fy0, fy1, zf, zf + ft)
    p -= box(-17.3, 17.3, fy0 - 1, y_lip, zf - 1, zf + ft + 1)
    p += box(-x_edge, x_edge, y_lip, y_back, zf, z0)                                 # shelf
    for s in (-1, 1):
        def side(xa, xb, *rest):
            return box(min(s * xa, s * xb), max(s * xa, s * xb), *rest)
        p += side(x_in, x_edge + 0.01, y_lip, y0, zf, z1)                            # front lip
        p += side(x_edge, x_edge + 2.5, y_lip, y_back, zf, z1)                       # side wall
        p += side(x_edge, x_edge + r["post_w"], y_back - r["post_d"], y_back, zf, r["post_top"])
        for z in r["screw_z"]:
            p -= at(s * r["screw_x"], y_back + 0.01, z) * Rot(90, 0, 0) * Cylinder(
                INSERT["m3"][0] / 2, r["hole_depth"], align=(Align.CENTER, Align.CENTER, Align.MIN))
        for x, y in r["foot_screws"]:
            p -= cyl(M3_CLEAR / 2, ft + 2, s * x, y, zf - 1)
    return at(DISH["cx"], 0) * p


def reader_bars():
    """The two bars that clamp the token reader's side edges. Both are the same part."""
    r = READER
    w, _ = token_reader_size()
    y = token_reader_y() + PART["pn532"][2] - SQUEEZE
    out = []
    for s in (-1, 1):
        xa, xb = sorted((s * (w / 2 - r["bar_over"]), s * (w / 2 + r["side"] + r["post_w"])))
        b = box(xa, xb, y, y + r["bar_t"], *r["bar_z"])
        for z in r["screw_z"]:
            b -= at(s * r["screw_x"], y - 1, z) * Rot(-90, 0, 0) * Cylinder(
                M3_CLEAR / 2, r["bar_t"] + 2, align=(Align.CENTER, Align.CENTER, Align.MIN))
        out.append(b)
    return at(DISH["cx"], 0) * Compound(children=[q for b in out for q in b.solids()])


def tie_anchor(x, y, along_y=True):
    a = box(-4.5, 4.5, -2, 2, 0, 5) - box(-2.5, 2.5, -3, 3, -1, 3)
    if along_y:
        a = Rot(0, 0, 90) * a
    return at(x, y, FLOOR) * a


TIES = [(-24, -30, False), (-24, -3, False), (-24, 40, False), (30, -14, True), (75, -14, True)]


# --- parts ----------------------------------------------------------------------
def base():
    outer = extrude(RectangleRounded(W, D, S.CORNER_R), SPLIT)
    outer = chamfer(outer.edges().group_by(Axis.Z)[0], 1.5)                # bed edge
    outer = chamfer(outer.edges().group_by(Axis.Z)[-1], S.REVEAL)          # parting groove
    inner = at(0, 0, FLOOR) * extrude(
        RectangleRounded(W - 2 * WALLT, D - 2 * WALLT, S.CORNER_R - WALLT), SPLIT)
    b = outer - inner

    for x, y in pi_hole_xy():
        b += cyl(3.4, STANDOFF, x, y, FLOOR)
        b -= cyl(INSERT["m25"][0] / 2, INSERT["m25"][1] + 0.01, x, y, PCB_Z - INSERT["m25"][1])
    px, py = PART["perf_pegs"]
    for sx in (-1, 1):
        for sy in (-1, 1):
            x, y = PERF[0] + sx * px / 2, PERF[1] + sy * py / 2
            b += cyl(HUB_SCREW["post_r"], STANDOFF, x, y, FLOOR)
            b -= cyl(HUB_SCREW["hole_d"] / 2, HUB_SCREW["depth"] + 0.01, x, y, FLOOR + STANDOFF - HUB_SCREW["depth"])
    for x, y in corners():
        b += cyl(5.0, 2.0, x, y, FLOOR)
        b -= cyl(M3_CLEAR / 2, FLOOR + 3, x, y, -0.5)
        b -= cyl(M3_HEAD[0] / 2, M3_HEAD[1], x, y, -0.01)   # counterbore: the head sits flush
    for x, y in reader_foot_xy():                       # posts for the token reader's holder
        b += cyl(4.2, READER["lift"], x, y, FLOOR)
        b -= cyl(INSERT["m3"][0] / 2, READER["hole_depth"] + 0.01, x, y,
                 FLOOR + READER["lift"] - READER["hole_depth"])
    for x, y, along in TIES:
        b += tie_anchor(x, y, along)

    # floor intake vents under the Pi, and rubber-feet recesses (12.7 mm bumpons)
    for i in range(12):
        x = 12 + i * S.SLOT_PITCH
        b -= at(x, 62, -1) * extrude(S.slot(34, rotation=90), FLOOR + 2)
    for sx in (-1, 1):
        for sy in (-1, 1):
            b -= cyl(6.8, 0.6, sx * 82, sy * 66, -0.01)

    # side grilles: rows of style slots
    for z in (18, 24, 30, 36):
        b -= wall_slot(W / 2 - WALLT / 2, 62, z, 44, "x")
        b -= wall_slot(-W / 2 + WALLT / 2, 10, z, 60, "x")
    # rear: HDMI/USB-C window, power button with a bezel, exhaust slots
    xs = [PI_SD_EDGE_X - v for v in PART["pi_ports"].values()]
    win = at((min(xs) + max(xs)) / 2, D / 2, PCB_Z + PART["pi"][2] + 2.0) * Box(
        max(xs) - min(xs) + 16, 12, 13)
    b -= fillet(win.edges().filter_by(Axis.Y), 2.5)
    b -= at(POWER[0], D / 2, POWER[1]) * Rot(90, 0, 0) * Cylinder(PART["button_hole"] / 2, 12)
    b -= at(POWER[0], D / 2, POWER[1]) * Rot(90, 0, 0) * Cylinder(10.5, 2.0)
    for i in range(7):
        b -= wall_slot(-44 + i * S.SLOT_PITCH, D / 2 - WALLT / 2, 32, 20, "y", vertical=True)
    # front: the USB mount's lip goes through a round hole and its plate sits on the wall.
    # A ring inside thickens the wall to just past the lip, so the nut clamps on the ring.
    b += ycyl(PART["usb_nut"][0] / 2 + 2.0, -D / 2 + WALLT - 0.01, usb_clamp_y(), *USB)
    b -= ycyl(PART["usb_hole"] / 2, -D / 2 - 1, usb_clamp_y() + 1, *USB)
    return b


def usb_front_y():
    """y of the USB mount's front face (its plate stands proud of the wall)."""
    return -D / 2 - PART["usb_plate"][1]


def usb_clamp_y():
    """y of the face the USB nut clamps against: the lip's length plus 0.6 mm behind the
    wall's outer face, so the nut tightens on the case, not on the end of the lip."""
    return -D / 2 + max(WALLT, PART["usb_lip"][1] + 0.6)


def ycyl(r, y0, y1, x, z):
    """A cylinder along y from y0 to y1, centred on (x, z)."""
    return at(x, y0, z) * Rot(-90, 0, 0) * Cylinder(r, y1 - y0, align=(Align.CENTER, Align.CENTER, Align.MIN))


def lid():
    outer = at(0, 0, SPLIT) * extrude(RectangleRounded(W, D, S.CORNER_R), H - SPLIT)
    outer = chamfer(outer.edges().group_by(Axis.Z)[-1], S.SOFT_EDGE)
    outer = chamfer(outer.edges().group_by(Axis.Z)[0], S.REVEAL)
    shell = offset(outer, -WALLT, openings=outer.faces().sort_by(Axis.Z)[0])
    iw, id_ = W - 2 * (WALLT + FIT), D - 2 * (WALLT + FIT)
    ir = S.CORNER_R - WALLT - FIT
    lip_outer = extrude(RectangleRounded(iw, id_, ir), LIP_H + 1)
    lip_outer = chamfer(lip_outer.edges().group_by(Axis.Z)[0], LIP_LEAD)    # lead-in
    lip = lip_outer - extrude(
        RectangleRounded(iw - 2 * LIP_T, id_ - 2 * LIP_T, ir - LIP_T), LIP_H + 1)
    lid = shell + at(0, 0, SPLIT - LIP_H) * lip

    gw, gd = S.GROOVE
    for hole2d, spec, wall in ((well_hole_2d(), WELL, 2.4), (dish_hole_2d(), DISH, DISH_WALL)):
        lid += at(0, 0, Z_PLATE_TOP) * extrude(offset(hole2d, wall), WALL_DROP - 0.01)
        for a in spec["boss_angles"]:
            x, y = polar(spec["cx"], spec["cy"], spec["boss_r"], a)
            lid += cyl(4.5, WALL_DROP - 0.01, x, y, Z_PLATE_TOP)
            lid -= cyl(INSERT["m3"][0] / 2, 5.5, x, y, Z_PLATE_TOP - 0.01)
        lid -= at(0, 0, Z_PLATE_TOP - 1) * extrude(hole2d, WALL_DROP + 2)
    # one fine groove ring round the well; the dish gets the LED halo instead
    lid -= at(0, 0, H - gd) * extrude(offset(well_hole_2d(), 4.0 + gw) - offset(well_hole_2d(), 4.0), 1)
    # the halo: a channel under the deck for the 24-LED ring's LEDs, SKIN below the top
    rc, lw = PART["led_circle24"] / 2, PART["led_w"] / 2
    lid -= at(DISH["cx"], DISH["cy"], Z_LID - 0.01) * (
        Cylinder(rc + lw, LID - SKIN + 0.01, align=(Align.CENTER, Align.CENTER, Align.MIN))
        - Cylinder(rc - lw, LID - SKIN + 0.01, align=(Align.CENTER, Align.CENTER, Align.MIN)))

    # corner columns down to the base's screw pads, M3 insert at the bottom
    col_bot = FLOOR + 2.0
    for x, y in corners():
        lid += cyl(4.8, Z_LID - col_bot + 0.5, x, y, col_bot)
        lid -= cyl(INSERT["m3"][0] / 2, INSERT["m3"][1], x, y, col_bot - 0.01)
        # room past the insert for the screw's tip, so an M3 x 10 can't bottom out
        lid -= cyl(M3_CLEAR / 2, 4.0, x, y, col_bot + INSERT["m3"][1] - 0.01)

    # pause button: shallow bezel, hole, guide sleeve, two bosses for the button bracket
    px, py = PAUSE["x"], PAUSE["y"]
    lid += cyl(PAUSE["hole_d"] / 2 + 2.6, PAUSE["sleeve"] + 0.01, px, py, SLEEVE_BOT)
    lid -= cyl(PAUSE["hole_d"] / 2, PAUSE["sleeve"] + LID + 2, px, py, SLEEVE_BOT - 1)
    lid -= cyl(PAUSE["cap_d"] / 2 + 4.0, 1.0, px, py, H - 1.0)
    lid -= at(px, py, H - gd) * extrude(Circle(PAUSE["cap_d"] / 2 + 6.0 + gw) - Circle(PAUSE["cap_d"] / 2 + 6.0), 1)
    for x, y in pause_boss_xy():
        lid += cyl(4.5, Z_LID - BRACKET_TOP + 0.01, x, y, BRACKET_TOP)
        lid -= cyl(INSERT["m3"][0] / 2, INSERT["m3"][1], x, y, BRACKET_TOP - 0.01)

    # debossed panda mark, front left
    outline, feats, _, _ = S.panda(EMBLEM["r"])
    em = at(EMBLEM["x"], EMBLEM["y"])
    lid -= at(0, 0, H - 0.5) * extrude(em * outline, 1)       # the head, shallow
    lid -= at(0, 0, H - 1.1) * extrude(em * feats, 1)         # the features, deeper

    # exhaust grille along the back
    x = -90.0
    while x <= 90.01:
        lid -= at(x, 81, Z_LID - 1) * extrude(S.slot(9, rotation=90), LID + 2)
        x += S.SLOT_PITCH
    return lid


def well_floor():
    w = WELL
    plate2d = floor_plate_2d(well_hole_2d(), w["cx"], w["cy"], w["boss_r"], w["boss_angles"])
    p = at(0, 0, Z_PLATE_BOT) * extrude(plate2d, PLATE)
    for a in w["boss_angles"]:
        x, y = polar(w["cx"], w["cy"], w["boss_r"], a)
        p -= cyl(M3_CLEAR / 2, PLATE + 2, x, y, Z_PLATE_BOT - 1)
    # finger dips so a finger gets under the disc's rim
    for a in (90, 270):
        x, y = polar(w["cx"], w["cy"], w["dia"] / 2, a)
        p -= cyl(w["notch_r"], 2.0, x, y, Z_PLATE_TOP - 1.6)
    # rails for the disc reader underneath (slides in from -x, stops at +x; plug at -x)
    # Crush ribs on the plate's underside press the board down onto the lips, so it is
    # held snug with no screws (the ribs print as small bumps: the plate's top is on the bed).
    bw, bh, bt = PART["pn532"]
    z1 = Z_PLATE_BOT
    lip_top, _ = disc_reader_z()
    lip_top -= CRUSH
    lip_bot = lip_top - 1.2
    for s in (-1, 1):
        y_in, y_edge, y_out = s * (bh / 2 - 1.0), s * (bh / 2 + 0.3), s * (bh / 2 + 1.8)
        wall = box(-bw / 2 - 1.8, bw / 2 + 1.8, min(y_edge, y_out), max(y_edge, y_out), lip_bot, z1)
        lip = box(-bw / 2 - 1.8, bw / 2 + 1.8, min(y_in, y_out), max(y_in, y_out), lip_bot, lip_top)
        p += at(w["cx"], w["cy"]) * (wall + lip)
        for x in (-bw / 3, 0.0, bw / 3):
            p += at(w["cx"], w["cy"]) * box(x - 0.4, x + 0.4, min(y_in, y_edge - s * 0.3),
                                            max(y_in, y_edge - s * 0.3), z1 - DISC_RIB, z1 + 0.01)
    p += at(w["cx"], w["cy"]) * box(bw / 2 + 0.3, bw / 2 + 1.8, -bh / 2 - 1.8, bh / 2 + 1.8, lip_bot, z1)
    # a post for the screw-on stop, beside the rails' open end
    d = DISC_STOP
    x, y = w["cx"] + d["post"][0], w["cy"] + d["post"][1]
    p += cyl(d["post_r"], d["post_h"] + 0.01, x, y, Z_PLATE_BOT - d["post_h"])
    p -= cyl(INSERT["m3"][0] / 2, d["hole_depth"], x, y, Z_PLATE_BOT - d["post_h"] - 0.01)
    return p


def disc_stop():
    """The tab that stops the disc reader sliding out: a plate on the post, with a lip that
    stands behind the board's edge."""
    d = DISC_STOP
    px, py = d["post"]
    top = Z_PLATE_BOT - d["post_h"]
    x1 = -PART["pn532"][0] / 2 - d["gap"]
    p = box(px - d["post_r"], x1, d["lip"][0], py + d["post_r"], top - d["plate"], top)
    p += box(x1 - d["lip_t"], x1, *d["lip"], top - 0.01, disc_reader_z()[1] - 0.4)
    p -= cyl(M3_CLEAR / 2, d["plate"] + 2, px, py, top - d["plate"] - 1)
    return at(WELL["cx"], WELL["cy"]) * p


def token_dish():
    d = DISH
    plate2d = floor_plate_2d(dish_hole_2d(), d["cx"], d["cy"], d["boss_r"], d["boss_angles"])
    p = at(0, 0, Z_PLATE_BOT) * extrude(plate2d, PLATE)
    for a in d["boss_angles"]:
        x, y = polar(d["cx"], d["cy"], d["boss_r"], a)
        p -= cyl(M3_CLEAR / 2, PLATE + 2, x, y, Z_PLATE_BOT - 1)
    # the 12-LED ring's channel from below: its LEDs sit under a SKIN, so each shows as a dot
    ring = PART["ring12"]
    mid = PART["led_circle12"] / 2
    r0, r1 = mid - PART["led_w"] / 2, min(mid + PART["led_w"] / 2, ring[1] / 2 + 0.5)
    p -= at(d["cx"], d["cy"], Z_PLATE_BOT - 0.01) * (
        Cylinder(r1, PLATE - SKIN, align=(Align.CENTER, Align.CENTER, Align.MIN))
        - Cylinder(r0, PLATE - SKIN, align=(Align.CENTER, Align.CENTER, Align.MIN)))
    # a wire groove from the 12-ring out to the plate's edge, toward the halo ring's wires
    p -= at(d["cx"], d["cy"] - (ring[1] / 2 + 39.0) / 2, Z_PLATE_BOT - 0.01) * Box(
        6, 39.0 - ring[1] / 2 + 1, 1.0, align=(Align.CENTER, Align.CENTER, Align.MIN))
    # four posts for the 12-LED ring's clamps, with M3 inserts. The top face stays flat, so the
    # dish prints face down on the bed (pads up there once left it hanging 1.5 mm in the air)
    c = CLAMP12
    for x, y in clamp12_screws():
        p += cyl(c["post_r"], c["post_h"] + 0.01, x, y, Z_PLATE_BOT - c["post_h"])
        p -= cyl(INSERT["m3"][0] / 2, c["hole_depth"], x, y, Z_PLATE_BOT - c["post_h"] - 0.01)
    # token slot and the pocket under it
    sw, st = P.TOKEN["tab_w"] + P.SLOT_CLEAR, P.TOKEN["thick"] + P.SLOT_CLEAR
    depth = P.token_layout()["stop_y"] + 1.0
    pocket = box(-sw / 2 - 1.2, sw / 2 + 1.2, -st / 2 - 1.2, st / 2 + 1.2, Z_PLATE_TOP - depth - 1.2, Z_PLATE_BOT)
    p += at(d["cx"], d["cy"]) * pocket
    # ribs on the pocket's two ends: the 12-LED ring's centre hole presses over them
    # (their outer corners just meet its 35.2 mm hole; the print's slight oversize grips)
    rr, rb = RING12_RIB, PART["ring12"][0] / 2
    x_wall = sw / 2 + 1.2
    y_far = rr["y"] + rr["w"] / 2
    x_rib = sqrt(rb ** 2 - y_far ** 2)
    z_lo = Z_PLATE_BOT - PART["ring_pcb"] - rr["below"]
    if x_rib > x_wall:
        for sx in (-1, 1):
            for sy in (-1, 1):
                xa, xb = sorted((sx * (x_wall - 0.01), sx * x_rib))
                ya, yb = sorted((sy * (rr["y"] - rr["w"] / 2), sy * y_far))
                rib = box(xa, xb, ya, yb, z_lo, Z_PLATE_BOT + 0.01)
                # lead-in: chamfer the rib's outer bottom edge
                edge = rib.edges().group_by(Axis.Z)[0].filter_by(Axis.Y).sort_by(Axis.X)[-1 if sx > 0 else 0]
                rib = chamfer(edge, min(x_rib - x_wall - 0.05, 1.0))
                p += at(d["cx"], d["cy"]) * rib
    p -= at(d["cx"], d["cy"]) * box(-sw / 2, sw / 2, -st / 2, st / 2, Z_PLATE_TOP - depth, Z_PLATE_TOP + 1)
    # soften the slot's mouth
    p -= at(d["cx"], d["cy"], Z_PLATE_TOP - 0.8) * extrude(
        offset(Rectangle(sw, st), 0.8), 1.0, taper=-38)
    return p


def clamp12_screws():
    """The small ring's four clamp screws: right-hand pair, then its mirror image."""
    c = CLAMP12
    return [polar(DISH["cx"], DISH["cy"], c["screw_r"], a if side > 0 else 180 - a)
            for side in (1, -1) for a in c["screws"]]


def sector_2d(r0, r1, a0, a1):
    """A ring segment between two angles (degrees)."""
    n = max(2, int(abs(a1 - a0) / 15) + 1)
    pts = [(0, 0)] + [polar(0, 0, 2 * r1, a0 + (a1 - a0) * i / n) for i in range(n + 1)]
    return (Circle(r1) - Circle(r0)) & Polygon(*pts, align=None)


def ring_clamps():
    """Two mirrored clamps that hold the 12-LED ring up against the dish floor. Each is a flat
    plate screwed to two posts, with a raised arc that presses on the ring's board."""
    c = CLAMP12
    top = Z_PLATE_BOT - c["post_h"]                                # the plate's top: the posts' feet
    ring_bot = Z_PLATE_BOT - PART["ring_pcb"]
    one = at(0, 0, top - c["plate"]) * extrude(sector_2d(c["r0"], c["r_out"], c["a0"], c["a1"]), c["plate"])
    one += at(0, 0, top - 0.01) * extrude(
        sector_2d(c["r0"], c["r1"], c["a0"], c["a1"]), ring_bot + SQUEEZE - top + 0.01)
    for a in c["screws"]:
        x, y = polar(0, 0, c["screw_r"], a)
        one -= cyl(M3_CLEAR / 2, 10, x, y, top - 5)
    pair = [one, mirror(one, about=Plane.YZ)]
    return at(DISH["cx"], DISH["cy"]) * Compound(children=[s for q in pair for s in q.solids()])


def halo_clamp():
    """A flat C that fills the space between the 24-LED ring's board and the dish, so the
    dish's three screws clamp the ring against the deck. Open at the front for the wires."""
    c = CLAMP24
    ring_bot, _ = ring24_z()
    flat = sector_2d(c["r0"], c["r1"], -90 + c["gap"] / 2, 90) + sector_2d(c["r0"], c["r1"], 90, 270 - c["gap"] / 2)
    return at(DISH["cx"], DISH["cy"], Z_PLATE_TOP) * extrude(flat, ring_bot + SQUEEZE - Z_PLATE_TOP)


def pause_cap():
    """The 36 mm pause button, in place (at rest). Captive: its flange is wider than the
    deck's hole, so it goes in from below before the bracket is screwed on."""
    px, py = PAUSE["x"], PAUSE["y"]
    r = PAUSE["cap_d"] / 2
    top = cyl(r, 3.0, px, py, CAP_TOP - 3.0)
    top = fillet(top.edges().group_by(Axis.Z)[-1], 1.6)
    skirt = cyl(r, CAP_TOP - 3.0 - FLANGE_TOP + 0.01, px, py, FLANGE_TOP) - cyl(r - 2.0, 30, px, py, FLANGE_TOP - 1)
    # flange: its top is a 45 deg cone so it prints without support (cap printed top down)
    fr = PAUSE["flange_d"] / 2
    cone_h = fr - r                                            # 45 deg: from fr down to the skirt
    flange = at(px, py, FLANGE_TOP - cone_h) * (
        Cylinder(fr, 1.2, align=(Align.CENTER, Align.CENTER, Align.MAX))
        + Cone(fr, r, cone_h, align=(Align.CENTER, Align.CENTER, Align.MIN)))
    flange -= cyl(r - 2.0, 30, px, py, FLANGE_TOP - 10)
    stem = cyl(PAUSE["stem_d"] / 2, CAP_TOP - 3.0 - STEM_BOT + 0.01, px, py, STEM_BOT)
    # a cup in the stem's foot sits over the button's actuator, so every press lands square
    stem -= cyl(PART["button_cap_d"] / 2 + 0.6, PAUSE["cup_depth"] + 0.01, px, py, STEM_BOT - 0.01)
    cap = top + skirt + flange + stem
    # debossed "II"
    for dx in (-3.6, 3.6):
        cap -= at(px + dx, py, CAP_TOP - 0.8) * extrude(SlotOverall(13, 3.4, rotation=90), 2)
    return cap


def button_bracket():
    """A bar under the pause cap holding the 12 mm button, screwed to two deck bosses."""
    px, py = PAUSE["x"], PAUSE["y"]
    dx = PAUSE["boss_dx"]
    # a bar between the bosses, with a round pad under the button wide enough for its nut
    pad = Pos(px, py) * Circle(PART["button_widest"] / 2 + 2.0)
    bar = at(px, py, BRACKET_TOP - BRACKET_T) * extrude(SlotOverall(2 * dx + 12, 16), BRACKET_T)
    bar += at(0, 0, BRACKET_TOP - BRACKET_T) * extrude(pad, BRACKET_T)
    bar = fillet(bar.edges().group_by(Axis.Z)[-1], 0.8)
    bar -= cyl(PART["button_hole"] / 2, 10, px, py, BRACKET_TOP - 5)
    for x, y in pause_boss_xy():
        bar -= cyl(M3_CLEAR / 2, 10, x, y, BRACKET_TOP - 5)
    return bar


# --- stand-ins for the bought parts, plugs and wires ---------------------------------
def keepouts():
    k = {}
    pw, pd, pt = PART["pi"]
    pcb_top = PCB_Z + pt
    k["Pi 5 + cooler"] = box(PI_SD_EDGE_X - pw, PI_SD_EDGE_X, PI_PORT_EDGE_Y - pd, PI_PORT_EDGE_Y,
                            PCB_Z, pcb_top + PART["pi_top"])
    # the USB and Ethernet jacks stand taller than the cooler (official STEP model)
    (jx0, jx1), (jy0, jy1), jh = PART["pi_jacks"]
    k["Pi 5 + cooler"] += box(PI_SD_EDGE_X - jx1, PI_SD_EDGE_X - jx0, PI_PORT_EDGE_Y - jy1, PI_PORT_EDGE_Y - jy0,
                             pcb_top, pcb_top + jh)
    gx, gy, gl, gw = PART["pi_gpio"]
    gx, gy = PI_SD_EDGE_X - gx, PI_PORT_EDGE_Y - gy
    k["GPIO plugs + wires"] = box(gx - gl / 2 - 1, gx + gl / 2 + 1, gy - gw / 2 - 1, gy + gw / 2 + 1,
                                  pcb_top + PART["pi_top"] + 0.01,
                                  pcb_top + WIRE["header"] + WIRE["dupont"] + WIRE["bend"])
    k["USB plugs in Pi"] = box(PI_SD_EDGE_X - pw - 40, PI_SD_EDGE_X - pw, PI_PORT_EDGE_Y - 30,
                               PI_PORT_EDGE_Y - 6, PCB_Z, PCB_Z + 18)
    k["USB cables to Pi"] = box(-20, -6, -28, PI_PORT_EDGE_Y - 31, FLOOR + 5.5, FLOOR + 14)

    bw, bh, bt = PART["pn532"]
    rb, rt = disc_reader_z()
    k["disc reader"] = at(WELL["cx"], WELL["cy"]) * (
        box(-bw / 2, bw / 2, -bh / 2, bh / 2, rb, rt)
        + box(-bw / 2 + 2.5, bw / 2 - 2.5, -bh / 2 + 2.5, bh / 2 - 2.5,
              rb - PART["pn532_parts"], rb))
    k["disc reader plug + wires"] = at(WELL["cx"], WELL["cy"]) * box(
        -bw / 2 - 2 - WIRE["dupont"] - WIRE["bend"], -bw / 2 - 2, -12, 12, Z_PLATE_BOT - 12, Z_PLATE_BOT - 0.5)
    d = DISC_STOP
    head = 3.0
    k["disc reader stop screw"] = cyl(2.75, head, WELL["cx"] + d["post"][0], WELL["cy"] + d["post"][1],
                                      Z_PLATE_BOT - d["post_h"] - d["plate"] - head - 0.01)
    # the token reader stands on its 4-pin edge, flat side forward, parts and straight pins behind
    # (its board is SQUEEZE thinner here, so the bars' grip doesn't count as a collision)
    y0 = token_reader_y()
    z0, z1 = token_reader_z()
    tw, _ = token_reader_size()
    k["token reader"] = box(DISH["cx"] - tw / 2, DISH["cx"] + tw / 2, y0, y0 + bt - SQUEEZE, z0, z1) + box(
        DISH["cx"] - tw / 2 + 5.0, DISH["cx"] + tw / 2 - 5.0, y0 + bt - SQUEEZE, y0 + bt + PART["pn532_parts"],
        z0 + 2.5, z1 - 2.5)
    zp = z0 + READER["pin_up"]
    k["token reader plug + wires"] = box(DISH["cx"] - 6.5, DISH["cx"] + 6.5, y0 + bt + PART["pn532_parts"] + 0.01,
                                         y0 + bt + 2.5 + WIRE["dupont"] + WIRE["bend"], zp - 3, zp + 3)
    r = READER
    yb = y0 + bt - SQUEEZE + r["bar_t"]
    k["token reader screws"] = union(
        [ycyl(2.75, yb + 0.01, yb + head, DISH["cx"] + sx * r["screw_x"], z) for sx in (-1, 1) for z in r["screw_z"]])
    k["reader holder screws"] = union(
        cyl(2.75, head, x, y, FLOOR + r["lift"] + r["foot"][3] + 0.01) for x, y in reader_foot_xy())
    def annulus(r0, r1, z0, h):
        return at(DISH["cx"], DISH["cy"], z0) * (
            Cylinder(r1, h, align=(Align.CENTER, Align.CENTER, Align.MIN))
            - Cylinder(r0, h + 1, align=(Align.CENTER, Align.CENTER, Align.MIN)))
    pcb, lh = PART["ring_pcb"], PART["led_h"]
    # 12-LED ring under the dish floor, LEDs up into their channel
    r12 = PART["ring12"]
    # (both boards are SQUEEZE thinner here, so the clamps' grip doesn't count as a collision)
    k["12-LED ring"] = annulus(r12[0] / 2, r12[1] / 2, Z_PLATE_BOT - pcb + SQUEEZE, pcb - SQUEEZE) + annulus(
        PART["led_circle12"] / 2 - 2.5, PART["led_circle12"] / 2 + 2.5, Z_PLATE_BOT, lh)
    # 24-LED halo ring under the deck, LEDs up into the halo channel
    r24 = PART["ring24"]
    hb, ht = ring24_z()
    k["24-LED ring"] = annulus(r24[0] / 2, r24[1] / 2, hb + SQUEEZE, pcb - SQUEEZE) + annulus(
        PART["led_circle24"] / 2 - 2.5, PART["led_circle24"] / 2 + 2.5, ht, lh)
    # its wires leave from the back of the board at the front (270 deg), between the arms
    rm = (r24[0] + r24[1]) / 4
    k["halo ring wires"] = box(DISH["cx"] - 8, DISH["cx"] + 8, DISH["cy"] - rm - 4, DISH["cy"] - rm + 2.5,
                               hb - WIRE["bend"], hb - 0.01)
    k["LED ring wires"] = box(DISH["cx"] - 8, DISH["cx"] + 8, DISH["cy"] - 36, DISH["cy"] - 22,
                              Z_PLATE_BOT - PART["ring_pcb"] - WIRE["bend"], Z_PLATE_BOT - PART["ring_pcb"] - 0.01)

    bd = PART["button_depth"] + WIRE["bend"]
    nut_d, nut_t = PART["button_widest"], PART["button_nut_t"]
    under = BRACKET_TOP - BRACKET_T
    k["pause button nut"] = cyl(nut_d / 2, nut_t, PAUSE["x"], PAUSE["y"], under - nut_t)
    k["pause button + wires"] = cyl(nut_d / 2 + 0.5, bd - nut_t, PAUSE["x"], PAUSE["y"], under - bd)
    # the flange on the bracket, and the actuator up to where the cup rests (minus a hair)
    fh = PART["button_flange_h"]
    k["pause button flange"] = cyl(PART["button_flange_d"] / 2, fh, PAUSE["x"], PAUSE["y"], BRACKET_TOP + 0.01)
    k["pause button actuator"] = cyl(PART["button_cap_d"] / 2, PART["button_cap_h"] - 0.03,
                                     PAUSE["x"], PAUSE["y"], BRACKET_TOP + fh + 0.01)
    # the power button's flange sits on the floor of its bezel (1 mm into the rear wall)
    k["power button flange"] = at(POWER[0], D / 2 - 1.0 + fh / 2 + 0.01, POWER[1]) * Rot(90, 0, 0) * Cylinder(
        PART["button_flange_d"] / 2, fh)
    k["power button nut"] = at(POWER[0], D / 2 - WALLT - nut_t / 2 - 0.01, POWER[1]) * Rot(90, 0, 0) * Cylinder(nut_d / 2, nut_t)
    k["power button + wires"] = box(POWER[0] - nut_d / 2 - 0.5, POWER[0] + nut_d / 2 + 0.5,
                                    D / 2 - WALLT - bd, D / 2 - WALLT - nut_t - 0.02,
                                    POWER[1] - nut_d / 2 - 0.5, POWER[1] + nut_d / 2 + 0.5)
    # front USB mount: its nut on the inside of the wall, then the body to the strain relief
    inner = usb_clamp_y() + 0.01
    nut_d, nut_t = PART["usb_nut"]
    usb_end = usb_front_y() + PART["usb_depth"]
    k["front USB nut"] = ycyl(nut_d / 2, inner, inner + nut_t, *USB)
    k["front USB body"] = ycyl(PART["usb_thread"][0] / 2 + 0.5, inner + nut_t + 0.01, usb_end, *USB)
    # the cables bend and coil in the space behind it
    k["USB cable coil"] = box(22, 92, usb_end + 0.01, -24, FLOOR + 0.5, 42)

    fw, fd = PART["perfboard"]
    k["hub board + wires"] = box(PERF[0] - fw / 2, PERF[0] + fw / 2, PERF[1] - fd / 2, PERF[1] + fd / 2,
                                 PCB_Z, PCB_Z + 1.6 + WIRE["header"] + WIRE["dupont"])
    # its four M2 screws: heads up to 4 mm across, 2 mm tall, on top of the board
    k["hub board screws"] = union(
        cyl(2.0, 2.0, PERF[0] + sx * PART["perf_pegs"][0] / 2, PERF[1] + sy * PART["perf_pegs"][1] / 2, PCB_Z + 1.61)
        for sx in (-1, 1) for sy in (-1, 1))
    k["hub board + wires"] -= k["hub board screws"]     # the block above is solid; C2, added below, is still checked
    # the screws under the small ring's clamps (M3 socket heads, 3 mm tall)
    k["ring clamp screws"] = union(
        cyl(2.75, 3.0, x, y, Z_PLATE_BOT - CLAMP12["post_h"] - CLAMP12["plate"] - 3.01) for x, y in clamp12_screws())
    # the 1000 uF capacitor stands on the hub board (leads 2 mm), near the LED power wires
    cd, ch = PART["cap"]
    k["hub board + wires"] += cyl(cd / 2, ch + 2.0, PERF[0] + fw / 2 - 8, PERF[1] + fd / 2 - 8, PCB_Z + 1.6)
    return k


def placed_disc():
    return at(WELL["cx"], WELL["cy"], Z_PLATE_TOP) * P.disc()


def placed_token(animal="panda"):
    """The token standing in its slot, face to the front (-Y)."""
    L = P.token_layout()
    t = Rot(90, 0, 0) * P.token(animal)
    return at(DISH["cx"], DISH["cy"] + P.TOKEN["thick"] / 2, Z_PLATE_TOP - L["stop_y"]) * t


def placed_token_features(animal="panda"):
    L = P.token_layout()
    t = Rot(90, 0, 0) * P.token_features(animal)
    return at(DISH["cx"], DISH["cy"] + P.TOKEN["thick"] / 2, Z_PLATE_TOP - L["stop_y"]) * t


def check(solids, ko):
    problems = []
    names = list(ko)
    for i, a in enumerate(names):
        for b in names[i + 1:]:
            v = (ko[a] & ko[b]).volume
            if v > 0.5:
                problems.append(f"{a} overlaps {b} ({v:.0f} mm3)")
        for sname, s in solids.items():
            v = (ko[a] & s).volume
            if v > 0.5:
                problems.append(f"{a} hits {sname} ({v:.0f} mm3)")
    sn = list(solids)
    for i, a in enumerate(sn):
        for b in sn[i + 1:]:
            v = (solids[a] & solids[b]).volume
            if v > 0.5:
                problems.append(f"{a} overlaps {b} ({v:.0f} mm3)")
    return problems


SOLIDS = dict(base=base, lid=lid, well_floor=well_floor, token_dish=token_dish,
              pause_cap=pause_cap, button_bracket=button_bracket,
              ring_clamps=ring_clamps, halo_clamp=halo_clamp,
              reader_holder=reader_holder, reader_bars=reader_bars, disc_stop=disc_stop)
FILES = dict(base="case-base", lid="case-lid", well_floor="well-floor", token_dish="token-dish",
             pause_cap="pause-cap", button_bracket="button-bracket",
             ring_clamps="ring-clamps", halo_clamp="halo-clamp",
             reader_holder="reader-holder", reader_bars="reader-bars", disc_stop="disc-stop")
COLOURS = dict(base=S.BLACK, lid=S.WHITE, well_floor=S.BLACK, token_dish=S.WHITE,
               pause_cap=S.BLACK, button_bracket=S.BLACK, ring_clamps=S.WHITE, halo_clamp=S.WHITE,
               reader_holder=S.BLACK, reader_bars=S.BLACK, disc_stop=S.BLACK)


def print_pose(name, s):
    """Each part as it sits on the print bed."""
    bb = s.bounding_box()
    if name in ("lid", "pause_cap", "token_dish"):           # top face down
        s = Rot(180, 0, 0) * s
    elif name == "well_floor":                                # disc side down
        s = Rot(180, 0, 0) * s
    elif name == "reader_bars":                               # flat
        s = Rot(90, 0, 0) * s
    bb = s.bounding_box()
    return Pos(-bb.center().X, -bb.center().Y, -bb.min.Z) * s


if __name__ == "__main__":
    solids = {k: f() for k, f in SOLIDS.items()}
    for k, s in solids.items():
        export_stl(print_pose(k, s), str(OUT / f"{FILES[k]}.stl"))
        bb = s.bounding_box()
        print(f"{FILES[k]} ({COLOURS[k]}): {bb.size.X:.1f} x {bb.size.Y:.1f} x {bb.size.Z:.1f} mm, "
              f"solids: {len(s.solids())}")
    ko = keepouts()
    ko["disc in well"] = placed_disc()
    ko["token in slot"] = placed_token()
    probs = check(solids, ko)
    print("collisions:", "none" if not probs else "")
    for p in probs:
        print("  -", p)
    tag_back_y = DISH["cy"] + P.TOKEN["thick"] / 2 - P.TOKEN["floor"]
    print(f"tag to token reader: {token_reader_y() - tag_back_y:.1f} mm; "
          f"tag to disc reader: {PLATE + P.DISC['floor'] + DISC_RIB:.1f} mm")
    gpio_top = PCB_Z + PART["pi"][2] + WIRE["header"] + WIRE["dupont"] + WIRE["bend"]
    reader_bot = disc_reader_z()[0] - PART["pn532_parts"]
    print(f"room above the GPIO plugs' wire bends, under the disc reader: {reader_bot - gpio_top:.1f} mm")
    print(f"pause cap travel before its top meets the deck: {CAP_TOP - (H - 1.0):.1f} mm; "
          f"before the cup's rim meets the button's flange: "
          f"{STEM_BOT - BRACKET_TOP - PART['button_flange_h']:.1f} mm "
          f"(the switch clicks at ~{PART['button_click']:.1f} mm)")
    usb_end = usb_front_y() + PART["usb_depth"]
    thread_needed = (usb_clamp_y() + D / 2 - PART["usb_lip"][1]) + PART["usb_nut"][1]
    print(f"front USB: thread {PART['usb_thread'][1]:.1f} mm long, needs {thread_needed:.1f} "
          f"(ring past the lip + nut); nut clears the floor by {USB[1] - PART['usb_nut'][0] / 2 - FLOOR:.1f} mm")
    print(f"front USB: plate stands {-D / 2 - usb_front_y():.1f} mm proud; its strain relief ends "
          f"{usb_end + D / 2 - WALLT:.1f} mm inside the wall, leaving {-24 - usb_end:.1f} mm for the cables "
          f"to bend (needs {PART['usb_bend']:.0f})")
    print(f"pause button: {PART['button_depth']:.1f} mm under the bracket leaves "
          f"{BRACKET_TOP - BRACKET_T - PART['button_depth'] - FLOOR:.1f} mm above the floor for its wires; "
          f"rear wall {WALLT} mm and bracket {BRACKET_T} mm are within the {PART['button_panel_max']:.0f} mm panel limit")
