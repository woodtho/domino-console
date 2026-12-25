r"""Domino LED hub, as a real PCB: a drop-in replacement for the hand-wired 60 x 40 mm perfboard.

Run with KiCad's own Python (it has the pcbnew module):
    "C:\Program Files\KiCad\10.0\bin\python.exe" pcb\hub\make_hub_pcb.py

Writes pcb\hub\domino-hub.kicad_pcb. The board keeps the perfboard's size, its four corner
holes (the case's pegs) and the J1/J2/J3 header positions, so the case and the cables don't
change. The circuit is the hub circuit from cad\wiring_page.py (checked there), with the 330 ohm
data resistor moved onto the board (R1). Positions use the perfboard's hole grid: column c
(0-19, left to right) and row r (0-13, back to front), 2.54 mm apart, centred on the board.
"""
import math
import os
import sys
from pathlib import Path

import pcbnew

HERE = Path(__file__).resolve().parent
OUT = HERE / "domino-hub.kicad_pcb"
# the newest KiCad installed (9.0, 10.0, ...), or KICAD_DIR
_kd = sorted([p for base in (Path(os.environ.get("LOCALAPPDATA", "")) / "Programs" / "KiCad", Path(r"C:\Program Files\KiCad"))
              for p in base.glob("*.*") if (p / "share").exists()],
             key=lambda p: [int(x) for x in p.name.split(".") if x.isdigit()])
KICAD = Path(os.environ.get("KICAD_DIR", _kd[-1] if _kd else r"C:\Program Files\KiCad\10.0"))
FPLIB = KICAD / "share" / "kicad" / "footprints"

W, H = 60.0, 40.0                 # board, mm (as the perfboard)
OX, OY = 100.0, 80.0              # where the board sits on KiCad's page
PEGS = [(2.5, 2.5), (57.5, 2.5), (2.5, 37.5), (57.5, 37.5)]   # case pegs: 55 x 35 mm centres, 1.8 mm across
GX0, GY0 = (W - 19 * 2.54) / 2, (H - 13 * 2.54) / 2           # first grid hole (5.87, 3.49)

mm = pcbnew.FromMM


def at(x, y):
    """Board millimetres (from the back-left corner) to a KiCad point."""
    return pcbnew.VECTOR2I(mm(OX + x), mm(OY + y))


def G(c, r):
    """Perfboard grid hole (column, row) to board millimetres."""
    return GX0 + 2.54 * c, GY0 + 2.54 * r


board = pcbnew.BOARD()
ds = board.GetDesignSettings()
ds.SetBoardThickness(mm(1.6))
ds.m_MinClearance = mm(0.2)
ds.m_TrackMinWidth = mm(0.25)
ds.m_ViasMinSize = mm(0.6)
ds.m_MinThroughDrill = mm(0.3)
ds.m_CopperEdgeClearance = mm(0.4)
ds.m_HoleToHoleMin = mm(0.3)
nc = ds.m_NetSettings.GetDefaultNetclass()
nc.SetClearance(mm(0.25))
nc.SetTrackWidth(mm(0.3))
nc.SetViaDiameter(mm(0.7))
nc.SetViaDrill(mm(0.35))

NETS = {}
for name in ("GND", "+5V", "DATA_IN", "DATA_BUF", "LED_DATA", "EXP_2A", "EXP_2Y", "EXP_3A", "EXP_3Y",
             "EXP_4A", "EXP_4Y", "PWR_LED"):
    n = pcbnew.NETINFO_ITEM(board, name)
    board.Add(n)
    NETS[name] = n


# ---------------------------------------------------------------------------------------------
# outline: 60 x 40 mm, 1 mm corner radius
def edge_line(a, b):
    s = pcbnew.PCB_SHAPE(board)
    s.SetShape(pcbnew.SHAPE_T_SEGMENT)
    s.SetStart(at(*a)); s.SetEnd(at(*b))
    s.SetLayer(pcbnew.Edge_Cuts); s.SetWidth(mm(0.1))
    board.Add(s)


