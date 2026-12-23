//! Intel XeSS frame generation (`BOGDY_XESS_FG=<2..4>`, the multiplier: 2x to 4x, within what the card offers) from
//! Intel's `libxess_fg.dll` and `libxell.dll` in `BOGDY_XESS_PATH`. Unlike [`crate::dlssfg`], whose own pacer shows
//! the frames it generates, XeSS FG is a swap chain: Intel's proxy is made in place of ours ([`swap_chain`]) and
//! generates and paces the frames itself at each present. It needs Intel's latency library (XeLL) beside it, whose
//! markers carry each frame's present id.
//!
//! Each frame's inputs are the ones the upscaler's dispatch gives frame generation ([`crate::dlssfg::dispatched`]:
//! our copies of its depth and motion vectors, its jitter and motion-vector scale, the camera), tagged on the list
//! that copies the frame into the back buffer ([`tag`]), with the picture before the title's interface planes as the
//! HUD-less picture: the interface is kept out of the generated frames. Works with any upscaler of the layer's (FSR,
//! XeSS, DLSS), not with the title's own (no dispatch of ours gives the inputs).
//!
//! VODKA ported XeSS frame generation on 2026-12-10 from MrEikka/jaxe
//! (GPL-3.0, as bogdy), `crates/jaxe-gpu/src/xefg.rs`. While its swap chain presents,
//! FSR/DLSS frame generation ([`crate::dlssfg`]) and AMD's swap chain ([`crate::fsrfg`]) stay off: one generator.

use std::ffi::{CStr, c_char, c_void};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering::{Acquire, Relaxed, Release}};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D12::{D3D12_RESOURCE_STATES, ID3D12CommandQueue, ID3D12Device, ID3D12GraphicsCommandList, ID3D12Resource};
use windows::Win32::Graphics::Dxgi::{DXGI_SWAP_CHAIN_DESC1, IDXGIFactory2, IDXGISwapChain3, IDXGISwapChain4};
use windows::core::{GUID, Interface};

type Handle = *mut c_void;
type LogFn = unsafe extern "C" fn(*const c_char, u32, *mut c_void);

const SUCCESS: i32 = 0;
// xefg_swapchain.h, xefg_swapchain_d3d12.h, xell.h (XeSS SDK 3.0).
const INIT_INVERTED_DEPTH: u32 = 1 << 0;
const INIT_HIGH_RES_MV: u32 = 1 << 2;
const INIT_JITTERED_MV: u32 = 1 << 4;
const RES_HUDLESS_COLOR: u32 = 0;
const RES_DEPTH: u32 = 1;
const RES_MOTION_VECTOR: u32 = 2;
const RV_ONLY_NOW: u32 = 1;
const UI_MODE_AUTO: u32 = 0;
const UI_MODE_NONE: u32 = 1;
const UI_COMPOSITION_ENABLED: u32 = 1;
const UI_COMPOSITION_DISABLED: u32 = 0;
const LOG_WARNING: u32 = 2;
const XELL_SIMULATION_START: u32 = 0;
const XELL_SIMULATION_END: u32 = 1;
const XELL_RENDERSUBMIT_START: u32 = 2;
const XELL_RENDERSUBMIT_END: u32 = 3;
const XELL_PRESENT_START: u32 = 4;
const XELL_PRESENT_END: u32 = 5;

#[repr(C)]
struct InitParams {
    application_swap_chain: *mut c_void,
    init_flags: u32,
    max_interpolated_frames: u32,
    creation_node_mask: u32,
    visible_node_mask: u32,
    temp_buffer_heap: *mut c_void,
    buffer_heap_offset: u64,
    temp_texture_heap: *mut c_void,
    texture_heap_offset: u64,
    pipeline_library: *mut c_void,
    ui_mode: u32,
}

#[repr(C)]
struct ResourceData {
    kind: u32,
    validity: u32,
    base: [u32; 2],
    size: [u32; 2],
    resource: *mut c_void,
    incoming_state: i32,
}

#[repr(C)]
struct FrameConstants {
    view: [f32; 16],
    projection: [f32; 16],
    jitter: [f32; 2],
    motion_scale: [f32; 2],
    reset_history: u32,
    frame_render_time: f32,
}

#[repr(C)]
#[derive(Default)]
struct PresentStatus {
    frames_presented: u32,
    frame_gen_result: i32,
    is_frame_gen_enabled: u32,
}

#[repr(C)]
#[derive(Default)]
struct Properties {
    required_descriptor_count: u32,
    temp_buffer_heap_size: u64,
    temp_texture_heap_size: u64,
    constant_buffer_size: u64,
    max_supported_interpolations: u32,
}

#[repr(C)]
#[derive(Default)]
struct Version {
    major: u16,
    minor: u16,
    patch: u16,
    reserved: u16,
}

#[repr(C)]
struct SleepParams {
    minimum_interval_us: u32,
    bits: u32,
}

const _: () = {
    assert!(size_of::<InitParams>() == 72);
    assert!(size_of::<ResourceData>() == 40);
    assert!(size_of::<FrameConstants>() == 152);
    assert!(size_of::<Properties>() == 40);
};

type Destroy = unsafe extern "C" fn(Handle) -> i32;

// SDK 3.0.2 releases proxy COM references, then FG, then XeLL. Guards are
// created in the reverse order and disarmed only when Running takes over.
struct Owned(Handle, Destroy);

impl Owned {
    fn transfer(self) -> Handle {
        std::mem::ManuallyDrop::new(self).0
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: a successful create handed this guard sole ownership.
        unsafe { (self.1)(self.0) };
    }
}

