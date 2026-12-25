//! The console's screens: the panda's quiet home, in black and white like the console.
//!
//! Every screen is the same calm room at a different moment. Warm white walls above, the
//! case's near-black below, greys in between; the only warmth is light (the lamp, the
//! fairy lights, a faint sky) and the only saturated colour is the game art on the discs.
//! Her animal sits on its cushion; the record player on the cabinet is the disc well; a
//! string of 24 fairy lights across the wall is today's time (the same count and colour as
//! the LED ring on the console). The window follows the real time of day, and when time is
//! up it's night, the lamp is off and her animal is asleep under a blanket.
//!
//! The animals are drawn exactly as the printed tokens are (cad/style.py): same
//! proportions, same black and white. Everything is laid out on a 1280 x 720 stage,
//! scaled to the screen's height and centred; walls and floor stretch to fill wider screens.

use crate::console::{Animal, Player, colour};
use crate::gfx::{Painter, Rgba, palette as pal};
use crate::leds::{self, DISC_LEDS, TOKEN_LEDS};
use crate::session::Phase;
use crate::weather::{Sky, WeatherNow};
use std::f32::consts::{PI, TAU};

pub struct Ctx<'a> {
    pub t: f32,
    pub phase_secs: f32,
    pub player: Option<&'a Player>,
    pub disc_colour: Option<Rgba>,
    pub time_fraction: f32,
    pub remaining_secs: f64,
    pub starting_progress: f32,
    /// local time of day, 0..24, for the sky outside the window
    pub hour: f32,
    /// the colours of her discs, for the record shelf
    pub shelf: &'a [Rgba],
    /// the weather outside (None until the first fetch, or with no location set)
    pub weather: Option<&'a crate::weather::WeatherNow>,
    /// the local time, already formatted for the home screen ("4:52 PM" or "16:52")
    pub clock: &'a str,
}

/// The stage: 1280 x 720 units, scaled to the screen height and centred.
#[derive(Clone, Copy)]
pub(crate) struct St {
    ox: f32,
    u: f32,
}

impl St {
    pub(crate) fn new(p: &Painter) -> St {
        let u = p.u();
        St { ox: (p.w - 1280.0 * u) / 2.0, u }
    }
    fn x(&self, v: f32) -> f32 {
        self.ox + v * self.u
    }
    fn y(&self, v: f32) -> f32 {
        v * self.u
    }
    fn d(&self, v: f32) -> f32 {
        v * self.u
    }
}

