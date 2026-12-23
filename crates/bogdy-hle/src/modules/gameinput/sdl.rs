//! Host pads through SDL3's gamepad API: XInput's pads, and those XInput
//! does not see, the DualShock 4 and the DualSense over USB and Bluetooth.
//! `SDL3.dll` is loaded at run time from the folder `BOGDY_SDL_PATH` names,
//! else from beside the executable; without it, or when SDL's gamepads do
//! not start, the pads come from XInput (`super::host`). The keyboard is
//! read as with XInput (`host::keys`).
//!
//! One thread owns SDL. It starts it, then every [`TICK`] ([`IDLE_TICK`] while
//! no pad is open) updates the pads,
//! opens those that came and closes those that went, writes each slot's
//! state into a snapshot, and applies the motor speeds the title asked for.
//! [`Sdl::pad`] reads the snapshot and never calls SDL. Pads take the lowest
//! free slot in the order SDL lists them (the order they connected); a slot
//! is free again when its pad goes. A pad beyond the slots gets one when
//! one is free.
//!
//! SDL has no packet number: the thread counts the changes of each pad's
//! state it sees, and that count stands in for XInput's in the counters and
//! the edge lines ([`super::Packets`]): it rises by more than one between
//! two polls when the pad changed more than once between them.
//!
//! SDL's video subsystem is not started, so SDL makes no window to show;
//! its joystick code makes message-only windows, which no enumeration of
//! windows lists.

use std::ffi::{CStr, c_char, c_int, c_void};
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::mpsc::{RecvTimeoutError, SyncSender};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, TranslateMessage,
};

use super::{
    A, B, DOWN, KeyState, LEFT, LEFT_SHOULDER, LEFT_STICK, MENU, Motors, PADS, Packets, PadState,
    RIGHT, RIGHT_SHOULDER, RIGHT_STICK, Rumbler, Source, UP, VIEW, X, Y, host, lock,
};
use super::playstation::{self, Triggers};

/// The thread's period. XInput is read at each poll (`super::POLL`, 8 ms);
/// a snapshot is at most this much older than SDL's state when a poll
/// reads it.
const TICK: Duration = Duration::from_millis(1);
/// The period while no pad is open: only a pad coming is looked for then.
const IDLE_TICK: Duration = Duration::from_millis(16);
/// How long the hub's start waits for SDL to start before it gives up on it.
const START_WAIT: Duration = Duration::from_secs(10);
/// SDL runs a rumble for a duration; the title, as XInput, sets a speed
/// that holds until the next. A speed is sent for this long and sent again
/// after [`RUMBLE_RESEND`] (SDL then only moves its end), so it holds until
/// the title changes it, and ends by itself should this thread stop.
const RUMBLE_HOLD_MS: u32 = 2000;
const RUMBLE_RESEND: Duration = Duration::from_secs(1);
/// A trigger at least this far down (of 32767) counts as down in the edge
/// lines: half way, as XInput's 128 of 255.
const TRIGGER_DOWN: i16 = 16384;

const SDL_INIT_GAMEPAD: u32 = 0x2000;
/// `SDL_GamepadType`: the PS4's pad, the PS5's (DualSense and DualSense Edge).
const SDL_GAMEPAD_TYPE_PS4: c_int = 5;
const SDL_GAMEPAD_TYPE_PS5: c_int = 6;
/// How long the exit's [`release`] waits for the thread to send it.
const RELEASE_WAIT: Duration = Duration::from_millis(250);
/// Set while SDL's thread runs, so the exit waits for its release only then.
static RUNNING: AtomicBool = AtomicBool::new(false);
/// Set by the thread once every DualSense it has open was sent its release.
static RELEASED: Mutex<bool> = Mutex::new(false);
static RELEASED_NOW: Condvar = Condvar::new();

/// At exit, after `playstation::stop_rumble` (which marks it): waits up to
/// [`RELEASE_WAIT`] for SDL's thread to release the triggers of the
/// DualSenses it has open. `false` when SDL is not running or did not
/// answer in time. Safe to call more than once.
pub(super) fn release() -> bool {
    if !RUNNING.load(Ordering::Acquire) {
        return false;
    }
    let done = RELEASED.lock().unwrap_or_else(PoisonError::into_inner);
    let (done, _) = RELEASED_NOW
        .wait_timeout_while(done, RELEASE_WAIT, |done| !*done)
        .unwrap_or_else(PoisonError::into_inner);
    *done
}

/// Whether SDL's pad type `kind` and `connection` state make a wired
/// DualSense (`SDL_GAMEPAD_TYPE_PS5`, `SDL_JOYSTICK_CONNECTION_WIRED`): one
/// whose actuators the haptics player may drive, and so play its rumble.
fn wired_dualsense(kind: c_int, connection: c_int) -> bool {
    const WIRED: c_int = 1;
    kind == SDL_GAMEPAD_TYPE_PS5 && connection == WIRED
}

