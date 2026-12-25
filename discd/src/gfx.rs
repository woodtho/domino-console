//! Simple vector drawing on an SDL renderer: circles, ellipses, rings (optionally squashed,
//! for things seen from an angle), gradients, soft glows, lines, rounded boxes, and text in
//! Nunito (SIL Open Font License, see assets/OFL-Nunito.txt), embedded in the binary.

use sdl3_sys::everything::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::f32::consts::TAU;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba(pub f32, pub f32, pub f32, pub f32);

impl Rgba {
    pub const fn hex(v: u32) -> Rgba {
        Rgba(((v >> 16) & 255) as f32 / 255.0, ((v >> 8) & 255) as f32 / 255.0, (v & 255) as f32 / 255.0, 1.0)
    }
    pub fn alpha(self, a: f32) -> Rgba {
        Rgba(self.0, self.1, self.2, self.3 * a.clamp(0.0, 1.0))
    }
    /// Mix towards `o` by `t` (0 = self, 1 = o).
    pub fn mix(self, o: Rgba, t: f32) -> Rgba {
        let t = t.clamp(0.0, 1.0);
        Rgba(self.0 + (o.0 - self.0) * t, self.1 + (o.1 - self.1) * t, self.2 + (o.2 - self.2) * t, self.3 + (o.3 - self.3) * t)
    }
    pub fn scale(self, k: f32) -> Rgba {
        Rgba(self.0 * k, self.1 * k, self.2 * k, self.3)
    }
    fn fc(self) -> SDL_FColor {
        SDL_FColor { r: self.0, g: self.1, b: self.2, a: self.3 }
    }
}

/// The panda's quiet home, in black and white like the console: warm white above, the
/// case's near-black below, greys in between. The only warmth is light (lamp, fairy
/// lights, a desaturated sky); the only saturated colour is the game art on the discs.
pub mod palette {
    use super::Rgba;
    // the room
    pub const WALL: Rgba = Rgba::hex(0xF2F0EB);
    pub const WALL_SHADE: Rgba = Rgba::hex(0xE8E5DF);
    pub const WAINSCOT: Rgba = Rgba::hex(0x202023);
    pub const WAINSCOT_RAIL: Rgba = Rgba::hex(0x2E2E32);
    pub const BASEBOARD: Rgba = Rgba::hex(0xF7F5F1);
    pub const FLOOR: Rgba = Rgba::hex(0xDCD8D1);
    pub const FLOOR_LINE: Rgba = Rgba::hex(0xCFCAC2);
    pub const RUG: Rgba = Rgba::hex(0xEDEAE4);
    pub const RUG_EDGE: Rgba = Rgba::hex(0xC9C5BE);
    pub const CABINET: Rgba = Rgba::hex(0xD3CFC8);
    pub const CABINET_DOOR: Rgba = Rgba::hex(0xDFDBD5);
    pub const CHARCOAL: Rgba = Rgba::hex(0x3A3A3F);
    pub const GREY: Rgba = Rgba::hex(0x8E8B86);
    pub const GREY_LIGHT: Rgba = Rgba::hex(0xB5B1AB);
    pub const CREAM: Rgba = Rgba::hex(0xFBFAF7);
    pub const CURTAIN: Rgba = Rgba::hex(0xD6D2CB);
    pub const CURTAIN_SHADE: Rgba = Rgba::hex(0xC8C3BB);
    pub const CUSHION: Rgba = Rgba::hex(0xA8A49E);
    pub const CUSHION_SHADE: Rgba = Rgba::hex(0x95918B);
    pub const LEAF: Rgba = Rgba::hex(0x7C7C80);
    pub const LEAF_DARK: Rgba = Rgba::hex(0x5F5F64);
    pub const LAMP_SHADE: Rgba = Rgba::hex(0xF3F0E8);
    pub const WARM_LIGHT: Rgba = Rgba::hex(0xFFE2A6);
    pub const WIRE: Rgba = Rgba::hex(0x55555A);
    pub const BULB_OFF: Rgba = Rgba::hex(0xD9D6CF);
    // outside the window: barely-there colour
    pub const SKY_DAY_TOP: Rgba = Rgba::hex(0xD9E0E3);
    pub const SKY_DAY_LOW: Rgba = Rgba::hex(0xEEF0EE);
    pub const SKY_EVE_TOP: Rgba = Rgba::hex(0xE4D8D0);
    pub const SKY_EVE_LOW: Rgba = Rgba::hex(0xF0E6DA);
    pub const HILL_FAR: Rgba = Rgba::hex(0xD5D7D3);
    pub const HILL: Rgba = Rgba::hex(0xBDC0BC);
    pub const NIGHT: Rgba = Rgba::hex(0x22242C);
    pub const NIGHT_LOW: Rgba = Rgba::hex(0x33363F);
    pub const MOON: Rgba = Rgba::hex(0xF4ECD9);
    // the record player and records
    pub const PLINTH: Rgba = Rgba::hex(0xF7F6F2);
    pub const PLINTH_SIDE: Rgba = Rgba::hex(0xE0DDD6);
    pub const PLATTER: Rgba = Rgba::hex(0x2A2A2E);
    pub const VINYL: Rgba = Rgba::hex(0x1E1E22);
    pub const VINYL_GROOVE: Rgba = Rgba::hex(0x2E2E33);
    // ink: the black of the case, the panda's patches, outlines
    pub const INK: Rgba = Rgba::hex(0x1C1C1F);
    pub const WHITE: Rgba = Rgba::hex(0xF8F7F3);
    // time: the fairy lights on screen and the LED ring on the console share these
    pub const TIME_ON: Rgba = Rgba::hex(0xFFD58A);
    pub const TIME_LOW: Rgba = Rgba::hex(0xF29E45);
    // the case itself (LED preview panel)
    pub const SHELL_DARK: Rgba = Rgba::hex(0x1E1E21);
    pub const SHELL_LIGHT: Rgba = Rgba::hex(0xF2F1EE);
    pub const SHELL_LIGHTER: Rgba = Rgba::hex(0xFAFAF8);
}

