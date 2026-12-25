//! Loading and running one libretro core.
//!
//! libretro callbacks are plain C functions with no user pointer, so the data they read
//! and write lives in one global `HOST` (frame, audio, input, options, directories). The
//! frontend never holds the lock while calling into the core, so callbacks can take it.

use crate::libretro::*;
use anyhow::{Context, Result, bail};
use libloading::Library;
use log::{debug, info, warn};
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_uint, c_void};
use std::path::{Path, PathBuf};
use std::cell::RefCell;
use std::sync::{LazyLock, Mutex, MutexGuard};

thread_local! {
    /// The private GL context of a hardware-rendered core (N64), on the thread running it.
    static GL: RefCell<Option<crate::glcore::GlCore>> = const { RefCell::new(None) };
}

/// Pressed buttons and stick positions for one controller port.
#[derive(Clone, Copy, Default, Debug)]
pub struct PadState {
    /// bit n = RETRO_DEVICE_ID_JOYPAD_n
    pub buttons: u16,
    /// left x, left y, right x, right y
    pub analog: [i16; 4],
}

pub const MAX_PORTS: usize = 4;

/// The last frame the core produced.
#[derive(Default)]
pub struct Frame {
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub pitch: usize,
    pub format: c_uint,
}

impl Frame {
    /// The visible pixels as packed 8-bit RGB, top row first.
    pub fn to_rgb(&self) -> Vec<u8> {
        let (w, h) = (self.width as usize, self.height as usize);
        let mut out = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            let row = &self.data[y * self.pitch..];
            for x in 0..w {
                let (r, g, b) = match self.format {
                    RETRO_PIXEL_FORMAT_XRGB8888 => {
                        let p = u32::from_le_bytes(row[x * 4..x * 4 + 4].try_into().unwrap());
                        ((p >> 16) as u8, (p >> 8) as u8, p as u8)
                    }
                    RETRO_PIXEL_FORMAT_RGB565 => {
                        let p = u16::from_le_bytes([row[x * 2], row[x * 2 + 1]]) as u32;
                        (expand(p >> 11, 5), expand(p >> 5 & 0x3f, 6), expand(p & 0x1f, 5))
                    }
                    _ => {
                        let p = u16::from_le_bytes([row[x * 2], row[x * 2 + 1]]) as u32;
                        (expand(p >> 10 & 0x1f, 5), expand(p >> 5 & 0x1f, 5), expand(p & 0x1f, 5))
                    }
                };
                out.extend_from_slice(&[r, g, b]);
            }
        }
        out
    }
}

/// Scale an n-bit colour channel to 8 bits.
fn expand(v: u32, bits: u32) -> u8 {
    let v = v & ((1 << bits) - 1);
    ((v << (8 - bits)) | (v >> (2 * bits - 8).min(bits))) as u8
}

struct Host {
    pixel_format: c_uint,
    frame: Frame,
    new_frame: bool,
    audio: Vec<i16>,
    pads: [PadState; MAX_PORTS],
    /// core option key -> chosen value
    options: HashMap<String, CString>,
    /// options the user set in discd.toml; these win over the core's defaults
    option_overrides: HashMap<String, String>,
    options_changed: bool,
    system_dir: CString,
    save_dir: CString,
    username: CString,
    av: retro_system_av_info,
    av_changed: bool,
    shutdown: bool,
    /// set when the core asked for hardware (GL) rendering
    hw: Option<retro_hw_render_callback>,
}

impl Host {
    fn new() -> Self {
        Host {
            pixel_format: RETRO_PIXEL_FORMAT_0RGB1555,
            frame: Frame::default(),
            new_frame: false,
            audio: Vec::with_capacity(4096),
            pads: [PadState::default(); MAX_PORTS],
            options: HashMap::new(),
            option_overrides: HashMap::new(),
            options_changed: false,
            system_dir: CString::default(),
            save_dir: CString::default(),
            username: CString::default(),
            av: retro_system_av_info::default(),
            av_changed: false,
            shutdown: false,
            hw: None,
        }
    }
}

static HOST: LazyLock<Mutex<Host>> = LazyLock::new(|| Mutex::new(Host::new()));

