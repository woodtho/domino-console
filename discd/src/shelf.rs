//! The game shelf: with her token in and no disc on, a press of any controller button
//! opens every game on the console as a row of box covers on a shelf, one shelf per
//! series (Mario, Pokémon, Zelda, ...). Left and right look along a shelf, up and down
//! change shelf. The bottom button asks for a game ("I'd like this one!"), which the
//! parent sees on the dashboard; pressing it again takes the request back. The right
//! button, or a minute and a half without a press, goes back to the room. Dropping a disc
//! on starts that game as usual.
//!
//! Built like the console: a warm white deck where the covers stand, the case's black
//! base beneath with the game's name and a line about it. The covers are the only colour,
//! as the game art on the discs is everywhere else.

use crate::console::Player;
use crate::gfx::{Painter, Rgba, palette as pal, texture_from};
use crate::library::{Library, Rgba8, SERIES};
use sdl3_sys::everything::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

/// Back to the room after this long without a press.
const IDLE_CLOSE_SECS: f32 = 90.0;
/// Covers are decoded no bigger than this (pixels).
const COVER_MAX: u32 = 420;
/// How long "Asked!" and friends stay up.
const TOAST_SECS: f32 = 2.8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nav {
    Left,
    Right,
    Up,
    Down,
    Ask,
    Back,
}

/// One game on the shelf.
#[derive(Clone, Debug)]
pub struct Item {
    pub file: String,
    pub title: String,
    /// "Game Boy · 1998 · 1-2 players"
    pub info: String,
    pub blurb: String,
    /// the label colour of a disc she has for it
    pub disc: Option<Rgba>,
}

struct Row {
    name: &'static str,
    items: Vec<Item>,
}

struct Tex {
    tex: *mut SDL_Texture,
    aspect: f32,
}

/// Box covers as textures, decoded on a background thread and uploaded a few per frame.
struct Covers {
    map: HashMap<String, Option<Tex>>,
    incoming: Option<mpsc::Receiver<(String, Option<Rgba8>)>>,
    /// library.toml's modification time when these were loaded (a change reloads them)
    stamp: Option<std::time::SystemTime>,
}

impl Covers {
    fn clear(&mut self) {
        for t in self.map.values().flatten() {
            unsafe { SDL_DestroyTexture(t.tex) };
        }
        self.map.clear();
        self.incoming = None;
    }

    /// Start decoding the covers not loaded yet, nearest to `first` first.
    fn load(&mut self, wanted: Vec<(String, Option<PathBuf>)>) {
        let todo: Vec<(String, Option<PathBuf>)> = wanted.into_iter().filter(|(f, _)| !self.map.contains_key(f)).collect();
        if todo.is_empty() {
            return;
        }
        for (f, _) in &todo {
            self.map.insert(f.clone(), None);
        }
        let (tx, rx) = mpsc::channel();
        self.incoming = Some(rx);
        std::thread::spawn(move || {
            for (file, path) in todo {
                let img = path.and_then(|p| match crate::library::load_png(&p, COVER_MAX, COVER_MAX) {
                    Ok(i) => Some(i),
                    Err(e) => {
                        log::warn!("cover {}: {e:#}", p.display());
                        None
                    }
                });
                if tx.send((file, img)).is_err() {
                    return;
                }
            }
        });
    }

    /// Upload what the decoder has finished (a few per frame, so scrolling stays smooth).
    fn pump(&mut self, r: *mut SDL_Renderer) {
        let Some(rx) = &self.incoming else { return };
        for _ in 0..6 {
            match rx.try_recv() {
                Ok((file, Some(img))) => {
                    let tex = texture_from(r, &img);
                    if !tex.is_null() {
                        self.map.insert(file, Some(Tex { tex, aspect: img.w as f32 / img.h as f32 }));
                    }
                }
                Ok((_, None)) => {}
                Err(_) => break,
            }
        }
    }

