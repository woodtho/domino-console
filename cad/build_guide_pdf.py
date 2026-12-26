r"""The complete Domino build guide as a printable PDF, written for a first-time builder:
printing, electronics, assembly, software and first use.

Run:  .venv\Scripts\python.exe cad\build_guide_pdf.py      (from the project folder, about 40 s)

Writes cad\out\wiring\guide.html and cad\out\wiring\Domino-Build-Guide.pdf. The wiring
drawings, tables and hole positions come from wiring_page.py (which checks the hub layout
against the circuit). The pictures are the Blender renders in cad\out\wiring\renders\
(board_renders.py), the case renders in cad\out\ (preview_case.py) and the assembly views in
cad\out\assembly\ (assembly_renders.py), copied into cad\out\wiring\img\ as JPEGs.
The PDF is printed by headless Microsoft Edge, twice: the second pass fills in the contents
page numbers, read from the link targets Edge writes. Then pypdf adds bookmarks.

In the prose, [[key]] stands for "Part n" of that key, so the numbers follow the order below.
"""
import re
from urllib.parse import quote_plus
import subprocess
from datetime import date
from pathlib import Path

from PIL import Image
from pypdf import PdfReader, PdfWriter

import wiring_page as W

OUT = W.OUT
HTML = OUT / "guide.html"
PDF = OUT / "Domino-Build-Guide.pdf"
IMG = OUT / "img"
CAD_OUT = Path(__file__).parent / "out"
EDGE = r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"
esc = W.esc

SECTIONS = [  # section title, [(id, part title, time)]
    ("Getting ready", [
        ("start", "Before you start", ""),
        ("words", "Words used in this guide", ""),
        ("tools", "Tools", ""),
        ("materials", "Materials", ""),
    ]),
    ("3D printing", [
        ("printer", "Set up the printer and slicer", "30 min"),
        ("tests", "Print the fit tests", "1-2 days of printing"),
        ("caseprint", "Print the case parts", "2-3 days of printing"),
        ("discs", "Print the discs and tokens", "1-2 hours each"),
    ]),
    ("Electronics", [
        ("know", "Get to know the parts", "15 min"),
        ("skills", "Three skills: soldering, stripping, testing", "1 hour practice"),
        ("big", "The big picture", "10 min"),
        ("readers", "Prepare the two NFC readers", "30 min"),
        ("bb", "Optional: test on a breadboard first", "45 min"),
        ("hub", "Build the hub board (hand-wired)", "2-3 hours"),
        ("hubpcb", "Option: the hub as a ready-made circuit board", "1 week to arrive, then 1 hour"),
        ("rings", "Wire the LED rings", "45 min"),
        ("buttons", "Wire the two buttons", "30 min"),
        ("cables", "Make the cables", "1 hour"),
    ]),
    ("Assembly", [
        ("inserts", "Fit the heat-set inserts", "30 min"),
        ("deck", "Build the deck", "45 min"),
        ("base", "Build the base", "45 min"),
        ("connect", "Connect the deck to the base", "30 min"),
        ("power", "Check, then switch on", "30 min"),
        ("close", "Close the case", "15 min"),
    ]),
    ("Software and first use", [
        ("software", "Install the console software", "1 hour, mostly waiting"),
        ("setup", "Set up players, discs and controllers", "30 min"),
        ("heat", "Heat test and test week", "1 hour, then a week"),
        ("everyday", "Everyday use and care", ""),
    ]),
    ("Help and reference", [
        ("trouble", "If something doesn't work", ""),
        ("ref", "Reference drawings", ""),
        ("done", "Build checklist", ""),
    ]),
]
PARTS = [p for _, ps in SECTIONS for p in ps]
SECTION_OF = {k: s for s, ps in SECTIONS for k, _, _ in ps}
HUB_T = {
    1: 'Mark the board',
    2: 'Put in the chip socket (U1)',
    3: 'Put in the three pin headers (J1, J2, J3)',
    4: 'Put in the two capacitors (C1, C2)',
    5: 'Turn the board over and solder every leg',
    6: 'Lay the 11 bare wires (B1 to B11)',
    7: 'Add the 8 insulated wires (I1 to I8)',
    8: 'Test it with the multimeter (chip still out)',
    9: 'Put the chip in',
}

NUM = {k: i + 1 for i, (k, _, _) in enumerate(PARTS)}
TOTAL = len(PARTS)
SUBS = {  # part: [(anchor id, contents line)]
    "start": [("stages", "The whole build at a glance"), ("howto", "How to use this guide"),
              ("colours", "The colour code"), ("safety", "Safety"),
              ("checkfirst", "Three things to check before you begin"), ("credits", "Where the idea came from")],
    "materials": [("mat-print", "Printing"), ("mat-elec", "Electronic parts"),
                  ("mat-hw", "Screws, inserts and other hardware"), ("mat-wire", "Wire and supplies"),
                  ("mat-amazon", "The products I used, on Amazon.ca")],
    "printer": [("slicer", "Slicer settings"), ("pausing", "How to pause a print to add a coin")],
    "tests": [("testlist", "The eleven fit tests")],
    "caseprint": [("caselist", "The eleven case parts"), ("afterprint", "Cleaning up the prints")],
    "discs": [("discprint", "Game discs"), ("tokenprint", "Player tokens")],
    "know": [("rightway", "The three parts that must go the right way round")],
    "skills": [("skill1", "Making a solder joint"), ("skill2", "Stripping and tinning a wire"),
               ("skill3", "Testing with the multimeter"), ("joints", "The six joints, A to F")],
    "readers": [("never5v", "Never connect a reader to 5V")],
    "bb": [("bbworks", "How a breadboard works")],
    "hubpcb": [("pcb-what", "What's on the board"), ("pcb-order", "Order the boards"),
               ("pcb-build", "Build it"), ("pcb-test", "Test it"),
               ("pcb-extras", "The extras: expansion header and power light")],
    "hub": [("hubparts", "The parts on the hub board")]
           + [(f"hub-step-{n}", f"Step {n}: {t}") for n, t in HUB_T.items()]
           + [("hubside", "How it sits in the case"), ("hubphotos", "What the finished board looks like")],
    "cables": [("cutlist", "The cable list"), ("piplugs", "Where each cable plugs in at the Pi")],
    "inserts": [("insert-how", "How to fit an insert"), ("insert-where", "Where the 30 inserts go")],
    "deck": [("deck-pause", "The pause button"), ("deck-rings", "The LED rings"),
             ("deck-dish", "The token dish"), ("deck-reader", "The disc reader and well floor")],
    "base": [("base-feet", "Feet"), ("base-pi", "The Raspberry Pi"), ("base-token", "The token reader"),
             ("base-hub", "The hub board"), ("base-usb", "The front USB ports"), ("base-power", "The power button")],
    "connect": [("plug-base", "Plug in at the base"), ("plug-deck", "Plug in the deck")],
    "power": [("poweroff", "Checks with the power off"), ("poweron", "Switching on"),
              ("techchecks", "Technical checks (for whoever set up the software)")],
    "software": [("sw-flash", "Prepare the microSD card"), ("sw-setup", "Run the setup"),
                 ("sw-games", "Copy the games")],
    "setup": [("dash", "Open the dashboard"), ("add-child", "Add each child and their token"),
              ("add-disc", "Add each game disc"), ("pair", "Pair the controllers"), ("tv", "The TV")],
    "heat": [("heattest", "The heat test"), ("testweek", "The test week")],
    "everyday": [("daily", "How it's used"), ("care", "Care, backups and adding games")],
    "ref": [("circuit", "The hub board's circuit"), ("header", "The Pi's 40-pin header")],
}


def part(key):
    n = NUM[key]
    title, t = next((ti, tm) for k, ti, tm in PARTS if k == key)
    tm = f'<span class="time">About {esc(t)}</span>' if t else ""
    return (f'<section class="part" id="{key}"><div class="part-head"><a class="toplink" href="#contents">Contents</a>'
            f'<span class="eyebrow">Part {n} of {TOTAL} · {esc(SECTION_OF[key])}</span>'
            f'<h2><span class="pn">{n}</span>{esc(title)}</h2>{tm}</div>')


def box(kind, title, body, bid=""):
    i = f' id="{bid}"' if bid else ""
    return f'<div class="callout {kind}"{i}><b class="ct">{esc(title)}</b>{body}</div>'


def steps(items, start=1):
    """A numbered list of plain-language actions, each with a tick box."""
    li = "".join(f'<li><span class="tick"></span><div>{s}</div></li>' for s in items)
    return f'<ol class="do" start="{start}" style="counter-reset: s {start - 1}">{li}</ol>'


def table(head, rows, cls=""):
    th = "".join(f"<th>{h}</th>" for h in head)
    tr = "".join("<tr>" + "".join(f"<td>{c}</td>" for c in r) + "</tr>" for r in rows)
    return f'<table class="{cls}"><thead><tr>{th}</tr></thead><tbody>{tr}</tbody></table>'


TICK = '<span class="tick"></span>'


def photo(src, alt, caption, cls=""):
    return (f'<figure class="photo {cls}"><img src="{src}" alt="{esc(alt)}">'
            f"<figcaption>{caption}</figcaption></figure>")


def jpeg(src, name, quality=86):
    """Copy a render into img/ as a JPEG (the PDF stays small), only when it's new or changed."""
    src = Path(src)
    if not src.exists():
        return None
    IMG.mkdir(parents=True, exist_ok=True)
    dst = IMG / f"{name}.jpg"
    if not dst.exists() or dst.stat().st_mtime < src.stat().st_mtime:
        im = Image.open(src).convert("RGB")
        if im.width > 1600:
            im = im.resize((1600, round(im.height * 1600 / im.width)), Image.LANCZOS)
        im.save(dst, quality=quality, optimize=True)
    return f"img/{name}.jpg"


def view(src, name, alt, caption, cls=""):
    """A render as a figure, or a note saying how to make it when the file is missing."""
    p = jpeg(src, name)
    if p is None:
        return f'<p class="note">[Picture missing: run the script that makes {esc(Path(src).name)}.]</p>'
    return photo(p, alt, caption, cls)


# ---------------------------------------------------------------------------------------
GLOSSARY = [
    ("3D printer", "The machine that builds the case, discs and tokens out of melted plastic, one thin layer at a time."),
    ("Filament", "The plastic the printer melts, on a spool. This build uses <b>PLA+</b> in black and white."),
    ("Slicer (Cura)", "The program on your computer that turns a 3D model (an <b>STL</b> file) into instructions for the printer (a <b>G-code</b> file)."),
    ("Layer", "One thin slice of a print, 0.2 mm thick here. A pause \"at layer 13\" stops the printer after its 13th layer."),
    ("Heat-set insert", "A small brass sleeve with a thread inside. You melt it into a plastic hole with the soldering iron, and then a screw can go in and out many times without wearing the plastic."),
    ("NFC coin (tag)", "A thin 25 mm plastic disc with a tiny chip and antenna inside. One is sealed inside every game disc and token; the readers recognise each one."),
    ("NFC reader", "The red boards that detect a disc or token placed on them, like a contactless bank card reader."),
    ("Deck and base", "The case's two halves: the white <b>deck</b> on top (the well, dish and pause button) and the black <b>base</b> below (the Pi and the rest)."),
    ("Pin", "A small metal post or leg that a wire connects to. Pins are counted 1, 2, 3 and so on."),
    ("Header", "A row of pins held in a strip of black plastic. You solder its short ends into a board and push plugs onto the long ends."),
    ("Jumper wire", "A ready-made wire with a plug on each end (also called a Dupont wire). <b>Female</b> ends are sockets that push onto a pin; <b>male</b> ends are pins that push into a socket or a breadboard."),
    ("Solder", "A soft metal wire that melts at about 200 °C. When it cools it holds two metal parts together and lets electricity pass."),
    ("Soldering iron", "The hot pen-shaped tool that melts the solder. Its tip is hot enough to burn skin and melt plastic instantly."),
    ("Joint", "One blob of solder holding a leg or wire to a pad."),
    ("Pad", "A small copper ring around a hole in a circuit board. You solder onto pads."),
    ("Perfboard", "A board full of holes on a regular 2.54 mm grid, each with its own pad. You build a circuit on it by soldering wires between holes. The hub board is a perfboard."),
    ("Circuit board (PCB)", "A board made in a factory with the copper connections already printed on it, so you only solder the parts in. [[hubpcb]] offers the hub as one."),
    ("Gerber files", "The files a circuit-board factory makes the board from: one per copper, colour and outline layer, sent as a single zip."),
    ("Breadboard", "A plastic test board with spring sockets inside. Parts and wires push in and pull out again, with no soldering."),
    ("Rail", "A long strip that joins a whole row of holes, used to carry power to many places."),
    ("Chip", "The small black part with legs on two sides (here, the 74AHCT125). It has a <b>notch</b> or dot at one end so you can tell which way round it goes."),
    ("Socket", "A holder for the chip. You solder the socket in and push the chip into it, so the chip never gets heated by the iron."),
    ("Capacitor", "A part that stores a little electricity to smooth out the power. The big blue one has a + leg and a − leg and must go in the right way round."),
    ("Resistor", "A small part with coloured stripes that limits electricity. It can go either way round."),
    ("Polarity", "Whether a part has a + and a − side. If it does, it must go in the right way round."),
    ("5V, 3.3V, GND", "The three kinds of power wire. <b>5V</b> (red) and <b>3.3V</b> (orange) are the two \"positive\" supplies. <b>GND</b>, \"ground\" (black), is the return path. Never join a positive wire to GND: that's a <b>short circuit</b>."),
    ("Data", "A wire that carries messages, not power: here, the green LED wire and the readers' blue and yellow wires."),
    ("Multimeter", "A meter for testing. In <b>continuity</b> mode it beeps when its two probes are connected through metal: beep means \"joined\", silence means \"not joined\"."),
    ("Tinning", "Melting a thin coat of solder onto a wire end or the iron's tip before making a joint. It makes the joint quick and clean."),
    ("Heat-shrink", "Plastic tube that shrinks tight when heated. Slide it over a bare joint to cover it."),
    ("Raspberry Pi", "The small computer at the heart of the console. Its 40-pin <b>header</b> is where most wires connect."),
    ("microSD card", "The tiny memory card in the Pi that holds its software and the games."),
    ("Dashboard", "The console's control page, opened in a phone or laptop browser at <b>domino.local</b>. Parents use it to set up children, discs and play time."),
    ("AWG", "Wire thickness. A bigger number is a thinner wire (the jumper wires are 26 AWG)."),
]

