//! The windowed console: SDL3 video, audio and gamepads, the console's own screens, and
//! (on the PC) keys standing in for the NFC readers and the pause button.
//!
//! Hardware stand-ins:
//!   F5-F8 (or T) = put player 1-4's token in / take it out
//!   1-9 = put disc 1-9 on the well / lift it      L = lift / return the last disc
//!   P (or the controller's Guide button) = pause button
//!   = / - = parent gives / takes 5 minutes        V = show / hide the LED preview
//!   F11 = fullscreen   Esc = save and quit
//! The game shelf (token in, no disc): G or any controller button opens it; arrows look
//! around, Z / Enter (the bottom button) asks for a game, X / Backspace (the right
//! button) goes back.
//! Game controls on the keyboard (port 1):
//!   arrows = D-pad, X = A, Z = B, S = X, A = Y, Q/W = L/R, Enter = Start, Right Shift = Select

use crate::console::{ConsoleConfig, colour};
use crate::core::{Frame, MAX_PORTS, PadState};
use crate::gfx::{Painter, Rgba};
use crate::libretro::*;
use crate::session::{Phase, Session};
use crate::shelf::{Nav, Shelf};
use crate::{Config, leds, screens};
use anyhow::{Result, bail};
use log::{debug, error, info, warn};
use sdl3_sys::everything::*;
use std::ffi::{CStr, CString, c_int};
use std::ptr::null_mut;

/// How much audio to keep queued: enough to ride out a slow frame, little enough that
/// sound stays in step with the picture.
const AUDIO_TARGET_SECS: f64 = 0.050;
/// Screens fade in from black this fast when the console changes what it's doing.
const FADE_SECS: f32 = 0.35;

fn sdl_error() -> String {
    unsafe { CStr::from_ptr(SDL_GetError()) }.to_string_lossy().into_owned()
}

fn now_secs() -> f64 {
    (unsafe { SDL_GetTicksNS() }) as f64 / 1e9
}

struct Video {
    window: *mut SDL_Window,
    renderer: *mut SDL_Renderer,
    texture: *mut SDL_Texture,
    tex_w: u32,
    tex_h: u32,
    tex_format: u32,
    fullscreen: bool,
}

impl Video {
    fn new(title: &str) -> Result<Video> {
        let title = CString::new(title)?;
        let window = unsafe { SDL_CreateWindow(title.as_ptr(), 1280, 720, SDL_WINDOW_RESIZABLE) };
        if window.is_null() {
            bail!("SDL_CreateWindow: {}", sdl_error());
        }
        let renderer = unsafe { SDL_CreateRenderer(window, std::ptr::null()) };
        if renderer.is_null() {
            bail!("SDL_CreateRenderer: {}", sdl_error());
        }
        // pacing comes from the audio queue, so presenting must not block on vsync
        unsafe { SDL_SetRenderVSync(renderer, 0) };
        Ok(Video { window, renderer, texture: null_mut(), tex_w: 0, tex_h: 0, tex_format: u32::MAX, fullscreen: false })
    }

    fn upload(&mut self, f: &Frame) {
        if f.width == 0 || f.height == 0 {
            return;
        }
        if self.texture.is_null() || f.width != self.tex_w || f.height != self.tex_h || f.format != self.tex_format {
            unsafe {
                if !self.texture.is_null() {
                    SDL_DestroyTexture(self.texture);
                }
                let fmt = match f.format {
                    RETRO_PIXEL_FORMAT_XRGB8888 => SDL_PIXELFORMAT_XRGB8888,
                    RETRO_PIXEL_FORMAT_RGB565 => SDL_PIXELFORMAT_RGB565,
                    _ => SDL_PIXELFORMAT_XRGB1555,
                };
                self.texture = SDL_CreateTexture(
                    self.renderer,
                    fmt,
                    SDL_TEXTUREACCESS_STREAMING,
                    f.width as c_int,
                    f.height as c_int,
                );
                if self.texture.is_null() {
                    error!("SDL_CreateTexture: {}", sdl_error());
                    return;
                }
                SDL_SetTextureScaleMode(self.texture, SDL_SCALEMODE_PIXELART);
            }
            self.tex_w = f.width;
            self.tex_h = f.height;
            self.tex_format = f.format;
        }
        unsafe { SDL_UpdateTexture(self.texture, std::ptr::null(), f.data.as_ptr().cast(), f.pitch as c_int) };
    }

    /// Forget the last game's picture (a new game is starting).
    fn clear_picture(&mut self) {
        if !self.texture.is_null() {
            unsafe { SDL_DestroyTexture(self.texture) };
            self.texture = null_mut();
        }
    }

    /// Black, then the game picture as large as fits at the core's aspect ratio.
    /// `dim` (0..1) darkens it.
    fn draw_game(&mut self, aspect: f32, dim: f32) {
        unsafe {
            SDL_SetRenderDrawColor(self.renderer, 0, 0, 0, 255);
            SDL_RenderClear(self.renderer);
            if self.texture.is_null() {
                return;
            }
            let (mut ow, mut oh) = (0, 0);
            SDL_GetRenderOutputSize(self.renderer, &mut ow, &mut oh);
            let aspect = if aspect > 0.0 { aspect } else { self.tex_w as f32 / self.tex_h as f32 };
            let (ow, oh) = (ow as f32, oh as f32);
            let (w, h) = if ow / oh > aspect { (oh * aspect, oh) } else { (ow, ow / aspect) };
            let dst = SDL_FRect { x: (ow - w) / 2.0, y: (oh - h) / 2.0, w, h };
            SDL_RenderTexture(self.renderer, self.texture, std::ptr::null(), &dst);
            if dim > 0.0 {
                SDL_SetRenderDrawBlendMode(self.renderer, SDL_BLENDMODE_BLEND);
                SDL_SetRenderDrawColorFloat(self.renderer, 0.0, 0.0, 0.0, dim);
                SDL_RenderFillRect(self.renderer, &dst);
            }
        }
    }

    fn present(&mut self) {
        unsafe { SDL_RenderPresent(self.renderer) };
    }

    fn toggle_fullscreen(&mut self) {
        self.fullscreen = !self.fullscreen;
        unsafe { SDL_SetWindowFullscreen(self.window, self.fullscreen) };
    }
}

impl Drop for Video {
    fn drop(&mut self) {
        unsafe {
            if !self.texture.is_null() {
                SDL_DestroyTexture(self.texture);
            }
            SDL_DestroyRenderer(self.renderer);
            SDL_DestroyWindow(self.window);
        }
    }
}