    /// Wait until every cover is decoded and uploaded (for screenshots).
    fn finish(&mut self, r: *mut SDL_Renderer) {
        while let Some(rx) = &self.incoming {
            match rx.recv() {
                Ok((file, Some(img))) => {
                    let tex = texture_from(r, &img);
                    if !tex.is_null() {
                        self.map.insert(file, Some(Tex { tex, aspect: img.w as f32 / img.h as f32 }));
                    }
                }
                Ok((_, None)) => {}
                Err(_) => self.incoming = None,
            }
        }
    }

    fn get(&self, file: &str) -> Option<&Tex> {
        self.map.get(file).and_then(|t| t.as_ref())
    }
}

impl Drop for Covers {
    fn drop(&mut self) {
        self.clear();
    }
}

pub struct Shelf {
    pub open: bool,
    rows: Vec<Row>,
    row: usize,
    /// the selected game on each shelf
    cols: Vec<usize>,
    /// the file last looked at, to come back to it next time
    last_file: Option<String>,
    /// smoothed column, for gliding along the shelf
    glide: f32,
    row_changed: f32,
    opened: f32,
    last_input: f32,
    last_draw: f32,
    toast: Option<(String, bool, f32)>,
    covers: Covers,
}

impl Shelf {
    pub fn new() -> Shelf {
        Shelf {
            open: false,
            rows: Vec::new(),
            row: 0,
            cols: Vec::new(),
            last_file: None,
            glide: 0.0,
            row_changed: -10.0,
            opened: 0.0,
            last_input: 0.0,
            last_draw: 0.0,
            toast: None,
            covers: Covers { map: HashMap::new(), incoming: None, stamp: None },
        }
    }

    /// Open the shelf on `games` (files in data/games). `discs` are (game file, label
    /// colour) for the discs she has.
    pub fn show(&mut self, games: &[String], data_dir: &Path, discs: &[(String, Rgba)], t: f32) {
        let lib = Library::load(data_dir);
        let stamp = std::fs::metadata(Library::path(data_dir)).and_then(|m| m.modified()).ok();
        if stamp != self.covers.stamp {
            self.covers.clear();
            self.covers.stamp = stamp;
        }
        self.rows = build_rows(games, &lib, discs);
        self.cols = vec![0; self.rows.len()];
        self.row = 0;
        // back where she was last time
        if let Some(f) = &self.last_file {
            for (r, row) in self.rows.iter().enumerate() {
                if let Some(c) = row.items.iter().position(|i| &i.file == f) {
                    self.row = r;
                    self.cols[r] = c;
                }
            }
        }
        self.glide = self.cols.get(self.row).copied().unwrap_or(0) as f32;
        // covers of this shelf first, then the rest
        let mut order: Vec<(String, Option<PathBuf>)> = Vec::new();
        let mut rows: Vec<usize> = (0..self.rows.len()).collect();
        rows.sort_by_key(|&r| (r as i64 - self.row as i64).abs());
        for r in rows {
            for i in &self.rows[r].items {
                order.push((i.file.clone(), lib.cover_path(data_dir, &i.file)));
            }
        }
        self.covers.load(order);
        self.open = true;
        self.opened = t;
        self.last_input = t;
        self.row_changed = -10.0;
        self.toast = None;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.toast = None;
    }

    /// Screenshots: load every cover now.
    pub fn wait_for_covers(&mut self, r: *mut SDL_Renderer) {
        self.covers.finish(r);
    }

    /// The game under the cursor.
    pub fn current(&self) -> Option<&Item> {
        self.rows.get(self.row).and_then(|r| r.items.get(self.cols[self.row]))
    }

    /// Back to the room if she's wandered off.
    pub fn idle_check(&mut self, t: f32) {
        if self.open && t - self.last_input > IDLE_CLOSE_SECS {
            self.close();
        }
    }

