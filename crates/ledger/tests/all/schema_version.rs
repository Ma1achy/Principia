//! The payload schema version, the content hash of the ledger (R-36, R-63; dd_generation_root §5 test 7, §6): one
//! ledger row, one continuation-table entry, one code assignment (R-22's pair map, payload §2's `state` codes and
//! `detail` meanings, payload §3's symbol codes) or one `QuadReduction` member changes it; the unchanged ledger gives the
//! same version on every run, in any source order; the emitted `PAYLOAD_SCHEMA_VERSION` equals the computed hash
//! (REQ-GEN-008). A hashed register entry's value, type or class changes it, its citation does not, and a register
//! entry that does not decide stored bits leaves it unchanged (dd_generation_root §3.8, "The hash"; REQ-SYS-063,
//! R-251). The `provisional` mark and its gate are not hashed: marking or unmarking a hashed entry leaves the version,
//! and changing a marked entry's value changes it (R-427; REQ-SYS-081; `constants_provisional_*`).

use std::collections::HashSet;
use std::path::Path;

use ledger::constants::{Admissibility, Citation, ConstantBuilder, Value, REGISTER};
use ledger::gen;
use ledger::layout;
use ledger::payload::{self, ReductionMember};
use ledger::schema::{
    Bound, Consumer, Entry, FieldType, Location, Overflow, Provenance, Scale, Span, Storage,
    Struct, Word,
};
use ledger::version::{fnv1a64, schema_version, Hashed, STORED_BITS};
use validation::negative_control;

/// The payload ledger, owned, so a test can edit one part of it.
struct Owned {
    words: Vec<Word>,
    entries: Vec<Entry>,
    structs: Vec<Struct>,
    quad_reduction: Vec<ReductionMember>,
    register: Vec<ConstantBuilder>,
}

impl Owned {
    fn new() -> Self {
        let ledger = layout();
        Owned {
            words: ledger.words.clone(),
            entries: gen::validate(&ledger).expect("the payload ledger validates"),
            structs: payload::structs(),
            quad_reduction: payload::QUAD_REDUCTION.to_vec(),
            register: REGISTER.to_vec(),
        }
    }

    /// Its [`Hashed`], with payload §3's continuation table.
    fn hashed(&self) -> Hashed<'_> {
        Hashed {
            quad_reduction: &self.quad_reduction,
            register: &self.register,
            ..Hashed::payload(&self.words, &self.entries, &self.structs)
        }
    }
}

fn version(h: &Hashed) -> u64 {
    schema_version(h).expect("the schema version is computed")
}

/// The version of the unedited payload ledger.
fn base() -> u64 {
    version(&Owned::new().hashed())
}

/// `edited`'s version differs from the unedited ledger's.
fn check_changes(edited: &Hashed) {
    assert_ne!(version(edited), base(), "the schema version did not change");
}

/// `edited`'s version equals the unedited ledger's.
fn check_unchanged(edited: &Hashed) {
    assert_eq!(version(edited), base(), "the schema version changed");
}

/// The payload ledger with the hashed register entry `fgw_capacity` replaced by `edit` of it.
fn with_capacity(edit: impl FnOnce(ConstantBuilder) -> ConstantBuilder) -> Owned {
    let mut o = Owned::new();
    let k = o
        .register
        .iter_mut()
        .find(|k| k.name == "fgw_capacity")
        .expect("the register holds fgw_capacity");
    *k = edit(*k);
    o
}

/// A register entry that decides no stored bit: a render constant the lint brings into the register (§3.8).
const RENDER_KNOB: ConstantBuilder = ConstantBuilder {
    name: "fx_render_knob",
    value: Some(Value::Exact(0.5)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Corpus {
        file: "docs/contracts/principia_render_contract.md",
        section: "fixture",
    }),
    relative_basis: None,
    provisional: None,
};

// --- REQ-GEN-008: the ledger, the continuation table, stability, the emitted constant -------------------------------

/// Flipping one bit offset: the first `Packed` entry in source order, moved one bit.
fn one_row_moved() -> Owned {
    let mut o = Owned::new();
    let e = o
        .entries
        .iter_mut()
        .find(|e| matches!(e.location, Location::Packed { .. }))
        .expect("the ledger has a packed entry");
    if let Location::Packed { offset, .. } = &mut e.location {
        *offset ^= 1;
    }
    o
}

#[test]
fn schema_version_changes_with_one_ledger_row() {
    check_changes(&one_row_moved().hashed());
}

negative_control!(
    schema_version_changes_with_one_ledger_row,
    "the unedited ledger has the base version, so the change check must fail on it",
    expected = "the schema version did not change",
    check_changes(&Owned::new().hashed())
);

#[test]
fn schema_version_changes_with_one_struct_member() {
    let mut o = Owned::new();
    o.structs[0].members[0].storage = Storage::U32x4;
    check_changes(&o.hashed());
}

negative_control!(
    schema_version_changes_with_one_struct_member,
    "the unedited structs have the base version, so the change check must fail on them",
    expected = "the schema version did not change",
    check_changes(&Owned::new().hashed())
);

#[test]
fn schema_version_changes_with_one_quad_reduction_member() {
    let mut o = Owned::new();
    o.quad_reduction[0].ty = Some("u16");
    check_changes(&o.hashed());
}

negative_control!(
    schema_version_changes_with_one_quad_reduction_member,
    "the unedited member list has the base version, so the change check must fail on it",
    expected = "the schema version did not change",
    check_changes(&Owned::new().hashed())
);

/// Each continuation-table cell of `h` edited alone: every one changes the version.
fn check_each_cell_changes(h: Hashed) {
    for i in 0..4 {
        let mut e = h;
        e.inverse[i] ^= 1;
        check_changes(&e);
    }
    for d in 0..3 {
        for s in 0..4 {
            let mut e = h;
            e.cont_symbol[d][s] ^= 1;
            check_changes(&e);
            let mut e = h;
            e.predecessor_symbol[d][s] ^= 1;
            check_changes(&e);
        }
    }
    for p in 0..4 {
        for n in 0..4 {
            let mut e = h;
            e.continuation_index[p][n] ^= 1;
            check_changes(&e);
        }
    }
}

#[test]
fn schema_version_changes_with_one_continuation_table_entry() {
    check_each_cell_changes(Owned::new().hashed());
}

negative_control!(
    schema_version_changes_with_one_continuation_table_entry,
    "an edit undone by a second edit restores the base version, so the change check must fail on it",
    expected = "the schema version did not change",
    {
        let o = Owned::new();
        let mut h = o.hashed();
        h.cont_symbol[1][2] ^= 1;
        h.cont_symbol[1][2] ^= 1;
        check_changes(&h);
    }
);

/// Two runs' versions are one.
fn check_runs_agree(first: u64, second: u64) {
    assert_eq!(first, second, "two runs gave two versions");
}

/// Each code assignment of `h` edited alone: every symbol code, `state` code, pair-id map entry and `detail` meaning
/// changes the version (R-22; payload §2, §3).
fn check_each_assignment_changes(h: Hashed) {
    for i in 0..4 {
        let mut e = h;
        e.symbols.swap(i, (i + 2) % 4);
        check_changes(&e);
    }
    for i in 0..6 {
        let mut e = h;
        e.states.swap(i, (i + 1) % 6);
        check_changes(&e);
    }
    for k in 0..3 {
        for b in 0..2 {
            let mut e = h;
            e.pair_bodies[k][b] ^= 3;
            check_changes(&e);
        }
    }
    for s in 0..4 {
        let mut e = h;
        e.detail_meanings[s].0 = "fx_state";
        check_changes(&e);
        for code in 0..4 {
            let mut e = h;
            e.detail_meanings[s].1[code] = "fx_meaning";
            check_changes(&e);
        }
    }
}

#[test]
fn schema_version_changes_with_one_code_assignment() {
    check_each_assignment_changes(Owned::new().hashed());
}

negative_control!(
    schema_version_changes_with_one_code_assignment,
    "a swap undone by a second swap restores the base version, so the change check must fail on it",
    expected = "the schema version did not change",
    {
        let o = Owned::new();
        let mut h = o.hashed();
        h.states.swap(0, 3);
        h.states.swap(0, 3);
        check_changes(&h);
    }
);

#[test]
fn schema_version_is_stable_across_runs() {
    check_runs_agree(
        version(&Owned::new().hashed()),
        version(&Owned::new().hashed()),
    );
}

negative_control!(
    schema_version_is_stable_across_runs,
    "a run over an edited ledger gives another version, so the agreement check must fail on it",
    expected = "two runs gave two versions",
    check_runs_agree(base(), version(&one_row_moved().hashed()))
);

/// The version of the ledger with its words and entries in reverse source order equals the base's.
fn check_order_free(o: &mut Owned) {
    o.words.reverse();
    o.entries.reverse();
    check_unchanged(&o.hashed());
}

#[test]
fn schema_version_does_not_depend_on_source_order() {
    check_order_free(&mut Owned::new());
}

negative_control!(
    schema_version_does_not_depend_on_source_order,
    "a moved bit offset is a real edit, so the unchanged check must fail on it",
    expected = "the schema version changed",
    check_order_free(&mut one_row_moved())
);

/// The `PAYLOAD_SCHEMA_VERSION` literal in `generated`.
fn emitted(generated: &str) -> u64 {
    let literal = generated
        .lines()
        .find_map(|l| l.strip_prefix("pub const PAYLOAD_SCHEMA_VERSION: u64 = "))
        .expect("the generated Rust declares PAYLOAD_SCHEMA_VERSION");
    let hex = literal.trim_end_matches(';').trim_start_matches("0x");
    u64::from_str_radix(hex, 16).expect("the version is a hex literal")
}