/// `SDL_GamepadButton` by position (south: Xbox A, PlayStation cross), and
/// our bit for it. Touchpad click (20) maps to `VIEW` alongside Back (4),
/// matching native PlayStation HID (`super::playstation`). Not given to the
/// title: guide, paddles, misc.
const BUTTONS: [(c_int, u32); 15] = [
    (0, A), // south
    (1, B), // east
    (2, X), // west
    (3, Y), // north
    (4, VIEW),
    (6, MENU), // start
    (7, LEFT_STICK),
    (8, RIGHT_STICK),
    (9, LEFT_SHOULDER),
    (10, RIGHT_SHOULDER),
    (11, UP),
    (12, DOWN),
    (13, LEFT),
    (14, RIGHT),
    (20, VIEW), // touchpad click
];
/// `SDL_GamepadAxis`: left x and y, right x and y, left and right trigger.
const AXES: usize = 6;

/// SDL's hints for a process that is not SDL's app, set before it starts
/// (`SDL_hints.h`).
const HINTS: [(&CStr, &CStr); 3] = [
    // SDL would set the system timer to 1 ms for the process: the title's
    // timing would then differ with SDL3.dll there or not.
    (c"SDL_TIMER_RESOLUTION", c"0"),
    // SDL would turn SIGINT and SIGTERM into a quit event nobody here reads
    // (documented for POSIX; set wherever).
    (c"SDL_NO_SIGNAL_HANDLERS", c"1"),
    // The pads are read whatever window has focus, as XInput reads them;
    // focus is the layer's to judge (the keyboard's).
    (c"SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS", c"1"),
];

/// Hints that keep SDL away from Sony's pads (its HIDAPI drivers and its
/// gamepad list), so the layer's own HID reader (`playstation.rs`) owns them:
/// only that reader sends the title's adaptive-trigger effects, light bar and
/// PS5 rumble. If SDL still lists a PlayStation pad, Auto and Both defer to
/// SDL while Native prefers a reporting HID pad.
const PS_TO_HID_HINTS: [(&CStr, &CStr); 3] = [
    (c"SDL_JOYSTICK_HIDAPI_PS4", c"0"),
    (c"SDL_JOYSTICK_HIDAPI_PS5", c"0"),
    (
        c"SDL_GAMECONTROLLER_IGNORE_DEVICES",
        c"0x054C/0x05C4,0x054C/0x09CC,0x054C/0x0BA0,0x054C/0x0CE6,0x054C/0x0DF2",
    ),
];

/// An explicit Native preference takes precedence over an inherited
/// BOGDY_DS_SDL=1. Otherwise keep SDL and disabled-reader overrides.
fn prefer_hid(mode: super::playstation::Mode, sdl_requested: bool) -> bool {
    use super::playstation::Mode;
    match mode {
        Mode::Native => true,
        Mode::Off => false,
        Mode::Auto | Mode::Both => !sdl_requested,
    }
}

fn ps_pads_to_hid() -> bool {
    prefer_hid(
        super::playstation::mode(),
        std::env::var("BOGDY_DS_SDL").is_ok_and(|v| v.trim() == "1"),
    )
}

type Gamepad = *mut c_void;
type Export = unsafe extern "system" fn() -> isize;

/// The SDL functions used, with their signatures from SDL 3.4's headers.
macro_rules! api {
    ($($field:ident: $name:literal => $ty:ty,)*) => {
        struct Api {
            $($field: $ty,)*
        }

        impl Api {
            fn bind(find: impl Fn(&CStr) -> Result<Export, String>) -> Result<Api, String> {
                Ok(Api {
                    $($field: {
                        let f = find($name)?;
                        // SAFETY: SDL's export of that name, of that signature.
                        unsafe { std::mem::transmute::<Export, $ty>(f) }
                    },)*
                })
            }
        }
    };
}