def edge_arc(start, mid, end):
    s = pcbnew.PCB_SHAPE(board)
    s.SetShape(pcbnew.SHAPE_T_ARC)
    s.SetArcGeometry(at(*start), at(*mid), at(*end))
    s.SetLayer(pcbnew.Edge_Cuts); s.SetWidth(mm(0.1))
    board.Add(s)


R = 1.0
k = R * (1 - 0.70710678)
edge_line((R, 0), (W - R, 0)); edge_arc((W - R, 0), (W - k, k), (W, R))
edge_line((W, R), (W, H - R)); edge_arc((W, H - R), (W - k, H - k), (W - R, H))
edge_line((W - R, H), (R, H)); edge_arc((R, H), (k, H - k), (0, H - R))
edge_line((0, H - R), (0, R)); edge_arc((0, R), (k, k), (R, 0))


# ---------------------------------------------------------------------------------------------
# parts
def load(lib, name):
    fp = pcbnew.FootprintLoad(str(FPLIB / f"{lib}.pretty"), name)
    if fp is None:
        sys.exit(f"footprint {lib}:{name} not found in {FPLIB}")
    return fp


def pad_xy(fp, num):
    for p in fp.Pads():
        if p.GetNumber() == str(num):
            v = p.GetPosition()
            return pcbnew.ToMM(v.x) - OX, pcbnew.ToMM(v.y) - OY
    raise KeyError(num)


def place(fp, ref, value, targets, tol=0.15, bottom=False):
    """Put fp so pad '1' lands on targets[1] and every other listed pad on its target, trying
    the four orientations; stop if none fits (so a wrong footprint can't slip through)."""
    fp.SetReference(ref)
    fp.SetValue(value)
    board.Add(fp)
    if bottom:
        fp.SetLayerAndFlip(pcbnew.B_Cu)      # only once it's on the board (KiCad crashes otherwise)
    for deg in (0, 90, 180, 270):
        fp.SetOrientationDegrees(deg)
        fp.SetPosition(at(0, 0))
        px, py = pad_xy(fp, 1)
        tx, ty = targets[1]
        fp.SetPosition(at(tx - px, ty - py))
        if all(abs(pad_xy(fp, n)[0] - x) < tol and abs(pad_xy(fp, n)[1] - y) < tol for n, (x, y) in targets.items()):
            return fp
    sys.exit(f"{ref}: no orientation puts its pads on {targets}")


def connect(fp, nets):
    fp.Reference().SetVisible(False)      # the board has its own, clearer labels
    fp.Value().SetVisible(False)
    for p in fp.Pads():
        n = nets.get(p.GetNumber())
        if n:
            p.SetNet(NETS[n])


# U1: 74AHCT125 in a DIP-14 socket. Pin 1 in hole (12,5), pins 1-7 leftward along row 5, 8-14
# rightward along row 8, so the notch faces the Pi side (as on the perfboard).
# All four buffers are switched on (every OE pin to GND). Buffer 1 drives the LEDs; buffers 2-4 go
# to the expansion header J4, their inputs held at GND by cut-to-open links JA2-JA4 until used.
u1 = place(load("Package_DIP", "DIP-14_W7.62mm_Socket"), "U1", "74AHCT125",
           {1: G(12, 5), 7: G(6, 5), 8: G(6, 8), 14: G(12, 8)})
connect(u1, {"1": "GND", "2": "DATA_IN", "3": "DATA_BUF", "4": "GND", "5": "EXP_2A", "6": "EXP_2Y",
             "7": "GND", "8": "EXP_3Y", "9": "EXP_3A", "10": "GND", "11": "EXP_4Y", "12": "EXP_4A",
             "13": "GND", "14": "+5V"})
# J1 (from the Pi), J2 (24-LED ring), J3 (12-LED ring): the perfboard's exact holes
j1 = place(load("Connector_PinHeader_2.54mm", "PinHeader_1x03_P2.54mm_Vertical"), "J1", "From Pi",
           {1: G(18, 6), 2: G(18, 7), 3: G(18, 8)})
connect(j1, {"1": "GND", "2": "DATA_IN", "3": "+5V"})
j2 = place(load("Connector_PinHeader_2.54mm", "PinHeader_1x03_P2.54mm_Vertical"), "J2", "24-LED ring",
           {1: G(5, 0), 2: G(6, 0), 3: G(7, 0)})
