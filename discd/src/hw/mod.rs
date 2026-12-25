//! The console's own hardware on the Raspberry Pi: two PN532 NFC readers (disc well and
//! token slot), the 36-LED WS2812 strip, and HDMI-CEC. The pause button is a Pi
//! `gpio-key` overlay (it arrives as SDL_SCANCODE_PAUSE) and the power button is the
//! Pi 5's J2 header, so neither needs code here.
//!
//! Everything degrades gracefully: on Windows, or with `[hardware] enabled = false`,
//! `Hardware` is a no-op and the keyboard stands in for the readers. A missing or
//! failing reader is retried with backoff and reported, never fatal.
//!
//! data/discd.toml:
//!   [hardware]
//!   enabled = true                 # default: true on Linux, false elsewhere
//!   disc_i2c = "/dev/i2c-1"
//!   token_i2c = "/dev/i2c-2"       # Pi 5: GPIO4/5 are I2C2 (dtoverlay=i2c2-pi5,pins_4_5)
//!   leds_spi = "/dev/spidev0.0"
//!   led_brightness = 0.3           # cap: 36 LEDs at full white draw > 2 A
//!   cec = true
//!   cec_device = "/dev/cec0"

pub mod cec;
#[cfg(target_os = "linux")]
mod linux;
pub mod pn532;
pub mod readers;
pub mod ws2812;

use crate::gfx::Rgba;
use crate::leds::ALL_LEDS;
use log::{info, warn};
use serde::Deserialize;
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, channel};

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct HwConfig {
    pub enabled: bool,
    pub disc_i2c: String,
    pub token_i2c: String,
    pub leds_spi: String,
    pub led_brightness: f32,
    pub cec: bool,
    pub cec_device: String,
}

impl Default for HwConfig {
    fn default() -> Self {
        HwConfig {
            enabled: cfg!(target_os = "linux"),
            disc_i2c: "/dev/i2c-1".into(),
            token_i2c: "/dev/i2c-2".into(),
            leds_spi: "/dev/spidev0.0".into(),
            led_brightness: 0.3,
            cec: true,
            cec_device: "/dev/cec0".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))] // only the Pi's readers send these
pub enum HwEvent {
    /// a token's tag UID, "04:A1:2B:..."
    TokenIn(String),
    TokenOut,
    DiscOn(String),
    DiscOff,
    /// a reader is missing or failing (reported at most every 30 s per reader)
    ReaderError(String),
}

pub struct Hardware {
    pub events: Receiver<HwEvent>,
    leds: Option<SyncSender<[Rgba; ALL_LEDS]>>,
    led_thread: Option<std::thread::JoinHandle<()>>,
    last_leds: Option<[Rgba; ALL_LEDS]>,
    active: bool,
}

type LedLink = (SyncSender<[Rgba; ALL_LEDS]>, std::thread::JoinHandle<()>);

impl Hardware {
    /// Start the reader and LED threads (or nothing, when hardware is off or absent).
    pub fn start(cfg: &HwConfig) -> Hardware {
        let (tx, events) = channel();
        cec::init(cfg.enabled && cfg.cec, &cfg.cec_device);
        if !cfg.enabled {
            drop(tx);
            return Hardware { events, leds: None, led_thread: None, last_leds: None, active: false };
        }
        let link = start_threads(cfg, tx);
        info!("hardware: readers on {} (disc) and {} (token), LEDs on {}", cfg.disc_i2c, cfg.token_i2c, cfg.leds_spi);
        let (leds, led_thread) = match link {
            Some((tx, h)) => (Some(tx), Some(h)),
            None => (None, None),
        };
        let active = leds.is_some();
        Hardware { events, leds, led_thread, last_leds: None, active }
    }

    /// Whether real console hardware (readers + LEDs) is running.
    pub fn active(&self) -> bool {
        self.active
    }

    /// Show this frame on the LED strip (only sent when it changes; never blocks).
    pub fn set_leds(&mut self, frame: &[Rgba; ALL_LEDS]) {
        let Some(tx) = &self.leds else { return };
        if self.last_leds.as_ref() == Some(frame) {
            return;
        }
        match tx.try_send(*frame) {
            Ok(()) => self.last_leds = Some(*frame),
            Err(TrySendError::Full(_)) => {} // the LED thread is busy; the next frame will do
            Err(TrySendError::Disconnected(_)) => self.leds = None,
        }
    }
}

impl Drop for Hardware {
    /// LEDs off when discd exits (Esc, window closed, or SIGTERM/SIGINT, which SDL turns
    /// into a quit event): the app saves first, then drops this. "LEDs dark" therefore
    /// means everything is saved and it's safe to unplug. Waits until the black frame
    /// has actually gone out over SPI.
    fn drop(&mut self) {
        if let Some(tx) = self.leds.take() {
            let _ = tx.send([Rgba(0.0, 0.0, 0.0, 1.0); ALL_LEDS]);
            drop(tx); // the LED thread writes the black frame, then its loop ends
        }
        if let Some(h) = self.led_thread.take() {
            let _ = h.join();
        }
    }
}

#[cfg(target_os = "linux")]
fn start_threads(cfg: &HwConfig, tx: std::sync::mpsc::Sender<HwEvent>) -> Option<LedLink> {
    let (disc, token) = (linux::I2cReader::new(&cfg.disc_i2c), linux::I2cReader::new(&cfg.token_i2c));
    if let Err(e) = std::thread::Builder::new().name("nfc".into()).spawn(move || readers::run(disc, token, tx)) {
        warn!("could not start the reader thread: {e}");
    }

    let (ltx, lrx) = std::sync::mpsc::sync_channel::<[Rgba; ALL_LEDS]>(1);
    let path = cfg.leds_spi.clone();
    let brightness = cfg.led_brightness;
    let spawned = std::thread::Builder::new().name("leds".into()).spawn(move || {
        let mut spi: Option<linux::Spi> = None;
        let mut warned = false;
        for frame in lrx {
            if spi.is_none() {
                match linux::Spi::open(&path, ws2812::SPI_HZ) {
                    Ok(s) => spi = Some(s),
                    Err(e) => {
                        if !warned {
                            warn!("LEDs: {path}: {e} (enable SPI: dtparam=spi=on)");
                            warned = true;
                        }
                        continue;
                    }
                }
            }
            let bytes = ws2812::frame_bytes(&frame, brightness);
            if let Some(s) = spi.as_mut() {
                if let Err(e) = s.write(&bytes) {
                    warn!("LEDs: {e}");
                    spi = None;
                }
            }
        }
    });
    match spawned {
        Ok(h) => Some((ltx, h)),
        Err(e) => {
            warn!("could not start the LED thread: {e}");
            None
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn start_threads(_cfg: &HwConfig, tx: std::sync::mpsc::Sender<HwEvent>) -> Option<LedLink> {
    warn!("[hardware] enabled, but NFC/LED hardware is only supported on Linux; using the keyboard");
    drop(tx);
    None
}