fn host() -> MutexGuard<'static, Host> {
    // a panic inside a callback must not wedge every later call
    HOST.lock().unwrap_or_else(|e| e.into_inner())
}

fn cstr(p: *const c_char) -> String {
    if p.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
    }
}

fn path_cstring(p: &Path) -> CString {
    CString::new(p.to_string_lossy().as_bytes()).unwrap_or_default()
}

// --- callbacks the core calls ------------------------------------------------------

unsafe extern "C" fn environment(cmd: c_uint, data: *mut c_void) -> bool {
    let mut h = host();
    unsafe {
        match cmd {
            ENV_GET_CAN_DUPE => {
                *(data as *mut bool) = true;
                true
            }
            ENV_GET_OVERSCAN => {
                *(data as *mut bool) = false;
                true
            }
            ENV_GET_SYSTEM_DIRECTORY => {
                *(data as *mut *const c_char) = h.system_dir.as_ptr();
                true
            }
            ENV_GET_SAVE_DIRECTORY => {
                *(data as *mut *const c_char) = h.save_dir.as_ptr();
                true
            }
            ENV_GET_USERNAME => {
                *(data as *mut *const c_char) = h.username.as_ptr();
                true
            }
            ENV_SET_PIXEL_FORMAT => {
                let fmt = *(data as *const c_uint);
                if fmt <= RETRO_PIXEL_FORMAT_RGB565 {
                    h.pixel_format = fmt;
                    true
                } else {
                    false
                }
            }
            ENV_SET_VARIABLES => {
                // array of {key, "Description; default|other|..."} ending in a null key
                let mut v = data as *const retro_variable;
                while !(*v).key.is_null() {
                    let key = cstr((*v).key);
                    let desc = cstr((*v).value);
                    let default = desc
                        .split_once("; ")
                        .map(|(_, opts)| opts.split('|').next().unwrap_or("").to_string())
                        .unwrap_or_default();
                    let value = h.option_overrides.get(&key).cloned().unwrap_or(default);
                    debug!("core option {key} = {value}");
                    h.options.insert(key, CString::new(value).unwrap_or_default());
                    v = v.add(1);
                }
                true
            }
            ENV_GET_VARIABLE => {
                let var = &mut *(data as *mut retro_variable);
                let key = cstr(var.key);
                match h.options.get(&key) {
                    Some(v) => {
                        var.value = v.as_ptr();
                        true
                    }
                    None => {
                        var.value = std::ptr::null();
                        false
                    }
                }
            }
            ENV_GET_VARIABLE_UPDATE => {
                *(data as *mut bool) = std::mem::take(&mut h.options_changed);
                true
            }
            ENV_GET_CORE_OPTIONS_VERSION => false, // cores fall back to SET_VARIABLES
            ENV_GET_INPUT_BITMASKS => true,
            ENV_GET_LANGUAGE => {
                *(data as *mut c_uint) = 0; // English
                true
            }
            ENV_GET_AUDIO_VIDEO_ENABLE => {
                *(data as *mut i32) = 3;
                true
            }
            ENV_GET_FASTFORWARDING => {
                *(data as *mut bool) = false;
                true
            }
            ENV_GET_TARGET_REFRESH_RATE => {
                *(data as *mut f32) = 60.0;
                true
            }
            ENV_GET_INPUT_MAX_USERS => {
                *(data as *mut c_uint) = MAX_PORTS as c_uint;
                true
            }
            ENV_SET_GEOMETRY => {
                h.av.geometry = *(data as *const retro_game_geometry);
                h.av_changed = true;
                true
            }
            ENV_SET_SYSTEM_AV_INFO => {
                h.av = *(data as *const retro_system_av_info);
                h.av_changed = true;
                true
            }
            ENV_SET_MESSAGE => {
                let m = &*(data as *const retro_message);
                info!("core says: {}", cstr(m.msg));
                true
            }
            ENV_SHUTDOWN => {
                h.shutdown = true;
                true
            }
            ENV_SET_SERIALIZATION_QUIRKS => true,
            ENV_SET_HW_RENDER => {
                let cb = &mut *(data as *mut retro_hw_render_callback);
                match cb.context_type {
                    RETRO_HW_CONTEXT_OPENGLES2
                    | RETRO_HW_CONTEXT_OPENGLES3
                    | RETRO_HW_CONTEXT_OPENGLES_VERSION
                    | RETRO_HW_CONTEXT_OPENGL
                    | RETRO_HW_CONTEXT_OPENGL_CORE => {
                        cb.get_current_framebuffer = Some(hw_current_framebuffer);
                        cb.get_proc_address = Some(hw_get_proc_address);
                        info!(
                            "core wants {:?} {}.{} hardware rendering",
                            gl_api(cb.context_type),
                            cb.version_major,
                            cb.version_minor
                        );
                        h.hw = Some(*cb);
                        true
                    }
                    other => {
                        warn!("core wants hardware context type {other} (Vulkan?); only OpenGL / GLES are supported");
                        false
                    }
                }
            }
            ENV_GET_PREFERRED_HW_RENDER => {
                *(data as *mut c_uint) = RETRO_HW_CONTEXT_OPENGLES3;
                true
            }
            ENV_SET_HW_SHARED_CONTEXT => true,
            // mupen64plus-next calls rumble and perf functions without null checks, so a
            // core must get real functions back (no rumble motors; a simple clock).
            ENV_GET_RUMBLE_INTERFACE => {
                (*(data as *mut retro_rumble_interface)).set_rumble_state = Some(set_rumble_state);
                true
            }
            ENV_GET_PERF_INTERFACE => {
                *(data as *mut retro_perf_callback) = retro_perf_callback {
                    get_time_usec: Some(perf_time_usec),
                    get_cpu_features: Some(perf_cpu_features),
                    get_perf_counter: Some(perf_counter),
                    perf_register: Some(perf_register),
                    perf_start: Some(perf_start),
                    perf_stop: Some(perf_stop),
                    perf_log: Some(perf_log),
                };
                true
            }
            ENV_GET_CLEAR_ALL_THREAD_WAITS_CB => {
                *(data as *mut Option<retro_clear_thread_waits_t>) = Some(clear_thread_waits);
                true
            }
            ENV_SET_CORE_OPTIONS_DISPLAY => true,
            // accepted and ignored
            ENV_SET_INPUT_DESCRIPTORS
            | ENV_SET_CONTROLLER_INFO
            | ENV_SET_MEMORY_MAPS
            | ENV_SET_SUBSYSTEM_INFO
            | ENV_SET_SUPPORT_ACHIEVEMENTS
            | ENV_SET_PERFORMANCE_LEVEL
            | ENV_SET_SUPPORT_NO_GAME => true,
            // printf-style, so the callback is a C shim (retro_log.c) that formats the
            // line and hands it to core_log. mupen64plus-next calls it without a null check.
            ENV_GET_LOG_INTERFACE => {
                discd_set_log_sink(core_log);
                (*(data as *mut retro_log_callback)).log = Some(discd_retro_log);
                true
            }
            _ => {
                debug!("unhandled environment call {cmd:#x}");
                false
            }
        }
    }
}

