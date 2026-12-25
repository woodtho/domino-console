//! `discd library`: fill in each game's facts and box art from the libretro database.
//!
//! For a cartridge game the file's CRC32 finds it in the system's No-Intro list (an NES
//! file is also tried without its 16-byte iNES header); a PlayStation .chd/.cue has no
//! usable checksum, so its name is matched instead (the same fuzzy match is the fallback
//! for a cartridge the list doesn't know, e.g. a translation). The match gives the
//! game's database name; that name finds the year, genre, developer, publisher and player
//! count (`metadat/<field>/<System>.dat`, or for the PlayStation the one combined
//! `metadat/Sony - PlayStation.dat`), and the box art in libretro-thumbnails'
//! Named_Boxarts. If that exact picture isn't there, the repository's file list is
//! searched for the same game under another region. Every cover is made the same 400 x 400
//! square (library::fit_box: scaled to fit, a little trimmed, any gap filled with the
//! box's edge colour) and saved as `covers/<file stem>.png`; the originals stay in the
//! cache, so `--refresh` remakes them.
//!
//! What's written by hand (title, series, blurb) is never touched. A `match` already in
//! library.toml is trusted, so a wrong or missing match can be fixed by writing the
//! database name there. The lists are downloaded once (with curl, as the weather is) and
//! kept in `.cache/libretro/`; `--refresh` downloads them again and redoes every game's
//! facts and cover (keeping its `match`: delete that line to identify a game afresh).

use crate::library::{Library, Rgba8, fit_box};
use anyhow::{Context, Result, bail};
use log::{info, warn};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const DB: &str = "https://raw.githubusercontent.com/libretro/libretro-database/master/metadat";
const THUMBS: &str = "https://raw.githubusercontent.com/libretro-thumbnails";
const API: &str = "https://api.github.com/repos/libretro-thumbnails";
const USER_AGENT: &str = "domino-library/1.0";
/// Every cover is this size, square.
const COVER_SIZE: u32 = 400;
/// At most this much of a cover's long side is trimmed to fill the square.
const COVER_CROP: f32 = 0.12;

/// What one run did, for the command line and the dashboard.
#[derive(Debug, Default)]
pub struct Report {
    pub matched: usize,
    pub covers: usize,
    /// files with no match in the database
    pub missing: Vec<String>,
}

/// One run at a time (the dashboard may start one after an upload).
static RUNNING: Mutex<()> = Mutex::new(());

/// A system in the libretro database.
#[derive(Clone, Copy, Debug, PartialEq)]
struct System {
    /// the database's name for it, e.g. "Nintendo - Game Boy"
    name: &'static str,
    /// a console on the TV, where "players" means people on one screen (handhelds
    /// count link-cable players, which would mislead)
    home: bool,
    /// a disc system: matched by name, facts in one combined list
    disc: bool,
}

const NES: System = System { name: "Nintendo - Nintendo Entertainment System", home: true, disc: false };
const SNES: System = System { name: "Nintendo - Super Nintendo Entertainment System", home: true, disc: false };
const GB: System = System { name: "Nintendo - Game Boy", home: false, disc: false };
const GBC: System = System { name: "Nintendo - Game Boy Color", home: false, disc: false };
const GBA: System = System { name: "Nintendo - Game Boy Advance", home: false, disc: false };
const N64: System = System { name: "Nintendo - Nintendo 64", home: true, disc: false };
const MD: System = System { name: "Sega - Mega Drive - Genesis", home: true, disc: false };
const PS1: System = System { name: "Sony - PlayStation", home: true, disc: true };

/// The systems to look in for a file, best first (Game Boy games can be in either list).
fn systems_for(file: &str) -> Vec<System> {
    let ext = Path::new(file).extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "nes" | "unf" | "unif" => vec![NES],
        "sfc" | "smc" => vec![SNES],
        "gb" | "dmg" => vec![GB, GBC],
        "gbc" => vec![GBC, GB],
        "gba" => vec![GBA],
        "n64" | "z64" | "v64" => vec![N64],
        "md" | "gen" | "smd" => vec![MD],
        "cue" | "chd" | "pbp" => vec![PS1],
        _ => vec![],
    }
}

impl System {
    /// The libretro-thumbnails repository: the name with spaces as underscores.
    fn repo(&self) -> String {
        self.name.replace(' ', "_")
    }
}

// --- the clrmamepro .dat format ---------------------------------------------------------

/// One `game ( ... )` block: its fields, and the fields of each `rom ( ... )` inside.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct DatGame {
    pub fields: HashMap<String, String>,
    pub roms: Vec<HashMap<String, String>>,
}

