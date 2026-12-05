//! The ranges the payload ledger declares for `q_mass`, `rho_mag`, `lambda_mag`, `rho_angle` and `mean_y`
//! (dd_decoder §3.6; dd_simstate_payload §4; dd_generation_root §3.8: "a field whose range is still a gap is listed as one,
//! with the requirement that fills it"): each is declared from its formula and cites it, none is provisional, a range
//! that does not span zero puts the numeric view on `ramp_viridis` and one that does on `ramp_coolwarm`, and
//! `rho_angle` is the cyclic field on `ramp_twilight` over the period 2π. Each test registers its negative control.

use ledger::gen::numeric::{cyclic_period, End, NumericView, Placement, Ramp};
use ledger::payload;
use ledger::schema::{Bound, Declaration, Entry, Ledger, Range, RangeState, Scale};
use validation::negative_control;

fn validated(l: &Ledger) -> Vec<Entry> {
    ledger::gen::validate(l).unwrap_or_else(|e| panic!("{e}"))
}

fn entry<'a>(es: &'a [Entry], name: &str) -> &'a Entry {
    es.iter()
        .find(|e| e.name == name)
        .unwrap_or_else(|| panic!("no payload field `{name}`"))
}

// ── q_mass declared [0, 1] from its formula ──────────────────────────────────────────────────────────

fn check_q_mass_cites_its_formula(es: &[Entry]) {
    let e = entry(es, "q_mass");
    match e.range_state() {
        RangeState::Declared { range, citation } => {
            assert_eq!(
                range,
                Range {
                    lo: Bound::Closed(0.0),
                    hi: Bound::Closed(1.0),
                },
                "q_mass's declared range is not [0, 1]"
            );
            assert!(
                citation.contains("min(m₀, m₁)/max(m₀, m₁)") && citation.contains("REQ-PAY-088"),
                "q_mass's declaration does not cite its formula and its requirement: {citation}"
            );
        }
        other => panic!("q_mass's range is not declared: {other:?}"),
    }
    assert!(
        matches!(e.declaration, Some(Declaration::Cited(_))),
        "q_mass's mark is not a citation: {:?}",
        e.declaration
    );
    assert!(
        !payload::PROVISIONAL.iter().any(|(n, _)| *n == "q_mass"),
        "q_mass is still listed provisional"
    );
    assert!(!payload::spans_zero(e), "q_mass's range spans zero");
    let v = NumericView::of(e).expect("q_mass has a numeric view");
    assert_eq!(
        v.ramp(),
        Ramp::Viridis,
        "q_mass's view is not on ramp_viridis"
    );
}

#[test]
fn q_mass_declared() {
    check_q_mass_cites_its_formula(&validated(&payload::ledger()));
}

negative_control!(
    q_mass_declared,
    "q_mass back in its M1 state, provisional over (−∞, ∞)",
    expected = "q_mass's range is not declared",
    {
        let mut l = payload::ledger();
        let e = l
            .entries
            .iter_mut()
            .find(|e| e.name == Some("q_mass"))
            .unwrap();
        e.range = Some(Range {
            lo: Bound::Unbounded,
            hi: Bound::Unbounded,
        });
        e.declaration = Some(Declaration::Provisional("REQ-PAY-097"));
        check_q_mass_cites_its_formula(&validated(&l));
    }
);

/// The `BASELINES.md` row of `case` cites `ruling`.
fn check_row(baselines: &str, case: &str, ruling: &str) {
    let row = baselines
        .lines()
        .find(|l| l.starts_with(&format!("| `{case}` |")))
        .unwrap_or_else(|| panic!("BASELINES.md has no row for `{case}`"));
    assert!(
        row.contains(ruling),
        "`{case}`'s row does not cite {ruling}"
    );
}

fn baselines() -> String {
    let p = std::path::Path::new(crate::manifest_dir()).join("../../fixtures/golden/BASELINES.md");
    std::fs::read_to_string(p).unwrap()
}

#[test]
fn q_mass_baseline_row() {
    check_row(&baselines(), "debug-views/generated-q_mass", "R-426");
}

negative_control!(
    q_mass_baseline_row,
    "a row that does not cite R-426",
    expected = "does not cite R-426",
    check_row(&baselines(), "debug-views/generated-r", "R-426")
);

// ── rho_angle's range, once its formula is defined ───────────────────────────────────────────────────