pub struct Painter {
    r: *mut SDL_Renderer,
    pub w: f32,
    pub h: f32,
    verts: Vec<SDL_Vertex>,
    idx: Vec<i32>,
}

fn v(x: f32, y: f32, c: SDL_FColor) -> SDL_Vertex {
    SDL_Vertex { position: SDL_FPoint { x, y }, color: c, tex_coord: SDL_FPoint { x: 0.0, y: 0.0 } }
}

impl Painter {
    pub fn new(r: *mut SDL_Renderer) -> Painter {
        let (mut w, mut h) = (0, 0);
        unsafe { SDL_GetRenderOutputSize(r, &mut w, &mut h) };
        unsafe { SDL_SetRenderDrawBlendMode(r, SDL_BLENDMODE_BLEND) };
        Painter { r, w: w as f32, h: h as f32, verts: Vec::new(), idx: Vec::new() }
    }

    /// Layout unit: 1/720 of the screen height, so screens scale with any resolution.
    pub fn u(&self) -> f32 {
        self.h / 720.0
    }

    fn flush(&mut self) {
        if !self.idx.is_empty() {
            unsafe {
                SDL_RenderGeometry(
                    self.r,
                    std::ptr::null_mut(),
                    self.verts.as_ptr(),
                    self.verts.len() as i32,
                    self.idx.as_ptr(),
                    self.idx.len() as i32,
                )
            };
        }
        self.verts.clear();
        self.idx.clear();
    }

    /// Only draw inside this rectangle (None: everywhere).
    pub fn clip(&mut self, r: Option<(f32, f32, f32, f32)>) {
        unsafe {
            match r {
                Some((x, y, w, h)) => {
                    let rect = SDL_Rect { x: x as i32, y: y as i32, w: w as i32, h: h as i32 };
                    SDL_SetRenderClipRect(self.r, &rect);
                }
                None => {
                    SDL_SetRenderClipRect(self.r, std::ptr::null());
                }
            }
        }
    }

    pub fn fill(&mut self, c: Rgba) {
        self.rect(0.0, 0.0, self.w, self.h, c);
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: Rgba) {
        unsafe {
            SDL_SetRenderDrawColorFloat(self.r, c.0, c.1, c.2, c.3);
            SDL_RenderFillRect(self.r, &SDL_FRect { x, y, w, h });
        }
    }

    /// A rectangle shading from `top` to `bottom`.
    pub fn vgrad(&mut self, x: f32, y: f32, w: f32, h: f32, top: Rgba, bottom: Rgba) {
        let (t, b) = (top.fc(), bottom.fc());
        self.verts.extend([v(x, y, t), v(x + w, y, t), v(x + w, y + h, b), v(x, y + h, b)]);
        self.idx.extend([0, 1, 2, 0, 2, 3]);
        self.flush();
    }