    /// A press. Returns the game to ask for (or un-ask) when she presses the ask button.
    pub fn input(&mut self, nav: Nav, t: f32) -> Option<String> {
        if !self.open {
            return None;
        }
        self.last_input = t;
        if self.rows.is_empty() {
            if nav == Nav::Back || nav == Nav::Ask {
                self.close();
            }
            return None;
        }
        let n = self.rows[self.row].items.len();
        match nav {
            Nav::Left => self.cols[self.row] = self.cols[self.row].saturating_sub(1),
            Nav::Right => self.cols[self.row] = (self.cols[self.row] + 1).min(n - 1),
            Nav::Up | Nav::Down => {
                let to = if nav == Nav::Up { self.row.checked_sub(1) } else { Some(self.row + 1).filter(|r| *r < self.rows.len()) };
                if let Some(r) = to {
                    self.row = r;
                    self.glide = self.cols[r] as f32;
                    self.row_changed = t;
                }
            }
            Nav::Back => {
                self.close();
                return None;
            }
            Nav::Ask => {
                let item = self.current()?.clone();
                if item.disc.is_some() {
                    self.say("You have this disc! Put it on to play.".into(), false, t);
                    return None;
                }
                return Some(item.file);
            }
        }
        self.last_file = self.current().map(|i| i.file.clone());
        None
    }

    /// How asking went: Ok(true) asked, Ok(false) taken back, Err(why not).
    pub fn asked(&mut self, result: Result<bool, String>, t: f32) {
        match result {
            Ok(true) => self.say("Asked! A grown-up will see it.".into(), true, t),
            Ok(false) => self.say("Okay, not asking for this one.".into(), false, t),
            Err(_) => self.say("That's lots of asks! Wait for a grown-up.".into(), false, t),
        }
    }

    fn say(&mut self, msg: String, happy: bool, t: f32) {
        self.toast = Some((msg, happy, t));
    }

