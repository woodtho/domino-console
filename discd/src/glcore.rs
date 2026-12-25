//! Hardware-rendered cores (N64: mupen64plus-next) on the Pi.
//!
//! The core draws with OpenGL ES 3 into a framebuffer we give it. We make a private,
//! surfaceless EGL context for it (so it never fights SDL's own renderer), and after each
//! frame read the picture back into the same Frame the software cores fill. SDL's context
//! is saved before the core runs and restored after, so SDL's renderer never notices.
//!
//! libEGL and libGLESv2 are loaded at run time; on a machine without them (the Windows
//! PC) hardware cores simply report that they can't start.

#![allow(non_snake_case, dead_code)]

use anyhow::{Context, Result, bail};
use libloading::Library;
use std::ffi::{CString, c_char, c_int, c_uint, c_void};
use std::sync::Mutex;

type EGLDisplay = *mut c_void;
type EGLContext = *mut c_void;
type EGLSurface = *mut c_void;
type EGLConfig = *mut c_void;

const EGL_NONE: c_int = 0x3038;
const EGL_RENDERABLE_TYPE: c_int = 0x3040;
const EGL_OPENGL_ES3_BIT: c_int = 0x0040;
const EGL_SURFACE_TYPE: c_int = 0x3033;
const EGL_CONTEXT_MAJOR_VERSION: c_int = 0x3098;
const EGL_CONTEXT_MINOR_VERSION: c_int = 0x30FB;
const EGL_OPENGL_ES_API: c_uint = 0x30A0;
const EGL_OPENGL_API: c_uint = 0x30A2;
const EGL_OPENGL_BIT: c_int = 0x0008;
const EGL_CONTEXT_OPENGL_PROFILE_MASK: c_int = 0x30FD;
const EGL_CONTEXT_OPENGL_CORE_PROFILE_BIT: c_int = 0x0001;
const EGL_CONTEXT_OPENGL_COMPATIBILITY_PROFILE_BIT: c_int = 0x0002;

/// Which kind of GL the core asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GlApi {
    /// OpenGL ES (what the Pi-built N64 core uses)
    Gles,
    /// desktop OpenGL; `core` = core profile (the buildbot's generic aarch64 builds)
    Desktop { core: bool },
}
const EGL_PLATFORM_SURFACELESS_MESA: c_uint = 0x31DD;
const EGL_DRAW: c_int = 0x3059;
const EGL_READ: c_int = 0x305A;

const GL_FRAMEBUFFER: c_uint = 0x8D40;
const GL_RENDERBUFFER: c_uint = 0x8D41;
const GL_TEXTURE_2D: c_uint = 0x0DE1;
const GL_RGBA: c_uint = 0x1908;
const GL_RGBA8: c_uint = 0x8058;
const GL_UNSIGNED_BYTE: c_uint = 0x1401;
const GL_COLOR_ATTACHMENT0: c_uint = 0x8CE0;
const GL_DEPTH_ATTACHMENT: c_uint = 0x8D00;
const GL_DEPTH_STENCIL_ATTACHMENT: c_uint = 0x821A;
const GL_DEPTH24_STENCIL8: c_uint = 0x88F0;
const GL_DEPTH_COMPONENT16: c_uint = 0x81A5;
const GL_FRAMEBUFFER_COMPLETE: c_uint = 0x8CD5;
const GL_PACK_ALIGNMENT: c_uint = 0x0D05;
const GL_TEXTURE_MIN_FILTER: c_uint = 0x2801;
const GL_NEAREST: c_int = 0x2600;

