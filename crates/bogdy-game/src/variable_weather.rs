//! Shared helper for the external `VarIableWeather 0.2.2` mod INI
//! (`mods/VarIableWeather.ini`, `[weather] enabled = 0|1`).

use std::path::{Path, PathBuf};

/// Resolves `(dll_path, ini_path)` for `VarIableWeather.dll` using
/// `BOGDY_MODS_DIR` first (when set, matching `apps/bogdy/src/mods.rs`), then
/// `mods/` beside the running executable.
pub fn paths() -> Option<(PathBuf, PathBuf)> {
    let mut dirs = Vec::new();
    if let Some(dir) = std::env::var_os("BOGDY_MODS_DIR").filter(|v| !v.is_empty()) {
        dirs.push(PathBuf::from(dir));
    }
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|d| d.join("mods")))
    {
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    for dir in dirs {
        let dll = dir.join("VarIableWeather.dll");
        if dll.is_file() {
            return Some((dll, dir.join("VarIableWeather.ini")));
        }
    }
    None
}

/// Parses `[weather] enabled` from `VarIableWeather.ini` text.
pub fn parse_enabled(text: &str) -> Option<bool> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut in_weather = false;
    let mut found = None;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with([';', '#']) {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_weather = line[1..line.len() - 1].trim().eq_ignore_ascii_case("weather");
            continue;
        }
        if !in_weather {
            continue;
        }
        let Some((key, rest)) = line.split_once('=') else { continue };
        if !key.trim().eq_ignore_ascii_case("enabled") {
            continue;
        }
        let value = rest.split([';', '#']).next().unwrap_or("").trim();
        if value == "1"
            || value.eq_ignore_ascii_case("true")
            || value.eq_ignore_ascii_case("on")
            || value.eq_ignore_ascii_case("yes")
        {
            found = Some(true);
        } else if value == "0"
            || value.eq_ignore_ascii_case("false")
            || value.eq_ignore_ascii_case("off")
            || value.eq_ignore_ascii_case("no")
        {
            found = Some(false);
        }
    }
    found
}

/// Updates `[weather] enabled = 0|1` in `VarIableWeather.ini` text while
/// preserving comments, other keys, BOM, and line endings.
pub fn set_enabled_text(text: &str, enabled: bool) -> String {
    let bom = text.starts_with('\u{feff}');
    let body = text.strip_prefix('\u{feff}').unwrap_or(text);
    let newline = if body.contains("\r\n") { "\r\n" } else { "\n" };
    let replacement = format!("enabled = {}", u8::from(enabled));
    let mut lines: Vec<String> = body.lines().map(str::to_owned).collect();

    let mut weather_start = None;
    let mut weather_end = lines.len();
    let mut enabled_idx = None;
    let mut in_weather = false;
    for (i, raw) in lines.iter().enumerate() {
        let line = raw.trim();
        if line.starts_with('[') && line.ends_with(']') {
            if in_weather {
                weather_end = i;
                break;
            }
            if line[1..line.len() - 1].trim().eq_ignore_ascii_case("weather") {
                in_weather = true;
                weather_start = Some(i);
            }
            continue;
        }
        if in_weather && !line.is_empty() && !line.starts_with([';', '#']) {
            if let Some((key, _)) = line.split_once('=') {
                if key.trim().eq_ignore_ascii_case("enabled") {
                    enabled_idx = Some(i);
                }
            }
        }
    }

    if let Some(i) = enabled_idx {
        lines[i] = replacement;
    } else if let Some(start) = weather_start {
        lines.insert(start + 1.min(weather_end - start), replacement);
    } else {
        if !lines.is_empty() && !lines.last().is_some_and(|l| l.is_empty()) {
            lines.push(String::new());
        }
        lines.push("[weather]".to_owned());
        lines.push(replacement);
    }

    let mut out = String::from(if bom { "\u{feff}" } else { "" });
    out.push_str(&lines.join(newline));
    out.push_str(newline);
    out
}

/// Returns `Some(enabled)` when `VarIableWeather.dll` is installed in the mods
/// directory, or `None` when it is absent. If the DLL exists without an INI,
/// the mod defaults to enabled.
pub fn read_enabled() -> Option<bool> {
    let (_dll, ini) = paths()?;
    read_enabled_at(&ini)
}

/// Reads `enabled` from `ini` (defaulting to `true` when the INI file is missing).
pub fn read_enabled_at(ini: &Path) -> Option<bool> {
    match std::fs::read_to_string(ini) {
        Ok(text) => Some(parse_enabled(&text).unwrap_or(true)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(true),
        Err(_) => Some(false),
    }
}

/// Returns `true` only when `VarIableWeather.dll` is present and enabled.
pub fn is_active() -> bool {
    read_enabled() == Some(true)
}

/// Atomically writes `[weather] enabled = 0|1` into `mods/VarIableWeather.ini`.
pub fn write_enabled(enabled: bool) -> std::io::Result<()> {
    let Some((_dll, ini)) = paths() else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "VarIableWeather.dll not found in mods directory",
        ));
    };
    write_enabled_at(&ini, enabled)
}

/// Atomically updates `[weather] enabled = 0|1` at `ini`.
pub fn write_enabled_at(ini: &Path, enabled: bool) -> std::io::Result<()> {
    use std::io::Write as _;
    let existing = match std::fs::read_to_string(ini) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    let updated = set_enabled_text(&existing, enabled);
    let tmp = ini.with_extension(format!("ini.{}.tmp", std::process::id()));
    let mut file = std::fs::File::create(&tmp)?;
    let res = (|| {
        file.write_all(updated.as_bytes())?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, ini)
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_updates_weather_enabled_preserving_comments_and_other_sections() {
        let sample = "\u{feff}; header\r\n[weather]\r\n; note\r\nenabled = 1 ; inline\r\nrain_fix = 1\r\n\r\n[dev]\r\nenabled = 0\r\n";
        assert_eq!(parse_enabled(sample), Some(true));
        let off = set_enabled_text(sample, false);
        assert!(off.starts_with('\u{feff}'));
        assert!(off.contains("\r\nenabled = 0\r\n"));
        assert!(off.contains("rain_fix = 1\r\n"));
        assert!(off.contains("[dev]\r\nenabled = 0\r\n"));
        assert_eq!(parse_enabled(&off), Some(false));

        let bare = "[dev]\ndev = 0\n";
        let added = set_enabled_text(bare, true);
        assert_eq!(parse_enabled(&added), Some(true));
        assert!(added.contains("[weather]\nenabled = 1\n"));
    }
}