connect(j2, {"1": "+5V", "2": "GND", "3": "LED_DATA"})
j3 = place(load("Connector_PinHeader_2.54mm", "PinHeader_1x02_P2.54mm_Vertical"), "J3", "12-LED ring",
           {1: G(10, 0), 2: G(11, 0)})
connect(j3, {"1": "GND", "2": "+5V"})
# C2: 1000 uF, 10 x 17 mm, 5 mm legs, standing at the back right where the case leaves room for it
c2 = place(load("Capacitor_THT", "CP_Radial_D10.0mm_P5.00mm"), "C2", "1000uF 10V",
           {1: G(19, 2), 2: (G(19, 2)[0] - 5.0, G(19, 2)[1])})
connect(c2, {"1": "+5V", "2": "GND"})
# R1: 330 ohm in the LED data line (fit a wire link instead if the 330 ohm is already at the ring)
r1 = place(load("Resistor_THT", "R_Axial_DIN0207_L6.3mm_D2.5mm_P10.16mm_Horizontal"), "R1", "330R",
           {1: G(11, 3), 2: G(7, 3)})
connect(r1, {"1": "DATA_BUF", "2": "LED_DATA"})
# J4: expansion header along the front: 2Y 2A 3Y 3A GND 4Y 4A GND 5V 5V
J4ROW = 12.2
EXP_PINS = ["EXP_2Y", "EXP_2A", "EXP_3Y", "EXP_3A", "GND", "EXP_4Y", "EXP_4A", "GND", "+5V", "+5V"]
EXP_LABELS = ["2Y", "2A", "3Y", "3A", "G", "4Y", "4A", "G", "5V", "5V"]
j4 = place(load("Connector_PinHeader_2.54mm", "PinHeader_1x10_P2.54mm_Vertical"), "J4", "Expansion",
           {i + 1: G(4 + i, J4ROW) for i in range(10)})
connect(j4, {str(i + 1): n for i, n in enumerate(EXP_PINS)})
# JA2-JA4: links that hold the spare inputs at GND (a copper bridge: cut it to use that input)
LINK_ROW = 10.4
LINK_DX = 1.3 / 2.54
jumpers = {}
for ref, col, net, side in (("JA2", 5, "EXP_2A", pcbnew.B_Cu), ("JA3", 7, "EXP_3A", pcbnew.F_Cu), ("JA4", 10, "EXP_4A", pcbnew.F_Cu)):
    jp = load("Jumper", "SolderJumper-2_P1.3mm_Bridged_RoundedPad1.0x1.5mm")
    jumpers[ref] = place(jp, ref, "cut to use", {1: G(col, LINK_ROW), 2: G(col + LINK_DX, LINK_ROW)},
                         bottom=side == pcbnew.B_Cu)
    connect(jumpers[ref], {"1": net, "2": "GND"})
# test pads: DATA OUT (5 V, after the buffer), DATA IN (3.3 V from the Pi), GND, 5V
TPROW = 10.3
TPS = [("TP1", 13.4, "DATA_BUF", "DOUT"), ("TP2", 15.0, "DATA_IN", "DIN"), ("TP3", 16.6, "GND", "GND"), ("TP4", 18.2, "+5V", "5V")]
for ref, col, net, _ in TPS:
    tp = place(load("TestPoint", "TestPoint_THTPad_D2.0mm_Drill1.0mm"), ref, net, {1: G(col, TPROW)})
    connect(tp, {"1": net})
# optional power light: 5V -> R2 (1k) -> LED1 -> GND
R2ROW, LEDROW = 11.9, 13.45
r2 = place(load("Resistor_THT", "R_Axial_DIN0207_L6.3mm_D2.5mm_P7.62mm_Horizontal"), "R2", "1k",
           {1: G(18, R2ROW), 2: G(15, R2ROW)})
connect(r2, {"1": "+5V", "2": "PWR_LED"})
led1 = place(load("LED_THT", "LED_D3.0mm"), "LED1", "3 mm LED", {1: G(16, LEDROW), 2: G(15, LEDROW)})
connect(led1, {"1": "GND", "2": "PWR_LED"})          # pad 1 = cathode (the flat side)