TOOLS = [  # tool, what it's for, tip, needed, group
    ("3D printer with a 220 × 220 mm bed (the Ender-3 V2)", "Prints the case, discs and tokens", "The deck and base only just fit: 218 × 190 mm.", True, "print"),
    ("A computer with Cura installed", "Prepares the files for the printer", "Free from ultimaker.com. Also used to set up the Pi's software.", True, "print"),
    ("Print scraper or thin spatula", "Lifts prints off the bed", "", True, "print"),
    ("Hobby knife and fine sandpaper", "Trims stray strings and rough edges", "Cut away from yourself.", True, "print"),
    ("Glue stick", "Holds each NFC coin flat during a print pause", "Any ordinary paper glue stick.", True, "print"),
    ("Soldering iron with temperature control", "Melts the solder, and sets the brass inserts", "330 °C for solder, 200 °C for inserts.", True, "elec"),
    ("Heat-set insert tips for the iron", "Pushes the brass inserts into the plastic", "These came with the insert kit.", True, "elec"),
    ("Iron stand with brass wool or a damp sponge", "Holds the hot iron safely and cleans its tip", "Usually comes with the iron.", True, "elec"),
    ("Solder, rosin-core, 0.6-0.8 mm", "Makes the joints", "\"Electronics\" solder. Never acid-core or plumbing solder.", True, "elec"),
    ("Solder wick (desoldering braid) or a solder sucker", "Removes solder when you make a mistake", "Cheap and saves a lot of frustration.", True, "elec"),
    ("Multimeter with a continuity (beep) setting", "Tests every connection before power goes on", "The setting looks like a sound-wave symbol.", True, "elec"),
    ("Wire strippers for thin wire (22-30 AWG)", "Removes the plastic from wire ends", "Self-adjusting strippers are the easiest.", True, "elec"),
    ("Flush cutters (small side cutters)", "Cuts wire and trims legs close to the board", "", True, "elec"),
    ("Needle-nose pliers", "Bends wires and holds parts", "", True, "elec"),
    ("Tweezers", "Places short wires on the board", "", True, "elec"),
    ("Heat gun or lighter", "Shrinks the heat-shrink tube", "With a lighter, keep the flame moving and just below the tube.", True, "elec"),
    ("Small flat screwdriver or toothpick", "Flips the readers' tiny switches", "", True, "elec"),
    ("Screwdriver or hex key to fit your M2.5 and M3 screws", "Screws the Pi, the dish, the floor and the case together", "Check the screw heads in your kit. The hub board's M2 screws need a smaller one.", True, "gen"),
    ("Ruler marked in millimetres", "Measures wires and checks prints", "Digital calipers are even better.", True, "gen"),
    ("Fine permanent marker and masking tape", "Labels boards and cables; holds parts while you work", "", True, "gen"),
    ("Small adjustable spanner or pliers", "Tightens the nuts on the buttons and the USB mount", "", True, "gen"),
    ("Safety glasses", "Clipped legs fly off at speed", "", True, "gen"),
    ("Bright lamp and a magnifier (a phone camera zoom works)", "Inspecting joints and prints", "", True, "gen"),
    ("Fan or open window", "Blows solder smoke away from your face", "", True, "gen"),
    ("A phone or laptop on the home Wi-Fi", "Opens the console's dashboard", "", True, "gen"),
    ("Helping hands or a board holder", "Holds the board at an angle while you work", "Nice to have.", False, "elec"),
    ("Hot glue gun", "Holds long wires flat on the hub board", "Nice to have; tape works too.", False, "elec"),
    ("Half-size breadboard", "The no-solder test in [[bb]]", "Only if you do the test.", False, "elec"),
]


# What the author bought: (part, product name on Amazon.ca, search words that find it)
BOUGHT = [
    ("Raspberry Pi 5 kit (Pi, cooler, power supply, HDMI cable, 64 GB card)", "iRasptek Starter Kit for Raspberry Pi 5 RAM 4GB, 64GB Edition", "iRasptek Starter Kit for Raspberry Pi 5 RAM 4GB 64GB Edition"),
    ("NFC readers, pack of 3", "ALMOCN 3PCS PN532 NFC NXP RFID Module V3 Kit", "ALMOCN 3PCS PN532 NFC NXP RFID Module V3 Kit"),
    ("NFC coin tags, pack of 50", "Emperoch 50 Pcs NFC Cards, Ntag 215, 25 mm Round", "Emperoch 50 Pcs NFC Cards Ntag 215 25 mm Round"),
    ("LED rings", "WS2812b Led Ring Addressable 8/16/24/35/45Leds 5050 RGB: one 24LED and one 12LED", "WS2812b Led Ring Addressable 8/16/24/35/45Leds 5050 RGB"),
    ("LED signal chip, pack of 5 with sockets", "SN74AHCT125N, DIP-14", "SN74AHCT125N DIP-14 socket"),
    ("Perfboard", "MECCANIXITY prototype board, 60 x 40 mm", "MECCANIXITY prototype PCB board 60x40mm"),
    ("Pin headers", "Glarks 248Pcs 40 Pin Breakaway Pin Headers, 2.54mm", "Glarks 248Pcs 40 Pin Breakaway Pin Headers 2.54mm"),
    ("Ceramic capacitors (for the 0.1 µF one)", "ALLECIN ceramic capacitor kit", "ALLECIN ceramic capacitor assortment kit 0.1uF"),
    ("Jumper wires", "10cm+20cm 240pcs Breadboard Jumper Wires Cable Kit", "10cm+20cm 240pcs Breadboard Jumper Wires Cable Kit"),
    ("Push buttons, pack of 24", "Gebildet 24pcs 12mm Momentary Push Button", "Gebildet 24pcs 12mm Momentary Push Button"),
    ("Front USB ports", "2 Ports Dual USB 3.0 AUX Flush Mount Extension Cable, 3 Feet", "2 Ports Dual USB 3.0 AUX Flush Mount Car Mount Extension Cable 3 Feet"),
    ("Brass inserts, with soldering-iron tips", "INCLY 440PCS Brass Threaded Inserts M2-M6", "INCLY 440PCS Brass Threaded Inserts M2 M2.5 M3 M4 M5 M6"),
]


def amazon(words):
    """An Amazon.ca search for a product's name (no affiliate tag). Listings come and go; a search keeps working."""
    return "https://www.amazon.ca/s?k=" + quote_plus(words)


def bought_table():
    return table(["Part", "What I bought", "Link"],
                 [(f"<b>{esc(a)}</b>", esc(b), f'<a class="xref" href="{amazon(q)}">Find on Amazon.ca</a>') for a, b, q in BOUGHT], "list")


def tools_table():
    out = []
    for g, title in (("print", "For printing"), ("elec", "For soldering and wiring"), ("gen", "General")):
        rows = [(TICK, f"<b>{esc(t)}</b>" + ("" if need else ' <span class="opt">optional</span>'), w, esc(n))
                for t, w, n, need, grp in TOOLS if grp == g]
        out.append(f"<h3>{title}</h3>" + table(["", "Tool", "What it's for", "Tip"], rows, "list"))
    return "".join(out)


def materials_tables():
    printing = [
        ("PLA+ filament, black", "1 spool (1 kg)", "The base, well floor, pause cap, button bracket, discs and black tokens", "About 300 g for the case."),
        ("PLA+ filament, white", "1 spool (1 kg)", "The deck, the token dish and white tokens", "The deck needs white: the LEDs shine through it."),
        ("NFC coin tags, NTAG215, 25 mm", "1 per disc and token", "Sealed inside every game disc and every player token", "50 ordered."),
        ("Round sticker labels, 2 inch (50.8 mm)", "1 per disc", "The game's label in the middle of each disc", "Printable label sheets."),
    ]
    elec = [
        ("Raspberry Pi 5 (4 GB) with Active Cooler, official 27 W USB-C power supply, micro-HDMI to HDMI cable", "1 of each", "The console's computer", "From the iRasptek kit."),
        ("microSD card (64 GB)", "1", "Holds the console software and the games", "In the Pi kit."),
        ("PN532 NFC V3 board (red)", "2 (+1 spare)", "Disc reader and token reader", "Each comes with a bag of pin strips."),
        ("LED ring, 24 LEDs (WS2812B, 90 mm)", "1", "The time ring under the deck", ""),
        ("LED ring, 12 LEDs (WS2812B, 50 mm)", "1", "The player ring under the dish", ""),
        ("Chip: SN74AHCT125N (14 legs)", "1 (+4 spare)", "Hub board: boosts the LED signal", "Printed \"74AHCT125\" on top."),
        ("Chip socket, 14 legs (DIP-14)", "1", "Holds the chip on the hub board", "Came with the chips."),
        ("Perfboard 60 × 40 mm (20 × 14 holes)", "1 (+spares)", "The hub board", "Use a spare to practise soldering."),
        ("Male pin header strip, 2.54 mm", "10 pins", "8 on the hub board, 2 on the Pi", "Snaps into shorter strips."),
        ("Ceramic capacitor 0.1 µF (small, yellow, marked \"104\")", "1", "Hub board C1", ""),
        ("Electrolytic capacitor 1000 µF, 10 V or more (blue can, 10 × 17 mm)", "1", "Hub board C2", "Has a + and − leg."),
        ("Resistor 330 Ω (stripes orange-orange-brown)", "1", "In the green LED wire at the 24-LED ring", ""),
        ("Push button, 12 mm, momentary, with its nut", "2", "Pause button and power button", "From the 24-pack."),
        ("Jumper wires, 10 cm and 20 cm, female-female and male-female", "about 25", "Every cable in [[cables]]", "From the 240-piece kit."),
        ("Optional: the Domino hub circuit board, instead of the perfboard", "5 (the minimum order)", "The hub, ready-made ([[hubpcb]])", "Order from PCBWay; about US$5-10 plus shipping. Its optional power light also needs a 3 mm LED and a 1 kΩ resistor."),
        ("Dual USB 3.0 flush mount, with its nut", "1", "Front controller ports", "Comes with its own cables."),
    ]
    hardware = [
        ("Brass heat-set insert, M2.5", "4", "The Pi's standoffs in the base", "From the 440-piece kit."),
        ("Brass heat-set insert, M3, <b>5 mm long or shorter</b>", "26", "The deck: 4 corner columns, 4 well bosses, 3 dish bosses, 2 pause bosses. The token dish: 4. The base: 4. The reader holder: 4. The well floor: 1", "Longer ones poke through the top of the deck."),
        ("Screw M2.5 × 6 mm", "4", "The Pi", ""),
        ("Screw M3 × 6 mm", "20", "Well floor (4), token dish (3), the small LED ring's clamps (4), the token reader's bars (4) and holder (4), the disc reader's stop (1)", ""),
        ("Screw M2 × 6 mm, head 4 mm wide or less", "4", "The hub board", "They cut their own thread in the plastic: no inserts."),
        ("Screw M3 × 8 mm", "2", "Pause button bracket", ""),
        ("Screw M3 × 10 mm", "4", "Base to deck, from underneath", ""),
        ("Rubber feet, 12.7 mm, stick-on", "4", "The recesses under the base", ""),
    ]
    extra = [
        ("Solid-core wire, 22-24 AWG, or tinned copper wire", "about 30 cm", "The hub board's 11 bare wires", "Spare capacitor and resistor legs work for the short ones."),
        ("Thin insulated wire, 24-28 AWG", "about 40 cm", "The hub board's 8 insulated wires", "A cut-up jumper wire works."),
        ("Heat-shrink tube, 2-3 mm and 5-6 mm wide", "about 60 cm", "Covering joints at the rings, buttons and cable joins", ""),
        ("Small zip ties (2.5 mm)", "about 10", "Tying the cables to the floor of the case", ""),
        ("Resistor 4.7 kΩ (stripes yellow-violet-red)", "2", "Only if the token reader isn't found ([[power]])", "Probably not needed."),
    ]

    def t(rows, a="Qty"):
        return table(["", "Item", a, "Used for", "Notes"],
                     [(TICK, f"<b>{x}</b>", f'<span class="mono">{esc(b)}</span>', esc(c), esc(d)) for x, b, c, d in rows], "list")
    return (f'<h3 id="mat-print">Printing</h3>{t(printing)}'
            f'<h3 id="mat-elec">Electronic parts</h3>{t(elec)}'
            f'<h3 id="mat-hw">Screws, inserts and other hardware</h3>{t(hardware)}'
            f'<h3 id="mat-wire">Wire and supplies</h3><p>Easy to forget: check you have these before you start.</p>{t(extra, "Amount")}'
            f'<h3 id="mat-amazon">The products I used, on Amazon.ca</h3>'
            f'<p>These are the exact products in this build. Each link searches Amazon.ca for the product by name, because '
            f'listings come and go. Any equivalent part works if it matches the sizes in the tables above. '
            f'These aren\'t affiliate links.</p>{bought_table()}'
            f'<p class="note">Not listed, because I already had them: the 1000 µF capacitor, 330 Ω resistor, M2.5 and M3 screws, '
            f'rubber feet and filament. The hub board\'s M2 × 6 screws are extra.</p>')


