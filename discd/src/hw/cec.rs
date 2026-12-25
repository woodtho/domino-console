//! The TV over HDMI-CEC with `cec-ctl` (package cec-utils): turning it on and off, and
//! switching its input to the console or to another HDMI device (a Fire TV Stick, ...).
//!
//! Commands run one after another on a worker thread, so the UI never waits on the TV.
//! On anything but Linux, or with `cec = false`, these do nothing.

use log::{debug, info, warn};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

#[derive(Debug, Clone)]
enum Cmd {
    Wake,
    Standby,
    /// switch the TV to the HDMI device at this physical address
    SwitchTo(String),
    /// look for the other devices on the TV's HDMI-CEC bus
    Scan,
}

/// Another device on the TV's HDMI, one the TV can switch to.
#[derive(Debug, Clone, PartialEq)]
pub struct Source {
    /// what the device calls itself, e.g. "Fire TV Stick"
    pub name: String,
    /// its physical address, e.g. "2.0.0.0" (the first digit is the TV's HDMI input)
    pub phys: String,
}

/// The other devices found by the last scan, and when it ran.
static SOURCES: Mutex<(Vec<Source>, Option<Instant>)> = Mutex::new((Vec::new(), None));

/// A scan older than this is refreshed when someone asks for the list.
const SCAN_EVERY_SECS: u64 = 120;

static WORKER: OnceLock<Option<Sender<Cmd>>> = OnceLock::new();

/// Start the worker (called once by `Hardware::start`).
pub(super) fn init(enabled: bool, device: &str) {
    let device = device.to_string();
    WORKER.get_or_init(|| {
        if !enabled || !cfg!(target_os = "linux") {
            return None;
        }
        let (tx, rx) = channel::<Cmd>();
        let spawned = std::thread::Builder::new().name("cec".into()).spawn(move || {
            // register as a playback device and learn our physical address
            let mut phys = configure(&device);
            scan(&device, phys.as_deref());
            for cmd in rx {
                match cmd {
                    Cmd::Wake => {
                        run(&device, &["--to", "0", "--image-view-on"]);
                        // ask again every time: the address changes when the HDMI cable
                        // moves to another input, and is missing if the TV was off at start
                        let mut now = address(&device);
                        if now.is_none() {
                            std::thread::sleep(std::time::Duration::from_millis(1500));
                            now = address(&device);
                        }
                        if now.is_some() && now != phys {
                            info!("CEC: the console is now at {}", now.as_deref().unwrap_or("?"));
                            phys = now;
                        }
                        if let Some(pa) = &phys {
                            run(&device, &["--to", "15", "--active-source", &format!("phys-addr={pa}")]);
                        }
                    }
                    Cmd::Standby => run(&device, &["--to", "0", "--standby"]),
                    Cmd::SwitchTo(pa) => {
                        run(&device, &["--to", "0", "--image-view-on"]);
                        // "Set Stream Path": the TV switches to that input and the device
                        // there answers that it's the active source
                        run(&device, &["--to", "15", "--set-stream-path", &format!("phys-addr={pa}")]);
                        info!("CEC: TV switched to {pa}");
                    }
                    Cmd::Scan => scan(&device, phys.as_deref()),
                }
            }
        });
        match spawned {
            Ok(_) => Some(tx),
            Err(e) => {
                warn!("CEC worker: {e}");
                None
            }
        }
    });
}

/// Wake the TV and switch it to the console's input.
pub fn wake() {
    send(Cmd::Wake);
}

/// Put the TV in standby.
pub fn standby() {
    send(Cmd::Standby);
}

/// Switch the TV to another HDMI device (one from `sources`).
pub fn switch_to(phys: &str) {
    send(Cmd::SwitchTo(phys.to_string()));
}

/// The other devices on the TV's HDMI that it can switch to, as last seen. A stale list
/// is refreshed in the background (the next call has the new one).
pub fn sources() -> Vec<Source> {
    let (list, when) = SOURCES.lock().map(|g| g.clone()).unwrap_or_default();
    if when.is_none_or(|t| t.elapsed().as_secs() >= SCAN_EVERY_SECS) {
        if let Ok(mut g) = SOURCES.lock() {
            g.1 = Some(Instant::now()); // one rescan at a time
        }
        send(Cmd::Scan);
    }
    list
}

/// Whether CEC is running here (the Pi with `cec = true`).
pub fn available() -> bool {
    matches!(WORKER.get(), Some(Some(_)))
}

fn send(c: Cmd) {
    match WORKER.get() {
        Some(Some(tx)) => {
            let _ = tx.send(c);
        }
        _ => debug!("CEC {c:?} (no CEC here)"),
    }
}

fn configure(device: &str) -> Option<String> {
    let out = std::process::Command::new("cec-ctl").args(["-d", device, "--playback"]).output();
    match out {
        Ok(o) if o.status.success() => {
            let text = String::from_utf8_lossy(&o.stdout);
            let pa = parse_phys_addr(&text);
            info!("CEC ready on {device} (physical address {})", pa.as_deref().unwrap_or("unknown"));
            pa
        }
        Ok(o) => {
            warn!("cec-ctl --playback failed: {}", String::from_utf8_lossy(&o.stderr).trim());
            None
        }
        Err(e) => {
            warn!("cec-ctl not available ({e}); install cec-utils");
            None
        }
    }
}

