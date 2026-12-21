//! The colour of a presented frame without the title's interface, for
//! frame generation's UI exclusion (XeSS-FG's `RES_HUDLESS_COLOR`, DLSS-G's
//! `DLSSG.HUDLess`, FSR's `hudless`): on Xbox Series X (including 3840x2160
//! single-plane mode) the title draws the entire interface directly into the
//! texture it presents via one fullscreen triangle of the interface composite.
//! Right before that draw, this module copies the pre-UI target into one of
//! four dedicated textures; when the list is submitted and its target is
//! presented, the presenter hands that clean pre-UI copy to frame generation
//! so the minimap, crosshair, subtitles, speedometer, and menus are excluded
//! from interpolation.
//!
//! Adapted from VGLALALA/vodka-rdna and JaxeMaster/Jaxe `hudless.rs`
//! (GPL-3.0-or-later, matching `bogdy`). Enabled by default whenever frame
//! generation runs (`BOGDY_FG_HUDLESS=0` disables capture as an escape hatch).

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_RESOURCE_DIMENSION_TEXTURE2D, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST,
    ID3D12Resource,
};
use windows::core::Interface;

use crate::host::HostList;
use crate::object::This;
use crate::pipeline::host::HostPipeline;

/// The title's interface composite where the interface is no separate plane of
/// the present: one fullscreen triangle that blends the interface target over
/// the frame's colour. Content hashes are blake3's first 16 hex digits
/// (`pipeline.rs` `Shader::hash`).
pub(crate) const INTERFACE_COMPOSITE: [&str; 2] = ["0602c2384acbb3b2", "a78d088fa55aa495"];

/// Whether draws are inspected for the pre-UI frame copy: frame generation is
/// active (either XeSS FG or DLSS/FSR FG) and capture has not been disabled via
/// `BOGDY_FG_HUDLESS=0` / `off` / `false` / `no`.
#[inline]
pub(crate) fn wanted() -> bool {
    !disabled() && (crate::xefg::presents() || crate::dlssfg::generated_each() != 0)
}

pub(crate) fn disabled() -> bool {
    static OFF: OnceLock<bool> = OnceLock::new();
    *OFF.get_or_init(|| {
        let raw = std::env::var("BOGDY_FG_HUDLESS").ok();
        let off = parse_disabled(raw.as_deref());
        if off {
            tracing::info!("hudless: BOGDY_FG_HUDLESS=0, pre-UI interface capture disabled");
        }
        off
    })
}

fn parse_disabled(raw: Option<&str>) -> bool {
    raw.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

/// `BOGDY_FG_HUDLESS_TRACKED=1`: use the list's tracked layout instead of
/// `LAYOUT_RENDER_TARGET` for the copy barrier (legacy escape hatch).
fn tracked_layout() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var("BOGDY_FG_HUDLESS_TRACKED")
            .is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes"))
    })
}

/// The host textures of the last presents (their addresses): the title
/// presents two (or three with triple buffering) in turn.
static SHOWN: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
static SHOWN_NEXT: AtomicU32 = AtomicU32::new(0);

/// A copy of a presented texture taken immediately before the interface composite.
struct Copied {
    id: u64,
    target: usize,
    texture: Arc<ID3D12Resource>,
}

static HUD_PENDING: Mutex<Vec<Copied>> = Mutex::new(Vec::new());
static HUD_SUBMITTED: Mutex<Vec<Copied>> = Mutex::new(Vec::new());
static HUD_NEXT_ID: AtomicU64 = AtomicU64::new(0);

struct HudlessTextures {
    size: [u32; 2],
    format: i32,
    textures: [Arc<ID3D12Resource>; 4],
}

static HUD_TEXTURES: Mutex<Option<HudlessTextures>> = Mutex::new(None);

