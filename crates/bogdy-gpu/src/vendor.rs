//! VIctory Bogdy V2.0: the real maker of a graphics card.
//!
//! DXGI's `VendorId` can lie: a layer that spoofs DXGI (OptiScaler's
//! `Dxgi = auto` when an `nvngx_dlss.dll` is beside the program) shows an AMD
//! card as NVIDIA's `0x10de`, and DXVK's DXGI under Wine shows an NVIDIA card
//! as AMD's `0x1002` unless NVAPI is on. The kernel's WDDM adapter query
//! (`D3DKMTQueryAdapterInfo`, `KMTQAITYPE_PHYSICALADAPTERDEVICEIDS`) gives the
//! PCI id the driver registered, past any user-mode spoofing; without it (Wine,
//! a synthetic adapter), a card whose name says NVIDIA is NVIDIA's whatever id
//! DXGI gives. Ideas: upstream #4637 (WDDM vendor) and #3541 (DXVK's spoofed id).
//!
//! On an AMD card that nothing spoofs, DXGI, the kernel and the name all
//! agree on `0x1002`: every answer here is the one `desc.VendorId` gave
//! before, so every AMD path stays exactly as it was.
//!
//! [`card_vendor`] answers before the host device is made (the F1 menu's
//! rows are chosen at the settings' load), quietly: the same pick
//! [`crate::adapter`] makes, without its log lines.

use std::sync::{Mutex, OnceLock};

use windows::Win32::Foundation::LUID;
use windows::Win32::Graphics::Dxgi::DXGI_ADAPTER_DESC1;

/// PCI vendor ids.
pub const AMD: u32 = 0x1002;
pub const NVIDIA: u32 = 0x10de;
pub const INTEL: u32 = 0x8086;

/// The vendor of a card DXGI lists with `dxgi` and `description`, given the
/// kernel's answer: the kernel's where it gave one, else NVIDIA's for a card
/// whose name says NVIDIA under AMD's id (DXVK), else DXGI's.
pub(crate) fn resolve(dxgi: u32, description: &str, kernel: Option<u32>) -> u32 {
    // Only a GPU maker's id is taken from the kernel: anything else (a
    // driver that fills the structure otherwise) leaves DXGI's.
    if let Some(kernel) = kernel.filter(|v| matches!(*v, AMD | NVIDIA | INTEL)) {
        return kernel;
    }
    if dxgi == AMD && description.to_ascii_uppercase().contains("NVIDIA") {
        return NVIDIA;
    }
    dxgi
}

/// The real vendor of the card `desc` describes ([`resolve`] with the
/// kernel's answer, asked once per card).
pub(crate) fn of_desc(desc: &DXGI_ADAPTER_DESC1) -> u32 {
    resolve(desc.VendorId, &crate::adapter::name_of(desc), kernel_vendor(desc.AdapterLuid))
}

/// The kernel's PCI vendor id of the card at `luid`, cached per card; `None`
/// under Wine, for a zero LUID, or where the query is not there.
pub(crate) fn kernel_vendor(luid: LUID) -> Option<u32> {
    if luid.LowPart == 0 && luid.HighPart == 0 {
        return None;
    }
    static ASKED: Mutex<Vec<(u32, i32, Option<u32>)>> = Mutex::new(Vec::new());
    let mut asked = ASKED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(&(_, _, v)) = asked.iter().find(|(lo, hi, _)| *lo == luid.LowPart && *hi == luid.HighPart) {
        return v;
    }
    let v = if crate::host::on_wine() { None } else { query_kernel_vendor(luid) };
    asked.push((luid.LowPart, luid.HighPart, v));
    v
}

