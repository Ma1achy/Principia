//! xtask's tests that run in an ordinary shard, as one test binary: one module per file beside this one, so the package
//! links one executable for them rather than one per file. `Cargo.toml` sets `autotests = false` and names the test
//! binaries; `layout` fails naming any file under `tests/` that no binary reaches. A test that needs a process of its
//! own is a separate binary, and `Cargo.toml` says why beside each.
//!
//! A test that re-runs the test binary by name (`lint_no_alloc`, `lint_compute_pipelines`, `lint_wgsl_rules`) builds the
//! name from `module_path!()`: libtest filters on the path from this root.

// Shared by several modules, so each is loaded once here: a file loaded as two modules is a lint error.
#[path = "../../crates/validation/tests/support/scratch.rs"]
mod scratch;
#[path = "support/stand_in.rs"]
#[allow(dead_code)]
mod stand_in_support;

mod bench;
mod ci_caches;
mod ci_gpu_kernel;
#[cfg(unix)]
mod ci_mesa_shaders;
mod ci_win_mtimes;
mod ci_win_no_wsl;
mod ci_win_retry;
mod ci_wsl_cache;
mod ci_wsl_route;
mod codegen;
mod compass_golden;
mod contain;
mod controls_partition;
mod gate_flags;
mod gate_replication_command;
mod golden_coords;
mod golden_harness;
mod golden_repro;
mod indev_workflows;
mod kernel_cache;
mod lint_builtin;
mod lint_compute_pipelines;
mod lint_constants;
mod lint_constants_mutants;
mod lint_membrane;
mod lint_no_alloc;
mod lint_wgsl;
mod lint_wgsl_baked;
mod lint_wgsl_bits;
mod lint_wgsl_chart_position;
mod lint_wgsl_context_occupant;
mod lint_wgsl_ctx_occupant;
mod lint_wgsl_debug_views;
mod lint_wgsl_eval;
mod lint_wgsl_float;
mod lint_wgsl_lib;
mod lint_wgsl_occupant;
mod lint_wgsl_occupant_rules;
mod lint_wgsl_rules;
mod lint_wgsl_views;
mod naga_validate;
mod paths;
mod scratch_guard;
mod shards;
mod stand_in;
mod unexpected_cfgs;
mod web_membrane;
mod web_skeleton_coi;
mod web_skeleton_fallback;
mod win_contain;
mod wsl;
mod wsl_mask;

mod layout {
    use std::collections::BTreeSet;
    use std::path::Path;
    use validation::negative_control;

    /// The root files that declare modules; every other `tests/*.rs` file is a `[[test]]` target of its own.
    const ROOTS: [&str; 1] = ["cpu.rs"];

    /// Each `tests/*.rs` file's stem is a module of a root file, or a `[[test]]` target of its own named in
    /// `Cargo.toml`. A file none reaches compiles into nothing, and its tests stop running without a word.
    fn orphans(dir: &Path, roots: &[String], manifest: &str) -> Vec<String> {
        let declared: BTreeSet<String> = roots
            .iter()
            .flat_map(|text| text.lines())
            .filter_map(|l| l.trim().strip_prefix("mod ")?.strip_suffix(';'))
            .map(str::to_owned)
            .collect();
        let mut out = Vec::new();
        for entry in std::fs::read_dir(dir).expect("the tests folder") {
            let path = entry.expect("an entry").path();
            if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            let stem = path.file_stem().and_then(|s| s.to_str()).expect("a name");
            let target = manifest.contains(&format!("path = \"tests/{stem}.rs\""));
            if !target && !declared.contains(stem) {
                out.push(stem.to_owned());
            }
        }
        out.sort();
        out
    }

    fn check_no_orphans(roots: &[String]) {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
        let manifest =
            std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"))
                .expect("the manifest");
        let found = orphans(&dir, roots, &manifest);
        assert!(
            found.is_empty(),
            "test files no binary reaches, so their tests never run: {found:?}"
        );
    }

    fn roots() -> Vec<String> {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
        ROOTS
            .iter()
            .map(|name| std::fs::read_to_string(dir.join(name)).expect("a root file"))
            .collect()
    }

    #[test]
    fn every_test_file_is_in_a_binary() {
        check_no_orphans(&roots());
    }

    negative_control!(
        every_test_file_is_in_a_binary,
        "root files that declare no module leave every file unreached",
        expected = "test files no binary reaches",
        check_no_orphans(&[String::new()])
    );
}
