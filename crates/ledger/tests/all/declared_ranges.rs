//! The declared lower bounds (REQ-RENDER-084; R-400; TASK-M1-17): a numeric view whose field's declared range spans
//! zero is drawn on the diverging ramp, so each field the corpus or its own definition makes non-negative declares
//! `lo ≥ 0`, citing the line that does (`ledger::payload::NON_NEGATIVE`): the mass fractions and `|ρ|` of
//! render_gui_spec §10.1, `virial_ratio = 2K₀/|V₀|` and `K₀` of dd_decoder §3.6, and the latches and log fields of
//! dd_generation_root §3.4 and §3.6 (`declared_ranges_*`). The unsigned bit fields are non-negative by their encoding.
//!
//! The range states (REQ-GEN-035; R-426; dd_generation_root §3.8): an undeclared range is a ledger gap, not one that
//! spans zero. Every `lin` or `diverging` scalar field the numeric template draws has a declared range with its
//! citation (`declared_ranges_drawn_fields_are_declared`); `S`, `ftle`,
//! `diffusion`, `E_0`, `Lz_0`, `C_ty`, `energy_drift` and `Lz_drift` are declared (−∞, ∞), each citing its source
//! (`declared_ranges_signed_fields_cite_their_sources`); no field is provisional, and a provisional range written over
//! is its requirement's declaration (`declared_ranges_provisional_*`); `q_mass` is declared [0, 1] from its formula,
//! citing dd_decoder §3.6 and REQ-PAY-097, and on `ramp_viridis` at the fixed range (`declared_ranges_q_mass_declared`;
//! REQ-PAY-097, R-426, TASK-M2-03); `mean_y` is declared [0, 4] from `y`'s definition, citing dd_simstate_payload §4,
//! REQ-PAY-073 and REQ-PAY-098, and on `ramp_viridis` at the fixed range (`declared_ranges_mean_y_declared`;
//! REQ-PAY-098, R-426, TASK-M3-13); `QuadReduction`'s `running_mean_divergence` and `coherence` are one-signed, each declared
//! `[0, 1]` citing its formula in §3.7 and REQ-PAY-109, and on `ramp_viridis`, while a `lin` fixture declared (−∞, ∞)
//! is on `ramp_coolwarm` (`declared_ranges_one_signed_*`; REQ-PAY-109, R-545, TASK-M5-32); a `lin` or `diverging`
//! scalar whose range is
//! a gap fails generation naming it and R-426, and is not placed on `ramp_coolwarm`, while a gap on a cyclic field or
//! a vector not tagged `diverging` generates, and a `diverging` vector over a gap fails naming it, R-426 and R-403
//! (`declared_ranges_gap_*`); and the gap list names each remaining gap with the requirement that
//! fills it, for the M1 gate report (`declared_ranges_gap_list`, printed with `--nocapture`).
//!
//! Each test registers its negative control (R-176).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use ledger::gen::catalogue::numeric_view;
use ledger::gen::numeric::{self, NumericView, Placement, Ramp};
use ledger::payload::{self, GAPS, NON_NEGATIVE, PROVISIONAL, SIGNED};
use ledger::schema::{
    Bound, Consumer, Declaration, Entry, EntryBuilder, FieldType, Ledger, Location, Provenance,
    Range, RangeState, Scale,
};
use proptest::prelude::*;
use validation::{negative_control, prop, Declaration as ShaderDeclaration};

/// The payload ledger's entries.
fn payload() -> Vec<Entry> {
    ledger::gen::validate(&ledger::payload::ledger()).unwrap_or_else(|e| panic!("{e}"))
}

/// Whether `e` declares a lower bound of at least 0.
fn non_negative(e: &Entry) -> bool {
    matches!(e.range.lo, Bound::Closed(v) | Bound::Open(v) if v >= 0.0)
}

/// Checks that each of `cited` names a ledger field of `entries` declaring `lo ≥ 0`, with a citation naming a
/// section or a ruling; that every other field of `entries` declaring `lo ≥ 0` is unsigned bits; and that the fields
/// the task names are among them.
fn check_declared(entries: &[Entry], cited: &[(&str, &str)]) {
    for (field, citation) in cited {
        let e = entries
            .iter()
            .find(|e| e.name == *field)
            .unwrap_or_else(|| panic!("`{field}` is cited but no ledger field"));
        assert!(
            non_negative(e),
            "`{field}` is non-negative ({citation}) but declares {}",
            e.range
        );
        assert!(
            citation.contains('§') || citation.contains("R-"),
            "`{field}`'s citation names no line: `{citation}`"
        );
    }
    for e in entries.iter().filter(|e| non_negative(e)) {
        assert!(
            e.ty == FieldType::UBits || cited.iter().any(|(f, _)| *f == e.name),
            "`{}` declares {} with no citation",
            e.name,
            e.range
        );
    }
    for field in [
        "m0",
        "m1",
        "m2",
        "rho_mag",
        "lambda_mag",
        "virial_ratio",
        "K_0",
    ] {
        assert!(
            cited.iter().any(|(f, _)| *f == field),
            "`{field}` is not declared non-negative"
        );
    }
}

#[test]
fn declared_ranges_non_negative_fields_cite_their_lines() {
    let entries = payload();
    check_declared(&entries, &NON_NEGATIVE);
    for (field, citation) in NON_NEGATIVE {
        let e = entries.iter().find(|e| e.name == field).expect("cited");
        println!("{field}: {} — {citation}", e.range);
    }
}

negative_control!(
    declared_ranges_non_negative_fields_cite_their_lines,
    "`virial_ratio` left on the unbounded default reads as signed",
    expected = "`virial_ratio` is non-negative",
    {
        let mut entries = payload();
        let v = entries
            .iter_mut()
            .find(|e| e.name == "virial_ratio")
            .expect("virial_ratio");
        v.range.lo = Bound::Unbounded;
        check_declared(&entries, &NON_NEGATIVE);
    }
);

#[test]
fn declared_ranges_every_bound_is_cited() {
    let cited: Vec<(&str, &str)> = NON_NEGATIVE.to_vec();
    check_declared(&payload(), &cited);
}

negative_control!(
    declared_ranges_every_bound_is_cited,
    "`K_0`'s bound with its citation dropped",
    expected = "`K_0` declares [0, ∞) with no citation",
    {
        let cited: Vec<(&str, &str)> = NON_NEGATIVE
            .iter()
            .copied()
            .filter(|(f, _)| *f != "K_0")
            .collect();
        check_declared(&payload(), &cited);
    }
);

/// The masses declare `[0, 1]`, the corpus's mass fraction; the declared bound makes their range fully bounded, so
/// their views default to the fixed range, `RANGE_AUTO = 0` (render_gui_spec §10.1).
#[test]
fn declared_ranges_masses_are_fractions() {
    check_fractions(&payload());
}

/// Checks that `m0`, `m1` and `m2` declare `[0, 1]` and default to the fixed range.
fn check_fractions(entries: &[Entry]) {
    for field in ["m0", "m1", "m2"] {
        let e = entries.iter().find(|e| e.name == field).expect("a mass");
        assert_eq!(
            e.range.to_string(),
            "[0, 1]",
            "`{field}` is not a mass fraction"
        );
        let n = ledger::gen::numeric::NumericView::of(e).expect("a numeric view");
        assert!(
            !n.range_auto,
            "`{field}` does not default to its fixed range"
        );
    }
}

negative_control!(
    declared_ranges_masses_are_fractions,
    "a mass declared [0, ∞) defaults to auto",
    expected = "`m1` is not a mass fraction",
    {
        let mut entries = payload();
        let m = entries.iter_mut().find(|e| e.name == "m1").expect("m1");
        m.range.hi = Bound::Unbounded;
        check_fractions(&entries);
    }
);

// ── R-426: the range states ─────────────────────────────────────────────────────────────────────────────────────────

/// Each payload entry with its range's state.
fn states() -> Vec<(Entry, RangeState)> {
    payload()
        .into_iter()
        .map(|e| {
            let state = payload::range_state(&e)
                .unwrap_or_else(|| panic!("`{}` is a payload field with no range state", e.name));
            (e, state)
        })
        .collect()
}

/// Whether `e` is a `lin` or `diverging` scalar: a field whose ramp the template would choose from its range.
fn lin_or_diverging_scalar(e: &Entry) -> bool {
    matches!(e.scale, Scale::Lin | Scale::Diverging) && !matches!(e.ty, FieldType::Vector { .. })
}

/// Whether `citation` names a section or a ruling.
fn names_a_line(citation: &str) -> bool {
    citation.contains('§') || citation.contains("R-")
}

/// Checks that every `lin` or `diverging` scalar field the numeric template draws, and the floored drifts it skips,
/// has a declared range citing a line; and that the drifts are among them. None is provisional, since REQ-PAY-097
/// and REQ-PAY-098 declared `q_mass` and `mean_y`.
fn check_drawn(states: &[(Entry, RangeState)]) {
    let mut drifts = 0;
    for (e, state) in states {
        let floored = e.floor.is_some();
        if !lin_or_diverging_scalar(e) || (NumericView::of(e).is_none() && !floored) {
            continue;
        }
        drifts += usize::from(floored);
        match state {
            RangeState::Declared { citation, .. } => assert!(
                names_a_line(citation),
                "`{}`'s declared range cites no line: `{citation}`",
                e.name
            ),
            RangeState::Provisional { .. } => panic!(
                "`{}` is provisional, but R-426 kept only `q_mass` and `mean_y` so, both declared since",
                e.name
            ),
            RangeState::Gap => panic!("`{}` is drawn from a range it does not declare", e.name),
        }
    }
    assert_eq!(drifts, 2, "the floored drifts are not both checked");
}

#[test]
fn declared_ranges_drawn_fields_are_declared() {
    check_drawn(&states());
}

negative_control!(
    declared_ranges_drawn_fields_are_declared,
    "`S` with its citation dropped is a gap the template would draw",
    expected = "`S` is drawn from a range it does not declare",
    {
        let mut states = states();
        states.iter_mut().find(|(e, _)| e.name == "S").expect("S").1 = RangeState::Gap;
        check_drawn(&states);
    }
);

/// Checks that each field R-426 declares signed is declared (−∞, ∞), citing what `want` gives: each phrase in it.
fn check_signed(states: &[(Entry, RangeState)], want: &[(&str, &[&str])]) {
    for (field, phrases) in want {
        let (_, state) = states
            .iter()
            .find(|(e, _)| e.name == *field)
            .unwrap_or_else(|| panic!("no payload field `{field}`"));
        let RangeState::Declared { range, citation } = state else {
            panic!("`{field}`'s range is not declared: {state:?}");
        };
        assert_eq!(
            *range,
            Range::UNBOUNDED,
            "`{field}` is not declared (−∞, ∞)"
        );
        for phrase in *phrases {
            assert!(
                citation.contains(phrase),
                "`{field}`'s citation does not cite {phrase}: `{citation}`"
            );
        }
    }
}

/// R-426's declarations, and the fix round's: each field and what its citation names.
const SIGNED_SOURCES: [(&str, &[&str]); 9] = [
    ("S", &["R-423", "signed at finite time"]),
    ("ftle", &["R-423", "signed at finite time"]),
    ("diffusion", &["R-423", "signed at finite time"]),
    ("E_0", &["§3.4", "diverging"]),
    ("Lz_0", &["§3.4", "diverging"]),
    ("C_ty", &["R-423", "C_ty = diffusion · C_tt(n)", "n ≥ 2"]),
    ("energy_drift", &["§3.8's worked entry", "§3.4", "signed"]),
    ("Lz_drift", &["§3.8's worked entry", "§3.4", "signed"]),
    (
        "dE_reg_final",
        &["dd_simstate_payload §1, §5", "signed", "R-605"],
    ),
];

