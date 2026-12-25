r"""Draws the numbers from measurements.toml over the reference photos, so you can see
whether each measurement lands on the real edge, hole or pin.

Run:  .venv\Scripts\python.exe cad\annotate_photos.py      (from the project folder)
Writes PNGs to cad\reference photos\annotated\.

Every coloured line is placed from a number in measurements.toml, using a scale taken
from one known size in the photo (named on each picture). If a line sits on the real
feature, the number is right; if it misses, the number (or the photo's angle) is off.
Photos are good to about 0.3 mm: trust calipers over a photo.
"""
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

import measurements

HERE = Path(__file__).parent
PHOTOS = HERE / "reference photos"
OUT = PHOTOS / "annotated"

YELLOW, CYAN, PINK, WHITE, GREY = (255, 214, 0), (0, 220, 255), (255, 70, 160), (255, 255, 255), (150, 150, 150)
BG = (28, 28, 30)


def font(size, bold=False):
    for name in (("arialbd.ttf" if bold else "arial.ttf"), "DejaVuSans.ttf"):
        try:
            return ImageFont.truetype(name, size)
        except OSError:
            pass
    return ImageFont.load_default()


class Sheet:
    """A photo on a dark canvas with margins for labels; draws in photo pixel coordinates."""

    def __init__(self, photo, margin=(80, 120, 80, 200)):
        self.img = Image.open(PHOTOS / photo).convert("RGB")
        l, t, r, b = margin
        self.ox, self.oy = l, t
        self.canvas = Image.new("RGB", (self.img.width + l + r, self.img.height + t + b), BG)
        self.canvas.paste(self.img, (l, t))
        self.d = ImageDraw.Draw(self.canvas)
        self.f, self.fb = font(30), font(32, bold=True)

    def p(self, x, y):
        return (x + self.ox, y + self.oy)

    def line(self, a, b, colour, w=4, dash=None):
        (x0, y0), (x1, y1) = self.p(*a), self.p(*b)
        if not dash:
            self.d.line([(x0, y0), (x1, y1)], fill=(0, 0, 0), width=w + 4)
            self.d.line([(x0, y0), (x1, y1)], fill=colour, width=w)
            return
        n = max(1, int(((x1 - x0) ** 2 + (y1 - y0) ** 2) ** 0.5 / dash))
        for i in range(0, n, 2):
            s, e = i / n, min(1, (i + 1) / n)
            self.d.line([(x0 + (x1 - x0) * s, y0 + (y1 - y0) * s), (x0 + (x1 - x0) * e, y0 + (y1 - y0) * e)],
                        fill=colour, width=w)

    def circle(self, c, r, colour, w=4):
        x, y = self.p(*c)
        self.d.ellipse([x - r, y - r, x + r, y + r], outline=(0, 0, 0), width=w + 4)
        self.d.ellipse([x - r, y - r, x + r, y + r], outline=colour, width=w)

    def label(self, xy, text, colour, anchor="mm"):
        x, y = self.p(*xy)
        box = self.d.textbbox((x, y), text, font=self.fb, anchor=anchor)
        self.d.rounded_rectangle([box[0] - 8, box[1] - 5, box[2] + 8, box[3] + 5], 6, fill=(0, 0, 0, 200))
        self.d.text((x, y), text, font=self.fb, fill=colour, anchor=anchor)

    def arrow_head(self, tip, frm, colour):
        (tx, ty), (fx, fy) = self.p(*tip), self.p(*frm)
        dx, dy = tx - fx, ty - fy
        n = max((dx * dx + dy * dy) ** 0.5, 1)
        dx, dy = dx / n, dy / n
        s = 18
        pts = [(tx, ty), (tx - s * dx - s * 0.45 * dy, ty - s * dy + s * 0.45 * dx),
               (tx - s * dx + s * 0.45 * dy, ty - s * dy - s * 0.45 * dx)]
        self.d.polygon(pts, fill=colour, outline=(0, 0, 0))

    def dim(self, a, b, text, colour, ext_from=(None, None), label_at=None, anchor="mm"):
        """A dimension line from a to b with arrows; ext_from = points the extension lines start at."""
        for e, q in zip(ext_from, (a, b)):
            if e is not None:
                self.line(e, q, colour, w=2, dash=10)
        self.line(a, b, colour, w=3)
        self.arrow_head(a, b, colour)
        self.arrow_head(b, a, colour)
        mid = ((a[0] + b[0]) / 2, (a[1] + b[1]) / 2)
        self.label(label_at or mid, text, colour, anchor)

    def notes(self, lines):
        y = self.canvas.height - 30 * len(lines) - 40
        for i, t in enumerate(lines):
            self.d.text((30, y + i * 34), t, font=self.f, fill=WHITE if i == 0 else GREY)

    def save(self, name):
        OUT.mkdir(exist_ok=True)
        path = OUT / name
        self.canvas.save(path)
        print("wrote", path)


