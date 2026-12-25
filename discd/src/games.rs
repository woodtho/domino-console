//! Game files in `data/games`: adding them from the parent dashboard, and what to call them.
//!
//! An upload arrives as a multipart body streamed to a temporary file (it can be a 700 MB
//! PlayStation CHD), so parts are found by scanning that file in chunks and copied out with
//! bounded memory. Names are cleaned (no folders, no hidden files, a safe set of
//! characters), extensions must match a core, and a PlayStation .cue must arrive with (or
//! find already present) every .bin it names. Files are written next to their final name,
//! flushed, and only then renamed into place, all or nothing.

use std::collections::HashSet;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// One part of a multipart body stored in a file, as a byte range of that file.
#[derive(Debug, PartialEq, Clone)]
pub struct FilePart {
    pub name: String,
    pub filename: Option<String>,
    pub start: u64,
    pub end: u64,
}

impl FilePart {
    pub fn len(&self) -> u64 {
        self.end - self.start
    }
}

fn boundary_of(content_type: &str) -> Result<String, String> {
    let (kind, params) = content_type.split_once(';').ok_or("Not a file upload.")?;
    if !kind.trim().eq_ignore_ascii_case("multipart/form-data") {
        return Err("Not a file upload.".into());
    }
    params
        .split(';')
        .filter_map(|p| p.trim().split_once('='))
        .find(|(k, _)| k.eq_ignore_ascii_case("boundary"))
        .map(|(_, v)| v.trim_matches('"').to_string())
        .filter(|b| !b.is_empty() && b.len() <= 200)
        .ok_or_else(|| "The upload has no boundary.".to_string())
}

/// Find the parts of a `multipart/form-data` body stored in `path`, reading it in chunks.
pub fn scan_multipart_file(path: &Path, content_type: &str) -> Result<Vec<FilePart>, String> {
    let delim = format!("--{}", boundary_of(content_type)?).into_bytes();
    let mut f = File::open(path).map_err(|_| "The upload couldn't be read.")?;
    let total = f.metadata().map_err(|_| "The upload couldn't be read.")?.len();

    // every offset where "--boundary" starts a line (offset 0, or right after CRLF)
    let mut hits: Vec<u64> = Vec::new();
    let keep = delim.len() + 2;
    let mut window: Vec<u8> = Vec::new(); // tail of the previous chunk + this chunk
    let mut window_start: u64 = 0;
    let mut chunk = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut chunk).map_err(|_| "The upload couldn't be read.")?;
        if n == 0 {
            break;
        }
        window.extend_from_slice(&chunk[..n]);
        let mut i = 0;
        while i + delim.len() <= window.len() {
            if window[i..i + delim.len()] == delim[..] {
                let abs = window_start + i as u64;
                let line_start = abs == 0 || (i >= 2 && &window[i - 2..i] == b"\r\n");
                if line_start && hits.last() != Some(&abs) {
                    hits.push(abs);
                    if hits.len() > 70 {
                        return Err("Too many files in one upload (at most 32).".into());
                    }
                }
            }
            i += 1;
        }
        if window.len() > keep {
            let drop = window.len() - keep;
            window.drain(..drop);
            window_start += drop as u64;
        }
    }
    if hits.is_empty() {
        return Err("The upload is empty.".into());
    }

    let mut parts = Vec::new();
    for (k, &hit) in hits.iter().enumerate() {
        let after = hit + delim.len() as u64;
        let mut two = [0u8; 2];
        f.seek(SeekFrom::Start(after)).map_err(|_| "The upload is damaged.")?;
        if f.read_exact(&mut two).is_err() {
            return Err("The upload is incomplete.".into());
        }
        if &two == b"--" {
            return Ok(parts); // the closing delimiter
        }
        if &two != b"\r\n" {
            return Err("The upload is damaged.".into());
        }
        let Some(&next) = hits.get(k + 1) else { return Err("The upload is incomplete.".into()) };
        // headers: at most 8 KB, ending in a blank line
        let head_from = after + 2;
        let mut head = vec![0u8; (8 * 1024).min((total - head_from) as usize)];
        f.read_exact(&mut head).map_err(|_| "The upload is damaged.")?;
        let he = head.windows(4).position(|w| w == b"\r\n\r\n").ok_or("The upload is damaged.")?;
        let start = head_from + he as u64 + 4;
        let end = next.checked_sub(2).filter(|e| *e >= start).ok_or("The upload is damaged.")?;
        let text = String::from_utf8_lossy(&head[..he]).into_owned();
        let (mut name, mut filename) = (None, None);
        for line in text.split("\r\n") {
            let Some((k, v)) = line.split_once(':') else { continue };
            if !k.trim().eq_ignore_ascii_case("content-disposition") {
                continue;
            }
            for p in v.split(';').skip(1) {
                if let Some((pk, pv)) = p.trim().split_once('=') {
                    let pv = pv.trim().trim_matches('"').to_string();
                    match pk.trim() {
                        "name" => name = Some(pv),
                        "filename" => filename = Some(pv),
                        _ => {}
                    }
                }
            }
        }
        parts.push(FilePart { name: name.ok_or("The upload is damaged.")?, filename, start, end });
    }
    Err("The upload is incomplete.".into())
}

