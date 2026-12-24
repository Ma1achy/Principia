//! The constants register's generation gate (dd_generation_root §3.8, "The constants register"): an entry without a
//! citation or an admissibility class refuses generation, naming the constant (REQ-SYS-001, REQ-SYS-005); a threshold
//! without a relative basis, or one not sitting between populations of its own distribution, is refused (REQ-VAL-006,
//! R-250); and the generator driver refuses to generate from a register the gate refuses.
//!
//! The register's `provisional` key (R-427; REQ-SYS-081; `constants_provisional_*`): a provisional entry builds and
//! its number reads at compile time like any other; one whose value is `calibration`, one that names no gate and one
//! citing a corpus section each fail generation naming the constant; the list by gate gives what the M1 gate left
//! marked (R-428, R-433): none for M1, the two floors, `eps_m01`, `tanh_sat` and the shape sphere's two tolerances
//! (TASK-M2-08) for M2, `r_pole` and `step_reversal_tol`, `step_reversal_edge_f64`, `step_reversal_edge_f32` and
//! `step_reversal_edge_max` (TASK-M3-02) and `nsub_table_max` (TASK-M3-03) for M3 (REQ-SYS-082), and the hatch is read
//! from its entries; the diverging fields' `x₀` are listed for M7 (REQ-COL-066).
//! The mark is not hashed: see `schema_version.rs`'s `constants_provisional_*`.

use ledger::constants::{
    gate, is_milestone, provisional_until, Admissibility, Citation, ConstantBuilder, Population,
    RelativeBasis, Value, DIVERGING_X0, HATCH_CYAN, HATCH_HALF_PERIOD, HATCH_VIOLET, LOG_FLOORS,
    LOG_FLOOR_D_MIN, REGISTER, SHAPE_ROUNDTRIP_BOUND, SHAPE_VEC_JS_TOL,
};
use ledger::gen::catalogue::numeric_view;
use ledger::gen::numeric::NumericView;
use ledger::gen::prelude::{self, Hatch};
use ledger::schema::Entry;
use ledger::version::{schema_version, Hashed};
use validation::negative_control;

const SOURCE: Citation = Citation::Corpus {
    file: "docs/read_first/principia_01_pitfalls.md",
    section: "3. Standing rules earned in this sequence",
};

/// A complete settled entry.
fn settled() -> ConstantBuilder {
    ConstantBuilder {
        name: "fx_constant",
        value: Some(Value::Exact(3.0)),
        class: Some(Admissibility::AchievableMaximum),
        citation: Some(SOURCE),
        relative_basis: None,
        provisional: None,
    }
}

/// The register `[entry]` refuses generation, with a message naming each of `names`.
fn check_refused_naming(entry: ConstantBuilder, names: &[&str]) {
    let message = match gate(&[settled(), entry]) {
        Ok(_) => panic!("generation was not refused"),
        Err(e) => e.to_string(),
    };
    for name in names {
        assert!(
            message.contains(name),
            "refused, but not naming `{name}`: {message}"
        );
    }
}

#[test]
fn constants_gate_without_citation_names_the_constant() {
    let entry = ConstantBuilder {
        name: "fx_uncited",
        citation: None,
        ..settled()
    };
    check_refused_naming(entry, &["fx_uncited", "citation"]);
}

negative_control!(
    constants_gate_without_citation_names_the_constant,
    "a cited entry is complete, so the refusal check must fail on it",
    expected = "generation was not refused",
    check_refused_naming(
        ConstantBuilder {
            name: "fx_uncited",
            ..settled()
        },
        &["fx_uncited"]
    )
);

#[test]
fn constants_gate_without_class_names_the_constant() {
    let entry = ConstantBuilder {
        name: "fx_unclassed",
        class: None,
        ..settled()
    };
    check_refused_naming(entry, &["fx_unclassed", "class"]);
}

negative_control!(
    constants_gate_without_class_names_the_constant,
    "a classed entry is complete, so the refusal check must fail on it",
    expected = "generation was not refused",
    check_refused_naming(
        ConstantBuilder {
            name: "fx_unclassed",
            ..settled()
        },
        &["fx_unclassed"]
    )
);

/// Every entry of `register` passes the gate, and each corpus citation names a file of this repository holding a
/// heading that is the cited section.
fn check_register(register: &[ConstantBuilder]) {
    if let Err(e) = gate(register) {
        panic!("the register is refused: {e}");
    }
    let root = format!("{}/../../", crate::manifest_dir());
    for entry in register {
        if let Some(Citation::Corpus { file, section }) = entry.citation {
            let text = std::fs::read_to_string(format!("{root}{file}"))
                .unwrap_or_else(|e| panic!("`{}` cites {file}: {e}", entry.name));
            let heading =
                |l: &str| l.starts_with('#') && l.trim_start_matches('#').trim() == section;
            assert!(
                text.lines().any(heading),
                "`{}` cites {file} § \"{section}\", no such heading",
                entry.name
            );
        }
    }
}

#[test]
fn constants_gate_the_register_passes_and_its_citations_resolve() {
    check_register(REGISTER);
}

negative_control!(
    constants_gate_the_register_passes_and_its_citations_resolve,
    "a citation of a section the file does not have must fail the resolve check",
    expected = "no such heading",
    check_register(&[ConstantBuilder {
        citation: Some(Citation::Corpus {
            file: "fixtures/ledger/rulings.md",
            section: "R-0 — no such ruling"
        }),
        ..settled()
    }])
);

/// A threshold at `value` with the relative basis `basis`.
fn threshold(name: &'static str, value: f64, basis: Option<RelativeBasis>) -> ConstantBuilder {
    ConstantBuilder {
        name,
        value: Some(Value::Threshold(value)),
        relative_basis: basis,
        ..settled()
    }
}

const fn population(name: &'static str, lo: f64, hi: f64, count: u64) -> Population {
    Population {
        name,
        lo,
        hi,
        count,
    }
}

/// A gap basis between `below` and `above`.
fn gap(below: Population, above: Population) -> Option<RelativeBasis> {
    Some(RelativeBasis::Gap {
        source: SOURCE,
        below,
        above,
    })
}

#[test]
fn constants_threshold_without_relative_basis_fails() {
    check_refused_naming(
        threshold("fx_cutoff", 2e-3, None),
        &["fx_cutoff", "no relative basis"],
    );
}

negative_control!(
    constants_threshold_without_relative_basis_fails,
    "a threshold set inside a measured gap is admissible, so the refusal check must fail on it",
    expected = "generation was not refused",
    check_refused_naming(
        threshold(
            "fx_cutoff",
            2e-3,
            gap(
                population("a", 1e-6, 1e-4, 1),
                population("b", 1e-2, 1.0, 1)
            )
        ),
        &["fx_cutoff"]
    )
);

/// The closure regression (pitfalls §3): an absolute cutoff of 2e-3 that sits inside the bound population's range.
/// The recorded fact is that 2e-3 lies inside it; the range's ends are this fixture's.
fn closure_cutoff(value: f64) -> ConstantBuilder {
    let bound = population("bound", 1e-6, 1e-1, 1);
    let escape = population("escape", 2e-1, 1.0, 1);
    threshold("closure_cutoff", value, gap(bound, escape))
}

#[test]
fn constants_threshold_closure_cutoff_inside_bound_range_fails() {
    check_refused_naming(closure_cutoff(2e-3), &["closure_cutoff", "bound"]);
}

negative_control!(
    constants_threshold_closure_cutoff_inside_bound_range_fails,
    "a cutoff inside the gap between the populations is admissible, so the refusal check must fail on it",
    expected = "generation was not refused",
    check_refused_naming(closure_cutoff(1.5e-1), &["closure_cutoff"])
);

/// The tau_display regression (philosophy §4.2): a threshold at the 0.4th percentile of its own distribution, inside
/// the one population of quads it was to split. It fails for sitting inside a population, at whatever percentile
/// (R-250). The populations' ends and counts are this fixture's.
fn tau_display(value: f64, percentile: f64, populations: &'static [Population]) -> ConstantBuilder {
    let basis = RelativeBasis::Distribution {
        source: SOURCE,
        percentile,
        populations,
    };
    threshold("tau_display", value, Some(basis))
}

const QUADS: &[Population] = &[population("quads", 1e-3, 1e2, 1000)];

/// A rare population holding 0.4% of the observations, separated by a gap from the rest: a threshold in the gap sits
/// at the 0.4th percentile and between populations, so it is admissible (R-250).
const RARE_AND_QUADS: &[Population] = &[
    population("rare", 1e-4, 1e-3, 4),
    population("quads", 1e-2, 1e2, 996),
];

#[test]
fn constants_threshold_tau_display_at_the_0_4th_percentile_fails() {
    check_refused_naming(
        tau_display(1.2e-3, 0.4, QUADS),
        &["tau_display", "quads", "whatever percentile"],
    );
}

negative_control!(
    constants_threshold_tau_display_at_the_0_4th_percentile_fails,
    "a threshold at the 0.4th percentile between two observed populations is admissible, so the refusal check must \
     fail on it",
    expected = "generation was not refused",
    check_refused_naming(tau_display(5e-3, 0.4, RARE_AND_QUADS), &["tau_display"])
);

#[test]
fn constants_threshold_recorded_percentile_must_equal_the_counts() {
    check_refused_naming(
        tau_display(5e-3, 50.0, RARE_AND_QUADS),
        &["tau_display", "50th percentile", "0.4th"],
    );
}

negative_control!(
    constants_threshold_recorded_percentile_must_equal_the_counts,
    "the percentile the counts give is admissible, so the refusal check must fail on it",
    expected = "generation was not refused",
    check_refused_naming(tau_display(5e-3, 0.4, RARE_AND_QUADS), &["tau_display"])
);

/// A gap threshold at 5e-3 whose lower population is `below`.
fn gap_above(below: Population) -> ConstantBuilder {
    threshold(
        "fx_gap",
        5e-3,
        gap(below, population("upper", 1e-2, 1.0, 1)),
    )
}

#[test]
fn constants_threshold_ill_formed_population_fails() {
    for below in [
        population("reversed", 1e-3, 1e-4, 1),
        population("unbounded", f64::NEG_INFINITY, 1e-4, 1),
        population("nan_end", f64::NAN, 1e-4, 1),
        population("empty", 1e-4, 1e-3, 0),
    ] {
        check_refused_naming(gap_above(below), &["fx_gap", below.name]);
    }
}