def nfc_reader():
    m = measurements.get("nfc_reader")
    # Calibration: the board's edges in the photo (pixels), found from the photo itself.
    left, right, top, bottom = 126, 1388, 150, 1340
    sx = (right - left) / m["width"]        # px per mm across
    sy = (bottom - top) / m["height"]       # px per mm down (the photo is a little foreshortened)
    s = Sheet("NFC reader.jpg", margin=(260, 150, 260, 230))

    # board outline from width x height
    for a, b in (((left, top), (right, top)), ((right, top), (right, bottom)),
                 ((right, bottom), (left, bottom)), ((left, bottom), (left, top))):
        s.line(a, b, CYAN, w=3, dash=14)
    s.dim((left, top - 90), (right, top - 90), f"{m['width']} mm (calipers)", CYAN,
          ext_from=((left, top), (right, top)))
    s.dim((left - 90, top), (left - 90, bottom), f"{m['height']} mm", CYAN,
          ext_from=((left, top), (left, bottom)), label_at=(left - 130, (top + bottom) / 2), anchor="rm")
    s.label((left - 130, (top + bottom) / 2 + 42), "(calipers)", CYAN, "rm")

    # holes from hole_inset, at top-left and bottom-right
    inset = m["hole_inset"]
    tl = (left + inset * sx, top + inset * sy)
    br = (right - inset * sx, bottom - inset * sy)
    for c in (tl, br):
        s.circle(c, m["hole_diameter"] / 2 * sx, PINK, w=4)
        s.circle(c, m["hole_pad"] / 2 * sx, YELLOW, w=2)
        s.line((c[0] - 14, c[1]), (c[0] + 14, c[1]), PINK, w=2)
        s.line((c[0], c[1] - 14), (c[0], c[1] + 14), PINK, w=2)
    s.dim((left, tl[1]), (tl[0], tl[1]), "", YELLOW)
    s.label(((left + tl[0]) / 2, tl[1] + 120), f"{inset}", YELLOW)
    s.dim((tl[0], top), (tl[0], tl[1]), "", YELLOW)
    s.label((tl[0] + 140, (top + tl[1]) / 2 - 10), f"{inset} from edges", YELLOW)
    s.dim((right, br[1]), (br[0], br[1]), "", YELLOW)
    s.dim((br[0], bottom), (br[0], br[1]), "", YELLOW)
    s.label((br[0] - 160, br[1] + 110), f"{inset} from edges", YELLOW)
    s.label((tl[0] + 330, tl[1] - 85), f"hole {m['hole_diameter']} (pink), pad {m['hole_pad']} (yellow)", PINK)

    # hole-to-hole spacing
    gx, gy = m["width"] - 2 * inset, m["height"] - 2 * inset
    s.dim((tl[0], bottom + 80), (br[0], bottom + 80), f"{gx:.1f} mm between hole centres", PINK,
          ext_from=((tl[0], tl[1]), (br[0], br[1])))
    s.dim((right + 90, tl[1]), (right + 90, br[1]), f"{gy:.1f}", PINK,
          ext_from=((tl[0], tl[1]), (br[0], br[1])), label_at=(right + 130, (tl[1] + br[1]) / 2), anchor="lm")

    s.notes([f"NFC reader (PN532 V3). Scale: the board's {m['width']} x {m['height']} mm edges.",
             "Lines are drawn from measurements.toml. Pink circles should sit on the real holes,",
             "yellow on the round copper pads. Hole size is from this photo: check it with calipers."])
    s.save("NFC reader - measured.png")


