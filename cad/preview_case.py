r"""Render the enclosure (cad/render.py) to cad/out/:
  case-hero.png      assembled, a disc in the well and the panda in its slot, 3/4 front
  case-back.png      the back: ports, power button, grille
  case-exploded.png  every printed part lifted apart
  case-inside.png    lid off: the bought parts and the room their wires need

Run:  .venv\Scripts\python.exe cad\preview_case.py [hero back exploded inside]
"""
import sys
import tempfile
from pathlib import Path
import trimesh
from build123d import export_stl, Pos

import enclosure as E
import parts as P
from render import render, Item

out = Path(__file__).parent / "out"
tmp = Path(tempfile.mkdtemp())
WHITE = (0.94, 0.94, 0.92)
BLACK = (0.10, 0.10, 0.11)
COL = {"white": WHITE, "black": BLACK}


def mesh(shape, name):
    f = tmp / f"{name}.stl"
    export_stl(shape, str(f), tolerance=0.04, angular_tolerance=0.2)
    return trimesh.load(f, force="mesh")


def token_meshes(animal, place):
    """A token as two meshes, body and raised features, in their own colours."""
    _, _, body_c, feat_c = P.style.ANIMALS[animal](P.TOKEN["head_r"])
    feats = P.token_features(animal)
    body = P.token(animal) - Pos(0, 0, 0.0) * (feats + Pos(0, 0, 0.5) * feats)
    return (Item(mesh(place(body), f"tb-{animal}"), COL[body_c], 0.3),
            Item(mesh(place(feats), f"tf-{animal}"), COL[feat_c], 0.35))


def main(views):
    print("building...")
    solids = {k: f() for k, f in E.SOLIDS.items()}
    M = {k: mesh(v, k) for k, v in solids.items()}
    disc = Item(mesh(E.placed_disc(), "disc"), BLACK, 0.45)

    def place_token(s):
        L = P.token_layout()
        return Pos(E.DISH["cx"], E.DISH["cy"] + P.TOKEN["thick"] / 2, E.Z_PLATE_TOP - L["stop_y"]) * (
            __import__("build123d").Rot(90, 0, 0) * s)
    tb, tf = token_meshes("panda", place_token)

    def items(dz=None):
        dz = dz or {}
        get = lambda k: dz.get(k, 0.0)
        its = [Item(M[k], COL[E.COLOURS[k]], 0.3 if E.COLOURS[k] == "white" else 0.35, (0, 0, get(k)))
               for k in M]
        its += [Item(disc.mesh, BLACK, 0.45, (0, 0, get("disc"))),
                Item(tb.mesh, tb.colour, 0.3, (0, 0, get("token"))),
                Item(tf.mesh, tf.colour, 0.35, (0, 0, get("token")))]
        return its

    if "hero" in views:
        render(items(), size=(1600, 1000), elev=30, azim=-62, zoom=1.12).save(out / "case-hero.png")
        print("hero")
    if "back" in views:
        render(items(), size=(1600, 1000), elev=22, azim=118, zoom=1.12).save(out / "case-back.png")
        print("back")
    if "exploded" in views:
        dz = dict(base=0, reader_holder=30, reader_bars=30, ring_clamps=22, disc_stop=26, well_floor=40, token_dish=40, button_bracket=40, halo_clamp=58, lid=95, pause_cap=125,
                  disc=150, token=150)
        render(items(dz), size=(1400, 1400), elev=24, azim=-58, zoom=1.0).save(out / "case-exploded.png")
        print("exploded")
    if "inside" in views:
        ko = E.keepouts()
        accent = (0.85, 0.52, 0.22)
        its = [Item(M["base"], BLACK, 0.35), Item(M["well_floor"], (0.35, 0.35, 0.37), 0.3),
               Item(M["token_dish"], (0.8, 0.8, 0.78), 0.3), Item(M["button_bracket"], (0.35, 0.35, 0.37), 0.3)]
        for i, (name, s) in enumerate(ko.items()):
            c = accent if ("reader" in name or "ring" in name) else (
                (0.45, 0.62, 0.55) if "Pi" in name else (0.66, 0.66, 0.66))
            its.append(Item(mesh(s, f"ko{i}"), c, 0.2))
        render(its, size=(1600, 1100), elev=48, azim=-55, zoom=1.15).save(out / "case-inside.png")
        print("inside")


if __name__ == "__main__":
    main(sys.argv[1:] or ["hero", "back", "exploded", "inside"])