    /// Draw the whole screen. `requested(file)`: she has asked for it.
    pub fn draw(&mut self, p: &mut Painter, t: f32, player: Option<&Player>, requested: &dyn Fn(&str) -> bool) {
        let dt = (t - self.last_draw).clamp(0.0, 0.1);
        self.last_draw = t;
        self.covers.pump(p.renderer());
        let u = p.u();
        let ox = (p.w - 1280.0 * u) / 2.0;
        let sx = |v: f32| ox + v * u;
        let e = ease_out((t - self.opened) / 0.35);

        // the deck: warm white, a little shade at the top
        p.vgrad(0.0, 0.0, p.w, 500.0 * u, pal::WALL_SHADE, pal::WALL);

        // header: her animal and "Mia's games"
        let name = player.map(|pl| format!("{}'s games", pl.name)).unwrap_or_else(|| "All the games".into());
        if let Some(pl) = player {
            p.circle(sx(84.0), 62.0 * u, 34.0 * u, pal::INK);
            p.circle(sx(84.0), 62.0 * u, 31.5 * u, pal::CREAM);
            crate::screens::face(p, pl.animal, crate::screens::FacePos { cx: sx(84.0), cy: 66.0 * u, s: 21.0 * u }, t, false, false, 0.0);
        }
        text_left(p, &name, sx(134.0), 62.0 * u, 34.0 * u, pal::INK);

        if self.rows.is_empty() {
            p.text("No games on the console yet.", p.w / 2.0, 300.0 * u, 34.0 * u, pal::GREY);
            base(p, u);
            hint_row(p, u, sx, false, false);
            return;
        }

        // the shelves, as tabs across the top: this one dark, the others quiet
        self.tabs(p, u, sx);

        // covers along the shelf, the selected one centred, bigger and lifted
        let target = self.cols[self.row] as f32;
        self.glide += (target - self.glide) * (1.0 - (-dt * 14.0).exp());
        if (target - self.glide).abs() < 0.002 {
            self.glide = target;
        }
        let fade_in = ease_out((t - self.row_changed) / 0.25).min(e);
        let plank_y = 474.0 * u;
        p.rect(0.0, plank_y, p.w, 12.0 * u, pal::PLINTH);
        p.rect(0.0, plank_y + 12.0 * u, p.w, 5.0 * u, pal::PLINTH_SIDE);
        p.glow(p.w / 2.0, plank_y + 4.0 * u, 520.0 * u, 26.0 * u, pal::INK.alpha(0.06));

        let items = &self.rows[self.row].items;
        let base_h = 206.0 * u;
        let gap = 30.0 * u;
        // sizes first: each cover gets the same area whatever its shape
        let sizes: Vec<(f32, f32, f32)> = items
            .iter()
            .enumerate()
            .map(|(i, _)| {
                // every cover is the same square (the one under the cursor a bit bigger)
                let d = (i as f32 - self.glide).abs();
                let grow = 1.0 + 0.30 * (1.0 - d).max(0.0);
                let side = base_h * 0.9;
                (side * grow, side * grow, grow)
            })
            .collect();
        // x of each cover's centre, with the glide position at the middle of the screen
        let mut xs = vec![0.0f32; items.len()];
        for i in 1..items.len() {
            xs[i] = xs[i - 1] + sizes[i - 1].0 / 2.0 + gap + sizes[i].0 / 2.0;
        }
        let g0 = self.glide.floor().clamp(0.0, (items.len() - 1) as f32) as usize;
        let g1 = (g0 + 1).min(items.len() - 1);
        let f = self.glide - g0 as f32;
        let anchor = xs[g0] + (xs[g1] - xs[g0]) * f;
        let shift = p.w / 2.0 - anchor;
        let sel = self.cols[self.row];
        for (i, it) in items.iter().enumerate() {
            let (w, h, grow) = sizes[i];
            let cx = xs[i] + shift;
            if cx + w < -50.0 || cx - w > p.w + 50.0 {
                continue;
            }
            let lift = (grow - 1.0) / 0.30 * 14.0 * u;
            let y = plank_y - h - 8.0 * u - lift;
            let far = ((i as f32 - self.glide).abs() - 2.5).max(0.0);
            let a = (1.0 - far * 0.18).clamp(0.35, 1.0) * fade_in;
            self.cover_card(p, u, it, cx - w / 2.0, y, w, h, i == sel, a, requested(&it.file), t);
        }

        // little arrows: there's more along the shelf, and shelves above and below
        let k = 0.45 + 0.35 * breathe(t, 1.6);
        if sel > 0 {
            chevron(p, sx(36.0), 330.0 * u, 16.0 * u, -1.0, pal::INK.alpha(k));
        }
        if sel + 1 < items.len() {
            chevron(p, sx(1244.0), 330.0 * u, 16.0 * u, 1.0, pal::INK.alpha(k));
        }

        // the base: what this game is
        base(p, u);
        if let Some(it) = self.current().cloned() {
            let cx = p.w / 2.0;
            let title_size = if p.text_width(&it.title, 40.0 * u) > 1100.0 * u { 32.0 * u } else { 40.0 * u };
            p.text(&it.title, cx, 546.0 * u, title_size, pal::WHITE);
            p.text(&it.info, cx, 585.0 * u, 21.0 * u, pal::GREY_LIGHT);
            if !it.blurb.is_empty() {
                p.text_wrapped(&it.blurb, cx, 638.0 * u, 25.0 * u, 940.0 * u, 33.0 * u, 2, pal::CREAM.mix(pal::GREY_LIGHT, 0.3));
            }
            hint_row(p, u, sx, it.disc.is_some(), requested(&it.file));
        }

        // "Asked!"
        if let Some((msg, happy, at)) = &self.toast {
            let age = t - at;
            if age > TOAST_SECS {
                self.toast = None;
            } else {
                let a = ease_out(age / 0.2) * (1.0 - ((age - (TOAST_SECS - 0.4)) / 0.4).clamp(0.0, 1.0));
                let size = 28.0 * u;
                let tw = p.text_width(msg, size);
                let (w, h) = (tw + if *happy { 110.0 } else { 60.0 } * u, 64.0 * u);
                let (x, y) = (p.w / 2.0 - w / 2.0, 124.0 * u - h / 2.0 - (1.0 - a) * 10.0 * u);
                p.glow(p.w / 2.0, y + h * 0.6, w * 0.7, h, pal::INK.alpha(0.18 * a));
                p.rounded(x, y, w, h, h / 2.0, pal::INK.alpha(a));
                p.rounded(x + 3.0 * u, y + 3.0 * u, w - 6.0 * u, h - 6.0 * u, h / 2.0 - 3.0 * u, pal::CREAM.alpha(a));
                let mut tx = p.w / 2.0;
                if *happy {
                    heart(p, x + 46.0 * u, y + h / 2.0 + 1.0 * u, 13.0 * u, pal::TIME_LOW.alpha(a));
                    tx += 26.0 * u;
                }
                p.text(msg, tx, y + h / 2.0, size, pal::INK.alpha(a));
            }
        }
        if e < 1.0 {
            p.fill(pal::WALL.alpha(1.0 - e));
        }
    }

