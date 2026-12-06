//! The literature-IC import (TASK-M2-20; REQ-VAL-019, REQ-VAL-120, REQ-VAL-174; R-592): Agekyan & Anosova's region-D
//! near-rest starts, Table 1 (`fixtures/anosova/`), and the Burrau rest start, each imported and multiplied back by the
//! recorded rescale (dd_validation_orbits §1.6 and §2).
//!
//! dd_validation_orbits §1.6's list, one test each: (i) the computed `M = η·10⁻⁴` on every row, and the printed column
//! 11 on every row but the exception list, the list itself asserted; (ii) `E` by eq. 4 against the start's own
//! energy; (iii) the exact-rest control; (iv) the invariants through the chart, multiplied back, and the scale-free
//! `L_z²·|E|/(G²·M⁵)`; (v) a point outside region D refused. Column 8 is recorded beside eq. 4 in
//! `fixtures/anosova/col8_comparison.csv`, never judged (RQ-570); the test checks only that the record is the
//! comparison. The Burrau constants (REQ-VAL-174) read back to their printed four decimals. The `literature-import`
//! gate runs its three inputs to their expected outcomes.
//!
//! **The tolerance** is the register's `literature_import_tol` (REQ-VAL-120, proposed by this task, provisional until
//! the M2 gate), `k` in `k·ε` relative at f64.

#[path = "support/scratch.rs"]
mod scratch;

use std::path::Path;

use validation::import::{
    angular_eq3, check_exceptions, column8_csv, energy_eq4, fails, fields, import, in_region_d,
    invariants, printed_m, printed_report, region_d_report, relative, round_decimal, table1,
    unit_state, Back, Exception, LiteratureImportGate, Printed, RegionD, Rescale, Row, Source,
    Start, Tagged, TABLE1_HEADER,
};
use validation::negative_control;

const TOL: f64 = 256.0;

fn root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

fn read(p: &str) -> String {
    std::fs::read_to_string(root().join(p)).unwrap_or_else(|e| panic!("cannot read {p}: {e}"))
}

fn region() -> RegionD {
    RegionD::parse(&read("fixtures/anosova/region_d.json")).expect("region_d.json parses")
}

fn rows() -> Vec<Row> {
    table1(&read("fixtures/anosova/table1.csv")).expect("table1.csv parses")
}

/// The tests' `k` is the register's `literature_import_tol`.
fn check_tolerance(k: f64) {
    assert_eq!(
        ledger::constants::LITERATURE_IMPORT_TOL.number(),
        k,
        "the register's literature_import_tol"
    );
}

#[test]
fn literature_import_tolerance_is_the_register_value() {
    check_tolerance(TOL);
}

negative_control!(
    literature_import_tolerance_is_the_register_value,
    "a tolerance one below the register's is not the register's",
    expected = "the register's literature_import_tol",
    check_tolerance(TOL - 1.0)
);

// ── The fixture ───────────────────────────────────────────────────────────────────────────────────────────────────

/// Every row of Table 1 is kept, `N = 1 … 100` in order, each on its page (1010 for 1–52, 1011 for 53–96, 1012 for
/// 97–100); the `η` used is paper I's except `N = 88`, paper II's; paper II's `η` is recorded on exactly the six rows
/// where the papers differ; 62 rows print `E` and `M`, 38 print "—" for both.
fn check_table(rows: &[Row]) {
    assert_eq!(rows.len(), 100, "Table 1 has {} rows, not 100", rows.len());
    for (i, r) in rows.iter().enumerate() {
        let n = u32::try_from(i + 1).expect("small");
        assert_eq!(r.n, n, "row {i} is N = {}, not {n}", r.n);
        let page = match n {
            1..=52 => 1010,
            53..=96 => 1011,
            _ => 1012,
        };
        assert_eq!(r.page, page, "N = {n} is on page {}, not {page}", r.page);
        let (want_eta, want_source) = if n == 88 {
            (
                r.eta_ii.clone().expect("N = 88 carries paper II's η"),
                Source::II,
            )
        } else {
            (r.eta_i.clone(), Source::I)
        };
        assert_eq!(
            (&r.eta, r.source),
            (&want_eta, want_source),
            "N = {n}'s η used"
        );
        assert_eq!(
            r.e_col8.is_some(),
            r.m_col11.is_some(),
            "N = {n} prints one of E and M without the other"
        );
    }
    let differ: Vec<u32> = rows
        .iter()
        .filter(|r| r.eta_ii.is_some())
        .map(|r| r.n)
        .collect();
    assert_eq!(
        differ,
        [26, 61, 69, 77, 88, 93],
        "the rows where the papers' η differ"
    );
    let printed = rows.iter().filter(|r| r.m_col11.is_some()).count();
    assert_eq!(printed, 62, "the rows printing M");
}

#[test]
fn literature_import_table1_keeps_every_row() {
    check_table(&rows());
    assert_eq!(
        read("fixtures/anosova/table1.csv").lines().next(),
        Some(TABLE1_HEADER)
    );
}

negative_control!(
    literature_import_table1_keeps_every_row,
    "a table with its ΔE/E > 0.05 row 11 dropped does not keep every row",
    expected = "rows, not 100",
    check_table(&rows().into_iter().filter(|r| r.n != 11).collect::<Vec<_>>())
);

mod row88_paper_i {
    use super::*;
    negative_control!(
        literature_import_table1_keeps_every_row,
        "N = 88 with paper I's η, outside region D, is not the η R-592 uses",
        expected = "N = 88's η used",
        {
            let mut t = rows();
            t[87].eta = t[87].eta_i.clone();
            check_table(&t);
        }
    );
}

// ── (i) Angular momentum ──────────────────────────────────────────────────────────────────────────────────────────

/// On every row, `M = Σ m(xẏ − yẋ)` from eq. 3 is `η·10⁻⁴`.
fn check_m(d: &RegionD, rows: &[Row]) {
    for r in rows {
        let m = angular_eq3(d, r.xi(), r.eta());
        assert_eq!(
            m,
            r.eta() * 1e-4,
            "N = {}: M = {m:e} from eq. 3 is not η·10⁻⁴",
            r.n
        );
    }
}

#[test]
fn literature_import_angular_momentum_every_row() {
    check_m(&region(), &rows());
}

negative_control!(
    literature_import_angular_momentum_every_row,
    "with body 2 given a vertical velocity, M is no longer η·10⁻⁴",
    expected = "is not η·10⁻⁴",
    {
        let mut d = region();
        d.v[1][1] = 1e-5;
        check_m(&d, &rows());
    }
);

/// The printed column 11 matches `η·10⁻⁴` to its four decimals on every row printing it but the listed ones, which
/// are exactly the mismatches, with their printed and computed values.
fn check_printed(rows: &[Row], listed: &[Exception]) {
    if let Err(e) = check_exceptions(&printed_m(rows), listed) {
        panic!("Table 1's printed M against η·10⁻⁴: {e}");
    }
}

#[test]
fn literature_import_printed_m_but_the_exception_list() {
    let d = region();
    let listed: Vec<u32> = d.m_exceptions.iter().map(|e| e.n).collect();
    assert_eq!(
        listed,
        [16, 23, 26, 32, 34],
        "the exception list R-592 gives"
    );
    check_printed(&rows(), &d.m_exceptions);
}

negative_control!(
    literature_import_printed_m_but_the_exception_list,
    "N = 16 taken off the list is a new mismatch",
    expected = "mismatches and is not listed",
    check_printed(&rows(), &region().m_exceptions[1..])
);

mod listed_row_matches {
    use super::*;
    negative_control!(
        literature_import_printed_m_but_the_exception_list,
        "N = 1, which matches, put on the list is a listed row that matches",
        expected = "is listed but its printed M matches",
        {
            let mut listed = region().m_exceptions;
            listed.push(Exception {
                n: 1,
                printed: "0.5170".to_owned(),
                computed: "0.5170".to_owned(),
            });
            check_printed(&rows(), &listed);
        }
    );
}

mod paper_ii_on_93 {
    use super::*;
    negative_control!(
        literature_import_printed_m_but_the_exception_list,
        "paper II's misprinted η on N = 93 (RQ-573) makes a sixth mismatch",
        expected = "N = 93 mismatches and is not listed",
        {
            let mut t = rows();
            t[92].eta = t[92].eta_ii.clone().expect("N = 93 carries paper II's η");
            check_printed(&t, &region().m_exceptions);
        }
    );
}

mod listed_value_wrong {
    use super::*;
    negative_control!(
        literature_import_printed_m_but_the_exception_list,
        "an exception listed with a wrong computed value is not the row's",
        expected = "is listed as",
        {
            let mut listed = region().m_exceptions;
            listed[0].computed = "0.3499".to_owned();
            check_printed(&rows(), &listed);
        }
    );
}

/// `round_decimal` rounds half up at the given place and refuses what is not `0.` and digits.
fn check_rounding(cases: &[(&str, usize, Option<&str>)]) {
    for (s, places, want) in cases {
        assert_eq!(
            round_decimal(s, *places).as_deref(),
            *want,
            "round_decimal({s}, {places})"
        );
    }
}