fn ease_in_out(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// 0..1, a slow soft pulse `period` seconds long.
fn breathe(t: f32, period: f32) -> f32 {
    0.5 - 0.5 * (t / period * TAU).cos()
}

/// How light it is outside: 1 by day, 0 at night, easing through dawn and dusk.
fn daylight(hour: f32) -> f32 {
    match hour {
        h if h < 5.0 => 0.0,
        h if h < 7.5 => (h - 5.0) / 2.5,
        h if h < 17.5 => 1.0,
        h if h < 20.5 => 1.0 - (h - 17.5) / 3.0,
        _ => 0.0,
    }
}

/// How warm the sky is: peaks at sunrise and sunset.
fn golden(hour: f32) -> f32 {
    let dusk = 1.0 - ((hour - 18.6).abs() / 1.6).min(1.0);
    let dawn = 1.0 - ((hour - 6.3).abs() / 1.3).min(1.0);
    dusk.max(dawn)
}

/// The fixed spots in the room.
const CUSHION: (f32, f32) = (610.0, 584.0);
const PLATTER: (f32, f32) = (925.0, 360.0);
const PLATTER_R: f32 = 100.0;
const SQUASH: f32 = 0.17;
const ANIMAL_S: f32 = 62.0;
/// The lower wall's top edge and the floor line.
const DADO: f32 = 392.0;
const FLOOR_Y: f32 = 500.0;

/// The colour the room is dimmed with at night: a deep neutral slate.
const NIGHT_TINT: Rgba = Rgba::hex(0x0E111A);
/// What unlit things fade to in the dark (bulbs, wire).
const DARK: Rgba = Rgba::hex(0x262932);
/// Words and z's at night: a warm white, like the night light.
const WARM_WHITE: Rgba = Rgba::hex(0xFCEFD6);
/// A light keyline round her animal, so black fur reads against the dark lower wall.
const KEYLINE: Rgba = Rgba::hex(0xE9E6E0);
/// The window's glass: x, y, width, height on the stage.
const WINDOW: (f32, f32, f32, f32) = (110.0, 70.0, 280.0, 260.0);
/// Weather colours: overcast and storm skies, cloud at night, snow on the ground.
const OVERCAST: Rgba = Rgba::hex(0x59616C);
const OVERCAST_TOP: Rgba = Rgba::hex(0xC3C8CC);
const OVERCAST_LOW: Rgba = Rgba::hex(0xDADDDF);
const STORM_TOP: Rgba = Rgba::hex(0x8C939A);
const STORM_LOW: Rgba = Rgba::hex(0xB2B7BC);
const NIGHT_CLOUD: Rgba = Rgba::hex(0x2E3139);
const NIGHT_CLOUD_LOW: Rgba = Rgba::hex(0x3A3D45);
const SNOW_GROUND: Rgba = Rgba::hex(0xF3F4F4);
/// The sun in the weather glyph: the one warm thing on the plaque.
const SUN: Rgba = Rgba::hex(0xF2B54A);

/// The weather, simplified for drawing (all zero with no reading).
#[derive(Clone, Copy, Default)]
struct Wx {
    /// 0 clear .. 1 fully overcast
    cloud: f32,
    /// how much sunshine reaches the floor, 0..1
    sun: f32,
    rain: f32,
    snow: f32,
    fog: f32,
    /// 0..1 from the wind speed
    wind: f32,
    /// snowing and cold enough to lie: hills, tree and window ledge go white
    white: bool,
    thunder: bool,
}

impl Wx {
    fn of(c: &Ctx) -> Wx {
        let Some(w) = c.weather else { return Wx { sun: 1.0, ..Default::default() } };
        let i = w.intensity.clamp(0.0, 1.0);
        let (cloud, rain, snow, fog, thunder) = match w.sky {
            Sky::Clear => (0.0, 0.0, 0.0, 0.0, false),
            Sky::PartlyCloudy => (0.35, 0.0, 0.0, 0.0, false),
            Sky::Cloudy => (0.8, 0.0, 0.0, 0.0, false),
            Sky::Fog => (0.7, 0.0, 0.0, 1.0, false),
            Sky::Drizzle => (0.85, 0.2 + 0.25 * i, 0.0, 0.0, false),
            Sky::Rain => (0.9, 0.45 + 0.4 * i, 0.0, 0.0, false),
            Sky::HeavyRain => (1.0, 0.85 + 0.15 * i, 0.0, 0.0, false),
            Sky::Snow => (0.85, 0.0, 0.4 + 0.4 * i, 0.0, false),
            Sky::HeavySnow => (1.0, 0.0, 0.85 + 0.15 * i, 0.0, false),
            Sky::Thunder => (1.0, 0.75 + 0.25 * i, 0.0, 0.0, true),
        };
        let temp_c = if w.unit == 'F' { (w.temp - 32.0) * 5.0 / 9.0 } else { w.temp };
        let sun = match w.sky {
            Sky::Clear => 1.0,
            Sky::PartlyCloudy => 0.6,
            _ => 0.0,
        };
        Wx {
            cloud,
            sun,
            rain,
            snow,
            fog,
            wind: (w.wind_kmh / 45.0).clamp(0.0, 1.0),
            white: snow > 0.0 && temp_c <= 1.0,
            thunder,
        }
    }
}

/// Light and mood for one drawing of the room.
#[derive(Clone, Copy)]
struct Light {
    day: f32,
    gold: f32,
    /// darkness laid over the room before her animal is drawn...
    pre: f32,
    /// ...and over everything after, so the room ends up deep and the animal gently lit
    post: f32,
    lamp: f32,
    bedtime: bool,
    /// the weather outside, simplified for drawing
    wx: Wx,
}

impl Light {
    /// `room` = how dark the room ends up, `animal` = how dark her animal ends up.
    fn split(room: f32, animal: f32) -> (f32, f32) {
        (1.0 - (1.0 - room) / (1.0 - animal), animal)
    }
    fn now(c: &Ctx) -> Light {
        let wx = Wx::of(c);
        let mut day = daylight(c.hour);
        if let Some(w) = c.weather {
            // the weather service knows when the sun really sets where we are
            day = if w.is_day { day.max(0.75) } else { day.min(0.12) };
        }
        let night = 1.0 - day;
        let (pre, post) = Light::split(night * 0.84, night * 0.40);
        // on a grey day the lamp is on a little
        let lamp = (0.35 + 0.65 * night + 0.30 * wx.cloud * day).min(1.0);
        Light { day, gold: golden(c.hour) * (1.0 - wx.cloud), pre, post, lamp, bedtime: false, wx }
    }
    fn bedtime(c: &Ctx) -> Light {
        let (pre, post) = Light::split(0.91, 0.42);
        Light { day: 0.0, gold: 0.0, pre, post, lamp: 0.0, bedtime: true, wx: Wx::of(c) }
    }
    /// How dark the room is in the end.
    fn total(&self) -> f32 {
        1.0 - (1.0 - self.pre) * (1.0 - self.post)
    }
}

/// Darken the room (not yet her animal) for evening and night.
fn pre_dim(p: &mut Painter, light: Light) {
    // a grey day: the room is a little cooler and dimmer
    let gloom = light.day * light.wx.cloud * 0.14;
    if gloom > 0.0 {
        p.fill(OVERCAST.alpha(gloom));
    }
    if light.pre > 0.0 {
        p.fill(NIGHT_TINT.alpha(light.pre));
    }
}

/// What's on the record player.
#[derive(Clone, Copy, Default)]
struct Deck {
    record: Option<(Rgba, f32)>, // label colour, spin angle
    unknown: bool,
    arm: f32,  // tonearm: 0 = resting, 1 = on the record
    glow: f32, // the empty platter glows softly, inviting a disc
    shake: f32,
    playing_light: bool,
}

/// A full screen for every phase except Playing and Paused (those show the game).
pub fn draw(p: &mut Painter, phase: Phase, c: &Ctx) {
    match phase {
        Phase::Standby => p.fill(Rgba(0.0, 0.0, 0.0, 1.0)),
        Phase::Idle => idle(p, c),
        Phase::NeedToken => need_token(p, c),
        Phase::Ready => ready(p, c, false),
        Phase::UnknownDisc => ready(p, c, true),
        Phase::Starting => starting(p, c),
        Phase::TimeUp => time_up(p, c),
        Phase::Playing | Phase::Paused => {}
    }
}

fn idle(p: &mut Painter, c: &Ctx) {
    let st = St::new(p);
    let light = Light::now(c);
    room(p, st, c, light, Deck::default());
    pre_dim(p, light);
    // her spot on the cushion waits, glowing faintly
    let (cx, cy) = CUSHION;
    let k = breathe(c.t, 5.0);
    p.glow(st.x(cx), st.y(cy - 8.0), st.d(170.0), st.d(60.0), pal::WARM_LIGHT.alpha(0.22 + 0.2 * k));
    animal(p, st, Animal::Panda, cx, cy, ANIMAL_S, c.t, Mood::Ghost(pal::WHITE.alpha(0.28 + 0.22 * k)), 0.0, None, light.pre);
    finish(p, st, c, light, 0.0);
    home_info(p, st, c, light, false);
}

fn need_token(p: &mut Painter, c: &Ctx) {
    let st = St::new(p);
    let light = Light::now(c);
    let label = c.disc_colour.unwrap_or(pal::GREY_LIGHT);
    room(p, st, c, light, Deck { record: Some((label, 0.0)), ..Default::default() });
    pre_dim(p, light);
    // the disc is waiting; her spot calls a little more clearly
    let (cx, cy) = CUSHION;
    let k = breathe(c.t, 1.8);
    p.glow(st.x(cx), st.y(cy - 8.0), st.d(180.0), st.d(64.0), pal::WARM_LIGHT.alpha(0.28 + 0.35 * k));
    animal(p, st, Animal::Panda, cx, cy, ANIMAL_S, c.t, Mood::Ghost(pal::WHITE.alpha(0.3 + 0.4 * k)), 0.0, None, light.pre);
    finish(p, st, c, light, 0.0);
    home_info(p, st, c, light, false);
}

fn ready(p: &mut Painter, c: &Ctx, unknown: bool) {
    let st = St::new(p);
    let light = Light::now(c);
    let deck = if unknown {
        let shake = (c.t * 26.0).sin() * 4.0 * (1.0 - (c.phase_secs % 2.0 / 0.6).min(1.0));
        Deck { record: Some((pal::GREY_LIGHT, 0.0)), unknown: true, shake, ..Default::default() }
    } else {
        Deck { glow: 0.5 + 0.5 * breathe(c.t, 3.5), ..Default::default() }
    };
    room(p, st, c, light, deck);
    pre_dim(p, light);

    if !unknown {
        // a faint record drifts down onto the platter: "a disc goes here"
        let k = (c.t % 4.0) / 4.0;
        let drop = ease_in_out(k / 0.65);
        let a = if k < 0.65 { (k / 0.15).min(1.0) } else { 1.0 - (k - 0.65) / 0.35 };
        let (px, py) = PLATTER;
        record(p, st.x(px), st.y(py - 60.0 + drop * 60.0), st.d(PLATTER_R), SQUASH, pal::PLINTH, 0.0, 0.25 * a, false);
    }

    if let Some(pl) = c.player {
        let (cx, cy) = CUSHION;
        let wave = if c.phase_secs < 2.2 { 1.0 } else { 0.0 };
        let mood = if unknown { Mood::Puzzled } else { Mood::Awake { look: 0.8 } };
        animal(p, st, pl.animal, cx, cy, ANIMAL_S, c.t, mood, wave, Some(colour(&pl.colour)), light.pre);
        name_sign(p, st, &pl.name, colour(&pl.colour));
        if unknown {
            thought(p, st, cx + 95.0, cy - 236.0, "?", c.t);
        }
    }
    finish(p, st, c, light, c.time_fraction);
    home_info(p, st, c, light, false);
}

fn starting(p: &mut Painter, c: &Ctx) {
    let st = St::new(p);
    let light = Light::now(c);
    let k = c.starting_progress;
    let label = c.disc_colour.unwrap_or(pal::GREY_LIGHT);
    let angle = k * k * 7.0 * TAU;
    let deck = Deck {
        record: Some((label, angle)),
        arm: ease_in_out((k - 0.08) / 0.27),
        playing_light: k > 0.3,
        ..Default::default()
    };
    room(p, st, c, light, deck);
    pre_dim(p, light);
    if let Some(pl) = c.player {
        let (cx, cy) = CUSHION;
        animal(p, st, pl.animal, cx, cy, ANIMAL_S, c.t, Mood::Awake { look: 1.0 }, 0.0, Some(colour(&pl.colour)), light.pre);
        name_sign(p, st, &pl.name, colour(&pl.colour));
    }
    // little notes float up from the record
    let (px, py) = PLATTER;
    for i in 0..4 {
        let nk = ((k - 0.22 - i as f32 * 0.09) / 0.5).clamp(0.0, 1.0);
        if nk > 0.0 && nk < 1.0 {
            let x = px - 40.0 + i as f32 * 30.0 + (nk * 7.0 + i as f32).sin() * 12.0;
            let y = py - 30.0 - nk * 170.0;
            note(p, st.x(x), st.y(y), st.d(15.0), pal::INK.alpha((1.0 - nk) * 0.75));
        }
    }
    finish(p, st, c, light, c.time_fraction);

    // then we lean in: the record turns to face us and fills the screen
    let z = ease_in_out((k - 0.55) / 0.4);
    if z > 0.0 {
        let cx = st.x(px) + (p.w / 2.0 - st.x(px)) * z;
        let cy = st.y(py) + (p.h / 2.0 - st.y(py)) * z;
        let r = st.d(PLATTER_R) + (p.w.max(p.h) * 0.75 - st.d(PLATTER_R)) * z;
        let squash = SQUASH + (1.0 - SQUASH) * z;
        p.fill(pal::INK.alpha(z * 0.55));
        record(p, cx, cy, r, squash, label, angle, 1.0, false);
    }
    let black = ((k - 0.85) / 0.15).clamp(0.0, 1.0);
    p.fill(Rgba(0.0, 0.0, 0.0, black));
}

fn time_up(p: &mut Painter, c: &Ctx) {
    let st = St::new(p);
    let light = Light::bedtime(c);
    room(p, st, c, light, Deck { record: c.disc_colour.map(|l| (l, 0.0)), ..Default::default() });
    // the room goes deep first; her animal, by the night light, stays gently lit
    pre_dim(p, light);
    if let Some(pl) = c.player {
        let (cx, cy) = CUSHION;
        animal(p, st, pl.animal, cx, cy, ANIMAL_S, c.t, Mood::Asleep, 0.0, Some(colour(&pl.colour)), light.pre);
    }
    finish(p, st, c, light, 0.0);
    home_info(p, st, c, light, true);
    if c.player.is_some() {
        let (cx, cy) = CUSHION;
        for i in 0..3 {
            let k = (c.t * 0.25 + i as f32 / 3.0) % 1.0;
            let x = cx + 70.0 + k * 70.0 + (k * 5.0).sin() * 8.0;
            let y = cy - 200.0 - k * 120.0;
            p.text("z", st.x(x), st.y(y), st.d(22.0 + 22.0 * k), WARM_WHITE.alpha((1.0 - k) * 0.85));
        }
    }
    let a = (c.phase_secs / 2.0).min(1.0);
    p.text("See you tomorrow", st.x(640.0), st.y(215.0), st.d(40.0), WARM_WHITE.alpha(a * 0.95));
}

// --- the room -------------------------------------------------------------------------

fn room(p: &mut Painter, st: St, c: &Ctx, light: Light, deck: Deck) {
    // walls: warm white above, the case's near-black below
    p.vgrad(0.0, 0.0, p.w, st.y(DADO), pal::WALL_SHADE, pal::WALL);
    window(p, st, c, light);
    curtains(p, st, c.t);
    wall_clock(p, st, c);
    p.rect(0.0, st.y(DADO), p.w, st.y(FLOOR_Y) - st.y(DADO), pal::WAINSCOT);
    p.rect(0.0, st.y(DADO), p.w, st.d(6.0), pal::WAINSCOT_RAIL);
    // floor
    p.rect(0.0, st.y(FLOOR_Y), p.w, st.d(10.0), pal::BASEBOARD);
    p.rect(0.0, st.y(FLOOR_Y + 10.0), p.w, p.h - st.y(FLOOR_Y + 10.0), pal::FLOOR);
    for i in 0..5 {
        let y = 548.0 + i as f32 * 40.0;
        p.rect(0.0, st.y(y), p.w, st.d(1.5), pal::FLOOR_LINE);
    }
    sunbeam(p, st, light);
    // rug: a soft oval, no pattern but one fine inner line
    p.ellipse(st.x(620.0), st.y(642.0), st.d(430.0), st.d(60.0), pal::RUG_EDGE);
    p.ellipse(st.x(620.0), st.y(642.0), st.d(418.0), st.d(55.0), pal::RUG);
    p.ring_ellipse(st.x(620.0), st.y(642.0), st.d(372.0), st.d(375.0), 47.0 / 373.5, pal::RUG_EDGE);

    shelf(p, st, c);
    floor_lamp(p, st, light);
    plant(p, st, c.t);
    cabinet(p, st, deck);
    cushion(p, st);
}

/// After her animal is drawn: the rest of the darkness, then the light sources on top:
/// the window (sky and moon), the lamp or the night light, and the fairy lights.
fn finish(p: &mut Painter, st: St, c: &Ctx, light: Light, time_fraction: f32) {
    if light.post > 0.0 {
        p.fill(NIGHT_TINT.alpha(light.post));
    }
    if light.gold > 0.0 && light.day > 0.0 {
        // the low sun warms the room a little at dawn and dusk
        p.fill(pal::WARM_LIGHT.alpha(0.10 * light.gold * light.day));
    }
    if light.total() > 0.2 {
        window_glass(p, st, c, light, light.total());
    }
    lights(p, st, c, light);
    fairy_lights(p, st, c, light, time_fraction);
}

/// The lamp's warm pools in the evening; at bedtime, moonlight and a little night light.
fn lights(p: &mut Painter, st: St, c: &Ctx, light: Light) {
    if light.lamp > 0.0 {
        let a = light.lamp;
        p.glow(st.x(1215.0), st.y(330.0), st.d(560.0), st.d(420.0), pal::WARM_LIGHT.alpha(0.20 * a));
        p.glow(st.x(1215.0), st.y(275.0), st.d(170.0), st.d(110.0), pal::WARM_LIGHT.alpha(0.40 * a));
        p.glow(st.x(1120.0), st.y(615.0), st.d(360.0), st.d(70.0), pal::WARM_LIGHT.alpha(0.30 * a));
        let shade = pal::LAMP_SHADE.mix(pal::WARM_LIGHT, 0.5).alpha(a.max(0.4));
        p.quad([(st.x(1180.0), st.y(190.0)), (st.x(1250.0), st.y(190.0)), (st.x(1268.0), st.y(258.0)), (st.x(1162.0), st.y(258.0))], shade);
        p.ellipse(st.x(1215.0), st.y(257.0), st.d(52.0), st.d(6.0), pal::WARM_LIGHT.alpha(0.95 * a.max(0.5)));
        // a little of the lamp's warmth reaches her
        let (cx, cy) = CUSHION;
        p.glow(st.x(cx + 40.0), st.y(cy - 120.0), st.d(260.0), st.d(200.0), pal::WARM_LIGHT.alpha(0.07 * a * (1.0 - light.day)));
    }
    if light.total() > 0.2 {
        // moonlight falls through the window onto the floor
        let moon = pal::MOON.mix(pal::SKY_DAY_TOP, 0.4);
        let a = light.total() * (1.0 - light.wx.cloud);
        p.clip(Some((0.0, st.y(FLOOR_Y + 10.0), p.w, p.h)));
        for (inset, alpha) in [(0.0, 0.025), (30.0, 0.03), (60.0, 0.035)] {
            p.quad(
                [
                    (st.x(130.0 + inset), st.y(330.0)),
                    (st.x(380.0 - inset), st.y(330.0)),
                    (st.x(720.0 - inset), st.y(700.0)),
                    (st.x(400.0 + inset), st.y(700.0)),
                ],
                moon.alpha(alpha * a),
            );
        }
        p.clip(None);
    }
    if light.bedtime {
        // the night light by the skirting board, softly lighting her
        let (nx, ny) = (735.0, FLOOR_Y - 3.0);
        p.glow(st.x(nx), st.y(ny), st.d(300.0), st.d(210.0), pal::WARM_LIGHT.alpha(0.26));
        p.glow(st.x(nx), st.y(ny), st.d(120.0), st.d(85.0), pal::WARM_LIGHT.alpha(0.50));
        let (cx, cy) = CUSHION;
        p.glow(st.x(cx + 30.0), st.y(cy - 110.0), st.d(190.0), st.d(170.0), pal::WARM_LIGHT.alpha(0.10));
        p.rounded(st.x(nx - 8.0), st.y(ny - 9.0), st.d(16.0), st.d(18.0), st.d(5.0), WARM_WHITE);
        let _ = c;
    }
}

impl Painter {
    /// An outline ellipse (a ring squashed to `squash`).
    fn ring_ellipse(&mut self, cx: f32, cy: f32, r0: f32, r1: f32, squash: f32, c: Rgba) {
        self.arc_sq(cx, cy, r0, r1, 0.0, TAU, squash, c);
    }
}

fn window(p: &mut Painter, st: St, c: &Ctx, light: Light) {
    let (wx, wy, ww, wh) = WINDOW;
    p.rounded(st.x(wx - 12.0), st.y(wy - 12.0), st.d(ww + 24.0), st.d(wh + 24.0), st.d(4.0), pal::CREAM);
    window_glass(p, st, c, light, 0.0);
    p.rect(st.x(wx - 24.0), st.y(wy + wh + 12.0), st.d(ww + 48.0), st.d(10.0), pal::CREAM);
    p.rect(st.x(wx - 24.0), st.y(wy + wh + 22.0), st.d(ww + 48.0), st.d(4.0), pal::WALL_SHADE.scale(0.94));
}

/// The view through the window, and its bars (darkened by `dark`). At night it's drawn
/// again after the room is dimmed, so the sky and moon stay a light source.
/// With a weather reading the sky follows the real weather; without one, the clock.
fn window_glass(p: &mut Painter, st: St, c: &Ctx, light: Light, dark: f32) {
    let (wx, wy, ww, wh) = WINDOW;
    let w = light.wx;
    let known = c.weather.is_some();
    let night = 1.0 - light.day;
    let storm = w.rain.max(if w.thunder { 1.0 } else { 0.0 });
    let over = (w.cloud * 0.9).min(1.0);
    let day_top = pal::SKY_DAY_TOP.mix(pal::SKY_EVE_TOP, light.gold).mix(OVERCAST_TOP, over).mix(STORM_TOP, storm * 0.7 + w.snow * 0.15);
    let day_low = pal::SKY_DAY_LOW.mix(pal::SKY_EVE_LOW, light.gold).mix(OVERCAST_LOW, over).mix(STORM_LOW, storm * 0.6 + w.snow * 0.1);
    let top = day_top.mix(pal::NIGHT.mix(NIGHT_CLOUD, over * 0.55), night);
    let low = day_low.mix(pal::NIGHT_LOW.mix(NIGHT_CLOUD_LOW, over * 0.55), night);
    p.clip(Some((st.x(wx), st.y(wy), st.d(ww), st.d(wh))));
    p.vgrad(st.x(wx), st.y(wy), st.d(ww), st.d(wh), top, low);

    // the sun, or the moon and stars, when the sky is clear enough to see them
    let clear = (1.0 - w.cloud * 1.15).clamp(0.0, 1.0);
    if known && light.day > 0.05 && clear > 0.0 {
        let (sx, sy) = (wx + 214.0, wy + 58.0);
        p.glow(st.x(sx), st.y(sy), st.d(90.0), st.d(90.0), pal::WARM_LIGHT.alpha(0.34 * light.day * clear));
        p.circle(st.x(sx), st.y(sy), st.d(15.0), pal::CREAM.alpha(0.9 * light.day * clear));
    }
    if night > 0.3 {
        let starry = if known { clear } else { 1.0 };
        let mut seed = 777u32;
        let mut rnd = || {
            seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
            (seed >> 8) as f32 / (1u32 << 24) as f32
        };
        for _ in 0..18 {
            let (x, y, ph) = (wx + rnd() * ww, wy + rnd() * wh * 0.6, rnd() * TAU);
            let tw = 0.4 + 0.6 * (0.5 + 0.5 * (c.t * 1.3 + ph).sin());
            p.circle(st.x(x), st.y(y), st.d(1.5), pal::MOON.alpha(tw * night * starry));
        }
        let moon = night * (1.0 - w.cloud * 0.85);
        if moon > 0.02 {
            let (mx, my) = (wx + 200.0, wy + 62.0);
            p.glow(st.x(mx), st.y(my), st.d(70.0), st.d(70.0), pal::MOON.alpha(0.22 * moon));
            p.circle(st.x(mx), st.y(my), st.d(24.0), pal::MOON.alpha(moon));
            p.circle(st.x(mx + 10.0), st.y(my - 6.0), st.d(21.0), top);
        }
    }
    // thunder: only ever a slow, soft brightening far away behind the clouds
    if w.thunder {
        let cycle = 13.0;
        let ph = (c.t % cycle) / 1.6;
        if ph < 1.0 {
            let e = (ph * PI).sin().powi(2);
            let k = ((c.t / cycle).floor() as i32).rem_euclid(3) as f32;
            p.glow(st.x(wx + 70.0 + k * 70.0), st.y(wy + 70.0), st.d(180.0), st.d(110.0), pal::CREAM.alpha(0.20 * e));
        }
    }

    // clouds
    if known {
        clouds(p, st, c, light);
    } else if night <= 0.3 {
        // a cloud drifts past, very slowly
        let span = ww + 200.0;
        let x = wx - 100.0 + (c.t * 3.0) % span;
        puff(p, st, x, wy + 70.0, 1.0, pal::CREAM.alpha(0.9 * light.day));
    }

    // hills and a tree; white when it's snowing and cold
    let ground = |col: Rgba| if w.white { col.mix(SNOW_GROUND, 0.85) } else { col };
    let shade = |col: Rgba| col.mix(pal::NIGHT, night * 0.85);
    p.ellipse(st.x(wx + 70.0), st.y(wy + wh + 45.0), st.d(210.0), st.d(95.0), shade(ground(pal::HILL_FAR)));
    p.ellipse(st.x(wx + 235.0), st.y(wy + wh + 70.0), st.d(190.0), st.d(105.0), shade(ground(pal::HILL)));
    let sway = (c.t * (0.6 + w.wind * 1.4)).sin() * (0.6 + w.wind * 5.0);
    let (tx, ty) = (wx + 207.5, wy + 160.0);
    p.quad(
        [
            (st.x(tx - 2.5), st.y(ty + 40.0)),
            (st.x(tx + 2.5), st.y(ty + 40.0)),
            (st.x(tx + 2.0 + sway * 0.4), st.y(ty + 8.0)),
            (st.x(tx - 2.0 + sway * 0.4), st.y(ty + 8.0)),
        ],
        shade(pal::CHARCOAL),
    );
    p.circle(st.x(tx + sway), st.y(ty), st.d(22.0), shade(pal::LEAF));
    if w.white {
        p.ellipse(st.x(tx + sway), st.y(ty - 14.0), st.d(17.0), st.d(8.0), shade(SNOW_GROUND));
    }

    // fog: soft bands of haze, the hills fading into them
    if w.fog > 0.0 {
        let haze = pal::CREAM.mix(NIGHT_CLOUD, night * 0.9);
        p.rect(st.x(wx), st.y(wy), st.d(ww), st.d(wh), haze.alpha(0.32 * w.fog));
        for i in 0..4 {
            let y = wy + 112.0 + i as f32 * 34.0 + (c.t * 0.12 + i as f32 * 1.7).sin() * 4.0;
            p.vgrad(st.x(wx), st.y(y), st.d(ww), st.d(16.0), haze.alpha(0.0), haze.alpha(0.38 * w.fog));
            p.vgrad(st.x(wx), st.y(y + 16.0), st.d(ww), st.d(16.0), haze.alpha(0.38 * w.fog), haze.alpha(0.0));
        }
    }

    // rain: fine slanted streaks, more and longer the harder it falls
    if storm > 0.0 {
        let n = (18.0 + 70.0 * storm) as u32;
        let len = 12.0 + 12.0 * storm;
        let slant = 0.18 + w.wind * 0.55;
        let speed = 380.0 + 200.0 * storm;
        let col = Rgba::hex(0xEEF1F3).alpha((0.30 + 0.25 * storm) * (1.0 - 0.45 * night));
        let span_y = wh + len + 20.0;
        let span_x = ww + wh * slant + 40.0;
        for i in 0..n {
            let (a, b) = (hash01(i, 1), hash01(i, 2));
            let y = wy - len + (b * span_y + c.t * speed * (0.85 + 0.3 * a)) % span_y;
            let x = wx - 20.0 + a * span_x - (y - wy) * slant;
            p.line(st.x(x), st.y(y), st.x(x - slant * len), st.y(y + len), st.d(1.3), col);
        }
    }
    // snow: flakes drifting down, swaying a little, blown sideways by the wind
    if w.snow > 0.0 {
        let n = (30.0 + 90.0 * w.snow) as u32;
        let col = pal::CREAM.mix(pal::MOON, night).alpha(0.92 - 0.3 * night);
        for i in 0..n {
            let (a, b, k) = (hash01(i, 3), hash01(i, 4), hash01(i, 5));
            let speed = 16.0 + 24.0 * k + 14.0 * w.snow;
            let y = wy - 10.0 + (b * (wh + 20.0) + c.t * speed) % (wh + 20.0);
            let x = wx - 20.0 + (a * (ww + 40.0) + c.t * w.wind * 28.0) % (ww + 40.0) + (c.t * 0.9 + k * 6.0).sin() * 6.0;
            p.circle(st.x(x), st.y(y), st.d(1.3 + 1.8 * k), col);
        }
    }
    // a few drops running slowly down the glass
    if storm > 0.2 {
        for i in 0..6u32 {
            let x = wx + 20.0 + hash01(i, 6) * (ww - 40.0);
            let period = 9.0 + 6.0 * hash01(i, 7);
            let ph = ((c.t + hash01(i, 8) * 20.0) / period).fract();
            let y = wy + 10.0 + ph * ph * (wh - 20.0);
            let a = 0.35 * (1.0 - 0.4 * night) * (1.0 - ph).min(1.0).max(0.3);
            p.rect(st.x(x - 0.8), st.y(y - 18.0), st.d(1.6), st.d(16.0), pal::CREAM.alpha(a * 0.35));
            p.ellipse(st.x(x), st.y(y), st.d(2.4), st.d(3.2), pal::CREAM.alpha(a));
        }
    }
    p.clip(None);
    let bars = pal::CREAM.mix(NIGHT_TINT, dark * 0.85);
    p.rect(st.x(wx + ww / 2.0 - 3.5), st.y(wy), st.d(7.0), st.d(wh), bars);
    p.rect(st.x(wx), st.y(wy + wh * 0.45 - 3.5), st.d(ww), st.d(7.0), bars);
    // snow settles on the outside ledge of the glazing bar
    if w.white {
        p.rounded(st.x(wx), st.y(wy + wh * 0.45 - 6.5), st.d(ww), st.d(4.0), st.d(2.0), SNOW_GROUND.mix(NIGHT_TINT, dark * 0.7));
    }
}

/// Slowly drifting clouds: a couple on a fine day, layered and grey when it's overcast.
fn clouds(p: &mut Painter, st: St, c: &Ctx, light: Light) {
    let (wx, wy, ww, _) = WINDOW;
    let w = light.wx;
    if w.cloud <= 0.05 {
        return;
    }
    let night = 1.0 - light.day;
    let storm = w.rain.max(if w.thunder { 1.0 } else { 0.0 });
    let partly = w.cloud < 0.5;
    let layers = if partly { 1 } else { 3 };
    let per = if partly { 2 } else { 3 };
    let span = ww + 260.0;
    let shades = [Rgba::hex(0xF5F6F6), Rgba::hex(0xE4E7E9), Rgba::hex(0xD0D5D9)];
    for layer in 0..layers {
        let y = wy + 30.0 + layer as f32 * 36.0;
        let speed = 2.0 + layer as f32 * 1.2 + w.wind * 6.0;
        let base = if partly { shades[0] } else { shades[layer] };
        let col = base.mix(STORM_TOP, storm * 0.45).mix(NIGHT_CLOUD.scale(1.25), night * 0.92);
        for k in 0..per {
            let x = wx - 130.0 + (k as f32 * span / per as f32 + c.t * speed + layer as f32 * 57.0) % span;
            let s = (if partly { 0.9 } else { 1.25 }) + 0.25 * layer as f32 + 0.15 * ((k * 7 + layer) % 3) as f32;
            puff(p, st, x, y, s, col);
        }
    }
}

fn puff(p: &mut Painter, st: St, x: f32, y: f32, s: f32, col: Rgba) {
    p.ellipse(st.x(x), st.y(y), st.d(40.0 * s), st.d(14.0 * s), col);
    p.circle(st.x(x - 16.0 * s), st.y(y - 6.0 * s), st.d(15.0 * s), col);
    p.circle(st.x(x + 10.0 * s), st.y(y - 11.0 * s), st.d(19.0 * s), col);
    p.circle(st.x(x + 27.0 * s), st.y(y - 3.0 * s), st.d(12.0 * s), col);
}

/// A repeatable pseudo-random number in 0..1 for drop or flake `i`, channel `k`.
fn hash01(i: u32, k: u32) -> f32 {
    let mut h = i.wrapping_mul(0x9E37_79B9) ^ k.wrapping_mul(0x85EB_CA6B);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h >> 8) as f32 / (1u32 << 24) as f32
}

