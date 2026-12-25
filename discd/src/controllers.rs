//! Game controllers, for the parent dashboard's Controllers page.
//!
//! Two parts:
//! - What's connected right now (any controller SDL can see, wired or wireless): its
//!   player port, name, connection and battery. The main loop publishes this every couple
//!   of seconds and carries out the dashboard's requests (rumble to identify a controller,
//!   move it to another port).
//! - Bluetooth pairing on the Pi, through BlueZ's `bluetoothctl` on a worker thread:
//!   scan, pair (+ trust + connect), connect, disconnect, forget. Nothing here ever blocks
//!   the UI thread, and MAC addresses are checked strictly before going to a command (as
//!   arguments, never through a shell). On other systems Bluetooth is left to the OS.

use log::{debug, info, warn};
use std::collections::BTreeMap;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

// --- connected controllers ------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum Power {
    /// on battery, with the charge if the controller reports it
    Battery(Option<u8>),
    Charging(Option<u8>),
    Charged,
    /// powered over USB, or no battery at all
    Wired,
}

/// A controller SDL can see right now.
#[derive(Clone, Debug, PartialEq)]
pub struct PadInfo {
    /// player port, 1..=4
    pub port: usize,
    pub name: String,
    /// Some(true) = wireless, Some(false) = wired, None = unknown
    pub wireless: Option<bool>,
    pub power: Option<Power>,
}

/// Something the dashboard asked the main loop to do with a controller.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PadRequest {
    /// rumble the controller on this port, so the parent can tell which is which
    Identify(usize),
    /// swap the controllers on these two ports (1-based)
    Swap(usize, usize),
}

/// Shared between the main loop and the dashboard.
pub struct Controllers {
    pads: Mutex<Vec<PadInfo>>,
    requests: Mutex<Vec<PadRequest>>,
    bluetooth: Option<Bluetooth>,
}

impl Controllers {
    /// `bluetooth`: drive BlueZ (only does anything on Linux with `bluetoothctl` present).
    pub fn start(bluetooth: bool) -> Arc<Controllers> {
        let bt = if bluetooth { Bluetooth::start() } else { None };
        Arc::new(Controllers { pads: Mutex::new(Vec::new()), requests: Mutex::new(Vec::new()), bluetooth: bt })
    }

    pub fn set_pads(&self, pads: Vec<PadInfo>) {
        if let Ok(mut p) = self.pads.lock() {
            *p = pads;
        }
    }

    pub fn pads(&self) -> Vec<PadInfo> {
        self.pads.lock().map(|p| p.clone()).unwrap_or_default()
    }

    pub fn request(&self, r: PadRequest) {
        if let Ok(mut q) = self.requests.lock() {
            if q.len() < 16 {
                q.push(r);
            }
        }
    }

    pub fn take_requests(&self) -> Vec<PadRequest> {
        self.requests.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default()
    }

    pub fn bluetooth(&self) -> Option<&Bluetooth> {
        self.bluetooth.as_ref()
    }
}

// --- Bluetooth: what we know --------------------------------------------------------------

/// A Bluetooth device BlueZ knows about.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BtDevice {
    pub mac: String,
    pub name: String,
    pub paired: bool,
    pub trusted: bool,
    pub connected: bool,
    pub battery: Option<u8>,
    pub icon: String,
    pub class: Option<u32>,
    pub appearance: Option<u32>,
}

impl BtDevice {
    /// Looks like a game controller (by what it says it is, or by its name).
    pub fn is_controller(&self) -> bool {
        is_controller(&self.name, &self.icon, self.class, self.appearance)
    }
}

