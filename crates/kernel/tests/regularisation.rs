//! The regularisation axis, `none`, the pair table and the largest-step diagnostic (`kernel::regularisation`;
//! integrator_contract Part 2b, Part 2a, Part 2c):
//! - `regularisation_compose_selects`: every stepper × regularisation pair, under every time transformation, `none`
//!   and the measured-bad pairs included, is selected as asked; `none` is among the kinds and the rows; its control is
//!   a selection that blocks the measured-bad pairs.
//! - `regularisation_compose_warnings`: every cell of the shipped table is Part 2b's, transcribed here; a measured-bad
//!   pair carries the contract's warning and every other pair none; its control is a measured-bad pair with no warning.
//! - `regularisation_compose_note_4`: the table carries note 4's warning, and every cell an evidence line. Control: a
//!   table without note 4.
//! - `regularisation_compose_time_transformation`: on a synthetic table whose Eq. 20 and Eq. 22 cells differ, the
//!   warning follows the time transformation selected. Control: a lookup keyed on the pair alone.
//! - `regularisation_compose_cells`: the table holds one cell per stepper × regularisation × time transformation: a
//!   distinct status written to each of the 30 is read back from it; its control leaves one cell unwritten.
//! - `regularisation_compose_none_runs`: each of the five steppers composed with `none` runs, and its `ADVANCE` is the
//!   stepper's own, bit for bit, at f64 and f32, the cadence called once per step; its control compares against another
//!   stepper.
//! - `owns_time_mapping_composed`: over every stepper × regularisation pair, selected or composed as a type,
//!   `owns_time_mapping == (regularisation != none)`, whatever the regularisation's own profile says, and the rest of
//!   the composed profile is the pair's; its control reports the stepper's flag for a Heggie pair. The
//!   kinds not built yet are stood in for by stubs here; Aarseth–Zare's own arm is in `az.rs`.
//! - `no_usable_step_sentinel`: a trajectory with no step, or with every step unusable, reports the explicit sentinel,
//!   not `0.0`; a zero step reads apart from it; the `2.209e128` overflow is reported as itself at f64 and is skipped
//!   and counted at f32, where it is `+∞`; the fold is reseeded from the first usable step; its control is the fold
//!   from `0.0` (pitfalls §9).
//! - `dt_max_skipped_nan_is_counted`: a NaN among finite steps is skipped and counted, so the report reads apart from
//!   the same steps without it, at f64 and f32; its control drops the NaN uncounted.
//! - `dt_max_skipped_infinity_is_counted`: `+∞` and `−∞` among finite steps are skipped and counted, first, last or
//!   between, at f64 and f32 (Part 2b's step 8, "when finite"); its control folds every step that is a number.
//! - `no_usable_step_sentinel_counts_skipped`: a trajectory of non-finite steps alone reports the sentinel with their
//!   count, at f64 and f32, an all-overflow f32 trajectory among them; its control is a sentinel with no count.
//! - `dt_max_skipped_count_saturates`: the count of skipped steps stops at `u32::MAX`; its control wraps.

use kernel::driver::advance::{Advance, AdvanceParams, AdvanceReal, Advanced, Cadence};
use kernel::occupant::euler::Euler;
use kernel::occupant::kdk::Kdk;
use kernel::occupant::rk4::Rk4;
use kernel::occupant::yoshida4::Yoshida4;
use kernel::occupant::yoshida6::Yoshida6;
use kernel::occupant::{
    CapabilityProfile, DebugOccupant, Geom, Occupant, Selection, State, Stepper,
};
use kernel::real::IeeeBits;
use kernel::regularisation::dt_max::{DtMax, DtMaxReport};
use kernel::regularisation::pairs::{
    Choice, HeggieTime, LogHMode, Pair, PairTable, Status, HEGGIE_KDK_WARNING, STEPPERS,
};
use kernel::regularisation::{Composed, Kind, NoRegularisation, Regularisation};
use validation::negative_control;

// ── Part 2b's table, transcribed ───────────────────────────────────────────────────────────────────────────────

/// The five steppers in the table's column order: Euler (debug), KDK, Yoshida-4, Yoshida-6, RK4.
const COLUMNS: [Selection; 5] = [
    Selection::Debug(DebugOccupant::Euler),
    Selection::Production(Occupant::Kdk),
    Selection::Production(Occupant::Yoshida4),
    Selection::Production(Occupant::Yoshida6),
    Selection::Production(Occupant::Rk4),
];

/// The six rows in the table's order.
const ROWS: [Choice; 6] = [
    Choice::None,
    Choice::AarsethZare,
    Choice::Heggie(HeggieTime::Eq20),
    Choice::Heggie(HeggieTime::Eq22),
    Choice::LogH(LogHMode::LogH),
    Choice::LogH(LogHMode::Ttl),
];

/// Part 2b's table, row by row: `-` not measured, `G` measured good, `B` measured bad.
const PART_2B: [[char; 5]; 6] = [
    ['-', '-', '-', '-', '-'],
    ['B', 'B', 'B', 'B', 'B'],
    ['B', 'B', 'B', 'B', 'G'],
    ['B', 'B', 'B', 'B', 'G'],
    ['B', 'G', 'G', 'G', 'G'],
    ['B', 'G', 'G', 'G', 'G'],
];

/// The warning Part 2b's note 2 gives Heggie × KDK.
const WARNING: &str = "Heggie's Hamiltonian is not separable, so a leapfrog step is first order here and can diverge \
                       (figure-eight: order about 1, diverged within 100 orbits).";

/// The warning Part 2b's note 5 gives Heggie × Yoshida-4 and × Yoshida-6.
const HEGGIE_YOSHIDA: &str = "Heggie's Hamiltonian is not separable, so a Yoshida step, a sequence of leapfrog steps, \
                              is first order here and can diverge (figure-eight: order about 1, the energy error \
                              past 1e-2 within a tenth of an orbit).";

/// The warning Part 2b's note 6 gives Aarseth–Zare × KDK, × Yoshida-4 and × Yoshida-6.
const AZ_LEAPFROG: &str = "Aarseth–Zare's Hamiltonian is not separable, so a leapfrog or Yoshida step is first order \
                           here and can diverge (figure-eight, reference body held: order about 1, the energy error \
                           past 1e-2 within a quarter of an orbit).";

/// The warning Part 2b's note 1 gives Aarseth–Zare × RK4.
const AZ_RK4: &str = "With its reference body held and its step fixed, Aarseth–Zare × RK4 loses the figure-eight at \
                      128 steps an orbit (fourth order; the energy error past 1e-2 at orbit 14, not finite by 100). \
                      It holds 100 orbits at 512 steps an orbit, and at 128 with the reference body re-chosen after \
                      every step; the occupant re-chooses it at every sync boundary and controls its step, which this \
                      did not measure.";

/// The warning Part 2b's note 7 gives Euler under every regularisation.
const EULER_BAD: &str = "Explicit Euler is first order and its energy error grows without bound (figure-eight, fixed \
                         fictitious step: order about 1, the energy error past 1e-2 within a fifth of an orbit).";

/// The warning Part 2b gives the measured-bad cell at `(row, column)`.
fn part_2b_warning(row: usize, column: usize) -> &'static str {
    match (row, column) {
        (_, 0) => EULER_BAD,
        (1, 4) => AZ_RK4,
        (1, _) => AZ_LEAPFROG,
        (_, 1) => WARNING,
        _ => HEGGIE_YOSHIDA,
    }
}

/// The warning Part 2b's note 4 gives Heggie × the generalised leapfrog.
const NOTE_4: &str =
    "does not keep Heggie's Eq. (9); the energy breaks once its residual reaches ~2e-2";

/// Every pair: `(row, column, regularisation, stepper)`.
fn pairs() -> impl Iterator<Item = (usize, usize, Choice, Selection)> {
    ROWS.into_iter().enumerate().flat_map(|(i, c)| {
        COLUMNS
            .into_iter()
            .enumerate()
            .map(move |(j, s)| (i, j, c, s))
    })
}

// ── Selection ──────────────────────────────────────────────────────────────────────────────────────────────────

/// Checks that `select` gives every pair, as asked.
fn check_selects(select: impl Fn(Selection, Choice) -> Option<Pair>) {
    for (_, _, c, s) in pairs() {
        let pair = select(s, c).unwrap_or_else(|| panic!("{s:?} × {c:?} cannot be selected"));
        assert_eq!(
            (pair.stepper, pair.regularisation),
            (s, c),
            "the pair selected is not the pair asked for"
        );
    }
}

#[test]
fn regularisation_compose_selects() {
    assert_eq!(STEPPERS, COLUMNS, "the steppers, in the table's order");
    assert_eq!(Choice::ALL, ROWS, "the rows, in the table's order");
    assert_eq!(
        Kind::ALL,
        [Kind::None, Kind::AarsethZare, Kind::Heggie, Kind::LogH],
        "Part 2b's four kinds"
    );
    assert_eq!(
        ROWS.map(Choice::kind),
        [
            Kind::None,
            Kind::AarsethZare,
            Kind::Heggie,
            Kind::Heggie,
            Kind::LogH,
            Kind::LogH
        ],
        "each row's regularisation"
    );
    assert_eq!(NoRegularisation::KIND, Kind::None, "`none` is built");
    check_selects(|s, c| Some(Pair::select(s, c)));
}

