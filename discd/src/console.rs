//! Who plays and what's on each disc: `data/console.toml`.
//!
//! Each player token and game disc is known by its NFC tag's ID. On the PC there are no
//! readers, so the default file uses stand-in IDs (`pc-token-1`, `pc-disc-1`, ...) that
//! the keyboard sends. The parent dashboard edits it; it can also be edited by hand.

use crate::gfx::Rgba;
use anyhow::{Context, Result};
use log::info;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Animal {
    #[default]
    Panda,
    Bear,
    Bunny,
    /// a black cat
    Cat,
    Dog,
    Bird,
}

#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct Player {
    pub name: String,
    pub tag: String,
    #[serde(default)]
    pub animal: Animal,
    #[serde(default = "default_player_colour")]
    pub colour: String,
    #[serde(default = "default_minutes")]
    pub daily_minutes: u32,
}

#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct Disc {
    pub tag: String,
    /// a file in data/games
    pub game: String,
    #[serde(default = "default_disc_colour")]
    pub colour: String,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
pub struct ConsoleConfig {
    #[serde(default, rename = "player")]
    pub players: Vec<Player>,
    #[serde(default, rename = "disc")]
    pub discs: Vec<Disc>,
}

/// Warm white: the player's ring on the console glows like the rest of its light.
fn default_player_colour() -> String {
    "#FFE6B8".into()
}
fn default_disc_colour() -> String {
    "#E8655A".into()
}
fn default_minutes() -> u32 {
    30
}

/// "#rrggbb" → colour; anything unreadable is grey.
pub fn colour(s: &str) -> Rgba {
    u32::from_str_radix(s.trim_start_matches('#'), 16).map(Rgba::hex).unwrap_or(Rgba::hex(0x999999))
}

impl ConsoleConfig {
    pub fn player_by_tag(&self, tag: &str) -> Option<usize> {
        self.players.iter().position(|p| p.tag.eq_ignore_ascii_case(tag))
    }
    pub fn disc_by_tag(&self, tag: &str) -> Option<usize> {
        self.discs.iter().position(|d| d.tag.eq_ignore_ascii_case(tag))
    }

    /// Write `console.toml` safely: the old file is kept as `console.toml.bak`, and the
    /// new one is written to a temporary file, flushed to disk, then renamed into place.
    pub fn save(&self, path: &Path) -> Result<()> {
        let body = toml::to_string_pretty(self).context("encoding console.toml")?;
        let header = concat!(
            "# Domino: players (tokens) and discs. Edited by the parent dashboard;\n",
            "# hand edits are fine while discd isn't running.\n",
            "# animal: panda, bear, bunny, cat, dog or bird. Colours are #rrggbb.\n\n",
        );
        let text = format!("{header}{body}");
        if path.exists() {
            let mut bak = path.as_os_str().to_owned();
            bak.push(".bak");
            std::fs::copy(path, &bak).with_context(|| format!("backing up {}", path.display()))?;
        }
        write_durable(path, text.as_bytes())
    }

    /// Read `console.toml`, writing a starter file first if there isn't one.
    pub fn load_or_create(path: &Path, games_dir: &Path) -> Result<ConsoleConfig> {
        if !path.exists() {
            std::fs::write(path, starter_file(games_dir)).with_context(|| format!("writing {}", path.display()))?;
            info!("wrote a starter {}; edit it to name players and discs", path.display());
        }
        let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        toml::from_str(&text).with_context(|| format!("reading {}", path.display()))
    }
}

const DISC_COLOURS: [&str; 6] = ["#E8655A", "#F2B84B", "#4FB3A9", "#8E7CC3", "#5B9BD5", "#E68FB0"];

fn starter_file(games_dir: &Path) -> String {
    let mut s = String::from(
        "# Domino: players (tokens) and discs.\n\
         # `tag` is the NFC tag's ID. On the PC, keys F5-F8 send pc-token-1..4 and 1-9 send pc-disc-1..9.\n\
         # animal: panda, bear, bunny, cat, dog or bird. Colours are #rrggbb.\n\n\
         [[player]]\nname = \"Player 1\"\ntag = \"pc-token-1\"\nanimal = \"panda\"\ncolour = \"#FFE6B8\"\ndaily_minutes = 30\n\n\
         [[player]]\nname = \"Player 2\"\ntag = \"pc-token-2\"\nanimal = \"bunny\"\ncolour = \"#FFE6B8\"\ndaily_minutes = 30\n",
    );
    let mut games: Vec<String> = std::fs::read_dir(games_dir)
        .map(|d| d.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    games.sort();
    for (i, g) in games.iter().take(9).enumerate() {
        s += &format!(
            "\n[[disc]]\ntag = \"pc-disc-{}\"\ngame = \"{}\"\ncolour = \"{}\"\n",
            i + 1,
            g,
            DISC_COLOURS[i % DISC_COLOURS.len()]
        );
    }
    s
}

/// Write a file so a power cut can't leave it half-written: temp file, fsync, rename,
/// then fsync the folder (where the OS allows it).
pub fn write_durable(path: &Path, data: &[u8]) -> Result<()> {
    use std::io::Write;
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = std::path::PathBuf::from(tmp);
    {
        let mut f = std::fs::File::create(&tmp).with_context(|| format!("writing {}", tmp.display()))?;
        f.write_all(data)?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path).with_context(|| format!("renaming to {}", path.display()))?;
    #[cfg(unix)]
    if let Some(dir) = path.parent() {
        if let Ok(d) = std::fs::File::open(dir) {
            let _ = d.sync_all();
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn console_toml_round_trip() {
        let dir = std::env::temp_dir().join(format!("discd-console-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("console.toml");
        let c = ConsoleConfig {
            players: vec![Player {
                name: "Ada \"Q\" Lovelace".into(),
                tag: "04:A1:B2".into(),
                animal: Animal::Bunny,
                colour: "#FFFFFF".into(),
                daily_minutes: 45,
            }],
            discs: vec![Disc { tag: "d1".into(), game: "tetris.gb".into(), colour: "#000000".into() }],
        };
        c.save(&path).unwrap();
        c.save(&path).unwrap(); // second save makes a .bak
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("[[player]]") && text.contains("[[disc]]"));
        let back: ConsoleConfig = toml::from_str(&text).unwrap();
        assert_eq!(back.players[0].name, c.players[0].name);
        assert_eq!(back.players[0].animal, Animal::Bunny);
        assert_eq!(back.players[0].daily_minutes, 45);
        assert_eq!(back.discs[0].game, "tetris.gb");
        assert!(dir.join("console.toml.bak").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_animal_loads_by_name() {
        for (name, a) in [("panda", Animal::Panda), ("bear", Animal::Bear), ("bunny", Animal::Bunny), ("cat", Animal::Cat), ("dog", Animal::Dog), ("bird", Animal::Bird)] {
            let c: ConsoleConfig = toml::from_str(&format!("[[player]]
name = \"A\"
tag = \"t\"
animal = \"{name}\"
")).unwrap();
            assert_eq!(c.players[0].animal, a, "{name}");
        }
    }
}