struct Audio {
    stream: *mut SDL_AudioStream,
    rate: f64,
}

impl Audio {
    fn open(rate: f64) -> Option<Audio> {
        let spec = SDL_AudioSpec { format: SDL_AUDIO_S16, channels: 2, freq: rate.round() as c_int };
        let stream = unsafe { SDL_OpenAudioDeviceStream(SDL_AUDIO_DEVICE_DEFAULT_PLAYBACK, &spec, None, null_mut()) };
        if stream.is_null() {
            warn!("no audio ({}); timing from the clock instead", sdl_error());
            return None;
        }
        unsafe { SDL_ResumeAudioStreamDevice(stream) };
        Some(Audio { stream, rate })
    }

    fn push(&self, samples: &[i16]) {
        if !samples.is_empty() {
            unsafe { SDL_PutAudioStreamData(self.stream, samples.as_ptr().cast(), (samples.len() * 2) as c_int) };
        }
    }

    fn queued_secs(&self) -> f64 {
        let bytes = unsafe { SDL_GetAudioStreamQueued(self.stream) }.max(0) as f64;
        bytes / 4.0 / self.rate
    }

    fn clear(&self) {
        unsafe { SDL_ClearAudioStream(self.stream) };
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        unsafe { SDL_DestroyAudioStream(self.stream) };
    }
}

/// Up to four gamepads, given ports in the order they were plugged in.
struct Pads {
    slots: [*mut SDL_Gamepad; MAX_PORTS],
}

impl Pads {
    fn added(&mut self, id: SDL_JoystickID) {
        if self.slots.iter().any(|&p| !p.is_null() && unsafe { SDL_GetGamepadID(p) } == id) {
            return;
        }
        let Some(port) = self.slots.iter().position(|p| p.is_null()) else {
            warn!("more than {MAX_PORTS} gamepads; ignoring the new one");
            return;
        };
        let pad = unsafe { SDL_OpenGamepad(id) };
        if pad.is_null() {
            warn!("SDL_OpenGamepad: {}", sdl_error());
            return;
        }
        let name = unsafe { CStr::from_ptr(SDL_GetGamepadName(pad)) }.to_string_lossy().into_owned();
        info!("controller {} = {name}", port + 1);
        // controllers with player lights (Xbox, PlayStation, Switch) show their number
        unsafe { SDL_SetGamepadPlayerIndex(pad, port as c_int) };
        self.slots[port] = pad;
    }

    /// What's connected, for the dashboard's Controllers page.
    fn info(&self) -> Vec<crate::controllers::PadInfo> {
        use crate::controllers::{PadInfo, Power};
        let mut out = Vec::new();
        for (i, &pad) in self.slots.iter().enumerate() {
            if pad.is_null() {
                continue;
            }
            let name = unsafe { CStr::from_ptr(SDL_GetGamepadName(pad)) }.to_string_lossy().into_owned();
            let wireless = match unsafe { SDL_GetGamepadConnectionState(pad) } {
                SDL_JOYSTICK_CONNECTION_WIRELESS => Some(true),
                SDL_JOYSTICK_CONNECTION_WIRED => Some(false),
                _ => None,
            };
            let mut pct: c_int = -1;
            let state = unsafe { SDL_GetGamepadPowerInfo(pad, &mut pct) };
            let pct = (0..=100).contains(&pct).then_some(pct as u8);
            let power = match state {
                SDL_POWERSTATE_ON_BATTERY => Some(Power::Battery(pct)),
                SDL_POWERSTATE_CHARGING => Some(Power::Charging(pct)),
                SDL_POWERSTATE_CHARGED => Some(Power::Charged),
                SDL_POWERSTATE_NO_BATTERY => Some(Power::Wired),
                _ => None,
            };
            out.push(PadInfo { port: i + 1, name, wireless, power });
        }
        out
    }

    /// Carry out what the dashboard asked: rumble one to identify it, or swap two ports.
    fn apply(&mut self, r: crate::controllers::PadRequest) {
        use crate::controllers::PadRequest;
        match r {
            PadRequest::Identify(port) => {
                if let Some(&pad) = self.slots.get(port.wrapping_sub(1)) {
                    if !pad.is_null() {
                        unsafe { SDL_RumbleGamepad(pad, 0xA000, 0xE000, 600) };
                    }
                }
            }
            PadRequest::Swap(a, b) => {
                let (a, b) = (a.wrapping_sub(1), b.wrapping_sub(1));
                if a < MAX_PORTS && b < MAX_PORTS && a != b {
                    self.slots.swap(a, b);
                    for i in [a, b] {
                        if !self.slots[i].is_null() {
                            unsafe { SDL_SetGamepadPlayerIndex(self.slots[i], i as c_int) };
                        }
                    }
                    info!("controllers on ports {} and {} swapped", a + 1, b + 1);
                }
            }
        }
    }

    fn removed(&mut self, id: SDL_JoystickID) {
        for (port, slot) in self.slots.iter_mut().enumerate() {
            if !slot.is_null() && unsafe { SDL_GetGamepadID(*slot) } == id {
                unsafe { SDL_CloseGamepad(*slot) };
                *slot = null_mut();
                info!("controller {} unplugged", port + 1);
            }
        }
    }

    fn read(&self, out: &mut [PadState; MAX_PORTS]) {
        for (pad, state) in self.slots.iter().zip(out.iter_mut()) {
            *state = PadState::default();
            if !pad.is_null() {
                *state = read_gamepad(*pad);
            }
        }
    }
}

impl Drop for Pads {
    fn drop(&mut self) {
        for p in self.slots {
            if !p.is_null() {
                unsafe { SDL_CloseGamepad(p) };
            }
        }
    }
}