negative_control!(
    constants_threshold_ill_formed_population_fails,
    "a well-formed lower population is admissible, so the refusal check must fail on it",
    expected = "generation was not refused",
    check_refused_naming(gap_above(population("lower", 1e-4, 1e-3, 1)), &["fx_gap"])
);

#[test]
fn constants_gate_non_finite_value_fails() {
    for v in [f64::INFINITY, f64::NAN] {
        check_refused_naming(
            ConstantBuilder {
                name: "fx_infinite",
                value: Some(Value::Exact(v)),
                ..settled()
            },
            &["fx_infinite", "not finite"],
        );
        check_refused_naming(
            tau_display(v, 0.4, RARE_AND_QUADS),
            &["tau_display", "not finite"],
        );
    }
}

negative_control!(
    constants_gate_non_finite_value_fails,
    "a finite value is admissible, so the refusal check must fail on it",
    expected = "generation was not refused",
    check_refused_naming(
        ConstantBuilder {
            name: "fx_infinite",
            ..settled()
        },
        &["fx_infinite"]
    )
);

/// `gen::run_with_register` with `register` over the empty ledger, under a fresh root named `case`: it refuses,
/// naming each of `names`, and writes nothing.
fn check_driver_refuses(case: &str, register: &[ConstantBuilder], names: &[&str]) {
    let root = validation::kept_path!(case);
    let _ = std::fs::remove_dir_all(&root);
    let stub = |_: &[ledger::schema::Word], _: &[ledger::schema::Entry]| {
        vec![ledger::gen::Generated {
            path: std::path::PathBuf::from("gen/stub.txt"),
            contents: String::new(),
        }]
    };
    let result = ledger::gen::run_with_register(
        register,
        &ledger::schema::Ledger::default(),
        &[stub],
        &root,
    );
    let message = match result {
        Ok(_) => panic!("the driver generated"),
        Err(e) => e,
    };
    for name in names {
        assert!(
            message.contains(name),
            "refused, but not naming `{name}`: {message}"
        );
    }
    assert!(!root.exists(), "the refused driver wrote under {root:?}");
}

#[test]
fn constants_gate_incomplete_entry_refuses_the_generator_driver() {
    check_driver_refuses(
        "constants_gate_driver",
        &[ConstantBuilder {
            name: "fx_uncited",
            citation: None,
            ..settled()
        }],
        &["fx_uncited"],
    );
}

negative_control!(
    constants_gate_incomplete_entry_refuses_the_generator_driver,
    "a complete register lets the driver generate, so the refusal check must fail on it",
    expected = "the driver generated",
    check_driver_refuses(
        "constants_gate_driver_control",
        &[settled()],
        &["fx_constant"]
    )
);

// ── The `provisional` key (R-427; REQ-SYS-081) ──────────────────────────────────────────────────────────────────────

/// A well-formed provisional entry: a proposed number citing its calibration requirement, provisional until M1.
const FX_PROPOSED: ConstantBuilder = ConstantBuilder {
    name: "fx_proposed",
    value: Some(Value::Exact(0.25)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Calibration("REQ-FX-001")),
    relative_basis: None,
    provisional: Some("M1"),
};

/// Its number, read at compile time as any entry's is.
const FX_PROPOSED_NUMBER: f64 = FX_PROPOSED.number();

/// `d_min`'s log floor, read at compile time from its register entry, provisional until the M1 gate and confirmed there
/// (R-428).
const D_MIN_FLOOR: f64 = LOG_FLOOR_D_MIN.number();

/// Checks that `entry`, marked provisional, passes the gate beside a settled entry and keeps its mark and number.
fn check_provisional_builds(entry: ConstantBuilder) {
    let built = gate(&[settled(), entry])
        .unwrap_or_else(|e| panic!("the provisional entry is refused: {e}"));
    let k = built
        .iter()
        .find(|k| k.name == entry.name)
        .unwrap_or_else(|| panic!("`{}` is not built", entry.name));
    assert_eq!(k.provisional, entry.provisional, "the mark is lost");
    assert_eq!(Some(k.value), entry.value, "the value is lost");
    assert!(
        matches!(k.value, Value::Exact(v) | Value::Threshold(v) if v == entry.number()),
        "the number is lost"
    );
}

#[test]
fn constants_provisional_entry_builds_and_reads_its_number() {
    check_provisional_builds(FX_PROPOSED);
    check_provisional_builds(ConstantBuilder {
        value: Some(Value::Threshold(0.5)),
        relative_basis: gap(
            population("below", 0.1, 0.2, 3),
            population("above", 1.0, 2.0, 4),
        ),
        provisional: Some("M8"),
        ..FX_PROPOSED
    });
    assert_eq!(FX_PROPOSED_NUMBER, 0.25, "the compile-time read");
    assert_eq!(
        D_MIN_FLOOR,
        2f64.powi(-14),
        "`d_min`'s floor, read at compile time"
    );
}

negative_control!(
    constants_provisional_entry_builds_and_reads_its_number,
    "the same entry without its mark is a number citing a calibration requirement, which R-71 refuses",
    expected = "the provisional entry is refused",
    check_provisional_builds(ConstantBuilder {
        provisional: None,
        ..FX_PROPOSED
    })
);

#[test]
fn constants_provisional_unmarked_number_citing_calibration_fails_naming_it() {
    check_refused_naming(
        ConstantBuilder {
            name: "fx_unmarked",
            provisional: None,
            ..FX_PROPOSED
        },
        &["fx_unmarked", "R-71"],
    );
}

negative_control!(
    constants_provisional_unmarked_number_citing_calibration_fails_naming_it,
    "the same number marked provisional is well formed, so the refusal check must fail on it",
    expected = "generation was not refused",
    check_refused_naming(
        ConstantBuilder {
            name: "fx_unmarked",
            ..FX_PROPOSED
        },
        &["fx_unmarked"]
    )
);

#[test]
fn constants_provisional_calibration_value_fails_naming_it() {
    check_refused_naming(
        ConstantBuilder {
            name: "fx_proposed_pending",
            value: Some(Value::Calibration),
            ..FX_PROPOSED
        },
        &["fx_proposed_pending", "`calibration`", "R-427"],
    );
}

negative_control!(
    constants_provisional_calibration_value_fails_naming_it,
    "a provisional entry with its proposed number is well formed, so the refusal check must fail on it",
    expected = "generation was not refused",
    check_refused_naming(
        ConstantBuilder {
            name: "fx_proposed_pending",
            ..FX_PROPOSED
        },
        &["fx_proposed_pending"]
    )
);

#[test]
fn constants_provisional_without_a_gate_fails_naming_it() {
    for gate in [
        "", "M", "1", "m1", "M1a", "gate M1", "M-1", "M01", "M00", "M9", "M10", "M99", "gate",
        "M1 ", " M1", "M1.5", "MM1",
    ] {
        assert!(!is_milestone(gate), "`{gate}` read as a milestone");
        check_refused_naming(
            ConstantBuilder {
                name: "fx_proposed_ungated",
                provisional: Some(gate),
                ..FX_PROPOSED
            },
            &["fx_proposed_ungated", "names no gate"],
        );
    }
    for gate in ["M0", "M1", "M8"] {
        assert!(is_milestone(gate), "`{gate}` not read as a milestone");
    }
}

negative_control!(
    constants_provisional_without_a_gate_fails_naming_it,
    "a provisional entry naming the M1 gate is well formed, so the refusal check must fail on it",
    expected = "generation was not refused",
    check_refused_naming(
        ConstantBuilder {
            name: "fx_proposed_ungated",
            ..FX_PROPOSED
        },
        &["fx_proposed_ungated"]
    )
);

#[test]
fn constants_provisional_citing_a_corpus_section_fails_naming_it() {
    for citation in [
        SOURCE,
        Citation::PrinRs {
            commit: "0000000",
            path: "results/fx.md",
        },
    ] {
        check_refused_naming(
            ConstantBuilder {
                name: "fx_proposed_uncalibrated",
                citation: Some(citation),
                ..FX_PROPOSED
            },
            &[
                "fx_proposed_uncalibrated",
                "calibration requirement",
                "R-427",
            ],
        );
    }
}

negative_control!(
    constants_provisional_citing_a_corpus_section_fails_naming_it,
    "a provisional entry citing its calibration requirement is well formed, so the refusal check must fail on it",
    expected = "generation was not refused",
    check_refused_naming(
        ConstantBuilder {
            name: "fx_proposed_uncalibrated",
            ..FX_PROPOSED
        },
        &["fx_proposed_uncalibrated"]
    )
);

/// The entries R-427 marked provisional until the M1 gate: the six log floors and the hatch's numbers. The human
/// confirmed all nine there as proposed (R-428).
const M1_PROPOSED: [&str; 9] = [
    "log_floor_d_min",
    "log_floor_dE_max",
    "log_floor_dLz_max",
    "log_floor_closure_min",
    "log_floor_rho_ratio",
    "log_floor_r_min_pair_0",
    "hatch_violet",
    "hatch_cyan",
    "hatch_half_period",
];

/// The two of [`M1_PROPOSED`] confirmed provisionally at the M1 gate and marked provisional until M2 (R-419, R-428).
const UNTIL_M2: [&str; 2] = ["log_floor_rho_ratio", "log_floor_r_min_pair_0"];

/// The ruling that confirmed the M1 gate's entries (R-428), which each entry confirmed outright cites
/// (dd_generation_root §3.8, `provisional`).
const R428: &str = "R-428 — ";

/// The ruling that confirmed the M1 gate's other calibrations (R-433): `r_pole`, marked provisional until M3 citing
/// REQ-INT-086, and `n_norm_tol`, a confirmed entry citing R-433.
const R433: &str = "R-433 — ";