negative_control!(
    regularisation_compose_selects,
    "a selection that blocks the measured-bad pairs",
    expected = "cannot be selected",
    check_selects(|s, c| {
        let pair = Pair::select(s, c);
        pair.warning(&PairTable::part_2b())
            .is_none()
            .then_some(pair)
    })
);

// ── The table's cells and warnings ─────────────────────────────────────────────────────────────────────────────

/// Checks `table` against Part 2b's: each cell's status, the contract's warning on each measured-bad pair and none on
/// any other.
fn check_warnings(table: &PairTable) {
    for (i, j, c, s) in pairs() {
        let pair = Pair::select(s, c);
        let status = pair.status(table);
        let warning = pair.warning(table);
        assert_eq!(status, table.cell(s, c), "a pair's status is its cell's");
        match PART_2B[i][j] {
            'B' => {
                assert!(
                    matches!(status, Status::MeasuredBad { .. }),
                    "{s:?} × {c:?} is measured bad in Part 2b, not {status:?}"
                );
                assert!(
                    warning.is_some_and(|w| !w.is_empty()),
                    "{s:?} × {c:?} is measured bad but carries no warning"
                );
                assert_eq!(
                    warning,
                    Some(part_2b_warning(i, j)),
                    "the warning is Part 2b's"
                );
            }
            mark => {
                let want = if mark == 'G' {
                    Status::MeasuredGood
                } else {
                    Status::NotMeasured
                };
                assert_eq!(status, want, "{s:?} × {c:?}'s status is not Part 2b's");
                assert_eq!(
                    warning, None,
                    "{s:?} × {c:?} carries a warning unmeasured bad"
                );
            }
        }
    }
}

#[test]
fn regularisation_compose_warnings() {
    assert_eq!(HEGGIE_KDK_WARNING, WARNING, "the shipped warning");
    let bad = PART_2B.iter().flatten().filter(|&&m| m == 'B').count();
    let good = PART_2B.iter().flatten().filter(|&&m| m == 'G').count();
    assert_eq!(
        (bad, good),
        (15, 10),
        "the 25 regularised cells are each measured"
    );
    check_warnings(&PairTable::part_2b());
}

negative_control!(
    regularisation_compose_warnings,
    "Heggie (Eq. 22) × KDK measured bad with an empty warning",
    expected = "is measured bad but carries no warning",
    check_warnings(&PairTable::part_2b().with(
        COLUMNS[1],
        ROWS[3],
        Status::MeasuredBad { warning: "" }
    ))
);

// ── Note 4, and the warning under the time transformation in force ─────────────────────────────────────────────

/// Checks that `table` carries note 4's warning, Heggie × the generalised leapfrog measured bad: a pair of a stepper
/// that is not built, kept as the design's measurement.
fn check_note_4(table: &PairTable) {
    assert_eq!(
        table.generalised_leapfrog(),
        Status::MeasuredBad { warning: NOTE_4 },
        "note 4's warning is not in the table"
    );
}

#[test]
fn regularisation_compose_note_4() {
    check_note_4(&PairTable::part_2b());
    assert_eq!(
        PairTable::not_measured().generalised_leapfrog(),
        Status::NotMeasured
    );
    // Every cell states what was measured, or why nothing was.
    let table = PairTable::part_2b();
    for (_, _, c, s) in pairs() {
        assert!(
            !table.evidence(s, c).is_empty(),
            "{s:?} × {c:?} has no evidence line"
        );
    }
}

negative_control!(
    regularisation_compose_note_4,
    "a table without note 4",
    expected = "note 4's warning is not in the table",
    check_note_4(&PairTable::part_2b().with_generalised_leapfrog(Status::NotMeasured))
);

/// Checks, on a synthetic table whose Heggie Eq. 20 and Eq. 22 cells differ for one pair (and logH's two modes for
/// another), that the warning `lookup` shows follows the time transformation selected: Eq. 20, then Eq. 22.
fn check_follows(lookup: impl Fn(&PairTable, Selection, Choice) -> Option<&'static str>) {
    let (kdk, rk4) = (COLUMNS[1], COLUMNS[4]);
    let table = PairTable::not_measured()
        .with(kdk, ROWS[2], Status::MeasuredBad { warning: "Eq. 20" })
        .with(kdk, ROWS[3], Status::MeasuredGood)
        .with(rk4, ROWS[4], Status::MeasuredGood)
        .with(rk4, ROWS[5], Status::MeasuredBad { warning: "TTL" });
    for (stepper, choice, want) in [
        (kdk, ROWS[2], Some("Eq. 20")),
        (kdk, ROWS[3], None),
        (rk4, ROWS[4], None),
        (rk4, ROWS[5], Some("TTL")),
    ] {
        assert_eq!(
            lookup(&table, stepper, choice),
            want,
            "the warning of {stepper:?} × {choice:?} does not follow the time transformation selected"
        );
    }
}

#[test]
fn regularisation_compose_time_transformation() {
    check_follows(|table, s, c| Pair::select(s, c).warning(table));
}

negative_control!(
    regularisation_compose_time_transformation,
    "a lookup keyed on the pair alone: the regularisation's first row, whatever the time transformation",
    expected = "does not follow the time transformation selected",
    check_follows(|table, s, c| {
        let first = ROWS
            .into_iter()
            .find(|r| r.kind() == c.kind())
            .expect("every kind has a row");
        Pair::select(s, first).warning(table)
    })
);

/// A distinct warning per cell.
const LABELS: [[&str; 5]; 6] = [
    ["00", "01", "02", "03", "04"],
    ["10", "11", "12", "13", "14"],
    ["20", "21", "22", "23", "24"],
    ["30", "31", "32", "33", "34"],
    ["40", "41", "42", "43", "44"],
    ["50", "51", "52", "53", "54"],
];

/// The table with every cell but `skip` written with its label.
fn labelled(skip: Option<(usize, usize)>) -> PairTable {
    pairs().filter(|&(i, j, _, _)| skip != Some((i, j))).fold(
        PairTable::not_measured(),
        |t, (i, j, c, s)| {
            t.with(
                s,
                c,
                Status::MeasuredBad {
                    warning: LABELS[i][j],
                },
            )
        },
    )
}

/// Checks that every cell of `table` holds its own label.
fn check_cells(table: &PairTable) {
    for (i, j, c, s) in pairs() {
        assert_eq!(
            table.cell(s, c).warning(),
            Some(LABELS[i][j]),
            "the cell of {s:?} × {c:?} is not its own"
        );
    }
}

#[test]
fn regularisation_compose_cells() {
    for (_, _, c, s) in pairs() {
        assert_eq!(
            PairTable::not_measured().cell(s, c),
            Status::NotMeasured,
            "an empty table's cell"
        );
    }
    assert_eq!(Status::NotMeasured.warning(), None);
    assert_eq!(Status::MeasuredGood.warning(), None);
    check_cells(&labelled(None));
}

negative_control!(
    regularisation_compose_cells,
    "a table with the logH (TTL) × Yoshida-6 cell unwritten",
    expected = "is not its own",
    check_cells(&labelled(Some((5, 3))))
);

// ── `none` runs ────────────────────────────────────────────────────────────────────────────────────────────────

/// A precision the tests run at.
trait P: AdvanceReal + Into<f64> {
    fn of(x: f64) -> Self;
}

impl P for f32 {
    fn of(x: f64) -> f32 {
        x as f32
    }
}

impl P for f64 {
    fn of(x: f64) -> f64 {
        x
    }
}

/// A cadence that counts its calls.
#[derive(Default)]
struct Counting {
    calls: u32,
}

impl<R> Cadence<R> for Counting {
    fn after_step(&mut self, _state: &mut State<R>, _geom: &mut Geom<R>) {
        self.calls += 1;
    }
    fn done(&self) -> bool {
        false
    }
}

/// Three bodies of masses 3, 4, 5 on Burrau's triangle, with momenta summing to zero.
fn fixture<R: P>() -> (State<R>, Geom<R>) {
    let v = |a: [[f64; 2]; 3]| a.map(|x| x.map(R::of));
    let m = [3.0, 4.0, 5.0].map(R::of);
    let r = v([[1.0, 3.0], [-2.0, -1.0], [1.0, -1.0]]);
    let p = v([[0.3, -0.1], [-0.2, 0.4], [-0.1, -0.3]]);
    (State { m, r, p }, Geom::new(&m, &r))
}

/// `A`'s `ADVANCE` over two macro-steps at `N_sub = 3`, with the cadence's calls.
fn run<A: Advance, R: P>() -> (Advanced<R>, u32) {
    let (s0, g0) = fixture::<R>();
    let params = AdvanceParams {
        dt_macro: R::of(1e-2),
        n_sub: 3,
    };
    let mut cadence = Counting::default();
    let out = A::advance(&s0, &g0, 5, 7, &params, &mut cadence);
    (out, cadence.calls)
}