/// libretro's buttons are positional on a SNES pad, as SDL's are on an Xbox pad:
/// bottom = B, right = A, left = Y, top = X.
const BUTTON_MAP: [(SDL_GamepadButton, u32); 14] = [
    (SDL_GAMEPAD_BUTTON_SOUTH, RETRO_DEVICE_ID_JOYPAD_B),
    (SDL_GAMEPAD_BUTTON_EAST, RETRO_DEVICE_ID_JOYPAD_A),
    (SDL_GAMEPAD_BUTTON_WEST, RETRO_DEVICE_ID_JOYPAD_Y),
    (SDL_GAMEPAD_BUTTON_NORTH, RETRO_DEVICE_ID_JOYPAD_X),
    (SDL_GAMEPAD_BUTTON_BACK, RETRO_DEVICE_ID_JOYPAD_SELECT),
    (SDL_GAMEPAD_BUTTON_START, RETRO_DEVICE_ID_JOYPAD_START),
    (SDL_GAMEPAD_BUTTON_DPAD_UP, RETRO_DEVICE_ID_JOYPAD_UP),
    (SDL_GAMEPAD_BUTTON_DPAD_DOWN, RETRO_DEVICE_ID_JOYPAD_DOWN),
    (SDL_GAMEPAD_BUTTON_DPAD_LEFT, RETRO_DEVICE_ID_JOYPAD_LEFT),
    (SDL_GAMEPAD_BUTTON_DPAD_RIGHT, RETRO_DEVICE_ID_JOYPAD_RIGHT),
    (SDL_GAMEPAD_BUTTON_LEFT_SHOULDER, RETRO_DEVICE_ID_JOYPAD_L),
    (SDL_GAMEPAD_BUTTON_RIGHT_SHOULDER, RETRO_DEVICE_ID_JOYPAD_R),
    (SDL_GAMEPAD_BUTTON_LEFT_STICK, RETRO_DEVICE_ID_JOYPAD_L3),
    (SDL_GAMEPAD_BUTTON_RIGHT_STICK, RETRO_DEVICE_ID_JOYPAD_R3),
];

/// Stick past this counts as a D-pad press, so 2D games also work with the stick.
const STICK_AS_DPAD: i16 = 16000;

fn read_gamepad(pad: *mut SDL_Gamepad) -> PadState {
    let mut s = PadState::default();
    unsafe {
        for (sdl, retro) in BUTTON_MAP {
            if SDL_GetGamepadButton(pad, sdl) {
                s.buttons |= 1 << retro;
            }
        }
        if SDL_GetGamepadAxis(pad, SDL_GAMEPAD_AXIS_LEFT_TRIGGER) > 8000 {
            s.buttons |= 1 << RETRO_DEVICE_ID_JOYPAD_L2;
        }
        if SDL_GetGamepadAxis(pad, SDL_GAMEPAD_AXIS_RIGHT_TRIGGER) > 8000 {
            s.buttons |= 1 << RETRO_DEVICE_ID_JOYPAD_R2;
        }
        let axes = [SDL_GAMEPAD_AXIS_LEFTX, SDL_GAMEPAD_AXIS_LEFTY, SDL_GAMEPAD_AXIS_RIGHTX, SDL_GAMEPAD_AXIS_RIGHTY];
        for (i, a) in axes.into_iter().enumerate() {
            s.analog[i] = SDL_GetGamepadAxis(pad, a);
        }
    }
    let (x, y) = (s.analog[0], s.analog[1]);
    for (cond, id) in [
        (x < -STICK_AS_DPAD, RETRO_DEVICE_ID_JOYPAD_LEFT),
        (x > STICK_AS_DPAD, RETRO_DEVICE_ID_JOYPAD_RIGHT),
        (y < -STICK_AS_DPAD, RETRO_DEVICE_ID_JOYPAD_UP),
        (y > STICK_AS_DPAD, RETRO_DEVICE_ID_JOYPAD_DOWN),
    ] {
        if cond {
            s.buttons |= 1 << id;
        }
    }
    s
}

const KEY_MAP: [(SDL_Scancode, u32); 12] = [
    (SDL_SCANCODE_UP, RETRO_DEVICE_ID_JOYPAD_UP),
    (SDL_SCANCODE_DOWN, RETRO_DEVICE_ID_JOYPAD_DOWN),
    (SDL_SCANCODE_LEFT, RETRO_DEVICE_ID_JOYPAD_LEFT),
    (SDL_SCANCODE_RIGHT, RETRO_DEVICE_ID_JOYPAD_RIGHT),
    (SDL_SCANCODE_X, RETRO_DEVICE_ID_JOYPAD_A),
    (SDL_SCANCODE_Z, RETRO_DEVICE_ID_JOYPAD_B),
    (SDL_SCANCODE_S, RETRO_DEVICE_ID_JOYPAD_X),
    (SDL_SCANCODE_A, RETRO_DEVICE_ID_JOYPAD_Y),
    (SDL_SCANCODE_Q, RETRO_DEVICE_ID_JOYPAD_L),
    (SDL_SCANCODE_W, RETRO_DEVICE_ID_JOYPAD_R),
    (SDL_SCANCODE_RETURN, RETRO_DEVICE_ID_JOYPAD_START),
    (SDL_SCANCODE_RSHIFT, RETRO_DEVICE_ID_JOYPAD_SELECT),
];

fn read_keyboard() -> u16 {
    let mut n: c_int = 0;
    let keys = unsafe { SDL_GetKeyboardState(&mut n) };
    let keys = unsafe { std::slice::from_raw_parts(keys, n as usize) };
    let mut buttons = 0u16;
    for (sc, retro) in KEY_MAP {
        if keys.get(sc.0 as usize).copied().unwrap_or(false) {
            buttons |= 1 << retro;
        }
    }
    buttons
}

/// Turns held buttons into shelf presses: one on each new press, and for a held
/// direction a repeat after a moment, like a keyboard.
struct NavInput {
    prev: u16,
    held: Option<(Nav, u32, f64)>,
}

impl NavInput {
    const DIRS: [(u32, Nav); 4] = [
        (RETRO_DEVICE_ID_JOYPAD_UP, Nav::Up),
        (RETRO_DEVICE_ID_JOYPAD_DOWN, Nav::Down),
        (RETRO_DEVICE_ID_JOYPAD_LEFT, Nav::Left),
        (RETRO_DEVICE_ID_JOYPAD_RIGHT, Nav::Right),
    ];

    /// The presses since last time, and whether any button at all was newly pressed.
    fn step(&mut self, bits: u16, now: f64) -> (Vec<Nav>, bool) {
        let edge = bits & !self.prev;
        self.prev = bits;
        let on = |b: u32| edge & (1 << b) != 0;
        let mut out = Vec::new();
        for (b, nav) in Self::DIRS {
            if on(b) {
                out.push(nav);
                self.held = Some((nav, b, now + 0.40));
            }
        }
        if let Some((nav, b, at)) = self.held {
            if bits & (1 << b) == 0 {
                self.held = None;
            } else if now >= at {
                out.push(nav);
                self.held = Some((nav, b, at + 0.12));
            }
        }
        if on(RETRO_DEVICE_ID_JOYPAD_B) || on(RETRO_DEVICE_ID_JOYPAD_START) {
            out.push(Nav::Ask);
        }
        if on(RETRO_DEVICE_ID_JOYPAD_A) || on(RETRO_DEVICE_ID_JOYPAD_SELECT) {
            out.push(Nav::Back);
        }
        (out, edge != 0)
    }
}