#[test]
fn literature_import_printed_m_rounds_half_up() {
    check_rounding(&[
        ("0.516951804", 4, Some("0.5170")),
        ("0.349994402", 4, Some("0.3500")),
        ("0.033925931", 4, Some("0.0339")),
        ("0.12345", 4, Some("0.1235")),
        ("0.12344999", 4, Some("0.1234")),
        ("0.99996", 4, Some("1.0000")),
        ("0.1234", 4, None),
        ("1.5", 4, None),
        ("0.12a45", 4, None),
        ("0.7311230217", 4, Some("0.7311")),
    ]);
}

negative_control!(
    literature_import_printed_m_rounds_half_up,
    "0.12345 rounded half up is 0.1235, not 0.1234",
    expected = "round_decimal(0.12345, 4)",
    check_rounding(&[("0.12345", 4, Some("0.1234"))])
);

// ── (ii) Energy by eq. 4 ──────────────────────────────────────────────────────────────────────────────────────────

/// Eq. 4 on every row is the start's own energy, `K + U` from its masses, positions and velocities, within the
/// tolerance.
fn check_eq4(d: &RegionD, rows: &[Row]) {
    for r in rows {
        let s = d.start("eq. 4", r.xi(), r.eta()).expect("in region D");
        let own = invariants(s.g, s.m, s.r, s.v).e;
        let eq4 = energy_eq4(d, r.xi(), r.eta());
        let eps = ((eq4 - own) / own).abs() / f64::EPSILON;
        assert!(
            eps <= TOL,
            "N = {}: eq. 4 gives {eq4:e}, the start's energy is {own:e} ({eps:.1} ε)",
            r.n
        );
    }
}

#[test]
fn literature_import_energy_by_eq4() {
    check_eq4(&region(), &rows());
}

negative_control!(
    literature_import_energy_by_eq4,
    "eq. 4 without K₀ is not the near-rest start's energy",
    expected = "the start's energy is",
    {
        let d = region();
        let mut no_k0 = d.clone();
        no_k0.k0 = 0.0;
        for r in rows() {
            let s = d.start("eq. 4", r.xi(), r.eta()).expect("in region D");
            let own = invariants(s.g, s.m, s.r, s.v).e;
            let eq4 = energy_eq4(&no_k0, r.xi(), r.eta());
            let eps = ((eq4 - own) / own).abs() / f64::EPSILON;
            assert!(
                eps <= TOL,
                "N = {}: eq. 4 gives {eq4:e}, the start's energy is {own:e}",
                r.n
            );
        }
    }
);

// ── (iii) The exact-rest control ──────────────────────────────────────────────────────────────────────────────────

/// The exact-rest fixture: `G` and the velocities.
#[derive(serde::Deserialize)]
struct Rest {
    citation: String,
    g: f64,
    v: [[f64; 2]; 3],
    configurations: String,
}

/// At exact rest, on every row's configuration, `L_z` is `+0` bitwise and `E == U`, on the start and on its canonical
/// decode `D(z)`.
fn check_rest(v: [[f64; 2]; 3], g: f64) {
    let d = region();
    for r in rows() {
        let mut s = d.start("rest", r.xi(), r.eta()).expect("in region D");
        (s.v, s.g) = (v, g);
        let own = invariants(s.g, s.m, s.r, s.v);
        let u = validation::import::potential(s.g, s.m, s.r);
        let i = import(&s).expect("imports");
        for (what, inv, pot) in [
            ("the start", own, u),
            (
                "D(z)",
                i.canonical,
                validation::import::potential(1.0, i.ingested.decoded.m, i.ingested.decoded.r),
            ),
        ] {
            assert_eq!(
                inv.lz.to_bits(),
                0.0f64.to_bits(),
                "N = {}: {what}'s L_z = {:e} is not +0",
                r.n,
                inv.lz
            );
            assert_eq!(inv.e, pot, "N = {}: {what}'s E is not U", r.n);
        }
    }
}

#[test]
fn literature_import_exact_rest_control() {
    let rest: Rest =
        serde_json::from_str(&read("fixtures/anosova/exact_rest.json")).expect("exact_rest.json");
    assert_eq!(rest.v, [[0.0; 2]; 3], "the exact-rest fixture's velocities");
    assert!(
        rest.citation.contains("arXiv:1805.07980"),
        "the exact-rest fixture cites Li & Liao"
    );
    assert!(
        rest.configurations.contains("table1.csv"),
        "the exact-rest fixture takes Table 1's configurations"
    );
    check_rest(rest.v, rest.g);
}

negative_control!(
    literature_import_exact_rest_control,
    "eq. 3's near-rest velocities are not exact rest: L_z is η·10⁻⁴",
    expected = "is not +0",
    check_rest(region().v, region().g)
);

// ── (iv) Through the chart ────────────────────────────────────────────────────────────────────────────────────────

/// Every row, imported at its `η` used, multiplied back as `back`, gives eq. 4's `E`, `η·10⁻⁴` and the scale-free
/// invariant within the tolerance.
fn check_through(back: Back) {
    let d = region();
    for r in rows() {
        let t = region_d_report(&d, &format!("N = {}", r.n), r.xi(), r.eta(), back)
            .expect("in region D");
        for c in &t.compared {
            assert!(
                c.eps <= TOL,
                "N = {}: {} through the chart is {:e}, the paper's {:e} ({:.1} ε)",
                r.n,
                c.what,
                c.imported,
                c.paper,
                c.eps
            );
        }
        assert_eq!(
            t.compared.len(),
            3,
            "N = {}: E, L_z and the scale-free invariant",
            r.n
        );
    }
}

#[test]
fn literature_import_region_d_through_the_chart() {
    check_through(Back::Recorded);
}

negative_control!(
    literature_import_region_d_through_the_chart,
    "multiplying back by the length factor alone, without M and G, does not give the paper's E",
    expected = "E through the chart is",
    check_through(Back::LengthOnly)
);

// ── (v) Outside region D ──────────────────────────────────────────────────────────────────────────────────────────

/// Each point is refused as outside region D.
fn check_outside(points: &[(f64, f64)]) {
    let d = region();
    for &(xi, eta) in points {
        let e = d
            .start("outside", xi, eta)
            .expect_err("a point outside region D must be refused");
        assert!(
            e.contains("outside region D"),
            "the refusal names region D: {e}"
        );
        assert!(!in_region_d(xi, eta), "({xi}, {eta}) is in region D");
    }
}

#[test]
fn literature_import_outside_region_d_refused() {
    let r88 = &rows()[87];
    let paper_i: f64 = r88.eta_i.parse().expect("a number");
    check_outside(&[
        (r88.xi(), paper_i),
        (0.6, 0.6),
        (-1e-9, 0.5),
        (0.25, -1e-9),
        (0.5 + 1e-9, 0.0),
    ]);
    // The edges themselves are in region D (eq. 8's ≤, and ξ, η ≥ 0).
    for (xi, eta) in [(0.0, 0.0), (0.5, 0.0), (0.0, 0.75f64.sqrt()), (0.0, 0.5)] {
        assert!(in_region_d(xi, eta), "({xi}, {eta}) is on region D's edge");
    }
}

negative_control!(
    literature_import_outside_region_d_refused,
    "a point inside region D, N = 1's, is not refused",
    expected = "a point outside region D must be refused",
    check_outside(&[(0.152107965, 0.516951804)])
);

// ── Column 8, recorded ────────────────────────────────────────────────────────────────────────────────────────────

/// `col8_comparison.csv` is the comparison of column 8 with eq. 4 on every row, as the code computes it: a record,
/// not a judgement of column 8 (RQ-570).
fn check_column8(record: &str) {
    let want = column8_csv(&region(), &rows());
    assert_eq!(
        record, want,
        "col8_comparison.csv is not the comparison; regenerated:\n{want}"
    );
}

#[test]
fn literature_import_column8_recorded() {
    let record = read("fixtures/anosova/col8_comparison.csv");
    assert_eq!(record.lines().count(), 101, "a header and a line per row");
    check_column8(&record);
}

negative_control!(
    literature_import_column8_recorded,
    "a record with one row's eq. 4 changed is not the comparison",
    expected = "is not the comparison",
    check_column8(&read("fixtures/anosova/col8_comparison.csv").replacen(
        "1,-2.4640",
        "1,-2.4641",
        1
    ))
);

// ── The Burrau constants (REQ-VAL-174) ────────────────────────────────────────────────────────────────────────────

fn burrau(mass: &str, hyper: &str, energy: &str) -> Printed {
    Printed {
        start: Start {
            name: "Burrau rest start".to_owned(),
            citation: "dd_validation_orbits §2".to_owned(),
            g: 1.0,
            m: [3.0, 4.0, 5.0],
            r: [[1.0, 3.0], [-2.0, -1.0], [1.0, -1.0]],
            v: [[0.0; 2]; 3],
        },
        mass: mass.to_owned(),
        hyper: hyper.to_owned(),
        energy: energy.to_owned(),
    }
}