#[test]
fn declared_ranges_signed_fields_cite_their_sources() {
    let states = states();
    check_signed(&states, &SIGNED_SOURCES);
    assert_eq!(SIGNED.len(), SIGNED_SOURCES.len(), "SIGNED declares others");
    // The drifts, which the numeric template skips as floored fields, generate: the gate passes on them.
    for drift in ["energy_drift", "Lz_drift"] {
        let (e, _) = states
            .iter()
            .find(|(e, _)| e.name == drift)
            .expect("a drift");
        assert!(
            e.floor.is_some() && NumericView::of(e).is_none(),
            "`{drift}` is drawn"
        );
        assert_eq!(numeric::undeclared(e), None, "`{drift}` is refused");
    }
}

negative_control!(
    declared_ranges_signed_fields_cite_their_sources,
    "`C_ty` citing only R-423, without its derivation",
    expected = "`C_ty`'s citation does not cite C_ty = diffusion · C_tt(n)",
    {
        let mut states = states();
        let c = states
            .iter_mut()
            .find(|(e, _)| e.name == "C_ty")
            .expect("C_ty");
        c.1 = RangeState::Declared {
            range: Range::UNBOUNDED,
            citation: "R-423",
        };
        check_signed(&states, &SIGNED_SOURCES);
    }
);

/// Checks that no field is provisional (R-426 kept only `q_mass` and `mean_y` so, declared by REQ-PAY-097 and
/// REQ-PAY-098).
fn check_none_provisional(states: &[(Entry, RangeState)]) {
    for (e, state) in states {
        assert!(
            !matches!(state, RangeState::Provisional { .. }),
            "`{}` is provisional: {state:?}",
            e.name
        );
    }
}

#[test]
fn declared_ranges_provisional_none_left() {
    check_none_provisional(&states());
    assert!(PROVISIONAL.is_empty(), "PROVISIONAL names {PROVISIONAL:?}");
}

negative_control!(
    declared_ranges_provisional_none_left,
    "`mean_y` left provisional, as R-426 had it until REQ-PAY-098",
    expected = "`mean_y` is provisional",
    {
        let mut states = states();
        states
            .iter_mut()
            .find(|(e, _)| e.name == "mean_y")
            .expect("mean_y")
            .1 = RangeState::Provisional {
            requirement: "REQ-PAY-098",
        };
        check_none_provisional(&states);
    }
);

/// A range written in place of a provisional (−∞, ∞) is its requirement's declaration, and its bounds decide the
/// ramp: a fixture, `mean_y` marked provisional until REQ-PAY-098 as it was at M1, written `[0, 4]`, is declared,
/// citing REQ-PAY-098, and on viridis; unwritten, it is provisional and on cool-warm.
#[test]
fn declared_ranges_provisional_written_range_is_declared() {
    check_written_provisional(Range {
        lo: Bound::Closed(0.0),
        hi: Bound::Closed(4.0),
    });
}

fn check_written_provisional(range: Range) {
    let mut e = payload()
        .into_iter()
        .find(|e| e.name == "mean_y")
        .expect("mean_y");
    e.declaration = Some(Declaration::Provisional("REQ-PAY-098"));
    e.range = Range::UNBOUNDED;
    assert_eq!(
        payload::range_state(&e),
        Some(RangeState::Provisional {
            requirement: "REQ-PAY-098"
        }),
        "the fixture is not provisional"
    );
    assert_eq!(
        NumericView::of(&e).expect("a numeric view").ramp(),
        Ramp::Coolwarm,
        "the provisional fixture left cool-warm"
    );
    e.range = range;
    assert_eq!(
        payload::range_state(&e),
        Some(RangeState::Declared {
            range,
            citation: "REQ-PAY-098"
        }),
        "`mean_y` written {range} is not declared by REQ-PAY-098"
    );
    let ramp = NumericView::of(&e).expect("a numeric view").ramp();
    assert_eq!(
        ramp,
        Ramp::Viridis,
        "`mean_y` written {range} is on {ramp:?}"
    );
}

negative_control!(
    declared_ranges_provisional_written_range_is_declared,
    "`mean_y` written (−∞, ∞) is still provisional",
    expected = "`mean_y` written (−∞, ∞) is not declared by REQ-PAY-098",
    check_written_provisional(Range::UNBOUNDED)
);

/// Checks that `mean_y`, in `states`, is declared `[0, 4]` from `y`'s definition, citing dd_simstate_payload §4's
/// formula, REQ-PAY-073 and REQ-PAY-098, and that its view is on `ramp_viridis` at that fixed range, `RANGE_AUTO = 0`
/// (REQ-PAY-098; R-400, R-426).
fn check_mean_y(states: &[(Entry, RangeState)]) {
    let (e, state) = states
        .iter()
        .find(|(e, _)| e.name == "mean_y")
        .expect("mean_y");
    let RangeState::Declared { range, citation } = state else {
        panic!("`mean_y`'s range is not declared: {state:?}");
    };
    assert_eq!(
        *range,
        Range {
            lo: Bound::Closed(0.0),
            hi: Bound::Closed(4.0)
        },
        "`mean_y` is not declared [0, 4]"
    );
    for phrase in [
        "dd_simstate_payload §4",
        "‖n̂(r_k, m) − n̂(r_0, m)‖²",
        "REQ-PAY-073",
        "REQ-PAY-098",
    ] {
        assert!(
            citation.contains(phrase),
            "`mean_y`'s citation does not cite {phrase}: `{citation}`"
        );
    }
    let view = NumericView::of(e).expect("a numeric view");
    assert_eq!(view.ramp(), Ramp::Viridis, "`mean_y` is not on viridis");
    assert!(
        !view.range_auto,
        "`mean_y` does not default to its fixed range"
    );
}

#[test]
fn declared_ranges_mean_y_declared() {
    check_mean_y(&states());
}

negative_control!(
    declared_ranges_mean_y_declared,
    "`mean_y` declared [0, ∞), a lower bound only, defaults to auto",
    expected = "`mean_y` is not declared [0, 4]",
    {
        let mut states = states();
        let m = states
            .iter_mut()
            .find(|(e, _)| e.name == "mean_y")
            .expect("mean_y");
        let RangeState::Declared { range, .. } = &mut m.1 else {
            panic!("mean_y is not declared");
        };
        range.hi = Bound::Unbounded;
        check_mean_y(&states);
    }
);

/// Checks that `q_mass`, in `states`, is declared `[0, 1]`, citing dd_decoder §3.6's formula and REQ-PAY-097, and that
/// its view is on `ramp_viridis` at that fixed range, `RANGE_AUTO = 0` (REQ-PAY-097; R-400, R-426).
fn check_q_mass(states: &[(Entry, RangeState)]) {
    let (e, state) = states
        .iter()
        .find(|(e, _)| e.name == "q_mass")
        .expect("q_mass");
    let RangeState::Declared { range, citation } = state else {
        panic!("`q_mass`'s range is not declared: {state:?}");
    };
    assert_eq!(
        *range,
        Range {
            lo: Bound::Closed(0.0),
            hi: Bound::Closed(1.0)
        },
        "`q_mass` is not declared [0, 1]"
    );
    for phrase in ["dd_decoder §3.6", "min(m₀, m₁)/max(m₀, m₁)", "REQ-PAY-097"] {
        assert!(
            citation.contains(phrase),
            "`q_mass`'s citation does not cite {phrase}: `{citation}`"
        );
    }
    let view = NumericView::of(e).expect("a numeric view");
    assert_eq!(view.ramp(), Ramp::Viridis, "`q_mass` is not on viridis");
    assert!(
        !view.range_auto,
        "`q_mass` does not default to its fixed range"
    );
}

#[test]
fn declared_ranges_q_mass_declared() {
    check_q_mass(&states());
}

negative_control!(
    declared_ranges_q_mass_declared,
    "`q_mass` left provisional, as R-426 had it at M1",
    expected = "`q_mass`'s range is not declared",
    {
        let mut states = states();
        states
            .iter_mut()
            .find(|(e, _)| e.name == "q_mass")
            .expect("q_mass")
            .1 = RangeState::Provisional {
            requirement: "REQ-PAY-097",
        };
        check_q_mass(&states);
    }
);

/// The payload ledger with entry `name` given `scale`.
fn rescaled(name: &str, scale: Scale) -> Ledger {
    let mut l = ledger::layout();
    l.entries
        .iter_mut()
        .find(|e| e.name == Some(name))
        .unwrap_or_else(|| panic!("no ledger entry `{name}`"))
        .scale = Some(scale);
    l
}

/// Checks that generation of `l` is refused by the gap gate alone, naming `field`, its scale and R-426: one line, not
/// also R-403's refusal of a range that does not span zero.
fn check_gap_refused(l: &Ledger, field: &str, scale: &str) {
    let err = match ledger::gen::validate(l) {
        Ok(_) => panic!("generation was not refused for the gap `{field}`"),
        Err(e) => e.to_string(),
    };
    let lines: Vec<&str> = err
        .lines()
        .filter(|l| l.contains(&format!("`{field}`")))
        .collect();
    assert!(
        lines.len() == 1
            && lines[0].contains(&format!("scale `{scale}`"))
            && lines[0].contains("R-426")
            && lines[0].contains("gap"),
        "the refusal of `{field}` is not the gap's alone: {err}"
    );
}

/// The payload ledger plus a fixture field `fx_gap`, an f32 derived from `S`, with `scale` over (−∞, ∞) and no mark:
/// a field new to the ledger, cited nowhere, so its range is a gap whatever its name.
fn with_fixture(scale: Scale) -> Ledger {
    let mut l = ledger::layout();
    l.entries.push(
        EntryBuilder::new("fx_gap")
            .location(Location::Derived { from: vec!["S"] })
            .ty(FieldType::F32)
            .scale(scale)
            .range(Range::UNBOUNDED)
            .provenance(Provenance::Kernel)
            .consumers(&[Consumer::Debug]),
    );
    l
}

/// A `lin` or `diverging` scalar whose range is a gap fails generation naming it (R-426): `theta`, the payload's one
/// scalar gap (`rho_angle`'s range is declared, dd_decoder §3.6), retagged `lin` and `diverging`, and a fixture field
/// with no mark.
#[test]
fn declared_ranges_gap_lin_or_diverging_is_refused() {
    check_gap_refused(&rescaled("theta", Scale::Lin), "theta", "lin");
    check_gap_refused(&rescaled("theta", Scale::Diverging), "theta", "diverging");
    check_gap_refused(&with_fixture(Scale::Lin), "fx_gap", "lin");
    check_gap_refused(&with_fixture(Scale::Diverging), "fx_gap", "diverging");
}

negative_control!(
    declared_ranges_gap_lin_or_diverging_is_refused,
    "`theta` as the ledger writes it, cyclic, generates",
    expected = "generation was not refused for the gap `theta`",
    check_gap_refused(&ledger::layout(), "theta", "cyclic")
);