struct Egl {
    GetProcAddress: unsafe extern "C" fn(*const c_char) -> *mut c_void,
    GetPlatformDisplay: Option<unsafe extern "C" fn(c_uint, *mut c_void, *const isize) -> EGLDisplay>,
    GetDisplay: unsafe extern "C" fn(*mut c_void) -> EGLDisplay,
    Initialize: unsafe extern "C" fn(EGLDisplay, *mut c_int, *mut c_int) -> c_uint,
    BindAPI: unsafe extern "C" fn(c_uint) -> c_uint,
    ChooseConfig: unsafe extern "C" fn(EGLDisplay, *const c_int, *mut EGLConfig, c_int, *mut c_int) -> c_uint,
    CreateContext: unsafe extern "C" fn(EGLDisplay, EGLConfig, EGLContext, *const c_int) -> EGLContext,
    DestroyContext: unsafe extern "C" fn(EGLDisplay, EGLContext) -> c_uint,
    MakeCurrent: unsafe extern "C" fn(EGLDisplay, EGLSurface, EGLSurface, EGLContext) -> c_uint,
    GetCurrentContext: unsafe extern "C" fn() -> EGLContext,
    GetCurrentDisplay: unsafe extern "C" fn() -> EGLDisplay,
    GetCurrentSurface: unsafe extern "C" fn(c_int) -> EGLSurface,
}

struct Gl {
    GenFramebuffers: unsafe extern "C" fn(c_int, *mut c_uint),
    BindFramebuffer: unsafe extern "C" fn(c_uint, c_uint),
    FramebufferTexture2D: unsafe extern "C" fn(c_uint, c_uint, c_uint, c_uint, c_int),
    CheckFramebufferStatus: unsafe extern "C" fn(c_uint) -> c_uint,
    GenTextures: unsafe extern "C" fn(c_int, *mut c_uint),
    BindTexture: unsafe extern "C" fn(c_uint, c_uint),
    TexImage2D: unsafe extern "C" fn(c_uint, c_int, c_int, c_int, c_int, c_int, c_uint, c_uint, *const c_void),
    TexParameteri: unsafe extern "C" fn(c_uint, c_uint, c_int),
    GenRenderbuffers: unsafe extern "C" fn(c_int, *mut c_uint),
    BindRenderbuffer: unsafe extern "C" fn(c_uint, c_uint),
    RenderbufferStorage: unsafe extern "C" fn(c_uint, c_uint, c_int, c_int),
    FramebufferRenderbuffer: unsafe extern "C" fn(c_uint, c_uint, c_uint, c_uint),
    ReadPixels: unsafe extern "C" fn(c_int, c_int, c_int, c_int, c_uint, c_uint, *mut c_void),
    PixelStorei: unsafe extern "C" fn(c_uint, c_int),
    Finish: unsafe extern "C" fn(),
}

/// The private GL context and framebuffer a hardware core renders into.
pub struct GlCore {
    egl: Egl,
    gl: Gl,
    display: EGLDisplay,
    context: EGLContext,
    pub fbo: c_uint,
    width: i32,
    height: i32,
    saved: Option<(EGLDisplay, EGLSurface, EGLSurface, EGLContext)>,
    gles: Option<&'static Library>,
}

/// Open a GL library once and keep it for the life of the process. Mesa and libglvnd don't
/// survive being unloaded and loaded again: after a lift and return, the next N64 core
/// drew only black frames, or crashed inside GL.
fn keep_loaded(name: &'static str) -> Result<&'static Library> {
    static LIBS: Mutex<Vec<(&str, &Library)>> = Mutex::new(Vec::new());
    let mut libs = LIBS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, lib)) = libs.iter().find(|(n, _)| *n == name) {
        return Ok(lib);
    }
    let lib: &'static Library = Box::leak(Box::new(unsafe { Library::new(name) }?));
    libs.push((name, lib));
    Ok(lib)
}

unsafe fn sym<T: Copy>(lib: &Library, name: &str) -> Result<T> {
    let n = CString::new(name)?;
    let s = unsafe { lib.get::<T>(n.as_bytes_with_nul()) }.with_context(|| format!("libEGL is missing {name}"))?;
    Ok(*s)
}