/// The generated Rust's emitted version, and the checked-in file's, equal `expected`.
fn check_emitted(expected: u64) {
    let files = gen::generate(&layout(), gen::EMITTERS).expect("the payload ledger generates");
    let rust = files
        .iter()
        .find(|f| f.path.ends_with("generated.rs"))
        .expect("the Rust emitter writes generated.rs");
    assert_eq!(
        emitted(&rust.contents),
        expected,
        "the emitted version is not the computed hash"
    );
    let on_disk = std::fs::read_to_string(format!(
        "{}/../kernel/src/payload/generated.rs",
        crate::manifest_dir()
    ))
    .expect("the checked-in generated.rs reads");
    assert_eq!(
        emitted(&on_disk),
        expected,
        "the emitted version is not the computed hash"
    );
}

#[test]
fn schema_version_emitted_equals_the_computed_hash() {
    check_emitted(base());
}

negative_control!(
    schema_version_emitted_equals_the_computed_hash,
    "an edited ledger's hash is not the emitted one, so the equality check must fail on it",
    expected = "the emitted version is not the computed hash",
    check_emitted(version(&one_row_moved().hashed()))
);

/// FNV-1a 64's published test vectors: the hash is the standard function, the same on every machine.
fn check_fnv(input: &str, expected: u64) {
    assert_eq!(fnv1a64(input.as_bytes()), expected, "not FNV-1a 64");
}

#[test]
fn schema_version_hash_is_fnv1a64() {
    check_fnv("", 0xcbf2_9ce4_8422_2325);
    check_fnv("a", 0xaf63_dc4c_8601_ec8c);
    check_fnv("foobar", 0x8594_4171_f739_67e8);
}

negative_control!(
    schema_version_hash_is_fnv1a64,
    "FNV-1 (multiply before xor) hashes \"a\" to 0xaf63bd4c8601b7be, so the FNV-1a check must fail on it",
    expected = "not FNV-1a 64",
    check_fnv("a", 0xaf63_bd4c_8601_b7be)
);

// --- REQ-SYS-063, R-251: the register entries that decide stored bits ----------------------------------------------

#[test]
fn schema_version_changes_with_a_hashed_value() {
    check_changes(
        &with_capacity(|k| ConstantBuilder {
            value: Some(Value::Exact(75.0)),
            ..k
        })
        .hashed(),
    );
}

negative_control!(
    schema_version_changes_with_a_hashed_value,
    "the same value leaves the base version, so the change check must fail on it",
    expected = "the schema version did not change",
    check_changes(
        &with_capacity(|k| ConstantBuilder {
            value: Some(Value::Exact(76.0)),
            ..k
        })
        .hashed()
    )
);

#[test]
fn schema_version_changes_with_a_hashed_type() {
    check_changes(
        &with_capacity(|k| ConstantBuilder {
            value: Some(Value::Threshold(76.0)),
            ..k
        })
        .hashed(),
    );
}

negative_control!(
    schema_version_changes_with_a_hashed_type,
    "the same type leaves the base version, so the change check must fail on it",
    expected = "the schema version did not change",
    check_changes(&with_capacity(|k| k).hashed())
);

#[test]
fn schema_version_changes_with_a_hashed_class() {
    check_changes(
        &with_capacity(|k| ConstantBuilder {
            class: Some(Admissibility::CanonicalUnits),
            ..k
        })
        .hashed(),
    );
}

negative_control!(
    schema_version_changes_with_a_hashed_class,
    "the same class leaves the base version, so the change check must fail on it",
    expected = "the schema version did not change",
    check_changes(
        &with_capacity(|k| ConstantBuilder {
            class: Some(Admissibility::AchievableMaximum),
            ..k
        })
        .hashed()
    )
);

#[test]
fn schema_version_ignores_a_citation_only_edit() {
    let cited = |k| ConstantBuilder {
        citation: Some(Citation::Calibration("REQ-FX-000")),
        ..k
    };
    check_unchanged(&with_capacity(cited).hashed());
}

negative_control!(
    schema_version_ignores_a_citation_only_edit,
    "a value edit is hashed, so the unchanged check must fail on it",
    expected = "the schema version changed",
    check_unchanged(
        &with_capacity(|k| ConstantBuilder {
            value: Some(Value::Exact(75.0)),
            ..k
        })
        .hashed()
    )
);

/// The register with a render knob added, then the knob's value, type and class edited: the base version each time.
fn check_knob_ignored(knob: ConstantBuilder) {
    let mut o = Owned::new();
    o.register.push(knob);
    check_unchanged(&o.hashed());
    for edit in [
        ConstantBuilder {
            value: Some(Value::Exact(0.25)),
            ..knob
        },
        ConstantBuilder {
            value: Some(Value::Calibration),
            citation: Some(Citation::Calibration("REQ-FX-000")),
            ..knob
        },
        ConstantBuilder {
            class: Some(Admissibility::ConservationLaw),
            ..knob
        },
    ] {
        *o.register.last_mut().expect("the knob") = edit;
        check_unchanged(&o.hashed());
    }
}

#[test]
fn schema_version_ignores_an_entry_that_does_not_decide_stored_bits() {
    check_knob_ignored(RENDER_KNOB);
}

negative_control!(
    schema_version_ignores_an_entry_that_does_not_decide_stored_bits,
    "a register entry named as a hashed one is hashed, so the unchanged check must fail on its edits",
    expected = "the schema version changed",
    {
        let mut o = Owned::new();
        o.register.retain(|k| k.name != "fgw_capacity");
        let knob = ConstantBuilder { name: "fgw_capacity", ..RENDER_KNOB };
        o.register.push(knob);
        check_unchanged(&o.hashed());
    }
);

/// The version is refused, naming `name`, when the register lacks it.
fn check_missing_refused(name: &str) {
    let mut o = Owned::new();
    o.register.retain(|k| k.name != name);
    let error = schema_version(&o.hashed()).expect_err("the version was not refused");
    assert!(
        error.contains(name),
        "refused, but not naming `{name}`: {error}"
    );
}

#[test]
fn schema_version_refuses_a_register_missing_a_hashed_entry() {
    for name in STORED_BITS {
        check_missing_refused(name);
    }
}

negative_control!(
    schema_version_refuses_a_register_missing_a_hashed_entry,
    "removing an unhashed name leaves every hashed entry, so the refusal check must fail",
    expected = "the version was not refused",
    check_missing_refused("fx_render_knob")
);

/// The register's presentation constants (TASK-M1-18; R-427): the seven log floors (the regularised drift maximum's
/// since TASK-M3-41), the hatch's numbers, the hue
/// wheel's, the diverging fields' `x₀` (TASK-M7-05) and the custom-stop ramp's OKLab bound (TASK-M7-11). None decides
/// a stored bit, so none is hashed (dd_generation_root §3.8, "The hash").
const PRESENTATION: [&str; 48] = [
    "log_floor_d_min",
    "log_floor_dE_max",
    "log_floor_dE_reg_max",
    "log_floor_dLz_max",
    "log_floor_closure_min",
    "log_floor_rho_ratio",
    "log_floor_r_min_pair_0",
    "hatch_violet",
    "hatch_cyan",
    "hatch_half_period",
    "hue_wheel_l",
    "hue_wheel_c",
    "diverging_x0_E_0",
    "diverging_x0_Lz_0",
    "ramp_oklab_ab_max",
    "chart_slot_sphere_l0",
    "chart_slot_sphere_l_slope",
    "chart_slot_sphere_c",
    "chart_slot_plane_l",
    "chart_slot_plane_c",
    "chart_slot_cylinder_l0",
    "chart_slot_cylinder_l_slope",
    "chart_slot_cylinder_c",
    "chart_slot_cylinder_kappa",
    "chart_slot_simplex_l",
    "chart_slot_simplex_c",
    "chart_slot_hue_l",
    "chart_slot_hue_c",
    "chart_slot_index_l",
    "chart_slot_index_c",
    "chart_slot_tri_l_up",
    "chart_slot_tri_l_down",
    "chart_slot_golden_l",
    "chart_slot_golden_c",
    "chart_slot_tiles_across",
    "chart_slot_line_half",
    "chart_slot_dot_radius",
    "chart_slot_torus_r_major",
    "chart_slot_torus_r_minor",
    "chart_slot_torus_l0",
    "chart_slot_torus_r_l",
    "chart_slot_torus_repeats",
    "chart_slot_disp_floor",
    "chart_slot_disp_span",
    "chart_slot_tile_same",
    "chart_slot_tile_left",
    "lut_sphere_kappa",
    "lut_sphere_tolerance",
];

/// The calibrations the register holds: the M1 gate's (R-433), `r_pole`, the pole hold's radius, a march parameter that
/// decides which value `θ̃` and `_reserved` take, not what their bits mean, and `n_norm_tol`, a test's tolerance; and
/// the shape sphere's (TASK-M2-08), `shape_vec_js_tol` and `shape_roundtrip_bound`, a test's and a gate's tolerances;
/// and the round trip's `eps_phys` (TASK-M2-16), the T2 tests' and the `encode-eps-phys` gate's tolerance; and
/// the lock's `lock_tolerance` and its re-solve's `lock_solve_tolerance`, which decide whether a locked end holds, not
/// what a stored bit means; and
/// lookup's layer-3 `decode_sanity` and layer-1 `zero_class` (TASK-M2-19), validation tolerances on lookup and lock;
/// and the literature import's `literature_import_tol` (TASK-M2-20), the `literature-import` gate's tolerance; and
/// `step_reversal_tol`, `step_reversal_edge_f64`, `step_reversal_edge_f32` and `step_reversal_edge_max` (TASK-M3-02),
/// dd_integrator §5 test 3's criterion and its domain's edges; and the f32 sinc's `sinc_cut` (TASK-M2-53), which decides
/// which form gives `k`, not what a stored bit means, and `sinc_bound`, a test's tolerance; and step 0's skip tolerance `tau_i` (TASK-M2-47), which
/// decides whether `C` rescales, not what a stored bit means; and the arctangent generator's `arctan_sum_bits`
/// (TASK-M2-26), whose values write the same file across their range, and which no stored bit depends on; and the
/// closure's departure threshold `delta_dep` (TASK-M3-11; REQ-VAL-055), which decides which value `closure_min`,
/// `closure_step` and the departed bit take, not what their bits mean, as `r_pole` does for `θ̃`; and the two cross-checks' tolerances, tests'. None is among the
/// entries §3.8 hashes ("The hash"), so none is hashed.
const CALIBRATIONS: [&str; 22] = [
    "r_pole",
    "n_norm_tol",
    "shape_vec_js_tol",
    "shape_roundtrip_bound",
    "eps_phys",
    "lock_tolerance",
    "lock_solve_tolerance",
    "near_match_tolerance",
    "invariant_gradient_tol_eps",
    "welford_slope_tol_eps",
    "decode_sanity",
    "zero_class",
    "literature_import_tol",
    "step_reversal_tol",
    "step_reversal_edge_f64",
    "step_reversal_edge_f32",
    "step_reversal_edge_max",
    "tau_i",
    "sinc_cut",
    "sinc_bound",
    "arctan_sum_bits",
    "delta_dep",
];

