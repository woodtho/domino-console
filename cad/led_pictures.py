r"""Pictures of the two LED rings: where they sit, how the light reaches the top, what they
show, and how they're wired. Writes cad\out\leds\*.png.

Run:  .venv\Scripts\python.exe cad\led_pictures.py      (from the project folder, ~3 min)

The colours and patterns follow discd/src/leds.rs; the positions come from enclosure.py and
measurements.toml.
"""
import tempfile
from math import cos, sin, radians, tan, pi
from pathlib import Path

import numpy as np
import trimesh
from PIL import Image, ImageDraw, ImageFilter, ImageFont
from build123d import export_stl

import enclosure as E
import parts as P
from render import render, Item

OUT = Path(__file__).parent / "out" / "leds"
TMP = Path(tempfile.mkdtemp())
WHITE, BLACK = (0.94, 0.94, 0.92), (0.10, 0.10, 0.11)
COL = {"white": WHITE, "black": BLACK}

# discd/src/gfx.rs palette, and example colours a parent might pick in the dashboard
WARM_LIGHT = (0xFF, 0xE2, 0xA6)
TIME_ON = (0xFF, 0xD5, 0x8A)
TIME_LOW = (0xF2, 0x9E, 0x45)
PLAYER = (0x5B, 0x9B, 0xD5)          # example player colour
DISC = (0xE8, 0x65, 0x5A)            # example disc colour

R24 = E.PART["led_circle24"] / 2     # 42.5: the halo's LED centres
R12 = E.PART["led_circle12"] / 2     # 22.25: the dish ring's LED centres
DX, DY = E.DISH["cx"], E.DISH["cy"]

INK = (34, 34, 38)
MUTED = (110, 108, 102)
ACCENT = (200, 114, 31)


def font(size, bold=False):
    for name in (("segoeuib.ttf" if bold else "segoeui.ttf"), "arial.ttf"):
        try:
            return ImageFont.truetype(name, size)
        except OSError:
            pass
    return ImageFont.load_default()


def mesh(shape, name, tol=0.04):
    f = TMP / f"{name}.stl"
    export_stl(shape, str(f), tolerance=tol, angular_tolerance=0.2)
    return trimesh.load(f, force="mesh")


def led_xy(n, count, r):
    """LED n of a ring, as discd lights it: from the top (+Y, the far side), clockwise."""
    a = radians(90 - 360 * n / count)
    return DX + r * cos(a), DY + r * sin(a)


# --- projection, matching render.render's camera ------------------------------------------
def projector(items, size, elev, azim, fov=24.0, zoom=1.0, target=None):
    V = np.concatenate([np.asarray(it.mesh.vertices) + np.asarray(it.offset) for it in items])
    lo, hi = V.min(0), V.max(0)
    centre = (lo + hi) / 2 if target is None else np.asarray(target, float)
    radius = np.linalg.norm(hi - lo) / 2
    e, a = radians(elev), radians(azim)
    dirv = np.array([np.cos(e) * np.cos(a), np.cos(e) * np.sin(a), np.sin(e)])
    dist = radius / tan(radians(fov) / 2) / zoom * 1.05
    eye = centre + dirv * dist
    fwd = centre - eye; fwd /= np.linalg.norm(fwd)
    r = np.cross(fwd, (0, 0, 1)); r /= np.linalg.norm(r)
    u = np.cross(r, fwd)
    Rm = np.stack([r, u, -fwd])
    W, H = size
    f = (H / 2) / tan(radians(fov) / 2)

    def proj(p):
        c = (np.asarray(p, float) - eye) @ Rm.T
        return (W / 2 + f * c[0] / -c[2], H / 2 - f * c[1] / -c[2])
    return proj