    pub fn quad(&mut self, pts: [(f32, f32); 4], c: Rgba) {
        let fc = c.fc();
        self.verts.extend(pts.map(|(x, y)| v(x, y, fc)));
        self.idx.extend([0, 1, 2, 0, 2, 3]);
        self.flush();
    }

    pub fn tri(&mut self, a: (f32, f32), b: (f32, f32), c: (f32, f32), col: Rgba) {
        let fc = col.fc();
        self.verts.extend([v(a.0, a.1, fc), v(b.0, b.1, fc), v(c.0, c.1, fc)]);
        self.idx.extend([0, 1, 2]);
        self.flush();
    }

    /// A straight stroke `w` wide with round ends.
    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, w: f32, c: Rgba) {
        let (dx, dy) = (x1 - x0, y1 - y0);
        let len = (dx * dx + dy * dy).sqrt().max(0.001);
        let (nx, ny) = (-dy / len * w / 2.0, dx / len * w / 2.0);
        self.quad([(x0 + nx, y0 + ny), (x1 + nx, y1 + ny), (x1 - nx, y1 - ny), (x0 - nx, y0 - ny)], c);
        self.circle(x0, y0, w / 2.0, c);
        self.circle(x1, y1, w / 2.0, c);
    }

    /// A soft pool of light: `c` in the middle fading to nothing at the edge.
    pub fn glow(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, c: Rgba) {
        let n = segments(rx.max(ry));
        let (mid, edge) = (c.fc(), c.alpha(0.0).fc());
        self.verts.push(v(cx, cy, mid));
        for i in 0..=n {
            let a = i as f32 / n as f32 * TAU;
            self.verts.push(v(cx + a.cos() * rx, cy + a.sin() * ry, edge));
        }
        for i in 1..=n as i32 {
            self.idx.extend([0, i, i + 1]);
        }
        self.flush();
    }

    /// An ellipse, optionally rotated by `rot` radians.
    pub fn ellipse_rot(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, rot: f32, c: Rgba) {
        let n = segments(rx.max(ry));
        let fc = c.fc();
        let (s, co) = rot.sin_cos();
        self.verts.push(v(cx, cy, fc));
        for i in 0..=n {
            let a = i as f32 / n as f32 * TAU;
            let (x, y) = (a.cos() * rx, a.sin() * ry);
            self.verts.push(v(cx + x * co - y * s, cy + x * s + y * co, fc));
        }
        for i in 1..=n as i32 {
            self.idx.extend([0, i, i + 1]);
        }
        self.flush();
    }

    pub fn ellipse(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, c: Rgba) {
        self.ellipse_rot(cx, cy, rx, ry, 0.0, c);
    }

    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, c: Rgba) {
        self.ellipse(cx, cy, r, r, c);
    }

    /// A ring between radii `r0` and `r1`, from angle `a0` to `a1` (radians, 0 = up,
    /// clockwise), squashed vertically by `squash` (1 = round, 0.2 = seen from low down).
    pub fn arc_sq(&mut self, cx: f32, cy: f32, r0: f32, r1: f32, a0: f32, a1: f32, squash: f32, c: Rgba) {
        let n = ((segments(r1) as f32 * (a1 - a0).abs() / TAU).ceil() as usize).max(2);
        let fc = c.fc();
        for i in 0..=n {
            let a = a0 + (a1 - a0) * i as f32 / n as f32;
            let (s, co) = a.sin_cos();
            self.verts.push(v(cx + s * r0, cy - co * r0 * squash, fc));
            self.verts.push(v(cx + s * r1, cy - co * r1 * squash, fc));
        }
        for i in 0..n as i32 {
            let k = i * 2;
            self.idx.extend([k, k + 1, k + 2, k + 1, k + 3, k + 2]);
        }
        self.flush();
    }

    pub fn arc(&mut self, cx: f32, cy: f32, r0: f32, r1: f32, a0: f32, a1: f32, c: Rgba) {
        self.arc_sq(cx, cy, r0, r1, a0, a1, 1.0, c);
    }

    pub fn ring(&mut self, cx: f32, cy: f32, r0: f32, r1: f32, c: Rgba) {
        self.arc(cx, cy, r0, r1, 0.0, TAU, c);
    }

    pub fn rounded(&mut self, x: f32, y: f32, w: f32, h: f32, rad: f32, c: Rgba) {
        let rad = rad.min(w / 2.0).min(h / 2.0);
        self.rect(x + rad, y, w - 2.0 * rad, h, c);
        self.rect(x, y + rad, rad, h - 2.0 * rad, c);
        self.rect(x + w - rad, y + rad, rad, h - 2.0 * rad, c);
        for (cx, cy, a0) in [
            (x + rad, y + rad, -TAU / 4.0),
            (x + w - rad, y + rad, 0.0),
            (x + w - rad, y + h - rad, TAU / 4.0),
            (x + rad, y + h - rad, TAU / 2.0),
        ] {
            self.arc(cx, cy, 0.0, rad, a0, a0 + TAU / 4.0, c);
        }
    }

    /// Text `size` pixels tall (cap-to-descender), centred on (cx, cy).
    pub fn text(&mut self, s: &str, cx: f32, cy: f32, size: f32, c: Rgba) {
        if s.is_empty() || size < 2.0 || c.3 <= 0.0 {
            return;
        }
        with_text(self.r, |tc| {
            let Some(t) = tc.get(s, size) else { return };
            let dst = SDL_FRect { x: (cx - t.w / 2.0).round(), y: (cy - t.h / 2.0).round(), w: t.w, h: t.h };
            unsafe {
                SDL_SetTextureColorModFloat(t.tex, c.0, c.1, c.2);
                SDL_SetTextureAlphaModFloat(t.tex, c.3);
                SDL_RenderTexture(self.r, t.tex, std::ptr::null(), &dst);
            }
        });
    }

    /// How wide `s` is at `size`.
    pub fn text_width(&mut self, s: &str, size: f32) -> f32 {
        with_text(self.r, |tc| tc.get(s, size).map_or(0.0, |t| t.w))
    }

    /// Text centred on (cx, cy) that wraps onto lines at most `max_w` wide (`line_h`
    /// apart), keeping at most `max_lines` (the last ending in "…" if cut short).
    #[allow(clippy::too_many_arguments)]
    pub fn text_wrapped(&mut self, s: &str, cx: f32, cy: f32, size: f32, max_w: f32, line_h: f32, max_lines: usize, c: Rgba) {
        let lines = self.wrap(s, size, max_w, max_lines);
        let top = cy - line_h * (lines.len() as f32 - 1.0) / 2.0;
        for (i, l) in lines.iter().enumerate() {
            self.text(l, cx, top + i as f32 * line_h, size, c);
        }
    }

    /// Break `s` into lines no wider than `max_w` at `size` (at most `max_lines`).
    pub fn wrap(&mut self, s: &str, size: f32, max_w: f32, max_lines: usize) -> Vec<String> {
        let mut lines: Vec<String> = Vec::new();
        let mut cur = String::new();
        let words: Vec<&str> = s.split_whitespace().collect();
        let mut i = 0;
        while i < words.len() {
            let w = words[i];
            let trial = if cur.is_empty() { w.to_string() } else { format!("{cur} {w}") };
            if cur.is_empty() || self.text_width(&trial, size) <= max_w {
                cur = trial;
                i += 1;
                continue;
            }
            lines.push(std::mem::take(&mut cur));
            if lines.len() == max_lines {
                break;
            }
        }
        if !cur.is_empty() && lines.len() < max_lines {
            lines.push(cur);
        } else if i < words.len() {
            // cut short: end the last line with an ellipsis that fits
            if let Some(last) = lines.last_mut() {
                while !last.is_empty() && self.text_width(&format!("{last}…"), size) > max_w {
                    last.pop();
                }
                *last = format!("{}…", last.trim_end().trim_end_matches([',', '.', ';', ':']));
            }
        }
        lines
    }

    /// Draw a texture into the rectangle, faded by `alpha`.
    pub fn image(&mut self, tex: *mut SDL_Texture, x: f32, y: f32, w: f32, h: f32, alpha: f32) {
        if tex.is_null() || alpha <= 0.0 {
            return;
        }
        unsafe {
            SDL_SetTextureAlphaModFloat(tex, alpha.clamp(0.0, 1.0));
            SDL_RenderTexture(self.r, tex, std::ptr::null(), &SDL_FRect { x, y, w, h });
        }
    }

    pub fn renderer(&self) -> *mut SDL_Renderer {
        self.r
    }
}

