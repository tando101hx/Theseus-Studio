//! Xbox Series shaders to host shaders.
//!
//! An Xbox Series shader is a standard DXBC container ([`dxbc`]). Its `DXIL`
//! part ([`dxil`]) may carry Xbox additions around the LLVM bitcode: an
//! `XDAT` table before it indexing blobs after it, among them `xbop`
//! (compiler options) and the zlib-compressed GFX10 code. The bitcode may use
//! console-only intrinsics, so the GFX10 code is translated in general.

pub mod bvh;
pub mod dxbc;
pub mod dxil;
pub mod emit;
pub mod gfx10;
pub mod io;
pub mod ir;
pub mod native;
pub mod resource;
pub mod spill;
pub mod structure;
pub mod wide_tiles;

pub use dxbc::{Container, FourCC, Part};
pub use dxil::{DxilProgram, ShaderKind, XboxExtras};
pub use native::{
    HwStage, NativeProgram, ResourceType, RootParam, RootType, UsedResource, native_programs,
};

// Adapted from hodenbaer's #1505 (bbc4959765855a2c1938f800e5d4c37eae6aa3af).
/// Pipeline workers catch translation panics and reuse the thread. Restore
/// each temporary mode on unwind too, before another shader can inherit it.
fn with_translation_setting<T: Copy + 'static, R>(
    key: &'static std::thread::LocalKey<std::cell::Cell<T>>,
    value: T,
    f: impl FnOnce() -> R,
) -> R {
    struct Restore<'a, T: Copy>(&'a std::cell::Cell<T>, T);
    impl<T: Copy> Drop for Restore<'_, T> {
        fn drop(&mut self) {
            self.0.set(self.1);
        }
    }

    key.with(|cell| {
        let _restore = Restore(cell, cell.replace(value));
        f()
    })
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ShaderError {
    #[error("not a DXBC container")]
    NotDxbc,
    #[error("malformed shader: {0}")]
    Malformed(&'static str),
    #[error("GFX10 code at {offset:#x}: {reason}")]
    Isa { offset: usize, reason: &'static str },
    /// Valid code the translator cannot handle yet: an opcode name or a construct.
    #[error("GFX10 code at {offset:#x}: {what} is not supported")]
    Unsupported { offset: usize, what: &'static str },
}

/// The translator's own sources, by which translations kept on disk tell
/// whether this translator made them (`bogdy-gpu` `shader_cache`): a
/// rebuild that changed no file here keeps them (the fork bogdy-amd,
/// 4436f8f1). Every source file of the crate but the data files of the
/// rules by hash (`emit/by_hash/*.rs` and `emit/sites/table.rs`, the
/// tables read by the code of `emit::by_hash` and `emit::sites`): each
/// translation is kept by what of them applies to its program instead
/// ([`emit::rules_for`]).
pub fn sources() -> &'static [&'static str] {
    &[
        include_str!("bvh.rs"),
        include_str!("dxbc.rs"),
        include_str!("dxil.rs"),
        include_str!("emit/abi.rs"),
        include_str!("emit/alike.rs"),
        include_str!("emit/bitcode.rs"),
        include_str!("emit/bitcode/loops.rs"),
        include_str!("emit/bitcode/opt.rs"),
        include_str!("emit/bitcode/opt/amd_branches.rs"),
        include_str!("emit/bitcode/opt/guarded.rs"),
        include_str!("emit/bitcode/opt/values.rs"),
        include_str!("emit/bitcode/opt/values/audit.rs"),
        // A single-wave compute group with a divergent loop barrier can need
        // lane pairs even without an entry in the rules by hash.
        include_str!("emit/bitcode/pairs.rs"),
        include_str!("emit/by_hash.rs"),
        include_str!("emit/container.rs"),
        include_str!("emit/counted.rs"),
        include_str!("emit/f16native.rs"),
        include_str!("emit/halves.rs"),
        include_str!("emit/host.rs"),
        include_str!("emit/interphigh.rs"),
        include_str!("emit/intersect.rs"),
        include_str!("emit/key.rs"),
        include_str!("emit/lower.rs"),
        include_str!("emit/made.rs"),
        include_str!("emit/meshcounts.rs"),
        include_str!("emit/meshexact.rs"),
        include_str!("emit/mod.rs"),
        include_str!("emit/own_bits.rs"),
        include_str!("emit/postfx.rs"),
        include_str!("emit/rect.rs"),
        include_str!("emit/rayquery.rs"),
        include_str!("emit/sampler.rs"),
        include_str!("emit/shader.rs"),
        include_str!("emit/shader/nonuniform.rs"),
        include_str!("emit/sites.rs"),
        include_str!("emit/threading.rs"),
        include_str!("emit/validator.rs"),
        include_str!("emit/wave.rs"),
        include_str!("gfx10/fields.rs"),
        include_str!("gfx10/mod.rs"),
        include_str!("gfx10/opcodes.rs"),
        include_str!("gfx10/sp3.rs"),
        include_str!("io.rs"),
        include_str!("ir.rs"),
        include_str!("lib.rs"),
        include_str!("native.rs"),
        include_str!("resource.rs"),
        include_str!("spill.rs"),
        include_str!("structure.rs"),
        include_str!("wide_tiles.rs"),
    ]
}

/// The switches the translation of a shader reads (`BOGDY_...`): part of
/// what a kept translation was made with. The screen effect options
/// (`BOGDY_DEPTH_OF_FIELD`, `BOGDY_VIGNETTE`, `BOGDY_DARK_EDGES` and their `F10`
/// rows) are not among them: the translator reads none of them, `bogdy-gpu`'s
/// `shader_cache` takes them from the settings and keys only the programs they change
/// ([`emit::with_postfx_strips`]). Both caches include the effective
/// [`emit::shader_opt`] mask directly, so `BOGDY_AMD_FAST_FP` changes their
/// keys through the raw override as well as the effective mask.
pub const SWITCHES: &[&str] = &[
    "BOGDY_ABI_WIDE_LOADS",
    "BOGDY_ADA_FEEDBACK",
    "BOGDY_BINDLESS_WIDE",
    "BOGDY_BOUNDED_ROOT_BYTES",
    "BOGDY_BUNDLE_TABLE_SRVS",
    "BOGDY_BVH_FENCES",
    "BOGDY_CLASSIFIER_UINT",
    "BOGDY_COHERENT_VIEWS",
    "BOGDY_EARLY_DEPTH_RECOVER",
    "BOGDY_EXACT_VIEW_ID",
    "BOGDY_EXEC_CLEANUP",
    "BOGDY_EXEC_EDGES",
    "BOGDY_F16_NATIVE",
    "BOGDY_FORWARD_RAW_LANES",
    "BOGDY_GFX_REG_OPT",
    "BOGDY_HALF_INDEX",
    "BOGDY_HEAP_FIRST_LANE",
    "BOGDY_HEAP_NONUNIFORM",
    "BOGDY_INPUT_CASTS",
    "BOGDY_INTERP_HIGH_HALF",
    "BOGDY_JOINED_TABLES",
    "BOGDY_JOIN_EDGES",
    "BOGDY_LIGHTING_GATES",
    "BOGDY_LOCAL_INPUTS",
    "BOGDY_LOCAL_LANE_READS",
    "BOGDY_LOOP_EXIT",
    "BOGDY_LOOP_LIGHTING_GATES",
    "BOGDY_LOOP_REPORT",
    "BOGDY_LOOP_SHAPE",
    "BOGDY_LOOP_SHAPE_DEMOTE",
    "BOGDY_LOOP_SHAPE_OFF",
    "BOGDY_MATERIAL_READS",
    "BOGDY_MESH_EDGE_FLAGS",
    "BOGDY_MESH_EXACT",
    "BOGDY_MESH_THREAD_BOUNDS",
    "BOGDY_NEXTGEN_CODEGEN",
    "BOGDY_NO_LIVE_QUADS",
    "BOGDY_PACKED_SHIFTS",
    "BOGDY_PAIRED_SHADOWS",
    "BOGDY_PINGPONG_EXCHANGE",
    "BOGDY_PIXEL_WAVE_SKIP",
    "BOGDY_PLAIN_INTS",
    "BOGDY_PROMOTED_CBV_SHIFT",
    "BOGDY_PROMOTE_BINDINGS",
    "BOGDY_PROMOTE_CBVS",
    "BOGDY_PROMOTE_SAMPLERS",
    "BOGDY_PROMOTE_SRVS",
    "BOGDY_PROMOTE_TABLE_SRVS",
    "BOGDY_PROMOTE_TABLE_UAVS",
    "BOGDY_REMATERIALIZE",
    "BOGDY_ROOT_BUDGET_GUARD",
    "BOGDY_SCHED_LOADS",
    "BOGDY_SHADER_LOOP_LIMIT",
    "BOGDY_SHADER_OPT",
    "BOGDY_SHADOW_CS_RELIEF",
    "BOGDY_STAGE_WEIGHTS",
    "BOGDY_UNIFIED_ABI_PLANNER",
    "BOGDY_UNIFORM_FIRST_LANE",
    "BOGDY_WAVE32_INTRINSICS",
    "BOGDY_WAVE_FAST_SKIP",
    "BOGDY_WAVE_UNIFORM_OPT",
];

/// Keep the paired-code allocator fallback and the three paired shadow routes
/// independently reversible via `BOGDY_PAIRED_SHADOWS=0` (adapted from
/// @frizzynero / nerofrizzy/Whiskey v0.1.1).
pub(crate) fn paired_shadows() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| {
        !std::env::var("BOGDY_PAIRED_SHADOWS")
            .is_ok_and(|s| matches!(s.trim().to_ascii_lowercase().as_str(), "0" | "false" | "off"))
    })
}

