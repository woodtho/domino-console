//! What the two LED rings show. They're chained into one 36-LED strip: the 24 around the
//! disc well first, then the 12 around the panda's dish. On the PC this buffer is drawn
//! as a preview; on the Pi it goes out over SPI (brightness capped there, ~30%).

use crate::gfx::{Rgba, palette};
use crate::session::Phase;
use std::f32::consts::TAU;

pub const DISC_LEDS: usize = 24;
pub const TOKEN_LEDS: usize = 12;
pub const ALL_LEDS: usize = DISC_LEDS + TOKEN_LEDS;

const OFF: Rgba = Rgba(0.0, 0.0, 0.0, 1.0);

pub struct LedInput {
    pub phase: Phase,
    pub player_colour: Option<Rgba>,
    pub disc_colour: Option<Rgba>,
    pub time_fraction: f32,
    pub remaining_secs: f64,
    /// seconds since the phase began
    pub phase_secs: f32,
    /// seconds since start
    pub t: f32,
}

/// Brightness of a soft "breathing" pulse, 0..1, `period` seconds long.
fn breathe(t: f32, period: f32) -> f32 {
    0.5 - 0.5 * (t / period * TAU).cos()
}

pub fn frame(i: &LedInput) -> [Rgba; ALL_LEDS] {
    let mut out = [OFF; ALL_LEDS];
    let (disc, token) = out.split_at_mut(DISC_LEDS);
    let player = i.player_colour.unwrap_or(palette::WARM_LIGHT);

    // the disc ring: how much time is left (lit LEDs from the top, clockwise)
    let time_ring = |disc: &mut [Rgba], blink_low: bool| {
        let lit = (i.time_fraction * DISC_LEDS as f32).ceil() as usize;
        let low = i.remaining_secs < 60.0;
        let colour = if low { palette::TIME_LOW } else { palette::TIME_ON };
        let k = if low && blink_low { 0.35 + 0.65 * breathe(i.t, 0.8) } else { 1.0 };
        for (n, led) in disc.iter_mut().enumerate().take(lit.min(DISC_LEDS)) {
            *led = colour.scale(k);
            // the next LED to go out glows softly, so time feels like it's moving
            if n + 1 == lit && !low {
                *led = colour.scale(0.45 + 0.55 * breathe(i.t, 3.0));
            }
        }
    };

    match i.phase {
        Phase::Standby => {}
        Phase::Idle => {
            // a slow dot chases round the dish: "put your token here"
            let pos = (i.t * 0.8 * TOKEN_LEDS as f32) % TOKEN_LEDS as f32;
            for (n, led) in token.iter_mut().enumerate() {
                let d = ((n as f32 - pos).rem_euclid(TOKEN_LEDS as f32)).min(TOKEN_LEDS as f32);
                let tail = (1.0 - d / 4.0).max(0.0);
                *led = palette::WARM_LIGHT.scale(0.15 + 0.85 * tail * tail);
            }
            let k = 0.08 + 0.12 * breathe(i.t, 4.0);
            disc.iter_mut().for_each(|l| *l = palette::WARM_LIGHT.scale(k));
        }
        Phase::NeedToken => {
            // dish flashes to ask for a token first
            let k = if (i.t * 2.0).fract() < 0.5 { 1.0 } else { 0.15 };
            token.iter_mut().for_each(|l| *l = palette::WARM_LIGHT.scale(k));
            let c = i.disc_colour.unwrap_or(palette::WARM_LIGHT);
            disc.iter_mut().for_each(|l| *l = c.scale(0.3));
        }
        Phase::Ready | Phase::Playing => {
            token.iter_mut().for_each(|l| *l = player);
            time_ring(disc, i.phase == Phase::Playing);
        }
        Phase::Paused => {
            token.iter_mut().for_each(|l| *l = player.scale(0.3 + 0.7 * breathe(i.t, 2.5)));
            time_ring(disc, false);
        }
        Phase::Starting => {
            token.iter_mut().for_each(|l| *l = player);
            // a comet spins round the well, in the disc's colour
            let c = i.disc_colour.unwrap_or(palette::WARM_LIGHT);
            let pos = (i.phase_secs * 2.0 * DISC_LEDS as f32) % DISC_LEDS as f32;
            for (n, led) in disc.iter_mut().enumerate() {
                let d = (pos - n as f32).rem_euclid(DISC_LEDS as f32);
                *led = c.scale((1.0 - d / 8.0).max(0.0));
            }
        }
        Phase::UnknownDisc => {
            token.iter_mut().for_each(|l| *l = player);
            let k = if (i.t * 3.0).fract() < 0.5 { 0.8 } else { 0.1 };
            disc.iter_mut().for_each(|l| *l = palette::TIME_LOW.scale(k));
        }
        Phase::TimeUp => {
            // everything fades down over a few seconds, then a faint sleepy glow on the dish
            let fade = (1.0 - i.phase_secs / 4.0).max(0.0);
            disc.iter_mut().for_each(|l| *l = palette::TIME_LOW.scale(0.6 * fade));
            let sleepy = 0.04 + 0.08 * breathe(i.t, 6.0);
            token.iter_mut().for_each(|l| *l = palette::WARM_LIGHT.mix(player, 0.2).scale(fade.max(sleepy)));
        }
    }
    out
}