def add_glow(img, spots):
    """spots: (x, y, rgb, strength, radius_px). Adds light, like an LED behind white plastic."""
    W, H = img.size
    layer = np.zeros((H, W, 3))
    yy, xx = np.mgrid[0:H, 0:W]
    for x, y, rgb, k, rad in spots:
        x0, x1 = int(max(0, x - rad * 3)), int(min(W, x + rad * 3))
        y0, y1 = int(max(0, y - rad * 3)), int(min(H, y + rad * 3))
        if x0 >= x1 or y0 >= y1:
            continue
        d2 = (xx[y0:y1, x0:x1] - x) ** 2 + (yy[y0:y1, x0:x1] - y) ** 2
        core = np.exp(-d2 / (2 * (rad * 0.42) ** 2))
        halo = np.exp(-d2 / (2 * (rad * 1.3) ** 2)) * 0.35
        layer[y0:y1, x0:x1] += (core + halo)[..., None] * (np.array(rgb) / 255.0) * k
    base = np.asarray(img).astype(float) / 255.0
    out = 1 - (1 - base) * (1 - np.clip(layer, 0, 1))          # screen blend
    return Image.fromarray((np.clip(out, 0, 1) * 255).astype(np.uint8))


def callout(d, xy_from, xy_text, title, body=None, anchor="l"):
    x0, y0 = xy_from
    x1, y1 = xy_text
    d.line([(x0, y0), (x1, y1)], fill=INK, width=2)
    d.ellipse([x0 - 5, y0 - 5, x0 + 5, y0 + 5], fill=INK)
    ft, fb = font(30, True), font(25)
    tx = x1 + 12 if anchor == "l" else x1 - 12
    a = "ls" if anchor == "l" else "rs"
    d.text((tx, y1 + 8), title, fill=INK, font=ft, anchor=a)
    if body:
        for i, line in enumerate(body.split("\n")):
            d.text((tx, y1 + 42 + 32 * i), line, fill=MUTED, font=fb, anchor=a)


def header(d, W, title, sub):
    d.text((60, 56), title, fill=INK, font=font(46, True))
    d.text((60, 118), sub, fill=MUTED, font=font(28))


# --- 1. where they are ------------------------------------------------------------------
def picture_where(solids):
    items = [Item(mesh(s, k), COL[E.COLOURS[k]], 0.3 if E.COLOURS[k] == "white" else 0.35)
             for k, s in solids.items()]
    items.append(Item(mesh(E.placed_disc(), "disc"), BLACK, 0.45))
    size, view = (2000, 1350), dict(elev=50, azim=-66, zoom=1.22)
    img = render(items, size=size, **view)
    proj = projector(items, size, **view)
    spots = []
    for n in range(24):
        x, y = led_xy(n, 24, R24)
        px, py = proj((x, y, E.H))
        spots.append((px, py, TIME_ON, 0.95, 13))
    for n in range(12):
        x, y = led_xy(n, 12, R12)
        px, py = proj((x, y, E.Z_PLATE_TOP))
        spots.append((px, py, PLAYER, 0.9, 10))
    img = add_glow(img, spots)
    canvas = Image.new("RGB", (size[0], size[1] + 200), tuple(int(c * 255) for c in (0.93, 0.93, 0.92)))
    canvas.paste(img, (0, 200))
    d = ImageDraw.Draw(canvas)
    header(d, size[0], "Where the lights are",
           "Both LED rings live round the token dish, under the white plastic. Nothing lights the record well.")
    a = proj((DX + R24 * cos(radians(150)), DY + R24 * sin(radians(150)), E.H))
    callout(d, (a[0], a[1] + 200), (110, 380), "Time ring: 24 LEDs",
            "under the white deck, a halo round the dish.\nShows how much play time is left today.")
    b = proj((DX + R12 * cos(radians(-60)), DY + R12 * sin(radians(-60)), E.Z_PLATE_TOP))
    callout(d, (b[0], b[1] + 200), (170, 1330), "Player ring: 12 LEDs",
            "under the dish floor, round the token slot.\nGlows in the player's colour (blue here is an example).")
    c = proj((E.WELL["cx"], E.WELL["cy"] + 40, E.Z_PLATE_TOP + 4))
    callout(d, (c[0], c[1] + 200), (1880, 400), "Record well", "no LEDs here", anchor="r")
    canvas.save(OUT / "1-where-the-lights-are.png")
    print("1 where")