/// What the Controllers page shows about Bluetooth.
#[derive(Clone, Debug, Default)]
pub struct BtView {
    /// false: no Bluetooth adapter, or BlueZ isn't running
    pub adapter: bool,
    pub powered: bool,
    /// what the worker is doing now ("Pairing Xbox Wireless Controller…")
    pub busy: Option<String>,
    /// the last job's outcome: (ok, message, when)
    pub last: Option<(bool, String, Instant)>,
    /// paired devices
    pub paired: Vec<BtDevice>,
    /// found by the last scan and not paired
    pub found: Vec<BtDevice>,
    pub scanned_at: Option<Instant>,
    pub refreshed_at: Option<Instant>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Job {
    Refresh,
    Scan(u64),
    Pair(String),
    Connect(String),
    Disconnect(String),
    Forget(String),
}

pub struct Bluetooth {
    view: Arc<Mutex<BtView>>,
    jobs: Mutex<Sender<Job>>,
}

impl Bluetooth {
    /// Start the worker, if this machine can drive BlueZ.
    fn start() -> Option<Bluetooth> {
        if !cfg!(target_os = "linux") {
            return None;
        }
        let present = std::process::Command::new("bluetoothctl")
            .arg("--version")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !present {
            warn!("bluetoothctl not found: Bluetooth controller pairing is off (sudo apt install bluez)");
            return None;
        }
        let view = Arc::new(Mutex::new(BtView::default()));
        let (tx, rx) = mpsc::channel::<Job>();
        let v = view.clone();
        std::thread::Builder::new()
            .name("bluetooth".into())
            .spawn(move || {
                let _ = refresh(&v);
                for job in rx {
                    run_job(&v, job);
                }
            })
            .ok()?;
        info!("Bluetooth controller pairing ready (BlueZ)");
        Some(Bluetooth { view, jobs: Mutex::new(tx) })
    }

    pub fn view(&self) -> BtView {
        self.view.lock().map(|v| v.clone()).unwrap_or_default()
    }

    /// Queue a job. Refused while another is running (except refreshes, which are dropped).
    pub fn submit(&self, job: Job) -> Result<(), String> {
        if let Job::Pair(m) | Job::Connect(m) | Job::Disconnect(m) | Job::Forget(m) = &job {
            if !valid_mac(m) {
                return Err("That isn't a Bluetooth address.".into());
            }
        }
        if let Job::Scan(s) = job {
            if !(3..=30).contains(&s) {
                return Err("Scan for 3 to 30 seconds.".into());
            }
        }
        {
            let mut v = self.view.lock().map_err(|_| "Bluetooth isn't available.".to_string())?;
            if v.busy.is_some() {
                return if job == Job::Refresh { Ok(()) } else { Err("Bluetooth is busy; try again in a few seconds.".into()) };
            }
            v.busy = Some(busy_text(&job, &v));
        }
        self.jobs
            .lock()
            .map_err(|_| "Bluetooth isn't available.".to_string())?
            .send(job)
            .map_err(|_| "Bluetooth stopped.".to_string())
    }

    /// Refresh the device list if it's older than `age` and nothing else is running.
    pub fn refresh_if_older(&self, age: Duration) {
        let stale = self.view.lock().map(|v| v.busy.is_none() && v.refreshed_at.is_none_or(|t| t.elapsed() > age)).unwrap_or(false);
        if stale {
            let _ = self.submit(Job::Refresh);
        }
    }
}

fn name_of(v: &BtView, mac: &str) -> String {
    v.paired.iter().chain(v.found.iter()).find(|d| d.mac.eq_ignore_ascii_case(mac)).map(|d| d.name.clone()).unwrap_or_else(|| "the controller".into())
}

fn busy_text(job: &Job, v: &BtView) -> String {
    match job {
        Job::Refresh => "Checking Bluetooth…".into(),
        Job::Scan(s) => format!("Looking for controllers for {s} seconds…"),
        Job::Pair(m) => format!("Pairing {}…", name_of(v, m)),
        Job::Connect(m) => format!("Connecting {}…", name_of(v, m)),
        Job::Disconnect(m) => format!("Disconnecting {}…", name_of(v, m)),
        Job::Forget(m) => format!("Forgetting {}…", name_of(v, m)),
    }
}

fn run_job(view: &Arc<Mutex<BtView>>, job: Job) {
    let name = view.lock().map(|v| match &job {
        Job::Pair(m) | Job::Connect(m) | Job::Disconnect(m) | Job::Forget(m) => name_of(&v, m),
        _ => String::new(),
    });
    let name = name.unwrap_or_default();
    let outcome: Option<Result<String, String>> = match &job {
        Job::Refresh => None,
        Job::Scan(secs) => Some(scan(view, *secs)),
        Job::Pair(mac) => Some(pair(mac, &name)),
        Job::Connect(mac) => Some(simple(&["connect", mac], "Connection successful", &format!("Connected {name}."), &format!("Couldn't connect {name}. Switch it on, or pair it again."))),
        Job::Disconnect(mac) => Some(simple(&["disconnect", mac], "Successful disconnected", &format!("Disconnected {name}."), &format!("Couldn't disconnect {name}."))),
        Job::Forget(mac) => Some(simple(&["remove", mac], "Device has been removed", &format!("Forgot {name}. Pair it again to use it."), &format!("Couldn't forget {name}."))),
    };
    let refreshed = refresh(view);
    if let Ok(mut v) = view.lock() {
        v.busy = None;
        match outcome {
            Some(Ok(m)) => v.last = Some((true, m, Instant::now())),
            Some(Err(m)) => v.last = Some((false, m, Instant::now())),
            None => {
                if let Err(e) = refreshed {
                    v.last = Some((false, e, Instant::now()));
                }
            }
        }
    }
}

// --- Bluetooth: talking to bluetoothctl ----------------------------------------------------

/// Run `bluetoothctl <args>` once, give up after `timeout`. Returns its output (ANSI removed).
fn run_once(args: &[&str], timeout: Duration) -> Result<String, String> {
    use std::io::Read;
    let mut child = std::process::Command::new("bluetoothctl")
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("bluetoothctl: {e}"))?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed() > timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("bluetoothctl {} took too long", args.first().unwrap_or(&"")));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => return Err(format!("bluetoothctl: {e}")),
        }
    }
    let mut out = String::new();
    if let Some(mut o) = child.stdout.take() {
        let _ = o.read_to_string(&mut out);
    }
    if let Some(mut e) = child.stderr.take() {
        let _ = e.read_to_string(&mut out);
    }
    Ok(strip_ansi(&out))
}