    fn tabs(&self, p: &mut Painter, u: f32, sx: impl Fn(f32) -> f32) {
        let size = 20.0 * u;
        let pad = 18.0 * u;
        let widths: Vec<f32> = self.rows.iter().map(|r| p.text_width(r.name, size) + 2.0 * pad).collect();
        let gap = 8.0 * u;
        let mut xs = vec![0.0f32; widths.len()];
        for i in 1..widths.len() {
            xs[i] = xs[i - 1] + widths[i - 1] + gap;
        }
        let total = xs.last().copied().unwrap_or(0.0) + widths.last().copied().unwrap_or(0.0);
        // keep the current tab in view, centred when the strip is wider than the screen
        let avail = 1180.0 * u;
        let shift = if total <= avail {
            sx(640.0) - total / 2.0
        } else {
            let want = sx(640.0) - (xs[self.row] + widths[self.row] / 2.0);
            want.clamp(sx(1230.0) - total, sx(50.0))
        };
        let y = 124.0 * u;
        let h = 38.0 * u;
        // the strip fades out at the sides rather than running off the screen
        let (l, r_edge) = (sx(28.0).max(0.0), sx(1252.0).min(p.w));
        p.clip(Some((l, y - h, r_edge - l, 2.0 * h)));
        for (i, r) in self.rows.iter().enumerate() {
            let x = xs[i] + shift;
            if x + widths[i] < 0.0 || x > p.w {
                continue;
            }
            if i == self.row {
                p.rounded(x, y - h / 2.0, widths[i], h, h / 2.0, pal::INK);
                p.text(r.name, x + widths[i] / 2.0, y, size, pal::WHITE);
            } else {
                p.text(r.name, x + widths[i] / 2.0, y, size, pal::GREY);
            }
        }
        let fade = 70.0 * u;
        let bg = pal::WALL_SHADE.mix(pal::WALL, 124.0 / 500.0);
        if xs[0] + shift < l {
            hgrad(p, l, y - h * 0.6, fade, h * 1.2, bg, bg.alpha(0.0));
        }
        if total + shift > r_edge {
            hgrad(p, r_edge - fade, y - h * 0.6, fade, h * 1.2, bg.alpha(0.0), bg);
        }
        p.clip(None);
    }

