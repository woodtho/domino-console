//! End-to-end tests of the console flow, the way it runs on the Pi but without the radio:
//! scripted NFC reader polls go through the real debouncer (`hw::readers::Presence`) into
//! the real Session, which loads a real libretro core and game from `data/`, plays frames,
//! saves on lift, resumes on return, and stops when time runs out.
//!
//! Skipped (passes trivially) if the NES core or an NES game isn't in `data/` on this machine.

use crate::Config;
use crate::console::{Animal, ConsoleConfig, Disc, Player};
use crate::core::{MAX_PORTS, PadState};
use crate::hw::readers::{Presence, Role};
use crate::hw::HwEvent;
use crate::session::{Command, Phase, Session};
use std::collections::HashMap;
use std::path::PathBuf;

const TOKEN: &str = "04:A1:B2:C3:D4:E5:01";
const DISC: &str = "04:0D:15:C0:00:00:02";

fn repo_data() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("data")
}

/// The NES game the tests play: the first one in data/games, by name.
fn nes_game(real: &std::path::Path) -> Option<PathBuf> {
    let mut games: Vec<PathBuf> = std::fs::read_dir(real.join("games"))
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("nes")))
        .collect();
    games.sort();
    games.into_iter().next()
}

/// libretro cores are process-wide state, so only one test may have a core loaded at a time.
static ONE_CORE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn one_core() -> std::sync::MutexGuard<'static, ()> {
    ONE_CORE.lock().unwrap_or_else(|e| e.into_inner())
}