impl GlCore {
    /// Make a GLES `major.minor` context and a `width` x `height` framebuffer.
    pub fn new(api: GlApi, major: i32, minor: i32, width: i32, height: i32, depth: bool, stencil: bool) -> Result<GlCore> {
        let lib = keep_loaded(if cfg!(windows) { "libEGL.dll" } else { "libEGL.so.1" })
            .context("hardware-rendered cores need libEGL (only on the Pi)")?;
        // GLES symbols may only be reachable through libGLESv2 on some drivers
        let gl_lib_name = match (api, cfg!(windows)) {
            (GlApi::Gles, true) => "libGLESv2.dll",
            (GlApi::Gles, false) => "libGLESv2.so.2",
            (GlApi::Desktop { .. }, true) => "opengl32.dll",
            (GlApi::Desktop { .. }, false) => "libGL.so.1",
        };
        let gles = keep_loaded(gl_lib_name).ok();
        let egl = unsafe {
            let gpa: unsafe extern "C" fn(*const c_char) -> *mut c_void = sym(lib, "eglGetProcAddress")?;
            let gpd = {
                let p = gpa(c"eglGetPlatformDisplayEXT".as_ptr());
                if p.is_null() { None } else { Some(std::mem::transmute::<*mut c_void, unsafe extern "C" fn(c_uint, *mut c_void, *const isize) -> EGLDisplay>(p)) }
            };
            Egl {
                GetProcAddress: gpa,
                GetPlatformDisplay: gpd,
                GetDisplay: sym(lib, "eglGetDisplay")?,
                Initialize: sym(lib, "eglInitialize")?,
                BindAPI: sym(lib, "eglBindAPI")?,
                ChooseConfig: sym(lib, "eglChooseConfig")?,
                CreateContext: sym(lib, "eglCreateContext")?,
                DestroyContext: sym(lib, "eglDestroyContext")?,
                MakeCurrent: sym(lib, "eglMakeCurrent")?,
                GetCurrentContext: sym(lib, "eglGetCurrentContext")?,
                GetCurrentDisplay: sym(lib, "eglGetCurrentDisplay")?,
                GetCurrentSurface: sym(lib, "eglGetCurrentSurface")?,
            }
        };
        unsafe {
            let display = match egl.GetPlatformDisplay {
                Some(f) => f(EGL_PLATFORM_SURFACELESS_MESA, std::ptr::null_mut(), std::ptr::null()),
                None => (egl.GetDisplay)(std::ptr::null_mut()),
            };
            if display.is_null() || (egl.Initialize)(display, std::ptr::null_mut(), std::ptr::null_mut()) == 0 {
                bail!("could not open an EGL display for the hardware core");
            }
            let (bind, renderable) = match api {
                GlApi::Gles => (EGL_OPENGL_ES_API, EGL_OPENGL_ES3_BIT),
                GlApi::Desktop { .. } => (EGL_OPENGL_API, EGL_OPENGL_BIT),
            };
            if (egl.BindAPI)(bind) == 0 {
                bail!("this GPU driver can't make a {api:?} context");
            }
            let attrs = [EGL_RENDERABLE_TYPE, renderable, EGL_SURFACE_TYPE, 0, EGL_NONE];
            let mut config: EGLConfig = std::ptr::null_mut();
            let mut n = 0;
            if (egl.ChooseConfig)(display, attrs.as_ptr(), &mut config, 1, &mut n) == 0 || n < 1 {
                bail!("no EGL config for {api:?} {major}");
            }
            let cattrs: Vec<c_int> = match api {
                GlApi::Gles => vec![EGL_CONTEXT_MAJOR_VERSION, major.max(3), EGL_CONTEXT_MINOR_VERSION, minor, EGL_NONE],
                GlApi::Desktop { core } => {
                    let profile = if core { EGL_CONTEXT_OPENGL_CORE_PROFILE_BIT } else { EGL_CONTEXT_OPENGL_COMPATIBILITY_PROFILE_BIT };
                    let (maj, min) = if major <= 1 { (3, 1) } else { (major, minor) };
                    vec![EGL_CONTEXT_MAJOR_VERSION, maj, EGL_CONTEXT_MINOR_VERSION, min, EGL_CONTEXT_OPENGL_PROFILE_MASK, profile, EGL_NONE]
                }
            };
            let context = (egl.CreateContext)(display, config, std::ptr::null_mut(), cattrs.as_ptr());
            if context.is_null() {
                bail!("could not create a {api:?} {major}.{minor} context");
            }
            // load GL and build the framebuffer with our context current, then restore
            let saved = save_current(&egl);
            (egl.MakeCurrent)(display, std::ptr::null_mut(), std::ptr::null_mut(), context);
            let built = load_gl(&egl, gles).and_then(|gl| {
                let fbo = make_fbo(&gl, width, height, depth, stencil)?;
                Ok((gl, fbo))
            });
            restore(&egl, saved, display);
            let (gl, fbo) = match built {
                Ok(v) => v,
                Err(e) => {
                    (egl.DestroyContext)(display, context);
                    return Err(e);
                }
            };
            Ok(GlCore { egl, gl, display, context, fbo, width, height, saved: None, gles })
        }
    }

