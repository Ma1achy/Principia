//! The `diverging` scale agrees with the range (REQ-GEN-033; R-403; dd_generation_root §3.8): an entry carries
//! `scale: diverging` only when its declared range spans zero, `lo < 0 < hi`, either end possibly unbounded, and
//! generation refuses one that does not, naming the field and its range, beside the metadata gate (REQ-GEN-002):
//! - every `diverging` entry of the payload ledger spans zero, and `K_0` and `V_0` are `lin` over `[0, ∞)` and
//!   `(−∞, 0]` (`diverging_range_payload_*`);
//! - the fixture's `diverging` entry over `[0, ∞)`, and over `(−∞, 0]`, is refused, naming it and its range; over
//!   `(−∞, ∞)` it generates (`diverging_range_refuses_*`, `diverging_range_spanning_generates`);
//! - `Range::spans_zero` at its boundary: an end at 0, open or closed, does not span it (`diverging_range_spans_*`).
//!
//! Each test registers its negative control (R-176).

use crate::support;

use ledger::schema::{Bound, Entry, Ledger, Range, Scale};
use support::{check_generates, check_refused_naming, entry, fixture};
use validation::negative_control;

/// The fixture's `diverging` entry, `fx_f32`, over `range`.
fn diverging_over(range: Range) -> Ledger {
    let mut ledger = fixture();
    let e = entry(&mut ledger, "fx_f32");
    assert_eq!(e.scale, Some(Scale::Diverging), "the fixture's fx_f32");
    *e = e.clone().range(range);
    ledger
}

const NON_NEGATIVE: Range = Range {
    lo: Bound::Closed(0.0),
    hi: Bound::Unbounded,
};

const NON_POSITIVE: Range = Range {
    lo: Bound::Unbounded,
    hi: Bound::Closed(0.0),
};

const UNBOUNDED: Range = Range {
    lo: Bound::Unbounded,
    hi: Bound::Unbounded,
};

#[test]
fn diverging_range_refuses_non_negative() {
    check_refused_naming(
        &diverging_over(NON_NEGATIVE),
        &["`fx_f32`", "`diverging` over [0, ∞)", "R-403"],
    );
}

negative_control!(
    diverging_range_refuses_non_negative,
    "a diverging entry over (−∞, ∞) spans zero and generates",
    expected = "generation was not refused",
    check_refused_naming(&diverging_over(UNBOUNDED), &["`fx_f32`"])
);

#[test]
fn diverging_range_refuses_non_positive() {
    check_refused_naming(
        &diverging_over(NON_POSITIVE),
        &["`fx_f32`", "`diverging` over (−∞, 0]", "R-403"],
    );
}

negative_control!(
    diverging_range_refuses_non_positive,
    "a lin entry over (−∞, 0] is no diverging entry and generates",
    expected = "generation was not refused",
    {
        let mut ledger = diverging_over(NON_POSITIVE);
        let e = entry(&mut ledger, "fx_f32");
        *e = e.clone().scale(Scale::Lin);
        check_refused_naming(&ledger, &["`fx_f32`"]);
    }
);

#[test]
fn diverging_range_spanning_generates() {
    check_generates(&diverging_over(UNBOUNDED));
    check_generates(&diverging_over(Range {
        lo: Bound::Open(-1.0),
        hi: Bound::Closed(2.0),
    }));
}

negative_control!(
    diverging_range_spanning_generates,
    "a diverging entry over [0, ∞) is refused",
    expected = "generation refused",
    check_generates(&diverging_over(NON_NEGATIVE))
);

/// The payload ledger's entries.
fn payload() -> Vec<Entry> {
    ledger::gen::validate(&ledger::payload::ledger()).unwrap_or_else(|e| panic!("{e}"))
}