fn curtains(p: &mut Painter, st: St, t: f32) {
    p.line(st.x(56.0), st.y(50.0), st.x(444.0), st.y(50.0), st.d(4.0), pal::INK);
    p.circle(st.x(52.0), st.y(50.0), st.d(6.0), pal::INK);
    p.circle(st.x(448.0), st.y(50.0), st.d(6.0), pal::INK);
    for (side, x0) in [(-1.0f32, 64.0f32), (1.0, 368.0)] {
        let sway = (t * 0.45 + side).sin() * 2.0;
        let w = 68.0 + sway;
        let x = if side < 0.0 { x0 } else { x0 + 68.0 - w };
        p.rounded(st.x(x), st.y(48.0), st.d(w), st.d(316.0), st.d(8.0), pal::CURTAIN);
        p.rect(st.x(x + w * 0.5 - 1.5), st.y(58.0), st.d(3.0), st.d(296.0), pal::CURTAIN_SHADE);
    }
}

fn sunbeam(p: &mut Painter, st: St, light: Light) {
    let a = light.day * (1.0 - 0.5 * light.gold) * light.wx.sun;
    if a <= 0.01 {
        return;
    }
    // sunlight lands on the floor only
    p.clip(Some((0.0, st.y(FLOOR_Y + 10.0), p.w, p.h)));
    p.quad([(st.x(130.0), st.y(330.0)), (st.x(380.0), st.y(330.0)), (st.x(780.0), st.y(700.0)), (st.x(360.0), st.y(700.0))], pal::WARM_LIGHT.alpha(0.10 * a));
    p.clip(None);
}

