//! The weather outside, for the room's window and the home screen.
//!
//! The types here are the contract between the fetcher and the screens, which draw
//! `WeatherNow` in the window and the clock/weather chip.
//!
//! The fetcher (`Home`) asks Open-Meteo (free, no API key) for the current weather at the
//! location the parent picked on the dashboard, every 15 minutes and straight after the
//! location changes. It runs `curl` (built into Windows 10+, installed on the Pi) rather
//! than linking a TLS library. Only the latitude and longitude leave the house.
//!
//! The last good reading is cached in `data/weather.json`, so the window shows the right
//! weather straight after a restart. A reading older than 3 hours counts as unknown: the
//! screens then draw an ordinary sky for the time of day, not a guess.
//!
//! The parent's choices (location, °C/°F, 12/24-hour clock) live in `data/settings.toml`.

use log::{info, warn};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// What the sky is doing, simplified from WMO weather codes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sky {
    Clear,
    PartlyCloudy,
    Cloudy,
    Fog,
    Drizzle,
    Rain,
    HeavyRain,
    Snow,
    HeavySnow,
    Thunder,
}

impl Sky {
    /// WMO weather interpretation code (as Open-Meteo reports it) to a Sky.
    pub fn from_wmo(code: u32) -> Sky {
        match code {
            0 | 1 => Sky::Clear,
            2 => Sky::PartlyCloudy,
            3 => Sky::Cloudy,
            45 | 48 => Sky::Fog,
            51..=57 => Sky::Drizzle,
            61 | 63 | 66 | 80 | 81 => Sky::Rain,
            65 | 67 | 82 => Sky::HeavyRain,
            71 | 73 | 77 | 85 => Sky::Snow,
            75 | 86 => Sky::HeavySnow,
            95..=99 => Sky::Thunder,
            _ => Sky::Cloudy,
        }
    }

    /// A short label for the home screen.
    pub fn label(self) -> &'static str {
        match self {
            Sky::Clear => "Clear",
            Sky::PartlyCloudy => "Partly cloudy",
            Sky::Cloudy => "Cloudy",
            Sky::Fog => "Foggy",
            Sky::Drizzle => "Drizzle",
            Sky::Rain => "Rain",
            Sky::HeavyRain => "Heavy rain",
            Sky::Snow => "Snow",
            Sky::HeavySnow => "Heavy snow",
            Sky::Thunder => "Thunderstorm",
        }
    }
}

/// The current weather, ready to draw.
#[derive(Clone, Debug, PartialEq)]
pub struct WeatherNow {
    pub sky: Sky,
    /// temperature in the display unit
    pub temp: f32,
    /// 'C' or 'F'
    pub unit: char,
    /// daylight at the console's location (from the weather service)
    pub is_day: bool,
    /// km/h, for how much the trees sway and rain slants
    pub wind_kmh: f32,
    /// 0..1, how hard it's raining or snowing (0 when dry)
    pub intensity: f32,
    /// e.g. "Toronto"
    pub place: String,
}

impl WeatherNow {
    /// "3°C" style text.
    pub fn temp_text(&self) -> String {
        format!("{:.0}°{}", self.temp, self.unit)
    }
}

// --- settings ---------------------------------------------------------------------------

/// A place the parent picked from the location search.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    /// e.g. "Toronto, Ontario, Canada"
    pub name: String,
    pub latitude: f64,
    pub longitude: f64,
}

/// The home screen's settings, in `data/settings.toml`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HomeSettings {
    /// where the weather comes from (none: no weather in the window)
    #[serde(default)]
    pub location: Option<Place>,
    /// "C" or "F"
    #[serde(default = "default_units")]
    pub units: String,
    #[serde(default)]
    pub clock_24h: bool,
}

fn default_units() -> String {
    "C".into()
}

impl Default for HomeSettings {
    fn default() -> Self {
        HomeSettings { location: None, units: default_units(), clock_24h: false }
    }
}

impl HomeSettings {
    pub fn path(data_dir: &Path) -> PathBuf {
        data_dir.join("settings.toml")
    }