fn simple(args: &[&str], success: &str, ok: &str, fail: &str) -> Result<String, String> {
    let out = run_once(args, Duration::from_secs(20))?;
    debug!("bluetoothctl {}: {}", args.join(" "), out.trim());
    if out.contains(success) { Ok(ok.into()) } else { Err(format!("{fail}{}", reason(&out))) }
}

/// The interesting part of a bluetoothctl failure, for the message.
fn reason(out: &str) -> String {
    out.lines()
        .map(str::trim)
        .find(|l| l.starts_with("Failed") || l.contains("not available") || l.contains("org.bluez.Error"))
        .map(|l| format!(" ({l})"))
        .unwrap_or_default()
}

/// Read the adapter's state and every known device into the view.
fn refresh(view: &Arc<Mutex<BtView>>) -> Result<(), String> {
    let show = run_once(&["show"], Duration::from_secs(5))?;
    let adapter = !show.contains("No default controller available") && show.contains("Controller ");
    let powered = show.lines().any(|l| l.trim() == "Powered: yes");
    let mut paired = Vec::new();
    let mut others = Vec::new();
    if adapter {
        let list = run_once(&["devices"], Duration::from_secs(5))?;
        for (mac, name) in parse_devices(&list) {
            let info = run_once(&["info", &mac], Duration::from_secs(5)).ok();
            let mut d = info.as_deref().and_then(parse_info).unwrap_or_default();
            if d.mac.is_empty() {
                d.mac = mac.clone();
            }
            if d.name.is_empty() {
                d.name = name;
            }
            if d.paired { paired.push(d) } else { others.push(d) }
        }
    }
    if let Ok(mut v) = view.lock() {
        v.adapter = adapter;
        v.powered = powered;
        v.paired = paired;
        // keep the last scan's results that are still known
        let keep: Vec<String> = v.found.iter().map(|d| d.mac.clone()).collect();
        v.found = others.into_iter().filter(|d| keep.iter().any(|m| m.eq_ignore_ascii_case(&d.mac))).collect();
        v.refreshed_at = Some(Instant::now());
    }
    if adapter { Ok(()) } else { Err("No Bluetooth adapter found (is BlueZ running? sudo systemctl status bluetooth)".into()) }
}

/// An interactive bluetoothctl, for jobs that need several steps in one session
/// (scanning, and pairing a device found by that same scan).
struct Session {
    child: std::process::Child,
    stdin: std::process::ChildStdin,
    lines: mpsc::Receiver<String>,
    log: Vec<String>,
}