/// A gap on an entry no ramp reads the range of generates (§3.8): a cyclic field, a vector (`lin` or `cyclic`), and
/// a gap retagged `log`, whose view is on the fixed `[0, 1]`; so does a declared range (`mean_y`'s, `S`'s) and a
/// provisional one, a fixture `lin` field marked provisional now that no payload field is. A vector tagged `diverging`
/// over a gap does not (`declared_ranges_gap_diverging_vector_is_refused`).
#[test]
fn declared_ranges_gap_elsewhere_generates() {
    let fine = [
        ("theta", Scale::Cyclic),
        ("theta", Scale::Log),
        ("r", Scale::Lin),
        ("p_sh", Scale::Lin),
        ("p_sh", Scale::Cyclic),
        ("mean_y", Scale::Lin),
        ("S", Scale::Lin),
    ];
    check_generates(&fine);
    let mut provisional = ledger::layout();
    provisional.entries.push(
        EntryBuilder::new("fx_provisional")
            .location(Location::Derived { from: vec!["S"] })
            .ty(FieldType::F32)
            .scale(Scale::Lin)
            .range(Range::UNBOUNDED)
            .provenance(Provenance::Kernel)
            .consumers(&[Consumer::Debug])
            .provisional("REQ-FIXTURE"),
    );
    if let Err(e) = ledger::gen::validate(&provisional) {
        panic!("a provisional `lin` fixture was refused: {e}");
    }
}

fn check_generates(cases: &[(&str, Scale)]) {
    for &(field, scale) in cases {
        if let Err(e) = ledger::gen::validate(&rescaled(field, scale)) {
            panic!("`{field}` as {scale:?} was refused: {e}");
        }
    }
}

negative_control!(
    declared_ranges_gap_elsewhere_generates,
    "`theta` retagged lin is a gap the gate refuses",
    expected = "`theta` as Lin was refused",
    check_generates(&[("theta", Scale::Lin)])
);

/// Checks that generation of `l` is refused in exactly one line naming `field`, the vector's `diverging` scale over a
/// gap, R-426 and R-403.
fn check_vector_gap_refused(l: &Ledger, field: &str) {
    let err = match ledger::gen::validate(l) {
        Ok(_) => panic!("generation was not refused for the diverging vector gap `{field}`"),
        Err(e) => e.to_string(),
    };
    let lines: Vec<&str> = err
        .lines()
        .filter(|l| l.contains(&format!("`{field}`")))
        .collect();
    assert!(
        lines.len() == 1
            && lines[0].contains("scale `diverging`")
            && lines[0].contains("gap")
            && lines[0].contains("R-426")
            && lines[0].contains("R-403"),
        "the refusal of `{field}` is not one line naming its gap, R-426 and R-403: {err}"
    );
}

/// The payload ledger plus a fixture vector `fx_vec` (3 × f32, derived from `S`) with `scale` over (−∞, ∞) and the
/// declaration `mark`.
fn with_vector_fixture(scale: Scale, mark: Option<Declaration>) -> Ledger {
    let mut l = ledger::layout();
    let mut b = EntryBuilder::new("fx_vec")
        .location(Location::Derived { from: vec!["S"] })
        .ty(FieldType::Vector {
            component: Box::new(FieldType::F32),
            k: 3,
        })
        .scale(scale)
        .range(Range::UNBOUNDED)
        .provenance(Provenance::Kernel)
        .consumers(&[Consumer::Debug]);
    b.declaration = mark;
    l.entries.push(b);
    l
}

/// A vector carries `diverging` only over a declared range that spans zero (R-403, §3.8), and a gap declares nothing
/// (R-426): `p_sh`, a gap, retagged `diverging`, and a fresh vector with no mark each fail generation in one line.
#[test]
fn declared_ranges_gap_diverging_vector_is_refused() {
    check_vector_gap_refused(&rescaled("p_sh", Scale::Diverging), "p_sh");
    check_vector_gap_refused(&with_vector_fixture(Scale::Diverging, None), "fx_vec");
}

negative_control!(
    declared_ranges_gap_diverging_vector_is_refused,
    "the fresh vector with its (−∞, ∞) cited declares a range that spans zero, and generates",
    expected = "generation was not refused for the diverging vector gap `fx_vec`",
    check_vector_gap_refused(
        &with_vector_fixture(
            Scale::Diverging,
            Some(Declaration::Cited("dd_generation_root §3.8"))
        ),
        "fx_vec"
    )
);

/// A fresh vector over a gap with no `diverging` tag generates: §3.8's undeclared-range check exempts a vector.
#[test]
fn declared_ranges_gap_vector_not_diverging_generates() {
    check_vector_generates(&[Scale::Lin, Scale::Cyclic, Scale::Log]);
}

fn check_vector_generates(scales: &[Scale]) {
    for scale in scales {
        if let Err(e) = ledger::gen::validate(&with_vector_fixture(*scale, None)) {
            panic!("`fx_vec` as {scale:?} was refused: {e}");
        }
    }
}

negative_control!(
    declared_ranges_gap_vector_not_diverging_generates,
    "the same vector tagged `diverging` over its gap is refused",
    expected = "`fx_vec` as Diverging was refused",
    check_vector_generates(&[Scale::Diverging])
);

/// Checks that a `lin` view of each field of `fields`, gaps, is not on `ramp_coolwarm`: a gap never spans zero.
fn check_gap_not_coolwarm(fields: &[&str]) {
    for field in fields {
        let mut e = payload()
            .into_iter()
            .find(|e| e.name == *field)
            .expect("a field");
        e.scale = Scale::Lin;
        let ramp = NumericView::of(&e).expect("a numeric view").ramp();
        assert_ne!(
            ramp,
            Ramp::Coolwarm,
            "the gap `{field}` is drawn on cool-warm"
        );
        assert!(!payload::spans_zero(&e), "the gap `{field}` spans zero");
    }
}

#[test]
fn declared_ranges_gap_is_not_coolwarm() {
    check_gap_not_coolwarm(&["theta"]);
    let fixture = with_fixture(Scale::Lin);
    let e = fixture
        .entries
        .last()
        .expect("the fixture")
        .build()
        .expect("complete");
    let ramp = NumericView::of(&e).expect("a numeric view").ramp();
    assert_ne!(
        ramp,
        Ramp::Coolwarm,
        "the fixture gap `fx_gap` is drawn on cool-warm"
    );
}

negative_control!(
    declared_ranges_gap_is_not_coolwarm,
    "`S`, declared (−∞, ∞), is no gap: it is on cool-warm",
    expected = "the gap `S` is drawn on cool-warm",
    check_gap_not_coolwarm(&["S"])
);

/// The state's own reading of "spans zero" (R-400, R-426), at the boundary: a declared range by its bounds, an end at 0
/// not spanning it; a provisional range always; a gap never.
#[test]
fn declared_ranges_state_spans_zero() {
    check_state_spans(|s| s.spans_zero());
}

fn check_state_spans(spans: fn(&RangeState) -> bool) {
    let declared = |lo, hi| RangeState::Declared {
        range: Range { lo, hi },
        citation: "§3.8",
    };
    let cases = [
        (declared(Bound::Unbounded, Bound::Unbounded), true),
        (declared(Bound::Open(-1.0), Bound::Closed(1.0)), true),
        (declared(Bound::Closed(0.0), Bound::Unbounded), false),
        (declared(Bound::Unbounded, Bound::Open(0.0)), false),
        (RangeState::Gap, false),
        (
            RangeState::Provisional {
                requirement: "REQ-PAY-097",
            },
            true,
        ),
    ];
    for (state, want) in cases {
        assert_eq!(spans(&state), want, "{state:?} spans zero: {}", !want);
    }
}

negative_control!(
    declared_ranges_state_spans_zero,
    "a gap read as its written (−∞, ∞) spans zero, R-400's amended reading",
    expected = "Gap spans zero: true",
    check_state_spans(|s| match s {
        RangeState::Declared { range, .. } => range.spans_zero(),
        _ => true,
    })
);

/// `QuadReduction`'s members are declared (R-426, applied per R-369): its two (−∞, ∞) members, `alpha_area` and
/// `alpha_energy`, cite §3.7's "The §3.8 entries" and REQ-PAY-093's proposal, its two one-signed f32 members cite
/// their formulas (REQ-PAY-109, below), and every other member is declared by the bounds it writes; so none is a gap,
/// and the reduction ledger generates.
#[test]
fn declared_ranges_reduction_members_are_declared() {
    check_reduction(&ledger::reduction::ledger());
}

/// The reduction members declared (−∞, ∞), each with what its citation names.
const REDUCTION_UNBOUNDED: [(&str, &[&str]); 2] = [
    ("alpha_area", &["§3.7", "The §3.8 entries", "REQ-PAY-093"]),
    ("alpha_energy", &["§3.7", "The §3.8 entries", "REQ-PAY-093"]),
];

/// The reduction members R-545 makes one-signed (RQ-278 (d)), each with what its citation names: §3.7's section that
/// gives its formula, the formula, and REQ-PAY-109.
const REDUCTION_ONE_SIGNED: [(&str, &[&str]); 2] = [
    (
        "running_mean_divergence",
        &[
            "§3.7",
            "Temporal accumulators",
            "running_mean_divergence(t) = (1/n)·Σ D_j",
            "sim-time grid t_j = j·Δ",
            "from m_0 = 0",
            "spread_shape",
            "a non-finite one read as 1",
            "REQ-PAY-109",
        ],
    ),
    (
        "coherence",
        &[
            "§3.7",
            "Validity and diagnostics",
            "coherence = 1 − n_unresolved / N²",
            "REQ-PAY-109",
        ],
    ),
];

fn check_reduction(l: &Ledger) {
    let entries = ledger::gen::validate(l).unwrap_or_else(|e| panic!("{e}"));
    for e in &entries {
        let state = e.range_state();
        let RangeState::Declared { range, citation } = state else {
            panic!("`{}`'s range is not declared: {state:?}", e.name);
        };
        assert_eq!(
            range, e.range,
            "`{}` is declared over another range",
            e.name
        );
        match REDUCTION_UNBOUNDED.iter().find(|(f, _)| *f == e.name) {
            Some((_, phrases)) => {
                assert_eq!(range, Range::UNBOUNDED, "`{}` is not (−∞, ∞)", e.name);
                for phrase in *phrases {
                    assert!(
                        citation.contains(phrase),
                        "`{}`'s citation does not cite {phrase}: `{citation}`",
                        e.name
                    );
                }
            }
            // Their declared [0, 1] and its citation are `check_one_signed`'s.
            None if REDUCTION_ONE_SIGNED.iter().any(|(f, _)| *f == e.name) => {}
            None => assert_eq!(
                citation,
                ledger::schema::WRITTEN_BOUNDS,
                "`{}` is cited, not declared by its bounds",
                e.name
            ),
        }
    }
    for (field, _) in REDUCTION_UNBOUNDED {
        assert!(
            entries.iter().any(|e| e.name == field),
            "no reduction member `{field}`"
        );
    }
}

negative_control!(
    declared_ranges_reduction_members_are_declared,
    "`alpha_energy` with its citation dropped is a gap, and generation refuses it",
    expected = "`alpha_energy` has scale `lin` and no declared range",
    {
        let mut l = ledger::reduction::ledger();
        l.entries
            .iter_mut()
            .find(|e| e.name == Some("alpha_energy"))
            .expect("alpha_energy")
            .declaration = None;
        check_reduction(&l);
    }
);