unsafe extern "C" {
    fn discd_retro_log(level: c_uint, fmt: *const c_char, ...);
    fn discd_set_log_sink(sink: unsafe extern "C" fn(level: c_uint, msg: *const c_char));
}

/// A core's log line, already formatted by retro_log.c. Logged under the target "core", so
/// `RUST_LOG=info,core=warn` quiets chatty cores.
unsafe extern "C" fn core_log(level: c_uint, msg: *const c_char) {
    if msg.is_null() {
        return;
    }
    let text = unsafe { CStr::from_ptr(msg) }.to_string_lossy();
    let text = text.trim_end();
    if text.is_empty() {
        return;
    }
    let level = match level {
        0 => log::Level::Debug,
        1 => log::Level::Info,
        2 => log::Level::Warn,
        _ => log::Level::Error,
    };
    log::log!(target: "core", level, "{text}");
}

unsafe extern "C" fn set_rumble_state(_port: c_uint, _effect: c_uint, _strength: u16) -> bool {
    false
}

static PERF_EPOCH: LazyLock<std::time::Instant> = LazyLock::new(std::time::Instant::now);

unsafe extern "C" fn perf_time_usec() -> i64 {
    PERF_EPOCH.elapsed().as_micros() as i64
}

unsafe extern "C" fn perf_counter() -> u64 {
    PERF_EPOCH.elapsed().as_nanos() as u64
}

