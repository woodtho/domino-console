//! discd: the Domino front-end.
//!
//!   discd                 the console: tokens, discs, time limits (keys stand in for readers)
//!   discd play <game> [--player <name>]   straight into one game, no time limit
//!   discd selftest <game> [--core <lib>]  headless save/lift/resume check
//!   discd library [--refresh] [--only <file>]... [--out <dir>]
//!                         fill in each game's year, players, genre and box art (library.toml,
//!                         covers/) from the libretro database; titles and blurbs are kept
//!
//! Paths are relative to the data folder: `$DISCD_DATA`, or `./data`.
//!   cores/   libretro cores (fceumm_libretro.dll, ...)
//!   games/   game files
//!   saves/   per-player save states and battery saves
//!   system/  BIOS files (PS1 can do without)
//!   console.toml  players (tokens) and discs; written with defaults the first time
//!   discd.toml (optional) core option overrides: [core_options] key = "value";
//!              dashboard_port = 8080 (0 = off), dashboard_pin = "1234" (optional)

mod app;
mod console;
mod controllers;
mod core;
mod dashboard;
mod games;
mod gfx;
mod history;
mod hw;
mod glcore;
mod leds;
mod library;
mod libretro;
mod metadata;
mod saves;
mod screens;
mod selftest;
mod session;
mod shelf;
mod weather;
mod zip;
#[cfg(test)]
mod flow_tests;

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub struct Config {
    pub data_dir: PathBuf,
    pub games_dir: PathBuf,
    pub cores_dir: PathBuf,
    pub saves_dir: PathBuf,
    pub system_dir: PathBuf,
    pub player: String,
    pub core_options: HashMap<String, String>,
    /// the parent dashboard's PIN (none: no PIN asked)
    pub dashboard_pin: Option<String>,
    /// the parent dashboard's port (0: dashboard off)
    pub dashboard_port: u16,
    /// NFC readers, LEDs and CEC on the Pi ([hardware] in discd.toml)
    pub hardware: hw::HwConfig,
}

impl Config {
    pub fn dirs(&self, player: &str) -> core::Dirs {
        core::Dirs { system: self.system_dir.clone(), save: self.saves_dir.join(player), username: player.to_string() }
    }
}

#[derive(Deserialize)]
struct ConfigFile {
    #[serde(default)]
    core_options: HashMap<String, String>,
    #[serde(default)]
    dashboard_pin: Option<String>,
    #[serde(default = "default_dashboard_port")]
    dashboard_port: u16,
    #[serde(default)]
    hardware: hw::HwConfig,
}

fn default_dashboard_port() -> u16 {
    8080
}

impl Default for ConfigFile {
    fn default() -> Self {
        ConfigFile {
            core_options: HashMap::new(),
            dashboard_pin: None,
            dashboard_port: default_dashboard_port(),
            hardware: hw::HwConfig::default(),
        }
    }
}

pub struct Game {
    pub path: PathBuf,
    pub core: PathBuf,
}

/// Which core plays which file, by extension.
const CORES: &[(&str, &[&str])] = &[
    ("fceumm", &["nes", "fds", "unf", "unif"]),
    ("snes9x", &["sfc", "smc"]),
    ("gambatte", &["gb", "gbc", "dmg"]),
    ("mgba", &["gba"]),
    ("genesis_plus_gx", &["md", "gen", "smd", "sms", "gg"]),
    ("pcsx_rearmed", &["cue", "chd", "pbp"]),
    ("mupen64plus_next", &["n64", "z64", "v64"]),
];

pub fn core_for(cores_dir: &Path, game: &Path) -> Result<PathBuf> {
    let ext = game.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
    let Some((name, _)) = CORES.iter().find(|(_, exts)| exts.contains(&ext.as_str())) else {
        bail!("no core plays .{ext} files");
    };
    let file = format!("{name}_libretro.{}", std::env::consts::DLL_EXTENSION);
    Ok(cores_dir.join(file))
}

fn main() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let mut args = std::env::args().skip(1);
    let usage = "usage: discd [console] | discd play|selftest <game> [--core <lib>] [--player <name>] [--warmup <frames>] | discd library [--refresh] [--only <file>]... [--out <dir>]";
    let cmd = args.next().unwrap_or_else(|| "console".into());
    if cmd == "library" {
        let data = std::env::var_os("DISCD_DATA").map(PathBuf::from).unwrap_or_else(|| "data".into());
        let rest: Vec<String> = args.collect();
        return metadata::run_cli(&data, &data.join("games"), &rest);
    }
    let mut game_arg = None;
    let mut core_arg = None;
    let mut player = "player1".to_string();
    let mut warmup = selftest::WARMUP_FRAMES;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--core" => core_arg = Some(PathBuf::from(args.next().context("--core needs a path")?)),
            "--player" => player = args.next().context("--player needs a name")?,
            "--warmup" => warmup = args.next().and_then(|n| n.parse().ok()).context("--warmup needs a number of frames")?,
            _ if game_arg.is_none() => game_arg = Some(PathBuf::from(a)),
            _ => bail!("unexpected argument {a}\n{usage}"),
        }
    }

    let data = std::env::var_os("DISCD_DATA").map(PathBuf::from).unwrap_or_else(|| "data".into());
    let file: ConfigFile = match std::fs::read_to_string(data.join("discd.toml")) {
        Ok(s) => toml::from_str(&s).context("reading discd.toml")?,
        Err(_) => ConfigFile::default(),
    };
    let cfg = Config {
        data_dir: data.clone(),
        games_dir: data.join("games"),
        cores_dir: data.join("cores"),
        saves_dir: data.join("saves"),
        system_dir: data.join("system"),
        player,
        core_options: file.core_options,
        dashboard_pin: file.dashboard_pin.filter(|p| !p.trim().is_empty()),
        dashboard_port: file.dashboard_port,
        hardware: file.hardware,
    };
    if cmd == "console" {
        let console = console::ConsoleConfig::load_or_create(&data.join("console.toml"), &cfg.games_dir)?;
        return app::run_console(cfg, console, None);
    }
    if cmd == "screens" {
        let console = console::ConsoleConfig::load_or_create(&data.join("console.toml"), &cfg.games_dir)?;
        let out = game_arg.unwrap_or_else(|| data.join("screens"));
        return app::render_screens(&console, &out);
    }

    let game_arg = game_arg.context(usage)?;
    // a bare file name means one in data/games
    let path = if game_arg.exists() { game_arg } else { data.join("games").join(&game_arg) };
    if !path.exists() {
        bail!("game not found: {}", path.display());
    }
    let core = match core_arg {
        Some(c) => c,
        None => core_for(&cfg.cores_dir, &path)?,
    };
    let game = Game { path, core };

    match cmd.as_str() {
        "play" => {
            // one player, one disc, all day
            let console = console::ConsoleConfig {
                players: vec![console::Player {
                    name: cfg.player.clone(),
                    tag: "auto-token".into(),
                    animal: Default::default(),
                    colour: "#FFE6B8".into(),
                    daily_minutes: 24 * 60,
                }],
                discs: vec![console::Disc {
                    tag: "auto-disc".into(),
                    game: std::path::absolute(&game.path)?.to_string_lossy().into_owned(),
                    colour: "#E8655A".into(),
                }],
            };
            app::run_console(cfg, console, Some(("auto-token".into(), "auto-disc".into())))
        }
        "selftest" => selftest::run(&cfg, &game, warmup),
        _ => bail!("unknown command {cmd}\n{usage}"),
    }
}
