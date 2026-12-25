//! kernel's tests that open no GPU device, as one test binary: one module per file beside this one, so the crate links
//! one executable for them rather than one per file. `Cargo.toml` sets `autotests = false` and names the test
//! binaries; `layout` fails naming any file under `tests/` that no binary reaches. The tests that open a device are
//! `gpu.rs`. A test that must run in a process of its own would be a separate `[[test]]`; none is today (the tests
//! that run cargo or rustc put each child in a process group of its own, `validation::spawn`).
//!
//! A test that writes files takes its folder from `validation::scratch_path!`: modules run in parallel in this one
//! process, so a fixed folder name would be shared.

// Shared by several modules, so each is loaded once here (a file loaded as two modules is a lint error); modules reach them as `crate::<name>`.
mod decode_support;
mod failure_support;
mod hold_support;
use loop_seams::march_support;

mod arctan;
mod arctan_parts;
mod az;
mod benettin;
mod beta_case;
mod branch_forms;
mod branch_read;
mod bringup;
mod budget;
mod burrau;
mod burrau_acute;
mod canon;
mod chart_invariant;
mod chart_latent;
mod chazy;
mod chazy_fields;
mod chazy_latch;
mod circle;
mod closed_inverse_round_trip;
mod collision;
mod collision_floor;
mod cross_chart_consistency;
mod crossing;
mod decode_blocks;
mod decode_join;
mod decode_totality;
mod descriptor_poles;
mod discipline_lint;
mod displacement_shadow;
mod dtau_mode;
mod encode_burrau;
mod encode_by_kind;
mod encode_core;
mod energy_axes;
mod energy_named;
mod energy_norm;
mod escape;
mod escape_live;
mod escape_not_transient;
mod escape_rule;
mod exp_map_system_image;
mod exp_map_targets;
mod exponential_sinc;
mod f32_band_label;
mod failure;
mod fragment_entries;
mod fragment_words;
mod gallery_sweep;
mod golden_anchors;
mod heggie;
mod heggie_seam;
mod heggie_system;
mod hold_lz;
mod hold_outcomes;
mod hold_rank;
mod hold_stage_bits;
mod ic_descriptor;
mod ingest;
mod invariant_construction;
mod invariant_second_sheet;
mod invariant_sheet_state;
mod joint_step;
mod last_symbol_gate;
mod latch;
mod link_params;
mod link_params_charts;
mod link_swap;
mod links;
mod lock_solver_core;
mod logh;
mod logh_seam;
mod loop_seams;
mod mass_mixed;
mod mirror_step_removed;
mod monitor;
mod monitor_failed_detail;
mod nav_stop;
mod nsub;
mod occupant;
mod pair_definitions;
mod parity_tiers;
mod payload_layout;
mod payload_pack;
mod payload_purity;
mod payload_real;
mod payload_sizes;
mod physics;
mod place_leaving_rule;
mod place_routes;
mod readout;
mod real_pinned_bits;
mod region_d_plane;
mod regularisation;
mod rho_angle_config;
mod roundtrip;
mod seed;
mod shape_live;
mod shape_projection;
mod shape_sphere;
mod side_ratio;
mod single_source;
mod slope_tiers;
mod stage_decode;
mod sync_quantum;
mod tanh_sat;
mod terminal;
mod theta;
mod toolchain_native;
mod transcendental_pin;
mod trig;
mod uv_ic_space;
mod virial_floor;
mod warps_and_pair_maps;
mod welford;
mod word_buffer;

mod catalogue_views;

mod layout {
    use std::collections::BTreeSet;
    use std::path::Path;
    use validation::negative_control;

    /// Each `tests/*.rs` file's stem is a module of `cpu.rs` or `gpu.rs`, or a `[[test]]` target named in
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
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let is_module_dir = path.is_dir() && path.join("mod.rs").is_file();
            if !is_module_dir && path.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            let target = manifest.contains(&format!("path = \"tests/{stem}.rs\""));
            if !target && !cpu.contains(stem) && !gpu.contains(stem) {
                out.push(stem.to_owned());
            }
        }
        out
    }

    fn check_no_orphans(cpu: &str) {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let dir = root.join("tests");
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).expect("a test file");
        let manifest = std::fs::read_to_string(root.join("Cargo.toml")).expect("the manifest");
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