unsafe extern "C" fn perf_cpu_features() -> u64 {
    if cfg!(target_arch = "aarch64") { RETRO_SIMD_NEON | RETRO_SIMD_ASIMD } else { 0 }
}

unsafe extern "C" fn perf_register(c: *mut retro_perf_counter) {
    if let Some(c) = unsafe { c.as_mut() } {
        c.registered = true;
    }
}

unsafe extern "C" fn perf_start(c: *mut retro_perf_counter) {
    if let Some(c) = unsafe { c.as_mut() } {
        c.call_cnt += 1;
        c.start = unsafe { perf_counter() };
    }
}

unsafe extern "C" fn perf_stop(c: *mut retro_perf_counter) {
    if let Some(c) = unsafe { c.as_mut() } {
        c.total += unsafe { perf_counter() }.saturating_sub(c.start);
    }
}

unsafe extern "C" fn perf_log() {}

unsafe extern "C" fn clear_thread_waits(_clear_threads: c_uint, _data: *mut c_void) -> bool {
    true
}

unsafe extern "C" fn hw_current_framebuffer() -> usize {
    GL.with(|g| g.borrow().as_ref().map_or(0, |gl| gl.fbo as usize))
}

unsafe extern "C" fn hw_get_proc_address(sym: *const c_char) -> *mut c_void {
    GL.with(|g| g.borrow().as_ref().map_or(std::ptr::null_mut(), |gl| gl.get_proc_address(sym)))
}

unsafe extern "C" fn video_refresh(data: *const c_void, width: c_uint, height: c_uint, pitch: usize) {
    if data.is_null() {
        return; // duplicate of the last frame
    }
    if data == RETRO_HW_FRAME_BUFFER_VALID {
        let mut h = host();
        let bottom_left = h.hw.is_some_and(|cb| cb.bottom_left_origin);
        let f = &mut h.frame;
        GL.with(|g| {
            if let Some(gl) = g.borrow().as_ref() {
                gl.read_frame(width, height, bottom_left, &mut f.data);
            }
        });
        f.width = width;
        f.height = height;
        f.pitch = width as usize * 4;
        f.format = RETRO_PIXEL_FORMAT_XRGB8888;
        h.new_frame = true;
        return;
    }
    let _ = pitch;
    let mut h = host();
    let len = pitch * height as usize;
    let src = unsafe { std::slice::from_raw_parts(data as *const u8, len) };
    let fmt = h.pixel_format;
    let f = &mut h.frame;
    f.data.clear();
    f.data.extend_from_slice(src);
    f.width = width;
    f.height = height;
    f.pitch = pitch;
    f.format = fmt;
    h.new_frame = true;
}

unsafe extern "C" fn audio_sample(left: i16, right: i16) {
    let mut h = host();
    h.audio.push(left);
    h.audio.push(right);
}

unsafe extern "C" fn audio_sample_batch(data: *const i16, frames: usize) -> usize {
    let src = unsafe { std::slice::from_raw_parts(data, frames * 2) };
    host().audio.extend_from_slice(src);
    frames
}

unsafe extern "C" fn input_poll() {}

unsafe extern "C" fn input_state(port: c_uint, device: c_uint, index: c_uint, id: c_uint) -> i16 {
    let h = host();
    let Some(pad) = h.pads.get(port as usize) else { return 0 };
    match device & 0xff {
        RETRO_DEVICE_JOYPAD => {
            if id == RETRO_DEVICE_ID_JOYPAD_MASK {
                pad.buttons as i16
            } else if id < 16 {
                ((pad.buttons >> id) & 1) as i16
            } else {
                0
            }
        }
        RETRO_DEVICE_ANALOG => {
            let i = (index * 2 + id) as usize;
            if index <= RETRO_DEVICE_INDEX_ANALOG_RIGHT && id <= RETRO_DEVICE_ID_ANALOG_Y {
                pad.analog[i]
            } else {
                0
            }
        }
        _ => 0,
    }
}

