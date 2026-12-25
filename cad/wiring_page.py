r"""Wiring diagrams for the Domino, as one web page: cad\out\wiring\index.html

Run:  .venv\Scripts\python.exe cad\wiring_page.py      (from the project folder, a few seconds)

Pins come from deploy/WIRING.md (which matches deploy/setup-pi.sh and discd.toml); part
positions and cable lengths come from enclosure.py, so the case layout matches the CAD.
The hub board's hole-by-hole layout is a suggestion: WIRING.md only fixes its circuit.
"""
from math import ceil, cos, sin, radians, sqrt
from pathlib import Path
import html

import enclosure as E

OUT = Path(__file__).parent / "out" / "wiring"
P = E.PART

# ---------------------------------------------------------------------------------------
# wire colours (a suggestion: any colours work, but one code makes checking easy)
WIRE = {
    "5v": ("Red", "5 V"),
    "3v3": ("Orange", "3.3 V"),
    "gnd": ("Black", "GND"),
    "sda": ("Blue", "I2C SDA"),
    "scl": ("Yellow", "I2C SCL"),
    "dat": ("Green", "LED data"),
    "btn": ("Purple", "button signal"),
}

# Pi 5 40-pin header
PIN_NAMES = {1: "3V3", 2: "5V", 3: "GPIO2 SDA1", 4: "5V", 5: "GPIO3 SCL1", 6: "GND", 7: "GPIO4",
             8: "GPIO14", 9: "GND", 10: "GPIO15", 11: "GPIO17", 12: "GPIO18", 13: "GPIO27", 14: "GND",
             15: "GPIO22", 16: "GPIO23", 17: "3V3", 18: "GPIO24", 19: "GPIO10 MOSI", 20: "GND",
             21: "GPIO9 MISO", 22: "GPIO25", 23: "GPIO11 SCLK", 24: "GPIO8 CE0", 25: "GND",
             26: "GPIO7 CE1", 27: "ID_SD", 28: "ID_SC", 29: "GPIO5", 30: "GND", 31: "GPIO6",
             32: "GPIO12", 33: "GPIO13", 34: "GND", 35: "GPIO19", 36: "GPIO16", 37: "GPIO26",
             38: "GPIO20", 39: "GND", 40: "GPIO21"}
PIN_USE = {1: ("3v3", "disc reader VCC"), 3: ("sda", "disc reader SDA"), 5: ("scl", "disc reader SCL"),
           6: ("gnd", "disc reader GND"), 7: ("sda", "token reader SDA"), 29: ("scl", "token reader SCL"),
           17: ("3v3", "token reader VCC"), 20: ("gnd", "token reader GND"), 19: ("dat", "hub J1 DATA"),
           2: ("5v", "hub J1 5V"), 14: ("gnd", "hub J1 GND"), 11: ("btn", "pause button"),
           9: ("gnd", "pause button")}
PIN_FREE = {21, 23, 24, 26}           # SPI0 claims GPIO7-11 when dtparam=spi=on


def esc(s):
    return html.escape(str(s), quote=True)


def text(x, y, s, cls="", anchor="start", size=None, rot=None, weight=None):
    a = f' text-anchor="{anchor}"' if anchor != "start" else ""
    c = f' class="{cls}"' if cls else ""
    fs = f' font-size="{size}"' if size else ""
    fw = f' font-weight="{weight}"' if weight else ""
    t = f' transform="rotate({rot} {x:.1f} {y:.1f})"' if rot is not None else ""
    return f'<text x="{x:.1f}" y="{y:.1f}"{a}{c}{fs}{fw}{t}>{esc(s)}</text>'


def line(x1, y1, x2, y2, cls="ink", w=None, dash=None):
    sw = f' stroke-width="{w}"' if w else ""
    d = f' stroke-dasharray="{dash}"' if dash else ""
    return f'<line x1="{x1:.1f}" y1="{y1:.1f}" x2="{x2:.1f}" y2="{y2:.1f}" class="{cls}"{sw}{d}/>'


def poly(pts, cls="ink", w=None, dash=None):
    sw = f' stroke-width="{w}"' if w else ""
    d = f' stroke-dasharray="{dash}"' if dash else ""
    p = " ".join(f"{x:.1f},{y:.1f}" for x, y in pts)
    return f'<polyline points="{p}" class="{cls}" fill="none"{sw}{d} stroke-linejoin="round" stroke-linecap="round"/>'


def rect(x, y, w, h, cls="box", rx=6, dash=None):
    d = f' stroke-dasharray="{dash}"' if dash else ""
    return f'<rect x="{x:.1f}" y="{y:.1f}" width="{w:.1f}" height="{h:.1f}" rx="{rx}" class="{cls}"{d}/>'


def circle(x, y, r, cls="box", dash=None):
    d = f' stroke-dasharray="{dash}"' if dash else ""
    return f'<circle cx="{x:.1f}" cy="{y:.1f}" r="{r:.1f}" class="{cls}"{d}/>'


def dot(x, y, r=3.2):
    return f'<circle cx="{x:.1f}" cy="{y:.1f}" r="{r}" class="fill-ink"/>'


def svg(w, h, body, label):
    return (f'<svg viewBox="0 0 {w} {h}" role="img" aria-label="{esc(label)}" '
            f'xmlns="http://www.w3.org/2000/svg">{body}</svg>')


def figure(svg_s, caption, wide=760, fid=""):
    i = f' id="{fid}"' if fid else ""
    return (f'<figure{i}><div class="scroll"><div class="art" style="min-width:{wide}px">{svg_s}</div></div>'
            f'<figcaption>{caption}</figcaption></figure>')


def bundle(x1, x2, y, kinds, gap=5, label_l=None, label_r=None):
    """Parallel wires from x1 to x2, centred on y, one per kind."""
    out = []
    n = len(kinds)
    for i, k in enumerate(kinds):
        yy = y + (i - (n - 1) / 2) * gap
        out.append(line(x1, yy, x2, yy, f"w w-{k}", 3))
    if label_l:
        out.append(text(x1 + 8, y - (n - 1) / 2 * gap - 7, label_l, "small"))
    if label_r:
        out.append(text(x2 - 8, y - (n - 1) / 2 * gap - 7, label_r, "small", "end"))
    return "".join(out)


def gnd_sym(x, y):
    """Ground symbol hanging from (x, y)."""
    return (line(x, y, x, y + 10) + line(x - 9, y + 10, x + 9, y + 10) + line(x - 6, y + 14, x + 6, y + 14)
            + line(x - 3, y + 18, x + 3, y + 18))


def v5_sym(x, y):
    """5 V flag rising from (x, y)."""
    return line(x, y, x, y - 10) + line(x - 9, y - 10, x + 9, y - 10) + text(x, y - 15, "5V", "small", "middle")


def resistor(x, y, horiz=True, label=None):
    if horiz:
        s = rect(x - 16, y - 6, 32, 12, "res", 2)
        if label:
            s += text(x, y - 11, label, "small", "middle")
    else:
        s = rect(x - 6, y - 16, 12, 32, "res", 2)
        if label:
            s += text(x + 11, y + 4, label, "small")
    return s


# ---------------------------------------------------------------------------------------
# positions from the CAD (mm, case coordinates: origin at the centre, front = -Y, up = +Z)
def pin_xy(n):
    gx, gy, gl, gw = P["pi_gpio"]
    cx, cy = E.PI_SD_EDGE_X - gx, E.PI_PORT_EDGE_Y - gy
    col = (n - 1) // 2
    x = cx + 9.5 * 2.54 - col * 2.54                  # pin 1 at the end away from the USB jacks
    y = cy + (1.27 if n % 2 else -1.27)              # odd row nearer the middle of the board
    return x, y


HEADER_Z = E.PCB_Z + 1.6 + E.WIRE["header"]
HUB = dict(x0=E.PERF[0] - P["perfboard"][0] / 2, y1=E.PERF[1] + P["perfboard"][1] / 2)


NC, NR = 20, 14                       # the 60 x 40 mm board's hole grid
ROWS = "ABCDEFGHIJKLMN"


def hole_mm(c, r):
    """Hole (column 0-19 from the left, row 0-13 from the back) -> mm from the board's
    left and back edges, component side up. The grid is centred on the board."""
    fw, fd = P["perfboard"]
    return (fw - (NC - 1) * 2.54) / 2 + 2.54 * c, (fd - (NR - 1) * 2.54) / 2 + 2.54 * r


def hub_hole(c, r):
    """Perfboard hole (column, row) -> case x, y."""
    x, y = hole_mm(c, r)
    return HUB["x0"] + x, HUB["y1"] - y


def avg(pts):
    return tuple(sum(p[i] for p in pts) / len(pts) for i in range(len(pts[0])))


def run_length(a, b, deck):
    """Lead length (cm) made from the 10 and 20 cm jumper kit: straight distance x 1.4 for
    routing, plus slack (10 cm for parts on the deck, so it can be lifted far enough to reach
    the plugs; 3 cm in the base), then the next size the kit makes: 20 cm (one jumper),
    30 cm (20 + a 10 cm extension) or 40 cm (20 + 20)."""
    d = sqrt(sum((p - q) ** 2 for p, q in zip(a, b)))
    need = (d * 1.4 + (100 if deck else 30)) / 10
    cm = next(k for k in (20, 30, 40) if k >= need)
    return cm, d, need


bw, bh = P["pn532"][0], P["pn532"][1]
RING_MEAN24 = (P["ring24"][0] + P["ring24"][1]) / 4
ENDS = {
    "disc": (avg([(*pin_xy(n), HEADER_Z) for n in (1, 3, 5, 6)]),
             (E.WELL["cx"] - bw / 2, E.WELL["cy"], sum(E.disc_reader_z()) / 2), True),
    "token": (avg([(*pin_xy(n), HEADER_Z) for n in (7, 17, 20, 29)]),
              (E.DISH["cx"], E.token_reader_y() + 4.1, E.token_reader_z()[0] + E.READER["pin_up"]), False),
    "hub": (avg([(*pin_xy(n), HEADER_Z) for n in (2, 14, 19)]),
            (*hub_hole(18, 7), E.PCB_Z + 1.6 + E.WIRE["header"]), False),
    "ring24": ((*hub_hole(6, 0), E.PCB_Z + 10), (E.DISH["cx"], E.DISH["cy"] - RING_MEAN24, E.ring24_z()[0]), True),
    "ring12": ((*hub_hole(10.5, 0), E.PCB_Z + 10), (E.DISH["cx"], E.DISH["cy"] - 29, E.Z_PLATE_BOT - 2), True),
    "pause": (avg([(*pin_xy(n), HEADER_Z) for n in (9, 11)]),
              (E.PAUSE["x"], E.PAUSE["y"], E.BRACKET_TOP - E.BRACKET_T - P["button_depth"]), True),
    "power": ((E.PI_SD_EDGE_X - 6, E.PI_PORT_EDGE_Y - 5, E.PCB_Z + 1.6),
              (E.POWER[0], E.D / 2 - E.WALLT - P["button_depth"], E.POWER[1]), False),
}
LEN = {k: run_length(a, b, deck) for k, (a, b, deck) in ENDS.items()}
LEN["chain"] = (10, 0, 10)


# ---------------------------------------------------------------------------------------
# 1. the whole system
def fig_overview():
    b = []
    # zones
    b.append(rect(290, 20, 790, 290, "zone", 14))
    b.append(text(306, 44, "IN THE DECK (white top): lifts off with it", "zone-t"))
    b.append(rect(290, 330, 790, 330, "zone", 14))
    b.append(text(306, 354, "IN THE BASE (black)", "zone-t"))
    # Pi
    b.append(rect(30, 40, 220, 600, "box pi", 10))
    b.append(text(140, 72, "Raspberry Pi 5", "title", "middle"))
    b.append(text(140, 92, "40-pin header + ports", "small", "middle"))
    groups = [(110, "pins 1 · 3 · 5 · 6", "I2C1"), (250, "pins 9 · 11", "GPIO17"),
              (410, "pins 7 · 17 · 20 · 29", "I2C2"), (515, "pins 2 · 14 · 19", "SPI0 MOSI"),
              (600, "J2 pads", "power button")]
    for y, a, s in groups:
        b.append(text(240, y - 4, a, "label", "end"))
        b.append(text(240, y + 13, s, "small muted", "end"))
    # disc reader (deck)
    b.append(rect(330, 70, 200, 80, "box dev"))
    b.append(text(430, 100, "Disc reader", "title", "middle"))
    b.append(text(430, 118, "PN532, under the record well", "small", "middle"))
    b.append(text(430, 134, "I2C · address 0x24", "small muted", "middle"))
    b.append(bundle(250, 330, 110, ["3v3", "gnd", "sda", "scl"]))
    b.append(text(290, 92, "4 wires", "small muted", "middle"))
    # pause button (deck)
    b.append(rect(330, 215, 200, 70, "box dev"))
    b.append(text(430, 245, "Pause button", "title", "middle"))
    b.append(text(430, 263, "12 mm, under the big cap", "small", "middle"))
    b.append(bundle(250, 330, 250, ["btn", "gnd"]))
    # LED rings (deck)
    b.append(rect(640, 70, 200, 90, "box dev"))
    b.append(text(740, 100, "24-LED time ring", "title", "middle"))
    b.append(text(740, 118, "WS2812B, halo under the deck", "small", "middle"))
    b.append(text(740, 134, "LEDs 0-23", "small muted", "middle"))
    b.append(rect(640, 215, 200, 80, "box dev"))
    b.append(text(740, 245, "12-LED player ring", "title", "middle"))
    b.append(text(740, 263, "under the token dish floor", "small", "middle"))
    b.append(text(740, 279, "LEDs 24-35", "small muted", "middle"))
    b.append(line(740, 160, 740, 215, "w w-dat", 3))
    b.append(text(750, 192, "DOUT → DIN", "small"))
    # token reader (base)
    b.append(rect(330, 370, 200, 80, "box dev"))
    b.append(text(430, 400, "Token reader", "title", "middle"))
    b.append(text(430, 418, "PN532, behind the token slot", "small", "middle"))
    b.append(text(430, 434, "I2C · address 0x24", "small muted", "middle"))
    b.append(bundle(250, 330, 410, ["3v3", "gnd", "sda", "scl"]))
    # hub board (base)
    b.append(rect(330, 475, 200, 85, "box dev"))
    b.append(text(430, 503, "Hub board", "title", "middle"))
    b.append(text(430, 521, "74AHCT125 + 1000 µF", "small", "middle"))
    b.append(text(430, 537, "3.3 V data → 5 V data", "small muted", "middle"))
    b.append(bundle(250, 330, 515, ["5v", "gnd", "dat"]))
    # hub -> rings
    for i, k in enumerate(["5v", "gnd", "dat"]):
        x = 560 + i * 6
        b.append(poly([(530, 490 + i * 6), (x, 490 + i * 6), (x, 105 + i * 6), (640, 105 + i * 6)], f"w w-{k}", 3))
    b.append(resistor(618, 117, True))
    b.append(text(600, 92, "330 Ω at the ring", "small", "end"))
    for i, k in enumerate(["5v", "gnd"]):
        x = 590 + i * 6
        b.append(poly([(530, 530 + i * 6), (x, 530 + i * 6), (x, 250 + i * 6), (640, 250 + i * 6)], f"w w-{k}", 3))
    b.append(text(575, 470, "J2", "small", "middle"))
    b.append(text(606, 470, "J3", "small", "middle"))
    # power button (base)
    b.append(rect(330, 580, 200, 60, "box dev"))
    b.append(text(430, 606, "Power button", "title", "middle"))
    b.append(text(430, 624, "12 mm, in the back wall", "small", "middle"))
    b.append(bundle(250, 330, 600, ["btn", "gnd"]))
    # front USB + controllers
    b.append(rect(860, 480, 190, 70, "box dev"))
    b.append(text(955, 508, "Front USB mount", "title", "middle"))
    b.append(text(955, 526, "2 × USB 3.0, own cables", "small", "middle"))
    b.append(poly([(250, 630), (270, 630), (270, 680), (955, 680), (955, 550)], "ink", 2.2))
    b.append(text(600, 698, "USB 3.0 (blue) × 2  →  the mount's 60 cm cables, coiled in front", "small", "middle"))
    b.append(rect(860, 360, 190, 60, "box ext", 8, "5 4"))
    b.append(text(955, 395, "Controllers", "title", "middle"))
    b.append(line(955, 480, 955, 420, "ink", 2.2, "5 4"))
    # TV + supply
    b.append(rect(30, 720, 160, 54, "box ext", 8, "5 4"))
    b.append(text(110, 752, "TV (HDMI in)", "title", "middle"))
    b.append(rect(210, 720, 200, 54, "box ext", 8, "5 4"))
    b.append(text(310, 745, "Official 27 W", "title", "middle"))
    b.append(text(310, 762, "USB-C supply", "small", "middle"))
    b.append(line(90, 640, 90, 720, "ink", 2.2))
    b.append(text(98, 664, "HDMI0 (next to USB-C)", "small"))
    b.append(text(98, 680, "picture, sound, CEC", "small muted"))
    b.append(poly([(230, 640), (230, 700), (310, 700), (310, 720)], "ink", 2.2))
    b.append(text(240, 690, "USB-C power", "small"))
    b.append(text(560, 740, "Both cables leave through the window in the rear wall.", "small muted"))
    return figure(svg(1080, 790, "".join(b),
                      "Block diagram: the Pi 5 connects to the disc reader, token reader, hub board, "
                      "pause and power buttons, front USB mount, TV and supply; the hub board feeds both LED rings."),
                  "<b>The whole system.</b> Every connection, with one line per wire in the colour code. "
                  "The deck carries the disc reader, the pause button and both LED rings, so their cables "
                  "unplug at the Pi or the hub board when the deck comes off. Pin-by-pin details follow.",
                  860, "overview")