fn query_kernel_vendor(luid: LUID) -> Option<u32> {
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
    use windows::core::{s, w};

    #[repr(C)]
    struct OpenFromLuid {
        luid: LUID,
        adapter: u32,
    }
    #[repr(C)]
    struct Close {
        adapter: u32,
    }
    #[repr(C)]
    struct QueryInfo {
        adapter: u32,
        kind: u32,
        data: *mut std::ffi::c_void,
        size: u32,
    }
    #[repr(C)]
    #[derive(Default)]
    struct DeviceIds {
        vendor: u32,
        device: u32,
        sub_vendor: u32,
        sub_system: u32,
        revision: u32,
        bus_type: u32,
    }
    #[repr(C)]
    #[derive(Default)]
    struct QueryDeviceIds {
        physical_adapter_index: u32,
        ids: DeviceIds,
    }
    /// `KMTQAITYPE_PHYSICALADAPTERDEVICEIDS` (WDDM 2.0, Windows 10).
    const PHYSICAL_ADAPTER_DEVICE_IDS: u32 = 31;
    type OpenFn = unsafe extern "system" fn(*mut OpenFromLuid) -> i32;
    type QueryFn = unsafe extern "system" fn(*const QueryInfo) -> i32;
    type CloseFn = unsafe extern "system" fn(*const Close) -> i32;
    static FNS: OnceLock<Option<(OpenFn, QueryFn, CloseFn)>> = OnceLock::new();
    let &(open_fn, query_fn, close_fn) = FNS
        .get_or_init(|| {
            // SAFETY: gdi32's documented WDDM thunks, of these signatures.
            unsafe {
                let gdi = GetModuleHandleW(w!("gdi32.dll")).or_else(|_| LoadLibraryW(w!("gdi32.dll"))).ok()?;
                let open: OpenFn = std::mem::transmute(GetProcAddress(gdi, s!("D3DKMTOpenAdapterFromLuid"))?);
                let query: QueryFn = std::mem::transmute(GetProcAddress(gdi, s!("D3DKMTQueryAdapterInfo"))?);
                let close: CloseFn = std::mem::transmute(GetProcAddress(gdi, s!("D3DKMTCloseAdapter"))?);
                Some((open, query, close))
            }
        })
        .as_ref()?;
    let mut open = OpenFromLuid { luid, adapter: 0 };
    // SAFETY: a structure of the thunk's layout.
    if unsafe { open_fn(&mut open) } != 0 || open.adapter == 0 {
        return None;
    }
    let mut ids = QueryDeviceIds::default();
    let query = QueryInfo {
        adapter: open.adapter,
        kind: PHYSICAL_ADAPTER_DEVICE_IDS,
        data: (&raw mut ids).cast(),
        size: size_of::<QueryDeviceIds>() as u32,
    };
    // SAFETY: a live adapter handle and a buffer of the size given.
    let status = unsafe { query_fn(&query) };
    // SAFETY: the handle opened above.
    let _ = unsafe { close_fn(&Close { adapter: open.adapter }) };
    (status == 0 && ids.ids.vendor != 0).then_some(ids.ids.vendor)
}

/// A card: its real vendor, PCI device id and name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub vendor: u32,
    pub device: u32,
    pub name: String,
}

impl Card {
    pub(crate) fn of_desc(desc: &DXGI_ADAPTER_DESC1) -> Card {
        Card { vendor: of_desc(desc), device: desc.DeviceId, name: crate::adapter::name_of(desc) }
    }
}

/// The card the host device was made on, once it is.
static DEVICE: OnceLock<Card> = OnceLock::new();

/// The host device was made on `card`.
pub(crate) fn device_made(card: Card) {
    let _ = DEVICE.set(card);
}

/// NVIDIA's GPU generations, as far as the layer's NVIDIA paths care.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NvArch {
    /// Pascal and older: no tensor cores (no DLSS).
    Older,
    Turing,
    Ampere,
    Ada,
    /// Blackwell and anything newer.
    Blackwell,
}

impl NvArch {
    /// Turing or Ampere (or older): no FP8 tensor cores; DLSS preset E by
    /// default, and no DLSS frame generation of the driver's own.
    pub fn pre_ada(self) -> bool {
        matches!(self, NvArch::Older | NvArch::Turing | NvArch::Ampere)
    }

    /// DLSS frame generation runs natively (Ada and newer).
    pub fn dlss_fg(self) -> bool {
        matches!(self, NvArch::Ada | NvArch::Blackwell)
    }

    /// DLSS multi frame generation (3x and up): Blackwell and newer.
    pub fn multi_frame(self) -> bool {
        self == NvArch::Blackwell
    }
}

/// The generation of the NVIDIA card with PCI device id `device` (0:
/// unknown) and `name`.
pub fn nv_arch(device: u32, name: &str) -> NvArch {
    match device {
        0x1e00..=0x1fff | 0x2180..=0x21ff => return NvArch::Turing,
        0x2080..=0x20ff | 0x2200..=0x22ff | 0x2400..=0x25ff => return NvArch::Ampere,
        0x2600..=0x28ff => return NvArch::Ada,
        0x2900.. => return NvArch::Blackwell,
        1..=0x1dff => return NvArch::Older,
        // Unknown ranges (and 0): by the name.
        _ => {}
    }
    let upper = name.to_ascii_uppercase();
    let word = |w: &str| upper.split(|c: char| !c.is_ascii_alphanumeric()).any(|x| x == w);
    if upper.contains("RTX 50") || upper.contains("BLACKWELL") || upper.contains("RTX PRO") {
        NvArch::Blackwell
    } else if upper.contains("RTX 40") || word("ADA") {
        NvArch::Ada
    } else if upper.contains("RTX 30") || upper.contains("RTX A") || word("A100") || word("A10") || word("A40") {
        NvArch::Ampere
    } else if upper.contains("RTX 20") || upper.contains("GTX 16") || upper.contains("TITAN RTX") || upper.contains("QUADRO RTX") {
        NvArch::Turing
    } else if upper.contains("RTX") {
        // An RTX card of a name not known yet: the newest.
        NvArch::Blackwell
    } else {
        NvArch::Older
    }
}