/// Checks that every `diverging` entry of `entries` spans zero, that they are the four R-403 names, and that `K_0`
/// and `V_0` are `lin` over `[0, ∞)` and `(−∞, 0]`.
fn check_payload(entries: &[Entry]) {
    let diverging: Vec<&str> = entries
        .iter()
        .filter(|e| e.scale == Scale::Diverging)
        .map(|e| {
            assert!(
                e.range.spans_zero(),
                "`{}` is diverging over {}, which does not span zero",
                e.name,
                e.range
            );
            e.name
        })
        .collect();
    assert_eq!(
        diverging,
        ["E_0", "Lz_0", "dE_reg_final", "energy_drift", "Lz_drift"],
        "the diverging entries"
    );
    for (field, range) in [("K_0", NON_NEGATIVE), ("V_0", NON_POSITIVE)] {
        let e = entries
            .iter()
            .find(|e| e.name == field)
            .unwrap_or_else(|| panic!("no `{field}`"));
        assert!(
            e.scale == Scale::Lin && e.range == range,
            "`{field}` is {:?} over {}, not lin over {range}",
            e.scale,
            e.range
        );
    }
}

#[test]
fn diverging_range_payload_spans_zero_and_energies_are_lin() {
    check_payload(&payload());
}

negative_control!(
    diverging_range_payload_spans_zero_and_energies_are_lin,
    "the ledger before R-403, `V_0` diverging over (−∞, ∞)",
    expected = "the diverging entries",
    {
        let mut entries = payload();
        let v = entries.iter_mut().find(|e| e.name == "V_0").expect("V_0");
        v.scale = Scale::Diverging;
        v.range = UNBOUNDED;
        check_payload(&entries);
    }
);

#[cfg(feature = "controls")]
mod k0_diverging {
    use super::*;
    negative_control!(
        diverging_range_payload_spans_zero_and_energies_are_lin,
        "`K_0` retagged diverging over [0, ∞) does not span zero",
        expected = "which does not span zero",
        {
            let mut entries = payload();
            let k = entries.iter_mut().find(|e| e.name == "K_0").expect("K_0");
            k.scale = Scale::Diverging;
            check_payload(&entries);
        }
    );
}

/// Checks `spans` against `Range::spans_zero` at the boundary cases.
fn check_spans(spans: fn(&Range) -> bool) {
    use Bound::{Closed, Open, Unbounded};
    let cases = [
        (Unbounded, Unbounded, true),
        (Closed(-1.0), Closed(1.0), true),
        (Open(-1e-30), Open(1e-30), true),
        (Unbounded, Open(1e-30), true),
        (Open(-1e-30), Unbounded, true),
        (Closed(0.0), Unbounded, false),
        (Open(0.0), Unbounded, false),
        (Unbounded, Closed(0.0), false),
        (Unbounded, Open(0.0), false),
        (Closed(0.0), Closed(0.0), false),
        (Closed(1.0), Closed(2.0), false),
        (Closed(-2.0), Closed(-1.0), false),
    ];
    for (lo, hi, want) in cases {
        let range = Range { lo, hi };
        let got = spans(&range);
        assert_eq!(got, want, "{range}: spans_zero gives {got}, not {want}");
    }
}

#[test]
fn diverging_range_spans_zero_at_its_boundary() {
    check_spans(Range::spans_zero);
}

negative_control!(
    diverging_range_spans_zero_at_its_boundary,
    "a rule taking `lo ≤ 0 ≤ hi` counts [0, ∞) as spanning zero",
    expected = "[0, ∞): spans_zero gives true",
    check_spans(|r| {
        let lo = match r.lo {
            Bound::Closed(v) | Bound::Open(v) => v <= 0.0,
            Bound::Unbounded => true,
        };
        let hi = match r.hi {
            Bound::Closed(v) | Bound::Open(v) => v >= 0.0,
            Bound::Unbounded => true,
        };
        lo && hi
    })
);

/// Checks that each range writes as `want`, the interval notation a refusal names.
fn check_written(cases: &[(Range, &str)]) {
    for (range, want) in cases {
        assert_eq!(range.to_string(), *want, "{range:?} is not written {want}");
    }
}

#[test]
fn diverging_range_spans_zero_names_its_range() {
    check_written(&[
        (NON_NEGATIVE, "[0, ∞)"),
        (NON_POSITIVE, "(−∞, 0]"),
        (UNBOUNDED, "(−∞, ∞)"),
        (
            Range {
                lo: Bound::Open(-1.5),
                hi: Bound::Open(2.0),
            },
            "(-1.5, 2)",
        ),
    ]);
}