# --- 2. cutaway -------------------------------------------------------------------------
def slab(m, y0, x0, x1):
    """Keep y >= y0 and x0 <= x <= x1, with the cut faces filled in."""
    for n, o in (((0, 1, 0), (0, y0, 0)), ((1, 0, 0), (x0, 0, 0)), ((-1, 0, 0), (x1, 0, 0))):
        if len(m.faces) == 0:
            return m
        try:
            m = trimesh.intersections.slice_mesh_plane(m, n, o, cap=True)
        except Exception:
            m = trimesh.intersections.slice_mesh_plane(m, n, o, cap=False)
    return m


def picture_cutaway(solids):
    ko = E.keepouts()
    x0, x1, ycut = DX - 58, DX + 58, DY + 0.01
    items = []
    for k in ("base", "lid", "token_dish"):
        items.append(Item(slab(mesh(solids[k], "c" + k), ycut, x0, x1), COL[E.COLOURS[k]],
                          0.3 if E.COLOURS[k] == "white" else 0.35))
    ring = (0.80, 0.55, 0.22)
    pcb = (0.16, 0.36, 0.26)
    for name, c in (("24-LED ring", ring), ("12-LED ring", ring), ("token reader", pcb)):
        items.append(Item(slab(mesh(ko[name], "k" + name.replace(" ", "")), ycut, x0, x1), c, 0.4))
    tok = slab(mesh(E.placed_token("panda"), "tok"), ycut, x0, x1)
    items.append(Item(tok, WHITE, 0.3))
    # only the top part of the base, so the picture stays on the dish
    zlo = E.Z_PLATE_BOT - 30
    items = [Item(trimesh.intersections.slice_mesh_plane(it.mesh, (0, 0, 1), (0, 0, zlo), cap=True)
                  if it.mesh.bounds[0][2] < zlo else it.mesh, it.colour, it.gloss) for it in items]
    size, view = (2000, 1250), dict(elev=16, azim=-72, zoom=1.0)
    img = render(items, size=size, floor=False, **view)
    proj = projector(items, size, **view)
    spots = []
    # light leaving the LEDs at the cut, and the soft dot it makes on the top
    for sx in (-1, 1):
        lx = DX + sx * R24
        p = proj((lx, ycut, E.Z_LID - 0.4)); spots.append((p[0], p[1], TIME_ON, 1.0, 14))
        p = proj((lx, ycut, E.H)); spots.append((p[0], p[1], TIME_ON, 0.75, 20))
        lx = DX + sx * R12
        p = proj((lx, ycut, E.Z_PLATE_BOT + 0.6)); spots.append((p[0], p[1], PLAYER, 1.0, 12))
        p = proj((lx, ycut, E.Z_PLATE_TOP)); spots.append((p[0], p[1], PLAYER, 0.75, 18))
    img = add_glow(img, spots)
    top = 200
    canvas = Image.new("RGB", (size[0], size[1] + top + 40), tuple(int(c * 255) for c in (0.93, 0.93, 0.92)))
    canvas.paste(img, (0, top))
    d = ImageDraw.Draw(canvas)
    header(d, size[0], "How the light gets through",
           "Cut through the middle of the token dish, seen from the front. Each LED sits in a channel "
           f"under {E.SKIN} mm of white plastic,")
    d.text((60, 152), "so from above it shows as a soft dot instead of a bright point.", fill=MUTED, font=font(28))
    sh = lambda p: (p[0], p[1] + top)
    callout(d, sh(proj((DX - R24, ycut, E.Z_LID - 1.5))), (90, 1290), "24-LED time ring",
            "clamped under the deck by the dish and a thin C;\nits LEDs point up into the halo channel")
    callout(d, sh(proj((DX + R12, ycut, E.Z_PLATE_BOT - 1.0))), (1930, 1290), "12-LED player ring",
            "clamped under the dish floor by two screwed clamps;\nits LEDs point up into the floor's channel", anchor="r")
    callout(d, sh(proj((DX - R24, ycut, E.H))), (230, 420), f"{E.SKIN} mm white skin",
            "the light glows through it")
    callout(d, sh(proj((DX + 10, ycut + 4, E.Z_PLATE_TOP + 18))), (1930, 420), "Token in its slot",
            "the coin inside sits next to the token reader", anchor="r")
    callout(d, sh(proj((DX + 22, E.token_reader_y(), E.token_reader_z()[0] + 12))), (1930, 1000),
            "Token reader (NFC)", "behind the slot; the LEDs don't touch it", anchor="r")
    canvas.save(OUT / "2-how-the-light-gets-through.png")
    print("2 cutaway")