/// The bits of a state's positions and momenta.
fn bits<R: P>(s: &State<R>) -> Vec<u64> {
    s.r.iter()
        .chain(s.p.iter())
        .flatten()
        .map(|&x| Into::<f64>::into(x).to_bits())
        .collect()
}

/// Checks that the occupant `A` runs and that its `ADVANCE` is the stepper `S`'s own, bit for bit.
fn check_runs<A: Advance, S: Stepper, R: P>(name: &str) {
    let (got, calls) = run::<A, R>();
    let (want, _) = run::<S, R>();
    assert_eq!(got.substeps, 6, "{name}: two macro-steps at N_sub = 3");
    assert_eq!(calls, 6, "{name}: the cadence is called once per step");
    assert_ne!(
        bits(&got.state),
        bits(&fixture::<R>().0),
        "{name}: the state did not move"
    );
    assert_eq!(
        bits(&got.state),
        bits(&want.state),
        "{name} ({}): the composed ADVANCE is not the stepper's own",
        R::NAME
    );
    assert_eq!(got, want, "{name}: the whole answer");
}

/// Runs `$f::<Stepper, …>(name)` for each of the five steppers.
macro_rules! each_stepper {
    ($f:ident $(, $t:ty)*) => {{
        $f::<Euler $(, $t)*>("Euler");
        $f::<Kdk $(, $t)*>("KDK");
        $f::<Yoshida4 $(, $t)*>("Yoshida-4");
        $f::<Yoshida6 $(, $t)*>("Yoshida-6");
        $f::<Rk4 $(, $t)*>("RK4");
    }};
}

fn none_runs<S: Stepper, R: P>(name: &str) {
    check_runs::<Composed<S, NoRegularisation>, S, R>(name);
}

#[test]
fn regularisation_compose_none_runs() {
    each_stepper!(none_runs, f64);
    each_stepper!(none_runs, f32);
}

negative_control!(
    regularisation_compose_none_runs,
    "RK4 × none compared with KDK's own ADVANCE",
    expected = "the composed ADVANCE is not the stepper's own",
    check_runs::<Composed<Rk4, NoRegularisation>, Kdk, f64>("control")
);

// ── owns_time_mapping ──────────────────────────────────────────────────────────────────────────────────────────

/// A stand-in regularisation of kind `$kind` whose own profile says `owns_time_mapping` `$owns`: the stepper's march
/// and the stepper's profile otherwise.
macro_rules! stub {
    ($name:ident, $kind:expr, $owns:expr) => {
        struct $name;

        impl Regularisation for $name {
            const KIND: Kind = $kind;

            fn profile<S: Stepper>() -> CapabilityProfile {
                CapabilityProfile {
                    owns_time_mapping: $owns,
                    ..S::profile()
                }
            }

            fn advance<S: Stepper, R: AdvanceReal, C: Cadence<R>>(
                state: &State<R>,
                geom: &Geom<R>,
                t_now: u32,
                t_target: u32,
                params: &AdvanceParams<R>,
                cadence: &mut C,
            ) -> Advanced<R> {
                <S as Advance>::advance(state, geom, t_now, t_target, params, cadence)
            }
        }
    };
}

stub!(AzStub, Kind::AarsethZare, false);
stub!(HeggieStub, Kind::Heggie, false);
stub!(LogHStub, Kind::LogH, false);
// `none`'s kind with a profile that claims the time mapping.
stub!(ClaimingNone, Kind::None, true);

/// Checks the flag `owns` reported for a pair under a regularisation of `kind`.
fn check_owns(who: &str, kind: Kind, owns: bool) {
    assert_eq!(
        owns,
        kind != Kind::None,
        "{who}: owns_time_mapping is not (regularisation != none)"
    );
}

/// Checks the composed profile of `S` under `G`: the flag, and every other field the pair's.
fn composed_owns<S: Stepper, G: Regularisation>(name: &str) {
    let profile = Composed::<S, G>::profile();
    check_owns(name, G::KIND, profile.owns_time_mapping);
    assert_eq!(
        profile,
        CapabilityProfile {
            owns_time_mapping: G::KIND != Kind::None,
            ..G::profile::<S>()
        },
        "{name}: the rest of the profile is the pair's"
    );
}

#[test]
fn owns_time_mapping_composed() {
    for kind in Kind::ALL {
        check_owns("the kind", kind, kind.owns_time_mapping());
    }
    for (_, _, c, s) in pairs() {
        let pair = Pair::select(s, c);
        check_owns(
            &format!("{s:?} × {c:?}"),
            c.kind(),
            pair.owns_time_mapping(),
        );
    }
    each_stepper!(composed_owns, NoRegularisation);
    each_stepper!(composed_owns, AzStub);
    each_stepper!(composed_owns, HeggieStub);
    each_stepper!(composed_owns, LogHStub);
    each_stepper!(composed_owns, ClaimingNone);
    assert_eq!(
        Composed::<Yoshida4, NoRegularisation>::profile(),
        Yoshida4::profile(),
        "a stepper under `none` keeps its own profile"
    );
}

negative_control!(
    owns_time_mapping_composed,
    "a Heggie pair reporting its stepper's flag",
    expected = "owns_time_mapping is not (regularisation != none)",
    check_owns(
        "control",
        HeggieStub::KIND,
        HeggieStub::profile::<Kdk>().owns_time_mapping
    )
);

// ── dt_max ─────────────────────────────────────────────────────────────────────────────────────────────────────

/// The diagnostic's fold of `steps`.
fn dt_max<R: IeeeBits>(steps: &[R]) -> DtMaxReport<R> {
    steps
        .iter()
        .fold(DtMax::new(), |d, &dt| d.observe(dt))
        .report()
}

/// The diagnostic's fold of `steps` at f32, each step rounded to f32 first and the report widened back.
fn dt_max_at_f32(steps: &[f64]) -> DtMaxReport<f64> {
    let steps: Vec<f32> = steps.iter().map(|&dt| dt as f32).collect();
    match dt_max(&steps) {
        DtMaxReport::NoUsableStep { skipped } => DtMaxReport::NoUsableStep { skipped },
        DtMaxReport::Largest { dt_max, skipped } => DtMaxReport::Largest {
            dt_max: f64::from(dt_max),
            skipped,
        },
    }
}

/// A fold written apart from the kernel's, for the controls: the largest of the steps `usable` passes, seeded from
/// the first, with the others counted where `counted`.
#[cfg(feature = "controls")]
fn model(steps: &[f64], usable: impl Fn(f64) -> bool, counted: bool) -> DtMaxReport<f64> {
    let kept: Vec<f64> = steps.iter().copied().filter(|&dt| usable(dt)).collect();
    let skipped = if counted {
        u32::try_from(steps.len() - kept.len()).expect("a short fixture")
    } else {
        0
    };
    match kept.split_first() {
        None => DtMaxReport::NoUsableStep { skipped },
        Some((&first, rest)) => DtMaxReport::Largest {
            dt_max: rest.iter().copied().fold(first, f64::max),
            skipped,
        },
    }
}

/// `Largest { dt_max, skipped }`.
fn largest(dt_max: f64, skipped: u32) -> DtMaxReport<f64> {
    DtMaxReport::Largest { dt_max, skipped }
}

/// The overflowed physical step the diagnostic was built to catch (pitfalls §9).
const OVERFLOW: f64 = 2.209e128;

/// Checks a largest-step fold over f64 steps.
fn check_dt_max(fold: impl Fn(&[f64]) -> DtMaxReport<f64>) {
    let nan = f64::NAN;
    for (unusable, skipped) in [(&[][..], 0), (&[nan], 1), (&[nan, -nan, nan], 3)] {
        assert_eq!(
            fold(unusable),
            DtMaxReport::NoUsableStep { skipped },
            "no usable step must be the sentinel ({unusable:?})"
        );
    }
    assert_eq!(fold(&[nan, 0.0, nan]), largest(0.0, 2));
    assert_eq!(
        fold(&[1e-3, OVERFLOW, 1e-3, nan]),
        largest(OVERFLOW, 1),
        "the overflow case is reported"
    );
    assert_eq!(fold(&[1.0, 3.0, 2.0]), largest(3.0, 0));
    assert_eq!(fold(&[3.0, 1.0]), largest(3.0, 0));
    assert_eq!(
        fold(&[-3.0, -1.0, -2.0]),
        largest(-1.0, 0),
        "the fold is reseeded from the first usable step"
    );
    // An equal step does not replace the maximum: `−0.0`, then `+0.0`, stays `−0.0`.
    match fold(&[-0.0, 0.0]) {
        DtMaxReport::Largest { dt_max, skipped } => {
            assert_eq!(dt_max.to_bits(), (-0.0f64).to_bits(), "an equal step");
            assert_eq!(skipped, 0);
        }
        DtMaxReport::NoUsableStep { .. } => panic!("a zero step is usable"),
    }
}