fn shelf(p: &mut Painter, st: St, c: &Ctx) {
    let defaults = [pal::GREY_LIGHT, pal::GREY, pal::CHARCOAL];
    let colours: Vec<Rgba> = if c.shelf.is_empty() { defaults.to_vec() } else { c.shelf.iter().take(3).copied().collect() };
    let (sx, sy) = (836.0, 250.0);
    // three record sleeves stand face-on, a record peeking out of each, its label the game's colour
    for (i, col) in colours.iter().enumerate() {
        let size = 64.0 - i as f32 * 4.0;
        let x = sx + 18.0 + i as f32 * 70.0;
        let (rx, ry) = (x + size * 0.5, sy - size * 0.5 - size * 0.22);
        p.circle(st.x(rx), st.y(ry), st.d(size * 0.46), pal::VINYL);
        p.circle(st.x(rx), st.y(ry), st.d(size * 0.15), *col);
        let sleeve = if i % 2 == 0 { pal::CREAM } else { pal::CHARCOAL };
        let top = sy - size * 0.78;
        p.rect(st.x(x), st.y(top), st.d(size), st.d(sy - top), sleeve);
        p.rect(st.x(x + size - 1.0), st.y(top), st.d(1.0), st.d(sy - top), pal::INK.alpha(0.15));
    }
    // the plank: one black line, like the console's base
    p.rect(st.x(sx), st.y(sy), st.d(300.0), st.d(8.0), pal::INK);
    // a small potted plant at the end
    let (px, py) = (sx + 268.0, sy);
    for (dx, rot) in [(-12.0, -0.55), (0.0, 0.0), (12.0, 0.55)] {
        p.ellipse_rot(st.x(px + dx * 0.8), st.y(py - 40.0 - (12.0 - dx.abs()) * 0.6), st.d(8.0), st.d(17.0), rot, pal::LEAF);
    }
    p.rounded(st.x(px - 16.0), st.y(py - 30.0), st.d(32.0), st.d(30.0), st.d(5.0), pal::CREAM);
    p.rect(st.x(px - 16.0), st.y(py - 30.0), st.d(32.0), st.d(3.0), pal::GREY_LIGHT);
}

fn floor_lamp(p: &mut Painter, st: St, light: Light) {
    p.ellipse(st.x(1215.0), st.y(602.0), st.d(38.0), st.d(8.0), pal::INK);
    p.line(st.x(1215.0), st.y(600.0), st.x(1215.0), st.y(258.0), st.d(4.0), pal::INK);
    let shade = if light.lamp > 0.0 { pal::LAMP_SHADE.mix(pal::WARM_LIGHT, 0.35 * light.lamp) } else { pal::LAMP_SHADE };
    p.quad([(st.x(1180.0), st.y(190.0)), (st.x(1250.0), st.y(190.0)), (st.x(1268.0), st.y(258.0)), (st.x(1162.0), st.y(258.0))], shade);
}

fn plant(p: &mut Painter, st: St, t: f32) {
    let (px, py) = (468.0, 530.0);
    for (i, (ang, len)) in [(-0.85, 92.0), (-0.35, 120.0), (0.12, 128.0), (0.6, 104.0), (-0.05, 76.0)].into_iter().enumerate() {
        let a = ang + (t * 0.5 + i as f32).sin() * 0.02;
        let (s, co) = (a as f32).sin_cos();
        let (ex, ey) = (px + s * len, py - co * len);
        p.line(st.x(px), st.y(py), st.x(ex), st.y(ey), st.d(2.5), pal::LEAF_DARK);
        let col = if i % 2 == 0 { pal::LEAF } else { pal::LEAF_DARK };
        p.ellipse_rot(st.x(ex), st.y(ey), st.d(15.0), st.d(27.0), a, col);
    }
    p.ellipse(st.x(px), st.y(590.0), st.d(44.0), st.d(7.0), pal::INK.alpha(0.12));
    p.rounded(st.x(px - 32.0), st.y(py - 2.0), st.d(64.0), st.d(62.0), st.d(10.0), pal::CREAM);
    p.rect(st.x(px - 32.0), st.y(py + 10.0), st.d(64.0), st.d(3.0), pal::INK);
}

fn cabinet(p: &mut Painter, st: St, deck: Deck) {
    // shadow, legs, body, doors: light grey, black details
    p.ellipse(st.x(940.0), st.y(596.0), st.d(200.0), st.d(11.0), pal::INK.alpha(0.12));
    for lx in [794.0, 1080.0] {
        p.rect(st.x(lx), st.y(566.0), st.d(6.0), st.d(28.0), pal::INK);
    }
    p.rounded(st.x(772.0), st.y(408.0), st.d(336.0), st.d(162.0), st.d(10.0), pal::CABINET);
    for dx in [788.0, 944.0] {
        p.rounded(st.x(dx), st.y(426.0), st.d(148.0), st.d(126.0), st.d(6.0), pal::CABINET_DOOR);
        let kx = if dx < 900.0 { dx + 134.0 } else { dx + 14.0 };
        p.rounded(st.x(kx - 2.0), st.y(470.0), st.d(4.0), st.d(36.0), st.d(2.0), pal::INK);
    }

    // the record player: white plinth (like the console's deck), black platter, tonearm
    let sh = deck.shake;
    p.rounded(st.x(800.0), st.y(368.0), st.d(280.0), st.d(36.0), st.d(8.0), pal::PLINTH_SIDE);
    p.quad([(st.x(806.0), st.y(350.0)), (st.x(1074.0), st.y(350.0)), (st.x(1080.0), st.y(372.0)), (st.x(800.0), st.y(372.0))], pal::PLINTH);
    p.circle(st.x(830.0), st.y(386.0), st.d(7.0), pal::INK);
    let led = if deck.playing_light { pal::TIME_ON } else { pal::GREY_LIGHT };
    p.circle(st.x(852.0), st.y(386.0), st.d(3.0), led);
    let (px, py) = PLATTER;
    p.ellipse(st.x(px), st.y(py + 2.0), st.d(PLATTER_R + 6.0), st.d((PLATTER_R + 6.0) * SQUASH), pal::PLATTER.scale(0.85));
    p.ellipse(st.x(px), st.y(py), st.d(PLATTER_R + 4.0), st.d((PLATTER_R + 4.0) * SQUASH), pal::PLATTER);
    if deck.glow > 0.0 {
        p.glow(st.x(px), st.y(py), st.d(PLATTER_R * 1.2), st.d(PLATTER_R * 0.35), pal::WARM_LIGHT.alpha(0.5 * deck.glow));
    }
    if let Some((label, angle)) = deck.record {
        record(p, st.x(px + sh), st.y(py - 2.0), st.d(PLATTER_R), SQUASH, label, angle, 1.0, deck.unknown);
    } else {
        p.ellipse(st.x(px), st.y(py), st.d(4.0), st.d(2.0), pal::GREY_LIGHT);
    }
    // tonearm: resting toward us, swinging onto the record
    let (ax, ay) = (1048.0, 356.0);
    let ang = deck.arm * 0.62;
    let len = 96.0;
    let (ex, ey) = (ax - ang.sin() * len, ay + ang.cos() * len * SQUASH * 1.4);
    p.circle(st.x(ax), st.y(ay), st.d(10.0), pal::PLINTH_SIDE.scale(0.92));
    p.line(st.x(ax), st.y(ay), st.x(ex), st.y(ey), st.d(3.5), pal::INK);
    p.rounded(st.x(ex - 6.0), st.y(ey - 3.0), st.d(12.0), st.d(7.0), st.d(2.0), pal::INK);
    p.circle(st.x(ax), st.y(ay), st.d(5.0), pal::INK);
}

fn cushion(p: &mut Painter, st: St) {
    let (cx, cy) = CUSHION;
    p.ellipse(st.x(cx), st.y(cy + 34.0), st.d(140.0), st.d(16.0), pal::INK.alpha(0.12));
    p.ellipse(st.x(cx), st.y(cy + 24.0), st.d(128.0), st.d(26.0), pal::CUSHION_SHADE);
    p.rect(st.x(cx - 128.0), st.y(cy), st.d(256.0), st.d(24.0), pal::CUSHION_SHADE);
    p.ellipse(st.x(cx), st.y(cy), st.d(128.0), st.d(30.0), pal::CUSHION);
}

/// 24 fairy lights strung across the top of the wall: today's time, lit from the left.
fn fairy_lights(p: &mut Painter, st: St, c: &Ctx, light: Light, frac: f32) {
    let sag = |x: f32| 24.0 + 56.0 * (1.0 - ((x - 640.0) / 640.0).powi(2));
    let wire = pal::WIRE.mix(DARK, light.total());
    let mut x = 0.0;
    while x < 1280.0 {
        p.line(st.x(x), st.y(sag(x)), st.x(x + 20.0), st.y(sag(x + 20.0)), st.d(1.5), wire);
        x += 20.0;
    }
    let lit = if c.player.is_some() { (frac * DISC_LEDS as f32).ceil() as usize } else { 0 };
    let low = c.remaining_secs < 60.0;
    let on = if low { pal::TIME_LOW } else { pal::TIME_ON };
    for i in 0..DISC_LEDS {
        let bx = 80.0 + i as f32 * (1120.0 / (DISC_LEDS - 1) as f32);
        let by = sag(bx);
        p.rect(st.x(bx - 2.5), st.y(by), st.d(5.0), st.d(5.0), wire);
        if i < lit {
            let mut k = 1.0;
            if i + 1 == lit {
                k = 0.55 + 0.45 * breathe(c.t, 3.0); // the next to go out breathes softly
            }
            if low {
                k = 0.45 + 0.55 * breathe(c.t, 1.6);
            }
            p.glow(st.x(bx), st.y(by + 14.0), st.d(30.0), st.d(30.0), on.alpha(0.40 * k));
            p.ellipse(st.x(bx), st.y(by + 14.0), st.d(6.5), st.d(9.0), on.mix(pal::CREAM, 0.35 * (1.0 - k)));
        } else {
            p.ellipse(st.x(bx), st.y(by + 14.0), st.d(6.5), st.d(9.0), pal::BULB_OFF.mix(DARK, (light.total() * 1.15).min(1.0)));
        }
    }
}