/// Checks that `register` passes the gate and lists, by gate, exactly the entries still provisional after the M1
/// gate (R-428, R-433): none for M1; `eps_m01` (REQ-DEC-039), `tanh_sat` (REQ-DEC-047), `k_max` and `gamma_k`
/// (REQ-CHART-044), `burrau_nu_half_tol` (REQ-VAL-118), the acute-angle Burrau charts' `burrau_theta_min` and
/// `burrau_theta_max` (REQ-CHART-045) and `burrau_theta_lz_k` and `burrau_theta_lz_fraction` (REQ-CHART-046), `burrau_theta_lz_gamma_k` (REQ-CHART-141), step 0's
/// skip tolerance `tau_i` (REQ-ENC-035), the f32 sinc's `sinc_cut` and `sinc_bound` (REQ-DEC-054), [`UNTIL_M2`], citing REQ-TOOL-163, and the shape sphere's
/// `shape_vec_js_tol` (REQ-CHART-049) and `shape_roundtrip_bound` (REQ-CHART-053), the round trip's `eps_phys`
/// (REQ-ENC-024), the lock's `lock_tolerance` and its re-solve's `lock_solve_tolerance` (REQ-CHART-158), and lookup's layer-3 `decode_sanity` (REQ-ENC-027) and layer-1 `zero_class` (REQ-ENC-037), and the
/// literature import's `literature_import_tol` (REQ-VAL-120), for M2; `r_pole`, citing REQ-INT-086, and `step_reversal_tol`, `step_reversal_edge_f64`, `step_reversal_edge_f32` and
/// `step_reversal_edge_max`, citing REQ-VAL-191 (TASK-M3-02), and `nsub_table_max`, citing REQ-INT-094 (TASK-M3-03), for
/// M3; `routing_agreement` and `ic_residual_bound`, each citing its calibration, for M8; none for M0; that the seven of [`M1_PROPOSED`]
/// confirmed outright are unmarked and cite R-428 in `rulings.md`, and `n_norm_tol` R-433; and that [`LOG_FLOORS`]
/// names the six floors' entries.
fn check_list_by_gate(register: &[ConstantBuilder]) {
    if let Err(e) = gate(register) {
        panic!("the register is refused: {e}");
    }
    assert!(
        provisional_until(register, "M1").is_empty(),
        "the entries provisional until M1: {:?}",
        provisional_until(register, "M1")
    );
    assert_eq!(
        provisional_until(register, "M2"),
        [
            "eps_m01",
            "tanh_sat",
            "k_max",
            "gamma_k",
            "burrau_nu_half_tol",
            "burrau_theta_min",
            "burrau_theta_max",
            "burrau_theta_lz_k",
            "burrau_theta_lz_fraction",
            "burrau_theta_lz_gamma_k",
            "tau_i",
            "sinc_cut",
            "sinc_bound",
            UNTIL_M2[0],
            UNTIL_M2[1],
            "shape_vec_js_tol",
            "shape_roundtrip_bound",
            "eps_phys",
            "lock_tolerance",
            "lock_solve_tolerance",
            "near_match_tolerance",
            "decode_sanity",
            "zero_class",
            "literature_import_tol"
        ],
        "the entries provisional until M2"
    );
    assert_eq!(
        provisional_until(register, "M3"),
        [
            "log_floor_dE_reg_max",
            "r_pole",
            "delta_dep",
            "step_reversal_tol",
            "step_reversal_edge_f64",
            "step_reversal_edge_f32",
            "step_reversal_edge_max",
            "nsub_table_max",
            "escape_window",
            "tau",
            "suspect_energy_threshold",
            "suspect_lz_threshold",
            "drift_lin_r_E",
            "drift_lin_r_Lz"
        ],
        "the entries provisional until M3"
    );
    let l_max = register.iter().find(|k| k.name == "nsub_table_max");
    assert_eq!(
        l_max.and_then(|k| k.citation),
        Some(Citation::Calibration("REQ-INT-094")),
        "`nsub_table_max`'s citation"
    );
    let r_pole = register.iter().find(|k| k.name == "r_pole");
    assert_eq!(
        r_pole.and_then(|k| k.citation),
        Some(Citation::Calibration("REQ-INT-086")),
        "`r_pole`'s citation"
    );
    for name in [
        "step_reversal_tol",
        "step_reversal_edge_f64",
        "step_reversal_edge_f32",
        "step_reversal_edge_max",
    ] {
        let entry = register.iter().find(|k| k.name == name);
        assert_eq!(
            entry.and_then(|k| k.citation),
            Some(Citation::Calibration("REQ-VAL-191")),
            "`{name}`'s citation"
        );
    }
    let tol = register.iter().find(|k| k.name == "n_norm_tol");
    assert!(
        tol.is_some_and(|k| k.provisional.is_none()
            && matches!(
                k.citation,
                Some(Citation::Corpus { file: "fixtures/ledger/rulings.md", section }) if section.starts_with(R433)
            )),
        "`n_norm_tol` is not a confirmed entry citing R-433: {tol:?}"
    );
    for gate in ["M0", ""] {
        assert!(
            provisional_until(register, gate).is_empty(),
            "entries provisional until `{gate}`"
        );
    }
    assert_eq!(
        provisional_until(register, "M4"),
        ["invariant_gradient_tol_eps", "welford_slope_tol_eps"],
        "the entries provisional until M4"
    );
    assert_eq!(
        provisional_until(register, "M8"),
        ["routing_agreement", "ic_residual_bound"],
        "the entries provisional until M8"
    );
    for name in M1_PROPOSED {
        let k = register
            .iter()
            .find(|k| k.name == name)
            .unwrap_or_else(|| panic!("`{name}` is not in the register"));
        if UNTIL_M2.contains(&name) {
            assert_eq!(
                k.citation,
                Some(Citation::Calibration("REQ-TOOL-163")),
                "`{name}`'s citation"
            );
        } else {
            assert!(
                matches!(
                    k.citation,
                    Some(Citation::Corpus { file: "fixtures/ledger/rulings.md", section }) if section.starts_with(R428)
                ),
                "`{name}`'s citation is not R-428: {:?}",
                k.citation
            );
        }
    }
    let floors: Vec<&str> = LOG_FLOORS.iter().map(|(_, k)| k.name).collect();
    // M1's six, and the regularised drift maximum's, proposed by TASK-M3-41 and provisional until M3 (R-605).
    let mut want = M1_PROPOSED[..6].to_vec();
    want.insert(2, "log_floor_dE_reg_max");
    assert_eq!(floors, want, "the floors' entries");
    for (field, k) in LOG_FLOORS {
        assert_eq!(k.name, format!("log_floor_{field}"), "`{field}`'s entry");
    }
}

#[test]
fn constants_provisional_the_list_by_gate_lists_none_at_m1() {
    check_list_by_gate(REGISTER);
}

negative_control!(
    constants_provisional_the_list_by_gate_lists_none_at_m1,
    "a register whose hatch stripe width is still provisional until M1 lists it for M1",
    expected = "the entries provisional until M1",
    {
        let mut register = REGISTER.to_vec();
        for k in register
            .iter_mut()
            .filter(|k| k.name == "hatch_half_period")
        {
            k.provisional = Some("M1");
            k.citation = Some(Citation::Calibration("REQ-COL-055"));
        }
        check_list_by_gate(&register);
    }
);

/// Checks that `register` lists, for the M7 gate, exactly Chart position's colour slot's calibrations, the diverging
/// fields' `x₀`, `E_0`'s and `Lz_0`'s, and the Chazy classifier's four parameters; that each diverging `x₀` is 1, in
/// canonical units, citing the diverging fields' calibration (dd_generation_root §3.8); and that [`DIVERGING_X0`]
/// names each field's entry, `diverging_x0_<field>`.
fn check_diverging_x0(register: &[ConstantBuilder]) {
    if let Err(e) = gate(register) {
        panic!("the register is refused: {e}");
    }
    assert_eq!(
        provisional_until(register, "M7"),
        [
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
            "diverging_x0_E_0",
            "diverging_x0_Lz_0",
            "chazy_epsilon",
            "chazy_h_far",
            "chazy_os_ratio",
            "chazy_delta",
        ],
        "the entries provisional until M7"
    );
    for name in ["diverging_x0_E_0", "diverging_x0_Lz_0"] {
        let k = register
            .iter()
            .find(|k| k.name == name)
            .unwrap_or_else(|| panic!("`{name}` is not in the register"));
        assert_eq!(k.value, Some(Value::Exact(1.0)), "`{name}`'s value");
        assert_eq!(
            k.class,
            Some(Admissibility::CanonicalUnits),
            "`{name}`'s class"
        );
        assert_eq!(
            k.citation,
            Some(Citation::Calibration("REQ-COL-066")),
            "`{name}`'s citation"
        );
    }
    for (field, k) in DIVERGING_X0 {
        assert_eq!(k.name, format!("diverging_x0_{field}"), "`{field}`'s entry");
    }
    let fields: Vec<&str> = DIVERGING_X0.iter().map(|(f, _)| *f).collect();
    assert_eq!(
        fields,
        ["E_0", "Lz_0"],
        "the fields with an x₀ of their own"
    );
}

#[test]
fn constants_provisional_the_diverging_x0_wait_for_m7() {
    check_diverging_x0(REGISTER);
}

negative_control!(
    constants_provisional_the_diverging_x0_wait_for_m7,
    "a register whose `Lz_0` x₀ has lost its mark lists only `E_0`'s for M7",
    expected = "the entries provisional until M7",
    {
        let mut register = REGISTER.to_vec();
        for k in register
            .iter_mut()
            .filter(|k| k.name == "diverging_x0_Lz_0")
        {
            k.provisional = None;
            k.citation = Some(SOURCE);
        }
        check_diverging_x0(&register);
    }
);

/// `k` is `tau` as R-173 and R-427 make it: `10⁻³`, provisional until the M3 gate, citing REQ-EVT-025, the calibration
/// that confirms it there.
fn check_tau(k: &ConstantBuilder) {
    assert_eq!(k.value, Some(Value::Exact(1e-3)), "`tau`'s value");
    assert_eq!(k.provisional, Some("M3"), "`tau`'s mark");
    assert_eq!(
        k.citation,
        Some(Citation::Calibration("REQ-EVT-025")),
        "`tau`'s citation"
    );
}

/// The register's `tau`.
fn register_tau() -> ConstantBuilder {
    *REGISTER
        .iter()
        .find(|k| k.name == "tau")
        .expect("`tau` is not in the register")
}

