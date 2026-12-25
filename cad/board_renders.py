r"""Photoreal renders of the hub board and the breadboard, made in Blender (Cycles).

Run (after cad\wiring_page.py has written cad\out\wiring\layout.json):
  blender.exe -b -P cad\board_renders.py -- cad\out\wiring\layout.json cad\out\wiring\renders [scene] [samples]

scene: perf_top, perf_bottom, bb, or all (default). Everything is built from layout.json, so the
renders show the same holes, parts and wires as the drawings on the wiring page.
"""
import json
import math
import os
import sys

import bpy
from mathutils import Vector

args = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
LAYOUT = args[0] if args else "cad/out/wiring/layout.json"
OUTDIR = args[1] if len(args) > 1 else "cad/out/wiring/renders"
WHICH = args[2] if len(args) > 2 else "all"
SAMPLES = int(args[3]) if len(args) > 3 else 256
L = json.load(open(LAYOUT, encoding="utf-8"))
S = 0.001                     # build in mm, Blender in metres


# ---------------------------------------------------------------------------------------
# materials
def lin(h):
    h = h.lstrip("#")
    c = [int(h[i:i + 2], 16) / 255 for i in (0, 2, 4)]
    return tuple(((x + 0.055) / 1.055) ** 2.4 if x > 0.04045 else x / 12.92 for x in c) + (1.0,)


_M = {}


def mat(name, colour, rough=0.5, metal=0.0, coat=0.0, spec=0.5):
    if name in _M:
        return _M[name]
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    p = m.node_tree.nodes["Principled BSDF"]
    p.inputs["Base Color"].default_value = lin(colour) if isinstance(colour, str) else colour
    p.inputs["Roughness"].default_value = rough
    p.inputs["Metallic"].default_value = metal
    if "Coat Weight" in p.inputs:
        p.inputs["Coat Weight"].default_value = coat
    if "Specular IOR Level" in p.inputs:
        p.inputs["Specular IOR Level"].default_value = spec
    _M[name] = m
    return m


def materials():
    return dict(
        fr4=mat("fr4", "#1E5E37", 0.32, coat=0.4),
        tin=mat("tin", "#D9DADC", 0.22, 1.0),
        solder=mat("solder", "#CFD1D4", 0.12, 1.0),
        hole=mat("hole", "#0B0B0C", 0.9),
        gold=mat("gold", "#E2B85A", 0.25, 1.0),
        black=mat("black_plastic", "#141416", 0.45),
        chip=mat("chip_epoxy", "#18181A", 0.55),
        print=mat("print", "#B9BBBF", 0.6),
        ceramic=mat("ceramic", "#D99A2B", 0.35, coat=0.3),
        ceramic_print=mat("ceramic_print", "#3A2606", 0.6),
        can=mat("can_sleeve", "#22397E", 0.28, coat=0.5),
        stripe=mat("can_stripe", "#C9CCD2", 0.3, coat=0.5),
        alu=mat("aluminium", "#C8CBD0", 0.3, 1.0),
        dark=mat("dark", "#2A2B2E", 0.6),
        bb=mat("breadboard", "#F1EEE6", 0.42),
        bb_floor=mat("breadboard_groove", "#D9D5CA", 0.6),
        bb_print=mat("breadboard_print", "#8F8B80", 0.6),
        red=mat("print_red", "#D23A33", 0.5),
        blue=mat("print_blue", "#2C68CF", 0.5),
        resistor=mat("resistor", "#D8BC8A", 0.45, coat=0.2),
        led=mat("led", "#F4F1E6", 0.3),
        ring=mat("ring_pcb", "#151618", 0.35, coat=0.3),
        table=mat("table", "#C9C4BA", 0.65),
        copper=mat("copper", "#C98A3E", 0.3, 1.0),
    )


def wire_mat(net):
    c = {"5v": "#C9302A", "gnd": "#1A1A1C", "din": "#23914A", "dout": "#23914A", "3v3": "#E07F1F",
         "sda": "#2C68CF", "scl": "#D9A50A"}[net]
    return mat(f"wire_{net}", c, 0.38, coat=0.25)


# ---------------------------------------------------------------------------------------
# geometry helpers (all sizes in mm)
def _link(ob, parent=None):
    bpy.context.scene.collection.objects.link(ob)
    if parent is not None:
        ob.parent = parent
    return ob