# C1: 100 nF beside pin 14. Three holes so either common lead spacing fits: 2.54 mm (holes 1-2)
# or 5.08 mm (holes 1-3).
def c1_footprint():
    fp = pcbnew.FOOTPRINT(board)
    fp.SetFPID(pcbnew.LIB_ID("domino", "C_Disc_P2.54_P5.08"))
    for num, dy in (("1", 0.0), ("2", -2.54), ("2", -5.08)):
        p = pcbnew.PAD(fp)
        p.SetNumber(num)
        p.SetAttribute(pcbnew.PAD_ATTRIB_PTH)
        p.SetShape(pcbnew.PAD_SHAPE_CIRCLE if dy else pcbnew.PAD_SHAPE_RECTANGLE)
        p.SetSize(pcbnew.VECTOR2I(mm(1.6), mm(1.6)))
        p.SetDrillSize(pcbnew.VECTOR2I(mm(0.8), mm(0.8)))
        p.SetLayerSet(pcbnew.PAD.PTHMask())
        p.SetPosition(pcbnew.VECTOR2I(0, mm(dy)))
        fp.Add(p)
    for x in (-1.1, 1.1):
        s = pcbnew.PCB_SHAPE(fp)
        s.SetShape(pcbnew.SHAPE_T_SEGMENT)
        s.SetStart(pcbnew.VECTOR2I(mm(x), mm(-6.0))); s.SetEnd(pcbnew.VECTOR2I(mm(x), mm(0.9)))
        s.SetLayer(pcbnew.F_SilkS); s.SetWidth(mm(0.12))
        fp.Add(s)
    cy = pcbnew.PCB_SHAPE(fp)
    cy.SetShape(pcbnew.SHAPE_T_RECT)
    cy.SetStart(pcbnew.VECTOR2I(mm(-1.3), mm(-6.4))); cy.SetEnd(pcbnew.VECTOR2I(mm(1.3), mm(1.3)))
    cy.SetLayer(pcbnew.F_CrtYd); cy.SetWidth(mm(0.05))
    fp.Add(cy)
    fp.Reference().SetVisible(False)
    fp.Value().SetVisible(False)
    return fp


c1 = c1_footprint()
# keep the custom C1 footprint in a project library so KiCad can find it
LIB = HERE / "domino.pretty"
LIB.mkdir(exist_ok=True)
pcbnew.PCB_IO_MGR.FindPlugin(pcbnew.PCB_IO_MGR.KICAD_SEXP).FootprintSave(str(LIB), c1)
(HERE / "fp-lib-table").write_text(
    '(fp_lib_table\n  (version 7)\n  (lib (name "domino")(type "KiCad")(uri "${KIPRJMOD}/domino.pretty")'
    '(options "")(descr "Domino hub parts"))\n)\n', encoding="utf-8")
pro = HERE / "domino-hub.kicad_pro"
if not pro.exists():
    pro.write_text('{"meta": {"filename": "domino-hub.kicad_pro", "version": 3}}\n', encoding="utf-8")
c1.SetReference("C1"); c1.SetValue("100nF (104)")
board.Add(c1)
c1.SetPosition(at(*G(14, 8)))
connect(c1, {"1": "+5V", "2": "GND"})

# mounting holes over the case's pegs (1.8 mm pegs; 2.2 mm holes; melt the peg tips to rivet)
for i, (x, y) in enumerate(PEGS, 1):
    h = load("MountingHole", "MountingHole_2.2mm_M2")
    h.SetReference(f"H{i}"); h.Reference().SetVisible(False)
    h.SetPosition(at(x, y))
    board.Add(h)


# ---------------------------------------------------------------------------------------------
# tracks (grid points; the GND net is the copper fill on both sides)
def track(net, width, layer, *pts):
    for a, b in zip(pts, pts[1:]):
        t = pcbnew.PCB_TRACK(board)
        t.SetStart(at(*G(*a))); t.SetEnd(at(*G(*b)))
        t.SetWidth(mm(width)); t.SetLayer(layer); t.SetNet(NETS[net])
        board.Add(t)