/// Read a small part (a form field, a .cue sheet) as text.
pub fn part_text(path: &Path, p: &FilePart, max: u64) -> Option<String> {
    if p.len() > max {
        return None;
    }
    let mut f = File::open(path).ok()?;
    f.seek(SeekFrom::Start(p.start)).ok()?;
    let mut buf = vec![0u8; p.len() as usize];
    f.read_exact(&mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf).into_owned())
}

/// A clean file name for a game: the last path component, only safe characters, no
/// hidden files, a sensible length. Err if nothing usable is left.
pub fn sanitize_game_name(raw: &str) -> Result<String, String> {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or("").trim();
    let mut out = String::new();
    for c in base.chars() {
        let keep = c.is_ascii_alphanumeric() || " -_.()[]',!&+".contains(c);
        let c = if keep { c } else { '_' };
        if !(c == '_' && out.ends_with('_')) {
            out.push(c);
        }
    }
    let out = out.trim().trim_start_matches(['.', ' ']).to_string();
    // at most 120 characters, shortening the name but keeping the extension
    let out = match out.rsplit_once('.') {
        Some((stem, e)) if !stem.is_empty() && !e.is_empty() && e.len() <= 8 => {
            let stem: String = stem.chars().take(120 - 1 - e.len()).collect();
            format!("{}.{e}", stem.trim_end())
        }
        _ => out.chars().take(120).collect(),
    };
    let stem = Path::new(&out).file_stem().map(|s| s.to_string_lossy().trim().to_string()).unwrap_or_default();
    if out.is_empty() || stem.is_empty() || Path::new(&out).extension().is_none() {
        return Err(format!("\"{}\" isn't a usable game file name.", raw.chars().take(60).collect::<String>()));
    }
    Ok(out)
}

fn ext(name: &str) -> String {
    Path::new(name).extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

/// The console or system a game file is for, from its extension.
pub fn system_name(file: &str) -> &'static str {
    match ext(file).as_str() {
        "nes" | "fds" | "unf" | "unif" => "NES",
        "sfc" | "smc" => "SNES",
        "gb" | "dmg" => "Game Boy",
        "gbc" => "Game Boy Color",
        "gba" => "Game Boy Advance",
        "md" | "gen" | "smd" => "Mega Drive",
        "sms" => "Master System",
        "gg" => "Game Gear",
        "cue" | "chd" | "pbp" => "PlayStation",
        "bin" => "PlayStation (track)",
        "n64" | "z64" | "v64" => "Nintendo 64",
        _ => "Unknown",
    }
}

/// The track files a .cue sheet names (FILE "Track 01.bin" BINARY).
pub fn cue_refs(cue: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in cue.lines() {
        let l = line.trim();
        if l.len() < 5 || !l[..5].eq_ignore_ascii_case("FILE ") {
            continue;
        }
        let rest = l[5..].trim();
        let name = if let Some(r) = rest.strip_prefix('"') {
            r.split('"').next().unwrap_or("")
        } else {
            rest.rsplit_once(' ').map(|(n, _)| n).unwrap_or(rest)
        };
        let name = name.rsplit(['/', '\\']).next().unwrap_or("").trim();
        if !name.is_empty() {
            out.push(name.to_string());
        }
    }
    out
}

/// A game file plus, for a .cue, the tracks it names that are present: what makes up the game.
pub fn game_files(games_dir: &Path, file: &str) -> Vec<PathBuf> {
    let mut files = vec![games_dir.join(file)];
    if ext(file) == "cue" {
        if let Ok(text) = std::fs::read_to_string(games_dir.join(file)) {
            for r in cue_refs(&text) {
                let p = games_dir.join(&r);
                if p.is_file() && !files.contains(&p) {
                    files.push(p);
                }
            }
        }
    }
    files
}