class Batch:
    """Many boxes / cylinders in one mesh: fast to build, fast to render."""

    def __init__(self):
        self.v, self.f = [], []

    def box(self, x0, y0, z0, x1, y1, z1):
        n = len(self.v)
        self.v += [(x * S, y * S, z * S) for z in (z0, z1) for y in (y0, y1) for x in (x0, x1)]
        self.f += [(n, n + 1, n + 3, n + 2), (n + 4, n + 6, n + 7, n + 5), (n, n + 4, n + 5, n + 1),
                   (n + 2, n + 3, n + 7, n + 6), (n, n + 2, n + 6, n + 4), (n + 1, n + 5, n + 7, n + 3)]

    def cbox(self, cx, cy, z0, sx, sy, sz):
        self.box(cx - sx / 2, cy - sy / 2, z0, cx + sx / 2, cy + sy / 2, z0 + sz)

    def cyl(self, cx, cy, z0, r, h, seg=20, a0=0.0, a1=360.0):
        n = len(self.v)
        full = a1 - a0 >= 360
        k = seg if full else seg + 1
        for z in (z0, z0 + h):
            for i in range(k):
                a = math.radians(a0 + (a1 - a0) * i / seg)
                self.v.append(((cx + r * math.cos(a)) * S, (cy + r * math.sin(a)) * S, z * S))
        for i in range(seg):
            j = (i + 1) % k if full else i + 1
            self.f.append((n + i, n + j, n + k + j, n + k + i))
        if full:
            self.f.append(tuple(n + i for i in reversed(range(k))))
            self.f.append(tuple(n + k + i for i in range(k)))

    def dome(self, cx, cy, z0, r, h, up=True, seg=16, rings=4):
        """A solder fillet: a squashed half-sphere sitting on z0 (pointing down if not up)."""
        n = len(self.v)
        sgn = 1 if up else -1
        for j in range(rings + 1):
            t = j / rings
            rr = r * math.cos(t * math.pi / 2)
            zz = z0 + sgn * h * math.sin(t * math.pi / 2)
            for i in range(seg):
                a = 2 * math.pi * i / seg
                self.v.append(((cx + rr * math.cos(a)) * S, (cy + rr * math.sin(a)) * S, zz * S))
        for j in range(rings):
            for i in range(seg):
                a, b = n + j * seg + i, n + j * seg + (i + 1) % seg
                c, d = a + seg, b + seg
                self.f.append((a, b, d, c) if up else (a, c, d, b))

    def obj(self, name, m, parent=None, smooth=False, bevel=0.0):
        me = bpy.data.meshes.new(name)
        me.from_pydata(self.v, [], self.f)
        me.validate()
        me.update()
        if smooth:
            for p in me.polygons:
                p.use_smooth = True
        ob = bpy.data.objects.new(name, me)
        ob.data.materials.append(m)
        if bevel:
            md = ob.modifiers.new("bevel", "BEVEL")
            md.width = bevel * S
            md.segments = 2
            md.limit_method = "ANGLE"
        return _link(ob, parent)


def one_box(name, m, x0, y0, z0, x1, y1, z1, parent=None, bevel=0.0):
    b = Batch()
    b.box(x0, y0, z0, x1, y1, z1)
    return b.obj(name, m, parent, bevel=bevel)


def tube(name, pts, r, m, parent=None, round_corners=0.8, caps=True):
    """A wire through pts (mm), corners rounded by round_corners mm."""
    P = [Vector(p) for p in pts]
    if round_corners and len(P) > 2:
        Q = [P[0]]
        for a, b, c in zip(P, P[1:], P[2:]):
            d1, d2 = (b - a), (c - b)
            k1 = min(round_corners, d1.length / 2.2)
            k2 = min(round_corners, d2.length / 2.2)
            Q += [b - d1.normalized() * k1, b + (d1.normalized() + d2.normalized()) * 0.15 * min(k1, k2),
                  b + d2.normalized() * k2]
        Q.append(P[-1])
        P = Q
    cu = bpy.data.curves.new(name, "CURVE")
    cu.dimensions = "3D"
    cu.bevel_depth = r * S
    cu.bevel_resolution = 4
    cu.use_fill_caps = caps
    sp = cu.splines.new("POLY")
    sp.points.add(len(P) - 1)
    for i, p in enumerate(P):
        sp.points[i].co = (p.x * S, p.y * S, p.z * S, 1)
    ob = bpy.data.objects.new(name, cu)
    ob.data.materials.append(m)
    return _link(ob, parent)