impl DatGame {
    /// The game's name: `name`, or `comment` in the per-field lists.
    pub fn name(&self) -> Option<&str> {
        self.fields.get("name").or_else(|| self.fields.get("comment")).map(|s| s.as_str())
    }
    fn get(&self, k: &str) -> Option<&str> {
        self.fields.get(k).map(|s| s.as_str())
    }
    fn crcs(&self) -> impl Iterator<Item = u32> + '_ {
        self.roms.iter().filter_map(|r| r.get("crc")).filter_map(|c| u32::from_str_radix(c, 16).ok())
    }
}

#[derive(Debug, PartialEq)]
enum Tok<'a> {
    Open,
    Close,
    Word(&'a str),
    Quoted(String),
}

fn tokens(s: &str) -> Vec<Tok<'_>> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'(' => {
                out.push(Tok::Open);
                i += 1;
            }
            b')' => {
                out.push(Tok::Close);
                i += 1;
            }
            c if c.is_ascii_whitespace() => i += 1,
            b'"' => {
                let mut v = String::new();
                let mut j = i + 1;
                while j < b.len() && b[j] != b'"' {
                    if b[j] == b'\\' && j + 1 < b.len() {
                        j += 1;
                    }
                    let start = j;
                    // copy one UTF-8 character
                    j += 1;
                    while j < b.len() && (b[j] & 0xC0) == 0x80 {
                        j += 1;
                    }
                    v.push_str(&s[start..j]);
                }
                out.push(Tok::Quoted(v));
                i = j + 1;
            }
            _ => {
                let start = i;
                while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'(' && b[i] != b')' {
                    i += 1;
                }
                out.push(Tok::Word(&s[start..i]));
            }
        }
    }
    out
}

/// Every `game ( ... )` in a clrmamepro .dat (the header block is skipped).
pub fn parse_dat(text: &str) -> Vec<DatGame> {
    let t = tokens(text);
    let mut games = Vec::new();
    let mut i = 0;
    while i < t.len() {
        let is_game = matches!(t[i], Tok::Word("game")) && matches!(t.get(i + 1), Some(Tok::Open));
        if !is_game {
            // skip any other top-level block whole
            if matches!(t.get(i + 1), Some(Tok::Open)) {
                i = skip_block(&t, i + 1);
            } else {
                i += 1;
            }
            continue;
        }
        let mut g = DatGame::default();
        i += 2;
        while i < t.len() && t[i] != Tok::Close {
            let key = match &t[i] {
                Tok::Word(w) => w.to_string(),
                Tok::Quoted(q) => q.clone(),
                Tok::Open => {
                    i = skip_block(&t, i);
                    continue;
                }
                Tok::Close => break,
            };
            i += 1;
            match t.get(i) {
                Some(Tok::Open) if key == "rom" => {
                    let mut rom = HashMap::new();
                    i += 1;
                    while i < t.len() && t[i] != Tok::Close {
                        let k = match &t[i] {
                            Tok::Word(w) => w.to_string(),
                            Tok::Quoted(q) => q.clone(),
                            _ => String::new(),
                        };
                        i += 1;
                        match t.get(i) {
                            Some(Tok::Word(v)) => {
                                rom.insert(k, v.to_string());
                                i += 1;
                            }
                            Some(Tok::Quoted(v)) => {
                                rom.insert(k, v.clone());
                                i += 1;
                            }
                            Some(Tok::Open) => i = skip_block(&t, i),
                            _ => {}
                        }
                    }
                    i += 1; // the rom's ")"
                    g.roms.push(rom);
                }
                Some(Tok::Open) => i = skip_block(&t, i),
                Some(Tok::Word(v)) => {
                    g.fields.entry(key).or_insert_with(|| v.to_string());
                    i += 1;
                }
                Some(Tok::Quoted(v)) => {
                    g.fields.entry(key).or_insert_with(|| v.clone());
                    i += 1;
                }
                _ => {}
            }
        }
        i += 1; // the game's ")"
        games.push(g);
    }
    games
}

