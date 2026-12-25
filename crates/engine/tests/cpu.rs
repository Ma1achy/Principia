//! engine's tests that run in an ordinary shard, as one test binary: one module per file beside this one, so the
//! crate links one executable for them rather than one per file. `Cargo.toml` sets `autotests = false` and names the
//! test binaries; `layout` fails naming any file under `tests/` that no binary reaches. The suites that need a process
//! of their own are separate binaries: `gpu_kernel` (needs the GPU kernel build, so CI runs it in its own job),
//! `builtin_trig_gpu` (runs on every pull request's GPU, no kernel build), `goldens` (a bless run rewrites only its
//! files), `measurements` (long and `#[ignore]`d runs, with their own commands) and `validated_chart` (spawns cargo).

// Shared by several modules, so each is loaded once here: a file loaded as two modules is a lint error.
#[allow(dead_code)]
mod blend_pairs;
mod path_shim;
mod path_support;
#[allow(dead_code)]
mod saturated;

mod backwards_table;
mod backwards_table_blend_place;
mod backwards_table_depth;
mod backwards_table_extended;
mod baked_cap;
mod blast_radius;
mod blend_chart;
mod bringup;
mod builtins_as_yours;
mod canon_dispatch;
mod chart_class;
mod chart_path_consolidate;
mod chart_position_choice;
mod chart_position_mark;
mod chart_record;
mod chart_slice_uv;
mod chart_validate;
mod chazy_fields;
mod collision_radius;
mod composed_decode_encode;
mod compute_ic_state;
mod constraint_axis_refused;
mod curved_view;
mod custom_duplicate;
mod decode_dispatch;
mod decode_saturated_beta;
mod domain_skip;
mod edge_clamp;
mod edge_clamp_floor;
mod edge_composed;
mod edge_kinds_count_nav_key;
mod edge_saturate;
mod edge_saturate_simplex;
mod edge_unfold;
mod edge_wrap;
mod embed_payload;
mod encode_dispatch;
mod energy_axis_mapping;
mod escape_record;
mod evict;
mod export;
mod export_index_base;
mod f_col;
mod field;
mod field_legend;
mod field_ramp_node;
mod field_source;
mod fixed_k_chart;
mod fixtures;
mod forward_table_builder;
mod fragment_table_route_morph;
mod ftle_chart_independent;
mod general_numerical_solve;
mod graph_opens;
mod hold_class;
mod hold_encode;
mod horizon_playhead;
mod inspector;
mod inspector_routing;
mod inspector_traces;
mod interval_steps;
mod invariant_second_sheet_mc;
mod keys;
mod legend_chart_position;
mod legend_drawn;
mod line_traces;
mod link_params_lookup;
mod lock;
mod lock_moves_no_view;
mod lookup;
mod map_modes;
mod marcher;
mod measured_range;
mod membrane;
mod memory_estimate;
mod memory_pressure;
mod nav;
mod navigation;
mod node_description;
mod node_needs;
mod node_registry;
mod numerical_branch_seam;
mod occupant_with_values;
mod one_d_chart;
mod outcome_palette_source;
mod outside_sources;
mod path_object;
mod picking;
mod place_routes;
mod points_of_interest_maths;
mod pool;
mod prebake;
mod precision_ring;
mod preset_addressing_gpu;
mod preset_library;
mod preset_paper_coords;
mod presets;
mod prim_full_order;
mod prim_rejected;
mod prim_round_trip;
mod producer;
mod r_coll_floor;
mod region_d_native;
mod region_d_variant;
mod region_d_velocity_presets;
mod registry;
mod richer_params;
mod rk45;
mod scattering_chart;
mod shape_divergence;
mod side_ratio_plane;
mod sim_uniforms;
mod site_blend_presets;
mod slope_tier_declared;
mod stain;
mod stain_always_renderable;
mod stain_layout;
mod standing;
mod statistic_measure;
mod stop_option;
mod structural;
mod supersample;
mod symmetry_filter;
mod sync_quantum;
mod synthetic;
mod tier_table;
mod time_coordinate;
mod trajectory_interface;
mod trajectory_interface_integrator;
mod transport;
mod virial_descriptor;
mod warps_authoring;
mod well_posedness;
mod your_shaders;

mod layout {
    use std::collections::BTreeSet;
    use std::path::Path;
    use validation::negative_control;

    /// The binaries whose root declares modules, and the stems of the files that are a `[[test]]` target themselves.
    const ROOTS: [&str; 5] = [
        "cpu.rs",
        "gpu_kernel.rs",
        "goldens.rs",
        "measurements.rs",
        "validated_chart.rs",
    ];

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