struct Api {
    destroy: Destroy,
    xell_destroy: Destroy,
    create: unsafe extern "C" fn(*mut c_void, *mut Handle) -> i32,
    set_logging: unsafe extern "C" fn(Handle, u32, LogFn, *mut c_void) -> i32,
    set_latency: unsafe extern "C" fn(Handle, Handle) -> i32,
    init_from_desc: unsafe extern "C" fn(Handle, HWND, *const DXGI_SWAP_CHAIN_DESC1, *const c_void, *mut c_void, *mut c_void, *const InitParams) -> i32,
    swap_chain_ptr: unsafe extern "C" fn(Handle, *const GUID, *mut *mut c_void) -> i32,
    properties: unsafe extern "C" fn(Handle, *mut Properties) -> i32,
    set_interpolated: unsafe extern "C" fn(Handle, u32) -> i32,
    set_enabled: unsafe extern "C" fn(Handle, u32) -> i32,
    set_ui_composition: unsafe extern "C" fn(Handle, u32) -> i32,
    tag_resource: unsafe extern "C" fn(Handle, *mut c_void, u32, *const ResourceData) -> i32,
    tag_constants: unsafe extern "C" fn(Handle, u32, *const FrameConstants) -> i32,
    set_present_id: unsafe extern "C" fn(Handle, u32) -> i32,
    last_status: unsafe extern "C" fn(Handle, *mut PresentStatus) -> i32,
    xell_create: unsafe extern "C" fn(*mut c_void, *mut Handle) -> i32,
    xell_sleep_mode: unsafe extern "C" fn(Handle, *const SleepParams) -> i32,
    xell_sleep: unsafe extern "C" fn(Handle, u32) -> i32,
    xell_marker: unsafe extern "C" fn(Handle, u32, u32) -> i32,
}

static API: OnceLock<Result<Api, String>> = OnceLock::new();
static VERSION: OnceLock<String> = OnceLock::new();

/// The multiplier asked for (`BOGDY_XESS_FG` or `settings.ini` `frame_generator = xess`:
/// 2 to 4; anything else: off).
fn asked() -> u32 {
    static ASKED: OnceLock<u32> = OnceLock::new();
    *ASKED.get_or_init(|| match std::env::var("BOGDY_XESS_FG") {
        Ok(v) if !v.trim().is_empty() => v
            .trim()
            .trim_end_matches(['x', 'X'])
            .parse()
            .ok()
            .filter(|n| (2..=4).contains(n))
            .unwrap_or(0),
        _ => crate::dlssfg::asked_xess_multiplier(),
    })
}

/// XeSS frame generation is asked for in this run (the upscaler dispatch then gathers its inputs).
pub(crate) fn on() -> bool {
    asked() > 0
}

// A request survives a failed swap-chain creation. Only the owner
// published by activate can reserve space, at the SDK-clamped count.
fn reserved_frames(state: Startup, requested: u32, offered: u32) -> u32 {
    if state == Startup::Active { requested.min(offered).saturating_sub(1) } else { 0 }
}

pub(crate) fn reserved_generated_each() -> u32 {
    reserved_frames(startup(), asked(), most())
}

