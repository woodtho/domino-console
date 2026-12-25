//! PN532 NFC reader over I2C.
//!
//! The framing (build, ACK, parse) is pure and unit-tested; `Pn532` drives a real reader
//! through any `Bus` (Linux /dev/i2c-N in `linux.rs`). Only the tag's UID is used.
//!
//! Host -> PN532:  00 00 FF LEN LCS D4 CMD data.. DCS 00
//! PN532 -> host:  [status] 00 00 FF LEN LCS D5 CMD+1 data.. DCS 00   (status bit 0 = ready)
//! ACK:            [status] 00 00 FF 00 FF 00

#![cfg_attr(not(target_os = "linux"), allow(dead_code))] // driven only on the Pi

use std::fmt;
use std::thread::sleep;
use std::time::{Duration, Instant};

pub const I2C_ADDR: u16 = 0x24;

pub const CMD_GET_FIRMWARE_VERSION: u8 = 0x02;
pub const CMD_SAM_CONFIGURATION: u8 = 0x14;
pub const CMD_RF_CONFIGURATION: u8 = 0x32;
pub const CMD_IN_LIST_PASSIVE_TARGET: u8 = 0x4A;
pub const CMD_IN_RELEASE: u8 = 0x52;

const HOST_TO_PN532: u8 = 0xD4;
const PN532_TO_HOST: u8 = 0xD5;
pub const ACK: [u8; 6] = [0x00, 0x00, 0xFF, 0x00, 0xFF, 0x00];

#[derive(Debug, PartialEq, Eq)]
pub enum FrameError {
    NoStart,
    Short,
    LengthChecksum,
    DataChecksum,
    /// the PN532 answered with its "application error" frame
    ErrorFrame,
    WrongDirection(u8),
    WrongCommand { expected: u8, got: u8 },
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

/// A command frame for the PN532.
pub fn build_frame(cmd: u8, params: &[u8]) -> Vec<u8> {
    let len = (params.len() + 2) as u8; // TFI + CMD + params
    let mut f = Vec::with_capacity(params.len() + 9);
    f.extend_from_slice(&[0x00, 0x00, 0xFF, len, len.wrapping_neg(), HOST_TO_PN532, cmd]);
    f.extend_from_slice(params);
    let sum = params.iter().fold(HOST_TO_PN532.wrapping_add(cmd), |a, b| a.wrapping_add(*b));
    f.push(sum.wrapping_neg());
    f.push(0x00);
    f
}

/// Whether `buf` (as read over I2C, after the status byte) starts with an ACK frame.
pub fn is_ack(buf: &[u8]) -> bool {
    buf.len() >= ACK.len() && buf[..ACK.len()] == ACK
}

/// Parse a response frame (as read over I2C, after the status byte) to `cmd`.
/// Returns the data after the response code.
pub fn parse_response(buf: &[u8], cmd: u8) -> Result<Vec<u8>, FrameError> {
    // skip the preamble: find 00 FF
    let start = buf.windows(2).position(|w| w == [0x00, 0xFF]).ok_or(FrameError::NoStart)? + 2;
    let b = &buf[start..];
    if b.len() < 2 {
        return Err(FrameError::Short);
    }
    let (len, lcs) = (b[0], b[1]);
    if len == 0x01 && lcs == 0xFF {
        return Err(FrameError::ErrorFrame);
    }
    if len.wrapping_add(lcs) != 0 {
        return Err(FrameError::LengthChecksum);
    }
    let len = len as usize;
    if len < 2 || b.len() < 2 + len + 1 {
        return Err(FrameError::Short);
    }
    let body = &b[2..2 + len];
    let dcs = b[2 + len];
    if body.iter().fold(dcs, |a, x| a.wrapping_add(*x)) != 0 {
        return Err(FrameError::DataChecksum);
    }
    if body[0] != PN532_TO_HOST {
        return Err(FrameError::WrongDirection(body[0]));
    }
    if body[1] != cmd.wrapping_add(1) {
        return Err(FrameError::WrongCommand { expected: cmd.wrapping_add(1), got: body[1] });
    }
    Ok(body[2..].to_vec())
}

/// The first target's UID from an InListPassiveTarget (106 kbps type A) response's data,
/// or None if no tag was found.
/// Data: NbTg, Tg, SENS_RES(2), SEL_RES, NFCIDLength, NFCID...
pub fn parse_uid(data: &[u8]) -> Option<Vec<u8>> {
    let n = *data.first()?;
    if n == 0 || data.len() < 6 {
        return None;
    }
    let len = data[5] as usize;
    if len == 0 || data.len() < 6 + len {
        return None;
    }
    Some(data[6..6 + len].to_vec())
}

/// "04:A1:2B:..." (upper-case hex, colon separated): the form used in console.toml.
pub fn uid_string(uid: &[u8]) -> String {
    uid.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":")
}