api! {
    get_version: c"SDL_GetVersion" => unsafe extern "C" fn() -> c_int,
    set_main_ready: c"SDL_SetMainReady" => unsafe extern "C" fn(),
    set_hint: c"SDL_SetHint" => unsafe extern "C" fn(*const c_char, *const c_char) -> bool,
    init: c"SDL_Init" => unsafe extern "C" fn(u32) -> bool,
    quit: c"SDL_Quit" => unsafe extern "C" fn(),
    get_error: c"SDL_GetError" => unsafe extern "C" fn() -> *const c_char,
    free: c"SDL_free" => unsafe extern "C" fn(*mut c_void),
    set_joystick_events_enabled: c"SDL_SetJoystickEventsEnabled" => unsafe extern "C" fn(bool),
    set_gamepad_events_enabled: c"SDL_SetGamepadEventsEnabled" => unsafe extern "C" fn(bool),
    update_gamepads: c"SDL_UpdateGamepads" => unsafe extern "C" fn(),
    get_gamepads: c"SDL_GetGamepads" => unsafe extern "C" fn(*mut c_int) -> *mut u32,
    open_gamepad: c"SDL_OpenGamepad" => unsafe extern "C" fn(u32) -> Gamepad,
    close_gamepad: c"SDL_CloseGamepad" => unsafe extern "C" fn(Gamepad),
    gamepad_connected: c"SDL_GamepadConnected" => unsafe extern "C" fn(Gamepad) -> bool,
    get_gamepad_name: c"SDL_GetGamepadName" => unsafe extern "C" fn(Gamepad) -> *const c_char,
    get_gamepad_button: c"SDL_GetGamepadButton" => unsafe extern "C" fn(Gamepad, c_int) -> bool,
    get_gamepad_axis: c"SDL_GetGamepadAxis" => unsafe extern "C" fn(Gamepad, c_int) -> i16,
    rumble_gamepad: c"SDL_RumbleGamepad" => unsafe extern "C" fn(Gamepad, u16, u16, u32) -> bool,
    get_gamepad_type: c"SDL_GetGamepadType" => unsafe extern "C" fn(Gamepad) -> c_int,
    send_gamepad_effect: c"SDL_SendGamepadEffect" => unsafe extern "C" fn(Gamepad, *const c_void, c_int) -> bool,
    get_num_gamepad_touchpad_fingers: c"SDL_GetNumGamepadTouchpadFingers" => unsafe extern "C" fn(Gamepad, c_int) -> c_int,
    get_gamepad_touchpad_finger: c"SDL_GetGamepadTouchpadFinger" => unsafe extern "C" fn(Gamepad, c_int, c_int, *mut bool, *mut f32, *mut f32, *mut f32) -> bool,
    get_gamepad_connection_state: c"SDL_GetGamepadConnectionState" => unsafe extern "C" fn(Gamepad) -> c_int,
}

impl Api {
    /// Candidate folders for `SDL3.dll`: `BOGDY_SDL_PATH` when set, otherwise
    /// the executable's folder followed by its parent folder (so launching
    /// `XeSS-Multi\Theseus-Engine.exe` still finds a root `SDL3.dll`).
    fn candidate_paths(explicit: Option<PathBuf>, exe_dir: &std::path::Path) -> Vec<PathBuf> {
        if let Some(folder) = explicit {
            return vec![folder.join("SDL3.dll")];
        }
        let mut paths = vec![exe_dir.join("SDL3.dll")];
        if let Some(parent) = exe_dir.parent() {
            paths.push(parent.join("SDL3.dll"));
        }
        paths
    }

    /// `SDL3.dll` from `BOGDY_SDL_PATH`'s folder, the executable's folder, or
    /// its parent folder, and its path.
    fn load() -> Result<(Api, PathBuf), String> {
        let explicit = std::env::var_os("BOGDY_SDL_PATH")
            .filter(|p| !p.is_empty())
            .map(PathBuf::from);
        let exe_dir = if explicit.is_some() {
            PathBuf::new()
        } else {
            std::env::current_exe()
                .map_err(|e| format!("no SDL3.dll: the executable's folder is not known ({e})"))?
                .parent()
                .map(PathBuf::from)
                .unwrap_or_default()
        };
        let candidates = Self::candidate_paths(explicit, &exe_dir);
        let mut errors = Vec::new();
        for path in candidates {
            let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
            // SAFETY: a terminated path.
            let module = unsafe { LoadLibraryW(wide.as_ptr()) };
            if module.is_null() {
                errors.push(format!(
                    "{} ({})",
                    path.display(),
                    std::io::Error::last_os_error()
                ));
                continue;
            }
            let api = Api::bind(|name| {
                // SAFETY: a loaded module and a terminated name.
                unsafe { GetProcAddress(module, name.as_ptr().cast()) }
                    .ok_or_else(|| format!("{} has no {}", path.display(), name.to_string_lossy()))
            })?;
            return Ok((api, path));
        }
        Err(format!(
            "SDL3.dll not loaded from {}; BOGDY_SDL_PATH names its folder",
            errors.join(" or ")
        ))
    }

    /// SDL's message for the last error on this thread.
    fn error(&self) -> String {
        // SAFETY: SDL's own string, valid until its next call on this thread.
        unsafe { text((self.get_error)()) }
    }

    /// The pads SDL lists now, in the order they connected; `None` when SDL
    /// fails to say.
    fn gamepads(&self) -> Option<Vec<u32>> {
        let mut count = 0;
        // SAFETY: room for the count.
        let list = unsafe { (self.get_gamepads)(&mut count) };
        if list.is_null() {
            return None;
        }
        // SAFETY: SDL's array of `count` ids, freed with SDL_free.
        let ids = unsafe { std::slice::from_raw_parts(list, count.max(0) as usize) }.to_vec();
        // SAFETY: as above.
        unsafe { (self.free)(list.cast()) };
        Some(ids)
    }
}

/// A C string of SDL's, or "" for none.
///
/// # Safety
/// `s` is null or a terminated string.
unsafe fn text(s: *const c_char) -> String {
    if s.is_null() {
        String::new()
    } else {
        // SAFETY: the caller's.
        unsafe { CStr::from_ptr(s) }.to_string_lossy().into_owned()
    }
}

fn is_playstation_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("dualsense")
        || lower.contains("dualshock")
        || lower.contains("playstation")
        || lower.contains("ps5")
        || lower.contains("ps4")
        || lower.contains("sony")
}