/// Intel's swap chain presents in this run (made at the swap chain's creation). Read without [`RUNNING`]'s lock: the
/// presenting thread holds it through XeLL's wait ([`sleep`]), and other threads ask this each frame.
pub(crate) fn presents() -> bool {
    startup() == Startup::Active
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
enum Startup {
    Disabled,
    Pending,
    Active,
    PlainFallback,
}

static STARTUP: AtomicU8 = AtomicU8::new(Startup::Pending as u8);

fn phase(requested: bool, state: u8) -> Startup {
    if !requested {
        Startup::Disabled
    } else if state == Startup::Active as u8 {
        Startup::Active
    } else if state == Startup::PlainFallback as u8 {
        Startup::PlainFallback
    } else {
        Startup::Pending
    }
}

fn startup() -> Startup {
    phase(on(), STARTUP.load(Acquire))
}

/// Intel's swap chain was asked for in this run and could not be made.
pub(crate) fn failed() -> bool {
    startup() == Startup::PlainFallback
}

/// Intel's two libraries are in the folder a start would load them from.
pub(crate) fn installed() -> bool {
    static FOUND: OnceLock<bool> = OnceLock::new();
    *FOUND.get_or_init(|| {
        resolve_xess_dir().is_ok_and(|dir| ["libxess_fg.dll", "libxell.dll"].iter().all(|f| dir.join(f).is_file()))
    })
}

pub(crate) fn reserves_latency() -> bool {
    matches!(startup(), Startup::Pending | Startup::Active)
}

/// The frames shown to each of the title's while XeSS FG generates now (0: not generating).
static SHOWN_EACH: AtomicU32 = AtomicU32::new(0);
/// The highest multiplier Intel's SDK offers on this GPU (2x on NVIDIA/AMD,
/// 4x once `xeunlock` lifts the cap on `libxess_fg.dll` 1.3.1.78), whatever was
/// asked for, so the overlay, F10 and logs can explain a higher one. 0 until
/// the swap chain is made.
static MOST: AtomicU32 = AtomicU32::new(0);
/// Requested multiplier and active capped multiplier while XeSS FG is held
/// below the asked rate (`CAPPED_TO == 0` when uncapped).
static CAPPED_REQ: AtomicU32 = AtomicU32::new(0);
static CAPPED_TO: AtomicU32 = AtomicU32::new(0);
/// Interpolated frames the provider accepts after the unlock (3 = 4x); 0 when
/// the unlock did not apply.
static UNLOCKED: AtomicU32 = AtomicU32::new(0);
static GENERATED: AtomicU64 = AtomicU64::new(0);

/// For the overlay: XeSS FG's version and the multiplier while it generates.
pub(crate) fn status() -> Option<(String, u32)> {
    if !presents() { return None; }
    let each = SHOWN_EACH.load(Relaxed);
    (each > 1).then(|| (VERSION.get().cloned().unwrap_or_default(), each))
}

/// If XeSS FG is clamped below the requested multiplier (e.g. when `xeunlock`
/// did not apply), returns `(requested, active)`.
pub(crate) fn capped() -> Option<(u32, u32)> {
    if !presents() { return None; }
    let cap = CAPPED_TO.load(Relaxed);
    if cap > 0 {
        let req = CAPPED_REQ.load(Relaxed);
        return (req > cap).then_some((req, cap));
    }
    held_to(asked(), most())
}

fn held_to(asked: u32, most: u32) -> Option<(u32, u32)> {
    (most > 0 && asked > most).then_some((asked, most))
}

/// The highest multiplier on this GPU while [`presents`], also where the one
/// asked for at startup is lower.
pub(crate) fn most() -> u32 {
    MOST.load(Relaxed)
}

fn resolve_xess_dir() -> Result<std::path::PathBuf, String> {
    if let Ok(p) = std::env::var("BOGDY_XESS_PATH") {
        let trimmed = p.trim();
        if !trimmed.is_empty() {
            return Ok(std::path::PathBuf::from(trimmed));
        }
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(parent) = exe.parent()
    {
        for candidate in [parent.join("xess"), parent.to_path_buf()] {
            if candidate.join("libxess_fg.dll").is_file() && candidate.join("libxell.dll").is_file() {
                return Ok(candidate);
            }
        }
    }
    Err("BOGDY_XESS_PATH unset (and libxess_fg.dll/libxell.dll not found beside exe or in xess\\)".to_owned())
}

fn load() -> Result<Api, String> {
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_WITH_ALTERED_SEARCH_PATH, LoadLibraryExW};
    let dir = resolve_xess_dir()?;
    let dir = dir.to_string_lossy();
    let open = |name: &str| -> Result<_, String> {
        let path = format!(r"{}\{name}", dir.trim_end_matches(['\\', '/']));
        let wide: Vec<u16> = path.encode_utf16().chain([0]).collect();
        // SAFETY: a terminated path.
        let module = unsafe { LoadLibraryExW(wide.as_ptr(), null_mut(), LOAD_WITH_ALTERED_SEARCH_PATH) };
        if module.is_null() { Err(format!("no {path}")) } else { Ok(module) }
    };
    let xell = open("libxell.dll")?;
    let fg = open("libxess_fg.dll")?;
    // Native XeSS multi-frame: before any context is made, lift Intel's cap on
    // this GPU up to 4x when XeSS is asked for, so F10 can switch 2x, 3x and
    // 4x live. Only the known provider build (1.3.1.78) is patched; any other
    // keeps Intel's cap. `BOGDY_XESS_MFG_UNLOCK=0` turns it off.
    if asked() > 0 && crate::xeunlock::enabled() {
        const MOST_UNLOCKED: u32 = 3;
        match crate::xeunlock::apply(fg, MOST_UNLOCKED) {
            Ok(build) => {
                UNLOCKED.store(MOST_UNLOCKED, Relaxed);
                tracing::info!(%build, most = MOST_UNLOCKED + 1, "XeSS frame generation: unlocked for more than one generated frame");
                // The library paces only one generated frame itself: above 2x
                // the rest would arrive in a clump.
                crate::xepacing::install(fg);
            }
            Err(why) => tracing::warn!(%why, "XeSS frame generation: not unlocked past Intel's cap"),
        }
    }
    let find = |m, name: &CStr| -> Result<usize, String> {
        // SAFETY: a loaded module and a terminated name.
        unsafe { GetProcAddress(m, name.as_ptr().cast()) }.map(|f| f as usize).ok_or_else(|| format!("no {}", name.to_string_lossy()))
    };
    macro_rules! f {
        ($m:expr, $n:literal) => {
            // SAFETY: the SDK's export of the field's signature.
            unsafe { std::mem::transmute::<usize, _>(find($m, $n)?) }
        };
    }
    let mut v = Version::default();
    let get_version: unsafe extern "C" fn(*mut Version) -> i32 = f!(fg, c"xefgSwapChainGetVersion");
    // SAFETY: room for the answer.
    if unsafe { get_version(&mut v) } == SUCCESS {
        let _ = VERSION.set(format!("{}.{}.{}", v.major, v.minor, v.patch));
    }
    Ok(Api {
        destroy: f!(fg, c"xefgSwapChainDestroy"),
        xell_destroy: f!(xell, c"xellDestroyContext"),
        create: f!(fg, c"xefgSwapChainD3D12CreateContext"),
        set_logging: f!(fg, c"xefgSwapChainSetLoggingCallback"),
        set_latency: f!(fg, c"xefgSwapChainSetLatencyReduction"),
        init_from_desc: f!(fg, c"xefgSwapChainD3D12InitFromSwapChainDesc"),
        swap_chain_ptr: f!(fg, c"xefgSwapChainD3D12GetSwapChainPtr"),
        properties: f!(fg, c"xefgSwapChainGetProperties"),
        set_interpolated: f!(fg, c"xefgSwapChainSetNumInterpolatedFrames"),
        set_enabled: f!(fg, c"xefgSwapChainSetEnabled"),
        set_ui_composition: f!(fg, c"xefgSwapChainSetUiCompositionState"),
        tag_resource: f!(fg, c"xefgSwapChainD3D12TagFrameResource"),
        tag_constants: f!(fg, c"xefgSwapChainTagFrameConstants"),
        set_present_id: f!(fg, c"xefgSwapChainSetPresentId"),
        last_status: f!(fg, c"xefgSwapChainGetLastPresentStatus"),
        xell_create: f!(xell, c"xellD3D12CreateContext"),
        xell_sleep_mode: f!(xell, c"xellSetSleepMode"),
        xell_sleep: f!(xell, c"xellSleep"),
        xell_marker: f!(xell, c"xellAddMarkerData"),
    })
}

fn api() -> Option<&'static Api> {
    match API.get_or_init(load) {
        Ok(api) => Some(api),
        Err(why) => {
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Relaxed) {
                tracing::warn!(why, "XeSS frame generation: not loaded; frames are presented as they are");
            }
            None
        }
    }
}

unsafe extern "C" fn log(message: *const c_char, level: u32, _: *mut c_void) {
    if message.is_null() {
        return;
    }
    // SAFETY: the SDK passes a terminated message for the call.
    let text = unsafe { CStr::from_ptr(message) }.to_string_lossy();
    if level >= 3 {
        tracing::warn!(%text, "XeSS frame generation");
    } else {
        tracing::info!(%text, "XeSS frame generation");
    }
}

/// The running context: XeSS FG's and XeLL's, the present id both carry, the flags it was made with.
struct Running {
    fg: Handle,
    xell: Handle,
    id: u32,
    flags: u32,
    enabled: bool,
    tagged: bool,
    /// Whether XeSS-FG's UI composition state is currently enabled (tracked so
    /// frames without a pre-UI HUD-less tag cleanly disable it and retry on
    /// error; adapted from larpcity PR #2422).
    ui_composition: bool,
    /// Whether `ui_composition` was just toggled to `true` on this frame
    /// (requests `reset_history` once so temporal history doesn't blend modes).
    ui_reset: bool,
    /// The multiplier last handed to Intel's swap chain (2 to 4; one it refused
    /// is not asked again).
    multiplier: u32,
    /// The most interpolated frames the library takes (its own or unlocked).
    max_interpolated: u32,
    /// The multiplier was just changed: the next tagged frame resets history.
    retune_reset: bool,
    /// The settings menu's multiplier at startup (`dlssfg::asked_xess_multiplier`,
    /// 0: off) and whether it has changed since (`follows_live`): from then on
    /// F10's count is followed live.
    live_at_start: u32,
    follows_live: bool,
    /// The frame id last given to `xellSleep`.
    slept: Option<u32>,
    /// Theseus 2.0: `BOGDY_XEFG_ENHANCED=1`: measured frame time for pacing
    /// (used only when `xepacing` has not yet measured a burst).
    enhanced: bool,
    last_tag: Option<std::time::Instant>,
    meter: Meter,
}