static HUD_COUNTS: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
const HUD_COPIES: usize = 0;
const HUD_TAGGED: usize = 1;
const HUD_MISSING: usize = 2;
const HUD_COMPOSITES: usize = 3;
const HUD_AGAIN: usize = 4;
const HUD_OTHERS: usize = 5;
const HUD_BUSY: usize = 6;
const HUD_STALE: usize = 7;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// Before a draw of `pipeline` into `target` alone (no depth), while frame
/// generation is running: if `target` is a texture the title presents and the
/// draw is the title's interface composite ([`INTERFACE_COMPOSITE`]; one
/// triangle, one instance), copy the target as it is right now (the frame
/// without the HUD) into one of our four rotating textures in front of the draw.
/// One copy per command list.
pub(crate) fn before_target_draw(
    list: &HostList,
    target: This,
    pipeline: &HostPipeline,
    triangle: bool,
) {
    let Some(texture) = crate::resource::host_resource(target) else {
        return;
    };
    let shown = texture.as_raw() as usize;
    if !SHOWN.iter().any(|s| s.load(Ordering::Relaxed) == shown) {
        return;
    }
    let composite = triangle
        && INTERFACE_COMPOSITE
            .iter()
            .all(|hash| pipeline.stages.iter().any(|s| s.shader.hash == *hash));
    if !composite {
        HUD_COUNTS[HUD_OTHERS].fetch_add(1, Ordering::Relaxed);
        static SEEN: Mutex<Vec<usize>> = Mutex::new(Vec::new());
        let key = std::ptr::from_ref(pipeline) as usize;
        let mut seen = lock(&SEEN);
        if !seen.contains(&key) && seen.len() < 24 {
            seen.push(key);
            let hashes: Vec<&str> = pipeline
                .stages
                .iter()
                .map(|s| s.shader.hash.as_str())
                .collect();
            tracing::info!(
                pipeline = %pipeline.name,
                state = %pipeline.state,
                triangle,
                hashes = ?hashes,
                after_the_copy_in_its_list = list.hudless() != 0,
                "frame generation: pipeline draws into presented texture"
            );
        }
        return;
    }
    HUD_COUNTS[HUD_COMPOSITES].fetch_add(1, Ordering::Relaxed);
    if list.hudless() != 0 {
        HUD_COUNTS[HUD_AGAIN].fetch_add(1, Ordering::Relaxed);
        return;
    }
    let id = HUD_NEXT_ID.fetch_add(1, Ordering::Relaxed) + 1;
    let Some(host_texture) = crate::resource::host_copy(target) else {
        return;
    };
    let Some(tracked) = list.layout_of_now(&host_texture, 0) else {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Ordering::Relaxed) {
            tracing::warn!(
                "frame generation: presented texture has more than one subresource; pre-UI copy skipped (said once)"
            );
        }
        return;
    };
    // The draw that follows writes the texture as its render target, so the
    // title's barriers have it in RENDER_TARGET here even if the list that
    // moved it there has not been submitted yet (avoids D3D12 error 1334 /
    // skipped AMD DCC flush).
    let layout = if tracked_layout() {
        tracked
    } else {
        crate::barriers::LAYOUT_RENDER_TARGET
    };
    if tracked != crate::barriers::LAYOUT_RENDER_TARGET {
        HUD_COUNTS[HUD_STALE].fetch_add(1, Ordering::Relaxed);
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Ordering::Relaxed) {
            tracing::info!(
                tracked,
                used = layout,
                "frame generation: before interface composite, tracked layout differs from render target; using {} (said once)",
                if layout == crate::barriers::LAYOUT_RENDER_TARGET {
                    "RENDER_TARGET"
                } else {
                    "tracked"
                }
            );
        }
    }
    let Some(copy) = hudless_texture(texture, id) else {
        return;
    };
    // Make sure the captured texture matches the swap chain format family
    // (already checked in `hudless_texture`); copy right before the draw.
    let [to, back] = crate::barriers::around(
        texture,
        crate::barriers::WHOLE,
        layout,
        crate::barriers::ACCESS_COPY_SOURCE,
    );
    crate::barriers::record_textures(&list.list, std::slice::from_ref(&to));
    list.note_gpu_work();
    // SAFETY: an open list; source transitioned to COPY_SOURCE, dest is in
    // COPY_DEST; matching dimensions, single mip/sample, same format family.
    unsafe { list.list.CopyResource(copy.as_ref(), texture) };
    crate::barriers::record_textures(&list.list, std::slice::from_ref(&back));
    // Keep the Arc reservation alive until the recording command list finishes.
    list.hold(Box::new(copy.clone()));
    list.hold(Box::new(host_texture));
    let mut pending = lock(&HUD_PENDING);
    pending.retain(|c| id.saturating_sub(c.id) < 16);
    pending.push(Copied {
        id,
        target: shown,
        texture: copy,
    });
    drop(pending);
    list.mark_hudless(id);
    HUD_COUNTS[HUD_COPIES].fetch_add(1, Ordering::Relaxed);
    static ONCE: AtomicBool = AtomicBool::new(false);
    if !ONCE.swap(true, Ordering::Relaxed) {
        // SAFETY: a live texture.
        let desc = unsafe { texture.GetDesc() };
        tracing::info!(
            width = desc.Width,
            height = desc.Height,
            format = desc.Format.0,
            pipeline = %pipeline.name,
            state = %pipeline.state,
            "frame generation: pre-UI HUD-less frame captured before interface composite (first time)"
        );
    }
}