def smooth_tube(name, ctrl, r, m, parent=None, res=24):
    """A wire along a smooth Bezier through the control points (auto handles)."""
    cu = bpy.data.curves.new(name, "CURVE")
    cu.dimensions = "3D"
    cu.bevel_depth = r * S
    cu.bevel_resolution = 4
    cu.resolution_u = res
    cu.use_fill_caps = True
    sp = cu.splines.new("BEZIER")
    sp.bezier_points.add(len(ctrl) - 1)
    for i, p in enumerate(ctrl):
        bp = sp.bezier_points[i]
        bp.co = (p[0] * S, p[1] * S, p[2] * S)
        bp.handle_left_type = bp.handle_right_type = "AUTO"
    ob = bpy.data.objects.new(name, cu)
    ob.data.materials.append(m)
    return _link(ob, parent)


def text(name, s, x, y, z, size, m, rot=(0, 0, 0), parent=None, align="CENTER", extrude=0.02):
    cu = bpy.data.curves.new(name, "FONT")
    cu.body = s
    cu.size = size * S
    cu.align_x = align
    cu.align_y = "CENTER"
    cu.extrude = extrude * S
    ob = bpy.data.objects.new(name, cu)
    ob.location = (x * S, y * S, z * S)
    ob.rotation_euler = tuple(math.radians(a) for a in rot)
    ob.data.materials.append(m)
    return _link(ob, parent)


# ---------------------------------------------------------------------------------------
# parts
def dip_chip(M, cx, cy, z_seat, rot_deg, parent, label="SN74AHCT125N", along=7.62):
    """74AHCT125: body 19.3 x 6.4 x 3.3 mm with legs at 2.54 mm, rows `along` mm apart,
    legs reaching down to z_seat. rot_deg turns it about z (0 = pin 1 at -x, legs along x)."""
    e = bpy.data.objects.new("U1_chip", None)
    _link(e, parent)
    e.location = (cx * S, cy * S, 0)
    e.rotation_euler = (0, 0, math.radians(rot_deg))
    bz = z_seat + 1.2
    one_box("chip_body", M["chip"], -9.65, -3.2, bz, 9.65, 3.2, bz + 3.3, e, bevel=0.35)
    legs = Batch()
    for i in range(7):
        x = -7.62 + i * 2.54
        for sy in (-1, 1):
            legs.box(x - 0.25, sy * 3.2, bz + 1.0, x + 0.25, sy * (along / 2 + 0.15), bz + 1.25)
            legs.box(x - 0.25, sy * (along / 2 - 0.15), z_seat - 0.5, x + 0.25, sy * (along / 2 + 0.15), bz + 1.25)
    legs.obj("chip_legs", M["tin"], e)
    notch = Batch()
    notch.cyl(-9.65, 0, bz + 3.0, 1.1, 0.32, 20, -90, 90)
    notch.obj("chip_notch", M["dark"], e)
    dot = Batch()
    dot.cyl(-7.9, -1.9, bz + 3.22, 0.55, 0.1, 16)
    dot.obj("chip_dot", M["dark"], e)
    text("chip_text", label, 0.6, 0.6, bz + 3.31, 1.25, M["print"], parent=e)
    text("chip_text2", "TI  2CM  A2", 0.6, -1.3, bz + 3.31, 0.9, M["print"], parent=e)
    return e


def header_strip(M, holes, z_board, parent, below=3.0, name="hdr"):
    plastic, pins = Batch(), Batch()
    for x, y in holes:
        plastic.cbox(x, y, z_board, 2.5, 2.5, 2.5)
        pins.cbox(x, y, z_board - below, 0.64, 0.64, below + 8.5)
    plastic.obj(name + "_plastic", M["black"], parent, bevel=0.15)
    pins.obj(name + "_pins", M["gold"], parent, bevel=0.08)


def dupont_female(M, x, y, z0, net, parent, lead_to=None, name="dup"):
    """A female jumper plug pushed down over a pin: housing 2.5 x 2.5 x 14, wire out the top."""
    one_box(name, M["black"], x - 1.27, y - 1.27, z0, x + 1.27, y + 1.27, z0 + 14, parent, bevel=0.2)
    if lead_to:
        smooth_tube(name + "_wire", [(x, y, z0 + 14), (x, y, z0 + 18)] + lead_to, 0.7, wire_mat(net), parent)


