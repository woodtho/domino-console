r"""Export the assembled case for the web viewer (cad/viewer/index.html).

Run:  .venv\Scripts\python.exe cad\viewer_export.py      (from the project folder, ~1 min)
Writes cad\viewer\scene.txt: every printed part where it sits in the case, the bought parts
and the room their wires need (enclosure.keepouts), a record in the well and all six tokens.

scene.txt is base64 of the gzip of: u32 json length, the JSON manifest (padded to 4 bytes), then the
buffers. Positions are uint16, quantised over the scene's bounding box; indices are uint32.
"""
import base64
import gzip
import json
import struct
import tempfile
from datetime import date
from pathlib import Path

import numpy as np
import trimesh
from build123d import export_stl, Pos

import enclosure as E
import parts as P

OUT = Path(__file__).parent / "viewer"
TMP = Path(tempfile.mkdtemp())

# how far each piece lifts in the exploded view (mm), as in preview_case.py
LIFT = dict(base=0, reader_holder=30, reader_bars=30, disc_stop=26, ring_clamps=22, well_floor=40, token_dish=40, button_bracket=40, halo_clamp=58, lid=95, pause_cap=125,
            disc=150, token=150)

PRINTED = {
    "base": dict(label="Base", file="case-base.stl", bed="floor down",
                 note="Pi standoffs, posts for the token reader's holder and the hub board, front USB mount, rear ports and power button."),
    "lid": dict(label="Top deck", file="case-lid.stl", bed="top face down",
                note="Record well, token dish, pause sleeve, panda mark and rear grille. Corner columns take the M3 x 10 screws from below."),
    "well_floor": dict(label="Well floor", file="well-floor.stl", bed="disc side down",
                       note="Floor of the record well. The disc reader slides into the rails under it; a small screwed tab stops it sliding out."),
    "token_dish": dict(label="Token dish", file="token-dish.stl", bed="top face down",
                       note="The token slot, and the 12-LED ring's channel under a thin skin so the LEDs show as soft dots."),
    "pause_cap": dict(label="Pause cap", file="pause-cap.stl", bed="top (\"II\") down",
                      note="36 mm button, captive in the deck by its flange. Presses the 12 mm switch 1.5 mm to click."),
    "button_bracket": dict(label="Button bracket", file="button-bracket.stl", bed="flat",
                           note="Holds the 12 mm pause switch under the cap. Two M3 x 8 into the deck."),
    "ring_clamps": dict(label="Ring clamps", file="ring-clamps.stl", bed="flat, raised curve up",
                        note="A left and right pair. Four M3 x 6 press the 12-LED ring up against the token dish."),
    "halo_clamp": dict(label="Halo clamp", file="halo-clamp.stl", bed="flat",
                       note="A 1.8 mm C between the 24-LED ring and the dish: the dish's three screws clamp the ring to the deck."),
    "reader_holder": dict(label="Reader holder", file="reader-holder.stl", bed="foot down",
                          note="Stands the token reader behind the slot. Four M3 x 6 into posts on the base floor."),
    "reader_bars": dict(label="Reader bars", file="reader-bars.stl", bed="flat",
                        note="Two bars. Four M3 x 6 clamp the token reader's side edges into its holder."),
    "disc_stop": dict(label="Disc reader stop", file="disc-stop.stl", bed="plate down, lip up",
                      note="One M3 x 6 under the well floor. Stops the disc reader sliding out of its rails."),
}

# bought parts: which printed part they travel with in the exploded view
BOUGHT_LIFT = {"disc reader": "well_floor", "disc reader stop screw": "disc_stop",
               "token reader": "reader_holder", "reader holder screws": "reader_holder",
               "12-LED ring": "token_dish", "24-LED ring": None,
               "ring clamp screws": "ring_clamps",
               "pause button": "button_bracket"}


def mesh(shape, name, tol=0.05):
    f = TMP / f"{name}.stl"
    export_stl(shape, str(f), tolerance=tol, angular_tolerance=0.25)
    m = trimesh.load(f, force="mesh")
    m.merge_vertices()
    return m


