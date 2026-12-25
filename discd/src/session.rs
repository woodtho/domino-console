//! What the console is doing: who's playing, which disc is on, the running game, and how
//! much of today's time is left. Fed by reader events (real NFC on the Pi, keys on the PC),
//! a clock tick, and commands from the parent dashboard; knows nothing about SDL.

use crate::Config;
use crate::console::{Animal, ConsoleConfig, Disc, Player};
use crate::core::Core;
use crate::saves::SaveSlot;
use anyhow::{Context, Result};
use log::{error, info, warn};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::Instant;

/// How long the record spins on screen before the game appears.
const START_SECS: f32 = 1.2;
/// Idle this long with no token and the TV goes to standby.
const STANDBY_SECS: f32 = 10.0 * 60.0;
/// Write the time ledger this often while playing.
const LEDGER_SAVE_SECS: f32 = 15.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// No token: invite her to put her token in.
    Idle,
    /// A disc is on the well but no token is in.
    NeedToken,
    /// Token in, no disc: "drop a disc".
    Ready,
    /// The disc isn't one we know, or its game wouldn't start.
    UnknownDisc,
    /// The record spins while the game starts.
    Starting,
    Playing,
    Paused,
    /// Today's time is used up.
    TimeUp,
    /// TV off after a long idle.
    Standby,
}

/// Which reader saw a tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TagKind {
    Token,
    Disc,
}

/// The most recent tag the console didn't know, for the dashboard to assign.
#[derive(Clone, Debug)]
pub struct UnknownTag {
    pub tag: String,
    pub kind: TagKind,
    pub seen: Instant,
}

struct Running {
    core: Core,
    slot: SaveSlot,
    /// seconds of play left before the restored state counts as good (see SaveSlot::confirm)
    confirm_in: f32,
}

/// A restored game that plays this long without crashing has a good save state.
const CONFIRM_RESTORE_SECS: f32 = 8.0;

/// The disc tag of a game started from the dashboard ("Play on the TV"): a disc that
/// exists only in the session, so start, save, resume and the time limit work as for a
/// real one. A real disc or token put down afterwards takes over.
pub const DASHBOARD_DISC: &str = "dashboard";

pub struct Session {
    pub console: ConsoleConfig,
    cfg: Config,
    /// index into console.players of whoever's token is in
    player: Option<usize>,
    /// the tag on the well right now, known or not
    disc_tag: Option<String>,
    /// a token in the slot that isn't assigned yet (it starts once the parent assigns it)
    pending_token: Option<String>,
    game: Option<Running>,
    paused: bool,
    ledger: Option<TimeLedger>,
    starting_left: f32,
    idle_secs: f32,
    standby: bool,
    since_ledger_save: f32,
    pub last_unknown: Option<UnknownTag>,
    /// set when the game's audio rate may have changed (a new core started)
    pub new_game: bool,
    /// the stretch of play going on now, for the history
    stretch: Option<crate::history::Stretch>,
    /// games the children asked for on the game shelf (data/requests.toml)
    requests: crate::library::Requests,
    /// the game started from the dashboard, while `disc_tag` is DASHBOARD_DISC
    dashboard_disc: Option<Disc>,
    /// the player was put in from the dashboard, not by a token: stopping takes them out
    dashboard_player: bool,
    /// the game was paused because the dashboard switched the TV to something else
    paused_for_tv: bool,
}

impl Session {
    pub fn new(cfg: Config, console: ConsoleConfig) -> Session {
        Session {
            console,
            player: None,
            disc_tag: None,
            pending_token: None,
            game: None,
            paused: false,
            ledger: None,
            starting_left: 0.0,
            idle_secs: 0.0,
            standby: false,
            since_ledger_save: 0.0,
            last_unknown: None,
            new_game: false,
            stretch: None,
            requests: crate::library::Requests::load(&cfg.data_dir),
            dashboard_disc: None,
            dashboard_player: false,
            paused_for_tv: false,
            cfg,
        }
    }

    /// Start-up chores: a play stretch cut off by a power cut goes into the history.
    pub fn recover_history(&self) {
        crate::history::recover(&self.cfg.data_dir);
    }

    fn disc_index(&self) -> Option<usize> {
        self.disc_tag.as_deref().and_then(|t| self.console.disc_by_tag(t))
    }

    pub fn phase(&self) -> Phase {
        if self.standby {
            return Phase::Standby;
        }
        if self.player.is_none() {
            return if self.disc_tag.is_none() { Phase::Idle } else { Phase::NeedToken };
        }
        if self.remaining_secs() <= 0.0 {
            return Phase::TimeUp;
        }
        match (&self.disc_tag, self.disc(), &self.game) {
            (None, _, _) => Phase::Ready,
            (Some(_), None, _) | (Some(_), Some(_), None) => Phase::UnknownDisc,
            _ if self.starting_left > 0.0 => Phase::Starting,
            _ if self.paused => Phase::Paused,
            _ => Phase::Playing,
        }
    }

    pub fn player(&self) -> Option<&Player> {
        self.player.map(|i| &self.console.players[i])
    }

    pub fn disc(&self) -> Option<&Disc> {
        if self.disc_tag.as_deref() == Some(DASHBOARD_DISC) {
            return self.dashboard_disc.as_ref();
        }
        self.disc_index().map(|i| &self.console.discs[i])
    }

    /// Whether the game on now was started from the dashboard.
    pub fn from_dashboard(&self) -> bool {
        self.disc_tag.as_deref() == Some(DASHBOARD_DISC)
    }

    pub fn disc_present(&self) -> bool {
        self.disc_tag.is_some()
    }

    /// Seconds of play left today (0 with no player).
    pub fn remaining_secs(&self) -> f64 {
        self.ledger.as_ref().map_or(0.0, |l| l.remaining())
    }

    /// Fraction of today's time left, 0..1.
    pub fn time_fraction(&self) -> f32 {
        self.ledger.as_ref().map_or(0.0, |l| (l.remaining() / l.total().max(1.0)) as f32)
    }

    /// Fraction of the start-up spin done, 0..1.
    pub fn starting_progress(&self) -> f32 {
        1.0 - (self.starting_left / START_SECS).clamp(0.0, 1.0)
    }

    /// The game, when it should run this frame.
    pub fn core_to_run(&mut self) -> Option<&mut Core> {
        if self.phase() == Phase::Playing { self.game.as_mut().map(|g| &mut g.core) } else { None }
    }

    /// Where the console keeps its data (data/).
    pub fn data_dir(&self) -> &std::path::Path {
        &self.cfg.data_dir
    }