/// A slot's pad as the poll reads it.
#[derive(Clone, Copy)]
struct Snapshot {
    id: u32,
    state: PadState,
    /// What is down, in [`Packets`]' layout.
    down: u32,
    /// The changes of the slot's state the thread has seen.
    changes: u32,
    /// Whether this pad is a PlayStation controller (DualSense / DualShock 4).
    is_playstation: bool,
}

/// Between the thread and the source.
struct Shared {
    pads: Mutex<[Option<Snapshot>; PADS]>,
    /// The motor speeds the title asked for last per slot (low, high) that
    /// the thread has not sent yet.
    rumble: Mutex<[Option<Motors>; PADS]>,
}

/// The source: SDL's pads, the keyboard as with XInput.
pub(super) struct Sdl {
    shared: Arc<Shared>,
    packets: Packets,
}

impl Source for Sdl {
    fn pad(&mut self, slot: usize) -> Option<(PadState, u32)> {
        let Some(pad) = lock(&self.shared.pads)[slot] else {
            self.packets.gone(slot);
            return None;
        };
        self.packets.read(slot, pad.changes, pad.down);
        Some((pad.state, pad.id))
    }

    fn pad_is_playstation(&self, slot: usize) -> bool {
        lock(&self.shared.pads)[slot].is_some_and(|p| p.is_playstation)
    }

    fn keys(&mut self) -> Vec<KeyState> {
        host::keys()
    }

    /// Leaves the speeds for the thread, which owns SDL.
    fn rumbler(&self) -> Rumbler {
        let shared = self.shared.clone();
        Box::new(move |slot, request| lock(&shared.rumble)[slot] = Some(request))
    }
}

/// Starts SDL on a thread of its own and, once its gamepads run and the pads
/// there are open, the source over them; why not, when it does not start.
pub(super) fn start() -> Result<Box<dyn Source>, String> {
    let shared = Arc::new(Shared {
        pads: Mutex::new([None; PADS]),
        rumble: Mutex::new([None; PADS]),
    });
    // Unbuffered: a thread that starts after the wait gave up finds no one
    // to tell, and stops SDL.
    let (ready, started) = std::sync::mpsc::sync_channel(0);
    let theirs = shared.clone();
    std::thread::spawn(move || {
        bogdy_tracy::thread_name("gameinput: sdl");
        run(ready, &theirs);
    });
    match started.recv_timeout(START_WAIT) {
        Ok(Ok(what)) => {
            tracing::info!("host pads: from {what}");
            Ok(Box::new(Sdl {
                shared,
                packets: Packets::default(),
            }))
        }
        Ok(Err(why)) => Err(why),
        Err(RecvTimeoutError::Timeout) => Err(format!(
            "SDL's gamepads did not start within {} s",
            START_WAIT.as_secs()
        )),
        Err(RecvTimeoutError::Disconnected) => Err("SDL's thread ended before SDL started".into()),
    }
}

/// SDL loaded, its hints set and its gamepads started.
fn sdl() -> Result<(Api, String), String> {
    let (api, path) = Api::load()?;
    // SAFETY: SDL's functions, called on the one thread that calls SDL, with
    // terminated strings.
    unsafe {
        // SDL_Init refuses a process whose entry point is not SDL's without it.
        (api.set_main_ready)();
        for (name, value) in HINTS {
            (api.set_hint)(name.as_ptr(), value.as_ptr());
        }
        if ps_pads_to_hid() {
            for (name, value) in PS_TO_HID_HINTS {
                (api.set_hint)(name.as_ptr(), value.as_ptr());
            }
            tracing::info!(
                "host pads: asked SDL to leave PlayStation pads to the HID reader (adaptive triggers, light bar, rumble). BOGDY_DS_SDL=1 selects SDL in Auto or Both mode only"
            );
        }
        if !(api.init)(SDL_INIT_GAMEPAD) {
            let why = api.error();
            (api.quit)();
            return Err(format!("SDL's gamepads did not start: {why}"));
        }
        // Nothing reads SDL's events here: the state is read from the pads.
        (api.set_joystick_events_enabled)(false);
        (api.set_gamepad_events_enabled)(false);
    }
    // SAFETY: as above.
    let version = unsafe { (api.get_version)() };
    let what = format!(
        "SDL {}.{}.{} ({})",
        version / 1_000_000,
        version / 1000 % 1000,
        version % 1000,
        path.display()
    );
    Ok((api, what))
}

/// A pad SDL opened, in a slot.
struct Pad {
    id: u32,
    gamepad: Gamepad,
    name: String,
    raw: Raw,
    /// A wired DualSense: the haptics player may play its rumble.
    wired_dualsense: bool,
    /// The speeds being held, and when they were last sent.
    rumble: Option<((u16, u16), Instant)>,
    /// `SDL_GetGamepadType`'s answer, read when it opened.
    kind: c_int,
    /// The trigger effects and light bar it was sent last. A pad keeps the
    /// last trigger effect it was sent, so it starts as if both triggers had
    /// one: the first effect releases them.
    sent_triggers: Triggers,
    sent_lightbar: Option<[u8; 3]>,
    /// Sent its release as the process exits.
    released: bool,
    /// This pad's touchpad gestures and swipe pulse.
    touch: PadTouch,
}