/// A temp data folder using the real cores and a copy of an NES game (as test.nes).
fn setup(name: &str) -> Option<(PathBuf, Session)> {
    let real = repo_data();
    let core = real.join("cores").join(format!("fceumm_libretro.{}", std::env::consts::DLL_EXTENSION));
    let rom = nes_game(&real);
    let (true, Some(rom)) = (core.exists(), rom) else {
        eprintln!("skipping: needs {} and an NES game in data/games", core.display());
        return None;
    };
    let d = std::env::temp_dir().join(format!("discd-flow-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("games")).unwrap();
    std::fs::copy(&rom, d.join("games").join("test.nes")).unwrap();
    let cfg = Config {
        data_dir: d.clone(),
        games_dir: d.join("games"),
        cores_dir: real.join("cores"),
        saves_dir: d.join("saves"),
        system_dir: d.join("system"),
        player: "player1".into(),
        core_options: HashMap::new(),
        dashboard_pin: None,
        dashboard_port: 0,
        hardware: Default::default(),
    };
    let console = ConsoleConfig {
        players: vec![Player { name: "Ada".into(), tag: TOKEN.into(), animal: Animal::Panda, colour: "#FFE6B8".into(), daily_minutes: 30 }],
        discs: vec![Disc { tag: DISC.into(), game: "test.nes".into(), colour: "#E8655A".into() }],
    };
    console.save(&d.join("console.toml")).unwrap();
    Some((d, Session::new(cfg, console)))
}

/// One reader poll for each reader, through the debouncers, into the session.
struct Rig {
    token: Presence,
    disc: Presence,
    events: Vec<HwEvent>,
}

impl Rig {
    fn new() -> Rig {
        Rig { token: Presence::default(), disc: Presence::default(), events: vec![] }
    }

    fn poll(&mut self, s: &mut Session, token: Option<&str>, disc: Option<&str>) {
        for (role, presence, read) in [(Role::Token, &mut self.token, token), (Role::Disc, &mut self.disc, disc)] {
            for change in presence.update(read.map(str::to_string)) {
                let ev = role.event(change);
                match &ev {
                    HwEvent::TokenIn(t) => s.token_in(t),
                    HwEvent::TokenOut => s.token_out(),
                    HwEvent::DiscOn(t) => s.disc_on(t),
                    HwEvent::DiscOff => s.disc_off(),
                    HwEvent::ReaderError(_) => {}
                }
                self.events.push(ev);
            }
        }
        s.tick(0.2); // the readers poll at 5 Hz
    }
}

/// Finish the start-up spin, then run `frames` frames of the game.
fn play(s: &mut Session, frames: usize) {
    s.tick(2.0);
    assert_eq!(s.phase(), Phase::Playing);
    let pads = [PadState::default(); MAX_PORTS];
    let mut audio = Vec::new();
    for _ in 0..frames {
        let core = s.core_to_run().expect("a game is running");
        core.run_frame(&pads);
        core.take_audio(&mut audio);
    }
}

#[test]
fn token_disc_lift_return_and_time_up() {
    let _one = one_core();
    let Some((d, mut s)) = setup("flow") else { return };
    let state = d.join("saves").join("Ada").join("test.state");
    let mut rig = Rig::new();

    assert_eq!(s.phase(), Phase::Idle);

    // token in: read three times, arrives once
    for _ in 0..3 {
        rig.poll(&mut s, Some(TOKEN), None);
    }
    assert_eq!(rig.events, vec![HwEvent::TokenIn(TOKEN.into())]);
    assert_eq!(s.phase(), Phase::Ready);

    // disc on: the game loads and plays
    rig.poll(&mut s, Some(TOKEN), Some(DISC));
    assert_eq!(s.phase(), Phase::Starting);
    play(&mut s, 120);

    // one bad read of the disc must not lift it
    rig.poll(&mut s, Some(TOKEN), None);
    rig.poll(&mut s, Some(TOKEN), Some(DISC));
    assert_eq!(s.phase(), Phase::Playing, "a single missed read must not save and unload");

    // lift: three misses, then the game saves and unloads
    assert!(!state.exists());
    for _ in 0..3 {
        rig.poll(&mut s, Some(TOKEN), None);
    }
    assert_eq!(s.phase(), Phase::Ready);
    assert!(state.exists(), "lifting the disc saves");

    // return: resumes from that save
    rig.poll(&mut s, Some(TOKEN), Some(DISC));
    play(&mut s, 30);

    // token out with the disc still on: saves, and the dish asks for a token
    for _ in 0..3 {
        rig.poll(&mut s, None, Some(DISC));
    }
    assert_eq!(s.phase(), Phase::NeedToken);

    // token back: the waiting disc starts by itself
    rig.poll(&mut s, Some(TOKEN), Some(DISC));
    play(&mut s, 30);

    // the parent takes all of today's time away: save, stop, goodnight
    let saved_before = std::fs::metadata(&state).unwrap().modified().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    s.apply(Command::Bonus { tag: TOKEN.into(), minutes: -60.0 }).unwrap();
    s.tick(0.1);
    assert_eq!(s.phase(), Phase::TimeUp);
    assert!(s.core_to_run().is_none());
    assert!(std::fs::metadata(&state).unwrap().modified().unwrap() > saved_before, "time up saves the game");

    s.shutdown();
    let _ = std::fs::remove_dir_all(&d);
}

/// A save state that crashed the game while it was being restored (the console died with
/// the marker still there) is set aside, so the next start plays from the beginning instead
/// of crashing again forever.
#[test]
fn state_that_crashed_on_restore_is_set_aside() {
    let _one = one_core();
    let Some((d, mut s)) = setup("crashguard") else { return };
    let saves = d.join("saves").join("Ada");
    let state = saves.join("test.state");
    let marker = saves.join("test.state.restoring");
    let mut rig = Rig::new();

    // play and lift, so there's a good save state
    for _ in 0..3 {
        rig.poll(&mut s, Some(TOKEN), None);
    }
    rig.poll(&mut s, Some(TOKEN), Some(DISC));
    play(&mut s, 60);
    for _ in 0..3 {
        rig.poll(&mut s, Some(TOKEN), None);
    }
    assert!(state.exists());

    // a normal return: the marker is there while the game settles, then goes
    rig.poll(&mut s, Some(TOKEN), Some(DISC));
    assert!(marker.exists(), "the marker covers the restore");
    play(&mut s, 30);
    s.tick(10.0);
    assert!(!marker.exists(), "a few good seconds confirm the state");

    // lift again, then pretend the console died during the next restore
    for _ in 0..3 {
        rig.poll(&mut s, Some(TOKEN), None);
    }
    std::fs::write(&marker, b"").unwrap();
    rig.poll(&mut s, Some(TOKEN), Some(DISC));
    play(&mut s, 10);
    assert!(!marker.exists());
    assert!(saves.join("test.state.bad").exists(), "the state is kept aside");
    assert!(!state.exists(), "the game started from the beginning");

    s.shutdown();
    let _ = std::fs::remove_dir_all(&d);
}

/// "Play on the TV" from the dashboard: starts a game with no token or disc, counts the
/// child's time, saves on stop, resumes next time, and gives way to a real disc.
#[test]
fn dashboard_launch_plays_saves_and_resumes() {
    let _one = one_core();
    let Some((d, mut s)) = setup("launch") else { return };
    let state = d.join("saves").join("Ada").join("test.state");
    let launch = || Command::Launch { player_tag: TOKEN.into(), game: "test.nes".into() };

    // no token, no disc: the dashboard starts it
    assert!(s.apply(launch()).is_ok());
    assert!(s.from_dashboard());
    assert_eq!(s.player().map(|p| p.name.as_str()), Some("Ada"));
    play(&mut s, 60);
    let left = s.remaining_secs();
    s.tick(5.0);
    assert!(s.remaining_secs() < left, "her time counts down");

    // stop: saved, and nobody is in any more
    assert!(!state.exists());
    assert!(s.apply(Command::StopGame).is_ok());
    assert!(state.exists(), "stopping saves the game");
    assert_eq!(s.phase(), Phase::Idle);
    assert!(s.apply(Command::StopGame).is_err(), "nothing left to stop");

    // again: resumes from that save (the restore marker shows it was restored)
    assert!(s.apply(launch()).is_ok());
    assert!(d.join("saves").join("Ada").join("test.state.restoring").exists());
    play(&mut s, 10);

    // a real disc put down takes over (the dashboard game saves first)
    let saved = std::fs::metadata(&state).unwrap().modified().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    s.disc_on(DISC);
    assert!(!s.from_dashboard());
    assert!(std::fs::metadata(&state).unwrap().modified().unwrap() > saved, "the dashboard game saved before the disc took over");
    assert!(s.apply(launch()).is_err(), "won't launch over a real disc");
    s.disc_off();

    // no time left: refused, with a reason
    s.apply(Command::StopForToday).unwrap();
    s.token_out();
    let e = s.apply(launch()).unwrap_err();
    assert!(e.contains("no time left"), "{e}");

    // an unknown game or player is refused
    assert!(s.apply(Command::Launch { player_tag: TOKEN.into(), game: "nope.nes".into() }).is_err());
    assert!(s.apply(Command::Launch { player_tag: "x".into(), game: "test.nes".into() }).is_err());

    s.shutdown();
    let _ = std::fs::remove_dir_all(&d);
}

/// A real token in the slot belongs to that child: the dashboard can't start a game on
/// someone else's time.
#[test]
fn dashboard_launch_respects_a_token_in_the_slot() {
    let _one = one_core();
    let Some((d, mut s)) = setup("launchtoken") else { return };
    let mut console = s.console.clone();
    console.players.push(Player { name: "Bo".into(), tag: "04:00:00:00:00:00:09".into(), animal: Animal::Bunny, colour: "#FFE6B8".into(), daily_minutes: 30 });
    s.apply(Command::SavePlayer { original_tag: None, player: console.players[1].clone() }).unwrap();
    s.token_in(TOKEN);
    let e = s.apply(Command::Launch { player_tag: "04:00:00:00:00:00:09".into(), game: "test.nes".into() }).unwrap_err();
    assert!(e.contains("token is in the slot"), "{e}");
    // for the child whose token it is, it's fine, and stopping leaves her token in
    assert!(s.apply(Command::Launch { player_tag: TOKEN.into(), game: "test.nes".into() }).is_ok());
    play(&mut s, 10);
    s.apply(Command::StopGame).unwrap();
    assert_eq!(s.phase(), Phase::Ready, "her real token is still in");
    s.shutdown();
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn unknown_disc_does_not_start_anything() {
    let _one = one_core();
    let Some((d, mut s)) = setup("unknown") else { return };
    let mut rig = Rig::new();
    rig.poll(&mut s, Some(TOKEN), Some("04:FF:FF:FF:FF:FF:FF"));
    assert_eq!(s.phase(), Phase::UnknownDisc);
    assert!(s.core_to_run().is_none());
    let _ = std::fs::remove_dir_all(&d);
}