/// An RGBA image as a texture on `r` (smooth scaling, alpha blended). Null on failure.
pub fn texture_from(r: *mut SDL_Renderer, img: &crate::library::Rgba8) -> *mut SDL_Texture {
    unsafe {
        let tex = SDL_CreateTexture(r, SDL_PIXELFORMAT_RGBA32, SDL_TEXTUREACCESS_STATIC, img.w as i32, img.h as i32);
        if tex.is_null() {
            return tex;
        }
        SDL_UpdateTexture(tex, std::ptr::null(), img.px.as_ptr().cast(), (img.w * 4) as i32);
        SDL_SetTextureBlendMode(tex, SDL_BLENDMODE_BLEND);
        SDL_SetTextureScaleMode(tex, SDL_SCALEMODE_LINEAR);
        tex
    }
}

fn segments(r: f32) -> usize {
    ((r * 0.6) as usize).clamp(16, 96)
}

// --- text -------------------------------------------------------------------------------

static FONT_BYTES: &[u8] = include_bytes!("../assets/Nunito-ExtraBold.ttf");

#[derive(Clone, Copy)]
struct TextTex {
    tex: *mut SDL_Texture,
    w: f32,
    h: f32,
}

/// Each (string, size) is rasterised once into a white texture, then tinted when drawn.
struct TextCache {
    renderer: *mut SDL_Renderer,
    font: fontdue::Font,
    map: HashMap<(String, u32), TextTex>,
}