/// What a log line every 5 s says of the presents through Intel's swap chain: the times between them, the pictures
/// shown, XeLL's waits, and the frames generation paused for (no inputs, or switched off and on again).
struct Meter {
    start: std::time::Instant,
    last: Option<std::time::Instant>,
    presents: u32,
    shown: u64,
    longest_ms: f32,
    over_50: u32,
    over_100: u32,
    untagged: u32,
    pauses: u32,
    sleep_ms: f64,
    sleep_longest_ms: f32,
}

impl Meter {
    fn new() -> Meter {
        Meter {
            start: std::time::Instant::now(),
            last: None,
            presents: 0,
            shown: 0,
            longest_ms: 0.0,
            over_50: 0,
            over_100: 0,
            untagged: 0,
            pauses: 0,
            sleep_ms: 0.0,
            sleep_longest_ms: 0.0,
        }
    }

    fn presented(&mut self, shown: u32) {
        let now = std::time::Instant::now();
        if let Some(last) = self.last {
            let ms = now.duration_since(last).as_secs_f32() * 1000.0;
            self.longest_ms = self.longest_ms.max(ms);
            self.over_50 += u32::from(ms > 50.0);
            self.over_100 += u32::from(ms > 100.0);
        }
        self.last = Some(now);
        self.presents += 1;
        self.shown += u64::from(shown.max(1));
        let secs = now.duration_since(self.start).as_secs_f64();
        if secs >= 5.0 {
            tracing::info!(
                "XeSS frame generation: {:.1} presents a second, {:.1} pictures shown; between presents longest {:.1} ms, {} over 50 ms, {} over 100 ms; {} without inputs, {} paused; XeLL waited {:.1} ms a present, longest {:.1}",
                f64::from(self.presents) / secs,
                self.shown as f64 / secs,
                self.longest_ms,
                self.over_50,
                self.over_100,
                self.untagged,
                self.pauses,
                self.sleep_ms / f64::from(self.presents.max(1)),
                self.sleep_longest_ms,
            );
            let last = self.last;
            *self = Meter::new();
            self.last = last;
        }
    }
}

// SAFETY: used under the presenter's lock, one thread at a time.
unsafe impl Send for Running {}

static RUNNING: Mutex<Option<Running>> = Mutex::new(None);

fn held() -> std::sync::MutexGuard<'static, Option<Running>> {
    RUNNING.lock().unwrap_or_else(|e| e.into_inner())
}

/// Intel's proxy swap chain for `hwnd` in place of a plain one, when XeSS FG is asked for; `None` (asked for or
/// not) leaves the plain one to the caller. Depth inverted, motion vectors at render size without jitter: the
/// title's; a frame of another kind is presented without generation.
pub(crate) fn swap_chain(
    factory: &IDXGIFactory2,
    device: &ID3D12Device,
    queue: &ID3D12CommandQueue,
    hwnd: HWND,
    desc: &DXGI_SWAP_CHAIN_DESC1,
) -> Option<IDXGISwapChain3> {
    if startup() != Startup::Pending {
        return None;
    }
    let mut slot = held();
    activate(asked(), &STARTUP, &MOST, &SHOWN_EACH, &mut slot, || build(factory, device, queue, hwnd, desc))
}

// The caller holds the startup lock. Publish the owner and overlay data
// before readers can observe the final state, including on a plain retry.
fn activate<C, R>(
    requested: u32,
    state: &AtomicU8,
    most: &AtomicU32,
    shown: &AtomicU32,
    slot: &mut Option<R>,
    attempt: impl FnOnce() -> Result<(C, R, u32), String>,
) -> Option<C> {
    if phase(requested != 0, state.load(Acquire)) != Startup::Pending {
        return None;
    }
    match attempt() {
        Ok((chain, running, offered)) => {
            *slot = Some(running);
            shown.store(0, Relaxed);
            most.store(offered, Relaxed);
            state.store(Startup::Active as u8, Release);
            Some(chain)
        }
        Err(why) => {
            shown.store(0, Relaxed);
            most.store(0, Relaxed);
            tracing::warn!(why, "XeSS frame generation declined the swap chain, using plain presentation");
            state.store(Startup::PlainFallback as u8, Release);
            None
        }
    }
}

fn checked(stage: &str, code: i32) -> Result<(), String> {
    if code == SUCCESS { Ok(()) } else { Err(format!("{stage} ({code})")) }
}