# --- 3. what they show (follows discd/src/leds.rs) ---------------------------------------
def scale(c, k):
    return tuple(int(v * max(0.0, min(1.0, k))) for v in c)


def breathe(t, period):
    return 0.5 - 0.5 * cos(t / period * 2 * pi)


def time_ring(frac, remaining, blink, t):
    lit = int(np.ceil(frac * 24))
    low = remaining < 60
    c = TIME_LOW if low else TIME_ON
    k = 0.35 + 0.65 * breathe(t, 0.8) if (low and blink) else 1.0
    out = [None] * 24
    for n in range(min(lit, 24)):
        out[n] = scale(c, k)
        if n + 1 == lit and not low:
            out[n] = scale(c, 0.45 + 0.55 * breathe(t, 3.0))
    return out


STATES = [
    ("Waiting for a token", "No token in. A dot circles the dish:\n\"put your token here\". The halo breathes faintly.",
     lambda: ([scale(WARM_LIGHT, 0.15 + 0.85 * max(0, 1 - ((n - 7.0) % 12) / 4) ** 2) for n in range(12)],
              [scale(WARM_LIGHT, 0.16)] * 24)),
    ("Record but no token", "A record is in the well but no token.\nThe dish flashes to ask for one.",
     lambda: ([scale(WARM_LIGHT, 1.0)] * 12, [scale(DISC, 0.3)] * 24)),
    ("Starting a game", "A light spins round the halo in the\nrecord's colour while the game loads.",
     lambda: ([PLAYER] * 12, [scale(DISC, max(0, 1 - ((9.0 - n) % 24) / 8)) for n in range(24)])),
    ("Playing", "The halo is today's time left, from the top,\nclockwise. The last lit dot glows gently.",
     lambda: ([PLAYER] * 12, time_ring(2 / 3, 1200, True, 1.0))),
    ("Last minute", "Under a minute left: what's left turns\namber and blinks.",
     lambda: ([PLAYER] * 12, time_ring(1 / 30, 50, True, 0.4))),
    ("Paused", "The player ring breathes slowly. The time\nleft stays shown and stops counting.",
     lambda: ([scale(PLAYER, 0.55)] * 12, time_ring(2 / 3, 1200, False, 0.0))),
    ("Record not known", "The halo flashes amber: the record isn't\nset up yet, or its game wouldn't start.",
     lambda: ([PLAYER] * 12, [scale(TIME_LOW, 0.8)] * 24)),
    ("Time's up", "The game saves, the halo fades out over\n4 seconds, and the dish keeps a sleepy glow.",
     lambda: ([scale(WARM_LIGHT, 0.1)] * 12, [None] * 24)),
    ("TV asleep", "After a long idle the TV goes to\nstandby and all the lights go off.",
     lambda: ([None] * 12, [None] * 24)),
]