/// The imported Burrau rest start, multiplied back, reads `M = 12`, `R = 2.2361` and `E = −12.8167` to their printed
/// precision, and its `E`, `L_z` and `R` match the start's own within the tolerance.
fn check_burrau(p: &Printed) {
    let t = printed_report(p, Back::Recorded).expect("imports");
    assert!(
        t.misprinted.is_empty(),
        "the Burrau constants do not read back: {:?}",
        t.misprinted
    );
    for c in &t.compared {
        assert!(
            c.eps <= TOL,
            "{} reads {:e}, the start's {:e}",
            c.what,
            c.imported,
            c.paper
        );
    }
    assert_eq!(
        t.imported.back.e,
        t.imported.rescale.energy(t.imported.canonical.e)
    );
}

#[test]
fn literature_import_burrau_constants() {
    check_burrau(&burrau("12", "2.2361", "-12.8167"));
}

negative_control!(
    literature_import_burrau_constants,
    "E = −12.8168 is not what the Burrau start reads back",
    expected = "do not read back",
    check_burrau(&burrau("12", "2.2361", "-12.8168"))
);

// ── The gate ──────────────────────────────────────────────────────────────────────────────────────────────────────

/// `literature-import`'s three inputs give their expected outcomes: `literature.json` passes, `length_only.json`
/// fails and `outside_d.json` is refused.
fn check_gate(dir: &str, expect: &[(&str, &str)]) {
    use validation::gate::{config, Gate as _};
    let cfg = config(root(), "literature-import").expect("gate.json");
    for (input, want) in expect {
        let text = read(&format!("{dir}/{input}"));
        let mut v: serde_json::Value = serde_json::from_str(&text).expect("json");
        v.as_object_mut().expect("an object").remove("expected");
        let got = match validation::import::LiteratureImportGate.run(&cfg, input, &v) {
            Err(_) => "refused",
            Ok(r) if r.verdict == validation::gate::Verdict::Pass => "pass",
            Ok(_) => "fail",
        };
        assert_eq!(got, *want, "the gate's outcome on {input}");
    }
}

#[test]
fn literature_import_gate_inputs() {
    check_gate(
        "fixtures/gates/literature-import",
        &[
            ("literature.json", "pass"),
            ("length_only.json", "fail"),
            ("outside_d.json", "refused"),
        ],
    );
}

negative_control!(
    literature_import_gate_inputs,
    "the length-only input does not pass",
    expected = "the gate's outcome on length_only.json",
    check_gate(
        "fixtures/gates/literature-import",
        &[("length_only.json", "pass")]
    )
);

/// Each input's negative results: the length-only input says it is multiplied back by the length factor alone and
/// must fail (PIT-3); the recorded one says nothing of it.
fn check_negative_note(dir: &str, input: &str, noted: bool) {
    use validation::gate::{config, Gate as _};
    let cfg = config(root(), "literature-import").expect("gate.json");
    let mut v: serde_json::Value =
        serde_json::from_str(&read(&format!("{dir}/{input}"))).expect("json");
    v.as_object_mut().expect("an object").remove("expected");
    let r = LiteratureImportGate.run(&cfg, input, &v).expect("measured");
    assert_eq!(r.gate, "literature-import", "the report's gate");
    let has = r.negative_results.iter().any(|n| n.contains("PIT-3"));
    assert_eq!(
        has, noted,
        "{input}'s negative results {:?} on the length-only rescale",
        r.negative_results
    );
}

#[test]
fn literature_import_gate_notes_the_length_only_input() {
    use validation::gate::Gate as _;
    assert_eq!(LiteratureImportGate.name(), "literature-import");
    let dir = "fixtures/gates/literature-import";
    check_negative_note(dir, "length_only.json", true);
    check_negative_note(dir, "literature.json", false);
}

negative_control!(
    literature_import_gate_notes_the_length_only_input,
    "the recorded input does not carry the length-only note",
    expected = "on the length-only rescale",
    check_negative_note("fixtures/gates/literature-import", "literature.json", true)
);

// ── The pieces, on hand-checked values ───────────────────────────────────────────────────────────────────────────

/// `invariants` on a state worked by hand: masses `(1, 2, 3)`, `G = 2`, positions `(1, 0)`, `(0, 2)`, `(−2, −1)`,
/// velocities `(1, 2)`, `(−1, ½)`, `(½, −1)`, the centre of mass at `(−⅚, ⅙)`. `T = 5.625`, `L_z = 13.5`; `U` and `R`
/// to 30 digits (mpmath): `U = −7.01442215545223408843672546239`, `R = 1.81046341520003595398191556246`. Body 3's
/// `x = −2` keeps `m₃·x₃` apart from `m₃/x₃` in the centre of mass.
fn check_by_hand(g: f64) {
    let got = invariants(
        g,
        [1.0, 2.0, 3.0],
        [[1.0, 0.0], [0.0, 2.0], [-2.0, -1.0]],
        [[1.0, 2.0], [-1.0, 0.5], [0.5, -1.0]],
    );
    for (what, got, want) in [
        ("E", got.e, 5.625 - 7.014_422_155_452_234),
        ("L_z", got.lz, 13.5),
        ("R", got.hyper, 1.810_463_415_200_036),
    ] {
        assert!(
            relative(got, want) <= 4.0 * f64::EPSILON,
            "{what} of the hand-worked state is {got:e}, by hand {want:e}"
        );
    }
}

#[test]
fn literature_import_invariants_by_hand() {
    check_by_hand(2.0);
}

negative_control!(
    literature_import_invariants_by_hand,
    "G = 1 is not the hand-worked state's energy",
    expected = "E of the hand-worked state",
    check_by_hand(1.0)
);

/// `unit_state` refuses a start with a mass or `G` that is zero, negative or not finite, or a coordinate that is not
/// finite; and scales a good one to `Σmᵢ = 1`, `G = 1`, `pᵢ = (mᵢ/M)·vᵢ/√(G·M)`.
fn check_refusals(bad: &[(&str, Start)]) {
    for (why, s) in bad {
        let e = unit_state(s).expect_err(why);
        assert!(e.contains("must be positive"), "{why}: {e}");
    }
}

fn good() -> Start {
    Start {
        name: "good".to_owned(),
        citation: "by hand".to_owned(),
        g: 4.0,
        m: [1.0, 1.0, 2.0],
        r: [[1.0, 0.0], [0.0, 1.0], [-1.0, 0.0]],
        v: [[4.0, 0.0], [0.0, -8.0], [1.0, 1.0]],
    }
}

fn bad_starts() -> Vec<(&'static str, Start)> {
    let with = |f: &dyn Fn(&mut Start)| {
        let mut s = good();
        f(&mut s);
        s
    };
    vec![
        ("a zero mass is refused", with(&|s| s.m[1] = 0.0)),
        ("a negative mass is refused", with(&|s| s.m[2] = -1.0)),
        (
            "an infinite mass is refused",
            with(&|s| s.m[0] = f64::INFINITY),
        ),
        ("G = 0 is refused", with(&|s| s.g = 0.0)),
        ("an infinite G is refused", with(&|s| s.g = f64::INFINITY)),
        ("a NaN position is refused", with(&|s| s.r[2][1] = f64::NAN)),
        (
            "an infinite velocity is refused",
            with(&|s| s.v[0][0] = f64::INFINITY),
        ),
    ]
}

#[test]
fn literature_import_unit_state_refuses_and_scales() {
    check_refusals(&bad_starts());
    let x = unit_state(&good()).expect("a good start");
    assert_eq!(x.m, [0.25, 0.25, 0.5], "the masses over M = 4");
    assert_eq!(x.r, good().r, "the positions unchanged");
    // √(G·M) = 4: p₁ = ¼·(4, 0)/4, p₂ = ¼·(0, −8)/4, p₃ = ½·(1, 1)/4.
    assert_eq!(
        x.p,
        [[0.25, 0.0], [0.0, -0.5], [0.125, 0.125]],
        "the momenta"
    );
}

negative_control!(
    literature_import_unit_state_refuses_and_scales,
    "a good start is not refused",
    expected = "a good start is refused",
    check_refusals(&[("a good start is refused", good())])
);

/// The recorded rescale's factors on hand values, `M = 4`, `G = 9`, `λ = ¼`: `E = G·M²·λ·E_c = 36·E_c`, `L_z =
/// √G·M^{3/2}·λ^{−1/2}·L_{z,c} = 48·L_{z,c}`, its sign the canonical one's (`C` has no mirror step, R-865), here for
/// `L_{z,c} = lz_c` against `want`, `R = 1/λ = 4`; the length-only rescale keeps `λ` and sets `M = G = 1`.
fn check_rescale(lz_c: f64, want: f64) {
    let r = Rescale {
        mass: 4.0,
        g: 9.0,
        lambda: 0.25,
    };
    assert_eq!(r.energy(1.0), 36.0, "E = G·M²·λ·E_c");
    assert_eq!(r.lz(lz_c), want, "L_z = √G·M^{{3/2}}·λ^{{−1/2}}·L_z,c");
    assert_eq!(r.hyper(), 4.0, "R = 1/λ");
    assert_eq!(
        r.length_only(),
        Rescale {
            mass: 1.0,
            g: 1.0,
            lambda: 0.25,
        },
        "the length-only rescale"
    );
}