F, B = pcbnew.F_Cu, pcbnew.B_Cu
P5 = 0.8   # 5 V: the LEDs draw up to about 0.65 A at discd's 30 % brightness cap
# +5V along the back (J2 -> J3 -> C2), down the Pi side to J1, then across to C1 and U1, and on to J4
track("+5V", P5, F, (5, 0), (5, 1), (11, 1))
track("+5V", P5, F, (11, 0), (11, 1), (18, 1), (19, 2))
track("+5V", P5, F, (19, 2), (19, 8), (18, 8))              # C2 + to J1 5V
track("+5V", P5, F, (18, 8), (14, 8))                       # J1 5V to C1
track("+5V", 0.6, F, (14, 8), (12, 8))                      # C1 right beside pin 14 (VCC)
track("+5V", P5, F, (12, 8), (12, J4ROW), (13, J4ROW))      # VCC down to the expansion header's 5V pins
track("+5V", 0.5, F, (19, 8), (19, TPROW), (18.2, TPROW))   # test pad 5V
track("+5V", 0.5, F, (18.2, TPROW), (18, R2ROW))           # optional power light: R2
track("PWR_LED", 0.4, F, (15, R2ROW), (15, LEDROW))          # R2 -> LED1 anode
# data: Pi -> U1 pin 2 (1A) on the bottom; U1 pin 3 (1Y) -> R1 -> J2 DATA
track("DATA_IN", 0.3, B, (18, 7), (15, 7), (15, 4), (11, 4), (11, 5))
track("DATA_IN", 0.3, B, (15, 7), (15, TPROW))                       # test pad DIN
track("DATA_BUF", 0.3, F, (10, 5), (10, 4), (11, 3))
track("DATA_BUF", 0.3, B, (10, 5), (10.5, 5.6), (10.5, 9.3), (13.4, 9.3), (13.4, TPROW))   # test pad DOUT
track("LED_DATA", 0.3, B, (7, 3), (7, 0))
# expansion: the three spare buffers to J4
track("EXP_2Y", 0.3, F, (7, 5), (7, 4), (4, 4), (4, J4ROW))
track("EXP_2A", 0.3, B, (8, 5), (8, 4), (5, 4), (5, LINK_ROW), (5, J4ROW))
track("EXP_3Y", 0.3, F, (6, 8), (6, J4ROW))
track("EXP_3A", 0.3, F, (7, 8), (7, LINK_ROW), (7, J4ROW))
track("EXP_4Y", 0.3, F, (9, 8), (9, J4ROW))
track("EXP_4A", 0.3, F, (10, 8), (10, LINK_ROW), (10, J4ROW))
track("GND", 0.3, F, (7 + LINK_DX, LINK_ROW), (8, J4ROW))       # JA3's ground side to J4 GND
track("GND", 0.3, F, (10 + LINK_DX, LINK_ROW), (11, J4ROW))     # JA4's ground side to J4 GND

# vias to tie the two ground fills together
for c, r in ((13.2, 6.6), (16.5, 6.5), (16.2, 3.5), (2, 12.5), (1.2, 1.6), (3, 1.5), (19.6, 5.5)):
    v = pcbnew.PCB_VIA(board)
    v.SetPosition(at(*G(c, r)))
    v.SetWidth(mm(0.7)); v.SetDrill(mm(0.35))
    v.SetNet(NETS["GND"])
    board.Add(v)


# ground fill, both sides
def zone(layer):
    z = pcbnew.ZONE(board)
    z.SetLayer(layer)
    z.SetNet(NETS["GND"])
    z.SetLocalClearance(mm(0.3))
    z.SetMinThickness(mm(0.25))
    z.SetThermalReliefGap(mm(0.4))
    z.SetThermalReliefSpokeWidth(mm(0.5))
    z.SetPadConnection(pcbnew.ZONE_CONNECTION_THERMAL)
    z.SetIslandRemovalMode(pcbnew.ISLAND_REMOVAL_MODE_ALWAYS)
    o = z.Outline()
    o.NewOutline()
    for x, y in ((0.3, 0.3), (W - 0.3, 0.3), (W - 0.3, H - 0.3), (0.3, H - 0.3)):
        o.Append(mm(OX + x), mm(OY + y))
    board.Add(z)
    return z


