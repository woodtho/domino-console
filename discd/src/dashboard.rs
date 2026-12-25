//! The parent dashboard: a web page for a phone or laptop on the home Wi-Fi.
//!
//! Pages: Today (who's playing, time left, quick minutes, stop for today, play a game on
//! the TV from the phone, the TV's input (Domino / other HDMI devices / off), new tags),
//! Players, Discs, History (charts and tables of past play, CSV export), Saves (every save
//! file, downloads, a full backup and restore) and System (version, disk, temperature,
//! hardware, PIN).
//!
//! A small HTTP/1.1 server on plain std::net (no web framework): its own thread, one request
//! per connection, strict size limits and timeouts. Pages are server-rendered HTML with POST
//! forms, so everything works without JavaScript; a few lines of script only refresh the
//! clock. All user text is escaped. POSTs must come from the same origin. An optional PIN
//! (`dashboard_pin` in discd.toml) gives a session cookie after a form login.
//!
//! The Session stays on the main thread: the dashboard reads a Snapshot the main loop
//! refreshes about once a second, and sends Commands over a channel; the main loop applies
//! each one and replies with a message for the parent. Read-only things (history, the list
//! of saves, downloads) are read straight from the data folder by this thread.

use crate::console::{Animal, Disc, Player};
use crate::history::{self, Entry};
use crate::session::{Command, Phase, Snapshot, TagKind};
use crate::zip::ZipWriter;
use log::{info, warn};
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MAX_HEADER: usize = 8 * 1024;
const MAX_BODY: usize = 16 * 1024;
/// a backup upload (POST /restore) may be this big
const MAX_UPLOAD: usize = 64 * 1024 * 1024;
/// a game upload (POST /games/upload): PlayStation CHDs run to several hundred MB
const MAX_GAME_UPLOAD: usize = 1024 * 1024 * 1024;
const MAX_CONNECTIONS: usize = 16;
const IO_TIMEOUT: Duration = Duration::from_secs(10);
const REPLY_TIMEOUT: Duration = Duration::from_secs(4);
const RESTORE_TIMEOUT: Duration = Duration::from_secs(90);
const COOKIE: &str = "dc_session";
const VERSION: &str = env!("CARGO_PKG_VERSION");

static FONT: &[u8] = include_bytes!("../assets/Nunito-ExtraBold.ttf");

/// Where the dashboard finds the data it reads directly.
#[derive(Clone)]
pub struct Paths {
    pub data_dir: PathBuf,
    pub saves_dir: PathBuf,
    pub games_dir: PathBuf,
    pub cores_dir: PathBuf,
}

/// A command from the dashboard, with a channel for the main loop's answer.
pub struct Request {
    pub cmd: Command,
    pub reply: Sender<Result<String, String>>,
}

/// The main loop's side: refresh `snapshot`, drain `requests`.
pub struct Dashboard {
    pub snapshot: Arc<Mutex<Snapshot>>,
    pub requests: Receiver<Request>,
}

struct Shared {
    snapshot: Arc<Mutex<Snapshot>>,
    tx: Mutex<Sender<Request>>,
    pin: Mutex<Option<String>>,
    token: Mutex<String>,
    active: AtomicUsize,
    paths: Paths,
    started: Instant,
    /// the home screen's settings and the weather (changed here, read by the main loop)
    home: Arc<crate::weather::Home>,
    /// connected controllers and Bluetooth pairing
    controllers: Arc<crate::controllers::Controllers>,
}

impl Shared {
    fn pin(&self) -> Option<String> {
        self.pin.lock().map(|p| p.clone()).unwrap_or(None)
    }
    fn token(&self) -> String {
        self.token.lock().map(|t| t.clone()).unwrap_or_default()
    }
}

/// Start the dashboard on `port` (all interfaces). None if the port can't be opened.
pub fn start(
    port: u16,
    pin: Option<String>,
    initial: Snapshot,
    paths: Paths,
    home: Arc<crate::weather::Home>,
    controllers: Arc<crate::controllers::Controllers>,
) -> Option<Dashboard> {
    let listener = match TcpListener::bind(("0.0.0.0", port)) {
        Ok(l) => l,
        Err(e) => {
            warn!("parent dashboard: can't listen on port {port}: {e}");
            return None;
        }
    };
    let snapshot = Arc::new(Mutex::new(initial));
    let (tx, rx) = mpsc::channel();
    let token = random_hex(pin.as_deref().unwrap_or(""));
    info!("parent dashboard on http://<this console's address>:{port}/{}", if pin.is_some() { " (PIN required)" } else { "" });
    let shared = Arc::new(Shared {
        snapshot: snapshot.clone(),
        tx: Mutex::new(tx),
        pin: Mutex::new(pin),
        token: Mutex::new(token),
        active: AtomicUsize::new(0),
        paths,
        started: Instant::now(),
        home,
        controllers,
    });
    std::thread::Builder::new()
        .name("dashboard".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                if shared.active.load(Ordering::SeqCst) >= MAX_CONNECTIONS {
                    continue; // dropped: too busy
                }
                shared.active.fetch_add(1, Ordering::SeqCst);
                let sh = shared.clone();
                let spawned = std::thread::Builder::new().name("dashboard-conn".into()).spawn(move || {
                    handle(stream, &sh);
                    sh.active.fetch_sub(1, Ordering::SeqCst);
                });
                if spawned.is_err() {
                    shared.active.fetch_sub(1, Ordering::SeqCst);
                }
            }
        })
        .ok()?;
    Some(Dashboard { snapshot, requests: rx })
}

/// 32 random hex digits (per-boot cookie values, upload file names).
fn random_hex(seed: &str) -> String {
    let mut out = String::new();
    for salt in 0..2u8 {
        let mut h = RandomState::new().build_hasher();
        h.write(seed.as_bytes());
        h.write_u8(salt);
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
        out += &format!("{:016x}", h.finish());
    }
    out
}

// --- HTTP ---------------------------------------------------------------------------

#[derive(Debug, PartialEq)]
pub struct HttpRequest {
    pub method: String,
    pub path: String,
    pub query: String,
    /// names lower-cased
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// a large upload, streamed to this temp file instead of `body`
    pub upload: Option<PathBuf>,
}

impl HttpRequest {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
    fn cookie(&self, name: &str) -> Option<&str> {
        self.header("cookie")?.split(';').filter_map(|c| c.trim().split_once('=')).find(|(k, _)| *k == name).map(|(_, v)| v)
    }
}

#[derive(Debug, PartialEq)]
pub enum HttpError {
    Malformed,
    TooLarge,
    Io,
    /// a large upload refused before any of it was stored (not logged in, no room...)
    Refused(String),
}

/// Checks a large upload before its body is read: path, headers, declared length.
pub type UploadGate<'a> = &'a dyn Fn(&str, &[(String, String)], usize) -> Result<(), String>;

/// The uploads that are streamed to disk, and how big each may be.
fn upload_limit(method: &str, path: &str) -> Option<usize> {
    match (method, path) {
        ("POST", "/restore") => Some(MAX_UPLOAD),
        ("POST", "/games/upload") => Some(MAX_GAME_UPLOAD),
        _ => None,
    }
}

/// Read one request: headers up to MAX_HEADER bytes, a body up to MAX_BODY bytes.
#[cfg(test)]
pub fn read_request(r: &mut impl Read) -> Result<HttpRequest, HttpError> {
    read_request_with(r, None)
}

/// As read_request; with `upload`, a backup restore or game upload may be large: its body
/// is streamed to a temporary file in that folder (never held in memory), and only after
/// the gate has accepted the request.
fn read_request_with(r: &mut impl Read, upload: Option<(&Path, UploadGate)>) -> Result<HttpRequest, HttpError> {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 16 * 1024];
    let head_end = loop {
        if let Some(i) = find(&buf, b"\r\n\r\n") {
            break i;
        }
        if buf.len() > MAX_HEADER {
            return Err(HttpError::TooLarge);
        }
        let n = r.read(&mut chunk[..1024]).map_err(|_| HttpError::Io)?;
        if n == 0 {
            return Err(if buf.is_empty() { HttpError::Io } else { HttpError::Malformed });
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    if head_end > MAX_HEADER {
        return Err(HttpError::TooLarge);
    }
    let head = std::str::from_utf8(&buf[..head_end]).map_err(|_| HttpError::Malformed)?;
    let mut lines = head.split("\r\n");
    let mut first = lines.next().ok_or(HttpError::Malformed)?.split(' ');
    let (method, target, version) = (first.next(), first.next(), first.next());
    let (Some(method), Some(target), Some(version)) = (method, target, version) else { return Err(HttpError::Malformed) };
    if first.next().is_some() || !version.starts_with("HTTP/1.") || !target.starts_with('/') || method.is_empty() {
        return Err(HttpError::Malformed);
    }
    if !method.chars().all(|c| c.is_ascii_uppercase()) {
        return Err(HttpError::Malformed);
    }
    let mut headers = Vec::new();
    for line in lines {
        let (k, v) = line.split_once(':').ok_or(HttpError::Malformed)?;
        if k.is_empty() || k.contains(' ') {
            return Err(HttpError::Malformed);
        }
        headers.push((k.to_ascii_lowercase(), v.trim().to_string()));
        if headers.len() > 64 {
            return Err(HttpError::TooLarge);
        }
    }
    let len = match headers.iter().find(|(k, _)| k == "content-length") {
        Some((_, v)) => v.parse::<usize>().map_err(|_| HttpError::Malformed)?,
        None => 0,
    };
    if headers.iter().any(|(k, _)| k == "transfer-encoding") {
        return Err(HttpError::Malformed); // chunked uploads aren't needed here
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let stream_limit = upload.and(upload_limit(method, path));
    let limit = stream_limit.unwrap_or(MAX_BODY);
    if len > limit {
        return Err(HttpError::TooLarge);
    }
    let rest = &buf[head_end + 4..];
    if let (Some((dir, gate)), Some(_)) = (upload, stream_limit) {
        gate(path, &headers, len).map_err(HttpError::Refused)?;
        let file = dir.join(format!(".upload-{}.part", random_hex("upload")));
        let res = (|| -> Result<(), HttpError> {
            let mut f = std::fs::File::create(&file).map_err(|_| HttpError::Io)?;
            let mut got = rest.len().min(len);
            f.write_all(&rest[..got]).map_err(|_| HttpError::Io)?;
            while got < len {
                let want = (len - got).min(chunk.len());
                let n = r.read(&mut chunk[..want]).map_err(|_| HttpError::Io)?;
                if n == 0 {
                    return Err(HttpError::Malformed);
                }
                f.write_all(&chunk[..n]).map_err(|_| HttpError::Io)?;
                got += n;
            }
            Ok(())
        })();
        if let Err(e) = res {
            let _ = std::fs::remove_file(&file);
            return Err(e);
        }
        return Ok(HttpRequest { method: method.into(), path: path.into(), query: query.into(), headers, body: vec![], upload: Some(file) });
    }
    let mut body = rest.to_vec();
    while body.len() < len {
        let n = r.read(&mut chunk[..1024]).map_err(|_| HttpError::Io)?;
        if n == 0 {
            return Err(HttpError::Malformed);
        }
        body.extend_from_slice(&chunk[..n]);
    }
    body.truncate(len);
    Ok(HttpRequest { method: method.into(), path: path.into(), query: query.into(), headers, body, upload: None })
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// Decode `application/x-www-form-urlencoded` (also query strings).
pub fn parse_form(s: &str) -> Vec<(String, String)> {
    s.split('&')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (k, v) = p.split_once('=').unwrap_or((p, ""));
            (url_decode(k), url_decode(v))
        })
        .collect()
}

fn url_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                let hex = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok());
                match hex {
                    Some(v) => {
                        out.push(v);
                        i += 2;
                    }
                    None => out.push(b'%'),
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out += &format!("%{b:02X}"),
        }
    }
    out
}

/// One part of a `multipart/form-data` body, as a byte range of that body.
#[derive(Debug, PartialEq)]
pub struct Part {
    pub name: String,
    pub filename: Option<String>,
    pub start: usize,
    pub end: usize,
}

/// Split a `multipart/form-data` body (the restore upload) into its parts.
pub fn parse_multipart(body: &[u8], content_type: &str) -> Result<Vec<Part>, String> {
    let (kind, params) = content_type.split_once(';').ok_or("Not a file upload.")?;
    if !kind.trim().eq_ignore_ascii_case("multipart/form-data") {
        return Err("Not a file upload.".into());
    }
    let boundary = params
        .split(';')
        .filter_map(|p| p.trim().split_once('='))
        .find(|(k, _)| k.eq_ignore_ascii_case("boundary"))
        .map(|(_, v)| v.trim_matches('"').to_string())
        .filter(|b| !b.is_empty() && b.len() <= 200)
        .ok_or("The upload has no boundary.")?;
    let delim = format!("--{boundary}").into_bytes();
    let mut pos = find(body, &delim).ok_or("The upload is empty.")? + delim.len();
    let mut parts = Vec::new();
    loop {
        if body.get(pos..pos + 2) == Some(b"--") {
            return Ok(parts); // the closing delimiter
        }
        if body.get(pos..pos + 2) != Some(b"\r\n") {
            return Err("The upload is damaged.".into());
        }
        pos += 2;
        let head_end = find(&body[pos..], b"\r\n\r\n").ok_or("The upload is damaged.")? + pos;
        let head = String::from_utf8_lossy(&body[pos..head_end]).into_owned();
        let start = head_end + 4;
        let mut close = b"\r\n".to_vec();
        close.extend_from_slice(&delim);
        let end = find(&body[start..], &close).ok_or("The upload is incomplete.")? + start;
        let mut name = None;
        let mut filename = None;
        for line in head.split("\r\n") {
            let Some((k, v)) = line.split_once(':') else { continue };
            if !k.trim().eq_ignore_ascii_case("content-disposition") {
                continue;
            }
            for p in v.split(';').skip(1) {
                if let Some((pk, pv)) = p.trim().split_once('=') {
                    let pv = pv.trim().trim_matches('"').to_string();
                    match pk.trim() {
                        "name" => name = Some(pv),
                        "filename" => filename = Some(pv),
                        _ => {}
                    }
                }
            }
        }
        parts.push(Part { name: name.ok_or("The upload is damaged.")?, filename, start, end });
        if parts.len() > 16 {
            return Err("Too many fields in the upload.".into());
        }
        pos = end + close.len();
    }
}

/// Escape text for HTML (element content and quoted attributes).
pub fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out += "&amp;",
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            '"' => out += "&quot;",
            '\'' => out += "&#39;",
            c => out.push(c),
        }
    }
    out
}

fn json_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out += "\\\"",
            '\\' => out += "\\\\",
            '<' => out += "\\u003c",
            c if (c as u32) < 0x20 => out += &format!("\\u{:04x}", c as u32),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A file name that's safe in a Content-Disposition header.
fn safe_filename(s: &str) -> String {
    let f: String = s.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' }).collect();
    let f = f.trim_start_matches('.').to_string();
    if f.is_empty() { "download".into() } else { f.chars().take(120).collect() }
}

/// One folder or file name inside the saves folder, with nothing that leads elsewhere.
fn plain_name(n: &str) -> bool {
    !n.is_empty() && n.len() <= 128 && !n.starts_with('.') && !n.chars().any(|c| c.is_control() || r#"/\:*?"<>|"#.contains(c))
}

struct Response {
    status: &'static str,
    content_type: &'static str,
    body: Vec<u8>,
    extra: Vec<String>,
}

impl Response {
    fn html(body: String) -> Response {
        Response { status: "200 OK", content_type: "text/html; charset=utf-8", body: body.into_bytes(), extra: vec![] }
    }
    fn text(status: &'static str, msg: &str) -> Response {
        Response { status, content_type: "text/plain; charset=utf-8", body: msg.as_bytes().to_vec(), extra: vec![] }
    }
    fn redirect(to: &str) -> Response {
        Response { status: "303 See Other", content_type: "text/plain", body: vec![], extra: vec![format!("Location: {to}")] }
    }
    fn download(body: Vec<u8>, content_type: &'static str, filename: &str) -> Response {
        Response {
            status: "200 OK",
            content_type,
            body,
            extra: vec![format!("Content-Disposition: attachment; filename=\"{}\"", safe_filename(filename))],
        }
    }
}

fn write_response(stream: &mut TcpStream, r: &Response, head_only: bool) {
    // pages are never cached; fonts and covers say how long they keep
    let own_cache = r.extra.iter().any(|h| h.to_ascii_lowercase().starts_with("cache-control:"));
    let mut head = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\
         {}X-Frame-Options: DENY\r\nX-Content-Type-Options: nosniff\r\n\
         Referrer-Policy: same-origin\r\n\
         Content-Security-Policy: default-src 'self'; style-src 'self' 'unsafe-inline'; script-src 'self' 'unsafe-inline'; img-src 'self' data:; form-action 'self'; frame-ancestors 'none'\r\n",
        r.status,
        r.content_type,
        r.body.len(),
        if own_cache { "" } else { "Cache-Control: no-store\r\n" },
    );
    for h in &r.extra {
        head += h;
        head += "\r\n";
    }
    head += "\r\n";
    let _ = stream.write_all(head.as_bytes());
    if !head_only {
        let _ = stream.write_all(&r.body);
    }
    let _ = stream.flush();
}

fn handle(mut stream: TcpStream, sh: &Shared) {
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
    let gate = |path: &str, headers: &[(String, String)], len: usize| upload_gate(sh, path, headers, len);
    let resp = match read_request_with(&mut stream, Some((&sh.paths.data_dir, &gate))) {
        Ok(req) => {
            let head_only = req.method == "HEAD";
            let r = route(&req, sh);
            if let Some(f) = &req.upload {
                let _ = std::fs::remove_file(f);
            }
            write_response(&mut stream, &r, head_only);
            return;
        }
        Err(HttpError::TooLarge) => Response::text("413 Payload Too Large", "Too large."),
        Err(HttpError::Malformed) => Response::text("400 Bad Request", "Bad request."),
        Err(HttpError::Refused(m)) => Response::text("403 Forbidden", &m),
        Err(HttpError::Io) => return,
    };
    write_response(&mut stream, &resp, false);
}

/// Before a large upload is stored: logged in, sent from this console's own page, and
/// (for games) room on the card for twice its size.
fn upload_gate(sh: &Shared, path: &str, headers: &[(String, String)], len: usize) -> Result<(), String> {
    let probe = HttpRequest {
        method: "POST".into(),
        path: path.into(),
        query: String::new(),
        headers: headers.to_vec(),
        body: vec![],
        upload: None,
    };
    if !same_origin(&probe) {
        return Err("Forbidden.".into());
    }
    if !authed(&probe, sh) {
        return Err("Log in to the dashboard first.".into());
    }
    if path == "/games/upload" {
        if let Some((free, _)) = disk_space(&sh.paths.data_dir) {
            if free < 2 * len as u64 {
                return Err(format!(
                    "Not enough space on the console: {} free, and this upload needs {} (twice its size, to be safe).",
                    bytes_text(free),
                    bytes_text(2 * len as u64)
                ));
            }
        }
    }
    Ok(())
}

/// POSTs from another site (a page trying to change settings) are refused: when the
/// browser says where the form came from, it must be this console.
fn same_origin(req: &HttpRequest) -> bool {
    let Some(host) = req.header("host") else { return false };
    let from = req.header("origin").or_else(|| req.header("referer"));
    match from {
        None => true, // not a browser form (e.g. curl)
        Some(o) => {
            let rest = o.strip_prefix("http://").or_else(|| o.strip_prefix("https://")).unwrap_or("");
            let origin_host = rest.split('/').next().unwrap_or("");
            origin_host.eq_ignore_ascii_case(host)
        }
    }
}

fn authed(req: &HttpRequest, sh: &Shared) -> bool {
    sh.pin().is_none() || req.cookie(COOKIE).is_some_and(|c| constant_eq(c.as_bytes(), sh.token().as_bytes()))
}