#[test]
fn constants_provisional_tau_waits_for_m3() {
    check_tau(&register_tau());
}

negative_control!(
    constants_provisional_tau_waits_for_m3,
    "a settled `tau` drops out of the M3 gate's report and no longer blocks it",
    expected = "`tau`'s mark",
    check_tau(&ConstantBuilder {
        provisional: None,
        ..register_tau()
    })
);

/// Checks that `hatch` is the confirmed hatch (REQ-COL-055, R-428), violet `#9B00FF` and cyan `#48FFFF` in 4 px
/// stripes, and that the register's entries hold those numbers.
fn check_hatch(hatch: Hatch) {
    assert_eq!(
        hatch,
        Hatch {
            colours: [[0x9b, 0x00, 0xff], [0x48, 0xff, 0xff]],
            half_period: 4,
        },
        "the hatch"
    );
    assert_eq!(
        [HATCH_VIOLET, HATCH_CYAN, HATCH_HALF_PERIOD].map(|k| k.number()),
        [f64::from(0x9b00ff), f64::from(0x48ffff), 4.0],
        "the hatch's register entries"
    );
}

#[test]
fn constants_provisional_hatch_reads_its_entries() {
    check_hatch(prelude::hatch());
}

negative_control!(
    constants_provisional_hatch_reads_its_entries,
    "the hatch's colours swapped",
    expected = "the hatch",
    {
        let mut h = prelude::hatch();
        h.colours.swap(0, 1);
        check_hatch(h);
    }
);

/// The shape sphere's two proposals read as TASK-M2-08 proposes them (REQ-CHART-049, REQ-CHART-053): `shape_vec_js_tol`
/// is 16ε = 2⁻⁴⁸, ε the f64 epsilon, and `shape_roundtrip_bound` is `1e-13`.
fn check_shape_tolerances(js_tol: f64, roundtrip: f64) {
    assert_eq!(js_tol, 16.0 * f64::EPSILON, "shape_vec_js_tol is not 16ε");
    assert_eq!(js_tol, 2f64.powi(-48), "shape_vec_js_tol is not 2⁻⁴⁸");
    assert_eq!(roundtrip, 1e-13, "shape_roundtrip_bound is not 1e-13");
}

#[test]
fn constants_provisional_shape_tolerances_read_their_proposals() {
    check_shape_tolerances(SHAPE_VEC_JS_TOL.number(), SHAPE_ROUNDTRIP_BOUND.number());
}

negative_control!(
    constants_provisional_shape_tolerances_read_their_proposals,
    "a tolerance of 8ε must fail",
    expected = "shape_vec_js_tol is not 16ε",
    check_shape_tolerances(8.0 * f64::EPSILON, SHAPE_ROUNDTRIP_BOUND.number())
);

fn complete(name: &'static str) -> ConstantBuilder {
    ConstantBuilder {
        name,
        value: Some(Value::Exact(1.0)),
        class: Some(Admissibility::CanonicalUnits),
        citation: Some(SOURCE),
        relative_basis: None,
        provisional: None,
    }
}

/// `register` is refused by the generation gate, and the refusal names each of `names`.
fn register_refused_naming(register: &[ConstantBuilder], names: &[&str]) {
    let message = match gate(register) {
        Ok(_) => panic!("the gate admitted the register"),
        Err(e) => e.to_string(),
    };
    for name in names {
        assert!(
            message.contains(name),
            "refused, but the refusal does not name `{name}`: {message}"
        );
    }
}

// A missing citation or class is refused, naming each offending constant.

fn uncited_and_unclassed(
    uncited: Option<Citation>,
    unclassed: Option<Admissibility>,
) -> Vec<ConstantBuilder> {
    vec![
        complete("qa_fine"),
        ConstantBuilder {
            citation: uncited,
            ..complete("qa_uncited")
        },
        ConstantBuilder {
            class: unclassed,
            ..complete("qa_unclassed")
        },
    ]
}

#[test]
fn constants_gate_names_every_incomplete_constant() {
    register_refused_naming(
        &uncited_and_unclassed(None, None),
        &["qa_uncited", "qa_unclassed"],
    );
}

negative_control!(
    constants_gate_names_every_incomplete_constant,
    "with both entries complete the gate admits the register, so the refusal check must fail",
    expected = "the gate admitted the register",
    register_refused_naming(
        &uncited_and_unclassed(Some(SOURCE), Some(Admissibility::ConservationLaw)),
        &["qa_uncited"]
    )
);

#[test]
fn constants_gate_refuses_a_missing_value() {
    register_refused_naming(
        &[ConstantBuilder {
            value: None,
            ..complete("qa_valueless")
        }],
        &["qa_valueless"],
    );
}

negative_control!(
    constants_gate_refuses_a_missing_value,
    "an entry with a value is complete, so the refusal check must fail",
    expected = "the gate admitted the register",
    register_refused_naming(&[complete("qa_valueless")], &["qa_valueless"])
);

// A value is pending exactly when its citation is its calibration requirement.

#[test]
fn constants_gate_pending_value_must_cite_its_calibration_requirement() {
    // A pending value cited to a corpus section, and a settled value cited to a calibration requirement.
    register_refused_naming(
        &[ConstantBuilder {
            value: Some(Value::Calibration),
            ..complete("qa_pending_uncalibrated")
        }],
        &["qa_pending_uncalibrated"],
    );
    register_refused_naming(
        &[ConstantBuilder {
            citation: Some(Citation::Calibration("REQ-QA-000")),
            ..complete("qa_settled_but_calibration")
        }],
        &["qa_settled_but_calibration"],
    );
}

negative_control!(
    constants_gate_pending_value_must_cite_its_calibration_requirement,
    "a pending value citing its calibration requirement is admissible, so the refusal check must fail",
    expected = "the gate admitted the register",
    register_refused_naming(
        &[ConstantBuilder {
            value: Some(Value::Calibration),
            citation: Some(Citation::Calibration("REQ-QA-000")),
            ..complete("qa_pending")
        }],
        &["qa_pending"]
    )
);

// Thresholds.

const fn single_population(name: &'static str, lo: f64, hi: f64) -> Population {
    Population {
        name,
        lo,
        hi,
        count: 1,
    }
}

fn complete_threshold(name: &'static str, v: f64, basis: Option<RelativeBasis>) -> ConstantBuilder {
    ConstantBuilder {
        value: Some(Value::Threshold(v)),
        relative_basis: basis,
        ..complete(name)
    }
}

fn distribution(percentile: f64, populations: &'static [Population]) -> Option<RelativeBasis> {
    Some(RelativeBasis::Distribution {
        source: SOURCE,
        percentile,
        populations,
    })
}

/// The closure regression under a distribution basis: 2e-3 inside the bound population's range (pitfalls §3), with
/// the escape population above it. The ranges' ends are this fixture's; the recorded fact is that 2e-3 is inside.
const CLOSURE: &[Population] = &[
    single_population("bound", 1e-7, 1e-1),
    single_population("escape", 1.0, 10.0),
];

#[test]
fn constants_threshold_closure_inside_bound_range_fails_under_a_distribution_basis() {
    register_refused_naming(
        &[complete_threshold(
            "closure_cutoff",
            2e-3,
            distribution(50.0, CLOSURE),
        )],
        &["closure_cutoff", "bound"],
    );
}

negative_control!(
    constants_threshold_closure_inside_bound_range_fails_under_a_distribution_basis,
    "a cutoff between the bound and escape populations separates them, so the refusal check must fail",
    expected = "the gate admitted the register",
    register_refused_naming(
        &[complete_threshold("closure_cutoff", 0.5, distribution(50.0, CLOSURE))],
        &["closure_cutoff"]
    )
);

/// Two populations the fixture threshold 0.5 lies between.
const SPLIT: &[Population] = &[
    single_population("smooth", 1e-3, 1e-1),
    single_population("structured", 1.0, 1e2),
];

/// A threshold separates populations. One below every population, or
/// above every one, separates nothing.
fn outside_every_population(v: f64) {
    register_refused_naming(
        &[complete_threshold(
            "qa_outside",
            v,
            distribution(50.0, SPLIT),
        )],
        &["qa_outside"],
    );
}

#[test]
fn constants_threshold_beyond_every_population_separates_nothing() {
    outside_every_population(1e-5);
    outside_every_population(1e5);
}

negative_control!(
    constants_threshold_beyond_every_population_separates_nothing,
    "a threshold between the two populations separates them, so the refusal check must fail",
    expected = "the gate admitted the register",
    outside_every_population(0.5)
);

// The register's layout-level entries.

/// The values the register must hold, each derived here from its definition rather than copied.
fn m0_values() -> Vec<f64> {
    let horizon = f64::from(u16::MAX); // the greatest count the exact u16 `times` holds
    let capacity = 1.0 + ((121.0 - 2.0) / 3f64.log2()).floor(); // payload §3
    let sentinel = f64::from((1u32 << 7) - 1); // payload §3: the 7-bit length field's greatest value
    let f16_max = (2.0 - 2f64.powi(-10)) * 2f64.powi(15); // binary16's greatest finite value
    vec![horizon, capacity, sentinel, f16_max]
}

/// Every value of `m0_values` is in `register`, settled and passing the gate; no entry is the dropped diffusion
/// sentinel −1.0.
fn check_m0_register(register: &[ConstantBuilder]) {
    let built = gate(register).unwrap_or_else(|e| panic!("the register is refused: {e}"));
    let settled: Vec<f64> = built
        .iter()
        .filter_map(|c| match c.value {
            Value::Exact(v) | Value::Threshold(v) => Some(v),
            Value::Calibration => None,
        })
        .collect();
    for v in m0_values() {
        assert!(
            settled.contains(&v),
            "the register lacks the M0 value {v}: {settled:?}"
        );
    }
    assert!(
        !settled.contains(&-1.0),
        "the register holds a diffusion sentinel −1.0, which the register dropped"
    );
    assert_eq!(
        ledger::check::F16_MAX,
        m0_values()[3],
        "the layout check's f16 bound is not binary16's greatest finite value"
    );
}

#[test]
fn constants_register_holds_the_values() {
    assert_eq!(m0_values(), [65535.0, 76.0, 127.0, 65504.0]);
    check_m0_register(REGISTER);
}

