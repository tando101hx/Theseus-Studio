//! How quickly idle CPU-side graphics allocations are returned (ported from
//! the jaxe fork of this layer, GPL-3.0-or-later).
//!
//! On by itself when the PC has 24 GiB of RAM installed or less (on 32 GiB
//! its short lifetimes evicted copies the card then had no room to take
//! back); `BOGDY_MEMORY_SAVER=1|0|auto` says it for the run. With it on,
//! loose copies of title memory (`crate::shadow`) are let go after 5 s idle
//! instead of 10 s, and 3 s instead of 5 s when free RAM is under 4 GiB
//! (`crate::host::ram_idle_ms`).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering::Relaxed};

/// Installed RAM at which the saver is on by itself, in KiB.
const LIMIT_KIB: u64 = 24 * 1024 * 1024;

/// The saver's rule by installed RAM in KiB (0: unknown, off).
fn saver_for_installed_kib(kib: u64) -> bool {
    (1..=LIMIT_KIB).contains(&kib)
}

fn automatic() -> bool {
    use windows_sys::Win32::System::SystemInformation::GetPhysicallyInstalledSystemMemory;
    let mut kib = 0;
    // SAFETY: the call writes one u64 to the local.
    let ok = unsafe { GetPhysicallyInstalledSystemMemory(&mut kib) };
    saver_for_installed_kib(if ok != 0 { kib } else { 0 })
}

fn parse(value: Option<&str>) -> Option<bool> {
    match value?.trim().to_ascii_lowercase().as_str() {
        "1" | "on" | "true" | "yes" => Some(true),
        "0" | "off" | "false" | "no" => Some(false),
        _ => None,
    }
}

/// Whether the memory saver is on for the run.
pub(crate) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let asked = parse(std::env::var("BOGDY_MEMORY_SAVER").ok().as_deref());
        let on = asked.unwrap_or_else(automatic);
        if on {
            tracing::info!(
                auto = asked.is_none(),
                "memory saver: on (idle system-RAM graphics copies are let go sooner; BOGDY_MEMORY_SAVER=0 turns it off)"
            );
        }
        on
    })
}

/// How often Windows' commit headroom is polled (`BOGDY_COMMIT_PRESSURE`).
const COMMIT_LOOK_EVERY_MS: u64 = 5_000;
const COMMIT_TIGHT_BELOW: u64 = 3 << 30;
const COMMIT_CRITICAL_BELOW: u64 = 3 << 29;
const COMMIT_NORMAL_FROM: u64 = 5 << 30;
const COMMIT_TIGHT_FROM: u64 = 5 << 29;

/// Commit-limit pressure adapted from `ka1qux/clancy-larp` (`CLANCY_COMMIT_PRESSURE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub(crate) enum Commit {
    Normal = 0,
    Tight = 1,
    Critical = 2,
}

impl Commit {
    fn from_stored(v: u8) -> Self {
        match v {
            1 => Self::Tight,
            2 => Self::Critical,
            _ => Self::Normal,
        }
    }

    fn after(was: Self, headroom: u64) -> Self {
        if headroom >= COMMIT_NORMAL_FROM {
            return Self::Normal;
        }
        if headroom < COMMIT_CRITICAL_BELOW {
            return Self::Critical;
        }
        match was {
            Self::Normal if headroom < COMMIT_TIGHT_BELOW => Self::Tight,
            Self::Critical if headroom < COMMIT_TIGHT_FROM => Self::Critical,
            Self::Critical => Self::Tight,
            other => other,
        }
    }

    fn action(self) -> &'static str {
        match self {
            Self::Normal => "kept mip textures back to their usual ceiling",
            Self::Tight => "kept mip textures held to half their ceiling",
            Self::Critical => "no mip textures kept",
        }
    }
}

static COMMIT: AtomicU8 = AtomicU8::new(Commit::Normal as u8);
static COMMIT_LOOKED_MS: AtomicU64 = AtomicU64::new(0);

/// Last observed commit pressure (`Commit::Normal` when off or before first look).
pub(crate) fn commit() -> Commit {
    Commit::from_stored(COMMIT.load(Relaxed))
}

fn commit_cut_for(asked: Option<bool>, wine: bool) -> bool {
    asked.unwrap_or(!wine)
}