    #[allow(clippy::too_many_arguments)]
    fn cover_card(&self, p: &mut Painter, u: f32, it: &Item, x: f32, y: f32, w: f32, h: f32, selected: bool, a: f32, asked: bool, t: f32) {
        let m = 6.0 * u; // the white card's margin round the art
        let rad = 10.0 * u;
        // shadow on the plank, then the card
        p.glow(x + w / 2.0, y + h + 6.0 * u, w * 0.62, 16.0 * u, pal::INK.alpha(if selected { 0.30 } else { 0.16 } * a));
        if selected {
            p.rounded(x - m - 4.0 * u, y - m - 4.0 * u, w + 2.0 * m + 8.0 * u, h + 2.0 * m + 8.0 * u, rad + 4.0 * u, pal::INK.alpha(a));
        } else {
            p.rounded(x - m - 1.5 * u, y - m - 1.5 * u, w + 2.0 * m + 3.0 * u, h + 2.0 * m + 3.0 * u, rad + 1.5 * u, pal::PLINTH_SIDE.alpha(a));
        }
        p.rounded(x - m, y - m, w + 2.0 * m, h + 2.0 * m, rad, pal::SHELL_LIGHTER.alpha(a));
        match self.covers.get(&it.file) {
            Some(c) => {
                // covers are square; one that isn't (made before) is fitted, not stretched
                let (iw, ih) = if c.aspect >= 1.0 { (w, w / c.aspect) } else { (h * c.aspect, h) };
                if iw < w - 0.5 || ih < h - 0.5 {
                    p.rect(x, y, w, h, pal::CHARCOAL.alpha(a));
                }
                p.image(c.tex, x + (w - iw) / 2.0, y + (h - ih) / 2.0, iw, ih, a);
            }
            None => {
                // no box art: a plain dark card with the name on it
                p.rect(x, y, w, h, pal::CHARCOAL.alpha(a));
                p.text_wrapped(&it.title, x + w / 2.0, y + h / 2.0, (w * 0.13).min(24.0 * u), w * 0.84, (w * 0.13).min(24.0 * u) * 1.2, 4, pal::WHITE.alpha(a));
            }
        }
        // her disc for it: a little record tucked behind the top-left corner
        if let Some(label) = it.disc {
            let (cx, cy, r) = (x + 4.0 * u, y + 4.0 * u, 22.0 * u);
            p.circle(cx, cy, r + 2.0 * u, pal::SHELL_LIGHTER.alpha(a));
            p.circle(cx, cy, r, pal::VINYL.alpha(a));
            p.ring(cx, cy, r * 0.6, r * 0.66, pal::VINYL_GROOVE.alpha(a));
            p.circle(cx, cy, r * 0.38, label.alpha(a));
            p.circle(cx, cy, r * 0.08, pal::PLINTH.alpha(a));
        }
        // asked for: a heart sticker on the top-right corner
        if asked {
            let pop = 1.0 + 0.06 * breathe(t, 1.4) * if selected { 1.0 } else { 0.0 };
            let (cx, cy, r) = (x + w - 2.0 * u, y + 2.0 * u, 21.0 * u * pop);
            p.circle(cx, cy + 2.0 * u, r + 1.0 * u, pal::INK.alpha(0.15 * a));
            p.circle(cx, cy, r, pal::INK.alpha(a));
            p.circle(cx, cy, r - 2.5 * u, pal::CREAM.alpha(a));
            heart(p, cx, cy + 1.0 * u, r * 0.55, pal::TIME_LOW.alpha(a));
        }
    }
}

/// The game's shelves, in SERIES order, each sorted oldest first.
fn build_rows(games: &[String], lib: &Library, discs: &[(String, Rgba)]) -> Vec<Row> {
    let mut rows: Vec<Row> = SERIES.iter().map(|s| Row { name: s, items: Vec::new() }).collect();
    let mut years: HashMap<String, u16> = HashMap::new();
    for g in games {
        let m = lib.meta(g);
        let mut info = vec![crate::games::system_name(g).to_string()];
        if let Some(y) = m.year {
            info.push(y.to_string());
            years.insert(g.clone(), y);
        }
        match m.players {
            Some(n) if n >= 2 => info.push(format!("1-{n} players")),
            _ => {}
        }
        let item = Item {
            file: g.clone(),
            title: m.display_title(),
            info: info.join("  ·  "),
            blurb: m.blurb.clone(),
            disc: discs.iter().find(|(f, _)| f.eq_ignore_ascii_case(g)).map(|(_, c)| *c),
        };
        let shelf = m.shelf();
        if let Some(r) = rows.iter_mut().find(|r| r.name == shelf) {
            r.items.push(item);
        }
    }
    for r in &mut rows {
        r.items.sort_by(|a, b| {
            let (ya, yb) = (years.get(&a.file).copied().unwrap_or(9999), years.get(&b.file).copied().unwrap_or(9999));
            ya.cmp(&yb).then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
        });
    }
    rows.retain(|r| !r.items.is_empty());
    rows
}