#[test]
fn no_usable_step_sentinel() {
    check_dt_max(dt_max::<f64>);
    assert_eq!(
        DtMax::<f64>::default().report(),
        DtMaxReport::NoUsableStep { skipped: 0 }
    );
    assert_eq!(
        dt_max(&[0.0f64]),
        largest(0.0, 0),
        "a step of zero is not `no usable step`"
    );
    // At f32 the overflow is `+∞`: skipped and counted, never the maximum.
    assert_eq!(dt_max::<f32>(&[]), DtMaxReport::NoUsableStep { skipped: 0 });
    assert_eq!(
        dt_max(&[f32::NAN, f32::NAN]),
        DtMaxReport::NoUsableStep { skipped: 2 }
    );
    assert_eq!(
        dt_max(&[1e-3f32, OVERFLOW as f32, f32::NAN]),
        DtMaxReport::Largest {
            dt_max: 1e-3f32,
            skipped: 2
        }
    );
    assert_eq!(
        dt_max(&[-2.0f32, -5.0]),
        DtMaxReport::Largest {
            dt_max: -2.0f32,
            skipped: 0
        }
    );
    assert_eq!(
        dt_max(&[0.0f32]),
        DtMaxReport::Largest {
            dt_max: 0.0f32,
            skipped: 0
        }
    );
}

negative_control!(
    no_usable_step_sentinel,
    "the fold from 0.0, which reports an all-unusable trajectory's largest step as zero",
    expected = "no usable step must be the sentinel",
    check_dt_max(|steps| largest(steps.iter().copied().fold(0.0, f64::max), 0))
);

/// Checks that a fold skips and counts a NaN among finite steps. The steps are exact at f32.
fn check_nan_counted(fold: impl Fn(&[f64]) -> DtMaxReport<f64>) {
    let nan = f64::NAN;
    let m = "a skipped NaN must be counted";
    assert_eq!(fold(&[0.5]), largest(0.5, 0), "{m}");
    assert_eq!(fold(&[0.5, nan]), largest(0.5, 1), "{m}");
    assert_ne!(fold(&[0.5, nan]), fold(&[0.5]), "{m}");
    assert_eq!(fold(&[nan, 0.5]), largest(0.5, 1), "{m}");
    assert_eq!(fold(&[0.25, nan, 2.0, -nan, 0.5]), largest(2.0, 2), "{m}");
    assert_eq!(fold(&[nan, -4.0, nan, nan]), largest(-4.0, 3), "{m}");
}

#[test]
fn dt_max_skipped_nan_is_counted() {
    check_nan_counted(dt_max::<f64>);
    check_nan_counted(dt_max_at_f32);
}

negative_control!(
    dt_max_skipped_nan_is_counted,
    "a fold that drops a NaN step and leaves no trace of it",
    expected = "a skipped NaN must be counted",
    check_nan_counted(|steps| model(steps, |dt| !dt.is_nan(), false))
);

/// Checks that a fold skips and counts `+∞` and `−∞` among finite steps. The steps are exact at f32.
fn check_infinity_counted(fold: impl Fn(&[f64]) -> DtMaxReport<f64>) {
    let (pos, neg) = (f64::INFINITY, f64::NEG_INFINITY);
    let m = "an infinite step must be skipped and counted";
    assert_eq!(fold(&[1.0, pos, 2.0]), largest(2.0, 1), "{m}");
    assert_eq!(fold(&[pos, 1.0]), largest(1.0, 1), "{m}");
    assert_eq!(fold(&[1.0, pos]), largest(1.0, 1), "{m}");
    assert_eq!(fold(&[neg, -3.0]), largest(-3.0, 1), "{m}");
    assert_eq!(fold(&[-3.0, neg]), largest(-3.0, 1), "{m}");
    assert_eq!(fold(&[2.0, neg, 1.0]), largest(2.0, 1), "{m}");
    assert_eq!(fold(&[pos, neg, 0.5, pos]), largest(0.5, 3), "{m}");
    assert_ne!(fold(&[1.0, pos]), fold(&[1.0]), "{m}");
    assert_ne!(fold(&[1.0, neg]), fold(&[1.0]), "{m}");
    // The largest finite step is finite, so usable, at each width.
    assert_eq!(
        fold(&[f64::from(f32::MAX), pos]),
        largest(f64::from(f32::MAX), 1),
        "{m}"
    );
    assert_eq!(
        fold(&[f64::from(f32::MIN), neg]),
        largest(f64::from(f32::MIN), 1),
        "{m}"
    );
}

#[test]
fn dt_max_skipped_infinity_is_counted() {
    check_infinity_counted(dt_max::<f64>);
    check_infinity_counted(dt_max_at_f32);
    assert_eq!(dt_max(&[f64::MAX, f64::INFINITY]), largest(f64::MAX, 1));
    assert_eq!(dt_max(&[f64::MIN, f64::NEG_INFINITY]), largest(f64::MIN, 1));
}

negative_control!(
    dt_max_skipped_infinity_is_counted,
    "the fold of every step that is a number, which reports an infinite step as the largest",
    expected = "an infinite step must be skipped and counted",
    check_infinity_counted(|steps| model(steps, |dt| !dt.is_nan(), true))
);

/// Checks that a fold of non-finite steps alone reports the sentinel with their count.
fn check_sentinel_count(fold: impl Fn(&[f64]) -> DtMaxReport<f64>) {
    let (nan, pos, neg) = (f64::NAN, f64::INFINITY, f64::NEG_INFINITY);
    let m = "the sentinel must carry the count of skipped steps";
    let sentinel = |skipped| DtMaxReport::NoUsableStep { skipped };
    assert_eq!(fold(&[]), sentinel(0), "{m}");
    assert_eq!(fold(&[pos]), sentinel(1), "{m}");
    assert_eq!(fold(&[neg]), sentinel(1), "{m}");
    assert_eq!(fold(&[nan, pos, neg]), sentinel(3), "{m}");
    assert_eq!(fold(&[neg, neg, pos, nan, nan]), sentinel(5), "{m}");
    assert_ne!(fold(&[nan]), fold(&[]), "{m}");
}

#[test]
fn no_usable_step_sentinel_counts_skipped() {
    check_sentinel_count(dt_max::<f64>);
    check_sentinel_count(dt_max_at_f32);
    // At f32 every `2.209e128` step is `+∞`: the all-overflow trajectory is the sentinel, with its count, where at
    // f64 the same steps report the overflow itself.
    assert_eq!(
        dt_max_at_f32(&[OVERFLOW, OVERFLOW, OVERFLOW]),
        DtMaxReport::NoUsableStep { skipped: 3 }
    );
    assert_eq!(
        dt_max(&[OVERFLOW, OVERFLOW, OVERFLOW]),
        largest(OVERFLOW, 0)
    );
}

negative_control!(
    no_usable_step_sentinel_counts_skipped,
    "a sentinel that says nothing of the steps skipped",
    expected = "the sentinel must carry the count of skipped steps",
    check_sentinel_count(|steps| model(steps, f64::is_finite, false))
);

/// Checks a count of skipped steps: `count(already, more)` is the count reported after `already` skipped steps and
/// then `more` non-finite steps observed.
fn check_saturation(count: impl Fn(u32, u32) -> u32) {
    let m = "the count of skipped steps must saturate";
    assert_eq!(count(0, 0), 0, "{m}");
    assert_eq!(count(7, 2), 9, "{m}");
    assert_eq!(count(u32::MAX - 2, 1), u32::MAX - 1, "{m}");
    assert_eq!(count(u32::MAX - 1, 1), u32::MAX, "{m}");
    assert_eq!(count(u32::MAX - 1, 2), u32::MAX, "{m}");
    assert_eq!(count(u32::MAX, 3), u32::MAX, "{m}");
}

/// The kernel's count: `already` steps skipped, then `more` steps observed, NaN and `±∞` in turn, around a finite one.
fn skipped_count<R: IeeeBits + From<f32>>(already: u32, more: u32) -> u32 {
    let non_finite = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY];
    let fold = (0..more).fold(
        DtMax::<R>::new()
            .observe(<R as From<f32>>::from(1.0))
            .skipping(already),
        |d, i| d.observe(<R as From<f32>>::from(non_finite[i as usize % 3])),
    );
    match fold.report() {
        DtMaxReport::Largest { skipped, .. } => skipped,
        DtMaxReport::NoUsableStep { .. } => panic!("a finite step was observed"),
    }
}

#[test]
fn dt_max_skipped_count_saturates() {
    check_saturation(skipped_count::<f64>);
    check_saturation(skipped_count::<f32>);
    // `skipping` saturates by itself too, and leaves the largest step alone.
    assert_eq!(
        DtMax::new()
            .observe(2.0f64)
            .skipping(u32::MAX)
            .skipping(u32::MAX)
            .report(),
        largest(2.0, u32::MAX)
    );
    assert_eq!(
        DtMax::<f64>::new().skipping(4).report(),
        DtMaxReport::NoUsableStep { skipped: 4 }
    );
}

negative_control!(
    dt_max_skipped_count_saturates,
    "a count that wraps past its largest value",
    expected = "the count of skipped steps must saturate",
    check_saturation(u32::wrapping_add)
);