def dupont_male(M, x, y, z_surface, net, parent, lead_to, name="dupm"):
    """A male jumper end in a breadboard hole: pin in the hole, housing standing on top."""
    one_box(name, M["black"], x - 1.27, y - 1.27, z_surface + 0.3, x + 1.27, y + 1.27, z_surface + 14.3, parent, bevel=0.2)
    smooth_tube(name + "_wire", [(x, y, z_surface + 14.3), (x, y, z_surface + 19)] + lead_to, 0.7, wire_mat(net), parent)


def ceramic_cap(M, a, b, z_board, parent, lift=3.5, name="C1"):
    """Disc ceramic standing between holes a and b (mm, x, y), face along the line a-b."""
    (ax, ay), (bx, by) = a, b
    mx, my = (ax + bx) / 2, (ay + by) / 2
    ang = math.degrees(math.atan2(by - ay, bx - ax))
    zc = z_board + lift + 2.6
    d = bpy.data.objects.new(name, None)
    _link(d, parent)
    d.location = (mx * S, my * S, zc * S)
    d.rotation_euler = (0, 0, math.radians(ang))
    disc = Batch()
    disc.cyl(0, 0, -1.2, 2.7, 2.4, 32)
    ob = disc.obj(name + "_disc", M["ceramic"], d, smooth=True, bevel=0.9)
    ob.rotation_euler = (math.radians(90), 0, 0)
    text(name + "_print", "104", 0, -1.25, 0.3, 1.5, M["ceramic_print"], rot=(90, 0, 0), parent=d)
    for (x, y), s in (((ax, ay), -1), ((bx, by), 1)):
        tube(name + f"_leg{s}", [(x, y, z_board - 1.5), (x, y, z_board + 1.2), (mx + s * 1.2 * math.cos(math.radians(ang)),
                                                                                 my + s * 1.2 * math.sin(math.radians(ang)), zc - 1.5)],
             0.25, M["tin"], parent, round_corners=0.6)


def electrolytic(M, cx, cy, z0, minus_dir_deg, parent, r=5.0, h=17.0, name="C2"):
    e = bpy.data.objects.new(name, None)
    _link(e, parent)
    e.location = (cx * S, cy * S, z0 * S)
    e.rotation_euler = (0, 0, math.radians(minus_dir_deg))
    can = Batch()
    can.cyl(0, 0, 0, r, h - 0.4, 48)
    can.obj(name + "_sleeve", M["can"], e, smooth=True, bevel=0.6)
    st = Batch()
    st.cyl(0, 0, 0.3, r + 0.03, h - 1.2, 16, 150, 210)
    st.obj(name + "_stripe", M["stripe"], e, smooth=True)
    for k in range(4):
        z = 2.5 + k * 3.6
        m_ = Batch()
        m_.cbox(-(r + 0.06), 0, z, 0.06, 1.6, 0.45)
        m_.obj(name + f"_minus{k}", M["dark"], e)
    top = Batch()
    top.cyl(0, 0, h - 0.4, r - 0.5, 0.4, 40)
    top.obj(name + "_top", M["alu"], e, smooth=True)
    v = Batch()
    v.cbox(0, 0, h - 0.02, 7.0, 0.35, 0.05)
    v.cbox(0, 0, h - 0.02, 0.35, 7.0, 0.05)
    v.obj(name + "_vent", M["dark"], e)
    side = text(name + "_print", "1000µF 10V", 0, 0, 0, 1.3, M["print"], parent=e)
    side.location = ((r + 0.05) * S * math.cos(math.radians(205)), (r + 0.05) * S * math.sin(math.radians(205)) - 0.0, 9 * S)
    side.rotation_euler = (math.radians(90), math.radians(90), math.radians(205 - 90 + 90))
    return e


