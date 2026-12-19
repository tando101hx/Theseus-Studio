# Changelog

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