    /// For the core's get_proc_address callback.
    pub fn get_proc_address(&self, name: *const c_char) -> *mut c_void {
        if name.is_null() {
            return std::ptr::null_mut();
        }
        let s = unsafe { std::ffi::CStr::from_ptr(name) }.to_string_lossy();
        proc_addr(&self.egl, self.gles, &s)
    }

    /// Make the core's context current, remembering whatever was current (SDL's).
    pub fn begin(&mut self) {
        self.saved = Some(save_current(&self.egl));
        unsafe { (self.egl.MakeCurrent)(self.display, std::ptr::null_mut(), std::ptr::null_mut(), self.context) };
    }

    /// Put SDL's context back.
    pub fn end(&mut self) {
        if let Some(saved) = self.saved.take() {
            restore(&self.egl, saved, self.display);
        }
    }

    /// Read the frame the core just drew as XRGB8888 rows (top row first) into `out`.
    pub fn read_frame(&self, width: u32, height: u32, bottom_left: bool, out: &mut Vec<u8>) {
        let (w, h) = (width.min(self.width as u32) as usize, height.min(self.height as u32) as usize);
        let mut rgba = vec![0u8; w * h * 4];
        unsafe {
            (self.gl.BindFramebuffer)(GL_FRAMEBUFFER, self.fbo);
            (self.gl.PixelStorei)(GL_PACK_ALIGNMENT, 1);
            (self.gl.ReadPixels)(0, 0, w as c_int, h as c_int, GL_RGBA, GL_UNSIGNED_BYTE, rgba.as_mut_ptr().cast());
        }
        out.clear();
        out.resize(w * h * 4, 0);
        for y in 0..h {
            let src_y = if bottom_left { h - 1 - y } else { y };
            let src = &rgba[src_y * w * 4..(src_y + 1) * w * 4];
            let dst = &mut out[y * w * 4..(y + 1) * w * 4];
            for x in 0..w {
                // RGBA bytes -> XRGB8888 little endian (B, G, R, X)
                dst[x * 4] = src[x * 4 + 2];
                dst[x * 4 + 1] = src[x * 4 + 1];
                dst[x * 4 + 2] = src[x * 4];
                dst[x * 4 + 3] = 255;
            }
        }
    }
}

impl Drop for GlCore {
    fn drop(&mut self) {
        unsafe {
            (self.egl.DestroyContext)(self.display, self.context);
        }
    }
}

type Saved = (EGLDisplay, EGLSurface, EGLSurface, EGLContext);

fn save_current(e: &Egl) -> Saved {
    unsafe { ((e.GetCurrentDisplay)(), (e.GetCurrentSurface)(EGL_DRAW), (e.GetCurrentSurface)(EGL_READ), (e.GetCurrentContext)()) }
}