/// One of the four rotating textures that receive pre-UI copies, created in
/// the swap chain's format family to match `target`.
fn hudless_texture(target: &ID3D12Resource, id: u64) -> Option<Arc<ID3D12Resource>> {
    // SAFETY: a live texture.
    let desc = unsafe { target.GetDesc() };
    let plain = desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE2D
        && desc.DepthOrArraySize == 1
        && desc.MipLevels == 1
        && desc.SampleDesc.Count == 1;
    let format = crate::host::swap_format(desc.Format).filter(|_| plain);
    let Some(format) = format else {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Ordering::Relaxed) {
            tracing::warn!(
                format = desc.Format.0,
                levels = desc.MipLevels,
                samples = desc.SampleDesc.Count,
                "frame generation: presented texture cannot be copied for pre-UI HUD-less capture (said once)"
            );
        }
        return None;
    };
    let size = [desc.Width as u32, desc.Height];
    let mut slot = lock(&HUD_TEXTURES);
    if slot
        .as_ref()
        .is_none_or(|t| t.size != size || t.format != format.0)
    {
        let mut ours = desc;
        ours.Format = format;
        ours.Flags = D3D12_RESOURCE_FLAG_NONE;
        ours.Alignment = 0;
        let textures = (0..4)
            .map(|_| crate::dlssfg::texture(&ours, D3D12_RESOURCE_STATE_COPY_DEST).map(Arc::new))
            .collect::<Option<Vec<_>>>()?;
        let textures: [Arc<ID3D12Resource>; 4] = textures.try_into().ok()?;
        *slot = Some(HudlessTextures {
            size,
            format: format.0,
            textures,
        });
    }
    let textures = &slot.as_ref()?.textures;
    // Reservation stays live across pending, submitted, and the command list
    // that tags/reads it (adapted from larpcity PR #2422).
    if let Some(texture) = reserve_texture(textures, id) {
        return Some(texture);
    }
    HUD_COUNTS[HUD_BUSY].fetch_add(1, Ordering::Relaxed);
    None
}

fn reserve_texture<T>(textures: &[Arc<T>; 4], id: u64) -> Option<Arc<T>> {
    let start = id as usize % textures.len();
    textures[start..]
        .iter()
        .chain(&textures[..start])
        .find(|texture| Arc::strong_count(texture) == 1)
        .cloned()
}

/// A host list that recorded pre-UI copy `id` is being submitted.
pub(crate) fn submitted(id: u64) {
    if id == 0 {
        return;
    }
    let copied = {
        let mut pending = lock(&HUD_PENDING);
        let at = pending.iter().position(|c| c.id == id);
        at.map(|i| pending.swap_remove(i))
    };
    if let Some(copied) = copied {
        let mut submitted = lock(&HUD_SUBMITTED);
        if submitted.len() >= 8 {
            submitted.remove(0);
        }
        submitted.push(copied);
    }
}