    /// The game files a disc can start (in data/games, with a core for them), sorted.
    pub fn game_files(&self) -> Vec<String> {
        let mut games: Vec<String> = std::fs::read_dir(&self.cfg.games_dir)
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .filter(|n| !n.starts_with('.'))
                    .filter(|n| crate::core_for(&self.cfg.cores_dir, std::path::Path::new(n)).is_ok())
                    .collect()
            })
            .unwrap_or_default();
        games.sort();
        games
    }

    /// Whether whoever is playing has asked for this game.
    pub fn requested(&self, game: &str) -> bool {
        self.player().is_some_and(|p| self.requests.has(&p.tag, game))
    }

    /// The game shelf: whoever is playing asks for a game, or takes the request back.
    /// Ok(true) when it's now asked for.
    pub fn toggle_request(&mut self, game: &str) -> Result<bool, String> {
        let Some(p) = self.player().cloned() else { return Err("Nobody's token is in.".into()) };
        let now = self.requests.toggle(&p.tag, &p.name, game)?;
        if let Err(e) = self.requests.save(&self.cfg.data_dir) {
            error!("saving requests: {e:#}");
        }
        info!("{} {} {game}", p.name, if now { "asked for" } else { "no longer wants" });
        Ok(now)
    }

    /// The game, whatever the phase (for drawing its last picture).
    pub fn core(&self) -> Option<&Core> {
        self.game.as_ref().map(|g| &g.core)
    }

    // --- events ---------------------------------------------------------------------

    pub fn token_in(&mut self, tag: &str) {
        let Some(i) = self.console.player_by_tag(tag) else {
            warn!("unknown token {tag}: assign it on the dashboard");
            self.wake_tv();
            self.pending_token = Some(tag.to_string());
            self.last_unknown = Some(UnknownTag { tag: tag.to_string(), kind: TagKind::Token, seen: Instant::now() });
            return;
        };
        self.pending_token = None;
        self.dashboard_player = false; // a real token: it stays until it's taken out
        if self.player == Some(i) {
            return;
        }
        if self.player.is_some() {
            self.token_out();
        }
        self.wake_tv();
        let p = &self.console.players[i];
        self.ledger = Some(TimeLedger::load(self.ledger_path(&p.name), p.daily_minutes));
        self.player = Some(i);
        info!("token in: {} ({:.0} min left today)", p.name, self.remaining_secs() / 60.0);
        self.maybe_start();
    }

    pub fn token_out(&mut self) {
        self.pending_token = None;
        let Some(i) = self.player.take() else { return };
        info!("token out: {}", self.console.players[i].name);
        self.stop_game();
        if let Some(l) = self.ledger.take() {
            l.save();
        }
        self.paused = false;
        self.idle_secs = 0.0;
    }

    pub fn disc_on(&mut self, tag: &str) {
        if self.disc_tag.is_some() {
            self.disc_off();
        }
        self.wake_tv();
        self.disc_tag = Some(tag.to_string());
        match self.console.disc_by_tag(tag) {
            Some(i) => info!("disc on: {}", self.console.discs[i].game),
            None => {
                warn!("unknown disc {tag}: assign it on the dashboard");
                self.last_unknown = Some(UnknownTag { tag: tag.to_string(), kind: TagKind::Disc, seen: Instant::now() });
            }
        }
        self.maybe_start();
    }

    pub fn disc_off(&mut self) {
        if self.disc_tag.is_none() {
            return;
        }
        info!("disc lifted");
        self.stop_game();
        self.disc_tag = None;
        self.dashboard_disc = None;
        self.paused = false;
        self.idle_secs = 0.0;
    }

    /// The pause button.
    pub fn pause_pressed(&mut self) {
        match self.phase() {
            Phase::Playing => {
                self.paused = true;
                self.end_stretch();
            }
            Phase::Paused => self.paused = false,
            _ => {}
        }
    }

    /// Bonus minutes for whoever is playing (negative to take time away).
    pub fn bonus(&mut self, minutes: f64) {
        if let Some(l) = self.ledger.as_mut() {
            l.file.bonus_secs += minutes * 60.0;
            info!("bonus {minutes:+.0} min: {:.1} min left", l.remaining() / 60.0);
            l.save();
        }
        self.maybe_start();
    }

    /// Advance the clocks by `dt` seconds.
    pub fn tick(&mut self, dt: f32) {
        let phase = self.phase();
        if phase == Phase::Idle {
            self.idle_secs += dt;
            if self.idle_secs >= STANDBY_SECS && !self.standby {
                info!("idle: TV to standby");
                // on the Pi: cec-ctl --standby
                self.standby = true;
            }
        }
        if self.starting_left > 0.0 {
            self.starting_left -= dt;
        }
        if phase == Phase::Playing {
            if let Some(l) = self.ledger.as_mut() {
                l.add_used(dt as f64);
                self.since_ledger_save += dt;
                if self.since_ledger_save >= LEDGER_SAVE_SECS {
                    self.since_ledger_save = 0.0;
                    l.save();
                }
            }
            // the history counts the same seconds as the ledger
            if self.stretch.is_none() {
                if let (Some(p), Some(d)) = (self.player(), self.disc()) {
                    self.stretch = Some(crate::history::Stretch::begin(&p.tag, &p.name, &d.game));
                }
            }
            let data_dir = self.cfg.data_dir.clone();
            if let Some(s) = self.stretch.as_mut() {
                s.add(dt as f64, &data_dir);
            }
            if let Some(g) = self.game.as_mut() {
                if g.confirm_in > 0.0 {
                    g.confirm_in -= dt;
                    if g.confirm_in <= 0.0 {
                        g.slot.confirm();
                    }
                }
            }
        } else {
            self.end_stretch();
        }
        // however time ran out (counting down, or the parent taking minutes away),
        // the game saves and stops
        if self.game.is_some() && self.player.is_some() && self.remaining_secs() <= 0.0 {
            info!("time's up for today");
            self.stop_game();
            if let Some(l) = &self.ledger {
                l.save();
            }
        }
    }

    /// Save everything (quitting, or power button).
    pub fn shutdown(&mut self) {
        self.stop_game();
        if let Some(l) = &self.ledger {
            l.save();
        }
    }

    // --- the parent dashboard -------------------------------------------------------

    /// Everything the dashboard shows, as plain data.
    pub fn snapshot(&self) -> Snapshot {
        let active_tag = self.player().map(|p| p.tag.clone());
        let players = self
            .console
            .players
            .iter()
            .map(|p| {
                let active = active_tag.as_deref() == Some(p.tag.as_str());
                let (used, bonus, remaining) = match (&self.ledger, active) {
                    (Some(l), true) => (l.file.used_secs, l.file.bonus_secs, l.remaining()),
                    _ => {
                        let l = TimeLedger::load(self.ledger_path(&p.name), p.daily_minutes);
                        (l.file.used_secs, l.file.bonus_secs, l.remaining())
                    }
                };
                PlayerView {
                    tag: p.tag.clone(),
                    name: p.name.clone(),
                    animal: p.animal,
                    colour: p.colour.clone(),
                    daily_minutes: p.daily_minutes,
                    used_minutes: used / 60.0,
                    bonus_minutes: bonus / 60.0,
                    remaining_minutes: remaining / 60.0,
                    active,
                }
            })
            .collect();
        let discs = self
            .console
            .discs
            .iter()
            .map(|d| DiscView {
                tag: d.tag.clone(),
                game: d.game.clone(),
                colour: d.colour.clone(),
                on_well: self.disc_tag.as_deref() == Some(d.tag.as_str()),
            })
            .collect();
        let games = self.game_files();
        // an unknown tag only matters while nobody has assigned it since
        let last_unknown = self.last_unknown.as_ref().filter(|u| match u.kind {
            TagKind::Token => self.console.player_by_tag(&u.tag).is_none(),
            TagKind::Disc => self.console.disc_by_tag(&u.tag).is_none(),
        });
        Snapshot {
            phase: self.phase(),
            playing: active_tag,
            game: self.game.as_ref().and(self.disc()).map(|d| d.game.clone()),
            game_colour: self.game.as_ref().and(self.disc()).map(|d| d.colour.clone()),
            from_dashboard: self.from_dashboard(),
            players,
            discs,
            games,
            last_unknown: last_unknown.map(|u| UnknownView {
                tag: u.tag.clone(),
                kind: u.kind,
                secs_ago: u.seen.elapsed().as_secs(),
            }),
            open_stretch: self.stretch.as_ref().map(|s| s.snapshot()),
            hw: HwView::default(),
            requests: self.requests.list.clone(),
        }
    }

    /// Carry out one dashboard command. Ok(message) or Err(message), both for the parent.
    pub fn apply(&mut self, cmd: Command) -> Result<String, String> {
        match cmd {
            Command::Bonus { tag, minutes } => {
                if !minutes.is_finite() || minutes.abs() > 24.0 * 60.0 {
                    return Err("That's not a sensible number of minutes.".into());
                }
                let i = self.console.player_by_tag(&tag).ok_or("No such player.")?;
                let name = self.console.players[i].name.clone();
                if self.player == Some(i) {
                    self.bonus(minutes);
                } else {
                    let p = &self.console.players[i];
                    let mut l = TimeLedger::load(self.ledger_path(&p.name), p.daily_minutes);
                    l.file.bonus_secs += minutes * 60.0;
                    l.save();
                }
                Ok(if minutes >= 0.0 {
                    format!("Gave {name} {minutes:.0} more minutes today.")
                } else {
                    format!("Took {:.0} minutes from {name} today.", -minutes)
                })
            }
            Command::Launch { player_tag, game } => self.launch(&player_tag, &game),
            Command::Tv { to } => self.switch_tv(&to),
            Command::StopGame => {
                if !self.from_dashboard() {
                    return Err("No game started from here is on.".into());
                }
                let name = self.player().map(|p| p.name.clone()).unwrap_or_default();
                self.disc_off();
                if self.dashboard_player {
                    self.token_out();
                    self.dashboard_player = false;
                }
                info!("the parent stopped the game from the dashboard");
                Ok(format!("Stopped. {name}'s game is saved, ready to carry on."))
            }
            Command::StopForToday => {
                let Some(i) = self.player else { return Err("Nobody is playing right now.".into()) };
                let name = self.console.players[i].name.clone();
                if let Some(l) = self.ledger.as_mut() {
                    l.file.used_secs = l.total();
                }
                self.stop_game();
                if let Some(l) = &self.ledger {
                    l.save();
                }
                info!("the parent stopped play for today");
                Ok(format!("Stopped. {name}'s game is saved; see you tomorrow."))
            }
            Command::SavePlayer { original_tag, player } => {
                let player = validate_player(player)?;
                let mut console = self.console.clone();
                let old = match &original_tag {
                    Some(t) => Some(console.player_by_tag(t).ok_or("No such player.")?),
                    None => None,
                };
                if console.players.iter().enumerate().any(|(i, p)| Some(i) != old && p.tag.eq_ignore_ascii_case(&player.tag)) {
                    return Err("Another player already uses that token.".into());
                }
                if console.players.iter().enumerate().any(|(i, p)| Some(i) != old && p.name.eq_ignore_ascii_case(&player.name)) {
                    return Err("Another player already has that name.".into());
                }
                if console.discs.iter().any(|d| d.tag.eq_ignore_ascii_case(&player.tag)) {
                    return Err("That tag is a disc already.".into());
                }
                let msg;
                let mut renamed = None;
                match old {
                    Some(i) => {
                        if console.players[i].name != player.name {
                            renamed = Some((console.players[i].name.clone(), player.name.clone()));
                        }
                        msg = format!("Saved {}.", player.name);
                        console.players[i] = player;
                    }
                    None => {
                        msg = format!("Added {}.", player.name);
                        console.players.push(player);
                    }
                }
                self.replace_console(console, renamed)?;
                Ok(msg)
            }
            Command::RemovePlayer { tag } => {
                let mut console = self.console.clone();
                let i = console.player_by_tag(&tag).ok_or("No such player.")?;
                let name = console.players.remove(i).name;
                self.replace_console(console, None)?;
                Ok(format!("Removed {name}. Their saves are kept in saves/{name}."))
            }
            Command::SaveDisc { original_tag, disc } => {
                real_tag(&disc.tag)?;
                let disc = self.validate_disc(disc)?;
                let mut console = self.console.clone();
                let old = match &original_tag {
                    Some(t) => Some(console.disc_by_tag(t).ok_or("No such disc.")?),
                    None => None,
                };
                if console.discs.iter().enumerate().any(|(i, d)| Some(i) != old && d.tag.eq_ignore_ascii_case(&disc.tag)) {
                    return Err("Another disc already uses that tag.".into());
                }
                if console.players.iter().any(|p| p.tag.eq_ignore_ascii_case(&disc.tag)) {
                    return Err("That tag is a player's token already.".into());
                }
                let mut msg = format!("Saved the disc for {}.", disc.game);
                let game = disc.game.clone();
                match old {
                    Some(i) => console.discs[i] = disc,
                    None => console.discs.push(disc),
                }
                self.replace_console(console, None)?;
                // whoever asked for this game has it now
                let askers: Vec<String> =
                    self.requests.list.iter().filter(|r| r.game.eq_ignore_ascii_case(&game)).map(|r| r.player.clone()).collect();
                if self.requests.remove(None, &game) > 0 {
                    if let Err(e) = self.requests.save(&self.cfg.data_dir) {
                        error!("saving requests: {e:#}");
                    }
                    msg += &format!(" That's the game {} asked for.", askers.join(" and "));
                }
                Ok(msg)
            }
            Command::RemoveDisc { tag } => {
                let mut console = self.console.clone();
                let i = console.disc_by_tag(&tag).ok_or("No such disc.")?;
                let game = console.discs.remove(i).game;
                self.replace_console(console, None)?;
                Ok(format!("Removed the disc for {game}."))
            }
            Command::DismissRequest { player_tag, game } => {
                let n = self.requests.remove(player_tag.as_deref(), &game);
                if n == 0 {
                    return Err("That request is already gone.".into());
                }
                self.requests.save(&self.cfg.data_dir).map_err(|e| format!("Couldn't save: {e:#}"))?;
                Ok(format!("Cleared the request for {}.", crate::library::stem(&game)))
            }
            Command::TrashSave { player, file } => self.trash_save(&player, &file),
            Command::TrashGame { file } => self.trash_game(&file),
            Command::Restore { zip } => {
                let r = self.restore(&zip);
                let _ = std::fs::remove_file(&zip);
                r
            }
        }
    }

    /// Move one save file to `data/.trash/<time>/saves/<player>/` (never deleted outright).
    fn trash_save(&mut self, player: &str, file: &str) -> Result<String, String> {
        if !is_plain_name(player) || !is_plain_name(file) {
            return Err("That isn't a save file.".into());
        }
        if !(file.ends_with(".state") || file.ends_with(".srm") || file.ends_with(".state.bad")) {
            return Err("Only save files (.state, .srm) can be removed here.".into());
        }
        let src = self.cfg.saves_dir.join(player).join(file);
        if !src.is_file() {
            return Err("That save is already gone.".into());
        }
        // not the save of the game being played right now
        if let (Some(p), Some(d)) = (self.player(), self.game.as_ref().and(self.disc())) {
            let stem = std::path::Path::new(&d.game).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let file_stem = file.strip_suffix(".state.bad").or_else(|| file.strip_suffix(".state")).or_else(|| file.strip_suffix(".srm"));
            if p.name == player && file_stem == Some(stem.as_str()) {
                return Err(format!("{player} is playing that game right now. Lift the disc first."));
            }
        }
        let dest_dir = self.trash_dir("deleted").join("saves").join(player);
        std::fs::create_dir_all(&dest_dir).map_err(|e| format!("Couldn't make the trash folder: {e}"))?;
        std::fs::rename(&src, dest_dir.join(file)).map_err(|e| format!("Couldn't move the save: {e}"))?;
        info!("moved save {player}/{file} to the trash");
        Ok(format!("Removed {file} from {player}'s saves (kept in the trash folder)."))
    }

    /// Move a game file to `data/.trash/<time>-deleted/games/`. A .cue takes its track
    /// files with it, unless another .cue still uses them. Refused while it's being played.
    fn trash_game(&mut self, file: &str) -> Result<String, String> {
        if !is_plain_name(file) {
            return Err("That isn't a game file.".into());
        }
        let games_dir = self.cfg.games_dir.clone();
        if !games_dir.join(file).is_file() {
            return Err("That game is already gone.".into());
        }
        if let Some(d) = self.game.as_ref().and(self.disc()) {
            if d.game.eq_ignore_ascii_case(file) {
                return Err(format!("{file} is being played right now. Lift its disc first."));
            }
        }
        // tracks still named by another .cue stay
        let mut keep = std::collections::HashSet::new();
        if let Ok(rd) = std::fs::read_dir(&games_dir) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().into_owned();
                if n != file && n.to_ascii_lowercase().ends_with(".cue") {
                    if let Ok(t) = std::fs::read_to_string(e.path()) {
                        keep.extend(crate::games::cue_refs(&t).into_iter().map(|r| r.to_ascii_lowercase()));
                    }
                }
            }
        }
        let files: Vec<PathBuf> = crate::games::game_files(&games_dir, file)
            .into_iter()
            .enumerate()
            .filter(|(i, p)| *i == 0 || !keep.contains(&p.file_name().unwrap_or_default().to_string_lossy().to_ascii_lowercase()))
            .map(|(_, p)| p)
            .collect();
        let dest = self.trash_dir("deleted").join("games");
        std::fs::create_dir_all(&dest).map_err(|e| format!("Couldn't make the trash folder: {e}"))?;
        for f in &files {
            let name = f.file_name().unwrap_or_default();
            std::fs::rename(f, dest.join(name)).map_err(|e| format!("Couldn't move {}: {e}", name.to_string_lossy()))?;
        }
        info!("moved game {file} to the trash ({} files)", files.len());
        let discs = self.console.discs.iter().filter(|d| d.game.eq_ignore_ascii_case(file)).count();
        let mut msg = format!("Removed {file} (kept in the trash folder).");
        if discs > 0 {
            msg += &format!(" {discs} disc{} still point{} to it: give {} another game on this page.",
                if discs == 1 { "" } else { "s" }, if discs == 1 { "s" } else { "" }, if discs == 1 { "it" } else { "them" });
        }
        Ok(msg)
    }

    /// `data/.trash/<YYYY-MM-DD_HHMMSS>-<what>`
    fn trash_dir(&self, what: &str) -> PathBuf {
        let (date, time) = crate::history::now_local();
        self.cfg.data_dir.join(".trash").join(format!("{date}_{}-{what}", time.replace(':', "")))
    }

    /// Restore a backup zip made by the dashboard. Everything it replaces is moved to the
    /// trash first, so a restore can itself be undone by hand.
    fn restore(&mut self, zip: &std::path::Path) -> Result<String, String> {
        if self.game.is_some() {
            return Err("A game is running. Lift the disc first, then restore.".into());
        }
        let bytes = std::fs::read(zip).map_err(|e| format!("Couldn't read the upload: {e}"))?;
        let entries = crate::zip::read(&bytes, 512 * 1024 * 1024).map_err(|e| format!("Not restored: {e}."))?;
        // only the files a backup contains, in the places they belong
        let mut console_text = None;
        for e in &entries {
            let parts: Vec<&str> = e.name.split('/').collect();
            let ok = match parts.as_slice() {
                ["console.toml"] | ["discd.toml"] | ["history.csv"] => true,
                ["saves", player, file] => is_plain_name(player) && is_plain_name(file),
                _ => false,
            };
            if !ok {
                return Err(format!("Not restored: {} doesn't belong in a Domino backup.", e.name));
            }
            if e.name == "console.toml" {
                console_text = Some(String::from_utf8(e.data.clone()).map_err(|_| "Not restored: console.toml isn't text.")?);
            }
        }
        let console_text = console_text.ok_or("Not restored: that zip has no console.toml, so it isn't a Domino backup.")?;
        let console: ConsoleConfig =
            toml::from_str(&console_text).map_err(|e| format!("Not restored: its console.toml can't be read ({e})."))?;

        // unpack next to the data, then swap: anything replaced goes to the trash
        let (date, time) = crate::history::now_local();
        let staging = self.cfg.data_dir.join(format!(".restore-{date}_{}", time.replace(':', "")));
        let _ = std::fs::remove_dir_all(&staging);
        for e in &entries {
            let path = staging.join(&e.name);
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir).map_err(|err| format!("Couldn't unpack: {err}"))?;
            }
            std::fs::write(&path, &e.data).map_err(|err| format!("Couldn't unpack {}: {err}", e.name))?;
        }
        let active = self.player().map(|p| p.tag.clone());
        self.token_out(); // the active player's time is saved before it's replaced
        let trash = self.trash_dir("before-restore");
        std::fs::create_dir_all(&trash).map_err(|e| format!("Couldn't make the trash folder: {e}"))?;
        let has = |n: &str| entries.iter().any(|e| e.name == n || e.name.starts_with(&format!("{n}/")));
        let mut swapped = Vec::new();
        for item in ["saves", "console.toml", "history.csv", "discd.toml"] {
            let live = if item == "saves" { self.cfg.saves_dir.clone() } else { self.cfg.data_dir.join(item) };
            let incoming = staging.join(item);
            if !has(item) && item != "saves" {
                continue;
            }
            if live.exists() {
                std::fs::rename(&live, trash.join(item)).map_err(|e| format!("Couldn't set aside {item}: {e}"))?;
            }
            if incoming.exists() {
                std::fs::rename(&incoming, &live).map_err(|e| format!("Couldn't put {item} in place: {e}"))?;
            } else if item == "saves" {
                let _ = std::fs::create_dir_all(&live);
            }
            swapped.push(item);
        }
        let _ = std::fs::remove_dir_all(&staging);
        self.console = console;
        self.last_unknown = None;
        if let Some(tag) = active {
            if self.console.player_by_tag(&tag).is_some() {
                self.token_in(&tag);
            }
        }
        self.maybe_start();
        let saves = entries.iter().filter(|e| e.name.starts_with("saves/")).count();
        info!("restored a backup: {saves} save files; previous data in {}", trash.display());
        let mut msg = format!(
            "Restored: {} players, {} discs, {saves} save files. The previous data is kept in .trash.",
            self.console.players.len(),
            self.console.discs.len()
        );
        if swapped.contains(&"discd.toml") {
            msg += " Settings from discd.toml take effect after a restart.";
        }
        Ok(msg)
    }

    /// Swap in an edited console.toml: write it, then make the running session agree
    /// with it (the player or disc in use may have changed, gone, or just been assigned).
    fn replace_console(&mut self, console: ConsoleConfig, renamed: Option<(String, String)>) -> Result<String, String> {
        console.save(&self.console_path()).map_err(|e| format!("Couldn't save console.toml: {e:#}"))?;
        let active_tag = self.player().map(|p| p.tag.clone());
        let pending = self.pending_token.clone();
        let game_disc = self.game.as_ref().and(self.disc()).cloned();

        // a removed or renamed active player: take their token out first, so the game and
        // their time are saved under the old name
        let active_gone = active_tag.as_deref().is_some_and(|t| console.player_by_tag(t).is_none());
        let rename_active = renamed.is_some()
            && active_tag.as_deref().is_some_and(|t| {
                console.player_by_tag(t).is_some_and(|i| Some(&console.players[i].name) == renamed.as_ref().map(|r| &r.1))
            });
        if active_gone || rename_active {
            self.token_out();
        }
        // a renamed player keeps their saves and time: their folder moves with them
        if let Some((from, to)) = &renamed {
            let (a, b) = (self.cfg.saves_dir.join(from), self.cfg.saves_dir.join(to));
            if a.exists() && !b.exists() {
                if let Err(e) = std::fs::rename(&a, &b) {
                    error!("moving {} to {}: {e}", a.display(), b.display());
                }
            }
        }
        self.console = console;
        if let Some(tag) = active_tag.as_deref().filter(|_| !active_gone) {
            if rename_active {
                self.token_in(tag);
            } else if let Some(i) = self.console.player_by_tag(tag) {
                self.player = Some(i);
                let daily = self.console.players[i].daily_minutes as f64 * 60.0;
                if let Some(l) = self.ledger.as_mut() {
                    l.daily_secs = daily;
                }
            }
        }
        // the disc on the well
        let now_disc = self.disc().cloned();
        if game_disc.is_some() && now_disc.as_ref().map(|d| (&d.tag, &d.game)) != game_disc.as_ref().map(|d| (&d.tag, &d.game)) {
            self.stop_game();
        }
        // a waiting token or disc that has just been assigned starts now
        if let Some(t) = pending {
            if self.console.player_by_tag(&t).is_some() {
                self.token_in(&t);
            }
        }
        self.maybe_start();
        Ok(String::new())
    }

    /// The dashboard's TV buttons. Leaving the console pauses a game (her time stops);
    /// coming back carries on.
    fn switch_tv(&mut self, to: &str) -> Result<String, String> {
        let pause_note = |s: &mut Session| -> String {
            if s.phase() == Phase::Playing {
                s.pause_pressed();
                s.paused_for_tv = true;
                format!(" {}'s game is paused.", s.player().map(|p| p.name.clone()).unwrap_or_default())
            } else {
                String::new()
            }
        };
        match to {
            "domino" => {
                self.wake_tv();
                crate::hw::cec::wake();
                let mut msg = "The TV is showing Domino.".to_string();
                if std::mem::take(&mut self.paused_for_tv) && self.phase() == Phase::Paused {
                    self.pause_pressed();
                    msg += " The game carries on.";
                }
                info!("the parent switched the TV to the console");
                Ok(msg)
            }
            "off" => {
                let note = pause_note(self);
                crate::hw::cec::standby();
                info!("the parent turned the TV off");
                Ok(format!("TV turned off.{note}"))
            }
            phys => {
                let src = crate::hw::cec::sources().into_iter().find(|s| s.phys == phys).ok_or("That device isn't on the TV any more.")?;
                let note = pause_note(self);
                crate::hw::cec::switch_to(&src.phys);
                info!("the parent switched the TV to {} ({})", src.name, src.phys);
                Ok(format!("The TV switched to {}.{note}", src.name))
            }
        }
    }

    /// Start `game` for the player with `player_tag`, from the dashboard.
    fn launch(&mut self, player_tag: &str, game: &str) -> Result<String, String> {
        let i = self.console.player_by_tag(player_tag).ok_or("Pick who's playing.")?;
        let name = self.console.players[i].name.clone();
        let colour = self.console.players[i].colour.clone();
        let disc = self.validate_disc(Disc { tag: DASHBOARD_DISC.into(), game: game.to_string(), colour })?;
        if self.disc_tag.is_some() && !self.from_dashboard() {
            return Err("A disc is on the console. Lift it off first.".into());
        }
        // whose time it counts against: a token in the slot belongs to someone else
        if let Some(cur) = self.player.filter(|&cur| cur != i) {
            if !self.dashboard_player {
                return Err(format!("{}'s token is in the slot. Take it out first.", self.console.players[cur].name));
            }
        }
        {
            let p = &self.console.players[i];
            let l = TimeLedger::load(self.ledger_path(&p.name), p.daily_minutes);
            if l.remaining() <= 0.0 {
                return Err(format!("{name} has no time left today. Give some minutes first."));
            }
        }
        // another game from here first saves and stops, like swapping discs
        self.disc_off();
        if self.player != Some(i) {
            self.token_in(player_tag);
            self.dashboard_player = true;
        }
        self.wake_tv();
        crate::hw::cec::wake(); // and switch the TV over to the console
        self.paused_for_tv = false;
        self.dashboard_disc = Some(disc);
        self.disc_tag = Some(DASHBOARD_DISC.into());
        info!("the parent started {game} for {name} from the dashboard");
        self.maybe_start();
        if self.game.is_none() {
            let msg = format!("Couldn't start {game}. The console's log has the details.");
            self.disc_off();
            if self.dashboard_player {
                self.token_out();
                self.dashboard_player = false;
            }
            return Err(msg);
        }
        let title = std::path::Path::new(game).file_stem().map_or(game.into(), |s| s.to_string_lossy());
        Ok(format!("Starting {title} for {name} on the TV."))
    }

    fn validate_disc(&self, mut d: Disc) -> Result<Disc, String> {
        d.tag = clean_tag(&d.tag)?;
        d.colour = clean_colour(&d.colour)?;
        if d.game.is_empty() || d.game.contains(['/', '\\']) || d.game.starts_with('.') {
            return Err("Pick a game from the list.".into());
        }
        if !self.cfg.games_dir.join(&d.game).is_file() {
            return Err(format!("{} isn't in the games folder.", d.game));
        }
        if crate::core_for(&self.cfg.cores_dir, std::path::Path::new(&d.game)).is_err() {
            return Err(format!("No core plays {}.", d.game));
        }
        Ok(d)
    }

    fn console_path(&self) -> PathBuf {
        self.cfg.data_dir.join("console.toml")
    }

    fn ledger_path(&self, player: &str) -> PathBuf {
        self.cfg.saves_dir.join(player).join("time.toml")
    }

    // --- internals ------------------------------------------------------------------

    fn wake_tv(&mut self) {
        if self.standby {
            info!("waking the TV");
        }
        // on the Pi: cec-ctl --image-view-on --active-source
        self.standby = false;
        self.idle_secs = 0.0;
    }

    fn maybe_start(&mut self) {
        let (Some(pi), Some(disc)) = (self.player, self.disc()) else { return };
        let disc_game = disc.game.clone();
        if self.game.is_some() || self.remaining_secs() <= 0.0 {
            return;
        }
        let player = self.console.players[pi].name.clone();
        let game = self.cfg.games_dir.join(&disc_game);
        match self.start(&player, &game) {
            Ok(r) => {
                self.game = Some(r);
                self.starting_left = START_SECS;
                self.paused = false;
                self.new_game = true;
            }
            Err(e) => error!("{e:#}"),
        }
    }

    fn start(&self, player: &str, game: &std::path::Path) -> Result<Running> {
        if !game.exists() {
            anyhow::bail!("disc's game is missing: {}", game.display());
        }
        let core_path = crate::core_for(&self.cfg.cores_dir, game)?;
        let mut core = Core::load(&core_path, game, &self.cfg.dirs(player), &self.cfg.core_options)
            .with_context(|| format!("starting {}", game.display()))?;
        info!("{player} is playing {} ({})", game.display(), core.name);
        let slot = SaveSlot::new(&self.cfg.saves_dir, player, game);
        if let Err(e) = slot.restore(&mut core) {
            // a bad save must never stop her playing: set it aside and start fresh
            error!("{e:#}; starting from the beginning");
            slot.set_aside();
            drop(core);
            core = Core::load(&core_path, game, &self.cfg.dirs(player), &self.cfg.core_options)?;
        }
        Ok(Running { core, slot, confirm_in: CONFIRM_RESTORE_SECS })
    }

    /// Write the stretch of play that just ended to the history.
    fn end_stretch(&mut self) {
        if let Some(s) = self.stretch.take() {
            s.finish(&self.cfg.data_dir);
        }
    }

    fn stop_game(&mut self) {
        self.end_stretch();
        if let Some(mut g) = self.game.take() {
            match g.slot.store(&mut g.core) {
                Ok(()) => g.slot.confirm(),
                Err(e) => error!("save failed: {e:#}"),
            }
        }
        self.starting_left = 0.0;
    }
}