fn constant_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// The pages a form may send the parent back to.
const PAGES: [&str; 7] = ["/", "/players", "/discs", "/controllers", "/history", "/saves", "/system"];

fn back_to(form: &[(String, String)]) -> &'static str {
    let b = field(form, "back");
    PAGES.iter().find(|p| **p == b).copied().unwrap_or("/")
}

fn with_msg(page: &str, key: &str, msg: &str) -> String {
    format!("{page}?{key}={}", url_encode(msg))
}

fn route(req: &HttpRequest, sh: &Shared) -> Response {
    let get = req.method == "GET" || req.method == "HEAD";
    match (get, req.path.as_str()) {
        (true, "/font.ttf") => {
            let mut r = Response { status: "200 OK", content_type: "font/ttf", body: FONT.to_vec(), extra: vec![] };
            r.extra.push("Cache-Control: max-age=86400".into());
            return r;
        }
        (true, "/login") => return Response::html(login_page(None)),
        (false, "/login") if req.method == "POST" => {
            if !same_origin(req) {
                return Response::text("403 Forbidden", "Forbidden.");
            }
            let form = parse_form(&String::from_utf8_lossy(&req.body));
            let pin = field(&form, "pin");
            return match sh.pin() {
                Some(p) if constant_eq(pin.trim().as_bytes(), p.trim().as_bytes()) => {
                    let mut r = Response::redirect("/");
                    r.extra.push(cookie_header(&sh.token()));
                    r
                }
                Some(_) => {
                    std::thread::sleep(Duration::from_secs(1)); // slow down guessing
                    Response::html(login_page(Some("That PIN isn't right.")))
                }
                None => Response::redirect("/"),
            };
        }
        _ => {}
    }
    if !authed(req, sh) {
        return if get { Response::redirect("/login") } else { Response::text("403 Forbidden", "Log in first.") };
    }
    let snap = sh.snapshot.lock().map(|s| s.clone()).unwrap_or_default();
    let q = parse_form(&req.query);
    let ok = opt(&q, "ok");
    let err = opt(&q, "err");
    let has_pin = sh.pin().is_some();
    match (get, req.path.as_str()) {
        (true, "/") => {
            let t = today().to_string();
            let mut todays: Vec<Entry> = history::read_all(&sh.paths.data_dir).into_iter().filter(|e| e.date == t).collect();
            todays.extend(snap.open_stretch.iter().filter(|e| e.date == t).cloned());
            let lib = Lib::load(&sh.paths.data_dir);
            Response::html(page_with(&snap, &lib, &todays, &weather_card(&sh.home), ok, err, has_pin))
        }
        (true, "/players") => Response::html(players_page(&snap, ok, err, has_pin)),
        (true, "/discs") => {
            let lib = Lib::load(&sh.paths.data_dir);
            Response::html(discs_page(&snap, &lib, &game_rows(&snap, &lib, &sh.paths.games_dir), ok, err, has_pin))
        }
        (true, "/cover") => cover_response(&sh.paths.data_dir, field(&q, "file")),
        (true, "/history") => {
            let all = history::read_all(&sh.paths.data_dir);
            Response::html(history_page(&snap, &all, opt(&q, "player"), ok, err, has_pin))
        }
        (true, "/saves") => Response::html(saves_page(&snap, &list_saves(&sh.paths.saves_dir), ok, err, has_pin)),
        (true, "/controllers") => {
            let bt = sh.controllers.bluetooth().map(|b| {
                b.refresh_if_older(Duration::from_secs(8));
                b.view()
            });
            let all = opt(&q, "all") == Some("1");
            Response::html(controllers_page(&snap, &sh.controllers.pads(), bt.as_ref(), all, ok, err, has_pin))
        }
        (true, "/system") => {
            let search = opt(&q, "place").map(|p| (p.to_string(), crate::weather::geocode(p)));
            Response::html(system_page(&snap, &system_info(sh), &home_section(&sh.home, search.as_ref()), ok, err, has_pin))
        }
        (true, "/api/status") => {
            let mut r = Response::html(status_json(&snap));
            r.content_type = "application/json";
            r
        }
        (true, "/download/history.csv") => {
            let body = std::fs::read(history::csv_path(&sh.paths.data_dir)).unwrap_or_else(|_| format!("{}\n", history::HEADER).into_bytes());
            Response::download(body, "text/csv; charset=utf-8", &format!("domino-history-{}.csv", history::now_local().0))
        }
        (true, "/download/backup.zip") => match backup_zip(&sh.paths) {
            Ok(z) => Response::download(z, "application/zip", &format!("domino-backup-{}.zip", history::now_local().0)),
            Err(e) => Response::redirect(&with_msg("/saves", "err", &format!("Couldn't make the backup: {e}"))),
        },
        (true, "/download/saves.zip") => {
            let player = field(&q, "player");
            if !plain_name(player) {
                return Response::text("404 Not Found", "No such player.");
            }
            match player_zip(&sh.paths.saves_dir, player) {
                Ok(z) => Response::download(z, "application/zip", &format!("{player}-saves-{}.zip", history::now_local().0)),
                Err(e) => Response::redirect(&with_msg("/saves", "err", &e)),
            }
        }
        (true, "/download/save") => {
            let (player, file) = (field(&q, "player"), field(&q, "file"));
            if !plain_name(player) || !plain_name(file) || !is_save_file(file) {
                return Response::text("404 Not Found", "No such save.");
            }
            match std::fs::read(sh.paths.saves_dir.join(player).join(file)) {
                Ok(b) => Response::download(b, "application/octet-stream", &format!("{player}-{file}")),
                Err(_) => Response::text("404 Not Found", "No such save."),
            }
        }
        (false, path) if req.method == "POST" => {
            if !same_origin(req) {
                return Response::text("403 Forbidden", "Forbidden.");
            }
            match path {
                "/logout" => {
                    let mut r = Response::redirect("/login");
                    r.extra.push(format!("Set-Cookie: {COOKIE}=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0"));
                    r
                }
                "/pin" => change_pin(req, sh),
                "/restore" => restore(req, sh),
                "/games/upload" => upload_games(req, sh, &snap),
                "/settings/location" => set_location(req, sh),
                "/settings/display" => set_display(req, sh),
                "/pad/identify" | "/pad/swap" | "/bt/scan" | "/bt/pair" | "/bt/connect" | "/bt/disconnect" | "/bt/forget" => controllers_post(path, req, sh),
                _ => {
                    let form = parse_form(&String::from_utf8_lossy(&req.body));
                    let back = back_to(&form);
                    match command_from_form(path, &form, &snap) {
                        Ok(cmd) => match send(sh, cmd, REPLY_TIMEOUT) {
                            Ok(m) => Response::redirect(&with_msg(back, "ok", &m)),
                            Err(m) => Response::redirect(&with_msg(back, "err", &m)),
                        },
                        Err(m) => Response::redirect(&with_msg(back, "err", &m)),
                    }
                }
            }
        }
        (true, _) => Response::text("404 Not Found", "Not found."),
        _ => Response::text("405 Method Not Allowed", "Method not allowed."),
    }
}

fn cookie_header(token: &str) -> String {
    format!("Set-Cookie: {COOKIE}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age=2592000")
}

/// Hand a command to the main loop and wait for its answer.
fn send(sh: &Shared, cmd: Command, timeout: Duration) -> Result<String, String> {
    let (rtx, rrx) = mpsc::channel();
    let sent = sh.tx.lock().map(|tx| tx.send(Request { cmd, reply: rtx }).is_ok()).unwrap_or(false);
    if !sent {
        return Err("The console isn't running.".into());
    }
    rrx.recv_timeout(timeout).unwrap_or_else(|_| Err("The console didn't answer. Try again.".into()))
}

/// POST /restore: a multipart upload of a backup zip plus a confirm box.
fn restore(req: &HttpRequest, sh: &Shared) -> Response {
    let fail = |m: &str| Response::redirect(&with_msg("/saves", "err", m));
    let Some(upload) = &req.upload else { return fail("Choose a backup file first.") };
    let Ok(body) = std::fs::read(upload) else { return fail("The upload couldn't be read.") };
    let parts = match parse_multipart(&body, req.header("content-type").unwrap_or("")) {
        Ok(p) => p,
        Err(m) => return fail(&m),
    };
    let text = |name: &str| parts.iter().find(|p| p.name == name).map(|p| String::from_utf8_lossy(&body[p.start..p.end]).into_owned());
    if text("confirm").as_deref() != Some("yes") {
        return fail("Tick the box to confirm the restore.");
    }
    let Some(file) = parts.iter().find(|p| p.name == "backup" && p.end > p.start) else { return fail("Choose a backup file first.") };
    let zip_path = sh.paths.data_dir.join(format!(".upload-{}.zip", random_hex("restore")));
    if std::fs::write(&zip_path, &body[file.start..file.end]).is_err() {
        return fail("The upload couldn't be saved.");
    }
    drop(body);
    let r = send(sh, Command::Restore { zip: zip_path.clone() }, RESTORE_TIMEOUT);
    let _ = std::fs::remove_file(&zip_path); // (the session removes it too)
    match r {
        Ok(m) => Response::redirect(&with_msg("/saves", "ok", &m)),
        Err(m) => fail(&m),
    }
}

/// POST /games/upload: one or more game files (multipart, already streamed to disk by the
/// time we get here), checked and then moved into data/games all together.
fn upload_games(req: &HttpRequest, sh: &Shared, snap: &Snapshot) -> Response {
    let fail = |m: &str| Response::redirect(&with_msg("/discs", "err", m));
    let Some(upload) = &req.upload else { return fail("Choose one or more game files first.") };
    let parts = match crate::games::scan_multipart_file(upload, req.header("content-type").unwrap_or("")) {
        Ok(p) => p,
        Err(m) => return fail(&m),
    };
    let overwrite = parts
        .iter()
        .find(|p| p.name == "overwrite" && p.filename.is_none())
        .and_then(|p| crate::games::part_text(upload, p, 16))
        .is_some_and(|v| v == "yes");
    let files: Vec<crate::games::FilePart> =
        parts.into_iter().filter(|p| p.name == "games" && p.filename.as_deref().is_some_and(|f| !f.is_empty())).collect();
    let existing: Vec<String> = std::fs::read_dir(&sh.paths.games_dir)
        .map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    let cores = sh.paths.cores_dir.clone();
    let playable = move |n: &str| crate::core_for(&cores, Path::new(n)).is_ok();
    let cue_text = |p: &crate::games::FilePart| crate::games::part_text(upload, p, 256 * 1024);
    let plan = match crate::games::plan_upload(&files, overwrite, &existing, snap.game.as_deref(), &playable, &cue_text) {
        Ok(p) => p,
        Err(m) => return fail(&m),
    };
    let (date, time) = crate::history::now_local();
    let trash = sh.paths.data_dir.join(".trash").join(format!("{date}_{}-replaced", time.replace(':', ""))).join("games");
    if let Err(m) = crate::games::install(upload, &plan, &sh.paths.games_dir, &trash) {
        return fail(&m);
    }
    let added: Vec<&str> = plan.iter().filter(|i| !i.name.to_ascii_lowercase().ends_with(".bin")).map(|i| i.name.as_str()).collect();
    info!("dashboard: added {}", added.join(", "));
    // look up their titles' details and box art in the background (needs the internet;
    // without it they show under their file names until `discd library` runs)
    let new_files: Vec<String> = added.iter().map(|s| s.to_string()).collect();
    let (data_dir, games_dir) = (sh.paths.data_dir.clone(), sh.paths.games_dir.clone());
    std::thread::spawn(move || match crate::metadata::update(&data_dir, &games_dir, Some(&new_files), overwrite) {
        Ok(r) => info!("game details: {} matched, {} covers, missing {:?}", r.matched, r.covers, r.missing),
        Err(e) => warn!("game details for the new games: {e:#}"),
    });
    let msg = format!(
        "Added {}: {}. Their covers and details appear in a minute. Put a new disc on the well and pick {} below.",
        if added.len() == 1 { "a game".to_string() } else { format!("{} games", added.len()) },
        added.iter().map(|n| game_title(n)).collect::<Vec<_>>().join(", "),
        if added.len() == 1 { "it" } else { "each one" }
    );
    Response::redirect(&with_msg("/discs", "ok", &msg))
}

/// POST /settings/location: use a place from the search, or clear it.
fn set_location(req: &HttpRequest, sh: &Shared) -> Response {
    let form = parse_form(&String::from_utf8_lossy(&req.body));
    let fail = |m: &str| Response::redirect(&with_msg("/system", "err", m));
    let mut settings = sh.home.settings();
    if field(&form, "clear") == "yes" {
        settings.location = None;
    } else {
        let name = field(&form, "name").trim();
        let lat: f64 = field(&form, "latitude").trim().parse().unwrap_or(f64::NAN);
        let lon: f64 = field(&form, "longitude").trim().parse().unwrap_or(f64::NAN);
        if name.is_empty() || name.chars().count() > 160 || !(lat.abs() <= 90.0) || !(lon.abs() <= 180.0) {
            return fail("That place couldn't be used. Search again.");
        }
        settings.location = Some(crate::weather::Place { name: name.to_string(), latitude: lat, longitude: lon });
    }
    let msg = match &settings.location {
        Some(p) => format!("The window now shows the weather in {}. It updates every 15 minutes.", p.name),
        None => "Location removed: the window shows an ordinary sky.".to_string(),
    };
    match sh.home.update(settings) {
        Ok(()) => Response::redirect(&with_msg("/system", "ok", &msg)),
        Err(e) => fail(&format!("Couldn't save the setting: {e}")),
    }
}

/// POST /settings/display: temperature units and the clock format.
fn set_display(req: &HttpRequest, sh: &Shared) -> Response {
    let form = parse_form(&String::from_utf8_lossy(&req.body));
    let mut settings = sh.home.settings();
    settings.units = if field(&form, "units") == "F" { "F".into() } else { "C".into() };
    settings.clock_24h = field(&form, "clock") == "24";
    match sh.home.update(settings) {
        Ok(()) => Response::redirect(&with_msg("/system", "ok", "Saved: the home screen uses these now.")),
        Err(e) => Response::redirect(&with_msg("/system", "err", &format!("Couldn't save the setting: {e}"))),
    }
}

/// POST /pin: set, change or remove the dashboard PIN (saved in discd.toml).
fn change_pin(req: &HttpRequest, sh: &Shared) -> Response {
    let form = parse_form(&String::from_utf8_lossy(&req.body));
    let fail = |m: &str| Response::redirect(&with_msg("/system", "err", m));
    if let Some(p) = sh.pin() {
        if !constant_eq(field(&form, "current").trim().as_bytes(), p.trim().as_bytes()) {
            std::thread::sleep(Duration::from_secs(1));
            return fail("The current PIN isn't right.");
        }
    }
    let new = field(&form, "new").trim().to_string();
    if new != field(&form, "confirm_new").trim() {
        return fail("The two new PINs don't match.");
    }
    let new = if new.is_empty() {
        None
    } else if (4..=12).contains(&new.len()) && new.chars().all(|c| c.is_ascii_digit()) {
        Some(new)
    } else {
        return fail("A PIN is 4 to 12 digits.");
    };
    if let Err(e) = write_pin(&sh.paths.data_dir.join("discd.toml"), new.as_deref()) {
        return fail(&format!("Couldn't save discd.toml: {e}"));
    }
    let token = random_hex(new.as_deref().unwrap_or(""));
    if let Ok(mut t) = sh.token.lock() {
        *t = token.clone();
    }
    if let Ok(mut p) = sh.pin.lock() {
        *p = new.clone();
    }
    info!("dashboard PIN {}", if new.is_some() { "changed" } else { "removed" });
    let mut r = Response::redirect(&with_msg("/system", "ok", if new.is_some() { "PIN saved." } else { "PIN removed: the dashboard is open to anyone on the Wi-Fi." }));
    if new.is_some() {
        r.extra.push(cookie_header(&token));
    }
    r
}

/// Set `dashboard_pin` in discd.toml, keeping every other line (and comment) as it was.
fn write_pin(path: &Path, pin: Option<&str>) -> std::io::Result<()> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let mut out: Vec<String> = Vec::new();
    let mut done = false;
    let mut in_table = false;
    for line in text.lines() {
        let t = line.trim_start();
        if t.starts_with('[') {
            in_table = true;
        }
        if !in_table && !done && t.starts_with("dashboard_pin") && t[13..].trim_start().starts_with('=') {
            if let Some(p) = pin {
                out.push(format!("dashboard_pin = \"{p}\""));
            }
            done = true;
            continue;
        }
        out.push(line.to_string());
    }
    if !done {
        if let Some(p) = pin {
            // before the first table, after any leading comments
            let at = out.iter().position(|l| !l.trim_start().starts_with('#') && !l.trim().is_empty()).unwrap_or(out.len());
            let at = out[..at.min(out.len())].len();
            out.insert(at, format!("dashboard_pin = \"{p}\""));
        }
    }
    let mut s = out.join("\n");
    s.push('\n');
    crate::console::write_durable(path, s.as_bytes()).map_err(std::io::Error::other)
}

fn field<'a>(form: &'a [(String, String)], name: &str) -> &'a str {
    form.iter().find(|(k, _)| k == name).map_or("", |(_, v)| v.as_str())
}

fn opt<'a>(form: &'a [(String, String)], name: &str) -> Option<&'a str> {
    Some(field(form, name)).filter(|s| !s.is_empty())
}

fn parse_animal(s: &str) -> Result<Animal, String> {
    match s {
        "panda" => Ok(Animal::Panda),
        "bear" => Ok(Animal::Bear),
        "bunny" => Ok(Animal::Bunny),
        "cat" => Ok(Animal::Cat),
        "dog" => Ok(Animal::Dog),
        "bird" => Ok(Animal::Bird),
        _ => Err("Pick an animal.".into()),
    }
}

fn animal_name(a: Animal) -> &'static str {
    match a {
        Animal::Panda => "panda",
        Animal::Bear => "bear",
        Animal::Bunny => "bunny",
        Animal::Cat => "cat",
        Animal::Dog => "dog",
        Animal::Bird => "bird",
    }
}

fn is_save_file(f: &str) -> bool {
    f.ends_with(".state") || f.ends_with(".srm") || f.ends_with(".state.bad")
}