/// The regularisation axis, `none`, the pair table and the `dt_max` diagnostic, written from
/// the requirements and the contract text (integrator_contract Part 2a, Part 2b § "Every stepper × regularisation pair
/// runs; …", Part 2b's step 8, Part 2c rule 4 and its `dt_max` definition), not from the implementation:
/// - `dt_max_edges`, `dt_max_property_f64`, `dt_max_property_f32`:
///   the diagnostic against a model written here from Part 2c's definition: a step is usable when its exponent field
///   is not all ones, decided on its bits; every usable step is reported as it stands (zero, negative, subnormal, the
///   largest finite); the first usable step seeds the fold and a later one replaces it only where it compares greater;
///   the non-usable steps are counted; no usable step is the explicit sentinel. Over hand-picked edges and over
///   arbitrary bit patterns (NaN payloads of both signs, `±∞`, subnormals, signed zeros) at f64 and f32.
/// - `no_usable_step_reads_apart_from_zero`: "no usable step" reads apart from a step of zero,
///   `+0.0` or `−0.0`, with or without skipped steps beside it (pitfalls §9).
/// - `overflow_2_209e128`: the `2.209e128` overflow is reported as itself at f64, wherever it
///   falls in the march, and at f32, where it is `+∞`, skipped and counted.
/// - The pair table (`pair_table_part_2b`, `cell_follows_time_transformation`): every pair is
///   selectable; the shipped table is Part 2b's, transcribed here, the measured-bad cells with note 2's warning and the
///   others none; on a synthetic table whose Heggie Eq. 20 and Eq. 22 cells differ for one pair (and logH's two modes),
///   the warning follows the time transformation in force.
/// - `owns_time_mapping`: over every pair, and over the composed types, `owns_time_mapping ==
///   (regularisation != none)`.
/// - `none` (`none_is_the_stepper`): a stepper under `none` is the stepper's own `ADVANCE`, bit for bit, with a
///   cadence that stops the march early and over an empty span, at f64 and f32.
///
/// Each check takes the code under test as a function, so its negative control runs the same check on a faulty
/// one.
mod axis_and_pair_table {
    use kernel::driver::advance::{Advance, AdvanceParams, AdvanceReal, Advanced, Cadence};
    use kernel::occupant::euler::Euler;
    use kernel::occupant::kdk::Kdk;
    use kernel::occupant::rk4::Rk4;
    use kernel::occupant::yoshida4::Yoshida4;
    use kernel::occupant::yoshida6::Yoshida6;
    use kernel::occupant::{
        CapabilityProfile, DebugOccupant, Geom, Occupant, Selection, State, Stepper,
    };
    use kernel::regularisation::dt_max::{DtMax, DtMaxReport};
    use kernel::regularisation::pairs::{Choice, HeggieTime, LogHMode, Pair, PairTable, Status};
    use kernel::regularisation::{Composed, Kind, NoRegularisation, Regularisation};
    use proptest::prelude::*;
    use validation::{negative_control, prop};

    // ── dt_max: the model, from Part 2c ────────────────────────────────────────────────────────────────────────────────

    /// A step as the model sees it: whether its exponent field is all ones (read from the bits), its value widened to f64
    /// (exact and order-preserving from f32, signed zeros kept), and its bits, for comparing the reported value.
    #[derive(Clone, Copy, Debug)]
    struct Step {
        exponent_all_ones: bool,
        value: f64,
        bits: u64,
    }

    fn step64(x: f64) -> Step {
        let b = x.to_bits();
        Step {
            exponent_all_ones: (b >> 52) & 0x7ff == 0x7ff,
            value: x,
            bits: b,
        }
    }

    fn step32(x: f32) -> Step {
        let b = x.to_bits();
        Step {
            exponent_all_ones: (b >> 23) & 0xff == 0xff,
            value: f64::from(x),
            bits: u64::from(b),
        }
    }

    /// Part 2c's `dt_max`: the index of the step reported (`None`: no usable step) and the count of skipped steps.
    fn model(steps: &[Step]) -> (Option<usize>, u32) {
        let mut best: Option<usize> = None;
        let mut skipped = 0u32;
        for (i, s) in steps.iter().enumerate() {
            if s.exponent_all_ones {
                skipped += 1;
            } else {
                match best {
                    None => best = Some(i),
                    Some(k) if s.value > steps[k].value => best = Some(i),
                    Some(_) => {}
                }
            }
        }
        (best, skipped)
    }

    /// A report reduced to `(bits of dt_max, skipped)`, `None` for the sentinel, so signed zeros and payloads compare.
    type Key = (Option<u64>, u32);

    const MSG: &str = "the report is not the contract's dt_max";

    /// Checks that `got` is the model's report of `steps`.
    fn check_report(steps: &[Step], got: Key) {
        let (best, skipped) = model(steps);
        let want: Key = (best.map(|k| steps[k].bits), skipped);
        assert_eq!(got, want, "{MSG}: steps {steps:?}");
    }

    fn key64(r: DtMaxReport<f64>) -> Key {
        match r {
            DtMaxReport::NoUsableStep { skipped } => (None, skipped),
            DtMaxReport::Largest { dt_max, skipped } => (Some(dt_max.to_bits()), skipped),
        }
    }

    fn key32(r: DtMaxReport<f32>) -> Key {
        match r {
            DtMaxReport::NoUsableStep { skipped } => (None, skipped),
            DtMaxReport::Largest { dt_max, skipped } => {
                (Some(u64::from(dt_max.to_bits())), skipped)
            }
        }
    }

    /// The kernel's diagnostic fed `steps` one at a time, in march order.
    fn kernel64(steps: &[f64]) -> Key {
        key64(
            steps
                .iter()
                .fold(DtMax::new(), |d, &x| d.observe(x))
                .report(),
        )
    }

    fn kernel32(steps: &[f32]) -> Key {
        key32(
            steps
                .iter()
                .fold(DtMax::new(), |d, &x| d.observe(x))
                .report(),
        )
    }

    /// The overflowed physical step of pitfalls §9.
    const OVERFLOW: f64 = 2.209e128;

    /// Hand-picked f64 marches: every edge Part 2c names, and the bit patterns at the finite/non-finite border.
    fn edges64() -> Vec<Vec<f64>> {
        let snan = f64::from_bits(0x7ff0_0000_0000_0001);
        let neg_nan = f64::from_bits(0xfff8_0000_0000_0dad);
        let tiny = f64::from_bits(1);
        vec![
            vec![],
            vec![f64::NAN],
            vec![snan, neg_nan, f64::INFINITY, f64::NEG_INFINITY],
            vec![0.0],
            vec![-0.0],
            vec![-0.0, 0.0],
            vec![0.0, -0.0],
            vec![f64::NAN, 0.0, f64::INFINITY],
            vec![-5.0, -3.0, -4.0],
            vec![-3.0, f64::NEG_INFINITY, -4.0],
            vec![tiny],
            vec![-tiny, -0.0, -tiny],
            vec![0.0, tiny, f64::NAN],
            vec![f64::MIN_POSITIVE, tiny],
            vec![f64::MAX, f64::INFINITY],
            vec![f64::INFINITY, f64::MAX],
            vec![-f64::MAX, f64::NEG_INFINITY],
            vec![1e-3, OVERFLOW, 1e-3],
            vec![OVERFLOW],
            vec![snan, OVERFLOW, neg_nan],
            vec![0.5, 0.25, 0.5, 0.125],
            vec![1.0, 2.0, 3.0, 4.0],
            vec![4.0, 3.0, 2.0, 1.0],
        ]
    }

    /// The same edges at f32.
    fn edges32() -> Vec<Vec<f32>> {
        let snan = f32::from_bits(0x7f80_0001);
        let neg_nan = f32::from_bits(0xffc0_0bad);
        let tiny = f32::from_bits(1);
        vec![
            vec![],
            vec![f32::NAN],
            vec![snan, neg_nan, f32::INFINITY, f32::NEG_INFINITY],
            vec![0.0],
            vec![-0.0],
            vec![-0.0, 0.0],
            vec![0.0, -0.0],
            vec![-5.0, -3.0, -4.0],
            vec![tiny, f32::NAN],
            vec![-tiny, -0.0],
            vec![f32::MAX, f32::INFINITY],
            vec![-f32::MAX, f32::NEG_INFINITY],
            vec![1e-3, OVERFLOW as f32, 1e-3],
            vec![OVERFLOW as f32, OVERFLOW as f32],
            vec![4.0, 3.0, 2.0, 1.0],
        ]
    }

    /// Checks a fold over the f64 edges and the f32 edges against the model.
    fn check_edges(fold64: impl Fn(&[f64]) -> Key, fold32: impl Fn(&[f32]) -> Key) {
        for steps in edges64() {
            let model_steps: Vec<Step> = steps.iter().copied().map(step64).collect();
            check_report(&model_steps, fold64(&steps));
        }
        for steps in edges32() {
            let model_steps: Vec<Step> = steps.iter().copied().map(step32).collect();
            check_report(&model_steps, fold32(&steps));
        }
    }

