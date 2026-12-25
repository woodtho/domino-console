//! Play history: every stretch of actual play (the same seconds the time ledger counts),
//! for the parent dashboard's History page and CSV export.
//!
//! `data/history.csv` is append-only: one line per stretch, written and flushed to the
//! card when the stretch ends (pause, lift, token out, time up, stop for today, quit). A
//! stretch still going is checkpointed to `data/history.open` once a minute, so a power cut
//! loses at most about a minute: on the next start the checkpoint is appended for real.
//! A damaged line (half-written by a power cut, or edited by hand) is skipped, not fatal.

use log::{error, warn};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

pub const HEADER: &str = "date,start,end,player_tag,player,game,seconds";

/// One stretch of play.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// local date the stretch started, YYYY-MM-DD
    pub date: String,
    /// local times, HH:MM:SS
    pub start: String,
    pub end: String,
    pub player_tag: String,
    pub player: String,
    /// the game file, e.g. "240p-snes.sfc"
    pub game: String,
    pub seconds: u32,
}

impl Entry {
    pub fn minutes(&self) -> f64 {
        self.seconds as f64 / 60.0
    }

    pub fn to_csv(&self) -> String {
        [&self.date, &self.start, &self.end, &self.player_tag, &self.player, &self.game]
            .iter()
            .map(|f| csv_field(f))
            .chain(std::iter::once(self.seconds.to_string()))
            .collect::<Vec<_>>()
            .join(",")
    }

    pub fn from_csv(line: &str) -> Option<Entry> {
        let f = split_csv(line)?;
        if f.len() != 7 {
            return None;
        }
        let date: jiff::civil::Date = f[0].parse().ok()?;
        let ok_time = |t: &str| t.len() == 8 && t.as_bytes()[2] == b':' && t.as_bytes()[5] == b':';
        if !ok_time(&f[1]) || !ok_time(&f[2]) {
            return None;
        }
        let seconds: u32 = f[6].trim().parse().ok()?;
        Some(Entry {
            date: date.to_string(),
            start: f[1].clone(),
            end: f[2].clone(),
            player_tag: f[3].clone(),
            player: f[4].clone(),
            game: f[5].clone(),
            seconds,
        })
    }
}

fn csv_field(s: &str) -> String {
    // a field starting with = + - @ could run as a formula in a spreadsheet: prefix a quote
    let s = if s.starts_with(['=', '+', '-', '@']) { format!("'{s}") } else { s.to_string() };
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s
    }
}

/// Split one CSV line (RFC 4180 quoting). None if the quoting is broken.
fn split_csv(line: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut chars = line.chars().peekable();
    let mut quoted = false;
    let mut at_start = true;
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    cur.push('"');
                    chars.next();
                }
                '"' => quoted = false,
                c => cur.push(c),
            }
        } else {
            match c {
                '"' if at_start => quoted = true,
                ',' => {
                    out.push(std::mem::take(&mut cur));
                    at_start = true;
                    continue;
                }
                '"' => return None,
                c => cur.push(c),
            }
        }
        at_start = false;
    }
    if quoted {
        return None;
    }
    out.push(cur);
    Some(out)
}

/// Where history lives in a data folder.
pub fn csv_path(data_dir: &Path) -> PathBuf {
    data_dir.join("history.csv")
}

fn open_path(data_dir: &Path) -> PathBuf {
    data_dir.join("history.open")
}

/// Append one finished stretch, flushed to the card.
pub fn append(data_dir: &Path, e: &Entry) -> std::io::Result<()> {
    let path = csv_path(data_dir);
    let new = !path.exists() || std::fs::metadata(&path).map(|m| m.len() == 0).unwrap_or(true);
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&path)?;
    let mut text = String::new();
    if new {
        text += HEADER;
        text.push('\n');
    }
    text += &e.to_csv();
    text.push('\n');
    f.write_all(text.as_bytes())?;
    f.sync_data()
}

/// Read every readable entry (oldest first); damaged lines are skipped.
pub fn read_all(data_dir: &Path) -> Vec<Entry> {
    let Ok(text) = std::fs::read_to_string(csv_path(data_dir)) else { return vec![] };
    parse(&text)
}

pub fn parse(text: &str) -> Vec<Entry> {
    let mut bad = 0;
    let out: Vec<Entry> = text
        .lines()
        .filter(|l| !l.trim().is_empty() && *l != HEADER)
        .filter_map(|l| {
            let e = Entry::from_csv(l);
            if e.is_none() {
                bad += 1;
            }
            e
        })
        .collect();
    if bad > 0 {
        warn!("history: skipped {bad} damaged line(s)");
    }
    out
}

