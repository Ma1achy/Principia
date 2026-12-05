//! The departed bit and its threshold: the ledger's `departed` row is `packed_a` bit 15, width 1, outside the reserved
//! span, and adding it moved the schema version (the ledger without it, bits 10-15 reserved again, hashes differently);
//! `delta_dep` is the register's measured threshold, provisional until M3, strictly inside its recorded gap, whose
//! populations are the ones `fixtures/gates/delta-dep/REPORT.md` records. Each test registers its negative control.

use ledger::constants::{Citation, ConstantBuilder, RelativeBasis, Value, REGISTER};
use ledger::gen;
use ledger::layout;
use ledger::payload;
use ledger::schema::{Ledger, Location, Span};
use ledger::version::{schema_version, Hashed};
use validation::negative_control;

/// The schema version of `ledger` under `register`.
fn version(ledger: &Ledger, register: &[ConstantBuilder]) -> u64 {
    let entries = gen::validate(ledger).expect("the ledger validates");
    let structs = payload::structs();
    let quad = payload::QUAD_REDUCTION.to_vec();
    schema_version(&Hashed {
        quad_reduction: &quad,
        register,
        ..Hashed::payload(&ledger.words, &entries, &structs)
    })
    .expect("the schema version")
}

fn location(ledger: &Ledger, name: &str) -> Option<Location> {
    ledger
        .entries
        .iter()
        .find(|e| e.name == Some(name))
        .and_then(|e| e.location.clone())
}

// ── The departed row ───────────────────────────────────────────────────────────────────────────────

/// `departed` at `packed_a` bit 15, width 1, and no reserved span of `packed_a` covering bit 15.
fn check_departed_row(ledger: &Ledger) {
    assert_eq!(
        location(ledger, "departed"),
        Some(Location::Packed {
            word: "packed_a",
            offset: 15,
            width: 1
        }),
        "the departed row is not packed_a bit 15 (row)"
    );
    let a = ledger
        .words
        .iter()
        .find(|w| w.name == "packed_a")
        .expect("packed_a");
    for s in &a.reserved {
        assert!(
            !(s.offset <= 15 && 15 < s.offset + s.width),
            "bit 15 is still reserved ({}, {}) (row)",
            s.offset,
            s.width
        );
    }
}

#[test]
fn departed_row() {
    check_departed_row(&layout());
}

negative_control!(
    departed_row,
    "the departed bit placed at bit 14 is not the ledger's",
    expected = "(row)",
    check_departed_row(&{
        let mut l = layout();
        for e in l.entries.iter_mut().filter(|e| e.name == Some("departed")) {
            e.location = Some(Location::Packed {
                word: "packed_a",
                offset: 14,
                width: 1,
            });
        }
        l
    })
);

/// `ledger` without the departed row, `packed_a`'s reserved span bits 10–15 again (payload §2 before the departed bit).
fn without_departed(mut l: Ledger) -> Ledger {
    l.entries.retain(|e| e.name != Some("departed"));
    for w in l.words.iter_mut().filter(|w| w.name == "packed_a") {
        w.reserved = vec![Span {
            offset: 10,
            width: 6,
        }];
    }
    l
}

/// The departed row moves the schema version: today's ledger and `strip` of it hash differently.
fn check_departed_version(strip: fn(Ledger) -> Ledger) {
    let today = version(&layout(), REGISTER);
    let before = version(&strip(layout()), REGISTER);
    assert_ne!(
        today, before,
        "the departed row did not change the schema version (version)"
    );
}

#[test]
fn departed_moves_the_version() {
    check_departed_version(without_departed);
}

negative_control!(
    departed_moves_the_version,
    "a strip that removes nothing leaves the version where it is",
    expected = "(version)",
    check_departed_version(|l| l)
);

// ── δ_dep ───────────────────────────────────────────────────────────────────────────────────────────

fn entry(name: &str) -> ConstantBuilder {
    *REGISTER
        .iter()
        .find(|k| k.name == name)
        .unwrap_or_else(|| panic!("`{name}` is not in the register"))
}

/// The report's sentence `<what>: <count> values in [<lo>, <hi>]`, wherever it stands in its paragraph.
fn report_population(report: &str, what: &str) -> (u64, f64, f64) {
    let key = format!("{what}: ");
    let at = report
        .match_indices(&key)
        .map(|(i, _)| i)
        .find(|&i| report[i + key.len()..].starts_with(|c: char| c.is_ascii_digit()))
        .unwrap_or_else(|| panic!("REPORT.md has no `{what}: <count>` sentence"));
    let rest = &report[at + key.len()..];
    let (count, rest) = rest.split_once(" values in [").expect("count");
    let (inside, _) = rest.split_once(']').expect("the closing bracket");
    let (lo, hi) = inside.split_once(", ").expect("lo, hi");
    (
        count.trim().parse().expect("count"),
        lo.trim().parse().expect("lo"),
        hi.trim().parse().expect("hi"),
    )
}

/// `δ_dep` (`k`): a threshold set from a measured gap (pitfalls §3), strictly inside it, provisional until M3 and
/// citing its calibration requirement; the gap's populations are the recorded
/// measurement's (`fixtures/gates/delta-dep/REPORT.md`, rounded as it prints them).
fn check_delta_dep(k: ConstantBuilder) {
    let v = match k.value {
        Some(Value::Threshold(v)) => v,
        other => panic!("delta_dep's value {other:?} is not a threshold"),
    };
    assert_eq!(
        k.provisional,
        Some("M3"),
        "delta_dep is not provisional until M3"
    );
    assert_eq!(
        k.citation,
        Some(Citation::Calibration("REQ-VAL-055")),
        "delta_dep's citation"
    );
    let Some(RelativeBasis::Gap { below, above, .. }) = k.relative_basis else {
        panic!("delta_dep has no measured gap");
    };
    assert!(
        below.hi < v && v < above.lo,
        "δ_dep {v} is not strictly inside the gap ({}, {}) (gap)",
        below.hi,
        above.lo
    );
    let path = crate::repo_root().join("fixtures/gates/delta-dep/REPORT.md");
    let report = std::fs::read_to_string(path).expect("the delta-dep report");
    for (what, p) in [("Below", below), ("Above", above)] {
        let (count, lo, hi) = report_population(&report, what);
        assert_eq!(
            count, p.count,
            "{what}: the register's count against the report's"
        );
        let close = |a: f64, b: f64| (a - b).abs() <= 5e-4 * b.abs();
        assert!(
            close(p.lo, lo) && close(p.hi, hi),
            "{what}: the register's [{}, {}] against the report's [{lo}, {hi}]",
            p.lo,
            p.hi
        );
    }
}

#[test]
fn delta_dep_in_measured_gap() {
    check_delta_dep(entry("delta_dep"));
}

negative_control!(
    delta_dep_in_measured_gap,
    "δ_dep at the gap's upper edge is not strictly inside it",
    expected = "(gap)",
    check_delta_dep({
        let k = entry("delta_dep");
        let Some(RelativeBasis::Gap { above, .. }) = k.relative_basis else {
            panic!("no gap");
        };
        ConstantBuilder {
            value: Some(Value::Threshold(above.lo)),
            ..k
        }
    })
);