/// The case's black base across the bottom, with its parting-line groove.
fn base(p: &mut Painter, u: f32) {
    let top = 500.0 * u;
    p.rect(0.0, top, p.w, p.h - top, pal::SHELL_DARK);
    p.rect(0.0, top, p.w, 3.0 * u, pal::CHARCOAL);
}

/// The two button hints along the bottom of the base.
fn hint_row(p: &mut Painter, u: f32, sx: impl Fn(f32) -> f32, has_disc: bool, asked: bool) {
    let y = 694.0 * u;
    let size = 20.0 * u;
    let ask = if has_disc {
        None
    } else if asked {
        Some("Don't ask for it")
    } else {
        Some("I'd like this one!")
    };
    if let Some(label) = ask {
        pad_glyph(p, sx(70.0), y, 13.0 * u, Button::South, pal::WHITE, pal::SHELL_DARK);
        text_left(p, label, sx(94.0), y, size, pal::WHITE);
    } else {
        p.circle(sx(70.0), y, 11.0 * u, pal::VINYL_GROOVE);
        p.circle(sx(70.0), y, 4.0 * u, pal::WARM_LIGHT);
        text_left(p, "You have this disc", sx(94.0), y, size, pal::WHITE);
    }
    let back = "Back";
    let bw = p.text_width(back, size);
    pad_glyph(p, sx(1210.0) - bw - 24.0 * u, y, 13.0 * u, Button::East, pal::GREY_LIGHT, pal::SHELL_DARK);
    text_left(p, back, sx(1210.0) - bw, y, size, pal::GREY_LIGHT);
}

/// On the room's Ready screen: a quiet hint that a button opens the shelf. Fades in after
/// she's been on the Ready screen a little while.
pub fn ready_hint(p: &mut Painter, phase_secs: f32, t: f32) {
    let a = ((phase_secs - 2.5) / 0.8).clamp(0.0, 1.0) * (0.85 + 0.15 * breathe(t, 3.0));
    if a <= 0.0 {
        return;
    }
    let u = p.u();
    let msg = "Press a button to see all the games";
    let size = 21.0 * u;
    let tw = p.text_width(msg, size);
    let (w, h) = (tw + 76.0 * u, 46.0 * u);
    let (x, y) = (p.w / 2.0 - w / 2.0, 664.0 * u);
    p.rounded(x, y + 3.0 * u, w, h, h / 2.0, pal::INK.alpha(0.10 * a));
    p.rounded(x, y, w, h, h / 2.0, pal::INK.alpha(a));
    pad_glyph(p, x + 30.0 * u, y + h / 2.0, 12.0 * u, Button::South, pal::WHITE.alpha(a), pal::INK);
    p.text(msg, x + 52.0 * u + tw / 2.0, y + h / 2.0, size, pal::WHITE.alpha(a));
}

#[derive(Clone, Copy, PartialEq)]
enum Button {
    South,
    East,
}

/// A controller's four face buttons as a diamond of dots, with the one to press filled.
/// Works for any pad, whatever its buttons are called.
fn pad_glyph(p: &mut Painter, cx: f32, cy: f32, r: f32, which: Button, ink: Rgba, bg: Rgba) {
    let d = r * 0.62;
    let dot = r * 0.36;
    for (i, (dx, dy)) in [(0.0, -d), (d, 0.0), (0.0, d), (-d, 0.0)].into_iter().enumerate() {
        let on = (i == 2 && which == Button::South) || (i == 1 && which == Button::East);
        p.circle(cx + dx, cy + dy, dot, ink);
        if !on {
            p.circle(cx + dx, cy + dy, dot * 0.55, bg);
        }
    }
}

/// A rectangle shading from `left` to `right`.
fn hgrad(p: &mut Painter, x: f32, y: f32, w: f32, h: f32, left: Rgba, right: Rgba) {
    let steps = 12;
    for i in 0..steps {
        let k = (i as f32 + 0.5) / steps as f32;
        p.rect(x + w * i as f32 / steps as f32, y, w / steps as f32 + 0.5, h, left.mix(right, k));
    }
}