negative_control!(
    constants_register_holds_the_values,
    "a register without the word capacity must fail the check",
    expected = "the register lacks the M0 value 76",
    check_m0_register(&[
        ledger::constants::HORIZON_STEPS_MAX,
        ledger::constants::FGW_LENGTH_SENTINEL,
        ledger::constants::F16_FINITE_MAX,
    ])
);

fn threshold_at_percentile(
    name: &'static str,
    v: f64,
    percentile: f64,
    populations: &'static [Population],
) -> ConstantBuilder {
    ConstantBuilder {
        name,
        value: Some(Value::Threshold(v)),
        class: Some(Admissibility::CanonicalUnits),
        citation: Some(SOURCE),
        relative_basis: Some(RelativeBasis::Distribution {
            source: SOURCE,
            percentile,
            populations,
        }),
        provisional: None,
    }
}

/// `entry` is refused by the generation gate, and the refusal names each of `names`.
fn entry_refused_naming(entry: ConstantBuilder, names: &[&str]) {
    let message = match gate(&[entry]) {
        Ok(_) => panic!("the gate admitted the register"),
        Err(e) => e.to_string(),
    };
    for name in names {
        assert!(
            message.contains(name),
            "refused, but the refusal does not name `{name}`: {message}"
        );
    }
}

/// `entry` is admitted by the generation gate.
fn admitted(entry: ConstantBuilder) {
    if let Err(e) = gate(&[entry]) {
        panic!("the gate refused an admissible threshold: {e}");
    }
}

// ---- A threshold inside a population fails at whatever percentile, even with neighbours on both sides ----

/// A thin population `mid` holding the threshold 5e-3, with `low` (4 of 1000 observations) wholly below and `high`
/// wholly above. The recorded 0.4th percentile is the one the counts give (4 of 1000 wholly below), so nothing but
/// the threshold's lying inside `mid` makes it inadmissible.
const MID_HOLDS_IT: &[Population] = &[
    population("low", 1e-4, 1e-3, 4),
    population("mid", 4e-3, 6e-3, 1),
    population("high", 1e-2, 1e2, 995),
];

#[test]
fn threshold_inside_a_population_fails_with_populations_below_and_above() {
    entry_refused_naming(
        threshold_at_percentile("tau_display", 5e-3, 0.4, MID_HOLDS_IT),
        &["tau_display", "mid"],
    );
}

negative_control!(
    threshold_inside_a_population_fails_with_populations_below_and_above,
    "with `mid` moved wholly above the threshold, the same 0.4th percentile sits between populations and is \
     admissible, so the refusal must fail",
    expected = "the gate admitted the register",
    {
        const MID_ABOVE: &[Population] = &[
            population("low", 1e-4, 1e-3, 4),
            population("mid", 6e-3, 8e-3, 1),
            population("high", 1e-2, 1e2, 995),
        ];
        entry_refused_naming(threshold_at_percentile("tau_display", 5e-3, 0.4, MID_ABOVE), &["tau_display"])
    }
);

// ---- One between populations passes at whatever percentile, its percentile derived from the counts ----

const RARE_LOW: &[Population] = &[
    population("low", 1e-4, 1e-3, 1),
    population("high", 1e-2, 1e2, 999),
];
const EVEN: &[Population] = &[
    population("low", 1e-4, 1e-3, 500),
    population("high", 1e-2, 1e2, 500),
];
const RARE_HIGH: &[Population] = &[
    population("low", 1e-4, 1e-3, 999),
    population("high", 1e-2, 1e2, 1),
];
/// Two populations wholly below: the percentile counts both (3 + 1 of 1000), not the nearest alone.
const TWO_BELOW: &[Population] = &[
    population("lower", 1e-5, 1e-4, 3),
    population("low", 2e-4, 1e-3, 1),
    population("high", 1e-2, 1e2, 996),
];

/// The threshold 5e-3 between `low` and `high` of each fixture, recording the percentile its counts give; `v` for
/// the control.
fn between_at_whatever_percentile(v: f64) {
    admitted(threshold_at_percentile("qa_between", v, 0.1, RARE_LOW));
    admitted(threshold_at_percentile("qa_between", v, 50.0, EVEN));
    admitted(threshold_at_percentile("qa_between", v, 99.9, RARE_HIGH));
    admitted(threshold_at_percentile("qa_between", v, 0.4, TWO_BELOW));
}

#[test]
fn threshold_between_populations_passes_at_whatever_percentile() {
    between_at_whatever_percentile(5e-3);
}

negative_control!(
    threshold_between_populations_passes_at_whatever_percentile,
    "the same thresholds moved inside the `low` population are inadmissible, so the admission check must fail",
    expected = "the gate refused an admissible threshold",
    between_at_whatever_percentile(5e-4)
);

// Provisional-entry fixtures.

/// A well-formed provisional entry: a proposed exact number, citing its calibration requirement, until the M1 gate.
const PROPOSED: ConstantBuilder = ConstantBuilder {
    name: "qa_proposed",
    value: Some(Value::Exact(0.25)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Calibration("REQ-QA-001")),
    relative_basis: None,
    provisional: Some("M1"),
};

/// A provisional entry's number, read in a const context.
const PROPOSED_NUMBER: f64 = PROPOSED.number();

/// A corpus citation, the kind a provisional entry must not carry.
const CORPUS: Citation = Citation::Corpus {
    file: "docs/design/principia_dd_generation_root.md",
    section: "3.8 Metadata schema (what every entry must carry)",
};

/// A gap basis with populations below and above 0.5, so a threshold of 0.5 sits in the gap.
const BELOW: Population = Population {
    name: "qa_below",
    lo: 0.1,
    hi: 0.2,
    count: 3,
};
const ABOVE: Population = Population {
    name: "qa_above",
    lo: 0.8,
    hi: 0.9,
    count: 4,
};

fn refusal(k: ConstantBuilder) -> Option<String> {
    gate(&[k]).err().map(|e| format!("{e} {e:?}"))
}

/// `k` passes the generation gate.
fn check_admitted(k: ConstantBuilder) {
    if let Some(e) = refusal(k) {
        panic!("the gate refused `{}`: {e}", k.name);
    }
}

/// `k` is refused by the generation gate, and the refusal names it.
fn check_refused(k: ConstantBuilder) {
    let e = refusal(k).unwrap_or_else(|| panic!("the gate admitted `{}`", k.name));
    assert!(
        e.contains(k.name),
        "the refusal does not name `{}`: {e}",
        k.name
    );
}

// A provisional entry builds and reads like any other.

#[test]
fn constants_provisional_entry_builds_and_reads_at_compile_time() {
    check_admitted(PROPOSED);
    assert_eq!(
        PROPOSED_NUMBER, 0.25,
        "the provisional number read at compile time"
    );
    // A proposed threshold, with its relative basis, is admitted too ("its proposed number or threshold").
    check_admitted(ConstantBuilder {
        name: "qa_proposed_threshold",
        value: Some(Value::Threshold(0.5)),
        relative_basis: Some(RelativeBasis::Gap {
            source: CORPUS,
            below: BELOW,
            above: ABOVE,
        }),
        ..PROPOSED
    });
    // Every gate from M0 to M8 is a gate a provisional entry may name.
    for g in ["M0", "M1", "M2", "M3", "M4", "M5", "M6", "M7", "M8"] {
        check_admitted(ConstantBuilder {
            provisional: Some(g),
            ..PROPOSED
        });
    }
}

negative_control!(
    constants_provisional_entry_builds_and_reads_at_compile_time,
    "a provisional entry with no proposed number is refused, so the admission check must fail on it",
    expected = "the gate refused",
    check_admitted(ConstantBuilder {
        value: Some(Value::Calibration),
        ..PROPOSED
    })
);

// The refusals of a provisional entry, each naming the constant.

#[test]
fn constants_provisional_refuses_a_citation_not_a_calibration_requirement() {
    check_refused(ConstantBuilder {
        name: "qa_corpus_cited",
        citation: Some(CORPUS),
        ..PROPOSED
    });
    check_refused(ConstantBuilder {
        name: "qa_uncited",
        citation: None,
        ..PROPOSED
    });
}

negative_control!(
    constants_provisional_refuses_a_citation_not_a_calibration_requirement,
    "a calibration citation is the proposal's own, so the refusal check must fail on it",
    expected = "the gate admitted",
    check_refused(ConstantBuilder {
        name: "qa_corpus_cited",
        ..PROPOSED
    })
);

/// The rest of the gate binds a provisional entry: a non-finite number, and a threshold with no relative basis.
#[test]
fn constants_provisional_the_other_gate_rules_still_bind() {
    for v in [f64::NAN, f64::INFINITY] {
        check_refused(ConstantBuilder {
            name: "qa_non_finite",
            value: Some(Value::Exact(v)),
            ..PROPOSED
        });
    }
    check_refused(ConstantBuilder {
        name: "qa_threshold_no_basis",
        value: Some(Value::Threshold(0.5)),
        ..PROPOSED
    });
    check_refused(ConstantBuilder {
        name: "qa_no_class",
        class: None,
        ..PROPOSED
    });
}

negative_control!(
    constants_provisional_the_other_gate_rules_still_bind,
    "a finite proposed threshold in its gap is admitted, so the refusal check must fail on it",
    expected = "the gate admitted",
    check_refused(ConstantBuilder {
        name: "qa_threshold_no_basis",
        value: Some(Value::Threshold(0.5)),
        relative_basis: Some(RelativeBasis::Gap {
            source: CORPUS,
            below: BELOW,
            above: ABOVE,
        }),
        ..PROPOSED
    })
);

// The list by gate.

/// How a provisional-table entry stands after the M1 gate.
#[derive(Clone, Copy, Debug)]
enum Stand {
    /// Confirmed at the M1 gate: unmarked, citing the confirming heading in `rulings.md`.
    Confirmed,
    /// Provisional until the gate, citing the calibration requirement.
    Until(&'static str, &'static str),
}