/// Checks that each of `entries` named in [`REDUCTION_ONE_SIGNED`] is declared `[0, 1]`, citing its §3.7 formula and
/// REQ-PAY-109, that its range does not span zero, and that the numeric template draws it `lin` on `ramp_viridis`,
/// never on `ramp_coolwarm` (REQ-PAY-109; R-545, RQ-278 (d)).
fn check_one_signed(entries: &[Entry]) {
    for (field, phrases) in REDUCTION_ONE_SIGNED {
        let e = entries
            .iter()
            .find(|e| e.name == field)
            .unwrap_or_else(|| panic!("no reduction member `{field}`"));
        let state = e.range_state();
        let RangeState::Declared { range, citation } = state else {
            panic!("`{field}`'s range is not declared: {state:?}");
        };
        assert_eq!(
            range,
            Range {
                lo: Bound::Closed(0.0),
                hi: Bound::Closed(1.0)
            },
            "`{field}` is not declared [0, 1]"
        );
        for phrase in phrases {
            assert!(
                citation.contains(phrase),
                "`{field}`'s citation does not cite {phrase}: `{citation}`"
            );
        }
        assert!(!state.spans_zero(), "`{field}`'s range spans zero");
        assert_eq!(e.scale, Scale::Lin, "`{field}` is not `lin`");
        let ramp = NumericView::of(e).expect("a numeric view").ramp();
        assert_eq!(ramp, Ramp::Viridis, "`{field}` is drawn on {ramp:?}");
    }
}

/// `running_mean_divergence` and `coherence` are one-signed (R-545, RQ-278 (d)): each declared `[0, 1]` from its
/// formula in §3.7, with its citation, and both on viridis (REQ-PAY-109).
#[test]
fn declared_ranges_one_signed_reduction_members() {
    check_one_signed(
        &ledger::gen::validate(&ledger::reduction::ledger()).unwrap_or_else(|e| panic!("{e}")),
    );
}

/// The reduction's entries with `coherence` declared (−∞, ∞), cited, as a fixture: a `lin` entry whose declared range
/// spans zero.
fn coherence_unbounded() -> Vec<Entry> {
    let mut l = ledger::reduction::ledger();
    let e = l
        .entries
        .iter_mut()
        .find(|e| e.name == Some("coherence"))
        .expect("coherence");
    e.range = Some(Range::UNBOUNDED);
    e.declaration = Some(Declaration::Cited("a fixture: declared (−∞, ∞)"));
    ledger::gen::validate(&l).unwrap_or_else(|e| panic!("{e}"))
}

negative_control!(
    declared_ranges_one_signed_reduction_members,
    "`coherence` declared (−∞, ∞), as PR #208 built it, is not one-signed",
    expected = "`coherence` is not declared [0, 1]",
    check_one_signed(&coherence_unbounded())
);

/// The boundary of the placement: a `lin` entry declared (−∞, ∞) is placed on `ramp_coolwarm`, so the viridis
/// placement above is the declared `[0, 1]`'s, not the template's for every `lin` member (REQ-PAY-109's control).
#[test]
fn declared_ranges_one_signed_unbounded_fixture_is_coolwarm() {
    check_fixture_coolwarm(&coherence_unbounded());
}

fn check_fixture_coolwarm(entries: &[Entry]) {
    let e = entries
        .iter()
        .find(|e| e.name == "coherence")
        .expect("coherence");
    assert_eq!(e.scale, Scale::Lin, "the fixture is not `lin`");
    assert!(
        e.range_state().spans_zero(),
        "the fixture does not span zero"
    );
    let ramp = NumericView::of(e).expect("a numeric view").ramp();
    assert_eq!(ramp, Ramp::Coolwarm, "the fixture is drawn on {ramp:?}");
}

negative_control!(
    declared_ranges_one_signed_unbounded_fixture_is_coolwarm,
    "`coherence` as declared, [0, 1], is not placed on cool-warm",
    expected = "the fixture does not span zero",
    check_fixture_coolwarm(
        &ledger::gen::validate(&ledger::reduction::ledger()).unwrap_or_else(|e| panic!("{e}"))
    )
);

/// The payload stays strict (R-426): every payload entry's range is cited or provisional, or the entry is one of
/// [`GAPS`]; none is declared by its bounds alone.
#[test]
fn declared_ranges_payload_entries_are_marked() {
    check_marked(&payload());
}

fn check_marked(entries: &[Entry]) {
    for e in entries {
        let gap = GAPS.iter().any(|(f, ..)| *f == e.name);
        assert!(
            e.declaration.is_some() || gap,
            "`{}` is neither cited, provisional nor a listed gap",
            e.name
        );
        assert_ne!(
            e.range_state(),
            RangeState::Declared {
                range: e.range,
                citation: ledger::schema::WRITTEN_BOUNDS
            },
            "`{}` is declared by its bounds alone",
            e.name
        );
    }
}

negative_control!(
    declared_ranges_payload_entries_are_marked,
    "`K_0` with its citation dropped is declared by its bounds alone",
    expected = "`K_0` is neither cited, provisional nor a listed gap",
    {
        let mut entries = payload();
        entries
            .iter_mut()
            .find(|e| e.name == "K_0")
            .expect("K_0")
            .declaration = None;
        check_marked(&entries);
    }
);

/// Checks that the payload fields whose range is a gap are exactly `gaps`, each with the requirement that fills it,
/// a requirement id or none, and its reason; and prints the list, for the M1 gate report (R-426).
fn check_gap_list(states: &[(Entry, RangeState)], gaps: &[(&str, Option<&str>, &str)]) {
    let found: Vec<&str> = states
        .iter()
        .filter(|(_, s)| *s == RangeState::Gap)
        .map(|(e, _)| e.name)
        .collect();
    let listed: Vec<&str> = gaps.iter().map(|(f, ..)| *f).collect();
    assert_eq!(found, listed, "the gap list is not the ledger's gaps");
    println!("The payload ledger's range gaps (R-426; REQ-GEN-035), for the M1 gate report:");
    for (field, fills, why) in gaps {
        assert!(
            fills.is_none_or(|r| r.starts_with("REQ-")),
            "`{field}`'s gap is filled by no requirement id: {fills:?}"
        );
        assert!(!why.is_empty(), "`{field}`'s gap gives no reason");
        let e = &states
            .iter()
            .find(|(e, _)| e.name == *field)
            .expect("a gap")
            .0;
        assert!(
            !lin_or_diverging_scalar(e),
            "the gap `{field}` would be refused"
        );
        println!("- `{field}`: filled by {}; {why}", fills.unwrap_or("none"));
    }
}

#[test]
fn declared_ranges_gap_list() {
    check_gap_list(&states(), &GAPS);
}

negative_control!(
    declared_ranges_gap_list,
    "a gap list missing `r`",
    expected = "the gap list is not the ledger's gaps",
    check_gap_list(&states(), &GAPS[1..])
);

/// The entries of the payload layout, validated.
fn entries_of(ledger: &Ledger) -> Vec<Entry> {
    ledger::gen::validate(ledger).unwrap_or_else(|e| panic!("{e}"))
}

fn layout_entries() -> Vec<Entry> {
    entries_of(&ledger::layout())
}

/// "Spans zero" read independently of `Range::spans_zero`: `lo < 0 < hi`, either end possibly unbounded; an end at 0,
/// open or closed, does not.
fn spans_zero(r: &Range) -> bool {
    let below = match r.lo {
        Bound::Closed(v) | Bound::Open(v) => v < 0.0,
        Bound::Unbounded => true,
    };
    let above = match r.hi {
        Bound::Closed(v) | Bound::Open(v) => v > 0.0,
        Bound::Unbounded => true,
    };
    below && above
}

fn by_name<'a>(es: &'a [Entry], name: &str) -> &'a Entry {
    es.iter()
        .find(|e| e.name == name)
        .unwrap_or_else(|| panic!("no ledger entry `{name}`"))
}

// The declared non-negative ranges, against an independent list.

/// The fields the corpus or their definition make non-negative, as the sources read (not the implementation's
/// list): render_gui_spec §10.1 (`mᵢ ∈ [0,1]`, `|ρ| ∈ [0,1]`); dd_generation_root §3.4 (`d_min > 0`, `closure_min ≥ 0`,
/// `delta_E_max_abs ≥ 0`, `delta_Lz_max_abs ≥ 0`) and §3.6 (log fields, so `> 0`: `rho_ratio`, `r_min_pair_0`);
/// dd_decoder §3.6 (`K₀ = Σ‖pᵢ‖²/2mᵢ ≥ 0`, `virial_ratio = 2K₀/|V₀| ≥ 0`); `lambda_mag`, a magnitude.
const CORPUS_NON_NEGATIVE: [&str; 13] = [
    "m0",
    "m1",
    "m2",
    "rho_mag",
    "lambda_mag",
    "d_min",
    "closure_min",
    "dE_max",
    "dLz_max",
    "rho_ratio",
    "r_min_pair_0",
    "K_0",
    "virial_ratio",
];

fn lower(e: &Entry) -> Option<f64> {
    match e.range.lo {
        Bound::Closed(v) | Bound::Open(v) => Some(v),
        Bound::Unbounded => None,
    }
}

fn check_corpus_non_negative(es: &[Entry], cited: &[(&str, &str)]) {
    for name in CORPUS_NON_NEGATIVE {
        let e = by_name(es, name);
        let lo = lower(e);
        assert!(
            lo.is_some_and(|v| v >= 0.0),
            "`{name}`, non-negative by the corpus, declares no lower bound ≥ 0: {:?}",
            e.range
        );
        assert!(
            !spans_zero(&e.range),
            "`{name}`'s declared range spans zero, so its view would be on cool-warm"
        );
        let c = cited
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, c)| *c)
            .unwrap_or_else(|| panic!("`{name}`'s declared lower bound has no citation"));
        assert!(
            c.contains('§') || c.contains("R-"),
            "`{name}`'s citation names no section or ruling: {c}"
        );
    }
    // The mass fractions' whole declared domain is [0, 1] (render_gui_spec §10.1).
    for m in ["m0", "m1", "m2"] {
        let e = by_name(es, m);
        assert_eq!(
            (e.range.lo, e.range.hi),
            (Bound::Closed(0.0), Bound::Closed(1.0)),
            "`{m}` is not declared [0, 1]"
        );
    }
    // V_0 can't be positive (dd_decoder §3.6: `V₀ = −Σ mᵢmⱼ/‖rᵢ − rⱼ‖`).
    let v = by_name(es, "V_0");
    assert!(
        matches!(v.range.hi, Bound::Closed(h) | Bound::Open(h) if h <= 0.0),
        "`V_0` declares no upper bound ≤ 0: {:?}",
        v.range
    );
}

#[test]
fn declared_ranges_non_negative_fields() {
    check_corpus_non_negative(&layout_entries(), &NON_NEGATIVE);
}

negative_control!(
    declared_ranges_non_negative_fields,
    "the ledger's unbounded default left on virial_ratio is caught",
    expected = "`virial_ratio`, non-negative by the corpus, declares no lower bound",
    {
        let mut es = layout_entries();
        es.iter_mut()
            .find(|e| e.name == "virial_ratio")
            .unwrap()
            .range = Range::UNBOUNDED;
        check_corpus_non_negative(&es, &NON_NEGATIVE)
    }
);

// The views, evaluated by a small interpreter of their own WGSL.