/// The local time of day as hours, 0..24.
fn local_hour() -> f32 {
    let now = jiff::ZonedDateTime::now();
    now.hour() as f32 + now.minute() as f32 / 60.0
}

/// The local time for the home screen: "4:52 PM", or "16:52" with `h24`.
fn local_clock(h24: bool) -> String {
    let now = jiff::ZonedDateTime::now();
    let (h, m) = (now.hour() as i32, now.minute() as i32);
    if h24 {
        format!("{h:02}:{m:02}")
    } else {
        let h12 = if h % 12 == 0 { 12 } else { h % 12 };
        format!("{h12}:{m:02} {}", if h < 12 { "AM" } else { "PM" })
    }
}

/// Run the console. `autostart` puts a token and a disc in straight away (`discd play`).
pub fn run_console(cfg: Config, console: ConsoleConfig, autostart: Option<(String, String)>) -> Result<()> {
    if !unsafe { SDL_Init(SDL_INIT_VIDEO | SDL_INIT_AUDIO | SDL_INIT_GAMEPAD) } {
        bail!("SDL_Init: {}", sdl_error());
    }
    let result = run(cfg, console, autostart);
    unsafe { SDL_Quit() };
    result
}

fn key_number(sc: SDL_Scancode) -> Option<usize> {
    let n = sc.0 - SDL_SCANCODE_1.0;
    (0..9).contains(&n).then_some(n as usize + 1)
}

