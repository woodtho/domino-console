//! Polling the two NFC readers and turning reads into arrive/leave events.
//!
//! A tag counts as gone only after `MISSES_TO_LEAVE` empty polls in a row, so one bad
//! read never saves and unloads her game. Read *errors* (a loose wire, a reader that
//! needs re-initialising) don't count as misses: the last known state is kept while the
//! reader recovers.

#![cfg_attr(not(target_os = "linux"), allow(dead_code))] // driven only on the Pi

use super::HwEvent;
use log::{info, warn};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

pub const MISSES_TO_LEAVE: u32 = 3;
pub const POLL_EVERY: Duration = Duration::from_millis(200);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    Arrived(String),
    Left,
}

/// Debounced presence of one tag on one reader.
#[derive(Debug, Default)]
pub struct Presence {
    current: Option<String>,
    misses: u32,
}

impl Presence {
    #[allow(dead_code)] // used by tests and handy when debugging
    pub fn current(&self) -> Option<&str> {
        self.current.as_deref()
    }

    /// Feed one poll result: Some(uid) = a tag was read, None = nothing there.
    pub fn update(&mut self, read: Option<String>) -> Vec<Change> {
        match read {
            Some(uid) => {
                self.misses = 0;
                if self.current.as_deref() == Some(uid.as_str()) {
                    return vec![];
                }
                let mut out = vec![];
                if self.current.is_some() {
                    // swapped without a gap long enough to notice: leave, then arrive
                    out.push(Change::Left);
                }
                self.current = Some(uid.clone());
                out.push(Change::Arrived(uid));
                out
            }
            None => {
                if self.current.is_none() {
                    return vec![];
                }
                self.misses += 1;
                if self.misses >= MISSES_TO_LEAVE {
                    self.current = None;
                    self.misses = 0;
                    vec![Change::Left]
                } else {
                    vec![]
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Disc,
    Token,
}

impl Role {
    pub(crate) fn event(self, c: Change) -> HwEvent {
        match (self, c) {
            (Role::Disc, Change::Arrived(u)) => HwEvent::DiscOn(u),
            (Role::Disc, Change::Left) => HwEvent::DiscOff,
            (Role::Token, Change::Arrived(u)) => HwEvent::TokenIn(u),
            (Role::Token, Change::Left) => HwEvent::TokenOut,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Role::Disc => "disc reader",
            Role::Token => "token reader",
        }
    }
}

/// Something that can be (re)opened and polled: a PN532 on an I2C bus on the Pi.
pub trait Reader {
    /// Open and initialise; returns a description for the log.
    fn open(&mut self) -> Result<String, String>;
    /// One poll: Ok(Some(uid)), Ok(None) for no tag, Err to re-open.
    fn poll(&mut self) -> Result<Option<String>, String>;
}

struct Slot<R: Reader> {
    role: Role,
    reader: R,
    ready: bool,
    presence: Presence,
    retry_at: Instant,
    backoff: Duration,
    last_error_report: Option<Instant>,
}

impl<R: Reader> Slot<R> {
    fn new(role: Role, reader: R) -> Self {
        Slot {
            role,
            reader,
            ready: false,
            presence: Presence::default(),
            retry_at: Instant::now(),
            backoff: Duration::from_millis(500),
            last_error_report: None,
        }
    }

    fn error(&mut self, msg: String, tx: &Sender<HwEvent>) -> bool {
        self.ready = false;
        self.retry_at = Instant::now() + self.backoff;
        self.backoff = (self.backoff * 2).min(Duration::from_secs(10));
        // tell the app at most every 30 s per reader, so the log stays readable
        let report = self.last_error_report.is_none_or(|t| t.elapsed() > Duration::from_secs(30));
        if report {
            self.last_error_report = Some(Instant::now());
            warn!("{}: {msg}", self.role.name());
            return tx.send(HwEvent::ReaderError(format!("{}: {msg}", self.role.name()))).is_ok();
        }
        true
    }

    /// Returns false when the app has gone (stop the thread).
    fn step(&mut self, tx: &Sender<HwEvent>) -> bool {
        if !self.ready {
            if Instant::now() < self.retry_at {
                return true;
            }
            match self.reader.open() {
                Ok(desc) => {
                    info!("{}: {desc}", self.role.name());
                    self.ready = true;
                    self.backoff = Duration::from_millis(500);
                }
                Err(e) => return self.error(e, tx),
            }
        }
        match self.reader.poll() {
            Ok(read) => {
                for c in self.presence.update(read) {
                    if tx.send(self.role.event(c)).is_err() {
                        return false;
                    }
                }
                true
            }
            Err(e) => self.error(e, tx),
        }
    }
}

/// The reader thread's loop: poll both readers ~5 times a second until the app goes.
pub fn run<D: Reader, T: Reader>(disc: D, token: T, tx: Sender<HwEvent>) {
    let mut slots_disc = Slot::new(Role::Disc, disc);
    let mut slots_token = Slot::new(Role::Token, token);
    loop {
        let started = Instant::now();
        if !slots_token.step(&tx) || !slots_disc.step(&tx) {
            return;
        }
        if let Some(rest) = POLL_EVERY.checked_sub(started.elapsed()) {
            std::thread::sleep(rest);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(x: &str) -> Option<String> {
        Some(x.to_string())
    }

    #[test]
    fn arrives_once_and_leaves_after_three_misses() {
        let mut p = Presence::default();
        assert_eq!(p.update(s("A")), vec![Change::Arrived("A".into())]);
        assert_eq!(p.update(s("A")), vec![]);
        assert_eq!(p.update(None), vec![]);
        assert_eq!(p.update(None), vec![]);
        assert_eq!(p.update(None), vec![Change::Left]);
        assert_eq!(p.current(), None);
        assert_eq!(p.update(None), vec![]);
    }

    #[test]
    fn one_bad_read_does_not_leave() {
        let mut p = Presence::default();
        p.update(s("A"));
        for _ in 0..10 {
            assert_eq!(p.update(None), vec![]);
            assert_eq!(p.update(None), vec![]);
            assert_eq!(p.update(s("A")), vec![]); // a read resets the count
        }
        assert_eq!(p.current(), Some("A"));
    }

    #[test]
    fn swap_leaves_then_arrives() {
        let mut p = Presence::default();
        p.update(s("A"));
        assert_eq!(p.update(s("B")), vec![Change::Left, Change::Arrived("B".into())]);
    }

    /// A reader that plays back a script of results.
    struct Scripted(std::collections::VecDeque<Result<Option<String>, String>>, u32);
    impl Reader for Scripted {
        fn open(&mut self) -> Result<String, String> {
            self.1 += 1;
            Ok("scripted".into())
        }
        fn poll(&mut self) -> Result<Option<String>, String> {
            self.0.pop_front().unwrap_or(Ok(None))
        }
    }

    #[test]
    fn errors_keep_state_and_reopen() {
        let (tx, rx) = std::sync::mpsc::channel();
        let script = vec![Ok(s("T")), Err("i2c gone".to_string()), Ok(s("T")), Ok(None), Ok(None), Ok(None)];
        let mut slot = Slot::new(Role::Token, Scripted(script.into(), 0));
        for _ in 0..8 {
            slot.retry_at = Instant::now(); // no backoff wait in the test
            assert!(slot.step(&tx));
        }
        let got: Vec<HwEvent> = rx.try_iter().collect();
        assert_eq!(got[0], HwEvent::TokenIn("T".into()));
        assert!(matches!(got[1], HwEvent::ReaderError(_)));
        assert_eq!(got[2], HwEvent::TokenOut);
        assert_eq!(got.len(), 3, "the error must not cause a spurious leave/arrive: {got:?}");
        assert_eq!(slot.reader.1, 2, "re-opened after the error");
    }

    #[test]
    fn stops_when_the_app_goes() {
        let (tx, rx) = std::sync::mpsc::channel();
        drop(rx);
        let mut slot = Slot::new(Role::Disc, Scripted(vec![Ok(s("D"))].into(), 0));
        assert!(!slot.step(&tx));
    }
}