/// Her name on a small white board hanging on the wall above her cushion, framed in
/// black; her colour is just a fine line under the name.
fn name_sign(p: &mut Painter, st: St, name: &str, col: Rgba) {
    let size = st.d(28.0);
    let tw = p.text_width(name, size) / st.u;
    let (cx, top) = (CUSHION.0, 238.0);
    let w = tw + 48.0;
    p.circle(st.x(cx), st.y(top - 32.0), st.d(3.0), pal::INK);
    p.line(st.x(cx), st.y(top - 32.0), st.x(cx - w * 0.3), st.y(top + 2.0), st.d(1.5), pal::WIRE);
    p.line(st.x(cx), st.y(top - 32.0), st.x(cx + w * 0.3), st.y(top + 2.0), st.d(1.5), pal::WIRE);
    p.rounded(st.x(cx - w / 2.0), st.y(top + 4.0), st.d(w), st.d(50.0), st.d(8.0), pal::INK.alpha(0.08));
    p.rounded(st.x(cx - w / 2.0), st.y(top), st.d(w), st.d(50.0), st.d(8.0), pal::INK);
    p.rounded(st.x(cx - w / 2.0 + 3.0), st.y(top + 3.0), st.d(w - 6.0), st.d(44.0), st.d(6.0), pal::CREAM);
    p.text(name, st.x(cx), st.y(top + 23.0), size, pal::INK);
    let lw = (tw * 0.5).min(60.0);
    p.rounded(st.x(cx - lw / 2.0), st.y(top + 38.0), st.d(lw), st.d(3.0), st.d(1.5), col.mix(pal::GREY, 0.35));
}

/// A round wall clock between her name and the record shelf: white face, black rim,
/// twelve marks, two hands. It hangs on the wall, so it dims with the room at night.
fn wall_clock(p: &mut Painter, st: St, c: &Ctx) {
    let (cx, cy, r) = (770.0, 150.0, 34.0);
    p.circle(st.x(cx + 1.5), st.y(cy + 3.0), st.d(r + 1.0), pal::INK.alpha(0.10));
    p.circle(st.x(cx), st.y(cy), st.d(r), pal::INK);
    p.circle(st.x(cx), st.y(cy), st.d(r - 3.5), pal::CREAM);
    for i in 0..12 {
        let a = i as f32 / 12.0 * TAU;
        let (s, co) = a.sin_cos();
        let (r0, w) = if i % 3 == 0 { (r - 12.0, 2.6) } else { (r - 9.0, 1.6) };
        let r1 = r - 6.0;
        p.line(st.x(cx + s * r0), st.y(cy - co * r0), st.x(cx + s * r1), st.y(cy - co * r1), st.d(w), pal::INK);
    }
    let hour = c.hour.rem_euclid(12.0);
    let minute = c.hour.fract() * 60.0;
    for (a, len, w) in [(hour / 12.0 * TAU, 14.0, 3.6), (minute / 60.0 * TAU, 21.0, 2.6)] {
        let (s, co) = a.sin_cos();
        p.line(st.x(cx), st.y(cy), st.x(cx + s * len), st.y(cy - co * len), st.d(w), pal::INK);
    }
    p.circle(st.x(cx), st.y(cy), st.d(3.2), pal::INK);
}

/// "Light snow", "Rain"...: the weather in a couple of words.
fn weather_words(w: &WeatherNow) -> String {
    let light = w.intensity < 0.35;
    match w.sky {
        Sky::Rain if light => "Light rain".into(),
        Sky::Snow if light => "Light snow".into(),
        Sky::Clear if !w.is_day => "Clear night".into(),
        other => other.label().into(),
    }
}

/// The time and the weather on a small framed plaque at the top right of the wall, in
/// the same black-framed white as her name sign. With no weather reading, just the time.
/// `quiet` (bedtime) draws it dimmer.
fn home_info(p: &mut Painter, st: St, c: &Ctx, light: Light, quiet: bool) {
    if c.clock.is_empty() {
        return;
    }
    let dim = if quiet { 0.55 + 0.25 * light.total() } else { light.total() * 0.45 };
    let card = pal::CREAM.mix(NIGHT_TINT, dim);
    let frame = pal::INK.mix(NIGHT_TINT, dim * 0.5);
    let ink = pal::INK.mix(NIGHT_TINT, dim * 0.3);
    let soft = pal::GREY.mix(NIGHT_TINT, dim * 0.6);
    let (right, top) = (1236.0, 96.0);
    let time_size = 30.0;
    let small = 16.0;
    let tw = p.text_width(c.clock, st.d(time_size)) / st.u;
    match c.weather {
        Some(w) => {
            let mut words = format!("{} · {}", weather_words(w), w.temp_text());
            if !w.place.is_empty() {
                let short = w.place.split(',').next().unwrap_or("").trim();
                let with_place = format!("{words} · {short}");
                if p.text_width(&with_place, st.d(small)) / st.u <= 230.0 {
                    words = with_place;
                }
            }
            let lw = p.text_width(&words, st.d(small)) / st.u;
            let h = 72.0;
            let w_card = 86.0 + tw.max(lw) + 22.0;
            let left = right - w_card;
            plaque(p, st, left, top, w_card, h, frame, card);
            weather_glyph(p, st, w.sky, w.is_day, left + 44.0, top + h / 2.0, 22.0, ink, card);
            let tx = left + 86.0;
            p.text(c.clock, st.x(tx + tw / 2.0), st.y(top + 27.0), st.d(time_size), ink);
            p.text(&words, st.x(tx + lw / 2.0), st.y(top + 53.0), st.d(small), soft);
        }
        None => {
            let h = 56.0;
            let w_card = tw + 44.0;
            let left = right - w_card;
            plaque(p, st, left, top, w_card, h, frame, card);
            p.text(c.clock, st.x(left + w_card / 2.0), st.y(top + h / 2.0), st.d(time_size), ink);
        }
    }
}

/// A black-framed white board with a soft shadow, like the name sign.
fn plaque(p: &mut Painter, st: St, x: f32, y: f32, w: f32, h: f32, frame: Rgba, card: Rgba) {
    p.rounded(st.x(x), st.y(y + 4.0), st.d(w), st.d(h), st.d(9.0), pal::INK.alpha(0.08));
    p.rounded(st.x(x), st.y(y), st.d(w), st.d(h), st.d(9.0), frame);
    p.rounded(st.x(x + 3.0), st.y(y + 3.0), st.d(w - 6.0), st.d(h - 6.0), st.d(7.0), card);
}

/// A weather symbol drawn from simple filled shapes, `s` = its half-size. Ink on the
/// plaque; the sun is the one warm thing.
fn weather_glyph(p: &mut Painter, st: St, sky: Sky, day: bool, cx: f32, cy: f32, s: f32, ink: Rgba, bg: Rgba) {
    let sun = |p: &mut Painter, x: f32, y: f32, r: f32| {
        for i in 0..8 {
            let a = i as f32 / 8.0 * TAU;
            let (sn, co) = a.sin_cos();
            p.line(st.x(x + sn * r * 1.45), st.y(y - co * r * 1.45), st.x(x + sn * r * 1.95), st.y(y - co * r * 1.95), st.d(r * 0.32), SUN);
        }
        p.circle(st.x(x), st.y(y), st.d(r), SUN);
    };
    let moon = |p: &mut Painter, x: f32, y: f32, r: f32| {
        p.circle(st.x(x), st.y(y), st.d(r), ink);
        p.circle(st.x(x + r * 0.45), st.y(y - r * 0.3), st.d(r * 0.85), bg);
    };
    // a cloud whose flat base sits on y
    let cloud = |p: &mut Painter, x: f32, y: f32, k: f32, col: Rgba| {
        p.rounded(st.x(x - 0.95 * k), st.y(y - 0.5 * k), st.d(1.9 * k), st.d(0.5 * k), st.d(0.25 * k), col);
        p.circle(st.x(x - 0.45 * k), st.y(y - 0.5 * k), st.d(0.42 * k), col);
        p.circle(st.x(x + 0.12 * k), st.y(y - 0.72 * k), st.d(0.55 * k), col);
        p.circle(st.x(x + 0.62 * k), st.y(y - 0.45 * k), st.d(0.36 * k), col);
    };
    let below = cy + s * 0.15;
    match sky {
        Sky::Clear if day => sun(p, cx, cy, s * 0.48),
        Sky::Clear => moon(p, cx, cy, s * 0.62),
        Sky::PartlyCloudy => {
            if day {
                sun(p, cx - s * 0.35, cy - s * 0.3, s * 0.34);
            } else {
                moon(p, cx - s * 0.3, cy - s * 0.35, s * 0.42);
            }
            cloud(p, cx + s * 0.15, cy + s * 0.45, s * 0.75, bg);
            cloud(p, cx + s * 0.15, cy + s * 0.4, s * 0.68, ink);
        }
        Sky::Cloudy => {
            cloud(p, cx - s * 0.25, cy - s * 0.05, s * 0.62, pal::GREY);
            cloud(p, cx + s * 0.12, cy + s * 0.35, s * 0.8, bg);
            cloud(p, cx + s * 0.12, cy + s * 0.3, s * 0.72, ink);
        }
        Sky::Fog => {
            for (i, wd) in [1.5, 1.8, 1.3].into_iter().enumerate() {
                let y = cy - s * 0.45 + i as f32 * s * 0.45;
                p.rounded(st.x(cx - s * wd * 0.5), st.y(y - s * 0.09), st.d(s * wd), st.d(s * 0.18), st.d(s * 0.09), ink);
            }
        }
        Sky::Drizzle | Sky::Rain | Sky::HeavyRain | Sky::Thunder => {
            cloud(p, cx, cy - s * 0.05, s * 0.85, ink);
            let drops: &[f32] = match sky {
                Sky::Drizzle => &[-0.45, 0.15],
                Sky::Rain => &[-0.55, 0.0, 0.55],
                _ => &[-0.6, -0.2, 0.2, 0.6],
            };
            if sky == Sky::Thunder {
                // a small bolt between the drops
                let (bx, by) = (cx + s * 0.05, below + s * 0.05);
                p.quad([(st.x(bx + s * 0.08), st.y(by)), (st.x(bx + s * 0.3), st.y(by)), (st.x(bx + s * 0.05), st.y(by + s * 0.38)), (st.x(bx - s * 0.15), st.y(by + s * 0.38))], SUN);
                p.quad([(st.x(bx - s * 0.12), st.y(by + s * 0.32)), (st.x(bx + s * 0.18), st.y(by + s * 0.32)), (st.x(bx - s * 0.1), st.y(by + s * 0.8)), (st.x(bx - s * 0.05), st.y(by + s * 0.45))], SUN);
            }
            for &dx in drops {
                if sky == Sky::Thunder && dx.abs() < 0.3 {
                    continue;
                }
                let x = cx + dx * s;
                if sky == Sky::Drizzle {
                    p.circle(st.x(x), st.y(below + s * 0.35), st.d(s * 0.09), ink);
                } else {
                    p.line(st.x(x + s * 0.1), st.y(below + s * 0.12), st.x(x - s * 0.08), st.y(below + s * 0.55), st.d(s * 0.13), ink);
                }
            }
        }
        Sky::Snow | Sky::HeavySnow => {
            cloud(p, cx, cy - s * 0.05, s * 0.85, ink);
            let flakes: &[(f32, f32)] = if sky == Sky::Snow { &[(-0.4, 0.3), (0.35, 0.3), (0.0, 0.62)] } else { &[(-0.55, 0.28), (0.0, 0.28), (0.55, 0.28), (-0.28, 0.62), (0.28, 0.62)] };
            for &(dx, dy) in flakes {
                let (x, y) = (cx + dx * s, below + dy * s);
                for k in 0..3 {
                    let a = k as f32 / 3.0 * PI;
                    let (sn, co) = a.sin_cos();
                    let r = s * 0.13;
                    p.line(st.x(x - sn * r), st.y(y - co * r), st.x(x + sn * r), st.y(y + co * r), st.d(s * 0.06), ink);
                }
            }
        }
    }
}

fn thought(p: &mut Painter, st: St, x: f32, y: f32, s: &str, t: f32) {
    let bob = (t * 1.5).sin() * 3.0;
    p.circle(st.x(x - 34.0), st.y(y + 58.0 + bob), st.d(5.0), pal::CREAM);
    p.circle(st.x(x - 20.0), st.y(y + 40.0 + bob), st.d(8.0), pal::CREAM);
    p.circle(st.x(x), st.y(y + bob), st.d(30.0), pal::INK);
    p.circle(st.x(x), st.y(y + bob), st.d(27.5), pal::CREAM);
    p.text(s, st.x(x), st.y(y + bob), st.d(34.0), pal::INK);
}

fn note(p: &mut Painter, x: f32, y: f32, s: f32, c: Rgba) {
    p.ellipse_rot(x, y, s * 0.5, s * 0.36, -0.35, c);
    p.line(x + s * 0.44, y - s * 0.1, x + s * 0.44, y - s * 1.6, s * 0.12, c);
    p.quad([(x + s * 0.44, y - s * 1.6), (x + s * 1.0, y - s * 1.2), (x + s * 1.0, y - s * 0.95), (x + s * 0.44, y - s * 1.3)], c);
}

