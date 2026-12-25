//! What the console knows about each game: a friendly title, which series it belongs to,
//! a short line about it for a child, the year, how many can play, and its box art.
//!
//! Kept in `data/library.toml` (one `[[game]]` per file in data/games) with the covers in
//! `data/covers/`. `discd library` fills in the facts and covers from the libretro
//! database (metadata.rs); the title, series and blurb are written by hand and never
//! overwritten. A game with no entry still shows, under its file name with a plain cover.
//!
//! Also here: the games a child has asked for from the console's game shelf
//! (`data/requests.toml`), which the parent sees on the dashboard.

use anyhow::Result;
use log::warn;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The shelves on the console's game browser, in order. A game whose series isn't one of
/// these goes on the last shelf.
pub const SERIES: &[&str] = &[
    "Mario",
    "Pokémon",
    "Zelda",
    "Kirby",
    "Donkey Kong",
    "Yoshi & Wario",
    "Sonic, Crash & Spyro",
    "Adventures",
    "Disney & friends",
    "Farms & pets",
    "Puzzles & parties",
    "Racing & sports",
    "More games",
];

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct GameMeta {
    /// the file in data/games this is about
    pub file: String,
    /// the name to show, e.g. "The Legend of Zelda: Ocarina of Time" (hand-written)
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// one of SERIES (hand-written)
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub series: String,
    /// one or two short sentences for a child (hand-written)
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub blurb: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<u16>,
    /// how many can play at once on one console
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub players: Option<u8>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub genre: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub developer: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub publisher: String,
    /// the box art, a PNG in data/covers
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub cover: String,
    /// the database entry this was matched to (No-Intro or Redump name)
    #[serde(default, rename = "match", skip_serializing_if = "String::is_empty")]
    pub matched: String,
}

impl GameMeta {
    /// The name to show: the hand-written title, or the file name without its extension.
    pub fn display_title(&self) -> String {
        if self.title.trim().is_empty() { stem(&self.file) } else { self.title.clone() }
    }

    /// The shelf it goes on (always one of SERIES).
    pub fn shelf(&self) -> &'static str {
        SERIES.iter().copied().find(|s| *s == self.series).unwrap_or(SERIES[SERIES.len() - 1])
    }
}

/// A file name without its extension.
pub fn stem(file: &str) -> String {
    Path::new(file).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| file.to_string())
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Library {
    #[serde(default, rename = "game")]
    pub games: Vec<GameMeta>,
}

impl Library {
    pub fn path(data_dir: &Path) -> PathBuf {
        data_dir.join("library.toml")
    }

    pub fn covers_dir(data_dir: &Path) -> PathBuf {
        data_dir.join("covers")
    }

    /// The library, or an empty one if the file is missing or can't be read.
    pub fn load(data_dir: &Path) -> Library {
        let path = Library::path(data_dir);
        match std::fs::read_to_string(&path) {
            Ok(s) => toml::from_str(&s).unwrap_or_else(|e| {
                warn!("{} can't be read ({e}); showing games without their details", path.display());
                Library::default()
            }),
            Err(_) => Library::default(),
        }
    }

    /// Write it (sorted by file name), safely: temp file, fsync, rename.
    pub fn save(&mut self, data_dir: &Path) -> Result<()> {
        self.games.sort_by_key(|g| g.file.to_lowercase());
        let text = format!(
            "# What the console knows about each game. title, series and blurb are written by hand;\n\
             # `discd library` fills in the rest and the covers (data/covers) and keeps what's here.\n\n{}",
            toml::to_string(self)?
        );
        crate::console::write_durable(&Library::path(data_dir), text.as_bytes())
    }

    pub fn get(&self, file: &str) -> Option<&GameMeta> {
        self.games.iter().find(|g| g.file.eq_ignore_ascii_case(file))
    }

    /// The entry for `file`, added if it isn't there yet.
    pub fn entry(&mut self, file: &str) -> &mut GameMeta {
        let i = match self.games.iter().position(|g| g.file.eq_ignore_ascii_case(file)) {
            Some(i) => i,
            None => {
                self.games.push(GameMeta { file: file.to_string(), ..Default::default() });
                self.games.len() - 1
            }
        };
        &mut self.games[i]
    }

    /// The details for a game, or a bare entry with just its file name.
    pub fn meta(&self, file: &str) -> GameMeta {
        self.get(file).cloned().unwrap_or_else(|| GameMeta { file: file.to_string(), ..Default::default() })
    }