/// A byte bus to one PN532 (I2C on the Pi).
pub trait Bus {
    fn write(&mut self, data: &[u8]) -> std::io::Result<()>;
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<()>;
}

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    Timeout(&'static str),
    Frame(FrameError),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "I/O: {e}"),
            Error::Timeout(what) => write!(f, "timed out waiting for {what}"),
            Error::Frame(e) => write!(f, "bad frame: {e}"),
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

pub struct Pn532<B: Bus> {
    bus: B,
}

impl<B: Bus> Pn532<B> {
    pub fn new(bus: B) -> Self {
        Pn532 { bus }
    }

    /// Read until the status byte says ready; returns the bytes after the status byte.
    fn read_ready(&mut self, n: usize, timeout: Duration, what: &'static str) -> Result<Vec<u8>, Error> {
        let deadline = Instant::now() + timeout;
        let mut buf = vec![0u8; n + 1];
        loop {
            match self.bus.read(&mut buf) {
                Ok(()) if buf[0] & 0x01 == 0x01 => return Ok(buf[1..].to_vec()),
                Ok(()) => {}
                // a sleeping PN532 may NACK its address until it wakes
                Err(e) if Instant::now() < deadline && e.raw_os_error().is_some() => {}
                Err(e) => return Err(e.into()),
            }
            if Instant::now() >= deadline {
                return Err(Error::Timeout(what));
            }
            sleep(Duration::from_millis(2));
        }
    }

    /// Send a command, wait for the ACK and the response; returns the response data.
    pub fn command(&mut self, cmd: u8, params: &[u8], timeout: Duration) -> Result<Vec<u8>, Error> {
        self.bus.write(&build_frame(cmd, params))?;
        let ack = self.read_ready(ACK.len(), Duration::from_millis(50), "ACK")?;
        if !is_ack(&ack) {
            return Err(Error::Timeout("ACK (got something else)"));
        }
        let resp = self.read_ready(40, timeout, "response")?;
        parse_response(&resp, cmd).map_err(Error::Frame)
    }

    /// Wake the PN532 and set it up: firmware check, normal SAM mode, and a short retry
    /// count so a poll with no tag returns quickly.
    pub fn init(&mut self) -> Result<String, Error> {
        // the first transaction wakes it from power-down; it may fail
        let _ = self.bus.write(&[0x00]);
        sleep(Duration::from_millis(5));
        let mut fw = Err(Error::Timeout("firmware version"));
        for _ in 0..3 {
            fw = self.command(CMD_GET_FIRMWARE_VERSION, &[], Duration::from_millis(100));
            if fw.is_ok() {
                break;
            }
            sleep(Duration::from_millis(20));
        }
        let fw = fw?;
        self.command(CMD_SAM_CONFIGURATION, &[0x01, 0x14, 0x00], Duration::from_millis(100))?;
        // CfgItem 5: MxRtyATR, MxRtyPSL, MxRtyPassiveActivation (1 retry, not forever)
        self.command(CMD_RF_CONFIGURATION, &[0x05, 0xFF, 0x01, 0x01], Duration::from_millis(100))?;
        let version = match fw.as_slice() {
            [ic, ver, rev, ..] => format!("PN5{ic:02X} firmware {ver}.{rev}"),
            _ => "PN532".to_string(),
        };
        Ok(version)
    }

    /// Look for one ISO14443A tag. Afterwards the RF field is switched off, so the tag
    /// powers down and answers the next poll afresh.
    pub fn poll(&mut self) -> Result<Option<Vec<u8>>, Error> {
        self.rf_field(true)?;
        sleep(Duration::from_millis(4)); // let the tag power up
        let data = self.command(CMD_IN_LIST_PASSIVE_TARGET, &[0x01, 0x00], Duration::from_millis(150))?;
        let uid = parse_uid(&data);
        if uid.is_some() {
            let _ = self.command(CMD_IN_RELEASE, &[0x00], Duration::from_millis(50));
        }
        self.rf_field(false)?;
        Ok(uid)
    }