def hub_steps():
    S, B = W.hub_step, []
    B.append(S(1, HUB_T[1], "top", ("mark",), (),
        steps([
            "<b>Count the holes.</b> There should be 20 along the long side and 14 along the short side. If your board "
            "is different, stop: the layout in this guide only fits a 20 × 14 board.",
            "<b>Pick the top.</b> If only one side has copper rings, the <i>other</i> side is the top. If both sides have "
            "them, either side can be the top. The top is called the <b>component side</b>: the parts sit on it.",
            "<b>Lay it top up, long side toward you.</b> The far edge is the <b>back</b>, the right-hand edge is the "
            "<b>Pi side</b>. Write <b>BACK</b> along the far edge and <b>PI</b> along the right edge.",
            "<b>Learn the hole names.</b> Rows of holes are lettered <b>A to N</b> from the back edge toward you. "
            "Columns are numbered <b>1 to 20</b> from left to right. So <b>F-13</b> means row F (the 6th row from the "
            "back), column 13 (the 13th hole from the left). Lightly write A, E, J, N down the left edge and 5, 10, 15, "
            "20 along the back edge to make counting easy.",
            "<b>Dot hole F-13.</b> Pin 1 of the chip goes there.",
        ]), "The blank board, top side up, with BACK and PI written on and a dot by hole F-13."))
    B.append(S(2, HUB_T[2], "top", ("mark", "U1"), ("U1",),
        steps([
            "Find the socket: a black plastic frame with 14 legs, 7 on each side, and a small <b>notch</b> (a U-shaped "
            "cut) at one end.",
            "Turn it so the <b>notch points to the right</b>, toward the PI edge.",
            "Push its legs through the holes from the top: one row of legs into <b>row F, columns 7 to 13</b>, the "
            "other into <b>row I, columns 7 to 13</b>. It should sit flat on the board.",
            "Don't solder yet. Put a strip of masking tape across it so it can't fall out when you turn the board over "
            "later.",
            "The chip itself goes in at the very end (step 9), so it can't be damaged by heat.",
        ]), "The socket in rows F and I, columns 7-13, with its notch toward the PI edge."))
    B.append(S(3, HUB_T[3], "top", ("U1", "J"), ("J",),
        steps([
            "From the header strip, snap off <b>two 3-pin pieces</b> and <b>one 2-pin piece</b>. Hold the strip with "
            "pliers on each side of the gap and bend gently; it breaks cleanly.",
            "Each header has a short end and a long end. Push the <b>short end</b> down through the board, so the long "
            "pins stand up on the top.",
            "<b>J2</b> (3 pins, for the big LED ring): holes <b>A-6, A-7, A-8</b>.",
            "<b>J3</b> (2 pins, for the small LED ring): holes <b>A-11, A-12</b>.",
            "<b>J1</b> (3 pins, from the Pi): holes <b>G-19, H-19, I-19</b>, running front to back near the PI edge.",
            "With the marker, write a tiny label on the board beside each pin. J2: A-6 <b>5</b>, A-7 <b>G</b>, A-8 "
            "<b>D</b>. J3: A-11 <b>G</b>, A-12 <b>5</b>. J1: G-19 <b>G</b>, H-19 <b>D</b>, I-19 <b>5</b>. "
            "(5 = 5V power, G = GND, D = data.) These labels are what you'll check when you plug cables in.",
            "Tape them in place too.",
        ]), "J2 along the back edge at columns 6-8, J3 at columns 11-12, J1 near the Pi edge in column 19."))
    B.append(S(4, HUB_T[4], "top", ("U1", "J", "C"), ("C",),
        steps([
            "<b>C1</b> is the small yellow bead marked <b>104</b>. Bend its legs so they're 3 holes apart and push them "
            "into <b>F-14 and I-14</b>, just right of the socket. It can go either way round. Push it down close to the "
            "board.",
            "<b>C2</b> is the blue can. One side has a <b>light stripe with − signs</b>, and that leg is shorter. Put the "
            "<b>striped (−) leg in C-18</b> and the <b>other (+) leg in C-20</b>. Push it right down so it stands "
            "upright on the board.",
        ]) + box("warn", "Check C2 twice", bid="c2check", body="<p>If C2 goes in backwards it gets hot and can burst. Before you solder, "
            "check the stripe is on the side toward the chip (column 18).</p>"),
        "C1 in F-14 and I-14; C2 standing in C-18 (stripe, −) and C-20 (+)."))
    B.append(S(5, HUB_T[5], "bottom", ("U1", "J", "C", "joints"), ("joints",),
        steps([
            "Turn the board over <b>sideways, like turning a page of a book</b>. The BACK edge stays at the back. The PI "
            "edge is now on your <b>left</b>, and everything you see is mirror-image. All the drawings from here to step "
            "7 show this side, drawn the same way.",
            "Solder <b>two opposite corner legs</b> of the socket first (F-13 and I-7 in the drawing). Turn the board over "
            "and check the socket is still flat. If it isn't, re-melt one joint and press the socket down with a finger "
            "on the other side.",
            "Solder the other 12 socket legs, then the 8 header pins, then the 4 capacitor legs. That's <b>26 joints</b>, "
            "each ringed in the drawing. See [[skills]] for how to make a good joint.",
            "Clip the capacitor legs about 1.5 mm from the board with the flush cutters. Hold the leg as you cut so it "
            "doesn't fly off. Keep the clippings: they make good short bare wires in step 6.",
            "Don't trim the socket or header legs: they're already short.",
        ]), "The bottom (solder) side, mirror-image: the 26 joints. The chip's pin numbers are shown so you can find pin 1 from this side."))
    B.append(S(6, HUB_T[6], "bottom", ("U1", "J", "C", "joints", "bare"), ("bare",),
        steps([
            "Bare wire is wire with no plastic coating: tinned copper wire, solid wire with its plastic stripped off, or "
            "the leg clippings from step 5.",
            "Do one wire at a time, in the table's order. Cut it to the length in the <b>Cut</b> column with the ruler. "
            "Straighten it by pulling it through the pliers.",
            "Lay it flat on the pads along the route shown (for example B1: from C-7 to C-18, all along row C).",
            "Solder its two ends first, then <b>every pad it lies on</b>, one by one. The solder should flow around the "
            "wire and onto the pad.",
            "B6 and B10 turn a corner. Bend them to shape with the pliers before laying them on.",
            "The colour drawn through each wire is just to show what it carries: black = GND, red = 5V. The real wire is "
            "silver.",
        ]) + W.hub_wire_table(W.BARE, False),
        "The solder side with the 11 bare wires added."))
    B.append(S(7, HUB_T[7], "bottom", ("U1", "J", "C", "joints", "bare", "insul"), ("insul",),
        steps([
            "These wires cross over a bare wire or each other, so they need their plastic coating. Use thin insulated "
            "wire, or wires cut from a spare jumper. Use the colour in the table if you can: it makes checking easier.",
            "Cut each to the length in the table. Strip 3 mm of plastic off each end and tin the ends ([[skills]]).",
            "Bend it to follow the route in the drawing.",
            "It's soldered <b>only at its two ends</b>. Touch the iron to the solder already on that pad until it melts, "
            "push the wire end into the melted solder, take the iron away, and hold the wire still for 2 seconds while "
            "it sets.",
            "Do <b>I3, I6 and I7 first</b>: they run between the socket's legs. Check their bare ends touch only their own "
            "pad and no neighbour.",
            "Keep every wire flat on the board: there's only 5 mm of space under the board in the case. A dab of hot glue "
            "or a strip of tape holds the long ones (I1, I4, I5) down.",
        ]) + W.hub_wire_table(W.INSUL, True),
        "The solder side, finished: the 8 insulated wires added."))
    B.append(f"""<section class="step" id="hub-step-8"><h3><span class="step-n">8</span>{esc(HUB_T[8])}</h3>
<div class="step-body">{steps([
        "Hold the board up to a lamp and look at every joint with the magnifier. Look for any solder that bridges two "
        "pads that shouldn't be joined, especially between the socket's legs and the header pins. If you find one, "
        "remove it with solder wick ([[skills]]).",
        "Set the multimeter to <b>continuity</b> (the beep). Touch the probes together: it should beep.",
        "<b>The three most important tests.</b> Touch one probe to J1's 5V pin and the other to J1's GND pin: it must "
        "<b>not</b> beep. Do the same on J2 (5 to G) and J3 (5 to G). If any of them beeps, there's a short circuit: "
        "find and fix it before you go on.",
        "Then work through the table below. For each row, touch one probe to the first hole and the other to each of the "
        "other holes in turn: each one must beep. A hole from one row must never beep to a hole in a different row.",
    ])}{W.hub_beep_table()}</div></section>""")
    B.append(S(9, HUB_T[9], "top", ("U1", "J", "C", "chip"), ("chip",),
        steps([
            "Leave this until the board goes into the case ([[base]]), but here's how.",
            "A new chip's legs splay outward slightly and won't fit the socket. Lay the chip on its side on the table and "
            "roll it gently to bend one whole row of legs in a little. Do the other side. The legs should end up straight "
            "down.",
            "Find the chip's notch or dot. Turn the chip so it matches the socket's notch, <b>toward the PI edge</b>.",
            "Line up all the legs with the socket's holes and press it in evenly with your thumb.",
            "Look along both sides: no leg should be folded under or outside the socket.",
        ]), "The finished top side: the chip in its socket with its notch toward the PI edge."))
    return "\n".join(B)




def cover():
    today = date.today().strftime("%B %Y")
    hero = jpeg(CAD_OUT / "case-hero.png", "case-hero") or "renders/perf_top.jpg"
    return f"""<section class="cover">
<div class="cv-top"><span class="eyebrow">Disc console · the complete build</span>
<h1>Building the Domino</h1>
<p class="sub">Every step from an empty printer bed to a console under the TV: printing, soldering, wiring,
assembly, software and first use, written for a first-time builder.</p></div>
<img class="cv-img" src="{hero}" alt="Rendered picture of the finished console with a disc in the well and the panda token in its slot">
<div class="cv-grid">
<div><b>You will build</b><span>the printed case, discs and tokens, the electronics inside, and the software set-up</span></div>
<div><b>Time</b><span>about 4-5 days of printing, plus 12-15 hours of hands-on work over several sessions</span></div>
<div><b>Skill</b><span>none needed. [[skills]] teaches the soldering, and every step is shown</span></div>
<div><b>Edition</b><span>{today}</span></div>
</div></section>"""


def toc(pages):
    rows = []
    for sec, ps in SECTIONS:
        rows.append(f'<div class="toc-sec">{esc(sec)}</div>')
        for k, t, tm in ps:
            rows.append(f'<a class="toc-row" href="#{k}"><span class="toc-n">{NUM[k]}</span><span class="toc-t">{esc(t)}'
                        f'{f" <i>{esc(tm)}</i>" if tm else ""}</span><span class="toc-dots"></span><span class="toc-p">{pages.get(k, "")}</span></a>')
            for a, st in SUBS.get(k, []):
                rows.append(f'<a class="toc-sub" href="#{a}"><span class="toc-t">{esc(st)}</span><span class="toc-dots"></span>'
                            f'<span class="toc-p">{pages.get(a, "")}</span></a>')
    return (f'<section class="toc" id="contents"><h2 class="toc-h">Contents</h2>'
            f'<p class="toc-hint">Everything in blue-grey with a dotted underline is a link, here and throughout the guide. '
            f'Each Part also has a Contents link at its top right, and the PDF has bookmarks.</p>{"".join(rows)}</section>')


def stage_table():
    rows = []
    for sec, ps in SECTIONS[:-1]:
        what = {
            "Getting ready": "Read the guide, learn the words, gather the tools and materials.",
            "3D printing": "Set up the printer, print eleven small fit tests, then the case, the discs and the tokens.",
            "Electronics": "Learn to solder, prepare the readers, build the hub board, wire the rings and buttons, make the cables.",
            "Assembly": "Fit the brass inserts, build the deck and the base, plug everything together, test, and close the case.",
            "Software and first use": "Install the software (if needed), set up the children, discs and controllers, then a heat test and a test week.",
        }[sec]
        parts = ", ".join(f"[[{k}]]" for k, _, _ in ps)
        rows.append((f"<b>{esc(sec)}</b>", esc(what), parts))
    return table(["Stage", "What you do", "Parts"], rows, "list stages")


A = CAD_OUT / "assembly"
PCB = Path(__file__).resolve().parent.parent / "pcb" / "hub"