fn check_rho_angle_within_pi(es: &[Entry]) {
    let e = entry(es, "rho_angle");
    let gap = payload::GAPS.iter().find(|g| g.0 == "rho_angle");
    match e.range_state() {
        RangeState::Declared { range, .. } => {
            let pi = std::f64::consts::PI;
            let lo_ok = matches!(range.lo, Bound::Closed(v) | Bound::Open(v) if v >= -pi);
            let hi_ok = matches!(range.hi, Bound::Closed(v) | Bound::Open(v) if v <= pi);
            assert!(
                lo_ok && hi_ok,
                "rho_angle's declared range {range} is not within dd_decoder §3.6's (−π, π]"
            );
            assert!(gap.is_none(), "rho_angle is declared but still listed a gap");
        }
        other => panic!(
            "rho_angle's range is {other:?}, listed as filled by {:?}, though its requirement now defines it on (−π, π] \
             (dd_decoder §3.6)",
            gap.and_then(|g| g.1)
        ),
    }
}

#[test]
fn rho_angle_declared() {
    check_rho_angle_within_pi(&validated(&payload::ledger()));
}

negative_control!(
    rho_angle_declared,
    "rho_angle declared over (−∞, ∞)",
    expected = "is not within dd_decoder §3.6's (−π, π]",
    {
        let mut l = payload::ledger();
        let e = l
            .entries
            .iter_mut()
            .find(|e| e.name == Some("rho_angle"))
            .unwrap();
        e.range = Some(Range {
            lo: Bound::Closed(-10.0),
            hi: Bound::Closed(10.0),
        });
        e.declaration = Some(Declaration::Cited("qa"));
        check_rho_angle_within_pi(&validated(&l));
    }
);

/// `name`'s declared range and citation, or a panic naming its state.
fn declared(es: &[Entry], name: &str) -> (Range, &'static str) {
    match entry(es, name).range_state() {
        RangeState::Declared { range, citation } => (range, citation),
        other => panic!("`{name}`'s range is not declared: {other:?}"),
    }
}

fn check_cites(name: &str, citation: &str) {
    for p in ["§3.6", "REQ-PAY-088"] {
        assert!(
            citation.contains(p),
            "`{name}`'s declaration does not cite {p}: {citation}"
        );
    }
}

/// The payload ledger with `name`'s range rewritten to `range`, its citation kept.
#[cfg(feature = "controls")]
fn with_range(name: &str, range: Range) -> Ledger {
    let mut l = payload::ledger();
    let e = l
        .entries
        .iter_mut()
        .find(|e| e.name == Some(name))
        .unwrap_or_else(|| panic!("no ledger entry `{name}`"));
    e.range = Some(range);
    l
}

// ── rho_mag and lambda_mag: [0, 1] ───────────────────────────────────────────────────────────────────────────────

const UNIT: Range = Range {
    lo: Bound::Closed(0.0),
    hi: Bound::Closed(1.0),
};

fn check_magnitudes(es: &[Entry]) {
    for name in ["rho_mag", "lambda_mag"] {
        let (range, citation) = declared(es, name);
        assert_eq!(
            range, UNIT,
            "`{name}`'s declared range is not dd_decoder §3.6's [0, 1]"
        );
        check_cites(name, citation);
        let e = entry(es, name);
        assert!(
            matches!(e.declaration, Some(Declaration::Cited(_))) || e.declaration.is_none(),
            "`{name}` carries a provisional mark: {:?}",
            e.declaration
        );
        assert!(!payload::spans_zero(e), "`{name}`'s range spans zero");
        let v = NumericView::of(e).unwrap_or_else(|| panic!("`{name}` has no numeric view"));
        assert_eq!(v.ramp(), Ramp::Viridis, "`{name}` is not on ramp_viridis");
        assert_eq!(
            (v.lo, v.hi),
            (End::Fixed(0.0), End::Fixed(1.0)),
            "`{name}`'s view is not on the fixed [0, 1]"
        );
    }
}

#[test]
fn magnitudes_declared() {
    check_magnitudes(&validated(&payload::ledger()));
}

negative_control!(
    magnitudes_declared,
    "lambda_mag back on [0, ∞), its lower bound only",
    expected = "`lambda_mag`'s declared range is not dd_decoder §3.6's [0, 1]",
    check_magnitudes(&validated(&with_range(
        "lambda_mag",
        Range {
            lo: Bound::Closed(0.0),
            hi: Bound::Unbounded
        }
    )))
);

// ── rho_angle: (−π, π], cyclic ───────────────────────────────────────────────────────────────────────────────────