/// The console's current physical address (without re-registering).
fn address(device: &str) -> Option<String> {
    let o = std::process::Command::new("cec-ctl").args(["-d", device]).output().ok()?;
    parse_phys_addr(&String::from_utf8_lossy(&o.stdout))
}

/// Ask every device on the bus who it is (takes a second or two).
fn scan(device: &str, ours: Option<&str>) {
    let out = match std::process::Command::new("cec-ctl").args(["-d", device, "--show-topology"]).output() {
        Ok(o) => String::from_utf8_lossy(&o.stdout).into_owned(),
        Err(e) => {
            warn!("cec-ctl --show-topology: {e}");
            return;
        }
    };
    let list: Vec<Source> = parse_topology(&out).into_iter().filter(|s| Some(s.phys.as_str()) != ours).collect();
    debug!("CEC devices: {list:?}");
    if let Ok(mut g) = SOURCES.lock() {
        *g = (list, Some(Instant::now()));
    }
}

/// The devices in `cec-ctl --show-topology` output, apart from the TV (0.0.0.0).
fn parse_topology(text: &str) -> Vec<Source> {
    let mut list: Vec<Source> = Vec::new();
    let mut cur: Option<(Option<String>, Option<String>)> = None;
    let flush = |cur: &mut Option<(Option<String>, Option<String>)>, list: &mut Vec<Source>| {
        if let Some((Some(phys), name)) = cur.take() {
            if phys != "0.0.0.0" && phys != "f.f.f.f" && !list.iter().any(|s| s.phys == phys) {
                let name = name.filter(|n| !n.is_empty()).unwrap_or_else(|| format!("HDMI {}", phys.split('.').next().unwrap_or("?")));
                list.push(Source { name, phys });
            }
        }
    };
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with("System Information for device") {
            flush(&mut cur, &mut list);
            cur = Some((None, None));
        } else if t.starts_with("Topology:") {
            flush(&mut cur, &mut list);
        } else if let Some(c) = cur.as_mut() {
            if t.starts_with("Physical Address") {
                c.0 = parse_phys_addr(t);
            } else if let Some(v) = t.strip_prefix("OSD Name").and_then(|r| r.split_once(':')).map(|(_, v)| v.trim()) {
                c.1 = Some(v.trim_matches('\'').to_string());
            }
        }
    }
    flush(&mut cur, &mut list);
    list
}

fn run(device: &str, args: &[&str]) {
    let mut cmd = std::process::Command::new("cec-ctl");
    cmd.args(["-d", device]).args(args);
    match cmd.output() {
        Ok(o) if o.status.success() => debug!("cec-ctl {}", args.join(" ")),
        Ok(o) => warn!("cec-ctl {} failed: {}", args.join(" "), String::from_utf8_lossy(&o.stderr).trim()),
        Err(e) => warn!("cec-ctl: {e}"),
    }
}

/// "Physical Address           : 1.0.0.0" → "1.0.0.0"
fn parse_phys_addr(text: &str) -> Option<String> {
    text.lines()
        .find(|l| l.trim_start().starts_with("Physical Address"))
        .and_then(|l| l.split(':').nth(1))
        .map(|s| s.trim().to_string())
        .filter(|s| s.split('.').count() == 4 && s != "f.f.f.f")
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_physical_address() {
        let text = "Driver Info:\n\tDriver Name                : vc4_hdmi\n\tPhysical Address           : 2.0.0.0\n";
        assert_eq!(super::parse_phys_addr(text).as_deref(), Some("2.0.0.0"));
        assert_eq!(super::parse_phys_addr("Physical Address : f.f.f.f\n"), None);
        assert_eq!(super::parse_phys_addr("nothing"), None);
    }

    #[test]
    fn parses_topology() {
        // cec-ctl --show-topology on the Pi, with a Toshiba TV and a Fire TV Stick
        let text = "\tSystem Information for device 0 (TV) from device 4 (Playback Device 1):\n\
            \t\tCEC Version                : 1.4\n\t\tPhysical Address           : 0.0.0.0\n\
            \t\tOSD Name                   : 'TV'\n\
            \tSystem Information for device 8 (Playback Device 2) from device 4 (Playback Device 1):\n\
            \t\tPhysical Address           : 2.0.0.0\n\t\tPrimary Device Type        : Playback\n\
            \t\tOSD Name                   : 'Fire TV Stick'\n\t\tPower Status               : On\n\
            \tSystem Information for device 5 (Audio System) from device 4 (Playback Device 1):\n\
            \t\tPhysical Address           : 1.0.0.0\n\
            \n\tTopology:\n\n\t    0.0.0.0: TV\n\t        2.0.0.0: Playback Device 2\n";
        let list = super::parse_topology(text);
        assert_eq!(
            list,
            vec![
                super::Source { name: "Fire TV Stick".into(), phys: "2.0.0.0".into() },
                super::Source { name: "HDMI 1".into(), phys: "1.0.0.0".into() },
            ]
        );
    }
}