# ---------------------------------------------------------------------------------------
# 2. the Pi's 40-pin header
def fig_header():
    b = []
    X0, dx, yt, yb = 230, 44, 260, 306
    W = 1200

    def px(n):
        return X0 + (19 - (n - 1) // 2) * dx

    # board outline and orientation
    b.append(rect(X0 - 50, yt - 34, 19 * dx + 100, (yb - yt) + 68, "board", 10))
    b.append(text(X0 - 60, yt + 28, "← USB / Ethernet end", "small muted", "end"))
    b.append(text(X0 + 19 * dx + 60, yt + 28, "SD card end →", "small muted"))
    b.append(line(X0 - 50, yb + 34, X0 + 19 * dx + 50, yb + 34, "ink", 3))
    b.append(text(X0 - 50, 505, "The thick line is the board edge that faces the front of the case.", "small muted"))
    for n in range(1, 41):
        x, y = px(n), (yt if n % 2 else yb)
        use = PIN_USE.get(n)
        if use:
            cls = f"pin f-{use[0]}"
        elif n in PIN_FREE:
            cls = "pin free"
        else:
            cls = "pin idle"
        if n == 1:
            b.append(f'<rect x="{x - 13:.1f}" y="{y - 13:.1f}" width="26" height="26" rx="3" class="{cls}"/>')
        else:
            b.append(circle(x, y, 13, cls))
        b.append(text(x, y + 4.5, n, "pin-n" + (" on-dark" if use and use[0] in ("gnd", "sda", "dat", "btn") else ""),
                      "middle"))
        name = PIN_NAMES[n]
        if use:
            lab, lc = f"{name} → {use[1]}", "label"
        elif n in PIN_FREE:
            lab, lc = f"{name} · SPI0: leave free", "label free-t"
        else:
            lab, lc = name, "small muted"
        if n % 2:
            b.append(text(x + 4, y - 22, lab, lc, rot=-60))
        else:
            b.append(text(x + 4, y + 26, lab, lc, rot=60))
    b.append(text(px(1) + 26, yt - 40, "pin 1: square pad", "small", rot=0))
    return figure(svg(W, 520, "".join(b),
                      "The Pi 5's 40-pin header seen from above, pin 1 at the SD-card end; 13 pins used, "
                      "4 claimed by SPI0 and left free."),
                  "<b>The Pi's 40-pin header, from above, as it sits in the case.</b> Pin 1 (square pad) is at "
                  "the end farthest from the USB ports; odd pins are the row nearer the middle of the board. "
                  "Coloured pins are used, in their wire colour. Pins 21, 23, 24 and 26 belong to SPI0 once "
                  "<code>dtparam=spi=on</code> is set: leave them empty. All other pins stay free.",
                  1000, "header")


# ---------------------------------------------------------------------------------------
# 3. the NFC readers
def reader_panel(x0, title, bus, dev, pins, pullups):
    b = []
    bx, by, bwp, bhp = x0 + 20, 80, 230, 220
    b.append(text(x0 + 20, 40, title, "title"))
    b.append(text(x0 + 20, 60, f"{bus} · {dev}", "small muted"))
    b.append(rect(bx, by, bwp, bhp, "pcb-red", 10))
    # antenna area
    b.append(rect(bx + 74, by + 60, 92, 140, "antenna", 6, "4 4"))
    b.append(text(bx + 120, by + 190, "antenna", "small on-dark", "middle"))
    # SPI header (unused) along the top
    for i in range(8):
        b.append(rect(bx + 40 + i * 18, by + 10, 10, 10, "pad", 2))
    b.append(text(bx + 112, by + 36, "8-pin SPI header: leave empty", "small on-dark", "middle"))
    # DIP switch
    b.append(rect(bx + 14, by + 60, 44, 70, "dip", 4))
    for i, on in enumerate((True, False)):
        sx = bx + 22 + i * 18
        b.append(rect(sx, by + 70, 10, 50, "dip-slot", 2))
        b.append(rect(sx, by + (72 if on else 98), 10, 20, "dip-lever", 2))
        b.append(text(sx + 5, by + 142, str(i + 1), "small on-dark", "middle"))
    b.append(text(bx + 36, by + 158, "1 ON · 2 OFF", "small on-dark", "middle", weight=600))
    b.append(text(bx + 36, by + 174, "= I2C", "small on-dark", "middle"))
    b.append(text(bx + 18, by + 54, "ON ↑", "small on-dark"))
    # 4-pin I2C header on the right edge
    names = ["GND", "VCC", "SDA", "SCL"]
    kinds = ["gnd", "3v3", "sda", "scl"]
    hx = bx + bwp - 18
    for i, (nm, k, pn) in enumerate(zip(names, kinds, pins)):
        y = by + 70 + i * 28
        b.append(rect(hx - 6, y - 6, 12, 12, "pad", 2))
        b.append(text(hx - 14, y + 4, nm, "small on-dark", "end"))
        b.append(line(hx + 6, y, x0 + 380, y, f"w w-{k}", 3))
        b.append(rect(x0 + 380, y - 11, 64, 22, f"pin-tag f-{k}", 4))
        b.append(text(x0 + 412, y + 4, f"pin {pn}", "pin-n" + (" on-dark" if k in ("gnd", "sda") else ""),
                      "middle"))
    b.append(text(x0 + 412, by + 50, "Pi header", "small", "middle"))
    if pullups:
        # optional 4.7k pull-ups from SDA / SCL to 3V3
        for i, yk in enumerate((2, 3)):
            y = by + 70 + yk * 28
            xr = x0 + 300 + i * 34
            b.append(dot(xr, y))
            b.append(line(xr, y, xr, by + 312, "ink", 1.6, "5 4"))
            b.append(resistor(xr, by + 290, False))
        b.append(line(x0 + 300, by + 312, x0 + 334, by + 312, "ink", 1.6, "5 4"))
        b.append(text(x0 + 345, by + 300, "4.7 kΩ to 3V3 (pin 17),", "small"))
        b.append(text(x0 + 345, by + 316, "only if i2cdetect -y 2 is empty", "small muted"))
    return "".join(b)


def fig_readers():
    b = reader_panel(10, "Disc reader (under the record well)", "I2C1", "/dev/i2c-1", (6, 1, 3, 5), False)
    b += reader_panel(560, "Token reader (behind the token slot)", "I2C2", "/dev/i2c-2", (20, 17, 7, 29), True)
    return figure(svg(1100, 420, b,
                      "Both PN532 readers set to I2C with DIP switch 1 on and 2 off; the disc reader wires to "
                      "Pi pins 6, 1, 3, 5 and the token reader to pins 20, 17, 7, 29."),
                  "<b>The two NFC readers.</b> Both boards are the red PN532 V3, set to I2C (switch 1 ON, "
                  "switch 2 OFF) and wired through their 4-pin header. Check the pin order printed on your board; "
                  "the usual order is GND, VCC, SDA, SCL. Both answer at address 0x24, which is why each needs its "
                  "own bus. The Pi has 1.8 kΩ pull-ups on I2C1 only. On I2C2 the reader board's own pull-ups "
                  "normally do the job; add the two dashed 4.7 kΩ resistors only if the token reader doesn't show up.",
                  900, "readers")


# ---------------------------------------------------------------------------------------
# 4. hub board circuit
def fig_hub_circuit():
    b = []
    cx0, cx1, y0, step = 430, 590, 110, 46
    b.append(rect(cx0, y0 - 24, cx1 - cx0, 7 * step + 4, "ic", 6))
    b.append(f'<path d="M {(cx0 + cx1) / 2 - 14:.1f} {y0 - 24:.1f} a 14 14 0 0 0 28 0" class="notch"/>')
    b.append(text((cx0 + cx1) / 2, y0 + 4.5 * step + 5, "74AHCT125", "title on-dark", "middle"))
    b.append(text((cx0 + cx1) / 2, y0 + 7 * step - 2, "DIP-14, in its socket", "small", "middle"))
    left = [(1, "1OE", "gnd"), (2, "1A", "in"), (3, "1Y", "out"), (4, "2OE", "5v"), (5, "2A", "gnd"),
            (6, "2Y", "nc"), (7, "GND", "gnd")]
    right = [(14, "VCC", "5v"), (13, "4OE", "5v"), (12, "4A", "gnd"), (11, "4Y", "nc"), (10, "3OE", "5v"),
             (9, "3A", "gnd"), (8, "3Y", "nc")]
    for side, pins in (("l", left), ("r", right)):
        for i, (n, nm, net) in enumerate(pins):
            y = y0 + i * step
            if side == "l":
                xs, xe = cx0, cx0 - 46
                b.append(text(cx0 + 10, y + 4, nm, "small on-dark"))
                b.append(text(cx0 - 6, y - 6, n, "pin-num", "end"))
            else:
                xs, xe = cx1, cx1 + 46
                b.append(text(cx1 - 10, y + 4, nm, "small on-dark", "end"))
                b.append(text(cx1 + 6, y - 6, n, "pin-num"))
            b.append(line(xs, y, xe, y, "ink", 2))
            if net == "gnd":
                b.append(gnd_sym(xe, y))
            elif net == "5v":
                b.append(v5_sym(xe, y))
            elif net == "nc":
                b.append(text(xe + (6 if side == "r" else -6), y + 4, "not connected" if side == "r" else "n/c", "small muted",
                              "start" if side == "r" else "end"))
    # J1 from the Pi
    jx = 80
    b.append(rect(jx - 30, 140, 60, 120, "conn", 6))
    b.append(text(jx, 128, "J1", "title", "middle"))
    b.append(text(jx, 280, "from the Pi", "small", "middle"))
    b.append(text(jx, 296, "Pi pins 14 · 19 · 2", "small muted", "middle"))
    j1 = [("GND", "gnd", 160), ("DATA", "dat", 200), ("5V", "5v", 240)]
    for nm, k, y in j1:
        b.append(rect(jx + 24, y - 6, 12, 12, f"pad f-{k}", 2))
        b.append(text(jx + 18, y + 4, nm, "small", "end"))
    b.append(poly([(jx + 36, 200), (300, 200), (300, y0 + step), (cx0 - 46, y0 + step)], "w w-dat", 3))
    b.append(line(jx + 36, 240, 150, 240, "w w-5v", 3) + v5_sym(150, 240))
    b.append(line(jx + 36, 160, 150, 160, "w w-gnd", 3) + gnd_sym(150, 160))
    b.append(text(310, y0 + step + 30, "GPIO10, 3.3 V data", "small"))
    # J2 to the 24-ring
    b.append(rect(jx - 30, 360, 60, 120, "conn", 6))
    b.append(text(jx, 348, "J2", "title", "middle"))
    b.append(text(jx, 500, "to the 24-LED ring", "small", "middle"))
    b.append(text(jx, 516, "330 Ω in line at the ring", "small muted", "middle"))
    j2 = [("5V", "5v", 380), ("GND", "gnd", 420), ("DATA", "dat", 460)]
    for nm, k, y in j2:
        b.append(rect(jx + 24, y - 6, 12, 12, f"pad f-{k}", 2))
        b.append(text(jx + 18, y + 4, nm, "small", "end"))
    b.append(poly([(cx0 - 46, y0 + 2 * step), (330, y0 + 2 * step), (330, 460), (jx + 36, 460)], "w w-dat", 3))
    b.append(text(322, 424, "5 V data out", "small", "end"))
    b.append(line(jx + 36, 380, 150, 380, "w w-5v", 3) + v5_sym(150, 380))
    b.append(line(jx + 36, 420, 150, 420, "w w-gnd", 3) + gnd_sym(150, 420))
    # J3 to the 12-ring, C1, C2 on the right
    rx = 860
    b.append(rect(rx - 30, 380, 60, 80, "conn", 6))
    b.append(text(rx, 368, "J3", "title", "middle"))
    b.append(text(rx, 480, "to the 12-LED ring", "small", "middle"))
    b.append(text(rx, 496, "power only", "small muted", "middle"))
    for nm, k, y in (("GND", "gnd", 400), ("5V", "5v", 440)):
        b.append(rect(rx - 36, y - 6, 12, 12, f"pad f-{k}", 2))
        b.append(text(rx - 18, y + 4, nm, "small"))
    b.append(line(rx - 36, 440, 760, 440, "w w-5v", 3) + v5_sym(760, 440))
    b.append(line(rx - 36, 400, 790, 400, "w w-gnd", 3) + gnd_sym(790, 400))
    # C1 0.1uF
    c1x = 760
    b.append(v5_sym(c1x, 150) + line(c1x, 150, c1x, 176, "ink", 2))
    b.append(line(c1x - 14, 176, c1x + 14, 176, "ink", 3) + line(c1x - 14, 184, c1x + 14, 184, "ink", 3))
    b.append(line(c1x, 184, c1x, 206, "ink", 2) + gnd_sym(c1x, 206))
    b.append(text(c1x + 22, 172, "C1  0.1 µF ceramic", "label"))
    b.append(text(c1x + 22, 190, "right at the chip:", "small"))
    b.append(text(c1x + 22, 206, "pin 14 to pin 7 (or pin 1)", "small"))
    # C2 1000uF
    c2x = 760
    b.append(v5_sym(c2x, 270) + line(c2x, 270, c2x, 296, "ink", 2))
    b.append(line(c2x - 14, 296, c2x + 14, 296, "ink", 3))
    b.append(f'<path d="M {c2x - 14} 310 Q {c2x} 300 {c2x + 14} 310" class="ink" fill="none" stroke-width="3"/>')
    b.append(text(c2x - 22, 296, "+", "label", "end"))
    b.append(line(c2x, 306, c2x, 326, "ink", 2) + gnd_sym(c2x, 326))
    b.append(text(c2x + 22, 292, "C2  1000 µF electrolytic", "label"))
    b.append(text(c2x + 22, 310, "stripe (−) to GND", "small"))
    b.append(text(c2x + 22, 326, "where the ring power leaves", "small"))
    return figure(svg(1000, 540, "".join(b),
                      "Hub board circuit: J1 from the Pi feeds the 74AHCT125's 1A input; 1Y drives J2 to the "
                      "24-LED ring; every other pin is tied to 5 V or GND or left open; C1 and C2 decouple 5 V."),
                  "<b>Hub board circuit.</b> The 74AHCT125 is drawn in its real pin order (pins 1-7 down the "
                  "left, 14-8 down the right, notch at the top). Only the first of its four buffers is used: "
                  "1A takes the Pi's 3.3 V LED data and 1Y sends it out at 5 V. The three unused buffers have "
                  "their inputs (2A, 3A, 4A) tied to GND and their enables (2OE, 3OE, 4OE) tied to 5 V, which "
                  "switches them off; their outputs stay unconnected. Every <b>5V</b> flag is one net, and so is "
                  "every ground symbol.",
                  900, "hub-circuit")


# ---------------------------------------------------------------------------------------
# 5. hub board: the build
# MECCANIXITY 60 x 40 mm board: 20 x 14 holes, 2.54 mm apart, every hole its own pad,
# plated on both sides. Holes are named row letter + column number: "F-13".
# (c, r): column 0-19 from the left, row 0-13 from the back, seen from the component side.
U1_PINS = {1: (12, 5), 2: (11, 5), 3: (10, 5), 4: (9, 5), 5: (8, 5), 6: (7, 5), 7: (6, 5),
           8: (6, 8), 9: (7, 8), 10: (8, 8), 11: (9, 8), 12: (10, 8), 13: (11, 8), 14: (12, 8)}
U1_NAME = {1: "1OE", 2: "1A", 3: "1Y", 4: "2OE", 5: "2A", 6: "2Y", 7: "GND", 8: "3Y", 9: "3A", 10: "3OE",
           11: "4Y", 12: "4A", 13: "4OE", 14: "VCC"}
U1_NET = {1: "gnd", 2: "din", 3: "dout", 4: "5v", 5: "gnd", 6: None, 7: "gnd", 8: None, 9: "gnd",
          10: "5v", 11: None, 12: "gnd", 13: "5v", 14: "5v"}
HDR = {   # connector: [(pin label, hole, net)]
    "J1": [("GND", (18, 6), "gnd"), ("DATA", (18, 7), "din"), ("5V", (18, 8), "5v")],
    "J2": [("5V", (5, 0), "5v"), ("GND", (6, 0), "gnd"), ("DATA", (7, 0), "dout")],
    "J3": [("GND", (10, 0), "gnd"), ("5V", (11, 0), "5v")],
}
HDR_FOR = {"J1": "from the Pi (cable 3)", "J2": "to the 24-LED ring (cable 4)", "J3": "to the 12-LED ring (cable 5)"}
CAPS = {"C1": [("leg", (13, 5), "gnd"), ("leg", (13, 8), "5v")],
        "C2": [("−", (17, 2), "gnd"), ("+", (19, 2), "5v")]}
NET_WIRE = {"gnd": "gnd", "5v": "5v", "din": "dat", "dout": "dat"}
NET_NAME = {"gnd": "GND", "5v": "5V", "din": "DATA in (3.3 V, from the Pi)", "dout": "DATA out (5 V, to the rings)"}

# Solder side. Bare = tinned wire laid on the pads, soldered at every pad it crosses.
# Insulated = a link that crosses something: soldered at its two ends only.
# (id, net, route through hole centres, what it joins, where its tag sits)
BARE = [
    ("B1", "gnd", [(6, 2), (17, 2)], "GND rail along row C, ending at C2's − leg", (14.5, 2)),
    ("B2", "5v", [(2, 11), (19, 11)], "5V rail along row L", (15.5, 11)),
    ("B3", "5v", [(19, 1), (19, 11)], "5V bus up column 20, through C2's + leg", (19, 4.5)),
    ("B4", "gnd", [(6, 0), (6, 5)], "J2 GND → GND rail → U1 pin 7", (6, 3.5)),
    ("B5", "gnd", [(10, 0), (10, 2)], "J3 GND → GND rail", (10, 1.5)),
    ("B6", "gnd", [(13, 5), (12, 5), (12, 2)], "C1 → U1 pin 1 (1OE) → GND rail", (12, 3.5)),
    ("B7", "gnd", [(8, 5), (8, 2)], "U1 pin 5 (2A) → GND rail", (8, 2.5)),
    ("B8", "5v", [(8, 8), (8, 11)], "U1 pin 10 (3OE) → 5V rail", (8, 9.5)),
    ("B9", "5v", [(11, 8), (11, 11)], "U1 pin 13 (4OE) → 5V rail", (11, 9.5)),
    ("B10", "5v", [(13, 8), (12, 8), (12, 11)], "C1 → U1 pin 14 (VCC) → 5V rail", (12.5, 10)),
    ("B11", "5v", [(18, 8), (19, 8)], "J1 5V → 5V bus", (18.5, 8)),
]
INSUL = [
    ("I1", "din", [(18, 7), (14, 7), (14, 4), (11, 4), (11, 5)], "J1 DATA → U1 pin 2 (1A)", (16, 7)),
    ("I2", "dout", [(10, 5), (10, 4), (7, 4), (7, 0)], "U1 pin 3 (1Y) → J2 DATA", (8.5, 4)),
    ("I3", "5v", [(9, 5), (9, 7), (8, 7), (8, 8)], "U1 pin 4 (2OE) → pin 10 (5V)", (9, 6)),
    ("I4", "5v", [(11, 0), (11, 1), (19, 1)], "J3 5V → top of the 5V bus", (15, 1)),
    ("I5", "5v", [(5, 0), (5, 1), (2, 1), (2, 11)], "J2 5V → end of the 5V rail", (2, 6)),
    ("I6", "gnd", [(7, 8), (7, 6), (6, 6), (6, 5)], "U1 pin 9 (3A) → pin 7 (GND)", (7, 7)),
    ("I7", "gnd", [(10, 8), (10, 7), (12, 7), (12, 5)], "U1 pin 12 (4A) → pin 1 (GND)", (11, 7)),
    ("I8", "gnd", [(18, 6), (16, 6), (16, 2)], "J1 GND → GND rail", (16, 4)),
]


def hname(c, r):
    return f"{ROWS[r]}-{c + 1}"


def _seg_holes(a, b):
    (c1, r1), (c2, r2) = a, b
    assert c1 == c2 or r1 == r2, f"diagonal run {a} {b}"
    n = max(abs(c2 - c1), abs(r2 - r1))
    dc, dr = (c2 > c1) - (c2 < c1), (r2 > r1) - (r2 < r1)
    return [(c1 + i * dc, r1 + i * dr) for i in range(n + 1)]


def path_holes(path):
    out = []
    for a, b in zip(path, path[1:]):
        for h in _seg_holes(a, b):
            if not out or out[-1] != h:
                out.append(h)
    return out


def path_mm(path):
    return sum((abs(b[0] - a[0]) + abs(b[1] - a[1])) * 2.54 for a, b in zip(path, path[1:]))


def route(path):
    return " → ".join(hname(*h) for h in path)


def legs():
    """Every part leg on the board: hole -> (part, pin label, net)."""
    out = {}

    def add(h, part, lab, net):
        assert h not in out, f"two legs in {hname(*h)}"
        assert 0 <= h[0] < NC and 0 <= h[1] < NR
        out[h] = (part, lab, net)
    for n, h in U1_PINS.items():
        add(h, "U1", f"pin {n} ({U1_NAME[n]})", U1_NET[n])
    for j, pins in HDR.items():
        for lab, h, net in pins:
            add(h, j, lab, net)
    for cn, pins in CAPS.items():
        for lab, h, net in pins:
            add(h, cn, lab, net)
    return out


def verify_hub():
    """Check the layout is the circuit: every net in one piece, no two nets touching, nothing
    on a corner peg, C2's can clear of the headers. Returns {net: [(hole, part, pin)]}."""
    L = legs()
    parent = {}

    def find(h):
        parent.setdefault(h, h)
        while parent[h] != h:
            parent[h] = parent[parent[h]]
            h = parent[h]
        return h

    def union(a, b):
        parent[find(a)] = find(b)
    on_pad = set(L)
    for wid, net, path, _, _ in BARE:
        hs = path_holes(path)
        for a, b in zip(hs, hs[1:]):
            union(a, b)
        on_pad.update(hs)
    for wid, net, path, _, _ in INSUL:
        for h in (path[0], path[-1]):
            assert h in on_pad, f"{wid} ends at {hname(*h)}, where there's nothing to solder it to"
        union(path[0], path[-1])
        for a, b in zip(path, path[1:]):
            _seg_holes(a, b)
    comps = {}
    for h, (part, lab, net) in L.items():
        comps.setdefault(find(h), []).append((h, part, lab, net))
    nets = {}
    for members in comps.values():
        ns = {m[3] for m in members}
        if None in ns:
            assert len(members) == 1, f"an unused pin is joined to {members}"
            continue
        assert len(ns) == 1, f"short between {ns}: {[hname(*m[0]) for m in members]}"
        net = ns.pop()
        assert net not in nets, f"{net} is in two pieces"
        nets[net] = [(m[0], m[1], m[2]) for m in members]
    for wid, net, path, _, _ in BARE + INSUL:
        got = {m[3] for m in comps.get(find(path[0]), [])}
        assert got == {net}, f"{wid} is drawn as {net} but joins {got}"
    assert {k: len(v) for k, v in nets.items()} == {"gnd": 10, "5v": 9, "din": 2, "dout": 2}, nets
    # corner screws: the 6 mm posts under the board, and 4 mm M2 heads on top of it
    fw, fd = P["perfboard"]
    px_, py_ = P["perf_pegs"]
    pegs = [(fw / 2 + sx * px_ / 2, fd / 2 + sy * py_ / 2) for sx in (-1, 1) for sy in (-1, 1)]
    used = set(L)
    for _, _, path, _, _ in BARE + INSUL:
        used.update(path_holes(path))
    for h in used:
        x, y = hole_mm(*h)
        for qx, qy in pegs:
            assert sqrt((x - qx) ** 2 + (y - qy) ** 2) > E.HUB_SCREW["post_r"] + 0.8, f"{hname(*h)} is on a corner post"
    # C2's 10 mm can: inside the board, clear of every header housing (2.5 mm square)
    cx, cy = avg([hole_mm(*h) for _, h, _ in CAPS["C2"]])
    r = P["cap"][0] / 2
    assert r < cx < fw - r and r < cy < fd - r, "C2 hangs over the edge"
    for pins in HDR.values():
        for _, h, _ in pins:
            x, y = hole_mm(*h)
            assert sqrt((x - cx) ** 2 + (y - cy) ** 2) > r + 1.8, f"C2 hits the header at {hname(*h)}"
    assert min(sqrt((qx - cx) ** 2 + (qy - cy) ** 2) for qx, qy in pegs) > r + 2.0 + 0.5, "a screw head hits C2"
    # the CAD's keep-out puts the can 8 mm in from the right and back edges
    assert abs((fw - cx) - 8) < 1.0 and abs(cy - 8) < 1.0, (fw - cx, cy)
    return nets


HUB_NETS = verify_hub()
S_HUB = 13.0


def board_svg(side, show=(), hi=(), aria=""):
    """The hub board to scale. side: 'top' (component side) or 'bottom' (solder side, mirrored).
    show: layers to draw; hi: what's new in this step, ringed in the accent colour."""
    fw, fd = P["perfboard"]
    OX, OY = 84, 104
    W, H = int(OX * 2 + fw * S_HUB), int(OY + fd * S_HUB + 66)
    top = side == "top"

    def X(mm):
        return OX + (mm if top else fw - mm) * S_HUB

    def Y(mm):
        return OY + mm * S_HUB

    def HP(c, r):
        x, y = hole_mm(c, r)
        return X(x), Y(y)
    out = "cplus" if top else "cminus"     # which way +column points on the page
    b = []
    b.append(text(W / 2, 24, "COMPONENT SIDE: parts on top" if top else "SOLDER SIDE: the board turned over",
                  "title", "middle"))
    b.append(text(W / 2, 43, "looking down on it as it sits in the case" if top else
                  "turned over sideways like a page: row A still at the back, column 20 now on the LEFT",
                  "small muted", "middle"))
    b.append(text(W / 2, 68, "↑ BACK edge: the LED-ring cables leave here", "small", "middle", weight=600))
    b.append(text(W / 2, H - 12, "FRONT edge", "small muted", "middle"))
    if top:
        b.append(text(W - 20, OY + fd * S_HUB / 2, "Pi side: J1 →", "small", "middle", rot=90, weight=600))
    else:
        b.append(text(20, OY + fd * S_HUB / 2, "← Pi side: J1", "small", "middle", rot=-90, weight=600))
    b.append(rect(OX, OY, fw * S_HUB, fd * S_HUB, "perf", 6))
    for c in range(NC):
        x = HP(c, 0)[0]
        b.append(text(x, OY - 10, c + 1, "grid-n", "middle"))
        b.append(text(x, OY + fd * S_HUB + 19, c + 1, "grid-n", "middle"))
    for r in range(NR):
        y = HP(0, r)[1]
        b.append(text(OX - 11, y + 4, ROWS[r], "grid-n", "end"))
        b.append(text(OX + fw * S_HUB + 11, y + 4, ROWS[r], "grid-n"))
    for c in range(NC):
        for r in range(NR):
            x, y = HP(c, r)
            b.append(f'<circle cx="{x:.1f}" cy="{y:.1f}" r="4.7" class="cu"/><circle cx="{x:.1f}" cy="{y:.1f}" r="1.7" class="drill"/>')
    px_, py_ = P["perf_pegs"]
    for sx in (-1, 1):
        for sy in (-1, 1):
            b.append(circle(X(fw / 2 + sx * px_ / 2), Y(fd / 2 + sy * py_ / 2), 1.4 * S_HUB, "peghole"))

    def halo_pts(pts, w=15):
        return poly(pts, "halo", w)

    def halo_box(x1, y1, x2, y2):
        return (f'<rect x="{min(x1, x2) - 7:.1f}" y="{min(y1, y2) - 7:.1f}" width="{abs(x2 - x1) + 14:.1f}" '
                f'height="{abs(y2 - y1) + 14:.1f}" rx="8" class="halo-box"/>')

    def tag(wid, net, at, insulated):
        x, y = HP(*at)
        return (f'<rect x="{x - 14:.1f}" y="{y - 8.5:.1f}" width="28" height="17" rx="4" '
                f'class="tag{" tag-i" if insulated else ""} s-{NET_WIRE[net]}"/>' + text(x, y + 4, wid, "tag-t", "middle"))

    if "mark" in show:
        b.append(text(W / 2, Y(1.75) + 5, "BACK", "pen", "middle"))
        x, y = X(fw - 2.9), Y(fd / 2)
        b.append(text(x, y, "PI", "pen", "middle", rot=90))
        x, y = HP(*U1_PINS[1])
        b.append(circle(x, y, 10, "pen-ring"))
        b.append(text(x + 14, y - 12, "pin 1 goes in F-13", "small pen-t halo-t"))
    # ---- component side parts
    xs = [HP(*h)[0] for h in U1_PINS.values()]
    ys = [HP(*h)[1] for h in U1_PINS.values()]
    sx1, sx2, sy1, sy2 = min(xs) - 19, max(xs) + 19, min(ys) - 15, max(ys) + 15
    notch_x = HP(12, 0)[0]
    notch_right = notch_x > HP(6, 0)[0]
    xe = sx2 if notch_right else sx1
    yc = (sy1 + sy2) / 2
    if top and "U1" in show:
        if "U1" in hi:
            b.append(halo_box(sx1, sy1, sx2, sy2))
        b.append(f'<rect x="{sx1:.1f}" y="{sy1:.1f}" width="{sx2 - sx1:.1f}" height="{sy2 - sy1:.1f}" rx="3" class="socket"/>')
        if "chip" in show:
            if "chip" in hi:
                b.append(halo_box(sx1 + 3, sy1 + 9, sx2 - 3, sy2 - 9))
            b.append(f'<rect x="{sx1 + 3:.1f}" y="{sy1 + 9:.1f}" width="{sx2 - sx1 - 6:.1f}" height="{sy2 - sy1 - 18:.1f}" rx="3" class="ic"/>')
            b.append(text((sx1 + sx2) / 2 - 8, yc + 4, "74AHCT125", "small on-dark", "middle", weight=600))
            b.append(circle(HP(12, 5)[0] - 8, HP(12, 5)[1] + 15, 3, "dimple"))
        b.append(f'<path d="M {xe:.1f} {yc - 9:.1f} A 9 9 0 0 {0 if notch_right else 1} {xe:.1f} {yc + 9:.1f}" class="notch-l"/>')
        for n, h in U1_PINS.items():
            x, y = HP(*h)
            b.append(rect(x - 6, y - 6, 12, 12, "u-pin", 2))
            b.append(text(x, y + (-20 if h[1] == 5 else 28), n, "pnum", "middle"))
        if "chip" not in show:
            b.append(text((sx1 + sx2) / 2, yc - 4, "U1 socket", "small", "middle", weight=600))
            b.append(text((sx1 + sx2) / 2, yc + 12, "notch this end →" if notch_right else "← notch this end", "tiny", "middle"))
    if "J" in show:
        for j, pins in HDR.items():
            hx = [HP(*h)[0] for _, h, _ in pins]
            hy = [HP(*h)[1] for _, h, _ in pins]
            if j in hi or "J" in hi:
                b.append(halo_box(min(hx) - 15, min(hy) - 15, max(hx) + 15, max(hy) + 15))
            vertical = pins[0][1][0] == pins[-1][1][0]
            for lab, h, net in pins:
                x, y = HP(*h)
                if top:
                    b.append(rect(x - 16, y - 16, 32, 32, "hdr", 2) + rect(x - 3.5, y - 3.5, 7, 7, "hdr-pin", 1))
                if vertical:
                    lx = HP(17.35, 0)[0] if top else HP(19.65, 0)[0]
                    anc = "end" if (lx < x) else "start"
                    b.append(text(lx, y + 4, lab, f"small halo-t lab-{NET_WIRE[net]}", anc, weight=600))
                else:
                    b.append(text(x, Y(0) + 13 if not top else y + 30, lab, f"tiny halo-t lab-{NET_WIRE[net]}", "middle", weight=600))
            if vertical:
                x, y = HP(pins[-1][1][0], pins[-1][1][1] + 1.15)
                b.append(text(x, y + 4, j, "label halo-t", "middle"))
            else:
                x0_ = min(hx) - 22 if top else max(hx) + 22
                b.append(text(x0_, hy[0] + 5, j, "label halo-t", "end" if top else "start"))
    if "C" in show:
        # C1
        (a, ha, _), (_, hb_, _) = CAPS["C1"]
        xa, ya = HP(*ha)
        xb, yb = HP(*hb_)
        if "C" in hi:
            b.append(halo_box(xa - 12, ya - 8, xb + 12, yb + 8))
        if top:
            b.append(line(xa, ya, xa, ya + 16, "leg-l", 2) + line(xb, yb, xb, yb - 16, "leg-l", 2))
            b.append(f'<ellipse cx="{xa:.1f}" cy="{(ya + yb) / 2:.1f}" rx="10" ry="{(yb - ya) / 2 - 14:.1f}" class="cer"/>')
        if top:
            lx = HP(13.62, 0)[0]
            b.append(text(lx, (ya + yb) / 2 - 2, "C1", "label halo-t"))
            b.append(text(lx, (ya + yb) / 2 + 13, "0.1 µF", "small halo-t"))
        else:
            for hh, dy in ((ha, -15), (hb_, 23)):
                x, y = HP(*hh)
                b.append(text(x, y + dy, "C1", "tiny halo-t", "middle", weight=600))
        # C2
        (_, hm, _), (_, hp_, _) = CAPS["C2"]
        cxp, cyp = avg([HP(*hm), HP(*hp_)])
        R = P["cap"][0] / 2 * S_HUB
        if "C" in hi:
            b.append(circle(cxp, cyp, R + 7, "halo-box"))
        if top:
            b.append(circle(cxp, cyp, R, "elec-top"))
            xm = HP(*hm)[0]
            sgn = -1 if xm < cxp else 1
            a1, a2 = (150, 210) if sgn < 0 else (-30, 30)
            p1 = (cxp + R * cos(radians(a1)), cyp + R * sin(radians(a1)))
            p2 = (cxp + R * cos(radians(a2)), cyp + R * sin(radians(a2)))
            b.append(f'<path d="M {p1[0]:.1f} {p1[1]:.1f} A {R:.1f} {R:.1f} 0 0 1 {p2[0]:.1f} {p2[1]:.1f}" class="stripe" fill="none"/>')
            b.append(text(cxp, cyp - 32, "C2", "label", "middle"))
            b.append(text(cxp, cyp + 26, "1000 µF", "small", "middle", weight=600))
            b.append(text(cxp, cyp + 42, "stripe = − leg", "tiny", "middle"))
        else:
            b.append(circle(cxp, cyp, R, "ghost"))
            b.append(text(cxp, cyp + R - 8, "C2 (on the other side)", "tiny muted", "middle"))
        for lab, h, _ in CAPS["C2"]:
            x, y = HP(*h)
            b.append(f'<circle cx="{x:.1f}" cy="{y:.1f}" r="5" class="leg"/>')
            b.append(text(x, y - 11, lab, "label", "middle"))
    # ---- solder side: ghost socket, pin numbers, joints, wires
    if not top and "U1" in show:
        b.append(f'<rect x="{sx1:.1f}" y="{sy1:.1f}" width="{sx2 - sx1:.1f}" height="{sy2 - sy1:.1f}" rx="3" class="ghost"/>')
        x, y = HP(5.3, 6.5)
        b.append(text(x, y + 4, "U1", "label halo-t", "middle"))
        for n, h in U1_PINS.items():
            x, y = HP(*h)
            b.append(text(x + (9 if notch_right else -9), y + (-9 if h[1] == 5 else 17), n, "pnum", "middle"))
    if "joints" in show:
        for h in legs():
            x, y = HP(*h)
            if "joints" in hi:
                b.append(circle(x, y, 9, "halo-dot"))
            b.append(circle(x, y, 5.6, "joint"))
    if "bare" in show:
        for wid, net, path, _, at in BARE:
            pts = [HP(*h) for h in path]
            if "bare" in hi or wid in hi:
                b.append(halo_pts(pts))
            b.append(poly(pts, "bare", 5.2))
            b.append(poly(pts, f"w w-{NET_WIRE[net]}", 1.6))
            for h in path_holes(path):
                x, y = HP(*h)
                b.append(circle(x, y, 4.4, "joint-s"))
    if "insul" in show:
        for wid, net, path, _, at in INSUL:
            pts = [HP(*h) for h in path]
            if "insul" in hi or wid in hi:
                b.append(halo_pts(pts))
            b.append(poly(pts, "ins-o", 7.6))
            b.append(poly(pts, f"w w-{NET_WIRE[net]}", 4.6))
            for h in (path[0], path[-1]):
                x, y = HP(*h)
                b.append(circle(x, y, 5.0, "joint"))
    if "bare" in show:
        for wid, net, path, _, at in BARE:
            b.append(tag(wid, net, at, False))
    if "insul" in show:
        for wid, net, path, _, at in INSUL:
            b.append(tag(wid, net, at, True))
    return svg(W, H, "".join(b), aria)


def hub_step(n, title, side, show, hi, body, aria):
    return (f'<section class="step" id="hub-step-{n}"><h3><span class="step-n">{n}</span>{esc(title)}</h3>'
            + figure(board_svg(side, show, hi, aria), f"<b>Step {n}.</b> {esc(aria)}", 780)
            + f'<div class="step-body">{body}</div></section>')


def hub_parts_table():
    rows = []
    rows.append(("U1", "DIP-14 socket (the 74AHCT125 goes in last, step 9)",
                 "rows F and I, columns 7-13: " + ", ".join(f"pin {n} {hname(*h)}" for n, h in U1_PINS.items()),
                 "notch toward column 20 (the Pi side); pin 1 = F-13"))
    for j, pins in HDR.items():
        rows.append((j, f"{len(pins)}-pin male header, {HDR_FOR[j]}",
                     ", ".join(f"{lab} {hname(*h)}" for lab, h, _ in pins),
                     "short ends through the board, long pins pointing up"))
    rows.append(("C1", "0.1 µF ceramic (marked 104)", "F-14 and I-14", "no polarity; bend the legs to span 3 holes"))
    rows.append(("C2", "1000 µF electrolytic, 10 × 17 mm, 10 V or more",
                 "− (striped side, short leg) C-18 · + (long leg) C-20", "polarised: stripe toward column 18. Stands upright"))
    body = "".join(f"<tr><td class='mono'>{esc(a)}</td><td>{esc(b_)}</td><td class='mono'>{esc(c)}</td><td>{esc(d)}</td></tr>"
                   for a, b_, c, d in rows)
    return ("<div class='scroll'><table class='wide'><thead><tr><th>Part</th><th>What</th><th>Holes</th><th>Which way</th></tr>"
            f"</thead><tbody>{body}</tbody></table></div>")


def hub_wire_table(items, insulated):
    rows = []
    for wid, net, path, note, _ in items:
        k = NET_WIRE[net]
        mm = path_mm(path)
        cut = ceil((mm + (8 if insulated else 4)) / 5) * 5
        pads = len(path_holes(path))
        how = (f"strip 3 mm each end; solder at {hname(*path[0])} and {hname(*path[-1])} only"
               if insulated else f"solder at all {pads} pads it lies on")
        rows.append(f"<tr><td class='mono'><b>{wid}</b></td><td><span class='chip c-{k}'></span>{esc(NET_NAME[net])}</td>"
                    f"<td class='mono'>{esc(route(path))}</td><td class='mono num'>{cut} mm</td><td>{esc(note)}</td><td>{esc(how)}</td></tr>")
    return ("<div class='scroll'><table class='wide'><thead><tr><th>Wire</th><th>Net</th><th>Route (hole → hole)</th>"
            "<th>Cut</th><th>Joins</th><th>Solder</th></tr></thead><tbody>" + "".join(rows) + "</tbody></table></div>")


def hub_beep_table():
    rows = []
    for net in ("gnd", "5v", "din", "dout"):
        members = sorted(HUB_NETS[net], key=lambda m: (m[1], m[0][1], m[0][0]))
        lst = "; ".join(f"{hname(*h)} ({part} {lab})" for h, part, lab in members)
        rows.append(f"<tr><td><span class='chip c-{NET_WIRE[net]}'></span>{esc(NET_NAME[net])}</td><td>{esc(lst)}</td></tr>")
    nc = "; ".join(f"{hname(*h)} (pin {n} {U1_NAME[n]})" for n, h in U1_PINS.items() if U1_NET[n] is None)
    rows.append(f"<tr><td>Not connected</td><td>{esc(nc)}: these beep to nothing at all</td></tr>")
    return ("<div class='scroll'><table class='wide'><thead><tr><th>Net</th><th>Every one of these holes beeps to every "
            "other one in its row (and to nothing in another row)</th></tr></thead><tbody>" + "".join(rows) + "</tbody></table></div>")


def fig_hub_side():
    """Front view of the hub board on its posts, to scale: how tall everything stands."""
    s = 9.0
    fw, fd = P["perfboard"]
    ox, base = 330, 470
    floor_z, pcb_z = E.FLOOR, E.PCB_Z

    def X(mm):
        return ox + mm * s

    def Z(z):
        return base - (z - floor_z) * s
    b = []
    b.append(line(X(-12), Z(floor_z), X(fw + 12), Z(floor_z), "ink", 3))
    b.append(text(X(-12), Z(floor_z) + 20, "case floor", "small muted"))
    px_ = P["perf_pegs"][0]
    for sx in (-1, 1):
        x = fw / 2 + sx * px_ / 2
        b.append(rect(X(x - 3.0), Z(pcb_z), 6.0 * s, (pcb_z - floor_z) * s, "standoff", 1))
        b.append(rect(X(x - 1.9), Z(pcb_z + 1.6 + 1.6), 3.8 * s, 1.6 * s, "hdr-pin", 2))
    b.append(rect(X(0), Z(pcb_z + 1.6), fw * s, 1.6 * s, "perf", 1))
    # under the board: joints and flat wires
    for c in range(2, 20, 3):
        x = hole_mm(c, 0)[0]
        b.append(f'<ellipse cx="{X(x):.1f}" cy="{Z(pcb_z) + 4:.1f}" rx="7" ry="4" class="joint"/>')
    b.append(rect(X(hole_mm(2, 0)[0]), Z(pcb_z) + 5, (hole_mm(19, 0)[0] - hole_mm(2, 0)[0]) * s, 6, "ins-flat", 3))
    # parts, front to back doesn't matter for heights
    def part(x0, x1, h, cls, label, ly=None, anchor="middle"):
        out = rect(X(x0), Z(pcb_z + 1.6 + h), (x1 - x0) * s, h * s, cls, 2)
        out += text(X((x0 + x1) / 2) if anchor == "middle" else X(x1) + 8, ly if ly else Z(pcb_z + 1.6 + h) - 8, label, "small", anchor)
        return out
    u0, u1 = hole_mm(6, 0)[0] - 1.6, hole_mm(12, 0)[0] + 1.6
    b.append(part(u0, u1, 4.2, "socket-s", ""))
    b.append(rect(X(u0 + 0.6), Z(pcb_z + 1.6 + 4.2 + 3.4), (u1 - u0 - 1.2) * s, 3.4 * s, "ic", 2))
    b.append(line(X(30), Z(pcb_z + 1.6 + 7.6), X(28.5), Z(pcb_z + 1.6 + 12), "ink", 1.2))
    b.append(text(X(25.5), Z(pcb_z + 1.6 + 12) - 4, "socket + chip ≈ 8 mm", "small"))
    b.append(text(X(hole_mm(13, 0)[0]), Z(pcb_z + 1.6 + 6.5) - 6, "C1", "small", "middle"))
    c1x = hole_mm(13, 0)[0]
    b.append(f'<ellipse cx="{X(c1x):.1f}" cy="{Z(pcb_z + 1.6 + 4):.1f}" rx="{2.5 * s:.1f}" ry="{2.2 * s:.1f}" class="cer"/>')
    b.append(line(X(c1x - 1), Z(pcb_z + 1.6 + 2), X(c1x - 1.2), Z(pcb_z + 1.6), "leg-l", 2))
    b.append(line(X(c1x + 1), Z(pcb_z + 1.6 + 2), X(c1x + 1.2), Z(pcb_z + 1.6), "leg-l", 2))
    cx = avg([hole_mm(*h) for _, h, _ in CAPS["C2"]])[0]
    ch = P["cap"][1]
    b.append(rect(X(cx - 5), Z(pcb_z + 1.6 + 1 + ch), 10 * s, ch * s, "elec-side", 4))
    b.append(rect(X(cx - 5), Z(pcb_z + 1.6 + 1 + ch), 2.6 * s, ch * s, "stripe-side", 2))
    b.append(text(X(cx), Z(pcb_z + 1.6 + 1 + ch) - 8, f"C2 can: {ch:.0f} mm tall", "small", "middle"))
    # headers + Dupont plugs + bend
    hdr_h, dup, bend = E.WIRE["header"], E.WIRE["dupont"], E.WIRE["bend"]
    for c in (5, 6, 7):
        x = hole_mm(c, 0)[0]
        b.append(rect(X(x - 1.27), Z(pcb_z + 1.6 + 2.5), 2.54 * s, 2.5 * s, "hdr", 1))
        b.append(rect(X(x - 0.32), Z(pcb_z + 1.6 + hdr_h), 0.64 * s, hdr_h * s, "hdr-pin", 0))
        b.append(rect(X(x - 1.27), Z(pcb_z + 1.6 + hdr_h + dup - 6), 2.54 * s, dup * s, "dup", 1))
    k = ["5v", "gnd", "dat"]
    for i, c in enumerate((5, 6, 7)):
        x = hole_mm(c, 0)[0]
        z0 = pcb_z + 1.6 + hdr_h + dup - 6
        b.append(poly([(X(x), Z(z0)), (X(x), Z(z0 + bend * 0.6)), (X(x - 6 - i), Z(z0 + bend * 1.6))], f"w w-{k[i]}", 3))
    xh = X(hole_mm(5, 0)[0] - 1.27) - 10
    for zz, lab in ((pcb_z + 1.6 + 1.25, "header plastic 2.5 mm"), (pcb_z + 1.6 + hdr_h - 1, f"pin tips {hdr_h} mm up"),
                    (pcb_z + 1.6 + hdr_h + dup / 2, f"Dupont plug ({dup:.0f} mm) pushed down over the pin")):
        b.append(line(xh, Z(zz), xh + 8, Z(zz), "ink", 1.2))
        b.append(text(xh - 4, Z(zz) + 4, lab, "small", "end"))
    b.append(text(xh - 4, Z(pcb_z + 1.6 + hdr_h + dup + bend) - 4, "the wires bend over toward the back", "small", "end"))
    b.append(text(xh - 4, Z(pcb_z + 1.6 + hdr_h + dup + bend) + 12, "and up into the deck", "small", "end"))
    # dimension: clearance under the board
    xd = X(fw) + 40
    b.append(line(xd, Z(floor_z), xd, Z(pcb_z), "ink", 1.4) + line(xd - 6, Z(pcb_z), xd + 6, Z(pcb_z), "ink", 1.4)
             + line(xd - 6, Z(floor_z), xd + 6, Z(floor_z), "ink", 1.4))
    b.append(text(xd + 10, (Z(floor_z) + Z(pcb_z)) / 2 - 4, f"{pcb_z - floor_z:.0f} mm under the board:", "small"))
    b.append(text(xd + 10, (Z(floor_z) + Z(pcb_z)) / 2 + 12, "joints + flat wires only", "small muted"))
    b.append(text(X(fw / 2 + px_ / 2), Z(floor_z) + 20, "post + M2 screw (4 corners)", "small muted", "middle"))
    b.append(text(X(-4), Z(pcb_z + 0.8) + 4, "board 1.6 mm", "small", "end"))
    return figure(svg(int(X(fw) + 250), base + 40, "".join(b),
                      "Front view of the hub board on its 5 mm standoffs: everything under the board must stay flat; "
                      "the 17 mm capacitor and the header plugs stand tallest."),
                  "<b>The finished board from the front, to scale.</b> It's screwed to four 5 mm posts, so the solder "
                  "side has 5 mm above the floor: keep every joint and link flat against the board (under 3 mm). "
                  "The header pins point straight up and the cable plugs push down onto them; the wires then bend "
                  "toward the back and up into the deck. C2 stands upright, pressed down onto the board.",
                  760, "hub-side")


# ---------------------------------------------------------------------------------------
# 4b. the hub circuit on a solderless breadboard (half-size, 400 holes)
# Holes: ("a".."j", column 1-30) or rails ("T+"/"T-"/"B+"/"B-", column). Columns 1-30 left to
# right; a-e above the centre channel, f-j below; each column's a-e is one strip, f-j another;
# each rail row is one strip along its whole length. Rail holes skip columns 1, 7, 13, 19, 25.
BB_COLS = 30
BB_RAIL_GAPS = {1, 7, 13, 19, 25}
BB_CHIP = {**{n: ("f", 9 + n) for n in range(1, 8)}, **{n: ("e", 24 - n) for n in range(8, 15)}}
BB_PARTS = {    # part: [(leg label, hole, net)]
    "C1": [("leg", ("T+", 9), "5v"), ("leg", ("T-", 9), "gnd")],
    "C2": [("+", ("B+", 6), "5v"), ("−", ("B-", 6), "gnd")],
    "J2": [("5V", ("i", 20), "5v"), ("GND", ("i", 21), "gnd"), ("DATA", ("i", 22), "dout")],
    "J3": [("5V", ("i", 27), "5v"), ("GND", ("i", 28), "gnd")],
    "Pi": [("pin 2 5V", ("B+", 2), "5v"), ("pin 14 GND", ("B-", 3), "gnd"), ("pin 19 DATA", ("g", 11), "din")],
}
BB_JUMPERS = [   # id, net, from, to, what it does
    ("W1", "5v", ("a", 10), ("T+", 10), "U1 pin 14 (VCC) → top 5V rail"),
    ("W2", "5v", ("a", 11), ("T+", 11), "U1 pin 13 (4OE) → top 5V rail"),
    ("W3", "gnd", ("a", 12), ("T-", 12), "U1 pin 12 (4A) → top GND rail"),
    ("W4", "5v", ("a", 14), ("T+", 14), "U1 pin 10 (3OE) → top 5V rail"),
    ("W5", "gnd", ("a", 15), ("T-", 15), "U1 pin 9 (3A) → top GND rail"),
    ("W6", "gnd", ("j", 10), ("B-", 10), "U1 pin 1 (1OE) → bottom GND rail"),
    ("W7", "5v", ("j", 13), ("B+", 12), "U1 pin 4 (2OE) → bottom 5V rail"),
    ("W8", "gnd", ("j", 14), ("B-", 14), "U1 pin 5 (2A) → bottom GND rail"),
    ("W9", "gnd", ("j", 16), ("B-", 16), "U1 pin 7 (GND) → bottom GND rail"),
    ("W10", "dout", ("h", 12), ("h", 22), "U1 pin 3 (1Y) → J2 DATA: the 5 V LED data"),
    ("W11", "5v", ("j", 20), ("B+", 20), "J2 5V → bottom 5V rail"),
    ("W12", "gnd", ("j", 21), ("B-", 21), "J2 GND → bottom GND rail"),
    ("W13", "5v", ("j", 27), ("B+", 27), "J3 5V → bottom 5V rail"),
    ("W14", "gnd", ("j", 28), ("B-", 28), "J3 GND → bottom GND rail"),
    ("W15", "5v", ("T+", 29), ("B+", 29), "joins the top and bottom 5V rails"),
    ("W16", "gnd", ("T-", 30), ("B-", 30), "joins the top and bottom GND rails"),
]


def bb_name(h):
    r, c = h
    return {"T+": f"top + rail, col {c}", "T-": f"top − rail, col {c}", "B+": f"bottom + rail, col {c}",
            "B-": f"bottom − rail, col {c}"}.get(r, f"{r}{c}")


def bb_node(h):
    r, c = h
    if r in ("T+", "T-", "B+", "B-"):
        assert c not in BB_RAIL_GAPS and 1 <= c <= BB_COLS, f"no rail hole at {h}"
        return r
    assert 1 <= c <= BB_COLS
    return ("top", c) if r in "abcde" else ("bot", c)


def verify_bb():
    legs = {}

    def add(h, who, net):
        assert h not in legs, f"two things in {bb_name(h)}"
        legs[h] = (who, net)
    for n, h in BB_CHIP.items():
        add(h, f"U1 pin {n}", U1_NET[n])
    for part, ls in BB_PARTS.items():
        for lab, h, net in ls:
            add(h, f"{part} {lab}", net)
    parent = {}

    def find(x):
        parent.setdefault(x, x)
        while parent[x] != x:
            x = parent[x]
        return x
    for wid, net, a, b, _ in BB_JUMPERS:
        for h in (a, b):
            add(h, wid, "wire")
        parent[find(bb_node(a))] = find(bb_node(b))
    groups = {}
    for h, (who, net) in legs.items():
        if net != "wire":
            groups.setdefault(find(bb_node(h)), []).append((who, net))
    nets = {}
    for members in groups.values():
        ns = {m[1] for m in members}
        if None in ns:
            assert len(members) == 1, f"unused pin shares a strip: {members}"
            continue
        assert len(ns) == 1, f"short: {members}"
        n = ns.pop()
        assert n not in nets, f"{n} in two pieces"
        nets[n] = members
    for wid, net, a, b, _ in BB_JUMPERS:
        got = {m[1] for m in groups.get(find(bb_node(a)), [])}
        assert got == {net}, (wid, got)
    assert {k: len(v) for k, v in nets.items()} == {"gnd": 10, "5v": 9, "din": 2, "dout": 2}, nets
    return nets


BB_NETS = verify_bb()


def _dip_chip(cx, cy, length, width, n_side=7, notch="left", label="SN74AHCT125N", pin_nums=True, scale=1.0):
    """A DIP chip seen from above: black body, notch, pin-1 dot, silver legs, printed marking."""
    out = []
    x0, y0 = cx - length / 2, cy - width / 2
    pitch = length / n_side
    for i in range(n_side):
        x = x0 + pitch * (i + 0.5)
        for yy, h in ((y0 - 7 * scale, 8 * scale), (y0 + width - 1 * scale, 8 * scale)):
            out.append(f'<rect x="{x - 3.2 * scale:.1f}" y="{yy:.1f}" width="{6.4 * scale:.1f}" height="{h:.1f}" rx="1" class="leg-m"/>')
    out.append(f'<rect x="{x0:.1f}" y="{y0:.1f}" width="{length:.1f}" height="{width:.1f}" rx="{3 * scale:.1f}" class="chip-body"/>')
    r = 6 * scale
    if notch == "left":
        out.append(f'<path d="M {x0:.1f} {cy - r:.1f} A {r:.1f} {r:.1f} 0 0 1 {x0:.1f} {cy + r:.1f}" class="chip-notch"/>')
        out.append(circle(x0 + 9 * scale, y0 + width - 8 * scale, 2.6 * scale, "chip-dot"))
    else:
        out.append(f'<path d="M {cx - r:.1f} {y0:.1f} A {r:.1f} {r:.1f} 0 0 0 {cx + r:.1f} {y0:.1f}" class="chip-notch"/>')
    if label:
        out.append(f'<text x="{cx:.1f}" y="{cy + 4 * scale:.1f}" text-anchor="middle" class="chip-print" '
                   f'font-size="{10 * scale:.1f}">{esc(label)}</text>')
    return "".join(out)


def _curve(p, q, bend=0.0, cls="", w=4.0):
    (x1, y1), (x2, y2) = p, q
    mx, my = (x1 + x2) / 2, (y1 + y2) / 2
    dx, dy = x2 - x1, y2 - y1
    L = max(1.0, sqrt(dx * dx + dy * dy))
    cx, cy = mx - dy / L * bend, my + dx / L * bend
    return f'<path d="M {x1:.1f} {y1:.1f} Q {cx:.1f} {cy:.1f} {x2:.1f} {y2:.1f}" class="{cls}" stroke-width="{w}" fill="none" stroke-linecap="round"/>'


def fig_breadboard():
    Pp = 26.0
    BX, BY = 250, 70
    xs = {c: BX + 36 + (c - 1) * Pp for c in range(1, BB_COLS + 1)}
    y = {}
    y["T-"] = BY + 24
    y["T+"] = y["T-"] + Pp
    y["a"] = y["T+"] + Pp + 16
    for i, r in enumerate("bcde"):
        y[r] = y["a"] + (i + 1) * Pp
    y["f"] = y["e"] + 3 * Pp
    for i, r in enumerate("ghij"):
        y[r] = y["f"] + (i + 1) * Pp
    y["B+"] = y["j"] + Pp + 16
    y["B-"] = y["B+"] + Pp
    BW = 36 * 2 + (BB_COLS - 1) * Pp
    BH = y["B-"] + 24 - BY

    def H(h):
        return xs[h[1]], y[h[0]]
    b = []
    # ---- the breadboard
    b.append(f'<rect x="{BX}" y="{BY}" width="{BW:.1f}" height="{BH:.1f}" rx="10" class="bb-body"/>')
    b.append(f'<rect x="{BX + 8}" y="{(y["e"] + y["f"]) / 2 - 7:.1f}" width="{BW - 16:.1f}" height="14" rx="3" class="bb-channel"/>')
    # rail stripes: outside the outer rows and between... drawn as a line beside each rail row
    b.append(line(BX + 20, y["T-"] - 13, BX + BW - 20, y["T-"] - 13, "bb-blue", 2))
    b.append(line(BX + 20, y["T+"] + 13, BX + BW - 20, y["T+"] + 13, "bb-red", 2))
    b.append(line(BX + 20, y["B+"] - 13, BX + BW - 20, y["B+"] - 13, "bb-red", 2))
    b.append(line(BX + 20, y["B-"] + 13, BX + BW - 20, y["B-"] + 13, "bb-blue", 2))
    for rail, sign, cls in (("T-", "−", "bb-blue-t"), ("T+", "+", "bb-red-t"), ("B+", "+", "bb-red-t"), ("B-", "−", "bb-blue-t")):
        b.append(text(BX + 14, y[rail] + 5, sign, cls, "middle", weight=700))
        b.append(text(BX + BW - 14, y[rail] + 5, sign, cls, "middle", weight=700))
    for c in range(1, BB_COLS + 1):
        if c in (1, 5, 10, 15, 20, 25, 30):
            b.append(text(xs[c], y["a"] - 12, c, "bb-print", "middle"))
            b.append(text(xs[c], y["j"] + 20, c, "bb-print", "middle"))
    for r in "abcdefghij":
        b.append(text(BX + 18, y[r] + 4, r, "bb-print", "middle"))
        b.append(text(BX + BW - 18, y[r] + 4, r, "bb-print", "middle"))
    for c in range(1, BB_COLS + 1):
        for r in "abcdefghij":
            b.append(f'<rect x="{xs[c] - 3.2:.1f}" y="{y[r] - 3.2:.1f}" width="6.4" height="6.4" rx="1" class="bb-hole"/>')
        if c not in BB_RAIL_GAPS:
            for rail in ("T-", "T+", "B+", "B-"):
                b.append(f'<rect x="{xs[c] - 3.2:.1f}" y="{y[rail] - 3.2:.1f}" width="6.4" height="6.4" rx="1" class="bb-hole"/>')
    # ---- the Raspberry Pi stub on the left: pins 1-20, as a vertical strip
    px0, py0 = 40, BY + 40
    b.append(rect(px0 - 14, py0 - 30, 128, 10 * Pp + 60, "pi-pcb", 8))
    b.append(text(px0 + 50, py0 - 12, "Pi 5 header", "small on-dark", "middle", weight=600))
    b.append(text(px0 + 50, py0 + 10 * Pp + 22, "pins 1-20 of 40", "tiny on-dark", "middle"))
    b.append(rect(px0 + 10, py0 - 4, 2 * Pp + 8, 10 * Pp - 10, "hdr", 2))
    pin_xy_ = {}
    for n in range(1, 21):
        row = (n - 1) // 2
        px = px0 + 18 + (0 if n % 2 else Pp)
        py = py0 + 8 + row * Pp
        pin_xy_[n] = (px, py)
        b.append(rect(px - 3, py - 3, 6, 6, "hdr-pin", 1))
        b.append(text(px + (-12 if n % 2 else 12), py + 4, n, "tiny on-dark", "end" if n % 2 else "start"))
    for n, k in ((2, "5v"), (14, "gnd"), (19, "dat")):
        px, py = pin_xy_[n]
        b.append(rect(px - 11, py - 11, 22, 22, "dup", 3) + circle(px, py, 5, f"f-{k}"))
    # Pi leads: female on the Pi, male into the breadboard
    lead = {"pin 2 5V": (2, "5v", 40), "pin 14 GND": (14, "gnd", 30), "pin 19 DATA": (19, "dat", -40)}
    for lab, h, net in BB_PARTS["Pi"]:
        n, k, bend = lead[lab]
        p, q = pin_xy_[n], H(h)
        q2 = (q[0] - 22, q[1])
        b.append(_curve((p[0] + 11, p[1]), (q2[0] - 8, q2[1]), bend, f"w w-{k} jw", 5))
        b.append(f'<rect x="{q2[0] - 10:.1f}" y="{q2[1] - 6:.1f}" width="18" height="12" rx="2" class="dup"/>')
        b.append(line(q2[0] + 8, q2[1], q[0], q[1], "leg-m-l", 2.4))
    b.append(text(px0 + 50, py0 + 10 * Pp + 48, "male-female jumpers:", "tiny", "middle"))
    b.append(text(px0 + 50, py0 + 10 * Pp + 62, "female end on the Pi", "tiny", "middle"))
    # ---- jumpers on the board (drawn under the parts so parts sit on top)
    for wid, net, a, bb, _ in BB_JUMPERS:
        k = NET_WIRE[net]
        p, q = H(a), H(bb)
        bend = 0 if p[0] == q[0] or abs(p[1] - q[1]) > 300 else -14
        b.append(_curve(p, q, bend, "jw-o", 6.6))
        b.append(_curve(p, q, bend, f"w w-{k}", 4.4))
        for e in (p, q):
            b.append(circle(e[0], e[1], 3.4, "jw-tip"))
    # ---- headers J2, J3 with the ring leads' female plugs on them
    for j in ("J2", "J3"):
        ls = BB_PARTS[j]
        hx = [H(h)[0] for _, h, _ in ls]
        hy = H(ls[0][1])[1]
        b.append(rect(min(hx) - 12, hy - 12, max(hx) - min(hx) + 24, 24, "hdr", 2))
        for lab, h, net in ls:
            x, yy = H(h)
            b.append(rect(x - 10, yy - 10, 20, 20, "dup", 3) + circle(x, yy, 4.5, f"f-{NET_WIRE[net]}"))
        b.append(text((min(hx) + max(hx)) / 2, hy - 18, j, "label bb-ink", "middle"))
    # ---- C1 across the top rails at column 9
    (l1, h1, _), (l2, h2, _) = BB_PARTS["C1"]
    x1_, y1_ = H(h1)
    x2_, y2_ = H(h2)
    b.append(line(x1_, y1_, x1_ - 8, (y1_ + y2_) / 2, "leg-m-l", 2) + line(x2_, y2_, x2_ - 8, (y1_ + y2_) / 2, "leg-m-l", 2))
    b.append(f'<ellipse cx="{x1_ - 14:.1f}" cy="{(y1_ + y2_) / 2:.1f}" rx="9" ry="16" class="cer-d"/>')
    b.append(text(x1_ - 14, (y1_ + y2_) / 2 + 3, "104", "cer-print", "middle"))
    b.append(text(x1_ - 30, (y1_ + y2_) / 2 + 4, "C1", "label bb-ink", "end"))
    # ---- C2: an upright can standing over the bottom rails (its legs are hidden under it)
    (_, hp, _), (_, hm, _) = BB_PARTS["C2"]
    xp, yp = H(hp)
    xm, ym = H(hm)
    ccx, ccy, R = (xp + xm) / 2, (yp + ym) / 2, P["cap"][0] / 2 / 2.54 * Pp
    b.append(circle(ccx, ccy, R, "elec-can"))
    b.append(f'<path d="M {ccx + R * cos(radians(30)):.1f} {ccy + R * sin(radians(30)):.1f} A {R:.1f} {R:.1f} 0 0 1 '
             f'{ccx + R * cos(radians(150)):.1f} {ccy + R * sin(radians(150)):.1f} Z" class="elec-stripe"/>')
    b.append(line(ccx - 11, ccy - 15, ccx + 11, ccy + 7, "vent", 1.6) + line(ccx - 11, ccy + 7, ccx + 11, ccy - 15, "vent", 1.6))
    b.append(text(ccx, ccy + R - 6, "−  −  −", "tiny", "middle", weight=700))
    b.append(line(ccx - R * 0.7, ccy + R * 0.7, ccx - R - 30, ccy + R + 30, "ink", 1.2))
    b.append(text(ccx - R - 34, ccy + R + 34, "C2 1000 µF standing upright:", "small", "end", weight=600))
    b.append(text(ccx - R - 34, ccy + R + 50, "long leg (+) in the + rail, column 6,", "small", "end"))
    b.append(text(ccx - R - 34, ccy + R + 66, "striped leg (−) in the − rail, column 6", "small", "end"))
    # ---- the chip, last, on top
    x_1, _ = H(BB_CHIP[1])
    x_7, _ = H(BB_CHIP[7])
    cy_ = (y["e"] + y["f"]) / 2
    b.append(_dip_chip((x_1 + x_7) / 2, cy_, (x_7 - x_1) + Pp, 3 * Pp - 16, notch="left"))
    for n, h in BB_CHIP.items():
        x, yy = H(h)
        b.append(text(x, yy + (17 if h[0] == "f" else -10), n, "bb-pnum", "middle"))
    b.append(text(x_1 - Pp / 2 - 6, cy_ + 4, "U1", "label bb-ink", "end"))
    # jumper tags
    for wid, net, a, bb, _ in BB_JUMPERS:
        p, q = H(a), H(bb)
        if wid == "W10":
            tx, ty = (p[0] + q[0]) / 2 - 40, p[1] - 12
        elif wid in ("W15", "W16"):
            tx, ty = p[0], (y["e"] + y["f"]) / 2
        elif bb[0].startswith("T"):
            tx, ty = q[0], BY - 12
        else:
            off = {"W11": -13, "W12": 13, "W13": -13, "W14": 13}.get(wid, 0)
            tx, ty = q[0] + off, BY + BH + 13
        b.append(f'<rect x="{tx - 12:.1f}" y="{ty - 7:.1f}" width="24" height="14" rx="3" class="tag s-{NET_WIRE[net]}"/>')
        b.append(text(tx, ty + 3.5, wid, "tag-s", "middle"))
    # ---- LED rings below; their pads lined up under the header pins so each lead drops straight
    pad_y = BY + BH + 150

    def ring(col0, rad, n, title, pads):
        cxr = xs[col0] + 1.5 * Pp
        cyr = pad_y + 34 + rad + 16
        out = [rect(cxr - 2 * Pp, pad_y - 8, 4 * Pp, 42, "ring-pcb", 4),
               circle(cxr, cyr, rad + 16, "ring-pcb"), circle(cxr, cyr, rad - 16, "ring-hole")]
        for i in range(n):
            a = radians(-90 + 360 * (i + 0.5) / n)
            out.append(rect(cxr + rad * cos(a) - 6, cyr + rad * sin(a) - 6, 12, 12, "led", 2))
        out.append(text(cxr, cyr + 4, title, "small", "middle", weight=600))
        pos = {}
        for i, nm in enumerate(pads):
            x = xs[col0 + i]
            out.append(rect(x - 8, pad_y - 4, 16, 10, "pad", 2))
            out.append(text(x, pad_y + 22, nm, "tiny on-dark", "middle", weight=600))
            pos[nm] = (x, pad_y)
        return "".join(out), pos
    s24, p24 = ring(19, 74, 24, "24-LED ring, back", ["DIN", "5V", "GND", "DOUT"])
    s12, p12 = ring(26, 44, 12, "12-LED ring", ["DIN", "5V", "GND", "DOUT"])
    b.append(s24 + s12)
    for lab, h, net in BB_PARTS["J2"] + BB_PARTS["J3"]:
        x, yy = H(h)
        k = NET_WIRE[net]
        if lab == "DATA":
            tx, ty = p24["DIN"]
            yj = BY + BH + 44
            b.append(poly([(x, yy), (x, yj), (tx, yj), (tx, ty - 58)], f"w w-{k}", 4.5))
            b.append(line(tx, ty - 58, tx, ty - 50, "leg-m-l", 2) + line(tx, ty - 18, tx, ty, "leg-m-l", 2))
            b.append(rect(tx - 6, ty - 50, 12, 32, "res", 3))
            for i, col in enumerate(("#E07F1F", "#E07F1F", "#6B4423", "#C9A227")):
                b.append(f'<rect x="{tx - 6:.1f}" y="{ty - 46 + i * 7:.1f}" width="12" height="3" fill="{col}"/>')
            b.append(text(tx - 12, ty - 30, "330 Ω, one leg soldered", "tiny", "end"))
            b.append(text(tx - 12, ty - 18, "straight onto DIN", "tiny", "end"))
        else:
            tgt = (p24 if h[1] < 25 else p12)[lab]
            b.append(line(x, yy, tgt[0], tgt[1], f"w w-{k}", 4.5))
    a_, c_ = p24["DOUT"], p12["DIN"]
    b.append(poly([a_, (a_[0], a_[1] - 26), (c_[0], c_[1] - 26), c_], "w w-dat", 4))
    b.append(text((a_[0] + c_[0]) / 2, a_[1] - 32, "cable 6", "tiny", "middle"))
    b.append(text(xs[19] - 30, pad_y + 6, "cable 4 →", "tiny", "end"))
    ry = pad_y + 34 + 2 * 90
    W_, H_ = int(BX + BW + 40), int(ry + 20)
    return figure(svg(W_, H_, "".join(b),
                      "A half-size breadboard drawn hole by hole: the 74AHCT125 across the centre channel, 16 jumpers, "
                      "C1 and C2 on the power rails, J2 and J3 headers with the LED-ring leads, and three leads from the Pi."),
                  "<b>The hub circuit on a half-size breadboard</b> (30 columns, rows a-j, a + and − rail along the top "
                  "and the bottom), seen from above. Every part is drawn where it goes. Each column's holes a-e are joined "
                  "inside the board, and so are f-j; each rail is joined along its whole length; nothing crosses the "
                  "centre channel. Jumper colours follow the colour code, and every jumper's tag matches the table "
                  "below. <code>wiring_page.py</code> checks this layout against the circuit, as it does the perfboard.",
                  1100, "breadboard")


def bb_jumper_table():
    rows = []
    for wid, net, a, b_, note in BB_JUMPERS:
        k = NET_WIRE[net]
        rows.append(f"<tr><td class='mono'><b>{wid}</b></td><td><span class='chip c-{k}'></span>{esc(WIRE[k][0])}</td>"
                    f"<td class='mono'>{esc(bb_name(a))}</td><td class='mono'>{esc(bb_name(b_))}</td><td>{esc(note)}</td></tr>")
    return ("<div class='scroll'><table class='wide'><thead><tr><th>Jumper</th><th>Colour</th><th>From</th><th>To</th>"
            "<th>Does</th></tr></thead><tbody>" + "".join(rows) + "</tbody></table></div>")


def fig_components():
    W, Hp = 270, 320
    b = []

    def panel(i, title, sub):
        x0, y0 = (i % 4) * W, (i // 4) * Hp
        b.append(rect(x0 + 6, y0 + 6, W - 12, Hp - 12, "panel-r", 10))
        b.append(text(x0 + 20, y0 + 32, title, "title"))
        b.append(text(x0 + 20, y0 + 50, sub, "small muted"))
        return x0, y0
    # 1 the chip
    x0, y0 = panel(0, "74AHCT125 (U1)", "top view: notch up, pin 1 top-left")
    cx, cy = x0 + 135, y0 + 170
    b.append(f'<g transform="rotate(90 {cx} {cy})">{_dip_chip(cx, cy, 168, 74, notch="left", label="SN74AHCT125N", scale=1.3)}</g>')
    names = [U1_NAME[n] for n in range(1, 15)]
    for i in range(7):
        yy = cy - 84 + 12 + i * 24
        b.append(text(cx - 58, yy + 4, f"{i + 1} {names[i]}", "tiny", "end", weight=600 if i == 0 else None))
        b.append(text(cx + 58, yy + 4, f"{names[13 - i]} {14 - i}", "tiny"))
    b.append(text(x0 + 135, y0 + 290, "pins count anticlockwise from the dot", "tiny", "middle"))
    b.append(text(x0 + 135, y0 + 304, "legs splay out new: roll them square first", "tiny muted", "middle"))
    # 2 the socket
    x0, y0 = panel(1, "DIP-14 socket", "goes on the board first; chip later")
    cx, cy = x0 + 135, y0 + 170
    b.append(rect(cx - 44, cy - 92, 88, 184, "socket-d", 6))
    b.append(rect(cx - 16, cy - 74, 32, 148, "panel-hole", 3))
    b.append(f'<path d="M {cx - 10} {cy - 92} A 10 10 0 0 0 {cx + 10} {cy - 92}" class="chip-notch"/>')
    for i in range(7):
        for sx in (-30, 30):
            b.append(circle(cx + sx, cy - 72 + i * 24, 6, "socket-hole") + circle(cx + sx, cy - 72 + i * 24, 2.4, "drill"))
    b.append(text(cx - 52, cy - 68, "1", "small", "end", weight=700))
    b.append(text(cx, cy - 104, "notch", "tiny", "middle"))
    b.append(text(x0 + 135, y0 + 290, "its notch shows which way the chip goes:", "tiny", "middle"))
    b.append(text(x0 + 135, y0 + 304, "chip notch over socket notch", "tiny", "middle"))
    # 3 electrolytic
    x0, y0 = panel(2, "1000 µF electrolytic (C2)", "polarised: get it the right way round")
    cx, cy = x0 + 120, y0 + 150
    b.append(rect(cx - 36, cy - 70, 72, 130, "elec-side", 8))
    b.append(rect(cx + 14, cy - 70, 22, 130, "stripe-side", 0))
    for i in range(4):
        b.append(text(cx + 25, cy - 40 + i * 28, "−", "label", "middle", weight=700))
    b.append(text(cx - 12, cy - 12, "1000µF", "tiny on-dark", "middle", rot=-90))
    b.append(text(cx + 2, cy - 12, "10V", "tiny on-dark", "middle", rot=-90))
    b.append(line(cx - 14, cy + 60, cx - 14, cy + 120, "leg-m-l", 3) + line(cx + 14, cy + 60, cx + 14, cy + 100, "leg-m-l", 3))
    b.append(text(cx - 20, cy + 116, "+ long leg", "small", "end", weight=600))
    b.append(text(cx + 20, cy + 100, "− short leg", "small", weight=600))
    b.append(text(cx + 44, cy - 60, "stripe", "small"))
    b.append(text(cx + 44, cy - 44, "= − side", "small"))
    b.append(text(x0 + 135, y0 + 304, "10 × 17 mm; any voltage of 10 V or more", "tiny muted", "middle"))
    # 4 ceramic
    x0, y0 = panel(3, "0.1 µF ceramic (C1)", "marked 104 = 10 × 10⁴ pF = 0.1 µF")
    cx, cy = x0 + 135, y0 + 140
    b.append(line(cx - 10, cy + 20, cx - 10, cy + 110, "leg-m-l", 2.6) + line(cx + 10, cy + 20, cx + 10, cy + 110, "leg-m-l", 2.6))
    b.append(f'<ellipse cx="{cx}" cy="{cy}" rx="34" ry="30" class="cer-d"/>')
    b.append(text(cx, cy + 6, "104", "cer-print-l", "middle"))
    b.append(text(x0 + 135, y0 + 276, "no polarity: either leg either way", "tiny", "middle"))
    b.append(text(x0 + 135, y0 + 290, "it may be blue or yellow, a disc or a blob;", "tiny muted", "middle"))
    b.append(text(x0 + 135, y0 + 304, "the 104 is what matters", "tiny muted", "middle"))
    # 5 resistor
    x0, y0 = panel(4, "330 Ω resistor", "goes on the 24-ring's DIN pad")
    cx, cy = x0 + 135, y0 + 130
    b.append(line(x0 + 26, cy, x0 + 244, cy, "leg-m-l", 2.6))
    b.append(rect(cx - 50, cy - 16, 100, 32, "res", 12))
    bands = [("#E07F1F", "orange", "3"), ("#E07F1F", "orange", "3"), ("#6B4423", "brown", "× 10"), ("#C9A227", "gold", "± 5 %")]
    for i, (col, nm, val) in enumerate(bands):
        x = cx - 32 + i * (18 if i < 3 else 22)
        b.append(f'<rect x="{x - 4:.1f}" y="{cy - 16:.1f}" width="8" height="32" fill="{col}"/>')
        ty = cy + 40 + i * 20
        b.append(poly([(x, cy + 18), (x, ty), (cx + 50, ty)], "ink", 1))
        b.append(text(cx + 54, ty + 4, f"{nm}: {val}", "tiny"))
    b.append(text(x0 + 135, y0 + 290, "33 × 10 = 330 Ω", "small", "middle", weight=600))
    b.append(text(x0 + 135, y0 + 306, "no polarity", "tiny muted", "middle"))
    # 6 header strip
    x0, y0 = panel(5, "Male header strip", "J1, J2, J3, and the Pi's J2")
    cx, cy = x0 + 135, y0 + 150
    for i in range(4):
        x = cx - 39 + i * 26
        b.append(rect(x - 2.5, cy - 70, 5, 100, "hdr-pin", 1))
    b.append(rect(cx - 52, cy - 8, 104, 18, "hdr", 2))
    for i in range(1, 4):
        b.append(line(cx - 52 + i * 26, cy - 8, cx - 52 + i * 26, cy + 10, "snap", 1.2))
    b.append(text(cx + 62, cy - 40, "long end:", "small"))
    b.append(text(cx + 62, cy - 24, "plugs go on", "small"))
    b.append(text(cx + 62, cy + 26, "short end:", "small"))
    b.append(text(cx + 62, cy + 42, "into the board", "small"))
    b.append(text(x0 + 135, y0 + 276, "snap pieces off at a groove", "tiny", "middle"))
    b.append(text(x0 + 135, y0 + 290, "(bend with pliers), 2.54 mm pitch", "tiny muted", "middle"))
    # 7 dupont ends
    x0, y0 = panel(6, "Jumper ends (Dupont)", "male goes into female")
    cx, cy = x0 + 135, y0 + 120
    b.append(line(x0 + 30, cy, cx - 30, cy, "w w-sda", 5) + rect(cx - 30, cy - 9, 46, 18, "dup", 2)
             + rect(cx + 16, cy - 2, 26, 4, "hdr-pin", 1))
    b.append(text(cx, cy - 18, "male: a pin sticks out", "small", "middle"))
    cy2 = cy + 90
    b.append(line(x0 + 30, cy2, cx - 30, cy2, "w w-5v", 5) + rect(cx - 30, cy2 - 9, 50, 18, "dup", 2)
             + circle(cx + 14, cy2, 3, "drill"))
    b.append(text(cx, cy2 - 18, "female: a socket, no pin", "small", "middle"))
    b.append(text(x0 + 135, y0 + 276, "F-F: Pi ↔ readers / hub", "tiny", "middle"))
    b.append(text(x0 + 135, y0 + 290, "M-F: Pi → breadboard, extensions", "tiny", "middle"))
    b.append(text(x0 + 135, y0 + 304, "M-M: breadboard jumpers", "tiny", "middle"))
    # 8 push button
    x0, y0 = panel(7, "12 mm push button", "pause and power: side view")
    cx, cy = x0 + 100, y0 + 70
    b.append(rect(cx - 12, cy, 24, 14, "btn-cap", 3))
    b.append(rect(cx - 30, cy + 14, 60, 8, "btn-flange", 2))
    b.append(rect(cx - 24, cy + 22, 48, 46, "btn-thread", 2))
    for i in range(8):
        b.append(line(cx - 24, cy + 26 + i * 5.5, cx + 24, cy + 28 + i * 5.5, "thread-l", 1))
    b.append(rect(cx - 33, cy + 40, 66, 18, "btn-nut", 2))
    b.append(rect(cx - 22, cy + 68, 44, 80, "btn-body", 3))
    for tx in (cx - 10, cx + 10):
        b.append(rect(tx - 3, cy + 148, 6, 26, "tab", 1) + circle(tx, cy + 166, 1.8, "drill"))
    for yy, lab in ((cy + 7, "press here"), (cy + 18, "flange: in front"), (cy + 49, "nut: behind"),
                    (cy + 108, "body"), (cy + 162, "2 tabs, no polarity")):
        b.append(line(cx + 36, yy, cx + 46, yy, "ink", 1))
        b.append(text(cx + 50, yy + 4, lab, "tiny"))
    return figure(svg(4 * W, 2 * Hp, "".join(b),
                      "Large drawings of the eight parts to recognise: the 74AHCT125 with its pin names, the DIP-14 socket, "
                      "the 1000 µF electrolytic with its polarity, the 104 ceramic, the 330 ohm resistor's colour bands, "
                      "a male header strip, male and female jumper ends, and the 12 mm push button."),
                  "<b>Know the parts.</b> What each one looks like, where its pin 1 or + leg is, and which way round it "
                  "goes. Only two parts care which way round: the chip (notch and dot) and C2 (the stripe is −, the long "
                  "leg is +).",
                  1080, "parts")


# ---------------------------------------------------------------------------------------
# 6. LED rings
def fig_rings():
    b = []
    # hub stub
    b.append(rect(30, 150, 120, 160, "box dev"))
    b.append(text(90, 140, "Hub board", "title", "middle"))
    for nm, k, y in (("J2 DATA", "dat", 180), ("J2 5V", "5v", 205), ("J2 GND", "gnd", 230),
                     ("J3 5V", "5v", 265), ("J3 GND", "gnd", 290)):
        b.append(text(140, y + 4, nm, "small", "end"))
    # 24 ring
    cx, cy, r = 460, 205, 140
    b.append(circle(cx, cy, r + 22, "ring-pcb"))
    b.append(circle(cx, cy, r - 22, "ring-hole"))
    for n in range(24):
        a = radians(-90 - 360 * n / 24 + 360 / 48)      # LED 0 just after the pads, going round
        x, y = cx + r * cos(a), cy - r * sin(a)
        b.append(rect(x - 8, y - 8, 16, 16, "led", 2))
        b.append(text(cx + (r - 38) * cos(a), cy - (r - 38) * sin(a) + 4, n, "pin-num", "middle"))
    pads24 = [("DIN", "dat", -39), ("5V", "5v", -13), ("GND", "gnd", 13), ("DOUT", "dat", 39)]
    for nm, k, dxp in pads24:
        b.append(rect(cx + dxp - 7, cy + r + 2, 14, 14, f"pad f-{k}", 2))
        b.append(text(cx + dxp - 4, cy + r + 26, nm, "small", rot=55))
    b.append(text(cx, 30, "24-LED time ring (LEDs 0-23)", "title", "middle"))
    b.append(text(cx, 46, "pads on the back; names vary: DI/DIN, DO/DOUT, VCC/5V", "small muted", "middle"))
    # wires hub -> 24
    b.append(poly([(150, 180), (250, 180), (250, 430), (cx - 39, 430), (cx - 39, cy + r + 16)], "w w-dat", 3))
    b.append(resistor(cx - 39, 400, False))
    b.append(text(cx - 52, 404, "330 Ω, soldered on the DIN pad", "small", "end"))
    b.append(poly([(150, 205), (240, 205), (240, 442), (cx - 13, 442), (cx - 13, cy + r + 16)], "w w-5v", 3))
    b.append(poly([(150, 230), (230, 230), (230, 454), (cx + 13, 454), (cx + 13, cy + r + 16)], "w w-gnd", 3))
    # 12 ring
    c2x, c2y, r2 = 850, 205, 80
    b.append(circle(c2x, c2y, r2 + 20, "ring-pcb"))
    b.append(circle(c2x, c2y, r2 - 20, "ring-hole"))
    for n in range(12):
        a = radians(-90 - 360 * n / 12 + 360 / 24)
        x, y = c2x + r2 * cos(a), c2y - r2 * sin(a)
        b.append(rect(x - 8, y - 8, 16, 16, "led", 2))
        b.append(text(c2x + (r2 - 36) * cos(a), c2y - (r2 - 36) * sin(a) + 4, 24 + n, "pin-num", "middle"))
    pads12 = [("DIN", "dat", -39), ("5V", "5v", -13), ("GND", "gnd", 13), ("DOUT", "idle", 39)]
    for nm, k, dxp in pads12:
        b.append(rect(c2x + dxp - 7, c2y + r2 + 2, 14, 14, f"pad f-{k}", 2))
        b.append(text(c2x + dxp - 4, c2y + r2 + 26, nm, "small", rot=55))
    b.append(text(c2x, 92, "12-LED player ring (LEDs 24-35)", "title", "middle"))
    b.append(text(c2x + 70, c2y + r2 + 14, "DOUT: nothing", "small muted"))
    # chain 24 DOUT -> 12 DIN
    b.append(poly([(cx + 39, cy + r + 16), (cx + 39, 474), (c2x - 39, 474), (c2x - 39, c2y + r2 + 16)], "w w-dat", 3))
    b.append(text(670, 466, "24 DOUT → 12 DIN (10 cm, soldered both ends)", "small", "middle"))
    # J3 -> 12 ring power
    b.append(poly([(150, 265), (220, 265), (220, 500), (c2x - 13, 500), (c2x - 13, c2y + r2 + 16)], "w w-5v", 3))
    b.append(poly([(150, 290), (210, 290), (210, 512), (c2x + 13, 512), (c2x + 13, c2y + r2 + 16)], "w w-gnd", 3))
    b.append(text(660, 530, "12-ring power comes straight from the hub board (J3), not through the 24-ring",
                  "small muted", "middle"))
    return figure(svg(1000, 560, "".join(b),
                      "The LED chain: hub J2 data through a 330 ohm resistor into the 24-ring's DIN; its DOUT into "
                      "the 12-ring's DIN; both rings take 5 V and GND straight from the hub board."),
                  "<b>The LED rings: one 36-LED chain.</b> Data goes in at the 24-ring's DIN through a 330 Ω "
                  "resistor soldered straight onto the pad (technique D in section 8), out of its "
                  "DOUT and into the 12-ring's DIN. The 12-ring's DOUT stays empty. Each ring takes its own 5 V "
                  "and GND pair from the hub board. Data only flows one way: a ring wired DOUT-first stays dark. "
                  "The numbers show the order discd lights them. Where LED 0 sits depends on how the ring is turned "
                  "when it's fitted.",
                  900, "rings")


# ---------------------------------------------------------------------------------------
# 7. buttons
def fig_buttons():
    b = []
    # Pi box (left), with the internal pull-up
    b.append(rect(30, 40, 300, 300, "box pi", 10))
    b.append(text(180, 70, "Raspberry Pi 5", "title", "middle"))
    b.append(text(60, 120, "3V3 (inside)", "small muted"))
    b.append(line(150, 116, 210, 116, "ink", 1.6, "4 3"))
    b.append(resistor(230, 116, True))
    b.append(text(230, 102, "pull-up, set by the overlay", "small muted", "middle"))
    b.append(line(246, 116, 280, 116, "ink", 1.6, "4 3") + line(280, 116, 280, 150, "ink", 1.6, "4 3"))
    b.append(text(316, 154, "pin 11 · GPIO17", "label", "end"))
    b.append(text(316, 214, "pin 9 · GND", "label", "end"))
    b.append(text(316, 292, "J2 pads (2)", "label", "end"))
    b.append(text(316, 308, "next to the J5 battery socket", "small muted", "end"))
    # pause button
    def button(x, y, title, sub):
        out = [rect(x, y - 50, 190, 100, "box dev")]
        out.append(text(x + 95, y - 26, title, "title", "middle"))
        out.append(text(x + 95, y - 9, sub, "small", "middle"))
        out.append(circle(x + 60, y + 22, 5, "fill-ink") + circle(x + 130, y + 22, 5, "fill-ink"))
        out.append(line(x + 55, y + 6, x + 135, y + 6, "ink", 3) + line(x + 95, y + 6, x + 95, y - 2, "ink", 3))
        out.append(text(x + 60, y + 44, "tab", "small muted", "middle") + text(x + 130, y + 44, "tab", "small muted", "middle"))
        return "".join(out)
    b.append(button(560, 170, "Pause button", "12 mm momentary, either tab"))
    b.append(poly([(330, 150), (440, 150), (440, 230), (620, 230), (620, 192)], "w w-btn", 3))
    b.append(poly([(330, 210), (420, 210), (420, 244), (690, 244), (690, 192)], "w w-gnd", 3))
    b.append(text(780, 150, "Shows up as the keyboard's Pause key", "small"))
    b.append(text(780, 166, "(gpio-key overlay, KEY_PAUSE).", "small"))
    b.append(text(780, 182, "No resistor needed.", "small"))
    b.append(button(560, 300, "Power button", "12 mm momentary, either tab"))
    b.append(poly([(330, 288), (460, 288), (460, 372), (620, 372), (620, 327)], "w w-btn", 3))
    b.append(poly([(330, 300), (440, 300), (440, 386), (690, 386), (690, 327)], "w w-gnd", 3))
    b.append(text(780, 282, "Press when off: boots.", "small"))
    b.append(text(780, 298, "Short press when on: clean shutdown", "small"))
    b.append(text(780, 314, "(the game saves first). Hold 5 s: hard off.", "small"))
    b.append(text(780, 330, "J2 has no polarity.", "small"))
    return figure(svg(1080, 410, "".join(b),
                      "The pause button between Pi pin 11 and pin 9; the power button across the Pi 5's two J2 pads."),
                  "<b>The two buttons.</b> Both are plain two-tab switches, so either tab works either way. "
                  "The pause button goes between GPIO17 (pin 11) and GND (pin 9); the Pi's own pull-up holds "
                  "the pin high until it's pressed. The power button goes across the Pi 5's J2 pads, which aren't "
                  "on the 40-pin header: solder two wires (or a 2-pin header) to them. They're next to the J5 RTC "
                  "battery socket, near the USB-C end of the board.",
                  900, "buttons")


# ---------------------------------------------------------------------------------------
# 8. case layout (from the CAD)
def fig_layout():
    s = 3.2
    pad = 40
    W, D = E.W, E.D
    sw, sh = int(W * s + 2 * pad + 220), int(D * s + 2 * pad + 40)

    def M(x, y):
        return pad + (x + W / 2) * s, pad + (D / 2 - y) * s

    b = []
    x0, y0 = M(-W / 2, D / 2)
    b.append(f'<rect x="{x0:.1f}" y="{y0:.1f}" width="{W * s:.1f}" height="{D * s:.1f}" rx="{24 * s:.1f}" class="case"/>')
    b.append(text(M(0, -D / 2)[0], M(0, -D / 2)[1] + 26, "FRONT (where she sits)", "small muted", "middle"))
    b.append(text(M(0, D / 2)[0], M(0, D / 2)[1] - 12, "BACK: rear port window, power button", "small muted", "middle"))
    # deck parts, dashed
    def dcircle(cx, cy, r, label=None, ly=0):
        X, Y = M(cx, cy)
        out = circle(X, Y, r * s, "deck", "6 5")
        if label:
            out += text(X, Y + ly, label, "small muted", "middle")
        return out
    b.append(dcircle(E.WELL["cx"], E.WELL["cy"], E.WELL["dia"] / 2, "record well (deck)", -E.WELL["dia"] / 2 * s + 16))
    b.append(dcircle(E.DISH["cx"], E.DISH["cy"], E.DISH["dia"] / 2))
    b.append(dcircle(E.DISH["cx"], E.DISH["cy"], P["ring24"][1] / 2))
    b.append(dcircle(E.DISH["cx"], E.DISH["cy"], P["ring12"][1] / 2))
    X, Y = M(E.DISH["cx"], E.DISH["cy"] + P["ring24"][1] / 2)
    b.append(text(X, Y - 8, "token dish + both LED rings (deck)", "small muted", "middle"))
    b.append(dcircle(E.PAUSE["x"], E.PAUSE["y"], E.PAUSE["cap_d"] / 2, "pause", 4))
    # disc reader (deck)
    X1, Y1 = M(E.WELL["cx"] - bw / 2, E.WELL["cy"] + bh / 2)
    b.append(f'<rect x="{X1:.1f}" y="{Y1:.1f}" width="{bw * s:.1f}" height="{bh * s:.1f}" class="deck-part" stroke-dasharray="6 5"/>')
    b.append(text(X1 + bw * s / 2, Y1 + bh * s / 2 + 4, "disc reader", "small", "middle"))
    # Pi
    pw, pdp = P["pi"][0], P["pi"][1]
    X1, Y1 = M(E.PI_SD_EDGE_X - pw, E.PI_PORT_EDGE_Y)
    b.append(f'<rect x="{X1:.1f}" y="{Y1:.1f}" width="{pw * s:.1f}" height="{pdp * s:.1f}" rx="6" class="pi-top"/>')
    b.append(text(X1 + pw * s / 2, Y1 + 80, "Raspberry Pi 5", "label on-dark", "middle"))
    gx, gy, gl, gw = P["pi_gpio"]
    hx1, hy1 = M(E.PI_SD_EDGE_X - gx - gl / 2, E.PI_PORT_EDGE_Y - gy + gw / 2)
    b.append(f'<rect x="{hx1:.1f}" y="{hy1:.1f}" width="{gl * s:.1f}" height="{gw * s:.1f}" class="hdr-strip"/>')
    p1 = M(*pin_xy(1))
    b.append(circle(p1[0], p1[1], 3.4, "fill-acc"))
    b.append(text(p1[0], p1[1] + 18, "pin 1", "small on-dark", "middle"))
    for nm, off in (("USB-C", P["pi_ports"]["usbc"]), ("HDMI0", P["pi_ports"]["hdmi0"])):
        X, Y = M(E.PI_SD_EDGE_X - off, E.PI_PORT_EDGE_Y)
        b.append(rect(X - 12, Y - 6, 24, 10, "port", 2))
        b.append(text(X, Y + 20, nm, "small on-dark", "middle"))
    X, Y = M(E.PI_SD_EDGE_X - pw + 10, E.PI_PORT_EDGE_Y - pdp / 2)
    b.append(text(X + 4, Y, "USB", "small on-dark"))
    b.append(text(X + 4, Y + 14, "ports", "small on-dark"))
    j2 = M(E.PI_SD_EDGE_X - 6, E.PI_PORT_EDGE_Y - 5)
    b.append(circle(j2[0], j2[1], 4, "fill-acc"))
    b.append(text(j2[0] - 8, j2[1] + 4, "J2", "small on-dark", "end"))
    # hub board
    fw, fd = P["perfboard"]
    X1, Y1 = M(E.PERF[0] - fw / 2, E.PERF[1] + fd / 2)
    b.append(f'<rect x="{X1:.1f}" y="{Y1:.1f}" width="{fw * s:.1f}" height="{fd * s:.1f}" rx="4" class="perf"/>')
    b.append(text(X1 + fw * s / 2, Y1 + fd * s / 2 + 4, "hub board", "label", "middle"))
    # token reader
    tw = E.token_reader_size()[0]
    X1, Y1 = M(E.DISH["cx"] - tw / 2, E.token_reader_y() + 1.6)
    b.append(f'<rect x="{X1:.1f}" y="{Y1:.1f}" width="{tw * s:.1f}" height="{max(1.6 * s, 6):.1f}" class="pcb-red-s"/>')
    b.append(text(X1 + tw * s / 2, Y1 + 22, "token reader (stands up)", "small", "middle"))
    # power button + USB mount
    X, Y = M(E.POWER[0], E.D / 2 - E.WALLT)
    b.append(rect(X - 8, Y - 2, 16, 26 * s * 0.35, "box dev", 3))
    b.append(text(X + 14, Y + 20, "power button", "small"))
    X, Y = M(E.USB[0], -E.D / 2 + E.WALLT)
    b.append(rect(X - 16, Y - 30, 32, 30, "box dev", 3))
    b.append(text(X, Y - 36, "front USB", "small", "middle"))
    # tie anchors
    for tx, ty, along in E.TIES:
        X, Y = M(tx, ty)
        b.append(rect(X - 5, Y - 5, 10, 10, "tie", 2))
    # cable runs (top view, simplified to the routes they'd take along the floor)
    hdr = lambda ns: M(*avg([pin_xy(n) for n in ns]))
    runs = [
        ("disc", "sda", [hdr((1, 3, 5, 6)), M(30, 40), M(E.WELL["cx"] - bw / 2, E.WELL["cy"])]),
        ("token", "scl", [hdr((7, 17, 20, 29)), M(-24, 40), M(-24, 26), M(E.DISH["cx"], E.token_reader_y() + 3)]),
        ("hub", "dat", [hdr((2, 14, 19)), M(-24, 34), M(-24, 5), M(-24, -30), M(*hub_hole(18, 7))]),
        ("ring24", "5v", [M(*hub_hole(6, 0)), M(E.DISH["cx"] - 6, E.DISH["cy"] - RING_MEAN24)]),
        ("ring12", "gnd", [M(*hub_hole(10.5, 0)), M(E.DISH["cx"] + 6, E.DISH["cy"] - 29)]),
        ("pause", "btn", [hdr((9, 11)), M(30, -14), M(8, -40), M(E.PAUSE["x"], E.PAUSE["y"] + 10)]),
        ("power", "btn", [j2, M(40, 80), M(-40, 80), M(E.POWER[0], E.D / 2 - E.WALLT - 10)]),
    ]
    names = {"disc": "disc reader", "token": "token reader", "hub": "hub board", "ring24": "24-ring",
             "ring12": "12-ring", "pause": "pause", "power": "power"}
    for k, w, pts in runs:
        b.append(poly(pts, f"w w-{w}", 3.2, "1 0" if not ENDS[k][2] else "7 5"))
    # labels with cut lengths, in a list on the right
    lx = pad + W * s + 30
    b.append(text(lx, pad + 10, "Lead lengths", "title"))
    for i, (k, w, pts) in enumerate(runs):
        y = pad + 40 + i * 30
        b.append(line(lx, y - 4, lx + 26, y - 4, f"w w-{w}", 3.2, "7 5" if ENDS[k][2] else None))
        b.append(text(lx + 34, y, f"{names[k]}: {LEN[k][0]} cm", "label"))
    y = pad + 40 + len(runs) * 30 + 10
    b.append(text(lx, y, "dashed = goes up into the deck", "small muted"))
    b.append(text(lx, y + 16, "small squares = cable-tie anchors", "small muted"))
    b.append(text(lx, y + 32, "colours here only tell", "small muted"))
    b.append(text(lx, y + 48, "the runs apart", "small muted"))
    return figure(svg(sw, sh, "".join(b),
                      "Top view of the base from the CAD, showing where each part sits and the route and cut "
                      "length of each cable."),
                  "<b>Where everything sits, from the CAD (top view, to scale).</b> Solid outlines are in the base, "
                  "dashed ones are on the deck above. The lines show roughly where each cable runs, along the floor "
                  "and past the cable-tie anchors. Each lead length is the straight distance × 1.4 for routing, plus "
                  "10 cm slack for parts on the deck (so you can lift the deck and reach its plugs) or 3 cm for "
                  "parts in the base, rounded up to a length the jumper kit makes (20, 30 or 40 cm). They're "
                  "estimates: hold each lead in place before cutting or soldering.",
                  880, "layout")


# ---------------------------------------------------------------------------------------
def kit_recipe(cm, soldered_end):
    if cm <= 10:
        r = "a 10 cm jumper"
    elif cm <= 20:
        r = "a 20 cm female-female jumper"
    elif cm <= 30:
        r = "a 20 cm female-female + a 10 cm male-female plugged on as an extension"
    else:
        r = "a 20 cm female-female + a 20 cm male-female plugged on as an extension"
    if soldered_end == "one":
        r += "; cut the far plug off"
    elif soldered_end == "both":
        r += " with both plugs cut off"
    return r


def cut_list():
    rows = [
        ("1", "Pi pins 1 · 3 · 5 · 6", "Disc reader header", [("3v3", "pin 1 → VCC"), ("sda", "pin 3 → SDA"),
         ("scl", "pin 5 → SCL"), ("gnd", "pin 6 → GND")], "plug at both ends", "disc", "none", True),
        ("2", "Pi pins 17 · 7 · 29 · 20", "Token reader header", [("3v3", "pin 17 → VCC"), ("sda", "pin 7 → SDA"),
         ("scl", "pin 29 → SCL"), ("gnd", "pin 20 → GND")], "plug at both ends", "token", "none", False),
        ("3", "Pi pins 2 · 14 · 19", "Hub board J1", [("5v", "pin 2 → J1 5V"), ("gnd", "pin 14 → J1 GND"),
         ("dat", "pin 19 → J1 DATA")], "plug at both ends", "hub", "none", False),
        ("4", "Hub board J2", "24-LED ring pads", [("5v", "J2 5V → ring 5V"), ("gnd", "J2 GND → ring GND"),
         ("dat", "J2 DATA → 330 Ω → ring DIN")], "plug at the hub; soldered at the ring, resistor at the DIN pad",
         "ring24", "one", True),
        ("5", "Hub board J3", "12-LED ring pads", [("5v", "J3 5V → ring 5V"), ("gnd", "J3 GND → ring GND")],
         "plug at the hub; soldered at the ring", "ring12", "one", True),
        ("6", "24-LED ring DOUT", "12-LED ring DIN", [("dat", "DOUT → DIN")], "soldered at both ends", "chain", "both", True),
        ("7", "Pi pins 11 · 9", "Pause button tabs", [("btn", "pin 11 → either tab"), ("gnd", "pin 9 → other tab")],
         "plug at the Pi; soldered at the button, heat-shrink over each tab", "pause", "one", True),
        ("8", "Pi J2 (2-pin header you add)", "Power button tabs", [("btn", "J2 → either tab"), ("gnd", "J2 → other tab")],
         "plug on the J2 header; soldered at the button", "power", "one", False),
    ]
    out = []
    for n, a, bb, wires, ends, key, cut, deck in rows:
        cm = LEN[key][0]
        ws = "".join(f"<div><span class='chip c-{k}'></span>{esc(WIRE[k][0])}: {esc(t)}</div>" for k, t in wires)
        out.append(f"<tr><td class='mono'><b>{n}</b></td><td>{esc(a)}</td><td>{esc(bb)}</td><td>{ws}</td><td>{esc(ends)}</td>"
                   f"<td class='mono num'>{cm} cm{' *' if deck else ''}</td><td>{esc(kit_recipe(cm, cut))}, one per wire</td></tr>")
    fixed = [
        ("9", "Front USB mount", "Pi USB 3.0 ports (blue) × 2", "the mount's own 60 cm cables",
         "coil the spare in front and zip-tie it to the two floor anchors there"),
        ("10", "Pi HDMI0 (next to USB-C)", "TV", "micro-HDMI to HDMI cable", "through the rear port window"),
        ("11", "Official 27 W supply", "Pi USB-C", "the supply's own cable", "through the rear port window"),
    ]
    for n, a, bb, w, e in fixed:
        out.append(f"<tr><td class='mono'><b>{n}</b></td><td>{esc(a)}</td><td>{esc(bb)}</td><td>{esc(w)}</td>"
                   f"<td>{esc(e)}</td><td class='mono num'>-</td><td>-</td></tr>")
    return ("<div class='scroll'><table class='cut'><thead><tr><th>#</th><th>From</th><th>To</th><th>Wires</th>"
            "<th>Ends</th><th>Length</th><th>Made from your jumper kit</th></tr></thead><tbody>" + "".join(out) +
            "</tbody></table></div>"
            "<p class='note'>* goes up into the deck: it needs the extra length so the deck can be lifted about 10 cm "
            "and the plug reached before the deck comes right off. Lengths are the straight distance in the CAD × 1.4 "
            "for routing, plus slack (10 cm for the deck, 3 cm in the base), rounded up to what the kit makes. Lay "
            "each lead along its route before you cut or solder anything. Cable 1 also works as a single 20 cm "
            "jumper if you're happy for the deck to lift only about 8 cm. The jumpers are 26 AWG; that's fine here: "
            "the LEDs draw at most about 0.65 A at discd's 30% brightness cap (36 × 60 mA × 0.3).</p>")


def bom():
    have = [
        ("Raspberry Pi 5 (4 GB) + Active Cooler, official 27 W USB-C supply, micro-HDMI cable", "1 each",
         "the console", "iRasptek kit"),
        ("PN532 NFC V3 board (red)", "2 (+1 spare)", "disc reader, token reader. The bag has straight and right-angle headers",
         "ALMOCN 3-pack"),
        ("WS2812B ring, 24 LEDs (90 mm)", "1", "the time ring, halo under the deck", "have"),
        ("WS2812B ring, 12 LEDs (50 mm)", "1", "the player ring, under the dish floor", "have"),
        ("SN74AHCT125N (DIP-14) + DIP-14 socket", "1 (+4 spare)", "hub board U1: 3.3 V → 5 V LED data", "ordered with sockets"),
        ("60 × 40 mm perfboard, 20 × 14 holes", "1", "the hub board", "MECCANIXITY pack"),
        ("Male pin header, 2.54 mm", "8 pins + 2", "J1 (3), J2 (3), J3 (2) on the hub; 2 more for the Pi's J2", "Glarks kit"),
        ("0.1 µF ceramic capacitor (marked 104)", "1", "hub board C1, next to the chip", "ALLECIN kit"),
        ("1000 µF electrolytic, 10 × 17 mm, 10 V or more", "1", "hub board C2, steadies the LEDs' 5 V", "have"),
        ("330 Ω resistor (orange-orange-brown)", "1", "in the LED data line, at the 24-ring's DIN pad", "have"),
        ("12 mm momentary push button", "2", "pause (deck) and power (back wall)", "24-pack"),
        ("Dupont jumpers 10 + 20 cm, F-F and M-F", "about 25", "every lead in the cut list below", "240-piece kit"),
        ("Dual USB 3.0 flush mount", "1", "front controller ports", "have"),
    ]
    maybe = [
        ("4.7 kΩ resistor (yellow-violet-red)", "2", "only if the token reader doesn't show up on bus 2 (see section 3)"),
        ("Heat-shrink tube, 2-3 mm and 5-6 mm", "about 60 cm", "ring pads, the 330 Ω joint, button tabs, lead extensions"),
        ("Solid wire (22-24 AWG), or tinned copper wire", "about 30 cm", "the hub board's bare rails and links. "
         "Strip it for the bare ones; spare component legs do for the short ones"),
        ("Thin insulated wire (24-28 AWG)", "about 40 cm", "the hub board's insulated links I1-I8. A cut-up jumper works"),
        ("Small zip ties (2.5 mm)", "about 10", "tie the leads to the five floor anchors"),
        ("Solder (rosin core, 0.6-0.8 mm)", "", "electronics solder, not plumbing"),
    ]
    tools = ("Soldering iron at 320-350 °C with a fine tip (the one with the insert tips is fine), multimeter with a "
             "continuity beep, wire strippers (or a sharp knife and care), flush cutters, tweezers or small pliers, "
             "Blu-Tack or tape to hold parts while you solder, a lighter or hot-air gun for heat-shrink, and a "
             "fine marker.")
    r1 = "".join(f"<tr><td>{esc(a)}</td><td class='mono'>{esc(b_)}</td><td>{esc(c)}</td><td class='muted-c'>{esc(d)}</td></tr>"
                 for a, b_, c, d in have)
    r2 = "".join(f"<tr><td>{esc(a)}</td><td class='mono'>{esc(b_)}</td><td>{esc(c)}</td></tr>" for a, b_, c in maybe)
    return ("<h3>Parts</h3><div class='scroll'><table class='wide'><thead><tr><th>Part</th><th>Qty</th><th>Used for</th>"
            f"<th>From</th></tr></thead><tbody>{r1}</tbody></table></div>"
            "<h3>Also needed (check you have these)</h3><div class='scroll'><table class='wide'><thead><tr><th>Item</th>"
            f"<th>Amount</th><th>For</th></tr></thead><tbody>{r2}</tbody></table></div>"
            f"<h3>Tools</h3><p>{esc(tools)}</p>")


def fig_techniques():
    b = []
    W, Hp = 320, 250
    panels = []

    def panel(i, title, sub):
        x0, y0 = (i % 3) * W, (i // 3) * Hp
        out = [rect(x0 + 8, y0 + 8, W - 16, Hp - 16, "panel-r", 10)]
        out.append(text(x0 + 24, y0 + 34, title, "title"))
        out.append(text(x0 + 24, y0 + 52, sub, "small muted"))
        return x0, y0, "".join(out)
    # A: cut + strip + tin
    x0, y0, p = panel(0, "A · Make a soldered end", "from a jumper: cut, strip, twist, tin")
    b.append(p)
    y = y0 + 100
    b.append(rect(x0 + 24, y - 9, 40, 18, "dup", 2) + line(x0 + 64, y, x0 + 150, y, "w w-dat", 5))
    b.append(text(x0 + 150, y - 14, "✂ cut", "small", "middle"))
    b.append(line(x0 + 150, y - 8, x0 + 150, y + 8, "ink", 1.6, "3 2"))
    y = y0 + 150
    b.append(line(x0 + 40, y, x0 + 220, y, "w w-dat", 5) + line(x0 + 220, y, x0 + 256, y, "copper", 3))
    b.append(text(x0 + 238, y - 12, "3 mm", "small", "middle"))
    b.append(text(x0 + 40, y + 26, "strip 3 mm, twist the strands tight,", "small"))
    b.append(text(x0 + 40, y + 42, "then melt a little solder into them", "small"))
    b.append(text(x0 + 40, y + 58, "(tinned: shiny, stiff, no loose strands)", "small muted"))
    # B: extension
    x0, y0, p = panel(1, "B · Extend a lead", "20 cm F-F + male-female extension")
    b.append(p)
    y = y0 + 112
    b.append(line(x0 + 24, y, x0 + 120, y, "w w-sda", 5) + rect(x0 + 120, y - 9, 40, 18, "dup", 2))
    b.append(rect(x0 + 160, y - 3, 14, 6, "hdr-pin", 1) + rect(x0 + 174, y - 9, 30, 18, "dup", 2)
             + line(x0 + 204, y, x0 + 296, y, "w w-sda", 5))
    b.append(rect(x0 + 108, y - 16, 108, 32, "shrink", 6))
    b.append(text(x0 + 162, y - 24, "25 mm heat-shrink over the joint", "small", "middle"))
    b.append(text(x0 + 24, y + 46, "push the male pin all the way into the female", "small"))
    b.append(text(x0 + 24, y + 62, "plug, slide the tube over and shrink it, so the", "small"))
    b.append(text(x0 + 24, y + 78, "joint can't pull apart inside the case", "small"))
    # C: wire to a pad
    x0, y0, p = panel(2, "C · Wire to a pad", "ring pads, the Pi's J2, header legs")
    b.append(p)
    y = y0 + 120
    b.append(rect(x0 + 24, y, 270, 22, "pcb-dark", 3))
    b.append(rect(x0 + 140, y - 4, 26, 8, "pad", 2))
    b.append(poly([(x0 + 60, y - 40), (x0 + 120, y - 10), (x0 + 152, y - 6)], "w w-5v", 5))
    b.append(line(x0 + 152, y - 6, x0 + 166, y - 5, "copper", 3))
    b.append(rect(x0 + 68, y - 48, 34, 20, "shrink", 5))
    b.append(poly([(x0 + 230, y - 70), (x0 + 172, y - 10)], "iron", 7))
    b.append(text(x0 + 236, y - 74, "iron", "small"))
    b.append(text(x0 + 24, y + 46, "1 tin the pad (a small dome of solder)", "small"))
    b.append(text(x0 + 24, y + 62, "2 slide heat-shrink on the wire first", "small"))
    b.append(text(x0 + 24, y + 78, "3 hold the tinned wire on the pad, touch the", "small"))
    b.append(text(x0 + 24, y + 94, "   iron to both for 2 s, hold still while it sets", "small"))
    # D: resistor at DIN
    x0, y0, p = panel(3, "D · The 330 Ω at the 24-ring", "right on the DIN pad, so it's as close as possible")
    b.append(p)
    y = y0 + 120
    b.append(rect(x0 + 24, y - 30, 40, 70, "pcb-dark", 3))
    b.append(rect(x0 + 52, y - 4, 12, 8, "pad", 1))
    b.append(text(x0 + 30, y + 54, "DIN", "small"))
    b.append(line(x0 + 64, y, x0 + 92, y, "copper", 2.4) + rect(x0 + 92, y - 8, 46, 16, "res", 3)
             + line(x0 + 138, y, x0 + 168, y, "copper", 2.4))
    for i, c in enumerate(("#E07F1F", "#E07F1F", "#6B4423")):
        b.append(f'<rect x="{x0 + 100 + i * 9:.1f}" y="{y - 8:.1f}" width="4" height="16" fill="{c}"/>')
    b.append(line(x0 + 168, y, x0 + 290, y, "w w-dat", 5))
    b.append(rect(x0 + 78, y - 14, 108, 28, "shrink", 6))
    b.append(text(x0 + 116, y - 22, "330 Ω", "small", "middle"))
    b.append(text(x0 + 24, y + 76, "trim one leg to 5 mm, solder it on the DIN pad; twist", "small"))
    b.append(text(x0 + 24, y + 92, "the green wire round the other leg, solder, trim,", "small"))
    b.append(text(x0 + 24, y + 108, "heat-shrink over the whole resistor", "small"))
    # E: button tabs
    x0, y0, p = panel(4, "E · Button tabs", "either wire on either tab: no polarity")
    b.append(p)
    y = y0 + 66
    b.append(rect(x0 + 110, y, 80, 50, "btn-body", 6))
    for tx in (x0 + 130, x0 + 170):
        b.append(rect(tx - 5, y + 50, 10, 24, "tab", 1) + circle(tx, y + 66, 2.6, "drill"))
    b.append(poly([(x0 + 60, y + 112), (x0 + 100, y + 100), (x0 + 130, y + 74)], "w w-btn", 4.5))
    b.append(poly([(x0 + 250, y + 112), (x0 + 200, y + 100), (x0 + 170, y + 74)], "w w-gnd", 4.5))
    b.append(rect(x0 + 120, y + 54, 20, 30, "shrink", 4) + rect(x0 + 160, y + 54, 20, 30, "shrink", 4))
    b.append(text(x0 + 24, y + 130, "hook the tinned end through the tab's hole,", "small"))
    b.append(text(x0 + 24, y + 146, "solder, then shrink a 10 mm tube over each tab", "small"))
    b.append(text(x0 + 24, y + 162, "so the two can't touch", "small"))
    # F: perfboard bare + insulated
    x0, y0, p = panel(5, "F · On the hub board's solder side", "bare wire on pads; insulated links tacked on")
    b.append(p)
    y = y0 + 100
    for i in range(7):
        b.append(f'<circle cx="{x0 + 50 + i * 36:.1f}" cy="{y:.1f}" r="9" class="cu"/>')
        b.append(f'<circle cx="{x0 + 50 + i * 36:.1f}" cy="{y + 60:.1f}" r="9" class="cu"/>')
    b.append(line(x0 + 50, y, x0 + 266, y, "bare", 5))
    for i in range(7):
        b.append(circle(x0 + 50 + i * 36, y, 7, "joint-s"))
    b.append(text(x0 + 24, y + 28, "bare: lay it flat across the pads, solder every pad", "small"))
    b.append(poly([(x0 + 86, y + 60), (x0 + 120, y + 60), (x0 + 120, y + 90), (x0 + 230, y + 90), (x0 + 230, y + 60)], "ins-o", 8))
    b.append(poly([(x0 + 86, y + 60), (x0 + 120, y + 60), (x0 + 120, y + 90), (x0 + 230, y + 90), (x0 + 230, y + 60)], "w w-5v", 5))
    b.append(circle(x0 + 86, y + 60, 7, "joint") + circle(x0 + 230, y + 60, 7, "joint"))
    b.append(text(x0 + 24, y + 116, "insulated: strip 3 mm each end, melt the joint", "small"))
    b.append(text(x0 + 24, y + 132, "that's already there, push the end in, hold 2 s", "small"))
    return figure(svg(3 * W, 2 * Hp, "".join(b),
                      "Six soldering techniques used in this build: making a soldered end, extending a lead, wire to a pad, "
                      "the 330 ohm resistor at the ring, button tabs, and bare and insulated wires on the perfboard."),
                  "<b>The six joints this build uses.</b> Every soldered wire end is stripped 3 mm and tinned first (A). "
                  "Slide heat-shrink onto the wire <i>before</i> soldering; it can't go on afterwards (C, D, E). Let "
                  "each joint cool without moving it: a good one is shiny and shaped like a small volcano, a bad one "
                  "is grey and lumpy, so reheat it.",
                  900, "techniques")


def fig_pi_plugs():
    b = []
    dx, X1, yo, ye = 54, 880, 210, 266  # pin 1 at X1
    used = {1: (1, "VCC"), 3: (1, "SDA"), 5: (1, "SCL"), 6: (1, "GND"), 17: (2, "VCC"), 7: (2, "SDA"),
            29: (2, "SCL"), 20: (2, "GND"), 2: (3, "5V"), 14: (3, "GND"), 19: (3, "DATA"), 11: (7, "button"), 9: (7, "GND")}

    def px(n):
        return X1 - ((n - 1) // 2) * dx
    b.append(rect(px(29) - 46, yo - 40, px(1) - px(29) + 92, ye - yo + 80, "board", 8))
    b.append(text(px(29) - 46, yo - 74, "← pins 31-40 continue this way (all empty)", "small muted"))
    b.append(line(px(29) - 46, ye + 40, px(1) + 46, ye + 40, "ink", 3))
    b.append(text(px(1) + 50, ye + 44, "board edge (front of the case)", "small muted"))
    b.append(text(px(1) + 50, yo - 4, "toward the middle", "small muted"))
    b.append(text(px(1) + 50, yo + 12, "of the board", "small muted"))
    for n in range(1, 31):
        x, y = px(n), (yo if n % 2 else ye)
        if n in used:
            cab, sig = used[n]
            k = PIN_USE[n][0]
            b.append(rect(x - 25, y - 25, 50, 50, "dup", 3))
            b.append(circle(x, y, 12, f"f-{k} wire-end"))
            b.append(text(x, y + 4, n, "pin-n" + (" on-dark" if k in ("gnd", "sda", "dat", "btn") else ""), "middle"))
            ty = y - 36 if n % 2 else y + 46
            b.append(f'<rect x="{x - 21:.1f}" y="{ty - 13:.1f}" width="42" height="18" rx="9" class="cab-b"/>')
            b.append(text(x, ty, f"#{cab}", "tiny on-dark", "middle", weight=600))
            b.append(text(x, ty + (-22 if n % 2 else 26), sig, "tiny", "middle"))
        else:
            b.append(circle(x, y, 8, "pin idle" if n not in PIN_FREE else "pin free"))
            b.append(text(x, y + 4, n, "tiny muted", "middle"))
    b.append(text(px(1), yo - 104, "pin 1", "small", "middle", weight=600))
    b.append(line(px(1), yo - 98, px(1), yo - 62, "ink", 1.4))
    legend = [(1, "disc reader (4 plugs)"), (2, "token reader (4)"), (3, "hub board J1 (3)"), (7, "pause button (2)")]
    for i, (cab, nm) in enumerate(legend):
        x = 150 + i * 200
        b.append(f'<rect x="{x:.1f}" y="{ye + 86:.1f}" width="42" height="18" rx="9" class="cab-b"/>')
        b.append(text(x + 21, ye + 99, f"#{cab}", "tiny on-dark", "middle", weight=600))
        b.append(text(x + 50, ye + 99, nm, "small"))
    return figure(svg(1100, ye + 130, "".join(b),
                      "Close-up of Pi header pins 1 to 30 from above, showing which cable's plug goes on each of the 13 used pins."),
                  "<b>Plugging in at the Pi: pins 1-30 from above</b>, pin 1 at the right as it sits in the case. "
                  "Each black square is one Dupont plug; its colour is the wire, and the tag is the cable number from "
                  "the cut list. Push each plug straight down until it bottoms out. Dashed pins (21, 23, 24, 26) "
                  "belong to SPI0: leave them empty. Plug cable 3 last: it carries the LEDs' 5 V.",
                  880, "pi-plugs")


def fig_reader_mount():
    b = []
    # left: disc reader under the well floor, side view
    x0 = 40
    b.append(text(x0, 34, "Disc reader: under the record well, side view", "title"))
    b.append(rect(x0 + 150, 70, 330, 22, "plate", 1))
    b.append(text(x0 + 150, 63, "well floor (printed)", "small muted"))
    b.append(text(x0 + 315, 85, "flat back (antenna side) up, against the floor's ribs", "tiny", "middle"))
    b.append(rect(x0 + 190, 93, 260, 10, "pcb-red", 1))
    for cx_, w_ in ((270, 30), (330, 18), (380, 40)):
        b.append(rect(x0 + cx_, 103, w_, 9, "ic", 1))
    b.append(text(x0 + 360, 134, "chips + DIP switch face down", "small", "middle"))
    hx = x0 + 198
    b.append(rect(hx - 8, 103, 16, 14, "hdr", 1))
    b.append(poly([(hx, 93), (hx, 110), (hx - 56, 110)], "hdr-pin-l", 3))
    b.append(rect(hx - 98, 101, 40, 18, "dup", 2))
    b.append(poly([(hx - 98, 110), (hx - 140, 110), (hx - 158, 160)], "w w-sda", 4))
    b.append(text(x0, 196, "plugs point out of the edge,", "small"))
    b.append(text(x0, 212, "toward the middle of the case;", "small"))
    b.append(text(x0, 228, "the wires drop down to the Pi", "small"))
    b.append(line(hx, 120, hx + 50, 176, "ink", 1.2))
    b.append(text(hx + 54, 190, "right-angle 4-pin header,", "small"))
    b.append(text(hx + 54, 206, "plastic on the component side;", "small"))
    b.append(text(hx + 54, 222, "clip its legs flush on the back", "small"))
    b.append(text(hx + 54, 238, "so the board lies flat on the ribs", "small"))
    # right: token reader upright
    x1 = 560
    b.append(text(x1, 34, "Token reader: upright behind the slot, side view", "title"))
    b.append(rect(x1 + 40, 60, 16, 130, "plate", 1))
    b.append(text(x1 + 32, 118, "token", "small muted", "end"))
    b.append(text(x1 + 32, 134, "slot", "small muted", "end"))
    b.append(rect(x1 + 56, 250, 28, 40, "plate", 1))                    # the holder's shelf
    b.append(rect(x1 + 12, 290, 126, 11, "plate", 1))                   # its foot
    b.append(rect(x1 + 28, 301, 18, 19, "plate", 1) + rect(x1 + 108, 301, 18, 19, "plate", 1))
    b.append(rect(x1 + 62, 70, 10, 180, "pcb-red", 1))
    for y_, h_ in ((92, 14), (124, 34), (178, 18)):
        b.append(rect(x1 + 72, y_, 9, h_, "ic", 1))
    b.append(rect(x1 + 72, 217, 11, 16, "hdr", 1))
    b.append(poly([(x1 + 56, 225), (x1 + 108, 225)], "hdr-pin-l", 3))
    b.append(rect(x1 + 90, 216, 56, 18, "dup", 2))
    b.append(poly([(x1 + 146, 225), (x1 + 180, 225), (x1 + 216, 306)], "w w-scl", 4))
    b.append(text(x1 + 96, 84, "flat (antenna) side to the token,", "small"))
    b.append(text(x1 + 96, 100, "chips + DIP switch to the back", "small"))
    b.append(text(x1 + 96, 146, "two bars (not drawn) clamp", "small muted"))
    b.append(text(x1 + 96, 162, "the board's side edges", "small muted"))
    b.append(text(x1 + 200, 210, "straight 4-pin header, 4-pin edge", "small"))
    b.append(text(x1 + 200, 226, "at the bottom; plastic on the chip", "small"))
    b.append(text(x1 + 200, 242, "side, pins straight out the back", "small"))
    b.append(text(x1 + 226, 296, "holder, screwed to posts", "small muted"))
    b.append(line(x1 - 20, 320, x1 + 460, 320, "ink", 3))
    b.append(text(x1 + 460, 314, "floor", "small muted", "end"))
    return figure(svg(1080, 340, "".join(b),
                      "Side views of how each NFC reader's 4-pin header is fitted: the disc reader's points out of its edge "
                      "under the well floor; the token reader's is by its bottom edge, pointing straight out of the back."),
                  "<b>Fitting the readers' headers.</b> Set the DIP switches first (they're hard to reach later). "
                  "The disc reader slides into the rails under the well floor with its flat back up: solder a "
                  "right-angle header with its plastic on the component side, pins pointing out past the edge, and "
                  "clip the legs flush on the back. The token reader stands in its holder with its flat back to "
                  "the token: solder a straight header with its plastic on the component side, and trim the legs on the flat side "
                  "to 1.5 mm or less.",
                  900, "reader-mount")


CSS = r"""
/* Layout: a single technical column, diagrams full width with their own sideways scroll on phones */
:root {
  --bg: #F4F3EF; --panel: #FFFFFF; --fg: #1C1D21; --muted: #696862; --line: #D6D4CC;
  --acc: #B5652B;
  --board: #EFEDE6; --pi: #2F6A4D; --pcb: #B33A2E; --perf: #E7D9B9; --chip: #26272B; --deck: #8B8A84;
  --w5v: #D23A33; --w3v3: #E07F1F; --wgnd: #1C1D21; --wsda: #2C68CF; --wscl: #C99A06; --wdat: #2A944F; --wbtn: #8152C2;
  --font-display: "IBM Plex Sans Condensed", "Segoe UI", system-ui, sans-serif;
  --font-body: "IBM Plex Sans", "Segoe UI", system-ui, sans-serif;
  --font-mono: "IBM Plex Mono", ui-monospace, Consolas, monospace;
}
@media (prefers-color-scheme: dark) {
  :root:not([data-theme="light"]) {
    --bg: #15161A; --panel: #1C1D22; --fg: #E9E8E3; --muted: #9D9B94; --line: #34363C; --acc: #E08A48;
    --board: #22242A; --pi: #2F6A4D; --pcb: #A8382D; --perf: #5E5440; --chip: #0E0F11; --deck: #8B8A84;
    --w5v: #EE5E57; --w3v3: #F09A45; --wgnd: #A7A6A0; --wsda: #5E93EC; --wscl: #E2BC3A; --wdat: #45B96E; --wbtn: #A47EE0;
    color-scheme: dark;
  }
}
:root[data-theme="dark"] {
  --bg: #15161A; --panel: #1C1D22; --fg: #E9E8E3; --muted: #9D9B94; --line: #34363C; --acc: #E08A48;
  --board: #22242A; --pi: #2F6A4D; --pcb: #A8382D; --perf: #5E5440; --chip: #0E0F11; --deck: #8B8A84;
  --w5v: #EE5E57; --w3v3: #F09A45; --wgnd: #A7A6A0; --wsda: #5E93EC; --wscl: #E2BC3A; --wdat: #45B96E; --wbtn: #A47EE0;
  color-scheme: dark;
}
body { background: var(--bg); color: var(--fg); font: 15px/1.6 var(--font-body); }
.wrap { max-width: 1120px; margin: 0 auto; padding-block: 28px 64px;
  padding-left: max(16px, env(safe-area-inset-left, 0px)); padding-right: max(16px, env(safe-area-inset-right, 0px)); }
header { display: grid; gap: 6px; padding-bottom: 18px; border-bottom: 2px solid var(--fg); }
.eyebrow { font: 600 12px/1 var(--font-mono); letter-spacing: .12em; text-transform: uppercase; color: var(--acc); }
h1 { margin: 0; font: 600 40px/1.1 var(--font-display); letter-spacing: -.01em; text-wrap: balance; }
h2 { margin: 44px 0 6px; font: 600 26px/1.2 var(--font-display); text-wrap: balance; }
p { margin: 8px 0; max-width: 72ch; }
.lede { font-size: 17px; color: var(--muted); max-width: 70ch; }
nav { display: flex; flex-wrap: wrap; gap: 6px 14px; margin-top: 10px; font-size: 14px; }
nav a { color: var(--fg); text-decoration: none; border-bottom: 1px solid var(--line); }
nav a:hover { border-color: var(--acc); }
.legend { display: flex; flex-wrap: wrap; gap: 8px 18px; margin: 18px 0 4px; padding: 12px 14px; background: var(--panel);
  border: 1px solid var(--line); border-radius: 8px; font-size: 14px; }
.legend b { font-weight: 600; margin-right: 4px; }
.chip { display: inline-block; width: 22px; height: 5px; border-radius: 3px; vertical-align: middle; margin-right: 7px; }
.c-5v { background: var(--w5v); } .c-3v3 { background: var(--w3v3); } .c-gnd { background: var(--wgnd); }
.c-sda { background: var(--wsda); } .c-scl { background: var(--wscl); } .c-dat { background: var(--wdat); } .c-btn { background: var(--wbtn); }
figure { margin: 18px 0 8px; background: var(--panel); border: 1px solid var(--line); border-radius: 10px; overflow: hidden; }
.scroll { overflow-x: auto; }
.art { padding: 10px; }
figure svg { display: block; width: 100%; height: auto; font-family: var(--font-body); }
figure.photo img { display: block; width: 100%; height: auto; background: #E9E7E2; }
figcaption { padding: 12px 16px 14px; border-top: 1px solid var(--line); font-size: 14px; color: var(--muted); max-width: 100ch; }
figcaption b { color: var(--fg); }
code, .mono { font-family: var(--font-mono); font-size: .92em; }
table { border-collapse: collapse; width: 100%; font-size: 14px; background: var(--panel); }
th, td { text-align: left; vertical-align: top; padding: 8px 10px; border-bottom: 1px solid var(--line); }
th { font: 600 12px/1.3 var(--font-body); text-transform: uppercase; letter-spacing: .06em; color: var(--muted); }
td.num { white-space: nowrap; font-variant-numeric: tabular-nums; }
table.cut { min-width: 860px; }
details { margin: 10px 0; background: var(--panel); border: 1px solid var(--line); border-radius: 8px; }
summary { cursor: pointer; padding: 10px 14px; font-weight: 500; }
details table { min-width: 620px; }
.note { font-size: 13.5px; color: var(--muted); }
ol.check { padding-left: 22px; max-width: 80ch; } ol.check li { margin: 6px 0; }
.warn { border-left: 3px solid var(--acc); padding: 8px 14px; background: var(--panel); border-radius: 0 8px 8px 0; max-width: 80ch; }
:focus-visible { outline: 2px solid var(--acc); outline-offset: 2px; }
/* SVG classes */
svg text { fill: var(--fg); font-size: 13px; }
svg .title { font: 600 15px var(--font-display); }
svg .label { font-size: 13px; font-weight: 500; }
svg .small { font-size: 11.5px; }
svg .muted { fill: var(--muted); }
svg .zone-t { font: 600 11.5px var(--font-mono); letter-spacing: .08em; fill: var(--muted); }
svg .on-dark { fill: #F4F3EF; }
svg .free-t { fill: var(--acc); }
svg .pin-n { font: 600 11px var(--font-mono); }
svg .pin-num { font: 500 10.5px var(--font-mono); fill: var(--muted); }
svg .ink { stroke: currentColor; color: var(--fg); stroke-width: 2; }
svg .fill-ink { fill: var(--fg); }
svg .fill-acc { fill: var(--acc); }
svg .box { fill: var(--panel); stroke: var(--fg); stroke-width: 1.6; }
svg .box.pi { fill: var(--board); }
svg .box.dev { fill: var(--panel); }
svg .box.ext { fill: none; stroke: var(--muted); }
svg .zone { fill: none; stroke: var(--line); stroke-width: 1.6; }
svg .w { fill: none; stroke-linecap: round; }
svg .w-5v { stroke: var(--w5v); } svg .w-3v3 { stroke: var(--w3v3); } svg .w-gnd { stroke: var(--wgnd); }
svg .w-sda { stroke: var(--wsda); } svg .w-scl { stroke: var(--wscl); } svg .w-dat { stroke: var(--wdat); } svg .w-btn { stroke: var(--wbtn); }
svg .f-5v { fill: var(--w5v); } svg .f-3v3 { fill: var(--w3v3); } svg .f-gnd { fill: var(--wgnd); }
svg .f-sda { fill: var(--wsda); } svg .f-scl { fill: var(--wscl); } svg .f-dat { fill: var(--wdat); } svg .f-btn { fill: var(--wbtn); }
svg .f-idle { fill: var(--board); stroke: var(--muted); }
svg .pin { stroke: var(--fg); stroke-width: 1.4; }
svg .pin.idle { fill: var(--panel); stroke: var(--muted); }
svg .pin.free { fill: var(--panel); stroke: var(--acc); stroke-width: 2; stroke-dasharray: 3 2; }
svg .pin-tag { stroke: var(--fg); stroke-width: 1.2; }
svg .board { fill: var(--board); stroke: var(--line); stroke-width: 1.4; }
svg .pcb-red { fill: var(--pcb); stroke: none; }
svg .pcb-red-s { fill: var(--pcb); }
svg .antenna { fill: none; stroke: #F4F3EF; stroke-opacity: .5; stroke-width: 1.4; }
svg .pad { fill: #D9B45A; stroke: #8A6A1E; stroke-width: 1; }
svg .dip { fill: #1D4FA8; }
svg .dip-slot { fill: #0D2A5E; }
svg .dip-lever { fill: #F4F3EF; }
svg .res { fill: #D9B98A; stroke: var(--fg); stroke-width: 1.4; }
svg .ic { fill: var(--chip); stroke: var(--fg); stroke-width: 1.4; }
svg .notch { fill: var(--panel); stroke: var(--fg); stroke-width: 1.4; }
svg .notch-l { fill: var(--perf); stroke: var(--fg); stroke-width: 1.4; }
svg .conn { fill: var(--panel); stroke: var(--fg); stroke-width: 1.4; stroke-dasharray: 5 4; }
svg .perf { fill: var(--perf); stroke: var(--fg); stroke-width: 1.4; }
svg .hole { fill: var(--bg); stroke: #8C7A52; stroke-width: .8; }
svg .peg { fill: none; stroke: var(--fg); stroke-width: 1.6; }
svg .link { stroke-opacity: .9; }
svg .socket { fill: none; stroke: var(--fg); stroke-width: 2; }
svg .u-pin { fill: #C9CCD2; stroke: var(--fg); stroke-width: 1; }
svg .hdr { fill: #2A2B2F; stroke: #C9CCD2; stroke-width: 1; }
svg .cer { fill: #D9A441; stroke: var(--fg); stroke-width: 1.2; fill-opacity: .85; }
svg .elec { fill: #2C3E7A; fill-opacity: .25; stroke: #2C3E7A; stroke-width: 2; }
svg .stripe { stroke: #C9CCD2; stroke-width: 8; }
svg .leg { fill: #C9CCD2; stroke: var(--fg); stroke-width: 1; }
svg .ring-pcb { fill: #1E1F23; stroke: #6A6C72; stroke-width: 1.2; }
svg .ring-hole { fill: var(--panel); }
svg .led { fill: #F2EEE2; stroke: #8E8A7C; stroke-width: 1; }
svg .case { fill: none; stroke: var(--fg); stroke-width: 2.4; }
svg .deck { fill: none; stroke: var(--deck); stroke-width: 1.4; }
svg .deck-part { fill: var(--pcb); fill-opacity: .18; stroke: var(--pcb); stroke-width: 1.6; }
svg .pi-top { fill: var(--pi); }
svg .hdr-strip { fill: #2A2B2F; }
svg .port { fill: #C9CCD2; stroke: var(--fg); stroke-width: 1; }
svg .tie { fill: none; stroke: var(--muted); stroke-width: 1.4; }

/* build guide */
h3 { margin: 26px 0 6px; font: 600 19px/1.3 var(--font-display); }
.step { margin: 26px 0 10px; padding-top: 6px; border-top: 1px solid var(--line); }
.step h3 { display: flex; align-items: center; gap: 10px; margin-top: 14px; }
.step-n { display: inline-grid; place-items: center; width: 30px; height: 30px; border-radius: 50%; background: var(--acc); color: #fff; font: 600 15px var(--font-mono); flex: none; }
.step-body ol { padding-left: 22px; max-width: 84ch; } .step-body li { margin: 6px 0; }
table.wide { min-width: 760px; }
td.muted-c { color: var(--muted); }
svg .tiny { font-size: 10px; }
svg .halo-t, svg .pnum { paint-order: stroke; stroke: var(--perf); stroke-width: 3.5px; stroke-linejoin: round; }
svg .pnum { font: 600 11px var(--font-mono); fill: var(--fg); }
svg .grid-n { font: 500 10.5px var(--font-mono); fill: var(--muted); }
svg .cu { fill: #C9A15A; stroke: #8A6A1E; stroke-width: .8; }
svg .drill { fill: var(--bg); }
svg .peghole { fill: var(--bg); stroke: var(--fg); stroke-width: 1.6; }
svg .halo { stroke: var(--acc); stroke-opacity: .38; fill: none; stroke-linecap: round; stroke-linejoin: round; }
svg .halo-box { fill: none; stroke: var(--acc); stroke-width: 3.5; stroke-opacity: .85; stroke-dasharray: 7 4; }
svg .halo-dot { fill: var(--acc); fill-opacity: .35; }
svg .tag { fill: var(--panel); stroke-width: 1.8; }
svg .tag-i { stroke-dasharray: 3 2; }
svg .s-5v { stroke: var(--w5v); } svg .s-gnd { stroke: var(--wgnd); } svg .s-dat { stroke: var(--wdat); }
svg .tag-t { font: 600 10.5px var(--font-mono); }
svg .pen { font: 700 15px var(--font-display); fill: var(--acc); letter-spacing: .1em; }
svg .pen-t { fill: var(--acc); }
svg .pen-ring { fill: none; stroke: var(--acc); stroke-width: 2.4; }
svg .ghost { fill: none; stroke: var(--muted); stroke-width: 1.4; stroke-dasharray: 5 4; }
svg .joint { fill: #D5D8DD; stroke: #7E838B; stroke-width: 1.2; }
svg .joint-s { fill: #D5D8DD; stroke: #7E838B; stroke-width: .8; }
svg .bare { stroke: #B9BDC4; fill: none; stroke-linecap: round; stroke-linejoin: round; }
svg .ins-o { stroke: var(--fg); fill: none; stroke-linecap: round; stroke-linejoin: round; }
svg .hdr-pin { fill: #D9B45A; stroke: none; }
svg .hdr-pin-l { stroke: #D9B45A; fill: none; }
svg .leg-l { stroke: #9AA0A8; }
svg .lab-5v { fill: var(--w5v); } svg .lab-gnd { fill: var(--fg); } svg .lab-dat { fill: var(--wdat); }
svg .elec-top { fill: #2C3E7A; fill-opacity: .28; stroke: #2C3E7A; stroke-width: 2; }
svg .elec-side { fill: #2C3E7A; stroke: var(--fg); stroke-width: 1.2; }
svg .stripe-side { fill: #C9CCD2; }
svg .dimple { fill: #5A5B60; }
svg .socket-s { fill: #3A3B40; stroke: var(--fg); stroke-width: 1; }
svg .standoff { fill: var(--deck); fill-opacity: .5; stroke: var(--fg); stroke-width: 1; }
svg .ins-flat { fill: var(--w5v); fill-opacity: .7; }
svg .dup { fill: #222327; stroke: #5C5E64; stroke-width: 1; }
svg .wire-end { stroke: #222327; stroke-width: 1.5; }
svg .cab-b { fill: var(--acc); }
svg .panel-r { fill: none; stroke: var(--line); stroke-width: 1.4; }
svg .copper { stroke: #C98A3E; }
svg .shrink { fill: #1E1F23; fill-opacity: .35; stroke: var(--fg); stroke-width: 1; stroke-dasharray: 3 2; }
svg .pcb-dark { fill: #1E1F23; }
svg .iron { stroke: #8A8E96; stroke-linecap: round; }
svg .btn-body { fill: #3A3B40; stroke: var(--fg); stroke-width: 1.2; }
svg .tab { fill: #C9CCD2; stroke: var(--fg); stroke-width: 1; }
svg .plate { fill: var(--deck); fill-opacity: .35; stroke: var(--fg); stroke-width: 1.2; }

/* breadboard + parts */
svg .bb-body { fill: #F1EFE8; stroke: #C9C5B8; stroke-width: 1.4; }
svg .bb-channel { fill: #DCD8CC; }
svg .bb-hole { fill: #3A3A3C; }
svg .bb-red { stroke: #D23A33; } svg .bb-blue { stroke: #2C68CF; }
svg .bb-red-t { fill: #D23A33; font-size: 15px; } svg .bb-blue-t { fill: #2C68CF; font-size: 15px; }
svg .bb-print { fill: #8A877C; font: 500 10px var(--font-mono); }
svg .bb-ink { fill: #1C1D21; paint-order: stroke; stroke: #F1EFE8; stroke-width: 3px; }
svg .bb-pnum { fill: #1C1D21; font: 600 9.5px var(--font-mono); paint-order: stroke; stroke: #F1EFE8; stroke-width: 3px; }
svg .pi-pcb { fill: #2F6A4D; }
svg .jw-o { stroke: #15161A; stroke-opacity: .55; }
svg .jw { stroke-linecap: round; }
svg .jw-tip { fill: #C9CCD2; stroke: #6E737B; stroke-width: 1; }
svg .leg-m { fill: #C9CCD2; stroke: #7E838B; stroke-width: .8; }
svg .leg-m-l { stroke: #B9BDC4; }
svg .chip-body { fill: #1D1E22; stroke: #6A6C72; stroke-width: 1.2; }
svg .chip-notch { fill: #3A3B40; stroke: #000; stroke-width: 1; }
svg .chip-dot { fill: #45464C; }
svg .chip-print { fill: #A9ABB1; font-family: var(--font-mono); font-weight: 500; }
svg .cer-d { fill: #E0A93B; stroke: #8E6417; stroke-width: 1.2; }
svg .cer-print { fill: #3B2A08; font: 700 9px var(--font-mono); }
svg .cer-print-l { fill: #3B2A08; font: 700 18px var(--font-mono); }
svg .elec-can { fill: #2C3E7A; stroke: #1A2550; stroke-width: 1.4; }
svg .elec-stripe { fill: #C9CCD2; }
svg .vent { stroke: #9AA3C7; }
svg .tag-s { font: 600 9px var(--font-mono); }
svg .socket-d { fill: #2A2B2F; stroke: #000; stroke-width: 1; }
svg .panel-hole { fill: var(--panel); }
svg .socket-hole { fill: #C9A15A; }
svg .snap { stroke: #5C5E64; }
svg .btn-cap { fill: #D23A33; stroke: var(--fg); stroke-width: 1; }
svg .btn-flange, svg .btn-thread, svg .btn-nut { fill: #B9BDC4; stroke: var(--fg); stroke-width: 1; }
svg .btn-nut { fill: #9AA0A8; }
svg .thread-l { stroke: #7E838B; }
"""


def hub_section():
    s = []
    s.append(hub_step(1, "Mark the board", "top", ("mark",), (),
        "<ol><li>Count the holes: 20 across and 14 down. Columns are numbered 1-20 from the left, rows lettered "
        "A-N from the back. Every hole below is named row-column, for example <b>F-13</b>.</li>"
        "<li>Both sides have pads; pick one as the component side.</li>"
        "<li>On that side, write <b>BACK</b> along the edge by row A and <b>PI</b> along the edge by column 20. "
        "Every drawing here and the case use that orientation.</li>"
        "<li>Put a dot next to hole F-13: pin 1 of the chip goes there.</li></ol>",
        "The blank board, component side up, with BACK and PI marked and F-13 dotted."))
    s.append(hub_step(2, "Fit the DIP-14 socket (U1)", "top", ("mark", "U1"), ("U1",),
        "<ol><li>Push the socket into rows F and I, columns 7-13: 14 legs in F-7 to F-13 and I-7 to I-13.</li>"
        "<li>Turn it so its <b>notch faces column 20</b> (the PI edge). Pin 1 is then in F-13, and the pins "
        "count 1-7 leftward along row F and 8-14 rightward along row I.</li>"
        "<li>Don't solder yet: steps 3 and 4 put the rest in, and then you solder everything at once in step 5. "
        "Tape it down so it can't fall out when you turn the board over.</li>"
        "<li>The chip itself goes in last (step 9).</li></ol>",
        "The socket in rows F and I, columns 7-13, notch toward column 20, pin 1 in F-13."))
    s.append(hub_step(3, "Fit the three headers (J1, J2, J3)", "top", ("U1", "J"), ("J",),
        "<ol><li>Snap off two 3-pin strips and one 2-pin strip from the header strip. Bend them gently along "
        "the groove; pliers help.</li>"
        "<li>The <b>short end</b> of the pins goes through the board; the long pins stand up from the component side.</li>"
        "<li><b>J2</b> (24-LED ring): A-6 = 5V, A-7 = GND, A-8 = DATA. <b>J3</b> (12-LED ring): A-11 = GND, A-12 = 5V. "
        "<b>J1</b> (from the Pi): G-19 = GND, H-19 = DATA, I-19 = 5V.</li>"
        "<li>Write 5 / G / D next to each pin with the marker. These labels are all you'll see when you plug "
        "the cables in.</li></ol>",
        "J2 along row A at columns 6-8, J3 at A-11 and A-12, J1 down column 19 at rows G-I."))
    s.append(hub_step(4, "Fit the two capacitors (C1, C2)", "top", ("U1", "J", "C"), ("C",),
        "<ol><li><b>C1</b> (0.1 µF, marked 104): legs into F-14 and I-14, beside pins 1 and 14. Either way round. "
        "Bend the legs so the body sits close to the board.</li>"
        "<li><b>C2</b> (1000 µF): the <b>striped side (−, the shorter leg) into C-18</b> and the long leg (+) "
        "into C-20. It stands upright, pushed right down to the board.</li>"
        "<li>C2 the wrong way round will get hot and can burst. Check the stripe faces column 18 before "
        "soldering.</li></ol>",
        "C1 between F-14 and I-14; C2 standing in C-18 (stripe, −) and C-20 (+)."))
    s.append(hub_step(5, "Turn the board over and solder every leg", "bottom", ("U1", "J", "C", "joints"), ("joints",),
        "<ol><li>Turn the board over sideways like a page. Row A stays at the back; column 20 is now on your "
        "<b>left</b>. All the following drawings show this side.</li>"
        "<li>Solder the socket's two opposite corners first (F-13 and I-7). Check the socket sits flat, then "
        "solder the other 12. Then the 8 header pins, then C1 and C2. That's 26 joints, ringed here.</li>"
        "<li>Clip C1's and C2's legs about 1.5 mm from the board, and keep the clippings: they make good short "
        "bare links in step 6.</li></ol>",
        "Solder side, mirrored: the 26 leg joints. U1's pin numbers are shown so you can find pin 1 from this side."))
    s.append(hub_step(6, "Lay the 11 bare wires (B1-B11)", "bottom", ("U1", "J", "C", "joints", "bare"), ("bare",),
        "<ol><li>Bare wire is tinned wire or stripped solid wire; component-leg clippings do for the short ones. "
        "Cut each to the length in the table below, straighten it, and lay it flat along its row or column of pads.</li>"
        "<li>Solder its two ends first, then <b>every pad it lies on</b>. Do the long ones first: B1 (GND rail, "
        "row C), B2 (5V rail, row L), B3 (5V bus, column 20).</li>"
        "<li>B6 and B10 bend round a corner. Make the bend with pliers before you lay them.</li>"
        "<li>The line through each bare wire shows its net: black = GND, red = 5V.</li></ol>"
        + hub_wire_table(BARE, False),
        "Solder side with the 11 bare wires: the GND rail along row C, the 5V rail along row L and up column 20, and the short drops from each pin."))
    s.append(hub_step(7, "Add the 8 insulated links (I1-I8)", "bottom", ("U1", "J", "C", "joints", "bare", "insul"), ("insul",),
        "<ol><li>These cross a bare wire or another link, so they must be insulated: thin solid wire, or a piece "
        "of a cut-up jumper.</li>"
        "<li>Cut each to the length in the table. Strip 3 mm at each end and tin it.</li>"
        "<li>Lay it along the route drawn. It's only soldered at its two ends: melt the joint already on that "
        "pad, push the tinned end in, and hold it still for 2 s.</li>"
        "<li>Keep every link flat against the board; there's only 5 mm to the floor (see the side view). A dab "
        "of hot glue or a strip of tape holds the long ones (I1, I4, I5) down.</li>"
        "<li>I3, I6 and I7 run under the socket, between its pins: lay them first, before I1 and I2, "
        "and make sure their bare ends touch only their own two pads.</li></ol>"
        + hub_wire_table(INSUL, True),
        "Solder side, finished: the 8 insulated links added, two data links and six power links."))
    s.append(f"""<section class="step" id="hub-step-8"><h3><span class="step-n">8</span>Check it with the multimeter (chip still out)</h3>
<div class="step-body"><ol>
<li>Look at every joint with a light behind the board. Look for solder bridging two pads that aren't joined in the
drawing, above all round the socket and the headers.</li>
<li>Continuity mode, probe to probe: <b>J1 5V to J1 GND must not beep.</b> Nor J2 5V to J2 GND, nor J3 5V to J3 GND.
If any beeps, there's a short: find it before you go on.</li>
<li>Then beep every hole in each row of this table to the first one in that row. Each must beep, and none may beep
to a hole in another row. Use the socket's pin holes from the solder side.</li>
</ol>{hub_beep_table()}</div></section>""")
    s.append(hub_step(9, "Fit the chip and mount the board", "top", ("U1", "J", "C", "chip"), ("chip",),
        "<ol><li>A new chip's legs splay outward. Roll each row gently on the table until they're square to the body.</li>"
        "<li>Line up the chip's notch (or the dot by pin 1) with the socket's notch, toward column 20. Press it "
        "in evenly with your thumb. Check no leg folded under.</li>"
        "<li>Set the board on the four corner posts in the base, component side up, J1 toward the Pi, and screw it "
        "down with four M2 × 6 screws. They cut their own thread in the plastic: stop when they're snug.</li>"
        "<li>Plugs: cable 3 from the Pi onto J1, cable 4 (24-ring) onto J2, cable 5 (12-ring) onto J3, each "
        "wire on the pin you marked for it.</li></ol>",
        "The finished component side: the 74AHCT125 seated with its notch toward column 20."))
    return "\n".join(s)


def page():
    legend = "".join(f"<span><span class='chip c-{k}'></span><b>{esc(c)}</b>{esc(sig)}</span>" for k, (c, sig) in WIRE.items())
    pin_rows = "".join(
        f"<tr><td class='mono'>{n}</td><td class='mono'>{esc(PIN_NAMES[n])}</td>"
        f"<td><span class='chip c-{PIN_USE[n][0]}'></span>{esc(WIRE[PIN_USE[n][0]][0])}</td><td>{esc(PIN_USE[n][1])}</td></tr>"
        for n in sorted(PIN_USE))
    return f"""<title>Domino Wiring</title>
<meta name="claude:viewport-fit-sides" content="cover">
<link rel="preconnect" href="https://fonts.googleapis.com">
<link rel="preconnect" href="https://fonts.gstatic.com" crossorigin>
<link rel="stylesheet" href="https://fonts.googleapis.com/css2?family=IBM+Plex+Mono:wght@400;500;600&family=IBM+Plex+Sans+Condensed:wght@600&family=IBM+Plex+Sans:wght@400;500;600&display=swap">
<style>{CSS}</style>
<div class="wrap">
<header>
  <span class="eyebrow">Domino · disc console · wiring and build</span>
  <h1>Wiring the Domino</h1>
  <p class="lede">Step-by-step instructions for every wire and solder joint inside the case. Pins match
  <code>deploy/WIRING.md</code>, <code>deploy/setup-pi.sh</code> and <code>discd.toml</code>; part positions and
  cable lengths come from the CAD.</p>
  <nav><a href="#bom">0 Parts</a><a href="#overview">1 System</a><a href="#header">2 Pi header</a>
  <a href="#readers">3 Readers</a><a href="#hub-circuit">4 Hub circuit</a><a href="#breadboard">4b Breadboard</a><a href="#hub-build">5 Hub build</a>
  <a href="#rings">6 LED rings</a><a href="#buttons">7 Buttons</a><a href="#techniques">8 Joints</a>
  <a href="#layout">9 In the case</a><a href="#cuts">10 Cut list</a><a href="#order">11 Assembly</a><a href="#checks">12 Checks</a></nav>
</header>
<div class="legend">{legend}</div>
<p class="note">The colours are a suggestion. Any colours work, but one code makes every check quicker. The jumper
kit's ribbons peel apart into single wires of each colour.</p>
<p class="warn"><b>Safety.</b> Do all the soldering and wiring with the Pi unplugged. Power up only after the
checks in section 12. The iron is hot enough to burn and melts the printed case at a touch.</p>

<h2 id="bom">0. What you need</h2>
{bom()}

<h3>What the parts look like</h3>
{fig_components()}

<h2>1. The whole system</h2>
{fig_overview()}

<h2>2. The Pi's header</h2>
{fig_header()}
<div class="scroll"><table><thead><tr><th>Pin</th><th>Pi name</th><th>Wire</th><th>Goes to</th></tr></thead><tbody>{pin_rows}
<tr><td class='mono'>J2</td><td class='mono'>PWR BTN</td><td><span class='chip c-btn'></span>Purple + <span class='chip c-gnd'></span>Black</td><td>power button (not on the 40-pin header)</td></tr>
</tbody></table></div>
{fig_pi_plugs()}

<h2>3. NFC readers</h2>
{fig_readers()}
{fig_reader_mount()}
<ol class="check">
<li>Set the DIP switches on both boards: <b>1 ON, 2 OFF</b>. A small screwdriver pushes them.</li>
<li>Solder each board's 4-pin header as drawn above. Plastic on the component side; the I2C header is the 4-pin
one, not the 8-pin one. Check the order printed beside it; it's usually GND, VCC, SDA, SCL.</li>
<li>Cable 1 goes to the disc reader and cable 2 to the token reader. VCC goes to a <b>3V3</b> pin (1 or 17), never to 5V.</li>
</ol>
<p class="note">The token reader's parts and pins face the open back of its holder, and the CAD's clash check includes
them at 4 mm tall. Test print 07 checks it with a real board before you print the base.</p>

<h2>4. Hub board: circuit</h2>
{fig_hub_circuit()}
<p class="note">Section 5's layout puts exactly this circuit on the board: <code>wiring_page.py</code> checks every
connection against it (each net joined, no two nets touching) before it writes this page.</p>

<h2 id="breadboard">4b. Hub circuit on a breadboard</h2>
<p>The same circuit on a solderless breadboard. Use it to test the LED rings, the chip and the Pi's data line
before you solder the hub board. The case takes the 60 × 40 mm perfboard (section 5); a half-size breadboard
(about 83 × 55 mm) doesn't fit on its posts. Nothing here is soldered except the ring leads, which you make once
and reuse on the perfboard.</p>
{fig_breadboard()}
<ol class="check">
<li><b>Lay the board down</b> with column 1 on the left and row a at the top. Find the + and − markings on its rails.
The drawing has − on the outside of each rail pair; if yours is the other way round, swap which rail row each
jumper goes to, and keep red on + and black on −.</li>
<li><b>U1, the 74AHCT125:</b> roll its legs square on the table. Turn it so the <b>notch points left</b>, toward
column 1. Pin 1 (by the dot) then sits bottom-left. Push it in across the centre channel: pins 1-7 into f10-f16,
pins 14-8 into e10-e16. Press evenly with your thumb.</li>
<li><b>Top jumpers W1-W5,</b> from row a to the top rails: three red to + (W1, W2, W4) and two black to − (W3, W5).
Use short male-male jumpers, or bent solid wire.</li>
<li><b>Bottom jumpers W6-W9,</b> from row j to the bottom rails: W7 red to +, and W6, W8 and W9 black to −.</li>
<li><b>Rail links W15 and W16:</b> top + to bottom + at column 29, and top − to bottom − at column 30. Without them,
the top rails are dead.</li>
<li><b>C1</b> (104) across the two top rails at column 9, next to the chip. Either way round.</li>
<li><b>C2</b> (1000 µF) across the bottom rails at column 6, near where the Pi's 5 V comes in: long leg (+) in the
+ rail, striped leg (−) in the − rail. Bend the legs so it stands upright over both rails.</li>
<li><b>Headers:</b> a 3-pin strip (J2) into i20, i21, i22 and a 2-pin strip (J3) into i27, i28, long pins up. Then the
jumpers W11-W14 to the rails, and <b>W10</b> (green) from h12 to h22: that carries the 5 V data out to J2.</li>
<li><b>Ring leads</b> (made as in section 6): cable 4 onto J2 (i20 5V, i21 GND, i22 DATA) and cable 5 onto J3
(i27 5V, i28 GND).</li>
<li><b>Pi leads, with the Pi switched off:</b> three male-female jumpers, female end on the Pi. Pin 19 (green) to g11,
pin 14 (black) to the bottom − rail, and last, pin 2 (red) to the bottom + rail.</li>
<li><b>Before powering up:</b> with the multimeter, the bottom + rail to the bottom − rail must not beep. Then plug the
Pi in and start discd: the dish's dot should start circling. If nothing lights, check W10, pin 19's lead into g11,
and the rail links.</li>
</ol>
{photo("renders/bb.jpg", "Rendered photo of the breadboard test: the 74AHCT125 across the channel, short red and black jumpers to the rails, C2 standing over the bottom rails, three leads from the Pi on the left and the LED-ring leads plugged onto J2 and J3.",
 "<b>The breadboard, built (rendered).</b> The same holes as the drawing above. The short jumpers are shown as pre-cut solid wire lying flat. Male-male Dupont jumpers work just as well, but they loop up off the board. The Pi's three leads come in from the left; the ring leads leave to the right.", "photo-bb")}
{bb_jumper_table()}

<h2 id="hub-build">5. Hub board: build it, step by step</h2>
<p>The parts, where they go and which way round:</p>
{hub_parts_table()}
{hub_section()}
{fig_hub_side()}
<h3 id="hub-photos">What the finished hub board looks like</h3>
{photo("renders/perf_top.jpg", "Rendered photo of the finished hub board, component side: the 74AHCT125 in its socket, C1, the tall blue 1000 µF capacitor at the back right, and the three headers.",
 "<b>Component side, finished (step 9).</b> Rendered in Blender from exactly the layout above. Seen from the front: J2 and J3 stand along the back edge, J1 down the Pi side on the right, and C2 at the back-right corner, its stripe toward the chip. The chip's notch faces J1, so its printing reads upside down from here; that's correct.", "photo-top")}
{photo("renders/perf_bottom.jpg", "Rendered photo of the hub board's solder side: bare tinned rails and drops, the eight coloured insulated links, and a solder joint on every leg.",
 "<b>Solder side, finished (step 7), turned over sideways like a page.</b> Column 20 is now on the left. The silver lines are the bare wires (B1-B11), soldered at every pad they cross. The coloured ones are the insulated links (I1-I8), soldered only at their ends: red for 5V, black for GND, green for data. Your board may be a different colour; the hole pattern is what matters.", "photo-bottom")}

<h2>6. LED rings</h2>
{fig_rings()}
<ol class="check">
<li>Do this before the rings go into the deck. Make cable 4 (3 wires) and cable 5 (2 wires): jumpers with the far
plug cut off (technique A).</li>
<li><b>24-ring:</b> red to its 5V pad, black to GND (technique C). Solder the <b>330 Ω onto the DIN pad</b>, then
the green wire to the resistor's other leg, with heat-shrink over it (technique D).</li>
<li><b>Chain (cable 6):</b> 10 cm of green, from the 24-ring's DOUT pad to the 12-ring's DIN pad.</li>
<li><b>12-ring:</b> red to 5V, black to GND (cable 5). Its DOUT stays empty.</li>
<li>Lead the wires off toward the front, as the CAD expects, so they come out between the dish's arms.</li>
</ol>

<h2>7. Buttons</h2>
{fig_buttons()}
<ol class="check">
<li><b>Pause:</b> fit the button in the deck's bracket first, then solder cable 7 to its two tabs (technique E). Either wire goes on either tab.</li>
<li><b>Power:</b> before the Pi goes into the case, solder a 2-pin header into the Pi 5's <b>J2</b> holes. They're
next to the J5 battery socket; look for the "J2" printed on the board. Solder from underneath with a quick, clean
joint. Then solder cable 8 to the power button's tabs, and plug its other end onto J2 once the button is in the
back wall.</li>
</ol>

<h2>8. How to make each kind of joint</h2>
{fig_techniques()}

<h2>9. Where it all goes in the case</h2>
{fig_layout()}

<h2 id="cuts">10. Cut list</h2>
{cut_list()}

<h2 id="order">11. Assembly order</h2>
<ol class="check">
<li><b>On the bench:</b> set both reader switches and solder their headers (section 3). Build the hub board
(section 5, steps 1-8, chip still out). Make all eight leads (section 10). Solder the ring leads and the
330 Ω (section 6). Solder the 2-pin header into the Pi's J2.</li>
<li><b>Deck:</b> follow <code>cad/README.md</code> steps 2-3 (pause button, rings, dish, disc reader). Solder cable 7
to the pause button. Plug cable 1 onto the disc reader. Gather the deck's leads (cables 1, 4, 5, 7) and lead them
out at the front of the dish and well.</li>
<li><b>Base:</b> fit the Pi, the token reader (with cable 2 plugged on), the hub board (fit the chip now, step 9)
and the power button with cable 8 soldered on.</li>
<li><b>Plug in at the base:</b> cable 2 onto Pi pins 17, 7, 29, 20; cable 8 onto J2; cable 3 between J1 and Pi pins
2, 14, 19.</li>
<li><b>Join the deck:</b> hold the deck tilted up beside the base. Plug cable 1 onto Pi pins 1, 3, 5, 6, cable 7 onto
pins 11 and 9, cable 4 onto J2 and cable 5 onto J3. Check each plug against the drawings in sections 2 and 5.</li>
<li><b>Tidy:</b> zip-tie the base's leads to the floor anchors (section 9), leaving the deck's leads free to lift
with it. Coil the USB cables in front. Then run the checks below <i>before</i> closing the case.</li>
</ol>

<h2 id="checks">12. Checks</h2>
<p><b>Before power, with a multimeter</b> (Pi unplugged):</p>
<ol class="check">
<li>Hub board: the step 8 checks, if you haven't done them yet.</li>
<li>At the Pi end of cable 3: pin 2's plug to pin 14's plug must not beep (5V to GND).</li>
<li>Each reader cable: VCC goes to pin 1 or 17 (3V3), never to 2 or 4 (5V).</li>
<li>Pause cable: pin 11 to pin 9 beeps only while the button is held.</li>
<li>Power button: the two J2 pins beep only while the button is held.</li>
</ol>
<p><b>Then power up</b> with the official 27 W supply:</p>
<ol class="check">
<li><code>i2cdetect -l</code> lists <code>i2c-1</code> and <code>i2c-2</code>.</li>
<li><code>i2cdetect -y 1</code> and <code>i2cdetect -y 2</code> both show <code>24</code>. If bus 2 is empty, add the two 4.7 kΩ pull-ups (section 3).</li>
<li><code>ls /dev/spidev0.0 /dev/cec0</code>: both exist.</li>
<li><code>sudo evtest</code> lists a "PAUSE" device; pressing the button prints <code>KEY_PAUSE</code>.</li>
<li><code>cec-ctl -d /dev/cec0 --playback -S</code> lists the TV.</li>
<li><code>speaker-test -c2 -t wav -l1</code> plays through the TV.</li>
<li><code>journalctl -u discd -f</code> shows both readers found, and the dish's dot starts circling (no token in).
If the rings stay dark: check the data path, Pi pin 19 → J1 DATA → U1 pin 2, then U1 pin 3 → J2 DATA → 330 Ω → DIN.
If they flicker random colours, check the chip and C1.</li>
<li>Short-press the power button: the Pi shuts down cleanly. Press again: it boots.</li>
</ol>
<p class="note">Made by <code>cad/wiring_page.py</code> from <code>enclosure.py</code> and <code>measurements.toml</code>.
If a part moves or a pin changes, change <code>WIRING.md</code>, <code>setup-pi.sh</code> and <code>discd.toml</code>
together, then run the script again.</p>
</div>
"""


def photo(src, alt, caption, fid=""):
    i = f' id="{fid}"' if fid else ""
    return (f'<figure{i} class="photo"><img src="{src}" alt="{esc(alt)}" width="1600" height="1000" loading="lazy">'
            f'<figcaption>{caption}</figcaption></figure>')


def export_layout(path):
    """Both board layouts as JSON for board_renders.py (Blender), so the renders use the
    same holes as the drawings."""
    import json
    data = dict(
        perf=dict(size=list(P["perfboard"]), grid=[NC, NR], pitch=2.54,
                  origin=list(hole_mm(0, 0)), pegs=list(P["perf_pegs"]), cap=list(P["cap"]),
                  u1={n: list(h) for n, h in U1_PINS.items()},
                  headers={j: [[lab, list(h), net] for lab, h, net in pins] for j, pins in HDR.items()},
                  caps={c: [[lab, list(h), net] for lab, h, net in pins] for c, pins in CAPS.items()},
                  bare=[[w, net, [list(h) for h in path]] for w, net, path, _, _ in BARE],
                  insul=[[w, net, [list(h) for h in path]] for w, net, path, _, _ in INSUL]),
        bb=dict(cols=BB_COLS, gaps=sorted(BB_RAIL_GAPS), chip={n: list(h) for n, h in BB_CHIP.items()},
                parts={k: [[lab, list(h), net] for lab, h, net in v] for k, v in BB_PARTS.items()},
                jumpers=[[w, net, list(a), list(b)] for w, net, a, b, _ in BB_JUMPERS]),
        colours={"5v": "#D23A33", "gnd": "#1C1D21", "din": "#2A944F", "dout": "#2A944F", "3v3": "#E07F1F"},
    )
    Path(path).write_text(json.dumps(data, indent=1), encoding="utf-8")


if __name__ == "__main__":
    export_layout(OUT / "layout.json")
    OUT.mkdir(parents=True, exist_ok=True)
    (OUT / "index.html").write_text(page(), encoding="utf-8")
    for k, (cm, d, need) in LEN.items():
        print(f"{k:7} straight {d:6.1f} mm, needs {need:4.1f} cm -> {cm} cm lead")
    print("wrote", OUT / "index.html")