def lift_for(name):
    for key, part in BOUGHT_LIFT.items():
        if name.startswith(key):
            return 70 if part is None else LIFT[part]
    return 0


def main():
    OUT.mkdir(exist_ok=True)
    items = []          # (meta dict, trimesh)

    print("printed parts...")
    for k, f in E.SOLIDS.items():
        m = mesh(f(), k)
        items.append((dict(id=k, group="printed", colour=E.COLOURS[k], lift=LIFT[k], **PRINTED[k]), m))

    print("record...")
    items.append((dict(id="disc", group="disc", colour="black", lift=LIFT["disc"], label="Game record",
                       file="game-disc.stl", bed="label up",
                       note=f"100 mm record, NFC coin under the label: pause at layer "
                            f"{P.pause_layer(P.pocket_top(P.DISC['floor']))} (0.2 mm layers)."),
                  mesh(E.placed_disc(), "disc", 0.04)))

    print("tokens...")
    for a in P.ANIMAL_NAMES:
        _, _, body_c, feat_c = P.style.ANIMALS[a](P.TOKEN["head_r"])
        L = P.token_layout()
        place = lambda s: Pos(E.DISH["cx"], E.DISH["cy"] + P.TOKEN["thick"] / 2, E.Z_PLATE_TOP - L["stop_y"]) * (
            __import__("build123d").Rot(90, 0, 0) * s)
        feats = P.token_features(a)
        body = P.token(a) - (feats + Pos(0, 0, 0.5) * feats)
        meta = dict(group="token", animal=a, lift=LIFT["token"], file=f"token-{a}.stl", bed="face up",
                    label=f"{a.capitalize()} token",
                    note=f"{body_c.capitalize()} body, {feat_c} features. Pause at layer "
                         f"{P.pause_layer(P.pocket_top(P.TOKEN['floor']))} for the coin, then "
                         f"{P.pause_layer(P.TOKEN['thick'])} to swap to {feat_c} (0.2 mm layers).")
        items.append((dict(id=f"token-{a}", part="body", colour=body_c, **meta), mesh(place(body), f"tb-{a}", 0.04)))
        items.append((dict(id=f"token-{a}-f", part="features", colour=feat_c, **meta), mesh(place(feats), f"tf-{a}", 0.04)))

    print("bought parts...")
    for i, (name, s) in enumerate(E.keepouts().items()):
        room = any(w in name for w in ("wires", "plugs", "coil", "cables"))
        items.append((dict(id=f"ko{i}", group="room" if room else "bought", label=name[0].upper() + name[1:],
                           lift=lift_for(name)), mesh(s, f"ko{i}", 0.1)))

    # quantise every mesh over one bounding box
    allv = np.vstack([m.vertices for _, m in items])
    lo, hi = allv.min(0), allv.max(0)
    scale = (hi - lo) / 65535.0
    blobs, meta = [], []
    off = 0
    for md, m in items:
        q = np.round((m.vertices - lo) / scale).astype("<u2")
        idx = m.faces.astype("<u4").ravel()
        pb, ib = q.tobytes(), idx.tobytes()
        pad = (-len(pb)) % 4
        md = dict(md, pos=[off, len(m.vertices)], idx=[off + len(pb) + pad, len(idx)])
        blobs += [pb, b"\0" * pad, ib]
        off += len(pb) + pad + len(ib)
        meta.append(md)
    head = json.dumps(dict(built=date.today().isoformat(), lo=lo.tolist(), scale=scale.tolist(),
                           size=[E.W, E.D, E.H], meshes=meta), separators=(",", ":")).encode()
    head += b" " * ((-len(head)) % 4)
    raw = struct.pack("<I", len(head)) + head + b"".join(blobs)
    (OUT / "scene.txt").write_bytes(base64.b64encode(gzip.compress(raw, 9)))
    tris = sum(len(m.faces) for _, m in items)
    print(f"wrote {OUT / 'scene.txt'}: {len(items)} meshes, {tris} triangles, "
          f"{len(raw) / 1e6:.1f} MB raw, {(OUT / 'scene.txt').stat().st_size / 1e6:.1f} MB as text")


if __name__ == "__main__":
    main()