fn build(
    factory: &IDXGIFactory2,
    device: &ID3D12Device,
    queue: &ID3D12CommandQueue,
    hwnd: HWND,
    desc: &DXGI_SWAP_CHAIN_DESC1,
) -> Result<(IDXGISwapChain3, Running, u32), String> {
    let api = API.get_or_init(load).as_ref().map_err(|why| format!("loading: {why}"))?;
    let mut xell = null_mut();
    // SAFETY: a live device and room for the result.
    checked("XeLL create", unsafe { (api.xell_create)(device.as_raw(), &mut xell) })?;
    if xell.is_null() {
        return Err("null XeLL handle".into());
    }
    let latency = Owned(xell, api.xell_destroy);
    // SAFETY: XeLL owns a live context. Bit zero enables latency reduction.
    checked("XeLL sleep mode", unsafe {
        (api.xell_sleep_mode)(xell, &SleepParams { minimum_interval_us: 0, bits: 1 })
    })?;
    let mut fg = null_mut();
    // SAFETY: as above.
    checked("FG create", unsafe { (api.create)(device.as_raw(), &mut fg) })?;
    if fg.is_null() {
        return Err("null FG handle".into());
    }
    let generation = Owned(fg, api.destroy);
    let flags = INIT_INVERTED_DEPTH;
    let ui_mode = select_ui_mode(crate::hudless::disabled());
    let params = InitParams {
        application_swap_chain: null_mut(),
        init_flags: flags,
        // The most the card offers (a fixed number past it is refused: "invalid argument" off Intel cards, which
        // offer one); the multiplier asked is set below within it.
        max_interpolated_frames: u32::MAX,
        creation_node_mask: 0,
        visible_node_mask: 0,
        temp_buffer_heap: null_mut(),
        buffer_heap_offset: 0,
        temp_texture_heap: null_mut(),
        texture_heap_offset: 0,
        pipeline_library: null_mut(),
        ui_mode,
    };
    let mut chain = null_mut();
    // SAFETY: live handles; the description, factory and queue outlive the call.
    unsafe {
        if let Err(why) = checked("logging", (api.set_logging)(fg, LOG_WARNING, log, null_mut())) {
            tracing::debug!(why, "XeSS FG logging unavailable");
        }
        checked("latency binding", (api.set_latency)(fg, xell))?;
        checked("initialization", (api.init_from_desc)(fg, hwnd, desc, null(), queue.as_raw(), factory.as_raw(), &params))?;
        if !crate::hudless::disabled() {
            tracing::info!(ui_mode, "XeSS frame generation: UI composition AUTO mode (follows per-frame pre-UI HUD-less capture; HUD exclusion ON by default)");
        } else {
            tracing::info!("XeSS frame generation: UI composition disabled (BOGDY_FG_HUDLESS=0)");
        }
        checked("proxy fetch", (api.swap_chain_ptr)(fg, &IDXGISwapChain4::IID, &mut chain))?;
    }
    if chain.is_null() {
        return Err("null proxy".into());
    }
    // SAFETY: successful GetSwapChainPtr returned an owned reference.
    let proxy = unsafe { IDXGISwapChain4::from_raw(chain) };
    let mut props = Properties::default();
    // SAFETY: a live FG context and room for the answer.
    checked("properties", unsafe { (api.properties)(fg, &mut props) })?;
    let max_interpolated = props.max_supported_interpolations.max(UNLOCKED.load(Relaxed));
    let interpolated = (asked() - 1).min(max_interpolated);
    if interpolated == 0 {
        return Err("no supported interpolation count".into());
    }
    // SAFETY: the count is within the reported or unlocked range.
    checked("interpolation count", unsafe { (api.set_interpolated)(fg, interpolated) })?;
    let swap_chain = proxy.cast().map_err(|e| format!("proxy cast: {e}"))?;
    let most = max_interpolated.saturating_add(1);
    let actual = interpolated.saturating_add(1);
    if asked() > most {
        CAPPED_REQ.store(asked(), Relaxed);
        CAPPED_TO.store(actual, Relaxed);
        tracing::warn!(
            asked = asked(),
            most,
            "XeSS frame generation: requested {}x, but Intel libxess_fg caps it at {}x (the unlock takes only 1.3.1.78); running at {}x",
            asked(),
            most,
            actual,
        );
    } else {
        CAPPED_REQ.store(0, Relaxed);
        CAPPED_TO.store(0, Relaxed);
    }
    tracing::info!(
        version = VERSION.get().map_or("?", String::as_str),
        asked = asked(),
        most,
        multiplier = actual,
        unlocked = UNLOCKED.load(Relaxed) > 1,
        "XeSS frame generation: its swap chain presents"
    );
    // Theseus 2.0: `BOGDY_XEFG_ENHANCED=1` provides fallback wall-clock frame
    // time when `xepacing` has not measured a burst (e.g. at 2x).
    let enhanced = matches!(std::env::var("BOGDY_XEFG_ENHANCED").as_deref(), Ok("1" | "on" | "true"));
    tracing::info!(enhanced, "XeSS frame generation: enhanced pacing (BOGDY_XEFG_ENHANCED)");
    let running = Running {
        fg: generation.transfer(),
        xell: latency.transfer(),
        id: 0,
        flags,
        enabled: false,
        tagged: false,
        ui_composition: false,
        ui_reset: false,
        multiplier: actual,
        max_interpolated,
        retune_reset: false,
        live_at_start: crate::dlssfg::asked_xess_multiplier(),
        follows_live: false,
        slept: None,
        enhanced,
        last_tag: None,
        meter: Meter::new(),
    };
    Ok((swap_chain, running, most))
}

fn flat(m: [[f32; 4]; 4]) -> [f32; 16] {
    let mut out = [0.0; 16];
    for (i, row) in m.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(row);
    }
    out
}