def draw_dish(size, token_leds, disc_leds):
    """A top view of the dish in a dim room. 1 px = s mm."""
    W = H = size
    s = size / 110.0
    cx = cy = size / 2
    img = Image.new("RGB", (W, H), (237, 236, 232))
    d = ImageDraw.Draw(img)
    deck = (92, 92, 90)                      # the white deck in a dim room
    d.rounded_rectangle([0, 0, W - 1, H - 1], radius=int(14 * s), fill=deck)
    rd = E.DISH["dia"] / 2 * s
    d.ellipse([cx - rd, cy - rd, cx + rd, cy + rd], fill=(78, 78, 77), outline=(70, 70, 69), width=2)
    sw, st = (P.TOKEN["tab_w"] + P.SLOT_CLEAR) * s, (P.TOKEN["thick"] + P.SLOT_CLEAR) * s
    d.rounded_rectangle([cx - sw / 2, cy - st / 2, cx + sw / 2, cy + st / 2], radius=4, fill=(28, 28, 30))
    spots = []
    for leds, r in ((disc_leds, R24), (token_leds, R12)):
        for n, c in enumerate(leds):
            a = radians(90 - 360 * n / len(leds))
            x, y = cx + r * s * cos(a), cy - r * s * sin(a)
            d.ellipse([x - 2.2 * s, y - 2.2 * s, x + 2.2 * s, y + 2.2 * s], fill=(104, 104, 102))
            if c is not None and max(c) > 0:
                spots.append((x, y, c, 1.5, 2.8 * s))
    return add_glow(img, spots)


def picture_states():
    cell, pad, cols = 520, 50, 3
    rows = (len(STATES) + cols - 1) // cols
    top = 250
    W = pad + cols * (cell + pad)
    H = top + rows * (cell + 190) + 140
    canvas = Image.new("RGB", (W, H), (237, 236, 232))
    d = ImageDraw.Draw(canvas)
    header(d, W, "What the lights show",
           "Top view of the dish in each state, as discd/src/leds.rs lights it. Outer ring: time. Inner ring: player.")
    d.text((60, 152), "Blue is an example player colour and red an example record colour; both are set in the "
           "parent dashboard (default warm white).", fill=MUTED, font=font(26))
    for i, (title, body, fn) in enumerate(STATES):
        r, c = divmod(i, cols)
        x = pad + c * (cell + pad)
        y = top + r * (cell + 190)
        tok, disc = fn()
        canvas.paste(draw_dish(cell, tok, disc), (x, y))
        d.text((x, y + cell + 18), f"{i + 1}. {title}", fill=INK, font=font(32, True))
        for j, line in enumerate(body.split("\n")):
            d.text((x, y + cell + 64 + 32 * j), line, fill=MUTED, font=font(25))
    d.text((60, H - 90), "On the Pi the LEDs run at most 30% brightness: all 36 at full white would draw over 2 A, "
           "more than the Pi's 5 V pins can give.", fill=MUTED, font=font(25))
    canvas.save(OUT / "3-what-the-lights-show.png")
    print("3 states")