# ---------------------------------------------------------------------------------------
# the hub perfboard
def build_perf(M, root):
    pf = L["perf"]
    fw, fd = pf["size"]
    ox, oy = pf["origin"]
    pitch = pf["pitch"]
    NC, NR = pf["grid"]
    T = 1.6

    def H(c, r):
        return ox + pitch * c - fw / 2, fd / 2 - (oy + pitch * r)
    one_box("perf_board", M["fr4"], -fw / 2, -fd / 2, 0, fw / 2, fd / 2, T, root, bevel=0.4)
    legs = {}
    for n, h in pf["u1"].items():
        legs[tuple(h)] = "socket"
    for pins in pf["headers"].values():
        for _, h, _ in pins:
            legs[tuple(h)] = "header"
    for pins in pf["caps"].values():
        for _, h, _ in pins:
            legs[tuple(h)] = "cap"
    pads, holes = Batch(), Batch()
    for c in range(NC):
        for r in range(NR):
            x, y = H(c, r)
            pads.cyl(x, y, T, 0.9, 0.04, 20)
            pads.cyl(x, y, -0.04, 0.9, 0.04, 20)
            if (c, r) not in legs:
                holes.cyl(x, y, -0.06, 0.48, T + 0.12, 14)
    px, py = pf["pegs"]
    for sx in (-1, 1):
        for sy in (-1, 1):
            pads.cyl(sx * px / 2, sy * py / 2, T, 2.0, 0.04, 28)
            pads.cyl(sx * px / 2, sy * py / 2, -0.04, 2.0, 0.04, 28)
            holes.cyl(sx * px / 2, sy * py / 2, -0.07, 1.25, T + 0.14, 28)
    pads.obj("pads", M["tin"], root)
    holes.obj("holes", M["hole"], root)
    # silkscreen-free board; the user writes BACK / PI with a marker
    text("mark_back", "BACK", 0, fd / 2 - 1.6, T + 0.05, 2.0, mat("marker", "#2B2B6E", 0.7), parent=root)
    text("mark_pi", "PI", fw / 2 - 2.6, 0, T + 0.05, 2.2, mat("marker", "#2B2B6E", 0.7), rot=(0, 0, 90), parent=root)
    # U1 socket: a frame with 14 gold contacts, notch toward column 20 (+x)
    us = [H(*h) for h in pf["u1"].values()]
    x0, x1 = min(p[0] for p in us) - 1.3, max(p[0] for p in us) + 1.3
    y0, y1 = min(p[1] for p in us) - 1.3, max(p[1] for p in us) + 1.3
    sock = Batch()
    sock.box(x0, y0, T, x1, y0 + 2.6, T + 4.2)
    sock.box(x0, y1 - 2.6, T, x1, y1, T + 4.2)
    sock.box(x0, y0, T, x0 + 1.3, y1, T + 3.0)
    sock.box(x1 - 1.3, y0, T, x1, y1, T + 3.0)
    sock.box(x0, (y0 + y1) / 2 - 0.6, T, x1, (y0 + y1) / 2 + 0.6, T + 1.2)
    sock.obj("socket", M["black"], root, bevel=0.15)
    cont, cdark = Batch(), Batch()
    for x, y in us:
        cont.cyl(x, y, T + 4.2, 0.75, 0.05, 20)
        cdark.cyl(x, y, T + 4.24, 0.38, 0.03, 14)
        cont.cyl(x, y, -2.5, 0.25, 2.5, 8)
    cont.obj("socket_contacts", M["gold"], root)
    cdark.obj("socket_holes", M["hole"], root)
    n_ = Batch()
    n_.cyl(x1, (y0 + y1) / 2, T + 2.9, 1.0, 0.12, 20, 90, 270)
    n_.obj("socket_notch", M["dark"], root)
    # the chip, seated, pin 1 at F-13 (+x end): body turned so pin 1 sits at the notch
    cx, cy = (x0 + x1) / 2, (y0 + y1) / 2
    dip_chip(M, cx, cy, T + 4.2, 180, root)
    # headers
    for j, pins in pf["headers"].items():
        header_strip(M, [H(*h) for _, h, _ in pins], T, root, name=j)
    # C1 and C2
    (_, a, _), (_, b, _) = pf["caps"]["C1"]
    ceramic_cap(M, H(*a), H(*b), T, root)
    (_, hm, _), (_, hp, _) = pf["caps"]["C2"]
    (mx_, my_), (px_, py_) = H(*hm), H(*hp)
    electrolytic(M, (mx_ + px_) / 2, (my_ + py_) / 2, T + 0.8, 0, root, r=pf["cap"][0] / 2, h=pf["cap"][1])
    for x, y in ((mx_, my_), (px_, py_)):
        tube("C2_leg", [(x, y, -1.5), (x, y, T + 1.0)], 0.3, M["tin"], root)
    # ---- the solder side
    joints = Batch()
    for (c, r), kind in legs.items():
        x, y = H(c, r)
        joints.dome(x, y, 0, 0.95, 0.75, up=False)
    tips = Batch()
    for (c, r), kind in legs.items():
        if kind != "header":
            x, y = H(c, r)
            tips.cyl(x, y, -1.6, 0.28, 1.6, 10)
    joints.obj("leg_joints", M["solder"], root, smooth=True)
    tips.obj("leg_tips", M["tin"], root)
    zb = -0.35
    blobs = Batch()
    for w, net, path in pf["bare"]:
        tube(f"bare_{w}", [(*H(*h), zb) for h in path], 0.3, M["tin"], root, round_corners=0.5)
        hs = []
        for a, b in zip(path, path[1:]):
            n = max(abs(b[0] - a[0]), abs(b[1] - a[1]))
            for i in range(n + 1):
                hs.append((a[0] + (b[0] - a[0]) * i // max(n, 1), a[1] + (b[1] - a[1]) * i // max(n, 1)))
        for h in set(hs):
            if tuple(h) not in legs:
                x, y = H(*h)
                blobs.dome(x, y, 0, 0.85, 0.55, up=False, seg=14, rings=3)
    blobs.obj("bare_joints", M["solder"], root, smooth=True)
    ends = Batch()
    for w, net, path in pf["insul"]:
        pts = [H(*h) for h in path]
        z = -1.15
        route = [(*pts[0], -0.4), (*pts[0], z)] + [(*p, z) for p in pts[1:-1]] + [(*pts[-1], z), (*pts[-1], -0.4)]
        tube(f"insul_{w}", route[1:-1], 0.55, wire_mat(net), root, round_corners=1.0)
        for p in (pts[0], pts[-1]):
            ends.cyl(p[0], p[1], -1.2, 0.3, 0.9, 10)
    ends.obj("insul_ends", M["tin"], root)


# ---------------------------------------------------------------------------------------
# the breadboard
def build_bb(M, root):
    bbL = L["bb"]
    P = 2.54
    ncol = bbL["cols"]
    W, D, Ht = 82.0, 55.0, 8.5
    ry = {"a": 13.97, "b": 11.43, "c": 8.89, "d": 6.35, "e": 3.81,
          "f": -3.81, "g": -6.35, "h": -8.89, "i": -11.43, "j": -13.97,
          "T+": 19.2, "T-": 21.74, "B+": -19.2, "B-": -21.74}

    def H(h):
        r, c = h
        return (c - (ncol + 1) / 2) * P, ry[r]
    # body with a real centre groove
    one_box("bb_top", M["bb"], -W / 2, 1.0, 0, W / 2, D / 2, Ht, root, bevel=0.6)
    one_box("bb_bottom", M["bb"], -W / 2, -D / 2, 0, W / 2, -1.0, Ht, root, bevel=0.6)
    one_box("bb_groove", M["bb_floor"], -W / 2, -1.2, 0, W / 2, 1.2, Ht - 2.0, root)
    occupied = set()
    for h in bbL["chip"].values():
        occupied.add(tuple(h))
    for v in bbL["parts"].values():
        for _, h, _ in v:
            occupied.add(tuple(h))
    for _, _, a, b in bbL["jumpers"]:
        occupied.add(tuple(a))
        occupied.add(tuple(b))
    holes = Batch()
    for c in range(1, ncol + 1):
        for r in "abcdefghij":
            x, y = H((r, c))
            holes.box(x - 0.55, y - 0.55, Ht - 0.6, x + 0.55, y + 0.55, Ht + 0.005)
        if c not in bbL["gaps"]:
            for r in ("T+", "T-", "B+", "B-"):
                x, y = H((r, c))
                holes.box(x - 0.55, y - 0.55, Ht - 0.6, x + 0.55, y + 0.55, Ht + 0.005)
    holes.obj("bb_holes", M["hole"], root)
    lines = {"red": Batch(), "blue": Batch()}
    lines["blue"].box(-W / 2 + 4, ry["T-"] + 1.9, Ht, W / 2 - 4, ry["T-"] + 2.3, Ht + 0.01)
    lines["red"].box(-W / 2 + 4, ry["T+"] - 2.3, Ht, W / 2 - 4, ry["T+"] - 1.9, Ht + 0.01)
    lines["red"].box(-W / 2 + 4, ry["B+"] + 1.9, Ht, W / 2 - 4, ry["B+"] + 2.3, Ht + 0.01)
    lines["blue"].box(-W / 2 + 4, ry["B-"] - 2.3, Ht, W / 2 - 4, ry["B-"] - 1.9, Ht + 0.01)
    lines["red"].obj("bb_red", M["red"], root)
    lines["blue"].obj("bb_blue", M["blue"], root)
    for r, s, m in (("T-", "−", M["blue"]), ("T+", "+", M["red"]), ("B+", "+", M["red"]), ("B-", "−", M["blue"])):
        for x in (-W / 2 + 2.2, W / 2 - 2.2):
            text(f"bb_sign{r}{x}", s, x, ry[r], Ht + 0.01, 2.2, m, parent=root)
    for c in (1, 5, 10, 15, 20, 25, 30):
        x, _ = H(("a", c))
        text(f"bb_n{c}", str(c), x, ry["a"] + 2.0, Ht + 0.01, 1.3, M["bb_print"], parent=root)
        text(f"bb_m{c}", str(c), x, ry["j"] - 2.0, Ht + 0.01, 1.3, M["bb_print"], parent=root)
    for r in "abcdefghij":
        for x in (-W / 2 + 2.0, W / 2 - 2.0):
            text(f"bb_r{r}{x}", r, x, ry[r], Ht + 0.01, 1.3, M["bb_print"], parent=root)
    # the chip across the channel: pin 1 at f10 (-x end, front row)
    p1 = H(tuple(bbL["chip"]["1"]))
    p7 = H(tuple(bbL["chip"]["7"]))
    dip_chip(M, (p1[0] + p7[0]) / 2, 0, Ht + 0.3, 0, root)
    # jumpers: pre-cut solid wire, lying flat, legs down into the holes
    for w, net, a, b in bbL["jumpers"]:
        (xa, ya), (xb, yb) = H(tuple(a)), H(tuple(b))
        z = Ht + 0.9 + (0.9 if w in ("W15", "W16") else 0)
        tube(f"bb_{w}_ins", [(xa, ya, z), (xb, yb, z)] if (xa, ya) != (xb, yb) else [(xa, ya, z), (xb, yb, z + 0.1)],
             0.55, wire_mat(net), root, round_corners=0)
        for x, y in ((xa, ya), (xb, yb)):
            tube(f"bb_{w}_leg", [(x, y, Ht - 3.0), (x, y, z), ], 0.3, M["tin"], root)
            tube(f"bb_{w}_bend", [(x, y, z), (x + (xb - xa) * 0.0001, y + (yb - ya) * 0.0001, z)], 0.3, M["tin"], root)
    # C1 across the top rails, C2 standing over the bottom rails
    (_, a, _), (_, b, _) = bbL["parts"]["C1"]
    ceramic_cap(M, H(tuple(a)), H(tuple(b)), Ht, root, lift=2.0)
    (_, hp, _), (_, hm, _) = bbL["parts"]["C2"]
    (xp, yp), (xm, ym) = H(tuple(hp)), H(tuple(hm))
    electrolytic(M, (xp + xm) / 2, (yp + ym) / 2, Ht + 1.2, 90, root, r=L["perf"]["cap"][0] / 2, h=L["perf"]["cap"][1])
    # headers J2, J3 with the ring leads' plugs on them, leads running off the front
    for j in ("J2", "J3"):
        pins = bbL["parts"][j]
        header_strip(M, [H(tuple(h)) for _, h, _ in pins], Ht, root, below=0.0, name=j)
        for k, (lab, h, net) in enumerate(pins):
            x, y = H(tuple(h))
            dupont_female(M, x, y, Ht + 2.5, net, root, name=f"{j}_{lab}",
                          lead_to=[(x + 3, y + 2, Ht + 27), (x + 25 + k * 2, y + 6 + k * 2, Ht + 22), (W / 2 + 80, y + 30 + k * 3, 0.7)])
    # leads from the Pi: male ends in the holes, running off to the left
    pi_targets = {"pin 2 5V": -10, "pin 14 GND": -4, "pin 19 DATA": 4}
    for lab, h, net in bbL["parts"]["Pi"]:
        x, y = H(tuple(h))
        dy = pi_targets[lab]
        dupont_male(M, x, y, Ht, net, root, name=f"pi_{lab[:6].strip()}",
                    lead_to=[(x - 6, y + 2, Ht + 26), (x - 30, y + dy, Ht + 14), (-W / 2 - 60, dy * 3, 0.7)])


# ---------------------------------------------------------------------------------------
# scene, lights, camera, render
def studio(cam_loc, cam_target, lens=70, fstop=11.0, res=None):
    res = res or tuple(int(v) for v in os.environ.get("BOARD_RES", "1600x1000").split("x"))
    sc = bpy.context.scene
    sc.render.engine = "CYCLES"
    prefs = bpy.context.preferences.addons["cycles"].preferences
    sc.cycles.device = "CPU"
    # GPU only when asked (BOARD_GPU=1): this PC's GTX 1060 driver is too old for 4.5's CUDA kernels
    for dev_type in (("OPTIX", "CUDA") if os.environ.get("BOARD_GPU") else ()):
        try:
            prefs.compute_device_type = dev_type
            prefs.get_devices()
            if any(d.type == dev_type for d in prefs.devices):
                for d in prefs.devices:
                    d.use = d.type == dev_type
                sc.cycles.device = "GPU"
                break
        except Exception:
            continue
    sc.cycles.samples = SAMPLES
    sc.cycles.use_denoising = True
    sc.cycles.max_bounces = 8
    sc.render.resolution_x, sc.render.resolution_y = res
    sc.render.film_transparent = False
    sc.view_settings.view_transform = "AgX"
    sc.view_settings.look = "AgX - Medium High Contrast"
    world = bpy.data.worlds.new("w")
    sc.world = world
    world.use_nodes = True
    bg = world.node_tree.nodes["Background"]
    bg.inputs["Color"].default_value = (0.82, 0.83, 0.86, 1)
    bg.inputs["Strength"].default_value = 0.22
    # table
    tb = Batch()
    tb.box(-800, -800, -0.01 - 40, 800, 800, -0.01)
    tb.obj("table", materials_cache["table"])

    def area(name, loc, size, power, colour=(1, 1, 1)):
        ld = bpy.data.lights.new(name, "AREA")
        ld.shape = "DISK"
        ld.size = size * S
        ld.energy = power
        ld.color = colour
        ob = bpy.data.objects.new(name, ld)
        ob.location = tuple(v * S for v in loc)
        _link(ob)
        d = Vector((0, 0, 0)) - ob.location
        ob.rotation_euler = d.to_track_quat("-Z", "Y").to_euler()
    area("key", (-160, -220, 340), 260, 7.5, (1.0, 0.97, 0.92))
    area("fill", (260, -120, 160), 300, 2.2, (0.92, 0.95, 1.0))
    area("rim", (40, 320, 220), 200, 4.5)
    cd = bpy.data.cameras.new("cam")
    cd.lens = lens
    cd.dof.use_dof = True
    cd.dof.aperture_fstop = fstop
    cam = bpy.data.objects.new("cam", cd)
    cam.location = tuple(v * S for v in cam_loc)
    tgt = Vector(tuple(v * S for v in cam_target))
    cam.rotation_euler = (tgt - cam.location).to_track_quat("-Z", "Y").to_euler()
    cd.dof.focus_distance = (tgt - cam.location).length
    cd.clip_start = 0.005
    _link(cam)
    sc.camera = cam


def render(path):
    bpy.context.scene.render.filepath = path
    bpy.ops.render.render(write_still=True)
    print("wrote", path)


materials_cache = {}


def fresh():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    _M.clear()
    materials_cache.clear()
    materials_cache.update(materials())
    return materials_cache


os.makedirs(OUTDIR, exist_ok=True)
scenes = ["perf_top", "perf_bottom", "bb"] if WHICH == "all" else [WHICH]
for name in scenes:
    M = fresh()
    root = bpy.data.objects.new("root", None)
    _link(root)
    if name == "perf_top":
        build_perf(M, root)
        root.location = (0, 0, 0.0)
        studio((52, -88, 78), (2, -1, 4), lens=62, fstop=40)
    elif name == "perf_bottom":
        build_perf(M, root)
        # turned over sideways like a page (about the front-back axis), resting on C2 and the headers
        root.rotation_euler = (0, math.radians(180), 0)
        root.location = (0, 0, (1.6 + 0.8 + L["perf"]["cap"][1]) * S)
        studio((-40, -86, 104), (0, -1, 19), lens=62, fstop=40)
    elif name == "bb":
        build_bb(M, root)
        studio((30, -120, 118), (-2, -2, 6), lens=55, fstop=40)
    render(os.path.join(os.path.abspath(OUTDIR), f"{name}.png"))