/// The stretch being played right now.
#[derive(Clone, Debug)]
pub struct Stretch {
    pub entry: Entry,
    /// fractional seconds (Entry.seconds is whole)
    pub secs: f64,
    since_checkpoint: f64,
}

/// Local date and time, now.
pub fn now_local() -> (String, String) {
    let z = jiff::ZonedDateTime::now();
    (z.date().to_string(), format!("{:02}:{:02}:{:02}", z.hour(), z.minute(), z.second()))
}

impl Stretch {
    pub fn begin(player_tag: &str, player: &str, game: &str) -> Stretch {
        let (date, time) = now_local();
        Stretch {
            entry: Entry {
                date,
                start: time.clone(),
                end: time,
                player_tag: player_tag.into(),
                player: player.into(),
                game: game.into(),
                seconds: 0,
            },
            secs: 0.0,
            since_checkpoint: 0.0,
        }
    }

    /// Count `dt` seconds of play; checkpoint about once a minute.
    pub fn add(&mut self, dt: f64, data_dir: &Path) {
        self.secs += dt;
        self.since_checkpoint += dt;
        if self.since_checkpoint >= 60.0 {
            self.since_checkpoint = 0.0;
            let e = self.snapshot();
            let path = open_path(data_dir);
            if let Err(err) = crate::console::write_durable(&path, format!("{}\n{}\n", HEADER, e.to_csv()).as_bytes()) {
                error!("history checkpoint {}: {err}", path.display());
            }
        }
    }

    /// The stretch as an entry, ending now.
    pub fn snapshot(&self) -> Entry {
        let mut e = self.entry.clone();
        e.end = now_local().1;
        e.seconds = self.secs.round() as u32;
        e
    }

    /// End the stretch: append it (if it's more than a moment) and drop the checkpoint.
    pub fn finish(self, data_dir: &Path) {
        let e = self.snapshot();
        if e.seconds >= 2 {
            if let Err(err) = append(data_dir, &e) {
                error!("history: couldn't append to {}: {err}", csv_path(data_dir).display());
                return; // keep the checkpoint so the next start can recover it
            }
        }
        let _ = std::fs::remove_file(open_path(data_dir));
    }
}

/// On start-up: a checkpoint left by a power cut becomes a real entry.
pub fn recover(data_dir: &Path) {
    let path = open_path(data_dir);
    let Ok(text) = std::fs::read_to_string(&path) else { return };
    for e in parse(&text) {
        if e.seconds >= 2 {
            match append(data_dir, &e) {
                Ok(()) => log::info!("history: recovered an unfinished stretch ({} min of {})", e.seconds / 60, e.game),
                Err(err) => {
                    error!("history: recovering {}: {err}", path.display());
                    return;
                }
            }
        }
    }
    let _ = std::fs::remove_file(&path);
}

// --- summaries for the dashboard ---------------------------------------------------------

/// Entries belonging to one player (matched by tag, or by name for older lines / renames).
pub fn for_player<'a>(all: &'a [Entry], tag: &str, name: &str) -> Vec<&'a Entry> {
    all.iter().filter(|e| e.player_tag == tag || e.player == name).collect()
}

/// Minutes played on each of the `days` days ending `today` (oldest first).
pub fn daily(entries: &[&Entry], today: jiff::civil::Date, days: usize) -> Vec<(jiff::civil::Date, f64)> {
    let mut dates = Vec::with_capacity(days);
    let mut d = today;
    for _ in 0..days {
        dates.push(d);
        match d.yesterday() {
            Ok(y) => d = y,
            Err(_) => break,
        }
    }
    dates.reverse();
    let mut mins: BTreeMap<String, f64> = BTreeMap::new();
    for e in entries {
        *mins.entry(e.date.clone()).or_default() += e.minutes();
    }
    dates.into_iter().map(|d| (d, mins.get(&d.to_string()).copied().unwrap_or(0.0))).collect()
}

/// Minutes per game over the entries, most played first.
pub fn per_game(entries: &[&Entry]) -> Vec<(String, f64, usize)> {
    let mut m: BTreeMap<String, (f64, usize)> = BTreeMap::new();
    for e in entries {
        let v = m.entry(e.game.clone()).or_default();
        v.0 += e.minutes();
        v.1 += 1;
    }
    let mut v: Vec<(String, f64, usize)> = m.into_iter().map(|(g, (mins, n))| (g, mins, n)).collect();
    v.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal).then(a.0.cmp(&b.0)));
    v
}