// --- the core itself ------------------------------------------------------------------

struct Api {
    init: unsafe extern "C" fn(),
    deinit: unsafe extern "C" fn(),
    api_version: unsafe extern "C" fn() -> c_uint,
    get_system_info: unsafe extern "C" fn(*mut retro_system_info),
    get_system_av_info: unsafe extern "C" fn(*mut retro_system_av_info),
    set_controller_port_device: unsafe extern "C" fn(c_uint, c_uint),
    run: unsafe extern "C" fn(),
    serialize_size: unsafe extern "C" fn() -> usize,
    serialize: unsafe extern "C" fn(*mut c_void, usize) -> bool,
    unserialize: unsafe extern "C" fn(*const c_void, usize) -> bool,
    load_game: unsafe extern "C" fn(*const retro_game_info) -> bool,
    unload_game: unsafe extern "C" fn(),
    get_memory_data: unsafe extern "C" fn(c_uint) -> *mut c_void,
    get_memory_size: unsafe extern "C" fn(c_uint) -> usize,
}

fn gl_api(context_type: c_uint) -> crate::glcore::GlApi {
    match context_type {
        RETRO_HW_CONTEXT_OPENGL => crate::glcore::GlApi::Desktop { core: false },
        RETRO_HW_CONTEXT_OPENGL_CORE => crate::glcore::GlApi::Desktop { core: true },
        _ => crate::glcore::GlApi::Gles,
    }
}

/// Run `f` with a hardware core's GL context current (and SDL's restored after);
/// with no hardware core, just run it.
fn with_gl<R>(f: impl FnOnce() -> R) -> R {
    let active = GL.with(|g| {
        let mut g = g.borrow_mut();
        if let Some(gl) = g.as_mut() {
            gl.begin();
            true
        } else {
            false
        }
    });
    let r = f();
    if active {
        GL.with(|g| {
            if let Some(gl) = g.borrow_mut().as_mut() {
                gl.end();
            }
        });
    }
    r
}

/// Where a core finds BIOS files and writes its own files, and who is playing.
pub struct Dirs {
    pub system: PathBuf,
    pub save: PathBuf,
    pub username: String,
}

pub struct Core {
    api: Api,
    pub name: String,
    pub av: retro_system_av_info,
    game_loaded: bool,
    _game_path: CString,
    _game_data: Vec<u8>,
    _lib: Library, // last: dropped after everything that points into it
}

/// Frames an N64 game runs before a save state is loaded into it (see restore_state).
const N64_BOOT_FRAMES: u32 = 150;