const IDENTITY: [f32; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

/// Tags the frame about to be presented, on `list` (the one that copies it into the back buffer): its depth and
/// motion vectors, `hudless` (the picture before the interface planes, in `hudless_state`, `size`) and constants.
/// Without inputs (no dispatch of the layer's upscaler this frame) generation pauses.
///
/// Returns the depth and motion vector copies tagged: the caller holds them on the list until it has run. Intel's
/// swap chain records its reads of them into `list` (valid only now), and the copies' other holders (the layer's
/// slot, the title's list that wrote them) may let go of them before this list runs: a new pair is made when the
/// title's textures change size, and the title's list is reset once it has landed, while this one may still wait
/// on the card. Without this hold the card could read freed memory.
#[must_use]
pub(crate) fn tag(
    list: &ID3D12GraphicsCommandList,
    hudless: &ID3D12Resource,
    hudless_state: D3D12_RESOURCE_STATES,
    size: [u32; 2],
    has_pre_ui: bool,
) -> Option<[ID3D12Resource; 2]> {
    let mut running = held();
    let r = running.as_mut()?;
    let api = api()?;
    let id = r.id;
    sleep(api, r);
    // SAFETY: a live XeLL context; markers of the frame's id.
    unsafe {
        for marker in [XELL_SIMULATION_START, XELL_SIMULATION_END, XELL_RENDERSUBMIT_START] {
            (api.xell_marker)(r.xell, id, marker);
        }
    }
    r.tagged = false;
    let Some(input) = crate::dlssfg::take_for_xefg() else {
        r.meter.untagged += 1;
        set_enabled(api, r, false);
        return None;
    };
    // The menu's count (F10) applies at once: Off pauses generation, 2x to 4x
    // is handed to Intel's swap chain within the most it takes.
    let want_mult = live_multiplier(asked(), r.live_at_start, crate::dlssfg::asked_xess_multiplier(), &mut r.follows_live);
    if want_mult == 0 {
        set_enabled(api, r, false);
        return None;
    }
    retune(api, r, want_mult);
    let want = (if input.depth_inverted { INIT_INVERTED_DEPTH } else { 0 })
        | (if input.vectors_jittered { INIT_JITTERED_MV } else { 0 })
        | (if input.vectors_at_output { INIT_HIGH_RES_MV } else { 0 });
    if want != r.flags {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::warn!(made = r.flags, frame = want, "XeSS frame generation: the frame's motion vectors or depth are of another kind; presented as they are (said once)");
        }
        set_enabled(api, r, false);
        return None;
    }
    let tag = |kind: u32, res: &ID3D12Resource, size: [u32; 2], state: D3D12_RESOURCE_STATES| ResourceData {
        kind,
        validity: RV_ONLY_NOW,
        base: [0, 0],
        size,
        resource: res.as_raw(),
        incoming_state: state.0,
    };
    let rest = crate::dlssfg::XEFG_INPUT_STATE;
    let (view, projection) = input.camera.map_or((IDENTITY, IDENTITY), |(v, p)| (flat(v), flat(p)));
    let want_ui = !crate::hudless::disabled() && has_pre_ui;
    let ui_changed = update_ui_composition(&mut r.ui_composition, want_ui, |on| {
        let state = if on { UI_COMPOSITION_ENABLED } else { UI_COMPOSITION_DISABLED };
        // SAFETY: live FG context owned under the presenter lock.
        unsafe { (api.set_ui_composition)(r.fg, state) == SUCCESS }
    });
    if ui_changed == Some(true) {
        r.ui_reset = true;
        tracing::info!(
            ui_composition = r.ui_composition,
            has_pre_ui,
            "XeSS frame generation: UI composition state changed"
        );
    }
    let now = std::time::Instant::now();
    let delta = r.last_tag.replace(now).map_or(16.667, |then| now.duration_since(then).as_secs_f32() * 1000.0);
    let reset = input.reset || !r.enabled || r.retune_reset || r.ui_reset;
    let constants = FrameConstants {
        view,
        projection,
        jitter: input.jitter,
        motion_scale: input.vectors_scale,
        reset_history: u32::from(reset),
        // Prefer xepacing's measured render time once it has seen whole frames
        // so wall-clock delta never fights the provider scheduler above 2x.
        frame_render_time: choose_frame_render_time(crate::xepacing::render_time_ms(), r.enhanced, reset, delta),
    };
    crate::xepacing::note_fed_frame_time(f64::from(constants.frame_render_time));
    let raw = list.as_raw();
    // SAFETY: a live context and an open list; the resources live until the list has run (the frame's copies are
    // kept by the next frame's dispatch only after this present).
    let code = unsafe {
        let mut code = (api.tag_resource)(r.fg, raw, id, &tag(RES_DEPTH, &input.depth, input.vectors_size, rest));
        if code == SUCCESS {
            code = (api.tag_resource)(r.fg, raw, id, &tag(RES_MOTION_VECTOR, &input.vectors, input.vectors_size, rest));
        }
        if code == SUCCESS {
            code = (api.tag_resource)(r.fg, raw, id, &tag(RES_HUDLESS_COLOR, hudless, size, hudless_state));
        }
        if code == SUCCESS {
            code = (api.tag_constants)(r.fg, id, &constants);
        }
        code
    };
    if code != SUCCESS {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::warn!(code, "XeSS frame generation: a frame could not be tagged; presented as it is (said once)");
        }
        set_enabled(api, r, false);
        // Some may have been tagged (recorded into the list) before the failure.
        return Some([input.depth, input.vectors]);
    }
    r.tagged = true;
    r.retune_reset = false;
    r.ui_reset = false;
    set_enabled(api, r, true);
    Some([input.depth, input.vectors])
}

fn select_ui_mode(hudless_disabled: bool) -> u32 {
    if hudless_disabled {
        UI_MODE_NONE
    } else {
        // AUTO lets XeSS-FG dynamically match frames with vs without a clean
        // pre-UI HUD-less tag (adapted from larpcity PR #2422).
        UI_MODE_AUTO
    }
}

/// On a rejected toggle, keep the last known SDK state and retry next frame.
fn update_ui_composition(
    current: &mut bool,
    wanted: bool,
    set: impl FnOnce(bool) -> bool,
) -> Option<bool> {
    if *current == wanted {
        return Some(false);
    }
    if !set(wanted) {
        return None;
    }
    *current = wanted;
    Some(true)
}

/// Prefer `xepacing`'s measured burst render time whenever active (`> 0.0`);
/// otherwise keep `BOGDY_XEFG_ENHANCED` wall-clock pacing as fallback (0.0 lets
/// Intel's library measure it).
fn choose_frame_render_time(paced_ms: f64, enhanced: bool, reset: bool, delta_ms: f32) -> f32 {
    if paced_ms > 0.0 {
        paced_ms as f32
    } else if !enhanced {
        0.0
    } else if reset {
        16.667
    } else {
        delta_ms.clamp(1.0, 200.0)
    }
}

/// The multiplier XeSS generates at by the settings menu's multiplier `live`
/// (0: off), `started` being the multiplier Intel's swap chain was made with
/// and `start` the menu's multiplier then. Until the menu's value first changes
/// it is not followed: a run given `BOGDY_XESS_FG` with the menu off still
/// generates; from then on (`follows`), Off pauses it (0) and any other
/// multiplier is handed to Intel's swap chain.
fn live_multiplier(started: u32, start: u32, live: u32, follows: &mut bool) -> u32 {
    *follows |= live != start;
    if !*follows {
        started
    } else if live < 2 {
        0
    } else {
        live.min(4)
    }
}

/// Hands the multiplier `want` (2 to 4) to Intel's swap chain when it is not
/// the one it runs at, within the most it takes; generation pauses for the
/// change and the next tagged frame starts the history over.
fn retune(api: &Api, r: &mut Running, want: u32) {
    let interpolated = want.saturating_sub(1).clamp(1, r.max_interpolated.max(1));
    let multiplier = interpolated + 1;
    if want > multiplier {
        CAPPED_REQ.store(want, Relaxed);
        CAPPED_TO.store(multiplier, Relaxed);
    } else {
        CAPPED_REQ.store(0, Relaxed);
        CAPPED_TO.store(0, Relaxed);
    }
    if multiplier == r.multiplier {
        return;
    }
    set_enabled(api, r, false);
    // SAFETY: a live context. Intel's library may switch its model here: only
    // call when the requested multiplier actually changes.
    let code = unsafe { (api.set_interpolated)(r.fg, interpolated) };
    if code == SUCCESS {
        tracing::info!(asked = want, multiplier, from = r.multiplier, "XeSS frame generation: multiplier changed in game");
        r.multiplier = multiplier;
        r.retune_reset = true;
    } else {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::warn!(code, asked = want, kept = r.multiplier, "XeSS frame generation: the multiplier could not be changed; the running one is kept (said once)");
        }
        // Not asked again each frame: what it runs at stands until the menu changes.
        r.multiplier = multiplier;
    }
}