fn heart(p: &mut Painter, cx: f32, cy: f32, s: f32, c: Rgba) {
    p.circle(cx - s * 0.5, cy - s * 0.25, s * 0.55, c);
    p.circle(cx + s * 0.5, cy - s * 0.25, s * 0.55, c);
    p.tri((cx - s * 1.02, cy - s * 0.08), (cx + s * 1.02, cy - s * 0.08), (cx, cy + s * 0.95), c);
}

fn chevron(p: &mut Painter, cx: f32, cy: f32, s: f32, dir: f32, c: Rgba) {
    p.line(cx - dir * s * 0.4, cy - s, cx + dir * s * 0.4, cy, s * 0.28, c);
    p.line(cx + dir * s * 0.4, cy, cx - dir * s * 0.4, cy + s, s * 0.28, c);
}

fn text_left(p: &mut Painter, s: &str, x: f32, cy: f32, size: f32, c: Rgba) {
    let w = p.text_width(s, size);
    p.text(s, x + w / 2.0, cy, size, c);
}

fn ease_out(x: f32) -> f32 {
    1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3)
}

fn breathe(t: f32, period: f32) -> f32 {
    0.5 - 0.5 * (t / period * std::f32::consts::TAU).cos()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::GameMeta;

    #[test]
    fn rows_follow_the_series_and_years() {
        let mut lib = Library::default();
        for (f, s, y) in [("b.gb", "Mario", 1992), ("a.nes", "Mario", 1985), ("z.gba", "Zelda", 2004), ("odd.md", "Nope", 1991)] {
            *lib.entry(f) = GameMeta { file: f.into(), series: s.into(), year: Some(y), ..Default::default() };
        }
        let games: Vec<String> = ["a.nes", "b.gb", "z.gba", "odd.md", "bare.sfc"].iter().map(|s| s.to_string()).collect();
        let rows = build_rows(&games, &lib, &[("z.gba".into(), Rgba(1.0, 0.0, 0.0, 1.0))]);
        let names: Vec<&str> = rows.iter().map(|r| r.name).collect();
        assert_eq!(names, ["Mario", "Zelda", "More games"]);
        assert_eq!(rows[0].items.iter().map(|i| i.file.as_str()).collect::<Vec<_>>(), ["a.nes", "b.gb"], "oldest first");
        assert!(rows[1].items[0].disc.is_some());
        assert_eq!(rows[2].items.len(), 2, "unknown series and no entry go on the last shelf");
        assert_eq!(rows[0].items[0].info, "NES  ·  1985");
    }

    #[test]
    fn navigation_and_asking() {
        let mut s = Shelf::new();
        let mut lib = Library::default();
        for (f, ser) in [("a.nes", "Mario"), ("b.nes", "Mario"), ("c.gb", "Kirby")] {
            *lib.entry(f) = GameMeta { file: f.into(), series: ser.into(), ..Default::default() };
        }
        s.rows = build_rows(&["a.nes".into(), "b.nes".into(), "c.gb".into()], &lib, &[("c.gb".into(), Rgba(0.0, 0.0, 0.0, 1.0))]);
        s.cols = vec![0; s.rows.len()];
        s.open = true;
        s.input(Nav::Left, 0.0);
        assert_eq!(s.current().unwrap().file, "a.nes");
        s.input(Nav::Right, 0.0);
        s.input(Nav::Right, 0.0);
        assert_eq!(s.current().unwrap().file, "b.nes", "stops at the end");
        assert_eq!(s.input(Nav::Ask, 0.0).as_deref(), Some("b.nes"));
        s.input(Nav::Down, 0.0);
        assert_eq!(s.current().unwrap().file, "c.gb");
        assert_eq!(s.input(Nav::Ask, 0.0), None, "she has a disc for it: nothing to ask");
        assert!(s.toast.is_some());
        s.input(Nav::Up, 0.0);
        assert_eq!(s.current().unwrap().file, "b.nes", "each shelf remembers its place");
        s.idle_check(IDLE_CLOSE_SECS + 1.0);
        assert!(!s.open);
    }
}