/// Every provisional register entry with its gate and calibration requirement, and the entries confirmed at the M1
/// gate. A snapshot of the register: when an entry's gate or requirement moves, this table moves with it.
const TABLE: [(&str, Stand); 96] = [
    ("log_floor_d_min", Stand::Confirmed),
    ("log_floor_dE_max", Stand::Confirmed),
    ("log_floor_dLz_max", Stand::Confirmed),
    ("log_floor_dE_reg_max", Stand::Until("M3", "REQ-PAY-111")),
    ("log_floor_closure_min", Stand::Confirmed),
    ("log_floor_rho_ratio", Stand::Until("M2", "REQ-TOOL-163")),
    ("log_floor_r_min_pair_0", Stand::Until("M2", "REQ-TOOL-163")),
    ("hatch_violet", Stand::Confirmed),
    ("hatch_cyan", Stand::Confirmed),
    ("hatch_half_period", Stand::Confirmed),
    ("eps_m01", Stand::Until("M2", "REQ-DEC-039")),
    ("r_pole", Stand::Until("M3", "REQ-INT-086")),
    ("tanh_sat", Stand::Until("M2", "REQ-DEC-047")),
    ("k_max", Stand::Until("M2", "REQ-CHART-044")),
    ("gamma_k", Stand::Until("M2", "REQ-CHART-044")),
    ("diverging_x0_E_0", Stand::Until("M7", "REQ-COL-066")),
    ("diverging_x0_Lz_0", Stand::Until("M7", "REQ-COL-066")),
    ("shape_vec_js_tol", Stand::Until("M2", "REQ-CHART-049")),
    ("shape_roundtrip_bound", Stand::Until("M2", "REQ-CHART-053")),
    ("eps_phys", Stand::Until("M2", "REQ-ENC-024")),
    ("lock_tolerance", Stand::Until("M2", "REQ-CHART-158")),
    ("lock_solve_tolerance", Stand::Until("M2", "REQ-CHART-158")),
    ("near_match_tolerance", Stand::Until("M2", "REQ-GUI-428")),
    (
        "invariant_gradient_tol_eps",
        Stand::Until(
            "M4",
            "render contract Part 6, Cross-check views: the chart gradient's tolerance",
        ),
    ),
    (
        "welford_slope_tol_eps",
        Stand::Until(
            "M4",
            "render contract Part 6, Cross-check views: the diffusion slope's tolerance",
        ),
    ),
    ("decode_sanity", Stand::Until("M2", "REQ-ENC-027")),
    ("zero_class", Stand::Until("M2", "REQ-ENC-037")),
    ("literature_import_tol", Stand::Until("M2", "REQ-VAL-120")),
    ("burrau_nu_half_tol", Stand::Until("M2", "REQ-VAL-118")),
    ("burrau_theta_min", Stand::Until("M2", "REQ-CHART-045")),
    ("burrau_theta_max", Stand::Until("M2", "REQ-CHART-045")),
    ("burrau_theta_lz_k", Stand::Until("M2", "REQ-CHART-046")),
    (
        "burrau_theta_lz_fraction",
        Stand::Until("M2", "REQ-CHART-046"),
    ),
    (
        "burrau_theta_lz_gamma_k",
        Stand::Until("M2", "REQ-CHART-141"),
    ),
    ("step_reversal_tol", Stand::Until("M3", "REQ-VAL-191")),
    ("step_reversal_edge_f64", Stand::Until("M3", "REQ-VAL-191")),
    ("step_reversal_edge_f32", Stand::Until("M3", "REQ-VAL-191")),
    ("step_reversal_edge_max", Stand::Until("M3", "REQ-VAL-191")),
    ("nsub_table_max", Stand::Until("M3", "REQ-INT-094")),
    (
        "suspect_energy_threshold",
        Stand::Until("M3", "REQ-INT-085"),
    ),
    ("suspect_lz_threshold", Stand::Until("M3", "REQ-INT-085")),
    ("drift_lin_r_E", Stand::Until("M3", "REQ-TOOL-150")),
    ("drift_lin_r_Lz", Stand::Until("M3", "REQ-TOOL-150")),
    ("tau_i", Stand::Until("M2", "REQ-ENC-035")),
    ("sinc_cut", Stand::Until("M2", "REQ-DEC-054")),
    ("sinc_bound", Stand::Until("M2", "REQ-DEC-054")),
    ("escape_window", Stand::Until("M3", "REQ-EVT-033")),
    ("tau", Stand::Until("M3", "REQ-EVT-025")),
    ("chazy_epsilon", Stand::Until("M7", "REQ-EVT-028")),
    ("chazy_h_far", Stand::Until("M7", "REQ-EVT-029")),
    ("chazy_os_ratio", Stand::Until("M7", "REQ-EVT-030")),
    ("chazy_delta", Stand::Until("M7", "REQ-EVT-029")),
    ("delta_dep", Stand::Until("M3", "REQ-VAL-055")),
    ("chart_slot_sphere_l0", Stand::Until("M7", CHART_SLOT)),
    ("chart_slot_sphere_l_slope", Stand::Until("M7", CHART_SLOT)),
    ("chart_slot_sphere_c", Stand::Until("M7", CHART_SLOT)),
    ("chart_slot_plane_l", Stand::Until("M7", CHART_SLOT)),
    ("chart_slot_plane_c", Stand::Until("M7", CHART_SLOT)),
    ("chart_slot_cylinder_l0", Stand::Until("M7", CHART_SLOT)),
    (
        "chart_slot_cylinder_l_slope",
        Stand::Until("M7", CHART_SLOT),
    ),
    ("chart_slot_cylinder_c", Stand::Until("M7", CHART_SLOT)),
    ("chart_slot_cylinder_kappa", Stand::Until("M7", CHART_SLOT)),
    ("chart_slot_simplex_l", Stand::Until("M7", CHART_SLOT)),
    ("chart_slot_simplex_c", Stand::Until("M7", CHART_SLOT)),
    ("chart_slot_hue_l", Stand::Until("M7", CHART_SLOT)),
    ("chart_slot_hue_c", Stand::Until("M7", CHART_SLOT)),
    ("chart_slot_index_l", Stand::Until("M7", CHART_SLOT)),
    ("chart_slot_index_c", Stand::Until("M7", CHART_SLOT)),
    ("chart_slot_tri_l_up", Stand::Until("M7", CHART_SLOT)),
    ("chart_slot_tri_l_down", Stand::Until("M7", CHART_SLOT)),
    ("chart_slot_golden_l", Stand::Until("M7", CHART_SLOT)),
    ("chart_slot_golden_c", Stand::Until("M7", CHART_SLOT)),
    ("chart_slot_tiles_across", Stand::Until("M7", CHART_SLOT)),
    ("chart_slot_line_half", Stand::Until("M7", CHART_SLOT)),
    ("chart_slot_dot_radius", Stand::Until("M7", CHART_SLOT)),
    ("chart_slot_torus_r_major", Stand::Until("M7", CHART_SLOT)),
    ("chart_slot_torus_r_minor", Stand::Until("M7", CHART_SLOT)),
    ("chart_slot_torus_l0", Stand::Until("M7", CHART_SLOT)),
    ("chart_slot_torus_r_l", Stand::Until("M7", CHART_SLOT)),
    ("chart_slot_torus_repeats", Stand::Until("M7", CHART_SLOT)),
    ("chart_slot_disp_floor", Stand::Until("M7", CHART_SLOT)),
    ("chart_slot_disp_span", Stand::Until("M7", CHART_SLOT)),
    ("chart_slot_tile_same", Stand::Until("M7", CHART_SLOT)),
    ("chart_slot_tile_left", Stand::Until("M7", CHART_SLOT)),
    ("lut_sphere_kappa", Stand::Until("M7", LUT_SPHERE)),
    ("lut_sphere_tolerance", Stand::Until("M7", LUT_SPHERE)),
    (
        "routing_agreement",
        Stand::Until(
            "M8",
            "ic_inspector_scratchpad, Degeneracy routing: the two paths' agreement factor",
        ),
    ),
    (
        "ic_residual_bound",
        Stand::Until("M8", "ic_save 3.2: the bound on the IC record's z residual"),
    ),
    (
        "memory_fixed_bytes",
        Stand::Until(
            "M5",
            "memory_tiers §8: the process beside the payload and the targets",
        ),
    ),
    (
        "memory_fit_margin",
        Stand::Until("M5", "memory_tiers §7: the memory-fit safety margin"),
    ),
    (
        "memory_cap_fraction",
        Stand::Until(
            "M5",
            "memory_tiers §4.1: the share of the free memory the cache may hold",
        ),
    ),
    (
        "memory_pressure_onset",
        Stand::Until(
            "M5",
            "dd_telemetry_and_tiers 6.2a: where the tree stops growing",
        ),
    ),
    (
        "memory_assumed_bytes",
        Stand::Until(
            "M5",
            "memory_tiers §7: the memory of a device that does not report it",
        ),
    ),
    (
        "memory_page_share",
        Stand::Until(
            "M5",
            "memory_tiers §7: the share of a machine's memory free to a page",
        ),
    ),
    (
        "telemetry_idle_keep",
        Stand::Until(
            "M5",
            "dd_telemetry_and_tiers 5: a long session's file size, with every motion frame kept",
        ),
    ),
    (
        "gpu_jobs_in_flight",
        Stand::Until(
            "M5",
            "scheduler_contract Part 6: the job limit within 1 to 4, by throughput and pan latency on a GPU",
        ),
    ),
];

/// The requirement the colour slot's calibrations are proposed under.
const CHART_SLOT: &str = "state map SM6 and SM11 calibrations";

/// The calibration the colour-map sphere's two values are proposed under.
const LUT_SPHERE: &str = "dd_colouring unit test 4: the LUT sphere's blend";

/// The stand `TABLE` gives `name`.
fn stand(name: &str) -> Stand {
    TABLE
        .iter()
        .find(|t| t.0 == name)
        .unwrap_or_else(|| panic!("`{name}` is not in the table"))
        .1
}

/// The register entry `name`.
fn register_entry(name: &str) -> ConstantBuilder {
    *REGISTER
        .iter()
        .find(|k| k.name == name)
        .unwrap_or_else(|| panic!("the register holds no `{name}`"))
}