/// The invariant charts' warp defaults (REQ-CHART-044; TASK-M2-12): `K_max` and `γ_K`, a chart's parameters, which the
/// decode stage's uniform carries; they decide which IC a pixel decodes to, not what any stored bit means, so they are
/// not hashed.
const WARP: [&str; 2] = ["k_max", "gamma_k"];

/// The Burrau family's entries (TASK-M2-10, TASK-M2-11, TASK-M2-13): the Euclid plane's and the acute-angle charts'
/// defaults and the ternary mass plot's buffer `ε_m`, a chart's parameters as the warp defaults are, and the `ν = 1/2`
/// tolerance (REQ-VAL-118), a test's, as `n_norm_tol` is. None decides what a stored bit means, so none is hashed.
const BURRAU: [&str; 12] = [
    "burrau_nu_half_tol",
    "euclid_m_min",
    "euclid_m_max",
    "euclid_nu_min",
    "euclid_nu_max",
    "burrau_view_half",
    "mass_simplex_eps_m",
    "burrau_theta_min",
    "burrau_theta_max",
    "burrau_theta_lz_k",
    "burrau_theta_lz_fraction",
    "burrau_theta_lz_gamma_k",
];

/// The march's per-substep crossing capacity (TASK-M3-15): one crossing per branch cut, the size of the per-substep
/// crossing list the kernel's word path takes. It sizes a kernel-local list, never a stored bit, so it is not hashed.
const MARCH: [&str; 1] = ["max_crossings_per_substep"];

/// The steppers' coefficients (TASK-M3-02; dd_integrator §3.2): Yoshida's free weights, which the kernel's steps read
/// through the generated `StepperCoefficients`. They set the integration, never what a stored bit means, so they are
/// not hashed; the occupant is in the sim key (integrator_contract Part 3), which caching reads.
const STEPPERS: [&str; 4] = ["yoshida4_w1", "yoshida6_w1", "yoshida6_w2", "yoshida6_w3"];

/// The substep law's entries (TASK-M3-03; dd_integrator §3.3, R-502): `r_sub`, `gamma_sub` and `N_max`'s defaults and
/// the threshold table's maximum length (REQ-INT-094, provisional until M3), and the least deciding threshold the host
/// generator accepts. They decide how many substeps a
/// macro-step takes and so the values stored, never what a stored bit means (`total_substeps` is an exact u32 whatever
/// they are), so they are not hashed; the sim key carries the three values (integrator_contract Part 3).
const SUBSTEP: [&str; 5] = [
    "r_sub",
    "gamma_sub",
    "n_max",
    "nsub_table_max",
    "nsub_threshold_least",
];

/// The curve projection's search (TASK-M2-18; dd_encode §3.4): its grid's `log₂`, its golden-section step count and
/// the golden ratio `1/φ`, the encode's minimiser's own constants. They decide which `ν*` a search finds, never what a
/// stored bit means, so they are not hashed.
const CURVE_SEARCH: [&str; 3] = ["curve_grid_log2", "curve_golden_steps", "inv_phi"];

/// The view window's square (TASK-M2-21; chart_decoder_contract Part 3): the centre and half-width of the window over a
/// chart's whole `[0,1]²`, the view's default placement, which decides which chart point a pixel shows, never what a
/// stored bit means, so they are not hashed.
const WINDOW: [&str; 2] = ["window_square_centre", "window_square_half"];

/// The slice frame's default axis (TASK-M6-38; chart_decoder_contract Part 2): `z_q3`'s index, the GUI's slice axis
/// before R-459, which decides which dimension the view slices through, never what a stored bit means, so it is not
/// hashed.
const SLICE: [&str; 1] = ["slice_axis_z_q3"];

/// The invariant monitor's and the drift views' entries (TASK-M3-05; dd_integrator §3.5, render contract Part 5): the
/// drift suspect predicates' thresholds (REQ-INT-085) and the drift views' `lin` ranges (REQ-TOOL-150). The predicates
/// are read at read time and the views draw, so they decide what a read shows, never what a stored bit means (no suspect bit is stored, payload §5), and they are not hashed.
const MONITOR: [&str; 4] = [
    "suspect_energy_threshold",
    "suspect_lz_threshold",
    "drift_lin_r_E",
    "drift_lin_r_Lz",
];

/// The wrapper's loop parameters (integrator_contract Part 3): `SimUniforms`' defaults, the horizon's cap
/// and the macro-step's floor, the landing grid `delta_sync` and its floor and the distance floor's reach, sim-key values that decide which run is computed, never what a stored bit means (the
/// step indices' limit, `horizon_steps_max`, is hashed), so they are not hashed.
const WRAPPER: [&str; 15] = [
    "t_horizon_default",
    "t_horizon_max",
    "dt_macro_floor",
    "escape_window",
    "tau",
    "escape_distance_floor",
    "delta_sync",
    "delta_sync_min",
    "r_coll",
    "epsilon",
    "r_close",
    "eps_e",
    "eps_l",
    "g",
    "m_total",
];

/// The tilt's angles in degrees (TASK-M2-36; R-474 R3, R8): Lean each axis's dead zone, Tip as sheet's wrap point and a
/// whole turn, which decide the view's basis, never what a stored bit means, so they are not hashed; and a latent
/// slider's span (TASK-M2-63; R-920), the unit a tilt's hidden offset is divided by, which decides which IC a pixel
/// decodes to, not what a stored bit means.
const TILT: [&str; 4] = [
    "tilt_right_angle",
    "tilt_half_turn",
    "tilt_turn",
    "latent_slider_span",
];

/// The construction charts' physical hidden coordinates' indices (TASK-M2-52; R-633, chart_reference §4.5): `ν₀`'s, the
/// held `L_z`'s and the held `K`'s, past the latent controls, which decide which coordinate a tilt or a slice moves,
/// never what a stored bit means, so they are not hashed.
const HIDDEN: [&str; 3] = ["hidden_nu0", "hidden_held_lz", "hidden_held_k"];

/// A saved chart's word counts (TASK-M2-40; R-475 L4, L5, R-483 H3): a curved chart's header and parent, and an oblique
/// chart, which lay out a saved chart's definition, never what a payload's stored bit means, so they are not hashed.
const SAVED: [&str; 5] = [
    "saved_header_words",
    "saved_parent_words",
    "saved_oblique_words",
    "saved_again_levels",
    "saved_level_words",
];

/// The end of `u32`'s range (TASK-M3-68; gpu_determinism_note § "The discipline", rule 3): the bound a float holding a
/// count is clamped to before its cast to `u32`, which decides no stored bit's meaning, so it is not hashed.
const COUNT_CAST: [&str; 1] = ["u32_range_end"];

/// The count of floats the kernel's integer square root corrects a backend's `sqrt` by (`kernel::exact`), which decides
/// no stored bit's meaning, so it is not hashed.
const EXACT_ARITHMETIC: [&str; 1] = ["exact_root_start_floats"];

/// The sim key's version byte, which keys a march's outputs and decides no stored bit's meaning, so it is not hashed.
const SIM_KEY: [&str; 1] = ["sim_key_version"];

/// The forward table's chunk: the samples one thread fills at a time when the CPU builds a quad's table, which changes no
/// bit the table holds, so it is not hashed; and the survey's quad side, which lane marches a sample, which changes no bit
/// either; the dispatch chunk's work bound and a call's fixed cost, which split a march and change no bit; the interval's
/// step cap, which changes a march only past a cap hit, and a capped march says so in its own `budget_bits` bit 31; and
/// the march's worker count, which decides which thread marches a quad, and no bit one holds; and the kept marches' byte
/// budgets, which decide which quads march from 0 and no bit one holds; and the
/// survey's tile side, which decides which dispatch marches a slot, and no bit it writes; and the telemetry file's idle
/// thinning, which decides which frame records are written; and the GPU's jobs in flight and the readback's poll interval,
/// which decide when a quad's words are read and no bit of them; and the measurement grid's sides, which decide how many
/// samples a statistic takes and no bit of one.
const SCHEDULING: [&str; 14] = [
    "forward_table_chunk",
    "survey_quad_side",
    "survey_tile_side",
    "dispatch_chunk_substeps",
    "dispatch_chunk_work",
    "dispatch_call_work",
    "march_workers",
    "gpu_jobs_in_flight",
    "readback_poll_micros",
    "measure_grid_side",
    "measure_quad_side",
    "kept_march_bytes",
    "page_kept_march_bytes",
    "telemetry_idle_keep",
];

