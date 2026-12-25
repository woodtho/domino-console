//! Just enough ZIP for backups: a writer that stores files uncompressed (saves are small
//! and mostly incompressible anyway) and a strict reader for restoring them.
//!
//! The reader only accepts what the writer makes: STORED entries, no encryption, no ZIP64,
//! no data descriptors, CRCs that match, and names that are plain relative paths (no
//! absolute paths, drive letters, backslashes, `..` or control characters). Anything else
//! is refused, so a hand-made or hostile file can't write outside the restore folder.

use std::fmt;

const LOCAL_SIG: u32 = 0x0403_4b50;
const CENTRAL_SIG: u32 = 0x0201_4b50;
const END_SIG: u32 = 0x0605_4b50;
const MAX_ENTRIES: usize = 20_000;
const MAX_NAME: usize = 255;

fn crc_table() -> [u32; 256] {
    let mut t = [0u32; 256];
    for (i, slot) in t.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        *slot = c;
    }
    t
}

pub fn crc32(data: &[u8]) -> u32 {
    let t = crc_table();
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c = t[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    c ^ 0xFFFF_FFFF
}

/// MS-DOS date/time for a local date-time (ZIP's native timestamp).
fn dos_time(z: &jiff::ZonedDateTime) -> (u16, u16) {
    let year = (z.year() as i32).clamp(1980, 2107) as u16;
    let date = ((year - 1980) << 9) | ((z.month() as u16) << 5) | z.day() as u16;
    let time = ((z.hour() as u16) << 11) | ((z.minute() as u16) << 5) | (z.second() as u16 / 2);
    (time, date)
}

/// Builds a .zip in memory.
pub struct ZipWriter {
    out: Vec<u8>,
    central: Vec<u8>,
    count: usize,
}

impl Default for ZipWriter {
    fn default() -> Self {
        Self::new()
    }
}

impl ZipWriter {
    pub fn new() -> ZipWriter {
        ZipWriter { out: Vec::new(), central: Vec::new(), count: 0 }
    }

    /// Add one file. `name` uses forward slashes; `modified` is its local time.
    pub fn add(&mut self, name: &str, data: &[u8], modified: Option<&jiff::ZonedDateTime>) -> Result<(), ZipError> {
        check_name(name)?;
        if data.len() > u32::MAX as usize - 1 || self.out.len() > u32::MAX as usize / 2 {
            return Err(ZipError::TooLarge);
        }
        let now = jiff::ZonedDateTime::now();
        let (time, date) = dos_time(modified.unwrap_or(&now));
        let crc = crc32(data);
        let offset = self.out.len() as u32;
        let n = name.as_bytes();
        let flags: u16 = 1 << 11; // names are UTF-8
        // local file header
        put32(&mut self.out, LOCAL_SIG);
        put16(&mut self.out, 10); // version needed: 1.0 (stored)
        put16(&mut self.out, flags);
        put16(&mut self.out, 0); // method: stored
        put16(&mut self.out, time);
        put16(&mut self.out, date);
        put32(&mut self.out, crc);
        put32(&mut self.out, data.len() as u32);
        put32(&mut self.out, data.len() as u32);
        put16(&mut self.out, n.len() as u16);
        put16(&mut self.out, 0);
        self.out.extend_from_slice(n);
        self.out.extend_from_slice(data);
        // central directory record
        put32(&mut self.central, CENTRAL_SIG);
        put16(&mut self.central, 0x031E); // made by: Unix, spec 3.0
        put16(&mut self.central, 10);
        put16(&mut self.central, flags);
        put16(&mut self.central, 0);
        put16(&mut self.central, time);
        put16(&mut self.central, date);
        put32(&mut self.central, crc);
        put32(&mut self.central, data.len() as u32);
        put32(&mut self.central, data.len() as u32);
        put16(&mut self.central, n.len() as u16);
        put16(&mut self.central, 0); // extra
        put16(&mut self.central, 0); // comment
        put16(&mut self.central, 0); // disk
        put16(&mut self.central, 0); // internal attrs
        put32(&mut self.central, 0o100644 << 16); // external attrs: a regular file, rw-r--r--
        put32(&mut self.central, offset);
        self.central.extend_from_slice(n);
        self.count += 1;
        if self.count >= MAX_ENTRIES {
            return Err(ZipError::TooLarge);
        }
        Ok(())
    }

    pub fn finish(mut self) -> Vec<u8> {
        let cd_offset = self.out.len() as u32;
        let cd_len = self.central.len() as u32;
        self.out.extend_from_slice(&self.central);
        put32(&mut self.out, END_SIG);
        put16(&mut self.out, 0);
        put16(&mut self.out, 0);
        put16(&mut self.out, self.count as u16);
        put16(&mut self.out, self.count as u16);
        put32(&mut self.out, cd_len);
        put32(&mut self.out, cd_offset);
        put16(&mut self.out, 0);
        self.out
    }
}

fn put16(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_le_bytes());
}
fn put32(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_le_bytes());
}
fn get16(b: &[u8], at: usize) -> Result<u16, ZipError> {
    b.get(at..at + 2).map(|s| u16::from_le_bytes([s[0], s[1]])).ok_or(ZipError::Corrupt)
}
fn get32(b: &[u8], at: usize) -> Result<u32, ZipError> {
    b.get(at..at + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]])).ok_or(ZipError::Corrupt)
}