#[test]
fn literature_import_rescale_factors() {
    check_rescale(1.0, 48.0);
    check_rescale(-1.0, -48.0);
}

negative_control!(
    literature_import_rescale_factors,
    "a lower-half start's L_z with its sign flipped, as the retired mirror step flipped it, must fail",
    expected = "L_z = √G",
    check_rescale(-1.0, 48.0)
);

/// `relative` is `|got − want|/|want|`, and `|got|` where `want` is 0.
fn check_relative(cases: &[(f64, f64, f64)]) {
    for &(got, want, r) in cases {
        assert_eq!(relative(got, want), r, "relative({got}, {want})");
    }
}

#[test]
fn literature_import_relative_difference() {
    check_relative(&[
        (3.0, 2.0, 0.5),
        (1.0, -4.0, 1.25),
        (-3.0, 0.0, 3.0),
        (7.0, 7.0, 0.0),
    ]);
}

negative_control!(
    literature_import_relative_difference,
    "the relative difference of 3 from 2 is not the absolute one",
    expected = "relative(3, 2)",
    check_relative(&[(3.0, 2.0, 1.0)])
);

/// A CSV line's fields: a quoted field keeps its commas, and `""` inside it is one `"`.
fn check_fields(line: &str, want: &[&str]) {
    assert_eq!(fields(line), want, "the fields of {line}");
}