thread_local! {
    static TEXT: RefCell<Option<TextCache>> = const { RefCell::new(None) };
}

fn with_text<R>(r: *mut SDL_Renderer, f: impl FnOnce(&mut TextCache) -> R) -> R {
    TEXT.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.as_ref().is_none_or(|tc| tc.renderer != r) {
            let font = fontdue::Font::from_bytes(FONT_BYTES, fontdue::FontSettings::default()).expect("embedded font");
            *slot = Some(TextCache { renderer: r, font, map: HashMap::new() });
        }
        f(slot.as_mut().unwrap())
    })
}

impl TextCache {
    fn get(&mut self, s: &str, size: f32) -> Option<TextTex> {
        let px = size.round().max(4.0) as u32;
        if let Some(t) = self.map.get(&(s.to_string(), px)) {
            return Some(*t);
        }
        if self.map.len() > 300 {
            for t in self.map.values() {
                unsafe { SDL_DestroyTexture(t.tex) };
            }
            self.map.clear();
        }
        let (pixels, w, h) = rasterise(&self.font, s, px as f32);
        let tex = unsafe {
            let tex = SDL_CreateTexture(self.renderer, SDL_PIXELFORMAT_RGBA32, SDL_TEXTUREACCESS_STATIC, w as i32, h as i32);
            if tex.is_null() {
                return None;
            }
            SDL_UpdateTexture(tex, std::ptr::null(), pixels.as_ptr().cast(), (w * 4) as i32);
            SDL_SetTextureBlendMode(tex, SDL_BLENDMODE_BLEND);
            SDL_SetTextureScaleMode(tex, SDL_SCALEMODE_LINEAR);
            tex
        };
        let t = TextTex { tex, w: w as f32, h: h as f32 };
        self.map.insert((s.to_string(), px), t);
        Some(t)
    }
}

/// Lay out one line of text and draw it into a white RGBA buffer (alpha = coverage).
fn rasterise(font: &fontdue::Font, s: &str, px: f32) -> (Vec<u8>, usize, usize) {
    let lm = font.horizontal_line_metrics(px);
    let (ascent, descent) = lm.map_or((px * 0.8, -px * 0.2), |m| (m.ascent, m.descent));
    let baseline = ascent.ceil() as i32 + 1;
    let h = (ascent - descent).ceil() as usize + 2;
    let mut glyphs = Vec::new();
    let mut x = 1.0f32;
    let mut prev: Option<char> = None;
    for c in s.chars() {
        if let Some(p) = prev {
            x += font.horizontal_kern(p, c, px).unwrap_or(0.0);
        }
        let (m, bmp) = font.rasterize(c, px);
        glyphs.push((x, m, bmp));
        x += m.advance_width;
        prev = Some(c);
    }
    let w = x.ceil() as usize + 2;
    let mut out = vec![0u8; w * h * 4];
    for (gx, m, bmp) in glyphs {
        let ox = (gx + m.xmin as f32).round() as i32;
        let oy = baseline - (m.height as i32 + m.ymin);
        for row in 0..m.height {
            for col in 0..m.width {
                let (px_x, px_y) = (ox + col as i32, oy + row as i32);
                if px_x < 0 || px_y < 0 || px_x as usize >= w || px_y as usize >= h {
                    continue;
                }
                let i = (px_y as usize * w + px_x as usize) * 4;
                let a = bmp[row * m.width + col];
                out[i] = 255;
                out[i + 1] = 255;
                out[i + 2] = 255;
                out[i + 3] = out[i + 3].max(a);
            }
        }
    }
    (out, w, h)
}