#[derive(Debug, PartialEq)]
pub enum ZipError {
    Corrupt,
    Unsupported(&'static str),
    BadName(String),
    BadCrc(String),
    TooLarge,
}

impl fmt::Display for ZipError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ZipError::Corrupt => write!(f, "the file isn't a readable backup (damaged or not a zip)"),
            ZipError::Unsupported(what) => write!(f, "the backup uses {what}, which this console doesn't read"),
            ZipError::BadName(n) => write!(f, "the backup contains an unsafe file name: {n}"),
            ZipError::BadCrc(n) => write!(f, "{n} in the backup is damaged (checksum mismatch)"),
            ZipError::TooLarge => write!(f, "the backup is too large"),
        }
    }
}

/// A name is a plain relative path: "saves/Ada/mario.state", never "../x", "/x", "C:x",
/// "a\\b", "a//b" or anything with control characters.
pub fn check_name(name: &str) -> Result<(), ZipError> {
    let bad = || ZipError::BadName(name.chars().take(80).collect());
    if name.is_empty() || name.len() > MAX_NAME || name.starts_with('/') || name.contains('\\') || name.contains(':') {
        return Err(bad());
    }
    if name.chars().any(|c| c.is_control()) {
        return Err(bad());
    }
    for part in name.trim_end_matches('/').split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return Err(bad());
        }
    }
    Ok(())
}

/// One file read from a backup.
#[derive(Debug, PartialEq)]
pub struct ZipEntry {
    pub name: String,
    pub data: Vec<u8>,
}