/// A value of the small WGSL subset the generated views' bodies use.
#[derive(Clone, Copy, Debug, PartialEq)]
enum V {
    S(f64),
    V2(f64, f64),
    B(bool),
}

impl V {
    fn s(self) -> f64 {
        match self {
            V::S(x) => x,
            v => panic!("not a scalar: {v:?}"),
        }
    }
}

/// render_gui_spec §10.1: `clamp((x − l)/(h − l), 0, 1)`, `(l, h) = select((lo, hi), meas, auto)`, a degenerate
/// range reading 0.
fn range_norm_spec(x: f64, lo: f64, hi: f64, auto: bool, meas: (f64, f64)) -> f64 {
    let (l, h) = if auto { meas } else { (lo, hi) };
    if h == l {
        0.0
    } else {
        ((x - l) / (h - l)).clamp(0.0, 1.0)
    }
}

struct Eval<'a> {
    toks: Vec<String>,
    at: usize,
    env: &'a BTreeMap<String, V>,
}

fn tokens(s: &str) -> Vec<String> {
    let c: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        if ch.is_whitespace() {
            i += 1;
        } else if ch.is_ascii_digit()
            || (ch == '.' && c.get(i + 1).is_some_and(char::is_ascii_digit))
        {
            let start = i;
            while i < c.len()
                && (c[i].is_ascii_alphanumeric()
                    || c[i] == '.'
                    || ((c[i] == '-' || c[i] == '+') && matches!(c[i - 1], 'e' | 'E')))
            {
                i += 1;
            }
            out.push(c[start..i].iter().collect());
        } else if ch.is_alphabetic() || ch == '_' {
            let start = i;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_' || c[i] == '.') {
                i += 1;
            }
            out.push(c[start..i].iter().collect());
        } else if (ch == '!' || ch == '=' || ch == '<' || ch == '>') && c.get(i + 1) == Some(&'=') {
            out.push(c[i..i + 2].iter().collect());
            i += 2;
        } else {
            out.push(ch.to_string());
            i += 1;
        }
    }
    out
}

impl Eval<'_> {
    fn peek(&self) -> Option<&str> {
        self.toks.get(self.at).map(String::as_str)
    }

    fn next(&mut self) -> String {
        let t = self.toks[self.at].clone();
        self.at += 1;
        t
    }

    fn expect(&mut self, t: &str) {
        let got = self.next();
        assert_eq!(got, t, "WGSL: expected `{t}`");
    }

    fn cmp(&mut self) -> V {
        let a = self.sum();
        match self.peek() {
            Some("!=") => {
                self.next();
                V::B(a.s() != self.sum().s())
            }
            Some("==") => {
                self.next();
                V::B(a.s() == self.sum().s())
            }
            _ => a,
        }
    }

    fn sum(&mut self) -> V {
        let mut a = self.product();
        while let Some(op @ ("+" | "-")) = self.peek() {
            let op = op.to_owned();
            self.next();
            let b = self.product().s();
            a = V::S(if op == "+" { a.s() + b } else { a.s() - b });
        }
        a
    }

    fn product(&mut self) -> V {
        let mut a = self.unary();
        while let Some(op @ ("*" | "/")) = self.peek() {
            let op = op.to_owned();
            self.next();
            let b = self.unary().s();
            a = V::S(if op == "*" { a.s() * b } else { a.s() / b });
        }
        a
    }

    fn unary(&mut self) -> V {
        if self.peek() == Some("-") {
            self.next();
            return V::S(-self.unary().s());
        }
        self.primary()
    }

    fn args(&mut self) -> Vec<V> {
        self.expect("(");
        let mut out = Vec::new();
        if self.peek() == Some(")") {
            self.next();
            return out;
        }
        loop {
            out.push(self.cmp());
            match self.next().as_str() {
                "," => {}
                ")" => return out,
                t => panic!("WGSL: unexpected `{t}` in arguments"),
            }
        }
    }

    fn primary(&mut self) -> V {
        let t = self.next();
        if t == "(" {
            let v = self.cmp();
            self.expect(")");
            return v;
        }
        if t.chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit() || c == '.')
        {
            let n = t.trim_end_matches(['u', 'i', 'f']);
            return V::S(
                n.parse()
                    .unwrap_or_else(|e| panic!("WGSL literal `{t}`: {e}")),
            );
        }
        if t == "vec2" {
            for k in ["<", "f32", ">"] {
                self.expect(k);
            }
            let a = self.args();
            return V::V2(a[0].s(), a[1].s());
        }
        if self.peek() == Some("(") {
            let a = self.args();
            return match t.as_str() {
                "abs" => V::S(a[0].s().abs()),
                "max" => V::S(a[0].s().max(a[1].s())),
                "min" => V::S(a[0].s().min(a[1].s())),
                "f32" => V::S(a[0].s()),
                "clamp" => V::S(a[0].s().clamp(a[1].s(), a[2].s())),
                "range_norm" => {
                    let V::B(auto) = a[3] else {
                        panic!("range_norm's auto is not a bool: {:?}", a[3])
                    };
                    let V::V2(ml, mh) = a[4] else {
                        panic!("range_norm's meas is not a vec2: {:?}", a[4])
                    };
                    V::S(range_norm_spec(
                        a[0].s(),
                        a[1].s(),
                        a[2].s(),
                        auto,
                        (ml, mh),
                    ))
                }
                f => panic!("WGSL: no `{f}` in the interpreter"),
            };
        }
        if let Some(v) = self.env.get(&t) {
            return *v;
        }
        if let Some((base, c)) = t.rsplit_once('.') {
            if let Some(V::V2(x, y)) = self.env.get(base) {
                return V::S(match c {
                    "x" => *x,
                    "y" => *y,
                    _ => panic!("WGSL: `{t}`"),
                });
            }
        }
        panic!("WGSL: unknown name `{t}`")
    }
}

fn eval(expr: &str, env: &BTreeMap<String, V>) -> V {
    let mut e = Eval {
        toks: tokens(expr),
        at: 0,
        env,
    };
    let v = e.cmp();
    assert_eq!(e.at, e.toks.len(), "WGSL: trailing tokens in `{expr}`");
    v
}

/// The statements of `colour()`'s body, trimmed.
fn body(wgsl: &str) -> Vec<String> {
    let start = wgsl
        .find("fn colour(ctx: Ctx) -> vec3<f32> {")
        .unwrap_or_else(|| panic!("no colour() in:\n{wgsl}"));
    wgsl[start..]
        .lines()
        .skip(1)
        .map(str::trim)
        .take_while(|l| *l != "}")
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect()
}

/// A numeric view, run at one value: the ramp it returns and the place on it, for `raw = x`, `RANGE_AUTO = auto`,
/// `u_range = meas`, the guard lines skipped (`x` is finite and no sentinel).
fn run(wgsl: &str, x: f64, auto: bool, meas: (f64, f64)) -> (String, f64) {
    let mut env = BTreeMap::new();
    env.insert("raw".to_owned(), V::S(x));
    env.insert(
        "uniforms.RANGE_AUTO".to_owned(),
        V::S(f64::from(u8::from(auto))),
    );
    env.insert("uniforms.u_range".to_owned(), V::V2(meas.0, meas.1));
    env.insert("ctx.params.horizon_steps".to_owned(), V::S(1000.0));
    for line in body(wgsl).iter().skip(1) {
        if line.starts_with("if ") {
            continue;
        }
        if let Some(rest) = line.strip_prefix("let ") {
            let (name, expr) = rest.split_once('=').expect("a let binding");
            let v = eval(expr.trim().trim_end_matches(';'), &env);
            env.insert(name.trim().to_owned(), v);
            continue;
        }
        let ret = line
            .strip_prefix("return ")
            .and_then(|r| r.strip_suffix(';'))
            .unwrap_or_else(|| panic!("unexpected line `{line}`"));
        let (ramp, inner) = ret.split_once('(').expect("a ramp call");
        let inner = inner.strip_suffix(')').expect("the ramp call's close");
        return (ramp.to_owned(), eval(inner, &env).s());
    }
    panic!("colour() has no return")
}

