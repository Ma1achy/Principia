//! render's tests that need no GPU, as one test binary: one module per file beside this one, so the crate links one
//! executable for them rather than one per file. `Cargo.toml` sets `autotests = false` and names the test binaries;
//! `layout` fails naming any file under `tests/` that no binary reaches. Tests that must run in a process of their own
//! are separate binaries: `pipeline_teardown` (re-runs itself and kills its children by signal) and
//! `other_peoples_shaders` (the allowance gate is process-wide state).

// Shared by several modules, so it is loaded once here: a file loaded as two modules is a lint error.
#[path = "support/print_fixtures.rs"]
#[allow(dead_code)]
mod print_fixtures;

mod chart_position;
mod chart_position_legend;
mod chart_position_slot;
mod chart_words;
mod chart_z_quad_local;
mod custom_node_fallback;
mod declared_code;
mod embed_hybrid;
mod embed_payload;
mod embed_record;
mod embed_survives;
mod embed_tiers;
mod embed_tiled;
mod field_kinds;
mod field_source;
mod ftle_views_state_provisional;
mod keyed_by_code;
mod loop_bound;
mod lut_sphere;
mod node_declarations;
mod node_guide;
mod node_needs;
mod node_registry;
mod not_yet_grey;
mod outcome_palette_source;
mod physics_sites;
mod preset_load;
mod print_graph_model;
mod print_port_types;
mod print_registry_check;
mod print_registry_entries;
mod read_side_shape;
mod registry;
mod registry_scan;
mod roundtrip_preset;
mod runtime_wgsl;
mod shape_n_unchanged;
mod state_map_default;

mod layout {
    use std::collections::BTreeSet;
    use std::path::Path;
    use validation::negative_control;

    /// Each `tests/*.rs` file's stem is a module of `cpu.rs` or `gpu.rs`, or a `[[test]]` target of its own named in
    /// `Cargo.toml`. A file none reaches compiles into nothing, and its tests stop running without a word.
    fn orphans(dir: &Path, cpu: &str, gpu: &str, manifest: &str) -> Vec<String> {
        let declared = |text: &str| -> BTreeSet<String> {
            text.lines()
                .filter_map(|l| l.trim().strip_prefix("mod ")?.strip_suffix(';'))
                .map(str::to_owned)
                .collect()
        };
        let (cpu, gpu) = (declared(cpu), declared(gpu));
        let mut out = Vec::new();
        for entry in std::fs::read_dir(dir).expect("the tests folder") {
            let path = entry.expect("an entry").path();
            if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            let stem = path.file_stem().and_then(|s| s.to_str()).expect("a name");
            let target = manifest.contains(&format!("path = \"tests/{stem}.rs\""));
            if !target && !cpu.contains(stem) && !gpu.contains(stem) {
                out.push(stem.to_owned());
            }
        }
        out
    }

    fn check_no_orphans(cpu: &str) {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).expect("a test file");
        let manifest =
            std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"))
                .expect("the manifest");
        let found = orphans(&dir, cpu, &read("gpu.rs"), &manifest);
        assert!(
            found.is_empty(),
            "test files no binary reaches, so their tests never run: {found:?}"
        );
    }

    #[test]
    fn every_test_file_is_in_a_binary() {
        check_no_orphans(
            &std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/cpu.rs"))
                .expect("cpu.rs"),
        );
    }

    negative_control!(
        every_test_file_is_in_a_binary,
        "a cpu.rs that declares no module leaves every file unreached",
        expected = "test files no binary reaches",
        check_no_orphans("")
    );
}