zone(F); zone(B)


# ---------------------------------------------------------------------------------------------
# silkscreen
def silk(text, x, y, size=1.0, layer=pcbnew.F_SilkS, just="c", angle=0, bold=False):
    t = pcbnew.PCB_TEXT(board)
    t.SetText(text)
    t.SetPosition(at(x, y))
    t.SetLayer(layer)
    t.SetTextSize(pcbnew.VECTOR2I(mm(size), mm(size)))
    t.SetTextThickness(mm(0.15 * size * (1.4 if bold else 1)))
    t.SetHorizJustify({"l": pcbnew.GR_TEXT_H_ALIGN_LEFT, "r": pcbnew.GR_TEXT_H_ALIGN_RIGHT}.get(just, pcbnew.GR_TEXT_H_ALIGN_CENTER))
    if angle:
        t.SetTextAngleDegrees(angle)
    if layer == pcbnew.B_SilkS:
        t.SetMirrored(True)
    board.Add(t)


# the panda, as on the Domino tokens (cad/style.py): a white face with dark eye patches and
# nose, white eyes with bare-copper (silver) pupils, dark ears outlined in white
def _poly(points):
    ps = pcbnew.SHAPE_POLY_SET()
    ps.NewOutline()
    for x, y in points:
        ps.Append(mm(OX + x), mm(OY + y))
    return ps


def _ellipse(cx, cy, rx, ry, deg=0.0, n=48):
    a = math.radians(deg)
    return [(cx + rx * math.cos(t) * math.cos(a) - ry * math.sin(t) * math.sin(a),
             cy + rx * math.cos(t) * math.sin(a) + ry * math.sin(t) * math.cos(a))
            for t in (2 * math.pi * i / n for i in range(n))]


def _fill(ps, layer):
    s = pcbnew.PCB_SHAPE(board)
    s.SetShape(pcbnew.SHAPE_T_POLY)
    s.SetPolyShape(ps)
    s.SetFilled(True)
    s.SetWidth(0)
    s.SetLayer(layer)
    board.Add(s)


def panda(cx, cy, r, silk_layer, mask_layer):
    up = -1                                   # style.py draws with y up; the board's y runs down
    head = _poly(_ellipse(cx, cy, r, r, n=96))
    for sx in (-1, 1):
        patch = _poly(_ellipse(cx + sx * 0.38 * r, cy + up * 0.02 * r, 0.24 * r, 0.33 * r, deg=-sx * 35))
        head.BooleanSubtract(patch)
    head.BooleanSubtract(_poly(_ellipse(cx, cy - up * 0.26 * r, 0.13 * r, 0.09 * r)))
    head.Fracture()
    _fill(head, silk_layer)
    for sx in (-1, 1):
        _fill(_poly(_ellipse(cx + sx * 0.36 * r, cy + up * 0.06 * r, 0.105 * r, 0.105 * r)), silk_layer)   # eye
        _fill(_poly(_ellipse(cx + sx * 0.37 * r, cy + up * 0.05 * r, 0.06 * r, 0.06 * r, n=24)), mask_layer)  # pupil
        # ear: a white outline round a dark ear, stopping a little short of the head
        ex, ey, er = cx + sx * 0.74 * r, cy + up * 0.70 * r, 0.36 * r
        ring = _poly(_ellipse(ex, ey, er, er))
        ring.BooleanSubtract(_poly(_ellipse(ex, ey, er - 0.28, er - 0.28)))
        ring.BooleanSubtract(_poly(_ellipse(cx, cy, r + 0.06 * r, r + 0.06 * r, n=96)))
        ring.Fracture()
        _fill(ring, silk_layer)


panda(8.6, 17.0, 4.6, pcbnew.F_SilkS, pcbnew.F_Mask)
panda(8.6, 18.6, 5.8, pcbnew.B_SilkS, pcbnew.B_Mask)
silk("DOMINO", 8.6, 25.4, 1.3, bold=True)
silk("LED HUB v1.1", 8.6, 27.4, 0.8)