impl Session {
    fn open() -> Result<Session, String> {
        use std::io::Read;
        let mut child = std::process::Command::new("bluetoothctl")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|e| format!("bluetoothctl: {e}"))?;
        let stdin = child.stdin.take().ok_or("bluetoothctl: no stdin")?;
        let mut stdout = child.stdout.take().ok_or("bluetoothctl: no stdout")?;
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("bluetoothctl-out".into())
            .spawn(move || {
                // prompts don't end in newlines, so split on both \n and \r
                let mut buf = [0u8; 4096];
                let mut acc = String::new();
                while let Ok(n) = stdout.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    acc.push_str(&String::from_utf8_lossy(&buf[..n]));
                    while let Some(i) = acc.find(['\n', '\r']) {
                        let line = strip_ansi(&acc[..i]);
                        acc.drain(..=i);
                        let line = strip_prompt(&line).trim().to_string();
                        if !line.is_empty() && tx.send(line).is_err() {
                            return;
                        }
                    }
                }
            })
            .map_err(|e| format!("bluetoothctl: {e}"))?;
        Ok(Session { child, stdin, lines: rx, log: Vec::new() })
    }

    fn send(&mut self, cmd: &str) {
        use std::io::Write;
        debug!("bluetoothctl> {cmd}");
        let _ = writeln!(self.stdin, "{cmd}");
        let _ = self.stdin.flush();
    }

    /// Read lines until `pick` returns Some, or `timeout` passes (None).
    fn wait<T>(&mut self, timeout: Duration, mut pick: impl FnMut(&str) -> Option<T>) -> Option<T> {
        let end = Instant::now() + timeout;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            match self.lines.recv_timeout(left) {
                Ok(line) => {
                    debug!("bluetoothctl< {line}");
                    let r = pick(&line);
                    self.log.push(line);
                    if r.is_some() {
                        return r;
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => return None,
                Err(mpsc::RecvTimeoutError::Disconnected) => return None,
            }
        }
    }

    fn close(mut self) {
        self.send("quit");
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(2) {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Scan for `secs` seconds; controllers found (and other devices) go into `found`.
fn scan(view: &Arc<Mutex<BtView>>, secs: u64) -> Result<String, String> {
    let mut s = Session::open()?;
    s.send("power on");
    s.send("scan on");
    let mut seen: BTreeMap<String, String> = BTreeMap::new();
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        let left = end.saturating_duration_since(Instant::now());
        let _ = s.wait(left, |l| {
            if let Some((mac, name)) = parse_event_device(l) {
                let e = seen.entry(mac).or_default();
                if !name.is_empty() && !looks_like_mac(&name) {
                    *e = name;
                }
            }
            None::<()>
        });
    }
    s.send("scan off");
    let _ = s.wait(Duration::from_millis(500), |_| None::<()>);
    s.close();
    // details for each, while BlueZ still remembers them (unpaired devices fade after ~30 s)
    let mut found = Vec::new();
    for (mac, name) in &seen {
        let mut d = run_once(&["info", mac], Duration::from_secs(5)).ok().as_deref().and_then(parse_info).unwrap_or_default();
        if d.mac.is_empty() {
            d.mac = mac.clone();
        }
        if d.name.is_empty() {
            d.name = if name.is_empty() { mac.clone() } else { name.clone() };
        }
        if !d.paired {
            found.push(d);
        }
    }
    let controllers = found.iter().filter(|d| d.is_controller()).count();
    if let Ok(mut v) = view.lock() {
        v.found = found;
        v.scanned_at = Some(Instant::now());
    }
    Ok(match controllers {
        0 => "No controllers found. Put the controller in pairing mode (see the tips) and scan again.".into(),
        1 => "Found 1 controller. Press Pair next to it.".into(),
        n => format!("Found {n} controllers. Press Pair next to yours."),
    })
}

/// Pair, trust and connect a controller, in one session so a freshly found device is
/// still known to BlueZ.
fn pair(mac: &str, name: &str) -> Result<String, String> {
    let mut s = Session::open()?;
    s.send("power on");
    s.send("agent NoInputNoOutput");
    s.send("default-agent");
    // make sure BlueZ can see it (it may have been forgotten since the scan)
    s.send("scan on");
    let upper = mac.to_ascii_uppercase();
    let _ = s.wait(Duration::from_secs(12), |l| (parse_event_device(l).is_some_and(|(m, _)| m == upper)).then_some(()));
    s.send("scan off");
    s.send(&format!("pair {mac}"));
    let paired = s.wait(Duration::from_secs(30), |l| {
        if l.contains("Pairing successful") || l.contains("AlreadyExists") || l.contains("Paired: yes") {
            Some(Ok(()))
        } else if l.contains("Failed to pair") || l.contains("not available") {
            Some(Err(l.to_string()))
        } else {
            None
        }
    });
    let result = match paired {
        Some(Ok(())) => {
            s.send(&format!("trust {mac}"));
            let _ = s.wait(Duration::from_secs(5), |l| (l.contains("trust succeeded") || l.contains("Trusted: yes")).then_some(()));
            s.send(&format!("connect {mac}"));
            let connected = s.wait(Duration::from_secs(15), |l| {
                if l.contains("Connection successful") || l.contains("Connected: yes") {
                    Some(true)
                } else if l.contains("Failed to connect") {
                    Some(false)
                } else {
                    None
                }
            });
            if connected == Some(true) {
                Ok(format!("Paired {name}. It will reconnect by itself whenever it's switched on."))
            } else {
                Ok(format!("Paired {name}. Press its home button to connect."))
            }
        }
        Some(Err(line)) => Err(format!("Couldn't pair {name} ({line}). Put it back in pairing mode and try again.")),
        None => Err(format!("{name} didn't answer. Put it in pairing mode (see the tips), then press Pair within a few seconds.")),
    };
    s.close();
    result
}

// --- parsing (pure, tested) ------------------------------------------------------------

/// Remove terminal colour codes and other escape sequences.
pub fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                // CSI: parameters then a final byte in @..~
                for c2 in chars.by_ref() {
                    if ('@'..='~').contains(&c2) {
                        break;
                    }
                }
            }
            continue;
        }
        if c == '\u{1}' || c == '\u{2}' {
            continue; // readline prompt markers
        }
        out.push(c);
    }
    out
}