def push_button():
    m = measurements.get("push_button")
    # Calibration: the flange's left and right edges in the photo, and its top (pixels).
    fl, fr, ftop = 174, 722, 368
    k = (fr - fl) / m["flange_diameter"]        # px per mm
    cx = (fl + fr) / 2
    s = Sheet("push button.jpg", margin=(560, 120, 120, 230))
    panel = ftop + m["flange_height"] * k       # the flange's underside = the panel face

    # widths, labelled on their lines
    cw, tw = m["cap_diameter"] * k, m["thread"] * k
    s.dim((fl, 445), (fr, 445), f"flange {m['flange_diameter']} (scale)", CYAN)
    s.dim((cx - cw / 2, 300), (cx + cw / 2, 300), f"button {m['cap_diameter']}", YELLOW)
    s.dim((cx - tw / 2, 700), (cx + tw / 2, 700), f"thread {m['thread']}", PINK)

    # heights, down the left side
    cap_top = ftop - m["cap_height"] * k
    s.dim((-60, cap_top), (-60, ftop), "", YELLOW, ext_from=((cx - cw / 2, cap_top), (fl, ftop)))
    s.label((-90, (cap_top + ftop) / 2 - 20), f"{m['cap_height']} above flange", YELLOW, "rm")
    s.dim((-60, ftop), (-60, panel), "", CYAN, ext_from=(None, (fl, panel)))
    s.label((-90, (ftop + panel) / 2 + 30), f"flange {m['flange_height']}", CYAN, "rm")
    body_end = ftop + m["body_with_flange"] * k
    s.dim((-200, ftop), (-200, body_end), "", PINK, ext_from=((fl, ftop), (cx - tw / 2, body_end)))
    s.label((-230, (ftop + body_end) / 2), f"{m['body_with_flange']} flange", PINK, "rm")
    s.label((-230, (ftop + body_end) / 2 + 42), "+ body", PINK, "rm")
    tabs_end = body_end + m["terminals"] * k
    s.dim((-60, body_end), (-60, tabs_end), "", YELLOW, ext_from=((-200, body_end), (300, tabs_end)))
    s.label((-90, (body_end + tabs_end) / 2), f"tabs {m['terminals']}", YELLOW, "rm")

    # the nut: a circle of nut_corners round its centre
    ncx, ncy = 1223, 750
    s.circle((ncx, ncy), m["nut_corners"] / 2 * k, CYAN, w=4)
    s.label((ncx, ncy), f"nut {m['nut_corners']} across", CYAN)

    s.notes([f"12 mm push button. Scale: the flange's {m['flange_diameter']} mm width.",
             "Lines are drawn from measurements.toml. Each should end on the real edge:",
             "the pink line at the bottom of the black body, the yellow tabs line at the tips."])
    s.save("push button - measured.png")