def body(pages):
    fix = lambda s: (s.replace("technique D in section 8", "joint D in [[skills]]")
                      .replace(" <code>wiring_page.py</code> checks this layout against the circuit, as it does the perfboard.", ""))
    L = W.LEN
    return f"""{cover()}
{toc(pages)}

{part("start")}
<p class="lede">This guide takes you from a pile of parts and two spools of plastic to a working console. Every
print, solder joint, wire and screw is shown. You don't need any electronics or 3D printing experience: anything
technical is explained when it comes up, and the words are explained in [[words]].</p>
<h3 id="stages">The whole build at a glance</h3>
{stage_table()}
{view(CAD_OUT / "case-exploded.png", "case-exploded", "The console's printed parts lifted apart", "<b>What you're building.</b> From the top: the panda token and a game disc; the white deck with the black pause cap; under it the token dish, the well floor and the button bracket; and the black base, which holds the Pi, the token reader, the hub board and the front USB ports.", "half")}
<h3 id="howto">How to use this guide</h3>
{steps([
    "<b>Read each Part all the way through before you start it.</b> It's much easier to do a step when you know what comes next.",
    "<b>Tick each box as you finish it.</b> Every action has a box. If you stop for the day, you'll know exactly where you got to.",
    "<b>Do the Parts in order.</b> Some later steps can't be undone easily. The printing can run in the background while you do the electronics: start the long case prints first, then solder while they print.",
    "<b>Match what you see to the pictures.</b> Most steps have a drawing or picture of exactly what it should look like when the step is done. The parts added in that step are orange.",
    "<b>Don't rush, and test as you go.</b> The checks in [[power]] catch nearly every mistake before it can do any harm.",
])}
<h3 id="colours">The colour code</h3>
<p>Every wire in this guide has a colour that tells you what it carries. You don't have to use these exact colours,
but using one code throughout makes checking much easier. The jumper wires peel apart into single wires of each colour.</p>
<div class="legend">{"".join(f"<span><span class='chip c-{k}'></span><b>{esc(c)}</b> {esc(s)}</span>" for k, (c, s) in W.WIRE.items())}</div>
{box("warn", "Safety", bid="safety", body="<ul>"
    "<li><b>The soldering iron's tip is 200-350 °C.</b> Always put it back in its stand. Never touch the metal part. Unplug it when you take a break.</li>"
    "<li><b>The printer's nozzle and bed are hot</b> while it prints and for a while after. Keep fingers clear of the moving parts; pause the printer before you reach in.</li>"
    "<li><b>Wear safety glasses</b> when cutting wires and legs: the cut ends fly.</li>"
    "<li><b>Work with a fan or open window.</b> Don't breathe solder smoke. Wash your hands after soldering, especially before eating.</li>"
    "<li><b>Keep the Pi unplugged</b> while you do any wiring. Switch on only after the checks in [[power]].</li>"
    "<li><b>Keep the hot iron away from printed parts</b> unless you're fitting an insert: it melts the plastic at a touch.</li>"
    "<li>Work on a heat-proof surface: a ceramic tile or a silicone mat. Keep small parts, coins and screws away from small children.</li></ul>")}
{box("info", "Before you begin: three things to check", bid="checkfirst", body="<ol>"
    "<li><b>The perfboard has 20 × 14 holes.</b> Count them. The hub board layout only fits this size.</li>"
    "<li><b>The token reader works in its holder.</b> Fit test 07 ([[tests]]) checks the reader, its holder and the token "
    "slot together. Do it before you print the base, which takes many hours.</li>"
    "<li><b>Find the Pi's J2.</b> It's a pair of small holes labelled \"J2\", next to the small battery connector (J5) on "
    "the Pi 5. The power button connects there ([[buttons]]).</li></ol>")}
<h3 id="credits">Where the idea came from</h3>
<p>Domino was inspired by <b>Skiva</b>, the console Simon Edwardsson built and wrote about in
<a class="xref" href="https://simedw.com/2026/12/10/skiva-retro-console/">I built a retro game console for my kids</a>
(10 December 2026). The big ideas come from there: games as little records with an NFC tag inside, an animal token for each
child, lifting the disc to save, a ring of lights that counts down the day's play time, and a parent giving extra time
from a phone. Domino's case, circuit board and software were made separately for this project. It isn't connected
to or endorsed by Skiva. Thank you, Simon, for sharing it.</p>
</section>

{part("words")}
<p>You'll meet these words in the guide. Come back to this page whenever one is unclear.</p>
<dl class="gloss">{"".join(f"<div><dt>{t}</dt><dd>{d}</dd></div>" for t, d in GLOSSARY)}</dl>
</section>

{part("tools")}
<p>Tick each tool off once you have it on your bench. Everything not marked optional is needed.</p>
{tools_table()}
</section>

{part("materials")}
<p>Lay all of these out and tick them off before you start.</p>
{materials_tables()}
</section>

{part("printer")}
<p>Everything printed is PLA+, in black and white, on the Ender-3 V2. This Part sets up Cura (the slicer) once, so
every print comes out the right size. The parts are already designed for this printer: it prints round holes about
0.6 mm small, and every hole in the files is made big enough to allow for that.</p>
<h3 id="slicer">Slicer settings</h3>
{steps([
    "Open Cura and choose the <b>Creality Ender-3 V2</b> printer profile.",
    "Load PLA+ settings: nozzle <b>210 °C</b>, bed <b>60 °C</b>.",
    "Set these for every part in this build (Cura's <i>Custom</i> settings):",
])}
{table(["Setting", "Value", "Why"], [
    ("Layer height", "<b>0.2 mm</b>", "The pause layers below are counted in 0.2 mm layers."),
    ("Wall line count", "<b>3</b>", "Strong edges and screw holes."),
    ("Top / bottom layers", "<b>4 / 4</b>", ""),
    ("Infill", "<b>20 % gyroid</b> (<b>25 %</b> for the deck and the base)", "Stiffer case halves."),
    ("Generate support", "<b>Off</b>", "No part needs support. Support would fill the coin pockets."),
    ("Build plate adhesion", "<b>Skirt</b> for small parts, <b>None</b> for the deck and the base", "The deck and base are 218 × 190 mm and only fit the 220 × 220 bed with no skirt or brim."),
    ("Bridging", "<b>On</b> (Cura's default)", "The base's rear port window bridges 44 mm."),
], "list")}
{steps([
    "Every file is already turned the right way up for the bed: don't rotate parts unless this guide says so.",
    "Save these settings as a profile named <b>Domino PLA+</b> so every part uses the same ones.",
    "Some ready-made printer files for this printer are in <span class='mono'>cad/out/gcode</span> (the test parts and the two token colours).",
], start=4)}
<h3 id="pausing">How to pause a print to add a coin</h3>
<p>The discs, tokens and fit test 01 have a hidden pocket for an NFC coin. The printer stops partway, you drop the
coin in, and the printer seals it inside.</p>
{steps([
    "In Cura: <b>Extensions → Post Processing → Modify G-Code → Add a script → Pause at height</b>.",
    "Set <b>Pause at: Layer Number</b> and the layer this guide gives (layer <b>13</b> for coins). Leave the parking position as it is, so the head moves out of the way.",
    "For tokens, add a second script, <b>Filament Change</b> (or another Pause at height), at layer <b>26</b> for the colour swap.",
    "Check in Cura's <b>Preview</b>: drag the layer slider to the pause layer. The coin pocket should be fully built but still open. (If you ever use a <i>raft</i>, Cura counts the raft's layers too, so the number changes. This build doesn't use a raft.)",
    "When the printer pauses, put a small dab of glue stick in the pocket, press the coin in flat with a finger (the nozzle is hot: keep clear of it), and press <b>Resume</b> on the printer or in OctoPrint.",
])}
</section>

{part("tests")}
<p>Before the big case parts (many hours each), print eleven small pieces that check every fit: holes, slots, buttons
and the lid. Most are cut straight out of the real case parts, so if a test fits, the real part will too. Start with
01-03 (quick, and they check the printer's own sizing), then the rest.</p>
{view(Path(__file__).parent / "test prints" / "test-prints.png", "test-prints", "The eleven fit test pieces as they lie on the bed", "<b>The fit tests.</b> The files are in the folder <span class='mono'>cad/test prints</span>, numbered 01 to 10.")}
<h3 id="testlist">The eleven fit tests</h3>
{table(["", "Test", "Colour", "You'll need", "It passes when"], [(TICK, f"<b>{a}</b>", b, c, d) for a, b, c, d in [
    ("01 Coin pocket", "black", "one NFC coin", "With a pause at layer 13, the coin sits flat below the top of the pocket. Afterwards a reader detects it through the floor."),
    ("02 Token slot", "either", "a printed token", "The token's tab drops in about 29 mm with no aiming or pushing: easy for a child."),
    ("03 Insert holes", "black", "M2.5 and M3 inserts", "Front row M2.5, back row M3. The middle hole of each row is the size the case uses: the insert goes in straight and grips. Practise inserts here ([[inserts]])."),
    ("04 Power button", "black", "a push button and its nut", "The button goes through the hole without forcing, its flange sits in the round bezel, and the nut tightens from behind."),
    ("05 USB mount", "black", "the front USB mount and nut", "The collar goes through, the plate sits flat outside, and the nut tightens against the raised ring inside."),
    ("06 Pause button", "white", "the pause cap, bracket, a button, 2 M3 inserts, 2 M3 × 8 screws", "Press the cap: it clicks and springs back, with no rubbing."),
    ("07 Token reader", "black", "the reader holder and reader bars ([[caseprint]]), an NFC reader with its pins soldered ([[readers]]), 8 M3 inserts, 8 M3 × 6 screws, a token", "Build it as in [[base]], but slide the loaded holder onto the posts from the back, under the slot. The reader sits flat with no rattle and nothing on it touches the slot. The token drops in fully, and it reads (once the reader is wired)."),
    ("08 Dish and halo", "white", "the token dish, the halo clamp and the two ring clamps ([[caseprint]]), both LED rings, 7 M3 inserts, 7 M3 × 6 screws", "Both rings are clamped tight: nothing rattles when you shake it, and neither ring can be turned with a finger. The LEDs show as soft dots through the white plastic."),
    ("09 + 10 Lid fit", "black + white", "both pieces", "The white corner's lip drops into the black corner with a little play, and the outsides line up."),
    ("11 Hub screw", "black", "one M2 × 6 screw", "The screw turns in with a small screwdriver, cuts its own thread and holds when you tug it. If it splits the post or won't bite, the hole needs changing before you print the base."),
]], "list")}
{box("info", "If a test doesn't fit", "<p>Don't print the case yet. Take a photo of the test and note what's wrong (too "
    "tight, too loose, won't click). The sizes are set in the case files and can be changed in a few minutes, then "
    "reprint just that test. Tests 04, 05 and 07 were changed after the first round of tests, so print them again even "
    "if you've printed them before. Test 11 is new. The <b>token dish</b> has changed too (25 December 2026): use the new file.</p>")}
</section>

{part("caseprint")}
<p>Eleven parts make the case. The deck and the base are big prints that take many hours each; Cura shows the time
before you start. Print them one at a time, and check the first layer goes down well before you leave the printer.</p>
<h3 id="caselist">The eleven case parts</h3>
{table(["", "Part", "File", "Colour", "How it lies on the bed", "Notes"], [(TICK, f"<b>{a}</b>", f'<span class="mono">{b}</span>', c, d, e) for a, b, c, d, e in [
    ("Deck (the top)", "case-lid.stl", "white", "top face down", "25 % infill. No skirt or brim."),
    ("Base (the bottom)", "case-base.stl", "black", "floor down", "25 % infill. No skirt or brim. The rear port window bridges 44 mm."),
    ("Well floor", "well-floor.stl", "black", "disc side down", ""),
    ("Token dish", "token-dish.stl", "white", "top face down", "Its top face sits flat on the bed."),
    ("Ring clamps", "ring-clamps.stl", "white", "flat, raised curve up", "Two pieces in one file, a left and a right. They hold the small LED ring."),
    ("Halo clamp", "halo-clamp.stl", "white", "flat", "A thin C, 1.8 mm thick. It holds the big LED ring."),
    ("Pause cap", "pause-cap.stl", "black", "top (the \"II\") down", "Its flange is a 45° cone, so it needs no support."),
    ("Button bracket", "button-bracket.stl", "black", "flat", ""),
    ("Reader holder", "reader-holder.stl", "black", "foot down", "It stands the token reader behind the slot."),
    ("Reader bars", "reader-bars.stl", "black", "flat", "Two the same in one file. They clamp the token reader into its holder."),
    ("Disc reader stop", "disc-stop.stl", "black", "plate down, lip up", "A small tab, about 10 × 17 mm. Add a brim if it won't stick."),
]], "list")}
<p>All the files are in <span class="mono">cad/out</span>. The black small parts can share one print, and so can the white ones.</p>
<h3 id="afterprint">Cleaning up the prints</h3>
{steps([
    "Let the bed cool before you lift a big print off: it releases more easily, and the print won't bend.",
    "Pull off any fine strings with your fingers, and trim any blobs with the hobby knife, cutting away from yourself.",
    "Check every round hole is clear. If a little plastic has drooped into one, clear it gently with the knife's tip.",
    "Check the vents (in the floor and the sides) are open all the way through: they keep the Pi cool.",
    "Put the deck on the base. It should sit down all round, the same as fit tests 09 and 10.",
])}
{view(CAD_OUT / "case-back.png", "case-back", "The back of the finished console", "<b>The back of the case:</b> the rear port window (for the power and HDMI cables), the power button and the air vents.", "half")}
</section>

{part("discs")}
<p>Each game has its own disc, and each child has their own animal token. Both have an NFC coin sealed inside:
that's how the console knows which game and which child. Print as many as you need now; you can always print more later.</p>
<h3 id="discprint">Game discs</h3>
{steps([
    "Load <span class='mono'>cad/out/game-disc.stl</span> in Cura, label side up, in <b>black</b>.",
    "Add a <b>Pause at height at layer 13</b> ([[printer]]).",
    "At the pause: a dab of glue stick, coin in flat, resume.",
    "When it's done, stick the game's <b>2 inch round label</b> in the recess in the middle.",
    "Write the game's name on a piece of tape on the back until you assign it ([[setup]]).",
])}
<h3 id="tokenprint">Player tokens</h3>
<p>Six animals. Each is printed in two colours: the body, then the face features in the other colour.</p>
{table(["Animal", "File", "Body colour", "Layer 13", "Layer 26"], [(f"<b>{a}</b>", f'<span class="mono">token-{a.lower()}.stl</span>', b, "coin", f"swap to {c}") for a, b, c in [
    ("Panda", "white", "black"), ("Bunny", "white", "black"), ("Dog", "white", "black"),
    ("Bear", "black", "white"), ("Cat", "black", "white"), ("Bird", "black", "white")]], "list")}
{steps([
    "Load the token file in Cura, face up, and start with its <b>body colour</b> loaded.",
    "Add a <b>Pause at height at layer 13</b> for the coin and a <b>Filament Change at layer 26</b> for the features.",
    "At the layer 13 pause: glue stick, coin in flat, resume.",
    "At the layer 26 pause: swap the filament to the other colour (unload, load, and push a little through until the new colour comes out clean), then resume.",
    "Try the finished token in fit test 02 (the slot): it should drop in easily.",
])}
{view(CAD_OUT / "parts.png", "parts", "The printed discs and animal tokens", "<b>A game disc, the pause cap and the six animal tokens.</b>")}
</section>

{part("know")}
<p>Here are the small electronic parts, drawn large. For each one, the drawing shows how to tell which way round it goes.</p>
{W.fig_components()}
<h3 id="rightway">The three parts that must go the right way round</h3>
{table(["Part", "How to tell", "What happens if it's wrong"], [
    ("<b>The chip</b> (74AHCT125)", "A notch (U-shaped dent) at one end, and often a dot next to pin 1.", "It won't work, and it can be damaged."),
    ("<b>The blue capacitor</b> (1000 µF)", "A light stripe with − signs down one side; that leg is also shorter.", "It gets hot and can burst."),
    ("<b>Power wires</b> (red, orange, black)", "The labels you write on the board and the pin numbers in this guide.", "Power on the wrong pin can damage the Pi or a reader."),
], "list")}
<p>Everything else (the small yellow capacitor, the resistor, the buttons) can go either way round.</p>
</section>

{part("skills")}
<p>Everything in this build uses three skills. If you've never soldered, spend an hour practising on a <b>spare
perfboard</b> and some leg clippings or spare jumper wires before you touch the real parts. It's time well spent.</p>
<h3 id="skill1">Skill 1: making a solder joint</h3>
{steps([
    "Heat the iron to 330 °C. Wipe the tip on the brass wool, then touch a little solder to it so the tip is shiny. That's <b>tinning the tip</b>; do it every few joints.",
    "Hold the iron so its tip touches <b>both the pad and the leg</b> at the same time.",
    "After 1-2 seconds, touch the solder wire to the <b>other side of the leg</b>, not to the iron. It should melt and flow around the leg onto the pad.",
    "Feed in just enough to make a small, shiny cone, like a tiny volcano around the leg. Take the solder away first, then the iron.",
    "Don't move anything for 2 seconds while it sets.",
])}
{table(["Good joint", "Bad joint", "How to fix it"], [
    ("Shiny, smooth cone that covers the pad", "Dull, grey, lumpy (a \"cold joint\")", "Re-heat it for 2 seconds; add a touch of solder"),
    ("Just enough to cover the pad", "A ball sitting on top, not touching the pad", "Re-heat, pressing the iron on the pad as well as the leg"),
    ("Each joint on its own pad", "Solder bridging two pads (a \"bridge\")", "Lay solder wick over it, press the iron on the wick, and the solder soaks up"),
], "list")}
<h3 id="skill2">Skill 2: stripping and tinning a wire</h3>
{steps([
    "Put the wire in the strippers' 26 AWG notch (or the self-adjusting jaws) 3 mm from the end. Squeeze, then pull the plastic off.",
    "Twist the fine strands together between your fingers so none stick out.",
    "Touch the iron to the strands and feed a little solder in until they're all silver. Now the end is <b>tinned</b>, and it will solder in a second.",
    "If you're joining it to something with heat-shrink, <b>slide the heat-shrink onto the wire first</b>. It can't go on afterwards.",
])}
<h3 id="skill3">Skill 3: testing with the multimeter</h3>
{steps([
    "Turn the dial to the <b>continuity</b> setting: the symbol looks like a sound wave or a small speaker.",
    "Touch the two probes together. It should beep. If not, try the setting next to it.",
    "Touch the probes to two points. <b>Beep</b> means they're connected. <b>No beep</b> means they're not. That's all the testing in this guide.",
])}
<h3 id="joints">The six joints in this build</h3>
<p>These drawings show every kind of joint you'll make. The later steps refer to them by letter (joint A, joint B, and so on).</p>
{W.fig_techniques()}
</section>

{part("big")}
<p>Before you build, here's what connects to what. The <b>Raspberry Pi</b> is the brain. The two <b>NFC readers</b>
detect the disc and the token. The <b>hub board</b>, which you'll build, boosts the Pi's signal so it can drive the two
<b>LED rings</b>. Two <b>buttons</b> pause the game and switch the console on and off. Everything else (TV, controllers,
power) plugs in with ordinary cables.</p>
{W.fig_overview()}
<p>Most connections are made with jumper wires that simply push onto the Pi's pins. The only soldering is on the hub
board, the LED rings, the buttons and the readers' pin strips.</p>
{view(CAD_OUT / "case-inside.png", "case-inside", "The base with the deck removed, showing where the parts sit", "<b>Inside the case, deck removed.</b> The disc reader and LED rings (orange) hang under the deck's well and dish; the Pi (green) sits at the back right; the grey blocks show the room the plugs and cables need.", "half")}
</section>

{part("readers")}
<p>The two red NFC readers are identical. One goes under the disc well (the <b>disc reader</b>), the other in the base
(the <b>token reader</b>).</p>
{steps([
    "On each reader, find the tiny 2-way switch (a red or blue block with two white levers marked 1 and 2). With a small screwdriver or toothpick, set <b>lever 1 to ON</b> and <b>lever 2 to OFF</b>. This puts the reader in the mode the console expects.",
    "Find the row of <b>4 holes</b> labelled GND, VCC, SDA, SCL (not the row of 8). Snap a 4-pin piece off the header strip that came with the reader.",
    "Fit it exactly as the drawing below shows for each reader (they're fitted differently, because they sit differently in the case). Solder all 4 pins (joint C, [[skills]]). Do the first pin, check the strip is straight, then do the other three.",
    "Write down the order printed by the pins on your board. It's usually GND, VCC, SDA, SCL. You'll need it in [[cables]].",
])}
{W.fig_readers()}
{W.fig_reader_mount()}
{box("warn", "Never connect a reader to 5V", bid="never5v", body="<p>The reader's VCC pin goes to the Pi's <b>3.3V</b> pin (pin 1 or pin 17, orange "
    "wire). Pins 2 and 4 are 5V and will damage the reader.</p>")}
</section>

{part("bb")}
<p>This Part is optional, but it's the best way to know the LED rings, the chip and the software all work before you
solder anything permanent. A breadboard needs no soldering: everything pushes in. You'll need the LED rings already
wired ([[rings]]), so many people do that first, then come back here. You also need the console software installed
on the Pi ([[software]]).</p>
{box("info", "How a breadboard works", bid="bbworks", body="<p>Inside, hidden metal strips join the holes. In the middle area, the 5 holes "
    "a-e in each numbered column are joined to each other, and so are f-j. The groove down the middle separates them. "
    "Along the top and bottom edges, each long row (a <b>rail</b>) is joined along its whole length: marked + (red) and − "
    "(blue). Some boards break each rail in the middle; the two links W15 and W16 below get round that.</p>")}
{fix(W.fig_breadboard())}
{steps([
    "<b>Lay the board down</b> with column 1 on the left and row a at the top. Find the + and − markings by its rails. The drawing has − on the outside of each pair; if yours is the other way round, swap which rail each jumper goes to, keeping red on + and black on −.",
    "<b>The chip:</b> roll its legs straight ([[hub]], step 9). Turn it so the <b>notch points left</b>, toward column 1. Push it in across the middle groove: one row of legs into f10-f16, the other into e10-e16. Press evenly with your thumb.",
    "<b>Top jumpers W1-W5</b>, from row a to the top rails: three red to + (W1, W2, W4) and two black to − (W3, W5). Use short male-male jumpers, or bent solid wire.",
    "<b>Bottom jumpers W6-W9</b>, from row j to the bottom rails: W7 red to +; W6, W8 and W9 black to −.",
    "<b>Rail links W15 and W16:</b> top + to bottom + at column 29, top − to bottom − at column 30.",
    "<b>C1</b> (yellow, 104) across the two top rails at column 9. Either way round.",
    "<b>C2</b> (blue can) across the bottom rails at column 6: the long (+) leg in the + rail, the striped (−) leg in the − rail.",
    "<b>Headers:</b> a 3-pin strip (J2) into i20, i21, i22 and a 2-pin strip (J3) into i27, i28, long pins up. Then jumpers W11-W14 to the rails, and <b>W10</b> (green) from h12 to h22.",
    "<b>LED rings:</b> big ring's cable onto J2 (i20 red, i21 black, i22 green); small ring's cable onto J3 (i27 red, i28 black).",
    "<b>The Pi, switched off and unplugged:</b> three male-female jumpers, female end on the Pi's pins. Pin 19 (green) to g11, pin 14 (black) to the bottom − rail, and last, pin 2 (red) to the bottom + rail. [[cables]] shows where the pin numbers are.",
    "<b>Test before power:</b> multimeter on the bottom + and − rails: it must not beep.",
    "Plug in the Pi's power. After it starts up, a dot of light should start circling the ring. If nothing lights, check W10, the green wire into g11 and the rail links.",
])}
{photo("renders/bb.jpg", "Rendered photo of the breadboard test", "<b>The breadboard test, built.</b> The same holes as the drawing above. Short jumpers are shown as cut wire lying flat; ordinary jumper wires work just as well, they just loop up.")}
{W.bb_jumper_table()}
</section>

{part("hub")}
{box("info", "Two ways to build the hub", "<p>By hand on the perfboard (this Part), or as a ready-made circuit board "
    "you order ([[hubpcb]]). Both do exactly the same job and fit in the same place with the same cables, so choose one. "
    "The circuit board is much easier if you're new to soldering, but takes about a week to arrive.</p>")}
<p>The hub board is the one real circuit in the build: a small board with a chip that boosts the Pi's LED signal. It
takes nine steps. The drawings show the board hole by hole, and each step's new parts are outlined in orange.</p>
<p><b>Steps 1-4</b> put the parts in from the top. <b>Steps 5-7</b> are soldering on the bottom. <b>Step 8</b> tests it.
<b>Step 9</b> fits the chip.</p>
<h3 id="hubparts">The parts on the hub board</h3>
{W.hub_parts_table()}
{hub_steps()}
<h3 id="hubside">How it sits in the case</h3>
{W.fig_hub_side()}
<h3 id="hubphotos">What the finished board looks like</h3>
{photo("renders/perf_top.jpg", "Rendered photo of the finished hub board, top", "<b>Top (component side), finished.</b> Seen from the front. J2 and J3 stand along the back edge, J1 down the Pi side on the right, and the blue capacitor C2 at the back-right corner with its stripe toward the chip. The chip's notch faces J1, so its printing reads upside down from here; that's correct. Your board may be a different colour.")}
{photo("renders/perf_bottom.jpg", "Rendered photo of the hub board, solder side", "<b>Bottom (solder side), finished,</b> turned over sideways like a page, so the Pi edge is on the left. The silver lines are the bare wires (B1-B11), soldered at every pad. The coloured ones are the insulated wires (I1-I8), soldered only at their ends.")}
</section>

{part("hubpcb")}
<p class="lede">Instead of wiring the hub by hand, you can order it as a ready-made circuit board. It does exactly the
same job, sits on the same four posts, and has J1, J2 and J3 in the same places, so nothing else in the build
changes: the same cables plug into the same pins.</p>
{box("info", "Choose one", "<p>Build the hub either by hand ([[hub]]) or as this board, not both. The board is the "
    "easier choice for a first-time solderer: about 30 joints on parts that push through holes, and no wires to cut or "
    "lay. It takes about a week to arrive from PCBWay and costs about US$5-10 for five boards plus shipping.</p>")}
{view(PCB / "render-3d.png", "pcb-3d", "The Domino hub circuit board with its parts fitted", "<b>The hub circuit board, built.</b> The chip socket and resistor in the middle, the ring headers J2 and J3 at the back, J1 from the Pi on the right, the tall capacitor C2 at the back right, the expansion header J4 along the front, the four test pads, and the optional power light. The panda is printed on both sides.")}
<h3 id="pcb-what">What's on the board</h3>
{table(["Part", "What it is", "Fit it?"], [
    ("<b>U1</b> + socket", "the 74AHCT125 chip, in a 14-pin socket", "yes"),
    ("<b>C1</b>", "the small yellow 100 nF capacitor (104)", "yes"),
    ("<b>C2</b>", "the blue 1000 µF capacitor", "yes: stripe toward the chip"),
    ("<b>R1</b>", "the 330 Ω resistor (orange-orange-brown)", "yes, or a wire link (see the R1 instruction below)"),
    ("<b>J1, J2, J3</b>", "pin headers for cable 3 (from the Pi), cable 4 (big ring) and cable 5 (small ring)", "yes"),
    ("<b>J4</b>", "a 10-pin expansion header", "optional"),
    ("<b>R2, LED1</b>", "a 1 kΩ resistor and a 3 mm LED: a power light", "optional"),
    ("<b>DOUT, DIN, GND, 5V</b>", "test pads for the multimeter", "nothing to fit"),
    ("<b>JA2, JA3, JA4</b>", "small gold pads joined by a thin bar", "leave alone (they're for J4)"),
], "list")}
<h3 id="pcb-order">Order the boards</h3>
{steps([
    "On the computer, find <span class='mono'>domino-hub-gerbers.zip</span> in the folder <span class='mono'>Disc Console\\pcb\\hub</span>. That one file is everything the factory needs.",
    "Go to <b>pcbway.com</b>, choose <b>PCB Instant Quote</b>, then <b>Quick-order PCB</b>, and upload the zip with <b>Add Gerber file</b>.",
    "Check it reads the board as <b>60 × 40 mm</b> and <b>2 layers</b>.",
    "Set the options in the table below; leave anything not listed as it is.",
    "Save to cart, pay, and choose shipping. It arrives in about a week.",
])}
{table(["Option", "Choose"], [
    ("Quantity", "<b>5</b> (the minimum; the spares cost almost nothing)"),
    ("Layers / Material / Thickness", "<b>2</b> / <b>FR-4</b> / <b>1.6 mm</b>"),
    ("Solder mask / Silkscreen", "<b>Green</b> / <b>White</b> (any mask colour works; green is cheapest and easiest to read)"),
    ("Surface finish", "<b>HASL lead-free</b>"),
    ("Finished copper", "<b>1 oz</b>"),
    ("Remove product No.", "<b>Specify a location</b> (the board marks the spot with \"WayWayWay\" on the back; free)"),
    ("Assembly", "<b>none</b>: you solder the parts"),
], "list")}
<h3 id="pcb-build">Build it</h3>
{view(PCB / "render-top.png", "pcb-top", "The hub circuit board from above with every part labelled", "<b>The board from above, as it sits in the case:</b> the back edge at the top, the Pi side on the right. Every pin and part is labelled on the board.")}
<p>Each part goes in from the top (the side with the labels and the small panda) and is soldered on the bottom
(joint technique in [[skills]]). Trim each leg to about 1.5 mm after soldering.</p>
{steps([
    "<b>The socket (U1):</b> push it in with its <b>notch toward \"PI SIDE\"</b>, the right-hand edge. Hold it with tape, turn the board over, solder two opposite corner pins, check it sits flat, then solder the other 12. Leave the chip out for now.",
    "<b>R1, 330 Ω:</b> bend the legs to fit and push it into R1's two holes, either way round. If your big ring already has a 330 Ω soldered at its DIN pad ([[rings]]), put a clipped leg across R1's holes instead, as a plain wire.",
    "<b>C1, 104:</b> one leg in the square hole, the other in the next hole along (for legs 2.5 mm apart) or the one after (5 mm apart). Either way round.",
    "<b>J1, J2, J3:</b> the short ends of the pins through the board, long pins pointing up. Solder one pin of each, check it stands straight, then the rest.",
    "<b>Optional, J4:</b> a 10-pin header strip in J4 the same way, only if you want the expansion channels.",
    "<b>Optional, the power light:</b> R2 (1 kΩ, brown-black-red) either way round; LED1 with its <b>flat side and shorter leg to the square pad</b>.",
    "<b>C2 last:</b> the stripe (−) toward the chip, where the board says \"(−) stripe\"; the long leg in the square + hole. Push it right down so it stands upright.",
    "<b>Leave the JA links alone:</b> the three pairs of small gold pads joined by a thin bar. Cutting one is only for using J4.",
])}
<h3 id="pcb-test">Test it</h3>
<p>With the chip still out, use the multimeter's beep ([[skills]]):</p>
{steps([
    "Test pad <b>5V</b> to test pad <b>GND</b>: must <b>not</b> beep. Nor J2's 5V to G, nor J3's 5V to G.",
    "Test pad <b>DIN</b> to J1's <b>DATA</b> pin: beeps.",
    "Look over every joint from the bottom with the magnifier: no solder bridging two pads.",
    "Push the chip in when the board goes into the case: notch toward the Pi side, as on the socket ([[hub]], step 9 shows how to straighten its legs).",
    "After switching on ([[power]]): the power light (if fitted) is on. With the multimeter on DC volts, black probe on the <b>GND</b> pad and red on <b>5V</b>, it reads about 5 V.",
])}
{view(PCB / "render-bottom.png", "pcb-bottom", "The bottom of the hub circuit board", "<b>The bottom (solder side)</b>, seen as a mirror image: the bigger panda, the board's name and date, and short notes on the expansion header. Every part's legs come through here to be soldered.", "half")}
<h3 id="pcb-extras">The extras: expansion header and power light</h3>
<p><b>Expansion header J4.</b> The chip has four channels and Domino uses one. The other three go to J4, each turning a
3.3 V signal from a Pi pin into a 5 V one (2A in → 2Y out, 3A → 3Y, 4A → 4Y), with 5V and GND pins alongside, for a
third LED strip or another 5 V gadget later. Each spare input is held at GND by a JA link so it can't float while
unused. To use a channel, cut its link's thin bar with a craft knife (JA2 is on the bottom, JA3 and JA4 on the top),
check with the multimeter that the A pin no longer beeps to GND, then connect the Pi pin to that A pin. For an LED
strip, put a 330 Ω resistor between the Y pin and the strip's data input.</p>
<p><b>Power light.</b> LED1 lights whenever the board has 5V, a quick check that power is reaching the hub. It's
optional; the board works the same without it.</p>
<p><b>In the case:</b> fit it exactly like the hand-wired board ([[base]], \"The hub board\"): top side up, J1 toward
the Pi, screwed to the four posts. Cables 3, 4 and 5 plug onto J1, J2 and J3 by the printed labels. J4 with plugs on it, and
the light, clear everything in the case.</p>
<p class="note">The full specification, parts list and design files are in <span class="mono">Disc Console\\pcb\\hub</span> (<span class="mono">SPEC.md</span>).</p>
</section>

{part("rings")}
<p>The two LED rings connect in a chain: the hub board feeds the big ring, and the big ring passes the signal on to
the small ring. Do this before the rings go into the deck ([[deck]]).</p>
{fix(W.fig_rings())}
{steps([
    f"<b>Make the big ring's cable (cable 4):</b> three {L['ring24'][0]} cm jumpers (red, black, green), female at one end. Cut the plug off the other end and strip and tin it (joint A).",
    "<b>Make the small ring's cable (cable 5):</b> the same, with just red and black.",
    "<b>Big ring, power:</b> solder the red wire to the pad marked <b>5V</b> (or VCC) and the black to <b>GND</b> (joint C).",
    "<b>Big ring, data:</b> trim one leg of the 330 Ω resistor to 5 mm and solder it straight onto the <b>DIN</b> (data in) pad. Slide heat-shrink onto the green wire, solder the wire to the resistor's other leg, and shrink the tube over the whole resistor (joint D). <i>Building the hub as the circuit board ([[hubpcb]])? Its R1 does this job: solder the green wire straight to DIN instead, with heat-shrink over the joint.</i>",
    f"<b>The chain (cable 6):</b> a {L['chain'][0]} cm green wire with no plugs. Solder one end to the big ring's <b>DOUT</b> (data out) pad and the other to the small ring's <b>DIN</b> pad.",
    "<b>Small ring:</b> red to 5V, black to GND. Its DOUT pad stays empty.",
    "Point all the wires toward the front, so they come out between the dish's arms when the rings are fitted.",
    "Label the plug end of each cable with tape: \"4\" and \"5\".",
])}
</section>

{part("buttons")}
{W.fig_buttons()}
{steps([
    "<b>Pause button into its bracket:</b> push a 12 mm button up through the hole in the printed <b>button bracket</b> and tighten its nut underneath with pliers. (The bracket goes into the deck later, in [[deck]].)",
    f"<b>Pause button (cable 7):</b> two {L['pause'][0]} cm wires, purple and black, female plug at one end. Slide heat-shrink onto each wire, then solder one wire to each of the button's two tabs (joint E). Either wire can go on either tab.",
    "<b>Power button, at the Pi:</b> before the Pi goes into the case, solder a 2-pin header into the two holes marked <b>J2</b> on the Pi 5 (beside the small battery socket J5). Push the short ends in from the top and solder from underneath, quickly and cleanly: this is the Pi's board, so take care not to bridge to anything nearby.",
    f"<b>Power button (cable 8):</b> two {L['power'][0]} cm wires, purple and black. Unscrew the power button's nut and keep it. Solder the wires to the button's tabs with heat-shrink, as before. The button goes into the back wall in [[base]].",
    "Test each button with the multimeter on its two plugs: beep only while the button is held down.",
])}
</section>

{part("cables")}
<p>Every cable is made from the jumper kit. Most just plug in at both ends. Some need more length than one jumper:
you make those by plugging a male-female jumper onto the end of a female-female one, as an extension.</p>
{steps([
    "<b>To make an extension:</b> push the male end of a male-female jumper firmly into the female end of a female-female jumper. Wrap the join in a short piece of tape or heat-shrink so it can't pull apart.",
    "<b>Keep each cable's wires together:</b> peel the wires you need off the ribbon as a group, so they stay side by side.",
    "<b>Label both ends</b> of each cable with a small flag of masking tape and its number (1 to 8).",
    "<b>Before you cut or solder anything,</b> hold the cable along its route in the case to check the length.",
])}
<div id="cutlist">{W.cut_list()}</div>
<h3 id="piplugs">Where each cable plugs in at the Pi</h3>
<p>The Pi's 40 pins are in two rows of 20. <b>Pin 1</b> has a square pad; the pin numbers go 1, 2 across, then 3, 4,
and so on. Each black square below is one jumper plug, coloured by its wire and tagged with its cable number.</p>
{W.fig_pi_plugs()}
</section>

{part("inserts")}
<p>The case is held together with screws that go into small brass <b>heat-set inserts</b>. You melt each insert into
its hole with the soldering iron. Practise on fit test 03 first.</p>
<h3 id="insert-how">How to fit an insert</h3>
{steps([
    "Screw the insert tip that fits the insert size onto the iron (with the iron cold). Set the iron to <b>200 °C</b> (190-210 °C). Hotter melts the PLA+ too much and the insert goes in crooked.",
    "Stand the part on the bench so the hole points straight up. Set the insert on the hole, its narrow end down.",
    "Put the iron's tip into the insert and let its own weight, plus the lightest pressure, sink it in. Don't push hard: let the heat do it. It takes about 5-10 seconds.",
    "Stop when the top of the insert is level with the plastic. Lift the iron straight up.",
    "While it's still soft, press something flat and cool (the side of the pliers) on top for a few seconds, so the insert sets level.",
    "If one goes in crooked, heat it again and straighten it with the iron's tip, or pull it out with pliers while hot and try again.",
])}
<h3 id="insert-where">Where the 30 inserts go</h3>
{table(["", "Where", "Insert", "How many"], [(TICK, a, b, c) for a, b, c in [
    ("Base: the Pi's four standoffs", "M2.5", "4"),
    ("Deck: the four tall corner columns", "M3", "4"),
    ("Deck: the four bosses round the record well", "M3 (5 mm or shorter)", "4"),
    ("Deck: the three bosses round the token dish", "M3 (5 mm or shorter)", "3"),
    ("Deck: the two bosses beside the pause button", "M3", "2"),
    ("Token dish: the four short posts on its underside", "M3 (5 mm or shorter)", "4"),
    ("Well floor: the one post on its underside", "M3 (5 mm or shorter)", "1"),
    ("Base: the four posts for the token reader's holder", "M3 (5 mm or shorter)", "4"),
    ("Reader holder: the four holes in the back of its side posts (lay it on its front)", "M3 (5 mm or shorter)", "4"),
]], "list")}
{view(A / "deck-1-inserts.png", "deck-1", "The deck upside down, showing its screw bosses", "<b>The deck upside down</b>, as it lies on the bench for [[deck]]. The round posts are the bosses that take the M3 inserts: the four tall corner columns, four round the record well, three round the token dish and two beside the pause button's hole. The other parts' inserts are in the table above; [[deck]] and [[base]] show each part up close.")}
</section>

{part("deck")}
<p>The deck is the white top. Everything here is done with the deck <b>upside down</b> on a soft cloth, so the top
doesn't get scratched. The inserts must already be in ([[inserts]]). The new parts in each picture are orange.</p>
<h3 id="deck-pause">The pause button</h3>
{steps([
    "Drop the black <b>pause cap</b> into its round hole from <b>underneath</b>, \"II\" side toward the top of the deck. Its flange stops it falling through.",
    "Lay the <b>button bracket</b> (with the button and cable 7 already fitted, [[buttons]]) over the cap, the button's top resting in the cap's cup.",
    "Screw the bracket onto its two bosses with two <b>M3 × 8</b> screws.",
    "Turn the deck over and press the cap: it should <b>click</b> and spring back. Lift it gently: it should rise about half a millimetre before it stops, so it isn't hanging on its flange.",
])}
{view(A / "deck-2-pause.png", "deck-2", "The deck upside down with the pause button fitted", "<b>The pause button fitted.</b> The cap is under the bracket; the button (orange) is held in the bracket by its nut.")}
<h3 id="deck-rings">The LED rings</h3>
<p>Both rings are held by screwed clamps, but on different parts. The <b>big ring is clamped to the deck</b>; the
<b>small ring is clamped to the token dish</b>, and goes into the case with it. They're joined by the chain wire
([[rings]]), so keep them side by side as you work.</p>
{steps([
    "<b>Big ring (24 LEDs), into the deck:</b> slide it over the dish opening's thin wall with its <b>LEDs facing into the halo channel</b> (the groove round the dish opening, toward the deck's white top, where they'll shine through). Its wires point toward the front of the case.",
])}
{view(A / "deck-3-big-ring.png", "deck-3", "The deck upside down with the big LED ring in its channel", "<b>The big ring</b> (orange) in the halo channel round the dish opening.")}
{steps([
    "<b>Halo clamp:</b> lay the thin white C on the back of the big ring, with its <b>gap at the front</b> so the wires come out through it. It's loose for now: the token dish's screws will press it down.",
], start=2)}
{view(A / "deck-3a-halo-clamp.png", "deck-3a", "The deck upside down with the halo clamp on the big LED ring", "<b>The halo clamp</b> (orange) lying on the big ring, its gap toward the front.")}
{steps([
    "<b>Small ring (12 LEDs), onto the token dish:</b> hold the dish upside down. Fit the ring into the round channel on its underside, LEDs facing the dish, wires toward the front. Its centre hole fits over four small ribs at the ends of the slot pocket (the box in the middle), which keep it centred.",
], start=3)}
{view(A / "deck-3b-dish-ring.png", "deck-3b", "The token dish upside down with the small LED ring on it", "<b>The small ring on the token dish</b> (dish upside down). The four short posts round it take the clamps' screws.")}
{steps([
    "<b>Ring clamps:</b> set the left and right clamps on the four posts, with each raised curve <b>against the ring</b>. The wires come out through the gap between them at the front.",
    "Fit all four <b>M3 × 6</b> screws loosely first, then tighten them a little at a time, left and right in turn. Stop when they're snug: too tight can crack the ring's board or strip an insert.",
    "Check that no wire is trapped under a clamp, and that the ring can't be turned with a finger.",
], start=4)}
{view(A / "deck-3c-dish-clamps.png", "deck-3c", "The token dish upside down with both ring clamps screwed on", "<b>The small ring clamped.</b> The two clamps (orange) press the ring against the dish. They leave the front open for the wires, and the back open for the token reader.")}
<h3 id="deck-dish">The token dish</h3>
{steps([
    "Set the token dish (with the small ring clamped on) into the opening, on top of the halo clamp.",
    "Screw it to its three bosses with three <b>M3 × 6</b> screws, a little at a time in turn. As they tighten, the dish squeezes the halo clamp and the big ring against the deck. Snug is enough.",
    "Check no wire is pinched under an arm, and that the big ring doesn't rattle when you shake the deck. If it does, put one layer of thin tape round the halo clamp and try again.",
])}
{view(A / "deck-4-dish-new.png", "deck-4", "The deck upside down with the token dish screwed on", "<b>The token dish</b> (orange) on its three bosses, with the small ring clamped to it. Its screws also clamp the big ring underneath.")}
<h3 id="deck-reader">The disc reader and well floor</h3>
{steps([
    "Plug <b>cable 1</b> onto the disc reader's 4 pins, matching the order you wrote down ([[readers]]).",
    "Turn the black <b>well floor</b> over. Slide the disc reader into the two rails on its underside, from the open end, flat (antenna) side against the floor, plug end last.",
    "Set the <b>disc reader stop</b> on the short post beside the rails' open end, its lip standing behind the board's edge, and screw it on with one <b>M3 × 6</b>. The reader can't slide out now.",
    "Set the floor into the record well opening (disc side toward the top of the deck) and screw it to its four bosses with four <b>M3 × 6</b> screws.",
    "Gather the deck's four cables (<b>1, 4, 5 and 7</b>) and lead them toward the front of the case. Check each one's label.",
])}
{view(A / "deck-5a-disc-stop.png", "deck-5a", "The well floor upside down with the disc reader in its rails and the stop screwed on", "<b>The disc reader's stop</b> (orange), on the well floor's underside. Its lip blocks the open end of the rails.")}
{view(A / "deck-5-floor-new.png", "deck-5", "The deck upside down with the well floor and disc reader fitted", "<b>The deck, finished.</b> The well floor (orange) is screwed on, with the disc reader in its rails underneath.")}
</section>

{part("base")}
<p>The base is the black bottom. The inserts for the Pi and the token reader's holder must already be in ([[inserts]]).</p>
{view(A / "base-1-empty.png", "base-1", "The empty base from above", "<b>The empty base.</b> The Pi's four standoffs are at the back right, the four posts for the token reader's holder left of the Pi, the hub board's four posts at the front left, and the round front USB hole at the front.")}
<h3 id="base-feet">Feet</h3>
{steps([
    "Turn the base over and stick a rubber foot into each of the four round recesses.",
    "Check the floor vents are clear, then turn it back over.",
])}
<h3 id="base-pi">The Raspberry Pi</h3>
{steps([
    "Check the <b>microSD card</b> is in the Pi, and the 2-pin header is soldered into J2 ([[buttons]]).",
    "Set the Pi on its four standoffs, its ports toward the back of the case, and screw it down with four <b>M2.5 × 6</b> screws.",
])}
{view(A / "base-2-pi.png", "base-2", "The base with the Pi fitted", "<b>The Pi</b> (orange) on its standoffs, its USB and network ports toward the rear window.")}
<h3 id="base-token">The token reader</h3>
{steps([
    "On the bench, stand the <b>reader holder</b> with its open back toward you. Put the reader in from the back: <b>4-pin edge at the bottom</b>, flat side away from you, chips and pins toward you. It rests on the shelf, against the two front lips.",
])}
{view(A / "reader-1-holder.png", "reader-1", "The token reader in its holder, seen from behind", "<b>The reader in its holder</b>, seen from the back. The orange block shows the board and the room its parts need.")}
{steps([
    "Lay a <b>reader bar</b> over each side edge of the board and screw each to the holder with two <b>M3 × 6</b> screws. Tighten a little at a time, side to side, until they're snug: too tight can crack the board.",
    "Check the bars press only on the board's bare edges, not on any part, and that the board can't move.",
], start=2)}
{view(A / "reader-2-bars.png", "reader-2", "The two bars screwed over the token reader's side edges", "<b>The two bars</b> (orange) clamping the board's side edges.")}
{steps([
    "Plug <b>cable 2</b> onto the reader's 4 pins, matching the order you wrote down.",
    "Stand the holder on its four posts in the base, <b>pins toward the back</b> of the case, and screw its foot down with four <b>M3 × 6</b> screws.",
], start=4)}
{view(A / "base-3-token-reader.png", "base-3", "The base with the token reader and its holder screwed in", "<b>The token reader</b> (orange, with the holder's screws) in place on its posts.")}
<h3 id="base-hub">The hub board</h3>
{steps([
    "Put the chip into its socket now ([[hub]], step 9; the same on the circuit board, [[hubpcb]]).",
    "Set the hub board on its four corner posts, top side up, <b>J1 toward the Pi</b>.",
    "Screw it down with four <b>M2 × 6</b> screws. They cut their own thread in the plastic, so turn slowly, keep them straight and stop when they're snug.",
    "Plug <b>cable 3</b> onto J1, matching the labels you wrote (5 / D / G).",
])}
<h3 id="base-usb">The front USB ports</h3>
{steps([
    "Unscrew the USB mount's nut. Push the mount's collar through the round hole in the front wall from outside, plate flat against the wall.",
    "Screw the nut on from inside, against the raised ring, finger-tight then a quarter turn with pliers.",
    "Plug its two cables into the Pi's two <b>blue</b> USB ports. Coil the spare cable in front and zip-tie it to the two floor anchors there.",
])}
<h3 id="base-power">The power button</h3>
{steps([
    "Feed cable 8's two plugs through the power button hole in the back wall from <b>outside</b>, then push the button in after them, its flange in the round bezel.",
    "Screw the nut on from inside and tighten it with pliers.",
    "Plug cable 8 onto the Pi's <b>J2</b> pins (either way round).",
])}
{view(A / "base-4-hub-usb-power.png", "base-4", "The base with the hub board, USB mount and power button fitted", "<b>The hub board, front USB mount and power button</b> (orange) in place.")}
{view(A / "base-6-back.png", "base-6", "The back of the base with the power button", "<b>From the back:</b> the power button in the back wall, beside the rear port window.", "half")}
</section>

{part("connect")}
<p>Now the deck's cables plug into the base. This drawing shows where each part sits and the route each cable takes.</p>
{W.fig_layout()}
<h3 id="plug-base">Plug in at the base</h3>
{steps([
    "Cable 2 (token reader) onto Pi pins <b>17, 7, 29, 20</b>.",
    "Cable 3 (hub board) onto Pi pins <b>2, 14, 19</b>.",
    "Cable 8 (power button) is already on J2.",
    "Check each plug against the drawing of the Pi's pins ([[cables]]).",
])}
<h3 id="plug-deck">Plug in the deck</h3>
{steps([
    "Stand the deck on its back edge beside the base, top facing away from you, so its cables reach.",
    "Cable 1 (disc reader) onto Pi pins <b>1, 3, 5, 6</b>.",
    "Cable 7 (pause button) onto Pi pins <b>11 and 9</b>.",
    "Cable 4 (big LED ring) onto the hub's <b>J2</b>, and cable 5 (small LED ring) onto <b>J3</b>, red on 5, black on G, green on D.",
    "Check every plug's colour again, against the drawings and the labels on the hub board.",
    "Zip-tie the base's cables to the floor anchors, leaving the deck's cables free so the deck can lift.",
])}
{view(A / "base-5-cables.png", "base-5", "The base with all the cables plugged in", "<b>All plugged in.</b> The orange shapes show the room the plugs and cables take: over the Pi's pins, behind the token reader and the coiled USB cables in front.")}
</section>

{part("power")}
<p>Test everything now, while you can still reach every plug. The deck stays beside the base.</p>
<h3 id="poweroff">First, with the power off</h3>
<p>Leave the Pi unplugged and use the multimeter's beep.</p>
{steps([
    "The hub board tests from [[hub]], step 8, if you haven't done them.",
    "At the Pi end of cable 3: the red plug (pin 2) to the black plug (pin 14) must <b>not</b> beep.",
    "Each reader cable: the orange wire is on pin 1 or pin 17, <b>never</b> pin 2 or 4.",
    "Pause button: Pi pin 11 to pin 9 beeps only while the button is held.",
    "Power button: the two J2 pins beep only while the button is held.",
])}
<h3 id="poweron">Then switch on</h3>
{steps([
    "Plug the micro-HDMI cable into the Pi's <b>HDMI0</b> port (the one next to the USB-C power socket) and into the TV.",
    "Plug in the official 27 W power supply.",
    "Watch for smoke or a hot smell in the first minute. If you see or smell anything, unplug at once and see [[trouble]].",
    "After the Pi has started (about a minute), the console's room appears on the TV and a dot of light circles the big ring.",
    "Stand a token in the slot and put a disc on the well: the console should respond (if they aren't assigned yet, it shows a \"?\" for the disc: that's fine, [[setup]] assigns them).",
    "Press the pause button during a game: it should pause.",
    "Short-press the power button: the Pi shuts down cleanly and the LEDs go dark. Press it again: it starts up.",
])}
{box("info", "Technical checks (for whoever set up the software)", bid="techchecks", body="<p>If something isn't detected, these commands on the "
    "Pi narrow it down:</p><ul class='mono-l'>"
    "<li><code>i2cdetect -y 1</code> and <code>i2cdetect -y 2</code>: both show <code>24</code> (the two readers). If bus 2 is empty, add two 4.7 kΩ pull-up resistors, SDA and SCL to 3.3V.</li>"
    "<li><code>ls /dev/spidev0.0 /dev/cec0</code>: both exist.</li>"
    "<li><code>sudo evtest</code>: lists a PAUSE device; pressing the button shows KEY_PAUSE.</li>"
    "<li><code>cec-ctl -d /dev/cec0 --playback -S</code>: lists the TV.</li>"
    "<li><code>speaker-test -c2 -t wav -l1</code>: plays through the TV.</li>"
    "<li><code>journalctl -u discd -f</code>: shows both readers found.</li></ul>")}
</section>

{part("close")}
{steps([
    "Unplug the power supply.",
    "Lower the deck onto the base, guiding the cables down inside so none gets caught at the edge. The deck's lip drops inside the base's wall and lines it up.",
    "Hold the two halves together and turn the console upside down on a soft cloth.",
    "Screw the four <b>M3 × 10</b> screws up through the base's corner holes into the deck's corner columns. Snug, not tight.",
    "Turn it the right way up. Press the pause button and drop a disc into the well: nothing should rub or catch.",
    "Connect the HDMI and power cables through the rear port window, and the console is ready.",
])}
{view(A / "close-1-lower.png", "close-1", "The deck lowered over the base", "<b>Closing the case.</b> The finished deck goes straight down onto the base; the four screws go in from underneath.")}
</section>

{part("software")}
{box("info", "Is it already installed?", "<p>If the console's room appears on the TV by itself when you switch on (as in "
    "[[power]]), the software is already installed: skip to [[setup]]. Follow this Part only for a blank microSD card, "
    "or to start again from scratch.</p>")}
<p>You'll type a few commands on your computer. Type them exactly as shown, then press Enter. You also need the
project folder (the <span class="mono">Disc Console</span> folder with this guide in it) on the computer. The full software notes (updates, backups, game details and covers) are in <span class="mono">deploy/README.md</span>.</p>
<h3 id="sw-flash">Prepare the microSD card</h3>
{steps([
    "On the computer, install and open <b>Raspberry Pi Imager</b> (free from raspberrypi.com).",
    "Choose <b>Raspberry Pi 5</b>, then <b>Raspberry Pi OS (other) → Raspberry Pi OS Lite (64-bit)</b>, then the microSD card (in a card reader). This wipes the card.",
    "In <b>Edit settings</b>: hostname <b>domino</b>; a username and password for yourself (for example <b>parent</b>, but not <b>disc</b>); your Wi-Fi name, password and country. On the <b>Services</b> tab, turn on <b>SSH</b>.",
    "Write the card. Put it in the Pi, connect the TV to <b>HDMI0</b> and switch on. The first start takes a minute or two.",
])}
<h3 id="sw-setup">Run the setup</h3>
{steps([
    "On the computer, open <b>Terminal</b> (on Windows: Start, type <i>Terminal</i>).",
    "Copy the project to the Pi (replace the folder path with where yours is): <code>scp -r \"C:\\Users\\you\\Documents\\Disc Console\" parent@domino.local:~/domino</code>. Type the Pi's password when asked. (The folder is large because of the games, which are copied separately below: you can leave the <span class='mono'>roms</span> and <span class='mono'>data/games</span> folders out.)",
    "Connect to the Pi: <code>ssh parent@domino.local</code>",
    "Then: <code>cd ~/domino</code> and <code>sudo bash deploy/setup-pi.sh</code>",
    "It takes 15-30 minutes. At the end it asks to restart: say yes. After the restart, the console starts on the TV by itself.",
])}
<h3 id="sw-games">Copy the games</h3>
<p>Games are files made from your own cartridges and discs. From the computer's Terminal, in the project folder:</p>
{steps([
    "<code>scp -r data/games parent@domino.local:~/games</code> (about 10-20 minutes over Wi-Fi).",
    "<code>ssh parent@domino.local 'sudo mv ~/games/* /opt/domino/data/games/ && sudo chown disc:disc /opt/domino/data/games/* && rmdir ~/games'</code>",
    "On Windows, the free program WinSCP does the same by drag and drop.",
])}
</section>

{part("setup")}
<p>Everything here is done from a phone or laptop on the same Wi-Fi as the console, on its <b>dashboard</b>.</p>
<h3 id="dash">Open the dashboard</h3>
{steps([
    "In the phone's or laptop's web browser, go to <b>http://domino.local/</b>. (If that doesn't open, some Android phones don't understand .local names: use the console's number address instead, which your router's app shows.)",
    "Add it to the phone's home screen so it's one tap away.",
])}
<h3 id="add-child">Add each child and their token</h3>
{steps([
    "Stand the child's animal token in the slot. The dashboard shows <b>new tag seen</b>.",
    "Choose <b>a child</b>, then enter their name, choose their animal and set their daily play time (for example 45 minutes).",
    "Take the token out and put it back: the TV shows their animal in its room.",
    "Repeat for each child.",
])}
<h3 id="add-disc">Add each game disc</h3>
{steps([
    "Put a disc in the well. The dashboard shows <b>new tag seen</b>.",
    "Choose <b>a game</b> and pick it from the list.",
    "Lift the disc and put it back: the game starts. Remove the tape label from the back.",
    "Repeat for each disc.",
])}
<h3 id="pair">Pair the controllers</h3>
<p>Up to four controllers play at once. USB controllers just plug into the front ports. For a Bluetooth controller
(once per controller), on the dashboard's <b>Controllers</b> tab:</p>
{steps([
    "Put the controller in pairing mode. <b>Xbox:</b> hold the small pair button on top until the Xbox button flashes quickly. <b>PlayStation:</b> hold Share/Create and PS until the light bar double-flashes. <b>Switch Pro:</b> hold the sync button until the lights sweep.",
    "Press <b>Look for controllers</b> and wait 10 seconds.",
    "Press <b>Pair</b> next to it. From then on it reconnects by itself whenever it's switched on.",
])}
<h3 id="tv">The TV</h3>
{steps([
    "In the TV's settings, turn on <b>HDMI-CEC</b> (Anynet+ on Samsung, Bravia Sync on Sony, SimpLink on LG). Then switch the TV to the console's input once by hand. After that, putting a token in wakes the TV and switches it over by itself.",
])}
</section>

{part("heat")}
<h3 id="heattest">The heat test</h3>
<p>PLA+ softens at about 55-60 °C, and the Pi works hard during Nintendo 64 and PlayStation games. Check the case
stays cool enough.</p>
{steps([
    "Put the console where it will live: on a hard surface (not carpet, not on top of the TV or a receiver), out of direct sun, with space round the vents.",
    "Play a Nintendo 64 game for <b>an hour</b>.",
    "Feel the top of the case. <b>Warm</b> is fine. If it feels <b>hot</b>, the case needs more vents or reprinting in PETG; don't keep using it like that.",
])}
<h3 id="testweek">The test week</h3>
{steps([
    "Let the child use it normally for a week, with you nearby at first.",
    "Check each day's play time counts down and stops at zero as expected.",
    "Check lifting a disc saves, and putting it back resumes where they left off.",
    "Note anything that sticks, rubs, or confuses: the token slot, the disc well, the pause button. Small fixes are easy now.",
])}
</section>

{part("everyday")}
<h3 id="daily">How it's used</h3>
{steps([
    "<b>Token in.</b> The TV wakes and their animal appears in its room.",
    "<b>Disc in the well.</b> The game starts from their save.",
    "<b>The big round button</b> pauses and resumes.",
    "<b>Lifting the disc</b> saves and goes back to the room. Putting it back resumes. To change games, lift one disc and drop in another.",
    "<b>Taking the token out</b> saves and ends their turn. Each child has their own saves for every disc.",
    "<b>Time:</b> only counts while a game is running. With one minute left, the last lights turn amber. At zero the game saves and a goodnight scene shows. Allowances reset at midnight. Parents can add or take away minutes on the dashboard.",
    "<b>Switching off:</b> nothing needs switching off; the TV goes to standby after ten idle minutes. To power down fully, press the button on the back, wait for the LEDs to go dark, then unplug.",
])}
{view(CAD_OUT / "leds" / "3-what-the-lights-show.png", "leds", "What the console's lights show", "<b>What the lights show.</b>", "third")}
<h3 id="care">Care, backups and adding games</h3>
{steps([
    "Keep the vents clear and the console off soft surfaces.",
    "Wipe the case with a dry or slightly damp cloth; no solvents.",
    "<b>Backups:</b> the saves can be backed up with <span class='mono'>backup-saves.sh</span> (see <span class='mono'>deploy/README.md</span>); whoever set up the software can make it run every night.",
    "<b>Adding a game:</b> copy its file over ([[software]]), print a disc with a coin ([[discs]]), and assign it on the dashboard ([[setup]]).",
    "<b>Adding a child:</b> print their token ([[discs]]) and assign it on the dashboard.",
])}
</section>

{part("trouble")}
<p>Unplug the power before you investigate anything inside. Most problems are a plug on the wrong pin, a solder
bridge or a setting.</p>
<h3>Printing and assembly</h3>
{table(["What you see", "Most likely cause", "What to do"], [
    ("A print comes loose or curls up at the corners", "First layer not sticking", "Clean the bed with soap and water or alcohol, re-level it, and check the bed is at 60 °C."),
    ("A coin is missing from a disc or token", "The pause didn't happen", "Check the pause script in Cura's preview ([[printer]]) and print it again."),
    ("A token sticks in the slot", "Slot too tight, or a rough edge", "Trim the token's tab edges with the knife. If they all stick, the slot needs widening (fit test 02)."),
    ("An insert went in crooked", "Iron too hot, or pushed too hard", "Reheat and straighten it, or pull it out while hot and refit ([[inserts]])."),
    ("The deck won't sit down on the base", "A cable caught at the edge, or the lip too tight", "Lift it, tuck the cables in, try again. If the lip binds all round, see fit tests 09 and 10."),
    ("The pause cap rubs or doesn't click", "The bracket isn't square, or the button isn't central", "Loosen the bracket's screws, centre the button under the cap, retighten."),
], "list")}
<h3>Electronics</h3>
{table(["What you see", "Most likely cause", "What to check"], [
    ("Nothing at all happens; the Pi won't start", "Short circuit between 5V and GND", "Unplug the hub's cable 3. If the Pi starts now, repeat the hub tests ([[hub]], step 8) and look for bridges."),
    ("The LED rings stay dark", "The green data path is broken", "Cable 3's green wire is on Pi pin 19. The chip is in the right way round and fully pushed in. Hub tests for DATA in and DATA out. The 330 Ω joint at the big ring."),
    ("The big ring works, the small one doesn't", "The chain wire (cable 6) or the small ring's power", "The big ring's DOUT to the small ring's DIN. Cable 5 is on J3 the right way (red on 5)."),
    ("The LEDs flicker or show random colours", "The chip or the small capacitor", "C1 is soldered in. The chip is seated. Every GND joint on the hub."),
    ("A reader isn't found", "Plug order, switches or 3.3V", "The reader's switches (1 ON, 2 OFF). The 4 wires match the order printed on the reader. Its orange wire is on pin 1 or 17."),
    ("A disc or token isn't detected, but the reader is found", "The coin is too far from the reader", "Check the coin is in the disc or token (hold it to a phone with NFC), and the reader is fully in its rails (disc) or flat against its holder's lips (token)."),
    ("The pause button does nothing", "Cable 7 on the wrong pins", "Purple on pin 11, black on pin 9. Test the button with the multimeter."),
    ("The power button does nothing", "J2 header joint", "The two J2 joints on the Pi. The plugs are pushed fully on."),
    ("The blue capacitor C2 is warm", "C2 is in backwards", "Unplug now. Its stripe must face column 18 (toward the chip)."),
    ("The chip is hot", "Chip in backwards or a short on the board", "Unplug. The chip's notch faces the PI edge. Repeat the hub tests."),
    ("Solder won't stick", "Dirty or untinned tip, or not enough heat", "Clean and tin the tip. Hold the iron on both the pad and the leg for 2 seconds before adding solder."),
], "list")}
<h3>Using the console</h3>
{table(["What you see", "What to do"], [
    ("The TV stays dark when a token goes in", "Turn on the TV's HDMI-CEC setting and switch the TV to the console's input once by hand ([[setup]])."),
    ("A disc shows a grey label with \"?\"", "That disc isn't assigned yet. Assign it on the dashboard."),
    ("A game won't start (the \"?\" stays)", "The game file is missing. Check the dashboard's game list, and copy the game over ([[software]])."),
    ("A controller won't pair", "Put it in pairing mode again right before pressing Pair. If it was paired with another device since, press Forget first."),
    ("A controller is connected but does nothing", "It may be on a player number the game doesn't use: press Swap on the dashboard to make it player 1."),
    ("domino.local doesn't open", "Use the console's number address from your router's app; some Android phones don't understand .local names."),
    ("The case feels hot after an hour of play", "Move it to a hard surface with space round the vents ([[heat]])."),
], "list")}
</section>

{part("ref")}
<p>These drawings are for checking, or for whoever helps you if something goes wrong.</p>
<h3 id="circuit">The hub board's circuit</h3>
{W.fig_hub_circuit()}
<h3 id="header">The Pi's 40-pin header</h3>
{W.fig_header()}
</section>

{part("done")}
<p>Tick each line when it's done and tested.</p>
{table(["", "Milestone", "Part"], [(TICK, esc(a), ", ".join(f"[[{k}]]" for k in b)) for a, b in [
    ("Tools and materials all on the bench", ("tools", "materials")),
    ("Printer set up; slicer profile saved", ("printer",)),
    ("All eleven fit tests pass", ("tests",)),
    ("Case parts printed and cleaned up", ("caseprint",)),
    ("Discs and tokens printed, coins inside, labels on", ("discs",)),
    ("Practised soldering on a spare board", ("skills",)),
    ("Both readers: switches set, 4-pin headers soldered", ("readers",)),
    ("Breadboard test: the ring lights (optional)", ("bb",)),
    ("Hub board built (by hand, or the circuit board); its tests pass, no shorts", ("hub", "hubpcb")),
    ("Both LED rings wired, resistor covered in heat-shrink", ("rings",)),
    ("Both buttons wired; 2-pin header on the Pi's J2", ("buttons",)),
    ("All 8 cables made and labelled", ("cables",)),
    ("All 30 inserts fitted", ("inserts",)),
    ("Deck built: pause clicks, rings, dish, disc reader, floor", ("deck",)),
    ("Base built: feet, Pi, token reader, hub, USB, power button", ("base",)),
    ("Everything plugged in and checked", ("connect",)),
    ("Power-off checks pass; switched on and everything responds", ("power",)),
    ("Case closed", ("close",)),
    ("Software installed (if it wasn't already)", ("software",)),
    ("Children, discs and controllers set up; TV wakes", ("setup",)),
    ("Heat test passed", ("heat",)),
    ("Test week done", ("heat",)),
]], "list")}
<p class="end">Built by ______________________ &nbsp; on ______________________</p>
</section>
"""