/// Read every file in a zip made by [`ZipWriter`] (or any zip using only STORED entries).
/// Directory entries ("name/") are skipped. `max_total` caps the unpacked size.
pub fn read(bytes: &[u8], max_total: u64) -> Result<Vec<ZipEntry>, ZipError> {
    // find the end-of-central-directory record (it's at the end, before an optional comment)
    let min = 22;
    if bytes.len() < min {
        return Err(ZipError::Corrupt);
    }
    let search_from = bytes.len().saturating_sub(min + 0xFFFF);
    let eocd = (search_from..=bytes.len() - min)
        .rev()
        .find(|&i| get32(bytes, i).ok() == Some(END_SIG))
        .ok_or(ZipError::Corrupt)?;
    if get16(bytes, eocd + 4)? != 0 || get16(bytes, eocd + 6)? != 0 {
        return Err(ZipError::Unsupported("multiple disks"));
    }
    let count = get16(bytes, eocd + 10)? as usize;
    let cd_len = get32(bytes, eocd + 12)? as usize;
    let cd_off = get32(bytes, eocd + 16)? as usize;
    if count == 0xFFFF || cd_off == 0xFFFF_FFFF {
        return Err(ZipError::Unsupported("ZIP64"));
    }
    if count > MAX_ENTRIES {
        return Err(ZipError::TooLarge);
    }
    if cd_off.checked_add(cd_len).is_none_or(|end| end > eocd) {
        return Err(ZipError::Corrupt);
    }
    let mut out = Vec::new();
    let mut total: u64 = 0;
    let mut p = cd_off;
    let mut seen = std::collections::HashSet::new();
    for _ in 0..count {
        if get32(bytes, p)? != CENTRAL_SIG {
            return Err(ZipError::Corrupt);
        }
        let flags = get16(bytes, p + 8)?;
        let method = get16(bytes, p + 10)?;
        let crc = get32(bytes, p + 16)?;
        let csize = get32(bytes, p + 20)? as usize;
        let usize_ = get32(bytes, p + 24)? as usize;
        let nlen = get16(bytes, p + 28)? as usize;
        let xlen = get16(bytes, p + 30)? as usize;
        let clen = get16(bytes, p + 32)? as usize;
        let lho = get32(bytes, p + 42)? as usize;
        let name_bytes = bytes.get(p + 46..p + 46 + nlen).ok_or(ZipError::Corrupt)?;
        let name = String::from_utf8(name_bytes.to_vec()).map_err(|_| ZipError::BadName("(not UTF-8)".into()))?;
        p += 46 + nlen + xlen + clen;
        if flags & 0x0001 != 0 {
            return Err(ZipError::Unsupported("encryption"));
        }
        if flags & 0x0008 != 0 {
            return Err(ZipError::Unsupported("data descriptors"));
        }
        if method != 0 {
            return Err(ZipError::Unsupported("compression (re-save it with this console's backup)"));
        }
        if csize != usize_ || csize == 0xFFFF_FFFF {
            return Err(ZipError::Corrupt);
        }
        check_name(&name)?;
        if !seen.insert(name.to_ascii_lowercase()) {
            return Err(ZipError::BadName(format!("{name} (twice)")));
        }
        // the local header must agree
        if get32(bytes, lho)? != LOCAL_SIG || get16(bytes, lho + 8)? != 0 {
            return Err(ZipError::Corrupt);
        }
        let lnlen = get16(bytes, lho + 26)? as usize;
        let lxlen = get16(bytes, lho + 28)? as usize;
        if bytes.get(lho + 30..lho + 30 + lnlen) != Some(name_bytes) {
            return Err(ZipError::Corrupt);
        }
        let start = lho + 30 + lnlen + lxlen;
        let data = bytes.get(start..start.checked_add(csize).ok_or(ZipError::Corrupt)?).ok_or(ZipError::Corrupt)?;
        if start + csize > cd_off {
            return Err(ZipError::Corrupt);
        }
        if name.ends_with('/') {
            continue; // a directory
        }
        total += csize as u64;
        if total > max_total {
            return Err(ZipError::TooLarge);
        }
        if crc32(data) != crc {
            return Err(ZipError::BadCrc(name));
        }
        out.push(ZipEntry { name, data: data.to_vec() });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_known_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn round_trip() {
        let mut w = ZipWriter::new();
        w.add("console.toml", b"[[player]]\n", None).unwrap();
        w.add("saves/Ada/mario.state", &[0u8, 1, 2, 255], None).unwrap();
        w.add("saves/Ada/mario.srm", &vec![7u8; 70_000], None).unwrap();
        let bytes = w.finish();
        let v = read(&bytes, 1 << 20).unwrap();
        assert_eq!(v.len(), 3);
        assert_eq!(v[1].name, "saves/Ada/mario.state");
        assert_eq!(v[1].data, vec![0u8, 1, 2, 255]);
        assert_eq!(v[2].data.len(), 70_000);
        assert_eq!(read(&bytes, 1000), Err(ZipError::TooLarge));
    }

    #[test]
    fn unsafe_names_are_refused() {
        for n in ["../evil", "/etc/passwd", "C:/x", "a\\b", "saves/../../x", "a//b", "./a", "a\u{0}b", ""] {
            assert!(check_name(n).is_err(), "{n:?} should be refused");
            assert!(ZipWriter::new().add(n, b"x", None).is_err());
        }
        assert!(check_name("saves/Ada Lovelace/Mario (USA).state").is_ok());
    }

    #[test]
    fn a_hand_made_traversal_entry_is_refused_by_the_reader() {
        // build a valid zip, then rewrite one name (same length) to "../" in both headers
        let mut w = ZipWriter::new();
        w.add("ab/file", b"data", None).unwrap();
        let mut bytes = w.finish();
        let needle = b"ab/file";
        let mut i = 0;
        while let Some(pos) = bytes[i..].windows(needle.len()).position(|x| x == needle) {
            bytes[i + pos..i + pos + 3].copy_from_slice(b"../");
            i += pos + needle.len();
        }
        assert!(matches!(read(&bytes, 1 << 20), Err(ZipError::BadName(_))));
    }

    #[test]
    fn damage_is_detected() {
        let mut w = ZipWriter::new();
        w.add("a.txt", b"hello world", None).unwrap();
        let mut bytes = w.finish();
        let pos = bytes.windows(5).position(|x| x == b"hello").unwrap();
        bytes[pos] = b'j';
        assert_eq!(read(&bytes, 1 << 20), Err(ZipError::BadCrc("a.txt".into())));
        assert_eq!(read(b"not a zip at all, just text", 1 << 20), Err(ZipError::Corrupt));
    }
}
