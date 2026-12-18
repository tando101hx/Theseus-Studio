# Changelog

All notable changes to VIctory Bogdy. Credits for the programs this one is based on, and for every piece of
ported code, are in [NOTICE.md](NOTICE.md); their own history stays in their repositories and in this
repository's Git history.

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