    #[test]
    fn dt_max_edges() {
        // The model's own premises, so a mistake in it cannot pass silently.
        assert!(step64(f64::from_bits(0x7ff0_0000_0000_0001)).exponent_all_ones);
        assert!(!step64(f64::MAX).exponent_all_ones);
        assert!(!step64(f64::from_bits(1)).exponent_all_ones);
        assert!(step32(f32::from_bits(0xffc0_0bad)).exponent_all_ones);
        assert!(!step32(f32::MAX).exponent_all_ones);
        check_edges(kernel64, kernel32);
    }

    // The faulty folds the controls run the same check on.

    /// The fold seeded at `0.0`, `driver.rs`'s, which Part 2c rule 4 forbids.
    #[cfg(feature = "controls")]
    fn seeded_at_zero(steps: &[f64]) -> Key {
        let finite: Vec<f64> = steps.iter().copied().filter(|x| x.is_finite()).collect();
        let skipped = (steps.len() - finite.len()) as u32;
        let m = finite.iter().copied().fold(0.0, f64::max);
        (Some(m.to_bits()), skipped)
    }

    #[cfg(feature = "controls")]
    fn seeded_at_zero32(steps: &[f32]) -> Key {
        let wide: Vec<f64> = steps.iter().map(|&x| f64::from(x)).collect();
        let (m, s) = seeded_at_zero(&wide);
        (
            m.map(|b| u64::from((f64::from_bits(b) as f32).to_bits())),
            s,
        )
    }

    /// A fold that replaces on an equal step (`>=`), which Part 2c's "only where it compares greater" forbids.
    #[cfg(feature = "controls")]
    fn replaces_on_equal(steps: &[f64]) -> Key {
        let mut best: Option<f64> = None;
        let mut skipped = 0;
        for &x in steps {
            if !x.is_finite() {
                skipped += 1;
            } else if best.is_none_or(|b| x >= b) {
                best = Some(x);
            }
        }
        (best.map(f64::to_bits), skipped)
    }

    /// A fold that flushes subnormal steps to zero, where Part 2c reports every finite step as it stands.
    #[cfg(feature = "controls")]
    fn flushes_subnormals(steps: &[f64]) -> Key {
        let flushed: Vec<f64> = steps
            .iter()
            .map(|&x| if x.is_subnormal() { 0.0 } else { x })
            .collect();
        kernel64(&flushed)
    }

    /// A fold that takes `±∞` as usable, skipping NaN alone.
    #[cfg(feature = "controls")]
    fn infinity_usable(steps: &[f64]) -> Key {
        let mut best: Option<f64> = None;
        let mut skipped = 0;
        for &x in steps {
            if x.is_nan() {
                skipped += 1;
            } else if best.is_none_or(|b| x > b) {
                best = Some(x);
            }
        }
        (best.map(f64::to_bits), skipped)
    }

    negative_control!(
        dt_max_edges,
        "the fold seeded at 0.0 (Part 2c rule 4)",
        expected = "the report is not the contract's dt_max",
        check_edges(seeded_at_zero, seeded_at_zero32)
    );

    #[cfg(feature = "controls")]
    mod equal_replaces {
        use super::*;
        negative_control!(
            dt_max_edges,
            "a fold that replaces the maximum on an equal step",
            expected = "the report is not the contract's dt_max",
            check_edges(replaces_on_equal, kernel32)
        );
    }

    #[cfg(feature = "controls")]
    mod subnormals_flushed {
        use super::*;
        negative_control!(
            dt_max_edges,
            "a fold that flushes subnormal steps to zero",
            expected = "the report is not the contract's dt_max",
            check_edges(flushes_subnormals, kernel32)
        );
    }

    #[cfg(feature = "controls")]
    mod infinity_kept {
        use super::*;
        negative_control!(
            dt_max_edges,
            "a fold that takes an infinite step as usable",
            expected = "the report is not the contract's dt_max",
            check_edges(infinity_usable, kernel32)
        );
    }

    /// Arbitrary f64 steps, weighted towards the border: any bit pattern, any NaN payload of either sign, `±∞`, signed
    /// zeros, subnormals, and `2.209e128`.
    fn any_step64() -> impl Strategy<Value = f64> {
        prop_oneof![
            4 => any::<u64>().prop_map(f64::from_bits),
            2 => (any::<bool>(), 1u64..(1 << 52)).prop_map(|(s, f)| {
                f64::from_bits((u64::from(s) << 63) | (0x7ff << 52) | f)
            }),
            1 => Just(f64::INFINITY),
            1 => Just(f64::NEG_INFINITY),
            1 => Just(0.0),
            1 => Just(-0.0),
            1 => (any::<bool>(), 1u64..(1 << 52)).prop_map(|(s, f)| f64::from_bits((u64::from(s) << 63) | f)),
            1 => Just(OVERFLOW),
            2 => -1e3f64..1e3,
        ]
    }

    fn any_step32() -> impl Strategy<Value = f32> {
        prop_oneof![
            4 => any::<u32>().prop_map(f32::from_bits),
            2 => (any::<bool>(), 1u32..(1 << 23)).prop_map(|(s, f)| {
                f32::from_bits((u32::from(s) << 31) | (0xff << 23) | f)
            }),
            1 => Just(f32::INFINITY),
            1 => Just(f32::NEG_INFINITY),
            1 => Just(0.0f32),
            1 => Just(-0.0f32),
            1 => (any::<bool>(), 1u32..(1 << 23)).prop_map(|(s, f)| f32::from_bits((u32::from(s) << 31) | f)),
            2 => -1e3f32..1e3,
        ]
    }

    /// Checks a fold over arbitrary f64 marches against the model, and that reversing a march leaves the value reported.
    fn check_property64(fold: impl Fn(&[f64]) -> Key) {
        prop::run(&proptest::collection::vec(any_step64(), 0..48), |steps| {
            let model_steps: Vec<Step> = steps.iter().copied().map(step64).collect();
            let (best, skipped) = model(&model_steps);
            let want: Key = (best.map(|k| model_steps[k].bits), skipped);
            prop_assert_eq!(fold(&steps), want, "{}", MSG);
            // Feeding the steps in reverse changes at most which of two equal zeros is reported, never the value.
            let rev: Vec<f64> = steps.iter().rev().copied().collect();
            let (a, b) = (fold(&steps), fold(&rev));
            prop_assert_eq!(a.1, b.1);
            prop_assert_eq!(a.0.map(f64::from_bits), b.0.map(f64::from_bits));
            Ok(())
        });
    }

    /// Checks a fold over arbitrary f32 marches against the model.
    fn check_property32(fold: impl Fn(&[f32]) -> Key) {
        prop::run(&proptest::collection::vec(any_step32(), 0..48), |steps| {
            let model_steps: Vec<Step> = steps.iter().copied().map(step32).collect();
            let (best, skipped) = model(&model_steps);
            let want: Key = (best.map(|k| model_steps[k].bits), skipped);
            prop_assert_eq!(fold(&steps), want, "{}", MSG);
            Ok(())
        });
    }

    #[test]
    fn dt_max_property_f64() {
        check_property64(kernel64);
    }

    #[test]
    fn dt_max_property_f32() {
        check_property32(kernel32);
    }

    /// A fold seeded by the march's first step whether or not it is usable (a NaN or `±∞` first step seeds it, uncounted),
    /// where Part 2c seeds from the first usable step.
    #[cfg(feature = "controls")]
    fn seeded_by_first_step(steps: &[f64]) -> Key {
        let mut best: Option<f64> = None;
        let mut skipped = 0;
        for &x in steps {
            match best {
                None => best = Some(x),
                Some(_) if !x.is_finite() => skipped += 1,
                Some(b) if x > b => best = Some(x),
                Some(_) => {}
            }
        }
        (best.map(f64::to_bits), skipped)
    }

    /// A fold that skips a NaN with its sign bit set without counting it, where Part 2c counts every non-usable step.
    #[cfg(feature = "controls")]
    fn negative_nan_uncounted(steps: &[f32]) -> Key {
        let kept: Vec<f32> = steps
            .iter()
            .copied()
            .filter(|x| !(x.is_nan() && x.is_sign_negative()))
            .collect();
        kernel32(&kept)
    }

    negative_control!(
        dt_max_property_f64,
        "a fold seeded by the first step even when it is not usable",
        expected = "the report is not the contract's dt_max",
        check_property64(seeded_by_first_step)
    );

    negative_control!(
        dt_max_property_f32,
        "a fold that skips a negative NaN without counting it",
        expected = "the report is not the contract's dt_max",
        check_property32(negative_nan_uncounted)
    );

    // ── No usable step reads apart from a step of zero ─────────────────────────────────────────────────────────────────

    const APART: &str = "no usable step must read apart from a step of zero";