/// From an Open token, the index just past its matching Close.
fn skip_block(t: &[Tok], open: usize) -> usize {
    let mut depth = 0;
    let mut i = open;
    while i < t.len() {
        match t[i] {
            Tok::Open => depth += 1,
            Tok::Close => {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    t.len()
}

// --- names --------------------------------------------------------------------------------

/// The part of a database name before its tags: "Pokemon - Red Version (USA, Europe)" ->
/// "Pokemon - Red Version".
pub fn base_name(name: &str) -> &str {
    name[..tags_at(name)].trim()
}

/// Where a database name's tags start ("(USA)", "[!]"), or its length if it has none.
fn tags_at(name: &str) -> usize {
    [name.find(" ("), name.find(" [")].into_iter().flatten().min().unwrap_or(name.len())
}

/// Lower-case words, with punctuation and "the" dropped, accents folded, and roman
/// numerals II-V read as numbers (so "Land II" meets "Land 2").
pub fn words(s: &str) -> Vec<String> {
    let folded: String = s
        .chars()
        .map(|c| match c {
            'é' | 'è' | 'ê' | 'É' => 'e',
            'á' | 'à' | 'â' => 'a',
            'ó' | 'ö' | 'ô' => 'o',
            'ú' | 'ü' => 'u',
            'í' => 'i',
            '&' => ' ',
            c if c.is_alphanumeric() => c.to_ascii_lowercase(),
            '\'' | '.' => '\0', // "Kirby's" -> "kirbys", "Dr." -> "dr"
            _ => ' ',
        })
        .filter(|&c| c != '\0')
        .collect();
    folded
        .split_whitespace()
        .filter(|w| *w != "the" && *w != "and")
        .map(|w| match w {
            "ii" => "2".to_string(),
            "iii" => "3".to_string(),
            "iv" => "4".to_string(),
            "v" => "5".to_string(),
            w => w.to_string(),
        })
        .collect()
}

/// How well a database name fits a file's name, 0..1 (0: not this game). Every word of
/// the file name must be in the database name's title; extra words cost a little, so the
/// plain "Crash Bandicoot (USA)" beats "Crash Bandicoot - Warped (USA)" for "Crash
/// Bandicoot". Regions and versions only break ties: USA first, no demos or betas.
pub fn name_score(file_stem: &str, db_name: &str) -> f32 {
    // the file's own tags, e.g. "(NES)" or "(GBC)", aren't part of the title
    let want = words(base_name(file_stem));
    let have = words(base_name(db_name));
    if want.is_empty() || have.is_empty() || !want.iter().all(|w| have.contains(w)) {
        return 0.0;
    }
    let mut score = want.len() as f32 / have.len() as f32;
    let tags = db_name[tags_at(db_name)..].to_ascii_lowercase();
    if tags.contains("usa") {
        score += 0.02;
    } else if tags.contains("world") || tags.contains("europe") {
        score += 0.01;
    }
    for bad in ["demo", "beta", "proto", "sample", "kiosk", "pirate", "unl", "hack", "taikenban", "aftermarket", "virtual console", "switch online"] {
        if tags.contains(bad) {
            score -= 0.2;
        }
    }
    if tags.contains("rev") {
        score -= 0.001;
    }
    score.max(0.001)
}

/// The best of `names` for a file name, if any fits.
pub fn best_name<'a>(file_stem: &str, names: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let mut best: Option<(&str, f32)> = None;
    for n in names {
        let s = name_score(file_stem, n);
        if s > 0.0 && best.is_none_or(|(_, b)| s > b) {
            best = Some((n, s));
        }
    }
    best.map(|(n, _)| n)
}

/// A database name as libretro-thumbnails spells its file: &*/:`<>?\|" become "_".
pub fn thumb_name(name: &str) -> String {
    name.chars().map(|c| if "&*/:`<>?\\|\"".contains(c) { '_' } else { c }).collect()
}

fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out += &format!("%{b:02X}");
        }
    }
    out
}

/// The file's CRC32s to look up: its own, and for an iNES file also without the header.
pub fn crcs_of(data: &[u8]) -> Vec<u32> {
    let mut v = vec![crate::zip::crc32(data)];
    if data.len() > 16 && &data[..4] == b"NES\x1a" {
        v.push(crate::zip::crc32(&data[16..]));
    }
    v
}

// --- downloads ----------------------------------------------------------------------------