/// Turn a submitted form into a Command (validation of names, tags and colours happens
/// in Session::apply, so the rules live in one place).
fn command_from_form(path: &str, form: &[(String, String)], snap: &crate::session::Snapshot) -> Result<Command, String> {
    let tag = field(form, "tag").trim().to_string();
    match path {
        "/bonus" => {
            let minutes: f64 = field(form, "minutes").trim().parse().map_err(|_| "That's not a number of minutes.")?;
            Ok(Command::Bonus { tag, minutes })
        }
        "/stop" => Ok(Command::StopForToday),
        "/play" => {
            let game = field(form, "game").to_string();
            if !snap.games.iter().any(|g| g == &game) {
                return Err("Pick a game from the list.".into());
            }
            Ok(Command::Launch { player_tag: field(form, "player").to_string(), game })
        }
        "/play/stop" => Ok(Command::StopGame),
        "/tv" => {
            let to = field(form, "to").trim().to_string();
            let ok = to == "domino" || to == "off" || (to.split('.').count() == 4 && to.split('.').all(|p| p.len() == 1 && p.chars().all(|c| c.is_ascii_hexdigit())));
            if !ok {
                return Err("Pick one of the TV's inputs.".into());
            }
            Ok(Command::Tv { to })
        }
        "/player" => {
            let daily_minutes: u32 = field(form, "daily_minutes").trim().parse().map_err(|_| "Daily minutes must be a whole number.")?;
            Ok(Command::SavePlayer {
                original_tag: opt(form, "original_tag").map(str::to_string),
                player: Player {
                    name: field(form, "name").to_string(),
                    tag,
                    animal: parse_animal(field(form, "animal"))?,
                    colour: field(form, "colour").to_string(),
                    daily_minutes,
                },
            })
        }
        "/player/retag" => {
            // a replacement token for an existing player
            let from = field(form, "player");
            let p = snap.players.iter().find(|p| p.tag == from).ok_or("Pick a player.")?;
            Ok(Command::SavePlayer {
                original_tag: Some(p.tag.clone()),
                player: Player { name: p.name.clone(), tag, animal: p.animal, colour: p.colour.clone(), daily_minutes: p.daily_minutes },
            })
        }
        "/player/remove" => {
            if field(form, "confirm") != "yes" {
                return Err("Tick the box to confirm.".into());
            }
            Ok(Command::RemovePlayer { tag })
        }
        "/disc" => Ok(Command::SaveDisc {
            original_tag: opt(form, "original_tag").map(str::to_string),
            disc: Disc { tag, game: field(form, "game").to_string(), colour: field(form, "colour").to_string() },
        }),
        "/disc/remove" => {
            if field(form, "confirm") != "yes" {
                return Err("Tick the box to confirm.".into());
            }
            Ok(Command::RemoveDisc { tag })
        }
        "/game/remove" => {
            if field(form, "confirm") != "yes" {
                return Err("Tick the box to confirm.".into());
            }
            let file = field(form, "file").to_string();
            if !snap.games.iter().any(|g| g == &file) {
                return Err("That game isn't on the console.".into());
            }
            Ok(Command::TrashGame { file })
        }
        "/request/dismiss" => {
            let game = field(form, "game").to_string();
            if game.is_empty() {
                return Err("Which game?".into());
            }
            Ok(Command::DismissRequest { player_tag: opt(form, "player_tag").map(str::to_string), game })
        }
        "/save/delete" => {
            if field(form, "confirm") != "yes" {
                return Err("Tick the box to confirm.".into());
            }
            Ok(Command::TrashSave { player: field(form, "player").to_string(), file: field(form, "file").to_string() })
        }
        _ => Err("Unknown action.".into()),
    }
}

// --- data the pages read straight from disk ---------------------------------------------

#[derive(Clone, Debug)]
struct FileInfo {
    file: String,
    size: u64,
    modified: Option<i64>,
}

#[derive(Clone, Debug, Default)]
struct SaveRow {
    /// the game file's stem, e.g. "240p-snes"
    stem: String,
    state: Option<FileInfo>,
    srm: Option<FileInfo>,
    bad: Option<FileInfo>,
}

fn file_info(path: &Path, file: &str) -> Option<FileInfo> {
    let m = std::fs::metadata(path).ok()?;
    let modified = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64);
    Some(FileInfo { file: file.into(), size: m.len(), modified })
}

/// Every player folder in saves/, with its save files grouped by game.
fn list_saves(saves_dir: &Path) -> Vec<(String, Vec<SaveRow>)> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(saves_dir) else { return out };
    let mut dirs: Vec<String> = rd
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| plain_name(n))
        .collect();
    dirs.sort_by_key(|d| d.to_lowercase());
    for d in dirs {
        let mut rows: std::collections::BTreeMap<String, SaveRow> = Default::default();
        if let Ok(rd) = std::fs::read_dir(saves_dir.join(&d)) {
            for e in rd.filter_map(|e| e.ok()) {
                let f = e.file_name().to_string_lossy().into_owned();
                let (stem, kind) = if let Some(s) = f.strip_suffix(".state.bad") {
                    (s, 2)
                } else if let Some(s) = f.strip_suffix(".state") {
                    (s, 0)
                } else if let Some(s) = f.strip_suffix(".srm") {
                    (s, 1)
                } else {
                    continue;
                };
                let info = file_info(&e.path(), &f);
                let row = rows.entry(stem.to_string()).or_insert_with(|| SaveRow { stem: stem.to_string(), ..Default::default() });
                match kind {
                    0 => row.state = info,
                    1 => row.srm = info,
                    _ => row.bad = info,
                }
            }
        }
        out.push((d, rows.into_values().collect()));
    }
    out
}

fn add_dir_to_zip(z: &mut ZipWriter, dir: &Path, prefix: &str) -> Result<(), String> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Ok(()) };
    let mut files: Vec<_> = rd.filter_map(|e| e.ok()).filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false)).collect();
    files.sort_by_key(|e| e.file_name());
    for e in files {
        let name = e.file_name().to_string_lossy().into_owned();
        if !plain_name(&name) || name.ends_with(".tmp") {
            continue;
        }
        let data = std::fs::read(e.path()).map_err(|err| format!("reading {name}: {err}"))?;
        let mtime = file_info(&e.path(), &name).and_then(|i| i.modified).and_then(local_time);
        z.add(&format!("{prefix}{name}"), &data, mtime.as_ref()).map_err(|err| err.to_string())?;
    }
    Ok(())
}

/// Everything needed to rebuild the console's data: saves (and time ledgers), players and
/// discs, settings, and the play history.
fn backup_zip(p: &Paths) -> Result<Vec<u8>, String> {
    let mut z = ZipWriter::new();
    for f in ["console.toml", "discd.toml", "history.csv"] {
        let path = p.data_dir.join(f);
        if let Ok(data) = std::fs::read(&path) {
            let mtime = file_info(&path, f).and_then(|i| i.modified).and_then(local_time);
            z.add(f, &data, mtime.as_ref()).map_err(|e| e.to_string())?;
        }
    }
    for (player, _) in list_saves(&p.saves_dir) {
        add_dir_to_zip(&mut z, &p.saves_dir.join(&player), &format!("saves/{player}/"))?;
    }
    Ok(z.finish())
}

fn player_zip(saves_dir: &Path, player: &str) -> Result<Vec<u8>, String> {
    let dir = saves_dir.join(player);
    if !dir.is_dir() {
        return Err(format!("{player} has no saves yet."));
    }
    let mut z = ZipWriter::new();
    add_dir_to_zip(&mut z, &dir, &format!("saves/{player}/"))?;
    Ok(z.finish())
}

fn local_time(secs: i64) -> Option<jiff::ZonedDateTime> {
    jiff::Timestamp::from_second(secs).ok().map(|t| t.to_zoned_datetime(jiff::tz::TimeZone::system()))
}

struct SystemInfo {
    uptime: Duration,
    host: String,
    disk: Option<(u64, u64)>,
    temp_c: Option<f64>,
    saves_bytes: u64,
    history_lines: usize,
    data_dir: String,
}

fn system_info(sh: &Shared) -> SystemInfo {
    let saves_bytes = list_saves(&sh.paths.saves_dir)
        .iter()
        .flat_map(|(_, rows)| rows.iter())
        .flat_map(|r| [&r.state, &r.srm, &r.bad])
        .flatten()
        .map(|f| f.size)
        .sum();
    SystemInfo {
        uptime: sh.started.elapsed(),
        host: hostname(),
        disk: disk_space(&sh.paths.data_dir),
        temp_c: std::fs::read_to_string("/sys/class/thermal/thermal_zone0/temp").ok().and_then(|s| s.trim().parse::<f64>().ok()).map(|m| m / 1000.0),
        saves_bytes,
        history_lines: history::read_all(&sh.paths.data_dir).len(),
        data_dir: sh.paths.data_dir.display().to_string(),
    }
}

fn hostname() -> String {
    std::fs::read_to_string("/etc/hostname")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("COMPUTERNAME").ok())
        .unwrap_or_else(|| "this console".into())
}

/// (free, total) bytes on the data folder's disk.
#[cfg(target_os = "linux")]
fn disk_space(p: &Path) -> Option<(u64, u64)> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(p.as_os_str().as_bytes()).ok()?;
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
        return None;
    }
    let bs = s.f_frsize as u64;
    Some((s.f_bavail as u64 * bs, s.f_blocks as u64 * bs))
}

#[cfg(not(target_os = "linux"))]
fn disk_space(_p: &Path) -> Option<(u64, u64)> {
    None
}

// --- formatting ----------------------------------------------------------------------

fn game_title(file: &str) -> String {
    let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
    stem.replace(['_', '-'], " ")
}

// --- the game library (data/library.toml and data/covers) ----------------------------------

/// The library as the pages use it: each game's details, and which have a cover on disk.
struct Lib {
    lib: crate::library::Library,
    /// lowercased game file names that have a cover file
    covers: std::collections::HashSet<String>,
}

impl Lib {
    fn load(data_dir: &Path) -> Lib {
        let lib = crate::library::Library::load(data_dir);
        let covers = lib.games.iter().filter(|g| lib.cover_path(data_dir, &g.file).is_some()).map(|g| g.file.to_lowercase()).collect();
        Lib { lib, covers }
    }

    #[cfg(test)]
    fn empty() -> Lib {
        Lib { lib: Default::default(), covers: Default::default() }
    }

    fn meta(&self, file: &str) -> crate::library::GameMeta {
        self.lib.meta(file)
    }

    /// The name to show: the library's title, or one made from the file name.
    fn title(&self, file: &str) -> String {
        match self.lib.get(file) {
            Some(m) if !m.title.trim().is_empty() => m.title.clone(),
            _ => game_title(file),
        }
    }

    /// "Game Boy · 1998 · up to 2 players · Role-playing"
    fn facts(&self, file: &str) -> String {
        let m = self.meta(file);
        let mut parts = vec![crate::games::system_name(file).to_string()];
        if let Some(y) = m.year {
            parts.push(y.to_string());
        }
        match m.players {
            Some(1) => parts.push("1 player".into()),
            Some(n) if n > 1 => parts.push(format!("up to {n} players")),
            _ => {}
        }
        if !m.genre.trim().is_empty() {
            parts.push(m.genre.trim().to_string());
        }
        parts.join(" · ")
    }

    /// The cover as an <img>, or a dark tile with the title's initials when there isn't one.
    /// `class` sizes it ("cov" small, "cov l" large).
    fn cover(&self, file: &str, class: &str) -> String {
        if self.covers.contains(&file.to_lowercase()) {
            format!("<img class=\"{class}\" src=\"/cover?file={}\" loading=lazy alt=\"\">", esc(&url_encode(file)))
        } else {
            format!("<span class=\"{class} ph\" aria-hidden=true>{}</span>", esc(&initials(&self.title(file))))
        }
    }
}

/// Up to two capital letters for a placeholder cover: "Super Mario World" -> "SM".
fn initials(title: &str) -> String {
    let skip = ["the", "of", "and", "a", "&", "-"];
    let mut out: String = title
        .split(|c: char| c.is_whitespace() || c == ':' || c == '-')
        .filter(|w| !w.is_empty() && !skip.contains(&w.to_lowercase().as_str()))
        .filter_map(|w| w.chars().find(|c| c.is_alphanumeric()))
        .take(2)
        .flat_map(|c| c.to_uppercase())
        .collect();
    if out.is_empty() {
        out.push('?');
    }
    out
}

/// GET /cover?file=<game file>: that game's box art from data/covers.
fn cover_response(data_dir: &Path, file: &str) -> Response {
    let not_found = || Response::text("404 Not Found", "No cover.");
    if !plain_name(file) {
        return not_found();
    }
    let Some(path) = crate::library::Library::load(data_dir).cover_path(data_dir, file) else { return not_found() };
    match std::fs::read(&path) {
        Ok(b) if b.starts_with(b"\x89PNG\r\n\x1a\n") => {
            Response { status: "200 OK", content_type: "image/png", body: b, extra: vec!["Cache-Control: max-age=3600".into()] }
        }
        _ => not_found(),
    }
}

/// "today at 18:22", "yesterday at 09:10", "on Thu 17 Dec at 18:22" from "2026-12-19 18:22".
fn asked_when(at: &str, today: jiff::civil::Date) -> String {
    let (date, time) = at.split_once(' ').unwrap_or((at, ""));
    let day = date_text(date, today);
    let day = match day.as_str() {
        "Today" | "Yesterday" => day.to_lowercase(),
        _ => format!("on {day}"),
    };
    if time.is_empty() { day } else { format!("{day} at {time}") }
}

/// A save row's game title: from the game file with that stem, or the stem itself.
fn stem_title(stem: &str, games: &[String]) -> String {
    games
        .iter()
        .find(|g| g.rsplit_once('.').map_or(g.as_str(), |(s, _)| s) == stem)
        .map(|g| game_title(g))
        .unwrap_or_else(|| stem.replace(['_', '-'], " "))
}

fn status_line(s: &Snapshot) -> String {
    let who = s.playing.as_ref().and_then(|t| s.players.iter().find(|p| &p.tag == t)).map(|p| p.name.clone());
    let game = s.game.as_deref().map(game_title);
    match (s.phase, who, game) {
        (Phase::Standby, _, _) => "The TV is asleep.".into(),
        (Phase::Idle, _, _) => "Nobody is playing.".into(),
        (Phase::NeedToken, _, _) => "A disc is waiting for a token.".into(),
        (Phase::Playing, Some(w), Some(g)) => format!("{w} is playing {g}."),
        (Phase::Starting, Some(w), Some(g)) => format!("{w} is starting {g}."),
        (Phase::Paused, Some(w), Some(g)) => format!("{w} paused {g}."),
        (Phase::Ready, Some(w), _) => format!("{w} is choosing a game."),
        (Phase::UnknownDisc, Some(w), _) => format!("{w} put on a disc the console doesn't know yet."),
        (Phase::TimeUp, Some(w), _) => format!("{w} has finished for today."),
        _ => "Ready.".into(),
    }
}

/// "45 min", "1 h 05 min", "under a minute", "none".
fn minutes_text(m: f64) -> String {
    let m = m.max(0.0);
    if m <= 0.0 {
        "none".into()
    } else if m < 1.0 {
        "under a minute".into()
    } else if m < 60.0 {
        format!("{:.0} min", m.floor())
    } else {
        let t = m.floor() as u64;
        format!("{} h {:02} min", t / 60, t % 60)
    }
}

/// Compact minutes for tables and tiles: "0", "12 min", "1 h 05".
fn mins_short(m: f64) -> String {
    let t = m.max(0.0).round() as u64;
    if t == 0 {
        "0 min".into()
    } else if t < 60 {
        format!("{t} min")
    } else {
        format!("{} h {:02}", t / 60, t % 60)
    }
}

fn secs_short(s: u32) -> String {
    if s < 60 { format!("{s} s") } else { mins_short(s as f64 / 60.0) }
}

fn bytes_text(b: u64) -> String {
    match b {
        b if b >= 1 << 30 => format!("{:.1} GB", b as f64 / (1u64 << 30) as f64),
        b if b >= 1 << 20 => format!("{:.1} MB", b as f64 / (1u64 << 20) as f64),
        b if b >= 1 << 10 => format!("{:.0} KB", b as f64 / 1024.0),
        b => format!("{b} B"),
    }
}

fn duration_text(d: Duration) -> String {
    let m = d.as_secs() / 60;
    match m {
        0 => "just started".into(),
        m if m < 60 => format!("{m} min"),
        m if m < 60 * 24 => format!("{} h {:02} min", m / 60, m % 60),
        m => format!("{} days {} h", m / (60 * 24), (m / 60) % 24),
    }
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

fn weekday(d: jiff::civil::Date) -> &'static str {
    WEEKDAYS[(d.weekday() as usize).saturating_sub(1).min(6)]
}

/// "Today", "Yesterday", "Thu 17 Dec".
fn day_text(d: jiff::civil::Date, today: jiff::civil::Date) -> String {
    if d == today {
        "Today".into()
    } else if today.yesterday().ok() == Some(d) {
        "Yesterday".into()
    } else {
        format!("{} {} {}", weekday(d), d.day(), MONTHS[(d.month() as usize).saturating_sub(1).min(11)])
    }
}

fn date_text(s: &str, today: jiff::civil::Date) -> String {
    s.parse::<jiff::civil::Date>().map(|d| day_text(d, today)).unwrap_or_else(|_| s.to_string())
}

fn when_text(secs: Option<i64>, today: jiff::civil::Date) -> String {
    match secs.and_then(local_time) {
        Some(z) => format!("{}, {:02}:{:02}", day_text(z.date(), today), z.hour(), z.minute()),
        None => "unknown".into(),
    }
}

fn today() -> jiff::civil::Date {
    jiff::ZonedDateTime::now().date()
}

fn status_json(s: &Snapshot) -> String {
    let players: Vec<String> = s
        .players
        .iter()
        .map(|p| {
            format!(
                "{{\"tag\":{},\"left\":{},\"played\":{},\"active\":{}}}",
                json_str(&p.tag),
                json_str(&minutes_text(p.remaining_minutes)),
                json_str(&mins_short(p.used_minutes)),
                p.active
            )
        })
        .collect();
    format!("{{\"status\":{},\"players\":[{}]}}", json_str(&status_line(s)), players.join(","))
}

// --- page furniture ------------------------------------------------------------------

/// The panda mark, as in cad/style.py (y flipped for SVG).
const LOGO: &str = r##"<svg class="logo" viewBox="-1.25 -1.25 2.5 2.5" aria-hidden="true"><circle cx="-0.74" cy="-0.7" r="0.36" fill="#18181b"/><circle cx="0.74" cy="-0.7" r="0.36" fill="#18181b"/><circle r="1" fill="#fff" stroke="#18181b" stroke-width="0.08"/><ellipse cx="-0.38" cy="-0.02" rx="0.24" ry="0.33" transform="rotate(35 -0.38 -0.02)" fill="#18181b"/><ellipse cx="0.38" cy="-0.02" rx="0.24" ry="0.33" transform="rotate(-35 0.38 -0.02)" fill="#18181b"/><circle cx="-0.36" cy="-0.06" r="0.105" fill="#fff"/><circle cx="0.36" cy="-0.06" r="0.105" fill="#fff"/><circle cx="-0.37" cy="-0.05" r="0.05" fill="#18181b"/><circle cx="0.37" cy="-0.05" r="0.05" fill="#18181b"/><ellipse cy="0.26" rx="0.13" ry="0.09" fill="#18181b"/></svg>"##;