    /// Read `settings.toml`; a missing or unreadable file gives the defaults.
    pub fn load(data_dir: &Path) -> HomeSettings {
        let path = Self::path(data_dir);
        match std::fs::read_to_string(&path) {
            Ok(text) => toml::from_str(&text).unwrap_or_else(|e| {
                warn!("ignoring {}: {e}", path.display());
                HomeSettings::default()
            }),
            Err(_) => HomeSettings::default(),
        }
    }

    pub fn save(&self, data_dir: &Path) -> Result<(), String> {
        let body = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        let text = format!("# Domino home screen: set from the parent dashboard (System page).\n\n{body}");
        crate::console::write_durable(&Self::path(data_dir), text.as_bytes()).map_err(|e| format!("{e:#}"))
    }

    fn fahrenheit(&self) -> bool {
        self.units.eq_ignore_ascii_case("F")
    }
}

// --- Open-Meteo -------------------------------------------------------------------------

/// What Open-Meteo said, in metric, plus when we asked.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reading {
    pub code: u32,
    pub temp_c: f32,
    pub is_day: bool,
    pub wind_kmh: f32,
    /// mm in the last hour
    pub precip_mm: f32,
    pub place: String,
    pub latitude: f64,
    pub longitude: f64,
    /// unix seconds
    pub fetched_at: i64,
}

/// A reading older than this counts as unknown.
pub const STALE_SECS: i64 = 3 * 3600;
const REFRESH: Duration = Duration::from_secs(15 * 60);
const RETRY: Duration = Duration::from_secs(2 * 60);

#[derive(Deserialize)]
struct ForecastJson {
    current: CurrentJson,
}

#[derive(Deserialize)]
struct CurrentJson {
    temperature_2m: f32,
    weather_code: u32,
    #[serde(default)]
    is_day: u8,
    #[serde(default)]
    wind_speed_10m: f32,
    #[serde(default)]
    precipitation: f32,
}

/// Parse Open-Meteo's `/v1/forecast?current=...` answer.
pub fn parse_forecast(json: &str, place: &Place, fetched_at: i64) -> Result<Reading, String> {
    let f: ForecastJson = serde_json::from_str(json).map_err(|e| format!("unexpected weather answer: {e}"))?;
    let c = f.current;
    if !c.temperature_2m.is_finite() || c.temperature_2m.abs() > 80.0 {
        return Err("unexpected temperature in the weather answer".into());
    }
    Ok(Reading {
        code: c.weather_code,
        temp_c: c.temperature_2m,
        is_day: c.is_day != 0,
        wind_kmh: c.wind_speed_10m.max(0.0),
        precip_mm: c.precipitation.max(0.0),
        place: place.name.clone(),
        latitude: place.latitude,
        longitude: place.longitude,
        fetched_at,
    })
}

#[derive(Deserialize)]
struct GeoJson {
    #[serde(default)]
    results: Vec<GeoResult>,
}

#[derive(Deserialize)]
struct GeoResult {
    name: String,
    latitude: f64,
    longitude: f64,
    #[serde(default)]
    admin1: Option<String>,
    #[serde(default)]
    country: Option<String>,
}

/// Parse Open-Meteo's geocoding answer into places, "Name, Region, Country".
pub fn parse_geocoding(json: &str) -> Result<Vec<Place>, String> {
    let g: GeoJson = serde_json::from_str(json).map_err(|e| format!("unexpected search answer: {e}"))?;
    Ok(g.results
        .into_iter()
        .filter(|r| r.latitude.is_finite() && r.longitude.is_finite() && r.latitude.abs() <= 90.0 && r.longitude.abs() <= 180.0)
        .map(|r| {
            let mut name = r.name;
            for extra in [r.admin1, r.country].into_iter().flatten() {
                if !extra.is_empty() && extra != name {
                    name = format!("{name}, {extra}");
                }
            }
            Place { name, latitude: r.latitude, longitude: r.longitude }
        })
        .collect())
}

impl Reading {
    /// How hard it's raining or snowing, 0..1. Uses the measured amount, but never
    /// less than the weather code implies (the hour's total lags a fresh shower).
    pub fn intensity(&self, sky: Sky) -> f32 {
        let floor = match sky {
            Sky::Drizzle => 0.25,
            Sky::Rain => 0.5,
            Sky::HeavyRain => 0.9,
            Sky::Snow => 0.45,
            Sky::HeavySnow => 0.85,
            Sky::Thunder => 0.8,
            _ => return 0.0,
        };
        (self.precip_mm / 4.0).clamp(0.0, 1.0).max(floor)
    }