fn checked_in(field: &str) -> String {
    let p = PathBuf::from(crate::manifest_dir())
        .join("../render/frag/debug/generated")
        .join(format!("{field}.wgsl"));
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// Every scalar field the template colours on a `lin` or `diverging` scale with no sentinel: its checked-in view,
/// which must be the generator's.
fn signed_or_lin_views() -> Vec<(Entry, String)> {
    let l = ledger::layout();
    let es = entries_of(&l);
    es.iter()
        .filter(|e| {
            !matches!(e.ty, FieldType::Vector { .. })
                && e.floor.is_none()
                && e.sentinel.is_none()
                && matches!(e.scale, Scale::Lin | Scale::Diverging)
        })
        .filter_map(|e| {
            let gen = numeric_view(&l.words, &es, e.name, None)?;
            let file = checked_in(e.name);
            assert_eq!(
                gen, file,
                "`{}`'s checked-in view is not the generator's",
                e.name
            );
            Some((e.clone(), file))
        })
        .collect()
}

const T_TOL: f64 = 1e-12;

/// Each view's ramp follows its declared range: a zero-spanning field is on `ramp_coolwarm` with 0 at ½ in both
/// modes over an asymmetric measured range, ±M at the ends; any other is on `ramp_viridis`, increasing.
fn check_ramps(views: &[(Entry, String)]) {
    let mut n_cool = 0;
    for (e, wgsl) in views {
        let f = e.name;
        if spans_zero(&e.range) {
            n_cool += 1;
            let meas = (-1.0, 4.0);
            for auto in [true, false] {
                let (ramp, t0) = run(wgsl, 0.0, auto, meas);
                assert_eq!(ramp, "ramp_coolwarm", "`{f}` spans zero but is on {ramp}");
                assert!(
                    (t0 - 0.5).abs() < T_TOL,
                    "`{f}`'s 0 is at t = {t0}, not ½ (auto {auto})"
                );
                let (_, hi) = run(wgsl, 4.0, auto, meas);
                let (_, lo) = run(wgsl, -4.0, auto, meas);
                assert!(
                    (hi - 1.0).abs() < T_TOL && lo.abs() < T_TOL,
                    "`{f}`'s ±M are at {lo}, {hi}, not 0 and 1 over [−M, M] (auto {auto})"
                );
            }
        } else {
            let (ramp, _) = run(wgsl, 0.5, true, (0.0, 1.0));
            assert_eq!(
                ramp, "ramp_viridis",
                "`{f}`, whose range {:?} does not span zero, is on {ramp}",
                e.range
            );
            let ts: Vec<f64> = [0.1, 0.4, 0.8]
                .iter()
                .map(|&x| run(wgsl, x, true, (0.0, 1.0)).1)
                .collect();
            assert!(
                ts[0] < ts[1] && ts[1] < ts[2],
                "`{f}`'s view does not increase in the value: {ts:?}"
            );
        }
    }
    assert!(
        n_cool >= 3,
        "only {n_cool} zero-spanning lin or diverging views"
    );
}

#[test]
fn numeric_view_template_ramp_follows_declared_range() {
    check_ramps(&signed_or_lin_views());
}

negative_control!(
    numeric_view_template_ramp_follows_declared_range,
    "E_0 placed on its measured range rather than the symmetric one is caught",
    expected = "`E_0`'s 0 is at t =",
    {
        let views: Vec<(Entry, String)> = signed_or_lin_views()
            .into_iter()
            .map(|(e, w)| {
                let w = if e.name == "E_0" {
                    assert!(w.contains("vec2<f32>(-m, m)"));
                    w.replace("vec2<f32>(-m, m)", "uniforms.u_range")
                } else {
                    w
                };
                (e, w)
            })
            .collect();
        check_ramps(&views)
    }
);

/// `K_0` and `V_0`: `ramp_viridis`, both headers defaulting to `RANGE_AUTO = 1`, increasing in the value in
/// both modes; auto: `t = 0` the measured minimum; fixed: `K_0`'s declared 0 and `V_0`'s measured minimum, a positive
/// `V_0` clamped to `t = 1`.
fn check_k0_v0(k0: &str, v0: &str) {
    for (f, w) in [("K_0", k0), ("V_0", v0)] {
        let d = ShaderDeclaration::parse(w).unwrap_or_else(|e| panic!("`{f}`: {e:?}"));
        let ra = d
            .uniforms
            .iter()
            .find(|u| u.name == "RANGE_AUTO")
            .unwrap_or_else(|| panic!("`{f}` has no RANGE_AUTO"));
        assert_eq!(ra.default, vec![1.0], "`{f}`'s RANGE_AUTO default");
    }
    let at = |w: &str, x: f64, auto: bool, meas: (f64, f64)| {
        let (ramp, t) = run(w, x, auto, meas);
        assert_eq!(ramp, "ramp_viridis", "a one-signed view on {ramp}");
        t
    };
    let close = |a: f64, b: f64| (a - b).abs() < T_TOL;
    // K_0, measured over [0.3, 2.3].
    let km = (0.3, 2.3);
    let (a0, a1, ah) = (
        at(k0, 0.3, true, km),
        at(k0, 2.3, true, km),
        at(k0, 1.3, true, km),
    );
    assert!(
        close(a0, 0.0) && close(a1, 1.0) && close(ah, 0.5),
        "`K_0` under auto: t(min) = {a0}, t(max) = {a1}, t(mid) = {ah}, not 0, 1, ½"
    );
    let (f0, f1, fh) = (
        at(k0, 0.0, false, km),
        at(k0, 2.3, false, km),
        at(k0, 1.15, false, km),
    );
    assert!(
        close(f0, 0.0) && close(f1, 1.0) && close(fh, 0.5),
        "`K_0` under fixed: t(0) = {f0}, t(max) = {f1}, t(max/2) = {fh}, not 0, 1, ½"
    );
    // V_0, measured over [−3, −1].
    let vm = (-3.0, -1.0);
    let (a0, a1, ah) = (
        at(v0, -3.0, true, vm),
        at(v0, -1.0, true, vm),
        at(v0, -2.0, true, vm),
    );
    assert!(
        close(a0, 0.0) && close(a1, 1.0) && close(ah, 0.5),
        "`V_0` under auto: its most negative value is at t = {a0}, its max at {a1}, mid {ah}; not 0, 1, ½"
    );
    let (f0, f1, fh, fp) = (
        at(v0, -3.0, false, vm),
        at(v0, 0.0, false, vm),
        at(v0, -1.5, false, vm),
        at(v0, 0.5, false, vm),
    );
    assert!(
        close(f0, 0.0) && close(f1, 1.0) && close(fh, 0.5),
        "`V_0` under fixed: t(min) = {f0}, t(0) = {f1}, t(min/2) = {fh}, not 0, 1, ½"
    );
    assert!(
        close(fp, 1.0),
        "`V_0` = +0.5 under fixed reads t = {fp}, not clamped to 1"
    );
}

#[test]
fn numeric_view_template_k0_v0_viridis_both_modes() {
    check_k0_v0(&checked_in("K_0"), &checked_in("V_0"));
}

negative_control!(
    numeric_view_template_k0_v0_viridis_both_modes,
    "V_0 mapped decreasing, its most negative value at the bright end, is caught",
    expected = "`V_0` under auto",
    {
        let v0 =
            checked_in("V_0").replace("ramp_viridis(range_norm(", "ramp_viridis(1.0 - range_norm(");
        check_k0_v0(&checked_in("K_0"), &v0)
    }
);

#[cfg(feature = "controls")]
mod numeric_view_template_k0_on_coolwarm {
    use super::*;
    negative_control!(
        numeric_view_template_k0_v0_viridis_both_modes,
        "K_0 on the old diverging view is caught",
        expected = "a one-signed view on ramp_coolwarm",
        {
            let k0 = checked_in("E_0").replace("ctx.sample.E_0", "ctx.ic.K_0");
            check_k0_v0(&k0, &checked_in("V_0"))
        }
    );
}

fn entry<'a>(es: &'a [Entry], name: &str) -> &'a Entry {
    es.iter()
        .find(|e| e.name == name)
        .unwrap_or_else(|| panic!("no payload field `{name}`"))
}

fn state(es: &[Entry], name: &str) -> RangeState {
    payload::range_state(entry(es, name)).unwrap_or_else(|| panic!("`{name}` has no range state"))
}

// A gap on a `lin` or `diverging` scalar fails generation, naming it.

// ── An undeclared range never spans zero, so never puts a field on cool-warm ───────────────────────────────────────

#[test]
fn declared_ranges_gap_state_never_spans_zero() {
    assert!(!RangeState::Gap.spans_zero(), "a gap spans zero");
    let es = payload();
    for (name, ..) in GAPS {
        assert!(
            !payload::spans_zero(entry(&es, name)),
            "the gap `{name}` spans zero"
        );
    }
}

negative_control!(
    declared_ranges_gap_state_never_spans_zero,
    "a provisional range spans zero (`mean_y`, the payload's last, is declared)",
    expected = "the provisional range spans zero",
    assert!(
        !payload::spans_zero(&marked(
            Range::UNBOUNDED,
            Some(Declaration::Provisional(QA_REQUIREMENT))
        )),
        "the provisional range spans zero"
    )
);

// `q_mass` and `mean_y` are declared, so neither is provisional.

// ── The declared fields and their citations ───────────────────────────────────────────────────────────────────────

/// Each field declared (−∞, ∞), and what its citation must name.
const SIGNED_FIELDS: [(&str, &[&str]); 8] = [
    ("S", &["R-423"]),
    ("ftle", &["R-423"]),
    ("diffusion", &["R-423"]),
    ("C_ty", &["R-423", "C_tt(n)", "diffusion"]),
    ("E_0", &["§3.4", "diverging"]),
    ("Lz_0", &["§3.4", "diverging"]),
    ("energy_drift", &["§3.8", "§3.4"]),
    ("Lz_drift", &["§3.8", "§3.4"]),
];

fn check_declared_unbounded(es: &[Entry], want: &[(&str, &[&str])]) {
    for (name, phrases) in want {
        let RangeState::Declared { range, citation } = state(es, name) else {
            panic!("`{name}` is not declared");
        };
        assert_eq!(range, Range::UNBOUNDED, "`{name}` is not declared (−∞, ∞)");
        assert_eq!(
            entry(es, name).range,
            Range::UNBOUNDED,
            "`{name}` writes another range"
        );
        for p in *phrases {
            assert!(
                citation.contains(p),
                "`{name}`'s citation does not name {p}: {citation}"
            );
        }
    }
}

#[test]
fn declared_ranges_declared_citations() {
    let es = payload();
    check_declared_unbounded(&es, &SIGNED_FIELDS);
    // The drifts generate though floored; the rest are drawn on cool-warm, signed.
    for (name, _) in SIGNED_FIELDS {
        let e = entry(&es, name);
        assert!(payload::spans_zero(e), "`{name}` does not span zero");
        if e.floor.is_none() {
            assert_eq!(
                NumericView::of(e).map(|v| v.ramp()),
                Some(Ramp::Coolwarm),
                "`{name}` is not on ramp_coolwarm"
            );
        }
    }
}

negative_control!(
    declared_ranges_declared_citations,
    "`theta`, a gap, is not declared",
    expected = "`theta` is not declared",
    check_declared_unbounded(&payload(), &[("theta", &["R-423"])])
);

// ── The gap list ──────────────────────────────────────────────────────────────────────────────────────────────────

/// Checks that `gaps` names exactly the payload's gaps, none a `lin` or `diverging` scalar, each with a REQ id or none,
/// and the examples the task names among them.
fn check_gap_names(es: &[Entry], gaps: &[(&str, Option<&str>, &str)]) {
    let listed: BTreeSet<&str> = gaps.iter().map(|g| g.0).collect();
    let actual: BTreeSet<&str> = es
        .iter()
        .filter(|e| payload::range_state(e) == Some(RangeState::Gap))
        .map(|e| e.name)
        .collect();
    assert_eq!(listed, actual, "the gap list is not the ledger's gaps");
    for (name, req, _) in gaps {
        let e = entry(es, name);
        let ramp_scale = matches!(e.scale, Scale::Lin | Scale::Diverging);
        let scalar = !matches!(e.ty, FieldType::Vector { .. });
        assert!(
            !(ramp_scale && scalar),
            "the gap `{name}` is a lin or diverging scalar"
        );
        if let Some(r) = req {
            assert!(
                r.starts_with("REQ-"),
                "`{name}`'s filler is no requirement: {r}"
            );
        }
    }
    // `rho_angle` is declared (−π, π], so it is no gap.
    for name in ["theta", "r", "p", "r_sh", "p_sh"] {
        assert!(listed.contains(name), "`{name}` is not listed as a gap");
    }
}

#[test]
fn declared_ranges_gap_list_names_the_examples() {
    check_gap_names(&payload(), &GAPS);
    for (name, req, why) in GAPS {
        println!("gap `{name}`: filled by {} — {why}", req.unwrap_or("none"));
    }
}

negative_control!(
    declared_ranges_gap_list_names_the_examples,
    "the gap list with `theta` dropped",
    expected = "the gap list is not the ledger's gaps",
    {
        let gaps: Vec<_> = GAPS.iter().copied().filter(|g| g.0 != "theta").collect();
        check_gap_names(&payload(), &gaps);
    }
);

// ── No view changes ramp ─────────────────────────────────────────────────────────────────────────────────────────

/// The views on cool-warm: the signed scalars `ftle`, `S`, `diffusion`, `C_ty`, the `diverging` `E_0` and `Lz_0`, and
/// the regularised drift's `dE_reg_final`. `q_mass` and `mean_y` are declared one-signed, so they are on viridis.
const COOLWARM: [&str; 7] = [
    "ftle",
    "S",
    "diffusion",
    "C_ty",
    "E_0",
    "Lz_0",
    "dE_reg_final",
];

fn check_coolwarm_set(es: &[Entry], want: &[&str]) {
    let got: BTreeSet<&str> = es
        .iter()
        .filter(|e| NumericView::of(e).map(|v| v.ramp()) == Some(Ramp::Coolwarm))
        .map(|e| e.name)
        .collect();
    let want: BTreeSet<&str> = want.iter().copied().collect();
    assert_eq!(got, want, "the cool-warm views changed");
}

#[test]
fn declared_ranges_coolwarm_set_unchanged() {
    check_coolwarm_set(&payload(), &COOLWARM);
}

negative_control!(
    declared_ranges_coolwarm_set_unchanged,
    "all but `ftle` taken off the expected set",
    expected = "the cool-warm views changed",
    check_coolwarm_set(&payload(), &COOLWARM[..1])
);