/// `k` stands as `want`: confirmed, it is unmarked and cites the confirming heading of `rulings.md`; provisional,
/// it is marked until the gate and cites the calibration requirement.
fn check_stand(k: &ConstantBuilder, want: Stand) {
    let name = k.name;
    match want {
        Stand::Confirmed => {
            assert_eq!(k.provisional, None, "`{name}` is still provisional");
            let Some(Citation::Corpus {
                file: "fixtures/ledger/rulings.md",
                section,
            }) = k.citation
            else {
                panic!(
                    "`{name}` does not cite R-428 in rulings.md: {:?}",
                    k.citation
                )
            };
            let decisions = std::fs::read_to_string(
                std::path::Path::new(crate::manifest_dir())
                    .join("../../fixtures/ledger/rulings.md"),
            )
            .expect("read rulings.md");
            assert!(
                section.starts_with("R-428 ")
                    && decisions.lines().any(|l| l == format!("## {section}")),
                "`{name}` does not cite R-428's heading in rulings.md: {section}"
            );
        }
        Stand::Until(gate, req) => {
            assert_eq!(
                k.provisional,
                Some(gate),
                "`{name}` is not provisional until {gate}"
            );
            assert_eq!(
                k.citation,
                Some(Citation::Calibration(req)),
                "`{name}` does not cite {req}"
            );
        }
    }
}

fn sorted(mut v: Vec<&str>) -> Vec<&str> {
    v.sort_unstable();
    v
}

/// The register's list for each gate M0 … M8 is exactly the table's entries for that gate.
fn check_lists_by_gate(register: &[ConstantBuilder]) {
    for n in 0..=8 {
        let g = format!("M{n}");
        let want = sorted(
            TABLE
                .iter()
                .filter(|t| matches!(t.1, Stand::Until(u, _) if u == g))
                .map(|t| t.0)
                .collect(),
        );
        let got = sorted(provisional_until(register, &g));
        assert_eq!(got, want, "the register's entries provisional until {g}");
    }
}

#[test]
fn constants_provisional_the_register_lists_its_entries_by_gate() {
    check_lists_by_gate(REGISTER);
    // Each entry stands as the table says, and the whole register passes the gate.
    for (name, want) in TABLE {
        check_stand(&register_entry(name), want);
    }
    gate(REGISTER).unwrap_or_else(|e| panic!("the register is refused: {e:?}"));
}

negative_control!(
    constants_provisional_the_register_lists_its_entries_by_gate,
    "a register with one M2 floor's mark removed lists two for M2, so the list check must fail on it",
    expected = "the register's entries provisional until M2",
    {
        let mut r = REGISTER.to_vec();
        let k = r.iter_mut().find(|k| k.name == "log_floor_rho_ratio").expect("listed");
        k.provisional = None;
        check_lists_by_gate(&r);
    }
);

mod confirmed_remarked {
    use super::*;
    negative_control!(
        constants_provisional_the_register_lists_its_entries_by_gate,
        "a register with a confirmed floor marked provisional until M1 again lists it for M1, so the list check must fail",
        expected = "the register's entries provisional until M1",
        {
            let mut r = REGISTER.to_vec();
            let k = r.iter_mut().find(|k| k.name == "log_floor_d_min").expect("listed");
            k.provisional = Some("M1");
            check_lists_by_gate(&r);
        }
    );
}

mod confirmed_cites_the_ruling {
    use super::*;
    negative_control!(
        constants_provisional_the_register_lists_its_entries_by_gate,
        "a confirmed entry citing its old calibration requirement does not cite R-428, so the stand check must fail",
        expected = "does not cite R-428",
        {
            let mut k = register_entry("hatch_violet");
            k.citation = Some(Citation::Calibration("REQ-COL-055"));
            check_stand(&k, Stand::Confirmed);
        }
    );
}

#[test]
fn constants_provisional_the_list_is_exact_on_a_fixture() {
    let r = [
        ConstantBuilder {
            name: "qa_a",
            ..PROPOSED
        },
        ConstantBuilder {
            name: "qa_b",
            provisional: Some("M2"),
            ..PROPOSED
        },
        ConstantBuilder {
            name: "qa_c",
            provisional: None,
            citation: Some(CORPUS),
            ..PROPOSED
        },
        ConstantBuilder {
            name: "qa_d",
            ..PROPOSED
        },
    ];
    assert_eq!(provisional_until(&r, "M1"), ["qa_a", "qa_d"], "until M1");
    assert_eq!(provisional_until(&r, "M2"), ["qa_b"], "until M2");
    assert!(provisional_until(&r, "M3").is_empty(), "until M3");
}

negative_control!(
    constants_provisional_the_list_is_exact_on_a_fixture,
    "the list for M1 holds no M2 entry, so a check expecting one must fail",
    expected = "until M1",
    {
        let r = [
            ConstantBuilder {
                name: "qa_a",
                ..PROPOSED
            },
            ConstantBuilder {
                name: "qa_b",
                provisional: Some("M2"),
                ..PROPOSED
            },
        ];
        assert_eq!(provisional_until(&r, "M1"), ["qa_a", "qa_b"], "until M1");
    }
);

// The mark is not hashed; the value is.

fn version_with(register: &[ConstantBuilder]) -> u64 {
    let l = ledger::layout();
    let entries = ledger::gen::validate(&l).unwrap_or_else(|e| panic!("{e}"));
    let structs = ledger::payload::structs();
    let h = Hashed {
        register,
        ..Hashed::payload(&l.words, &entries, &structs)
    };
    schema_version(&h).unwrap_or_else(|e| panic!("{e}"))
}

/// The register with the hashed entry `f16_finite_max` replaced by `edit` of it.
fn with_finite_max(edit: impl Fn(ConstantBuilder) -> ConstantBuilder) -> Vec<ConstantBuilder> {
    let mut r = REGISTER.to_vec();
    let k = r
        .iter_mut()
        .find(|k| k.name == "f16_finite_max")
        .expect("the register holds f16_finite_max");
    *k = edit(*k);
    r
}

/// Marking the hashed `f16_finite_max` provisional (with its calibration citation) until each gate, and moving its
/// mark between gates, leaves the version; changing its value by `nudge` while marked changes it.
fn check_mark_not_hashed(nudge: f64) {
    let base = version_with(REGISTER);
    for g in ["M0", "M1", "M5", "M8"] {
        let marked = with_finite_max(|k| ConstantBuilder {
            citation: Some(Citation::Calibration("REQ-QA-001")),
            provisional: Some(g),
            ..k
        });
        assert_eq!(
            version_with(&marked),
            base,
            "marking it until {g} changed the version"
        );
    }
    let moved = with_finite_max(|k| ConstantBuilder {
        value: Some(Value::Exact(k.number() + nudge)),
        citation: Some(Citation::Calibration("REQ-QA-001")),
        provisional: Some("M1"),
        ..k
    });
    assert_ne!(
        version_with(&moved),
        base,
        "changing the marked value left the version"
    );
}

#[test]
fn constants_provisional_the_mark_is_not_hashed_its_value_is() {
    check_mark_not_hashed(-1.0);
}

negative_control!(
    constants_provisional_the_mark_is_not_hashed_its_value_is,
    "a zero nudge leaves the value, so the value-change check must fail",
    expected = "changing the marked value left the version",
    check_mark_not_hashed(0.0)
);

// The six log floors, from the register.

/// The six log fields with no ledger floor, with their proposed floors.
const FLOORS: [(&str, f64); 6] = [
    ("d_min", 1.0 / 16_384.0),          // 2⁻¹⁴
    ("dE_max", 1.0 / 1_048_576.0),      // 2⁻²⁰
    ("dLz_max", 1.0 / 1_048_576.0),     // 2⁻²⁰
    ("closure_min", 1.0 / 8_388_608.0), // 2⁻²³
    ("rho_ratio", 1.0 / 8_388_608.0),   // 2⁻²³
    ("r_min_pair_0", 1.0 / 16_384.0),   // 2⁻¹⁴
];

fn register_floor(field: &str) -> ConstantBuilder {
    register_entry(&format!("log_floor_{field}"))
}

fn ledger_entry(field: &str) -> Entry {
    let l = ledger::layout();
    ledger::gen::validate(&l)
        .unwrap_or_else(|e| panic!("{e}"))
        .into_iter()
        .find(|e| e.name == field)
        .unwrap_or_else(|| panic!("no ledger entry `{field}`"))
}

/// The WGSL literal the generated view of `field` divides `|raw|` by.
fn wgsl_floor(field: &str) -> f32 {
    let l = ledger::layout();
    let entries = ledger::gen::validate(&l).unwrap_or_else(|e| panic!("{e}"));
    let wgsl = numeric_view(&l.words, &entries, field, None)
        .unwrap_or_else(|| panic!("no view of `{field}`"));
    let squashed: String = wgsl.chars().filter(|c| !c.is_whitespace()).collect();
    let key = "1.0-1.0/(1.0+log(1.0+abs(raw)/";
    let at = squashed
        .find(key)
        .unwrap_or_else(|| panic!("`{field}`'s view has no log place"));
    let rest = &squashed[at + key.len()..];
    let end = rest.find(')').expect("the literal ends");
    rest[..end]
        .trim_end_matches('f')
        .parse()
        .expect("a float literal")
}

/// `floor` is the log floor the view of `field` places with, in the CPU twin and in the WGSL.
fn check_view_floor(field: &str, floor: f64) {
    let n = NumericView::of(&ledger_entry(field))
        .unwrap_or_else(|| panic!("`{field}` has no numeric view"));
    for x in [
        0.0,
        floor / 3.0,
        floor,
        7.0 * floor,
        1e-3,
        0.5,
        3.0,
        -2.0 * floor,
    ] {
        let want = 1.0 - 1.0 / (1.0 + (1.0 + f64::abs(x) / floor).ln());
        let got = n.compact(x);
        assert!(
            (got - want).abs() <= 1e-12,
            "`{field}` places {x} at {got}, not {want} by its floor {floor}"
        );
    }
    assert_eq!(
        wgsl_floor(field).to_bits(),
        (floor as f32).to_bits(),
        "`{field}`'s WGSL floor is not {floor}"
    );
}

#[test]
fn numeric_view_template_each_log_view_reads_its_register_floor() {
    for (field, proposed) in FLOORS {
        let k = register_floor(field);
        assert_eq!(
            k.number(),
            proposed,
            "`log_floor_{field}` is not its proposed value"
        );
        check_stand(&k, stand(k.name));
        check_view_floor(field, k.number());
    }
}