/// The memory estimate's: the counts of render targets, the process's fixed part and the fit's margin, which decide
/// whether a view is offered and no bit it holds, so they are not hashed; and the quad cache's cap, where its pressure
/// begins, the memory taken for a device that reports none and a page's share of a machine's, which decide which quads
/// are resident; and the bytes a lock boxes, which a budget counts.
const MEMORY: [&str; 9] = [
    "display_targets",
    "render_targets",
    "memory_fixed_bytes",
    "memory_fit_margin",
    "memory_cap_fraction",
    "memory_pressure_onset",
    "memory_assumed_bytes",
    "memory_page_share",
    "lock_box_bytes",
];

/// The blend chart's and path's: the mass hold's step bound, the patched quad's bound and the fold indicator's area
/// floor, the path probe grid, the re-timing table's knots, the Gram flags' ratios, the seam's jump and the alignment
/// fit's bound, which decide a mid frame's state and flag, never what a stored bit means, so they are not hashed.
const BLEND: [&str; 9] = [
    "morph_patch_miss",
    "blend_hold_steps",
    "fold_area_floor",
    "path_probe_side",
    "retime_knots",
    "gram_low_ratio",
    "gram_high_ratio",
    "seam_jump",
    "align_iterations",
];

/// The refinement's split threshold `tau`, its stop's `alpha_lo` and neighbour agreement, the merge memory's band, the
/// trust flag's threshold and the integration floor's share, which decide where the tree splits, stops and merges and no
/// stored bit's meaning, so they are not hashed.
const REFINE: [&str; 7] = [
    "refine_tau",
    "refine_alpha_lo",
    "refine_structure_agree",
    "refine_structure_min",
    "refine_merge_band",
    "refine_error_ratio_trust",
    "refine_floor_share",
];

/// Deep zoom's: the level a quad's patch is tried from, its bound and rounding, which choose the route to a start and not
/// its bits, and where a quad runs out of f32 starts, which stops the tree, and how long the snapshot's events last; so they are not
/// hashed.
const DEEP: [&str; 7] = [
    "deep_zoom_switch_level",
    "patch_bound",
    "patch_rounding",
    "f32_floor_share",
    "f32_floor_lines",
    "precision_event_margin",
    "precision_event_inset",
];

/// The collinear-perpendicular Jacobi plane's preset: its home `L`, the window the preset opens on, and the two
/// landmark values of `a`, which place a view and its lines, never what a stored bit means, so they are not hashed.
const JACOBI_AC: [&str; 7] = [
    "jacobi_ac_home_l",
    "jacobi_ac_a_min",
    "jacobi_ac_a_max",
    "jacobi_ac_c_min",
    "jacobi_ac_c_max",
    "jacobi_ac_a_midpoint",
    "jacobi_ac_a_collision",
];

/// The Chazy classifier's parameters (TASK-M7-35; chazy drill-down §3.3): the classifier is derived at read, so they
/// decide no stored bit's meaning and are not hashed. `I_max`'s levels need no register entry: they are exact powers
/// of two above the IC's `I_0`.
const CHAZY: [&str; 4] = [
    "chazy_epsilon",
    "chazy_h_far",
    "chazy_os_ratio",
    "chazy_delta",
];

/// The Chazy time stains' calibrations: how a class is drawn, never a stored bit, so they are not hashed.
const CHAZY_TIME: [&str; 3] = [
    "chazy_decided_pale",
    "chazy_decided_dark",
    "chazy_unchanged_dim",
];

/// The hover trace's sampling and fade numbers, the CPU / GPU comparison's two marks and the Inspector's two-path
/// agreement factor and the IC record's residual bound: they decide how a line is drawn, when it stops and how a reading
/// is worded, never a stored bit, so they are not hashed.
const TRACE: [&str; 12] = [
    "trace_max_depth",
    "trace_max_points",
    "trace_turn",
    "trace_shortest",
    "trace_step_gap",
    "trace_fade_floor",
    "trace_fade_scale",
    "trace_part",
    "honesty_faithful",
    "honesty_parted",
    "routing_agreement",
    "ic_residual_bound",
];

/// The browser membrane's snapshot period and size, and its input cells' fixed point: how messages cross, never a stored
/// bit.
const MEMBRANE: [&str; 3] = ["snapshot_period_ms", "snapshot_max_bytes", "input_scale"];

#[test]
fn schema_version_hashes_the_registers_stored_bits_entries() {
    for name in STORED_BITS {
        assert!(
            REGISTER.iter().any(|k| k.name == name),
            "`{name}` is not in the register"
        );
    }
    // §3.8 hashes the register entries that decide stored bits; every other entry is a chart constant, hashed by
    // value through the link registry instead (§3.9, "The hash"; R-344), or a presentation constant the generated
    // views and the prelude read, which §3.8 leaves unhashed ("a render … constant the lint brings into the
    // register"; R-427, TASK-M1-18), or one of the calibrations the register holds (R-433; TASK-M2-08), or the
    // invariant charts' warp defaults (TASK-M2-12), or the Burrau family's (TASK-M2-10), or the march's crossing
    // capacity (TASK-M3-15), or the steppers' coefficients (TASK-M3-02), or the curve projection's search
    // (TASK-M2-18), or the substep law's (TASK-M3-03), or the view window's square (TASK-M2-21), or the slice
    // frame's default axis (TASK-M6-38), or the wrapper's loop parameters (TASK-M3-06), or the tilt's angles
    // (TASK-M2-36), or the construction charts' hidden indices (TASK-M2-52), or a saved chart's word counts
    // (TASK-M2-40), or the invariant monitor's and the drift views' (TASK-M3-05), or the end of `u32`'s range
    // (TASK-M3-68), or the forward table's chunk (TASK-M2-89).
    for k in REGISTER.iter().filter(|k| !STORED_BITS.contains(&k.name)) {
        assert!(
            ledger::links::CHART_CONSTANTS
                .iter()
                .any(|c| c.name == k.name)
                || PRESENTATION.contains(&k.name)
                || CALIBRATIONS.contains(&k.name)
                || WARP.contains(&k.name)
                || BURRAU.contains(&k.name)
                || MARCH.contains(&k.name)
                || STEPPERS.contains(&k.name)
                || CURVE_SEARCH.contains(&k.name)
                || SUBSTEP.contains(&k.name)
                || WINDOW.contains(&k.name)
                || SLICE.contains(&k.name)
                || WRAPPER.contains(&k.name)
                || TILT.contains(&k.name)
                || HIDDEN.contains(&k.name)
                || MONITOR.contains(&k.name)
                || SAVED.contains(&k.name)
                || COUNT_CAST.contains(&k.name)
                || EXACT_ARITHMETIC.contains(&k.name)
                || SCHEDULING.contains(&k.name)
                || MEMORY.contains(&k.name)
                || BLEND.contains(&k.name)
                || REFINE.contains(&k.name)
                || DEEP.contains(&k.name)
                || CHAZY.contains(&k.name)
                || CHAZY_TIME.contains(&k.name)
                || JACOBI_AC.contains(&k.name)
                || TRACE.contains(&k.name)
                || MEMBRANE.contains(&k.name)
                || SIM_KEY.contains(&k.name),
            "`{}` is neither a stored-bits entry nor a chart constant, so it is not hashed",
            k.name
        );
    }
    for name in PRESENTATION {
        assert!(
            REGISTER.iter().any(|k| k.name == name) && !STORED_BITS.contains(&name),
            "the presentation constant `{name}` is not an unhashed register entry"
        );
    }
    for name in CALIBRATIONS {
        assert!(
            REGISTER.iter().any(|k| k.name == name) && !STORED_BITS.contains(&name),
            "the calibration `{name}` is not an unhashed register entry"
        );
    }
    for name in WARP {
        assert!(
            REGISTER.iter().any(|k| k.name == name) && !STORED_BITS.contains(&name),
            "the warp default `{name}` is not an unhashed register entry"
        );
    }
    for name in BURRAU {
        assert!(
            REGISTER.iter().any(|k| k.name == name) && !STORED_BITS.contains(&name),
            "the Burrau entry `{name}` is not an unhashed register entry"
        );
    }
    for name in MARCH {
        assert!(
            REGISTER.iter().any(|k| k.name == name) && !STORED_BITS.contains(&name),
            "the march's entry `{name}` is not an unhashed register entry"
        );
    }
    for name in STEPPERS {
        assert!(
            REGISTER.iter().any(|k| k.name == name) && !STORED_BITS.contains(&name),
            "the stepper coefficient `{name}` is not an unhashed register entry"
        );
    }
    for name in CURVE_SEARCH {
        assert!(
            REGISTER.iter().any(|k| k.name == name) && !STORED_BITS.contains(&name),
            "the curve search's entry `{name}` is not an unhashed register entry"
        );
    }
    for name in SUBSTEP {
        assert!(
            REGISTER.iter().any(|k| k.name == name) && !STORED_BITS.contains(&name),
            "the substep law's entry `{name}` is not an unhashed register entry"
        );
    }
    for name in WINDOW {
        assert!(
            REGISTER.iter().any(|k| k.name == name) && !STORED_BITS.contains(&name),
            "the window's entry `{name}` is not an unhashed register entry"
        );
    }
    for name in SLICE {
        assert!(
            REGISTER.iter().any(|k| k.name == name) && !STORED_BITS.contains(&name),
            "the slice frame's entry `{name}` is not an unhashed register entry"
        );
    }
    for name in MONITOR {
        assert!(
            REGISTER.iter().any(|k| k.name == name) && !STORED_BITS.contains(&name),
            "the monitor's entry `{name}` is not an unhashed register entry"
        );
    }
    for name in WRAPPER {
        assert!(
            REGISTER.iter().any(|k| k.name == name) && !STORED_BITS.contains(&name),
            "the wrapper's entry `{name}` is not an unhashed register entry"
        );
    }
    for name in TILT {
        assert!(
            REGISTER.iter().any(|k| k.name == name) && !STORED_BITS.contains(&name),
            "the tilt's entry `{name}` is not an unhashed register entry"
        );
    }
    for name in HIDDEN {
        assert!(
            REGISTER.iter().any(|k| k.name == name) && !STORED_BITS.contains(&name),
            "the hidden index `{name}` is not an unhashed register entry"
        );
    }
    for name in SAVED {
        assert!(
            REGISTER.iter().any(|k| k.name == name) && !STORED_BITS.contains(&name),
            "the saved chart's word count `{name}` is not an unhashed register entry"
        );
    }
    for name in COUNT_CAST {
        assert!(
            REGISTER.iter().any(|k| k.name == name) && !STORED_BITS.contains(&name),
            "the count cast's bound `{name}` is not an unhashed register entry"
        );
    }
    for name in EXACT_ARITHMETIC {
        assert!(
            REGISTER.iter().any(|k| k.name == name) && !STORED_BITS.contains(&name),
            "the exact arithmetic's `{name}` is not an unhashed register entry"
        );
    }
    for name in SCHEDULING {
        assert!(
            REGISTER.iter().any(|k| k.name == name) && !STORED_BITS.contains(&name),
            "the scheduling unit `{name}` is not an unhashed register entry"
        );
    }
    for name in JACOBI_AC {
        assert!(
            REGISTER.iter().any(|k| k.name == name) && !STORED_BITS.contains(&name),
            "the Jacobi plane's preset constant `{name}` is not an unhashed register entry"
        );
    }
    for name in CHAZY {
        assert!(
            REGISTER.iter().any(|k| k.name == name) && !STORED_BITS.contains(&name),
            "the Chazy parameter `{name}` is not an unhashed register entry"
        );
    }
    for name in TRACE.iter().chain(&MEMBRANE).copied() {
        assert!(
            REGISTER.iter().any(|k| k.name == name) && !STORED_BITS.contains(&name),
            "the trace number `{name}` is not an unhashed register entry"
        );
    }
}