/// GET `url` into `dest` with curl (sequential, 60 s at most, one retry). Ok(false): the
/// server says it isn't there (404).
fn download(url: &str, dest: &Path) -> Result<bool> {
    if let Some(d) = dest.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = dest.with_extension("part");
    let mut last = String::new();
    for attempt in 0..2 {
        if attempt > 0 {
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
        let mut cmd = std::process::Command::new("curl");
        cmd.args(["-sSL", "--max-time", "60", "--proto", "=https", "-A", USER_AGENT, "-w", "%{http_code}", "-o"])
            .arg(&tmp)
            .arg(url);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let out = cmd.output().context("curl isn't available")?;
        let code = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if out.status.success() && code == "200" {
            std::fs::rename(&tmp, dest)?;
            return Ok(true);
        }
        let _ = std::fs::remove_file(&tmp);
        if code == "404" {
            return Ok(false);
        }
        last = if code.is_empty() || code == "000" { String::from_utf8_lossy(&out.stderr).trim().to_string() } else { format!("HTTP {code}") };
    }
    bail!("couldn't download {url}: {last}")
}

/// The game lists, downloaded once into the cache.
struct Cache {
    dir: PathBuf,
    refresh: bool,
    /// (folder, system) -> its games
    dats: HashMap<(String, &'static str), Vec<DatGame>>,
    /// system -> every file name in its Named_Boxarts
    boxarts: HashMap<&'static str, Vec<String>>,
    fetched: std::collections::HashSet<PathBuf>,
}

impl Cache {
    fn new(out_dir: &Path, refresh: bool) -> Cache {
        Cache {
            dir: out_dir.join(".cache").join("libretro"),
            refresh,
            dats: HashMap::new(),
            boxarts: HashMap::new(),
            fetched: Default::default(),
        }
    }

    /// A cached download: fetched when missing (or once per run with --refresh).
    /// Ok(None) when the server hasn't got it.
    fn file(&mut self, url: &str, local: &Path) -> Result<Option<PathBuf>> {
        let path = self.dir.join(local);
        let missing_marker = path.with_extension("missing");
        let fresh = self.fetched.contains(&path);
        if !fresh && (self.refresh || (!path.exists() && !missing_marker.exists())) {
            self.fetched.insert(path.clone());
            let _ = std::fs::remove_file(&missing_marker);
            info!("downloading {url}");
            if !download(url, &path)? {
                std::fs::create_dir_all(path.parent().unwrap_or(&self.dir))?;
                std::fs::write(&missing_marker, b"")?;
                return Ok(None);
            }
        }
        Ok(path.exists().then_some(path))
    }

    /// The games in `metadat/<folder>/<System>.dat` ("" folder: `metadat/<System>.dat`).
    fn dat(&mut self, folder: &str, sys: System) -> Result<&[DatGame]> {
        let key = (folder.to_string(), sys.name);
        if !self.dats.contains_key(&key) {
            let rel = if folder.is_empty() { url_encode(sys.name) } else { format!("{folder}/{}", url_encode(sys.name)) };
            let url = format!("{DB}/{rel}.dat");
            let local = Path::new(if folder.is_empty() { "combined" } else { folder }).join(format!("{}.dat", sys.name));
            let games = match self.file(&url, &local)? {
                Some(p) => parse_dat(&String::from_utf8_lossy(&std::fs::read(&p)?)),
                None => Vec::new(),
            };
            self.dats.insert(key.clone(), games);
        }
        Ok(&self.dats[&key])
    }

    /// Every picture in a system's Named_Boxarts (two GitHub API calls, cached).
    fn boxart_names(&mut self, sys: System) -> Result<&[String]> {
        if !self.boxarts.contains_key(sys.name) {
            let repo = sys.repo();
            let names = (|| -> Result<Vec<String>> {
                let Some(root) = self.file(&format!("{API}/{repo}/git/trees/master"), &Path::new("trees").join(format!("{repo}.json")))? else {
                    return Ok(vec![]);
                };
                let root: serde_json::Value = serde_json::from_slice(&std::fs::read(root)?)?;
                let Some(sha) = root["tree"].as_array().and_then(|t| t.iter().find(|e| e["path"] == "Named_Boxarts")).and_then(|e| e["sha"].as_str())
                else {
                    return Ok(vec![]);
                };
                let Some(list) = self.file(&format!("{API}/{repo}/git/trees/{sha}"), &Path::new("trees").join(format!("{repo}-Named_Boxarts.json")))? else {
                    return Ok(vec![]);
                };
                let list: serde_json::Value = serde_json::from_slice(&std::fs::read(list)?)?;
                Ok(list["tree"]
                    .as_array()
                    .map(|t| t.iter().filter_map(|e| e["path"].as_str()).filter_map(|p| p.strip_suffix(".png")).map(str::to_string).collect())
                    .unwrap_or_default())
            })()
            .unwrap_or_else(|e| {
                warn!("couldn't list the {} covers: {e:#}", sys.name);
                vec![]
            });
            self.boxarts.insert(sys.name, names);
        }
        Ok(&self.boxarts[sys.name])
    }
}

// --- one game -----------------------------------------------------------------------------

/// What the database says about one game.
#[derive(Debug, Default, Clone, PartialEq)]
struct Facts {
    year: Option<u16>,
    players: Option<u8>,
    genre: String,
    developer: String,
    publisher: String,
}

/// Find a game: by CRC in each candidate system's list, then by name. Returns the
/// database name, the system it was found in, and the CRCs it matched (for the facts).
fn identify(cache: &mut Cache, games_dir: &Path, file: &str, known: &str) -> Result<Option<(String, System, Vec<u32>)>> {
    let systems = systems_for(file);
    let list_folder = |s: System| if s.disc { "redump" } else { "no-intro" };
    // a match already written in library.toml is trusted
    if !known.is_empty() {
        for &sys in &systems {
            if let Some(g) = cache.dat(list_folder(sys), sys)?.iter().find(|g| g.name() == Some(known)) {
                return Ok(Some((known.to_string(), sys, g.crcs().collect())));
            }
        }
        if let Some(&sys) = systems.first() {
            return Ok(Some((known.to_string(), sys, vec![])));
        }
    }
    let disc = systems.first().is_some_and(|s| s.disc);
    if !disc {
        let data = std::fs::read(games_dir.join(file)).with_context(|| format!("reading {file}"))?;
        let crcs = crcs_of(&data);
        for &sys in &systems {
            if let Some(g) = cache.dat(list_folder(sys), sys)?.iter().find(|g| g.crcs().any(|c| crcs.contains(&c))) {
                if let Some(n) = g.name() {
                    return Ok(Some((n.to_string(), sys, crcs)));
                }
            }
        }
    }
    // by name: the file's name against the system's list (for the PlayStation also the
    // combined facts list, whose names are sometimes fuller: "Crash Bandicoot 3 - Warped")
    let stem = crate::library::stem(file);
    for &sys in &systems {
        if sys.disc {
            let mut names: Vec<String> = cache.dat(list_folder(sys), sys)?.iter().filter_map(|g| g.name()).map(str::to_string).collect();
            names.extend(cache.dat("", sys)?.iter().filter_map(|g| g.name()).map(str::to_string));
            if let Some(n) = best_name(&stem, names.iter().map(|s| s.as_str())) {
                return Ok(Some((n.to_string(), sys, vec![])));
            }
            continue;
        }
        let games = cache.dat(list_folder(sys), sys)?;
        if let Some(n) = best_name(&stem, games.iter().filter_map(|g| g.name())) {
            let crcs = games.iter().find(|g| g.name() == Some(n)).map(|g| g.crcs().collect()).unwrap_or_default();
            return Ok(Some((n.to_string(), sys, crcs)));
        }
    }
    Ok(None)
}

fn facts(cache: &mut Cache, sys: System, name: &str, crcs: &[u32]) -> Result<Facts> {
    let mut f = Facts::default();
    let num = |s: Option<&str>| s.and_then(|v| v.trim().parse::<u32>().ok());
    if sys.disc {
        if let Some(g) = cache.dat("", sys)?.iter().find(|g| g.name() == Some(name)) {
            f.year = num(g.get("releaseyear")).and_then(|y| u16::try_from(y).ok());
            f.players = num(g.get("users")).and_then(|u| u8::try_from(u).ok());
            f.genre = g.get("genre").unwrap_or_default().to_string();
            f.developer = g.get("developer").unwrap_or_default().to_string();
            f.publisher = g.get("publisher").unwrap_or_default().to_string();
        }
    } else {
        // the per-field lists, each keyed by the ROM's CRC (the name is the fallback)
        for field in ["releaseyear", "genre", "developer", "publisher", "maxusers"] {
            let games = cache.dat(field, sys)?;
            // by CRC, else by name, else the same title in another region or revision
            // (the lists often only know the first release's CRC)
            let title = words(base_name(name));
            let g = games
                .iter()
                .find(|g| g.crcs().any(|c| crcs.contains(&c)))
                .or_else(|| games.iter().find(|g| g.name() == Some(name)))
                .or_else(|| {
                    let same: Vec<&str> = games.iter().filter_map(|g| g.name()).filter(|n| words(base_name(n)) == title).collect();
                    let best = best_name(name, same.into_iter())?;
                    games.iter().find(|g| g.name() == Some(best))
                });
            let Some(g) = g else { continue };
            match field {
                "releaseyear" => f.year = num(g.get("releaseyear")).and_then(|y| u16::try_from(y).ok()),
                "genre" => f.genre = g.get("genre").unwrap_or_default().to_string(),
                "developer" => f.developer = g.get("developer").unwrap_or_default().to_string(),
                "publisher" => f.publisher = g.get("publisher").unwrap_or_default().to_string(),
                _ => f.players = num(g.get("users")).and_then(|u| u8::try_from(u).ok()),
            }
        }
    }
    if !sys.home {
        f.players = None;
    }
    Ok(f)
}

/// Download, shrink and save the game's box art as `covers/<stem>.png`. Ok(false): none
/// found.
fn fetch_cover(cache: &mut Cache, sys: System, name: &str, dest: &Path) -> Result<bool> {
    let repo = sys.repo();
    let raw = cache.dir.join("covers").join(format!("{}.png", thumb_name(name)));
    // the pictures are named as the disc's Redump entry; the facts list's name may
    // differ, so a PlayStation game also tries the Redump names with the same serial
    let mut tries = vec![name.to_string()];
    if sys.disc {
        let serial = cache.dat("", sys)?.iter().find(|g| g.name() == Some(name)).and_then(|g| g.get("serial")).map(str::to_string);
        if let Some(serial) = serial {
            let same = cache.dat("redump", sys)?.iter().filter(|g| g.get("serial") == Some(serial.as_str())).filter_map(|g| g.name());
            tries.extend(same.filter(|n| *n != name).map(str::to_string));
        }
    }
    let mut got = raw.exists();
    for t in &tries {
        if got {
            break;
        }
        got = download(&format!("{THUMBS}/{repo}/master/Named_Boxarts/{}.png", url_encode(&thumb_name(t))), &raw)?;
    }
    if !got {
        // the same game under another region or revision
        let base = base_name(name).to_string();
        let names = cache.boxart_names(sys)?.to_vec();
        let same: Vec<&str> = names.iter().map(|s| s.as_str()).filter(|n| words(base_name(n)) == words(&base)).collect();
        // else the closest title, if it's close: the same words and little else
        let close = || {
            names
                .iter()
                .map(|s| s.as_str())
                .filter(|n| name_score(&base, n) >= 0.75)
                .max_by(|a, b| name_score(&base, a).total_cmp(&name_score(&base, b)))
        };
        let pick = best_name(&base, same.iter().copied()).or_else(close);
        if let Some(n) = pick {
            info!("no cover for {name}; using {n}");
            got = download(&format!("{THUMBS}/{repo}/master/Named_Boxarts/{}.png", url_encode(n)), &raw)?;
        }
    }
    if !got {
        return Ok(false);
    }
    // many pictures are symlinks to another region's: GitHub serves the link's target
    // name instead of the picture, so follow it (twice at most)
    for _ in 0..2 {
        let head = std::fs::read(&raw)?;
        if head.starts_with(b"\x89PNG") || head.len() > 512 {
            break;
        }
        let target = String::from_utf8_lossy(&head).trim().to_string();
        let target = target.rsplit('/').next().unwrap_or("").to_string();
        let _ = std::fs::remove_file(&raw);
        if !target.ends_with(".png") || target.contains("..") {
            return Ok(false);
        }
        info!("{name}: the cover is a link to {target}");
        if !download(&format!("{THUMBS}/{repo}/master/Named_Boxarts/{}", url_encode(&target)), &raw)? {
            return Ok(false);
        }
    }
    let img = crate::library::load_png(&raw, u32::MAX, u32::MAX).with_context(|| format!("reading {}", raw.display()))?;
    save_png(&fit_box(&img, COVER_SIZE, COVER_SIZE, COVER_CROP), dest)?;
    Ok(true)
}

fn save_png(img: &Rgba8, dest: &Path) -> Result<()> {
    if let Some(d) = dest.parent() {
        std::fs::create_dir_all(d)?;
    }
    // most box art is opaque: then RGB, a quarter smaller
    let opaque = img.px.chunks_exact(4).all(|p| p[3] == 255);
    let rgb: Vec<u8>;
    let (data, colour) = if opaque {
        rgb = img.px.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
        (&rgb[..], png::ColorType::Rgb)
    } else {
        (&img.px[..], png::ColorType::Rgba)
    };
    let mut bytes = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut bytes, img.w, img.h);
        enc.set_color(colour);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Best);
        let mut w = enc.write_header()?;
        w.write_image_data(data)?;
    }
    crate::console::write_durable(dest, &bytes)
}