fn check_rho_angle_exact(es: &[Entry]) {
    let pi = std::f64::consts::PI;
    let (range, citation) = declared(es, "rho_angle");
    assert_eq!(
        range,
        Range {
            lo: Bound::Open(-pi),
            hi: Bound::Closed(pi),
        },
        "rho_angle's declared range is not dd_decoder §3.6's (−π, π]"
    );
    check_cites("rho_angle", citation);
    assert!(
        !payload::GAPS.iter().any(|g| g.0 == "rho_angle"),
        "rho_angle is declared but still listed a gap"
    );
    let e = entry(es, "rho_angle");
    assert_eq!(e.scale, Scale::Cyclic, "rho_angle is no longer cyclic");
    let v = NumericView::of(e).expect("rho_angle has a numeric view");
    assert_eq!(
        v.ramp(),
        Ramp::Twilight,
        "rho_angle is not on ramp_twilight"
    );
    assert_eq!(
        v.placement,
        Placement::Cyclic {
            period: cyclic_period()
        },
        "rho_angle's view is not cyclic"
    );
    assert_eq!(
        cyclic_period(),
        std::f64::consts::TAU,
        "the period is not 2π"
    );
}

#[test]
fn rho_angle_declared_exactly() {
    check_rho_angle_exact(&validated(&payload::ledger()));
}

negative_control!(
    rho_angle_declared_exactly,
    "rho_angle declared [−π, π], which includes −π",
    expected = "rho_angle's declared range is not dd_decoder §3.6's (−π, π]",
    check_rho_angle_exact(&validated(&with_range(
        "rho_angle",
        Range {
            lo: Bound::Closed(-std::f64::consts::PI),
            hi: Bound::Closed(std::f64::consts::PI)
        }
    )))
);

fn mean_y(es: &[Entry]) -> &Entry {
    es.iter()
        .find(|e| e.name == "mean_y")
        .expect("no payload field `mean_y`")
}

/// The payload ledger with `mean_y`'s range and mark replaced.
fn with_mean_y(range: Range, mark: Option<Declaration>) -> Ledger {
    let mut l = payload::ledger();
    let e = l
        .entries
        .iter_mut()
        .find(|e| e.name == Some("mean_y"))
        .expect("no ledger entry `mean_y`");
    e.range = Some(range);
    e.declaration = mark;
    l
}

/// Checks `mean_y`'s declaration and that no field is provisional.
fn check_mean_y_declared(es: &[Entry]) {
    match mean_y(es).range_state() {
        RangeState::Declared { range, citation } => {
            assert_eq!(
                (range.lo, range.hi),
                (Bound::Closed(0.0), Bound::Closed(4.0)),
                "`mean_y`'s declared range is not [0, 4]"
            );
            assert!(
                citation.contains("REQ-PAY-073") && citation.contains("§4"),
                "`mean_y`'s citation does not name y's definition (payload §4): {citation}"
            );
        }
        other => panic!("`mean_y`'s range is not declared: {other:?}"),
    }
    for e in es {
        assert!(
            !matches!(e.range_state(), RangeState::Provisional { .. }),
            "`{}` is still provisional",
            e.name
        );
    }
    assert!(
        payload::PROVISIONAL.is_empty(),
        "the provisional table is not empty"
    );
}

#[test]
fn mean_y_declared() {
    check_mean_y_declared(&validated(&payload::ledger()));
}

negative_control!(
    mean_y_declared,
    "`mean_y` as it was before it was declared, provisional over (−∞, ∞), is not declared",
    expected = "`mean_y`'s range is not declared",
    check_mean_y_declared(&validated(&with_mean_y(
        Range {
            lo: Bound::Unbounded,
            hi: Bound::Unbounded,
        },
        Some(Declaration::Provisional("REQ-PAY-098"))
    )))
);

fn check_ramp(es: &[Entry], want: Ramp) {
    let v = NumericView::of(mean_y(es)).expect("`mean_y` has no numeric view");
    assert_eq!(v.ramp(), want, "`mean_y`'s view ramp");
}

#[test]
fn mean_y_view_ramp() {
    check_ramp(&validated(&payload::ledger()), Ramp::Viridis);
    // The rule is the declared range's: the same field over a cited range that spans zero is on cool-warm.
    check_ramp(
        &validated(&with_mean_y(
            Range {
                lo: Bound::Closed(-4.0),
                hi: Bound::Closed(4.0),
            },
            Some(Declaration::Cited(
                "qa: a zero-spanning range, dd_simstate_payload §4",
            )),
        )),
        Ramp::Coolwarm,
    );
}

negative_control!(
    mean_y_view_ramp,
    "the payload's `mean_y` is not on ramp_coolwarm",
    expected = "`mean_y`'s view ramp",
    check_ramp(&validated(&payload::ledger()), Ramp::Coolwarm)
);