    fn rf_field(&mut self, on: bool) -> Result<(), Error> {
        self.command(CMD_RF_CONFIGURATION, &[0x01, if on { 0x01 } else { 0x00 }], Duration::from_millis(50))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_get_firmware_version() {
        // the canonical example from the PN532 user manual
        assert_eq!(build_frame(0x02, &[]), vec![0x00, 0x00, 0xFF, 0x02, 0xFE, 0xD4, 0x02, 0x2A, 0x00]);
    }

    #[test]
    fn builds_sam_configuration_with_valid_checksums() {
        let f = build_frame(CMD_SAM_CONFIGURATION, &[0x01, 0x14, 0x00]);
        assert_eq!(&f[..3], &[0x00, 0x00, 0xFF]);
        assert_eq!(f[3], 5);
        assert_eq!(f[3].wrapping_add(f[4]), 0);
        let body = &f[5..5 + 5];
        assert_eq!(body.iter().fold(f[10], |a, b| a.wrapping_add(*b)), 0);
        assert_eq!(*f.last().unwrap(), 0x00);
    }

    #[test]
    fn detects_ack() {
        assert!(is_ack(&[0x00, 0x00, 0xFF, 0x00, 0xFF, 0x00, 0x00]));
        assert!(!is_ack(&[0x00, 0x00, 0xFF, 0x01, 0xFF, 0x7F]));
        assert!(!is_ack(&[0x00, 0x00]));
    }

    fn response(cmd: u8, data: &[u8]) -> Vec<u8> {
        let mut body = vec![0xD5, cmd + 1];
        body.extend_from_slice(data);
        let len = body.len() as u8;
        let mut f = vec![0x00, 0x00, 0xFF, len, len.wrapping_neg()];
        let sum = body.iter().fold(0u8, |a, b| a.wrapping_add(*b));
        f.extend_from_slice(&body);
        f.push(sum.wrapping_neg());
        f.push(0x00);
        f
    }

    #[test]
    fn parses_firmware_response() {
        let r = response(0x02, &[0x32, 0x01, 0x06, 0x07]);
        assert_eq!(parse_response(&r, 0x02).unwrap(), vec![0x32, 0x01, 0x06, 0x07]);
    }

    #[test]
    fn extracts_uid_from_in_list_passive_target() {
        let data = [0x01, 0x01, 0x00, 0x44, 0x00, 0x07, 0x04, 0xA1, 0x2B, 0x3C, 0x4D, 0x5E, 0x80];
        let r = response(CMD_IN_LIST_PASSIVE_TARGET, &data);
        let d = parse_response(&r, CMD_IN_LIST_PASSIVE_TARGET).unwrap();
        let uid = parse_uid(&d).unwrap();
        assert_eq!(uid_string(&uid), "04:A1:2B:3C:4D:5E:80");
    }

    #[test]
    fn no_tag_gives_none() {
        let r = response(CMD_IN_LIST_PASSIVE_TARGET, &[0x00]);
        let d = parse_response(&r, CMD_IN_LIST_PASSIVE_TARGET).unwrap();
        assert_eq!(parse_uid(&d), None);
        assert_eq!(parse_uid(&[0x01, 0x01, 0x00]), None); // truncated
    }

    #[test]
    fn rejects_bad_checksums_and_wrong_frames() {
        let mut r = response(0x02, &[0x32, 0x01, 0x06, 0x07]);
        let dcs = r.len() - 2;
        r[dcs] ^= 0x55;
        assert_eq!(parse_response(&r, 0x02), Err(FrameError::DataChecksum));

        let mut r = response(0x02, &[0x32]);
        r[4] ^= 0x01;
        assert_eq!(parse_response(&r, 0x02), Err(FrameError::LengthChecksum));

        let r = response(0x02, &[0x32]);
        assert_eq!(parse_response(&r, 0x14), Err(FrameError::WrongCommand { expected: 0x15, got: 0x03 }));

        assert_eq!(parse_response(&[0x00, 0x00, 0xFF, 0x01, 0xFF, 0x7F, 0x81, 0x00], 0x02), Err(FrameError::ErrorFrame));
        assert_eq!(parse_response(&[0x00, 0x00, 0x00], 0x02), Err(FrameError::NoStart));
        assert_eq!(parse_response(&[0x00, 0x00, 0xFF, 0x05, 0xFB, 0xD5], 0x02), Err(FrameError::Short));
    }

    /// A fake PN532 that answers each command with a scripted response.
    struct FakeBus {
        pending: Vec<Vec<u8>>,
        answers: std::collections::VecDeque<Vec<u8>>,
        written: Vec<Vec<u8>>,
    }

    impl Bus for FakeBus {
        fn write(&mut self, data: &[u8]) -> std::io::Result<()> {
            self.written.push(data.to_vec());
            if data.len() > 1 {
                let mut ack = vec![0x01];
                ack.extend_from_slice(&ACK);
                self.pending.push(ack);
                if let Some(a) = self.answers.pop_front() {
                    let mut r = vec![0x01];
                    r.extend_from_slice(&a);
                    self.pending.push(r);
                }
            }
            Ok(())
        }
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<()> {
            buf.fill(0);
            if !self.pending.is_empty() {
                let r = self.pending.remove(0);
                let n = r.len().min(buf.len());
                buf[..n].copy_from_slice(&r[..n]);
            }
            Ok(())
        }
    }

    #[test]
    fn polls_a_tag_through_a_bus() {
        let uid_data = [0x01, 0x01, 0x00, 0x44, 0x00, 0x04, 0xDE, 0xAD, 0xBE, 0xEF];
        let answers = vec![
            response(CMD_RF_CONFIGURATION, &[]),
            response(CMD_IN_LIST_PASSIVE_TARGET, &uid_data),
            response(CMD_IN_RELEASE, &[0x00]),
            response(CMD_RF_CONFIGURATION, &[]),
        ];
        let bus = FakeBus { pending: vec![], answers: answers.into(), written: vec![] };
        let mut r = Pn532::new(bus);
        let uid = r.poll().unwrap().unwrap();
        assert_eq!(uid_string(&uid), "DE:AD:BE:EF");
    }
}