fn claim_sleep(slept: &mut Option<u32>, id: u32) -> bool {
    slept.replace(id) != Some(id)
}

/// XeLL's wait before the frame of `r.id`, once per id: the first XeLL call with a new id while latency reduction is on.
fn sleep(api: &Api, r: &mut Running) {
    if claim_sleep(&mut r.slept, r.id) {
        let started = std::time::Instant::now();
        // SAFETY: a live XeLL context.
        let code = unsafe { (api.xell_sleep)(r.xell, r.id) };
        if code != SUCCESS {
            tracing::warn!(code, id = r.id, "XeLL sleep failed");
        }
        let ms = started.elapsed().as_secs_f32() * 1000.0;
        r.meter.sleep_ms += f64::from(ms);
        r.meter.sleep_longest_ms = r.meter.sleep_longest_ms.max(ms);
    }
}

fn set_enabled(api: &Api, r: &mut Running, on: bool) {
    if r.enabled != on {
        // SAFETY: a live context.
        unsafe { (api.set_enabled)(r.fg, u32::from(on)) };
        r.enabled = on;
        if !on {
            r.meter.pauses += 1;
            SHOWN_EACH.store(0, Relaxed);
            crate::dlssfg::OBSERVED.clear();
        }
    }
}

/// Right before the present call: the frame's id handed to the swap chain.
pub(crate) fn before_present() {
    let running = held();
    // Not running: nothing to load (the loader's "not loaded" line is for a run that asked).
    let Some(r) = running.as_ref() else { return };
    let Some(api) = api() else { return };
    // SAFETY: live contexts.
    unsafe {
        (api.xell_marker)(r.xell, r.id, XELL_RENDERSUBMIT_END);
        (api.set_present_id)(r.fg, r.id);
        (api.xell_marker)(r.xell, r.id, XELL_PRESENT_START);
    }
}

// F9 and the advisor need the latest multiplier, not the last successful
// one. A plain present can leave the proxy enabled for the following frame.
// Return true only for the first generated present, for the one-time log.
fn record_present(shown: &AtomicU32, generated: &AtomicU64, enabled: bool, code: i32, status: &PresentStatus) -> bool {
    let each = if enabled && code == SUCCESS && status.frame_gen_result >= 0 && status.frames_presented > 1 {
        status.frames_presented
    } else {
        0
    };
    shown.store(each, Relaxed);
    each > 1 && generated.fetch_add(u64::from(each - 1), Relaxed) == 0
}