// The three range states, by the entry's own mark.

/// A complete scalar `qa_state` entry, `lin` over `range`, with the range mark `mark`.
fn marked(range: Range, mark: Option<Declaration>) -> Entry {
    let mut b = EntryBuilder::new("qa_state")
        .location(Location::Scalar(0))
        .ty(FieldType::F32)
        .scale(Scale::Lin)
        .range(range)
        .provenance(ledger::schema::Provenance::Kernel)
        .consumers(&[ledger::schema::Consumer::Render]);
    b.declaration = mark;
    b.build().unwrap_or_else(|e| panic!("{e}"))
}

const QA_CITATION: &str = "qa fixture: dd_generation_root §3.8 `declared(lo, hi, citation)`";
const QA_REQUIREMENT: &str = "REQ-QA-FIXTURE";

fn from_zero() -> Range {
    Range {
        lo: Bound::Closed(0.0),
        hi: Bound::Unbounded,
    }
}

fn signed_finite() -> Range {
    Range {
        lo: Bound::Open(-1.0),
        hi: Bound::Closed(1.0),
    }
}

fn check_gap(e: &Entry) {
    assert_eq!(e.range_state(), RangeState::Gap, "the range is not a gap");
    assert!(!e.range_state().spans_zero(), "the gap spans zero");
}

#[test]
fn declared_ranges_state_unmarked_unbounded_is_gap() {
    // §3.8 `gap`: "no range is declared; the (−∞, ∞) the ledger once wrote by default. A gap never spans zero."
    check_gap(&marked(Range::UNBOUNDED, None));
}

negative_control!(
    declared_ranges_state_unmarked_unbounded_is_gap,
    "the same (−∞, ∞) with a citation is declared, not a gap",
    expected = "the range is not a gap",
    check_gap(&marked(
        Range::UNBOUNDED,
        Some(Declaration::Cited(QA_CITATION))
    ))
);

/// An unmarked entry over `range` is no gap, and spans zero exactly when `range` does (`lo < 0 < hi`).
fn check_written_not_gap(range: Range, spans: bool) {
    let state = marked(range, None).range_state();
    match state {
        RangeState::Declared { range: r, .. } => {
            assert_eq!(r, range, "the declared range is not the written one")
        }
        other => panic!("the written range {range} is not declared: {other:?}"),
    }
    assert_eq!(
        state.spans_zero(),
        spans,
        "{range} spans zero: {}",
        state.spans_zero()
    );
}

#[test]
fn declared_ranges_state_unmarked_written_bounds_are_no_gap() {
    // Only the (−∞, ∞) written by default declares nothing (§3.8 `gap`); a range written with a bound is not that.
    check_written_not_gap(from_zero(), false);
    check_written_not_gap(signed_finite(), true);
    check_written_not_gap(
        Range {
            lo: Bound::Unbounded,
            hi: Bound::Closed(0.0),
        },
        false,
    );
}

negative_control!(
    declared_ranges_state_unmarked_written_bounds_are_no_gap,
    "the unmarked (−∞, ∞) is a gap, not declared",
    expected = "is not declared",
    check_written_not_gap(Range::UNBOUNDED, true)
);

fn check_cited(e: &Entry) {
    match e.range_state() {
        RangeState::Declared { range, citation } => {
            assert_eq!(range, Range::UNBOUNDED, "the cited range is not (−∞, ∞)");
            assert_eq!(citation, QA_CITATION, "the citation is not the one given");
        }
        other => panic!("the cited (−∞, ∞) is not declared: {other:?}"),
    }
    assert!(
        e.range_state().spans_zero(),
        "a declared (−∞, ∞) does not span zero"
    );
}

#[test]
fn declared_ranges_state_cited_unbounded_is_declared() {
    // §3.8 `declared(lo, hi, citation)`: "Only a declared range spans zero or not"; (−∞, ∞) does.
    check_cited(&marked(
        Range::UNBOUNDED,
        Some(Declaration::Cited(QA_CITATION)),
    ));
}

negative_control!(
    declared_ranges_state_cited_unbounded_is_declared,
    "the same (−∞, ∞) uncited is a gap",
    expected = "the cited (−∞, ∞) is not declared",
    check_cited(&marked(Range::UNBOUNDED, None))
);

fn check_provisional_state(e: &Entry) {
    match e.range_state() {
        RangeState::Provisional { requirement } => {
            assert_eq!(
                requirement, QA_REQUIREMENT,
                "the provisional mark names another requirement"
            )
        }
        other => panic!("the provisional (−∞, ∞) is not provisional: {other:?}"),
    }
    // §3.8 `provisional(requirement)`: "drawn meanwhile as (−∞, ∞), so spanning zero".
    assert!(
        e.range_state().spans_zero(),
        "a provisional range does not span zero"
    );
}

#[test]
fn declared_ranges_state_provisional_unbounded() {
    check_provisional_state(&marked(
        Range::UNBOUNDED,
        Some(Declaration::Provisional(QA_REQUIREMENT)),
    ));
}

negative_control!(
    declared_ranges_state_provisional_unbounded,
    "a cited (−∞, ∞) is declared, not provisional",
    expected = "the provisional (−∞, ∞) is not provisional",
    check_provisional_state(&marked(
        Range::UNBOUNDED,
        Some(Declaration::Cited(QA_CITATION))
    ))
);

fn check_marked_not_gap(e: &Entry) {
    assert_ne!(e.range_state(), RangeState::Gap, "a marked range is a gap");
}

#[test]
fn declared_ranges_state_provisional_written_bounds_are_no_gap() {
    // A range the human has marked is not one "no range is declared" for (§3.8 `gap`), whatever bounds it writes.
    for range in [from_zero(), signed_finite(), Range::UNBOUNDED] {
        check_marked_not_gap(&marked(
            range,
            Some(Declaration::Provisional(QA_REQUIREMENT)),
        ));
    }
}

negative_control!(
    declared_ranges_state_provisional_written_bounds_are_no_gap,
    "the unmarked (−∞, ∞) is a gap",
    expected = "a marked range is a gap",
    check_marked_not_gap(&marked(Range::UNBOUNDED, None))
);

// ── A marked fresh field generates on cool-warm; a gap never carries `diverging` ─────────────────────────────────

/// The payload ledger plus a fresh `qa_fixture` of type `ty`, derived from `S`, `scale` over (−∞, ∞) with `mark`.
fn with_marked_fixture(ty: FieldType, scale: Scale, mark: Option<Declaration>) -> Ledger {
    let mut l = payload::ledger();
    let mut b = EntryBuilder::new("qa_fixture")
        .location(Location::Derived { from: vec!["S"] })
        .ty(ty)
        .scale(scale)
        .range(Range::UNBOUNDED)
        .provenance(ledger::schema::Provenance::Kernel)
        .consumers(&[ledger::schema::Consumer::Render]);
    b.declaration = mark;
    l.entries.push(b);
    l
}

/// Generation of `l` passes and draws `qa_fixture` on `ramp_coolwarm`.
fn check_generates_coolwarm(l: &Ledger) {
    let es = ledger::gen::validate(l).unwrap_or_else(|e| panic!("generation refused: {e}"));
    assert_eq!(
        NumericView::of(entry(&es, "qa_fixture")).map(|v| v.ramp()),
        Some(Ramp::Coolwarm),
        "the fixture is not on ramp_coolwarm"
    );
}

#[test]
fn declared_ranges_marked_fresh_cited_generates_on_coolwarm() {
    // A `lin` field whose declared range spans zero is on the diverging ramp.
    check_generates_coolwarm(&with_marked_fixture(
        FieldType::F32,
        Scale::Lin,
        Some(Declaration::Cited(QA_CITATION)),
    ));
}

negative_control!(
    declared_ranges_marked_fresh_cited_generates_on_coolwarm,
    "the same fixture uncited is a gap, refused",
    expected = "generation refused",
    check_generates_coolwarm(&with_marked_fixture(FieldType::F32, Scale::Lin, None))
);

#[test]
fn declared_ranges_marked_fresh_provisional_generates_on_coolwarm() {
    // A provisional range is kept on cool-warm.
    check_generates_coolwarm(&with_marked_fixture(
        FieldType::F32,
        Scale::Lin,
        Some(Declaration::Provisional(QA_REQUIREMENT)),
    ));
}

negative_control!(
    declared_ranges_marked_fresh_provisional_generates_on_coolwarm,
    "the same fixture unmarked is a gap, refused",
    expected = "generation refused",
    check_generates_coolwarm(&with_marked_fixture(FieldType::F32, Scale::Lin, None))
);

// ── Every drawn `lin` or `diverging` scalar cites a source ──────────────────────────────────────────────────────

/// The two reduction members whose ranges are one-signed, with the formula text dd_generation_root §3.7 gives each.
const MEMBERS: [(&str, &str); 2] = [
    (
        "running_mean_divergence",
        "running_mean_divergence(t) = (1/n)·Σ",
    ),
    ("coherence", "coherence = 1 − n_unresolved / N²"),
];

fn doc() -> String {
    let path = std::path::Path::new(crate::manifest_dir())
        .join("../../docs/design/principia_dd_generation_root.md");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn reduction() -> Vec<Entry> {
    ledger::gen::validate(&ledger::reduction::ledger()).unwrap_or_else(|e| panic!("{e}"))
}

fn reduction_member<'a>(entries: &'a [Entry], name: &str) -> &'a Entry {
    entries
        .iter()
        .find(|e| e.name == name)
        .unwrap_or_else(|| panic!("no reduction member `{name}`"))
}

/// Parses a §3.8 range cell as the doc writes it: `[a, b]`, `(a, b)`, mixed, with `∞` / `−∞` unbounded.
fn parse_range(cell: &str) -> Range {
    let cell = cell.trim();
    let num = |s: &str| -> Option<f64> {
        let s = s.trim().replace('−', "-");
        if s.ends_with('∞') {
            None
        } else {
            Some(s.parse().unwrap_or_else(|_| panic!("bad bound `{s}`")))
        }
    };
    let (open_lo, open_hi) = (cell.starts_with('('), cell.ends_with(')'));
    let inner = &cell[cell.char_indices().nth(1).unwrap().0..cell.len() - 1];
    let (a, b) = inner.split_once(',').expect("a range cell has a comma");
    let bound = |v: Option<f64>, open: bool| match v {
        None => Bound::Unbounded,
        Some(v) if open => Bound::Open(v),
        Some(v) => Bound::Closed(v),
    };
    Range {
        lo: bound(num(a), open_lo),
        hi: bound(num(b), open_hi),
    }
}

/// Checks that `doc`'s §3.8 entries table row for each member gives `lin` and a range that does not span zero, and
/// that `entries` declares that exact range, `lin`, with a citation (not a gap, not provisional).
fn check_doc_rows(doc: &str, entries: &[Entry]) {
    for (name, _) in MEMBERS {
        let prefix = format!("| `{name}` |");
        let row = subsection(doc, "Layout and §3.8 entries")
            .lines()
            .find(|l| l.starts_with(&prefix))
            .unwrap_or_else(|| panic!("no §3.8 table row for `{name}`"));
        let cells: Vec<&str> = row.split('|').map(str::trim).collect();
        // | name | location | type | scale | range | notes |
        assert_eq!(cells[4], "lin", "`{name}`'s row is not `lin`: {row}");
        let range = parse_range(cells[5]);
        assert!(
            !range.spans_zero(),
            "`{name}`'s §3.8 row declares a range spanning zero: {row}"
        );
        let e = reduction_member(entries, name);
        assert_eq!(e.scale, Scale::Lin, "`{name}` is not `lin` in the ledger");
        match e.range_state() {
            RangeState::Declared {
                range: declared,
                citation,
            } => {
                assert_eq!(
                    declared, range,
                    "`{name}`: the ledger declares {declared}, the doc row {range}"
                );
                assert_ne!(
                    citation,
                    ledger::schema::WRITTEN_BOUNDS,
                    "`{name}` is declared by its bounds alone, with no citation"
                );
            }
            other => panic!("`{name}`'s range is not declared: {other:?}"),
        }
    }
}