/// Total size of a game on the card (a .cue counts its tracks).
pub fn game_size(games_dir: &Path, file: &str) -> u64 {
    game_files(games_dir, file).iter().filter_map(|p| p.metadata().ok()).map(|m| m.len()).sum()
}

/// One file of an upload, cleaned and checked, ready to install.
#[derive(Debug, Clone, PartialEq)]
pub struct Incoming {
    pub name: String,
    pub part: FilePart,
}

/// Check an upload's files before anything is written: names, extensions, duplicates,
/// overwrites, and that every .cue's tracks are there (and every .bin has a .cue).
/// `playable(name)` says whether a core plays that extension; `cue_text(part)` reads a
/// .cue part; `existing` lists what's already in data/games; `busy` is the game playing now.
pub fn plan_upload(
    files: &[FilePart],
    overwrite: bool,
    existing: &[String],
    busy: Option<&str>,
    playable: &dyn Fn(&str) -> bool,
    cue_text: &dyn Fn(&FilePart) -> Option<String>,
) -> Result<Vec<Incoming>, String> {
    if files.is_empty() {
        return Err("Choose one or more game files first.".into());
    }
    if files.len() > 32 {
        return Err("Add at most 32 files at a time.".into());
    }
    let mut plan = Vec::new();
    let mut names = HashSet::new();
    for p in files {
        let name = sanitize_game_name(p.filename.as_deref().unwrap_or(""))?;
        let e = ext(&name);
        if e != "bin" && !playable(&name) {
            return Err(format!(
                "\"{name}\" isn't a game the console can play. It takes .nes, .sfc/.smc, .gb/.gbc, .gba, .md/.gen/.smd, .sms, .gg, PlayStation .chd/.pbp or .cue with its .bin files, and .n64/.z64/.v64."
            ));
        }
        if p.len() == 0 {
            return Err(format!("\"{name}\" is empty."));
        }
        if !names.insert(name.to_ascii_lowercase()) {
            return Err(format!("\"{name}\" is in the upload twice."));
        }
        plan.push(Incoming { name, part: p.clone() });
    }
    let exists = |n: &str| existing.iter().any(|e| e.eq_ignore_ascii_case(n));
    let clashes: Vec<&str> = plan.iter().map(|i| i.name.as_str()).filter(|n| exists(n)).collect();
    if !clashes.is_empty() && !overwrite {
        return Err(format!(
            "Already on the console: {}. Tick \"Replace games with the same name\" to replace them.",
            clashes.join(", ")
        ));
    }
    if let Some(b) = busy {
        if plan.iter().any(|i| i.name.eq_ignore_ascii_case(b)) {
            return Err(format!("\"{b}\" is being played right now. Lift its disc first, then replace it."));
        }
    }
    // PlayStation: every .cue's tracks must be here; every .bin must belong to a .cue
    let mut referenced = HashSet::new();
    for i in plan.iter().filter(|i| ext(&i.name) == "cue") {
        let text = cue_text(&i.part).ok_or_else(|| format!("\"{}\" isn't a readable .cue sheet.", i.name))?;
        let refs = cue_refs(&text);
        if refs.is_empty() {
            return Err(format!("\"{}\" doesn't name any track files.", i.name));
        }
        for r in refs {
            if !names.contains(&r.to_ascii_lowercase()) && !exists(&r) {
                return Err(format!("\"{}\" needs \"{r}\": add it in the same upload.", i.name));
            }
            referenced.insert(r.to_ascii_lowercase());
        }
    }
    for i in plan.iter().filter(|i| ext(&i.name) == "bin") {
        if !referenced.contains(&i.name.to_ascii_lowercase()) {
            return Err(format!(
                "\"{}\" is a PlayStation track: add it together with the .cue sheet that names it (exact same file names).",
                i.name
            ));
        }
    }
    Ok(plan)
}