negative_control!(
    schema_version_hashes_the_registers_stored_bits_entries,
    "a name outside the register fails the membership check",
    expected = "is not in the register",
    {
        let name = "fx_render_knob";
        assert!(
            REGISTER.iter().any(|k| k.name == name),
            "`{name}` is not in the register"
        );
    }
);

// --- REQ-SYS-081: the `provisional` mark is not hashed (R-427) ------------------------------------------------------

/// `k` marked provisional until `gate`, citing a calibration requirement as a provisional entry does.
fn marked(k: ConstantBuilder, gate: &'static str) -> ConstantBuilder {
    ConstantBuilder {
        citation: Some(Citation::Calibration("REQ-FX-000")),
        provisional: Some(gate),
        ..k
    }
}

/// Checks that marking the hashed entry `fgw_capacity` provisional, under any gate, then removing the mark, leaves the
/// version; and that changing the marked entry's value by `nudge` changes it, unless `nudge` is 0.
fn check_mark_unhashed(nudge: f64) {
    for gate in ["M1", "M2", "M8"] {
        check_unchanged(&with_capacity(|k| marked(k, gate)).hashed());
        check_unchanged(
            &with_capacity(|k| ConstantBuilder {
                provisional: None,
                ..marked(k, gate)
            })
            .hashed(),
        );
    }
    let moved = with_capacity(|k| ConstantBuilder {
        value: Some(Value::Exact(k.number() + nudge)),
        ..marked(k, "M1")
    });
    if nudge == 0.0 {
        check_unchanged(&moved.hashed());
    } else {
        check_changes(&moved.hashed());
    }
}

#[test]
fn constants_provisional_mark_is_not_hashed_but_its_value_is() {
    check_mark_unhashed(0.0);
    check_mark_unhashed(1.0);
}

negative_control!(
    constants_provisional_mark_is_not_hashed_but_its_value_is,
    "a marked entry's value edit is hashed, so the unchanged check must fail on it",
    expected = "the schema version changed",
    check_unchanged(
        &with_capacity(|k| ConstantBuilder {
            value: Some(Value::Exact(75.0)),
            ..marked(k, "M1")
        })
        .hashed()
    )
);

// --- The hashed code tables are the corpus's, and each assignment moves the version -----------------------------

/// Payload §2: "0 escape · 1 bounded · 2 collision · 3 running · 4 sim_failed · 5 decode_failed".
const STATES: [&str; 6] = [
    "escape",
    "bounded",
    "collision",
    "running",
    "sim_failed",
    "decode_failed",
];

/// Payload §3: "Symbol codes `a=0, A=1, b=2, B=3`".
const SYMBOLS: [&str; 4] = ["a", "A", "b", "B"];

/// Payload §2: "pair 0 = bodies (1, 2), pair 1 = (2, 0), pair 2 = (0, 1)".
const PAIRS: [[u32; 2]; 3] = [[1, 2], [2, 0], [0, 1]];

/// Payload §2's `detail`: meaningful when state ∈ {escape, collision, sim_failed, decode_failed}; for each, a
/// keyword each code's meaning must carry. escape → body id, 3 = triple ejection; collision → pair id, 3 = triple
/// collision; sim_failed: 0 NaN in state, 1 Inf/overflow in state, 2 non-finite derived quantity, 3 reserved;
/// decode_failed: 0 non-finite decode output, 1 degenerate configuration, 2 invalid mass construction, 3
/// other/reserved.
const DETAIL: [(&str, [&str; 4]); 4] = [
    ("escape", ["body 0", "body 1", "body 2", "triple ejection"]),
    (
        "collision",
        ["pair 0", "pair 1", "pair 2", "triple collision"],
    ),
    (
        "sim_failed",
        [
            "nan in state",
            "inf/overflow in state",
            "non-finite derived",
            "reserved",
        ],
    ),
    (
        "decode_failed",
        [
            "non-finite decode output",
            "degenerate configuration",
            "invalid mass construction",
            "reserved",
        ],
    ),
];

/// The code tables `h` hashes are payload §2's and §3's.
fn check_tables(h: &Hashed) {
    assert_eq!(
        h.states, STATES,
        "the hashed state codes are not payload §2's"
    );
    assert_eq!(
        h.symbols, SYMBOLS,
        "the hashed symbol codes are not payload §3's"
    );
    assert_eq!(
        h.pair_bodies, PAIRS,
        "the hashed pair map is not the documented one"
    );
    // The rule itself: pair k is the side opposite body k.
    for (k, pair) in h.pair_bodies.iter().enumerate() {
        assert!(
            !pair.contains(&(k as u32)) && pair[0] != pair[1] && pair.iter().all(|&b| b < 3),
            "the hashed pair map is not the documented one: pair {k} = {pair:?}"
        );
    }
    // The symbol codes agree with payload §3's `inverse = [1,0,3,2]`: a symbol's inverse is its case swap.
    for (i, s) in h.symbols.iter().enumerate() {
        let inv = h.symbols[h.inverse[i] as usize];
        assert!(
            inv != *s && inv.eq_ignore_ascii_case(s),
            "the hashed symbol codes are not payload §3's: inverse({s}) = {inv}"
        );
    }
    for (i, (state, keys)) in DETAIL.iter().enumerate() {
        let (got_state, meanings) = h.detail_meanings[i];
        assert_eq!(
            got_state, *state,
            "the hashed detail meanings are not payload §2's"
        );
        assert!(
            h.states.contains(&got_state),
            "the hashed detail meanings are not payload §2's: `{got_state}` is no state"
        );
        for (code, key) in keys.iter().enumerate() {
            assert!(
                meanings[code].to_ascii_lowercase().contains(key),
                "the hashed detail meanings are not payload §2's: {state} code {code} = `{}`, wants `{key}`",
                meanings[code]
            );
        }
    }
}

#[test]
fn the_hashed_code_tables_are_the_corpus() {
    check_tables(&Hashed::payload(&[], &[], &[]));
}

negative_control!(
    the_hashed_code_tables_are_the_corpus,
    "the pair map with pair 1 = (0, 2) is pair 1 naming a side that touches body 1, so the pair-map check must fail",
    expected = "the hashed pair map is not the documented one",
    {
        let mut h = Hashed::payload(&[], &[], &[]);
        h.pair_bodies[1] = [0, 2];
        check_tables(&h);
    }
);

negative_control!(
    the_hashed_code_tables_are_the_corpus_detail,
    "sim_failed's NaN and Inf codes exchanged are not payload §2's enum, so the detail check must fail",
    expected = "the hashed detail meanings are not payload §2's",
    {
        let mut h = Hashed::payload(&[], &[], &[]);
        h.detail_meanings[2].1.swap(0, 1);
        check_tables(&h);
    }
);

/// Each realistic re-assignment of codes, alone, gives a version distinct from the base and from every other.
fn check_reassignments_move(edits: Vec<(&str, Hashed)>) {
    let entries = gen::validate(&layout()).expect("the payload ledger validates");
    let words = layout().words;
    let structs = payload::structs();
    let base = schema_version(&Hashed::payload(&words, &entries, &structs)).expect("computed");
    let mut seen = std::collections::HashSet::from([base]);
    for (what, edit) in edits {
        let h = Hashed {
            words: &words,
            entries: &entries,
            structs: &structs,
            ..edit
        };
        let v = schema_version(&h).expect("computed");
        assert_ne!(v, base, "the schema version did not change: {what}");
        assert!(
            seen.insert(v),
            "two re-assignments gave one version: {what}"
        );
    }
}

fn reassignments() -> Vec<(&'static str, Hashed<'static>)> {
    let base = || Hashed::payload(&[], &[], &[]);
    let mut out = Vec::new();
    let mut h = base();
    h.states.swap(4, 5);
    out.push(("sim_failed and decode_failed codes exchanged", h));
    let mut h = base();
    h.states.swap(1, 3);
    out.push(("bounded and running codes exchanged", h));
    let mut h = base();
    h.symbols.swap(1, 2);
    out.push(("symbols A and b exchanged", h));
    let mut h = base();
    h.pair_bodies = [[0, 1], [1, 2], [2, 0]];
    out.push(("pair k names the side from body k (the earlier reading)", h));
    let mut h = base();
    h.pair_bodies[0] = [2, 1];
    out.push(("pair 0's bodies written in the other order", h));
    let mut h = base();
    h.detail_meanings[3].1.swap(1, 2);
    out.push(("decode_failed degenerate and mass codes exchanged", h));
    let mut h = base();
    h.detail_meanings.swap(0, 1);
    out.push(("escape and collision detail unions exchanged", h));
    out
}