XREF = re.compile(r"Part (\d+), step (\d)\b|Part (\d+)\b(?! of)|\bstep (\d)\b|\bjoint ([A-F])\b|\bcable ([1-8])\b")
SKIP = re.compile(r"(<svg\b.*?</svg>|<a\b.*?</a>|<figcaption\b.*?</figcaption>|<[^>]+>)", re.S)


def _xref(m):
    a, b, c, d, e, f = m.groups()
    if a:
        href = f"hub-step-{b}"
    elif c:
        if not 1 <= int(c) <= TOTAL:
            return m.group(0)
        href = PARTS[int(c) - 1][0]
    elif d:
        href = f"hub-step-{d}"
    elif e:
        href = "joints"
    else:
        href = "cutlist"
    return f'<a class="xref" href="#{href}">{m.group(0)}</a>'


PLACE = re.compile(r"\[\[(\w+)\]\]")


def linkify(h):
    """Turn [[key]] into "Part n", then "Part 6", "Part 10, step 8", "step 9", "joint D" and "cable 3"
    in the prose into links. Drawings, captions and existing links are left alone."""
    h = PLACE.sub(lambda m: f"Part {NUM[m.group(1)]}", h)
    bits = SKIP.split(h)
    return "".join(b if i % 2 else XREF.sub(_xref, b) for i, b in enumerate(bits))