/// Copy the planned parts out of the upload into `games_dir`: each to a hidden temp name,
/// flushed; then all renamed into place. Anything replaced goes to `trash` first. All or
/// nothing: on any failure the temp files are removed and nothing changes.
pub fn install(upload: &Path, plan: &[Incoming], games_dir: &Path, trash: &Path) -> Result<(), String> {
    std::fs::create_dir_all(games_dir).map_err(|e| format!("Couldn't open the games folder: {e}"))?;
    let tag = format!("{:x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    let mut temps: Vec<(PathBuf, PathBuf)> = Vec::new();
    let cleanup = |temps: &[(PathBuf, PathBuf)]| {
        for (t, _) in temps {
            let _ = std::fs::remove_file(t);
        }
    };
    let mut src = File::open(upload).map_err(|_| "The upload couldn't be read.".to_string())?;
    for (k, i) in plan.iter().enumerate() {
        let temp = games_dir.join(format!(".incoming-{tag}-{k}.part"));
        let res = (|| -> std::io::Result<()> {
            src.seek(SeekFrom::Start(i.part.start))?;
            let mut out = File::create(&temp)?;
            let copied = std::io::copy(&mut (&mut src).take(i.part.len()), &mut out)?;
            if copied != i.part.len() {
                return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "short upload"));
            }
            out.flush()?;
            out.sync_all()
        })();
        temps.push((temp, games_dir.join(&i.name)));
        if let Err(e) = res {
            cleanup(&temps);
            return Err(format!("Couldn't save \"{}\": {e}", i.name));
        }
    }
    for (_, dest) in &temps {
        if dest.exists() {
            let to = trash.join(dest.file_name().unwrap_or_default());
            let moved = std::fs::create_dir_all(trash).and_then(|_| std::fs::rename(dest, &to));
            if let Err(e) = moved {
                cleanup(&temps);
                return Err(format!("Couldn't move the old \"{}\" aside: {e}", dest.file_name().unwrap_or_default().to_string_lossy()));
            }
        }
    }
    for (temp, dest) in &temps {
        if let Err(e) = std::fs::rename(temp, dest) {
            cleanup(&temps);
            return Err(format!("Couldn't put \"{}\" in place: {e}", dest.file_name().unwrap_or_default().to_string_lossy()));
        }
    }
    #[cfg(unix)]
    if let Ok(d) = File::open(games_dir) {
        let _ = d.sync_all();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CT: &str = "multipart/form-data; boundary=----X7f";

    fn body(parts: &[(&str, Option<&str>, &[u8])]) -> Vec<u8> {
        let mut b = Vec::new();
        for (name, file, data) in parts {
            b.extend_from_slice(b"------X7f\r\n");
            match file {
                Some(f) => b.extend_from_slice(
                    format!("Content-Disposition: form-data; name=\"{name}\"; filename=\"{f}\"\r\nContent-Type: application/octet-stream\r\n\r\n").as_bytes(),
                ),
                None => b.extend_from_slice(format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes()),
            }
            b.extend_from_slice(data);
            b.extend_from_slice(b"\r\n");
        }
        b.extend_from_slice(b"------X7f--\r\n");
        b
    }

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("discd-games-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn scans_multiple_files_in_chunks() {
        let d = temp_dir("scan");
        // a 2.5 MB "game" crosses the 1 MB read chunks, and contains near-miss delimiters
        let mut big = vec![0x5Au8; 2_500_000];
        big[1_048_570..1_048_580].copy_from_slice(b"----X7f\r\n!");
        let b = body(&[("back", None, b"/discs"), ("games", Some("Tetris.gb"), b"GBROM"), ("games", Some("Big.chd"), &big), ("overwrite", None, b"yes")]);
        let up = d.join("up.part");
        std::fs::write(&up, &b).unwrap();
        let parts = scan_multipart_file(&up, CT).unwrap();
        assert_eq!(parts.len(), 4);
        assert_eq!(parts[1].filename.as_deref(), Some("Tetris.gb"));
        assert_eq!(part_text(&up, &parts[1], 100).unwrap(), "GBROM");
        assert_eq!(parts[2].len(), big.len() as u64);
        assert_eq!(part_text(&up, &parts[3], 10).unwrap(), "yes");
        assert!(scan_multipart_file(&up, "text/plain").is_err());
        std::fs::write(&up, &b[..b.len() - 12]).unwrap();
        assert!(scan_multipart_file(&up, CT).is_err(), "a cut-off upload is refused");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn sanitises_names() {
        assert_eq!(sanitize_game_name("Super Mario World (USA).sfc").unwrap(), "Super Mario World (USA).sfc");
        assert_eq!(sanitize_game_name("C:\\games\\Zelda.gb").unwrap(), "Zelda.gb");
        assert_eq!(sanitize_game_name("../../etc/passwd.nes").unwrap(), "passwd.nes");
        assert_eq!(sanitize_game_name("Pokémon: Red*?.gb").unwrap(), "Pok_mon_ Red_.gb");
        assert_eq!(sanitize_game_name("..hidden.gba").unwrap(), "hidden.gba");
        assert!(sanitize_game_name(".gba").is_err());
        assert!(sanitize_game_name("noext").is_err());
        assert!(sanitize_game_name("").is_err());
        let long = sanitize_game_name(&format!("{}.nes", "a".repeat(300))).unwrap();
        assert!(long.len() <= 120 && long.ends_with(".nes"), "long names keep their extension");
    }

    fn part(name: &str, len: u64) -> FilePart {
        FilePart { name: "games".into(), filename: Some(name.into()), start: 0, end: len }
    }

    fn playable(n: &str) -> bool {
        ["nes", "sfc", "gb", "gba", "cue", "chd", "z64"].contains(&ext(n).as_str())
    }

    #[test]
    fn validates_cue_and_bin_pairs() {
        let cue = "FILE \"Game (Track 1).bin\" BINARY\n  TRACK 01 MODE2/2352\nFILE \"Game (Track 2).bin\" BINARY\n";
        assert_eq!(cue_refs(cue), vec!["Game (Track 1).bin", "Game (Track 2).bin"]);
        let text = |_: &FilePart| Some(cue.to_string());
        let ok = plan_upload(
            &[part("Game.cue", 10), part("Game (Track 1).bin", 10), part("Game (Track 2).bin", 10)],
            false,
            &[],
            None,
            &playable,
            &text,
        );
        assert_eq!(ok.unwrap().len(), 3);
        let missing = plan_upload(&[part("Game.cue", 10), part("Game (Track 1).bin", 10)], false, &[], None, &playable, &text);
        assert!(missing.unwrap_err().contains("Track 2"));
        // a track already on the console counts
        let have = vec!["Game (Track 2).bin".to_string()];
        assert!(plan_upload(&[part("Game.cue", 10), part("Game (Track 1).bin", 10)], false, &have, None, &playable, &text).is_ok());
        let lone_bin = plan_upload(&[part("Orphan.bin", 10)], false, &[], None, &playable, &text);
        assert!(lone_bin.unwrap_err().contains(".cue"));
    }

    #[test]
    fn refuses_bad_uploads() {
        let none = |_: &FilePart| None;
        assert!(plan_upload(&[], false, &[], None, &playable, &none).is_err());
        assert!(plan_upload(&[part("virus.exe", 10)], false, &[], None, &playable, &none).unwrap_err().contains("can play"));
        assert!(plan_upload(&[part("a.nes", 0)], false, &[], None, &playable, &none).unwrap_err().contains("empty"));
        assert!(plan_upload(&[part("a.nes", 5), part("A.NES", 5)], false, &[], None, &playable, &none).unwrap_err().contains("twice"));
        let existing = vec!["Mario.sfc".to_string()];
        assert!(plan_upload(&[part("Mario.sfc", 5)], false, &existing, None, &playable, &none).unwrap_err().contains("Replace"));
        assert!(plan_upload(&[part("Mario.sfc", 5)], true, &existing, None, &playable, &none).is_ok());
        assert!(plan_upload(&[part("Mario.sfc", 5)], true, &existing, Some("Mario.sfc"), &playable, &none).unwrap_err().contains("played"));
    }

    #[test]
    fn installs_all_or_nothing() {
        let d = temp_dir("install");
        let b = body(&[("games", Some("One.nes"), b"NES1"), ("games", Some("Two.gb"), b"GB22")]);
        let up = d.join("up.part");
        std::fs::write(&up, &b).unwrap();
        let parts = scan_multipart_file(&up, CT).unwrap();
        let games = d.join("games");
        std::fs::create_dir_all(&games).unwrap();
        std::fs::write(games.join("One.nes"), b"OLD").unwrap();
        let plan = plan_upload(&parts, true, &["One.nes".into()], None, &playable, &|_| None).unwrap();
        install(&up, &plan, &games, &d.join("trash")).unwrap();
        assert_eq!(std::fs::read(games.join("One.nes")).unwrap(), b"NES1");
        assert_eq!(std::fs::read(games.join("Two.gb")).unwrap(), b"GB22");
        assert_eq!(std::fs::read(d.join("trash").join("One.nes")).unwrap(), b"OLD", "the replaced file is kept");
        assert!(std::fs::read_dir(&games).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().starts_with(".incoming")));
        assert_eq!(game_size(&games, "Two.gb"), 4);
        assert_eq!(system_name("Two.gb"), "Game Boy");
        assert_eq!(system_name("x.CHD"), "PlayStation");
        let _ = std::fs::remove_dir_all(&d);
    }
}