negative_control!(
    numeric_view_template_each_log_view_reads_its_register_floor,
    "d_min's view checked against closure_min's floor fails",
    expected = "by its floor",
    check_view_floor("d_min", register_floor("closure_min").number())
);

mod replaced_epsilon {
    use super::*;
    negative_control!(
        numeric_view_template_each_log_view_reads_its_register_floor,
        "the replaced single ε = 2⁻²⁴ is not dE_max's floor, so the check must fail on it",
        expected = "by its floor",
        check_view_floor("dE_max", 2f64.powi(-24))
    );
}

/// Two log fields with different floors place the same `|x|` differently; two with the same floor alike.
fn check_places_differ(a: &str, b: &str) {
    let na = NumericView::of(&ledger_entry(a)).expect("a view");
    let nb = NumericView::of(&ledger_entry(b)).expect("a view");
    for x in [1e-6, 1e-4, 1e-2, 0.5] {
        assert_ne!(
            na.compact(x),
            nb.compact(x),
            "`{a}` and `{b}` place {x} alike"
        );
    }
}

#[test]
fn numeric_view_template_different_floors_place_the_same_x_differently() {
    check_places_differ("d_min", "closure_min");
    check_places_differ("dE_max", "r_min_pair_0");
    check_places_differ("dLz_max", "rho_ratio");
}

negative_control!(
    numeric_view_template_different_floors_place_the_same_x_differently,
    "d_min and r_min_pair_0 share 2⁻¹⁴, so the check must fail on them",
    expected = "place",
    check_places_differ("d_min", "r_min_pair_0")
);

// The hatch from the register.

/// The number of the register entry `name`, checked confirmed: unmarked and citing the M1 confirmation.
fn hatch_number(name: &str) -> f64 {
    let k = register_entry(name);
    check_stand(&k, Stand::Confirmed);
    k.number()
}

/// The hatch entries: violet `#9B00FF`, cyan `#48FFFF`, a 4 px stripe.
fn check_hatch_entries(violet: u32, cyan: u32, half_period: u32) {
    assert_eq!(
        hatch_number("hatch_violet"),
        f64::from(violet),
        "hatch_violet"
    );
    assert_eq!(hatch_number("hatch_cyan"), f64::from(cyan), "hatch_cyan");
    assert_eq!(
        hatch_number("hatch_half_period"),
        f64::from(half_period),
        "hatch_half_period"
    );
}

#[test]
fn constants_provisional_hatch_entries_are_the_proposal() {
    check_hatch_entries(0x9B00FF, 0x48FFFF, 4);
}

negative_control!(
    constants_provisional_hatch_entries_are_the_proposal,
    "violet and cyan swapped are caught",
    expected = "hatch_violet",
    check_hatch_entries(0x48FFFF, 0x9B00FF, 4)
);

/// The f32 unit roundoff, 2⁻²⁴ (`n_norm_tol`'s U).
const U: f64 = 1.0 / 16_777_216.0;

/// The register entry `name` of `register`.
fn entry_of(register: &[ConstantBuilder], name: &str) -> ConstantBuilder {
    *register
        .iter()
        .find(|k| k.name == name)
        .unwrap_or_else(|| panic!("the register holds no `{name}`"))
}

// `r_pole`.

/// `k` is the `r_pole` entry: 0.01, canonical units, provisional until M3.
fn check_r_pole(k: ConstantBuilder) {
    assert_eq!(k.value, Some(Value::Exact(0.01)), "`r_pole`'s value");
    assert_eq!(
        k.class,
        Some(Admissibility::CanonicalUnits),
        "`r_pole`'s class"
    );
    assert_eq!(
        k.provisional,
        Some("M3"),
        "`r_pole` is not provisional until M3"
    );
    assert_eq!(
        k.citation,
        Some(Citation::Calibration("REQ-INT-086")),
        "`r_pole` does not cite its calibration requirement"
    );
    k.build()
        .unwrap_or_else(|e| panic!("`r_pole` does not build: {e}"));
}

#[test]
fn r_pole_is_the_entry_provisional_until() {
    check_r_pole(entry_of(REGISTER, "r_pole"));
}

negative_control!(
    r_pole_is_the_entry_provisional_until,
    "r_pole confirmed outright at M1, its mark removed, is not provisional until M3",
    expected = "`r_pole` is not provisional until M3",
    check_r_pole(ConstantBuilder {
        provisional: None,
        ..entry_of(REGISTER, "r_pole")
    })
);

#[cfg(feature = "controls")]
mod r_pole_value {
    use super::*;
    negative_control!(
        r_pole_is_the_entry_provisional_until,
        "a pole radius of 2e-3, the parity allowance's edge, is not the entry's 0.01",
        expected = "`r_pole`'s value",
        check_r_pole(ConstantBuilder {
            value: Some(Value::Exact(2e-3)),
            ..entry_of(REGISTER, "r_pole")
        })
    );
}

// `n_norm_tol`.

/// `k` is the `n_norm_tol` entry: 64 U = 2⁻¹⁸ exactly, canonical units, unmarked, citing a heading of
/// `rulings.md` that is the ruling the entry cites.
fn check_n_norm_tol(k: ConstantBuilder) {
    assert_eq!(64.0 * U, 2f64.powi(-18), "64 U is 2⁻¹⁸");
    assert_eq!(
        k.value,
        Some(Value::Exact(64.0 * U)),
        "`n_norm_tol`'s value"
    );
    assert_eq!(
        k.class,
        Some(Admissibility::CanonicalUnits),
        "`n_norm_tol`'s class"
    );
    assert_eq!(k.provisional, None, "`n_norm_tol` is still provisional");
    let Some(Citation::Corpus {
        file: "fixtures/ledger/rulings.md",
        section,
    }) = k.citation
    else {
        panic!(
            "`n_norm_tol` does not cite R-433 in rulings.md: {:?}",
            k.citation
        )
    };
    let decisions = std::fs::read_to_string(
        std::path::Path::new(crate::manifest_dir()).join("../../fixtures/ledger/rulings.md"),
    )
    .expect("read rulings.md");
    assert!(
        section.starts_with("R-433 ") && decisions.lines().any(|l| l == format!("## {section}")),
        "`n_norm_tol` does not cite R-433's heading in rulings.md: {section}"
    );
    k.build()
        .unwrap_or_else(|e| panic!("`n_norm_tol` does not build: {e}"));
}

#[test]
fn n_norm_tol_is_64_u_confirmed_by() {
    check_n_norm_tol(entry_of(REGISTER, "n_norm_tol"));
    assert_eq!(
        ledger::constants::N_NORM_TOL.number(),
        64.0 * U,
        "the tolerance code reads is not 64 U"
    );
}

negative_control!(
    n_norm_tol_is_64_u_confirmed_by,
    "a tolerance of 128 U is not the entry's 64 U",
    expected = "`n_norm_tol`'s value",
    check_n_norm_tol(ConstantBuilder {
        value: Some(Value::Exact(128.0 * U)),
        ..entry_of(REGISTER, "n_norm_tol")
    })
);

#[cfg(feature = "controls")]
mod n_norm_tol_citation {
    use super::*;
    negative_control!(
        n_norm_tol_is_64_u_confirmed_by,
        "an entry citing R-428's heading, the first M1 ruling, does not cite R-433",
        expected = "does not cite R-433's heading",
        check_n_norm_tol(ConstantBuilder {
            citation: entry_of(REGISTER, "hatch_violet").citation,
            ..entry_of(REGISTER, "n_norm_tol")
        })
    );
}

// Neither `r_pole` nor `n_norm_tol` is hashed.

/// `register` with the entry `name` given the value `v`.
fn with_value(register: &[ConstantBuilder], name: &str, v: f64) -> Vec<ConstantBuilder> {
    let mut r = register.to_vec();
    let k = r
        .iter_mut()
        .find(|k| k.name == name)
        .unwrap_or_else(|| panic!("the register holds no `{name}`"));
    k.value = Some(Value::Exact(v));
    r
}

/// The register's version is unchanged by changing the value of each of `names`.
fn check_values_unhashed(names: &[&str]) {
    let base = version_with(REGISTER);
    for name in names {
        let v = entry_of(REGISTER, name).number();
        assert_eq!(
            version_with(&with_value(REGISTER, name, 2.0 * v + 1.0)),
            base,
            "changing `{name}`'s value changed the version"
        );
    }
}

/// The register's version is unchanged by removing all of `names`, and by changing each one's value.
fn check_unhashed(names: &[&str]) {
    let without: Vec<ConstantBuilder> = REGISTER
        .iter()
        .filter(|k| !names.contains(&k.name))
        .copied()
        .collect();
    assert_eq!(
        version_with(&without),
        version_with(REGISTER),
        "removing {names:?} changed the version"
    );
    check_values_unhashed(names);
}

#[test]
fn neither_is_hashed() {
    check_unhashed(&["r_pole", "n_norm_tol"]);
}

negative_control!(
    neither_is_hashed,
    "f16_finite_max decides stored bits and is hashed, so changing its value changes the version",
    expected = "changed the version",
    check_values_unhashed(&["f16_finite_max"])
);

/// `k` holds the provisional number, inside its recorded range.
fn check_tau_value(k: &ConstantBuilder) {
    let Some(Value::Exact(v)) = k.value else {
        panic!("`tau` holds no exact number: {:?}", k.value)
    };
    assert_eq!(v, 1e-3, "`tau` is not its provisional number");
    assert!(
        (7.04e-5..=2.70e-2).contains(&v),
        "`tau` {v} is outside the recorded range"
    );
}

#[test]
fn tau_is_the_provisional_number() {
    check_tau_value(&register_tau());
    assert_eq!(
        ledger::constants::TAU.value,
        register_tau().value,
        "`TAU` and the register's `tau`"
    );
}

negative_control!(
    tau_is_the_provisional_number,
    "a `tau` of 1e-2, in the range but not the provisional number, fails",
    expected = "not its provisional number",
    check_tau_value(&ConstantBuilder {
        value: Some(Value::Exact(1e-2)),
        ..register_tau()
    })
);