# --- 4. wiring --------------------------------------------------------------------------
def picture_wiring():
    W, H = 2000, 1060
    img = Image.new("RGB", (W, H), (237, 236, 232))
    d = ImageDraw.Draw(img)
    header(d, W, "How they're wired",
           "One data wire from the Pi feeds both rings: they're chained into a single 36-LED strip.")
    box = lambda x0, y0, x1, y1, fill, out=INK: d.rounded_rectangle([x0, y0, x1, y1], radius=22, fill=fill, outline=out, width=3)
    ft, fb, fs = font(34, True), font(26), font(22)
    # Pi
    box(70, 300, 450, 760, (62, 125, 92))
    d.text((100, 330), "Raspberry Pi 5", fill=(255, 255, 255), font=ft)
    for j, (pin, label) in enumerate((("pin 19", "GPIO 10 (SPI data)"), ("pin 2", "5 V"), ("pin 14", "GND"))):
        yy = 440 + 110 * j
        d.text((100, yy), pin, fill=(210, 235, 220), font=fs)
        d.text((100, yy + 28), label, fill=(255, 255, 255), font=fb)
    # hub board
    box(560, 300, 1040, 760, (226, 214, 190))
    d.text((590, 330), "Hub board", fill=INK, font=ft)
    box(600, 420, 1000, 540, (40, 40, 44))
    d.text((620, 438), "74AHCT125", fill=(255, 255, 255), font=font(30, True))
    d.text((620, 480), "level shifter: 3.3 V → 5 V data", fill=(220, 220, 220), font=fs)
    d.ellipse([620, 590, 700, 670], fill=(60, 60, 64))
    d.text((660, 630), "1000\nµF", fill=(255, 255, 255), font=font(18), anchor="mm", align="center")
    d.text((600, 684), "steadies the\nLEDs' 5 V", fill=MUTED, font=fs)
    # rings
    def ring(cx, cy, r, n, c, label, sub):
        d.ellipse([cx - r - 26, cy - r - 26, cx + r + 26, cy + r + 26], fill=(40, 40, 44))
        d.ellipse([cx - r + 18, cy - r + 18, cx + r - 18, cy + r - 18], fill=(237, 236, 232))
        for k in range(n):
            a = radians(90 - 360 * k / n)
            x, y = cx + r * cos(a), cy - r * sin(a)
            d.ellipse([x - 9, y - 9, x + 9, y + 9], fill=c)
        d.text((cx, cy + r + 60), label, fill=INK, font=ft, anchor="mm")
        d.text((cx, cy + r + 102), sub, fill=MUTED, font=fb, anchor="mm")
    ring(1300, 500, 150, 24, TIME_ON, "24-LED time ring", "LEDs 0-23")
    ring(1760, 500, 95, 12, PLAYER, "12-LED player ring", "LEDs 24-35")
    # wires
    def wire(pts, c, w=6):
        d.line(pts, fill=c, width=w, joint="curve")
    data = (200, 114, 31)
    wire([(450, 480), (600, 480)], data)
    wire([(1000, 480), (1040, 480), (1040, 610), (760, 610), (760, 790), (1090, 790), (1090, 500), (1124, 500)], data)
    d.rectangle([1076, 600, 1104, 680], fill=(205, 160, 90), outline=INK, width=2)
    d.text((1066, 628), "330 Ω", fill=INK, font=fs, anchor="rm")
    d.text((1066, 656), "at the ring", fill=MUTED, font=fs, anchor="rm")
    d.text((1078, 650), "DIN", fill=INK, font=fs, anchor="rm")
    wire([(1476, 500), (1639, 500)], data)
    d.text((1557, 470), "DOUT → DIN", fill=INK, font=fs, anchor="mm")
    red, blk = (190, 50, 45), (30, 30, 30)
    wire([(450, 590), (530, 590), (530, 880), (1080, 880)], red, 4)
    wire([(450, 700), (510, 700), (510, 905), (1080, 905)], blk, 4)
    d.text((1090, 880), "5 V and GND to both rings", fill=MUTED, font=fs)
    # legend
    y = 960
    for c, lab, x in ((data, "LED data", 70), (red, "5 V", 330), (blk, "GND", 520)):
        d.line([(x, y + 14), (x + 60, y + 14)], fill=c, width=6)
        d.text((x + 74, y), lab, fill=INK, font=fb)
    d.text((760, y), "Full pin details: deploy/WIRING.md", fill=MUTED, font=fb)
    img.save(OUT / "4-how-theyre-wired.png")
    print("4 wiring")


if __name__ == "__main__":
    OUT.mkdir(parents=True, exist_ok=True)
    picture_states()
    picture_wiring()
    solids = {k: f() for k, f in E.SOLIDS.items()}
    picture_where(solids)
    picture_cutaway(solids)
