r"""Render the small printed parts (cad/render.py) to cad/out/parts.png: the game disc, the
six animal tokens (each in its two colours) and the pause cap, lined up on the studio floor.

Run:  .venv\Scripts\python.exe cad\preview.py
"""
import tempfile
from pathlib import Path
import trimesh
from build123d import export_stl, Pos

import parts as P
import enclosure as E
from render import render, Item

out = Path(__file__).parent / "out"
tmp = Path(tempfile.mkdtemp())
COL = {"white": (0.94, 0.94, 0.92), "black": (0.10, 0.10, 0.11)}


def mesh(shape, name):
    f = tmp / f"{name}.stl"
    export_stl(shape, str(f), tolerance=0.03, angular_tolerance=0.2)
    return trimesh.load(f, force="mesh")


def main():
    items = []
    items.append(Item(mesh(Pos(-70, 0, 0) * P.disc(), "disc"), COL["black"], 0.45))
    for i, a in enumerate(P.ANIMAL_NAMES):
        # two rows of three, front row lower
        x, y = 10.0 + 70.0 * (i % 3), 30.0 - 92.0 * (i // 3)
        _, _, body_c, feat_c = P.style.ANIMALS[a](P.TOKEN["head_r"])
        feats = P.token_features(a)
        body = P.token(a) - (feats + Pos(0, 0, 0.5) * feats)
        place = Pos(x, y, 0)
        items.append(Item(mesh(place * body, f"b-{a}"), COL[body_c], 0.3))
        items.append(Item(mesh(place * feats, f"f-{a}"), COL[feat_c], 0.35))
    cap = E.pause_cap()
    bb = cap.bounding_box()
    # show the cap as it sits on the deck, "II" up
    cap = Pos(-bb.center().X - 70, -bb.center().Y + 78, -bb.min.Z) * cap
    items.append(Item(mesh(cap, "cap"), COL["black"], 0.35))
    img = render(items, size=(1800, 1000), elev=48, azim=-80, zoom=1.45)
    img.save(out / "parts.png")
    print("wrote", out / "parts.png")


if __name__ == "__main__":
    main()
