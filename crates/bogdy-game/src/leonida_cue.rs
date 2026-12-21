//! Shared helper for the bundled LeonidaCue subtitle enhancement plugin
//! (`plugins/LeonidaAudioBridge.asi` + `plugins/LeonidaCue/LeonidaCue.ini`)
//! and minimal VISE runtime (`vise_core.dll` + `plugins/vise-luau.asi`).
//!
//! Enabling/disabling moves only `LeonidaAudioBridge.asi` between `plugins/`
//! and `plugins/.disabled/` (matching VISE's loader convention) so the user's
//! `LeonidaCue.ini`, `Display.ini`, `Levels.ini`, and `fonts/Custom*.ttf`
//! stay untouched across toggles and updates.

use std::path::{Path, PathBuf};

/// Resolves the root folder beside the running executable (where `vise_core.dll`
/// and `plugins/` live).
pub fn root_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
}

/// Resolves `(enabled_asi, disabled_asi, ini)` relative to `root`.
pub fn paths_in(root: &Path) -> (PathBuf, PathBuf, PathBuf) {
    let plugins = root.join("plugins");
    (
        plugins.join("LeonidaAudioBridge.asi"),
        plugins.join(".disabled").join("LeonidaAudioBridge.asi"),
        plugins.join("LeonidaCue").join("LeonidaCue.ini"),
    )
}

/// Resolves `(enabled_asi, disabled_asi, ini)` beside the running executable.
pub fn paths() -> Option<(PathBuf, PathBuf, PathBuf)> {
    Some(paths_in(&root_dir()?))
}

/// Returns `true` when the LeonidaCue plugin files are present (either enabled
/// or parked in `plugins/.disabled/`).
pub fn installed() -> bool {
    let Some(root) = root_dir() else {
        return false;
    };
    installed_in(&root)
}

/// Returns `true` when the LeonidaCue plugin exists in `root`.
pub fn installed_in(root: &Path) -> bool {
    let (on, off, _) = paths_in(root);
    on.is_file() || off.is_file()
}

/// Returns `Some(true)` when enabled, `Some(false)` when parked in
/// `plugins/.disabled/`, or `None` when LeonidaCue is not installed.
pub fn read_enabled() -> Option<bool> {
    let root = root_dir()?;
    read_enabled_in(&root)
}

/// Returns `Some(enabled)` for LeonidaCue inside `root`, or `None` when absent.
pub fn read_enabled_in(root: &Path) -> Option<bool> {
    let (on, off, _) = paths_in(root);
    if on.is_file() {
        Some(true)
    } else if off.is_file() {
        Some(false)
    } else {
        None
    }
}

/// Enables or disables LeonidaCue by moving `LeonidaAudioBridge.asi` between
/// `plugins/` and `plugins/.disabled/`.
pub fn write_enabled(enabled: bool) -> std::io::Result<()> {
    let Some(root) = root_dir() else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "executable directory unavailable",
        ));
    };
    write_enabled_in(&root, enabled)
}

/// Enables or disables LeonidaCue inside `root`.
pub fn write_enabled_in(root: &Path, enabled: bool) -> std::io::Result<()> {
    let (on, off, _) = paths_in(root);
    let (src, dst) = if enabled { (&off, &on) } else { (&on, &off) };
    if dst.is_file() {
        if src.is_file() {
            let _ = std::fs::remove_file(src);
        }
        return Ok(());
    }
    if !src.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "LeonidaAudioBridge.asi not found",
        ));
    }
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::rename(src, dst)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggles_leonida_cue_between_plugins_and_disabled() {
        let base = std::env::temp_dir().join(format!("theseus-lc-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let plugins = base.join("plugins");
        let disabled = plugins.join(".disabled");
        std::fs::create_dir_all(&disabled).unwrap();
        assert_eq!(read_enabled_in(&base), None);
        assert!(!installed_in(&base));

        // Seed parked plugin (default off for fresh install).
        std::fs::write(disabled.join("LeonidaAudioBridge.asi"), b"stub").unwrap();
        assert_eq!(read_enabled_in(&base), Some(false));
        assert!(installed_in(&base));

        // Enable.
        write_enabled_in(&base, true).unwrap();
        assert_eq!(read_enabled_in(&base), Some(true));
        assert!(plugins.join("LeonidaAudioBridge.asi").is_file());
        assert!(!disabled.join("LeonidaAudioBridge.asi").exists());

        // Disable again.
        write_enabled_in(&base, false).unwrap();
        assert_eq!(read_enabled_in(&base), Some(false));
        assert!(disabled.join("LeonidaAudioBridge.asi").is_file());
        assert!(!plugins.join("LeonidaAudioBridge.asi").exists());

        // Idempotent when already in target state.
        write_enabled_in(&base, false).unwrap();
        assert_eq!(read_enabled_in(&base), Some(false));

        let _ = std::fs::remove_dir_all(&base);
    }
}
