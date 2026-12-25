//! Linking SDL3.
//!
//! sdl3-sys (default features off) always emits `-lSDL3`; this script only says where to
//! find it.
//! - Windows (GNU toolchain): the prebuilt SDL3 in ../third_party/SDL3, and SDL3.dll is
//!   copied next to the built executable.
//! - Linux (the Pi): the system's libSDL3 (apt `libsdl3-dev`, or built from source into
//!   /usr/local by deploy/setup-pi.sh). If `pkg-config` knows sdl3, its library paths are
//!   added; otherwise the default linker paths (/usr/lib, /usr/local/lib) are used.
use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // the libretro log callback (C varargs), see src/retro_log.c
    println!("cargo:rerun-if-changed=src/retro_log.c");
    cc::Build::new().file("src/retro_log.c").warnings(true).compile("retro_log");
    match env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("windows") => windows(),
        Ok("linux") => linux(),
        _ => {}
    }
}

fn linux() {
    println!("cargo:rerun-if-env-changed=PKG_CONFIG_PATH");
    let host = env::var("HOST").unwrap_or_default();
    let target = env::var("TARGET").unwrap_or_default();
    if host != target {
        // cross-checking from another machine: don't probe the host's libraries
        return;
    }
    match Command::new("pkg-config").args(["--libs-only-L", "sdl3"]).output() {
        Ok(out) if out.status.success() => {
            for flag in String::from_utf8_lossy(&out.stdout).split_whitespace() {
                if let Some(dir) = flag.strip_prefix("-L") {
                    println!("cargo:rustc-link-search=native={dir}");
                }
            }
        }
        _ => {
            println!("cargo:rustc-link-search=native=/usr/local/lib");
            println!(
                "cargo:warning=pkg-config could not find sdl3; trying the default library paths \
                 (install libsdl3-dev, or run deploy/setup-pi.sh)"
            );
        }
    }
}

fn windows() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let sdl = manifest.join("../third_party/SDL3/x86_64-w64-mingw32");
    println!("cargo:rustc-link-search=native={}", sdl.join("lib").display());
    println!("cargo:rerun-if-changed={}", sdl.display());

    // OUT_DIR is target/<profile>/build/discd-*/out (newer Cargo: build/discd/<hash>/out);
    // the exe lives in target/<profile>, the parent of `build`
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let profile_dir = out.ancestors().find(|p| p.file_name().is_some_and(|n| n == "build")).and_then(|b| b.parent());
    if let Some(profile_dir) = profile_dir {
        let (from, to) = (sdl.join("bin/SDL3.dll"), profile_dir.join("SDL3.dll"));
        if let Err(e) = fs::copy(&from, &to) {
            println!("cargo:warning=could not copy {} to {}: {e}", from.display(), to.display());
        }
    }
}