impl Pad {
    fn dualsense(&self) -> bool {
        self.kind == SDL_GAMEPAD_TYPE_PS5
    }

    fn playstation(&self) -> bool {
        self.kind == SDL_GAMEPAD_TYPE_PS4 || self.dualsense()
    }
}

/// The touchpad tracker plus an expiring swipe pulse, feeding map pan
/// and pinch zoom to the same `menumouse` queues as the HID path.
#[derive(Default)]
struct PadTouch {
    tracker: super::touchpad::TouchpadTracker,
    pulse: Option<(u32, Instant)>,
}

impl PadTouch {
    fn apply(
        &mut self,
        mode: super::touchpad::TouchpadMode,
        packets: &super::touchpad::TouchPackets,
        click_held: bool,
        create_held: bool,
        buttons: u32,
        now: Instant,
    ) -> u32 {
        let out = self.tracker.update(
            mode,
            packets,
            click_held,
            crate::mouselook::map_active(),
            false,
            now,
        );
        if out.map_pan != [0.0, 0.0] {
            super::menumouse::on_touchpad_drag(out.map_pan[0], out.map_pan[1]);
        }
        if out.map_zoom != 0 {
            super::menumouse::on_touchpad_zoom(out.map_zoom);
        }
        if out.clear_pulse {
            self.pulse = None;
        }
        if out.pulse_buttons != 0 {
            self.pulse = Some((out.pulse_buttons, now + super::touchpad::PULSE_DURATION));
        }
        let mut buttons = if out.click_as_menu {
            super::touchpad::split_click(buttons, create_held)
        } else {
            buttons
        };
        match self.pulse {
            Some((pulse, until)) if now < until => buttons |= pulse,
            Some(_) => self.pulse = None,
            None => {}
        }
        buttons
    }
}

/// A PlayStation pad's touchpad now: its first two fingers and whether its
/// click and Create are held, each on its own (`BUTTONS` gives both as View).
fn touch_sample(
    api: &Api,
    pad: &Pad,
) -> (super::touchpad::TouchPackets, bool, bool) {
    // SAFETY: an open gamepad; its first touchpad, and room for each answer.
    let fingers = unsafe {
        let count = (api.get_num_gamepad_touchpad_fingers)(pad.gamepad, 0).clamp(0, 2);
        std::array::from_fn(|finger| {
            let (mut down, mut x, mut y, mut pressure) = (false, 0.0, 0.0, 0.0);
            ((finger as c_int) < count
                && (api.get_gamepad_touchpad_finger)(
                    pad.gamepad,
                    0,
                    finger as c_int,
                    &mut down,
                    &mut x,
                    &mut y,
                    &mut pressure,
                )
                && down)
                .then_some((finger as u8, x, y))
        })
    };
    // SAFETY: an open gamepad and SDL's button numbers.
    let (click_held, create_held) = unsafe {
        (
            (api.get_gamepad_button)(pad.gamepad, 20),
            (api.get_gamepad_button)(pad.gamepad, 4),
        )
    };
    (
        super::touchpad::sdl_packets(pad.kind == SDL_GAMEPAD_TYPE_PS4, fingers),
        click_held,
        create_held,
    )
}

/// A pad's state as SDL gives it: our button bits, the axes.
#[derive(Clone, Copy, Default, PartialEq)]
struct Raw {
    buttons: u32,
    axes: [i16; AXES],
}

fn buttons_from(mut pressed: impl FnMut(c_int) -> bool) -> u32 {
    BUTTONS
        .iter()
        .filter(|&&(button, _)| pressed(button))
        .fold(0, |all, (_, bit)| all | bit)
}

impl Raw {
    fn read(api: &Api, gamepad: Gamepad) -> Raw {
        // SAFETY: an open gamepad and SDL's button and axis numbers.
        unsafe {
            Raw {
                buttons: buttons_from(|button| (api.get_gamepad_button)(gamepad, button)),
                axes: std::array::from_fn(|axis| (api.get_gamepad_axis)(gamepad, axis as c_int)),
            }
        }
    }

    /// Raw values, no dead zone, as XInput's (`host::convert`): sticks -1
    /// to 1 with up positive (SDL's y is positive down), triggers 0 to 1.
    fn state(&self) -> PadState {
        let [
            left_x,
            left_y,
            right_x,
            right_y,
            left_trigger,
            right_trigger,
        ] = self.axes.map(f32::from);
        let stick = |v: f32| (v / 32767.0).clamp(-1.0, 1.0);
        let trigger = |v: f32| (v / 32767.0).clamp(0.0, 1.0);
        PadState {
            buttons: self.buttons,
            left_trigger: trigger(left_trigger),
            right_trigger: trigger(right_trigger),
            left_x: stick(left_x),
            left_y: stick(-left_y),
            right_x: stick(right_x),
            right_y: stick(-right_y),
        }
    }