// --- the run ------------------------------------------------------------------------------

/// Fill in facts and covers for games in `games_dir`, writing `library.toml` and `covers/`
/// under `out_dir` (normally the data dir). `only`: just these files. `refresh`: redo facts
/// and covers even if present. Never overwrites title/series/blurb. Network via curl,
/// cached under `out_dir/.cache/libretro/`.
pub fn update(out_dir: &Path, games_dir: &Path, only: Option<&[String]>, refresh: bool) -> Result<Report> {
    let _one = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
    let mut files: Vec<String> = std::fs::read_dir(games_dir)
        .with_context(|| format!("reading {}", games_dir.display()))?
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !n.starts_with('.') && !systems_for(n).is_empty())
        .collect();
    files.sort();
    let mut report = Report::default();
    if let Some(only) = only {
        for o in only.iter().filter(|o| !files.iter().any(|f| f.eq_ignore_ascii_case(o))) {
            if !o.to_ascii_lowercase().ends_with(".bin") {
                report.missing.push(o.clone());
            }
        }
        files.retain(|f| only.iter().any(|o| o.eq_ignore_ascii_case(f)));
    }

    let mut lib = Library::load(out_dir);
    let covers_dir = Library::covers_dir(out_dir);
    let mut cache = Cache::new(out_dir, refresh);
    let mut changed = false;
    for (n, file) in files.iter().enumerate() {
        let before = lib.meta(file);
        let cover_file = format!("{}.png", crate::library::stem(file));
        let has_cover = !before.cover.is_empty() && covers_dir.join(&before.cover).is_file();
        if !refresh && !before.matched.is_empty() && has_cover {
            report.matched += 1;
            report.covers += 1;
            continue;
        }
        // a match already in library.toml is kept even with --refresh (delete the line
        // to have the game identified again)
        let known = before.matched.as_str();
        let found = match identify(&mut cache, games_dir, file, known) {
            Ok(f) => f,
            Err(e) => {
                warn!("{file}: {e:#}");
                report.missing.push(file.clone());
                continue;
            }
        };
        let Some((name, sys, crcs)) = found else {
            info!("[{}/{}] {file}: not in the {} list", n + 1, files.len(), systems_for(file).first().map_or("?", |s| s.name));
            report.missing.push(file.clone());
            continue;
        };
        report.matched += 1;
        let mut meta = before.clone();
        meta.matched = name.clone();
        if refresh || before.matched != name || before.year.is_none() {
            match facts(&mut cache, sys, &name, &crcs) {
                Ok(f) => {
                    meta.year = f.year.or(meta.year);
                    meta.players = if sys.home { f.players.or(meta.players) } else { None };
                    for (dst, src) in [(&mut meta.genre, f.genre), (&mut meta.developer, f.developer), (&mut meta.publisher, f.publisher)] {
                        if !src.is_empty() {
                            *dst = src;
                        }
                    }
                }
                Err(e) => warn!("{file}: facts: {e:#}"),
            }
        }
        if refresh || !has_cover {
            match fetch_cover(&mut cache, sys, &name, &covers_dir.join(&cover_file)) {
                Ok(true) => meta.cover = cover_file.clone(),
                Ok(false) => warn!("{file}: no cover for {name}"),
                Err(e) => warn!("{file}: cover: {e:#}"),
            }
        }
        if !meta.cover.is_empty() && covers_dir.join(&meta.cover).is_file() {
            report.covers += 1;
        }
        info!(
            "[{}/{}] {file}: {name}{}{}",
            n + 1,
            files.len(),
            meta.year.map(|y| format!(", {y}")).unwrap_or_default(),
            if meta.cover.is_empty() { ", no cover" } else { "" }
        );
        if meta != before {
            // only the facts change; what's written by hand stays as it was
            let e = lib.entry(file);
            meta.title = e.title.clone();
            meta.series = e.series.clone();
            meta.blurb = e.blurb.clone();
            *e = meta;
            changed = true;
            // save as we go, so a long first run that's interrupted keeps its work
            if n % 10 == 9 {
                lib.save(out_dir)?;
            }
        }
    }
    if changed {
        lib.save(out_dir)?;
    }
    Ok(report)
}