#[test]
fn each_code_reassignment_changes_the_version() {
    check_reassignments_move(reassignments());
}

negative_control!(
    each_code_reassignment_changes_the_version,
    "a state swapped with itself is no re-assignment, so the change check must fail",
    expected = "the schema version did not change",
    {
        let mut h = Hashed::payload(&[], &[], &[]);
        h.states.swap(2, 2);
        check_reassignments_move(vec![("no-op", h)]);
    }
);

/// The checked-in generated Rust declares `STATE_<NAME>` for exactly payload §2's six states, each at its code.
fn check_state_constants(text: &str) {
    let mut found: Vec<(String, u32)> = text
        .lines()
        .filter_map(|l| l.strip_prefix("pub const STATE_"))
        .map(|rest| {
            let (name, value) = rest.split_once(": u32 = ").expect("a u32 state constant");
            (
                name.to_ascii_lowercase(),
                value
                    .trim_end_matches(';')
                    .trim()
                    .parse()
                    .expect("a decimal code"),
            )
        })
        .collect();
    found.sort_by_key(|(_, v)| *v);
    let want: Vec<(String, u32)> = STATES
        .iter()
        .enumerate()
        .map(|(c, s)| (s.to_string(), c as u32))
        .collect();
    assert_eq!(
        found, want,
        "the generated state constants are not payload §2's"
    );
}

#[test]
fn the_generated_state_constants_are_payload_section_2s() {
    let path = format!(
        "{}/../kernel/src/payload/generated.rs",
        crate::manifest_dir()
    );
    check_state_constants(&std::fs::read_to_string(path).expect("generated.rs reads"));
}

negative_control!(
    the_generated_state_constants_are_payload_section_2s,
    "a file whose running code is 4 is not payload §2's, so the check must fail",
    expected = "the generated state constants are not payload §2's",
    {
        let path = format!(
            "{}/../kernel/src/payload/generated.rs",
            crate::manifest_dir()
        );
        let text = std::fs::read_to_string(path).expect("reads").replace(
            "pub const STATE_RUNNING: u32 = 3;",
            "pub const STATE_RUNNING: u32 = 4;",
        );
        check_state_constants(&text);
    }
);

// --- Every hashed part of the ledger, one edit at a time -----------------------------------------------------------

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// The payload ledger, owned, so one part can be edited.
#[derive(Clone)]
struct EditableLedger {
    words: Vec<Word>,
    entries: Vec<Entry>,
    structs: Vec<Struct>,
    quad: Vec<ReductionMember>,
    register: Vec<ConstantBuilder>,
    cont_symbol: [[u32; 4]; 3],
}

impl EditableLedger {
    fn new() -> Self {
        let l = layout();
        EditableLedger {
            words: l.words.clone(),
            entries: gen::validate(&l).expect("the payload ledger validates"),
            structs: payload::structs(),
            quad: payload::QUAD_REDUCTION.to_vec(),
            register: REGISTER.to_vec(),
            cont_symbol: Hashed::payload(&[], &[], &[]).cont_symbol,
        }
    }

    fn version(&self) -> u64 {
        let h = Hashed {
            quad_reduction: &self.quad,
            register: &self.register,
            cont_symbol: self.cont_symbol,
            ..Hashed::payload(&self.words, &self.entries, &self.structs)
        };
        schema_version(&h).expect("the schema version is computed")
    }
}

fn base_version() -> u64 {
    EditableLedger::new().version()
}