impl Core {
    /// Load a core library and start a game with it.
    pub fn load(core_path: &Path, game_path: &Path, dirs: &Dirs, options: &HashMap<String, String>) -> Result<Core> {
        {
            let mut h = host();
            *h = Host::new();
            h.system_dir = path_cstring(&dirs.system);
            h.save_dir = path_cstring(&dirs.save);
            h.username = CString::new(dirs.username.clone()).unwrap_or_default();
            h.option_overrides = options.clone();
        }

        let lib = unsafe { Library::new(core_path) }
            .with_context(|| format!("loading core {}", core_path.display()))?;
        macro_rules! sym {
            ($name:literal) => {
                *unsafe { lib.get(concat!($name, "\0").as_bytes()) }
                    .with_context(|| format!("core is missing {}", $name))?
            };
        }
        let api = Api {
            init: sym!("retro_init"),
            deinit: sym!("retro_deinit"),
            api_version: sym!("retro_api_version"),
            get_system_info: sym!("retro_get_system_info"),
            get_system_av_info: sym!("retro_get_system_av_info"),
            set_controller_port_device: sym!("retro_set_controller_port_device"),
            run: sym!("retro_run"),
            serialize_size: sym!("retro_serialize_size"),
            serialize: sym!("retro_serialize"),
            unserialize: sym!("retro_unserialize"),
            load_game: sym!("retro_load_game"),
            unload_game: sym!("retro_unload_game"),
            get_memory_data: sym!("retro_get_memory_data"),
            get_memory_size: sym!("retro_get_memory_size"),
        };
        let set_env: unsafe extern "C" fn(retro_environment_t) = sym!("retro_set_environment");
        let set_video: unsafe extern "C" fn(retro_video_refresh_t) = sym!("retro_set_video_refresh");
        let set_sample: unsafe extern "C" fn(retro_audio_sample_t) = sym!("retro_set_audio_sample");
        let set_batch: unsafe extern "C" fn(retro_audio_sample_batch_t) = sym!("retro_set_audio_sample_batch");
        let set_poll: unsafe extern "C" fn(retro_input_poll_t) = sym!("retro_set_input_poll");
        let set_state: unsafe extern "C" fn(retro_input_state_t) = sym!("retro_set_input_state");

        let version = unsafe { (api.api_version)() };
        if version != RETRO_API_VERSION {
            bail!("core uses libretro API {version}, expected {RETRO_API_VERSION}");
        }

        let mut sys = retro_system_info {
            library_name: std::ptr::null(),
            library_version: std::ptr::null(),
            valid_extensions: std::ptr::null(),
            need_fullpath: false,
            block_extract: false,
        };
        unsafe { (api.get_system_info)(&mut sys) };
        let name = format!("{} {}", cstr(sys.library_name), cstr(sys.library_version));
        let need_fullpath = sys.need_fullpath;
        info!("core: {name}");

        unsafe {
            set_env(environment);
            set_video(video_refresh);
            set_sample(audio_sample);
            set_batch(audio_sample_batch);
            set_poll(input_poll);
            set_state(input_state);
            (api.init)();
        }

        let game_path_c = path_cstring(game_path);
        let game_data = if need_fullpath {
            Vec::new()
        } else {
            std::fs::read(game_path).with_context(|| format!("reading {}", game_path.display()))?
        };
        let gi = retro_game_info {
            path: game_path_c.as_ptr(),
            data: if game_data.is_empty() { std::ptr::null() } else { game_data.as_ptr() as *const c_void },
            size: game_data.len(),
            meta: std::ptr::null(),
        };
        let mut core = Core {
            api,
            name,
            av: retro_system_av_info::default(),
            game_loaded: false,
            _game_path: game_path_c,
            _game_data: game_data,
            _lib: lib,
        };
        if !unsafe { (core.api.load_game)(&gi) } {
            bail!("the core could not load {}", game_path.display());
        }
        core.game_loaded = true;
        unsafe { (core.api.get_system_av_info)(&mut core.av) };
        host().av = core.av;
        let hw = host().hw;
        if let Some(cb) = hw {
            let g = &core.av.geometry;
            let gl = crate::glcore::GlCore::new(
                gl_api(cb.context_type),
                cb.version_major as i32,
                cb.version_minor as i32,
                g.max_width.max(g.base_width).max(320) as i32,
                g.max_height.max(g.base_height).max(240) as i32,
                cb.depth,
                cb.stencil,
            )
            .context("this game needs the Pi's GPU (hardware rendering)")?;
            GL.with(|slot| *slot.borrow_mut() = Some(gl));
            with_gl(|| {
                if let Some(reset) = cb.context_reset {
                    unsafe { reset() };
                }
            });
        }
        for port in 0..MAX_PORTS as c_uint {
            unsafe { (core.api.set_controller_port_device)(port, RETRO_DEVICE_JOYPAD) };
        }
        info!(
            "game: {} ({}x{}, {:.2} fps, {} Hz audio)",
            game_path.display(),
            core.av.geometry.base_width,
            core.av.geometry.base_height,
            core.av.timing.fps,
            core.av.timing.sample_rate
        );
        Ok(core)
    }

    /// Run one frame with these controller states.
    pub fn run_frame(&mut self, pads: &[PadState; MAX_PORTS]) {
        host().pads = *pads;
        let run = self.api.run;
        with_gl(|| unsafe { run() });
        let mut h = host();
        if h.av_changed {
            h.av_changed = false;
            self.av = h.av;
        }
    }