# J2 / J3 pin names above the pins (back edge), titles below
for c, s in ((5, "5V"), (6, "G"), (7, "D")):
    silk(s, G(c, 0)[0], 1.45, 0.9)
for c, s in ((10, "G"), (11, "5V")):
    silk(s, G(c, 0)[0], 1.45, 0.9)
silk("J2 24-LED", G(5, 1)[0] + 0.4, G(5, 1)[1] + 1.05, 0.8, just="l")
silk("J3 12-LED", G(10, 1)[0] - 0.6, G(10, 1)[1] + 1.05, 0.8, just="l")
# J1 pin names to its left
for r, s in ((6, "GND"), (7, "DATA"), (8, "5V")):
    silk(s, G(18, r)[0] - 1.6, G(18, r)[1], 0.9, just="r")
silk("J1 FROM PI", G(18, 9)[0] - 0.4, G(18, 9)[1] + 0.3, 0.8, just="r")
# parts
silk("U1 74AHCT125  (notch to the Pi side)", G(9, 9.45)[0], G(9, 9.45)[1], 0.8)
silk("R1 330Ω", G(9, 2.2)[0], G(9, 2.2)[1], 0.8)
silk("C1 100nF", G(14, 5.1)[0], G(14, 5.1)[1], 0.8)
silk("C2 1000µF", G(18, 4.7)[0], G(18, 4.7)[1], 0.8)
silk("(-) stripe", G(15.4, 2)[0], G(15.4, 2)[1], 0.8, just="r")
# expansion header, links and test pads
for i, s in enumerate(EXP_LABELS):
    silk(s, G(4 + i, J4ROW)[0], G(4, J4ROW)[1] + 2.3, 0.8)
silk("J4 EXP", G(3.35, J4ROW)[0], G(3.35, J4ROW)[1], 0.8, just="r")
silk("cut JA links to use the inputs", G(8.5, 11.3)[0], G(8.5, 11.3)[1], 0.8)
silk("JA3", G(7.95, LINK_ROW)[0], G(7.95, LINK_ROW)[1] - 0.05, 0.8, just="l")
silk("JA4", G(10.95, LINK_ROW)[0], G(10.95, LINK_ROW)[1] - 0.05, 0.8, just="l")
for _, col, _, label in TPS:
    silk(label, G(col, TPROW)[0], G(col, TPROW)[1] + 1.9, 0.8)
silk("PWR", G(14.45, LEDROW)[0], G(14.45, LEDROW)[1], 0.8, just="r")
silk("R2 1k", G(18.55, R2ROW)[0], G(18.55, R2ROW)[1], 0.8, just="l")
# orientation (the build guide's view: back edge at the top, the Pi on the right)
silk("BACK", 27.45, 1.05, 0.8)
silk("PI SIDE ->", 58.9, H / 2, 0.8, angle=90)
# bottom
silk("Domino LED hub v1.1", 8.6, 27.4, 0.9, layer=pcbnew.B_SilkS)
silk("2026-12-25", 8.6, 29.0, 0.8, layer=pcbnew.B_SilkS)
silk("JA2", G(5.8, LINK_ROW)[0] + 0.2, G(5.8, LINK_ROW)[1], 0.8, layer=pcbnew.B_SilkS, just="r")
for i, line in enumerate(("J4 EXP: 3 spare buffers,", "3.3V in -> 5V out:", "2A>2Y  3A>3Y  4A>4Y",
                          "JA2-4 ground the inputs:", "cut one to use that input.", "LED1 + R2: optional.")):
    silk(line, 47.6, 10.7 + 1.25 * i, 0.8, layer=pcbnew.B_SilkS)
silk("WayWayWay", 46.0, 23.5, 0.8, layer=pcbnew.B_SilkS)    # PCBWay prints its order number here

# fill and save
filler = pcbnew.ZONE_FILLER(board)
filler.Fill(board.Zones())
board.SetFileName(str(OUT))
pcbnew.SaveBoard(str(OUT), board)
print("wrote", OUT)