fn commit_cut_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let wine = crate::host::on_wine();
        let asked = parse(std::env::var("BOGDY_COMMIT_PRESSURE").ok().as_deref());
        let on = commit_cut_for(asked, wine);
        tracing::info!(
            on,
            wine,
            "memory: commit pressure (BOGDY_COMMIT_PRESSURE; on: low Windows commit headroom cuts kept mip textures)"
        );
        on
    })
}

/// Polled once every 5 s from the host sweep before idle trims.
pub(crate) fn look_commit() {
    if !commit_cut_on() {
        return;
    }
    let now = crate::host::now_ms();
    let last = COMMIT_LOOKED_MS.load(Relaxed);
    if last != 0 && now < last.saturating_add(COMMIT_LOOK_EVERY_MS) {
        return;
    }
    if COMMIT_LOOKED_MS
        .compare_exchange(last, now.max(1), Relaxed, Relaxed)
        .is_err()
    {
        return;
    }
    let Some(headroom) = crate::host::available_commit_headroom() else {
        return;
    };
    let was = commit();
    let next = Commit::after(was, headroom);
    if next != was {
        COMMIT.store(next as u8, Relaxed);
        tracing::info!(
            headroom_mib = headroom >> 20,
            "memory: commit pressure {was:?} to {next:?} (BOGDY_COMMIT_PRESSURE); {}",
            next.action()
        );
    }
}

/// Kept-mip byte ceiling adjusted for commit pressure.
pub(crate) fn kept_mips_under(limit: u64, level: Commit) -> u64 {
    match level {
        Commit::Normal => limit,
        Commit::Tight => limit / 2,
        Commit::Critical => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::{parse, saver_for_installed_kib};

    #[test]
    fn the_saver_is_on_through_24_gib_installed() {
        for (gib, on) in [(0, false), (16, true), (24, true), (32, false), (64, false)] {
            assert_eq!(saver_for_installed_kib(gib * 1024 * 1024), on, "{gib} GiB");
        }
        assert!(saver_for_installed_kib(24 * 1024 * 1024 - 1));
        assert!(!saver_for_installed_kib(24 * 1024 * 1024 + 1));
    }

    #[test]
    fn the_switch_reads_on_off_and_leaves_the_rest_to_the_card() {
        assert_eq!(parse(Some("1")), Some(true));
        assert_eq!(parse(Some(" On ")), Some(true));
        assert_eq!(parse(Some("0")), Some(false));
        assert_eq!(parse(Some("no")), Some(false));
        assert_eq!(parse(Some("auto")), None);
        assert_eq!(parse(None), None);
    }

    #[test]
    fn commit_pressure_uses_hysteresis_and_scales_kept_mips() {
        use super::{Commit, commit_cut_for, kept_mips_under};
        const GIB: u64 = 1 << 30;
        assert_eq!(Commit::after(Commit::Normal, 3 * GIB), Commit::Normal);
        assert_eq!(Commit::after(Commit::Normal, 3 * GIB - 1), Commit::Tight);
        assert_eq!(Commit::after(Commit::Tight, 4 * GIB), Commit::Tight);
        assert_eq!(Commit::after(Commit::Tight, 5 * GIB), Commit::Normal);
        assert_eq!(Commit::after(Commit::Tight, 3 * GIB / 2 - 1), Commit::Critical);
        assert_eq!(Commit::after(Commit::Critical, 5 * GIB / 2 - 1), Commit::Critical);
        assert_eq!(Commit::after(Commit::Critical, 5 * GIB / 2), Commit::Tight);
        assert_eq!(Commit::after(Commit::Critical, 5 * GIB), Commit::Normal);
        assert_eq!(kept_mips_under(2048 << 20, Commit::Normal), 2048 << 20);
        assert_eq!(kept_mips_under(2048 << 20, Commit::Tight), 1024 << 20);
        assert_eq!(kept_mips_under(2048 << 20, Commit::Critical), 0);
        assert!(commit_cut_for(None, false));
        assert!(!commit_cut_for(None, true));
        assert!(commit_cut_for(Some(true), true));
        assert!(!commit_cut_for(Some(false), false));
    }
}