    /// Take the frame produced since the last call, if there was one.
    pub fn take_frame(&mut self, out: &mut Frame) -> bool {
        let mut h = host();
        if !std::mem::take(&mut h.new_frame) {
            return false;
        }
        std::mem::swap(out, &mut h.frame);
        true
    }

    /// Take the audio (interleaved stereo i16) produced since the last call.
    pub fn take_audio(&mut self, out: &mut Vec<i16>) {
        out.clear();
        std::mem::swap(out, &mut host().audio);
    }

    pub fn wants_shutdown(&self) -> bool {
        host().shutdown
    }

    /// A save state of the running game.
    ///
    /// Like `run`, these go through `with_gl`: the N64 core draws while it saves and loads
    /// (it copies its framebuffers), and outside its own context those GL calls landed on
    /// SDL's, which scrambled the home screen after a game stopped.
    pub fn save_state(&mut self) -> Result<Vec<u8>> {
        let (size_fn, serialize) = (self.api.serialize_size, self.api.serialize);
        let size = with_gl(|| unsafe { size_fn() });
        if size == 0 {
            bail!("this core does not support save states");
        }
        let mut buf = vec![0u8; size];
        if !with_gl(|| unsafe { serialize(buf.as_mut_ptr() as *mut c_void, size) }) {
            bail!("the core failed to make a save state");
        }
        Ok(buf)
    }

    pub fn load_state(&mut self, state: &[u8]) -> Result<()> {
        let unserialize = self.api.unserialize;
        if !with_gl(|| unsafe { unserialize(state.as_ptr() as *const c_void, state.len()) }) {
            bail!("the core rejected the save state");
        }
        Ok(())
    }

    /// Restore a save state into a freshly loaded game. Some cores only accept a state
    /// after their first `retro_run`, so on failure run one silent frame and retry.
    /// mupen64plus-next goes further: it accepts a state at any time (it always reports
    /// success), but one loaded before the N64 has finished booting draws only black: the
    /// console needs about 90 frames first (measured on the Pi; 60 was too few). It runs
    /// unthrottled here, so this costs about a second.
    pub fn restore_state(&mut self, state: &[u8]) -> Result<()> {
        if self.name.starts_with("Mupen64Plus") {
            for _ in 0..N64_BOOT_FRAMES {
                self.silent_frame();
            }
            return self.load_state(state);
        }
        if self.load_state(state).is_ok() {
            return Ok(());
        }
        debug!("state rejected before the first frame; running one frame and retrying");
        self.silent_frame();
        self.load_state(state)
    }

    /// Run one frame with no buttons and throw away its sound and picture.
    fn silent_frame(&mut self) {
        self.run_frame(&[PadState::default(); MAX_PORTS]);
        let mut scratch = Vec::new();
        self.take_audio(&mut scratch);
        let mut h = host();
        h.new_frame = false;
    }

    /// The game's battery-backed save memory, if it has any.
    pub fn sram(&mut self) -> Option<&mut [u8]> {
        let size = unsafe { (self.api.get_memory_size)(RETRO_MEMORY_SAVE_RAM) };
        let ptr = unsafe { (self.api.get_memory_data)(RETRO_MEMORY_SAVE_RAM) } as *mut u8;
        if size == 0 || ptr.is_null() {
            None
        } else {
            Some(unsafe { std::slice::from_raw_parts_mut(ptr, size) })
        }
    }
}

impl Drop for Core {
    fn drop(&mut self) {
        let hw = host().hw;
        let (unload, deinit, loaded) = (self.api.unload_game, self.api.deinit, self.game_loaded);
        with_gl(|| unsafe {
            if let Some(destroy) = hw.and_then(|cb| cb.context_destroy) {
                destroy();
            }
            if loaded {
                unload();
            }
            deinit();
        });
        GL.with(|g| *g.borrow_mut() = None);
        if !host().audio.is_empty() {
            warn!("dropping leftover audio from the core");
        }
        *host() = Host::new();
    }
}
