"""A small product renderer for the CAD: numpy only, no GPU.

Smooth shading with creases kept sharp, a soft key light with a shadow map, a fill and a
rim light, a satin highlight for PLA, a seamless studio floor that catches the shadows,
and supersampling for clean edges. Used by preview.py and preview_case.py.

    from render import render, Item
    img = render([Item(mesh, (0.95, 0.95, 0.93))], size=(1400, 900), elev=28, azim=-60)
    img.save("out.png")
"""
from dataclasses import dataclass
from math import radians, tan
import numpy as np
import trimesh
from PIL import Image

BG = np.array([0.93, 0.93, 0.92])      # studio backdrop, light warm grey


@dataclass
class Item:
    mesh: trimesh.Trimesh
    colour: tuple                       # linear-ish RGB 0..1
    gloss: float = 0.35                 # 0 = matte, 1 = shiny
    offset: tuple = (0.0, 0.0, 0.0)


def _smooth(mesh, crease_deg=35.0):
    """Split vertices along sharp edges so creases stay crisp, then get vertex normals."""
    m = mesh.copy()
    m.merge_vertices()
    s = m.smooth_shaded if crease_deg is None else trimesh.graph.smooth_shade(m, angle=radians(crease_deg))
    return s.vertices.view(np.ndarray).copy(), s.faces.view(np.ndarray).copy(), s.vertex_normals.view(np.ndarray).copy()


def _look_at(eye, target, up=(0, 0, 1)):
    f = target - eye
    f /= np.linalg.norm(f)
    r = np.cross(f, up)
    r /= np.linalg.norm(r)
    u = np.cross(r, f)
    return np.stack([r, u, -f]), eye