/// A mini record, seen from an angle (`squash` < 1) or face on (1).
#[allow(clippy::too_many_arguments)]
fn record(p: &mut Painter, cx: f32, cy: f32, r: f32, squash: f32, label: Rgba, angle: f32, alpha: f32, unknown: bool) {
    if alpha <= 0.0 {
        return;
    }
    let a = alpha;
    p.ellipse(cx, cy, r, r * squash, pal::VINYL.alpha(a));
    p.arc_sq(cx, cy, r * 0.95, r, 0.0, TAU, squash, Rgba::hex(0x2A2A2F).alpha(a));
    let mut g = r * 0.44;
    let mut i = 0;
    while g < r * 0.92 {
        if i != 4 && i != 8 {
            p.arc_sq(cx, cy, g, g + r * 0.010, 0.0, TAU, squash, pal::VINYL_GROOVE.alpha(a));
        }
        g += r * 0.045;
        i += 1;
    }
    for k in [0.0, PI] {
        p.arc_sq(cx, cy, r * 0.40, r * 0.94, angle + k - 0.28, angle + k + 0.28, squash, Rgba(1.0, 1.0, 1.0, 0.06 * a));
    }
    p.ellipse(cx, cy, r * 0.36, r * 0.36 * squash, label.alpha(a));
    if unknown {
        if squash > 0.5 {
            p.text("?", cx, cy, r * 0.4, pal::INK.alpha(a));
        }
    } else {
        let (s, co) = angle.sin_cos();
        p.ellipse(cx + s * r * 0.2, cy - co * r * 0.2 * squash, r * 0.05, r * 0.05 * squash.max(0.3), pal::CREAM.alpha(0.75 * a));
    }
    p.ellipse(cx, cy, r * 0.04, r * 0.04 * squash.max(0.3), pal::PLINTH.alpha(a));
}

// --- her animal -----------------------------------------------------------------------

#[derive(Clone, Copy)]
pub(crate) enum Mood {
    Awake { look: f32 },
    Puzzled,
    /// asleep under a blanket
    Asleep,
    /// just a soft silhouette (her empty spot)
    Ghost(Rgba),
}

/// The animal's coat, matching the printed token: (body, belly, limbs, belly size).
fn coat(animal: Animal) -> (Rgba, Option<(Rgba, f32)>, Rgba) {
    match animal {
        Animal::Panda => (pal::INK, Some((pal::WHITE, 0.86)), pal::INK),
        Animal::Bear => (pal::INK, Some((pal::WHITE, 0.50)), pal::INK),
        Animal::Bunny => (pal::WHITE, None, pal::WHITE),
        Animal::Cat => (pal::INK, None, pal::INK),
        Animal::Dog => (pal::WHITE, None, pal::WHITE),
        Animal::Bird => (pal::INK, Some((pal::WHITE, 0.62)), pal::INK),
    }
}

/// Her animal sitting on the cushion; (cx, y0) is where it sits, `s` its head radius.
#[allow(clippy::too_many_arguments)]
pub(crate) fn animal(p: &mut Painter, st: St, kind: Animal, cx: f32, y0: f32, s: f32, t: f32, mood: Mood, wave: f32, tint: Option<Rgba>, dark: f32) {
    let keyline = KEYLINE.mix(NIGHT_TINT, dark * 0.6);
    let ux = |v: f32| st.x(v);
    let uy = |v: f32| st.y(v);
    let ud = |v: f32| st.d(v);
    let k = 1.0 + 0.012 * (t * 1.5).sin(); // breathing
    let lw = s * 0.05;
    let key = s * 0.06;
    let (body, belly, limbs) = coat(kind);
    let asleep = matches!(mood, Mood::Asleep);
    let head_y = y0 - 2.0 * s + if asleep { s * 0.16 } else { 0.0 } - (k - 1.0) * s * 2.0;

    // the pieces of the silhouette: (cx, cy, rx, ry, rot), in stage units
    let body_e = (cx, y0 - 0.95 * s, 1.0 * s, 1.05 * s * k, 0.0);
    let legs: Vec<_> = [-1.0f32, 1.0].iter().map(|&sx| (cx + sx * 0.56 * s, y0 - 0.2 * s, 0.42 * s, 0.28 * s, 0.0)).collect();
    let arms: Vec<_> = [-1.0f32, 1.0]
        .iter()
        .map(|&sx| {
            if sx > 0.0 && wave > 0.0 {
                (cx + 1.0 * s, y0 - 1.72 * s, 0.27 * s, 0.56 * s, -2.75 + 0.32 * (t * 8.0).sin())
            } else {
                (cx + sx * 0.82 * s, y0 - 1.02 * s, 0.27 * s, 0.56 * s, sx * -0.5)
            }
        })
        .collect();
    let ell = |p: &mut Painter, e: (f32, f32, f32, f32, f32), grow: f32, c: Rgba| {
        p.ellipse_rot(ux(e.0), uy(e.1), ud(e.2 + grow), ud(e.3 + grow), e.4, c);
    };

    if let Mood::Ghost(g) = mood {
        ell(p, body_e, 0.0, g);
        for &l in &legs {
            ell(p, l, 0.0, g);
        }
        for sx in [-1.0, 1.0] {
            p.circle(ux(cx + sx * 0.74 * s), uy(head_y - 0.70 * s), ud(0.36 * s), g);
        }
        p.circle(ux(cx), uy(head_y), ud(s), g);
        return;
    }

    // tail (cat), then the light keyline round the whole silhouette
    let tail = [(cx + 0.8 * s, y0 - 0.15 * s), (cx + 1.25 * s, y0 - 0.3 * s), (cx + 1.45 * s, y0 - 0.75 * s), (cx + 1.35 * s, y0 - 1.15 * s)];
    // (only over the dark lower wall: on light surfaces it isn't needed)
    p.clip(Some((0.0, uy(DADO), p.w, uy(FLOOR_Y) - uy(DADO))));
    ell(p, body_e, lw + key, keyline);
    for &e in legs.iter().chain(arms.iter()) {
        ell(p, e, lw + key, keyline);
    }
    head_keyline(p, kind, FacePos { cx: ux(cx), cy: uy(head_y), s: ud(s) }, ud(lw + key), keyline);
    p.clip(None);

    match kind {
        // the black cat's long tail curls up beside her
        Animal::Cat => {
            for w in tail.windows(2) {
                p.line(ux(w[0].0), uy(w[0].1), ux(w[1].0), uy(w[1].1), ud(0.24 * s + 2.0 * lw), pal::INK);
            }
            p.circle(ux(tail[3].0), uy(tail[3].1), ud(0.15 * s), pal::INK);
        }
        // the puppy's short tail wags while it's awake
        Animal::Dog => {
            let wag = if matches!(mood, Mood::Awake { .. }) { (t * 7.0).sin() * 0.35 } else { 0.0 };
            let (bx, by) = (cx + 0.78 * s, y0 - 0.38 * s);
            let a = -0.75 + wag;
            let (tx, ty) = (bx + a.cos() * 0.62 * s, by + a.sin() * 0.62 * s);
            p.line(ux(bx), uy(by), ux(tx), uy(ty), ud(0.24 * s + 2.0 * lw), pal::INK);
            p.line(ux(bx), uy(by), ux(tx), uy(ty), ud(0.24 * s), pal::WHITE);
        }
        // the bird's tail: three short feathers fanned out behind
        Animal::Bird => {
            for (i, a) in [-0.55f32, -0.2, 0.15].iter().enumerate() {
                let len = 0.55 + 0.08 * (i == 1) as i32 as f32;
                let (bx, by) = (cx + 0.70 * s, y0 - 0.35 * s);
                let (ex, ey) = (bx + a.cos() * len * s, by + a.sin() * len * s);
                p.line(ux(bx), uy(by), ux(ex), uy(ey), ud(0.20 * s), pal::INK);
            }
        }
        _ => {}
    }

    // body and belly
    ell(p, body_e, lw, pal::INK);
    ell(p, body_e, 0.0, body);
    if let Some((bc, br)) = belly {
        p.ellipse(ux(cx), uy(y0 - 0.62 * s), ud(br * s), ud(br * 0.98 * s * k), bc);
    }
    if kind == Animal::Dog {
        // one black patch on the puppy's hip, like the one round its eye
        p.ellipse_rot(ux(cx - 0.36 * s), uy(y0 - 0.74 * s), ud(0.28 * s), ud(0.21 * s), 0.25, pal::INK);
    }
    // legs, then arms (resting on the tummy, or one waving hello)
    for &e in legs.iter().chain(arms.iter()) {
        ell(p, e, lw, pal::INK);
        ell(p, e, 0.0, limbs);
    }

    // asleep: tucked under a soft grey blanket, a fine stripe in her colour
    if asleep {
        let b = pal::GREY_LIGHT;
        let (x, y, w, h) = (cx - 1.3 * s, y0 - 1.25 * s, 2.6 * s, 1.36 * s);
        p.rounded(ux(x), uy(y), ud(w), ud(h), ud(0.22 * s), b);
        p.rounded(ux(x), uy(y), ud(w), ud(0.26 * s), ud(0.13 * s), pal::CURTAIN);
        p.rect(ux(x + 0.12 * s), uy(y + 0.62 * s), ud(w - 0.24 * s), ud(0.05 * s), pal::CREAM.alpha(0.7));
        let stripe = tint.unwrap_or(pal::GREY).mix(pal::GREY, 0.3);
        p.rect(ux(x + 0.12 * s), uy(y + 0.82 * s), ud(w - 0.24 * s), ud(0.05 * s), stripe);
    }

    let (look, puzzled) = match mood {
        Mood::Awake { look } => (look, false),
        Mood::Puzzled => (0.0, true),
        _ => (0.0, false),
    };
    face(p, kind, FacePos { cx: ux(cx), cy: uy(head_y), s: ud(s) }, t, asleep, puzzled, look);
}

#[derive(Clone, Copy)]
pub struct FacePos {
    pub cx: f32,
    pub cy: f32,
    pub s: f32,
}

/// Mark coordinates (style.py: y up, units of head radius) to screen.
fn at(f: FacePos, x: f32, y: f32) -> (f32, f32) {
    (f.cx + x * f.s, f.cy - y * f.s)
}

/// The cat's outer ear, right side (style.py), mirrored by `sx`.
fn cat_ear(f: FacePos, sx: f32, grow: f32) -> [(f32, f32); 3] {
    let pts = [(0.26f32, 0.70f32), (0.95, 0.36), (0.82, 1.14)];
    let (gx, gy) = ((pts[0].0 + pts[1].0 + pts[2].0) / 3.0, (pts[0].1 + pts[1].1 + pts[2].1) / 3.0);
    pts.map(|(x, y)| {
        let (dx, dy) = (x - gx, y - gy);
        let len = (dx * dx + dy * dy).sqrt();
        let k = 1.0 + grow / (len * f.s).max(1.0) * 1.7;
        at(f, sx * (gx + dx * k), gy + dy * k)
    })
}

/// The silhouette of the head and ears, grown by `grow` pixels, in one colour.
fn head_keyline(p: &mut Painter, kind: Animal, f: FacePos, grow: f32, c: Rgba) {
    let s = f.s;
    match kind {
        Animal::Panda => {
            for sx in [-1.0, 1.0] {
                let (x, y) = at(f, sx * 0.74, 0.70);
                p.circle(x, y, 0.36 * s + grow, c);
            }
        }
        Animal::Bear => {
            for sx in [-1.0, 1.0] {
                let (x, y) = at(f, sx * 0.72, 0.72);
                p.circle(x, y, 0.34 * s + grow, c);
            }
        }
        Animal::Bunny => {
            for sx in [-1.0f32, 1.0] {
                let (x, y) = at(f, sx * 0.34, 1.10);
                p.ellipse_rot(x, y, 0.20 * s + grow, 0.60 * s + grow, (sx * 8.0).to_radians(), c);
            }
        }
        Animal::Cat => {
            for sx in [-1.0, 1.0] {
                let [a, b, d] = cat_ear(f, sx, grow);
                p.tri(a, b, d, c);
            }
        }
        Animal::Dog => {
            for sx in [-1.0f32, 1.0] {
                let (x, y) = at(f, sx * 0.86, 0.12);
                p.ellipse_rot(x, y, 0.28 * s + grow, 0.56 * s + grow, -(sx * 20.0).to_radians(), c);
            }
        }
        Animal::Bird => bird_crest(p, f, grow, c),
    }
    p.circle(f.cx, f.cy, s + grow, c);
}