    /// Ready to draw, in the parent's units; None once it's too old to trust.
    pub fn to_now(&self, settings: &HomeSettings, now: i64) -> Option<WeatherNow> {
        if now - self.fetched_at > STALE_SECS || now < self.fetched_at - 600 {
            return None;
        }
        let sky = Sky::from_wmo(self.code);
        let (temp, unit) = if settings.fahrenheit() { (self.temp_c * 9.0 / 5.0 + 32.0, 'F') } else { (self.temp_c, 'C') };
        Some(WeatherNow {
            sky,
            temp,
            unit,
            is_day: self.is_day,
            wind_kmh: self.wind_kmh,
            intensity: self.intensity(sky),
            place: short_place(&self.place),
        })
    }
}

/// "Toronto, Ontario, Canada" -> "Toronto"
fn short_place(name: &str) -> String {
    name.split(',').next().unwrap_or(name).trim().to_string()
}

fn unix_now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Percent-encode a query value.
fn query_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out += &format!("%{b:02X}"),
        }
    }
    out
}

fn forecast_url(p: &Place) -> String {
    format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.4}&longitude={:.4}\
         &current=temperature_2m,weather_code,is_day,wind_speed_10m,precipitation&timezone=auto",
        p.latitude, p.longitude
    )
}

/// GET a URL with curl (no TLS library in discd). Up to 10 s.
fn http_get(url: &str) -> Result<String, String> {
    let mut cmd = std::process::Command::new("curl");
    cmd.args(["-fsS", "--max-time", "10", "--proto", "=https", url]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: no console flashing up
    }
    let out = cmd.output().map_err(|e| format!("curl isn't available ({e})"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("the weather service didn't answer ({})", err.trim()));
    }
    String::from_utf8(out.stdout).map_err(|_| "the weather service sent something odd".into())
}

/// Search for a place by name (the dashboard's location search). Blocks up to 10 s.
pub fn geocode(name: &str) -> Result<Vec<Place>, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 80 {
        return Err("Type a town or city name.".into());
    }
    let url = format!(
        "https://geocoding-api.open-meteo.com/v1/search?name={}&count=6&language=en&format=json",
        query_encode(name)
    );
    parse_geocoding(&http_get(&url)?)
}

// --- the shared state: settings + latest reading, and the fetch thread -------------------

struct State {
    settings: HomeSettings,
    reading: Option<Reading>,
    last_error: Option<(String, i64)>,
}

/// The home screen's settings and the weather outside, shared by the main loop (which
/// draws them) and the dashboard (which changes the settings).
pub struct Home {
    data_dir: PathBuf,
    state: Mutex<State>,
    wake: Mutex<Sender<()>>,
}