/// One folder or file name, with nothing that could lead elsewhere.
fn is_plain_name(n: &str) -> bool {
    !n.is_empty()
        && n.len() <= 128
        && n != "."
        && n != ".."
        && !n.starts_with('.')
        && !n.chars().any(|c| c.is_control() || r#"/\:*?"<>|"#.contains(c))
}

fn clean_tag(tag: &str) -> Result<String, String> {
    let t = tag.trim();
    if t.is_empty() || t.len() > 64 || !t.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '-' | '_')) {
        return Err("A tag ID is letters, digits, ':', '-' or '_' (up to 64).".into());
    }
    Ok(t.to_string())
}

/// A real token or disc can't use the tag reserved for games started from the dashboard.
fn real_tag(tag: &str) -> Result<String, String> {
    let t = clean_tag(tag)?;
    if t.eq_ignore_ascii_case(DASHBOARD_DISC) {
        return Err(format!("\"{DASHBOARD_DISC}\" is kept for games started from this dashboard."));
    }
    Ok(t)
}

fn clean_colour(c: &str) -> Result<String, String> {
    let c = c.trim();
    let hex = c.strip_prefix('#').unwrap_or(c);
    if hex.len() != 6 || !hex.chars().all(|h| h.is_ascii_hexdigit()) {
        return Err("Colours look like #rrggbb.".into());
    }
    Ok(format!("#{}", hex.to_ascii_uppercase()))
}