/// Drop a leading "[bluetooth]# " / "[Xbox Wireless Controller]> " prompt.
fn strip_prompt(line: &str) -> &str {
    let t = line.trim_start();
    if t.starts_with('[') {
        if let Some(i) = t.find("]# ").or_else(|| t.find("]> ")) {
            let inner = &t[1..i];
            // keep event lines like "[NEW] Device ..." / "[CHG] ..." / "[DEL] ..."
            if !matches!(inner, "NEW" | "CHG" | "DEL") {
                return &t[i + 3..];
            }
        }
    }
    t
}

/// "AA:BB:CC:DD:EE:FF", hex, six bytes.
pub fn valid_mac(s: &str) -> bool {
    let parts: Vec<&str> = s.split(':').collect();
    parts.len() == 6 && parts.iter().all(|p| p.len() == 2 && p.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Unnamed devices show their address with dashes or colons as their "name".
fn looks_like_mac(s: &str) -> bool {
    valid_mac(&s.replace('-', ":"))
}

/// `bluetoothctl devices`: lines "Device AA:BB:CC:DD:EE:FF Some Name".
pub fn parse_devices(out: &str) -> Vec<(String, String)> {
    out.lines()
        .filter_map(|l| {
            let l = strip_prompt(&strip_ansi(l)).trim().to_string();
            let rest = l.strip_prefix("Device ")?;
            let (mac, name) = rest.split_once(' ').unwrap_or((rest, ""));
            valid_mac(mac).then(|| (mac.to_ascii_uppercase(), name.trim().to_string()))
        })
        .collect()
}

/// Scan events: "[NEW] Device MAC Name" or "[CHG] Device MAC Name: New name"
/// (other [CHG] lines, like RSSI, still say the device is there).
pub fn parse_event_device(line: &str) -> Option<(String, String)> {
    let l = strip_ansi(line);
    let l = l.trim();
    let rest = l.strip_prefix("[NEW] Device ").or_else(|| l.strip_prefix("[CHG] Device "))?;
    let (mac, tail) = rest.split_once(' ').unwrap_or((rest, ""));
    if !valid_mac(mac) {
        return None;
    }
    let name = if l.starts_with("[NEW]") {
        tail.trim().to_string()
    } else if let Some(n) = tail.trim().strip_prefix("Name: ").or_else(|| tail.trim().strip_prefix("Alias: ")) {
        n.trim().to_string()
    } else {
        String::new()
    };
    Some((mac.to_ascii_uppercase(), name))
}

/// `bluetoothctl info MAC`.
pub fn parse_info(out: &str) -> Option<BtDevice> {
    let mut d = BtDevice::default();
    let mut any = false;
    for raw in out.lines() {
        let line = strip_prompt(&strip_ansi(raw)).trim().to_string();
        if let Some(rest) = line.strip_prefix("Device ") {
            let mac = rest.split_whitespace().next().unwrap_or("");
            if valid_mac(mac) {
                d.mac = mac.to_ascii_uppercase();
                any = true;
            }
            continue;
        }
        let Some((k, v)) = line.split_once(':') else { continue };
        let v = v.trim();
        match k.trim() {
            "Name" => d.name = v.to_string(),
            "Alias" if d.name.is_empty() => d.name = v.to_string(),
            "Paired" | "Bonded" if v == "yes" => d.paired = true,
            "Trusted" => d.trusted = v == "yes",
            "Connected" => d.connected = v == "yes",
            "Icon" => d.icon = v.to_string(),
            "Class" => d.class = parse_hex(v),
            "Appearance" => d.appearance = parse_hex(v),
            "Battery Percentage" => {
                // "0x64 (100)"
                d.battery = v
                    .split_once('(')
                    .and_then(|(_, b)| b.trim_end_matches(')').trim().parse::<u8>().ok())
                    .or_else(|| parse_hex(v).map(|x| x.min(100) as u8));
            }
            _ => {}
        }
    }
    (any || !d.name.is_empty()).then_some(d)
}

fn parse_hex(v: &str) -> Option<u32> {
    let h = v.split_whitespace().next()?.trim_start_matches("0x");
    u32::from_str_radix(h, 16).ok()
}

/// Is this a game controller? BlueZ's icon, the Bluetooth class (peripheral: gamepad or
/// joystick), the LE appearance (gamepad 0x03C4, joystick 0x03C3), or a known name.
pub fn is_controller(name: &str, icon: &str, class: Option<u32>, appearance: Option<u32>) -> bool {
    if icon == "input-gaming" {
        return true;
    }
    if let Some(c) = class {
        let major = (c >> 8) & 0x1f;
        let minor = (c >> 2) & 0x0f; // the low bits of the peripheral minor class
        if major == 0x05 && (minor == 0x01 || minor == 0x02) {
            return true;
        }
    }
    if matches!(appearance, Some(0x03C3) | Some(0x03C4)) {
        return true;
    }
    let n = name.to_ascii_lowercase();
    ["xbox", "dualshock", "dualsense", "wireless controller", "pro controller", "8bitdo", "joy-con", "gamepad", "game controller", "stadia", "steam controller"]
        .iter()
        .any(|k| n.contains(k))
}

#[cfg(test)]
mod tests {
    use super::*;

    const INFO_XBOX: &str = "Device 98:B6:E9:12:34:56 (public)\n\tName: Xbox Wireless Controller\n\tAlias: Xbox Wireless Controller\n\tAppearance: 0x03c4 (964)\n\tIcon: input-gaming\n\tPaired: yes\n\tBonded: yes\n\tTrusted: yes\n\tBlocked: no\n\tConnected: yes\n\tLegacyPairing: no\n\tUUID: Human Interface Device    (00001812-0000-1000-8000-00805f9b34fb)\n\tModalias: usb:v045Ep0B13d0509\n\tBattery Percentage: 0x5a (90)\n";
    const INFO_DS4: &str = "\u{1b}[0;94m[bluetooth]\u{1b}[0m# Device 1C:A0:B8:AA:BB:CC (public)\n\tName: Wireless Controller\n\tAlias: Wireless Controller\n\tClass: 0x00002508\n\tIcon: input-gaming\n\tPaired: no\n\tTrusted: no\n\tConnected: no\n";
    const INFO_SPEAKER: &str = "Device 00:11:22:33:44:55 (public)\n\tName: Kitchen Speaker\n\tClass: 0x00240414\n\tIcon: audio-card\n\tPaired: no\n";

    #[test]
    fn validates_macs() {
        assert!(valid_mac("98:B6:E9:12:34:56"));
        assert!(valid_mac("98:b6:e9:12:34:5f"));
        for bad in ["", "98:B6:E9:12:34", "98:B6:E9:12:34:56:00", "98-B6-E9-12-34-56", "98:B6:E9:12:34:5G", "98:B6:E9:12:34:56; reboot", "--help"] {
            assert!(!valid_mac(bad), "{bad}");
        }
    }

    #[test]
    fn strips_colour_and_prompts() {
        assert_eq!(strip_ansi("\u{1b}[0;92mNEW\u{1b}[0m Device"), "NEW Device");
        assert_eq!(strip_prompt("[bluetooth]# Changing power on succeeded"), "Changing power on succeeded");
        assert_eq!(strip_prompt("[Xbox Wireless Controller]> trust succeeded"), "trust succeeded");
        assert_eq!(strip_prompt("[NEW] Device AA:BB:CC:DD:EE:FF Pad"), "[NEW] Device AA:BB:CC:DD:EE:FF Pad");
    }

    #[test]
    fn parses_device_lists() {
        let out = "Device 98:B6:E9:12:34:56 Xbox Wireless Controller\nDevice 1c:a0:b8:aa:bb:cc Wireless Controller\nnot a device\nDevice ZZ:00:00:00:00:00 Bad\n";
        assert_eq!(
            parse_devices(out),
            vec![
                ("98:B6:E9:12:34:56".into(), "Xbox Wireless Controller".into()),
                ("1C:A0:B8:AA:BB:CC".into(), "Wireless Controller".into())
            ]
        );
    }

    #[test]
    fn parses_scan_events() {
        assert_eq!(
            parse_event_device("\u{1b}[0;92m[NEW]\u{1b}[0m Device E4:17:D8:01:02:03 8BitDo Pro 2"),
            Some(("E4:17:D8:01:02:03".into(), "8BitDo Pro 2".into()))
        );
        assert_eq!(parse_event_device("[CHG] Device E4:17:D8:01:02:03 RSSI: -60"), Some(("E4:17:D8:01:02:03".into(), String::new())));
        assert_eq!(parse_event_device("[CHG] Device E4:17:D8:01:02:03 Name: Pro Controller"), Some(("E4:17:D8:01:02:03".into(), "Pro Controller".into())));
        assert_eq!(parse_event_device("[CHG] Controller B8:27:EB:00:00:00 Discovering: yes"), None);
        assert_eq!(parse_event_device("Discovery started"), None);
    }

    #[test]
    fn parses_info() {
        let x = parse_info(INFO_XBOX).unwrap();
        assert_eq!(x.mac, "98:B6:E9:12:34:56");
        assert_eq!(x.name, "Xbox Wireless Controller");
        assert!(x.paired && x.trusted && x.connected);
        assert_eq!(x.battery, Some(90));
        assert_eq!(x.appearance, Some(0x03c4));
        assert!(x.is_controller());

        let d = parse_info(INFO_DS4).unwrap();
        assert_eq!(d.mac, "1C:A0:B8:AA:BB:CC");
        assert!(!d.paired && !d.connected);
        assert_eq!(d.class, Some(0x2508));
        assert!(d.is_controller());

        let s = parse_info(INFO_SPEAKER).unwrap();
        assert!(!s.is_controller());
    }

    #[test]
    fn spots_controllers() {
        // by class: peripheral (0x05), gamepad (0x08) or joystick (0x04)
        assert!(is_controller("", "", Some(0x0508), None));
        assert!(is_controller("", "", Some(0x0504), None));
        assert!(!is_controller("", "", Some(0x0540), None)); // keyboard
        assert!(!is_controller("", "", Some(0x0580), None)); // mouse
        // by LE appearance, icon and name
        assert!(is_controller("", "", None, Some(0x03C4)));
        assert!(is_controller("", "input-gaming", None, None));
        for n in ["DualSense Wireless Controller", "Pro Controller", "Joy-Con (L)", "8BitDo SN30 Pro", "Xbox Wireless Controller"] {
            assert!(is_controller(n, "", None, None), "{n}");
        }
        assert!(!is_controller("Kitchen Speaker", "audio-card", Some(0x240414), None));
    }

    #[test]
    fn submit_rejects_bad_input_without_bluez() {
        // a Bluetooth with no worker: validation happens before anything is queued
        let (tx, _rx) = mpsc::channel();
        let bt = Bluetooth { view: Arc::new(Mutex::new(BtView::default())), jobs: Mutex::new(tx) };
        assert!(bt.submit(Job::Pair("98:B6:E9:12:34:56 && reboot".into())).is_err());
        assert!(bt.submit(Job::Scan(500)).is_err());
        assert!(bt.submit(Job::Pair("98:B6:E9:12:34:56".into())).is_ok());
        // now busy: a second job is refused, a refresh quietly dropped
        assert!(bt.submit(Job::Forget("98:B6:E9:12:34:56".into())).is_err());
        assert!(bt.submit(Job::Refresh).is_ok());
    }
}