/// The bird's three crest feathers (style.py), grown by `grow` pixels.
fn bird_crest(p: &mut Painter, f: FacePos, grow: f32, c: Rgba) {
    let s = f.s;
    let (x, y) = at(f, 0.0, 1.10);
    p.ellipse(x, y, 0.12 * s + grow, 0.30 * s + grow, c);
    for sx in [-1.0f32, 1.0] {
        let (x, y) = at(f, sx * 0.24, 1.02);
        p.ellipse_rot(x, y, 0.11 * s + grow, 0.25 * s + grow, (sx * 32.0).to_radians(), c);
    }
}

/// An animal's face, drawn exactly like its printed token (cad/style.py).
/// `look` (-1..1) turns the eyes sideways.
pub fn face(p: &mut Painter, animal: Animal, f: FacePos, t: f32, sleeping: bool, puzzled: bool, look: f32) {
    let s = f.s;
    let lw = s * 0.05;
    let blink = !sleeping && (t % 4.7) > 4.55;
    let closed = sleeping || blink;
    let lx = look * 0.03;
    let tilt = |sx: f32| if puzzled { sx * 0.04 } else { 0.0 };
    // a closed eye: a soft downward curve
    let shut = |p: &mut Painter, x: f32, y: f32, c: Rgba| {
        let (ex, ey) = at(f, x, y);
        p.arc(ex, ey - s * 0.04, s * 0.09, s * 0.09 + lw, PI / 2.0 + 0.35, PI * 1.5 - 0.35, c);
    };

    match animal {
        Animal::Panda => {
            // outline, white ears and head, black ears with a white gap
            for sx in [-1.0, 1.0] {
                let (x, y) = at(f, sx * 0.74, 0.70);
                p.circle(x, y, 0.36 * s + lw, pal::INK);
            }
            p.circle(f.cx, f.cy, s + lw, pal::INK);
            for sx in [-1.0f32, 1.0] {
                let (x, y) = at(f, sx * 0.74, 0.70);
                p.circle(x, y, 0.36 * s, pal::WHITE);
                p.circle(x, y, 0.31 * s, pal::INK);
            }
            p.circle(f.cx, f.cy, s, pal::WHITE);
            for sx in [-1.0f32, 1.0] {
                let a = (sx * 0.74f32).atan2(0.70);
                p.arc(f.cx, f.cy, s * 0.995, s * 1.06, a - 0.33, a + 0.33, pal::WHITE);
            }
            for sx in [-1.0f32, 1.0] {
                let (x, y) = at(f, sx * 0.38, 0.02);
                p.ellipse_rot(x, y, 0.24 * s, 0.33 * s, -(sx * 35.0f32).to_radians(), pal::INK);
                if closed {
                    shut(p, sx * 0.36, 0.06, pal::WHITE);
                } else {
                    let (ex, ey) = at(f, sx * 0.36, 0.06 + tilt(sx));
                    p.circle(ex, ey, 0.105 * s, pal::WHITE);
                    let (qx, qy) = at(f, sx * 0.36 + 0.01 * sx + lx, 0.05 + tilt(sx));
                    p.circle(qx, qy, 0.05 * s, pal::INK);
                }
            }
            let (nx, ny) = at(f, 0.0, -0.26);
            p.ellipse(nx, ny, 0.13 * s, 0.09 * s, pal::INK);
        }
        Animal::Bear => {
            for sx in [-1.0, 1.0] {
                let (x, y) = at(f, sx * 0.72, 0.72);
                p.circle(x, y, 0.34 * s, pal::INK);
                let (ix, iy) = at(f, sx * 0.70, 0.70);
                p.circle(ix, iy, 0.17 * s, pal::WHITE);
            }
            p.circle(f.cx, f.cy, s, pal::INK);
            for sx in [-1.0f32, 1.0] {
                if closed {
                    shut(p, sx * 0.36, 0.08, pal::WHITE);
                } else {
                    let (ex, ey) = at(f, sx * 0.36, 0.08 + tilt(sx));
                    p.circle(ex, ey, 0.10 * s, pal::WHITE);
                    let (qx, qy) = at(f, sx * 0.37 + lx, 0.07 + tilt(sx));
                    p.circle(qx, qy, 0.05 * s, pal::INK);
                }
            }
            let (mx, my) = at(f, 0.0, -0.30);
            p.ellipse(mx, my, 0.40 * s, 0.30 * s, pal::WHITE);
            let (nx, ny) = at(f, 0.0, -0.20);
            p.ellipse(nx, ny, 0.13 * s, 0.09 * s, pal::INK);
        }
        Animal::Bunny => {
            for sx in [-1.0f32, 1.0] {
                let rot = (sx * 8.0).to_radians();
                let (x, y) = at(f, sx * 0.34, 1.10);
                p.ellipse_rot(x, y, 0.20 * s + lw, 0.60 * s + lw, rot, pal::INK);
                p.ellipse_rot(x, y, 0.20 * s, 0.60 * s, rot, pal::WHITE);
                let (ix, iy) = at(f, sx * 0.34, 1.12);
                p.ellipse_rot(ix, iy, 0.08 * s, 0.42 * s, rot, pal::INK);
            }
            p.circle(f.cx, f.cy, s + lw, pal::INK);
            p.circle(f.cx, f.cy, s, pal::WHITE);
            for sx in [-1.0f32, 1.0] {
                if closed {
                    shut(p, sx * 0.36, 0.04, pal::INK);
                } else {
                    let (ex, ey) = at(f, sx * 0.36 + lx, 0.04 + tilt(sx));
                    p.circle(ex, ey, 0.10 * s, pal::INK);
                }
            }
            let (nx, ny) = at(f, 0.0, -0.20);
            p.ellipse(nx, ny, 0.10 * s, 0.07 * s, pal::INK);
        }
        Animal::Cat => {
            // a black cat: white insides to the ears, white almond eyes with slit pupils
            for sx in [-1.0, 1.0] {
                let [a, b, d] = cat_ear(f, sx, 0.0);
                p.tri(a, b, d, pal::INK);
            }
            p.circle(f.cx, f.cy, s, pal::INK);
            for sx in [-1.0f32, 1.0] {
                let [a, b, d] = [(0.46f32, 0.78f32), (0.82, 0.58), (0.77, 0.97)].map(|(x, y)| at(f, sx * x, y));
                p.tri(a, b, d, pal::WHITE);
                if closed {
                    shut(p, sx * 0.36, 0.04, pal::WHITE);
                } else {
                    let (ex, ey) = at(f, sx * 0.36, 0.04 + tilt(sx));
                    p.ellipse(ex, ey, 0.10 * s, 0.14 * s, pal::WHITE);
                    let (qx, qy) = at(f, sx * 0.36 + lx, 0.04 + tilt(sx));
                    p.ellipse(qx, qy, 0.032 * s, 0.10 * s, pal::INK);
                }
            }
            let (nx, ny) = at(f, 0.0, -0.22);
            p.ellipse(nx, ny, 0.09 * s, 0.06 * s, pal::WHITE);
            for (dx, dy) in [(-0.16, 0.76), (0.0, 0.80), (0.16, 0.76)] {
                let (x, y) = at(f, dx, dy);
                p.rounded(x - 0.035 * s, y - 0.11 * s, 0.07 * s, 0.22 * s, 0.035 * s, pal::WHITE);
            }
        }
        Animal::Dog => {
            // a white puppy: floppy black ears (a white rim round them, as printed), a patch
            // round one eye, a big round nose and a little smile
            let ear = |sx: f32| (at(f, sx * 0.86, 0.12), -(sx * 20.0f32).to_radians());
            for sx in [-1.0f32, 1.0] {
                let ((x, y), rot) = ear(sx);
                p.ellipse_rot(x, y, 0.28 * s + lw, 0.56 * s + lw, rot, pal::INK);
            }
            p.circle(f.cx, f.cy, s + lw, pal::INK);
            for sx in [-1.0f32, 1.0] {
                let ((x, y), rot) = ear(sx);
                p.ellipse_rot(x, y, 0.28 * s, 0.56 * s, rot, pal::WHITE);
            }
            p.circle(f.cx, f.cy, s, pal::WHITE);
            for sx in [-1.0f32, 1.0] {
                let ((x, y), rot) = ear(sx);
                p.ellipse_rot(x, y, 0.23 * s, 0.51 * s, rot, pal::INK);
            }
            let (px, py) = at(f, -0.36, 0.10);
            p.ellipse_rot(px, py, 0.23 * s, 0.27 * s, 15f32.to_radians(), pal::INK);
            if closed {
                shut(p, -0.36, 0.06, pal::WHITE);
                shut(p, 0.36, 0.06, pal::INK);
            } else {
                let (ex, ey) = at(f, -0.36, 0.06 + tilt(-1.0));
                p.circle(ex, ey, 0.105 * s, pal::WHITE);
                let (qx, qy) = at(f, -0.35 + lx, 0.05 + tilt(-1.0));
                p.circle(qx, qy, 0.05 * s, pal::INK);
                let (dx, dy) = at(f, 0.36 + lx, 0.06 + tilt(1.0));
                p.circle(dx, dy, 0.09 * s, pal::INK);
            }
            let (nx, ny) = at(f, 0.0, -0.24);
            p.ellipse(nx, ny, 0.17 * s, 0.115 * s, pal::INK);
            let mw = 0.055 * s;
            let (ax, ay) = at(f, 0.0, -0.33);
            let (bx, by) = at(f, 0.0, -0.47);
            p.line(ax, ay, bx, by, mw, pal::INK);
            let half = (0.21 - 0.055) / 2.0;
            for sx in [-1.0f32, 1.0] {
                let a = (sx * 28.0f32).to_radians();
                let (c0, c1) = (sx * 0.09, -0.455);
                let (x0, y0) = at(f, c0 - a.cos() * half, c1 - a.sin() * half);
                let (x1, y1) = at(f, c0 + a.cos() * half, c1 + a.sin() * half);
                p.line(x0, y0, x1, y1, mw, pal::INK);
            }
        }
        Animal::Bird => {
            // a round black bird: crest, white ringed eyes, soft white cheeks, a white beak
            bird_crest(p, f, 0.0, pal::INK);
            p.circle(f.cx, f.cy, s, pal::INK);
            for sx in [-1.0f32, 1.0] {
                if closed {
                    shut(p, sx * 0.36, 0.12, pal::WHITE);
                } else {
                    let (ex, ey) = at(f, sx * 0.36, 0.12 + tilt(sx));
                    p.circle(ex, ey, 0.13 * s, pal::WHITE);
                    let (qx, qy) = at(f, sx * 0.35 + lx, 0.11 + tilt(sx));
                    p.circle(qx, qy, 0.065 * s, pal::INK);
                }
                let (cx, cy) = at(f, sx * 0.56, -0.20);
                p.ellipse(cx, cy, 0.10 * s, 0.065 * s, pal::WHITE);
            }
            let (a, b, c) = (at(f, -0.17, -0.08), at(f, 0.17, -0.08), at(f, 0.0, -0.36));
            p.tri(a, b, c, pal::WHITE);
        }
    }
}

// --- overlays on top of the game ------------------------------------------------------

/// 0 at `a`, 1 at `b`, eased (works with a > b too).
fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// "12" + "minutes left", "1" + "minute left", or "40" + "seconds left".
fn time_left_words(remaining: f64) -> (String, &'static str) {
    if remaining < 60.0 {
        let s = remaining.ceil().max(0.0) as i64;
        (s.to_string(), if s == 1 { "second left" } else { "seconds left" })
    } else {
        let m = (remaining / 60.0).ceil() as i64;
        (m.to_string(), if m == 1 { "minute left" } else { "minutes left" })
    }
}