/// Right after the present call: what the present showed.
pub(crate) fn after_present() {
    let mut running = held();
    let Some(r) = running.as_mut() else { return };
    let Some(api) = api() else { return };
    let mut status = PresentStatus::default();
    // SAFETY: live contexts and room for the answer.
    let status_code = unsafe {
        (api.xell_marker)(r.xell, r.id, XELL_PRESENT_END);
        (api.last_status)(r.fg, &mut status)
    };
    r.id = r.id.wrapping_add(1);
    let first_generated = record_present(&SHOWN_EACH, &GENERATED, r.enabled, status_code, &status);
    if status_code != SUCCESS {
        crate::dlssfg::OBSERVED.clear();
        sleep(api, r);
        return;
    }
    r.meter.presented(status.frames_presented);
    // The next frame starts here on the presenting thread: XeLL's wait for it.
    sleep(api, r);
    if r.enabled && status.frame_gen_result < 0 {
        // Said for the first few: generation is enabled again at the next tagged frame, so a lasting failure would
        // otherwise say it every other frame.
        static SAID: AtomicU32 = AtomicU32::new(0);
        if SAID.fetch_add(1, Relaxed) < 20 {
            tracing::warn!(result = status.frame_gen_result, "XeSS frame generation: generating failed; paused for this frame");
        }
        set_enabled(api, r, false);
        return;
    }
    // One picture (a failed or plain present) clears it.
    crate::dlssfg::OBSERVED.shown(crate::dlssfg::Backend::Xess, if r.enabled { status.frames_presented } else { 0 });
    if first_generated {
        tracing::info!(shown = status.frames_presented, "XeSS frame generation: generating");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_multiplier_clears_on_plain_disabled_and_failed_presents_then_recovers() {
        for (enabled, code, result, frames) in [
            (true, SUCCESS, 0, 1),
            (true, SUCCESS, 0, 0),
            (true, -1, 0, 2),
            (true, SUCCESS, -1, 2),
            (false, SUCCESS, 0, 2),
        ] {
            let shown = AtomicU32::new(0);
            let generated = AtomicU64::new(0);
            let first = PresentStatus { frames_presented: 2, ..Default::default() };
            assert!(record_present(&shown, &generated, true, SUCCESS, &first));
            assert_eq!(shown.load(Relaxed), 2);
            assert_eq!(generated.load(Relaxed), 1);
            let next = PresentStatus { frames_presented: frames, frame_gen_result: result, ..Default::default() };
            assert!(!record_present(&shown, &generated, enabled, code, &next));
            assert_eq!(shown.load(Relaxed), 0);
            assert_eq!(generated.load(Relaxed), 1);
            let resumed = PresentStatus { frames_presented: 4, ..Default::default() };
            assert!(!record_present(&shown, &generated, true, SUCCESS, &resumed));
            assert_eq!(shown.load(Relaxed), 4);
            assert_eq!(generated.load(Relaxed), 4);
        }
    }

    #[test]
    fn startup_is_terminal_and_sleep_is_once_per_id_even_on_failure() {
        for state in [Startup::Pending, Startup::Active, Startup::PlainFallback] {
            assert_eq!(phase(false, state as u8), Startup::Disabled);
            assert_eq!(phase(true, state as u8), state);
        }
        let mut slept = None;
        for id in [0, 1, u32::MAX, 0] {
            assert!(claim_sleep(&mut slept, id));
            assert!(!claim_sleep(&mut slept, id));
        }
    }

    #[test]
    fn failed_swap_chain_releases_headroom_even_with_a_saved_request() {
        let state = AtomicU8::new(Startup::Pending as u8);
        let most = AtomicU32::new(4);
        let shown = AtomicU32::new(3);
        let mut owner = None;
        assert_eq!(reserved_frames(Startup::Pending, 4, 4), 0);
        let chain = activate::<(), ()>(4, &state, &most, &shown, &mut owner, || Err("refused".into()));
        assert!(chain.is_none() && owner.is_none());
        let phase = phase(true, state.load(Acquire));
        assert_eq!(phase, Startup::PlainFallback);
        assert_eq!(reserved_frames(phase, 4, most.load(Relaxed)), 0);
        assert_eq!(reserved_frames(phase, 4, 4), 0);
        assert_eq!(reserved_frames(Startup::Disabled, 4, 4), 0);
        assert_eq!(reserved_frames(Startup::Active, 4, 2), 1);
        assert_eq!(reserved_frames(Startup::Active, 3, 4), 2);
    }

    #[test]
    fn the_sdk_maximum_is_kept_whatever_was_asked_for_at_startup() {
        // Started at 2x on NVIDIA or AMD: nothing was held back, yet F10 has
        // to know the maximum before 3x or 4x is picked.
        for (asked, offered, held) in [(2, 2, None), (3, 2, Some((3, 2))), (4, 2, Some((4, 2))), (2, 4, None), (4, 4, None)] {
            let (state, most, shown) = (AtomicU8::new(Startup::Pending as u8), AtomicU32::new(0), AtomicU32::new(0));
            assert_eq!(activate(asked, &state, &most, &shown, &mut None, || Ok(((), (), offered))), Some(()));
            assert_eq!(most.load(Relaxed), offered);
            assert_eq!(held_to(asked, most.load(Relaxed)), held);
        }
        assert_eq!(held_to(4, 0), None);
    }

    #[test]
    fn partial_owners_drop_in_reverse_order_unless_transferred() {
        static ORDER: Mutex<Vec<usize>> = Mutex::new(Vec::new());
        unsafe extern "C" fn destroy(handle: Handle) -> i32 {
            held_order().push(handle as usize);
            SUCCESS
        }
        fn held_order() -> std::sync::MutexGuard<'static, Vec<usize>> {
            ORDER.lock().unwrap()
        }
        let stages = ["load", "latency", "mode", "create", "binding", "init", "fetch", "null",
            "properties", "unsupported", "interpolation", "cast", "success"];
        for (failure, &stage) in stages.iter().enumerate() {
            let state = AtomicU8::new(Startup::Pending as u8);
            let cap = AtomicU32::new(0);
            let shown = AtomicU32::new(0);
            let mut slot = None;
            let unreachable: fn() -> Result<(u32, (), u32), String> = || panic!();
            assert_eq!(activate(0, &state, &cap, &shown, &mut slot, unreachable), None);
            assert_eq!(state.load(Acquire), Startup::Pending as u8);
            let attempt = || {
                let step = |name| checked(name, if name == stage { -1 } else { SUCCESS });
                step("load")?;
                step("latency")?;
                let latency = Owned(1usize as Handle, destroy);
                step("mode")?;
                step("create")?;
                let generation = Owned(2usize as Handle, destroy);
                for name in &stages[4..12] {
                    step(name)?;
                    assert_eq!(cap.load(Relaxed), 0);
                }
                generation.transfer();
                latency.transfer();
                Ok((42, (), 2))
            };
            let result = activate(4, &state, &cap, &shown, &mut slot, attempt);
            let ok = stage == "success";
            assert_eq!(result, ok.then_some(42));
            assert_eq!(slot.is_some(), ok);
            assert_eq!(cap.load(Relaxed), if ok { 2 } else { 0 });
            assert_eq!(phase(true, state.load(Acquire)), if ok { Startup::Active } else { Startup::PlainFallback });
            assert_eq!(activate(4, &state, &cap, &shown, &mut slot, unreachable), None);
            let expected: &[usize] = match failure { 2..=3 => &[1], 4..=11 => &[2, 1], _ => &[] };
            assert_eq!(*held_order(), expected);
            held_order().clear();
        }
    }

    #[test]
    fn live_multiplier_waits_for_first_menu_change_then_follows() {
        let mut follows = false;
        // Forced via BOGDY_XESS_FG=3 while menu starts at off (0): keeps 3 until changed.
        assert_eq!(live_multiplier(3, 0, 0, &mut follows), 3);
        assert!(!follows);
        // Menu changes to 4x: follows live from now on.
        assert_eq!(live_multiplier(3, 0, 4, &mut follows), 4);
        assert!(follows);
        // Menu turns off (0) or 1: pauses generation.
        assert_eq!(live_multiplier(3, 0, 0, &mut follows), 0);
        // Menu clamps values above 4x.
        assert_eq!(live_multiplier(3, 0, 6, &mut follows), 4);
    }

    #[test]
    fn xepacing_render_time_takes_precedence_over_enhanced_delta() {
        assert_eq!(choose_frame_render_time(28.5, true, false, 99.0), 28.5);
        assert_eq!(choose_frame_render_time(28.5, true, true, 99.0), 28.5);
        assert_eq!(choose_frame_render_time(28.5, false, false, 99.0), 28.5);
        assert_eq!(choose_frame_render_time(0.0, false, false, 30.0), 0.0);
        assert_eq!(choose_frame_render_time(0.0, true, true, 30.0), 16.667);
        assert_eq!(choose_frame_render_time(0.0, true, false, 300.0), 200.0);
    }

    #[test]
    fn ui_mode_excludes_hud_by_default() {
        assert_eq!(select_ui_mode(false), UI_MODE_AUTO);
        assert_eq!(select_ui_mode(true), UI_MODE_NONE);
    }

    #[test]
    fn ui_composition_follows_pre_ui_availability_and_retries_on_failure() {
        let mut enabled = false;
        assert_eq!(update_ui_composition(&mut enabled, false, |_| unreachable!()), Some(false));
        assert_eq!(update_ui_composition(&mut enabled, true, |on| on), Some(true));
        assert!(enabled);
        assert_eq!(update_ui_composition(&mut enabled, false, |_| false), None);
        assert!(enabled);
        assert_eq!(update_ui_composition(&mut enabled, false, |on| !on), Some(true));
        assert!(!enabled);
    }
}