/// `discd library [--refresh] [--only <file>]... [--out <dir>]`
pub fn run_cli(data_dir: &Path, games_dir: &Path, args: &[String]) -> Result<()> {
    let mut refresh = false;
    let mut only = Vec::new();
    let mut out = data_dir.to_path_buf();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--refresh" => refresh = true,
            "--only" => only.push(it.next().context("--only needs a game file name")?.clone()),
            "--out" => out = PathBuf::from(it.next().context("--out needs a folder")?),
            _ => bail!("unexpected argument {a}\nusage: discd library [--refresh] [--only <file>]... [--out <dir>]"),
        }
    }
    let r = update(&out, games_dir, (!only.is_empty()).then_some(&only[..]), refresh)?;
    let total = r.matched + r.missing.len();
    println!("{} of {total} games matched, {} with covers ({}).", r.matched, r.covers, Library::path(&out).display());
    if !r.missing.is_empty() {
        println!("Not found (write the database name as `match = \"...\"` in library.toml to fix):");
        for m in &r.missing {
            println!("  {m}");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAT: &str = r#"clrmamepro (
	name "Nintendo - Game Boy"
	version "2026.11.14"
)

game (
	name "Pokemon - Red Version (USA, Europe) (SGB Enhanced)"
	region "USA / Europe"
	rom ( name "Pokemon - Red Version (USA, Europe) (SGB Enhanced).gb" size 1048576 crc 9F7FDD53 md5 3D45 serial "APAU" )
)
game (
	comment "Kirby's Dream Land (USA, Europe)"
	releaseyear "1992"
	rom ( crc 0x1234 )
)
game (
	name "Crash \"Quoted\" Bandicoot (USA)"
	description "nested ( parens ) inside a string"
	rom (
		serial "SCUS-94900"
		name "Crash Bandicoot (USA).cue"
	)
)
"#;

    #[test]
    fn parses_clrmamepro_dats() {
        let g = parse_dat(DAT);
        assert_eq!(g.len(), 3, "the header block isn't a game");
        assert_eq!(g[0].name(), Some("Pokemon - Red Version (USA, Europe) (SGB Enhanced)"));
        assert_eq!(g[0].crcs().collect::<Vec<_>>(), vec![0x9F7FDD53]);
        assert_eq!(g[0].roms[0].get("serial").map(|s| s.as_str()), Some("APAU"));
        assert_eq!(g[1].name(), Some("Kirby's Dream Land (USA, Europe)"), "comment is the name in field lists");
        assert_eq!(g[1].get("releaseyear"), Some("1992"));
        assert_eq!(g[2].name(), Some("Crash \"Quoted\" Bandicoot (USA)"));
        assert_eq!(g[2].get("description"), Some("nested ( parens ) inside a string"));
        assert_eq!(g[2].roms[0].get("name").map(|s| s.as_str()), Some("Crash Bandicoot (USA).cue"));
    }

    #[test]
    fn nes_files_are_tried_with_and_without_the_header() {
        let mut rom = b"NES\x1a".to_vec();
        rom.extend_from_slice(&[1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        rom.extend_from_slice(b"PRGDATA");
        let c = crcs_of(&rom);
        assert_eq!(c.len(), 2);
        assert_eq!(c[0], crate::zip::crc32(&rom));
        assert_eq!(c[1], crate::zip::crc32(b"PRGDATA"));
        assert_eq!(crcs_of(b"GBROM").len(), 1);
    }

    #[test]
    fn names_for_thumbnails_and_urls() {
        assert_eq!(thumb_name("Mario & Luigi - Superstar Saga (USA)"), "Mario _ Luigi - Superstar Saga (USA)");
        assert_eq!(thumb_name("Who? / What: *"), "Who_ _ What_ _");
        assert_eq!(url_encode("Pokemon - Red (USA, Europe)"), "Pokemon%20-%20Red%20%28USA%2C%20Europe%29");
        assert_eq!(base_name("Pokemon - Red Version (USA, Europe) (SGB Enhanced)"), "Pokemon - Red Version");
        assert_eq!(base_name("Tetris"), "Tetris");
        assert_eq!(words("Kirby's Dream Land II & The Legend"), vec!["kirbys", "dream", "land", "2", "legend"]);
        assert_eq!(words("Pokémon"), vec!["pokemon"]);
    }

    #[test]
    fn fuzzy_matches_prefer_the_plain_usa_game() {
        let names = [
            "Crash Bandicoot (Europe)",
            "Crash Bandicoot (USA)",
            "Crash Bandicoot (USA) (Demo)",
            "Crash Bandicoot 2 - Cortex Strikes Back (USA)",
            "Crash Bandicoot 3 - Warped (USA)",
            "Digimon World (USA)",
            "Digimon World 2 (USA)",
        ];
        let best = |s: &str| best_name(s, names.iter().copied());
        assert_eq!(best("Crash Bandicoot"), Some("Crash Bandicoot (USA)"));
        assert_eq!(best("Crash Bandicoot 2"), Some("Crash Bandicoot 2 - Cortex Strikes Back (USA)"));
        assert_eq!(best("Crash Bandicoot 3 - Warped"), Some("Crash Bandicoot 3 - Warped (USA)"));
        assert_eq!(best("Digimon World"), Some("Digimon World (USA)"));
        assert_eq!(best("Spyro"), None);
        // the file's own system tag isn't part of the title
        assert_eq!(best_name("Zelda - Ocarina of Time", ["Legend of Zelda, The - Ocarina of Time (USA) (Rev 2)"].into_iter()), Some("Legend of Zelda, The - Ocarina of Time (USA) (Rev 2)"));
        assert_eq!(best_name("Donkey Kong (Game Boy)", ["Donkey Kong (World)", "Donkey Kong Land (USA, Europe)"].into_iter()), Some("Donkey Kong (World)"));
    }

    #[test]
    fn systems_by_extension() {
        assert_eq!(systems_for("a.gbc"), vec![GBC, GB]);
        assert_eq!(systems_for("a.CHD"), vec![PS1]);
        assert!(systems_for("a.bin").is_empty(), "PlayStation tracks go with their .cue");
        assert_eq!(N64.repo(), "Nintendo_-_Nintendo_64");
    }
}