/// Each edited ledger's version differs from the base's and from every other edit's.
fn check_all_distinct(label: &str, edits: Vec<(String, EditableLedger)>) {
    assert!(!edits.is_empty(), "{label}: no edits");
    let b = base_version();
    let mut seen: HashSet<u64> = HashSet::from([b]);
    for (what, o) in &edits {
        let v = o.version();
        assert_ne!(v, b, "{label}: the schema version did not change: {what}");
        assert!(
            seen.insert(v),
            "{label}: two edits gave one version: {what}"
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Change one ledger row → the version changes. Every field of every entry, one at a time.

fn other_bound(b: Bound) -> Bound {
    match b {
        Bound::Closed(v) => Bound::Open(v),
        Bound::Open(v) => Bound::Closed(v),
        Bound::Unbounded => Bound::Closed(0.0),
    }
}

/// One edit of each §3.8 field of `e`.
fn entry_edits(e: &Entry) -> Vec<(&'static str, Entry)> {
    let mut out = Vec::new();
    let mut push = |what, f: &dyn Fn(&mut Entry)| {
        let mut x = e.clone();
        f(&mut x);
        out.push((what, x));
    };
    push("name", &|x| x.name = leak(format!("{}_qa", x.name)));
    match &e.location {
        Location::Packed { .. } => {
            push("offset", &|x| {
                if let Location::Packed { offset, .. } = &mut x.location {
                    *offset ^= 1
                }
            });
            push("width", &|x| {
                if let Location::Packed { width, .. } = &mut x.location {
                    *width += 1
                }
            });
            push("word", &|x| {
                if let Location::Packed { word, .. } = &mut x.location {
                    *word = leak(format!("{word}_qa"))
                }
            });
        }
        Location::Scalar(_) => push("scalar index", &|x| {
            if let Location::Scalar(i) = &mut x.location {
                *i += 1
            }
        }),
        Location::Derived { .. } => push("derived from", &|x| {
            if let Location::Derived { from } = &mut x.location {
                from.push("qa_extra")
            }
        }),
    }
    push("type", &|x| {
        x.ty = if x.ty == FieldType::F32 {
            FieldType::UBits
        } else {
            FieldType::F32
        }
    });
    push("scale", &|x| {
        x.scale = if x.scale == Scale::Lin {
            Scale::Log
        } else {
            Scale::Lin
        }
    });
    push("range lo", &|x| x.range.lo = other_bound(x.range.lo));
    push("range hi", &|x| x.range.hi = other_bound(x.range.hi));
    push("sentinel", &|x| {
        x.sentinel = match x.sentinel {
            None => Some(0.0),
            // `None`: a sentinel may be ±∞ (`d_min`'s), where `v + 1` is no edit.
            Some(_) => None,
        }
    });
    push("tier_gate", &|x| {
        x.tier_gate = match x.tier_gate {
            None => Some("qa_gate"),
            Some(_) => None,
        }
    });
    push("overflow", &|x| {
        x.overflow = match x.overflow {
            None => Some(Overflow::Saturate),
            Some(Overflow::Saturate) => Some(Overflow::Inf),
            Some(Overflow::Inf) => None,
        }
    });
    push("floor", &|x| {
        x.floor = match x.floor {
            None => Some("qa_floor"),
            Some(_) => None,
        }
    });
    push("provenance", &|x| {
        x.provenance = if x.provenance == Provenance::Kernel {
            Provenance::Cpu
        } else {
            Provenance::Kernel
        }
    });
    push("consumers", &|x| {
        if x.consumers.contains(&Consumer::Scheduler) {
            x.consumers.retain(|c| *c != Consumer::Scheduler)
        } else {
            x.consumers.push(Consumer::Scheduler)
        }
    });
    out
}

fn every_entry_edit(base: &EditableLedger) -> Vec<(String, EditableLedger)> {
    let mut out = Vec::new();
    for (i, e) in base.entries.iter().enumerate() {
        for (what, edited) in entry_edits(e) {
            let mut o = base.clone();
            o.entries[i] = edited;
            out.push((format!("entry `{}` {what}", e.name), o));
        }
    }
    out
}

#[test]
fn every_field_of_every_entry_changes_the_version() {
    let o = EditableLedger::new();
    assert!(o.entries.len() >= 10, "the payload ledger has its entries");
    check_all_distinct("entries", every_entry_edit(&o));
}

negative_control!(
    every_field_of_every_entry_changes_the_version,
    "an edit that writes back the same entry leaves the base version, so the change check must fail",
    expected = "the schema version did not change",
    {
        let o = EditableLedger::new();
        check_all_distinct("entries", vec![("a no-op edit".into(), o)]);
    }
);

negative_control!(
    every_field_of_every_entry_changes_the_version_collision,
    "the same edit listed twice gives one version twice, so the distinctness check must fail",
    expected = "two edits gave one version",
    {
        let mut edits = every_entry_edit(&EditableLedger::new());
        edits.truncate(1);
        let again = edits[0].clone();
        edits.push(again);
        check_all_distinct("entries", edits);
    }
);

/// The body-index names are a schema event. Swapping the names `m0` and `m1` (each at the other's slot), and
/// renaming `m0` alone, each change the version.
#[test]
fn body_index_renaming_changes_the_version() {
    let base = EditableLedger::new();
    let find = |n: &str| {
        base.entries
            .iter()
            .position(|e| e.name == n)
            .unwrap_or_else(|| panic!("the ledger has `{n}` (§3.6)"))
    };
    let (i0, i1) = (find("m0"), find("m1"));
    let mut swapped = base.clone();
    swapped.entries[i0].name = "m1";
    swapped.entries[i1].name = "m0";
    let mut renamed = base.clone();
    renamed.entries[i0].name = "m_0";
    check_all_distinct(
        "body index names",
        vec![
            ("m0 and m1 swapped".into(), swapped),
            ("m0 renamed".into(), renamed),
        ],
    );
}

negative_control!(
    body_index_renaming_changes_the_version,
    "renaming m0 to itself is no edit, so the change check must fail",
    expected = "the schema version did not change",
    {
        let mut o = EditableLedger::new();
        for e in &mut o.entries {
            if e.name == "m0" {
                e.name = "m0";
            }
        }
        check_all_distinct("body index names", vec![("m0 to m0".into(), o)]);
    }
);

// ---------------------------------------------------------------------------------------------------------------
// The words, the struct layout and the QuadReduction member list are ledger too.

fn every_layout_edit(base: &EditableLedger) -> Vec<(String, EditableLedger)> {
    let mut out = Vec::new();
    for (i, w) in base.words.iter().enumerate() {
        let mut o = base.clone();
        o.words[i].bits += 1;
        out.push((format!("word `{}` bits", w.name), o));
        let mut o = base.clone();
        o.words[i].name = leak(format!("{}_qa", w.name));
        out.push((format!("word `{}` name", w.name), o));
        let mut o = base.clone();
        if o.words[i].reserved.is_empty() {
            o.words[i].reserved.push(Span {
                offset: 0,
                width: 1,
            });
        } else {
            o.words[i].reserved.pop();
        }
        out.push((format!("word `{}` reserved", w.name), o));
    }
    for (i, s) in base.structs.iter().enumerate() {
        let mut o = base.clone();
        o.structs[i].align *= 2;
        out.push((format!("struct `{}` align", s.name), o));
        let mut o = base.clone();
        o.structs[i].indexed = !s.indexed;
        out.push((format!("struct `{}` indexed", s.name), o));
        let mut o = base.clone();
        o.structs[i].buffer = match s.buffer {
            None => Some("qa_buffer"),
            Some(_) => None,
        };
        out.push((format!("struct `{}` buffer", s.name), o));
        for (j, m) in s.members.iter().enumerate() {
            let mut o = base.clone();
            o.structs[i].members[j].storage = match m.storage {
                Storage::F32 => Storage::U32,
                Storage::Pad(n) => Storage::Pad(n + 1),
                _ => Storage::F32,
            };
            out.push((
                format!("struct `{}` member `{}` storage", s.name, m.name),
                o,
            ));
            let mut o = base.clone();
            o.structs[i].members[j].name = leak(format!("{}_qa", m.name));
            out.push((format!("struct `{}` member `{}` name", s.name, m.name), o));
        }
        // Two adjacent members exchanged: the repr(C) layout changes.
        if s.members.len() >= 2 && s.members[0] != s.members[1] {
            let mut o = base.clone();
            o.structs[i].members.swap(0, 1);
            out.push((format!("struct `{}` members 0 and 1 swapped", s.name), o));
        }
    }
    for (i, m) in base.quad.iter().enumerate() {
        let mut o = base.clone();
        o.quad[i].name = leak(format!("{}_qa", m.name));
        out.push((format!("QuadReduction `{}` name", m.name), o));
        let mut o = base.clone();
        o.quad[i].ty = match m.ty {
            Some("f32") => Some("f16"),
            Some(_) => Some("f32"),
            None => Some("u8"),
        };
        out.push((format!("QuadReduction `{}` type", m.name), o));
    }
    let mut o = base.clone();
    o.quad.pop();
    out.push(("QuadReduction last member removed".into(), o));
    out
}

#[test]
fn every_word_struct_member_and_reduction_member_changes_the_version() {
    let o = EditableLedger::new();
    assert!(
        !o.words.is_empty() && !o.structs.is_empty() && !o.quad.is_empty(),
        "the ledger has words, structs and QuadReduction members"
    );
    check_all_distinct("layout", every_layout_edit(&o));
}

negative_control!(
    every_word_struct_member_and_reduction_member_changes_the_version,
    "a word edited and edited back is the base ledger, so the change check must fail",
    expected = "the schema version did not change",
    {
        let mut o = EditableLedger::new();
        o.words[0].bits += 1;
        o.words[0].bits -= 1;
        check_all_distinct("layout", vec![("bits +1 −1".into(), o)]);
    }
);

// ---------------------------------------------------------------------------------------------------------------
// The continuation table, as payload §3 writes it, is hashed.

/// Payload §3's frozen table, transcribed from the corpus.
const INVERSE: [u32; 4] = [1, 0, 3, 2];
const CONT_SYMBOL: [[u32; 4]; 3] = [[0, 1, 2, 3], [2, 3, 0, 1], [3, 2, 1, 0]];
const CONTINUATION_INDEX: [[u32; 4]; 4] = [[0, 3, 1, 2], [3, 0, 2, 1], [1, 2, 0, 3], [2, 1, 3, 0]];

/// The table the version hashes is payload §3's: `inverse`, `cont_symbol`, `predecessor_symbol == cont_symbol`
/// (each digit map is an involution) and `continuation_index` with 3 at the inverse.
fn check_hashed_table(h: &Hashed) {
    assert_eq!(h.inverse, INVERSE, "the hashed table is not payload §3's");
    assert_eq!(
        h.cont_symbol, CONT_SYMBOL,
        "the hashed table is not payload §3's"
    );
    assert_eq!(
        h.predecessor_symbol, CONT_SYMBOL,
        "the hashed table is not payload §3's"
    );
    assert_eq!(
        h.continuation_index, CONTINUATION_INDEX,
        "the hashed table is not payload §3's"
    );
}

#[test]
fn the_hashed_continuation_table_is_payload_section_3s() {
    check_hashed_table(&Hashed::payload(&[], &[], &[]));
}

negative_control!(
    the_hashed_continuation_table_is_payload_section_3s,
    "a table with digits 1 and 2 exchanged is not payload §3's, so the table check must fail",
    expected = "the hashed table is not payload §3's",
    {
        let mut h = Hashed::payload(&[], &[], &[]);
        h.cont_symbol.swap(1, 2);
        check_hashed_table(&h);
    }
);

/// Exchanging digits 1 and 2 of `cont_symbol` gives another valid table (each digit still a permutation avoiding the
/// inverse) but changes what every stored word means: the version changes.
#[test]
fn reordering_the_continuation_digits_changes_the_version() {
    let mut o = EditableLedger::new();
    o.cont_symbol.swap(1, 2);
    let mut p = EditableLedger::new();
    p.cont_symbol.swap(0, 1);
    check_all_distinct(
        "continuation",
        vec![
            ("digits 1, 2 swapped".into(), o),
            ("digits 0, 1 swapped".into(), p),
        ],
    );
}

negative_control!(
    reordering_the_continuation_digits_changes_the_version,
    "a digit swapped with itself is no edit, so the change check must fail",
    expected = "the schema version did not change",
    {
        let mut o = EditableLedger::new();
        o.cont_symbol.swap(1, 1);
        check_all_distinct("continuation", vec![("digit 1 with itself".into(), o)]);
    }
);

// ---------------------------------------------------------------------------------------------------------------
// §3.8's five stored-bits entries are hashed by value, type and class, not citation.

/// The generation root's §3.8, "The hash": "the word's capacity and length sentinel (§3.3), the `horizon_steps` limit
/// (§3.1), the f16 pack clamp (payload §1) and the f16 subnormal floor, which today are all five entries".
const SECTION_3_8_HASHED: [&str; 5] = [
    "horizon_steps_max",
    "fgw_capacity",
    "fgw_length_sentinel",
    "f16_finite_max",
    "f16_min_subnormal",
];

fn with_register_edit(name: &str, edit: impl FnOnce(&mut ConstantBuilder)) -> EditableLedger {
    let mut o = EditableLedger::new();
    let k = o
        .register
        .iter_mut()
        .find(|k| k.name == name)
        .unwrap_or_else(|| panic!("the register holds `{name}`"));
    edit(k);
    o
}

fn number(k: &ConstantBuilder) -> f64 {
    match k.value {
        Some(Value::Exact(v)) | Some(Value::Threshold(v)) => v,
        _ => panic!("`{}` has a settled number", k.name),
    }
}

/// For `name`: a value edit, a type edit (exact ↔ threshold at the same number, and to calibration) and each other
/// class.
fn hashed_edits(name: &'static str) -> Vec<(String, EditableLedger)> {
    let k = *REGISTER
        .iter()
        .find(|k| k.name == name)
        .expect("in the register");
    let v = number(&k);
    let mut out = vec![
        (
            format!("`{name}` value ×2"),
            with_register_edit(name, |k| {
                k.value = Some(match k.value {
                    Some(Value::Threshold(_)) => Value::Threshold(v * 2.0),
                    _ => Value::Exact(v * 2.0),
                })
            }),
        ),
        (
            format!("`{name}` type flipped"),
            with_register_edit(name, |k| {
                k.value = Some(match k.value {
                    Some(Value::Threshold(_)) => Value::Exact(v),
                    _ => Value::Threshold(v),
                })
            }),
        ),
        (
            format!("`{name}` type calibration"),
            with_register_edit(name, |k| k.value = Some(Value::Calibration)),
        ),
    ];
    for class in [
        Admissibility::AchievableMaximum,
        Admissibility::ConservationLaw,
        Admissibility::CanonicalUnits,
    ] {
        if k.class != Some(class) {
            out.push((
                format!("`{name}` class {class:?}"),
                with_register_edit(name, |k| k.class = Some(class)),
            ));
        }
    }
    out
}

#[test]
fn each_hashed_register_entry_value_type_class_changes_the_version() {
    let mut edits = Vec::new();
    for name in SECTION_3_8_HASHED {
        edits.extend(hashed_edits(name));
    }
    check_all_distinct("register", edits);
}

negative_control!(
    each_hashed_register_entry_value_type_class_changes_the_version,
    "a class set to the one it already has is no edit, so the change check must fail",
    expected = "the schema version did not change",
    {
        let o = with_register_edit("f16_min_subnormal", |k| {
            k.class = Some(Admissibility::AchievableMaximum)
        });
        check_all_distinct("register", vec![("same class".into(), o)]);
    }
);

/// Every citation-only edit to `name` leaves the base version.
fn check_citation_free(name: &str) {
    let b = base_version();
    for c in [
        Citation::Corpus {
            file: "docs/design/principia_dd_generation_root.md",
            section: "qa another section",
        },
        Citation::PrinRs {
            commit: "0000000",
            path: "results/qa.md",
        },
        Citation::Calibration("REQ-QA-000"),
    ] {
        let o = with_register_edit(name, |k| k.citation = Some(c));
        assert_eq!(
            o.version(),
            b,
            "a citation-only edit to `{name}` changed the version"
        );
    }
    let o = with_register_edit(name, |k| k.citation = None);
    assert_eq!(
        o.version(),
        b,
        "a citation-only edit to `{name}` changed the version"
    );
}

#[test]
fn a_citation_only_edit_to_any_hashed_entry_leaves_the_version() {
    for name in SECTION_3_8_HASHED {
        check_citation_free(name);
    }
}

negative_control!(
    a_citation_only_edit_to_any_hashed_entry_leaves_the_version,
    "a register whose fgw_capacity value moved gives another version, so the unchanged check must fail",
    expected = "changed the version",
    {
        let o = with_register_edit("fgw_capacity", |k| k.value = Some(Value::Exact(75.0)));
        assert_eq!(
            o.version(),
            base_version(),
            "a citation-only edit to `fgw_capacity` changed the version"
        );
    }
);

/// Register entries outside §3.8's list, added and then edited in value, type, class and citation, never move the
/// version — including ones whose names extend a hashed name (a prefix match would wrongly hash them).
fn check_unhashed(names: &[&'static str]) {
    let b = base_version();
    for &name in names {
        let knob = ConstantBuilder {
            name,
            value: Some(Value::Exact(0.5)),
            class: Some(Admissibility::CanonicalUnits),
            citation: Some(Citation::Corpus {
                file: "docs/contracts/principia_render_contract.md",
                section: "qa",
            }),
            relative_basis: None,
            provisional: None,
        };
        for k in [
            knob,
            ConstantBuilder {
                value: Some(Value::Exact(7.0)),
                ..knob
            },
            ConstantBuilder {
                value: Some(Value::Calibration),
                citation: Some(Citation::Calibration("REQ-QA-001")),
                ..knob
            },
            ConstantBuilder {
                class: Some(Admissibility::ConservationLaw),
                ..knob
            },
        ] {
            let mut o = EditableLedger::new();
            o.register.push(k);
            assert_eq!(
                o.version(),
                b,
                "the unhashed entry `{name}` changed the version"
            );
        }
    }
}

#[test]
fn an_entry_that_does_not_decide_stored_bits_is_not_hashed() {
    check_unhashed(&[
        "qa_render_gamma",
        "qa_scheduler_budget",
        "fgw_capacity_display",
        "f16_finite_max_render",
        "horizon_steps_max2",
    ]);
}

negative_control!(
    an_entry_that_does_not_decide_stored_bits_is_not_hashed,
    "an entry named fgw_capacity, with another value and class, is the hashed entry, so the unchanged check must \
     fail on it",
    expected = "fgw_capacity",
    {
        let b = base_version();
        let mut o = EditableLedger::new();
        o.register.retain(|k| k.name != "fgw_capacity");
        o.register.push(ConstantBuilder {
            name: "fgw_capacity",
            value: Some(Value::Exact(0.5)),
            class: Some(Admissibility::CanonicalUnits),
            citation: None,
            relative_basis: None,
            provisional: None,
        });
        assert_eq!(o.version(), b, "the unhashed entry `fgw_capacity` changed the version");
    }
);

// ---------------------------------------------------------------------------------------------------------------
// The emitted constant is the computed hash, for the base ledger and for an edited one (seam 13: an edit
// to one ledger entry changes the generated artefact with it), and the checked-in file carries the base's.

fn emitted_literal(text: &str) -> u64 {
    let lines: Vec<&str> = text
        .lines()
        .filter(|l| l.contains("PAYLOAD_SCHEMA_VERSION"))
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect();
    assert_eq!(
        lines.len(),
        1,
        "PAYLOAD_SCHEMA_VERSION is declared once: {lines:?}"
    );
    let lit = lines[0]
        .split('=')
        .nth(1)
        .expect("a value")
        .trim()
        .trim_end_matches(';')
        .replace('_', "");
    let lit = lit.trim();
    if let Some(hex) = lit.strip_prefix("0x") {
        u64::from_str_radix(hex, 16).expect("a hex literal")
    } else {
        lit.parse().expect("a decimal literal")
    }
}

fn generated_rust(l: &ledger::schema::Ledger) -> String {
    gen::generate(l, gen::EMITTERS)
        .expect("the ledger generates")
        .into_iter()
        .find(|f| f.path.ends_with("generated.rs"))
        .expect("the Rust emitter writes generated.rs")
        .contents
}

/// A ledger edit that still passes generation: the first entry's provenance moved.
fn edited_ledger() -> ledger::schema::Ledger {
    let mut l = layout();
    let e = &mut l.entries[0];
    e.provenance = Some(match e.provenance {
        Some(Provenance::Kernel) => Provenance::Cpu,
        _ => Provenance::Kernel,
    });
    l
}

fn version_of(l: &ledger::schema::Ledger) -> u64 {
    let entries = gen::validate(l).expect("validates");
    let structs = payload::structs();
    schema_version(&Hashed::payload(&l.words, &entries, &structs)).expect("computed")
}

fn check_emitted_is_hash(l: &ledger::schema::Ledger, expected: u64) {
    assert_eq!(
        emitted_literal(&generated_rust(l)),
        expected,
        "the emitted version is not the ledger's hash"
    );
}

#[test]
fn the_emitted_constant_is_the_hash_of_base_and_edited_ledgers() {
    let base_l = layout();
    let edited = edited_ledger();
    assert_ne!(
        version_of(&base_l),
        version_of(&edited),
        "the edit is a ledger change"
    );
    check_emitted_is_hash(&base_l, version_of(&base_l));
    check_emitted_is_hash(&edited, version_of(&edited));
    assert_eq!(
        version_of(&base_l),
        base_version(),
        "Hashed::payload is the ledger's"
    );
}

negative_control!(
    the_emitted_constant_is_the_hash_of_base_and_edited_ledgers,
    "the edited ledger's generated file carries the edited hash, not the base's, so the check must fail",
    expected = "the emitted version is not the ledger's hash",
    check_emitted_is_hash(&edited_ledger(), version_of(&layout()))
);

fn check_checked_in(expected: u64) {
    let path = Path::new(crate::manifest_dir()).join("../kernel/src/payload/generated.rs");
    let text = std::fs::read_to_string(&path).expect("generated.rs reads");
    assert_eq!(
        emitted_literal(&text),
        expected,
        "the checked-in version is not the ledger's hash"
    );
}

/// The checked-in file was generated in another process (and, on CI, read on another machine): its literal equals
/// this process's hash, so the version is stable across runs and machines.
#[test]
fn the_checked_in_constant_is_the_hash() {
    check_checked_in(version_of(&layout()));
}

negative_control!(
    the_checked_in_constant_is_the_hash,
    "an edited ledger's hash is not the checked-in one, so the check must fail",
    expected = "the checked-in version is not the ledger's hash",
    check_checked_in(version_of(&edited_ledger()))
);

// ---------------------------------------------------------------------------------------------------------------
// No hand-bumped version number exists anywhere. No crate's hand-written source
// declares a schema-version constant; only the generated file carries one.

fn rust_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(dir).expect("reads").flatten() {
        let p = e.path();
        if p.is_dir() {
            if p.file_name().is_some_and(|n| n != "target") {
                rust_files(&p, out);
            }
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// The hand-written `.rs` files under `crates/*/src` that declare a `const`/`static` whose name contains
/// `SCHEMA_VERSION` or `PAYLOAD_VERSION` and gives it a numeric literal.
fn hand_versions(crates: &Path, generated: &[&str]) -> Vec<String> {
    let mut files = Vec::new();
    for c in std::fs::read_dir(crates).expect("crates/ reads").flatten() {
        let src = c.path().join("src");
        if src.is_dir() {
            rust_files(&src, &mut files);
        }
    }
    let mut found = Vec::new();
    for f in files {
        let s = f.to_string_lossy().replace('\\', "/");
        if generated.iter().any(|g| s.ends_with(g)) {
            continue;
        }
        let text = std::fs::read_to_string(&f).unwrap_or_default();
        for (n, line) in text.lines().enumerate() {
            let t = line.trim_start();
            let decl = t.starts_with("const ")
                || t.starts_with("pub const ")
                || t.starts_with("static ")
                || t.starts_with("pub static ")
                || t.starts_with("pub(crate) const ");
            let upper = t.to_ascii_uppercase();
            // A hand-bumped version is a numeric literal; an emitter's format string (`= {v:#018x}`) is not one.
            let literal = t.split_once('=').is_some_and(|(_, rhs)| {
                rhs.trim_start().starts_with(|ch: char| ch.is_ascii_digit())
            });
            if decl
                && literal
                && (upper.contains("SCHEMA_VERSION") || upper.contains("PAYLOAD_VERSION"))
            {
                found.push(format!("{s}:{}", n + 1));
            }
        }
    }
    found
}

fn check_no_hand_version(generated: &[&str]) {
    let crates = Path::new(crate::manifest_dir()).join("..");
    let found = hand_versions(&crates, generated);
    assert!(found.is_empty(), "a hand-written schema version: {found:?}");
}

#[test]
fn no_hand_written_schema_version_exists() {
    check_no_hand_version(&["kernel/src/payload/generated.rs"]);
}

negative_control!(
    no_hand_written_schema_version_exists,
    "without the generated file's exemption, its PAYLOAD_SCHEMA_VERSION is found, so the check must fail",
    expected = "a hand-written schema version",
    check_no_hand_version(&[])
);