def usb_side():
    m = measurements.get("usb_panel")
    # Calibration (pixels): the plate's front face x, and its top and bottom edges.
    face, ptop, pbot = 1098, 860, 1515
    k = (pbot - ptop) / m["front_plate"]
    cy = (ptop + pbot) / 2
    s = Sheet("USB side.jpg", margin=(80, 120, 380, 560))
    x_lip = face - m["plate_thickness"] * k            # plate's back = start of the lip
    x_thr = x_lip - m["lip_thickness"] * k             # lip's back = start of the thread
    x_end = x_thr - m["thread_length"] * k
    x_relief = face - m["depth"] * k

    s.dim((face + 90, ptop), (face + 90, pbot), "", CYAN, ext_from=((face, ptop), (face, pbot)))
    s.label((face + 120, cy - 25), f"plate {m['front_plate']}", CYAN, "lm")
    s.label((face + 120, cy + 20), "(scale)", CYAN, "lm")
    r = m["lip"] / 2 * k
    xl = (x_lip + x_thr) / 2
    s.line((xl, cy - r), (xl, cy + r), YELLOW, w=3)
    s.arrow_head((xl, cy - r), (xl, cy), YELLOW)
    s.arrow_head((xl, cy + r), (xl, cy), YELLOW)
    s.label((xl + 20, ptop - 70), f"lip {m['lip']}", YELLOW)
    r = m["thread"] / 2 * k
    xt = (x_thr + x_end) / 2
    s.line((xt, cy - r), (xt, cy + r), PINK, w=3)
    s.arrow_head((xt, cy - r), (xt, cy), PINK)
    s.arrow_head((xt, cy + r), (xt, cy), PINK)
    s.label((xt, cy - r - 45), f"thread {m['thread']}", PINK)

    y0 = pbot + 120
    s.dim((x_lip, y0), (face, y0), "", CYAN, ext_from=((x_lip, pbot), (face, pbot)))
    s.label((face + 30, y0), f"plate {m['plate_thickness']} thick", CYAN, "lm")
    s.dim((x_thr, y0 + 90), (x_lip, y0 + 90), "", YELLOW, ext_from=((x_thr, pbot - 40), None))
    s.label((face + 30, y0 + 90), f"lip {m['lip_thickness']} long", YELLOW, "lm")
    s.dim((x_end, y0 + 180), (x_thr, y0 + 180), f"thread {m['thread_length']} long", PINK,
          ext_from=((x_end, pbot - 60), (x_thr, y0 + 90)))
    s.dim((x_relief, y0 + 270), (face, y0 + 270), f"{m['depth']} front face to strain relief end", WHITE,
          ext_from=((x_relief, cy + 60), (face, y0)))
    s.notes([f"Front USB mount, side. Scale: the plate's {m['front_plate']} mm.",
             "Lines are drawn from measurements.toml. Each tick should land on a real step:",
             "plate / lip / thread / end of the thread, and the white line at the end of the strain relief.",
             "Lengths along the mount come from this photo: confirm plate and lip with calipers."])
    s.save("USB side - measured.png")


def usb_front():
    m = measurements.get("usb_panel")
    # Calibration (pixels): the plate's left and right edges on its middle row.
    left, right, cy = 253, 1209, 1040
    k = (right - left) / m["front_plate"]
    c = ((left + right) / 2, cy)
    s = Sheet("USB front.jpg", margin=(80, 120, 80, 260))
    s.circle(c, m["front_plate"] / 2 * k, CYAN, w=4)
    s.dim((left, cy), (right, cy), f"plate {m['front_plate']} (scale)", CYAN)
    hole = m["lip"] + 0.6
    s.circle(c, hole / 2 * k, YELLOW, w=3)
    s.label((c[0], cy - hole / 2 * k + 45), f"hole in the case wall {hole:.1f} (the lip, behind, is {m['lip']})", YELLOW)
    s.notes([f"Front USB mount, from the front. Scale: the plate's {m['front_plate']} mm.",
             "Cyan: the plate from measurements.toml. Yellow: the hole the case wall gets.",
             "The plate covers the hole by about 1.2 mm all round."])
    s.save("USB front - measured.png")


