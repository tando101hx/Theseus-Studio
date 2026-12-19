# Theseus Studio

**Theseus Studio 2.0** — an AMD-oriented compatibility, performance and quality project for the PC port of *Grand Theft Auto VI* (Xbox Series X build 1.0.2.1). The 2.0 base is a wholesale merge of **VODKA 0.8.0** (crates renamed `bogdy`) on top of Theseus 1.8, with the Theseus-only modules restored on the 0.8.0 host policy.

## Highlights (2.0)

- **Base: VODKA 0.8.0**: per-block descriptor RwLocks, batched promoted descriptor reads, StagedMemo / TransientTableCache / FlatBundleCache, per-slice mip masks, 1024-shard `texture_layout` cache, warm-start pipeline workers, directslab 4 MiB upload slabs, 120 FPS cap, adapter-aware VRAM model.
- **AMD / ray tracing**: AMD plain-branch rewrite, committed-triangle ray-query guards in translator and 13 replacement shaders, RT 4 MiB slabs, `PINGPONG_EXCHANGE` off by default, cube-array street lamps, hair shadow Wave32 locality, sun-shadow tile packing, local RT shadow sample allocation + 32-lane shadow mask (RX 9000 blocky-shadow fix).
- **Stability**: submit-order mutex (`queue.rs` order / ThinBatch / on_worker) and DRED collection (relay / value-wait deadlock, `0xc0000005` at `+0x23cf683`); RX 9000 blocky local shadows fixed by the 0.8.0 shader + translator set; RDNA4 ray-query crash guards kept; Ultra setting holds (`BOGDY_ULTRA_HOLDS=0` lifts all).
- **Frame generation / latency**: openNR (RTX 40/50 native FG), INT8 path, NIS sharpening, AMD Anti-Lag 2, Streamline/Reflex switches.
- **Theseus modules restored on 0.8.0**: NVAPI CVV, TDR log, memory saver (`BOGDY_MEMORY_SAVER`), profiler (`BOGDY_PROFILE`), core affinity (`BOGDY_CORE_THREADS`), Discord Rich Presence, Bogdy Menu input hold, intro skip (`VICTORY_SKIP_INTRO`), `BOGDY_JOIN_WAKE`, `BOGDY_NO_SPEED_DROP`, "Theseus | GTA VI" window caption and THESEUS panel brand.
- **Theseus Launcher** (C# WPF, black-and-white minimal): 7 pages — Play / Graphics / Performance / Files / MODs / Keybinds / Runtimes; movable cache directory; live telemetry (FPS / frame time / uptime); key rebinding with toggles, tri-state switches and key capture; shader prewarm with cancel; per-plugin MOD toggles.
- **Mods**: `ViceHook.dll` + `BogdyMenu.asi` are loaded from `mods/` (or `<game>/mods/`), including one level of subfolders; ghost mode moved to F12.
- **DualSense**: native haptics over USB (dynamic gain, +20 dB default), Bluetooth HID `0x32` reports, adaptive triggers, lightbar, touchpad (ported from VODKA-071-DualSense-USB-R4 / larp-frontier).
- **XeSS multi-frame** 3x / 4x via OptiScaler + MFG Unlocker alongside stock XeSS 2x; FSR 4 Quality/Balanced/Performance profiles.

## Hotkeys

| Key | Action |
|---|---|
| F3 | Mod menu: first person |
| F4 | Mod menu: clean |
| F5 | Force on-foot mode |
| F6 | Cursor lock toggle |
| F7 | Mod menu (Bogdy Menu) toggle |
| F8 | Vehicle auto-center cycle (auto / off / on) |
| F9 | Performance overlay (off → simple → full) |
| F10 | Graphics settings menu |
| F12 | Mod ghost mode |
| Insert | ViceHook reload plugins |
| Home | OptiScaler menu |

## Download / 下载

Release 完整包（Windows, x64）：Theseus Studio 2.0（`v2.0`，2026-12-19）— 解压 `Theseus/` 后运行 `Theseus-Launcher.exe`。上一版 1.7 包：[Theseus-Studio-1.7-20261219.zip](https://github.com/tando101hx/Theseus-Studio/releases/download/v1.7/Theseus-Studio-1.7-20261219.zip)。

覆盖更新（已装旧包时用）：[Theseus-Overlay-Update-1.7-20261219.zip](https://github.com/tando101hx/Theseus-Studio/releases/download/v1.7/Theseus-Overlay-Update-1.7-20261219.zip) — 覆盖 `Theseus/` 目录内同名文件。
## Build

Requires Rust 1.98.1 (`x86_64-pc-windows-gnu`), LLVM-MinGW (UCRT x64) and DXC. See `docs/` and `Launcher/Build.ps1`.

```powershell
cargo rustc --profile amd --locked -p bogdy --target x86_64-pc-windows-gnu -- -C link-arg=-static
```

## Docs & License

- `docs/使用说明.txt` — quick start (Chinese)
- `docs/修复清单.md` — full change/fix list from VIctory to Theseus (Chinese)
- `LICENSE` — GPL-3.0-or-later; `NOTICE.md` / `NOTICE.zh-CN.md` — upstream notices & credits.

This project is a community modification, not affiliated with Rockstar Games, Take-Two, AMD, Intel or NVIDIA.