def _raster(px, py, pz, faces, W, H, attrs=None):
    """Z-buffer rasterise triangles given screen-space vertex coords. Returns (depth, tri,
    b0, b1, b2) per pixel (tri = -1 where empty). Vectorised by bucketing triangles by size."""
    depth = np.full(H * W, np.inf)
    tri = np.full(H * W, -1, dtype=np.int64)
    bary = np.zeros((H * W, 3))
    x = px[faces]; y = py[faces]; z = pz[faces]
    x0 = np.floor(x.min(1)).astype(np.int64); x1 = np.ceil(x.max(1)).astype(np.int64)
    y0 = np.floor(y.min(1)).astype(np.int64); y1 = np.ceil(y.max(1)).astype(np.int64)
    ok = (x1 >= 0) & (y1 >= 0) & (x0 < W) & (y0 < H)
    area = (x[:, 1] - x[:, 0]) * (y[:, 2] - y[:, 0]) - (x[:, 2] - x[:, 0]) * (y[:, 1] - y[:, 0])
    ok &= np.abs(area) > 1e-9
    size = np.maximum(x1 - x0, y1 - y0) + 1
    idx_all = np.nonzero(ok)[0]

    def resolve(pix, d, t, b):
        if len(pix) == 0:
            return
        order = np.lexsort((d, pix))
        pix, d, t, b = pix[order], d[order], t[order], b[order]
        first = np.ones(len(pix), bool)
        first[1:] = pix[1:] != pix[:-1]
        pix, d, t, b = pix[first], d[first], t[first], b[first]
        better = d < depth[pix]
        pix, d, t, b = pix[better], d[better], t[better], b[better]
        depth[pix] = d; tri[pix] = t; bary[pix] = b

    buckets = [2, 4, 8, 16, 32, 64]
    lo = 0
    for S in buckets:
        sel = idx_all[(size[idx_all] > lo) & (size[idx_all] <= S)]
        lo = S
        for chunk in np.array_split(sel, max(1, len(sel) * S * S // 4_000_000 + 1)):
            if len(chunk) == 0:
                continue
            oy, ox = np.mgrid[0:S, 0:S]
            gx = x0[chunk, None, None] + ox[None] + 0.5
            gy = y0[chunk, None, None] + oy[None] + 0.5
            xa, ya, za = x[chunk], y[chunk], z[chunk]
            ar = area[chunk][:, None, None]
            w0 = ((xa[:, 1, None, None] - gx) * (ya[:, 2, None, None] - gy) - (xa[:, 2, None, None] - gx) * (ya[:, 1, None, None] - gy)) / ar
            w1 = ((xa[:, 2, None, None] - gx) * (ya[:, 0, None, None] - gy) - (xa[:, 0, None, None] - gx) * (ya[:, 2, None, None] - gy)) / ar
            w2 = 1 - w0 - w1
            inside = (w0 >= -1e-6) & (w1 >= -1e-6) & (w2 >= -1e-6)
            ix = gx.astype(np.int64); iy = gy.astype(np.int64)
            inside &= (ix >= 0) & (ix < W) & (iy >= 0) & (iy < H)
            n, a, b = np.nonzero(inside)
            if len(n) == 0:
                continue
            ww = np.stack([w0[n, a, b], w1[n, a, b], w2[n, a, b]], 1)
            d = (ww * za[n]).sum(1)
            resolve(iy[n, a, b] * W + ix[n, a, b], d, chunk[n], ww)
    # big triangles one at a time
    for t in idx_all[size[idx_all] > buckets[-1]]:
        xa, ya, za = x[t], y[t], z[t]
        bx0, bx1 = max(x0[t], 0), min(x1[t], W - 1)
        by0, by1 = max(y0[t], 0), min(y1[t], H - 1)
        gy, gx = np.mgrid[by0:by1 + 1, bx0:bx1 + 1]
        gx = gx + 0.5; gy = gy + 0.5
        ar = area[t]
        w0 = ((xa[1] - gx) * (ya[2] - gy) - (xa[2] - gx) * (ya[1] - gy)) / ar
        w1 = ((xa[2] - gx) * (ya[0] - gy) - (xa[0] - gx) * (ya[2] - gy)) / ar
        w2 = 1 - w0 - w1
        inside = (w0 >= -1e-6) & (w1 >= -1e-6) & (w2 >= -1e-6)
        if not inside.any():
            continue
        ww = np.stack([w0[inside], w1[inside], w2[inside]], 1)
        d = (ww * za).sum(1)
        pix = gy[inside].astype(np.int64) * W + gx[inside].astype(np.int64)
        resolve(pix, d, np.full(len(pix), t), ww)
    return depth, tri, bary


def render(items, size=(1400, 900), elev=28.0, azim=-60.0, fov=24.0, ssaa=2, zoom=1.0,
           target=None, floor=True, light=(-0.55, -0.35, 0.76)):
    W, H = size[0] * ssaa, size[1] * ssaa
    verts, faces, norms, cols, gloss = [], [], [], [], []
    off = 0
    for it in items:
        v, f, n = _smooth(it.mesh)
        v = v + np.asarray(it.offset)
        verts.append(v); faces.append(f + off); norms.append(n)
        cols.append(np.tile(it.colour, (len(v), 1))); gloss.append(np.full(len(v), it.gloss))
        off += len(v)
    V = np.concatenate(verts); F = np.concatenate(faces); N = np.concatenate(norms)
    C = np.concatenate(cols); G = np.concatenate(gloss)
    lo, hi = V.min(0), V.max(0)
    centre = (lo + hi) / 2 if target is None else np.asarray(target, float)
    radius = np.linalg.norm(hi - lo) / 2

    # studio floor: a big quad at the lowest point, in the backdrop colour
    n_obj_tris = len(F)
    if floor:
        # a finite, finely divided floor: stays in front of the camera, and depth
        # interpolates correctly across each small quad
        fz = lo[2] - 0.01
        n = 48
        g = np.linspace(-3.2 * radius, 3.2 * radius, n + 1)
        gx, gy = np.meshgrid(g + centre[0], g + centre[1])
        fv = np.stack([gx.ravel(), gy.ravel(), np.full(gx.size, fz)], 1)
        ii, jj = np.meshgrid(np.arange(n), np.arange(n))
        a0 = (jj * (n + 1) + ii).ravel()
        quads = np.stack([a0, a0 + 1, a0 + n + 2, a0 + n + 1], 1)
        ff = np.concatenate([quads[:, [0, 1, 2]], quads[:, [0, 2, 3]]]) + len(V)
        F = np.concatenate([F, ff])
        V = np.concatenate([V, fv]); N = np.concatenate([N, np.tile([0, 0, 1.0], (len(fv), 1))])
        C = np.concatenate([C, np.tile(BG, (len(fv), 1))]); G = np.concatenate([G, np.zeros(len(fv))])
    floor_tris = n_obj_tris

    # camera
    e, a = radians(elev), radians(azim)
    dirv = np.array([np.cos(e) * np.cos(a), np.cos(e) * np.sin(a), np.sin(e)])
    dist = radius / tan(radians(fov) / 2) / zoom * 1.05
    R, eye = _look_at(centre + dirv * dist, centre)
    cam = (V - eye) @ R.T
    f = (H / 2) / tan(radians(fov) / 2)
    zc = -cam[:, 2]
    px = W / 2 + f * cam[:, 0] / zc
    py = H / 2 - f * cam[:, 1] / zc
    depth, tri, bary = _raster(px, py, zc, F, W, H)

    # shadow map from the key light (orthographic)
    L = np.asarray(light, float); L /= np.linalg.norm(L)
    RL, _ = _look_at(centre + L * radius * 4, centre)
    lc = (V - centre) @ RL.T
    SM = 2048
    ext = radius * 1.6
    lx = (lc[:, 0] / ext * 0.5 + 0.5) * SM
    ly = (0.5 - lc[:, 1] / ext * 0.5) * SM
    ld = -lc[:, 2]
    sdepth, _, _ = _raster(lx, ly, ld, F[:floor_tris], SM, SM)

    # contact shadow: the footprint seen from straight above, blurred, darkens the floor
    from scipy.ndimage import gaussian_filter
    AO = 512
    aox = ((V[:, 0] - centre[0]) / ext * 0.5 + 0.5) * AO
    aoy = ((centre[1] - V[:, 1]) / ext * 0.5 + 0.5) * AO
    aodepth, _, _ = _raster(aox, aoy, -V[:, 2], F[:floor_tris], AO, AO)
    foot = (aodepth < np.inf).reshape(AO, AO).astype(float)
    contact = gaussian_filter(foot, sigma=AO * 0.012) * 0.55 + gaussian_filter(foot, sigma=AO * 0.045) * 0.35

    hit = tri >= 0
    t = tri[hit]; b = bary[hit]
    fv = F[t]
    P = (V[fv] * b[:, :, None]).sum(1)
    Nn = (N[fv] * b[:, :, None]).sum(1)
    Nn /= np.linalg.norm(Nn, axis=1, keepdims=True) + 1e-12
    Cc = (C[fv] * b[:, :, None]).sum(1)
    Gg = (G[fv] * b).sum(1)
    view = eye - P
    view /= np.linalg.norm(view, axis=1, keepdims=True)
    Nn = np.where(((Nn * view).sum(1) < 0)[:, None], -Nn, Nn)      # back faces (open meshes)

    # shadows with a soft 5x5 filter
    q = (P - centre) @ RL.T
    sx = (q[:, 0] / ext * 0.5 + 0.5) * SM
    sy = (0.5 - q[:, 1] / ext * 0.5) * SM
    sd = -q[:, 2]
    lit = np.zeros(len(P))
    # slope-scaled bias: surfaces at a grazing angle to the light need more, or they self-shadow
    cos_l = np.clip(Nn @ L, 0.05, 1.0)
    bias = np.clip(radius * (0.006 + 0.010 * np.sqrt(1 - cos_l ** 2) / cos_l), 0, radius * 0.05)
    k = 0
    for dy in (-2, -1, 0, 1, 2):
        for dx in (-2, -1, 0, 1, 2):
            ix = np.clip((sx + dx * 2.6).astype(np.int64), 0, SM - 1)
            iy = np.clip((sy + dy * 2.6).astype(np.int64), 0, SM - 1)
            lit += sd <= sdepth[iy * SM + ix] + bias
            k += 1
    lit /= k

    ndl = np.clip(Nn @ L, 0, 1)
    fill = np.clip(Nn @ (np.array([0.7, -0.5, 0.35]) / np.linalg.norm([0.7, -0.5, 0.35])), 0, 1)
    rim_dir = -dirv * np.array([1, 1, 0]) + np.array([0, 0, 0.6])
    rim = np.clip(Nn @ (rim_dir / np.linalg.norm(rim_dir)), 0, 1)
    sky = 0.5 + 0.5 * Nn[:, 2]                                       # hemisphere ambient
    ambient = 0.27 + 0.20 * sky
    diffuse = 0.58 * ndl * (0.30 + 0.70 * lit)
    Hh = L + view
    Hh /= np.linalg.norm(Hh, axis=1, keepdims=True)
    spec = (np.clip((Nn * Hh).sum(1), 0, 1) ** (8 + 70 * Gg)) * (0.05 + 0.45 * Gg) * (0.3 + 0.7 * lit)
    shade = ambient + diffuse + 0.16 * fill + 0.12 * rim * (1 - Nn[:, 2] * 0.5)
    rgb = Cc * shade[:, None] + spec[:, None]

    # the floor: backdrop colour, darkened only by shadow, fading to the backdrop far away
    is_floor = t >= floor_tris
    if floor:
        fl = is_floor
        dist_c = np.linalg.norm(P[fl, :2] - centre[:2], axis=1) / radius
        occl = (1 - lit[fl]) * 0.16 * np.clip(1.6 - dist_c * 0.25, 0, 1)
        cx_ = np.clip(((P[fl, 0] - centre[0]) / ext * 0.5 + 0.5) * AO, 0, AO - 1).astype(np.int64)
        cy_ = np.clip(((centre[1] - P[fl, 1]) / ext * 0.5 + 0.5) * AO, 0, AO - 1).astype(np.int64)
        occl = np.maximum(occl, contact[cy_, cx_] * 0.42)
        rgb[fl] = BG * (1 - occl[:, None])
        rows = (np.nonzero(hit)[0][fl] // W) / H
        rgb[fl] *= (1.02 - 0.06 * rows)[:, None]

    img = np.tile(BG, (H * W, 1))
    # a soft vertical gradient on the backdrop
    yy = np.repeat(np.arange(H), W) / H
    img *= (1.02 - 0.06 * yy)[:, None]
    img[hit] = rgb
    # a soft shoulder so white plastic keeps its shading instead of clipping
    knee = 0.82
    over = np.maximum(img - knee, 0)
    img = np.where(img > knee, knee + (1 - knee) * (1 - np.exp(-over / (1 - knee))), img)
    img = np.clip(img, 0, 1) ** (1 / 1.08)
    out = Image.fromarray((img.reshape(H, W, 3) * 255).astype(np.uint8))
    if ssaa > 1:
        out = out.resize(size, Image.LANCZOS)
    return out


def load(path):
    m = trimesh.load(path, force="mesh")
    return m