/// A string of `n` fairy lights from x0 to x1, sagging by `sag`; the first `lit` glow
/// (amber when `low`), and the next to go out breathes. Pixel units.
#[allow(clippy::too_many_arguments)]
fn light_string(p: &mut Painter, x0: f32, x1: f32, y: f32, sag: f32, bulb: f32, lit: usize, low: bool, t: f32) {
    let n = DISC_LEDS;
    let yat = |f: f32| y + sag * (1.0 - (2.0 * f - 1.0).powi(2));
    let steps = 32;
    for i in 0..steps {
        let (f0, f1) = (i as f32 / steps as f32, (i + 1) as f32 / steps as f32);
        p.line(x0 + (x1 - x0) * f0, yat(f0), x0 + (x1 - x0) * f1, yat(f1), bulb * 0.22, pal::GREY_LIGHT);
    }
    let on = if low { pal::TIME_LOW } else { pal::TIME_ON };
    for i in 0..n {
        let f = i as f32 / (n - 1) as f32;
        let (bx, by) = (x0 + (x1 - x0) * f, yat(f) + bulb * 1.35);
        p.rect(bx - bulb * 0.32, by - bulb * 1.35, bulb * 0.64, bulb * 0.6, pal::GREY);
        if i < lit {
            let mut k = 1.0;
            if i + 1 == lit {
                k = 0.55 + 0.45 * breathe(t, 3.0);
            }
            if low {
                k = 0.5 + 0.5 * breathe(t, 1.6);
            }
            p.glow(bx, by, bulb * 3.4, bulb * 3.4, on.alpha(0.42 * k));
            p.ellipse(bx, by, bulb * 0.72, bulb, on.mix(pal::CREAM, 0.4 * (1.0 - k)));
            p.ellipse(bx - bulb * 0.22, by - bulb * 0.35, bulb * 0.2, bulb * 0.3, pal::CREAM.alpha(0.85));
        } else {
            p.ellipse(bx, by, bulb * 0.72, bulb, pal::BULB_OFF);
        }
    }
}

/// The pause button's cap as a little glyph: a black disc with a soft rim and "II".
fn cap_glyph(p: &mut Painter, cx: f32, cy: f32, r: f32, rim: Rgba) {
    p.circle(cx, cy, r * 1.16, rim);
    p.circle(cx, cy, r, pal::INK);
    p.circle(cx - r * 0.2, cy - r * 0.25, r * 0.55, Rgba(1.0, 1.0, 1.0, 0.05));
    let (bw, bh) = (r * 0.2, r * 0.8);
    p.rounded(cx - r * 0.33 - bw / 2.0, cy - bh / 2.0, bw, bh, bw / 2.0, pal::WHITE);
    p.rounded(cx + r * 0.33 - bw / 2.0, cy - bh / 2.0, bw, bh, bw / 2.0, pal::WHITE);
}

/// Paused. The game rests, softly dimmed, behind a card built like the console: a white
/// deck on a black base. Her animal sits on the deck beside a big "minutes left", today's
/// fairy lights are strung across the top, and the base shows the pause button to press.
pub fn paused_overlay(p: &mut Painter, c: &Ctx) {
    let st = St::new(p);
    let e = 1.0 - (1.0 - (c.phase_secs / 0.35).clamp(0.0, 1.0)).powi(3); // entrance
    // a soft, slightly greyed wash so the game reads as "resting"
    p.fill(Rgba(0.10, 0.10, 0.11, 0.08 * e));
    p.fill(pal::GREY.alpha(0.12 * e));

    let (w, h, base_h, rad) = (620.0, 330.0, 78.0, 34.0);
    let float = (c.t * 0.9).sin() * 2.0;
    let x = 640.0 - w / 2.0;
    let top = 198.0 + (1.0 - e) * 44.0 + float;
    let deck_h = h - base_h;
    let (sx, sy, sd) = (|v: f32| st.x(v), |v: f32| st.y(v), |v: f32| st.d(v));

    // shadow, black base, white deck, the parting-line groove
    p.glow(sx(640.0), sy(top + h + 6.0), sd(w * 0.62), sd(46.0), Rgba(0.0, 0.0, 0.0, 0.35 * e));
    p.rounded(sx(x), sy(top + 10.0), sd(w), sd(h), sd(rad), Rgba(0.0, 0.0, 0.0, 0.28 * e));
    p.rounded(sx(x), sy(top), sd(w), sd(h), sd(rad), pal::SHELL_DARK);
    p.rounded(sx(x), sy(top), sd(w), sd(deck_h), sd(rad), pal::SHELL_LIGHTER);
    p.rect(sx(x), sy(top + deck_h - rad), sd(w), sd(rad), pal::SHELL_LIGHTER);
    p.rect(sx(x), sy(top + deck_h), sd(w), sd(3.0), pal::CHARCOAL);

    // today's lights across the top of the deck
    let lit = if c.player.is_some() { (c.time_fraction * DISC_LEDS as f32).ceil() as usize } else { 0 };
    let low = c.remaining_secs < 60.0;
    light_string(p, sx(x + 44.0), sx(x + w - 44.0), sy(top + 26.0), sd(14.0), sd(8.0), lit, low, c.t);

    // her animal, sitting calmly on a little cushion at the left of the deck
    let (ax, ay) = (x + 158.0, top + deck_h - 32.0);
    p.ellipse(sx(ax), sy(ay + 6.0), sd(98.0), sd(14.0), Rgba(0.0, 0.0, 0.0, 0.07));
    p.ellipse(sx(ax), sy(ay + 2.0), sd(86.0), sd(18.0), pal::CUSHION_SHADE);
    p.ellipse(sx(ax), sy(ay - 4.0), sd(86.0), sd(17.0), pal::CUSHION);
    if let Some(pl) = c.player {
        animal(p, st, pl.animal, ax, ay - 8.0, 40.0, c.t * 0.7, Mood::Awake { look: 0.0 }, 0.0, None, 0.0);
    }

    // the big friendly number
    let (num, words) = time_left_words(c.remaining_secs);
    let cx = x + 440.0;
    let num_col = if low { pal::TIME_LOW.mix(pal::INK, 0.35) } else { pal::INK };
    p.text(&num, sx(cx), sy(top + 142.0), sd(118.0), num_col);
    p.text(words, sx(cx), sy(top + 212.0), sd(28.0), pal::GREY);

    // the base: the pause button glyph and a short hint
    let by = top + deck_h + 3.0 + (base_h - 3.0) / 2.0;
    let rim = pal::CHARCOAL.mix(pal::GREY, 0.35 + 0.35 * breathe(c.t, 2.4));
    cap_glyph(p, sx(x + 62.0), sy(by), sd(22.0), rim);
    let hint = "Press to play";
    let tw = p.text_width(hint, sd(26.0));
    p.text(hint, sx(x + 102.0) + tw / 2.0, sy(by), sd(26.0), pal::WHITE);
    if let Some(pl) = c.player {
        let nw = p.text_width(&pl.name, sd(22.0));
        p.text(&pl.name, sx(x + w - 36.0) - nw / 2.0, sy(by), sd(22.0), pal::GREY_LIGHT);
    }
}

/// The last minute: a calm countdown in the top corner. A white pill with her animal in
/// an amber ring that empties, and the seconds left. After a few seconds it tucks into
/// just the ring so it stays out of the game's way; for the last ten seconds it opens
/// again, a little bigger, breathing gently. At 0 the time-up scene takes over.
pub fn last_minute_badge(p: &mut Painter, c: &Ctx) {
    let rem = c.remaining_secs as f32;
    if rem >= 60.0 || rem <= 0.0 {
        return;
    }
    let u = p.u();
    let show = smoothstep(47.0, 50.0, rem).max(smoothstep(12.0, 10.0, rem));
    let grow = smoothstep(10.0, 8.0, rem);
    let appear = smoothstep(60.0, 59.4, rem);
    let scale = (1.0 + 0.14 * grow + 0.035 * grow * breathe(c.t, 1.0)) * (0.85 + 0.15 * appear);

    let r = 38.0 * u * scale;
    let pad = 9.0 * u * scale;
    let pill_h = 2.0 * (r + pad);
    let text_w = 132.0 * u * scale;
    let pill_w = pill_h + show * text_w;
    let (right, top) = (p.w - 34.0 * u, 34.0 * u);
    let (x, cy) = (right - pill_w, top + pill_h / 2.0);
    let ccx = x + pill_h / 2.0;

    // soft shadow so it reads over bright and dark games
    p.glow(x + pill_w / 2.0, cy + 6.0 * u, pill_w * 0.75, pill_h * 0.75, Rgba(0.0, 0.0, 0.0, 0.30 * appear));
    p.rounded(x, top + 3.0 * u, pill_w, pill_h, pill_h / 2.0, Rgba(0.0, 0.0, 0.0, 0.22 * appear));
    p.rounded(x, top, pill_w, pill_h, pill_h / 2.0, pal::SHELL_LIGHTER);

    // the ring empties clockwise from the top
    let frac = (rem / 60.0).clamp(0.0, 1.0);
    let ring_w = 7.0 * u * scale;
    p.ring(ccx, cy, r - ring_w, r, pal::BULB_OFF);
    let glow = 0.75 + 0.25 * breathe(c.t, 1.6);
    p.arc(ccx, cy, r - ring_w, r, 0.0, TAU * frac, pal::TIME_LOW.alpha(glow));
    let (ex, ey) = ((TAU * frac).sin() * (r - ring_w / 2.0), -(TAU * frac).cos() * (r - ring_w / 2.0));
    p.circle(ccx + ex, cy + ey, ring_w * 0.62, pal::TIME_LOW);
    if let Some(pl) = c.player {
        face(p, pl.animal, FacePos { cx: ccx, cy: cy + 3.0 * u * scale, s: r * 0.5 }, c.t, false, false, 0.0);
    }

    // the seconds, when open
    if show > 0.01 {
        let secs = rem.ceil() as i64;
        let tx = ccx + r + pad + text_w * 0.42;
        let col = pal::INK.alpha(show);
        p.text(&secs.to_string(), tx, cy - 7.0 * u * scale, 44.0 * u * scale, col);
        p.text(if secs == 1 { "second" } else { "seconds" }, tx, cy + 25.0 * u * scale, 16.0 * u * scale, pal::GREY.alpha(show));
    }
}

/// PC only: what the two LED rings on the console are showing, on a little white deck
/// with a black base, like the console.
pub fn led_preview(p: &mut Painter, leds: &[Rgba; leds::ALL_LEDS]) {
    let u = p.u();
    let (w, h) = (250.0 * u, 140.0 * u);
    let (x, y) = (p.w - w - 16.0 * u, p.h - h - 16.0 * u);
    p.rounded(x + 3.0 * u, y + 5.0 * u, w, h, 18.0 * u, Rgba(0.0, 0.0, 0.0, 0.3));
    p.rounded(x, y, w, h, 18.0 * u, pal::SHELL_DARK);
    p.rounded(x, y, w, h - 22.0 * u, 18.0 * u, pal::SHELL_LIGHT);
    p.rect(x, y + h - 40.0 * u, w, 18.0 * u, pal::SHELL_LIGHT);
    let draw_ring = |p: &mut Painter, cx: f32, cy: f32, r: f32, leds: &[Rgba], dot: f32| {
        p.circle(cx, cy, r - dot * 2.0, pal::SHELL_LIGHTER);
        for (i, c) in leds.iter().enumerate() {
            let a = i as f32 / leds.len() as f32 * TAU;
            let (lx, ly) = (cx + a.sin() * r, cy - a.cos() * r);
            let lum = ((c.0 + c.1 + c.2) / 3.0).min(1.0);
            if lum > 0.02 {
                p.glow(lx, ly, dot * 3.0, dot * 3.0, c.alpha(0.6 * lum));
            }
            p.circle(lx, ly, dot, Rgba::hex(0xD9D6CF).mix(*c, (lum * 3.0).min(1.0)));
        }
    };
    draw_ring(p, x + 75.0 * u, y + 56.0 * u, 42.0 * u, &leds[..DISC_LEDS], 4.0 * u);
    draw_ring(p, x + 185.0 * u, y + 56.0 * u, 28.0 * u, &leds[DISC_LEDS..DISC_LEDS + TOKEN_LEDS], 4.0 * u);
    p.text("console LEDs  (V)", x + w / 2.0, y + h - 11.0 * u, 12.0 * u, pal::SHELL_LIGHT);
}
