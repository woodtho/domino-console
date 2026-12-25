//! Save files on disk: one save state and one battery save per player and game.
//!
//! Layout: `<data>/saves/<player>/<game>.state` and `<game>.srm`. Files are written to a
//! temporary name and then renamed, so a power cut mid-write never leaves half a save.

use crate::core::Core;
use anyhow::{Context, Result};
use log::{info, warn};
use std::fs;
use std::path::{Path, PathBuf};

pub struct SaveSlot {
    state: PathBuf,
    srm: PathBuf,
}

impl SaveSlot {
    pub fn new(saves_dir: &Path, player: &str, game: &Path) -> SaveSlot {
        let stem = game.file_stem().unwrap_or_default().to_string_lossy();
        let dir = saves_dir.join(player);
        SaveSlot {
            state: dir.join(format!("{stem}.state")),
            srm: dir.join(format!("{stem}.srm")),
        }
    }

    /// Write the running game's save state and battery save.
    pub fn store(&self, core: &mut Core) -> Result<()> {
        if let Some(dir) = self.state.parent() {
            fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        }
        let state = core.save_state()?;
        write_atomic(&self.state, &state)?;
        if let Some(sram) = core.sram() {
            write_atomic(&self.srm, sram)?;
        }
        info!("saved {} ({} KB)", self.state.display(), state.len() / 1024);
        Ok(())
    }

    /// Put the battery save and then the save state back into a freshly loaded game.
    /// Returns whether a save state was restored.
    pub fn restore(&self, core: &mut Core) -> Result<bool> {
        if let (Ok(data), Some(sram)) = (fs::read(&self.srm), core.sram()) {
            if data.len() == sram.len() {
                sram.copy_from_slice(&data);
            } else {
                warn!("ignoring {}: {} bytes, game expects {}", self.srm.display(), data.len(), sram.len());
            }
        }
        let Ok(state) = fs::read(&self.state) else { return Ok(false) };
        // A state that crashes the core would otherwise crash the console on every start
        // (systemd restarts it, it restores the same state, ...). The marker sits next to
        // the state from just before the restore until `confirm`; finding it here means the
        // last attempt never got that far.
        let marker = self.restoring_marker();
        if marker.exists() {
            warn!("{} crashed the game last time; starting from the beginning", self.state.display());
            let _ = fs::remove_file(&marker);
            self.set_aside();
            return Ok(false);
        }
        let _ = write_atomic(&marker, b"");
        if let Err(e) = core.restore_state(&state) {
            let _ = fs::remove_file(&marker);
            return Err(e).with_context(|| format!("restoring {}", self.state.display()));
        }
        info!("resumed from {}", self.state.display());
        Ok(true)
    }

    /// The restored game has run for a while without crashing: its state is good.
    pub fn confirm(&self) {
        let marker = self.restoring_marker();
        if marker.exists() {
            let _ = fs::remove_file(&marker);
        }
    }

    fn restoring_marker(&self) -> PathBuf {
        self.state.with_extension("state.restoring")
    }
}

impl SaveSlot {
    /// Rename a save state that failed to load, so the next save doesn't overwrite it.
    pub fn set_aside(&self) {
        let bad = self.state.with_extension("state.bad");
        match fs::rename(&self.state, &bad) {
            Ok(()) => warn!("kept the unreadable save as {}", bad.display()),
            Err(e) => warn!("could not set aside {}: {e}", self.state.display()),
        }
    }
}

/// Power-cut-safe write (temp file, fsync, rename, fsync the folder).
pub fn write_atomic(path: &Path, data: &[u8]) -> Result<()> {
    crate::console::write_durable(path, data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_atomic_replaces_and_leaves_no_temp() {
        let dir = std::env::temp_dir().join(format!("discd-saves-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join("a.state");
        write_atomic(&p, b"one").unwrap();
        write_atomic(&p, b"two").unwrap();
        assert_eq!(fs::read(&p).unwrap(), b"two");
        assert!(!dir.join("a.state.tmp").exists());
        fs::remove_dir_all(&dir).unwrap();
    }
}