/// The game's card's NVIDIA generation; `None` on every other card.
pub fn nvidia_arch() -> Option<NvArch> {
    card().filter(|c| c.vendor == NVIDIA).map(|c| nv_arch(c.device, &c.name))
}

/// The NVIDIA driver's version (hundredths: 616.20 is 61620) of the host
/// device's card, set when the device is made on an NVIDIA card under
/// Windows; never set on any other card.
#[allow(dead_code)] // VIctory Bogdy: ported from V2.1, not wired on the upstream base yet
static NVIDIA_DRIVER: OnceLock<u32> = OnceLock::new();

#[allow(dead_code)] // VIctory Bogdy: ported from V2.1, not wired on the upstream base yet
pub(crate) fn nvidia_driver_found(version: u32) {
    let _ = NVIDIA_DRIVER.set(version);
}

/// V2.1: the default of a change that is on for every card but NVIDIA's: the card is not
/// NVIDIA's (AMD, Intel, unknown). NVIDIA keeps V2.0's behaviour until a tester's log says the
/// change helps there; the change's own switch (`=1`) still turns it on.
#[allow(dead_code)] // VIctory Bogdy: ported from V2.1, not wired on the upstream base yet
pub(crate) fn not_nvidia() -> bool {
    card_vendor() != Some(NVIDIA)
}

/// [`NVIDIA_DRIVER`]: `None` until an NVIDIA host device is made, and on
/// every other card.
#[allow(dead_code)] // VIctory Bogdy: ported from V2.1, not wired on the upstream base yet
pub(crate) fn nvidia_driver() -> Option<u32> {
    NVIDIA_DRIVER.get().copied()
}

/// The real vendor of the card the game runs on: the device's card once it
/// is made, else the card [`crate::adapter`] picks (asked quietly, once).
/// `None` when no card is listed.
pub fn card_vendor() -> Option<u32> {
    card().map(|c| c.vendor)
}

/// The card the game runs on ([`card_vendor`]'s).
pub fn card() -> Option<Card> {
    if let Some(card) = DEVICE.get() {
        return Some(card.clone());
    }
    static PICKED: OnceLock<Option<Card>> = OnceLock::new();
    PICKED.get_or_init(crate::adapter::quiet_card).clone()
}

/// The game runs on an NVIDIA card ([`card_vendor`]). False on AMD, Intel
/// and where no card is known: everything gated on it stays as before there.
pub fn is_nvidia() -> bool {
    card_vendor() == Some(NVIDIA)
}

/// The game runs on an AMD card ([`card_vendor`]): the F10 menu shows the
/// AMD-only rows (FSR version, FSR HUD-less, Anti-Lag 2) only then.
pub fn is_amd() -> bool {
    card_vendor() == Some(AMD)
}