fn validate_player(mut p: Player) -> Result<Player, String> {
    p.tag = real_tag(&p.tag)?;
    p.colour = clean_colour(&p.colour)?;
    p.name = p.name.trim().to_string();
    // the name is also the folder their saves live in
    if p.name.is_empty() || p.name.chars().count() > 24 {
        return Err("A name is 1 to 24 characters.".into());
    }
    if p.name.starts_with('.') || p.name.starts_with('_') || p.name.chars().any(|c| c.is_control() || r#"/\:*?"<>|"#.contains(c)) {
        return Err(r#"A name can't start with '.' or '_' or contain / \ : * ? " < > |"#.into());
    }
    if p.daily_minutes > 24 * 60 {
        return Err("Daily minutes must be 0 to 1440.".into());
    }
    Ok(p)
}

// --- dashboard data -------------------------------------------------------------------

/// A change the parent asked for on the dashboard.
#[derive(Clone, Debug)]
pub enum Command {
    /// minutes may be negative
    Bonus { tag: String, minutes: f64 },
    StopForToday,
    /// add (original_tag None) or edit a player
    SavePlayer { original_tag: Option<String>, player: Player },
    RemovePlayer { tag: String },
    /// add (original_tag None) or edit a disc
    SaveDisc { original_tag: Option<String>, disc: Disc },
    RemoveDisc { tag: String },
    /// move one save file (`saves/<player>/<file>`) to the trash
    TrashSave { player: String, file: String },
    /// replace saves, console.toml, history (and discd.toml) from an uploaded backup zip
    Restore { zip: PathBuf },
    /// move a game file (and, for a .cue, its tracks) from data/games to the trash
    TrashGame { file: String },
    /// clear a child's request for a game from the game shelf (no tag: everyone's)
    DismissRequest { player_tag: Option<String>, game: String },
    /// "Play on the TV": start a game for a child from the dashboard, as if their token
    /// and a disc for it were put down
    Launch { player_tag: String, game: String },
    /// stop the game started from the dashboard (it saves, like lifting the disc)
    StopGame,
    /// switch the TV's input: "domino", "off", or another HDMI device's physical address
    Tv { to: String },
}

#[derive(Clone, Debug)]
pub struct PlayerView {
    pub tag: String,
    pub name: String,
    pub animal: Animal,
    pub colour: String,
    pub daily_minutes: u32,
    pub used_minutes: f64,
    pub bonus_minutes: f64,
    pub remaining_minutes: f64,
    pub active: bool,
}

#[derive(Clone, Debug)]
pub struct DiscView {
    pub tag: String,
    pub game: String,
    pub colour: String,
    pub on_well: bool,
}

#[derive(Clone, Debug)]
pub struct UnknownView {
    pub tag: String,
    pub kind: TagKind,
    pub secs_ago: u64,
}

/// What the console hardware is doing (filled in by the main loop, which owns it).
#[derive(Clone, Debug, Default)]
pub struct HwView {
    /// the readers and LEDs are running (the Pi with hardware on)
    pub active: bool,
    pub cec: bool,
    /// the latest reader problem and how long ago it was reported
    pub reader_error: Option<(String, u64)>,
}

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub phase: Phase,
    pub playing: Option<String>,
    pub game: Option<String>,
    pub game_colour: Option<String>,
    /// the game on now was started from the dashboard
    pub from_dashboard: bool,
    pub players: Vec<PlayerView>,
    pub discs: Vec<DiscView>,
    pub games: Vec<String>,
    pub last_unknown: Option<UnknownView>,
    /// the stretch of play going on now (not in history.csv yet)
    pub open_stretch: Option<crate::history::Entry>,
    pub hw: HwView,
    /// games the children asked for on the game shelf, oldest first
    pub requests: Vec<crate::library::GameRequest>,
}