fn run(cfg: Config, console: ConsoleConfig, autostart: Option<(String, String)>) -> Result<()> {
    let mut video = Video::new("Domino")?;
    let mut hardware = crate::hw::Hardware::start(&cfg.hardware);
    // the parent dashboard (not for `discd play`, whose players and discs are made up)
    let dashboard_port = if autostart.is_none() { cfg.dashboard_port } else { 0 };
    let dashboard_pin = cfg.dashboard_pin.clone();
    let dash_paths = crate::dashboard::Paths {
        data_dir: cfg.data_dir.clone(),
        saves_dir: cfg.saves_dir.clone(),
        games_dir: cfg.games_dir.clone(),
        cores_dir: cfg.cores_dir.clone(),
    };
    // the home screen's settings and the weather outside (fetched in the background)
    let home = crate::weather::Home::start(&cfg.data_dir);
    let cec_on = cfg.hardware.enabled && cfg.hardware.cec;
    let mut session = Session::new(cfg, console);
    session.recover_history();
    // connected controllers for the dashboard, and Bluetooth pairing on the Pi
    let controllers = crate::controllers::Controllers::start(dashboard_port != 0);
    let mut pads_at = 0.0;
    let dashboard = if dashboard_port != 0 {
        crate::dashboard::start(dashboard_port, dashboard_pin, session.snapshot(), dash_paths, home.clone(), controllers.clone())
    } else {
        None
    };
    let mut reader_error: Option<(String, f64)> = None;
    let mut snapshot_at = now_secs();
    let mut audio: Option<Audio> = None;
    let mut pads = Pads { slots: [null_mut(); MAX_PORTS] };
    if let Some((token, disc)) = autostart {
        session.token_in(&token);
        session.disc_on(&disc);
    }

    let mut frame = Frame::default();
    let mut samples = Vec::with_capacity(4096);
    let mut input = [PadState::default(); MAX_PORTS];
    // the on-screen LED preview is for the PC; on the console the real LEDs show it
    let mut show_leds = !hardware.active();
    let mut last_disc: Option<String> = None;

    let t0 = now_secs();
    let mut last_tick = t0;
    let mut last_phase = Phase::Standby;
    let mut phase_since = t0;
    let mut fade_since = t0;
    let mut next_frame = t0;
    let (mut stat_frames, mut stat_since) = (0u32, t0);
    let mut hour = local_hour();
    let mut hour_checked = t0;
    let mut weather_now: Option<crate::weather::WeatherNow> = None;
    let mut weather_at = t0 - 10.0;
    let mut clock_24h = false;
    let mut shelf: Vec<Rgba> = session.console.discs.iter().map(|d| colour(&d.colour)).collect();
    // the game shelf (every game, as covers) and the controller presses that drive it
    let mut games_shelf = Shelf::new();
    let mut nav_in = NavInput { prev: 0, held: None };
    let mut nav_keys: Vec<Nav> = Vec::new();
    let mut open_shelf = false;

    'main: loop {
        let mut ev = SDL_Event::default();
        while unsafe { SDL_PollEvent(&mut ev) } {
            let ty = SDL_EventType(unsafe { ev.r#type });
            match ty {
                SDL_EVENT_QUIT => break 'main,
                SDL_EVENT_GAMEPAD_ADDED => pads.added(unsafe { ev.gdevice.which }),
                SDL_EVENT_GAMEPAD_REMOVED => pads.removed(unsafe { ev.gdevice.which }),
                SDL_EVENT_GAMEPAD_BUTTON_DOWN
                    if unsafe { ev.gbutton.button } as i32 == SDL_GAMEPAD_BUTTON_GUIDE.0 =>
                {
                    session.pause_pressed()
                }
                SDL_EVENT_KEY_DOWN if !unsafe { ev.key.repeat } => {
                    let sc = unsafe { ev.key.scancode };
                    let token_key = match sc {
                        SDL_SCANCODE_T | SDL_SCANCODE_F5 => Some(1),
                        SDL_SCANCODE_F6 => Some(2),
                        SDL_SCANCODE_F7 => Some(3),
                        SDL_SCANCODE_F8 => Some(4),
                        _ => None,
                    };
                    if let Some(n) = token_key {
                        let tag = format!("pc-token-{n}");
                        if session.player().is_some_and(|p| p.tag == tag) {
                            session.token_out();
                        } else {
                            session.token_in(&tag);
                        }
                        continue;
                    }
                    if let Some(n) = key_number(sc) {
                        let tag = format!("pc-disc-{n}");
                        if session.disc_present() && last_disc.as_deref() == Some(tag.as_str()) {
                            session.disc_off();
                        } else {
                            session.disc_on(&tag);
                            last_disc = Some(tag);
                        }
                        continue;
                    }
                    match sc {
                        SDL_SCANCODE_G => open_shelf = true,
                        SDL_SCANCODE_BACKSPACE => nav_keys.push(Nav::Back),
                        SDL_SCANCODE_ESCAPE => break 'main,
                        SDL_SCANCODE_F11 => video.toggle_fullscreen(),
                        SDL_SCANCODE_V => show_leds = !show_leds,
                        // P on the PC; the console's pause button is a gpio-key sending KEY_PAUSE
                        SDL_SCANCODE_P | SDL_SCANCODE_PAUSE => session.pause_pressed(),
                        SDL_SCANCODE_EQUALS | SDL_SCANCODE_KP_PLUS => session.bonus(5.0),
                        SDL_SCANCODE_MINUS | SDL_SCANCODE_KP_MINUS => session.bonus(-5.0),
                        SDL_SCANCODE_L => {
                            if session.disc_present() {
                                session.disc_off();
                            } else if let Some(tag) = last_disc.clone() {
                                session.disc_on(&tag);
                            }
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }

        // the NFC readers (on the Pi)
        while let Ok(ev) = hardware.events.try_recv() {
            match ev {
                crate::hw::HwEvent::TokenIn(uid) => {
                    crate::hw::cec::wake();
                    session.token_in(&uid);
                }
                crate::hw::HwEvent::TokenOut => session.token_out(),
                crate::hw::HwEvent::DiscOn(uid) => session.disc_on(&uid),
                crate::hw::HwEvent::DiscOff => session.disc_off(),
                crate::hw::HwEvent::ReaderError(e) => {
                    warn!("{e}");
                    reader_error = Some((e, now_secs()));
                }
            }
        }

        // controllers: the dashboard's requests, and what's connected (every 2 s)
        for r in controllers.take_requests() {
            pads.apply(r);
        }
        if now_secs() - pads_at >= 2.0 {
            pads_at = now_secs();
            controllers.set_pads(pads.info());
        }

        // the parent dashboard: apply what the parent asked for, keep its view fresh
        if let Some(d) = &dashboard {
            let mut replies = Vec::new();
            while let Ok(req) = d.requests.try_recv() {
                let result = session.apply(req.cmd);
                replies.push((req.reply, result));
            }
            let t = now_secs();
            if !replies.is_empty() || t - snapshot_at >= 1.0 {
                snapshot_at = t;
                let mut snap = session.snapshot();
                snap.hw = crate::session::HwView {
                    active: hardware.active(),
                    cec: cec_on,
                    reader_error: reader_error.as_ref().map(|(m, at)| (m.clone(), (t - at).max(0.0) as u64)),
                };
                if let Ok(mut s) = d.snapshot.lock() {
                    *s = snap;
                }
                shelf = session.console.discs.iter().map(|d| colour(&d.colour)).collect();
            }
            for (reply, result) in replies {
                let _ = reply.send(result);
            }
        }

        if std::mem::take(&mut session.new_game) {
            video.clear_picture();
            if let Some(c) = session.core() {
                let rate = c.av.timing.sample_rate;
                if audio.as_ref().map(|a| a.rate) != Some(rate) {
                    audio = Audio::open(rate);
                } else if let Some(a) = &audio {
                    a.clear();
                }
            }
        }

        let now = now_secs();
        session.tick((now - last_tick) as f32);
        last_tick = now;
        let phase = session.phase();
        if phase != last_phase {
            debug!("phase {last_phase:?} -> {phase:?}");
            // the TV follows the console: standby after a long idle, back on when it wakes
            if phase == Phase::Standby {
                crate::hw::cec::standby();
            } else if last_phase == Phase::Standby && phase != Phase::Idle {
                crate::hw::cec::wake();
            }
            // pausing and unpausing shouldn't flash black
            let quiet = matches!((last_phase, phase), (Phase::Playing, Phase::Paused) | (Phase::Paused, Phase::Playing));
            if !quiet {
                fade_since = now;
            }
            last_phase = phase;
            phase_since = now;
            next_frame = now;
        }

        // the game shelf: only with a token in and no disc on
        let shelf_t = (now - t0) as f32;
        if phase == Phase::Ready {
            pads.read(&mut input);
            let bits = input.iter().fold(read_keyboard(), |b, s| b | s.buttons);
            let (mut navs, pressed) = nav_in.step(bits, now);
            navs.append(&mut nav_keys);
            if !games_shelf.open {
                if pressed || std::mem::take(&mut open_shelf) {
                    let discs: Vec<(String, Rgba)> = session.console.discs.iter().map(|d| (d.game.clone(), colour(&d.colour))).collect();
                    games_shelf.show(&session.game_files(), session.data_dir(), &discs, shelf_t);
                }
            } else {
                for n in navs {
                    if let Some(file) = games_shelf.input(n, shelf_t) {
                        let r = session.toggle_request(&file);
                        games_shelf.asked(r, shelf_t);
                    }
                }
                games_shelf.idle_check(shelf_t);
            }
        } else {
            nav_keys.clear();
            open_shelf = false;
            if games_shelf.open {
                games_shelf.close();
            }
        }

        if phase == Phase::Playing {
            let Some(core) = session.core_to_run() else { continue };
            if core.wants_shutdown() {
                break;
            }
            let fps = if core.av.timing.fps > 0.0 { core.av.timing.fps } else { 60.0 };
            let due = match &audio {
                Some(a) => a.queued_secs() < AUDIO_TARGET_SECS,
                None => now >= next_frame,
            };
            if !due {
                unsafe { SDL_DelayNS(1_000_000) };
                continue;
            }
            next_frame += 1.0 / fps;
            pads.read(&mut input);
            input[0].buttons |= read_keyboard();
            core.run_frame(&input);
            core.take_audio(&mut samples);
            if let Some(a) = &audio {
                a.push(&samples);
            }
            if core.take_frame(&mut frame) {
                video.upload(&frame);
            }
            stat_frames += 1;
            if now - stat_since >= 5.0 {
                let queued = audio.as_ref().map_or(0.0, |a| a.queued_secs() * 1000.0);
                debug!("{:.2} fps (core wants {fps:.2}), audio queue {queued:.0} ms", stat_frames as f64 / (now - stat_since));
                (stat_frames, stat_since) = (0, now);
            }
        } else {
            (stat_frames, stat_since) = (0, now);
        }

        // draw
        if now - hour_checked > 10.0 {
            hour = local_hour();
            hour_checked = now;
        }
        if now - weather_at >= 1.0 {
            weather_at = now;
            let w = home.current();
            if w.as_ref().map(|w| (w.sky, w.is_day)) != weather_now.as_ref().map(|w| (w.sky, w.is_day)) {
                if let Some(w) = &w {
                    info!("window weather: {} {} in {}{}", w.sky.label(), w.temp_text(), w.place, if w.is_day { "" } else { " (night)" });
                }
            }
            weather_now = w;
            clock_24h = home.clock_24h();
        }
        let clock_text = local_clock(clock_24h);
        let player = session.player();
        let ctx = screens::Ctx {
            t: (now - t0) as f32,
            phase_secs: (now - phase_since) as f32,
            player,
            disc_colour: session.disc().map(|d| colour(&d.colour)),
            time_fraction: session.time_fraction(),
            remaining_secs: session.remaining_secs(),
            starting_progress: session.starting_progress(),
            hour,
            shelf: &shelf,
            weather: weather_now.as_ref(),
            clock: &clock_text,
        };
        let aspect = session.core().map_or(4.0 / 3.0, |c| c.av.geometry.aspect_ratio);
        match phase {
            Phase::Playing => {
                video.draw_game(aspect, 0.0);
                let mut p = Painter::new(video.renderer);
                screens::last_minute_badge(&mut p, &ctx);
            }
            Phase::Paused => {
                video.draw_game(aspect, 0.55);
                let mut p = Painter::new(video.renderer);
                screens::paused_overlay(&mut p, &ctx);
            }
            Phase::Ready if games_shelf.open => {
                let mut p = Painter::new(video.renderer);
                games_shelf.draw(&mut p, shelf_t, player, &|f| session.requested(f));
            }
            _ => {
                let mut p = Painter::new(video.renderer);
                screens::draw(&mut p, phase, &ctx);
                if phase == Phase::Ready {
                    crate::shelf::ready_hint(&mut p, ctx.phase_secs, ctx.t);
                }
            }
        }
        let mut p = Painter::new(video.renderer);
        let fade = 1.0 - ((now - fade_since) as f32 / FADE_SECS).min(1.0);
        if fade > 0.0 {
            p.fill(Rgba(0.0, 0.0, 0.0, fade));
        }
        let led_frame = leds::frame(&leds::LedInput {
            phase,
            player_colour: player.map(|p| colour(&p.colour)),
            disc_colour: ctx.disc_colour,
            time_fraction: ctx.time_fraction,
            remaining_secs: ctx.remaining_secs,
            phase_secs: ctx.phase_secs,
            t: ctx.t,
        });
        hardware.set_leds(&led_frame);
        if show_leds {
            screens::led_preview(&mut p, &led_frame);
        }
        video.present();

        if phase != Phase::Playing {
            // screens don't need more than ~60 fps
            let spent = now_secs() - now;
            let wait = (1.0 / 60.0 - spent).max(0.0);
            unsafe { SDL_DelayNS((wait * 1e9) as u64) };
        }
    }

    // Esc, window closed, or SIGTERM/SIGINT (SDL turns those into SDL_EVENT_QUIT):
    // save first, then the LEDs go dark, so dark LEDs mean it's safe to unplug
    session.shutdown();
    drop(hardware);
    info!("saved; goodbye");
    Ok(())
}

/// Dev aid: draw every screen at a few moments and save them as BMPs in `out`, using the
/// first player and disc from console.toml. Lets the design be reviewed without playing.
pub fn render_screens(console: &ConsoleConfig, out: &std::path::Path) -> Result<()> {
    /// A colourful, made-up 4:3 platformer frame (letterboxed like a real core's picture),
    /// so the overlays are judged over something game-like.
    fn stand_in_game(p: &mut Painter, t: f32) {
        p.fill(Rgba(0.0, 0.0, 0.0, 1.0));
        let gh = p.h;
        let gw = gh * 4.0 / 3.0;
        let gx = (p.w - gw) / 2.0;
        let px = gw / 256.0; // one "pixel" of a 256 x 192 picture
        let r = |p: &mut Painter, x: f32, y: f32, w: f32, h: f32, c: u32| p.rect(gx + x * px, y * px, w * px, h * px, Rgba::hex(c));
        p.vgrad(gx, 0.0, gw, gh * 0.7, Rgba::hex(0x4C7FE0), Rgba::hex(0x9CC4FF));
        // clouds and far hills
        for (cx, cy) in [(40.0, 30.0), (150.0, 22.0), (210.0, 46.0)] {
            for (dx, dy, w) in [(0.0, 4.0, 28.0), (6.0, 0.0, 16.0)] {
                r(p, cx + dx, cy + dy, w, 8.0, 0xF4F8FF);
            }
        }
        for (hx, hw, hh, c) in [(-10.0, 90.0, 40.0, 0x3E9A62), (70.0, 120.0, 56.0, 0x2F8552), (180.0, 100.0, 44.0, 0x3E9A62)] {
            let steps = 12;
            for i in 0..steps {
                let f = (i as f32 + 0.5) / steps as f32;
                let y = hh * (1.0 - (2.0 * f - 1.0).powi(2)).sqrt();
                r(p, hx + hw * i as f32 / steps as f32, 152.0 - y, hw / steps as f32 + 0.5, y, c);
            }
        }
        // ground: grass on top of earth blocks
        for i in 0..16 {
            let x = i as f32 * 16.0;
            r(p, x, 152.0, 16.0, 40.0, 0xB86B2A);
            r(p, x, 152.0, 16.0, 5.0, 0x5BC43B);
            r(p, x + 1.0, 160.0, 14.0, 1.0, 0x8E4F1C);
            r(p, x + 8.0, 161.0, 1.0, 14.0, 0x8E4F1C);
            r(p, x + 1.0, 176.0, 14.0, 1.0, 0x8E4F1C);
        }
        // a floating platform with gems
        for i in 0..5 {
            r(p, 96.0 + i as f32 * 12.0, 100.0, 12.0, 8.0, 0xE5A23A);
            r(p, 97.0 + i as f32 * 12.0, 101.0, 10.0, 2.0, 0xFFD27A);
        }
        for i in 0..3 {
            let bob = ((t * 3.0 + i as f32).sin() * 2.0).round();
            r(p, 108.0 + i as f32 * 14.0, 86.0 + bob, 6.0, 6.0, 0x3FD0E8);
            r(p, 109.0 + i as f32 * 14.0, 87.0 + bob, 2.0, 2.0, 0xE8FBFF);
        }
        // the hero: a small round robot
        r(p, 46.0, 132.0, 14.0, 14.0, 0xE04848);
        r(p, 49.0, 135.0, 8.0, 5.0, 0xF4F4F4);
        r(p, 53.0, 136.0, 3.0, 3.0, 0x202020);
        r(p, 47.0, 146.0, 4.0, 6.0, 0x3050C8);
        r(p, 55.0, 146.0, 4.0, 6.0, 0x3050C8);
        // a friendly blob enemy and a little tree
        r(p, 178.0, 140.0, 14.0, 12.0, 0x8E5BD6);
        r(p, 181.0, 143.0, 3.0, 3.0, 0xFFFFFF);
        r(p, 187.0, 143.0, 3.0, 3.0, 0xFFFFFF);
        r(p, 226.0, 126.0, 4.0, 26.0, 0x7A4A20);
        r(p, 216.0, 108.0, 24.0, 20.0, 0x2E9E4E);
        // score bar
        r(p, 8.0, 8.0, 60.0, 10.0, 0x00000055);
        for i in 0..5 {
            r(p, 12.0 + i as f32 * 8.0, 10.0, 6.0, 6.0, 0xFFD27A);
        }
    }

    if !unsafe { SDL_Init(SDL_INIT_VIDEO) } {
        bail!("SDL_Init: {}", sdl_error());
    }
    std::fs::create_dir_all(out)?;
    let video = Video::new("Domino screens")?;
    let player = console.players.first();
    let disc_colour = console.discs.first().map(|d| colour(&d.colour));
    let shelf: Vec<Rgba> = console.discs.iter().map(|d| colour(&d.colour)).collect();
    let shots: &[(&str, Phase, f32, f32, f32, f64, f32)] = &[
        // name, phase, t, time fraction, starting progress, remaining secs, hour
        ("1-idle-day", Phase::Idle, 1.0, 0.0, 0.0, 0.0, 11.0),
        ("1-idle-evening", Phase::Idle, 2.2, 0.0, 0.0, 0.0, 18.7),
        ("2-need-token", Phase::NeedToken, 1.2, 0.0, 0.0, 0.0, 11.0),
        ("3-ready-day", Phase::Ready, 1.0, 0.7, 0.0, 1260.0, 11.0),
        ("3-ready-night", Phase::Ready, 3.0, 0.4, 0.0, 720.0, 21.5),
        ("4-unknown-disc", Phase::UnknownDisc, 3.0, 0.7, 0.0, 1260.0, 15.0),
        ("5-starting-a", Phase::Starting, 3.0, 0.7, 0.4, 1260.0, 11.0),
        ("5-starting-b", Phase::Starting, 3.0, 0.7, 0.75, 1260.0, 11.0),
        ("6-paused", Phase::Paused, 1.0, 0.35, 0.0, 630.0, 11.0),
        ("6-paused-25min", Phase::Paused, 2.0, 0.83, 0.0, 1500.0, 11.0),
        ("6-paused-3min", Phase::Paused, 3.0, 0.10, 0.0, 180.0, 11.0),
        ("6-paused-entering", Phase::Paused, 0.12, 0.35, 0.0, 630.0, 11.0),
        ("7-last-minute", Phase::Playing, 1.0, 0.03, 0.0, 40.0, 11.0),
        ("7-last-minute-55s", Phase::Playing, 1.0, 0.03, 0.0, 55.0, 11.0),
        ("7-last-minute-45s", Phase::Playing, 1.0, 0.025, 0.0, 45.0, 11.0),
        ("7-last-minute-8s", Phase::Playing, 1.0, 0.005, 0.0, 8.0, 11.0),
        ("8-time-up", Phase::TimeUp, 3.0, 0.0, 0.0, 0.0, 16.0),
    ];
    // the time as the home screen shows it, from a decimal hour
    fn clock_of(hour: f32) -> String {
        let (h, m) = (hour.floor() as i32, ((hour.fract() * 60.0).round() as i32).min(59));
        let h12 = if h % 12 == 0 { 12 } else { h % 12 };
        format!("{h12}:{m:02} {}", if h < 12 { "AM" } else { "PM" })
    }
    use crate::weather::{Sky, WeatherNow};
    let wx = |sky: Sky, temp: f32, is_day: bool, wind: f32, intensity: f32| WeatherNow {
        sky,
        temp,
        unit: 'C',
        is_day,
        wind_kmh: wind,
        intensity,
        place: "Toronto, Ontario, Canada".into(),
    };
    // name, phase, t, time fraction, remaining secs, hour, weather, clock override
    let weather_shots: Vec<(&str, Phase, f32, f32, f64, f32, Option<WeatherNow>, Option<&str>)> = vec![
        ("w-clear-day", Phase::Ready, 2.5, 0.7, 1260.0, 10.25, Some(wx(Sky::Clear, 22.0, true, 8.0, 0.0)), None),
        ("w-clear-night", Phase::Idle, 2.0, 0.0, 0.0, 22.0, Some(wx(Sky::Clear, 14.0, false, 5.0, 0.0)), None),
        ("w-partly-day", Phase::Ready, 3.0, 0.6, 1080.0, 9.683, Some(wx(Sky::PartlyCloudy, 18.0, true, 12.0, 0.0)), Some("9:41 AM")),
        ("w-cloudy-day", Phase::Idle, 4.0, 0.0, 0.0, 15.0, Some(wx(Sky::Cloudy, 9.0, true, 15.0, 0.0)), None),
        ("w-fog-morning", Phase::NeedToken, 3.0, 0.0, 0.0, 8.0, Some(wx(Sky::Fog, 6.0, true, 3.0, 0.0)), None),
        ("w-drizzle-day", Phase::Ready, 3.0, 0.5, 900.0, 12.0, Some(wx(Sky::Drizzle, 11.0, true, 10.0, 0.3)), None),
        ("w-rain-day", Phase::Ready, 3.0, 0.5, 900.0, 14.0, Some(wx(Sky::Rain, 12.0, true, 20.0, 0.6)), None),
        ("w-heavy-rain-wind", Phase::Ready, 3.0, 0.4, 720.0, 18.25, Some(wx(Sky::HeavyRain, 13.0, true, 45.0, 1.0)), Some("6:15 PM")),
        ("w-snow-day", Phase::Ready, 3.0, 0.8, 1440.0, 11.0, Some(wx(Sky::Snow, -3.0, true, 10.0, 0.3)), None),
        ("w-heavy-snow", Phase::Idle, 3.0, 0.0, 0.0, 9.5, Some(wx(Sky::HeavySnow, -6.0, true, 25.0, 0.9)), None),
        ("w-snow-night", Phase::Ready, 3.0, 0.4, 720.0, 21.0, Some(wx(Sky::Snow, -2.0, false, 8.0, 0.5)), None),
        ("w-thunder-night", Phase::Ready, 0.8, 0.4, 720.0, 21.5, Some(wx(Sky::Thunder, 18.0, false, 30.0, 0.9)), None),
        ("w-thunder-day", Phase::UnknownDisc, 0.8, 0.7, 1260.0, 15.5, Some(wx(Sky::Thunder, 21.0, true, 25.0, 0.8)), None),
        ("w-timeup-rain", Phase::TimeUp, 3.0, 0.0, 0.0, 20.0, Some(wx(Sky::Rain, 10.0, false, 15.0, 0.6)), None),
        ("w-none-clock", Phase::Ready, 3.0, 0.7, 1260.0, 9.683, None, Some("9:41 AM")),
    ];
    let mut all: Vec<(String, Phase, f32, f32, f32, f64, f32, Option<WeatherNow>, String)> = shots
        .iter()
        .map(|&(n, ph, t, f, pr, r, h)| (n.to_string(), ph, t, f, pr, r, h, None, clock_of(h)))
        .collect();
    for (n, ph, t, f, r, h, w, clock) in weather_shots {
        all.push((n.to_string(), ph, t, f, 0.0, r, h, w, clock.map_or_else(|| clock_of(h), str::to_string)));
    }
    let count = all.len();
    for (name, phase, t, frac, prog, remaining, hour, weather, clock) in all {
        let name = name.as_str();
        let ctx = screens::Ctx {
            t,
            phase_secs: t,
            player,
            disc_colour,
            time_fraction: frac,
            remaining_secs: remaining,
            starting_progress: prog,
            hour,
            shelf: &shelf,
            weather: weather.as_ref(),
            clock: &clock,
        };
        let started = std::time::Instant::now();
        let mut p = Painter::new(video.renderer);
        match phase {
            Phase::Paused | Phase::Playing => {
                stand_in_game(&mut p, t);
                if phase == Phase::Paused {
                    p.fill(Rgba(0.0, 0.0, 0.0, 0.55));
                    screens::paused_overlay(&mut p, &ctx);
                } else {
                    screens::last_minute_badge(&mut p, &ctx);
                }
            }
            _ => screens::draw(&mut p, phase, &ctx),
        }
        let leds = leds::frame(&leds::LedInput {
            phase,
            player_colour: player.map(|p| colour(&p.colour)),
            disc_colour,
            time_fraction: frac,
            remaining_secs: remaining,
            phase_secs: t,
            t,
        });
        screens::led_preview(&mut p, &leds);
        let path = CString::new(out.join(format!("{name}.bmp")).to_string_lossy().as_bytes())?;
        unsafe { SDL_FlushRenderer(video.renderer) };
        info!("{name}: drawn in {:.1} ms", started.elapsed().as_secs_f64() * 1000.0);
        unsafe {
            let surf = SDL_RenderReadPixels(video.renderer, std::ptr::null());
            if surf.is_null() || !SDL_SaveBMP(surf, path.as_ptr()) {
                bail!("screenshot: {}", sdl_error());
            }
            SDL_DestroySurface(surf);
        }
    }

    // the game shelf, with the covers and details in the data folder
    let save = |name: &str| -> Result<()> {
        let path = CString::new(out.join(format!("{name}.bmp")).to_string_lossy().as_bytes())?;
        unsafe {
            SDL_FlushRenderer(video.renderer);
            let surf = SDL_RenderReadPixels(video.renderer, std::ptr::null());
            if surf.is_null() || !SDL_SaveBMP(surf, path.as_ptr()) {
                bail!("screenshot: {}", sdl_error());
            }
            SDL_DestroySurface(surf);
        }
        Ok(())
    };
    let data_dir = std::env::var_os("DISCD_DATA").map(std::path::PathBuf::from).unwrap_or_else(|| "data".into());
    let mut games: Vec<String> = std::fs::read_dir(data_dir.join("games"))
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| !n.starts_with('.') && crate::core_for(std::path::Path::new("."), std::path::Path::new(n)).is_ok())
                .collect()
        })
        .unwrap_or_default();
    games.sort();
    let discs: Vec<(String, Rgba)> = console.discs.iter().map(|d| (d.game.clone(), colour(&d.colour))).collect();
    let mut sh = Shelf::new();
    sh.show(&games, &data_dir, &discs, 0.0);
    sh.wait_for_covers(video.renderer);
    let mut asked: Vec<String> = Vec::new();
    let shot = |sh: &mut Shelf, name: &str, t: f32, asked: &[String]| -> Result<()> {
        let mut p = Painter::new(video.renderer);
        sh.draw(&mut p, t, player, &|f| asked.iter().any(|a| a == f));
        save(name)
    };
    shot(&mut sh, "9-shelf-a", 2.0, &asked)?;
    for _ in 0..3 {
        sh.input(Nav::Right, 2.0);
    }
    shot(&mut sh, "9-shelf-b-gliding", 2.05, &asked)?;
    if let Some(f) = sh.input(Nav::Ask, 3.0) {
        asked.push(f);
        sh.asked(Ok(true), 3.0);
    }
    shot(&mut sh, "9-shelf-c-asked", 3.6, &asked)?;
    sh.input(Nav::Down, 7.0);
    sh.input(Nav::Right, 7.0);
    shot(&mut sh, "9-shelf-d-next-shelf", 9.0, &asked)?;
    for _ in 0..6 {
        sh.input(Nav::Down, 10.0);
    }
    shot(&mut sh, "9-shelf-e-later-shelf", 12.0, &asked)?;
    {
        let ctx = screens::Ctx {
            t: 4.5,
            phase_secs: 4.5,
            player,
            disc_colour: None,
            time_fraction: 0.7,
            remaining_secs: 1260.0,
            starting_progress: 0.0,
            hour: 11.0,
            shelf: &shelf,
            weather: None,
            clock: "11:00 AM",
        };
        let mut p = Painter::new(video.renderer);
        screens::draw(&mut p, Phase::Ready, &ctx);
        crate::shelf::ready_hint(&mut p, ctx.phase_secs, ctx.t);
        save("3-ready-shelf-hint")?;
    }
    drop(sh);
    drop(video);
    unsafe { SDL_Quit() };
    info!("wrote {count} screens and the game shelf to {}", out.display());
    Ok(())
}