fn restore(e: &Egl, (d, draw, read, c): Saved, ours: EGLDisplay) {
    unsafe {
        if !d.is_null() {
            (e.MakeCurrent)(d, draw, read, c);
        } else {
            (e.MakeCurrent)(ours, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
        }
    }
}

fn proc_addr(e: &Egl, gles: Option<&Library>, name: &str) -> *mut c_void {
    let Ok(n) = CString::new(name) else { return std::ptr::null_mut() };
    let mut p = unsafe { (e.GetProcAddress)(n.as_ptr()) };
    if p.is_null() {
        if let Some(lib) = gles {
            if let Ok(s) = unsafe { lib.get::<*mut c_void>(n.as_bytes_with_nul()) } {
                p = *s;
            }
        }
    }
    p
}

fn load_gl(e: &Egl, gles: Option<&Library>) -> Result<Gl> {
    macro_rules! g {
        ($n:literal) => {{
            let p = proc_addr(e, gles, $n);
            if p.is_null() {
                bail!("GLES is missing {}", $n);
            }
            // SAFETY: p is a non-null GL entry point with the signature named in Gl
            unsafe { std::mem::transmute_copy(&p) }
        }};
    }
    Ok(Gl {
        GenFramebuffers: g!("glGenFramebuffers"),
        BindFramebuffer: g!("glBindFramebuffer"),
        FramebufferTexture2D: g!("glFramebufferTexture2D"),
        CheckFramebufferStatus: g!("glCheckFramebufferStatus"),
        GenTextures: g!("glGenTextures"),
        BindTexture: g!("glBindTexture"),
        TexImage2D: g!("glTexImage2D"),
        TexParameteri: g!("glTexParameteri"),
        GenRenderbuffers: g!("glGenRenderbuffers"),
        BindRenderbuffer: g!("glBindRenderbuffer"),
        RenderbufferStorage: g!("glRenderbufferStorage"),
        FramebufferRenderbuffer: g!("glFramebufferRenderbuffer"),
        ReadPixels: g!("glReadPixels"),
        PixelStorei: g!("glPixelStorei"),
        Finish: g!("glFinish"),
    })
}

fn make_fbo(gl: &Gl, width: i32, height: i32, depth: bool, stencil: bool) -> Result<c_uint> {
    unsafe {
        let mut tex = 0;
        (gl.GenTextures)(1, &mut tex);
        (gl.BindTexture)(GL_TEXTURE_2D, tex);
        (gl.TexParameteri)(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
        (gl.TexImage2D)(GL_TEXTURE_2D, 0, GL_RGBA8 as c_int, width, height, 0, GL_RGBA, GL_UNSIGNED_BYTE, std::ptr::null());
        let mut fbo = 0;
        (gl.GenFramebuffers)(1, &mut fbo);
        (gl.BindFramebuffer)(GL_FRAMEBUFFER, fbo);
        (gl.FramebufferTexture2D)(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        if depth || stencil {
            let mut rb = 0;
            (gl.GenRenderbuffers)(1, &mut rb);
            (gl.BindRenderbuffer)(GL_RENDERBUFFER, rb);
            let (fmt, att) = if stencil { (GL_DEPTH24_STENCIL8, GL_DEPTH_STENCIL_ATTACHMENT) } else { (GL_DEPTH_COMPONENT16, GL_DEPTH_ATTACHMENT) };
            (gl.RenderbufferStorage)(GL_RENDERBUFFER, fmt, width, height);
            (gl.FramebufferRenderbuffer)(GL_FRAMEBUFFER, att, GL_RENDERBUFFER, rb);
        }
        if (gl.CheckFramebufferStatus)(GL_FRAMEBUFFER) != GL_FRAMEBUFFER_COMPLETE {
            bail!("the hardware core's framebuffer is incomplete");
        }
        Ok(fbo)
    }
}