/// Entries on or after `from` (a date string compares correctly as YYYY-MM-DD).
pub fn since<'a>(entries: &[&'a Entry], from: jiff::civil::Date) -> Vec<&'a Entry> {
    let f = from.to_string();
    entries.iter().copied().filter(|e| e.date >= f).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(date: &str, game: &str, secs: u32) -> Entry {
        Entry {
            date: date.into(),
            start: "10:00:00".into(),
            end: "10:30:00".into(),
            player_tag: "t1".into(),
            player: "Ada".into(),
            game: game.into(),
            seconds: secs,
        }
    }

    #[test]
    fn csv_round_trip_with_awkward_text() {
        let mut x = e("2026-12-19", "Mario, \"Deluxe\".sfc", 125);
        x.player = "=cmd|' /C calc'!A0".into();
        let line = x.to_csv();
        let back = Entry::from_csv(&line).unwrap();
        assert_eq!(back.game, x.game);
        assert_eq!(back.player, "'=cmd|' /C calc'!A0", "formula-like text is defused");
        assert_eq!(back.seconds, 125);
    }

    #[test]
    fn damaged_lines_are_skipped() {
        let text = format!(
            "{HEADER}\n{}\n2026-12-19,10:00:00,10:0\n\"unterminated,1,2\n{}\nnot,a,date,x,y,z,9\n",
            e("2026-12-18", "a.nes", 60).to_csv(),
            e("2026-12-19", "b.nes", 120).to_csv()
        );
        let v = parse(&text);
        assert_eq!(v.len(), 2);
        assert_eq!(v[1].game, "b.nes");
    }

    #[test]
    fn append_recover_and_finish() {
        let d = std::env::temp_dir().join(format!("discd-history-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        append(&d, &e("2026-12-18", "a.nes", 600)).unwrap();
        // a stretch that checkpoints, then "loses power" (never finished)
        let mut s = Stretch::begin("t1", "Ada", "b.nes");
        s.add(61.0, &d);
        assert!(open_path(&d).exists());
        drop(s);
        recover(&d);
        assert!(!open_path(&d).exists());
        let all = read_all(&d);
        assert_eq!(all.len(), 2);
        assert_eq!(all[1].game, "b.nes");
        assert_eq!(all[1].seconds, 61);
        // a normal finish appends and leaves no checkpoint; a blip under 2 s is ignored
        let mut s = Stretch::begin("t1", "Ada", "c.nes");
        s.add(30.0, &d);
        s.finish(&d);
        Stretch::begin("t1", "Ada", "blip.nes").finish(&d);
        let all = read_all(&d);
        assert_eq!(all.len(), 3);
        assert_eq!(all[2].game, "c.nes");
        let text = std::fs::read_to_string(csv_path(&d)).unwrap();
        assert_eq!(text.matches(HEADER).count(), 1, "one header line");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn daily_and_per_game_summaries() {
        let all = vec![
            e("2026-12-13", "old.nes", 6000), // outside 7 days
            e("2026-12-17", "a.nes", 600),
            e("2026-12-19", "a.nes", 1200),
            e("2026-12-19", "b.gb", 300),
            Entry { player_tag: "t2".into(), player: "Bo".into(), ..e("2026-12-19", "a.nes", 999) },
        ];
        let mine = for_player(&all, "t1", "Ada");
        assert_eq!(mine.len(), 4);
        let today: jiff::civil::Date = "2026-12-19".parse().unwrap();
        let week = daily(&mine, today, 7);
        assert_eq!(week.len(), 7);
        assert_eq!(week[0].0.to_string(), "2026-12-13");
        assert_eq!(week[6].0.to_string(), "2026-12-19");
        assert!((week[6].1 - 25.0).abs() < 1e-9);
        assert!((week[4].1 - 10.0).abs() < 1e-9);
        assert!((week[5].1).abs() < 1e-9);
        let month = daily(&mine, today, 30);
        assert_eq!(month.len(), 30);
        assert!((month.iter().map(|d| d.1).sum::<f64>() - 135.0).abs() < 1e-9);
        let recent = since(&mine, "2026-12-14".parse().unwrap());
        let games = per_game(&recent);
        assert_eq!(games[0].0, "a.nes");
        assert!((games[0].1 - 30.0).abs() < 1e-9);
        assert_eq!(games[0].2, 2);
        assert_eq!(games[1].0, "b.gb");
    }
}