    /// Checks that the reports of marches with no usable step are the sentinel, and differ from every march whose
    /// largest usable step is a zero.
    fn check_apart(fold: impl Fn(&[f64]) -> Key) {
        let nan = f64::NAN;
        let none = [&[][..], &[nan], &[nan, f64::INFINITY], &[f64::NEG_INFINITY]];
        let zero = [
            &[0.0][..],
            &[-0.0],
            &[nan, 0.0],
            &[-1.0, 0.0, f64::INFINITY],
            &[-0.0, nan],
        ];
        for n in none {
            assert_eq!(fold(n).0, None, "{APART}: {n:?} reported a value");
            for z in zero {
                assert_ne!(fold(n), fold(z), "{APART}: {n:?} and {z:?}");
                assert!(
                    fold(z).0.is_some_and(|b| f64::from_bits(b) == 0.0),
                    "{APART}: {z:?}"
                );
            }
        }
    }

    #[test]
    fn no_usable_step_reads_apart_from_zero() {
        check_apart(kernel64);
        // The sentinel is not a number: its arm holds the count only, and an empty march's count is zero.
        assert_eq!(
            DtMax::<f64>::new().report(),
            DtMaxReport::NoUsableStep { skipped: 0 }
        );
    }

    negative_control!(
        no_usable_step_reads_apart_from_zero,
        "the fold seeded at 0.0, which reports no usable step as zero",
        expected = "no usable step must read apart from a step of zero",
        check_apart(seeded_at_zero)
    );

    // ── The 2.209e128 overflow is reported ─────────────────────────────────────────────────────────────────────────────

    const OVER: &str = "the 2.209e128 overflow must be reported";

    /// Checks the overflow case at f64 (reported as itself, wherever it falls) and at f32 (`+∞`, skipped and counted).
    fn check_overflow(fold64: impl Fn(&[f64]) -> Key, fold32: impl Fn(&[f32]) -> Key) {
        assert!(OVERFLOW.is_finite(), "the premise: finite at f64");
        assert_eq!(OVERFLOW as f32, f32::INFINITY, "the premise: +∞ at f32");
        let small = [1e-3, 0.5, 2.0];
        for at in 0..=small.len() {
            let mut steps = small.to_vec();
            steps.insert(at, OVERFLOW);
            assert_eq!(
                fold64(&steps),
                (Some(OVERFLOW.to_bits()), 0),
                "{OVER} at f64, step {at}"
            );
            let s32: Vec<f32> = steps.iter().map(|&x| x as f32).collect();
            assert_eq!(
                fold32(&s32),
                (Some(u64::from(2.0f32.to_bits())), 1),
                "{OVER} at f32, step {at}"
            );
        }
        assert_eq!(
            fold64(&[OVERFLOW, f64::NAN]),
            (Some(OVERFLOW.to_bits()), 1),
            "{OVER}"
        );
        assert_eq!(
            fold32(&[OVERFLOW as f32]),
            (None, 1),
            "{OVER}: all overflow at f32"
        );
    }

    #[test]
    fn overflow_2_209e128() {
        check_overflow(kernel64, kernel32);
    }

    /// A fold that judges an implausibly large step unusable, where Part 2c reports every finite step as it stands.
    #[cfg(feature = "controls")]
    fn drops_huge(steps: &[f64]) -> Key {
        let mut best: Option<f64> = None;
        let mut skipped = 0;
        for &x in steps {
            if !x.is_finite() || x.abs() > 1e100 {
                skipped += 1;
            } else if best.is_none_or(|b| x > b) {
                best = Some(x);
            }
        }
        (best.map(f64::to_bits), skipped)
    }

    negative_control!(
        overflow_2_209e128,
        "a fold that discards an implausibly large finite step",
        expected = "the 2.209e128 overflow must be reported",
        check_overflow(drops_huge, kernel32)
    );

    // ── The pair table ─────────────────────────────────────────────────────────────────────────────────────────────────

    const EULER: Selection = Selection::Debug(DebugOccupant::Euler);
    const KDK: Selection = Selection::Production(Occupant::Kdk);
    const Y4: Selection = Selection::Production(Occupant::Yoshida4);
    const Y6: Selection = Selection::Production(Occupant::Yoshida6);
    const RK4: Selection = Selection::Production(Occupant::Rk4);
    const STEPPERS: [Selection; 5] = [EULER, KDK, Y4, Y6, RK4];

    const NONE: Choice = Choice::None;
    const AZ: Choice = Choice::AarsethZare;
    const H20: Choice = Choice::Heggie(HeggieTime::Eq20);
    const H22: Choice = Choice::Heggie(HeggieTime::Eq22);
    const LOGH: Choice = Choice::LogH(LogHMode::LogH);
    const TTL: Choice = Choice::LogH(LogHMode::Ttl);
    const CHOICES: [Choice; 6] = [NONE, AZ, H20, H22, LOGH, TTL];

    /// Part 2b's note 2, as the contract prints it.
    const NOTE_2: &str = "Heggie's Hamiltonian is not separable, so a leapfrog step is first order here and can diverge \
                      (figure-eight: order about 1, diverged within 100 orbits).";

    /// Part 2b's table: each cell as measured. `none`'s cells are not measured; under logH every stepper but Euler is
    /// good; under Heggie RK4 alone is good; under Aarseth–Zare none is; every other cell is bad, with its warning.
    fn part_2b_cell(s: Selection, c: Choice) -> Status {
        use kernel::regularisation::pairs::{
            AARSETH_ZARE_LEAPFROG_WARNING, AARSETH_ZARE_RK4_WARNING, EULER_WARNING,
            HEGGIE_YOSHIDA_WARNING,
        };
        let warning = match (c, s) {
            (NONE, _) => return Status::NotMeasured,
            (_, EULER) => EULER_WARNING,
            (AZ, RK4) => AARSETH_ZARE_RK4_WARNING,
            (AZ, _) => AARSETH_ZARE_LEAPFROG_WARNING,
            (H20 | H22, KDK) => NOTE_2,
            (H20 | H22, Y4 | Y6) => HEGGIE_YOSHIDA_WARNING,
            _ => return Status::MeasuredGood,
        };
        Status::MeasuredBad { warning }
    }

    const TABLE: &str = "the pair table is not Part 2b's";

    /// Checks every pair: selectable, as asked, with Part 2b's status, the contract's warning on a measured-bad cell and
    /// none on any other. `select` and `warning` are the code under test.
    fn check_part_2b(
        select: impl Fn(Selection, Choice) -> Option<Pair>,
        warning: impl Fn(Pair) -> Option<&'static str>,
    ) {
        let table = PairTable::part_2b();
        for c in CHOICES {
            for s in STEPPERS {
                let pair =
                    select(s, c).unwrap_or_else(|| panic!("{TABLE}: {s:?} × {c:?} is blocked"));
                assert_eq!(
                    (pair.stepper, pair.regularisation),
                    (s, c),
                    "{TABLE}: the pair asked"
                );
                let want = part_2b_cell(s, c);
                assert_eq!(pair.status(&table), want, "{TABLE}: {s:?} × {c:?}");
                match want {
                    Status::MeasuredBad { warning: text } => {
                        assert_eq!(
                            warning(pair),
                            Some(text),
                            "{TABLE}: {s:?} × {c:?} has no warning"
                        )
                    }
                    _ => assert_eq!(warning(pair), None, "{TABLE}: {s:?} × {c:?} warns"),
                }
            }
        }
    }

    #[test]
    fn pair_table_part_2b() {
        check_part_2b(
            |s, c| Some(Pair::select(s, c)),
            |p| p.warning(&PairTable::part_2b()),
        );
        // `none` is always available: under every stepper, with no warning.
        for s in STEPPERS {
            assert_eq!(Pair::select(s, NONE).warning(&PairTable::part_2b()), None);
        }
    }

    #[cfg(feature = "controls")]
    mod blocks_bad {
        use super::*;
        negative_control!(
            pair_table_part_2b,
            "a selection that blocks the measured-bad pairs",
            expected = "the pair table is not Part 2b's",
            check_part_2b(
                |s, c| {
                    let p = Pair::select(s, c);
                    p.warning(&PairTable::part_2b()).is_none().then_some(p)
                },
                |p| p.warning(&PairTable::part_2b()),
            )
        );
    }

    #[cfg(feature = "controls")]
    mod bad_without_warning {
        use super::*;
        negative_control!(
            pair_table_part_2b,
            "a measured-bad pair shown with no warning",
            expected = "the pair table is not Part 2b's",
            check_part_2b(|s, c| Some(Pair::select(s, c)), |_| None)
        );
    }

    const FOLLOWS: &str = "the warning must follow the time transformation in force";