negative_control!(
    diverging_range_spans_zero_names_its_range,
    "an open end written as closed",
    expected = "is not written",
    check_written(&[(
        Range {
            lo: Bound::Open(0.0),
            hi: Bound::Unbounded
        },
        "[0, ∞)"
    )])
);

// A payload entry retagged `diverging` over a range that does not span zero is refused.

/// The payload ledger with entry `name` retagged `diverging` over `range`.
fn payload_retagged(name: &str, range: Range) -> Ledger {
    let mut l = ledger::layout();
    let e = l
        .entries
        .iter_mut()
        .find(|e| e.name == Some(name))
        .unwrap_or_else(|| panic!("no ledger entry `{name}`"));
    e.scale = Some(Scale::Diverging);
    e.range = Some(range);
    l
}

/// `s` with the minus sign, infinity and spacing written one way, to read a range's notation.
fn norm(s: &str) -> String {
    s.replace('−', "-")
        .replace("inf", "∞")
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect()
}

/// Generation of `l` fails, and its error names `field` and, where given, the range in interval notation.
fn check_payload_refused(l: &Ledger, field: &str, range: Option<&str>) {
    let err = match ledger::gen::validate(l) {
        Ok(_) => panic!("generation was not refused for `{field}` over {range:?}"),
        Err(e) => e.to_string(),
    };
    let line = err
        .lines()
        .find(|line| line.contains(field) && line.contains("diverging"))
        .unwrap_or_else(|| panic!("the refusal does not name `{field}` and `diverging`: {err}"));
    if let Some(r) = range {
        assert!(
            norm(line).contains(&norm(r)),
            "the refusal of `{field}` does not name its range {r}: {line}"
        );
    }
}

const fn bounds(lo: Bound, hi: Bound) -> Range {
    Range { lo, hi }
}

#[test]
fn diverging_range_one_signed_is_refused() {
    use Bound::{Closed, Open, Unbounded};
    check_payload_refused(
        &payload_retagged("K_0", bounds(Closed(0.0), Unbounded)),
        "K_0",
        Some("[0, ∞)"),
    );
    check_payload_refused(
        &payload_retagged("V_0", bounds(Unbounded, Closed(0.0))),
        "V_0",
        Some("(−∞, 0]"),
    );
    // The boundary: an end at 0, closed or open, does not span zero.
    check_payload_refused(
        &payload_retagged("q_mass", bounds(Closed(-1.0), Closed(0.0))),
        "q_mass",
        None,
    );
    check_payload_refused(
        &payload_retagged("q_mass", bounds(Open(0.0), Unbounded)),
        "q_mass",
        None,
    );
    check_payload_refused(
        &payload_retagged("q_mass", bounds(Unbounded, Open(0.0))),
        "q_mass",
        None,
    );
}

negative_control!(
    diverging_range_one_signed_is_refused,
    "a diverging entry over (−∞, ∞) spans zero and is not refused",
    expected = "generation was not refused",
    check_payload_refused(
        &payload_retagged("K_0", bounds(Bound::Unbounded, Bound::Unbounded)),
        "K_0",
        None
    )
);

fn check_payload_generates(l: &Ledger, what: &str) {
    if let Err(e) = ledger::gen::validate(l) {
        panic!("{what} was refused: {e}");
    }
}

#[test]
fn diverging_range_spanning_generates_on_the_payload() {
    use Bound::{Closed, Open, Unbounded};
    check_payload_generates(
        &payload_retagged("q_mass", bounds(Unbounded, Unbounded)),
        "q_mass diverging over (−∞, ∞)",
    );
    check_payload_generates(
        &payload_retagged("q_mass", bounds(Closed(-1.0), Closed(1.0))),
        "q_mass diverging over [−1, 1]",
    );
    check_payload_generates(
        &payload_retagged("q_mass", bounds(Open(-1.0), Unbounded)),
        "q_mass diverging over (−1, ∞)",
    );
}

negative_control!(
    diverging_range_spanning_generates_on_the_payload,
    "a diverging entry over [0, 1] is refused",
    expected = "was refused",
    check_payload_generates(
        &payload_retagged("q_mass", bounds(Bound::Closed(0.0), Bound::Closed(1.0))),
        "q_mass diverging over [0, 1]"
    )
);