    /// What is down, in [`Packets`]' layout: XInput's button bits, the
    /// triggers past half way above them.
    fn down(&self) -> u32 {
        u32::from(host::xinput_buttons(self.buttons))
            | u32::from(self.axes[4] >= TRIGGER_DOWN) << 16
            | u32::from(self.axes[5] >= TRIGGER_DOWN) << 17
    }
}

/// What the thread keeps across ticks.
struct Thread<'a> {
    api: Api,
    shared: &'a Shared,
    pads: [Option<Pad>; PADS],
    /// Per slot, the changes of its state seen, a pad coming counting as
    /// one: it only rises, whichever pad is in the slot.
    changes: [u32; PADS],
    /// Pads SDL did not open, not tried again while it lists them.
    refused: Vec<u32>,
    /// SDL refused a rumble (said once).
    rumble_refused: bool,
    /// Whether DualSense effects are sent (`BOGDY_DS_TRIGGERS`), read once.
    effects: bool,
    /// SDL refused a DualSense effect (said once).
    effect_refused: bool,
    /// The touchpad's gestures (`BOGDY_DS_TOUCHPAD`), read once.
    touch_mode: super::touchpad::TouchpadMode,
}

fn period<T>(pads: &[Option<T>]) -> Duration {
    if pads.iter().any(Option::is_some) { TICK } else { IDLE_TICK }
}

/// The thread that owns SDL: starts it, tells `ready` how it went, then
/// ticks for as long as the process runs.
fn run(ready: SyncSender<Result<String, String>>, shared: &Shared) {
    let (api, what) = match sdl() {
        Ok(started) => started,
        Err(why) => {
            let _ = ready.send(Err(why));
            return;
        }
    };
    let mut thread = Thread {
        api,
        shared,
        pads: [const { None }; PADS],
        changes: [0; PADS],
        refused: Vec::new(),
        rumble_refused: false,
        effects: playstation::hooks_enabled(),
        effect_refused: false,
        touch_mode: super::touchpad::mode(),
    };
    // The first poll sees the pads there are.
    thread.tick();
    if ready.send(Ok(what)).is_err() {
        thread.stop();
        return;
    }
    RUNNING.store(true, Ordering::Release);
    loop {
        std::thread::sleep(period(&thread.pads));
        thread.tick();
    }
}