impl Home {
    /// Load settings and the cached reading, and start the fetch thread.
    pub fn start(data_dir: &Path) -> Arc<Home> {
        let settings = HomeSettings::load(data_dir);
        let reading = std::fs::read_to_string(cache_path(data_dir))
            .ok()
            .and_then(|t| serde_json::from_str::<Reading>(&t).ok())
            // a cached reading for somewhere else isn't this house's weather
            .filter(|r| settings.location.as_ref().is_some_and(|p| same_place(p, r)));
        let (tx, rx) = mpsc::channel();
        let home = Arc::new(Home {
            data_dir: data_dir.to_path_buf(),
            state: Mutex::new(State { settings, reading, last_error: None }),
            wake: Mutex::new(tx),
        });
        let h = home.clone();
        let spawned = std::thread::Builder::new().name("weather".into()).spawn(move || h.run(rx));
        if let Err(e) = spawned {
            warn!("weather thread: {e}");
        }
        home
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn settings(&self) -> HomeSettings {
        self.lock().settings.clone()
    }

    pub fn clock_24h(&self) -> bool {
        self.lock().settings.clock_24h
    }

    /// The weather to draw now (None: no location, no reading yet, or too old).
    pub fn current(&self) -> Option<WeatherNow> {
        let s = self.lock();
        s.reading.as_ref().and_then(|r| r.to_now(&s.settings, unix_now()))
    }

    /// The raw latest reading and when it came (for the dashboard).
    pub fn reading(&self) -> Option<Reading> {
        self.lock().reading.clone()
    }

    /// The last fetch problem and when (unix seconds), if the latest fetch failed.
    pub fn last_error(&self) -> Option<(String, i64)> {
        self.lock().last_error.clone()
    }

    /// Change the settings (saved durably); a new location fetches straight away.
    pub fn update(&self, settings: HomeSettings) -> Result<(), String> {
        settings.save(&self.data_dir)?;
        let moved = {
            let mut s = self.lock();
            let moved = s.settings.location != settings.location;
            if moved {
                s.reading = None;
                s.last_error = None;
            }
            s.settings = settings;
            moved
        };
        if moved {
            let _ = std::fs::remove_file(cache_path(&self.data_dir));
            if let Ok(tx) = self.wake.lock() {
                let _ = tx.send(());
            }
        }
        Ok(())
    }

    fn run(&self, wake: Receiver<()>) {
        let mut logged_at: Option<i64> = None;
        loop {
            let place = self.lock().settings.location.clone();
            let mut next = REFRESH;
            if let Some(place) = place {
                let fresh = self.lock().reading.as_ref().is_some_and(|r| unix_now() - r.fetched_at < REFRESH.as_secs() as i64 - 5);
                if !fresh {
                    match http_get(&forecast_url(&place)).and_then(|j| parse_forecast(&j, &place, unix_now())) {
                        Ok(r) => {
                            info!(
                                "weather in {}: {} {:.0}°C ({})",
                                short_place(&place.name),
                                Sky::from_wmo(r.code).label(),
                                r.temp_c,
                                if r.is_day { "day" } else { "night" }
                            );
                            if let Ok(json) = serde_json::to_string_pretty(&r) {
                                let _ = crate::console::write_durable(&cache_path(&self.data_dir), json.as_bytes());
                            }
                            let mut s = self.lock();
                            // the location may have changed while we were asking
                            if s.settings.location.as_ref() == Some(&place) {
                                s.reading = Some(r);
                                s.last_error = None;
                            }
                            logged_at = None;
                        }
                        Err(e) => {
                            let now = unix_now();
                            if logged_at.is_none_or(|t| now - t >= 3600) {
                                warn!("weather: {e}");
                                logged_at = Some(now);
                            }
                            self.lock().last_error = Some((e, now));
                            next = RETRY;
                        }
                    }
                } else if let Some(r) = self.lock().reading.as_ref() {
                    let age = (unix_now() - r.fetched_at).max(0) as u64;
                    next = REFRESH.saturating_sub(Duration::from_secs(age)).max(Duration::from_secs(5));
                }
            }
            match wake.recv_timeout(next) {
                Ok(()) | Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
        }
    }
}

fn cache_path(data_dir: &Path) -> PathBuf {
    data_dir.join("weather.json")
}

fn same_place(p: &Place, r: &Reading) -> bool {
    (p.latitude - r.latitude).abs() < 1e-6 && (p.longitude - r.longitude).abs() < 1e-6
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A real Open-Meteo answer (Toronto, a snowy December evening), trimmed.
    const FORECAST: &str = r#"{"latitude":43.70455,"longitude":-79.4046,"generationtime_ms":0.05,"utc_offset_seconds":-18000,
        "timezone":"America/Toronto","timezone_abbreviation":"GMT-5","elevation":175.0,
        "current_units":{"time":"iso8601","interval":"seconds","temperature_2m":"°C","weather_code":"wmo code","is_day":"","wind_speed_10m":"km/h","precipitation":"mm"},
        "current":{"time":"2026-12-19T17:00","interval":900,"temperature_2m":-2.4,"weather_code":73,"is_day":0,"wind_speed_10m":14.8,"precipitation":0.6}}"#;

    const GEO: &str = r#"{"results":[
        {"id":6167865,"name":"Toronto","latitude":43.70011,"longitude":-79.4163,"country":"Canada","admin1":"Ontario"},
        {"id":4174300,"name":"Toronto","latitude":38.44,"longitude":-83.38,"country":"United States","admin1":"Ohio"},
        {"id":1,"name":"Nowhere","latitude":999.0,"longitude":0.0}],"generationtime_ms":0.6}"#;

    fn toronto() -> Place {
        Place { name: "Toronto, Ontario, Canada".into(), latitude: 43.70011, longitude: -79.4163 }
    }

    #[test]
    fn wmo_codes_map_to_skies() {
        assert_eq!(Sky::from_wmo(0), Sky::Clear);
        assert_eq!(Sky::from_wmo(2), Sky::PartlyCloudy);
        assert_eq!(Sky::from_wmo(3), Sky::Cloudy);
        assert_eq!(Sky::from_wmo(45), Sky::Fog);
        assert_eq!(Sky::from_wmo(53), Sky::Drizzle);
        assert_eq!(Sky::from_wmo(63), Sky::Rain);
        assert_eq!(Sky::from_wmo(82), Sky::HeavyRain);
        assert_eq!(Sky::from_wmo(73), Sky::Snow);
        assert_eq!(Sky::from_wmo(75), Sky::HeavySnow);
        assert_eq!(Sky::from_wmo(95), Sky::Thunder);
        assert_eq!(Sky::from_wmo(1234), Sky::Cloudy);
    }

    #[test]
    fn parses_a_forecast_and_converts_units() {
        let r = parse_forecast(FORECAST, &toronto(), 1_000_000).unwrap();
        assert_eq!(r.code, 73);
        assert!(!r.is_day);
        assert!((r.temp_c + 2.4).abs() < 1e-4);
        let mut s = HomeSettings { location: Some(toronto()), ..Default::default() };
        let now = r.to_now(&s, 1_000_100).unwrap();
        assert_eq!(now.sky, Sky::Snow);
        assert_eq!(now.unit, 'C');
        assert_eq!(now.temp_text(), "-2°C");
        assert_eq!(now.place, "Toronto");
        assert!(now.intensity >= 0.45 && now.intensity <= 1.0);
        s.units = "F".into();
        let f = r.to_now(&s, 1_000_100).unwrap();
        assert_eq!(f.unit, 'F');
        assert!((f.temp - 27.68).abs() < 0.01);
        // too old to trust
        assert!(r.to_now(&s, 1_000_000 + STALE_SECS + 1).is_none());
        assert!(parse_forecast("{\"nope\":1}", &toronto(), 0).is_err());
        assert!(parse_forecast("not json", &toronto(), 0).is_err());
    }

    #[test]
    fn dry_weather_has_no_intensity() {
        let mut r = parse_forecast(FORECAST, &toronto(), 0).unwrap();
        r.code = 0;
        r.precip_mm = 0.0;
        assert_eq!(r.intensity(Sky::Clear), 0.0);
        r.precip_mm = 20.0;
        assert_eq!(r.intensity(Sky::HeavyRain), 1.0);
    }

    #[test]
    fn parses_geocoding_results() {
        let places = parse_geocoding(GEO).unwrap();
        assert_eq!(places.len(), 2, "out-of-range coordinates are dropped");
        assert_eq!(places[0].name, "Toronto, Ontario, Canada");
        assert_eq!(places[1].name, "Toronto, Ohio, United States");
        assert!(parse_geocoding(r#"{"generationtime_ms":0.3}"#).unwrap().is_empty(), "no results is fine");
    }

    #[test]
    fn settings_round_trip() {
        let d = std::env::temp_dir().join(format!("discd-settings-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(HomeSettings::load(&d), HomeSettings::default());
        let s = HomeSettings { location: Some(toronto()), units: "F".into(), clock_24h: true };
        s.save(&d).unwrap();
        assert_eq!(HomeSettings::load(&d), s);
        std::fs::write(HomeSettings::path(&d), "units = [").unwrap();
        assert_eq!(HomeSettings::load(&d), HomeSettings::default(), "a broken file gives the defaults");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn encodes_queries() {
        assert_eq!(query_encode("São Paulo"), "S%C3%A3o%20Paulo");
        assert_eq!(query_encode("a&b=c"), "a%26b%3Dc");
    }
}
