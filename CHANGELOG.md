# Changelog

## [2.5.0] - 2026-12-23

### Changed
- **Engine base upgraded to VODKA v0.9.1** by three-way merging the renamed upstream release over the Theseus tree: frame pacing/Reflex updates, DirectStorage and low-memory work, cache/driver fixes, RDNA shader work, GPU submission changes and updated HLSL replacements are now in the engine.
- **VODKA Raw reflections (RR) and Ray Reconstruction guides** are available from the merged GPU/shader/HLE code. Raw reflections are an independent opt-in setting (`raw_reflections`, default off); the F10 row no longer depends on another row, and its Chinese labels/status text are included. The launcher exposes both regular Ray Reconstruction and Raw reflections (RR) for NVIDIA RTX.
- Engine and launcher versions are **2.5.0**. The launcher frontend and native executable were rebuilt; new VODKA settings have Simplified Chinese labels and descriptions.

### Fixed
- **F10 hides every DLSS 5 neural-rendering control** (master switch, resolution, passes, style, strength, detail, local tone, skin detail, auto mask and preset), while keeping the game definitions and launcher/runtime behaviour intact.
- **RDNA3 mesh pipelines** disable conservative rasterization by default for the RX 7000 `DispatchMesh` workaround (PR #1); `BOGDY_MESH_CONSERVATIVE=1`/`on` restores the title's state. The override stays in the warm-manifest identity.
- **D16_S8 depth bias** is saturated ×256 when mapped to D24 on the host (LMB / VIctory Bogdy fix, `BOGDY_D16_BIAS=0`/`off` disables), fixing concentric headlight shadow bands.
- **VIctory Bogdy v3.1 CHILD_GUARD** skips child entities with a null vtable on AMD (`BOGDY_CHILD_GUARD=0` disables).
- Restored Theseus host RT lite (`BOGDY_RT_REFIT_EVERY`), native PS5 Pro `0xCAFE_BABE` hook call and F10/F9 Simplified Chinese coverage on the merged base.

### Experimental
- `BOGDY_SPOOF_NVIDIA=1` bypasses only the engine's NVIDIA vendor gates for DLSS/Ray Reconstruction preparation and Raw reflections so a non-NVIDIA adapter can test whether an installed NGX runtime accepts it. Rendering policy remains the real adapter's. NVIDIA's signed runtime is not bundled and may refuse the device; this does not emulate NVIDIA hardware or guarantee Ray Reconstruction output on Radeon.

### Notes
- First start refreshes the shader/pipeline cache and prepares updated replacement shaders.
- Changes beyond the VODKA v0.9.1 baseline (including additional LMB and VIctory Bogdy v3.1 items not automatically present in VODKA) remain tracked in the research reports; this build includes the items listed above.

## [2.4.0] - 2026-12-21

### Fixed
- **Building/window flicker & distant lights (2.0 regression)**: restored `CS_DistanceWindowEmissivesCulling`, `PS_DistantWindowEmissives`, `PS_DistantWindowEmissivesDeferred`, and `PS_DistantQuadLodLights` in `cullfirst.rs::in_chain()`; added `BOGDY_WINDOW_CULL_BARRIER` (default on) in `barriers.rs` / `draw.rs` to order direct and indirect dispatches of window-emissive culling shader `a1f6cdf8874960a9` before reads.
- **Vehicle collision material flash**: broadened `nonuniform.rs` decal program `3e28ebd6128bd351` from `amd && rdna2` to all `amd` GPUs (matching the pre-2.0 fix).
- **EV exposure (`BOGDY_EXPOSURE`)**: wired `Presenter.ev_scene` / `ev_failed` in `host.rs` for both XeFG HUDless exposure (`ev_source` before `xefg::tag`) and non-XeFG presents (`exposed_draw` with `COPY_SOURCE` fallback).
- **Weather fix deduplication & `VarIableWeather 0.2.2`**: integrated `mods/VarIableWeather.dll` + `mods/VarIableWeather.ini` (GPL-3.0, license in `licenses/VarIableWeather-LICENSE.txt`). Outer F10 `variable_weather` and launcher `weatherFix` sync atomically with `[weather] enabled = 0|1` in `VarIableWeather.ini`; built-in legacy `weather_fix` stays in Advanced and built-in weather/rain hooks automatically yield while `VarIableWeather 0.2.2` is active.
- **Missing-file popup texts**: replaced stale `Theseus-win64.zip` references with the Theseus release archive name, added actionable Chinese guidance for missing `XeSS-Multi` 3×/4× components, aligned `nvngx_latewarp.dll` zh-CN note, and restored the `"were not restored"` wording expected by `pcsetup::shaders` tests.

### Changed / Optimized
- **VRAM & low-end stability (ported from `clancy-larp` 1.11.0)**:
  - `BOGDY_COMMIT_PRESSURE` (default on Windows, off on Wine): 5s commit-limit polling with hysteresis (`<3 GiB` Tight, `<1.5 GiB` Critical, `>=2.5 GiB` Tight, `>=5 GiB` Normal) trims `kept_mips` (`mips.rs`).
  - `BOGDY_VRAM_RESERVE`: reserves VRAM pressure headroom on smaller cards (`cardmem.rs`).
  - `texheap.rs`: AMD GPUs use 32 MiB compact blocks when `budget <= 16 GiB` or free headroom `< 6 GiB` (`BOGDY_TEX_BLOCK_MB` still overrides).
  - `ownedslab.rs`: defaulted `BOGDY_COPY_SLAB_BUDGET` on.
  - Registered `BOGDY_WINDOW_CULL_BARRIER`, `BOGDY_VRAM_RESERVE`, `BOGDY_COMMIT_PRESSURE`, `BOGDY_ALLOW_TAA_OFF`, `BOGDY_SECONDARY_MIP_BIAS`, `BOGDY_WINDOW_FENCE`, and `BOGDY_COLOR_FILTER` in `pipeline/manifest.rs` `RUNTIME_ONLY` so shader/pipeline caches are not invalidated.
- **XeSS-Multi 3×/4× pacing**: stopped forcing `BOGDY_XEFG_ENHANCED=1` for `XeSS-Multi` 3×/4× (kept on native 2× only) so CPU wall-clock `frame_render_time` spikes do not fight `MFGUnlocker`'s `flip_queue`; set `FTInput=2` in `Theseus-3x.ini` / `Theseus-4x.ini` / `OptiScaler.ini`.
- **`dlssg-to-xefg` build-24 staged (not auto-enabled)**: copied `dlssg_to_xefg_intel_is_better.dll` + GPL-3.0 license into `XeSS-Multi/OptiScaler/custom/dlssg-to-xefg/` (and `licenses/dlssg-to-xefg-LICENSE.txt`). Because `dlssg-to-xefg` requires `OptiScaler/streamline/` DLLs (`sl.interposer.dll` etc.) which are not bundled, it is staged for manual opt-in instead of wired to a broken default toggle. Note: AMD hardware flip metering beyond 2× also requires driver registry DWORD `Gmx_DriverFramePacingMaxGenFrames`.

### Ported from VODKA `v0.9.0-rc.2`
- **#3894 NVIDIA clothing flicker**: updated `emit/lower.rs` and `emit/shader.rs` (including promoted CBV handling).
- **#1566 road headlight speckles**: updated `emit/bitcode/opt.rs`.
- **#3916 native 5120×2160 lighting tiles**: added `wide_tiles.rs`, `emit/by_hash/wide_tiles.rs`, updated `emit/by_hash.rs`, `shader_replace.rs`, 16 HLSLs, and deployed 20 rebuilt DXILs into `shader-replace/` (keeping all 14 Theseus-only DXILs).
- **#4684 specular F0**: updated `f0c91b4d2578f5bf.compute.hlsl`.
- **#4057 local shadow `/9`**: updated `b1eb5db361c10621` / `c07823591d4c66c0`.
- **#3853 moiré / shimmer**: added `perf_flags.rs` and secondary mip bias handling in `sampler.rs` (`BOGDY_SECONDARY_MIP_BIAS`).
- **#4360 night window flicker**: added `BOGDY_WINDOW_FENCE` barrier ordering in `barriers.rs` / `draw.rs`.
- **#3069 live yellow-cast reduction (`color_filter`)**: wired `transfer.hlsl`, `color_filter.rs`, `planes.rs`, `dlss/nr.rs`, `dlss/nr/shader.hlsl`, `dlssfg.rs`, `host.rs`, F10 `color_filter` slider (`BOGDY_COLOR_FILTER`, 0–100%), and launcher `Effects` section.
- **24 resolutions, aspect-ratio filter & themed dropdowns**: expanded `fallbackResolutions` / `AUTO_SIZES` to 24 resolutions, added `aspectRatio` filter + black-bar / downsampling hints, added `src/dropdown.ts` keyboard-accessible themed `<select>` dropdowns styled with Theseus theme variables and `<optgroup>` headers, and localized all new UI strings in `zh-CN.ts` and `zh.rs` (keeping `THESEUS` name, logo, and palette).
- **Save recovery & manifest lookup**: case-insensitive `MicrosoftGame.config` (+ `.Config.txt` fallback) across engine/ultrawide/launcher, plus non-destructive `00000000` → `7952987A` save & container recovery in `apps/bogdy/src/run.rs` / `run/legacy.rs`.
- **Stability & resource fixes**: TAA jitter guard (`8c0a147c`, `BOGDY_ALLOW_TAA_OFF`), flag `0x40` texture release (`37b2b2ae`, `apps/bogdy/src/mips.rs`), HDR tiled-alias isolation (#4803, `poolheap.rs`), fallback samplers (`descriptor/host.rs`), and `dlss.rs:136` update.
- **Not ported**: upstream VIrage benchmark tab (`select.dataset.benchField`) and `tests_launch.rs` test absent from Theseus.

## [2.0] - 2026-12-19

Wholesale merge of VODKA 0.8.0 (all crates renamed bogdy) on top of Theseus 1.8. Not a cherry-pick: the full 0.8.0 source tree (`crates/`, `apps/bogdy`, `crats/bogdy-overlay`, upstream 0.8.0 `shaders/replace`, `launcher/src/vram-model.json`, `locales/`).

### Added / Changed (0.8.0)
- CPU/VRAM pass: per-block descriptor RwLocks, batched promoted descriptor reads, StagedMemo/TransientTableCache/FlatBundleCache, per-slice mip masks, `texture_layout` 1024-shard cache, warm-start pipeline workers, directslab 4 MiB upload slabs, 120 FPS cap, adapter-aware VRAM model.
- AMD: AMD plain-branch rewrite for all AMD shaders, committed-triangle ray-query guard in translator and 13 replacement shaders (38 sites), 4 MiB RT slabs, RDNA 2/4 fixes.
- Ray tracing: `PINGPONG_EXCHANGE` now off by default (reflection ghosting fix), cube-array street lamps, waterfall/underwater fixes, hair shadow Wave32 locality, sun-shadow tile packing, local RT shadow sample allocation + shadow mask 32-lane handling (RX 9000 blocky shadows).
- Frame generation: openNR on RTX 40 with native 2x FG, RTX 50 native FG, INT8 path; NIS sharpening mode (`sharpen.rs` + `nis/`).
- Streamline/Reflex: `SL_REFLEX_SLEEP`, `FLIP_REBASE`, `FRAME_CATCH_UP`, `PRESENT_MAX_INFLIGHT`; submit-ahead order mutex (`queue.rs` `order`, `ThinBatch`, `on_worker`).
- 9000 local shadow blocky (rt_local_shadows) fixed by 0.8.0 shader+translator set; crash at relay/value-wait (`0xc0000005` at +0x23cf683) addressed by queue ordering + DRED collection in 0.8.0.
- Theseus glue kept: `Prepare` subcommand (launcher contract), NightFix per-profile settings (`VICTORY_NIGHTFIX_PROFILE`), `.bogdy-root` marker, vram-model under `launcher/src/`.

### Restored Theseus 1.x modules on the 0.8.0 base
- `bogdy-core`: `i18n.rs` (zh-CN/en/es catalogs, `locales/`), `switches.rs` (settings-file switch values), `build.rs` (locale catalog generation).
- `bogdy-gpu`: `antilag.rs` (AMD Radeon Anti-Lag 2: tick wait, present end-of-frame mark, line log), `nvapi.rs` (NVAPI CPU-visible VRAM), `cores.rs` (`BOGDY_CORE_THREADS`), `prof.rs` (`BOGDY_PROFILE`), `tdr.rs` (TdrLevel/TdrDelay log), `memory_saver.rs` (`BOGDY_MEMORY_SAVER=1|0|auto`, <=24 GiB default), `branding.rs` ("Theseus | GTA VI" window caption, "Theseus Studio" product name), `vendor::card_vendor` / `vendor::is_amd` helpers over the 0.8.0 host policy; host hooks: `ram_idle_ms` via memory saver, `tdr::log` on device create, `antilag::frame_rendered`/`line`, branded window caption in `make_window`.
- `bogdy-hle`: `settings/held.rs` Ultra holds wired into `applying` (`BOGDY_ULTRA_HOLDS=0` lifts all, per-setting switches lift one), `menu_hold.rs` (Bogdy Menu input hold, `BOGDY_MENU_HOLD=0`), `discord.rs` + `discord_presence.ps1` (Rich Presence helper), `joinwake.rs` (`BOGDY_JOIN_WAKE`), `speeddrop.rs` (`BOGDY_NO_SPEED_DROP`), `modules/bink.rs` (`VICTORY_SKIP_INTRO`), `prof`/`cores` hooks in `placement::title_thread` / `main_title_thread` / `CreateThread`, `engine_menu_open` export.
- `bogdy-shader`: `translation_format.rs` hash domain strings kept as `vodka translator sources/settings` and `vodka translation table` so the shipped 0.8.0 `translation/manifest.txt` validates (the wholesale rename to `bogdy ...` broke its signature check; `manifest_in_tree_parses` passes again).
- `bogdy-overlay`: F9 panel and F10 footer brand text "THESEUS".
- `apps/bogdy`: `menu_exports.rs` (`bogdy_engine_menu_open`, `bogdy_menu_hold`), `build.rs` exports (`/EXPORT:` on MSVC, `-Wl,--export-all-symbols` on GNU so D3D12SDKVersion/Path and the menu handshake are in the PE export table), engine version `2.0.0`.
- Not restored (their 1.x implementations depend on pre-0.8.0 internals rewritten upstream: hudless capture, FSR FG proxy, residency priority, copy heaps, empty-draw skip, mip-early upload, thin slow log, pad remap, DualSense USB-HID detail/Bluetooth haptics, dstorage prefetch, menu fov/zh overlays, shader `bary_gs`); 0.8.0 has its own implementations of the affected subsystems.
- Build: `cargo check --locked --profile amd --workspace` clean; tests: core 37/37, game 92/92, hle 583/583 (6 ignored), shader 302/302 + key tests 12/12. Engine built with `-C target-cpu=x86-64-v3`, debug sections stripped, sha256 `8bb70df0348ac56894b221db30f141eafe020f07475f8d83bd62fca0422a2c62`.

## [1.8] - 2026-12-19

Ported from vodka-rdna 1.4.2 (#349, #348) — "ABD" batch. C (LOOP_TAILS) not included.

### Added
- **RDNA 4 ray-query crash guard (#349)**: 12 AMD replacement shaders read `Committed*` hit data only behind `[branch] if (<hit>)` (306e8053 3592426e 36f04a4e 3adb6fc8 3d121c93 9ac4b1d1 a1b20bc4 a74a0746 aeb93e08 b58eb3ca be59cd59 f22a76fc); AMD variants kept (`AMD_VARIANT_NO_CAND_CAP` / `AMD_VARIANT_SHADOW_TILE_MERGE`). Upstream: 14/100 world loads lost on RX 9070 XT → 0/100.
- **Record pool 20,000 → 40,000 with a full-pool fallback (#349)**: `apps/bogdy/src/record_room.rs` (ported from vodka-rdna `apps/larp/src/record_room.rs`) grows the title's 48-byte x 20,000 record pool into the rest of its memory region right after the frame heaps are laid out, and turns a null record at its end into the record-for-none + thread-local memory instead of an access violation at title+0x4f3fc13. Switch `BOGDY_RECORD_POOL` (default 40000, 0 = title's pool). `bogdy_game::hooks::RecordRoom` table (same b99f876b build, offsets as upstream).
- **Ultra setting holds (#348, larp-more-better v0.6.3)**: `crates/bogdy-hle/src/settings/held.rs` — `rt_directional_shadows` held at Low (hair glows in sunlight), `global_illumination_quality` Ultra held at High (white fog outdoors), `tree_quality` / `imposter_quality` / `alpha_transmission` / `rt_local_shadows` held at the title's own (vanishing trees, coloured noise on faces, blocky lamp tiles), `tree_tessellation_enabled` off unless set. `BOGDY_ULTRA_HOLDS=0` lifts all; `BOGDY_RT_SUN_ABOVE_LOW`, `BOGDY_RT_GI_ULTRA`, `BOGDY_TREES_ABOVE_RETAIL`, `BOGDY_THIN_LIGHT_ABOVE_RETAIL`, `BOGDY_RT_LOCAL_SHADOWS_ABOVE_RETAIL` lift one each.

### Changed
- New switches registered in the warm-manifest runtime-only list (`pipeline/manifest.rs`) and `scripts/engine-switches.txt`.
- Rebuilt `Theseus-Engine.exe` with `-C target-cpu=x86-64-v3`, debug sections stripped (SHA-256 `d1f25ff7…3dc1`); rebuilt 12 DXIL + 10 `AMD_VARIANT_NO_CAND_CAP` variants copied into `shader-replace-amd`.

All notable changes to VIctory Bogdy. Credits for the programs this one is based on, and for every piece of
ported code, are in [NOTICE.md](NOTICE.md); their own history stays in their repositories and in this
repository's Git history.

## [1.7] - 2026-12-19

### Fixed
- Rebuilt with -C target-cpu=x86-64-v3 instead of 	arget-cpu=native: the 1.6 native (i7-12700KF / Alder Lake) build statically used AVX-VNNI (pdpwssd) and AVX-512, causing 0xC000001D (STATUS_ILLEGAL_INSTRUCTION, prepare exit -1073741795) on Zen 4 (Ryzen 5 7500F) and older CPUs.

## [2.4.0-vodka077-ownedslab] - 2026-12-19

### Changed
- VODKA 0.7.7 copy-slab rework: ownedslab.rs replaced with upstream (4 MiB producer-segregated copy slabs, slot reuse, GPU zero-fill via zero source, trim idle); host.rs got flush_slab_zeros called from copy_batch_send (zero-fills reused ranges before uploads, retire(dst) after submit) plus #[cfg(test)] slab_test_copy; env names BOGDY_COPY_SLAB_REUSE / BOGDY_COPY_SLAB_BINS / BOGDY_COPY_SLAB_BUDGET / BOGDY_COPY_SLAB / BOGDY_SHADOW_SLABS.

## [2.4.0-vodka077-heaps] - 2026-12-19

### Changed
- VODKA 0.7.7 VRAM wave production code merged for heaps.rs (Kind::CardGeometryTiles dedicated 16 MiB heaps, CARD_KINDS, SMALL_CARD_HEAP 32 MiB, system heaps min 64 MiB) and pager.rs (bounded refusal backoff, elastic shrink), keeping bogdy's own test modules (upstream tests depend on upstream-only Heap/POOLS/WARM_* internals).

## [2.4.0-vodka077-vram] - 2026-12-19

### Changed
- VODKA 0.7.7 VRAM wave: texheap compaction slack past budget (2 blocks when over budget), poolheap tiled alias via new alias_tiled_allowed (BOGDY_ALIAS_TILED opt-in on AMD), pieces::CHUNK pub(crate).
- Tried and reverted: heaps.rs / pager.rs (upstream tests depend on upstream-only internals).
- PGO build blocked: windows-gnu has no profiler_builtins; -Zbuild-std core fails; no MSVC linker/SDK.

## [2.4.0-vrdna257] - 2026-12-19

### Added
- Merged vodka-rdna PR #257 (early mip recording) cleanly: `host/mip_early.rs` (new), `host.rs`, `mips.rs`, env `BOGDY_MIP_EARLY=1` (default off), manifest switch list updated; tests adapted to `mips::take() -> (Vec<Op>, Ticket)`.
## [2.4.0-vodka077-partial] - 2026-12-19

### Changed
- Merged the conflict-free parts of VODKA v0.7.7 Wave 1-3 into `bogdy-gpu`: `sparse.rs` (pressure-adaptive 0.5 s idle unmap), `queues.rs` (`split_async_prelude`, recent-compute gate), `shadow.rs` + `ownedslab.rs` (`owned_buffer`).
- Build with `-C target-cpu=native` (i7-12700KF; AVX2/FMA/BMI2, no AVX-512).
## [2.4.0-jaxe1218] - 2026-12-19

### Changed
- Shader translation: `live_edges` state dedup is a subset lookup (`not_covered`) instead of a scan over every state seen (Jaxe 2026.12.18.5), and a round's failing phis are retried all at once (`Stop::RetryAll`) instead of one per attempt.
- `BOGDY_LOOP_FOLD` (new): `0`/`off` off, `all`/`1` every program, unset only non-pixel programs with an `s_barrier`. Loops closed by jumps fold their iteration limit into a way out (`fold_limits`, Jaxe 2026.12.18.5), so a lane stopped at the limit no longer leaves the program from inside the loop and strands the group at a barrier behind it (compute/mesh GPU resets); also lowers VGPR use where the loops were not folded.
- `BOGDY_HEAP_NONUNIFORM` default host list now includes the decal program `3e28ebd6128bd351` on every AMD vendor, not only RDNA 2 (Jaxe 2026.12.18.7 damage-effect fix).
## [2.4.0-rthold] - 2026-12-16

### Fixed
- Radeon first-world-frame GPU hangs (`0x887A0006`): `BOGDY_RT_HOLD_FRAMES` holds ray-tracing
  dispatches for the first 60 frames after world entry and after loading screens (default 60 on
  Radeon, 0 elsewhere; runtime-only, so the pipeline cache is not rebuilt). Ported from
  VGLALALA/vodka-rdna `aa1e59c` via upstream skuza-oss/vodka PR #3063.

## [2.2.0] - 2026-12-13

### Added
- AMD FidelityFX frame generation through a swap chain proxy (`BOGDY_FSR_FG_PROXY`), with its generated pictures
  counted in the performance overlay.
- Selective AMD pipeline startup that reuses the cached draw history.
- Engine Discord Rich Presence with its F10 row, and an option to skip the boot video (`VICTORY_SKIP_INTRO`).
- Ray tracing choice from the launcher accepted by the PLAY and PREPARE scripts.

### Changed
- Performance ports from other GPL-3.0 projects (listed in NOTICE.md) for pipeline waits, streaming and uploads.
- Source comments credit ported code through NOTICE.md; old alternative environment variable names were removed
  (only the `BOGDY_*` names are read).
- The source tree no longer carries the inherited launcher, Linux scripts, installer and mirror scripts; CI runs
  the Windows `cargo test` suite.