impl Thread<'_> {
    fn tick(&mut self) {
        pump();
        // SAFETY: SDL's call, on its thread.
        unsafe { (self.api.update_gamepads)() };
        self.plug();
        self.read();
        self.rumble();
        self.effects();
    }

    /// Closes the pads that went, opens those that came.
    fn plug(&mut self) {
        let Some(listed) = self.api.gamepads() else {
            return;
        };
        let mut changed = false;
        for slot in 0..PADS {
            let Some(pad) = &self.pads[slot] else {
                continue;
            };
            // SAFETY: an open gamepad.
            if listed.contains(&pad.id) && unsafe { (self.api.gamepad_connected)(pad.gamepad) } {
                continue;
            }
            tracing::info!(slot, "host pads: disconnected: {}", pad.name);
            // SAFETY: an open gamepad, closed once.
            unsafe { (self.api.close_gamepad)(pad.gamepad) };
            self.pads[slot] = None;
            lock(&self.shared.pads)[slot] = None;
            changed = true;
        }
        self.refused.retain(|id| listed.contains(id));
        for id in listed {
            if self.refused.contains(&id) || self.pads.iter().flatten().any(|p| p.id == id) {
                continue;
            }
            let Some(slot) = self.pads.iter().position(Option::is_none) else {
                return;
            };
            // SAFETY: an id SDL listed.
            let gamepad = unsafe { (self.api.open_gamepad)(id) };
            if gamepad.is_null() {
                tracing::warn!(
                    id,
                    "host pads: SDL did not open a pad, it is left out: {}",
                    self.api.error()
                );
                self.refused.push(id);
                continue;
            }
            // SAFETY: an open gamepad; its name or null.
            let name = unsafe { text((self.api.get_gamepad_name)(gamepad)) };
            // SAFETY: an open gamepad.
            let mut kind = unsafe { (self.api.get_gamepad_type)(gamepad) };
            if (kind != SDL_GAMEPAD_TYPE_PS4 && kind != SDL_GAMEPAD_TYPE_PS5)
                && is_playstation_name(&name)
            {
                let lower = name.to_ascii_lowercase();
                kind = if lower.contains("dualsense") || lower.contains("ps5") {
                    SDL_GAMEPAD_TYPE_PS5
                } else {
                    SDL_GAMEPAD_TYPE_PS4
                };
            }
            let is_playstation = kind == SDL_GAMEPAD_TYPE_PS4 || kind == SDL_GAMEPAD_TYPE_PS5;
            let wired_dualsense = if kind == SDL_GAMEPAD_TYPE_PS5 {
                // SAFETY: an open gamepad.
                unsafe {
                    wired_dualsense(
                        kind,
                        (self.api.get_gamepad_connection_state)(gamepad),
                    )
                }
            } else {
                false
            };
            if wired_dualsense {
                tracing::info!(slot, "host pads: a wired DualSense: its rumble is played with its haptics while they play");
            }
            tracing::info!(slot, is_playstation, kind, "host pads: connected: {name}");
            let raw = Raw::read(&self.api, gamepad);
            self.pads[slot] = Some(Pad {
                id,
                gamepad,
                name,
                raw,
                wired_dualsense,
                rumble: None,
                kind,
                sent_triggers: Triggers {
                    left: [0xFF; 11],
                    right: [0xFF; 11],
                },
                sent_lightbar: None,
                released: false,
                touch: PadTouch::default(),
            });
            self.changes[slot] = self.changes[slot].wrapping_add(1);
            lock(&self.shared.pads)[slot] = Some(Snapshot {
                id,
                state: raw.state(),
                down: raw.down(),
                changes: self.changes[slot],
                is_playstation,
            });
            changed = true;
        }
        if changed {
            playstation::set_sdl_connected(self.pads.iter().flatten().any(|p| p.playstation()));
        }
    }

    /// The open pads' states into the snapshot.
    fn read(&mut self) {
        let mut changed = [None; PADS];
        let now = Instant::now();
        for (slot, pad) in self.pads.iter_mut().enumerate() {
            let Some(pad) = pad else {
                continue;
            };
            let mut raw = Raw::read(&self.api, pad.gamepad);
            if pad.playstation() {
                let (packets, click_held, create_held) = touch_sample(&self.api, pad);
                if self.touch_mode != super::touchpad::TouchpadMode::Off {
                    raw.buttons = pad.touch.apply(
                        self.touch_mode,
                        &packets,
                        click_held,
                        create_held,
                        raw.buttons,
                        now,
                    );
                }
                if pad.dualsense() {
                    raw.buttons =
                        super::touchpad::create_as_on_ps5(raw.buttons, create_held, click_held);
                }
            }
            if raw != pad.raw {
                pad.raw = raw;
                self.changes[slot] = self.changes[slot].wrapping_add(1);
                changed[slot] = Some(Snapshot {
                    id: pad.id,
                    state: raw.state(),
                    down: raw.down(),
                    changes: self.changes[slot],
                    is_playstation: pad.playstation(),
                });
            }
        }
        if changed.iter().any(Option::is_some) {
            let mut snapshot = lock(&self.shared.pads);
            for (slot, pad) in changed.into_iter().enumerate() {
                if pad.is_some() {
                    snapshot[slot] = pad;
                }
            }
        }
    }

    /// Sends the speeds the title asked for, and again those held (a request
    /// for an empty slot is dropped, as XInput's fails); 0, 0 stops.
    fn rumble(&mut self) {
        let asked = std::mem::take(&mut *lock(&self.shared.rumble));
        for (slot, pad) in self.pads.iter_mut().enumerate() {
            let Some(pad) = pad else {
                continue;
            };
            let held = pad
                .rumble
                .filter(|(_, sent)| sent.elapsed() >= RUMBLE_RESEND)
                .map(|(speeds, _)| speeds);
            let new_request = asked[slot];
            let Some(wanted) = new_request.map(Motors::speeds).or(held) else {
                continue;
            };
            // A wired DualSense whose actuators the haptics player drives:
            // the player mixes the title's rumble with the haptics, and SDL's
            // motors stay still (rumble emulation would switch them off).
            let speeds @ (low, high) = if pad.wired_dualsense && new_request.is_some() {
                super::haptics::take_rumble(true, wanted)
            } else {
                wanted
            };
            let stop = speeds == (0, 0);
            // SAFETY: an open gamepad.
            let sent = unsafe {
                (self.api.rumble_gamepad)(
                    pad.gamepad,
                    low,
                    high,
                    if stop { 0 } else { RUMBLE_HOLD_MS },
                )
            };
            if !sent && !self.rumble_refused {
                self.rumble_refused = true;
                tracing::warn!(
                    slot,
                    "host pads: SDL refused a rumble, the pad stays still: {}",
                    self.api.error()
                );
            }
            pad.rumble = (!stop).then(|| (speeds, Instant::now()));
        }
    }

    /// The title's DualSense effects (adaptive triggers, light bar) to the
    /// DualSenses open, as the HID reader sends them; their release once the
    /// process is exiting. (The HID watcher stays open beside SDL for the
    /// speaker path and rumble ownership, as in Frontier.)
    fn effects(&mut self) {
        let releasing = playstation::releasing();
        if self.effects {
            let (triggers, lightbar) = if releasing {
                (Triggers::default(), None)
            } else {
                (playstation::triggers(), playstation::shown_lightbar())
            };
            for slot in 0..PADS {
                let Some(pad) = self.pads[slot].as_mut().filter(|pad| pad.dualsense()) else {
                    continue;
                };
                let effect = if releasing {
                    if pad.released {
                        continue;
                    }
                    pad.released = true;
                    playstation::sdl_release_effect(pad.sent_lightbar.is_some())
                } else {
                    let new_lightbar = lightbar.is_some() && lightbar != pad.sent_lightbar;
                    if triggers == pad.sent_triggers && !new_lightbar {
                        continue;
                    }
                    let outgoing =
                        playstation::resolve_trigger_transition(pad.sent_triggers, triggers);
                    pad.sent_triggers = triggers;
                    pad.sent_lightbar = lightbar;
                    playstation::sdl_effect(outgoing, lightbar)
                };
                if effect[..2] == [0, 0] {
                    continue;
                }
                // SAFETY: an open gamepad, and the effect's bytes.
                let sent = unsafe {
                    (self.api.send_gamepad_effect)(
                        pad.gamepad,
                        effect.as_ptr().cast(),
                        effect.len() as c_int,
                    )
                };
                if !sent && !self.effect_refused {
                    self.effect_refused = true;
                    tracing::warn!(
                        slot,
                        "host pads: SDL refused a DualSense effect, the triggers and light bar stay as they are: {}",
                        self.api.error()
                    );
                }
            }
        }
        if releasing {
            let mut done = RELEASED.lock().unwrap_or_else(PoisonError::into_inner);
            if !*done {
                *done = true;
                RELEASED_NOW.notify_all();
            }
        }
    }

    /// Closes the pads and stops SDL.
    fn stop(&mut self) {
        for pad in self.pads.iter_mut().filter_map(Option::take) {
            // SAFETY: an open gamepad, closed once.
            unsafe { (self.api.close_gamepad)(pad.gamepad) };
        }
        // SAFETY: SDL's call, on the thread that started it.
        unsafe { (self.api.quit)() };
    }
}