/// `BOGDY_GPU_VENDOR=AMD|NVIDIA|INTEL`: the vendor whose card the adapter
/// picker prefers (hybrid laptops); `None` unset or unknown (the pick as
/// before).
pub(crate) fn preferred(asked: Option<&str>) -> Option<u32> {
    match asked?.trim().to_ascii_uppercase().as_str() {
        "AMD" | "RADEON" => Some(AMD),
        "NVIDIA" | "GEFORCE" => Some(NVIDIA),
        "INTEL" => Some(INTEL),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_keep_amd_when_every_source_says_amd() {
        assert_eq!(resolve(AMD, "AMD Radeon RX 9060 XT", Some(AMD)), AMD);
        assert_eq!(resolve(AMD, "AMD Radeon RX 9060 XT", None), AMD);
    }

    #[test]
    fn should_take_the_kernel_over_a_spoofed_dxgi_id() {
        assert_eq!(resolve(NVIDIA, "NVIDIA GeForce RTX 4090", Some(AMD)), AMD);
        assert_eq!(resolve(NVIDIA, "NVIDIA GeForce RTX 4090", Some(INTEL)), INTEL);
        assert_eq!(resolve(NVIDIA, "NVIDIA GeForce RTX 4070", Some(NVIDIA)), NVIDIA);
        assert_eq!(resolve(NVIDIA, "x", Some(0)), NVIDIA);
    }

    #[test]
    fn should_take_nvidia_for_an_nvidia_name_under_amds_id_without_kernel() {
        assert_eq!(resolve(AMD, "NVIDIA GeForce GTX 1080 Ti", None), NVIDIA);
        assert_eq!(resolve(AMD, "nvidia geforce rtx 4070", None), NVIDIA);
        assert_eq!(resolve(NVIDIA, "NVIDIA GeForce RTX 4070", None), NVIDIA);
        assert_eq!(resolve(INTEL, "Intel(R) Arc(TM) A770 Graphics", None), INTEL);
    }

    #[test]
    fn should_read_the_preferred_vendor_in_any_case() {
        assert_eq!(preferred(None), None);
        assert_eq!(preferred(Some("")), None);
        assert_eq!(preferred(Some("amd")), Some(AMD));
        assert_eq!(preferred(Some(" NVIDIA ")), Some(NVIDIA));
        assert_eq!(preferred(Some("Intel")), Some(INTEL));
        assert_eq!(preferred(Some("matrox")), None);
    }

    #[test]
    fn should_ignore_a_kernel_answer_that_is_no_gpu_maker() {
        assert_eq!(resolve(AMD, "AMD Radeon RX 9060 XT", Some(0x7590)), AMD);
        assert_eq!(resolve(NVIDIA, "NVIDIA GeForce RTX 4070", Some(0x1414)), NVIDIA);
    }

    /// On this machine's cards: the kernel's vendor agrees with DXGI's on
    /// every card nothing spoofs (`cargo test -p bogdy-gpu -- --ignored vendor`).
    #[test]
    #[ignore = "reads this machine's graphics cards"]
    fn should_agree_with_dxgi_on_this_machines_cards() {
        use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
        // SAFETY: plain factory and adapter queries.
        let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.unwrap();
        let mut at = 0;
        while let Ok(adapter) = unsafe { factory.EnumAdapters1(at) } {
            let desc = unsafe { adapter.GetDesc1() }.unwrap();
            let kernel = kernel_vendor(desc.AdapterLuid);
            println!("{}: dxgi {:#06x} kernel {kernel:x?} real {:#06x}", crate::adapter::name_of(&desc), desc.VendorId, of_desc(&desc));
            if desc.VendorId != 0x1414 {
                assert_eq!(of_desc(&desc), desc.VendorId);
            }
            at += 1;
        }
        println!("card {:x?}", card());
    }

    #[test]
    fn should_tell_nvidia_generations_by_device_id_or_name() {
        assert_eq!(nv_arch(0x1e04, ""), NvArch::Turing);
        assert_eq!(nv_arch(0x2182, ""), NvArch::Turing);
        assert_eq!(nv_arch(0x2204, ""), NvArch::Ampere);
        assert_eq!(nv_arch(0x2503, ""), NvArch::Ampere);
        assert_eq!(nv_arch(0x2684, ""), NvArch::Ada);
        assert_eq!(nv_arch(0x2882, ""), NvArch::Ada);
        assert_eq!(nv_arch(0x2b85, ""), NvArch::Blackwell);
        assert_eq!(nv_arch(0x2c05, ""), NvArch::Blackwell);
        assert_eq!(nv_arch(0x1b80, ""), NvArch::Older);
        assert_eq!(nv_arch(0, "NVIDIA GeForce RTX 3080 Ti Laptop GPU"), NvArch::Ampere);
        assert_eq!(nv_arch(0, "NVIDIA GeForce RTX 2070 SUPER"), NvArch::Turing);
        assert_eq!(nv_arch(0, "NVIDIA GeForce GTX 1660 SUPER"), NvArch::Turing);
        assert_eq!(nv_arch(0, "NVIDIA RTX 4000 Ada Generation"), NvArch::Ada);
        assert_eq!(nv_arch(0, "NVIDIA GeForce RTX 4080"), NvArch::Ada);
        assert_eq!(nv_arch(0, "NVIDIA GeForce RTX 5090"), NvArch::Blackwell);
        assert_eq!(nv_arch(0, "NVIDIA GeForce GTX 1080 Ti"), NvArch::Older);
        assert!(NvArch::Turing.pre_ada() && NvArch::Ampere.pre_ada() && !NvArch::Ada.pre_ada());
        assert!(NvArch::Ada.dlss_fg() && !NvArch::Ampere.dlss_fg());
        assert!(NvArch::Blackwell.multi_frame() && !NvArch::Ada.multi_frame());
    }

    #[test]
    fn should_not_ask_the_kernel_for_a_zero_luid() {
        assert_eq!(kernel_vendor(LUID::default()), None);
    }
}