impl Default for Snapshot {
    fn default() -> Self {
        Snapshot {
            phase: Phase::Idle,
            playing: None,
            game: None,
            game_colour: None,
            from_dashboard: false,
            players: Vec::new(),
            discs: Vec::new(),
            games: Vec::new(),
            last_unknown: None,
            open_stretch: None,
            hw: HwView::default(),
            requests: Vec::new(),
        }
    }
}

// --- time ledger ----------------------------------------------------------------------

#[derive(Serialize, Deserialize, Default)]
struct TimeFile {
    date: String,
    used_secs: f64,
    bonus_secs: f64,
}

/// Today's play time for one player, kept in `saves/<player>/time.toml`.
struct TimeLedger {
    path: PathBuf,
    file: TimeFile,
    daily_secs: f64,
    checked_date: f32,
}

fn today() -> String {
    jiff::ZonedDateTime::now().date().to_string()
}

impl TimeLedger {
    fn load(path: PathBuf, daily_minutes: u32) -> TimeLedger {
        let mut file: TimeFile =
            std::fs::read_to_string(&path).ok().and_then(|s| toml::from_str(&s).ok()).unwrap_or_default();
        let today = today();
        if file.date != today {
            file = TimeFile { date: today, ..Default::default() };
        }
        TimeLedger { path, file, daily_secs: daily_minutes as f64 * 60.0, checked_date: 0.0 }
    }

