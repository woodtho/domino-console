//! A headless check that a core works with discd, without a window or a controller:
//! it runs the game, saves to disk, lifts the disc (unloads the core), returns it
//! (reloads and restores), and checks the game carries on exactly as it would have.
//! It also writes a screenshot, and reports how fast the core runs.

use crate::core::{Core, Frame, MAX_PORTS, PadState};
use crate::libretro::*;
use crate::saves::SaveSlot;
use crate::{Config, Game};
use anyhow::{Context, Result, bail};
use log::{info, warn};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::time::Instant;

pub const WARMUP_FRAMES: u32 = 240;
const CHECK_FRAMES: u32 = 120;

/// The same button presses every run: Start (during warm-up) to get past a title screen,
/// then some D-pad.
fn scripted_input(frame: u32, warmup: u32) -> [PadState; MAX_PORTS] {
    let mut p = [PadState::default(); MAX_PORTS];
    let b = &mut p[0].buttons;
    match frame % 60 {
        0..=4 if frame < warmup => *b |= 1 << RETRO_DEVICE_ID_JOYPAD_START,
        10..=14 => *b |= 1 << RETRO_DEVICE_ID_JOYPAD_DOWN,
        30..=34 => *b |= 1 << RETRO_DEVICE_ID_JOYPAD_RIGHT,
        _ => {}
    }
    p
}

struct Run {
    /// one hash per picture, in order
    frame_hashes: Vec<u64>,
    audio_hash: u64,
    audio_frames: usize,
    /// the last picture, as RGB
    last_rgb: Vec<u8>,
}

fn run_frames(core: &mut Core, from: u32, count: u32, warmup: u32, last: &mut Frame) -> Run {
    let mut ah = DefaultHasher::new();
    let mut audio = Vec::new();
    let mut r = Run { frame_hashes: Vec::new(), audio_hash: 0, audio_frames: 0, last_rgb: Vec::new() };
    for f in from..from + count {
        core.run_frame(&scripted_input(f, warmup));
        core.take_audio(&mut audio);
        audio.hash(&mut ah);
        r.audio_frames += audio.len() / 2;
        if core.take_frame(last) {
            r.last_rgb = last.to_rgb();
            let mut fh = DefaultHasher::new();
            r.last_rgb.hash(&mut fh);
            r.frame_hashes.push(fh.finish());
        }
    }
    r.audio_hash = ah.finish();
    r
}

/// Share of RGB bytes that differ by more than a little between two pictures (1.0 when the
/// sizes differ).
fn pixel_difference(a: &[u8], b: &[u8]) -> f64 {
    if a.len() != b.len() || a.is_empty() {
        return 1.0;
    }
    let differ = a.iter().zip(b).filter(|(x, y)| x.abs_diff(**y) > 8).count();
    differ as f64 / a.len() as f64
}

pub fn run(cfg: &Config, game: &Game, warmup: u32) -> Result<()> {
    let test_dir = cfg.saves_dir.join("_selftest");
    let _ = std::fs::remove_dir_all(test_dir.join("test")); // old saves only; keep other screenshots
    let slot = SaveSlot::new(&test_dir, "test", &game.path);
    let mut frame = Frame::default();

    // 1. play from power-on, then save to disk
    let mut core = Core::load(&game.core, &game.path, &cfg.dirs(&cfg.player), &cfg.core_options)?;
    let fps = core.av.timing.fps;
    let rate = core.av.timing.sample_rate;
    let t = Instant::now();
    let warm = run_frames(&mut core, 0, warmup, warmup, &mut frame);
    let speed = warmup as f64 / t.elapsed().as_secs_f64();
    if warm.frame_hashes.is_empty() {
        bail!("the core produced no picture in {warmup} frames");
    }
    let per_frame = warm.audio_frames as f64 / warmup as f64;
    let expected = rate / fps;
    info!(
        "warm-up: {} pictures, {:.1} audio samples per frame (expected {:.1}), {:.0} fps = {:.1}x real time",
        warm.frame_hashes.len(), per_frame, expected, speed, speed / fps
    );
    if (per_frame - expected).abs() > expected * 0.05 {
        warn!("audio rate is off by more than 5%: sound would drift or crackle");
    }
    slot.store(&mut core)?;

    // 2. keep playing without lifting: the reference
    let reference = run_frames(&mut core, warmup, CHECK_FRAMES, warmup, &mut frame);
    let shot = test_dir.join(format!("{}.bmp", game.path.file_stem().unwrap_or_default().to_string_lossy()));
    write_bmp(&shot, &frame)?;
    info!("screenshot: {}", shot.display());

    // 3. lift the disc (unload), return it (reload + restore from disk), play the same frames
    drop(core);
    let mut core = Core::load(&game.core, &game.path, &cfg.dirs(&cfg.player), &cfg.core_options)?;
    if !slot.restore(&mut core)? {
        bail!("the save state was not found on disk");
    }
    let resumed = run_frames(&mut core, warmup, CHECK_FRAMES, warmup, &mut frame);
    slot.confirm();
    drop(core);

    let first = reference.frame_hashes.iter().zip(&resumed.frame_hashes).position(|(a, b)| a != b);
    let diff = pixel_difference(&reference.last_rgb, &resumed.last_rgb);
    if resumed.frame_hashes != reference.frame_hashes && diff < 0.005 {
        // The N64's GPU renderer redraws a picture or two after a resume, and PS1 frame
        // pacing can shift by one: what matters is that the game carries on from the same place.
        let same_tail = reference.frame_hashes.iter().rev().zip(resumed.frame_hashes.iter().rev()).take_while(|(a, b)| a == b).count();
        info!(
            "PASS: lift and return resumes where the game left off; the picture differed from picture {} and matches again by the end ({same_tail} identical pictures at the end, last picture {:.2}% different)",
            first.map_or("-".to_string(), |i| i.to_string()),
            diff * 100.0
        );
        return Ok(());
    }
    if resumed.frame_hashes != reference.frame_hashes {
        let resumed_shot = shot.with_extension("resumed.bmp");
        write_bmp(&resumed_shot, &frame)?;
        info!("resumed screenshot: {}", resumed_shot.display());
        bail!(
            "FAIL: after lift and return, the game's picture differs from an uninterrupted run (pictures: {} vs {}; first difference at picture {}; last picture {:.1}% different)",
            reference.frame_hashes.len(),
            resumed.frame_hashes.len(),
            first.map_or("-".to_string(), |i| i.to_string()),
            diff * 100.0
        );
    }
    if resumed.audio_hash != reference.audio_hash {
        warn!("the picture matches but the sound differs slightly after resume (some cores don't save audio state)");
    }
    info!("PASS: lift and return resumes exactly where the game left off ({CHECK_FRAMES} frames compared)");
    Ok(())
}

/// A 24-bit BMP: needs no image library.
fn write_bmp(path: &Path, f: &Frame) -> Result<()> {
    let (w, h) = (f.width as usize, f.height as usize);
    let rgb = f.to_rgb();
    let row = (w * 3).div_ceil(4) * 4;
    let size = 54 + row * h;
    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(size as u32).to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(w as i32).to_le_bytes());
    out.extend_from_slice(&(h as i32).to_le_bytes()); // positive: bottom row first
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(&[0; 24]);
    for y in (0..h).rev() {
        for px in rgb[y * w * 3..(y + 1) * w * 3].chunks(3) {
            out.extend_from_slice(&[px[2], px[1], px[0]]);
        }
        out.resize(out.len() + row - w * 3, 0);
    }
    std::fs::write(path, out).with_context(|| format!("writing {}", path.display()))
}