CSS = r"""
@page { size: Letter; margin: 0.65in 0.6in 0.7in;
  @bottom-center { content: counter(page); font: 9pt "Segoe UI", sans-serif; color: #696862; }
  @top-left { content: "Building the Domino"; font: 8.5pt "Segoe UI", sans-serif; color: #9a988f; }
  @top-right { content: "The complete build guide"; font: 8.5pt "Segoe UI", sans-serif; color: #9a988f; } }
@page :first { @bottom-center { content: none; } @top-left { content: none; } @top-right { content: none; } }
:root, :root[data-theme] {
  --bg: #FFFFFF; --panel: #FFFFFF; --fg: #1C1D21; --muted: #5F5E58; --line: #D6D4CC; --acc: #B5652B;
  --board: #EFEDE6; --pi: #2F6A4D; --pcb: #B33A2E; --perf: #E7D9B9; --chip: #26272B; --deck: #8B8A84;
  --w5v: #D23A33; --w3v3: #E07F1F; --wgnd: #1C1D21; --wsda: #2C68CF; --wscl: #C99A06; --wdat: #2A944F; --wbtn: #8152C2;
  --font-display: "Bahnschrift", "Segoe UI", sans-serif;
  --font-body: "Segoe UI", sans-serif; --font-mono: "Cascadia Mono", Consolas, monospace;
  color-scheme: light;
}
html, body { background: #fff; }
body { margin: 0; font: 10.5pt/1.5 var(--font-body); color: var(--fg); -webkit-print-color-adjust: exact; print-color-adjust: exact; }
.wrap { max-width: none; padding: 0; }
a { color: inherit; text-decoration: none; }
p { margin: 6px 0; max-width: none; }
.lede { font-size: 12pt; color: var(--fg); }
h3 { margin: 18px 0 6px; font: 600 13.5pt/1.25 var(--font-display); break-after: avoid; }
.mono, code { font-family: var(--font-mono); font-size: .9em; }

/* cover */
.cover { height: 9.5in; display: flex; flex-direction: column; break-after: page; }
.cv-top { border-bottom: 3px solid var(--fg); padding-bottom: 14px; }
.eyebrow { font: 600 9pt/1 var(--font-mono); letter-spacing: .14em; text-transform: uppercase; color: var(--acc); }
.cover h1 { font: 700 44pt/1.05 var(--font-display); margin: 14px 0 8px; letter-spacing: -.01em; }
.cover .sub { font-size: 14pt; color: var(--muted); max-width: 32em; }
.cv-img { width: 100%; margin: 22px 0; border-radius: 6px; }
.cv-grid { margin-top: auto; display: grid; grid-template-columns: 1fr 1fr; gap: 12px 28px; border-top: 1px solid var(--line); padding-top: 14px; }
.cv-grid div { display: grid; gap: 2px; } .cv-grid b { font: 600 9pt var(--font-mono); text-transform: uppercase; letter-spacing: .1em; color: var(--acc); }
.cv-grid span { font-size: 11pt; }

/* contents */
.toc { break-after: page; }
.toc-h { font: 700 26pt var(--font-display); margin: 0 0 18px; padding-bottom: 10px; border-bottom: 3px solid var(--fg); }
.toc-row { display: flex; align-items: baseline; gap: 10px; padding: 7px 0; border-bottom: 1px solid #ECEAE4; font-size: 12pt; }
.toc-n { width: 28px; font: 600 11pt var(--font-mono); color: var(--acc); }
.toc-t i { font-style: normal; color: var(--muted); font-size: 10pt; margin-left: 6px; }
.toc-dots { flex: 1; }
.toc-p { font: 500 11pt var(--font-mono); }

/* parts */
.part { break-before: page; }
.part-head { border-bottom: 3px solid var(--fg); padding-bottom: 8px; margin-bottom: 12px; display: grid; gap: 4px; }
.part-head h2 { margin: 2px 0 0; font: 700 22pt/1.15 var(--font-display); display: flex; align-items: center; gap: 12px; }
.pn { display: inline-grid; place-items: center; width: 38px; height: 38px; border-radius: 50%; background: var(--acc); color: #fff; font: 700 17pt var(--font-display); flex: none; }
.time { font-size: 10pt; color: var(--muted); }

/* action lists with tick boxes */
ol.do { list-style: none; counter-reset: s; padding: 0; margin: 8px 0 12px; }
ol.do li { counter-increment: s; display: grid; grid-template-columns: 16px 22px 1fr; gap: 0 6px; margin: 0 0 7px; break-inside: avoid; }
ol.do li::before { content: counter(s) "."; grid-column: 2; grid-row: 1; font: 600 10pt/1.5 var(--font-mono); color: var(--acc); }
ol.do li .tick { grid-column: 1; grid-row: 1; margin-top: 3px; }
ol.do li > div { grid-column: 3; grid-row: 1; }
.tick { display: inline-block; width: 11px; height: 11px; border: 1.4px solid var(--fg); border-radius: 2px; background: #fff; }

/* callouts */
.callout { border: 1.5px solid var(--line); border-left: 6px solid var(--acc); border-radius: 4px; padding: 8px 14px; margin: 12px 0; break-inside: avoid; background: #FBF6F1; }
.callout.info { border-left-color: #2C68CF; background: #F3F6FC; }
.callout .ct { display: block; font: 600 11.5pt var(--font-display); margin-bottom: 2px; }
.callout ul, .callout ol { margin: 4px 0; padding-left: 20px; } .callout li { margin: 3px 0; }
.mono-l code { font-size: .88em; }
ol.do code { font-size: .85em; word-break: break-all; background: #F2F1EC; padding: 0 3px; border-radius: 3px; }

/* glossary */
dl.gloss { margin: 0; columns: 2; column-gap: 28px; }
dl.gloss div { break-inside: avoid; margin: 0 0 9px; }
dt { font: 600 11pt var(--font-display); color: var(--acc); }
dd { margin: 0; font-size: 9.8pt; }

/* tables */
table { border-collapse: collapse; width: 100%; font-size: 9.2pt; background: #fff; margin: 8px 0 12px; min-width: 0 !important; }
thead { display: table-header-group; }
tr { break-inside: avoid; }
th, td { text-align: left; vertical-align: top; padding: 5px 7px; border-bottom: 1px solid var(--line); }
th { font: 600 8pt/1.3 var(--font-body); text-transform: uppercase; letter-spacing: .06em; color: var(--muted); border-bottom: 1.5px solid var(--fg); }
table.list td:first-child .tick { margin-top: 2px; }
.opt { font: 600 7.5pt var(--font-mono); text-transform: uppercase; color: var(--muted); border: 1px solid var(--line); border-radius: 3px; padding: 0 4px; margin-left: 4px; }
.chip { display: inline-block; width: 18px; height: 5px; border-radius: 3px; vertical-align: middle; margin-right: 5px; }
.c-5v { background: var(--w5v); } .c-3v3 { background: var(--w3v3); } .c-gnd { background: var(--wgnd); }
.c-sda { background: var(--wsda); } .c-scl { background: var(--wscl); } .c-dat { background: var(--wdat); } .c-btn { background: var(--wbtn); }
.legend { display: flex; flex-wrap: wrap; gap: 6px 18px; margin: 8px 0; padding: 9px 12px; border: 1px solid var(--line); border-radius: 6px; font-size: 9.8pt; }
.note { font-size: 8.8pt; color: var(--muted); }
.scroll { overflow: visible !important; }
.art { min-width: 0 !important; padding: 6px; }

/* figures */
figure { margin: 12px 0; border: 1px solid var(--line); border-radius: 6px; overflow: hidden; break-inside: avoid; background: #fff; }
figure svg { display: block; width: 100%; height: auto; max-height: 8.2in; font-family: var(--font-body); }
figure.photo img { display: block; width: 100%; height: auto; }
figcaption { padding: 7px 12px 9px; border-top: 1px solid var(--line); font-size: 8.8pt; color: var(--muted); }
figcaption b { color: var(--fg); }
.step { margin: 16px 0 8px; border-top: 1px solid var(--line); padding-top: 4px; }
.step h3 { display: flex; align-items: center; gap: 10px; margin-top: 10px; }
.step-n { display: inline-grid; place-items: center; width: 26px; height: 26px; border-radius: 50%; background: var(--fg); color: #fff; font: 600 11pt var(--font-mono); flex: none; }
.step { break-before: page; border-top: none; margin-top: 0; }
table.list td { padding: 4px 6px; font-size: 8.9pt; line-height: 1.35; }
table.cut td:nth-child(4) { width: 23%; } table.cut td:nth-child(2), table.cut td:nth-child(3) { width: 12%; }
.end { margin-top: 30px; font-size: 12pt; }
.toc-sec { margin: 14px 0 2px; padding-top: 6px; font: 600 8.5pt var(--font-mono); letter-spacing: .14em; text-transform: uppercase; color: var(--acc); border-top: 2px solid var(--fg); }
.toc-sec:first-of-type { margin-top: 4px; }
figure.half { width: 72%; margin-left: auto; margin-right: auto; }
figure.third { width: 52%; margin-left: auto; margin-right: auto; }
table.stages td:first-child { white-space: nowrap; }
a.xref { color: #2F5E8C; border-bottom: 1px dotted #2F5E8C; white-space: nowrap; }
.part-head { position: relative; }
.toplink { position: absolute; top: 0; right: 0; font: 600 8.5pt var(--font-mono); letter-spacing: .08em; text-transform: uppercase; color: #2F5E8C; border-bottom: 1px dotted #2F5E8C; }
.toc-hint { font-size: 9.5pt; color: var(--muted); margin: -8px 0 10px; }
.toc-sub { display: flex; align-items: baseline; gap: 10px; padding: 2px 0 2px 38px; font-size: 9.6pt; color: #3d3c38; }
.toc-sub .toc-p { font: 500 9.4pt var(--font-mono); color: var(--muted); }
.toc-row .toc-t, .toc-sub .toc-t { color: #2F5E8C; }
.toc-dots { border-bottom: 1px dotted #C9C6BC; transform: translateY(-4px); }
.toc-row { padding: 6px 0 4px; border-bottom: none; border-top: 1px solid #ECEAE4; }
"""