def usb_nut():
    m = measurements.get("usb_panel")
    # Calibration (pixels): the nut's outer edges, left/right on its middle row.
    left, right, cy = 150, 1278, 1095
    k = (right - left) / m["nut_corners"]
    c = ((left + right) / 2, cy)
    s = Sheet("USB lock nut.jpg", margin=(80, 120, 80, 260))
    s.circle(c, m["nut_corners"] / 2 * k, CYAN, w=4)
    s.dim((left, cy + 380), (right, cy + 380), f"{m['nut_corners']} across (scale)", CYAN)
    s.circle(c, m["thread"] / 2 * k, PINK, w=3)
    s.label(c, f"thread {m['thread']}", PINK)
    s.label((c[0], c[1] + 60), "should fill the hole", PINK)
    s.notes([f"USB lock nut ({m['nut_thickness']} mm thick). Scale: {m['nut_corners']} mm across.",
             "The pink circle is the USB thread from measurements.toml: it should just fill the",
             "nut's hole (the photo measures the hole at about 25.6 mm)."])
    s.save("USB lock nut - measured.png")


def capacitor():
    m = measurements.get("capacitor")
    # Calibration (pixels): the can's left and right edges, and its top.
    left, right, top = 375, 720, 1078
    k = (right - left) / m["diameter"]
    s = Sheet("cap.jpg", margin=(420, 120, 380, 260))
    bot = top + m["height"] * k
    s.dim((left, top - 60), (right, top - 60), f"{m['diameter']} (scale)", CYAN,
          ext_from=((left, top), (right, top)))
    s.dim((right + 140, top), (right + 140, bot), "", PINK, ext_from=((right, top), (right, bot)))
    s.label((right + 170, (top + bot) / 2), f"{m['height']} tall", PINK, "lm")
    s.label((right + 170, (top + bot) / 2 + 45), "(the can)", PINK, "lm")
    s.notes([f"1000 uF capacitor. Scale: the can's {m['diameter']} mm width.",
             "The pink line is the height from measurements.toml: it should end at the bottom of",
             "the can. The leads get trimmed when it's soldered to the hub board."])
    s.save("capacitor - measured.png")


def led_rings():
    m = measurements.get("led_rings")
    # Calibration (pixels): the 24-ring's outer edge spans x 87..1367; ring centres fitted
    # to the LEDs in the photo.
    k = (1367 - 87) / m["ring24"][1]
    c24, c12 = (725.6, 876.8), (717.0, 918.5)
    s = Sheet("LED rings.jpg", margin=(80, 120, 80, 300))
    for c, ring, circ, col, name in ((c24, m["ring24"], m["led_circle24"], CYAN, "24"),
                                     (c12, m["ring12"], m["led_circle12"], PINK, "12")):
        s.circle(c, ring[1] / 2 * k, col, w=3)
        s.circle(c, ring[0] / 2 * k, col, w=3)
        s.circle(c, circ / 2 * k, YELLOW, w=2)
    s.dim((c24[0] - m["ring24"][1] / 2 * k, 1600), (c24[0] + m["ring24"][1] / 2 * k, 1600),
          f"24-ring {m['ring24'][1]} outer (scale), {m['ring24'][0]} inner", CYAN,
          ext_from=((c24[0] - m["ring24"][1] / 2 * k, c24[1]), (c24[0] + m["ring24"][1] / 2 * k, c24[1])))
    s.label((c12[0], c12[1] - 25), f"12-ring {m['ring12'][1]} outer, {m['ring12'][0]} inner", PINK)
    s.label((c12[0], c12[1] + 25), f"LED centres: {m['led_circle24']} and {m['led_circle12']}", YELLOW)
    s.notes([f"LED rings. Scale: the 24-ring's {m['ring24'][1]} mm outer edge.",
             "Cyan and pink: each ring's outer and inner edge from measurements.toml.",
             "Yellow: the circle through the LED centres; it should run through the middle of every LED.",
             "On both rings the LEDs sit toward the outer edge, with the small capacitors inside."])
    s.save("LED rings - measured.png")


if __name__ == "__main__":
    led_rings()
    nfc_reader()
    push_button()
    usb_side()
    usb_front()
    usb_nut()
    capacitor()