const STYLE: &str = r#"
@font-face{font-family:Nunito;src:url(/font.ttf) format("truetype");font-weight:800}
:root{--ink:#18181b;--muted:#6b6b73;--soft:#9a9aa1;--line:#e6e4df;--bg:#f6f5f2;--card:#fff;--tint:#f1f0ec;--red:#b42318}
*{box-sizing:border-box}
html{-webkit-text-size-adjust:100%}
body{margin:0;background:var(--bg);color:var(--ink);font:16px/1.5 system-ui,-apple-system,"Segoe UI",Roboto,"Helvetica Neue",sans-serif;-webkit-font-smoothing:antialiased}
a{color:inherit}
h1,h2,h3,.num,.brand{font-family:Nunito,system-ui,sans-serif;font-weight:800;letter-spacing:-.01em}
.top{background:var(--card);border-bottom:1px solid var(--line);position:sticky;top:0;z-index:5}
.bar1{max-width:1040px;margin:0 auto;padding:12px 20px;display:flex;align-items:center;gap:12px}
.logo{width:34px;height:34px;flex:none}
.brand{font-size:19px;margin-right:auto}
.pill{font-size:13px;border:1px solid var(--line);border-radius:999px;padding:4px 12px;color:var(--muted);white-space:nowrap;overflow:hidden;text-overflow:ellipsis;max-width:55%}
.pill.live{border-color:var(--ink);color:var(--ink)}
.pill.live::before{content:"";display:inline-block;width:7px;height:7px;border-radius:50%;background:var(--ink);margin-right:7px;vertical-align:1px}
nav{max-width:1040px;margin:0 auto;padding:0 12px;display:flex;gap:2px;overflow-x:auto;scrollbar-width:none}
nav::-webkit-scrollbar{display:none}
nav a{text-decoration:none;color:var(--muted);font-weight:600;font-size:15px;padding:10px 12px 11px;border-bottom:2px solid transparent;white-space:nowrap}
nav a.on{color:var(--ink);border-bottom-color:var(--ink)}
main{max-width:1040px;margin:0 auto;padding:26px 20px 70px}
.head{display:flex;align-items:flex-end;justify-content:space-between;gap:12px;flex-wrap:wrap;margin:0 0 18px}
h1{font-size:28px;line-height:1.15;margin:0}
h2{font-size:18px;margin:34px 0 12px}
h3{font-size:16px;margin:0}
.sub{color:var(--muted);margin:4px 0 0;font-size:15px}
.grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(300px,100%),1fr));gap:16px}
.grid.k{grid-template-columns:repeat(auto-fit,minmax(150px,1fr));gap:12px}
.card{background:var(--card);border:1px solid var(--line);border-radius:16px;padding:20px;min-width:0;overflow-wrap:break-word}
.card.dark{background:var(--ink);color:#fff;border-color:var(--ink)}
.card.dark .muted,.card.dark .label{color:#b8b8be}
.card.new{border:1.5px dashed var(--ink)}
.label{font-size:12px;text-transform:uppercase;letter-spacing:.07em;color:var(--muted);font-weight:600}
.num{font-size:30px;line-height:1.1;margin:6px 0 2px;font-variant-numeric:tabular-nums}
.num.l{font-size:40px}
.muted{color:var(--muted);font-size:14px}
.row{display:flex;align-items:center;justify-content:space-between;gap:12px;flex-wrap:wrap}
.row>*{min-width:0}
.who{display:flex;align-items:center;gap:10px}
.dot{display:inline-block;width:14px;height:14px;border-radius:50%;border:1.5px solid var(--ink);flex:none}
.meter{height:8px;border-radius:4px;background:var(--tint);margin:12px 0;overflow:hidden}
.meter i{display:block;height:100%;background:var(--ink);border-radius:4px}
.card.dark .meter{background:#3a3a40}.card.dark .meter i{background:#fff}
.btns{display:flex;flex-wrap:wrap;gap:8px;margin-top:12px}
button,.btn{font:inherit;font-size:15px;font-weight:650;border-radius:10px;border:1.5px solid var(--ink);background:var(--ink);color:#fff;min-height:42px;padding:8px 16px;cursor:pointer;text-decoration:none;display:inline-flex;align-items:center;justify-content:center;gap:6px}
button.ghost,.btn.ghost{background:transparent;color:var(--ink)}
.card.dark button{background:#fff;color:var(--ink);border-color:#fff}
.card.dark button.ghost{background:transparent;color:#fff;border-color:#6b6b73}
button.danger{background:#fff;color:var(--red);border-color:var(--red)}
button:disabled{opacity:.4;cursor:not-allowed}
button.wide,.btn.wide{width:100%}
button.sm,.btn.sm{min-height:34px;padding:4px 12px;font-size:14px;border-radius:8px}
form{margin:0}
label{display:block;font-size:14px;color:#3f3f46;margin:14px 0 6px;font-weight:550}
input,select{font:inherit;width:100%;min-width:0;max-width:100%;min-height:44px;border:1.5px solid #d6d4ce;border-radius:10px;padding:8px 12px;background:#fff;color:var(--ink)}
input:focus,select:focus,button:focus-visible,a:focus-visible{outline:2px solid var(--ink);outline-offset:2px}
input[type=color]{padding:3px;height:44px}
input[type=file]{padding:9px}
input[type=checkbox],input[type=radio]{flex:none;width:20px;height:20px;min-height:0;vertical-align:middle;margin:0 8px 0 0;accent-color:var(--ink)}
.check{display:flex;align-items:center;margin:14px 0;font-weight:500}
details{margin-top:12px;border-top:1px solid var(--line);padding-top:4px}
summary{cursor:pointer;font-weight:650;padding:8px 0;list-style:none;font-size:15px}
summary::-webkit-details-marker{display:none}
summary::after{content:" \203A";color:var(--muted)}
details[open] summary::after{content:" \2039"}
.two{display:grid;grid-template-columns:minmax(0,1fr) minmax(0,1fr);gap:12px}
.msg{border-radius:12px;padding:12px 16px;margin:0 0 18px;font-weight:600}
.ok{background:var(--ink);color:#fff}
.err{background:#fff;border:1.5px solid var(--red);color:var(--red)}
.tag{font-family:ui-monospace,SFMono-Regular,Consolas,monospace;font-size:13px;background:var(--tint);border-radius:6px;padding:1px 7px;white-space:nowrap}
.tbl{width:100%;overflow-x:auto}
table{width:100%;border-collapse:collapse;font-size:15px}
th{font-size:12px;text-transform:uppercase;letter-spacing:.07em;color:var(--muted);font-weight:600;text-align:left;padding:8px 10px;border-bottom:1px solid var(--line);white-space:nowrap}
td{padding:11px 10px;border-bottom:1px solid var(--line);vertical-align:middle}
tr:last-child td{border-bottom:0}
td.n,th.n{text-align:right;font-variant-numeric:tabular-nums;white-space:nowrap}
.hbar{height:6px;border-radius:3px;background:var(--ink);min-width:2px}
.chart{width:100%;height:auto;display:block}
.chips{display:flex;gap:8px;flex-wrap:wrap;margin:0 0 18px}
.chip{text-decoration:none;border:1.5px solid var(--line);border-radius:999px;padding:6px 14px;font-weight:600;font-size:14px;background:#fff}
.chip.on{border-color:var(--ink);background:var(--ink);color:#fff}
.empty{color:var(--muted);text-align:center;padding:26px 10px}
dl{display:grid;grid-template-columns:minmax(120px,max-content) 1fr;gap:10px 22px;margin:0}
dt{color:var(--muted);font-size:14px}
dd{margin:0;font-weight:550;overflow-wrap:anywhere;min-width:0}
dd .tag{white-space:normal;word-break:break-all}
.nw{white-space:nowrap}
.port{flex:none;width:40px;height:40px;border-radius:50%;background:var(--ink);color:#fff;display:inline-flex;align-items:center;justify-content:center;font-family:Nunito,system-ui,sans-serif;font-weight:800;font-size:20px}
.spin{flex:none;width:18px;height:18px;border-radius:50%;border:2.5px solid var(--line);border-top-color:var(--ink);animation:spin .9s linear infinite}
@keyframes spin{to{transform:rotate(360deg)}}
@media (prefers-reduced-motion:reduce){.spin{animation:none}}
.game{display:flex;gap:14px;align-items:flex-start}
.cov{flex:none;width:52px;height:52px;border-radius:7px;object-fit:cover;background:var(--tint);border:1px solid var(--line)}
.cov.l{width:100px;height:100px;border-radius:10px}
.cov.ph{background:var(--ink);border-color:var(--ink);color:#fff;display:inline-flex;align-items:center;justify-content:center;font-family:Nunito,system-ui,sans-serif;font-weight:800;font-size:14px;letter-spacing:.02em}
.cov.l.ph{font-size:24px}
.asked{display:inline-block;font-size:12px;font-weight:650;border:1.5px solid var(--ink);border-radius:999px;padding:0 8px;margin-left:6px;vertical-align:1px;white-space:nowrap}
.badge{display:inline-block;min-width:20px;height:20px;line-height:20px;border-radius:10px;background:var(--ink);color:#fff;font-size:12px;font-weight:700;text-align:center;padding:0 6px;margin-left:6px;vertical-align:1px}
.warn{border-left:3px solid var(--ink);padding:2px 0 2px 12px;color:#3f3f46;font-size:14px;margin:10px 0}
footer{max-width:1040px;margin:0 auto;padding:0 20px 40px;color:var(--soft);font-size:13px;display:flex;justify-content:space-between;gap:12px;flex-wrap:wrap}
@media (max-width:560px){main{padding:20px 14px 60px}h1{font-size:24px}.card{padding:16px}.num.l{font-size:34px}td,th{padding:9px 6px}}
"#;

fn doc(title: &str, body: &str) -> String {
    format!(
        "<!doctype html><html lang=en><head><meta charset=utf-8>\
         <meta name=viewport content=\"width=device-width,initial-scale=1\">\
         <meta name=color-scheme content=light><title>{} · Domino</title><style>{STYLE}</style></head>\
         <body>{body}</body></html>",
        esc(title)
    )
}

fn login_page(err: Option<&str>) -> String {
    let e = err.map(|m| format!("<div class=\"msg err\" role=alert>{}</div>", esc(m))).unwrap_or_default();
    doc(
        "Log in",
        &format!(
            "<main style=\"max-width:420px;padding-top:12vh\"><div class=who style=\"margin-bottom:22px\">{LOGO}<span class=brand>Domino</span></div>{e}\
             <div class=card><h1 style=\"font-size:22px\">Parent dashboard</h1><p class=sub>Enter the PIN to continue.</p>\
             <form method=post action=/login><label for=pin>PIN</label>\
             <input id=pin name=pin type=password inputmode=numeric autocomplete=current-password required autofocus>\
             <p></p><button class=wide>Open the dashboard</button></form></div></main>"
        ),
    )
}

/// The page frame: top bar with live status, tabs, messages, footer.
fn layout(active: &str, title: &str, s: &Snapshot, ok: Option<&str>, err: Option<&str>, has_pin: bool, body: &str) -> String {
    let live = matches!(s.phase, Phase::Playing | Phase::Starting | Phase::Paused);
    let tabs = [
        ("/", "Today"),
        ("/players", "Players"),
        ("/discs", "Discs &amp; games"),
        ("/controllers", "Controllers"),
        ("/history", "History"),
        ("/saves", "Saves &amp; backup"),
        ("/system", "System"),
    ];
    let asked = s.requests.iter().map(|r| r.game.to_lowercase()).collect::<std::collections::HashSet<_>>().len();
    let nav: String = tabs
        .iter()
        .map(|(href, label)| {
            let badge = if *href == "/" && asked > 0 {
                format!("<span class=badge aria-label=\"{asked} asked for\">{asked}</span>")
            } else {
                String::new()
            };
            format!("<a href=\"{href}\"{}>{label}{badge}</a>", if *href == active { " class=on aria-current=page" } else { "" })
        })
        .collect();
    let mut msgs = String::new();
    if let Some(m) = ok {
        msgs += &format!("<div class=\"msg ok\" role=status>{}</div>", esc(m));
    }
    if let Some(m) = err {
        msgs += &format!("<div class=\"msg err\" role=alert>{}</div>", esc(m));
    }
    let logout = if has_pin { "<form method=post action=/logout><button class=\"ghost sm\">Log out</button></form>" } else { "" };
    doc(
        title,
        &format!(
            "<header class=top><div class=bar1>{LOGO}<span class=brand>Domino</span>\
             <span class=\"pill{}\" id=pill>{}</span></div><nav aria-label=Sections>{nav}</nav></header>\
             <main>{msgs}{body}</main><footer><span>Domino {VERSION}</span>{logout}</footer>\
             <script>setInterval(()=>fetch('/api/status').then(r=>r.json()).then(s=>{{\
             const p=document.getElementById('pill');if(p)p.textContent=s.status;\
             for(const x of s.players){{for(const e of document.querySelectorAll('[data-left=\"'+CSS.escape(x.tag)+'\"]'))e.textContent=x.left;\
             for(const e of document.querySelectorAll('[data-played=\"'+CSS.escape(x.tag)+'\"]'))e.textContent=x.played;}}\
             }}).catch(()=>{{}}),5000)</script>",
            if live { " live" } else { "" },
            esc(&status_line(s)),
        ),
    )
}

fn head(title: &str, sub: &str, actions: &str) -> String {
    format!("<div class=head><div><h1>{title}</h1>{}</div><div class=btns style=\"margin:0\">{actions}</div></div>", if sub.is_empty() { String::new() } else { format!("<p class=sub>{sub}</p>") })
}

fn back_field(page: &str) -> String {
    format!("<input type=hidden name=back value=\"{page}\">")
}

fn animal_options(sel: Animal) -> String {
    [Animal::Panda, Animal::Bear, Animal::Bunny, Animal::Cat, Animal::Dog, Animal::Bird]
        .iter()
        .map(|a| {
            let n = animal_name(*a);
            let s = if *a == sel { " selected" } else { "" };
            let mut label = n.to_string();
            label[..1].make_ascii_uppercase();
            format!("<option value={n}{s}>{label}</option>")
        })
        .collect()
}

fn game_options(lib: &Lib, games: &[String], sel: &str) -> String {
    if games.is_empty() {
        return "<option value=\"\">No games in data/games</option>".into();
    }
    let mut sorted: Vec<(String, &String)> = games.iter().map(|g| (lib.title(g), g)).collect();
    sorted.sort_by_key(|(t, _)| t.to_lowercase());
    sorted
        .iter()
        .map(|(title, g)| {
            let s = if *g == sel { " selected" } else { "" };
            format!("<option value=\"{}\"{s}>{} ({})</option>", esc(g), esc(title), crate::games::system_name(g))
        })
        .collect()
}

/// The TV's inputs: Domino, each other HDMI device the TV reports over CEC, and off.
fn tv_card(s: &Snapshot, sources: &[crate::hw::cec::Source]) -> String {
    let button = |to: &str, label: &str, class: &str| {
        format!(
            "<form method=post action=/tv style=\"margin:0\">{}<input type=hidden name=to value=\"{}\"><button class=\"{class} wide\">{}</button></form>",
            back_field("/"),
            esc(to),
            esc(label)
        )
    };
    let mut buttons = button("domino", "Domino", "");
    for src in sources {
        buttons += &button(&src.phys, &src.name, "ghost");
    }
    buttons += &button("off", "Turn the TV off", "ghost");
    let note = if s.phase == Phase::Playing || s.phase == Phase::Paused {
        "Switching away pauses the game, so the time stops; switching back carries on."
    } else if sources.is_empty() {
        "Other HDMI devices appear here when the TV reports them."
    } else {
        "Switches the TV's input from here."
    };
    format!("<h2>TV</h2><div class=card><div class=grid style=\"gap:8px\">{buttons}</div><p class=muted style=\"margin:10px 0 0\">{note}</p></div>")
}

/// "Play on the TV": start a game for a child from the phone, as if their token and a disc
/// for the game were put down. Hidden while a real disc is playing.
fn play_on_tv(s: &Snapshot, lib: &Lib) -> String {
    if s.players.is_empty() || (s.game.is_some() && !s.from_dashboard) {
        return String::new();
    }
    let who = s.playing.as_deref().unwrap_or("");
    let players: String = s
        .players
        .iter()
        .map(|p| {
            let sel = if p.tag == who { " selected" } else { "" };
            let left = if p.remaining_minutes > 0.0 { format!("{} left", minutes_text(p.remaining_minutes)) } else { "no time left".into() };
            format!("<option value=\"{}\"{sel}>{} ({left})</option>", esc(&p.tag), esc(&p.name))
        })
        .collect();
    let (title, button) = if s.from_dashboard { ("Play something else", "Switch game") } else { ("Play on the TV", "Play on the TV") };
    format!(
        "<h2>{title}</h2><div class=card><form method=post action=/play>{}         <label>Who's playing</label><select name=player required>{players}</select>         <label>Game</label><select name=game required>{}</select>         <p class=muted style=\"margin:8px 0 0\">Their time counts down and their save carries on, just like a disc. Stopping saves the game.</p>         <p></p><button class=wide>{button}</button></form></div>",
        back_field("/"),
        game_options(lib, &s.games, s.game.as_deref().unwrap_or(""))
    )
}

fn player_fields(name: &str, animal: Animal, colour: &str, minutes: u32) -> String {
    format!(
        "<label>Name</label><input name=name value=\"{}\" maxlength=24 required>\
         <div class=two><div><label>Animal</label><select name=animal>{}</select></div>\
         <div><label>Ring colour</label><input type=color name=colour value=\"{}\"></div></div>\
         <label>Minutes a day</label><input name=daily_minutes type=number min=0 max=1440 step=5 value={minutes} required>",
        esc(name),
        animal_options(animal),
        esc(&colour.to_ascii_lowercase())
    )
}

fn bonus_buttons(tag: &str, back: &str, dark: bool) -> String {
    let g = if dark { "ghost" } else { "ghost" };
    format!(
        "<form method=post action=/bonus class=btns>{}<input type=hidden name=tag value=\"{}\">\
         <button name=minutes value=15>+15 min</button><button name=minutes value=5 class={g}>+5</button>\
         <button name=minutes value=-5 class={g}>&minus;5</button><button name=minutes value=-15 class={g}>&minus;15</button></form>",
        back_field(back),
        esc(tag)
    )
}

fn swatch(colour: &str) -> String {
    format!("<span class=dot style=\"background:{}\"></span>", esc(colour))
}

// --- Today --------------------------------------------------------------------------

fn page_with(s: &Snapshot, lib: &Lib, today_entries: &[Entry], weather: &str, ok: Option<&str>, err: Option<&str>, has_pin: bool) -> String {
    let mut b = head("Today", &esc(&status_line(s)), "");
    b += weather;
    let active = s.playing.as_ref().and_then(|t| s.players.iter().find(|p| &p.tag == t));

    // now playing
    if let Some(p) = active {
        let total = (p.daily_minutes as f64 + p.bonus_minutes).max(1.0);
        let pct = (p.remaining_minutes / total * 100.0).clamp(0.0, 100.0);
        let tag = esc(&p.tag);
        let game = match (&s.game, &s.game_colour) {
            (Some(g), Some(c)) => format!("<div class=who>{}<h3>{}</h3></div>", swatch(c), esc(&lib.title(g))),
            _ => format!("<h3>{}</h3>", if s.phase == Phase::TimeUp { "Finished for today" } else { "Choosing a game" }),
        };
        b += &format!(
            "<div class=\"card dark\"><div class=row><span class=label>Now playing</span><span class=muted>{} &middot; {}</span></div>\
             <div style=\"margin-top:10px\">{game}</div>\
             <div class=row style=\"align-items:flex-end;margin-top:14px\"><div><div class=label>Time left today</div>\
             <div class=\"num l\" data-left=\"{tag}\">{}</div></div>\
             <div class=muted style=\"text-align:right\">played <span data-played=\"{tag}\">{}</span> of {} min</div></div>\
             <div class=meter><i style=\"width:{pct:.0}%\"></i></div>{}{}</div>",
            esc(&p.name),
            esc(animal_name(p.animal)),
            minutes_text(p.remaining_minutes),
            mins_short(p.used_minutes),
            (p.daily_minutes as f64 + p.bonus_minutes).round(),
            bonus_buttons(&p.tag, "/", true),
            if s.phase != Phase::TimeUp {
                let stop_game = if s.from_dashboard {
                    "<form method=post action=/play/stop style=\"margin-top:8px\"><input type=hidden name=back value=\"/\"><button class=wide>Stop the game (it saves)</button></form>"
                } else {
                    ""
                };
                format!("{stop_game}<form method=post action=/stop style=\"margin-top:8px\"><input type=hidden name=back value=\"/\"><button class=\"ghost wide\">Stop for today</button></form>")
            } else {
                String::new()
            },
        );
    } else {
        b += "<div class=card><div class=label>Now playing</div><p style=\"margin:8px 0 0\">Nobody is playing. \
              <span class=muted>A child starts by standing their token in the slot.</span></p></div>";
    }

    b += &play_on_tv(s, lib);
    if crate::hw::cec::available() {
        b += &tv_card(s, &crate::hw::cec::sources());
    }

    // a tag the console doesn't know yet
    if let Some(u) = &s.last_unknown {
        let when = if u.secs_ago < 90 { "just now".to_string() } else { format!("{} min ago", u.secs_ago / 60) };
        b += "<h2>New tag</h2><div class=\"card new\">";
        match u.kind {
            TagKind::Token => {
                b += &format!(
                    "<h3>A new token</h3><p class=muted>Seen {when}: <span class=tag>{}</span></p>\
                     <form method=post action=/player>{}<input type=hidden name=tag value=\"{}\">{}\
                     <p></p><button class=wide>Add this player</button></form>",
                    esc(&u.tag),
                    back_field("/"),
                    esc(&u.tag),
                    player_fields("", Animal::Panda, "#ffe6b8", 30)
                );
                if !s.players.is_empty() {
                    let opts: String = s.players.iter().map(|p| format!("<option value=\"{}\">{}</option>", esc(&p.tag), esc(&p.name))).collect();
                    b += &format!(
                        "<details><summary>Or replace a lost token</summary><form method=post action=/player/retag>{}\
                         <input type=hidden name=tag value=\"{}\"><label>This token now belongs to</label>\
                         <select name=player>{opts}</select><p></p><button class=\"ghost wide\">Use this token</button></form></details>",
                        back_field("/"),
                        esc(&u.tag)
                    );
                }
            }
            TagKind::Disc => {
                b += &format!(
                    "<h3>A new disc</h3><p class=muted>Seen {when}: <span class=tag>{}</span></p>\
                     <form method=post action=/disc>{}<input type=hidden name=tag value=\"{}\">\
                     <label>Game</label><select name=game required>{}</select>\
                     <label>Label colour</label><input type=color name=colour value=\"#e8655a\">\
                     <p></p><button class=wide>Add this disc</button></form>",
                    esc(&u.tag),
                    back_field("/"),
                    esc(&u.tag),
                    game_options(lib, &s.games, requested_first(s).unwrap_or(""))
                );
            }
        }
        b += "</div>";
    }

    // games the children asked for on the console's game shelf
    b += &asked_for(s, lib);

    // everyone's day
    b += "<h2>Everyone today</h2>";
    if s.players.is_empty() {
        b += "<div class=card><p class=empty>No players yet. Stand a new token in the slot and it appears here.</p></div>";
    } else {
        b += "<div class=grid>";
        for p in &s.players {
            let total = (p.daily_minutes as f64 + p.bonus_minutes).max(1.0);
            let pct = (p.remaining_minutes / total * 100.0).clamp(0.0, 100.0);
            let tag = esc(&p.tag);
            b += &format!(
                "<div class=card><div class=row><div class=who>{}<h3>{}</h3></div><span class=muted>{}</span></div>\
                 <div class=row style=\"align-items:flex-end;margin-top:10px\"><div><div class=label>Left</div><div class=num data-left=\"{tag}\">{}</div></div>\
                 <div class=muted style=\"text-align:right\">played <span data-played=\"{tag}\">{}</span><br>of {} min{}</div></div>\
                 <div class=meter><i style=\"width:{pct:.0}%\"></i></div>{}</div>",
                swatch(&p.colour),
                esc(&p.name),
                if p.active { "playing now" } else { animal_name(p.animal) },
                minutes_text(p.remaining_minutes),
                mins_short(p.used_minutes),
                p.daily_minutes,
                if p.bonus_minutes.abs() >= 0.5 { format!(" {:+.0}", p.bonus_minutes) } else { String::new() },
                bonus_buttons(&p.tag, "/", false),
            );
        }
        b += "</div>";
    }

    // today's sessions
    if !today_entries.is_empty() {
        b += "<h2>Today's play</h2><div class=card><div class=tbl><table><thead><tr><th>Time</th><th>Who</th><th>Game</th><th class=n>Played</th></tr></thead><tbody>";
        for e in today_entries.iter().rev().take(12) {
            b += &format!(
                "<tr><td class=n style=\"text-align:left\">{}&ndash;{}</td><td>{}</td><td>{}</td><td class=n>{}</td></tr>",
                &e.start[..5],
                &e.end[..5],
                esc(&e.player),
                esc(&lib.title(&e.game)),
                secs_short(e.seconds)
            );
        }
        b += "</tbody></table></div></div>";
    }
    layout("/", "Today", s, ok, err, has_pin, &b)
}

/// The oldest requested game that has no disc yet (pre-selected for a new disc).
fn requested_first(s: &Snapshot) -> Option<&str> {
    s.requests.iter().map(|r| r.game.as_str()).find(|g| !s.discs.iter().any(|d| d.game.eq_ignore_ascii_case(g)) && s.games.iter().any(|x| x == g))
}

/// The "Asked for" section: one card per game a child asked for on the console.
fn asked_for(s: &Snapshot, lib: &Lib) -> String {
    if s.requests.is_empty() {
        return String::new();
    }
    // one card per game, oldest request first
    let mut order: Vec<&str> = Vec::new();
    for r in &s.requests {
        if !order.iter().any(|g| g.eq_ignore_ascii_case(&r.game)) {
            order.push(&r.game);
        }
    }
    let today = today();
    let new_disc = s.last_unknown.as_ref().filter(|u| u.kind == TagKind::Disc);
    let mut b = format!("<h2>Asked for <span class=muted style=\"font-weight:400\">({})</span></h2>\
        <p class=sub style=\"margin:-6px 0 14px\">Games the children picked on the console's game shelf.</p><div class=grid>", order.len());
    for game in order {
        let askers: Vec<&crate::library::GameRequest> = s.requests.iter().filter(|r| r.game.eq_ignore_ascii_case(game)).collect();
        let meta = lib.meta(game);
        let who = askers.iter().map(|r| format!("{} asked {}", esc(&r.player), esc(&asked_when(&r.at, today)))).collect::<Vec<_>>().join("<br>");
        let discs: Vec<&crate::session::DiscView> = s.discs.iter().filter(|d| d.game.eq_ignore_ascii_case(game)).collect();
        let on_console = s.games.iter().any(|g| g.eq_ignore_ascii_case(game));
        let mut actions = String::new();
        if !on_console {
            actions += "<p class=warn>This game isn't in the games folder any more.</p>";
        } else if !discs.is_empty() {
            actions += &format!(
                "<p class=muted style=\"margin:12px 0 0\"><span class=who>{}Already on a disc</span></p>",
                discs.iter().map(|d| swatch(&d.colour)).collect::<String>()
            );
        } else if let Some(u) = new_disc {
            actions += &format!(
                "<form method=post action=/disc>{}<input type=hidden name=tag value=\"{}\"><input type=hidden name=game value=\"{}\">\
                 <input type=hidden name=colour value=\"#e8655a\"><button class=wide>Give it the new disc</button></form>",
                back_field("/"),
                esc(&u.tag),
                esc(game)
            );
        } else {
            actions += "<p class=muted style=\"margin:12px 0 0\">Put a new disc on the well to give it one.</p>";
        }
        let single = (askers.len() == 1).then(|| askers[0].player_tag.as_str());
        actions += &format!(
            "<form method=post action=/request/dismiss style=\"margin-top:8px\">{}{}<input type=hidden name=game value=\"{}\">\
             <button class=\"ghost wide sm\">{}</button></form>",
            back_field("/"),
            single.map(|t| format!("<input type=hidden name=player_tag value=\"{}\">", esc(t))).unwrap_or_default(),
            esc(game),
            match askers.len() {
                1 => "Clear".to_string(),
                2 => "Clear for both".to_string(),
                n => format!("Clear for all {n}"),
            }
        );
        b += &format!(
            "<div class=card><div class=game>{}<div><h3>{}</h3><div class=muted>{}</div>{}</div></div>\
             <p style=\"margin:12px 0 0;font-weight:600\">{who}</p>{actions}</div>",
            lib.cover(game, "cov l"),
            esc(&lib.title(game)),
            esc(&lib.facts(game)),
            if meta.blurb.trim().is_empty() { String::new() } else { format!("<p style=\"margin:6px 0 0;font-size:15px\">{}</p>", esc(meta.blurb.trim())) },
        );
    }
    b += "</div>";
    b
}

// --- Players ------------------------------------------------------------------------

fn players_page(s: &Snapshot, ok: Option<&str>, err: Option<&str>, has_pin: bool) -> String {
    let mut b = head("Players", "Each child has a token, an animal, and a daily allowance.", "");
    if s.players.is_empty() {
        b += "<div class=card><p class=empty>No players yet. Stand a new token in the slot, then add it on the Today page.</p></div>";
    }
    b += "<div class=grid>";
    for p in &s.players {
        let tag = esc(&p.tag);
        b += &format!(
            "<div class=card><div class=row><div class=who>{}<h3>{}</h3></div><span class=muted>{}</span></div>\
             <dl style=\"margin-top:14px\"><dt>Allowance</dt><dd>{} min a day</dd><dt>Today</dt><dd>played {}, {} left</dd><dt>Token</dt><dd><span class=tag>{tag}</span></dd></dl>\
             <details><summary>Edit</summary>\
             <form method=post action=/player>{}<input type=hidden name=original_tag value=\"{tag}\">\
             <input type=hidden name=tag value=\"{tag}\">{}<p></p><button class=wide>Save changes</button></form></details>\
             <details><summary>Remove</summary><form method=post action=/player/remove>{}<input type=hidden name=tag value=\"{tag}\">\
             <p class=warn>Their saves and history are kept.</p>\
             <label class=check><input type=checkbox name=confirm value=yes required>Yes, remove {}</label>\
             <button class=\"danger wide\">Remove player</button></form></details></div>",
            swatch(&p.colour),
            esc(&p.name),
            if p.active { "playing now".to_string() } else { esc(animal_name(p.animal)) },
            p.daily_minutes,
            mins_short(p.used_minutes),
            minutes_text(p.remaining_minutes),
            back_field("/players"),
            player_fields(&p.name, p.animal, &p.colour, p.daily_minutes),
            back_field("/players"),
            esc(&p.name),
        );
    }
    b += "</div>";
    if let Some(u) = s.last_unknown.as_ref().filter(|u| u.kind == TagKind::Token) {
        b += &format!("<p class=warn>A new token (<span class=tag>{}</span>) is waiting: add it on the <a href=\"/\">Today</a> page.</p>", esc(&u.tag));
    }
    b += &format!(
        "<h2>Add a player by tag ID</h2><div class=card><p class=muted style=\"margin:0\">Usually you just stand the new token in the slot. \
         Use this if you already know its ID.</p><form method=post action=/player>{}\
         <label>Token tag ID</label><input name=tag maxlength=64 required pattern=\"[A-Za-z0-9:_\\-]+\">{}\
         <p></p><button>Add player</button></form></div>",
        back_field("/players"),
        player_fields("", Animal::Panda, "#ffe6b8", 30)
    );
    layout("/players", "Players", s, ok, err, has_pin, &b)
}

// --- Discs --------------------------------------------------------------------------

/// One game file in data/games, for the Discs & games page.
struct GameRow {
    file: String,
    title: String,
    /// "System · year · players · genre"
    facts: String,
    /// who asked for it on the console
    asked: Vec<String>,
    size: u64,
    /// the discs that start it: (tag, colour)
    discs: Vec<(String, String)>,
    playing: bool,
}

fn game_rows(s: &Snapshot, lib: &Lib, games_dir: &Path) -> Vec<GameRow> {
    let mut rows: Vec<GameRow> = s
        .games
        .iter()
        .map(|g| GameRow {
            file: g.clone(),
            title: lib.title(g),
            facts: lib.facts(g),
            asked: s.requests.iter().filter(|r| r.game.eq_ignore_ascii_case(g)).map(|r| r.player.clone()).collect(),
            size: crate::games::game_size(games_dir, g),
            discs: s.discs.iter().filter(|d| &d.game == g).map(|d| (d.tag.clone(), d.colour.clone())).collect(),
            playing: s.game.as_deref() == Some(g.as_str()),
        })
        .collect();
    rows.sort_by_key(|r| r.title.to_lowercase());
    rows
}

const GAME_EXTS: &str = ".nes,.fds,.unf,.unif,.sfc,.smc,.gb,.gbc,.dmg,.gba,.md,.gen,.smd,.sms,.gg,.cue,.bin,.chd,.pbp,.n64,.z64,.v64";

fn discs_page(s: &Snapshot, lib: &Lib, games: &[GameRow], ok: Option<&str>, err: Option<&str>, has_pin: bool) -> String {
    let mut b = head("Discs &amp; games", "Each disc starts one game. Its label colour shows on the TV and the shelf.", "");

    // add games
    b += &format!(
        "<div class=card><h3>Add games</h3>\
         <p class=muted style=\"margin:6px 0 0\">Only add games you own, copied from your own cartridges and discs. \
         NES, SNES, Game Boy / Color / Advance, Mega Drive, Master System, Game Gear, Nintendo 64, and PlayStation \
         (.chd or .pbp, or a .cue together with its .bin files). Up to 1 GB per upload.</p>\
         <form method=post action=/games/upload enctype=multipart/form-data style=\"margin-top:14px\">{}\
         <input type=file name=games multiple required accept=\"{GAME_EXTS}\">\
         <label class=check><input type=checkbox name=overwrite value=yes>Replace games with the same name</label>\
         <button>Upload</button></form></div>",
        back_field("/discs")
    );

    // discs
    b += "<h2>Discs</h2>";
    if s.discs.is_empty() {
        b += "<div class=card><p class=empty>No discs yet. Put a new disc on the well, then pick its game below or on the Today page.</p></div>";
    } else {
        b += "<div class=card><div class=tbl><table><thead><tr><th>Game</th><th>Tag</th><th>Status</th><th></th></tr></thead><tbody>";
        for d in &s.discs {
            let tag = esc(&d.tag);
            let missing = !s.games.iter().any(|g| g == &d.game);
            b += &format!(
                "<tr><td><div class=who>{}<strong>{}</strong></div></td><td><span class=tag>{tag}</span></td><td class=muted>{}</td>\
                 <td class=n><details style=\"border:0;margin:0;padding:0\"><summary class=muted style=\"padding:0\">Edit</summary>\
                 <div style=\"text-align:left;min-width:240px\"><form method=post action=/disc>{}\
                 <input type=hidden name=original_tag value=\"{tag}\"><input type=hidden name=tag value=\"{tag}\">\
                 <label>Game</label><select name=game>{}</select>\
                 <label>Label colour</label><input type=color name=colour value=\"{}\"><p></p><button class=\"wide sm\">Save</button></form>\
                 <form method=post action=/disc/remove style=\"margin-top:8px\">{}<input type=hidden name=tag value=\"{tag}\">\
                 <label class=check><input type=checkbox name=confirm value=yes required>Remove this disc</label>\
                 <button class=\"danger wide sm\">Remove</button></form></div></details></td></tr>",
                swatch(&d.colour),
                esc(&lib.title(&d.game)),
                if d.on_well { "on the console" } else if missing { "<span class=warn>game missing</span>" } else { "" },
                back_field("/discs"),
                game_options(lib, &s.games, &d.game),
                esc(&d.colour.to_ascii_lowercase()),
                back_field("/discs"),
            );
        }
        b += "</tbody></table></div></div>";
    }

    // games
    let new_disc = s.last_unknown.as_ref().filter(|u| u.kind == crate::session::TagKind::Disc);
    b += &format!("<h2>Games <span class=muted style=\"font-weight:400\">({})</span></h2>", games.len());
    if games.is_empty() {
        b += "<div class=card><p class=empty>No games yet. Add some above.</p></div>";
    } else {
        b += "<div class=card><div class=tbl><table><thead><tr><th>Game</th><th class=n>Size</th><th>Disc</th><th></th></tr></thead><tbody>";
        for g in games {
            let file = esc(&g.file);
            let disc = if g.discs.is_empty() {
                match new_disc {
                    Some(u) => format!(
                        "<form method=post action=/disc>{}<input type=hidden name=tag value=\"{}\"><input type=hidden name=game value=\"{file}\">\
                         <input type=hidden name=colour value=\"#e8655a\"><button class=sm>Give it the new disc</button></form>",
                        back_field("/discs"),
                        esc(&u.tag)
                    ),
                    None => "<span class=muted>no disc yet</span>".into(),
                }
            } else {
                g.discs.iter().map(|(_, c)| swatch(c)).collect::<String>() + if g.playing { " <span class=muted>playing</span>" } else { "" }
            };
            let remove = if g.playing {
                "<span class=muted>playing</span>".to_string()
            } else {
                format!(
                    "<details style=\"border:0;margin:0;padding:0\"><summary class=muted style=\"padding:0\">Remove</summary>\
                     <form method=post action=/game/remove style=\"text-align:left;min-width:220px\">{}<input type=hidden name=file value=\"{file}\">\
                     <label class=check><input type=checkbox name=confirm value=yes required>Remove {}{}</label>\
                     <button class=\"danger wide sm\">Move to trash</button></form></details>",
                    back_field("/discs"),
                    esc(&g.title),
                    if g.file.to_ascii_lowercase().ends_with(".cue") { " and its tracks" } else { "" }
                )
            };
            let asked = if g.asked.is_empty() {
                String::new()
            } else {
                format!(" <span class=asked>{} asked</span>", g.asked.iter().map(|n| esc(n)).collect::<Vec<_>>().join(" &amp; "))
            };
            b += &format!(
                "<tr><td><div class=game>{}<div><strong>{}</strong>{asked}<div class=muted style=\"font-size:13px\">{}</div>\
                 <div class=muted style=\"font-size:12px;color:var(--soft)\">{file}</div></div></div></td>\
                 <td class=\"n nw\">{}</td><td>{disc}</td><td class=n>{remove}</td></tr>",
                lib.cover(&g.file, "cov"),
                esc(&g.title),
                esc(&g.facts),
                bytes_text(g.size),
            );
        }
        b += "</tbody></table></div>";
        if new_disc.is_none() && games.iter().any(|g| g.discs.is_empty()) {
            b += "<p class=muted style=\"margin-bottom:0\">To give a game a disc: put a new, unassigned disc on the console's well, then reload this page.</p>";
        }
        b += "</div>";
    }

    b += &format!(
        "<h2>Add a disc by tag ID</h2><div class=card><form method=post action=/disc>{}\
         <div class=two><div><label>Disc tag ID</label><input name=tag maxlength=64 required pattern=\"[A-Za-z0-9:_\\-]+\"></div>\
         <div><label>Label colour</label><input type=color name=colour value=\"#e8655a\"></div></div>\
         <label>Game</label><select name=game required>{}</select><p></p><button>Add disc</button></form></div>",
        back_field("/discs"),
        game_options(lib, &s.games, requested_first(s).unwrap_or(""))
    );
    layout("/discs", "Discs & games", s, ok, err, has_pin, &b)
}

// --- weather and the home screen ------------------------------------------------------

/// The weather card on the Today page.
fn weather_card(home: &crate::weather::Home) -> String {
    let settings = home.settings();
    let Some(place) = settings.location else {
        return "<div class=card style=\"margin-bottom:14px\"><div class=row><div><div class=label>Weather</div>\
                <p style=\"margin:6px 0 0\">Not set up. <span class=muted>Pick your town on the System page and the room's window on the TV shows the real weather.</span></p></div>\
                <a class=\"btn ghost sm\" href=/system#home>Set up</a></div></div>"
            .into();
    };
    let (body, note) = match (home.current(), home.reading()) {
        (Some(w), Some(r)) => (
            format!("<div class=\"num l\">{}</div><div>{}{}</div>", esc(&w.temp_text()), w.sky.label(), if r.is_day { "" } else { " &middot; night" }),
            format!("updated {}", ago_text(r.fetched_at)),
        ),
        _ => (
            "<div style=\"margin-top:6px\">Waiting for the first reading&hellip;</div>".to_string(),
            home.last_error().map(|(e, _)| esc(&e)).unwrap_or_else(|| "checking now".into()),
        ),
    };
    format!(
        "<div class=card style=\"margin-bottom:14px\"><div class=row><div class=label>Weather in {}</div><span class=muted>{note}</span></div>\
         <div style=\"margin-top:8px\">{body}</div></div>",
        esc(place.name.split(',').next().unwrap_or(&place.name))
    )
}

fn ago_text(unix: i64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let m = (now - unix).max(0) / 60;
    match m {
        0 => "just now".into(),
        1 => "a minute ago".into(),
        m if m < 60 => format!("{m} minutes ago"),
        m => format!("{} h ago", m / 60),
    }
}

/// The System page's "Home screen" section: location search, units, clock.
fn home_section(home: &crate::weather::Home, search: Option<&(String, Result<Vec<crate::weather::Place>, String>)>) -> String {
    let settings = home.settings();
    let mut b = String::from("<h2 id=home>Home screen &amp; weather</h2><div class=card>");
    b += "<p class=muted style=\"margin-top:0\">The room on the TV shows the time and, with a location set, the real weather outside \
          (rain, snow, fog, sun, day and night). Weather comes from Open-Meteo, a free service: only the location's \
          latitude and longitude are sent, nothing about your family.</p>";
    match &settings.location {
        Some(p) => {
            let now = match (home.current(), home.reading()) {
                (Some(w), Some(r)) => format!("{}, {} <span class=muted>(updated {})</span>", esc(&w.temp_text()), w.sky.label(), ago_text(r.fetched_at)),
                _ => match home.last_error() {
                    Some((e, _)) => format!("<span class=warn>{}</span>", esc(&e)),
                    None => "<span class=muted>fetching&hellip;</span>".into(),
                },
            };
            b += &format!(
                "<dl><dt>Location</dt><dd>{}</dd><dt>Now</dt><dd>{now}</dd></dl>\
                 <form method=post action=/settings/location style=\"margin-top:10px\"><input type=hidden name=clear value=yes>\
                 <button class=\"ghost sm\">Remove location</button></form>",
                esc(&p.name)
            );
        }
        None => b += "<dl><dt>Location</dt><dd class=muted>Not set: the window shows an ordinary sky for the time of day.</dd></dl>",
    }
    let q = search.map(|(q, _)| q.as_str()).unwrap_or("");
    b += &format!(
        "<form method=get action=/system#home style=\"margin-top:14px\"><label>Find your town or city</label>\
         <div class=row style=\"align-items:stretch;flex-wrap:nowrap\"><input name=place maxlength=80 value=\"{}\" placeholder=\"e.g. Toronto\" required>\
         <button class=sm>Search</button></div></form>",
        esc(q)
    );
    if let Some((_, result)) = search {
        match result {
            Ok(places) if places.is_empty() => b += "<p class=muted>No places found. Check the spelling, or try a bigger town nearby.</p>",
            Ok(places) => {
                b += "<div class=tbl style=\"margin-top:10px\"><table><tbody>";
                for p in places {
                    b += &format!(
                        "<tr><td>{}<div class=muted style=\"font-size:13px\">{:.2}, {:.2}</div></td><td class=n>\
                         <form method=post action=/settings/location><input type=hidden name=name value=\"{}\">\
                         <input type=hidden name=latitude value=\"{}\"><input type=hidden name=longitude value=\"{}\">\
                         <button class=sm>Use this</button></form></td></tr>",
                        esc(&p.name), p.latitude, p.longitude, esc(&p.name), p.latitude, p.longitude
                    );
                }
                b += "</tbody></table></div>";
            }
            Err(e) => b += &format!("<p class=warn>{}</p>", esc(e)),
        }
    }
    let (c, f) = if settings.units.eq_ignore_ascii_case("F") { ("", " checked") } else { (" checked", "") };
    let (h12, h24) = if settings.clock_24h { ("", " checked") } else { (" checked", "") };
    b += &format!(
        "<form method=post action=/settings/display style=\"margin-top:18px\"><div class=two>\
         <div><label>Temperature</label><label class=check><input type=radio name=units value=C{c}>&deg;C</label>\
         <label class=check><input type=radio name=units value=F{f}>&deg;F</label></div>\
         <div><label>Clock</label><label class=check><input type=radio name=clock value=12{h12}>12-hour (4:52 PM)</label>\
         <label class=check><input type=radio name=clock value=24{h24}>24-hour (16:52)</label></div></div>\
         <button class=sm>Save</button></form></div>"
    );
    b
}

// --- History ------------------------------------------------------------------------

/// Monochrome bar chart of minutes per day, with the daily allowance as a dashed line.
fn bar_chart(days: &[(jiff::civil::Date, f64)], allowance: f64, today: jiff::civil::Date) -> String {
    let (w, h, l, r, t, bm) = (720.0, 230.0, 44.0, 12.0, 16.0, 30.0);
    let pw = w - l - r;
    let ph = h - t - bm;
    let peak = days.iter().map(|d| d.1).fold(allowance, f64::max).max(15.0);
    let step = [15.0, 30.0, 60.0, 120.0, 240.0].into_iter().find(|s| peak / s <= 4.0).unwrap_or(480.0);
    let top = (peak / step).ceil() * step;
    let y = |m: f64| t + ph - m / top * ph;
    let mut svg = format!("<svg class=chart viewBox=\"0 0 {w} {h}\" role=img aria-label=\"Minutes played per day\">");
    let mut v = 0.0;
    while v <= top + 0.1 {
        svg += &format!(
            "<line x1=\"{l}\" x2=\"{}\" y1=\"{y:.1}\" y2=\"{y:.1}\" stroke=\"#ecebe7\"/><text x=\"{}\" y=\"{:.1}\" font-size=\"12\" fill=\"#8a8a92\" text-anchor=\"end\">{}</text>",
            w - r,
            l - 8.0,
            y(v) + 4.0,
            if v == 0.0 { "0".to_string() } else if v >= 60.0 && v % 60.0 == 0.0 { format!("{}h", v / 60.0) } else { format!("{v:.0}m") },
            y = y(v)
        );
        v += step;
    }
    let n = days.len().max(1) as f64;
    let slot = pw / n;
    let bw = (slot * 0.62).clamp(3.0, 46.0);
    for (i, (d, m)) in days.iter().enumerate() {
        let x = l + slot * i as f64 + (slot - bw) / 2.0;
        let label = format!("{}: {}", day_text(*d, today), mins_short(*m));
        if *m > 0.0 {
            let top_y = y(*m);
            svg += &format!(
                "<rect x=\"{x:.1}\" y=\"{top_y:.1}\" width=\"{bw:.1}\" height=\"{:.1}\" rx=\"{:.1}\" fill=\"#18181b\"><title>{}</title></rect>",
                (t + ph - top_y).max(1.0),
                (bw / 6.0).min(4.0),
                esc(&label)
            );
        } else {
            svg += &format!("<rect x=\"{x:.1}\" y=\"{:.1}\" width=\"{bw:.1}\" height=\"2\" fill=\"#dedcd6\"><title>{}</title></rect>", t + ph - 2.0, esc(&label));
        }
        let show = days.len() <= 10 || i % 5 == 0 || i + 1 == days.len();
        if show {
            let text = if days.len() <= 10 { weekday(*d).to_string() } else { format!("{}", d.day()) };
            let weight = if *d == today { " font-weight=\"700\" fill=\"#18181b\"" } else { " fill=\"#8a8a92\"" };
            svg += &format!("<text x=\"{:.1}\" y=\"{}\" font-size=\"12\"{weight} text-anchor=\"middle\">{text}</text>", x + bw / 2.0, h - 9.0);
        }
    }
    if allowance > 0.0 {
        let ay = y(allowance);
        svg += &format!(
            "<line x1=\"{l}\" x2=\"{}\" y1=\"{ay:.1}\" y2=\"{ay:.1}\" stroke=\"#18181b\" stroke-dasharray=\"5 5\" stroke-width=\"1.5\" opacity=\".55\"/>\
             <text x=\"{}\" y=\"{:.1}\" font-size=\"12\" fill=\"#18181b\" text-anchor=\"end\" opacity=\".7\">allowance {allowance:.0} min</text>",
            w - r,
            w - r,
            ay - 6.0
        );
    }
    svg + "</svg>"
}

fn history_page(s: &Snapshot, all: &[Entry], sel: Option<&str>, ok: Option<&str>, err: Option<&str>, has_pin: bool) -> String {
    let csv = "<a class=\"btn ghost sm\" href=\"/download/history.csv\">Download CSV</a>";
    let mut b = head("History", "Time actually spent playing (paused time doesn't count).", csv);
    let mut all = all.to_vec();
    if let Some(e) = &s.open_stretch {
        all.push(e.clone()); // the stretch going on now
    }
    if s.players.is_empty() {
        b += "<div class=card><p class=empty>No players yet.</p></div>";
        return layout("/history", "History", s, ok, err, has_pin, &b);
    }
    let p = sel.and_then(|t| s.players.iter().find(|p| p.tag == t)).unwrap_or(&s.players[0]);
    b += "<div class=chips>";
    for q in &s.players {
        b += &format!(
            "<a class=\"chip{}\" href=\"/history?player={}\">{}</a>",
            if q.tag == p.tag { " on" } else { "" },
            url_encode(&q.tag),
            esc(&q.name)
        );
    }
    b += "</div>";
    let today = today();
    let mine = history::for_player(&all, &p.tag, &p.name);
    let week = history::daily(&mine, today, 7);
    let month = history::daily(&mine, today, 30);
    let week_total: f64 = week.iter().map(|d| d.1).sum();
    let month_total: f64 = month.iter().map(|d| d.1).sum();
    let days_played = month.iter().filter(|d| d.1 > 0.5).count();
    let month_start = month.first().map(|d| d.0).unwrap_or(today);
    let recent = history::since(&mine, month_start);
    let games = history::per_game(&recent);
    let today_m = week.last().map(|d| d.1).unwrap_or(0.0);
    b += &format!(
        "<div class=\"grid k\">\
         <div class=card><div class=label>Today</div><div class=num>{}</div><div class=muted>of {} min allowed</div></div>\
         <div class=card><div class=label>Last 7 days</div><div class=num>{}</div><div class=muted>{} a day on average</div></div>\
         <div class=card><div class=label>Last 30 days</div><div class=num>{}</div><div class=muted>played on {days_played} of 30 days</div></div>\
         <div class=card><div class=label>Favourite</div><div class=num style=\"font-size:22px;margin-top:12px\">{}</div><div class=muted>{}</div></div></div>",
        mins_short(today_m),
        p.daily_minutes,
        mins_short(week_total),
        mins_short(week_total / 7.0),
        mins_short(month_total),
        games.first().map(|g| esc(&game_title(&g.0))).unwrap_or_else(|| "&mdash;".into()),
        games.first().map(|g| format!("{} in 30 days", mins_short(g.1))).unwrap_or_else(|| "nothing played yet".into()),
    );
    b += &format!(
        "<h2>This week</h2><div class=card>{}</div><h2>Last 30 days</h2><div class=card>{}</div>",
        bar_chart(&week, p.daily_minutes as f64, today),
        bar_chart(&month, p.daily_minutes as f64, today)
    );
    // most played
    b += "<div class=grid style=\"margin-top:0\"><div><h2>Most played, 30 days</h2><div class=card>";
    if games.is_empty() {
        b += "<p class=empty>Nothing played in the last 30 days.</p>";
    } else {
        let top = games[0].1.max(1.0);
        b += "<div class=tbl><table><thead><tr><th>Game</th><th class=n>Sessions</th><th class=n>Time</th></tr></thead><tbody>";
        for (g, mins, n) in games.iter().take(8) {
            b += &format!(
                "<tr><td><div>{}</div><div class=hbar style=\"width:{:.0}%;margin-top:6px\"></div></td><td class=n>{n}</td><td class=n>{}</td></tr>",
                esc(&game_title(g)),
                mins / top * 100.0,
                mins_short(*mins)
            );
        }
        b += "</tbody></table></div>";
    }
    b += "</div></div>";
    // day by day
    b += "<div><h2>Day by day</h2><div class=card><div class=tbl><table><thead><tr><th>Day</th><th>Games</th><th class=n>Time</th></tr></thead><tbody>";
    let mut any_day = false;
    for (d, m) in month.iter().rev().filter(|d| d.1 > 0.0).take(14) {
        any_day = true;
        let ds = d.to_string();
        let mut names: Vec<String> = mine.iter().filter(|e| e.date == ds).map(|e| game_title(&e.game)).collect();
        names.sort();
        names.dedup();
        b += &format!("<tr><td class=nw>{}</td><td class=muted>{}</td><td class=n>{}</td></tr>", day_text(*d, today), esc(&names.join(", ")), mins_short(*m));
    }
    if !any_day {
        b += "<tr><td colspan=3 class=empty>No play in the last 30 days.</td></tr>";
    }
    b += "</tbody></table></div></div></div></div>";
    // recent sessions
    b += "<h2>Recent sessions</h2><div class=card><div class=tbl><table><thead><tr><th>Day</th><th>Time</th><th>Game</th><th class=n>Played</th></tr></thead><tbody>";
    if mine.is_empty() {
        b += "<tr><td colspan=4 class=empty>No sessions yet.</td></tr>";
    }
    for e in mine.iter().rev().take(25) {
        b += &format!(
            "<tr><td class=nw>{}</td><td class=\"muted nw\">{}&ndash;{}</td><td>{}</td><td class=n>{}</td></tr>",
            date_text(&e.date, today),
            &e.start[..5],
            &e.end[..5],
            esc(&game_title(&e.game)),
            secs_short(e.seconds)
        );
    }
    b += "</tbody></table></div></div>";
    layout("/history", "History", s, ok, err, has_pin, &b)
}

// --- Saves & backup -----------------------------------------------------------------

fn saves_page(s: &Snapshot, saves: &[(String, Vec<SaveRow>)], ok: Option<&str>, err: Option<&str>, has_pin: bool) -> String {
    let mut b = head(
        "Saves &amp; backup",
        "Every game saves itself when the disc is lifted. Back everything up here.",
        "<a class=btn href=\"/download/backup.zip\">Download full backup</a>",
    );
    let today = today();
    b += "<div class=grid>\
          <div class=card><h3>Full backup</h3><p class=muted>One .zip with every save, every player and disc, the settings and the play history. \
          Keep a copy somewhere safe, for a new SD card or a second console.</p>\
          <div class=btns><a class=btn href=\"/download/backup.zip\">Download backup (.zip)</a><a class=\"btn ghost\" href=\"/download/history.csv\">History (.csv)</a></div></div>";
    b += &format!(
        "<div class=card><h3>Restore a backup</h3><p class=muted>Replaces the saves, players, discs and history with the backup's. \
         Whatever is replaced is kept in the console's trash folder.</p>\
         <form method=post action=/restore enctype=multipart/form-data><input type=file name=backup accept=\".zip,application/zip\" required>\
         <label class=check><input type=checkbox name=confirm value=yes required>Replace this console's data with the backup</label>\
         <button class=ghost{}>Restore</button></form>{}</div></div>",
        if s.game.is_some() { " disabled" } else { "" },
        if s.game.is_some() { "<p class=warn>A game is running: lift the disc before restoring.</p>" } else { "" }
    );
    if saves.is_empty() {
        b += "<h2>Saves</h2><div class=card><p class=empty>No saves yet. They appear the first time a game is played.</p></div>";
    }
    for (player, rows) in saves {
        let known = s.players.iter().find(|p| &p.name == player);
        let label = match known {
            Some(p) => format!("<div class=who>{}<span>{}</span></div>", swatch(&p.colour), esc(player)),
            None => format!("{} <span class=muted>(not a current player)</span>", esc(player)),
        };
        let pq = url_encode(player);
        b += &format!(
            "<div class=row style=\"margin:34px 0 12px\"><h2 style=\"margin:0\">{label}</h2>\
             <a class=\"btn ghost sm\" href=\"/download/saves.zip?player={pq}\">Download {}'s saves</a></div><div class=card>",
            esc(player)
        );
        if rows.is_empty() {
            b += "<p class=empty>No game saves yet.</p></div>";
            continue;
        }
        b += "<div class=tbl><table><thead><tr><th>Game</th><th>Save state</th><th>Battery save</th><th></th></tr></thead><tbody>";
        for r in rows {
            let cell = |f: &Option<FileInfo>| match f {
                Some(i) => format!(
                    "<a href=\"/download/save?player={pq}&amp;file={}\" title=\"Download\">{}</a><div class=muted>{}</div>",
                    url_encode(&i.file),
                    bytes_text(i.size),
                    when_text(i.modified, today)
                ),
                None => "<span class=muted>&mdash;</span>".into(),
            };
            let mut actions = String::new();
            for f in [&r.state, &r.srm, &r.bad].into_iter().flatten() {
                actions += &format!(
                    "<form method=post action=/save/delete style=\"margin-top:8px\">{}<input type=hidden name=player value=\"{}\">\
                     <input type=hidden name=file value=\"{}\"><label class=check style=\"margin:4px 0\"><input type=checkbox name=confirm value=yes required>{}</label>\
                     <button class=\"danger sm wide\">Remove</button></form>",
                    back_field("/saves"),
                    esc(player),
                    esc(&f.file),
                    esc(&f.file)
                );
            }
            b += &format!(
                "<tr><td><strong>{}</strong>{}</td><td>{}</td><td>{}</td>\
                 <td class=n><details style=\"border:0;margin:0;padding:0\"><summary class=muted style=\"padding:0\">Remove</summary>\
                 <div style=\"text-align:left;min-width:220px\"><p class=warn>Removed saves go to the trash folder, not lost.</p>{actions}</div></details></td></tr>",
                esc(&stem_title(&r.stem, &s.games)),
                if r.bad.is_some() { "<div class=muted>a damaged save was set aside</div>" } else { "" },
                cell(&r.state),
                cell(&r.srm),
            );
        }
        b += "</tbody></table></div></div>";
    }
    layout("/saves", "Saves & backup", s, ok, err, has_pin, &b)
}

// --- System -------------------------------------------------------------------------

fn system_page(s: &Snapshot, i: &SystemInfo, home: &str, ok: Option<&str>, err: Option<&str>, has_pin: bool) -> String {
    let mut b = head("System", "How the console is doing.", "");
    let disk = match i.disk {
        Some((free, total)) => format!("{} free of {}", bytes_text(free), bytes_text(total)),
        None => "&mdash;".into(),
    };
    let temp = match i.temp_c {
        Some(c) => format!("{c:.0} &deg;C{}", if c >= 80.0 { " (hot: check the vents)" } else if c >= 70.0 { " (warm)" } else { "" }),
        None => "&mdash;".into(),
    };
    let readers = if s.hw.active { "Running" } else { "Off (keyboard stand-ins on this computer)" };
    let reader_err = match &s.hw.reader_error {
        Some((m, ago)) => format!("{} <span class=muted>({} ago)</span>", esc(m), duration_text(Duration::from_secs(*ago))),
        None => "None".into(),
    };
    b += &format!(
        "<div class=grid><div class=card><h3>Console</h3><dl style=\"margin-top:14px\">\
         <dt>Version</dt><dd>Domino {VERSION}</dd><dt>Name</dt><dd>{}</dd><dt>Running for</dt><dd>{}</dd>\
         <dt>CPU temperature</dt><dd>{temp}</dd><dt>Disk</dt><dd>{disk}</dd><dt>Data folder</dt><dd><span class=tag>{}</span></dd></dl></div>\
         <div class=card><h3>Hardware</h3><dl style=\"margin-top:14px\">\
         <dt>Readers &amp; LEDs</dt><dd>{readers}</dd><dt>TV control</dt><dd>{}</dd><dt>Reader problems</dt><dd>{reader_err}</dd></dl></div>\
         <div class=card><h3>Data</h3><dl style=\"margin-top:14px\">\
         <dt>Players</dt><dd>{}</dd><dt>Discs</dt><dd>{}</dd><dt>Games</dt><dd>{}</dd><dt>Saves</dt><dd>{}</dd><dt>History</dt><dd>{} sessions</dd></dl></div></div>",
        esc(&i.host),
        duration_text(i.uptime),
        esc(&i.data_dir),
        if s.hw.cec { "On (HDMI-CEC)" } else { "Off" },
        s.players.len(),
        s.discs.len(),
        s.games.len(),
        bytes_text(i.saves_bytes),
        i.history_lines,
    );
    b += home;
    let current = if has_pin { "<label>Current PIN</label><input name=current type=password inputmode=numeric autocomplete=current-password required>" } else { "" };
    b += &format!(
        "<h2>Dashboard PIN</h2><div class=card><p class=muted style=\"margin-top:0\">{}</p>\
         <form method=post action=/pin>{current}<div class=two><div><label>New PIN</label>\
         <input name=new type=password inputmode=numeric pattern=\"[0-9]{{4,12}}\" autocomplete=new-password></div>\
         <div><label>New PIN again</label><input name=confirm_new type=password inputmode=numeric autocomplete=new-password></div></div>\
         <p class=muted>4 to 12 digits. Leave both empty to remove the PIN.</p><button>Save PIN</button></form></div>",
        if has_pin { "A PIN protects this dashboard." } else { "No PIN: anyone on the home Wi-Fi can open this dashboard. Setting one is recommended." }
    );
    layout("/system", "System", s, ok, err, has_pin, &b)
}


// --- controllers ------------------------------------------------------------------------

/// POSTs from the Controllers page. Bluetooth jobs run on a worker; we only queue them.
fn controllers_post(path: &str, req: &HttpRequest, sh: &Shared) -> Response {
    use crate::controllers::{Job, PadRequest};
    let form = parse_form(&String::from_utf8_lossy(&req.body));
    let port = |name: &str| field(&form, name).parse::<usize>().ok().filter(|p| (1..=4).contains(p));
    let done = |r: Result<String, String>| match r {
        Ok(m) => Response::redirect(&with_msg("/controllers", "ok", &m)),
        Err(m) => Response::redirect(&with_msg("/controllers", "err", &m)),
    };
    let bt = || sh.controllers.bluetooth().ok_or_else(|| "Bluetooth pairing isn't available on this console.".to_string());
    let mac = || field(&form, "mac").trim().to_ascii_uppercase();
    done(match path {
        "/pad/identify" => match port("port") {
            Some(p) if sh.controllers.pads().iter().any(|x| x.port == p) => {
                sh.controllers.request(PadRequest::Identify(p));
                Ok(format!("Player {p}'s controller is rumbling."))
            }
            Some(p) => Err(format!("There's no controller on player {p} now.")),
            None => Err("Pick a controller.".into()),
        },
        "/pad/swap" => match (port("port"), port("to")) {
            (Some(a), Some(b)) if a != b => {
                sh.controllers.request(PadRequest::Swap(a, b));
                Ok(format!("Swapped players {a} and {b}."))
            }
            _ => Err("Pick a different player number.".into()),
        },
        "/bt/scan" => bt().and_then(|b| b.submit(Job::Scan(10))).map(|_| "Looking for controllers for 10 seconds…".into()),
        "/bt/pair" => bt().and_then(|b| b.submit(Job::Pair(mac()))).map(|_| "Pairing… keep the controller in pairing mode.".into()),
        "/bt/connect" => bt().and_then(|b| b.submit(Job::Connect(mac()))).map(|_| "Connecting…".into()),
        "/bt/disconnect" => bt().and_then(|b| b.submit(Job::Disconnect(mac()))).map(|_| "Disconnecting…".into()),
        "/bt/forget" => {
            if field(&form, "confirm") != "yes" {
                Err("Tick the box to forget the controller.".into())
            } else {
                bt().and_then(|b| b.submit(Job::Forget(mac()))).map(|_| "Forgetting…".into())
            }
        }
        _ => Err("Not found.".into()),
    })
}

fn power_html(p: Option<&crate::controllers::Power>) -> String {
    use crate::controllers::Power;
    let meter = |pct: u8| format!("<div class=meter aria-hidden=true><i style=\"width:{pct}%\"></i></div>");
    match p {
        Some(Power::Battery(Some(pct))) => {
            let low = if *pct <= 20 { " <strong>(low: charge it soon)</strong>" } else { "" };
            format!("{}<p class=muted style=\"margin:0\">Battery {pct}%{low}</p>", meter(*pct))
        }
        Some(Power::Battery(None)) => "<p class=muted style=\"margin:12px 0 0\">On battery</p>".into(),
        Some(Power::Charging(Some(pct))) => format!("{}<p class=muted style=\"margin:0\">Charging, {pct}%</p>", meter(*pct)),
        Some(Power::Charging(None)) => "<p class=muted style=\"margin:12px 0 0\">Charging</p>".into(),
        Some(Power::Charged) => format!("{}<p class=muted style=\"margin:0\">Fully charged</p>", meter(100)),
        Some(Power::Wired) => "<p class=muted style=\"margin:12px 0 0\">Powered by its cable</p>".into(),
        None => "<p class=muted style=\"margin:12px 0 0\">Battery level not reported</p>".into(),
    }
}

const PAIR_TIPS: &str = "<details><summary>How to put a controller in pairing mode</summary><dl style=\"margin-top:10px\">\
    <dt>Xbox</dt><dd>Switch it on, then hold the small pair button on top until the Xbox button flashes quickly.</dd>\
    <dt>PlayStation</dt><dd>Hold <b>Share</b> (or <b>Create</b>) and the <b>PS</b> button together until the light bar double-flashes.</dd>\
    <dt>Switch Pro / Joy-Con</dt><dd>Hold the small round sync button until the green lights sweep back and forth.</dd>\
    <dt>8BitDo</dt><dd>Switch it on in X-input or Switch mode, then hold the pair button for 3 seconds until the light flashes fast.</dd>\
    </dl></details>";

fn controllers_page(
    s: &Snapshot,
    pads: &[crate::controllers::PadInfo],
    bt: Option<&crate::controllers::BtView>,
    show_all: bool,
    ok: Option<&str>,
    err: Option<&str>,
    has_pin: bool,
) -> String {
    let mut b = head("Controllers", "Up to four controllers play at once. Each one's player number shows on its lights.", "");
    b += "<h2>Connected now</h2>";
    if pads.is_empty() {
        b += "<div class=card><p class=empty style=\"padding:10px\">No controllers connected. Switch one on, or plug it into a front USB port.</p></div>";
    } else {
        b += "<div class=grid>";
        for p in pads {
            let link = match p.wireless {
                Some(true) => "Wireless",
                Some(false) => "Wired",
                None => "Connected",
            };
            let moves: String = (1..=4)
                .filter(|&n| n != p.port)
                .map(|n| format!("<option value={n}>Player {n}</option>"))
                .collect();
            b += &format!(
                "<div class=card><div class=row style=\"flex-wrap:nowrap\"><div class=who style=\"min-width:0\">\
                 <span class=port aria-label=\"Player {port}\">{port}</span><div style=\"min-width:0\"><h3 style=\"overflow-wrap:anywhere\">{name}</h3>\
                 <p class=muted style=\"margin:2px 0 0\">Player {port} &middot; {link}</p></div></div></div>{power}\
                 <div class=btns><form method=post action=/pad/identify><input type=hidden name=port value={port}>\
                 <button class=\"ghost sm\">Rumble to find it</button></form>\
                 <form method=post action=/pad/swap class=who style=\"gap:6px\"><input type=hidden name=port value={port}>\
                 <button class=\"ghost sm\">Swap with</button>\
                 <select name=to aria-label=\"Swap with\" style=\"min-height:34px;width:auto;padding:4px 8px\">{moves}</select></form></div></div>",
                port = p.port,
                name = esc(&p.name),
                power = power_html(p.power.as_ref()),
            );
        }
        b += "</div>";
    }

    b += "<h2>Bluetooth</h2>";
    let Some(v) = bt else {
        b += if cfg!(target_os = "linux") {
            "<div class=card><p class=muted style=\"margin:0\">Bluetooth pairing isn't available: BlueZ isn't installed or running \
             (<span class=tag>sudo apt install bluez</span>, or run <span class=tag>deploy/setup-pi.sh</span> again).</p></div>"
        } else {
            "<div class=card><p class=muted style=\"margin:0\">On this computer, pair controllers in <b>Settings &rsaquo; Bluetooth &amp; devices</b>. \
             They appear above as soon as they connect. On the console itself, this page pairs them for you.</p></div>"
        };
        return layout("/controllers", "Controllers", s, ok, err, has_pin, &b);
    };

    if let Some(busy) = &v.busy {
        b += &format!(
            "<div class=card><div class=who><span class=spin aria-hidden=true></span><strong>{}</strong></div>\
             <p class=muted style=\"margin:8px 0 0\">This page updates by itself.</p></div>\
             <meta http-equiv=refresh content=3>",
            esc(busy)
        );
    } else if let Some((good, m, at)) = &v.last {
        if at.elapsed() < Duration::from_secs(120) && ok.is_none() && err.is_none() {
            b += &format!("<div class=\"msg {}\" role=status>{}</div>", if *good { "ok" } else { "err" }, esc(m));
        }
    }
    if !v.adapter {
        b += "<div class=card><p class=muted style=\"margin:0\">No Bluetooth adapter found. On a Raspberry Pi 5 it's built in: check \
              <span class=tag>sudo systemctl status bluetooth</span> and <span class=tag>rfkill list</span>.</p></div>";
        return layout("/controllers", "Controllers", s, ok, err, has_pin, &b);
    }
    let busy = v.busy.is_some();
    let dis = if busy { " disabled" } else { "" };

    // paired devices
    b += "<h3 style=\"margin:18px 0 10px\">Paired</h3>";
    if v.paired.is_empty() {
        b += "<div class=card><p class=empty style=\"padding:10px\">No paired controllers yet. Pair one below.</p></div>";
    } else {
        b += "<div class=\"card tbl\"><table><thead><tr><th>Controller</th><th>Status</th><th class=n>Battery</th><th></th></tr></thead><tbody>";
        for d in &v.paired {
            let status = if d.connected { "<strong>Connected</strong>" } else { "<span class=muted>Off</span>" };
            let batt = d.battery.map(|p| format!("{p}%")).unwrap_or_else(|| "&mdash;".into());
            let toggle = if d.connected {
                format!("<form method=post action=/bt/disconnect><input type=hidden name=mac value=\"{m}\"><button class=\"ghost sm\"{dis}>Disconnect</button></form>", m = esc(&d.mac))
            } else {
                format!("<form method=post action=/bt/connect><input type=hidden name=mac value=\"{m}\"><button class=\"ghost sm\"{dis}>Connect</button></form>", m = esc(&d.mac))
            };
            b += &format!(
                "<tr><td><strong>{name}</strong>{kind}<div class=muted><span class=tag>{mac}</span></div></td><td>{status}</td><td class=n>{batt}</td>\
                 <td><div class=btns style=\"margin:0;justify-content:flex-end\">{toggle}\
                 <form method=post action=/bt/forget class=who style=\"gap:4px\"><input type=hidden name=mac value=\"{mac}\">\
                 <label class=check style=\"margin:0;font-size:13px\"><input type=checkbox name=confirm value=yes>Sure</label>\
                 <button class=\"danger sm\"{dis}>Forget</button></form></div></td></tr>",
                name = esc(&d.name),
                kind = if d.is_controller() { "" } else { " <span class=muted>(not a controller)</span>" },
                mac = esc(&d.mac),
            );
        }
        b += "</tbody></table></div>";
    }

    // pairing
    let found: Vec<&crate::controllers::BtDevice> = v.found.iter().filter(|d| show_all || d.is_controller()).collect();
    let hidden = v.found.len() - found.len();
    b += &format!(
        "<h3 style=\"margin:26px 0 10px\">Pair a new controller</h3><div class=card>\
         <ol style=\"margin:0 0 4px;padding-left:20px\"><li>Put the controller in pairing mode (tips below).</li>\
         <li>Press <b>Look for controllers</b> and wait 10 seconds.</li><li>Press <b>Pair</b> next to it.</li></ol>{PAIR_TIPS}\
         <form method=post action=/bt/scan style=\"margin-top:14px\"><button{dis}>Look for controllers</button></form>"
    );
    if v.scanned_at.is_some() {
        if found.is_empty() {
            b += "<p class=muted style=\"margin:14px 0 0\">Nothing found in the last scan.</p>";
        } else {
            b += "<div class=tbl style=\"margin-top:14px\"><table><thead><tr><th>Found</th><th></th></tr></thead><tbody>";
            for d in &found {
                b += &format!(
                    "<tr><td><strong>{}</strong><div class=muted><span class=tag>{}</span></div></td>\
                     <td class=n><form method=post action=/bt/pair><input type=hidden name=mac value=\"{}\"><button class=sm{dis}>Pair</button></form></td></tr>",
                    esc(&d.name),
                    esc(&d.mac),
                    esc(&d.mac)
                );
            }
            b += "</tbody></table></div>";
        }
        if hidden > 0 && !show_all {
            b += &format!("<p class=muted style=\"margin:10px 0 0\">{hidden} other Bluetooth device{} nearby. <a href=\"/controllers?all=1\">Show all devices</a></p>", if hidden == 1 { "" } else { "s" });
        } else if show_all {
            b += "<p class=muted style=\"margin:10px 0 0\"><a href=\"/controllers\">Show controllers only</a></p>";
        }
    }
    b += "</div>";
    layout("/controllers", "Controllers", s, ok, err, has_pin, &b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::{PlayerView, UnknownView};
    use std::io::Cursor;

    fn req(raw: &str) -> Result<HttpRequest, HttpError> {
        read_request(&mut Cursor::new(raw.as_bytes().to_vec()))
    }

    fn snap_with_evil() -> Snapshot {
        Snapshot {
            players: vec![PlayerView {
                tag: "t\"1".into(),
                name: "<b>Evil</b>".into(),
                animal: Animal::Cat,
                colour: "#000000\" onmouseover=\"x".into(),
                daily_minutes: 30,
                used_minutes: 0.0,
                bonus_minutes: 0.0,
                remaining_minutes: 30.0,
                active: true,
            }],
            playing: Some("t\"1".into()),
            phase: Phase::Playing,
            game: Some("<script>.nes".into()),
            game_colour: Some("red\" x=\"".into()),
            games: vec!["<img>.gb".into()],
            last_unknown: Some(UnknownView { tag: "<x>".into(), kind: TagKind::Disc, secs_ago: 5 }),
            requests: vec![crate::library::GameRequest {
                player_tag: "t\"1".into(),
                player: "<b>Evil</b>".into(),
                game: "<img>.gb".into(),
                at: "2026-12-19 18:22".into(),
            }],
            ..Default::default()
        }
    }

    fn request(tag: &str, name: &str, game: &str, at: &str) -> crate::library::GameRequest {
        crate::library::GameRequest { player_tag: tag.into(), player: name.into(), game: game.into(), at: at.into() }
    }

    #[test]
    fn covers_are_served_only_from_the_library() {
        let d = std::env::temp_dir().join(format!("discd-covers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("covers")).unwrap();
        let png = |rest: &[u8]| [&b"\x89PNG\r\n\x1a\n"[..], rest].concat();
        std::fs::write(d.join("secret.png"), png(b"secret")).unwrap();
        std::fs::write(d.join("covers").join("Red.png"), png(b"red")).unwrap();
        std::fs::write(d.join("covers").join("Fake.png"), b"<html>not a png").unwrap();
        let toml = r#"
[[game]]
file = "Pokemon Red.gb"
cover = "Red.png"

[[game]]
file = "Evil.gb"
cover = "../secret.png"

[[game]]
file = "Fake.gb"
cover = "Fake.png"
"#;
        std::fs::write(d.join("library.toml"), toml).unwrap();
        let r = cover_response(&d, "pokemon red.gb");
        assert_eq!((r.status, r.content_type), ("200 OK", "image/png"));
        assert!(r.body.ends_with(b"red") && r.extra.iter().any(|h| h.starts_with("Cache-Control: max-age")));
        for bad in ["Evil.gb", "../secret.png", r"..\secret.png", "Fake.gb", "Missing.gb", "", "covers/Red.png"] {
            assert_eq!(cover_response(&d, bad).status, "404 Not Found", "{bad}");
        }
        // pages use the cover when it's there, initials when it isn't
        let lib = Lib::load(&d);
        assert!(lib.cover("Pokemon Red.gb", "cov").contains("src=\"/cover?file=Pokemon+Red.gb\""));
        assert!(lib.cover("Evil.gb", "cov").contains("class=\"cov ph\""));
        assert!(lib.cover("Super Mario World.sfc", "cov").contains(">SM<"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn asked_for_cards() {
        let today = today();
        let yesterday = today.yesterday().unwrap();
        let mut snap = Snapshot {
            games: vec!["Pokemon Gold.gbc".into(), "Kirby 64.z64".into()],
            requests: vec![
                request("t1", "Mia", "Pokemon Gold.gbc", &format!("{today} 18:22")),
                request("t2", "Bo", "Kirby 64.z64", &format!("{yesterday} 09:10")),
                request("t2", "Bo", "Pokemon Gold.gbc", &format!("{today} 18:30")),
            ],
            ..Default::default()
        };
        let lib = Lib::empty();
        let html = asked_for(&snap, &lib);
        assert_eq!(html.matches("<div class=card>").count(), 2, "one card per game");
        assert!(html.contains("Mia asked today at 18:22<br>Bo asked today at 18:30"));
        assert!(html.contains("Bo asked yesterday at 09:10"));
        assert!(html.contains("Put a new disc on the well"));
        // two children asked for Gold: its Clear clears both (no player_tag); Kirby's is Bo's
        assert_eq!(html.matches("name=player_tag").count(), 1);
        // a new disc waiting: offer it
        snap.last_unknown = Some(UnknownView { tag: "04:AB".into(), kind: TagKind::Disc, secs_ago: 3 });
        let html = asked_for(&snap, &lib);
        assert_eq!(html.matches("Give it the new disc").count(), 2);
        // a game with a disc already
        snap.discs.push(crate::session::DiscView { tag: "d1".into(), game: "Kirby 64.z64".into(), colour: "#123456".into(), on_well: false });
        let html = asked_for(&snap, &lib);
        assert!(html.contains("Already on a disc") && html.matches("Give it the new disc").count() == 1);
        assert_eq!(requested_first(&snap), Some("Pokemon Gold.gbc"));
        // the Today tab counts the games asked for
        assert!(page_with(&snap, &lib, &[], "", None, None, false).contains("<span class=badge aria-label=\"2 asked for\">2</span>"));
        assert!(asked_for(&Snapshot::default(), &lib).is_empty());
    }

    /// With DISCD_SAMPLE_DATA set to a folder holding a library.toml and covers/, writes
    /// today.html and discs.html there with sample requests (covers and the font pointed
    /// at local files), for checking the layout in a browser.
    #[test]
    fn write_sample_pages() {
        let Some(dir) = std::env::var_os("DISCD_SAMPLE_DATA").map(std::path::PathBuf::from) else { return };
        let lib = Lib::load(&dir);
        let today = today();
        let player = |tag: &str, name: &str, animal, colour: &str| PlayerView {
            tag: tag.into(),
            name: name.into(),
            animal,
            colour: colour.into(),
            daily_minutes: 45,
            used_minutes: 12.0,
            bonus_minutes: 0.0,
            remaining_minutes: 33.0,
            active: false,
        };
        let snap = Snapshot {
            players: vec![player("t1", "Mia", Animal::Panda, "#FFE6B8"), player("t2", "Bo", Animal::Bear, "#B8D8FF")],
            games: lib.lib.games.iter().map(|g| g.file.clone()).collect(),
            discs: vec![crate::session::DiscView { tag: "d1".into(), game: "Super Mario World.sfc".into(), colour: "#E8655A".into(), on_well: false }],
            requests: vec![
                request("t1", "Mia", "Pokemon Gold.gbc", &format!("{today} 18:22")),
                request("t2", "Bo", "Kirby 64.z64", &format!("{} 09:10", today.yesterday().unwrap())),
                request("t1", "Mia", "Kirby 64.z64", &format!("{today} 17:05")),
                request("t2", "Bo", "Super Mario World.sfc", &format!("{today} 16:40")),
            ],
            ..Default::default()
        };
        let font = std::path::absolute("assets/Nunito-ExtraBold.ttf").unwrap().to_string_lossy().replace('\\', "/");
        let fix = |html: String| {
            let mut out = html.replace("url(/font.ttf)", &format!("url(file:///{font})"));
            for g in &lib.lib.games {
                if !g.cover.is_empty() {
                    let cov = dir.join("covers").join(&g.cover).to_string_lossy().replace('\\', "/");
                    out = out.replace(&format!("/cover?file={}", esc(&url_encode(&g.file))), &format!("file:///{cov}"));
                }
            }
            out
        };
        let rows = game_rows(&snap, &lib, Path::new("."));
        std::fs::write(dir.join("today.html"), fix(page_with(&snap, &lib, &[], "", None, None, false))).unwrap();
        std::fs::write(dir.join("discs.html"), fix(discs_page(&snap, &lib, &rows, None, None, false))).unwrap();
        let mut waiting = snap.clone();
        waiting.last_unknown = Some(UnknownView { tag: "04:A2:19:7C".into(), kind: TagKind::Disc, secs_ago: 20 });
        std::fs::write(dir.join("today-new-disc.html"), fix(page_with(&waiting, &lib, &[], "", None, None, false))).unwrap();
    }

    #[test]
    fn small_formatting_helpers() {
        assert_eq!(initials("The Legend of Zelda: Ocarina of Time"), "LZ");
        assert_eq!(initials("Pokémon Gold"), "PG");
        assert_eq!(initials("Tetris & Dr. Mario"), "TD");
        assert_eq!(initials("..."), "?");
        let today: jiff::civil::Date = "2026-12-19".parse().unwrap();
        assert_eq!(asked_when("2026-12-19 18:22", today), "today at 18:22");
        assert_eq!(asked_when("2026-12-17 08:05", today), "on Thu 17 Dec at 08:05");
        assert_eq!(asked_when("garbled", today), "on garbled");
    }

    /// Writes the Controllers page with sample data when DISCD_WRITE_SAMPLES is set
    /// (for checking the layout in a browser); otherwise just checks it renders safely.
    #[test]
    fn controllers_page_renders() {
        use crate::controllers::{BtDevice, BtView, PadInfo, Power};
        let pads = vec![
            PadInfo { port: 1, name: "Xbox Wireless Controller".into(), wireless: Some(true), power: Some(Power::Battery(Some(72))) },
            PadInfo { port: 2, name: "DualSense <Wireless> Controller".into(), wireless: Some(true), power: Some(Power::Charging(Some(15))) },
            PadInfo { port: 3, name: "8BitDo SN30 Pro".into(), wireless: Some(false), power: Some(Power::Wired) },
        ];
        let dev = |mac: &str, name: &str, paired: bool, connected: bool, battery: Option<u8>, icon: &str| BtDevice {
            mac: mac.into(),
            name: name.into(),
            paired,
            trusted: paired,
            connected,
            battery,
            icon: icon.into(),
            class: None,
            appearance: None,
        };
        let mut v = BtView {
            adapter: true,
            powered: true,
            paired: vec![
                dev("98:B6:E9:12:34:56", "Xbox Wireless Controller", true, true, Some(72), "input-gaming"),
                dev("1C:A0:B8:AA:BB:CC", "Wireless Controller", true, false, None, "input-gaming"),
            ],
            found: vec![
                dev("E4:17:D8:01:02:03", "Pro Controller", false, false, None, "input-gaming"),
                dev("00:11:22:33:44:55", "Kitchen Speaker", false, false, None, "audio-card"),
            ],
            scanned_at: Some(Instant::now()),
            ..Default::default()
        };
        let html = controllers_page(&Snapshot::default(), &pads, Some(&v), false, None, None, false);
        assert!(html.contains("Pro Controller") && !html.contains("Kitchen Speaker"));
        assert!(html.contains("1 other Bluetooth device"));
        assert!(!html.contains("<Wireless>"), "names are escaped");
        v.busy = Some("Pairing Pro Controller…".into());
        let busy = controllers_page(&Snapshot::default(), &pads, Some(&v), true, None, None, false);
        assert!(busy.contains("http-equiv=refresh") && busy.contains("Kitchen Speaker") && busy.contains(" disabled"));
        if let Some(dir) = std::env::var_os("DISCD_WRITE_SAMPLES") {
            let dir = std::path::PathBuf::from(dir);
            std::fs::write(dir.join("controllers.html"), html).unwrap();
            std::fs::write(dir.join("controllers-busy.html"), busy).unwrap();
        }
    }

    #[test]
    fn parses_requests() {
        let r = req("GET /?ok=hi HTTP/1.1\r\nHost: console:8080\r\nCookie: a=1; dc_session=xyz\r\n\r\n").unwrap();
        assert_eq!((r.method.as_str(), r.path.as_str(), r.query.as_str()), ("GET", "/", "ok=hi"));
        assert_eq!(r.header("host"), Some("console:8080"));
        assert_eq!(r.cookie("dc_session"), Some("xyz"));
        let r = req("POST /bonus HTTP/1.1\r\nHost: x\r\nContent-Length: 18\r\n\r\ntag=t1&minutes=15EXTRA").unwrap();
        assert_eq!(r.body, b"tag=t1&minutes=15E");
    }

    #[test]
    fn rejects_malformed_and_oversized() {
        assert_eq!(req("GARBAGE\r\n\r\n"), Err(HttpError::Malformed));
        assert_eq!(req("GET nopath HTTP/1.1\r\n\r\n"), Err(HttpError::Malformed));
        assert_eq!(req("GET / FTP/1.0\r\n\r\n"), Err(HttpError::Malformed));
        assert_eq!(req("get / HTTP/1.1\r\n\r\n"), Err(HttpError::Malformed));
        assert_eq!(req("GET / HTTP/1.1\r\nNoColon\r\n\r\n"), Err(HttpError::Malformed));
        assert_eq!(req("POST / HTTP/1.1\r\nContent-Length: abc\r\n\r\n"), Err(HttpError::Malformed));
        assert_eq!(req("POST / HTTP/1.1\r\nContent-Length: 10\r\n\r\nshort"), Err(HttpError::Malformed));
        assert_eq!(req("POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n"), Err(HttpError::Malformed));
        assert_eq!(req(&format!("POST / HTTP/1.1\r\nContent-Length: {}\r\n\r\n", MAX_BODY + 1)), Err(HttpError::TooLarge));
        // only /restore may be big, and only when there's somewhere to stream it
        assert_eq!(req(&format!("POST /restore HTTP/1.1\r\nContent-Length: {}\r\n\r\n", MAX_BODY + 1)), Err(HttpError::TooLarge));
        let huge = format!("GET / HTTP/1.1\r\nX: {}\r\n\r\n", "a".repeat(MAX_HEADER + 10));
        assert_eq!(req(&huge), Err(HttpError::TooLarge));
        assert_eq!(req("GET / HTTP/1.1\r\nHost: x\r\n"), Err(HttpError::Malformed)); // ended early
        assert_eq!(req(""), Err(HttpError::Io));
    }

    #[test]
    fn uploads_stream_to_a_file_with_a_size_limit() {
        let dir = std::env::temp_dir().join(format!("discd-upload-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let body = vec![b'z'; 40_000];
        let mut raw = format!("POST /restore HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\n\r\n", body.len()).into_bytes();
        raw.extend_from_slice(&body);
        let open = |_: &str, _: &[(String, String)], _: usize| -> Result<(), String> { Ok(()) };
        let up = Some((dir.as_path(), &open as UploadGate));
        let r = read_request_with(&mut Cursor::new(raw), up).unwrap();
        let f = r.upload.clone().unwrap();
        assert_eq!(std::fs::read(&f).unwrap().len(), 40_000);
        assert!(r.body.is_empty());
        std::fs::remove_file(&f).unwrap();
        let too_big = format!("POST /restore HTTP/1.1\r\nContent-Length: {}\r\n\r\n", MAX_UPLOAD + 1);
        assert_eq!(read_request_with(&mut Cursor::new(too_big.into_bytes()), up), Err(HttpError::TooLarge));
        // a cut-off upload leaves no temp file behind
        let cut = b"POST /restore HTTP/1.1\r\nContent-Length: 100\r\n\r\nshort".to_vec();
        assert_eq!(read_request_with(&mut Cursor::new(cut), up), Err(HttpError::Malformed));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        // game uploads may be bigger, and the gate can refuse before anything is stored
        let game = format!("POST /games/upload HTTP/1.1\r\nContent-Length: {}\r\n\r\n", MAX_UPLOAD + 1);
        let closed = |_: &str, _: &[(String, String)], _: usize| -> Result<(), String> { Err("Log in first.".into()) };
        assert_eq!(
            read_request_with(&mut Cursor::new(game.clone().into_bytes()), Some((dir.as_path(), &closed as UploadGate))),
            Err(HttpError::Refused("Log in first.".into()))
        );
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "a refused upload stores nothing");
        let huge = format!("POST /games/upload HTTP/1.1\r\nContent-Length: {}\r\n\r\n", MAX_GAME_UPLOAD + 1);
        assert_eq!(read_request_with(&mut Cursor::new(huge.into_bytes()), up), Err(HttpError::TooLarge));
        // without upload streaming (the parser tests), big bodies are just too large
        assert_eq!(read_request(&mut Cursor::new(game.into_bytes())), Err(HttpError::TooLarge));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn multipart_bodies() {
        let body = b"--XyZ\r\nContent-Disposition: form-data; name=\"confirm\"\r\n\r\nyes\r\n\
--XyZ\r\nContent-Disposition: form-data; name=\"backup\"; filename=\"b.zip\"\r\nContent-Type: application/zip\r\n\r\nPK\x03\x04\r\n--Xy\0data\r\n--XyZ--\r\n";
        let parts = parse_multipart(body, "multipart/form-data; boundary=XyZ").unwrap();
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].name, "confirm");
        assert_eq!(&body[parts[0].start..parts[0].end], b"yes");
        assert_eq!(parts[1].filename.as_deref(), Some("b.zip"));
        assert_eq!(&body[parts[1].start..parts[1].end], b"PK\x03\x04\r\n--Xy\0data");
        assert!(parse_multipart(body, "application/x-www-form-urlencoded").is_err());
        assert!(parse_multipart(b"--XyZ\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\nno end", "multipart/form-data; boundary=XyZ").is_err());
        assert!(parse_multipart(body, "multipart/form-data; boundary=\"XyZ\"").is_ok());
    }

    #[test]
    fn decodes_forms() {
        let f = parse_form("name=Ada+L%C3%B6velace&tag=04%3AA1&empty=&bad=%zz%4&plus=a%2Bb&noval");
        assert_eq!(field(&f, "name"), "Ada Lövelace");
        assert_eq!(field(&f, "tag"), "04:A1");
        assert_eq!(field(&f, "empty"), "");
        assert_eq!(field(&f, "bad"), "%zz%4");
        assert_eq!(field(&f, "plus"), "a+b");
        assert_eq!(field(&f, "noval"), "");
        assert_eq!(url_decode(&url_encode("Gave Ada 15 more minutes & a hug?")), "Gave Ada 15 more minutes & a hug?");
    }

    #[test]
    fn escapes_html_on_every_page() {
        assert_eq!(esc(r#"<script>alert("x")</script>&'"#), "&lt;script&gt;alert(&quot;x&quot;)&lt;/script&gt;&amp;&#39;");
        assert_eq!(json_str("a\"b\\c</script>\n"), "\"a\\\"b\\\\c\\u003c/script>\\u000a\"");
        let snap = snap_with_evil();
        let evil_entry = Entry {
            date: "2026-12-19".into(),
            start: "10:00:00".into(),
            end: "10:10:00".into(),
            player_tag: "t\"1".into(),
            player: "<b>Evil</b>".into(),
            game: "<script>.nes".into(),
            seconds: 600,
        };
        let saves = vec![("<b>Evil</b>".to_string(), vec![SaveRow { stem: "<i>".into(), state: Some(FileInfo { file: "<i>.state".into(), size: 10, modified: None }), ..Default::default() }])];
        let info = SystemInfo { uptime: Duration::from_secs(5), host: "<h>".into(), disk: None, temp_c: None, saves_bytes: 0, history_lines: 0, data_dir: "<d>".into() };
        let pages = [
            page_with(&snap, &Lib::empty(), std::slice::from_ref(&evil_entry), "", Some("<i>ok</i>"), Some("\"err\""), false),
            players_page(&snap, None, None, true),
            discs_page(&snap, &Lib::empty(), &game_rows(&snap, &Lib::empty(), Path::new(".")), None, None, false),
            history_page(&snap, std::slice::from_ref(&evil_entry), None, None, None, false),
            saves_page(&snap, &saves, None, None, false),
            system_page(&snap, &info, "", None, None, false),
        ];
        for html in &pages {
            for raw in ["<b>Evil</b>", "<img>", "<x>", "<i>ok</i>", "onmouseover=\"x", "t\"1", "<script>.nes", "<h>", "<d>", "red\" x="] {
                assert!(!html.contains(raw), "unescaped: {raw}");
            }
        }
        assert!(pages[0].contains("&lt;b&gt;Evil&lt;/b&gt;"));
    }

    #[test]
    fn origin_check() {
        let mk = |h: &str| req(&format!("POST /stop HTTP/1.1\r\nHost: console.local:8080\r\n{h}\r\n")).unwrap();
        assert!(same_origin(&mk("Origin: http://console.local:8080\r\n")));
        assert!(same_origin(&mk("Referer: http://console.local:8080/?ok=1\r\n")));
        assert!(same_origin(&mk("")));
        assert!(!same_origin(&mk("Origin: http://evil.example\r\n")));
        assert!(!same_origin(&mk("Origin: null\r\n")));
        assert!(!same_origin(&mk("Referer: http://console.local:8080.evil.example/\r\n")));
    }

    #[test]
    fn forms_become_commands() {
        let snap = Snapshot {
            players: vec![PlayerView {
                tag: "t1".into(),
                name: "Ada".into(),
                animal: Animal::Bear,
                colour: "#FFFFFF".into(),
                daily_minutes: 30,
                used_minutes: 0.0,
                bonus_minutes: 0.0,
                remaining_minutes: 30.0,
                active: false,
            }],
            games: vec!["Kirby 64.z64".into()],
            ..Default::default()
        };
        let f = |s: &str| parse_form(s);
        assert!(matches!(command_from_form("/bonus", &f("tag=t1&minutes=-5"), &snap), Ok(Command::Bonus { minutes, .. }) if minutes == -5.0));
        assert!(command_from_form("/bonus", &f("tag=t1&minutes=lots"), &snap).is_err());
        assert!(command_from_form("/player/remove", &f("tag=t1"), &snap).is_err(), "needs the confirm box");
        assert!(matches!(command_from_form("/player/remove", &f("tag=t1&confirm=yes"), &snap), Ok(Command::RemovePlayer { .. })));
        match command_from_form("/player/retag", &f("tag=new-tag&player=t1"), &snap) {
            Ok(Command::SavePlayer { original_tag, player }) => {
                assert_eq!(original_tag.as_deref(), Some("t1"));
                assert_eq!((player.tag.as_str(), player.name.as_str(), player.animal), ("new-tag", "Ada", Animal::Bear));
            }
            other => panic!("{other:?}"),
        }
        assert!(command_from_form("/player", &f("tag=x&name=A&animal=dragon&colour=%23000000&daily_minutes=5"), &snap).is_err());
        assert!(command_from_form("/save/delete", &f("player=Ada&file=a.state"), &snap).is_err(), "needs the confirm box");
        assert!(matches!(command_from_form("/save/delete", &f("player=Ada&file=a.state&confirm=yes"), &snap), Ok(Command::TrashSave { .. })));
        match command_from_form("/request/dismiss", &f("player_tag=t1&game=Kirby+64.z64"), &snap) {
            Ok(Command::DismissRequest { player_tag, game }) => assert_eq!((player_tag.as_deref(), game.as_str()), (Some("t1"), "Kirby 64.z64")),
            other => panic!("{other:?}"),
        }
        assert!(matches!(command_from_form("/request/dismiss", &f("game=a.gb"), &snap), Ok(Command::DismissRequest { player_tag: None, .. })));
        assert!(command_from_form("/request/dismiss", &f("player_tag=t1"), &snap).is_err(), "needs a game");
        match command_from_form("/play", &f("player=t1&game=Kirby+64.z64"), &snap) {
            Ok(Command::Launch { player_tag, game }) => assert_eq!((player_tag.as_str(), game.as_str()), ("t1", "Kirby 64.z64")),
            other => panic!("{other:?}"),
        }
        assert!(command_from_form("/play", &f("player=t1&game=..%2Fetc%2Fpasswd"), &snap).is_err(), "only games on the console");
        assert!(matches!(command_from_form("/play/stop", &f(""), &snap), Ok(Command::StopGame)));
        assert!(matches!(command_from_form("/tv", &f("to=2.0.0.0"), &snap), Ok(Command::Tv { to }) if to == "2.0.0.0"));
        assert!(matches!(command_from_form("/tv", &f("to=domino"), &snap), Ok(Command::Tv { .. })));
        assert!(command_from_form("/tv", &f("to=%3Brm+-rf"), &snap).is_err(), "only inputs, nothing for the shell");
        assert!(command_from_form("/nope", &f(""), &snap).is_err());
        assert_eq!(back_to(&f("back=%2Fsaves")), "/saves");
        assert_eq!(back_to(&f("back=https%3A%2F%2Fevil.example")), "/", "only our own pages");
    }

    #[test]
    fn pin_lines_in_discd_toml() {
        let dir = std::env::temp_dir().join(format!("discd-pin-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("discd.toml");
        std::fs::write(&p, "# settings\ndashboard_port = 80\n\n[hardware]\nenabled = true\ndashboard_pin_note = 1\n").unwrap();
        write_pin(&p, Some("4321")).unwrap();
        let t = std::fs::read_to_string(&p).unwrap();
        assert!(t.starts_with("# settings\ndashboard_pin = \"4321\"\n"), "{t}");
        assert!(t.contains("[hardware]\nenabled = true"));
        write_pin(&p, Some("9999")).unwrap();
        let t = std::fs::read_to_string(&p).unwrap();
        assert_eq!(t.matches("dashboard_pin =").count(), 1);
        assert!(t.contains("\"9999\""));
        write_pin(&p, None).unwrap();
        let t = std::fs::read_to_string(&p).unwrap();
        assert!(!t.contains("dashboard_pin ="));
        assert!(t.contains("dashboard_pin_note = 1"), "a key under a table is left alone");
        let parsed: toml::Table = toml::from_str(&t).unwrap();
        assert!(parsed.contains_key("hardware"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn filenames_and_names_are_safe() {
        assert_eq!(safe_filename("Ada \"x\"/../evil.zip"), "Ada__x__.._evil.zip");
        assert_eq!(safe_filename("..."), "download");
        assert!(!plain_name("../x"));
        assert!(!plain_name(".trash"));
        assert!(plain_name("Ada Lovelace"));
    }

    #[test]
    fn chart_scales_and_labels() {
        let today: jiff::civil::Date = "2026-12-19".parse().unwrap();
        let mut days = vec![];
        let mut d = today;
        for i in 0..7 {
            days.push((d, (i * 10) as f64));
            d = d.yesterday().unwrap();
        }
        days.reverse();
        let svg = bar_chart(&days, 30.0, today);
        assert!(svg.starts_with("<svg") && svg.ends_with("</svg>"));
        assert!(svg.contains("allowance 30 min"));
        assert_eq!(svg.matches("<rect").count(), 7);
        assert!(svg.contains(">Sat<"), "the 19th of Dec 2026 is a Saturday");
    }
}