/// At a present of host texture `shown`: remember it in [`SHOWN`] and take the
/// first submitted pre-UI copy for it since its last present. Called on every
/// present so no stale copy ever carries over into the next frame.
pub(crate) fn presented(shown: &ID3D12Resource) -> Option<Arc<ID3D12Resource>> {
    let shown_addr = shown.as_raw() as usize;
    if !SHOWN.iter().any(|s| s.load(Ordering::Relaxed) == shown_addr) {
        SHOWN[SHOWN_NEXT.fetch_add(1, Ordering::Relaxed) as usize % SHOWN.len()]
            .store(shown_addr, Ordering::Relaxed);
    }
    let mut submitted = lock(&HUD_SUBMITTED);
    let first = submitted
        .iter()
        .position(|c| c.target == shown_addr)
        .map(|i| submitted.remove(i));
    submitted.retain(|c| c.target != shown_addr);
    if first.is_some() {
        HUD_COUNTS[HUD_TAGGED].fetch_add(1, Ordering::Relaxed);
    } else if wanted() {
        HUD_COUNTS[HUD_MISSING].fetch_add(1, Ordering::Relaxed);
    }
    // Note: in active gameplay the title can composite via a different pass or
    // command-list target; emit a one-time diagnostic summary when `missing`
    // builds up with zero composites so future logs pinpoint why capture paused.
    static MISSING_DIAG: AtomicBool = AtomicBool::new(false);
    static REPORT: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    let mut report = lock(&REPORT);
    let now = std::time::Instant::now();
    if report.is_none_or(|last| now.duration_since(last) >= std::time::Duration::from_secs(10)) {
        *report = Some(now);
        drop(report);
        let take = |n: usize| HUD_COUNTS[n].swap(0, Ordering::Relaxed);
        let copies = take(HUD_COPIES);
        let tagged = take(HUD_TAGGED);
        let missing = take(HUD_MISSING);
        let composites = take(HUD_COMPOSITES);
        let again = take(HUD_AGAIN);
        let others = take(HUD_OTHERS);
        let busy = take(HUD_BUSY);
        let stale_layout = take(HUD_STALE);
        if copies > 0 || tagged > 0 || missing > 0 || composites > 0 {
            tracing::info!(
                copies,
                tagged,
                missing,
                composites,
                again,
                others,
                busy,
                stale_layout,
                "frame generation: pre-UI hudless copies, last ten seconds"
            );
            if missing >= 120 && composites == 0 && others == 0 && !MISSING_DIAG.swap(true, Ordering::Relaxed) {
                tracing::info!(
                    shown_slots = ?SHOWN.iter().map(|s| format!("{:#x}", s.load(Ordering::Relaxed))).collect::<Vec<_>>(),
                    "frame generation: no single-target draws hit SHOWN during gameplay; UI composition falls back via UI_MODE_AUTO (said once)"
                );
            }
        }
    }
    first.map(|c| c.texture)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hudless_capture_is_enabled_by_default_and_opts_out_cleanly() {
        assert!(!parse_disabled(None));
        assert!(!parse_disabled(Some("")));
        assert!(!parse_disabled(Some("1")));
        assert!(!parse_disabled(Some("on")));
        assert!(!parse_disabled(Some("true")));
        assert!(parse_disabled(Some("0")));
        assert!(parse_disabled(Some("off")));
        assert!(parse_disabled(Some("false")));
        assert!(parse_disabled(Some("no")));
        assert!(parse_disabled(Some(" OFF ")));
    }

    #[test]
    fn a_reserved_hudless_texture_stays_unavailable_until_the_reader_releases_it() {
        let textures = std::array::from_fn(|slot| Arc::new(slot));
        let pending = reserve_texture(&textures, 0).unwrap();
        let held = reserve_texture(&textures, 1).unwrap();
        let reserved = [
            reserve_texture(&textures, 2).unwrap(),
            reserve_texture(&textures, 3).unwrap(),
        ];
        assert!(reserve_texture(&textures, 0).is_none());
        drop(pending);
        assert_eq!(*reserve_texture(&textures, 1).unwrap(), 0);
        drop(held);
        assert_eq!(*reserve_texture(&textures, 1).unwrap(), 1);
        drop(reserved);
    }
}
