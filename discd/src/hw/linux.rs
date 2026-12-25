//! Linux device access: /dev/i2c-N for the PN532 readers and /dev/spidevB.C for the LEDs.

use super::pn532::{self, Bus, I2C_ADDR, Pn532};
use super::readers::Reader;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::path::PathBuf;

const I2C_SLAVE: u64 = 0x0703;
// _IOW('k', nr, size)
const SPI_IOC_WR_MODE: u64 = 0x4001_6B01;
const SPI_IOC_WR_BITS_PER_WORD: u64 = 0x4001_6B03;
const SPI_IOC_WR_MAX_SPEED_HZ: u64 = 0x4004_6B04;

fn ioctl<T>(f: &File, req: u64, arg: *const T) -> std::io::Result<()> {
    let r = unsafe { libc::ioctl(f.as_raw_fd(), req as _, arg) };
    if r < 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) }
}

pub struct I2cBus {
    f: File,
}

impl I2cBus {
    pub fn open(path: &str, addr: u16) -> std::io::Result<I2cBus> {
        let f = OpenOptions::new().read(true).write(true).open(path)?;
        let r = unsafe { libc::ioctl(f.as_raw_fd(), I2C_SLAVE as _, addr as libc::c_ulong) };
        if r < 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(I2cBus { f })
    }
}

impl Bus for I2cBus {
    fn write(&mut self, data: &[u8]) -> std::io::Result<()> {
        self.f.write_all(data)
    }
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<()> {
        // one I2C read transaction: the status byte then the frame
        let n = self.f.read(buf)?;
        if n < buf.len() {
            buf[n..].fill(0);
        }
        Ok(())
    }
}

/// A PN532 on an I2C bus, re-opened from scratch after any error.
pub struct I2cReader {
    path: PathBuf,
    dev: Option<Pn532<I2cBus>>,
}

impl I2cReader {
    pub fn new(path: &str) -> Self {
        I2cReader { path: path.into(), dev: None }
    }
}

impl Reader for I2cReader {
    fn open(&mut self) -> Result<String, String> {
        self.dev = None;
        let p = self.path.to_string_lossy().into_owned();
        let bus = I2cBus::open(&p, I2C_ADDR).map_err(|e| format!("{p}: {e}"))?;
        let mut dev = Pn532::new(bus);
        let fw = dev.init().map_err(|e| format!("{p}: {e}"))?;
        self.dev = Some(dev);
        Ok(format!("{fw} on {p}"))
    }

    fn poll(&mut self) -> Result<Option<String>, String> {
        let dev = self.dev.as_mut().ok_or("not open")?;
        match dev.poll() {
            Ok(uid) => Ok(uid.map(|u| pn532::uid_string(&u))),
            Err(e) => {
                self.dev = None;
                Err(e.to_string())
            }
        }
    }
}

pub struct Spi {
    f: File,
}

impl Spi {
    pub fn open(path: &str, hz: u32) -> std::io::Result<Spi> {
        let f = OpenOptions::new().write(true).open(path)?;
        let mode: u8 = 0;
        let bits: u8 = 8;
        ioctl(&f, SPI_IOC_WR_MODE, &mode)?;
        ioctl(&f, SPI_IOC_WR_BITS_PER_WORD, &bits)?;
        ioctl(&f, SPI_IOC_WR_MAX_SPEED_HZ, &hz)?;
        Ok(Spi { f })
    }

    pub fn write(&mut self, data: &[u8]) -> std::io::Result<()> {
        self.f.write_all(data)
    }
}
