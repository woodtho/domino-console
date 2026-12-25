//! WS2812B LEDs driven from SPI MOSI (GPIO 10), through the 74AHCT125 level shifter.
//!
//! At 2.4 MHz one SPI bit lasts ~417 ns, so each LED bit becomes three SPI bits:
//! 1 -> 110 (833 ns high), 0 -> 100 (417 ns high). Colours go out in GRB order, with a
//! gamma curve and a brightness cap (36 LEDs at full white would draw over 2 A from the
//! Pi's 5 V pins). A run of zero bytes afterwards latches the frame.

#![cfg_attr(not(target_os = "linux"), allow(dead_code))] // driven only on the Pi

use crate::gfx::Rgba;

pub const SPI_HZ: u32 = 2_400_000;
/// Zero bytes after the data: 100 bytes = 333 us of low, above the 280 us reset of newer
/// WS2812B parts.
pub const LATCH_BYTES: usize = 100;
/// Zero bytes before the data, so the line is settled low.
pub const LEAD_BYTES: usize = 4;
const GAMMA: f32 = 2.0;

/// One LED's colour as GRB bytes, after gamma and the brightness cap (0..1).
pub fn to_grb(c: Rgba, brightness: f32) -> [u8; 3] {
    let k = brightness.clamp(0.0, 1.0) * c.3.clamp(0.0, 1.0);
    let ch = |v: f32| (v.clamp(0.0, 1.0).powf(GAMMA) * k * 255.0).round() as u8;
    [ch(c.1), ch(c.0), ch(c.2)]
}

/// Three SPI bytes for one colour byte.
pub fn encode_byte(b: u8) -> [u8; 3] {
    let mut bits: u32 = 0;
    for i in (0..8).rev() {
        bits <<= 3;
        bits |= if b >> i & 1 == 1 { 0b110 } else { 0b100 };
    }
    [(bits >> 16) as u8, (bits >> 8) as u8, bits as u8]
}

/// The whole SPI transfer for a strip of GRB pixels.
pub fn encode(pixels: &[[u8; 3]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(LEAD_BYTES + pixels.len() * 9 + LATCH_BYTES);
    out.resize(LEAD_BYTES, 0);
    for px in pixels {
        for &b in px {
            out.extend_from_slice(&encode_byte(b));
        }
    }
    out.resize(out.len() + LATCH_BYTES, 0);
    out
}

/// Colours -> SPI bytes in one step.
pub fn frame_bytes(leds: &[Rgba], brightness: f32) -> Vec<u8> {
    let px: Vec<[u8; 3]> = leds.iter().map(|c| to_grb(*c, brightness)).collect();
    encode(&px)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bit_patterns() {
        assert_eq!(encode_byte(0xFF), [0xDB, 0x6D, 0xB6]); // 110 x 8
        assert_eq!(encode_byte(0x00), [0x92, 0x49, 0x24]); // 100 x 8
        // 0x80 = 1 then seven 0s: 110 100 100 100 100 100 100 100
        assert_eq!(encode_byte(0x80), [0b1101_0010, 0b0100_1001, 0b0010_0100]);
    }

    #[test]
    fn grb_order_and_brightness() {
        let red = Rgba(1.0, 0.0, 0.0, 1.0);
        assert_eq!(to_grb(red, 1.0), [0, 255, 0]);
        let green = Rgba(0.0, 1.0, 0.0, 1.0);
        assert_eq!(to_grb(green, 1.0), [255, 0, 0]);
        // brightness cap scales linearly after gamma
        assert_eq!(to_grb(Rgba(1.0, 1.0, 1.0, 1.0), 0.3), [77, 77, 77]);
        // gamma: half input is a quarter output
        assert_eq!(to_grb(Rgba(0.5, 0.5, 0.5, 1.0), 1.0), [64, 64, 64]);
        // out-of-range input is clamped
        assert_eq!(to_grb(Rgba(2.0, -1.0, 0.0, 1.0), 1.0), [0, 255, 0]);
    }

    #[test]
    fn frame_layout_and_latch() {
        let leds = [Rgba(0.0, 0.0, 0.0, 1.0); 36];
        let b = frame_bytes(&leds, 0.3);
        assert_eq!(b.len(), LEAD_BYTES + 36 * 9 + LATCH_BYTES);
        assert!(b[..LEAD_BYTES].iter().all(|&x| x == 0));
        assert!(b[b.len() - LATCH_BYTES..].iter().all(|&x| x == 0));
        // all-off LEDs are still "0" bits, never a stray latch inside the data
        assert_eq!(&b[LEAD_BYTES..LEAD_BYTES + 3], &[0x92, 0x49, 0x24]);
        // latch is long enough: > 280 us at 2.4 MHz
        assert!(LATCH_BYTES as f64 * 8.0 / SPI_HZ as f64 > 280e-6);
    }
}