/// The messages of this thread's windows: any window SDL made on it gets
/// them here, as an app's event loop would give them.
fn pump() {
    // SAFETY: room for a message; a message taken is handed on as is.
    unsafe {
        let mut message: MSG = std::mem::zeroed();
        while PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_native_wins_over_sdl_without_changing_other_modes() {
        use super::super::playstation::Mode;
        for sdl in [false, true] {
            assert!(prefer_hid(Mode::Native, sdl));
            assert!(!prefer_hid(Mode::Off, sdl));
            assert_eq!(prefer_hid(Mode::Auto, sdl), !sdl);
            assert_eq!(prefer_hid(Mode::Both, sdl), !sdl);
        }
    }

    #[test]
    fn only_an_open_pad_is_polled_every_tick() {
        let mut pads = [None; PADS];
        assert_eq!(period(&pads), IDLE_TICK);
        for slot in 0..PADS {
            pads[slot] = Some(());
            assert_eq!(period(&pads), TICK);
            pads[slot] = None;
        }
        assert_eq!(period(&pads), IDLE_TICK);
    }

    #[test]
    fn touchpad_click_and_back_both_map_to_view() {
        const SDL_GAMEPAD_BUTTON_BACK: c_int = 4;
        const SDL_GAMEPAD_BUTTON_TOUCHPAD: c_int = 20;

        assert_eq!(buttons_from(|b| b == SDL_GAMEPAD_BUTTON_TOUCHPAD), VIEW);
        assert_eq!(buttons_from(|b| b == SDL_GAMEPAD_BUTTON_BACK), VIEW);
        assert_eq!(
            buttons_from(|b| b == SDL_GAMEPAD_BUTTON_TOUCHPAD || b == SDL_GAMEPAD_BUTTON_BACK),
            VIEW
        );

        let raw = Raw {
            buttons: buttons_from(|b| b == SDL_GAMEPAD_BUTTON_TOUCHPAD),
            axes: [0; AXES],
        };
        assert_eq!(raw.state().buttons, VIEW);
        // XINPUT_GAMEPAD_BACK (0x0020) is reflected in edge-line `down()`.
        assert_eq!(raw.down(), 0x0020);
    }

    #[test]
    fn unmapped_sdl_buttons_do_not_leak_bits() {
        // Guide (5), Misc1 (15), Paddles (16..=19), Misc2+ (21..=25).
        assert_eq!(buttons_from(|b| matches!(b, 5 | 15..=19 | 21..=25)), 0);
        assert_eq!(buttons_from(|b| b == 0 || b == 6 || b == 20), A | MENU | VIEW);
    }

    #[test]
    fn sdl3_candidate_paths_fall_back_to_parent_dir() {
        let exe_dir = std::path::Path::new(r"F:\GTA6\Theseus\XeSS-Multi");
        assert_eq!(
            Api::candidate_paths(None, exe_dir),
            vec![
                exe_dir.join("SDL3.dll"),
                std::path::PathBuf::from(r"F:\GTA6\Theseus\SDL3.dll"),
            ]
        );
        let explicit = PathBuf::from(r"C:\Custom");
        assert_eq!(
            Api::candidate_paths(Some(explicit.clone()), exe_dir),
            vec![explicit.join("SDL3.dll")]
        );
    }
}