def html(pages):
    css = W.CSS + CSS  # the drawings' own classes, then the print overrides
    return (f'<!doctype html><html lang="en" data-theme="light"><head><meta charset="utf-8">'
            f'<title>Building the Domino: the complete build guide</title><style>{css}</style></head>'
            f'<body>{linkify(body(pages))}</body></html>')


def print_pdf():
    subprocess.run([EDGE, "--headless=new", "--disable-gpu", "--no-pdf-header-footer", "--virtual-time-budget=8000",
                    f"--print-to-pdf={PDF}", HTML.resolve().as_uri()], check=True, capture_output=True, timeout=180)


def find_pages():
    """Page of every link target, from the named destinations Edge writes for them."""
    r = PdfReader(PDF)
    pages = {}
    for name, dest in r.named_destinations.items():
        pages[name.lstrip("/")] = r.get_destination_page_number(dest) + 1
    return pages, len(r.pages)


def add_bookmarks(pages):
    w = PdfWriter(clone_from=PDF)
    for k, t, _ in PARTS:
        top = w.add_outline_item(title=f"{NUM[k]}. {t}", page_number=pages[k] - 1)
        for a, st in SUBS.get(k, []):
            w.add_outline_item(title=st, page_number=pages[a] - 1, parent=top)
    w.add_outline_item(title="Contents", page_number=pages["contents"] - 1)
    w.page_mode = "/UseOutlines"
    w.add_metadata({"/Title": "Building the Domino: the complete build guide",
                    "/Subject": "Step-by-step wiring and soldering guide for the Domino disc console"})
    tmp = PDF.with_suffix(".tmp.pdf")
    with open(tmp, "wb") as f:
        w.write(f)
    tmp.replace(PDF)


if __name__ == "__main__":
    HTML.write_text(html({}), encoding="utf-8")
    print_pdf()
    pages, n = find_pages()
    HTML.write_text(html(pages), encoding="utf-8")
    print_pdf()
    pages2, n = find_pages()
    want = ["contents"] + [k for k, _, _ in PARTS] + [a for v in SUBS.values() for a, _ in v]
    missing = [k for k in want if k not in pages2]
    if missing:
        raise SystemExit(f"link targets not found in the PDF: {missing}")
    if pages2 != pages:
        print("warning: page numbers moved between passes")
    add_bookmarks(pages2)
    print(f"{n} pages, {len(pages2)} link targets; parts at " + ", ".join(f"{NUM[k]}:{pages2[k]}" for k, _, _ in PARTS))
    print("wrote", PDF)