#[cfg(test)]
mod sources_completeness_tests {
    use std::path::{Path, PathBuf};

    fn collect_rs(dir: &Path, root: &Path, out: &mut Vec<String>) {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.path())
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                collect_rs(&path, root, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let rel = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.push(rel);
            }
        }
    }

    #[test]
    fn sources_includes_emit_abi_and_every_non_table_translator_file() {
        let src_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        collect_rs(&src_root, &src_root, &mut files);
        let listed = super::sources();
        // Explicitly verify the new promoted-ABI planner is hashed into shader cache keys.
        let abi_src = std::fs::read_to_string(src_root.join("emit/abi.rs")).unwrap();
        assert!(
            listed.iter().any(|&s| s == abi_src),
            "bogdy_shader::sources() must include emit/abi.rs"
        );
        for rel in files {
            // Excluded per sources() contract: per-hash rule tables and test-only files.
            if rel.starts_with("emit/by_hash/")
                || rel == "emit/sites/table.rs"
                || rel.ends_with("_tests.rs")
                // rr-raw:begin
                || rel.ends_with("/rr_raw.rs")
                // rr-raw:end
                || rel.ends_with("/tests.rs")
            {
                continue;
            }
            let content = std::fs::read_to_string(src_root.join(&rel)).unwrap();
            assert!(
                listed.iter().any(|&s| s == content),
                "bogdy_shader::sources() is missing {rel}"
            );
        }
    }
}