#[test]
fn literature_import_csv_fields() {
    check_fields(r#"a,"b, ""c""",d"#, &["a", r#"b, "c""#, "d"]);
    check_fields(r#""",x,"""#, &["", "x", ""]);
    check_fields("1,,2", &["1", "", "2"]);
}

negative_control!(
    literature_import_csv_fields,
    "a quoted comma does not split the field",
    expected = "the fields of",
    check_fields(r#""a,b",c"#, &["a", "b", "c"])
);

/// `check_exceptions` on small lists: the exact list passes; a mismatch not listed, a listed row whose values differ,
/// and a listed row that matches each fail with their own reason.
fn exception(n: u32, computed: &str) -> Exception {
    Exception {
        n,
        printed: "0.1000".to_owned(),
        computed: computed.to_owned(),
    }
}

fn check_exception_cases(cases: &[(Vec<Exception>, Vec<Exception>, Option<&str>)]) {
    for (got, listed, reason) in cases {
        match (check_exceptions(got, listed), reason) {
            (Ok(()), None) => {}
            (Err(e), Some(r)) if e.contains(r) => {}
            (out, _) => panic!("check_exceptions({got:?}, {listed:?}) is {out:?}, not {reason:?}"),
        }
    }
}

#[test]
fn literature_import_exception_check() {
    let (a, b) = (exception(3, "0.1001"), exception(7, "0.1002"));
    check_exception_cases(&[
        (vec![a.clone()], vec![a.clone()], None),
        (vec![a.clone(), b.clone()], vec![b.clone(), a.clone()], None),
        (
            vec![a.clone(), b.clone()],
            vec![a.clone()],
            Some("N = 7 mismatches and is not listed"),
        ),
        (
            vec![a.clone()],
            vec![exception(3, "0.1009")],
            Some("N = 3 is listed as"),
        ),
        (
            vec![a.clone()],
            vec![a.clone(), b],
            Some("N = 7 is listed but its printed M matches"),
        ),
        (vec![], vec![], None),
    ]);
}

negative_control!(
    literature_import_exception_check,
    "a mismatch left off the list passes",
    expected = "check_exceptions(",
    check_exception_cases(&[(vec![exception(3, "0.1001")], vec![], None)])
);

/// `worst` is the largest `eps` compared, NaN where one is NaN; `eps` is the relative difference in units of `2⁻⁵²`;
/// `fails` is `worst > k`, NaN, or a printed value not read back; and the report line names the start, its paper and
/// each quantity. Checked on N = 1 multiplied back by the length factor alone, whose `E` is off by about `G·M²`.
fn check_worst(k_of: impl Fn(f64) -> f64) {
    let d = region();
    let r = &rows()[0];
    let t: Tagged =
        region_d_report(&d, "N = 1", r.xi(), r.eta(), Back::LengthOnly).expect("in region D");
    let max = t.compared.iter().map(|c| c.eps).fold(0.0, f64::max);
    assert!(
        max > 1e12,
        "the length-only E is off by {max:e} ε, not about G·M²"
    );
    for c in &t.compared {
        assert_eq!(
            c.eps,
            relative(c.imported, c.paper) / f64::EPSILON,
            "{}'s ε",
            c.what
        );
    }
    assert_eq!(t.worst(), max, "worst is the largest ε");
    let k = k_of(max);
    assert!(!fails(&t, k), "a start at its threshold, {k:e} ε, fails");
    assert!(
        fails(&t, max.next_down()),
        "a start past its threshold passes"
    );
    let mut nan = t.clone();
    nan.compared[1].eps = f64::NAN;
    assert!(nan.worst().is_nan(), "a NaN ε is not the worst");
    assert!(fails(&nan, f64::INFINITY), "a NaN ε passes");
    let mut misprinted = t.clone();
    misprinted
        .misprinted
        .push("E reads 1, printed 2".to_owned());
    assert!(
        fails(&misprinted, f64::INFINITY),
        "a misprinted value passes"
    );
    let line = t.line();
    for part in ["N = 1", &t.citation, "κ =", "E ", "L_z ", "L_z²|E|/(G²M⁵)"] {
        assert!(
            line.contains(part),
            "the report line {line} does not name {part}"
        );
    }
}

#[test]
fn literature_import_worst_and_fails() {
    check_worst(|max| max);
}

negative_control!(
    literature_import_worst_and_fails,
    "a start just past its threshold does not fail",
    expected = "a start at its threshold",
    check_worst(f64::next_down)
);

/// The import's rows, conserved quantities and region D, rederived independently of the import.
mod independent_rederivation {
    use crate::scratch;
    use std::path::{Path, PathBuf};

    use kernel::decode::Ic;
    use ledger::constants::LITERATURE_IMPORT_TOL;
    use validation::gate::{config, Gate as _, Verdict};
    use validation::import::{import, LiteratureImportGate, RegionD, Start};
    use validation::negative_control;

    use scratch::Scratch;

    /// R-592's exception list: the rows whose printed column 11 is not `η·10⁻⁴` (RQ-571's ruling).
    const EXCEPTIONS: [u32; 5] = [16, 23, 26, 32, 34];

    /// dd_validation_orbits §1.6's constants: `G` in the papers' units, eq. 3's velocities and `K₀`.
    const G: f64 = 6.67e-8;
    const V3: [[f64; 2]; 3] = [[5e-5, 0.0], [5e-5, 0.0], [-1e-4, 0.0]];
    const K0: f64 = 7.5e-9;

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    fn read(p: &str) -> String {
        std::fs::read_to_string(root().join(p)).unwrap_or_else(|e| panic!("{p}: {e}"))
    }

    /// The register's `literature_import_tol`, `k` in `k·ε` relative (REQ-VAL-120, provisional until M2).
    fn tol() -> f64 {
        LITERATURE_IMPORT_TOL.number() * f64::EPSILON
    }

    // ── This file's own reading of Table 1 ───────────────────────────────────────────────────────────────────────────

    /// One CSV line's fields: commas separate, double quotes enclose a field that may hold commas, `""` is a quote.
    fn csv_fields(line: &str) -> Vec<String> {
        let mut out = vec![String::new()];
        let mut quoted = false;
        let mut prev_quote = false;
        for c in line.chars() {
            if c == '"' {
                if quoted && prev_quote {
                    out.last_mut().unwrap().push('"');
                    prev_quote = false;
                    continue;
                }
                quoted = !quoted;
                prev_quote = !quoted;
                continue;
            }
            prev_quote = false;
            if c == ',' && !quoted {
                out.push(String::new());
            } else {
                out.last_mut().unwrap().push(c);
            }
        }
        out
    }

    #[derive(Clone, Debug)]
    struct QaRow {
        page: u32,
        n: u32,
        xi: String,
        eta_i: String,
        eta_ii: String,
        eta_used: String,
        source: String,
        col8: String,
        col11: String,
        outcome: String,
        note: String,
    }

    impl QaRow {
        fn xi(&self) -> f64 {
            self.xi.parse().expect("ξ")
        }
        fn eta(&self) -> f64 {
            self.eta_used.parse().expect("η")
        }
    }

    fn qa_rows(text: &str) -> Vec<QaRow> {
        let mut lines = text.lines();
        let header = csv_fields(lines.next().expect("a header"));
        let col = |name: &str| {
            header
                .iter()
                .position(|h| h == name)
                .unwrap_or_else(|| panic!("table1.csv has no column {name}"))
        };
        let c = [
            "page",
            "N",
            "xi",
            "eta_I",
            "eta_II",
            "eta_used",
            "eta_source",
            "E_col8_e7",
            "M_col11_e4",
            "outcome",
            "note",
        ]
        .map(col);
        lines
            .map(|l| {
                let f = csv_fields(l);
                assert_eq!(f.len(), header.len(), "table1.csv line {l:?}");
                QaRow {
                    page: f[c[0]].parse().expect("page"),
                    n: f[c[1]].parse().expect("N"),
                    xi: f[c[2]].clone(),
                    eta_i: f[c[3]].clone(),
                    eta_ii: f[c[4]].clone(),
                    eta_used: f[c[5]].clone(),
                    source: f[c[6]].clone(),
                    col8: f[c[7]].clone(),
                    col11: f[c[8]].clone(),
                    outcome: f[c[9]].clone(),
                    note: f[c[10]].clone(),
                }
            })
            .collect()
    }

    fn table_text() -> String {
        read("fixtures/anosova/table1.csv")
    }

    fn rows() -> Vec<QaRow> {
        qa_rows(&table_text())
    }

    /// Table 1 with row `n`'s field `column` set to `value`, as CSV text.
    fn table_with(n: u32, column: &str, value: &str) -> String {
        let text = table_text();
        let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
        let header = csv_fields(&lines[0]);
        let k = header.iter().position(|h| h == column).expect("the column");
        let mut hit = false;
        for line in lines.iter_mut().skip(1) {
            let mut f = csv_fields(line);
            if f[1] == n.to_string() {
                f[k] = value.to_owned();
                hit = true;
                *line = f
                    .iter()
                    .map(|x| {
                        if x.contains(',') || x.contains('"') {
                            format!("\"{}\"", x.replace('"', "\"\""))
                        } else {
                            x.clone()
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(",");
            }
        }
        assert!(hit, "row {n} is in the table");
        let mut out = lines.join("\n");
        out.push('\n');
        out
    }

    // ── This file's own physics ──────────────────────────────────────────────────────────────────────────────────────

    fn positions(xi: f64, eta: f64) -> [[f64; 2]; 3] {
        [[-0.5, 0.0], [0.5, 0.0], [xi, eta]]
    }

    fn lz(m: [f64; 3], r: [[f64; 2]; 3], v: [[f64; 2]; 3]) -> f64 {
        (0..3)
            .map(|i| m[i] * (r[i][0] * v[i][1] - r[i][1] * v[i][0]))
            .sum()
    }

    fn kinetic(m: [f64; 3], v: [[f64; 2]; 3]) -> f64 {
        (0..3)
            .map(|i| 0.5 * m[i] * (v[i][0] * v[i][0] + v[i][1] * v[i][1]))
            .sum()
    }

    fn potential(g: f64, m: [f64; 3], r: [[f64; 2]; 3]) -> f64 {
        let mut u = 0.0;
        for i in 0..3 {
            for j in i + 1..3 {
                let d = ((r[i][0] - r[j][0]).powi(2) + (r[i][1] - r[j][1]).powi(2)).sqrt();
                u -= g * m[i] * m[j] / d;
            }
        }
        u
    }

    /// Eq. 4, as the paper writes it: `E = −G(1 + 1/√((ξ + ½)² + η²) + 1/√((ξ − ½)² + η²)) + K₀`.
    fn eq4(xi: f64, eta: f64) -> f64 {
        -G * (1.0
            + 1.0 / ((xi + 0.5).powi(2) + eta * eta).sqrt()
            + 1.0 / ((xi - 0.5).powi(2) + eta * eta).sqrt())
            + K0
    }

    /// Eq. 8 with `ξ ≥ 0`, `η ≥ 0`.
    fn in_d(xi: f64, eta: f64) -> bool {
        xi >= 0.0 && eta >= 0.0 && (xi + 0.5).powi(2) + eta * eta <= 1.0
    }

    fn rel(a: f64, b: f64) -> f64 {
        ((a - b) / b).abs()
    }

    /// The computed column 11 for `η`: `M = Σ m(xẏ − yẋ)` from eq. 3, in units of 10⁻⁴, to four decimals.
    fn computed_col11(xi: f64, eta: f64) -> String {
        format!("{:.4}", lz([1.0; 3], positions(xi, eta), V3) * 1e4)
    }

    fn start(name: &str, xi: f64, eta: f64, g: f64, v: [[f64; 2]; 3]) -> Start {
        Start {
            name: name.to_owned(),
            citation: "Agekyan & Anosova (1968), Table 1 (qa)".to_owned(),
            g,
            m: [1.0; 3],
            r: positions(xi, eta),
            v,
        }
    }

    // ── The gate, run on an edited input ─────────────────────────────────────────────────────────────────────────────

    /// `literature.json` with its Table 1 replaced by `table` (written to a scratch file) and its extra points `points`;
    /// the gate's outcome: "pass", "fail" or the refusal, and the report's scatter.
    fn gate_on(table: Option<&str>, points: &[[f64; 2]]) -> (String, Vec<String>) {
        let cfg = config(&root(), "literature-import").expect("gate.json");
        let mut v: serde_json::Value =
            serde_json::from_str(&read("fixtures/gates/literature-import/literature.json"))
                .expect("json");
        let o = v.as_object_mut().expect("an object");
        o.remove("expected");
        let dir = Scratch::new("qa-m2-20");
        if let Some(t) = table {
            std::fs::create_dir_all(&dir).expect("scratch");
            let path = dir.join("table1.csv");
            std::fs::write(&path, t).expect("write the table");
            o.insert("table1".into(), path.to_string_lossy().into_owned().into());
        }
        o.insert(
            "points".into(),
            serde_json::to_value(points).expect("points"),
        );
        match LiteratureImportGate.run(&cfg, "literature.json", &v) {
            Err(e) => (format!("refused: {e}"), Vec::new()),
            Ok(r) if r.verdict == Verdict::Pass => ("pass".to_owned(), r.scatter),
            Ok(r) => ("fail".to_owned(), r.scatter),
        }
    }

    // ── Table 1: every row, with its page ────────────────────────────────────────────────────────────────────────────

    /// Every row `N = 1 … 100` in order, each with its page (1010 for 1–52, 1011 for 53–96, 1012 for 97–100), its `ξ`, its
    /// `η` and its outcome text; rows printing "—" in columns 8 and 11 and the "ΔE/E > 0.05" rows kept.
    fn check_every_row(rows: &[QaRow]) {
        let ns: Vec<u32> = rows.iter().map(|r| r.n).collect();
        assert_eq!(
            ns,
            (1..=100).collect::<Vec<u32>>(),
            "Table 1's rows N = 1 … 100"
        );
        for r in rows {
            let page = match r.n {
                1..=52 => 1010,
                53..=96 => 1011,
                _ => 1012,
            };
            assert_eq!(r.page, page, "N = {}: its page of paper I", r.n);
            assert!(!r.outcome.is_empty(), "N = {}: its outcome", r.n);
            assert!(
                !r.xi.is_empty() && !r.eta_i.is_empty(),
                "N = {}: ξ and η",
                r.n
            );
        }
        let dashes = rows.iter().filter(|r| r.col11 == "—").count();
        let flagged = rows
            .iter()
            .filter(|r| r.outcome.contains("ΔE/E > 0.05"))
            .count();
        assert!(
            dashes > 0 && flagged > 0,
            "the \"—\" and ΔE/E > 0.05 rows are kept"
        );
        assert!(
            rows.iter()
                .all(|r| r.col11 == "—" || r.col11.parse::<f64>().is_ok()),
            "column 11 is a number or \"—\""
        );
    }

    #[test]
    fn qa_m2_20_table1_keeps_every_row_with_its_page() {
        check_every_row(&rows());
    }

    negative_control!(
        qa_m2_20_table1_keeps_every_row_with_its_page,
        "a table with a \"—\" row dropped does not keep every row",
        expected = "Table 1's rows N = 1 … 100",
        check_every_row(&rows().into_iter().filter(|r| r.n != 11).collect::<Vec<_>>())
    );

    // ── Which η each row uses ────────────────────────────────────────────────────────────────────────────────────────

    /// R-592's six rows where the papers differ: `N`, paper I's `η`, paper II's, and the source used.
    const DIFFER: [(u32, &str, &str, &str); 6] = [
        (26, "0.760908567", "0.760908565", "I"),
        (61, "0.150592949", "0.150593949", "I"),
        (69, "0.238608305", "0.238608354", "I"),
        (77, "0.032869382", "0.032869383", "I"),
        (88, "0.7311230217", "0.311230217", "II"),
        (93, "0.471972279", "0.471612279", "I"),
    ];

    fn check_eta_used(rows: &[QaRow]) {
        for r in rows {
            match DIFFER.iter().find(|d| d.0 == r.n) {
                Some(&(n, i, ii, used)) => {
                    assert_eq!(
                        (r.eta_i.as_str(), r.eta_ii.as_str()),
                        (i, ii),
                        "N = {n}: both papers' η"
                    );
                    assert_eq!(r.source, used, "N = {n}: the η used is paper {used}'s");
                    let want = if used == "I" { i } else { ii };
                    assert_eq!(r.eta_used, want, "N = {n}: the η used is paper {used}'s");
                    assert!(!r.note.is_empty(), "N = {n}: the reason is recorded");
                }
                None => {
                    assert!(r.eta_ii.is_empty(), "N = {}: the papers agree", r.n);
                    assert_eq!(
                        (r.source.as_str(), &r.eta_used),
                        ("I", &r.eta_i),
                        "N = {}: paper I's η",
                        r.n
                    );
                }
            }
            assert!(
                in_d(r.xi(), r.eta()),
                "N = {}: the η used puts A₃ in region D",
                r.n
            );
        }
        let r93 = rows.iter().find(|r| r.n == 93).expect("row 93");
        assert!(
            r93.note.contains("misprint"),
            "row 93 labels paper II's value its misprint"
        );
        let r88 = rows.iter().find(|r| r.n == 88).expect("row 88");
        assert!(
            !in_d(r88.xi(), r88.eta_i.parse().unwrap()),
            "paper I's η on row 88 lies outside region D"
        );
    }

    #[test]
    fn qa_m2_20_eta_used_is_paper_twos_only_on_row_88() {
        check_eta_used(&rows());
    }

    negative_control!(
        qa_m2_20_eta_used_is_paper_twos_only_on_row_88,
        "row 93 taking paper II's η is not R-592's choice",
        expected = "N = 93: the η used is paper I's",
        check_eta_used(&qa_rows(&table_with(93, "eta_used", "0.471612279")))
    );

    // ── (i) Angular momentum ─────────────────────────────────────────────────────────────────────────────────────────

    /// The fixture's definition is §1.6's; on every row `M = Σ m(xẏ − yẋ) = η·10⁻⁴`, by this file's sum and by the
    /// import's start; and eq. 3's velocities carry no momentum and `K₀ = 7.5·10⁻⁹`.
    fn check_m(v: [[f64; 2]; 3]) {
        let d = RegionD::parse(&read("fixtures/anosova/region_d.json")).expect("region_d.json");
        assert_eq!(
            (d.g, d.m, d.a, d.v, d.k0),
            (G, [1.0; 3], [[-0.5, 0.0], [0.5, 0.0]], V3, K0),
            "§1.6's definition"
        );
        for r in rows() {
            let want = r.eta() * 1e-4;
            let own = lz([1.0; 3], positions(r.xi(), r.eta()), v);
            assert!(
                rel(own, want) <= tol(),
                "N = {}: M = {own:e}, η·10⁻⁴ = {want:e}",
                r.n
            );
            let s = d.start("qa", r.xi(), r.eta()).expect("in region D");
            assert!(
                rel(lz(s.m, s.r, s.v), want) <= tol(),
                "N = {}: the import's start's M is not η·10⁻⁴",
                r.n
            );
        }
        let p: [f64; 2] = [0, 1].map(|k| v.iter().map(|vi| vi[k]).sum());
        assert_eq!(p, [0.0, 0.0], "eq. 3's total momentum");
        assert!(rel(kinetic([1.0; 3], v), K0) <= tol(), "eq. 3's K₀");
    }

    #[test]
    fn qa_m2_20_angular_momentum_is_eta_e4_on_every_row() {
        check_m(V3);
    }

    negative_control!(
        qa_m2_20_angular_momentum_is_eta_e4_on_every_row,
        "with A₃'s ẋ sign-flipped, M is −η·10⁻⁴",
        expected = "N = 1: M = ",
        check_m([[5e-5, 0.0], [5e-5, 0.0], [1e-4, 0.0]])
    );

    /// The rows whose printed column 11 differs from the computed `M` to four decimals, `(N, printed, computed)`.
    fn mismatches(rows: &[QaRow]) -> Vec<(u32, String, String)> {
        rows.iter()
            .filter(|r| r.col11 != "—")
            .filter_map(|r| {
                let c = computed_col11(r.xi(), r.eta());
                (c != r.col11).then(|| (r.n, r.col11.clone(), c))
            })
            .collect()
    }

    /// The printed column 11 matches on every row printing one except exactly R-592's list, and the fixture's list
    /// carries each one's printed and computed values; no `η` sits on a rounding tie.
    fn check_exception_list(rows: &[QaRow]) {
        for r in rows {
            let scaled = r.eta() * 1e4;
            let frac = (scaled - scaled.floor() - 0.5).abs();
            assert!(frac > 1e-6, "N = {}: η is at a rounding tie", r.n);
        }
        let got = mismatches(rows);
        let ns: Vec<u32> = got.iter().map(|g| g.0).collect();
        assert_eq!(ns, EXCEPTIONS, "the printed-M mismatches are R-592's list");
        let d = RegionD::parse(&read("fixtures/anosova/region_d.json")).expect("region_d.json");
        let listed: Vec<(u32, String, String)> = d
            .m_exceptions
            .iter()
            .map(|e| (e.n, e.printed.clone(), e.computed.clone()))
            .collect();
        assert_eq!(
            listed, got,
            "the fixture's exception list, with printed and computed values"
        );
    }

    #[test]
    fn qa_m2_20_printed_m_matches_but_on_the_exception_list() {
        check_exception_list(&rows());
    }

    negative_control!(
        qa_m2_20_printed_m_matches_but_on_the_exception_list,
        "a sixth misprinted M is a mismatch not on the list",
        expected = "the printed-M mismatches are R-592's list",
        check_exception_list(&qa_rows(&table_with(1, "M_col11_e4", "0.5171")))
    );

    /// The gate on Table 1 as `table` gives `want`.
    fn check_gate_table(table: &str, want: &str) {
        let (got, scatter) = gate_on(Some(table), &[]);
        assert_eq!(got, want, "the gate's outcome on the edited table");
        if want == "pass" {
            let line = scatter
                .iter()
                .find(|l| l.starts_with("Table 1's printed M"))
                .expect("the exception line");
            assert!(
                line.contains("[16, 23, 26, 32, 34]"),
                "the gate reports the list: {line}"
            );
        }
    }

    #[test]
    fn qa_m2_20_gate_judges_the_exception_list() {
        check_gate_table(&table_text(), "pass");
        // A new mismatch fails.
        check_gate_table(&table_with(1, "M_col11_e4", "0.5171"), "fail");
        // A listed row that starts matching fails.
        check_gate_table(&table_with(32, "M_col11_e4", "0.5680"), "fail");
        // Paper II's η on row 93 is a sixth mismatch.
        check_gate_table(&table_with(93, "eta_used", "0.471612279"), "fail");
    }

    negative_control!(
        qa_m2_20_gate_judges_the_exception_list,
        "a sixth printed-M mismatch does not pass the gate",
        expected = "the gate's outcome on the edited table",
        check_gate_table(&table_with(1, "M_col11_e4", "0.5171"), "pass")
    );

    // ── (ii) Energy by eq. 4 ─────────────────────────────────────────────────────────────────────────────────────────

    /// Eq. 4 is the start's own energy `½Σmv² − GΣmᵢmⱼ/rᵢⱼ` on every row, and the paper value the gate compares `E` with.
    fn check_eq4(k0: f64) {
        let d = RegionD::parse(&read("fixtures/anosova/region_d.json")).expect("region_d.json");
        for r in rows() {
            let (xi, eta) = (r.xi(), r.eta());
            let own = kinetic([1.0; 3], V3) + potential(G, [1.0; 3], positions(xi, eta));
            let e4 = eq4(xi, eta) - K0 + k0;
            assert!(
                rel(e4, own) <= tol(),
                "N = {}: eq. 4 {e4:e} against the start's E {own:e}",
                r.n
            );
            let t = validation::import::region_d_report(
                &d,
                "qa",
                xi,
                eta,
                validation::import::Back::Recorded,
            )
            .expect("in region D");
            let paper = t
                .compared
                .iter()
                .find(|c| c.what == "E")
                .expect("E compared")
                .paper;
            assert!(
                rel(paper, e4) <= tol(),
                "N = {}: the gate's paper E {paper:e}",
                r.n
            );
        }
    }

    #[test]
    fn qa_m2_20_energy_by_eq4() {
        check_eq4(K0);
    }

    negative_control!(
        qa_m2_20_energy_by_eq4,
        "eq. 4 without K₀ is not the start's energy",
        expected = "against the start's E",
        check_eq4(0.0)
    );

    // ── (iii) The exact-rest control ─────────────────────────────────────────────────────────────────────────────────

    /// At velocities `v` and `G = g`, on every row: the start's `L_z == 0` and `E == U` exactly, and through the chart
    /// `D(z)` has every momentum exactly 0, so its `L_z == 0` and `E == U`, and the multiplied-back `L_z == 0`.
    fn check_rest(v: [[f64; 2]; 3], g: f64) {
        for r in rows() {
            let s = start("rest", r.xi(), r.eta(), g, v);
            let l = lz(s.m, s.r, s.v);
            assert!(
                l == 0.0 && l.abs().to_bits() == 0,
                "N = {}: the start's L_z = {l:e} is not 0",
                r.n
            );
            let u = potential(g, s.m, s.r);
            assert_eq!(
                kinetic(s.m, s.v) + u,
                u,
                "N = {}: the start's E is not U",
                r.n
            );
            let i = import(&s).expect("imports");
            let x = &i.ingested.decoded;
            assert!(
                x.p.iter().flatten().all(|&p| p == 0.0),
                "N = {}: D(z)'s momenta {:?} are not 0",
                r.n,
                x.p
            );
            let vc: [[f64; 2]; 3] =
                std::array::from_fn(|j| [x.p[j][0] / x.m[j], x.p[j][1] / x.m[j]]);
            let lc = lz(x.m, x.r, vc);
            assert_eq!(lc, 0.0, "N = {}: D(z)'s L_z", r.n);
            assert_eq!(i.back.lz, 0.0, "N = {}: the multiplied-back L_z", r.n);
            let uc = potential(1.0, x.m, x.r);
            assert_eq!(kinetic(x.m, vc) + uc, uc, "N = {}: D(z)'s E is not U", r.n);
            let uc_import = validation::import::potential(1.0, x.m, x.r);
            assert_eq!(
                i.canonical.e, uc_import,
                "N = {}: the import's E of D(z) is not its U",
                r.n
            );
        }
    }

    #[test]
    fn qa_m2_20_exact_rest_control() {
        let rest: serde_json::Value =
            serde_json::from_str(&read("fixtures/anosova/exact_rest.json"))
                .expect("exact_rest.json");
        let v: [[f64; 2]; 3] = serde_json::from_value(rest["v"].clone()).expect("v");
        let g: f64 = serde_json::from_value(rest["g"].clone()).expect("g");
        assert_eq!(
            (v, g),
            ([[0.0; 2]; 3], 1.0),
            "the exact-rest fixture: zero velocities, G = 1"
        );
        check_rest(v, g);
    }

    negative_control!(
        qa_m2_20_exact_rest_control,
        "eq. 3's near-rest velocities are not rest: L_z = η·10⁻⁴",
        expected = "the start's L_z",
        check_rest(V3, 1.0)
    );

    // ── (iv) Through the chart ───────────────────────────────────────────────────────────────────────────────────────

    /// Every row imported, at this file's own rescale: the canonical `D(z)` is on the section (CoM 0, `Σm = 1`, `I = 1`,
    /// `Σp = 0`); its `E` times `G·M²·λ` and its `L_z` times `√G·M^{3/2}·λ^{−1/2}` match eq. 4 and `η·10⁻⁴`, and
    /// `L_z²|E|` matches `L_z²|E|/(G²M⁵)` with no factor, each within `literature_import_tol`. `mass_power` is the power
    /// of `M` taken in the energy's factor (2 by §2).
    fn check_through(mass_power: i32) {
        let k = tol();
        for r in rows() {
            let (xi, eta) = (r.xi(), r.eta());
            let s = start(&format!("N = {}", r.n), xi, eta, G, V3);
            let i = import(&s).expect("imports");
            let x: &Ic<f64> = &i.ingested.decoded;
            let msum: f64 = x.m.iter().sum();
            let com = [0, 1].map(|c| (0..3).map(|j| x.m[j] * x.r[j][c]).sum::<f64>());
            let psum = [0, 1].map(|c| (0..3).map(|j| x.p[j][c]).sum::<f64>());
            let inertia: f64 = (0..3)
                .map(|j| x.m[j] * (x.r[j][0].powi(2) + x.r[j][1].powi(2)))
                .sum();
            assert!((msum - 1.0).abs() <= k, "N = {}: Σm = {msum}", r.n);
            let pscale = x.p.iter().flatten().fold(0.0f64, |a, c| a.max(c.abs()));
            assert!(com.iter().all(|c| c.abs() <= k), "N = {}: CoM {com:?}", r.n);
            assert!(
                psum.iter().all(|c| c.abs() <= k * pscale),
                "N = {}: Σp {psum:?}",
                r.n
            );
            assert!((inertia - 1.0).abs() <= k, "N = {}: I = {inertia}", r.n);
            // λ = I_in^{−1/2}, I_in of the unit-mass start about its CoM; positions unchanged (§2).
            let mu = [1.0 / 3.0; 3];
            let c_in = [0, 1].map(|c| (0..3).map(|j| mu[j] * s.r[j][c]).sum::<f64>());
            let i_in: f64 = (0..3)
                .map(|j| mu[j] * ((s.r[j][0] - c_in[0]).powi(2) + (s.r[j][1] - c_in[1]).powi(2)))
                .sum();
            let lambda = i_in.powf(-0.5);
            assert!(
                rel(i.ingested.encoded.canonical.lambda, lambda) <= k,
                "N = {}: λ",
                r.n
            );
            let vc: [[f64; 2]; 3] =
                std::array::from_fn(|j| [x.p[j][0] / x.m[j], x.p[j][1] / x.m[j]]);
            let ec = kinetic(x.m, vc) + potential(1.0, x.m, x.r);
            let lc = lz(x.m, x.r, vc);
            let m_tot = 3.0f64;
            // No sign of this file's own: `C` has no mirror step (TASK-M2-57), so the canonical `L_z` keeps the start's
            // sign and the factor alone takes it back.
            let e_back = G * m_tot.powi(mass_power) * lambda * ec;
            let l_back = G.sqrt() * m_tot.powf(1.5) / lambda.sqrt() * lc;
            let (e_paper, l_paper) = (eq4(xi, eta), eta * 1e-4);
            assert!(
                rel(e_back, e_paper) <= k,
                "N = {}: E through the chart {e_back:e}, eq. 4 {e_paper:e}",
                r.n
            );
            assert!(
                rel(l_back, l_paper) <= k,
                "N = {}: L_z through the chart {l_back:e}, η·10⁻⁴ {l_paper:e}",
                r.n
            );
            let free_paper = l_paper * l_paper * e_paper.abs() / (G * G * m_tot.powi(5));
            assert!(
                rel(lc * lc * ec.abs(), free_paper) <= k,
                "N = {}: L_z²|E| through the chart against L_z²|E|/(G²M⁵)",
                r.n
            );
            // And the import's own multiplied-back values agree with these.
            assert!(
                rel(i.back.e, e_paper) <= k && rel(i.back.lz, l_paper) <= k,
                "N = {}: the import's back",
                r.n
            );
            assert!(
                i.ingested.residual.is_finite() && i.ingested.kappa.is_finite(),
                "N = {}: residual and κ",
                r.n
            );
        }
    }

    #[test]
    fn qa_m2_20_through_the_chart_after_the_rescale() {
        assert_eq!(
            LITERATURE_IMPORT_TOL.number(),
            256.0,
            "the register's literature_import_tol"
        );
        let cfg = config(&root(), "literature-import").expect("gate.json");
        assert_eq!(
            cfg.threshold.value,
            LITERATURE_IMPORT_TOL.number(),
            "gate.json's threshold is the register's"
        );
        assert_eq!(
            cfg.threshold.requirement, "REQ-VAL-120",
            "the threshold cites REQ-VAL-120"
        );
        check_through(2);
    }

    negative_control!(
        qa_m2_20_through_the_chart_after_the_rescale,
        "the energy multiplied back by M¹ in place of M² misses eq. 4 by a factor 3",
        expected = "E through the chart",
        check_through(1)
    );

    // ── (v) Outside region D ─────────────────────────────────────────────────────────────────────────────────────────

    /// Each point is refused by the gate as outside region D.
    fn check_outside(points: &[[f64; 2]]) {
        for p in points {
            let (got, _) = gate_on(None, &[*p]);
            assert!(
                got.starts_with("refused") && got.contains("outside region D"),
                "the gate on ({}, {}): {got}",
                p[0],
                p[1]
            );
        }
    }

    #[test]
    fn qa_m2_20_outside_region_d_refused() {
        let outside = [
            [0.432697866, 0.7311230217], // N = 88 as paper I prints it
            [0.3, 0.8],                  // past the arc: 0.64 + 0.64 > 1
            [-0.01, 0.5],                // ξ < 0
            [0.2, -0.01],                // η < 0
        ];
        for p in outside {
            assert!(!in_d(p[0], p[1]), "{p:?} is outside D by eq. 8");
        }
        check_outside(&outside);
        // The edges are inside, and the gate passes with them.
        let (got, _) = gate_on(None, &[[0.0, 0.5], [0.2, 0.51f64.sqrt() * 0.999_999]]);
        assert_eq!(got, "pass", "points on region D's edges are inside it");
    }

    negative_control!(
        qa_m2_20_outside_region_d_refused,
        "a point inside region D is not refused",
        expected = "the gate on (0.2, 0.5)",
        check_outside(&[[0.2, 0.5]])
    );

    // ── Column 8: recorded, not asserted (RQ-570) ────────────────────────────────────────────────────────────────────

    /// `col8_comparison.csv` has one line per row: eq. 4 (this file's) times 10⁷, column 8 as Table 1 prints it, their
    /// ratio; RQ-566's examples read as the ruling gives them.
    fn check_col8_record(table: &[QaRow]) {
        let text = read("fixtures/anosova/col8_comparison.csv");
        let mut lines = text.lines();
        assert_eq!(
            lines.next(),
            Some("N,eq4_e7,col8_printed_e7,ratio_printed_over_eq4"),
            "the header"
        );
        let recorded: Vec<Vec<String>> = lines.map(csv_fields).collect();
        assert_eq!(recorded.len(), table.len(), "one comparison line per row");
        for (f, r) in recorded.iter().zip(table) {
            assert_eq!(f[0], r.n.to_string(), "the record's N");
            let e7 = eq4(r.xi(), r.eta()) * 1e7;
            assert_eq!(f[1], format!("{e7:.4}"), "N = {}: eq. 4 recorded", r.n);
            assert_eq!(f[2], r.col8, "N = {}: column 8 recorded as printed", r.n);
            if r.col8 != "—" {
                let ratio = r.col8.parse::<f64>().unwrap() / e7;
                assert_eq!(f[3], format!("{ratio:.4}"), "N = {}: the ratio", r.n);
            }
        }
        for (n, eq, printed) in [
            (1, "-2.464", "-2.254"),
            (3, "-2.589", "-2.041"),
            (10, "-3.858", "-0.887"),
        ] {
            let r = &table[n - 1];
            assert_eq!(
                format!("{:.3}", eq4(r.xi(), r.eta()) * 1e7),
                eq,
                "RQ-566's N = {n}: computed"
            );
            assert_eq!(r.col8, printed, "RQ-566's N = {n}: Table 1's column 8");
        }
    }

    #[test]
    fn qa_m2_20_column8_is_recorded() {
        check_col8_record(&rows());
    }

    negative_control!(
        qa_m2_20_column8_is_recorded,
        "a record not taken from Table 1's column 8 is not the record",
        expected = "N = 2: column 8 recorded as printed",
        check_col8_record(&qa_rows(&table_with(2, "E_col8_e7", "-2.302")))
    );

    /// The gate on Table 1 with `n`'s `column` set to `value` passes, and its scatter records column 8 as edited.
    fn check_not_judged(n: u32, column: &str, value: &str) {
        let (got, scatter) = gate_on(Some(&table_with(n, column, value)), &[]);
        assert_eq!(got, "pass", "the gate with row {n}'s {column} = {value}");
        let at = scatter
            .iter()
            .position(|l| l.contains("column 8") && l.contains("RQ-570"))
            .expect("the column 8 record");
        assert_eq!(
            scatter.len() - at - 1,
            100,
            "column 8 recorded on every row"
        );
        if column == "E_col8_e7" {
            assert!(
                scatter[at + n as usize].split(',').nth(2) == Some(value),
                "row {n}'s column 8 recorded as {value}: {}",
                scatter[at + n as usize]
            );
        }
    }

    #[test]
    fn qa_m2_20_column8_is_not_judged() {
        check_not_judged(1, "E_col8_e7", "-9.999");
        check_not_judged(10, "E_col8_e7", "+123.456");
        check_not_judged(11, "E_col8_e7", "-2.000");
    }

    negative_control!(
        qa_m2_20_column8_is_not_judged,
        "the same edit in column 11, which is judged, fails the gate",
        expected = "the gate with row 1's M_col11_e4",
        check_not_judged(1, "M_col11_e4", "-9.999")
    );

    // ── The Burrau constants (REQ-VAL-174) ───────────────────────────────────────────────────────────────────────────

    /// The Burrau rest start, imported, multiplied back by `(M, G, λ)` with the energy's mass power `mass_power`: `M`,
    /// `R = 1/λ` and `E` read `12`, `2.2361` and `−12.8167`.
    fn check_burrau(mass_power: i32) {
        let s = Start {
            name: "Burrau".to_owned(),
            citation: "dd_validation_orbits §2 (qa)".to_owned(),
            g: 1.0,
            m: [3.0, 4.0, 5.0],
            r: [[1.0, 3.0], [-2.0, -1.0], [1.0, -1.0]],
            v: [[0.0; 2]; 3],
        };
        let i = import(&s).expect("imports");
        let x = &i.ingested.decoded;
        let m_tot: f64 = s.m.iter().sum();
        let lambda = i.ingested.encoded.canonical.lambda;
        let vc: [[f64; 2]; 3] = std::array::from_fn(|j| [x.p[j][0] / x.m[j], x.p[j][1] / x.m[j]]);
        let ec = kinetic(x.m, vc) + potential(1.0, x.m, x.r);
        let e = s.g * m_tot.powi(mass_power) * lambda * ec;
        let r_hyper = 1.0 / lambda;
        // R = √(I/M) by this file's own sum: I = Σ mᵢ‖rᵢ − R_com‖² = 60.
        let com = [0, 1].map(|c| (0..3).map(|j| s.m[j] * s.r[j][c]).sum::<f64>() / m_tot);
        let inertia: f64 = (0..3)
            .map(|j| s.m[j] * ((s.r[j][0] - com[0]).powi(2) + (s.r[j][1] - com[1]).powi(2)))
            .sum();
        assert_eq!(inertia, 60.0, "the Burrau start's I");
        assert!(
            rel(r_hyper, (inertia / m_tot).sqrt()) <= tol(),
            "R = 1/λ is √(I/M)"
        );
        assert_eq!(
            (
                format!("{m_tot}"),
                format!("{r_hyper:.4}"),
                format!("{e:.4}")
            ),
            ("12".to_owned(), "2.2361".to_owned(), "-12.8167".to_owned()),
            "the Burrau constants read back"
        );
        assert!(
            rel(e, -769.0 / 60.0) <= tol(),
            "E = −769/60 within literature_import_tol"
        );
    }

    #[test]
    fn qa_m2_20_burrau_constants() {
        check_burrau(2);
    }

    negative_control!(
        qa_m2_20_burrau_constants,
        "without M² the energy does not read −12.8167",
        expected = "the Burrau constants read back",
        check_burrau(0)
    );

    // ── Table 1's ξ: paper I's on every row (R-592's applied text) ───────────────────────────────────────────────────

    /// R-592 and dd_validation_orbits §1.6: paper II's `ξ` differs from paper I's on four rows; paper I's is the `ξ` used,
    /// and paper II's is recorded in the row's note. `N`, paper I's `ξ`, paper II's.
    const XI_DIFFER: [(u32, &str, &str); 4] = [
        (35, "0.480736434", "0.480236434"),
        (49, "0.057727505", "0.058727505"),
        (54, "0.007748064", "0.077480639"),
        (65, "0.306397814", "0.306897814"),
    ];

    /// The transcriptions' one difference, `N = 17`'s `ξ`: A read `0.115219340`, B `0.115279340`, settled as B's.
    const XI_17: (&str, &str) = ("0.115279340", "0.115219340");

    fn check_xi(rows: &[QaRow]) {
        for &(n, i, ii) in &XI_DIFFER {
            let r = rows.iter().find(|r| r.n == n).expect("the row");
            assert_eq!(r.xi, i, "N = {n}: the ξ used is paper I's");
            assert!(
                r.note.contains(ii),
                "N = {n}: paper II's ξ {ii} is recorded in the note"
            );
        }
        for r in rows {
            if XI_DIFFER.iter().all(|d| d.0 != r.n) {
                assert!(
                    !r.note.contains("paper II prints xi"),
                    "N = {}: paper II's ξ differs only on N = 35, 49, 54, 65",
                    r.n
                );
            }
        }
    }

    fn check_xi_17(rows: &[QaRow]) {
        let r17 = rows.iter().find(|r| r.n == 17).expect("row 17");
        assert_eq!(r17.xi, XI_17.0, "N = 17: ξ is settled as 0.115279340");
        assert!(
            r17.note.contains(XI_17.1),
            "N = 17: the other reading, 0.115219340, is recorded"
        );
    }

    #[test]
    fn qa_m2_20_xi_is_paper_ones_on_every_row() {
        check_xi(&rows());
    }

    negative_control!(
        qa_m2_20_xi_is_paper_ones_on_every_row,
        "row 54 taking paper II's ξ is not R-592's choice",
        expected = "N = 54: the ξ used is paper I's",
        check_xi(&qa_rows(&table_with(54, "xi", "0.077480639")))
    );

    #[test]
    fn qa_m2_20_xi_17_is_the_settled_reading() {
        check_xi_17(&rows());
    }

    negative_control!(
        qa_m2_20_xi_17_is_the_settled_reading,
        "row 17 taking transcription A's reading is not the settled ξ",
        expected = "N = 17: ξ is settled as 0.115279340",
        check_xi_17(&qa_rows(&table_with(17, "xi", "0.115219340")))
    );
}