/// dd_generation_root's §3.8 table rows and the ledger agree, each a cited range that does not span zero.
#[test]
fn declared_ranges_doc_rows_match_ledger() {
    check_doc_rows(&doc(), &reduction());
}

negative_control!(
    declared_ranges_doc_rows_match_ledger,
    "the doc row as PR #208 built it, (−∞, ∞), is refused",
    expected = "declares a range spanning zero",
    check_doc_rows(
        &doc().replace(
            "| `coherence` | scalar-index 44 | f32 | lin | [0, 1] |",
            "| `coherence` | scalar-index 44 | f32 | lin | (−∞, ∞) |",
        ),
        &reduction()
    )
);

/// The text of §3.7 subsection `heading` (a `####` heading) of `doc`.
fn subsection<'a>(doc: &'a str, heading: &str) -> &'a str {
    let start = doc.find("\n### 3.7 ").expect("§3.7");
    let end = start + doc[start..].find("\n### 3.7a").expect("§3.7a");
    let s37 = &doc[start..end];
    let marker = format!("\n#### {heading}");
    let at = s37
        .find(&marker)
        .unwrap_or_else(|| panic!("§3.7 has no subsection \"{heading}\""));
    let body = &s37[at + marker.len()..];
    &body[..body.find("\n#### ").unwrap_or(body.len())]
}

/// Checks each member's citation in `entries`: it names §3.7 and a §3.7 subsection (quoted after `§3.7`) whose text
/// holds the member's formula, the declared `[0, 1]`, and its requirement.
fn check_citations(doc: &str, entries: &[Entry]) {
    for (name, formula) in MEMBERS {
        let RangeState::Declared { citation, .. } = reduction_member(entries, name).range_state()
        else {
            panic!("`{name}`'s range is not declared");
        };
        let after = citation
            .split_once("§3.7 \"")
            .unwrap_or_else(|| panic!("`{name}`'s citation names no §3.7 subsection: `{citation}`"))
            .1;
        let heading = &after[..after.find('"').expect("a closing quote")];
        assert!(
            subsection(doc, heading).contains(formula),
            "`{name}`'s citation names §3.7 \"{heading}\", which does not give its formula `{formula}`"
        );
        for phrase in ["REQ-PAY-109", "[0, 1]"] {
            assert!(
                citation.contains(phrase),
                "`{name}`'s citation does not name {phrase}: `{citation}`"
            );
        }
    }
}

#[test]
fn declared_ranges_citation_names_formula_section() {
    check_citations(&doc(), &reduction());
}

negative_control!(
    declared_ranges_citation_names_formula_section,
    "`coherence` citing the subsection that gives `running_mean_divergence`'s formula is refused",
    expected = "which does not give its formula",
    {
        let mut l = ledger::reduction::ledger();
        let e = l
            .entries
            .iter_mut()
            .find(|e| e.name == Some("coherence"))
            .expect("coherence");
        e.declaration = Some(ledger::schema::Declaration::Cited(
            "dd_generation_root §3.7 \"Temporal accumulators\": [0, 1]",
        ));
        check_citations(
            &doc(),
            &ledger::gen::validate(&l).unwrap_or_else(|e| panic!("{e}")),
        );
    }
);

/// Checks that `e`'s numeric view is `lin` on `ramp_viridis`, at the fixed declared range with `RANGE_AUTO` off, and
/// that its generated `colour()` calls `ramp_viridis` and never `ramp_coolwarm`.
fn check_viridis(e: &Entry) {
    let name = e.name;
    let view = NumericView::of(e).unwrap_or_else(|| panic!("`{name}` has no numeric view"));
    let wgsl = view.colour("ctx.value");
    assert!(
        !wgsl.contains("ramp_coolwarm"),
        "`{name}` is drawn on ramp_coolwarm:\n{wgsl}"
    );
    assert_eq!(view.ramp(), Ramp::Viridis, "`{name}` is not on viridis");
    assert_eq!(
        view.placement,
        Placement::Lin,
        "`{name}` is not placed `lin`"
    );
    assert!(wgsl.contains("ramp_viridis("), "`{name}`'s WGSL:\n{wgsl}");
    assert_eq!(
        view.u_range_default(),
        [0.0, 1.0],
        "`{name}`'s fixed range is not [0, 1]"
    );
    assert!(
        !view.header().contains("RANGE_AUTO: u32 = 1"),
        "`{name}` defaults to the measured range though its range is declared"
    );
}

#[test]
fn declared_ranges_template_not_coolwarm() {
    let entries = reduction();
    for (name, _) in MEMBERS {
        check_viridis(reduction_member(&entries, name));
    }
}

/// A standalone `lin` f32 fixture field at a scalar slot, declared `range`, cited.
fn fixture(range: Range) -> Entry {
    EntryBuilder::new("fx_one_signed")
        .location(Location::Scalar(0))
        .ty(FieldType::F32)
        .scale(Scale::Lin)
        .range(range)
        .provenance(Provenance::Kernel)
        .consumers(&[Consumer::Debug])
        .cited("a fixture, declared by its test")
        .build()
        .unwrap_or_else(|e| panic!("{e:?}"))
}

negative_control!(
    declared_ranges_template_not_coolwarm,
    "a `lin` fixture declared (−∞, ∞) is drawn on ramp_coolwarm",
    expected = "is drawn on ramp_coolwarm",
    check_viridis(&fixture(Range::UNBOUNDED))
);

/// Checks that `e`'s numeric view is drawn on `ramp_coolwarm`.
fn check_coolwarm(e: &Entry) {
    let view = NumericView::of(e).expect("a numeric view");
    let wgsl = view.colour("ctx.value");
    assert!(
        view.ramp() == Ramp::Coolwarm && wgsl.contains("ramp_coolwarm("),
        "`{}` declared {} is not drawn on ramp_coolwarm:\n{wgsl}",
        e.name,
        e.range
    );
}

/// A fixture `lin` entry declared (−∞, ∞) is placed on `ramp_coolwarm`; so is one declared
/// `[−1, 1]`, while the one-signed boundaries `[0, 1]`, `(0, 1]` and `[−0, 1]` stay on viridis.
#[test]
fn declared_ranges_unbounded_fixture_coolwarm() {
    check_coolwarm(&fixture(Range::UNBOUNDED));
    check_coolwarm(&fixture(Range {
        lo: Bound::Closed(-1.0),
        hi: Bound::Closed(1.0),
    }));
    for lo in [Bound::Closed(0.0), Bound::Open(0.0), Bound::Closed(-0.0)] {
        let e = fixture(Range {
            lo,
            hi: Bound::Closed(1.0),
        });
        assert_eq!(
            NumericView::of(&e).expect("a numeric view").ramp(),
            Ramp::Viridis,
            "`{}` is not on viridis",
            e.range
        );
    }
}

negative_control!(
    declared_ranges_unbounded_fixture_coolwarm,
    "the fixture declared [0, 1] is not drawn on ramp_coolwarm",
    expected = "is not drawn on ramp_coolwarm",
    check_coolwarm(&fixture(Range::int(0, 1)))
);

/// Whether `v` lies in `range`, a non-finite `v` never.
fn within(range: Range, v: f32) -> bool {
    let v = f64::from(v);
    let lo = match range.lo {
        Bound::Closed(b) => v >= b,
        Bound::Open(b) => v > b,
        Bound::Unbounded => true,
    };
    let hi = match range.hi {
        Bound::Closed(b) => v <= b,
        Bound::Open(b) => v < b,
        Bound::Unbounded => true,
    };
    v.is_finite() && lo && hi
}

/// A footprint's divergence (§3.7 "Temporal accumulators"): its `spread_shape`, a non-finite one read as 1 by its
/// exponent bits when `select` is on.
fn divergence(spread: f32, select: bool) -> f32 {
    if select && spread.to_bits() & 0x7f80_0000 == 0x7f80_0000 {
        1.0
    } else {
        spread
    }
}

/// Checks §3.7's formulas against the ledger's declared ranges: over `grid` (one `Vec` of the quad's N² footprint
/// spreads per sim-time step), each `m_j = m_{j−1} + (D_j − m_{j−1})/j` from `m_0 = 0`, `D_j` the f32 mean of the
/// footprints' divergence, lies in `running_mean_divergence`'s range, with `m_1 = D_1`; and `1 − n/N²` lies in
/// `coherence`'s for every `0 ≤ n ≤ N²`.
fn check_formulas(entries: &[Entry], grid: &[Vec<f32>], select: bool) -> Result<(), TestCaseError> {
    let range = reduction_member(entries, "running_mean_divergence").range;
    let mut m = 0.0f32;
    for (j, spreads) in grid.iter().enumerate() {
        let sum = spreads
            .iter()
            .fold(0.0f32, |s, &x| s + divergence(x, select));
        let d = sum / spreads.len() as f32;
        m += (d - m) / (j + 1) as f32;
        if j == 0 {
            prop_assert_eq!(m.to_bits(), d.to_bits(), "m_1 is not D_1");
        }
        prop_assert!(
            within(range, m),
            "running_mean_divergence {} at step {} is outside the declared {}",
            m,
            j + 1,
            range
        );
    }
    let range = reduction_member(entries, "coherence").range;
    let footprints = grid[0].len() as u32;
    for n in 0..=footprints {
        let c = 1.0f32 - n as f32 / footprints as f32;
        prop_assert!(
            within(range, c),
            "coherence {} (n_unresolved {} of {}) is outside the declared {}",
            c,
            n,
            footprints,
            range
        );
    }
    Ok(())
}

/// The grids: a quad of N² footprints (N in 1..=8), 1 to 64 sim-time steps, each spread in [0, 1], its ends, or
/// non-finite.
fn grids() -> impl Strategy<Value = Vec<Vec<f32>>> {
    let spread = prop_oneof![
        6 => 0.0f32..=1.0,
        1 => Just(0.0f32),
        1 => Just(1.0f32),
        1 => Just(f32::NAN),
        1 => Just(f32::INFINITY),
        1 => Just(f32::NEG_INFINITY),
    ];
    (1usize..=8).prop_flat_map(move |n| {
        proptest::collection::vec(proptest::collection::vec(spread.clone(), n * n), 1..=64)
    })
}

#[test]
fn declared_ranges_formula_values_in_declared_range() {
    let entries = reduction();
    prop::run(&grids(), |grid| check_formulas(&entries, &grid, true));
}

negative_control!(
    declared_ranges_formula_values_in_declared_range,
    "without the non-finite select, a NaN or infinite spread leaves the declared range",
    expected = "is outside the declared",
    {
        let entries = reduction();
        prop::run(&grids(), |grid| check_formulas(&entries, &grid, false));
    }
);