    fn total(&self) -> f64 {
        self.daily_secs + self.file.bonus_secs
    }

    fn remaining(&self) -> f64 {
        (self.total() - self.file.used_secs).max(0.0)
    }

    fn add_used(&mut self, secs: f64) {
        self.file.used_secs += secs;
        // a new day brings a fresh allowance, even mid-game
        self.checked_date += secs as f32;
        if self.checked_date > 30.0 {
            self.checked_date = 0.0;
            let today = today();
            if self.file.date != today {
                info!("a new day: time allowance reset");
                self.file = TimeFile { date: today, ..Default::default() };
            }
        }
    }

    fn save(&self) {
        let write = || -> Result<()> {
            if let Some(d) = self.path.parent() {
                std::fs::create_dir_all(d)?;
            }
            let text = toml::to_string(&self.file)?;
            crate::console::write_durable(&self.path, text.as_bytes())?;
            Ok(())
        };
        if let Err(e) = write() {
            error!("saving {}: {e:#}", self.path.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn temp_data(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("discd-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("games")).unwrap();
        std::fs::create_dir_all(d.join("cores")).unwrap();
        std::fs::write(d.join("games").join("tetris.gb"), b"rom").unwrap();
        d
    }

    fn session(data: &std::path::Path) -> Session {
        let cfg = Config {
            data_dir: data.to_path_buf(),
            games_dir: data.join("games"),
            cores_dir: data.join("cores"),
            saves_dir: data.join("saves"),
            system_dir: data.join("system"),
            player: "player1".into(),
            core_options: HashMap::new(),
            dashboard_pin: None,
            dashboard_port: 0,
            hardware: Default::default(),
        };
        let console = ConsoleConfig {
            players: vec![
                Player { name: "Ada".into(), tag: "t1".into(), animal: Animal::Panda, colour: "#FFFFFF".into(), daily_minutes: 30 },
                Player { name: "Bo".into(), tag: "t2".into(), animal: Animal::Bear, colour: "#000000".into(), daily_minutes: 20 },
            ],
            discs: vec![],
        };
        console.save(&data.join("console.toml")).unwrap();
        Session::new(cfg, console)
    }

    fn remaining(s: &Session, tag: &str) -> f64 {
        s.snapshot().players.iter().find(|p| p.tag == tag).unwrap().remaining_minutes
    }

    #[test]
    fn bonus_for_a_player_who_is_not_playing() {
        let d = temp_data("bonus");
        let mut s = session(&d);
        s.token_in("t1");
        assert!((remaining(&s, "t2") - 20.0).abs() < 0.01);
        s.apply(Command::Bonus { tag: "t2".into(), minutes: 15.0 }).unwrap();
        assert!((remaining(&s, "t2") - 35.0).abs() < 0.01);
        // persisted: a fresh session sees it too
        let s2 = session(&d);
        assert!((remaining(&s2, "t2") - 35.0).abs() < 0.01);
        // and the active player is untouched
        assert!((remaining(&s, "t1") - 30.0).abs() < 0.01);
        s.apply(Command::Bonus { tag: "t1".into(), minutes: -10.0 }).unwrap();
        assert!((s.remaining_secs() / 60.0 - 20.0).abs() < 0.01);
        assert!(s.apply(Command::Bonus { tag: "nope".into(), minutes: 5.0 }).is_err());
        assert!(s.apply(Command::Bonus { tag: "t1".into(), minutes: f64::NAN }).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn unknown_tags_are_recorded_and_assignable() {
        let d = temp_data("assign");
        let mut s = session(&d);
        s.disc_on("04:AA:BB");
        let u = s.snapshot().last_unknown.unwrap();
        assert_eq!((u.tag.as_str(), u.kind), ("04:AA:BB", TagKind::Disc));
        s.apply(Command::SaveDisc {
            original_tag: None,
            disc: Disc { tag: "04:AA:BB".into(), game: "tetris.gb".into(), colour: "#e8655a".into() },
        })
        .unwrap();
        let snap = s.snapshot();
        assert!(snap.last_unknown.is_none(), "assigned tags stop showing as new");
        assert_eq!(snap.discs[0].colour, "#E8655A");
        assert!(snap.discs[0].on_well);
        // written to console.toml
        let text = std::fs::read_to_string(d.join("console.toml")).unwrap();
        assert!(text.contains("04:AA:BB") && text.contains("tetris.gb"));
        // games that aren't there, duplicate tags and bad colours are refused
        let bad = |s: &mut Session, tag: &str, game: &str, colour: &str| {
            s.apply(Command::SaveDisc { original_tag: None, disc: Disc { tag: tag.into(), game: game.into(), colour: colour.into() } })
        };
        assert!(bad(&mut s, "x1", "missing.gb", "#000000").is_err());
        assert!(bad(&mut s, "x1", "../tetris.gb", "#000000").is_err());
        assert!(bad(&mut s, "04:aa:bb", "tetris.gb", "#000000").is_err());
        assert!(bad(&mut s, "t1", "tetris.gb", "#000000").is_err());
        assert!(bad(&mut s, "x1", "tetris.gb", "red").is_err());

        // an unknown token waits in the slot, then counts once assigned
        s.token_in("tok-new");
        assert_eq!(s.snapshot().last_unknown.unwrap().kind, TagKind::Token);
        assert!(s.player().is_none());
        s.apply(Command::SavePlayer {
            original_tag: None,
            player: Player { name: "Cy".into(), tag: "tok-new".into(), animal: Animal::Cat, colour: "#123456".into(), daily_minutes: 10 },
        })
        .unwrap();
        assert_eq!(s.player().map(|p| p.name.as_str()), Some("Cy"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn daily_minutes_rename_and_remove() {
        let d = temp_data("edit");
        let mut s = session(&d);
        s.token_in("t1");
        s.apply(Command::Bonus { tag: "t1".into(), minutes: 5.0 }).unwrap();
        let mut ada = s.console.players[0].clone();
        ada.daily_minutes = 45;
        ada.name = "Ada L".into();
        s.apply(Command::SavePlayer { original_tag: Some("t1".into()), player: ada }).unwrap();
        // the active player's allowance follows the edit, and the rename kept their time
        assert!((s.remaining_secs() / 60.0 - 50.0).abs() < 0.01);
        assert_eq!(s.player().unwrap().name, "Ada L");
        assert!(d.join("saves").join("Ada L").join("time.toml").exists());
        // bad names are refused
        let mut evil = s.console.players[1].clone();
        evil.name = "../x".into();
        assert!(s.apply(Command::SavePlayer { original_tag: Some("t2".into()), player: evil }).is_err());
        let mut dup = s.console.players[1].clone();
        dup.name = "ada l".into();
        assert!(s.apply(Command::SavePlayer { original_tag: Some("t2".into()), player: dup }).is_err());
        // removing the active player's token takes them out
        s.apply(Command::RemovePlayer { tag: "t1".into() }).unwrap();
        assert!(s.player().is_none());
        assert_eq!(s.console.players.len(), 1);
        let reread: ConsoleConfig = toml::from_str(&std::fs::read_to_string(d.join("console.toml")).unwrap()).unwrap();
        assert_eq!(reread.players.len(), 1);
        assert!(d.join("console.toml.bak").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn game_requests_from_the_shelf() {
        let d = temp_data("requests");
        let mut s = session(&d);
        assert!(s.toggle_request("tetris.gb").is_err(), "needs a token in");
        s.token_in("t1");
        assert_eq!(s.toggle_request("tetris.gb"), Ok(true));
        assert!(s.requested("tetris.gb"));
        assert_eq!(s.snapshot().requests[0].player, "Ada");
        // persisted
        assert_eq!(session(&d).snapshot().requests.len(), 1);
        // the parent gives it a disc: the request is done
        let msg = s
            .apply(Command::SaveDisc { original_tag: None, disc: Disc { tag: "d1".into(), game: "tetris.gb".into(), colour: "#112233".into() } })
            .unwrap();
        assert!(msg.contains("Ada asked for"), "{msg}");
        assert!(s.snapshot().requests.is_empty());
        // or dismisses it
        s.toggle_request("tetris.gb").unwrap();
        s.apply(Command::DismissRequest { player_tag: Some("t1".into()), game: "tetris.gb".into() }).unwrap();
        assert!(!s.requested("tetris.gb"));
        assert!(s.apply(Command::DismissRequest { player_tag: None, game: "tetris.gb".into() }).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn stop_for_today() {
        let d = temp_data("stop");
        let mut s = session(&d);
        assert!(s.apply(Command::StopForToday).is_err());
        s.token_in("t2");
        s.apply(Command::StopForToday).unwrap();
        assert_eq!(s.phase(), Phase::TimeUp);
        assert!(remaining(&s, "t2") <= 0.0);
        let _ = std::fs::remove_dir_all(&d);
    }

    fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut z = crate::zip::ZipWriter::new();
        for (n, d) in files {
            z.add(n, d, None).unwrap();
        }
        z.finish()
    }

    #[test]
    fn restore_a_backup_and_refuse_bad_ones() {
        let d = temp_data("restore");
        let mut s = session(&d);
        std::fs::create_dir_all(d.join("saves").join("Ada")).unwrap();
        std::fs::write(d.join("saves").join("Ada").join("old.state"), b"old").unwrap();
        // a backup with one player and one save
        let console = b"[[player]]
name = \"Zed\"
tag = \"tz\"
daily_minutes = 45
";
        let good = d.join("good.zip");
        std::fs::write(&good, zip_of(&[("console.toml", console), ("saves/Zed/mario.state", b"zzz"), ("history.csv", b"date,start,end,player_tag,player,game,seconds
")])).unwrap();
        let msg = s.apply(Command::Restore { zip: good.clone() }).unwrap();
        assert!(msg.starts_with("Restored: 1 players"), "{msg}");
        assert!(!good.exists(), "the upload is removed");
        assert_eq!(s.console.players[0].name, "Zed");
        assert_eq!(std::fs::read(d.join("saves").join("Zed").join("mario.state")).unwrap(), b"zzz");
        assert!(!d.join("saves").join("Ada").exists(), "replaced saves are moved away...");
        let trash = std::fs::read_dir(d.join(".trash")).unwrap().next().unwrap().unwrap().path();
        assert!(trash.join("saves").join("Ada").join("old.state").exists(), "...into the trash");
        assert!(trash.join("console.toml").exists());

        // refused: a file outside the backup layout, a traversal, no console.toml, not a zip
        let cases: Vec<(&str, Vec<u8>)> = vec![
            ("outside", zip_of(&[("console.toml", console), ("bin/discd", b"x")])),
            ("deep", zip_of(&[("console.toml", console), ("saves/Zed/sub/x.state", b"x")])),
            ("no console", zip_of(&[("saves/Zed/a.state", b"x")])),
            ("bad toml", zip_of(&[("console.toml", b"[[player]
name=")])),
            ("not a zip", b"hello".to_vec()),
        ];
        for (what, bytes) in cases {
            let f = d.join("bad.zip");
            std::fs::write(&f, bytes).unwrap();
            assert!(s.apply(Command::Restore { zip: f }).is_err(), "{what} should be refused");
        }
        assert_eq!(s.console.players[0].name, "Zed", "a refused restore changes nothing");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn trash_a_save() {
        let d = temp_data("trash");
        let mut s = session(&d);
        let dir = d.join("saves").join("Ada");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("tetris.state"), b"s").unwrap();
        std::fs::write(dir.join("time.toml"), b"").unwrap();
        assert!(s.apply(Command::TrashSave { player: "Ada".into(), file: "time.toml".into() }).is_err(), "only save files");
        assert!(s.apply(Command::TrashSave { player: "..".into(), file: "tetris.state".into() }).is_err());
        assert!(s.apply(Command::TrashSave { player: "Ada".into(), file: "../Ada/tetris.state".into() }).is_err());
        s.apply(Command::TrashSave { player: "Ada".into(), file: "tetris.state".into() }).unwrap();
        assert!(!dir.join("tetris.state").exists());
        assert!(s.apply(Command::TrashSave { player: "Ada".into(), file: "tetris.state".into() }).is_err(), "already gone");
        let _ = std::fs::remove_dir_all(&d);
    }
}