    /// Checks, on a synthetic table whose Heggie Eq. 20 and Eq. 22 cells differ for Yoshida-4 (and logH's two modes for
    /// Yoshida-6), that the warning shown is the selected cell's. `lookup` is the code under test.
    fn check_follows(lookup: impl Fn(&PairTable, Selection, Choice) -> Option<&'static str>) {
        let synth = PairTable::not_measured()
            .with(Y4, H20, Status::MeasuredBad { warning: "eq20" })
            .with(Y4, H22, Status::MeasuredGood)
            .with(Y6, LOGH, Status::NotMeasured)
            .with(Y6, TTL, Status::MeasuredBad { warning: "ttl" });
        assert_eq!(lookup(&synth, Y4, H20), Some("eq20"), "{FOLLOWS}: Eq. 20");
        assert_eq!(lookup(&synth, Y4, H22), None, "{FOLLOWS}: Eq. 22");
        assert_eq!(lookup(&synth, Y6, LOGH), None, "{FOLLOWS}: logH mode");
        assert_eq!(lookup(&synth, Y6, TTL), Some("ttl"), "{FOLLOWS}: TTL mode");
        // The reverse assignment, so neither transformation is favoured.
        let flipped = PairTable::not_measured()
            .with(Y4, H22, Status::MeasuredBad { warning: "eq22" })
            .with(Y6, LOGH, Status::MeasuredBad { warning: "logh" });
        assert_eq!(
            lookup(&flipped, Y4, H20),
            None,
            "{FOLLOWS}: Eq. 20, flipped"
        );
        assert_eq!(
            lookup(&flipped, Y4, H22),
            Some("eq22"),
            "{FOLLOWS}: Eq. 22, flipped"
        );
        assert_eq!(
            lookup(&flipped, Y6, LOGH),
            Some("logh"),
            "{FOLLOWS}: logH, flipped"
        );
        assert_eq!(lookup(&flipped, Y6, TTL), None, "{FOLLOWS}: TTL, flipped");
        // Every other cell of both tables is unwarned.
        for c in CHOICES {
            for s in STEPPERS {
                if !matches!((s, c), (Y4, H20) | (Y4, H22) | (Y6, LOGH) | (Y6, TTL)) {
                    assert_eq!(lookup(&synth, s, c), None, "{FOLLOWS}: {s:?} × {c:?}");
                }
            }
        }
    }

    #[test]
    fn cell_follows_time_transformation() {
        check_follows(|t, s, c| Pair::select(s, c).warning(t));
    }

    /// A lookup keyed on the pair alone: the regularisation's default time transformation, whatever is in force.
    #[cfg(feature = "controls")]
    fn by_pair_alone(t: &PairTable, s: Selection, c: Choice) -> Option<&'static str> {
        let keyed = match c.kind() {
            Kind::Heggie => H22,
            Kind::LogH => LOGH,
            _ => c,
        };
        Pair::select(s, keyed).warning(t)
    }

    negative_control!(
        cell_follows_time_transformation,
        "a lookup keyed on the stepper and regularisation alone",
        expected = "the warning must follow the time transformation in force",
        check_follows(by_pair_alone)
    );

    // ── owns_time_mapping ──────────────────────────────────────────────────────────────────────────────────────────────

    const OWNS: &str = "owns_time_mapping must be (regularisation != none)";

    /// A stand-in regularisation of the given kind whose own profile denies the time mapping, as a stepper's does.
    macro_rules! denying {
        ($name:ident, $kind:expr) => {
            struct $name;
            impl Regularisation for $name {
                const KIND: Kind = $kind;
                fn profile<S: Stepper>() -> CapabilityProfile {
                    CapabilityProfile {
                        owns_time_mapping: false,
                        ..S::profile()
                    }
                }
                fn advance<S: Stepper, R: AdvanceReal, C: Cadence<R>>(
                    state: &State<R>,
                    geom: &Geom<R>,
                    t_now: u32,
                    t_target: u32,
                    params: &AdvanceParams<R>,
                    cadence: &mut C,
                ) -> Advanced<R> {
                    <S as Advance>::advance(state, geom, t_now, t_target, params, cadence)
                }
            }
        };
    }

    denying!(AzStandIn, Kind::AarsethZare);
    denying!(HeggieStandIn, Kind::Heggie);
    denying!(LogHStandIn, Kind::LogH);

    /// Checks `owns(s, c)` over every pair.
    fn check_owns(owns: impl Fn(Selection, Choice) -> bool) {
        for c in CHOICES {
            for s in STEPPERS {
                assert_eq!(
                    owns(s, c),
                    !matches!(c, Choice::None),
                    "{OWNS}: {s:?} × {c:?}"
                );
            }
        }
    }

    /// The composed type's flag for `S` under each kind.
    fn composed_flag<S: Stepper>(c: Choice) -> bool {
        match c.kind() {
            Kind::None => Composed::<S, NoRegularisation>::profile().owns_time_mapping,
            Kind::AarsethZare => Composed::<S, AzStandIn>::profile().owns_time_mapping,
            Kind::Heggie => Composed::<S, HeggieStandIn>::profile().owns_time_mapping,
            Kind::LogH => Composed::<S, LogHStandIn>::profile().owns_time_mapping,
        }
    }

    fn composed_owns(s: Selection, c: Choice) -> bool {
        match s {
            EULER => composed_flag::<Euler>(c),
            KDK => composed_flag::<Kdk>(c),
            Y4 => composed_flag::<Yoshida4>(c),
            Y6 => composed_flag::<Yoshida6>(c),
            _ => composed_flag::<Rk4>(c),
        }
    }

    #[test]
    fn owns_time_mapping_test() {
        check_owns(|s, c| Pair::select(s, c).owns_time_mapping());
        check_owns(composed_owns);
    }

    negative_control!(
        owns_time_mapping_test,
        "the regularisation's own profile read as the composed occupant's",
        expected = "owns_time_mapping must be (regularisation != none)",
        check_owns(|_, c| match c.kind() {
            Kind::Heggie => HeggieStandIn::profile::<Kdk>().owns_time_mapping,
            _ => !matches!(c, Choice::None),
        })
    );

    // ── `none` is the stepper's own ADVANCE ────────────────────────────────────────────────────────────────────────────

    /// A precision the tests run at.
    trait P: AdvanceReal + Into<f64> {
        fn of(x: f64) -> Self;
    }
    impl P for f32 {
        fn of(x: f64) -> f32 {
            x as f32
        }
    }
    impl P for f64 {
        fn of(x: f64) -> f64 {
            x
        }
    }

    /// A cadence that is done after `stop` steps.
    struct StopAfter {
        calls: u32,
        stop: u32,
    }
    impl<R> Cadence<R> for StopAfter {
        fn after_step(&mut self, _state: &mut State<R>, _geom: &mut Geom<R>) {
            self.calls += 1;
        }
        fn done(&self) -> bool {
            self.calls >= self.stop
        }
    }

    /// An unequal-mass triangle with momenta summing to zero.
    fn ic<R: P>() -> (State<R>, Geom<R>) {
        let m = [1.0, 2.0, 1.5].map(R::of);
        let r = [[0.0, 2.0], [1.5, -0.5], [-2.0, -1.0]].map(|v| v.map(R::of));
        let p = [[0.2, 0.1], [-0.3, 0.2], [0.1, -0.3]].map(|v| v.map(R::of));
        (State { m, r, p }, Geom::new(&m, &r))
    }

    /// `A`'s answer from `t_now = 3` to `t_target`, at `N_sub = 4`, with a cadence done after `stop` steps.
    fn advance<A: Advance, R: P>(t_target: u32, stop: u32) -> (Vec<u64>, u32, u32) {
        let (s0, g0) = ic::<R>();
        let params = AdvanceParams {
            dt_macro: R::of(5e-3),
            n_sub: 4,
        };
        let mut cadence = StopAfter { calls: 0, stop };
        let out = A::advance(&s0, &g0, 3, t_target, &params, &mut cadence);
        let bits = out
            .state
            .r
            .iter()
            .chain(out.state.p.iter())
            .flatten()
            .map(|&x| Into::<f64>::into(x).to_bits())
            .collect();
        (bits, out.substeps, cadence.calls)
    }

    const SAME: &str = "a stepper under `none` must be the stepper's own ADVANCE";

    /// Checks the composed occupant `A` against the stepper `S`: a march stopped early, a whole one, and an empty span.
    fn check_same<A: Advance, S: Advance, R: P>(name: &str) {
        for (target, stop) in [(6, 5), (6, u32::MAX), (3, u32::MAX), (4, 1)] {
            let got = advance::<A, R>(target, stop);
            let want = advance::<S, R>(target, stop);
            assert_eq!(
                got, want,
                "{SAME}: {name}, t_target {target}, stop after {stop}"
            );
        }
        // The march moved the state, so the comparison above has something to compare.
        assert_ne!(
            advance::<A, R>(6, u32::MAX).0,
            advance::<A, R>(3, u32::MAX).0,
            "{name}: no motion"
        );
    }

    fn same_for<S: Stepper, R: P>(name: &str) {
        check_same::<Composed<S, NoRegularisation>, S, R>(name);
    }

    #[test]
    fn none_is_the_stepper() {
        for_precision::<f64>();
        for_precision::<f32>();
    }

    fn for_precision<R: P>() {
        same_for::<Euler, R>("Euler");
        same_for::<Kdk, R>("KDK");
        same_for::<Yoshida4, R>("Yoshida-4");
        same_for::<Yoshida6, R>("Yoshida-6");
        same_for::<Rk4, R>("RK4");
    }

    negative_control!(
        none_is_the_stepper,
        "Yoshida-6 under none compared with Yoshida-4",
        expected = "a stepper under `none` must be the stepper's own ADVANCE",
        check_same::<Composed<Yoshida6, NoRegularisation>, Yoshida4, f64>("control")
    );
}