    /// The cover's path, if there is one on disk.
    pub fn cover_path(&self, data_dir: &Path, file: &str) -> Option<PathBuf> {
        let c = &self.get(file)?.cover;
        if c.is_empty() || c.contains(['/', '\\']) || c.starts_with('.') {
            return None;
        }
        let p = Library::covers_dir(data_dir).join(c);
        p.is_file().then_some(p)
    }
}

// --- covers -----------------------------------------------------------------------------

/// A decoded image: RGBA, 8 bits per channel, rows top to bottom.
#[derive(Clone, Debug)]
pub struct Rgba8 {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

/// Decode a PNG (any colour type or bit depth) to RGBA, scaled down (never up) so it's
/// at most `max_w` x `max_h`, keeping its shape. Box-filtered, so small covers stay crisp.
pub fn load_png(path: &Path, max_w: u32, max_h: u32) -> Result<Rgba8> {
    let file = std::io::BufReader::new(std::fs::File::open(path)?);
    let mut dec = png::Decoder::new(file);
    dec.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut reader = dec.read_info()?;
    let (w, h) = (reader.info().width, reader.info().height);
    anyhow::ensure!(w > 0 && h > 0 && w <= 8192 && h <= 8192, "{w}x{h} is not a sensible cover size");
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let frame = reader.next_frame(&mut buf)?;
    let raw = &buf[..frame.buffer_size()];
    let px: Vec<u8> = match frame.color_type {
        png::ColorType::Rgba => raw.to_vec(),
        png::ColorType::GrayscaleAlpha => raw.chunks_exact(2).flat_map(|c| [c[0], c[0], c[0], c[1]]).collect(),
        png::ColorType::Rgb => raw.chunks_exact(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect(),
        png::ColorType::Grayscale => raw.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => anyhow::bail!("palette PNG wasn't expanded"),
    };
    let img = Rgba8 { w, h, px };
    Ok(shrink(&img, max_w, max_h))
}

/// Scale an image down to fit `max_w` x `max_h` (box filter); unchanged if it fits.
pub fn shrink(img: &Rgba8, max_w: u32, max_h: u32) -> Rgba8 {
    let k = (max_w as f64 / img.w as f64).min(max_h as f64 / img.h as f64);
    if k >= 1.0 {
        return img.clone();
    }
    let (nw, nh) = (((img.w as f64 * k).round() as u32).max(1), ((img.h as f64 * k).round() as u32).max(1));
    let mut out = vec![0u8; (nw * nh * 4) as usize];
    for y in 0..nh {
        let (y0, y1) = ((y * img.h / nh), ((y + 1) * img.h / nh).max(y * img.h / nh + 1));
        for x in 0..nw {
            let (x0, x1) = ((x * img.w / nw), ((x + 1) * img.w / nw).max(x * img.w / nw + 1));
            let mut acc = [0u64; 4];
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let i = ((sy * img.w + sx) * 4) as usize;
                    let a = img.px[i + 3] as u64;
                    // premultiplied, so transparent edges don't go dark
                    acc[0] += img.px[i] as u64 * a;
                    acc[1] += img.px[i + 1] as u64 * a;
                    acc[2] += img.px[i + 2] as u64 * a;
                    acc[3] += a;
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u64;
            let o = ((y * nw + x) * 4) as usize;
            if acc[3] > 0 {
                for c in 0..3 {
                    out[o + c] = (acc[c] / acc[3]) as u8;
                }
            }
            out[o + 3] = (acc[3] / n) as u8;
        }
    }
    Rgba8 { w: nw, h: nh, px: out }
}

/// Resample to exactly `nw` x `nh`: box filter going down, bilinear going up.
pub fn resample(img: &Rgba8, nw: u32, nh: u32) -> Rgba8 {
    let (nw, nh) = (nw.max(1), nh.max(1));
    if nw <= img.w && nh <= img.h {
        // area average (premultiplied), like shrink but to an exact size
        let mut out = vec![0u8; (nw * nh * 4) as usize];
        for y in 0..nh {
            let (y0, y1) = (y * img.h / nh, ((y + 1) * img.h / nh).max(y * img.h / nh + 1));
            for x in 0..nw {
                let (x0, x1) = (x * img.w / nw, ((x + 1) * img.w / nw).max(x * img.w / nw + 1));
                let mut acc = [0u64; 4];
                for sy in y0..y1 {
                    for sx in x0..x1 {
                        let i = ((sy * img.w + sx) * 4) as usize;
                        let a = img.px[i + 3] as u64;
                        for c in 0..3 {
                            acc[c] += img.px[i + c] as u64 * a;
                        }
                        acc[3] += a;
                    }
                }
                let n = ((y1 - y0) * (x1 - x0)) as u64;
                let o = ((y * nw + x) * 4) as usize;
                if acc[3] > 0 {
                    for c in 0..3 {
                        out[o + c] = (acc[c] / acc[3]) as u8;
                    }
                }
                out[o + 3] = (acc[3] / n) as u8;
            }
        }
        return Rgba8 { w: nw, h: nh, px: out };
    }
    let mut out = vec![0u8; (nw * nh * 4) as usize];
    let px = |x: u32, y: u32, c: usize| img.px[((y.min(img.h - 1) * img.w + x.min(img.w - 1)) * 4) as usize + c] as f32;
    for y in 0..nh {
        let fy = ((y as f32 + 0.5) * img.h as f32 / nh as f32 - 0.5).max(0.0);
        let (y0, ty) = (fy.floor() as u32, fy.fract());
        for x in 0..nw {
            let fx = ((x as f32 + 0.5) * img.w as f32 / nw as f32 - 0.5).max(0.0);
            let (x0, tx) = (fx.floor() as u32, fx.fract());
            let o = ((y * nw + x) * 4) as usize;
            for c in 0..4 {
                let top = px(x0, y0, c) * (1.0 - tx) + px(x0 + 1, y0, c) * tx;
                let bot = px(x0, y0 + 1, c) * (1.0 - tx) + px(x0 + 1, y0 + 1, c) * tx;
                out[o + c] = (top * (1.0 - ty) + bot * ty).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    Rgba8 { w: nw, h: nh, px: out }
}

/// Fit a cover into exactly `w` x `h`, so every cover is the same size. It's scaled to
/// fit, then up to `max_crop` (a fraction of the long side) is trimmed to fill more of
/// the frame; any bars left over take the colour along that edge of the picture, so the
/// box art seems to carry on rather than sit in a frame.
pub fn fit_box(img: &Rgba8, w: u32, h: u32, max_crop: f32) -> Rgba8 {
    let contain = (w as f32 / img.w as f32).min(h as f32 / img.h as f32);
    let cover = (w as f32 / img.w as f32).max(h as f32 / img.h as f32);
    let k = cover.min(contain * (1.0 + max_crop.max(0.0)));
    let (sw, sh) = (((img.w as f32 * k).round() as u32).max(1), ((img.h as f32 * k).round() as u32).max(1));
    let s = resample(img, sw, sh);
    // the average colour of a strip of the scaled picture's edge
    let avg = |x0: u32, y0: u32, x1: u32, y1: u32| -> [u8; 4] {
        let mut acc = [0u64; 4];
        let mut n = 0u64;
        for y in y0..y1.min(s.h) {
            for x in x0..x1.min(s.w) {
                let i = ((y * s.w + x) * 4) as usize;
                for c in 0..4 {
                    acc[c] += s.px[i + c] as u64;
                }
                n += 1;
            }
        }
        let n = n.max(1);
        [(acc[0] / n) as u8, (acc[1] / n) as u8, (acc[2] / n) as u8, (acc[3] / n) as u8]
    };
    let strip = 3;
    let (top, bottom) = (avg(0, 0, s.w, strip), avg(0, s.h.saturating_sub(strip), s.w, s.h));
    let (left, right) = (avg(0, 0, strip, s.h), avg(s.w.saturating_sub(strip), 0, s.w, s.h));
    // where the picture goes (negative: cropped off that side)
    let (ox, oy) = ((w as i64 - sw as i64) / 2, (h as i64 - sh as i64) / 2);
    let mut out = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let (sx, sy) = (x as i64 - ox, y as i64 - oy);
            let o = ((y * w + x) * 4) as usize;
            let c = if sx >= 0 && sy >= 0 && sx < sw as i64 && sy < sh as i64 {
                let i = ((sy as u32 * sw + sx as u32) * 4) as usize;
                [s.px[i], s.px[i + 1], s.px[i + 2], s.px[i + 3]]
            } else if sy < 0 {
                top
            } else if sy >= sh as i64 {
                bottom
            } else if sx < 0 {
                left
            } else {
                right
            };
            out[o..o + 4].copy_from_slice(&c);
        }
    }
    Rgba8 { w, h, px: out }
}

// --- requests ---------------------------------------------------------------------------

/// A game a child asked for on the console.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GameRequest {
    pub player_tag: String,
    pub player: String,
    pub game: String,
    /// local date and time, "2026-12-19 18:22"
    pub at: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Requests {
    #[serde(default, rename = "request")]
    pub list: Vec<GameRequest>,
}

/// Each child can have this many open requests at once.
pub const MAX_REQUESTS: usize = 10;

impl Requests {
    pub fn path(data_dir: &Path) -> PathBuf {
        data_dir.join("requests.toml")
    }

    pub fn load(data_dir: &Path) -> Requests {
        std::fs::read_to_string(Requests::path(data_dir)).ok().and_then(|s| toml::from_str(&s).ok()).unwrap_or_default()
    }

    pub fn save(&self, data_dir: &Path) -> Result<()> {
        crate::console::write_durable(&Requests::path(data_dir), toml::to_string(self)?.as_bytes())
    }

    pub fn has(&self, player_tag: &str, game: &str) -> bool {
        self.list.iter().any(|r| r.player_tag == player_tag && r.game.eq_ignore_ascii_case(game))
    }

    pub fn count_for(&self, player_tag: &str) -> usize {
        self.list.iter().filter(|r| r.player_tag == player_tag).count()
    }

    /// Ask for a game, or take the request back if it's already there. Ok(true) when it's
    /// now asked for. Err when this child already has MAX_REQUESTS open.
    pub fn toggle(&mut self, player_tag: &str, player: &str, game: &str) -> Result<bool, String> {
        if self.has(player_tag, game) {
            self.list.retain(|r| !(r.player_tag == player_tag && r.game.eq_ignore_ascii_case(game)));
            return Ok(false);
        }
        if self.count_for(player_tag) >= MAX_REQUESTS {
            return Err(format!("{player} has asked for {MAX_REQUESTS} games already."));
        }
        let (date, time) = crate::history::now_local();
        self.list.push(GameRequest {
            player_tag: player_tag.to_string(),
            player: player.to_string(),
            game: game.to_string(),
            at: format!("{date} {}", &time[..5]),
        });
        Ok(true)
    }

    /// Remove one child's request for a game (None: everyone's). Returns how many went.
    pub fn remove(&mut self, player_tag: Option<&str>, game: &str) -> usize {
        let before = self.list.len();
        self.list.retain(|r| !(r.game.eq_ignore_ascii_case(game) && player_tag.is_none_or(|t| r.player_tag == t)));
        before - self.list.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_round_trip_keeps_hand_written_fields() {
        let d = std::env::temp_dir().join(format!("discd-library-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let mut lib = Library::default();
        let e = lib.entry("Pokemon Red.gb");
        e.title = "Pokémon Red".into();
        e.series = "Pokémon".into();
        e.year = Some(1998);
        lib.entry("zzz.nes");
        lib.save(&d).unwrap();
        let back = Library::load(&d);
        assert_eq!(back.games.len(), 2);
        let red = back.get("pokemon red.gb").unwrap();
        assert_eq!((red.display_title().as_str(), red.shelf(), red.year), ("Pokémon Red", "Pokémon", Some(1998)));
        assert_eq!(back.meta("zzz.nes").display_title(), "zzz");
        assert_eq!(back.meta("zzz.nes").shelf(), "More games");
        assert!(back.cover_path(&d, "Pokemon Red.gb").is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn requests_toggle_and_limit() {
        let mut r = Requests::default();
        assert_eq!(r.toggle("t1", "Ada", "a.gb"), Ok(true));
        assert!(r.has("t1", "A.GB"));
        assert_eq!(r.toggle("t1", "Ada", "a.gb"), Ok(false));
        assert!(!r.has("t1", "a.gb"));
        for i in 0..MAX_REQUESTS {
            r.toggle("t1", "Ada", &format!("g{i}.gb")).unwrap();
        }
        assert!(r.toggle("t1", "Ada", "one-more.gb").is_err());
        assert_eq!(r.toggle("t2", "Bo", "g1.gb"), Ok(true), "the limit is per child");
        assert_eq!(r.remove(None, "g1.gb"), 2);
        assert_eq!(r.remove(Some("t1"), "g2.gb"), 1);
    }
}
