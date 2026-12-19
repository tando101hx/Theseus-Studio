# Theseus Studio

**Theseus Studio** — an AMD-oriented compatibility, performance and quality project for the PC port of *Grand Theft Auto VI* (Xbox Series X build 1.0.2.1), derived from **VIctory Bogdy 2.4.0** with backports from upstream projects (VODKA / vodka-rdna / larp / LMB / jaxe) and an integrated DualSense module.

## Highlights

- **Stability**: first-world ray-tracing hold applied only once per launch (`BOGDY_RT_HOLD_FRAMES`, `BOGDY_RT_HOLD_GAP`), RT candidate cap, RDNA4 anti-hang paths, device-removed diagnostics, no forced AMD async compute queue.
- **Shaders / GPU**: 86 AMD compute replacements + structured ports (shadow cascades `191ecaed` 1.53 ms → <0.23 ms, DoF composite `456f02b5`), `precise` pruning, `RAY_FLAG_SKIP_PROCEDURAL_PRIMITIVES`, barrier merging, water/reflections fixes, HDR/EV fixes.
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

Release 完整包（Windows, x64）：[Theseus-Studio-1.7-20261219.zip](https://github.com/tando101hx/Theseus-Studio/releases/download/v1.7/Theseus-Studio-1.7-20261219.zip) — 解压 `Theseus/` 后运行 `Theseus-Launcher.exe`。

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