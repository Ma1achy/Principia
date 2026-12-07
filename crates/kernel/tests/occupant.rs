//! The stepper occupants and their capability profile (`kernel::occupant`; integrator_contract Part 2, Part 2a;
//! dd_integrator §3.2, §5):
//! - `occupant_profiles_*`: each built occupant's advertised profile, both reversibility flags included, and its
//!   default tier binding equal the Part 2 / Part 2a tables, transcribed here; its force evaluations per `STEP`,
//!   counted, are its profile's; Euler is in the debug selection only; Aarseth–Zare + time-transformed leapfrog is an
//!   allowed future occupant, not built.
//! - `capability_profile_readers`: the readings downstream features take from the profile (Part 2).
//! - `occupant_update_rules`: one `STEP` of each occupant equals dd_integrator §3.2's update rule, written here
//!   independently in its printed velocity form, Yoshida's as three or seven unfused KDK steps.
//! - `occupant_coefficients_*`: the shipped constants equal dd_integrator §3.2 to all printed digits, each printed value
//!   parsing to the shipped f64; Yoshida-4's `w₀` is bitwise `1 − 2w₁` and `w₀ + 2w₁` is exactly 1 in f64 (`w₁`
//!   printed correctly rounded to f64, `w₀` computed from it); Yoshida-6's `w₀ = 1 − 2(w₁ + w₂ + w₃)`; the kick
//!   sequences are `(d_{i−1} + dᵢ)/2`; the f32 constants are the f64 ones rounded once.
//! - `yoshida6_published*`: the Yoshida-6 constants equal dd §3.2's printed digits, their block carrying the citation
//!   (Yoshida 1990, Table 1, solution A), the Yoshida-4 block carrying its own (the fourth-order closed form), and
//!   the convergence-order and order-condition checks pass on them.
//! - `yoshida_convergence_order_*`: on the Kepler-embedded fixture the fitted order of the maximum relative energy error
//!   over one orbit rounds to 4 (Yoshida-4) and 6 (Yoshida-6); each free coefficient with its 4th significant digit
//!   changed fits lower; the ladder, the fit and the detection floor are printed (dd §5 test 1a).
//! - `yoshida_order_conditions_*`: the order conditions, evaluated exactly in rational arithmetic on the shipped f64
//!   constants, are within 3·10⁻¹⁵ (Yoshida-4) and 5·10⁻¹⁴ (Yoshida-6); each coefficient moved one unit of its 15th
//!   (Yoshida-4) or 13th (Yoshida-6) significant digit, each way, exceeds the bound.
//! - `step_reversibility`: dd test 3, `STEP(dt)`, negate `p`, `STEP(dt)`, negate `p`, returns the state within the
//!   rounding-level criterion `step_reversal_tol` (proposed) for KDK, Yoshida-4 and Yoshida-6 at f64 and
//!   f32, on every fixture of test 3 (with Burrau's start and three approaching pairs), at every dt of the ladder in
//!   the criterion's domain and at its edges, `dt/τ` from `step_reversal_edge_f64` or `step_reversal_edge_f32` up to
//!   `step_reversal_edge_max`, `τ` the step's shortest two-body time over its force evaluations, with no projection or
//!   substepping; it prints the evidence, those residuals beside Euler's, the cells outside the domain labelled; its
//!   control is Yoshida-4 with its stages made asymmetric `(w₁, w₁, w₀)`.
//! - `step_reversibility_upper_edge`: the same across the whole domain at 16 points per decade; its control reads `τ`
//!   from the start's positions alone, which Burrau's and the approaches' steps outrun.
//! - `step_reversibility_domain`: dd test 3's named controls, RK4 and the asymmetric Yoshida-4, read above the
//!   criterion on every fixture at each edge, at every dt of the ladder in the domain and across it at 16 points per
//!   decade, at f64 and f32, so the domain is one where test 3 can fail; its control is the f32 edge taken down to
//!   `dt/τ = 0.2`, where RK4 reads below the criterion.
//!
//! parity-tier: N (one-step)

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::ops::{Add, Div, Mul, Neg, Sub};

use kernel::occupant::kdk::{sequence3, sequence7};
use kernel::occupant::table::{default_occupant, table, Binding, Built, Row, Tier};
use kernel::occupant::{
    yoshida4, yoshida6, CapabilityProfile, DebugOccupant, FtleConfidence, Geom, Occupant,
    Selection, State, StepReal, StepperCoefficients,
};
use kernel::physics::energy::energy;
use kernel::real::RealOps;
use kernel::Real;
use num_bigint::BigInt;
use num_rational::BigRational;
use spirv_std::num_traits::{One, Signed, ToPrimitive, Zero};
use validation::{
    negative_control, STEP_REVERSAL_EDGE_F32, STEP_REVERSAL_EDGE_F64, STEP_REVERSAL_EDGE_MAX,
    STEP_REVERSAL_TOL,
};

// ── Shared ────────────────────────────────────────────────────────────────────────────────────────────────────────

/// A stepper as a function.
type Step<R> = fn(&State<R>, R, &Geom<R>) -> (State<R>, Geom<R>);

/// A precision the tests run at: the kernel's two, with their machine epsilon.
trait P: StepReal + Into<f64> {
    /// The machine epsilon, `2⁻²³` or `2⁻⁵²`.
    const EPS: f64;
    /// `x` rounded once to the precision.
    fn of(x: f64) -> Self;
}

impl P for f32 {
    const EPS: f64 = f32::EPSILON as f64;
    fn of(x: f64) -> f32 {
        x as f32
    }
}

impl P for f64 {
    const EPS: f64 = f64::EPSILON;
    fn of(x: f64) -> f64 {
        x
    }
}

/// The state of masses `m`, positions `r` and momenta `p` at `R`.
fn state<R: P>(m: [f64; 3], r: [[f64; 2]; 3], p: [[f64; 2]; 3]) -> State<R> {
    State {
        m: m.map(R::of),
        r: r.map(|v| v.map(R::of)),
        p: p.map(|v| v.map(R::of)),
    }
}

/// A generic bound state: unequal masses, no symmetry, `Σp = 0`.
fn generic<R: P>() -> State<R> {
    state(
        [0.2, 0.3, 0.5],
        [[-0.7, 0.2], [0.6, 0.5], [0.04, -0.38]],
        [[0.05, -0.12], [-0.09, 0.08], [0.04, 0.04]],
    )
}

/// A close pair, bodies 0 and 1 at distance 0.124, the third far off.
fn close_pair<R: P>() -> State<R> {
    state(
        [0.4, 0.35, 0.25],
        [[0.0, 0.0], [0.12, 0.03], [-0.9, 0.6]],
        [[0.02, 0.3], [-0.05, -0.29], [0.03, -0.01]],
    )
}

/// The fixtures, by name.
fn fixtures<R: P>() -> [(&'static str, State<R>); 2] {
    [("generic", generic()), ("close pair", close_pair())]
}

/// The first `STEP` from `s`, its force evaluation built here.
fn step_from<R: StepReal>(step: Step<R>, s: &State<R>, dt: R) -> (State<R>, Geom<R>) {
    step(s, dt, &Geom::new(&s.m, &s.r))
}

/// `(r, p)` as one vector of 12 components, in f64.
fn flat<R: P>(s: &State<R>) -> Vec<f64> {
    s.r.iter()
        .chain(s.p.iter())
        .flat_map(|v| v.iter().map(|&x| x.into()))
        .collect()
}

/// The Euclidean norm of `v`.
fn norm(v: &[f64]) -> f64 {
    v.iter().map(|x| x * x).sum::<f64>().sqrt()
}

/// The relative difference of `a` from `b` over `(r, p)`, `‖a − b‖ / ‖b‖`.
fn rel_diff<R: P>(a: &State<R>, b: &State<R>) -> f64 {
    let (x, y) = (flat(a), flat(b));
    let d: Vec<f64> = x.iter().zip(&y).map(|(p, q)| p - q).collect();
    norm(&d) / norm(&y)
}

/// The momenta negated.
fn negated<R: StepReal>(s: &State<R>) -> State<R> {
    State {
        m: s.m,
        r: s.r,
        p: s.p.map(|v| v.map(|x| -x)),
    }
}

// The steppers as functions at each precision.
fn euler<R: StepReal>(s: &State<R>, dt: R, g: &Geom<R>) -> (State<R>, Geom<R>) {
    DebugOccupant::Euler.step(s, dt, g)
}
fn kdk<R: StepReal>(s: &State<R>, dt: R, g: &Geom<R>) -> (State<R>, Geom<R>) {
    Occupant::Kdk.step(s, dt, g)
}
fn y4<R: StepReal>(s: &State<R>, dt: R, g: &Geom<R>) -> (State<R>, Geom<R>) {
    Occupant::Yoshida4.step(s, dt, g)
}
fn y6<R: StepReal>(s: &State<R>, dt: R, g: &Geom<R>) -> (State<R>, Geom<R>) {
    Occupant::Yoshida6.step(s, dt, g)
}
fn rk4<R: StepReal>(s: &State<R>, dt: R, g: &Geom<R>) -> (State<R>, Geom<R>) {
    Occupant::Rk4.step(s, dt, g)
}

/// The kick sequence of the drift sequence `d`, `cᵢ = (d_{i−1} + dᵢ)/2` with `d₀ = d_{n+1} = 0`, in f64.
fn kicks(d: &[f64]) -> Vec<f64> {
    (0..=d.len())
        .map(|i| {
            let before = if i == 0 { 0.0 } else { d[i - 1] };
            let after = if i == d.len() { 0.0 } else { d[i] };
            (before + after) / 2.0
        })
        .collect()
}

/// The composition of drift sequence `d` (three or seven drifts) at `R`, its kicks [`kicks`] rounded once to `R`.
fn composition<R: P>(d: &[f64], s: &State<R>, dt: R, g: &Geom<R>) -> (State<R>, Geom<R>) {
    let c: Vec<R> = kicks(d).into_iter().map(R::of).collect();
    let d: Vec<R> = d.iter().map(|&x| R::of(x)).collect();
    match d.len() {
        3 => sequence3(s, dt, g, &[d[0], d[1], d[2]], &[c[0], c[1], c[2], c[3]]),
        7 => sequence7(
            s,
            dt,
            g,
            &[d[0], d[1], d[2], d[3], d[4], d[5], d[6]],
            &[c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]],
        ),
        n => panic!("no composition of {n} drifts"),
    }
}

/// Yoshida-4's drift sequence in f64, from the shipped weights.
fn y4_drift() -> [f64; 3] {
    let (w1, w0) = (f64::YOSHIDA4_W1, f64::YOSHIDA4_W0);
    [w1, w0, w1]
}

/// Yoshida-6's drift sequence in f64, from the shipped weights.
fn y6_drift() -> [f64; 7] {
    let (w1, w2, w3, w0) = (
        f64::YOSHIDA6_W1,
        f64::YOSHIDA6_W2,
        f64::YOSHIDA6_W3,
        f64::YOSHIDA6_W0,
    );
    [w3, w2, w1, w0, w1, w2, w3]
}

/// Yoshida-4 with its stages made asymmetric, `(w₁, w₁, w₀)`, dd test 3's named control.
fn y4_asymmetric<R: P>(s: &State<R>, dt: R, g: &Geom<R>) -> (State<R>, Geom<R>) {
    let (w1, w0) = (f64::YOSHIDA4_W1, f64::YOSHIDA4_W0);
    composition(&[w1, w1, w0], s, dt, g)
}

// ── occupant_profiles ──────────────────────────────────────────────────────────────────────────────────────────

/// A row as the contract prints it: name, order, force evaluations, symplectic, step-reversible, run-reversible, owns
/// time mapping, default binding.
type Printed = (&'static str, u32, u32, bool, bool, bool, bool, Binding);

/// Part 2's and Part 2a's tables as the contract prints them.
const EXPECTED: [Printed; 7] = [
    (
        "Euler",
        1,
        1,
        false,
        false,
        false,
        false,
        Binding::DebugOnly,
    ),
    (
        "KDK leapfrog",
        2,
        1,
        true,
        true,
        false,
        false,
        Binding::Tiers {
            from: Tier::Potato,
            to: Tier::Low,
        },
    ),
    (
        "Yoshida-4",
        4,
        3,
        true,
        true,
        false,
        false,
        Binding::Tiers {
            from: Tier::Medium,
            to: Tier::High,
        },
    ),
    (
        "Yoshida-6",
        6,
        7,
        true,
        true,
        false,
        false,
        Binding::Tiers {
            from: Tier::Ultra,
            to: Tier::Extreme,
        },
    ),
    (
        "RK4",
        4,
        4,
        false,
        false,
        false,
        false,
        Binding::ValidationCrossCheck,
    ),
    (
        "Aarseth–Zare + RK4",
        4,
        4,
        false,
        false,
        false,
        true,
        Binding::CloseEncounter,
    ),
    (
        "Aarseth–Zare + time-transformed leapfrog",
        2,
        1,
        true,
        true,
        false,
        true,
        Binding::AllowedFuture,
    ),
];

/// Checks `table` against [`EXPECTED`], row by row.
fn check_table(table: &[Row]) {
    assert_eq!(table.len(), EXPECTED.len(), "the table's rows");
    for (row, &(name, order, evals, sym, step_rev, run_rev, owns, binding)) in
        table.iter().zip(&EXPECTED)
    {
        let want = CapabilityProfile {
            order,
            force_evals: evals,
            symplectic: sym,
            step_reversible: step_rev,
            run_reversible: run_rev,
            owns_time_mapping: owns,
        };
        assert_eq!(row.name, name, "the table's row order");
        assert_eq!(row.profile, want, "{name}'s profile is not the contract's");
        assert_eq!(
            row.binding, binding,
            "{name}'s default binding is not the contract's"
        );
    }
}

// parity-tier: - (out of parity: the capability profile transcribed from integrator_contract Part 2, a rule checked by inspection, parity §2 Tier L part 1)
#[test]
fn occupant_profiles_table() {
    check_table(&table());
}

negative_control!(
    occupant_profiles_table,
    "a table giving Yoshida-4 step_reversible false",
    expected = "Yoshida-4's profile is not the contract's",
    {
        let mut t = table();
        t[2].profile.step_reversible = false;
        check_table(&t)
    }
);

/// Checks that no row of `table` is run-reversible: the one run-reversible occupant is logH's TTL time mode, which is
/// not in Part 2's or Part 2a's table.
fn check_run_reversible(table: &[Row]) {
    for row in table {
        assert!(
            !row.profile.run_reversible,
            "{} is run-reversible; only logH's TTL time mode is (R-162, R-500)",
            row.name
        );
    }
}

// parity-tier: - (out of parity: the capability profile transcribed from integrator_contract Part 2, a rule checked by inspection, parity §2 Tier L part 1)
#[test]
fn occupant_profiles_run_reversible() {
    check_run_reversible(&table());
}

negative_control!(
    occupant_profiles_run_reversible,
    "a table giving KDK run_reversible true",
    expected = "KDK leapfrog is run-reversible",
    {
        let mut t = table();
        t[1].profile.run_reversible = true;
        check_run_reversible(&t)
    }
);

/// Checks that every built occupant, production and debug, advertises its row's profile, and is built in exactly
/// one row.
fn check_advertised(table: &[Row], built: &[Selection]) {
    for &sel in built {
        let rows: Vec<&Row> = table
            .iter()
            .filter(|r| r.built == Built::Stepper(sel))
            .collect();
        assert_eq!(
            rows.len(),
            1,
            "{sel:?} is built in {} rows, not one",
            rows.len()
        );
        assert_eq!(
            sel.profile(),
            rows[0].profile,
            "{sel:?} advertises a profile other than its row's ({})",
            rows[0].name
        );
    }
    let stepper_rows = table
        .iter()
        .filter(|r| matches!(r.built, Built::Stepper(_)))
        .count();
    assert_eq!(stepper_rows, built.len(), "rows built as steppers");
}

/// Every built occupant, as its selection.
fn built() -> Vec<Selection> {
    Occupant::PRODUCTION
        .iter()
        .map(|&o| Selection::Production(o))
        .chain(DebugOccupant::DEBUG.iter().map(|&o| Selection::Debug(o)))
        .collect()
}

// parity-tier: - (out of parity: the capability profile transcribed from integrator_contract Part 2, a rule checked by inspection, parity §2 Tier L part 1)
#[test]
fn occupant_profiles_advertised() {
    check_advertised(&table(), &built());
}

negative_control!(
    occupant_profiles_advertised,
    "a table whose RK4 row carries Yoshida-4's profile",
    expected = "Production(Rk4) advertises a profile other than its row's",
    {
        let mut t = table();
        t[4].profile = t[2].profile;
        check_advertised(&t, &built())
    }
);

/// Checks that each tier is covered by exactly one row's tier binding and that `default` gives that row's occupant.
fn check_tier_defaults(table: &[Row], default: fn(Tier) -> Occupant) {
    for tier in Tier::ALL {
        let rows: Vec<&Row> = table
            .iter()
            .filter(
                |r| matches!(r.binding, Binding::Tiers { from, to } if from <= tier && tier <= to),
            )
            .collect();
        assert_eq!(rows.len(), 1, "{tier:?} is bound by {} rows", rows.len());
        assert_eq!(
            rows[0].built,
            Built::Stepper(Selection::Production(default(tier))),
            "{tier:?}'s default is not its row's ({})",
            rows[0].name
        );
    }
}

// parity-tier: - (out of parity: the capability profile transcribed from integrator_contract Part 2, a rule checked by inspection, parity §2 Tier L part 1)
#[test]
fn occupant_profiles_tier_defaults() {
    check_tier_defaults(&table(), default_occupant);
}

negative_control!(
    occupant_profiles_tier_defaults,
    "a default giving the Medium tier KDK",
    expected = "Medium's default is not its row's",
    check_tier_defaults(&table(), |t| match t {
        Tier::Medium => Occupant::Kdk,
        t => default_occupant(t),
    })
);

/// Checks that Euler is in the debug selection only: no production occupant, no tier's default, its row bound debug
/// only, and selectable as a debug occupant.
fn check_euler(production: &[Selection], debug: &[Selection]) {
    let euler = Selection::Debug(DebugOccupant::Euler);
    assert!(
        !production.contains(&euler),
        "Euler is a production occupant"
    );
    assert!(
        debug.contains(&euler),
        "Euler is not in the debug selection"
    );
    for tier in Tier::ALL {
        assert_ne!(
            Selection::Production(default_occupant(tier)),
            euler,
            "Euler is {tier:?}'s default"
        );
    }
    let t = table();
    let row = t.iter().find(|r| r.built == Built::Stepper(euler));
    assert_eq!(
        row.map(|r| r.binding),
        Some(Binding::DebugOnly),
        "Euler's row is not debug only"
    );
}

// parity-tier: - (out of parity: the capability profile transcribed from integrator_contract Part 2, a rule checked by inspection, parity §2 Tier L part 1)
#[test]
fn occupant_profiles_euler_debug_only() {
    let production: Vec<Selection> = Occupant::PRODUCTION
        .iter()
        .map(|&o| Selection::Production(o))
        .collect();
    let debug: Vec<Selection> = DebugOccupant::DEBUG
        .iter()
        .map(|&o| Selection::Debug(o))
        .collect();
    check_euler(&production, &debug);
}

negative_control!(
    occupant_profiles_euler_debug_only,
    "a production list that offers Euler",
    expected = "Euler is a production occupant",
    check_euler(&built(), &built())
);

/// Checks that Aarseth–Zare + time-transformed leapfrog is an allowed future occupant and not built, and that no
/// built stepper owns its time mapping.
fn check_future(table: &[Row]) {
    let row = table
        .iter()
        .find(|r| r.name == "Aarseth–Zare + time-transformed leapfrog")
        .expect("the row");
    assert_eq!(
        row.binding,
        Binding::AllowedFuture,
        "AZ + TTL is not an allowed future occupant"
    );
    assert_eq!(row.built, Built::NotBuilt, "AZ + TTL is built");
    for sel in built() {
        assert!(
            !sel.profile().owns_time_mapping,
            "{sel:?} owns its time mapping"
        );
    }
}

// parity-tier: - (out of parity: the capability profile transcribed from integrator_contract Part 2, a rule checked by inspection, parity §2 Tier L part 1)
#[test]
fn occupant_profiles_az_ttl_not_built() {
    check_future(&table());
}

negative_control!(
    occupant_profiles_az_ttl_not_built,
    "a table marking AZ + TTL built",
    expected = "AZ + TTL is built",
    {
        let mut t = table();
        t[6].built = Built::Stepper(Selection::Production(Occupant::Kdk));
        check_future(&t)
    }
);

thread_local! {
    /// The square roots taken on this thread by [`Counted`].
    static ROOTS: Cell<usize> = const { Cell::new(0) };
    /// The squared pair distances [`Counted`] has taken the square roots of on this thread, three per force
    /// evaluation, pairs 0, 1 and 2 (the side opposite body `k` is pair `k`), in evaluation order.
    static DISTANCES: RefCell<Vec<f64>> = const { RefCell::new(Vec::new()) };
}

/// f64, counting each square root and recording its argument: a [`Geom::new`] takes three, one per pair, each of a
/// squared pair distance, and nothing else in a step takes any. A test harness, not a kernel instantiation.
#[derive(Clone, Copy, Debug, Default, PartialEq, PartialOrd)]
struct Counted(f64);

macro_rules! binary {
    ($($op:ident $f:ident $sym:tt),*) => {$(
        impl $op for Counted {
            type Output = Counted;
            fn $f(self, b: Counted) -> Counted {
                Counted(self.0 $sym b.0)
            }
        }
    )*};
}

binary!(Add add +, Sub sub -, Mul mul *, Div div /);

impl Neg for Counted {
    type Output = Counted;
    fn neg(self) -> Counted {
        Counted(-self.0)
    }
}

impl RealOps for Counted {
    fn fma(self, a: Counted, b: Counted) -> Counted {
        Counted(self.0.mul_add(a.0, b.0))
    }
    fn square_root(self) -> Counted {
        ROOTS.set(ROOTS.get() + 1);
        DISTANCES.with_borrow_mut(|d| d.push(self.0));
        Counted(self.0.sqrt())
    }
}

impl Real for Counted {
    const NAME: &'static str = "counted";
}

impl From<Counted> for f64 {
    fn from(x: Counted) -> f64 {
        x.0
    }
}

impl P for Counted {
    const EPS: f64 = f64::EPSILON;
    fn of(x: f64) -> Counted {
        Counted(x)
    }
}

impl One for Counted {
    fn one() -> Counted {
        Counted(1.0)
    }
}

impl StepperCoefficients for Counted {
    const YOSHIDA4_W1: Counted = Counted(f64::YOSHIDA4_W1);
    const YOSHIDA4_W0: Counted = Counted(f64::YOSHIDA4_W0);
    const YOSHIDA4_KICK_1: Counted = Counted(f64::YOSHIDA4_KICK_1);
    const YOSHIDA4_KICK_2: Counted = Counted(f64::YOSHIDA4_KICK_2);
    const YOSHIDA6_W1: Counted = Counted(f64::YOSHIDA6_W1);
    const YOSHIDA6_W2: Counted = Counted(f64::YOSHIDA6_W2);
    const YOSHIDA6_W3: Counted = Counted(f64::YOSHIDA6_W3);
    const YOSHIDA6_W0: Counted = Counted(f64::YOSHIDA6_W0);
    const YOSHIDA6_KICK_1: Counted = Counted(f64::YOSHIDA6_KICK_1);
    const YOSHIDA6_KICK_2: Counted = Counted(f64::YOSHIDA6_KICK_2);
    const YOSHIDA6_KICK_3: Counted = Counted(f64::YOSHIDA6_KICK_3);
    const YOSHIDA6_KICK_4: Counted = Counted(f64::YOSHIDA6_KICK_4);
}

/// The force evaluations one `STEP` of `sel` takes from the generic fixture: its square roots over three.
fn evals(sel: Selection) -> usize {
    let s: State<Counted> = State {
        m: generic::<f64>().m.map(Counted),
        r: generic::<f64>().r.map(|v| v.map(Counted)),
        p: generic::<f64>().p.map(|v| v.map(Counted)),
    };
    let g = Geom::new(&s.m, &s.r);
    let before = ROOTS.get();
    let _ = sel.step(&s, Counted(1e-3), &g);
    let roots = ROOTS.get() - before;
    assert_eq!(
        roots % 3,
        0,
        "{sel:?} took {roots} square roots, not whole evaluations"
    );
    roots / 3
}

/// Checks that each built occupant's force evaluations per `STEP`, counted, are `claimed(sel)`'s `force_evals`.
fn check_evals(claimed: fn(Selection) -> CapabilityProfile) {
    for sel in built() {
        let n = evals(sel);
        println!("{sel:?}: {n} force evaluation(s) per STEP");
        assert_eq!(
            n as u32,
            claimed(sel).force_evals,
            "{sel:?} takes {n} force evaluations per STEP, not its profile's"
        );
    }
}

// parity-tier: - (out of parity: the capability profile transcribed from integrator_contract Part 2, a rule checked by inspection, parity §2 Tier L part 1)
#[test]
fn occupant_profiles_force_evals() {
    check_evals(Selection::profile);
}

negative_control!(
    occupant_profiles_force_evals,
    "a profile claiming Yoshida-4 takes four force evaluations",
    expected = "Yoshida4) takes 3 force evaluations per STEP, not its profile's",
    check_evals(|sel| match sel {
        Selection::Production(Occupant::Yoshida4) => CapabilityProfile {
            force_evals: 4,
            ..sel.profile()
        },
        sel => sel.profile(),
    })
);

// ── capability_profile_readers ──────────────────────────────────────────────────────────────────────────────────

/// The readings Part 2 defines, per profile checked: energy drift reads the dynamics (`symplectic`), the
/// reversibility diagnostic qualifies (`step_reversible`), the reversibility test binds it (`run_reversible`), the
/// substep count is the wrapper's law (`!owns_time_mapping`), the error exponent (`order`), and the force evaluations
/// a step costs (`force_evals`).
type Reading = (&'static str, bool, bool, bool, bool, u32, u32);

/// [`EXPECTED`]'s rows' readings, then [`RUN_REVERSIBLE`]'s.
const READINGS: [Reading; 8] = [
    ("Euler", false, false, false, true, 1, 1),
    ("KDK leapfrog", true, true, false, true, 2, 1),
    ("Yoshida-4", true, true, false, true, 4, 3),
    ("Yoshida-6", true, true, false, true, 6, 7),
    ("RK4", false, false, false, true, 4, 4),
    ("Aarseth–Zare + RK4", false, false, false, false, 4, 4),
    (
        "Aarseth–Zare + time-transformed leapfrog",
        true,
        true,
        false,
        false,
        2,
        1,
    ),
    ("a run-reversible profile", true, true, true, false, 2, 1),
];

/// A run-reversible profile, as logH's TTL time mode's is, which no row of Part 2's or Part 2a's
/// table is: its other fields are illustrative, the reversibility test's reading is what it checks.
const RUN_REVERSIBLE: CapabilityProfile = CapabilityProfile {
    order: 2,
    force_evals: 1,
    symplectic: true,
    step_reversible: true,
    run_reversible: true,
    owns_time_mapping: true,
};

/// The profiles the readings are checked on: the table's rows, then [`RUN_REVERSIBLE`].
fn profiles(table: &[Row]) -> Vec<(&'static str, CapabilityProfile)> {
    table
        .iter()
        .map(|r| (r.name, r.profile))
        .chain([("a run-reversible profile", RUN_REVERSIBLE)])
        .collect()
}

/// Checks each profile's readings against [`READINGS`], FTLE confidence on a saturated and an unsaturated trajectory,
/// and the cost reading at no steps and at `u32::MAX` steps.
fn check_readers(profiles: &[(&str, CapabilityProfile)]) {
    assert_eq!(profiles.len(), READINGS.len(), "the profiles checked");
    for (&(got, p), &(name, dynamics, diagnostic, test, wrapper, exponent, evals)) in
        profiles.iter().zip(&READINGS)
    {
        assert_eq!(got, name, "the profiles' order");
        assert_eq!(p.drift_reads_dynamics(), dynamics, "{name}'s drift reading");
        assert_eq!(
            p.reversibility_diagnostic(),
            diagnostic,
            "{name}'s reversibility diagnostic"
        );
        assert_eq!(p.reversibility_test(), test, "{name}'s reversibility test");
        assert_eq!(
            p.substeps_follow_wrapper(),
            wrapper,
            "{name}'s substep reading"
        );
        assert_eq!(p.error_exponent(), exponent, "{name}'s error exponent");
        for saturated in [false, true] {
            assert_eq!(
                p.ftle_confidence(saturated),
                FtleConfidence {
                    volume_preserving: dynamics,
                    saturated,
                    error_exponent: exponent,
                },
                "{name}'s FTLE confidence, saturated {saturated}"
            );
        }
        assert_eq!(p.force_evaluations(0), 0, "{name}'s cost of no steps");
        assert_eq!(
            p.force_evaluations(u32::MAX),
            u32::MAX as u64 * evals as u64,
            "{name}'s cost of u32::MAX steps"
        );
    }
}

// parity-tier: - (out of parity: the capability profile transcribed from integrator_contract Part 2, a rule checked by inspection, parity §2 Tier L part 1)
#[test]
fn capability_profile_readers() {
    check_readers(&profiles(&table()));
}

negative_control!(
    capability_profile_readers,
    "a table giving Yoshida-6 order 4",
    expected = "Yoshida-6's error exponent",
    {
        let mut t = table();
        t[3].profile.order = 4;
        check_readers(&profiles(&t))
    }
);

// ── occupant_update_rules ───────────────────────────────────────────────────────────────────────────────────────

/// The velocities `p/m` of `s`.
fn velocities(s: &State<f64>) -> [[f64; 2]; 3] {
    std::array::from_fn(|i| [s.p[i][0] / s.m[i], s.p[i][1] / s.m[i]])
}

/// The accelerations at positions `r` of masses `m`, dd §3.1, written out here.
fn accel(m: &[f64; 3], r: &[[f64; 2]; 3]) -> [[f64; 2]; 3] {
    std::array::from_fn(|i| {
        let mut a = [0.0; 2];
        for j in 0..3 {
            if j != i {
                let d = [r[j][0] - r[i][0], r[j][1] - r[i][1]];
                let n3 = (d[0] * d[0] + d[1] * d[1]).powf(1.5);
                a[0] += m[j] * d[0] / n3;
                a[1] += m[j] * d[1] / n3;
            }
        }
        a
    })
}

/// The state of masses `m` at positions `r` and velocities `v`.
fn from_velocities(m: [f64; 3], r: [[f64; 2]; 3], v: [[f64; 2]; 3]) -> State<f64> {
    State {
        m,
        r,
        p: std::array::from_fn(|i| [m[i] * v[i][0], m[i] * v[i][1]]),
    }
}

/// `x + h·y`, by component.
fn axpy(x: [[f64; 2]; 3], h: f64, y: [[f64; 2]; 3]) -> [[f64; 2]; 3] {
    std::array::from_fn(|i| [x[i][0] + h * y[i][0], x[i][1] + h * y[i][1]])
}

/// Euler as dd §3.2 prints it: `r' = r + dt·v ; v' = v + dt·a(r)`.
fn euler_rule(s: &State<f64>, dt: f64) -> State<f64> {
    let v = velocities(s);
    from_velocities(s.m, axpy(s.r, dt, v), axpy(v, dt, accel(&s.m, &s.r)))
}

/// KDK as dd §3.2 prints it: `v½ = v + (dt/2)·a(r) ; r' = r + dt·v½ ; v' = v½ + (dt/2)·a(r')`.
fn kdk_rule(s: &State<f64>, dt: f64) -> State<f64> {
    let half = axpy(velocities(s), dt / 2.0, accel(&s.m, &s.r));
    let r = axpy(s.r, dt, half);
    from_velocities(s.m, r, axpy(half, dt / 2.0, accel(&s.m, &r)))
}

/// Yoshida-4 as dd §3.2 prints it: `KDK(w₁·dt) ∘ KDK(w₀·dt) ∘ KDK(w₁·dt)`, unfused.
fn y4_rule(s: &State<f64>, dt: f64) -> State<f64> {
    y4_drift().iter().fold(*s, |s, w| kdk_rule(&s, w * dt))
}

/// Yoshida-6 as dd §3.2 prints it: seven KDK steps of the drift sequence, unfused.
fn y6_rule(s: &State<f64>, dt: f64) -> State<f64> {
    y6_drift().iter().fold(*s, |s, w| kdk_rule(&s, w * dt))
}

/// RK4 as dd §3.2 prints it, on `y = (r, p)`, `ẏ = (p/m, m·a(r))`.
fn rk4_rule(s: &State<f64>, dt: f64) -> State<f64> {
    let f = |r: [[f64; 2]; 3], p: [[f64; 2]; 3]| {
        let st = State { m: s.m, r, p };
        let a = accel(&s.m, &r);
        (
            velocities(&st),
            std::array::from_fn(|i| [s.m[i] * a[i][0], s.m[i] * a[i][1]]),
        )
    };
    let k1 = f(s.r, s.p);
    let k2 = f(axpy(s.r, dt / 2.0, k1.0), axpy(s.p, dt / 2.0, k1.1));
    let k3 = f(axpy(s.r, dt / 2.0, k2.0), axpy(s.p, dt / 2.0, k2.1));
    let k4 = f(axpy(s.r, dt, k3.0), axpy(s.p, dt, k3.1));
    let sum =
        |a: [[f64; 2]; 3], b: [[f64; 2]; 3], c: [[f64; 2]; 3], d: [[f64; 2]; 3]| -> [[f64; 2]; 3] {
            std::array::from_fn(|i| {
                std::array::from_fn(|k| a[i][k] + 2.0 * b[i][k] + 2.0 * c[i][k] + d[i][k])
            })
        };
    State {
        m: s.m,
        r: axpy(s.r, dt / 6.0, sum(k1.0, k2.0, k3.0, k4.0)),
        p: axpy(s.p, dt / 6.0, sum(k1.1, k2.1, k3.1, k4.1)),
    }
}

/// The bound on one step's difference from its rule, relative to the state, in units of the f64 epsilon: the two
/// differ by rounding alone (the kernel's momentum form, fused kicks and shared pair geometry against the rule's
/// velocity form). A test tolerance; the measured worst is printed.
const RULE_EPS: f64 = 64.0;

/// Checks one `STEP` of `step` against `rule` on each fixture at each dt of the reversibility ladder.
fn check_rule(name: &str, step: Step<f64>, rule: fn(&State<f64>, f64) -> State<f64>) {
    let mut worst: f64 = 0.0;
    for (fixture, s) in fixtures::<f64>() {
        for dt in DT_LADDER {
            let (got, _) = step_from(step, &s, dt);
            let err = rel_diff(&got, &rule(&s, dt)) / f64::EPSILON;
            worst = worst.max(err);
            assert!(
                err <= RULE_EPS,
                "{name} on {fixture} at dt {dt:e} is {err:.1} ε from dd §3.2's rule"
            );
        }
    }
    println!("{name}: worst {worst:.2} ε from dd §3.2's rule (bound {RULE_EPS} ε)");
}

#[test]
fn occupant_update_rules() {
    check_rule("Euler", euler, euler_rule);
    check_rule("KDK", kdk, kdk_rule);
    check_rule("Yoshida-4", y4, y4_rule);
    check_rule("Yoshida-6", y6, y6_rule);
    check_rule("RK4", rk4, rk4_rule);
}

negative_control!(
    occupant_update_rules,
    "KDK against a rule with its second half-kick omitted",
    expected = "from dd §3.2's rule",
    check_rule("KDK", kdk, |s, dt| {
        let half = axpy(velocities(s), dt / 2.0, accel(&s.m, &s.r));
        from_velocities(s.m, axpy(s.r, dt, half), half)
    })
);

// ── occupant_coefficients ───────────────────────────────────────────────────────────────────────────────────────

/// dd §3.2's printed Yoshida-4 digits.
const Y4_PRINTED: [&str; 2] = ["1.3512071919596575", "-1.702414383919315"];

/// dd §3.2's printed Yoshida-6 digits: `w₁`, `w₂`, `w₃`, and `w₀` to the 15 significant digits it is printed with.
const Y6_PRINTED: [&str; 4] = [
    "-1.17767998417887",
    "0.235573213359357",
    "0.784513610477560",
    "1.31518632068391",
];

/// Checks Yoshida-4's weights `w₁`, `w₀`: `w₀ + 2w₁` is exactly 1 in f64 and `w₀` is bitwise `1 − 2w₁`.
fn check_y4_identity(w1: f64, w0: f64) {
    let sum = w0 + 2.0 * w1;
    assert!(sum == 1.0, "w₀ + 2w₁ is {sum:?}, not exactly 1.0 in f64");
    assert_eq!(
        w0.to_bits(),
        (1.0 - 2.0 * w1).to_bits(),
        "w₀ is not bitwise 1 − 2w₁"
    );
}

/// Checks Yoshida-4's shipped constants: the printed digits, the identity, the kicks, and the f32 constants.
fn check_y4_shipped() {
    check_y4_identity(f64::YOSHIDA4_W1, f64::YOSHIDA4_W0);
    let printed: Vec<f64> = Y4_PRINTED.iter().map(|d| d.parse().unwrap()).collect();
    assert_eq!(
        f64::YOSHIDA4_W1.to_bits(),
        printed[0].to_bits(),
        "w₁ is not dd §3.2's {}",
        Y4_PRINTED[0]
    );
    assert_eq!(
        f64::YOSHIDA4_W0.to_bits(),
        printed[1].to_bits(),
        "w₀ is not dd §3.2's {}",
        Y4_PRINTED[1]
    );
    let c = kicks(&y4_drift());
    assert_eq!(
        f64::YOSHIDA4_KICK_1.to_bits(),
        c[0].to_bits(),
        "c₁ is not w₁/2"
    );
    assert_eq!(
        f64::YOSHIDA4_KICK_2.to_bits(),
        c[1].to_bits(),
        "c₂ is not (w₀ + w₁)/2"
    );
    for (k32, k64) in [
        (f32::YOSHIDA4_W1, f64::YOSHIDA4_W1),
        (f32::YOSHIDA4_W0, f64::YOSHIDA4_W0),
        (f32::YOSHIDA4_KICK_1, f64::YOSHIDA4_KICK_1),
        (f32::YOSHIDA4_KICK_2, f64::YOSHIDA4_KICK_2),
    ] {
        assert_eq!(
            k32.to_bits(),
            (k64 as f32).to_bits(),
            "an f32 constant is not its f64 rounded once"
        );
    }
}

// parity-tier: - (out of parity: coefficients transcribed from the published digits, checked by inspection and exact arithmetic, no backend compared)
#[test]
fn occupant_coefficients_yoshida4() {
    check_y4_shipped();
    check_y4_identity(
        Y4_PRINTED[0].parse().unwrap(),
        Y4_PRINTED[1].parse().unwrap(),
    );
}

negative_control!(
    occupant_coefficients_yoshida4,
    "RQ-405's interim digits give w₀ + 2w₁ = 0.9999999999999998",
    expected = "w₀ + 2w₁ is 0.9999999999999998, not exactly 1.0 in f64",
    check_y4_identity(1.3512071919596578, -1.7024143839193157)
);

/// Checks Yoshida-6's weights `w₁`, `w₂`, `w₃`, `w₀` against dd §3.2: the first three parse from the printed digits,
/// `w₀` is bitwise `1 − 2(w₁ + w₂ + w₃)` in f64 and agrees with its printed 15 significant digits.
fn check_y6(w: [f64; 4]) {
    for (k, name) in ["w₁", "w₂", "w₃"].iter().enumerate() {
        let printed: f64 = Y6_PRINTED[k].parse().unwrap();
        assert_eq!(
            w[k].to_bits(),
            printed.to_bits(),
            "{name} is not dd §3.2's {}",
            Y6_PRINTED[k]
        );
    }
    assert_eq!(
        w[3].to_bits(),
        (1.0 - 2.0 * (w[0] + w[1] + w[2])).to_bits(),
        "w₀ is not 1 − 2(w₁ + w₂ + w₃) in f64"
    );
    let printed: f64 = Y6_PRINTED[3].parse().unwrap();
    assert_eq!(
        format!("{:.14e}", w[3]),
        format!("{printed:.14e}"),
        "w₀ is not dd §3.2's {}",
        Y6_PRINTED[3]
    );
}

// parity-tier: - (out of parity: coefficients transcribed from the published digits, checked by inspection and exact arithmetic, no backend compared)
#[test]
fn occupant_coefficients_yoshida6() {
    check_y6([
        f64::YOSHIDA6_W1,
        f64::YOSHIDA6_W2,
        f64::YOSHIDA6_W3,
        f64::YOSHIDA6_W0,
    ]);
    let c = kicks(&y6_drift());
    for (k, shipped) in [
        f64::YOSHIDA6_KICK_1,
        f64::YOSHIDA6_KICK_2,
        f64::YOSHIDA6_KICK_3,
        f64::YOSHIDA6_KICK_4,
    ]
    .iter()
    .enumerate()
    {
        assert_eq!(
            shipped.to_bits(),
            c[k].to_bits(),
            "c{} is not (d_(i-1) + d_i)/2",
            k + 1
        );
    }
    for (k32, k64) in [
        (f32::YOSHIDA6_W1, f64::YOSHIDA6_W1),
        (f32::YOSHIDA6_W2, f64::YOSHIDA6_W2),
        (f32::YOSHIDA6_W3, f64::YOSHIDA6_W3),
        (f32::YOSHIDA6_W0, f64::YOSHIDA6_W0),
        (f32::YOSHIDA6_KICK_1, f64::YOSHIDA6_KICK_1),
        (f32::YOSHIDA6_KICK_2, f64::YOSHIDA6_KICK_2),
        (f32::YOSHIDA6_KICK_3, f64::YOSHIDA6_KICK_3),
        (f32::YOSHIDA6_KICK_4, f64::YOSHIDA6_KICK_4),
    ] {
        assert_eq!(
            k32.to_bits(),
            (k64 as f32).to_bits(),
            "an f32 constant is not its f64 rounded once"
        );
    }
}

negative_control!(
    occupant_coefficients_yoshida6,
    "w₀ taken as its printed 15 digits instead of computed",
    expected = "w₀ is not 1 − 2(w₁ + w₂ + w₃) in f64",
    check_y6([
        f64::YOSHIDA6_W1,
        f64::YOSHIDA6_W2,
        f64::YOSHIDA6_W3,
        1.31518632068391,
    ])
);

/// Checks the sequences the steppers read at `R`: the drifts and kicks of dd §3.2 in order, the f64 ones rounded once.
fn check_sequences<R: P>(y4d: [R; 3], y4c: [R; 4], y6d: [R; 7], y6c: [R; 8]) {
    let same = |got: &[R], want: Vec<f64>, what: &str| {
        let got: Vec<f64> = got.iter().map(|&x| x.into()).collect();
        let want: Vec<f64> = want.into_iter().map(|x| R::of(x).into()).collect();
        assert_eq!(got, want, "{what} at {} is not dd §3.2's", R::NAME);
    };
    same(&y4d, y4_drift().to_vec(), "Yoshida-4's drift sequence");
    same(&y4c, kicks(&y4_drift()), "Yoshida-4's kick sequence");
    same(&y6d, y6_drift().to_vec(), "Yoshida-6's drift sequence");
    same(&y6c, kicks(&y6_drift()), "Yoshida-6's kick sequence");
}

// parity-tier: - (out of parity: coefficients transcribed from the published digits, checked by inspection and exact arithmetic, no backend compared)
#[test]
fn occupant_coefficients_sequences() {
    check_sequences::<f64>(
        yoshida4::drift(),
        yoshida4::kick(),
        yoshida6::drift(),
        yoshida6::kick(),
    );
    check_sequences::<f32>(
        yoshida4::drift(),
        yoshida4::kick(),
        yoshida6::drift(),
        yoshida6::kick(),
    );
}

negative_control!(
    occupant_coefficients_sequences,
    "Yoshida-6's drift sequence with w₁ and w₃ swapped",
    expected = "Yoshida-6's drift sequence at f64 is not dd §3.2's",
    {
        let d = yoshida6::drift::<f64>();
        let swapped = [d[2], d[1], d[0], d[3], d[6], d[5], d[4]];
        check_sequences::<f64>(
            yoshida4::drift(),
            yoshida4::kick(),
            swapped,
            yoshida6::kick(),
        )
    }
);

// ── yoshida6_published ──────────────────────────────────────────────────────────────────────────────────────────

/// The Yoshida-6 block.
const Y6_SOURCE: &str = include_str!("../src/occupant/yoshida6.rs");

/// The Yoshida-4 block.
const Y4_SOURCE: &str = include_str!("../src/occupant/yoshida4.rs");

/// The citation every Yoshida block carries.
const CITATION: [&str; 3] = [
    "Yoshida, H. (1990)",
    "\"Construction of higher order symplectic\n//! integrators\"",
    "*Phys. Lett. A* 150, 262–268",
];

/// Checks that `source` carries the citation, with `extra`, the part of the paper it cites.
fn check_citation(what: &str, source: &str, extra: &str) {
    for part in CITATION.iter().chain([&extra]) {
        assert!(source.contains(part), "{what} does not cite `{part}`");
    }
}

// parity-tier: - (out of parity: coefficients transcribed from the published digits, checked by inspection and exact arithmetic, no backend compared)
#[test]
fn yoshida6_published() {
    check_y6([
        f64::YOSHIDA6_W1,
        f64::YOSHIDA6_W2,
        f64::YOSHIDA6_W3,
        f64::YOSHIDA6_W0,
    ]);
    check_citation("the Yoshida-6 block", Y6_SOURCE, "Table 1, solution A");
    check_order_conditions(&y6_drift(), Y6_BOUND, true);
    let (order, _) = fitted_order(&y6_drift(), &Y6_LADDER);
    assert_eq!(order.round(), 6.0, "Yoshida-6's fitted order is {order:.3}");
}

negative_control!(
    yoshida6_published,
    "a Yoshida-6 block without its Table 1 citation",
    expected = "the Yoshida-6 block does not cite `Table 1, solution A`",
    check_citation(
        "the Yoshida-6 block",
        &Y6_SOURCE.replace("Table 1, solution A", "Table 1"),
        "Table 1, solution A"
    )
);

// parity-tier: - (out of parity: coefficients transcribed from the published digits, checked by inspection and exact arithmetic, no backend compared)
#[test]
fn yoshida6_published_yoshida4_citation() {
    check_citation(
        "the Yoshida-4 block",
        Y4_SOURCE,
        "the fourth-order symmetric triple composition",
    );
}

negative_control!(
    yoshida6_published_yoshida4_citation,
    "a Yoshida-4 block without the paper",
    expected = "the Yoshida-4 block does not cite `Yoshida, H. (1990)`",
    check_citation(
        "the Yoshida-4 block",
        &Y4_SOURCE.replace("Yoshida, H. (1990)", "Yoshida"),
        ""
    )
);

// ── yoshida_convergence_order (dd §5 test 1a) ───────────────────────────────────────────────────────────────────

/// The Kepler-embedded fixture (dd §5 test 1): bodies 0 and 1 of masses `(1 − ε)/2` on an orbit of semi-major axis 1
/// and eccentricity 1/2, starting at apocentre about their centre of mass; body 2 of mass `ε = 10⁻⁹` at rest at
/// distance 20. Returns the state and the pair's period `2π·√(a³/(m₀ + m₁))`.
fn kepler() -> (State<f64>, f64) {
    let eps = 1e-9;
    let (m0, m1) = ((1.0 - eps) / 2.0, (1.0 - eps) / 2.0);
    let (a, e, gm): (f64, f64, f64) = (1.0, 0.5, m0 + m1);
    let sep = a * (1.0 + e);
    let v = (gm * (1.0 - e) / (a * (1.0 + e))).sqrt();
    let mu = m0 * m1 / gm;
    let s = State {
        m: [m0, m1, eps],
        r: [[-m1 / gm * sep, 0.0], [m0 / gm * sep, 0.0], [0.0, 20.0]],
        p: [[0.0, -mu * v], [0.0, mu * v], [0.0, 0.0]],
    };
    (s, 2.0 * std::f64::consts::PI * (a * a * a / gm).sqrt())
}

/// The maximum relative energy error over one orbit, `max_t |E(t) − E₀| / |E₀|`, in `n` steps of the composition of
/// drift sequence `d`.
fn max_energy_error(d: &[f64], n: usize) -> f64 {
    let (mut s, period) = kepler();
    let dt = period / n as f64;
    let mut g = Geom::new(&s.m, &s.r);
    let e0 = energy(&s.m, &s.p, &g.pair);
    let mut worst: f64 = 0.0;
    for _ in 0..n {
        (s, g) = composition(d, &s, dt, &g);
        worst = worst.max(((energy(&s.m, &s.p, &g.pair) - e0) / e0).abs());
    }
    worst
}

/// The dt ladders, in steps per orbit. The plan is unclear here (it names no ladder); chose these because each doubles
/// the steps and the finest keeps the error above f64 rounding (about 10⁻¹¹ for Yoshida-4 and 10⁻¹² for Yoshida-6).
const Y4_LADDER: [usize; 4] = [1000, 2000, 4000, 8000];
const Y6_LADDER: [usize; 4] = [150, 300, 600, 1200];

/// The least-squares slope of `log err` against `log dt` over `ladder`, and the ladder's `(steps, dt, err)`.
fn fitted_order(d: &[f64], ladder: &[usize]) -> (f64, Vec<(usize, f64, f64)>) {
    let period = kepler().1;
    let points: Vec<(usize, f64, f64)> = ladder
        .iter()
        .map(|&n| (n, period / n as f64, max_energy_error(d, n)))
        .collect();
    let xs: Vec<f64> = points.iter().map(|p| p.1.ln()).collect();
    let ys: Vec<f64> = points.iter().map(|p| p.2.ln()).collect();
    let (mx, my) = (
        xs.iter().sum::<f64>() / xs.len() as f64,
        ys.iter().sum::<f64>() / ys.len() as f64,
    );
    let num: f64 = xs.iter().zip(&ys).map(|(x, y)| (x - mx) * (y - my)).sum();
    let den: f64 = xs.iter().map(|x| (x - mx) * (x - mx)).sum();
    (num / den, points)
}

/// `x` with one unit added to the magnitude of its `n`-th significant digit.
fn digit_changed(x: f64, n: i32) -> f64 {
    x + x.signum() * 10f64.powi(x.abs().log10().floor() as i32 - n + 1)
}

/// Yoshida-4's drift sequence from `w₁`, `w₀ = 1 − 2w₁`.
fn y4_from(w1: f64) -> Vec<f64> {
    let w0 = 1.0 - 2.0 * w1;
    vec![w1, w0, w1]
}

/// Yoshida-6's drift sequence from `w₁`, `w₂`, `w₃`, `w₀ = 1 − 2(w₁ + w₂ + w₃)`.
fn y6_from(w: [f64; 3]) -> Vec<f64> {
    let w0 = 1.0 - 2.0 * (w[0] + w[1] + w[2]);
    vec![w[2], w[1], w[0], w0, w[0], w[1], w[2]]
}

/// Checks that the composition `d` fits order `order` on `ladder`, printing the ladder and the fit.
fn check_order(what: &str, d: &[f64], ladder: &[usize], order: f64) {
    let (fit, points) = fitted_order(d, ladder);
    for (n, dt, err) in &points {
        println!("{what}: {n} steps/orbit, dt {dt:.4e}, max |ΔE/E₀| {err:.3e}");
    }
    println!("{what}: fitted order {fit:.4}");
    assert_eq!(
        fit.round(),
        order,
        "{what}'s fitted order {fit:.3} does not round to {order}"
    );
}

/// The detection floor of the order test for the free coefficient `k` of `from` (shipped `w`): the smallest relative
/// change `δ`, on a quarter-decade grid from 10⁻³ to 10⁻¹⁰, whose composition fits an order that rounds below `order`.
fn detection_floor(
    from: fn(&[f64]) -> Vec<f64>,
    w: &[f64],
    k: usize,
    ladder: &[usize],
    order: f64,
) -> Option<f64> {
    (12..=40)
        .map(|q| 10f64.powf(-(q as f64) / 4.0))
        .rfind(|&delta| {
            let mut v = w.to_vec();
            v[k] *= 1.0 + delta;
            fitted_order(&from(&v), ladder).0.round() < order
        })
}

/// Yoshida-4's sequence from its free weight.
fn y4_of(w: &[f64]) -> Vec<f64> {
    y4_from(w[0])
}

/// Yoshida-6's sequence from its free weights.
fn y6_of(w: &[f64]) -> Vec<f64> {
    y6_from([w[0], w[1], w[2]])
}

/// Prints the detection floor for coefficient `k` and checks it is at most `control`, the relative change of the
/// coefficient's 4th-digit control.
fn check_floor(
    what: &str,
    from: fn(&[f64]) -> Vec<f64>,
    w: &[f64],
    k: usize,
    ladder: &[usize],
    order: f64,
) {
    let control = (digit_changed(w[k], 4) - w[k]).abs() / w[k].abs();
    let floor = detection_floor(from, w, k, ladder, order);
    println!(
        "{what}: detection floor {floor:?} (relative change), the 4th-digit control {control:.2e}"
    );
    assert!(
        floor.is_some_and(|f| f <= control),
        "{what}'s floor {floor:?} is above its control's {control:.2e}"
    );
}

// parity-tier: N (order-scaling)
#[test]
fn yoshida_convergence_order_yoshida4() {
    check_order("Yoshida-4", &y4_drift(), &Y4_LADDER, 4.0);
    check_floor(
        "Yoshida-4 w₁",
        y4_of,
        &[f64::YOSHIDA4_W1],
        0,
        &Y4_LADDER,
        4.0,
    );
}

negative_control!(
    yoshida_convergence_order_yoshida4,
    "Yoshida-4's w₁ with its 4th significant digit changed",
    expected = "does not round to 4",
    check_order(
        "Yoshida-4 (w₁ changed)",
        &y4_from(digit_changed(f64::YOSHIDA4_W1, 4)),
        &Y4_LADDER,
        4.0
    )
);

/// Yoshida-6's shipped free weights.
const Y6_FREE: [f64; 3] = [f64::YOSHIDA6_W1, f64::YOSHIDA6_W2, f64::YOSHIDA6_W3];

/// Yoshida-6's free weights with weight `k`'s 4th significant digit changed.
#[cfg(feature = "controls")]
fn y6_changed(k: usize) -> Vec<f64> {
    let mut w = Y6_FREE;
    w[k] = digit_changed(w[k], 4);
    y6_from(w)
}

macro_rules! y6_order_test {
    ($name:ident, $k:expr, $w:literal) => {
        #[test]
        fn $name() {
            check_order("Yoshida-6", &y6_drift(), &Y6_LADDER, 6.0);
            check_floor(
                concat!("Yoshida-6 ", $w),
                y6_of,
                &Y6_FREE,
                $k,
                &Y6_LADDER,
                6.0,
            );
        }

        negative_control!(
            $name,
            "Yoshida-6 with one free weight's 4th significant digit changed",
            expected = "does not round to 6",
            check_order(
                concat!("Yoshida-6 (", $w, " changed)"),
                &y6_changed($k),
                &Y6_LADDER,
                6.0
            )
        );
    };
}

y6_order_test!(yoshida_convergence_order_yoshida6_w1, 0, "w₁");
y6_order_test!(yoshida_convergence_order_yoshida6_w2, 1, "w₂");
y6_order_test!(yoshida_convergence_order_yoshida6_w3, 2, "w₃");

// ── yoshida_order_conditions (dd §5 test 1a) ────────────────────────────────────────────────────────────────────

/// An exact rational.
type Q = BigRational;

/// `x`'s exact value.
fn q(x: f64) -> Q {
    Q::from_float(x).expect("a finite coefficient")
}

/// The integer `n` as a rational.
fn qi(n: i64) -> Q {
    Q::from_integer(BigInt::from(n))
}

/// An element of the free associative algebra on `X = A₁` (degree 1) and `Y = A₃` (degree 3), truncated above degree
/// 5: each word, a string over `X` and `Y`, with its coefficient. `A₅` enters the composition's logarithm linearly,
/// as `Σw⁵·A₅`, and is not carried.
type Alg = BTreeMap<String, Q>;

/// A word's degree.
fn degree(w: &str) -> usize {
    w.chars().map(|c| if c == 'X' { 1 } else { 3 }).sum()
}

fn mul(a: &Alg, b: &Alg) -> Alg {
    let mut out = Alg::new();
    for (u, x) in a {
        for (v, y) in b {
            let w = format!("{u}{v}");
            if degree(&w) <= 5 {
                *out.entry(w).or_insert_with(Q::zero) += x * y;
            }
        }
    }
    out
}

fn add(a: &Alg, b: &Alg, k: &Q) -> Alg {
    let mut out = a.clone();
    for (w, x) in b {
        *out.entry(w.clone()).or_insert_with(Q::zero) += x * k;
    }
    out
}

/// `exp(a)` truncated at degree 5, `a` without a constant term.
fn exp(a: &Alg) -> Alg {
    let mut out = Alg::from([(String::new(), Q::one())]);
    let mut term = out.clone();
    for k in 1..=5 {
        term = mul(&term, a);
        term = term.into_iter().map(|(w, x)| (w, x / qi(k))).collect();
        out = add(&out, &term, &Q::one());
    }
    out
}

/// `log(a)` truncated at degree 5, `a` with constant term 1.
fn log(a: &Alg) -> Alg {
    let x = add(a, &Alg::from([(String::new(), Q::one())]), &-Q::one());
    let mut out = Alg::new();
    let mut power = Alg::from([(String::new(), Q::one())]);
    for k in 1..=5i64 {
        power = mul(&power, &x);
        let sign = if k % 2 == 1 { Q::one() } else { -Q::one() };
        out = add(&out, &power, &(sign / qi(k)));
    }
    out
}

/// The coefficient of `[A₁,[A₁,A₃]]` in the logarithm of the composition of `S(wᵢh) = exp(wᵢhA₁ + wᵢ³h³A₃ + …)`: the
/// multidegree-(2, 1) Lie elements are its multiples, so it is the logarithm's coefficient of the word `XXY`.
fn nested(w: &[Q]) -> Q {
    let mut p = Alg::from([(String::new(), Q::one())]);
    for wi in w {
        let gen = Alg::from([("X".to_owned(), wi.clone()), ("Y".to_owned(), wi * wi * wi)]);
        p = mul(&p, &exp(&gen));
    }
    log(&p).get("XXY").cloned().unwrap_or_else(Q::zero)
}

/// The order-condition residuals of the symmetric composition `d`, exactly: `|Σw − 1|`, `|Σw³| / Σ|w|³`, and, for
/// order 6, `|Σw⁵| / Σ|w|⁵` and the nested condition over the same coefficient with `|w|`.
fn residuals(d: &[f64], six: bool) -> Vec<(&'static str, f64)> {
    let w: Vec<Q> = d.iter().map(|&x| q(x)).collect();
    let a: Vec<Q> = w.iter().map(|x| x.abs()).collect();
    let pow = |v: &[Q], k: u32| v.iter().fold(Q::zero(), |s, x| s + num_traits_pow(x, k));
    let ratio = |n: Q, d: Q| (n / d).abs().to_f64().expect("a finite ratio");
    let mut out = vec![
        ("|Σw − 1|", (pow(&w, 1) - Q::one()).abs().to_f64().unwrap()),
        ("|Σw³| / Σ|w|³", ratio(pow(&w, 3), pow(&a, 3))),
    ];
    if six {
        out.push(("|Σw⁵| / Σ|w|⁵", ratio(pow(&w, 5), pow(&a, 5))));
        out.push(("nested [A₁,[A₁,A₃]]", ratio(nested(&w), nested(&a))));
    }
    out
}

/// `x^k`.
fn num_traits_pow(x: &Q, k: u32) -> Q {
    (0..k).fold(Q::one(), |p, _| p * x)
}

/// The bounds (dd §5 test 1a).
const Y4_BOUND: f64 = 3e-15;
const Y6_BOUND: f64 = 5e-14;

/// Checks that every order-condition residual of `d` is at most `bound`, printing them.
fn check_order_conditions(d: &[f64], bound: f64, six: bool) {
    for (what, r) in residuals(d, six) {
        println!("{what} = {r:.3e} (bound {bound:e})");
        assert!(
            r <= bound,
            "the order condition {what} = {r:.3e} exceeds {bound:e}"
        );
    }
}

// parity-tier: N (order-scaling)
#[test]
fn yoshida_order_conditions_yoshida4_shipped() {
    check_order_conditions(&y4_drift(), Y4_BOUND, false);
}

negative_control!(
    yoshida_order_conditions_yoshida4_shipped,
    "the nested condition of Yoshida-4, which a fourth-order composition does not meet",
    expected = "exceeds 3e-15",
    check_order_conditions(&y4_drift(), Y4_BOUND, true)
);

/// Yoshida-4's sequence with `w₁` (`k = 0`) or `w₀` (`k = 1`) moved by `sign` units of its 15th significant digit,
/// the other kept.
#[cfg(feature = "controls")]
fn y4_moved(k: usize, sign: f64) -> Vec<f64> {
    let (mut w1, mut w0) = (f64::YOSHIDA4_W1, f64::YOSHIDA4_W0);
    let unit = |x: f64| 10f64.powi(x.abs().log10().floor() as i32 - 14);
    if k == 0 {
        w1 += sign * unit(w1);
    } else {
        w0 += sign * unit(w0);
    }
    vec![w1, w0, w1]
}

/// Yoshida-6's sequence with free weight `k` moved by `sign` units of its 13th significant digit, `w₀` recomputed.
#[cfg(feature = "controls")]
fn y6_moved(k: usize, sign: f64) -> Vec<f64> {
    let mut w = Y6_FREE;
    w[k] += sign * 10f64.powi(w[k].abs().log10().floor() as i32 - 12);
    y6_from(w)
}

macro_rules! condition_test {
    ($name:ident, $d:expr, $bound:expr, $six:expr, $control:expr, $what:literal, $expected:literal) => {
        #[test]
        fn $name() {
            check_order_conditions(&$d, $bound, $six);
        }

        negative_control!(
            $name,
            $what,
            expected = $expected,
            check_order_conditions(&$control, $bound, $six)
        );
    };
}

condition_test!(
    yoshida_order_conditions_yoshida4_w1_up,
    y4_drift(),
    Y4_BOUND,
    false,
    y4_moved(0, 1.0),
    "Yoshida-4's w₁ up one unit of its 15th digit",
    "exceeds 3e-15"
);
condition_test!(
    yoshida_order_conditions_yoshida4_w1_down,
    y4_drift(),
    Y4_BOUND,
    false,
    y4_moved(0, -1.0),
    "Yoshida-4's w₁ down one unit of its 15th digit",
    "exceeds 3e-15"
);
condition_test!(
    yoshida_order_conditions_yoshida4_w0_up,
    y4_drift(),
    Y4_BOUND,
    false,
    y4_moved(1, 1.0),
    "Yoshida-4's w₀ up one unit of its 15th digit",
    "exceeds 3e-15"
);
condition_test!(
    yoshida_order_conditions_yoshida4_w0_down,
    y4_drift(),
    Y4_BOUND,
    false,
    y4_moved(1, -1.0),
    "Yoshida-4's w₀ down one unit of its 15th digit",
    "exceeds 3e-15"
);
condition_test!(
    yoshida_order_conditions_yoshida6_w1_up,
    y6_drift(),
    Y6_BOUND,
    true,
    y6_moved(0, 1.0),
    "Yoshida-6's w₁ up one unit of its 13th digit",
    "exceeds 5e-14"
);
condition_test!(
    yoshida_order_conditions_yoshida6_w1_down,
    y6_drift(),
    Y6_BOUND,
    true,
    y6_moved(0, -1.0),
    "Yoshida-6's w₁ down one unit of its 13th digit",
    "exceeds 5e-14"
);
condition_test!(
    yoshida_order_conditions_yoshida6_w2_up,
    y6_drift(),
    Y6_BOUND,
    true,
    y6_moved(1, 1.0),
    "Yoshida-6's w₂ up one unit of its 13th digit",
    "exceeds 5e-14"
);
condition_test!(
    yoshida_order_conditions_yoshida6_w2_down,
    y6_drift(),
    Y6_BOUND,
    true,
    y6_moved(1, -1.0),
    "Yoshida-6's w₂ down one unit of its 13th digit",
    "exceeds 5e-14"
);
condition_test!(
    yoshida_order_conditions_yoshida6_w3_up,
    y6_drift(),
    Y6_BOUND,
    true,
    y6_moved(2, 1.0),
    "Yoshida-6's w₃ up one unit of its 13th digit",
    "exceeds 5e-14"
);
condition_test!(
    yoshida_order_conditions_yoshida6_w3_down,
    y6_drift(),
    Y6_BOUND,
    true,
    y6_moved(2, -1.0),
    "Yoshida-6's w₃ down one unit of its 13th digit",
    "exceeds 5e-14"
);

// ── step_reversibility (dd §5 test 3) ───────────────────────────────────────────────────────────────────────────

/// The dt ladder. The plan is unclear here (it names no ladder); chose `10⁻¹` and `10⁻²` above the default
/// macro-step, `dt_macro = 10⁻³` (dd_integrator §2), and `10⁻³/64`, the smallest substep at the default `dt_macro` and
/// `N_max = 64`, because they reach two decades above the default macro-step and down to its smallest substep.
const DT_LADDER: [f64; 4] = [1e-1, 1e-2, 1e-3, 1e-3 / 64.0];

/// The criterion, `step_reversal_tol` (provisional), in units of the precision's epsilon.
const TOL: f64 = STEP_REVERSAL_TOL.number();

/// A fixture's dynamical time `τ`, the shortest two-body time `√(r³ / (G(mᵢ + mⱼ)))` over its pairs, `G = 1`: 1.09
/// for the generic fixture, 0.0502 for the close pair.
fn dynamical_time<R: P>(s: &State<R>) -> f64 {
    let mut tau = f64::INFINITY;
    for (i, j) in [(0, 1), (1, 2), (0, 2)] {
        let dx: f64 = s.r[i][0].into() - s.r[j][0].into();
        let dy: f64 = s.r[i][1].into() - s.r[j][1].into();
        let r = (dx * dx + dy * dy).sqrt();
        let m: f64 = s.m[i].into() + s.m[j].into();
        tau = tau.min((r * r * r / m).sqrt());
    }
    tau
}

/// The domain's lower edge at `R`, the smallest `dt/τ` at which test 3 discriminates, as `step_reversal_tol`'s proposal
/// states it: the register's `step_reversal_edge_f64` (10⁻²) and `step_reversal_edge_f32` (0.4). At the
/// edge itself and above it, dd's named controls, RK4 and the asymmetric Yoshida-4, read above the criterion
/// (`step_reversibility_domain`). Below it a control's time-asymmetry, relative `O((dt/τ)⁴)` for the asymmetric
/// Yoshida-4 and `O((dt/τ)⁶)` for RK4 (even order: the `h⁵` terms of `Φ_h` and `Φ_{−h}` cancel in `Φ_{−h}∘Φ_h`), falls
/// under the precision's rounding, and a residual under the criterion says nothing.
fn domain_edge<R: P>() -> f64 {
    if R::EPS == f64::EPSILON {
        STEP_REVERSAL_EDGE_F64.number()
    } else {
        STEP_REVERSAL_EDGE_F32.number()
    }
}

/// The domain's upper edge, the register's `step_reversal_edge_max` (1), at both precisions: above it the step's own
/// conditioning amplifies rounding towards the criterion, a symmetric step included.
fn upper_edge() -> f64 {
    STEP_REVERSAL_EDGE_MAX.number()
}

/// Burrau's (3, 4, 5) Pythagorean start at rest (dd_integrator §5's golden anchor): its steps bring pairs far closer
/// than its start's shortest two-body time says.
fn burrau<R: P>() -> State<R> {
    state(
        [3.0, 4.0, 5.0],
        [[1.0, 3.0], [-2.0, -1.0], [1.0, -1.0]],
        [[0.0; 2]; 3],
    )
}

/// An approaching pair, equal masses 1: bodies 0 and 1 a unit apart, each moving at the other with speed `v`, at
/// impact parameter `b`; the third at rest 5 away. Its start's positions do not show the approach.
fn approach<R: P>(v: f64, b: f64) -> State<R> {
    state(
        [1.0, 1.0, 1.0],
        [[-0.5, 0.0], [0.5, b], [0.0, 5.0]],
        [[v, 0.0], [-v, 0.0], [0.0, 0.0]],
    )
}

/// Test 3's fixtures: [`fixtures`], [`burrau`], and three approaches, `(v, b)` `(1, 0.05)`, `(5, 0.05)` and
/// `(2, 0.003)`.
fn reversal_fixtures<R: P>() -> [(&'static str, State<R>); 6] {
    let [a, b] = fixtures::<R>();
    [
        a,
        b,
        ("burrau", burrau()),
        ("approach", approach(1.0, 0.05)),
        ("fast approach", approach(5.0, 0.05)),
        ("grazing approach", approach(2.0, 0.003)),
    ]
}

/// The step's shortest two-body time `τ` at `dt`, the criterion's `τ`: the least `√(r³ / (G m_pair))`,
/// `G = 1`, `m_pair` the pair's two masses, over the three pairs at every position at which test 3's two steps
/// evaluate the force, `STEP(dt)` from `s` and `STEP(dt)` from its momentum-negated result, the start's included. The
/// positions are those of the f64 step, read from the square roots [`Counted`] records.
fn step_tau(step: Step<Counted>, s: &State<f64>, dt: f64) -> f64 {
    let c = State {
        m: s.m.map(Counted),
        r: s.r.map(|v| v.map(Counted)),
        p: s.p.map(|v| v.map(Counted)),
    };
    DISTANCES.with_borrow_mut(|d| d.clear());
    let (forward, g) = step_from(step, &c, Counted(dt));
    let _ = step(&negated(&forward), Counted(dt), &g);
    let distances = DISTANCES.with_borrow_mut(std::mem::take);
    let total: f64 = s.m.iter().sum();
    let mut tau = f64::INFINITY;
    for evaluation in distances.chunks(3) {
        for (k, &d2) in evaluation.iter().enumerate() {
            tau = tau.min((d2 * d2.sqrt() / (total - s.m[k])).sqrt());
        }
    }
    tau
}

/// `dt / τ` of `step` from `s` at `dt`, `τ` the step's ([`step_tau`]).
fn step_ratio(step: Step<Counted>, s: &State<f64>, dt: f64) -> f64 {
    dt / step_tau(step, s, dt)
}

/// A dt at which `step` from `s` reads `dt/τ` at `edge`, by bisection in `log dt` between `10⁻³·edge·τ₀` and
/// `edge·τ₀`, `τ₀` the start's: the end at or above `edge` when `above`, else the end below it.
fn edge_dt(step: Step<Counted>, s: &State<f64>, edge: f64, above: bool) -> f64 {
    let tau0 = dynamical_time(s);
    let (mut lo, mut hi) = (1e-3 * edge * tau0, edge * tau0);
    for _ in 0..60 {
        let mid = (lo * hi).sqrt();
        if step_ratio(step, s, mid) >= edge {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    if above {
        hi
    } else {
        lo
    }
}

/// dd test 3's residual of `step` from `s` at `dt`: `STEP(dt)`, negate `p`, `STEP(dt)`, negate `p`, its distance from
/// `s` over `(r, p)` relative to `‖s‖`, in units of `R`'s epsilon. No projection, no substepping.
fn reversal<R: P>(step: Step<R>, s: &State<R>, dt: R) -> f64 {
    let (forward, g) = step_from(step, s, dt);
    let (back, _) = step(&negated(&forward), dt, &g);
    rel_diff(&negated(&back), s) / R::EPS
}

/// A stepper at f64, at f32, and at f64 recording its force evaluations' positions.
type Steps = (Step<f64>, Step<f32>, Step<Counted>);

/// One residual: `dt/τ` with the step's `τ`, `dt`, the fixture, and the residual in `ε`.
type Residual = (f64, f64, &'static str, f64);

/// Whether `ratio` is in the domain `[lower, upper]`, both edges included.
fn in_domain(ratio: f64, lower: f64, upper: f64) -> bool {
    lower <= ratio && ratio <= upper
}

/// The residuals of `step` at `R` on every fixture of test 3: at every dt of the ladder, at the dt where `dt/τ` reaches
/// `lower` and where it last stays under `upper`, and with `dense`, at `dt = x·τ₀` for `x` 16 per decade from
/// `lower/10` to `upper`. The ladder's and the edges' are printed, those outside `[lower, upper]` labelled.
fn reversals<R: P>(
    name: &str,
    step: Step<R>,
    counted: Step<Counted>,
    (lower, upper): (f64, f64),
    dense: bool,
) -> Vec<Residual> {
    let mut out = Vec::new();
    for ((fixture, s), (_, s64)) in reversal_fixtures::<R>()
        .into_iter()
        .zip(reversal_fixtures::<f64>())
    {
        let edges = [
            edge_dt(counted, &s64, lower, true),
            edge_dt(counted, &s64, upper, false),
        ];
        for dt in DT_LADDER.into_iter().chain(edges) {
            let ratio = step_ratio(counted, &s64, dt);
            let r = reversal(step, &s, R::of(dt));
            let domain = if in_domain(ratio, lower, upper) {
                ""
            } else {
                " (outside the domain)"
            };
            println!(
                "{name} at {}, {fixture}, dt {dt:.4e} (dt/τ {ratio:.3e}): residual {r:.3e} ε{domain}",
                R::NAME
            );
            out.push((ratio, dt, fixture, r));
        }
        if dense {
            let tau0 = dynamical_time(&s64);
            let mut x = lower / 10.0;
            while x <= upper {
                let dt = x * tau0;
                out.push((
                    step_ratio(counted, &s64, dt),
                    dt,
                    fixture,
                    reversal(step, &s, R::of(dt)),
                ));
                x *= 10f64.powf(1.0 / 16.0);
            }
        }
    }
    out
}

/// The register's domain at `R`.
fn domain<R: P>() -> (f64, f64) {
    (domain_edge::<R>(), upper_edge())
}

/// Checks that `step` returns every fixture of test 3 within [`TOL`] at every dt of [`reversals`] in the domain
/// `[lower, upper]`, at `R`.
fn check_reversible_in<R: P>(
    name: &str,
    step: Step<R>,
    counted: Step<Counted>,
    edges: (f64, f64),
    dense: bool,
) {
    for (ratio, dt, fixture, r) in reversals(name, step, counted, edges, dense) {
        if in_domain(ratio, edges.0, edges.1) {
            assert!(
                r <= TOL,
                "{name}'s residual {r:.3e} ε at {}, dt {dt:.4e} (dt/τ {ratio:.3e}), {fixture} exceeds \
                 step_reversal_tol {TOL} ε",
                R::NAME
            );
        }
    }
}

/// [`check_reversible_in`] over the register's domain, at f64 and f32.
fn check_reversible(name: &str, (s64, s32, counted): Steps) {
    check_reversible_in(name, s64, counted, domain::<f64>(), false);
    check_reversible_in(name, s32, counted, domain::<f32>(), false);
}

#[test]
fn step_reversibility() {
    check_reversible("KDK", (kdk, kdk, kdk));
    check_reversible("Yoshida-4", (y4, y4, y4));
    check_reversible("Yoshida-6", (y6, y6, y6));
    // Euler, not step-reversible, printed as evidence for the criterion; dd's named controls are checked by
    // `step_reversibility_domain`.
    reversals::<f64>("Euler", euler, euler, domain::<f64>(), false);
    reversals::<f32>("Euler", euler, euler, domain::<f32>(), false);
}

negative_control!(
    step_reversibility,
    "Yoshida-4 with its stages made asymmetric (w₁, w₁, w₀)",
    expected = "exceeds step_reversal_tol",
    check_reversible(
        "Yoshida-4 asymmetric",
        (y4_asymmetric, y4_asymmetric, y4_asymmetric)
    )
);

/// KDK, Yoshida-4 and Yoshida-6 across the domains `edges64` and `edges32`, densely, at f64 and f32.
fn check_reversible_dense(edges64: (f64, f64), edges32: (f64, f64)) {
    let steppers: [(&str, Steps); 3] = [
        ("KDK", (kdk, kdk, kdk)),
        ("Yoshida-4", (y4, y4, y4)),
        ("Yoshida-6", (y6, y6, y6)),
    ];
    for (name, (s64, s32, counted)) in steppers {
        check_reversible_in(name, s64, counted, edges64, true);
        check_reversible_in(name, s32, counted, edges32, true);
    }
}

#[test]
fn step_reversibility_upper_edge() {
    check_reversible_dense(domain::<f64>(), domain::<f32>());
}

negative_control!(
    step_reversibility_upper_edge,
    "τ taken from the start's positions alone, which Burrau's and the approaches' steps outrun: dt/τ₀ up to 1",
    expected = "exceeds step_reversal_tol",
    {
        // The start's τ, as the criterion read it before: x = dt/τ₀ on the grid, in the domain when
        // x is, whatever the step's stages do.
        for (name, step) in [("Yoshida-4", y4 as Step<f64>), ("Yoshida-6", y6)] {
            for (fixture, s) in reversal_fixtures::<f64>() {
                let tau0 = dynamical_time(&s);
                let mut x = domain_edge::<f64>();
                while x <= upper_edge() {
                    let r = reversal(step, &s, x * tau0);
                    assert!(
                        r <= TOL,
                        "{name}'s residual {r:.3e} ε at dt/τ₀ {x:.3e}, {fixture} exceeds step_reversal_tol {TOL} ε"
                    );
                    x *= 10f64.powf(1.0 / 16.0);
                }
            }
        }
    }
);

/// Checks that `step`, not step-reversible, reads above [`TOL`] on every fixture of test 3 at every dt of
/// [`reversals`], densely, in `[lower, upper]` at `R`: the domain is one where test 3 can fail.
fn check_discriminates_at<R: P>(
    name: &str,
    step: Step<R>,
    counted: Step<Counted>,
    edges: (f64, f64),
) {
    for (ratio, dt, fixture, r) in reversals(name, step, counted, edges, true) {
        if in_domain(ratio, edges.0, edges.1) {
            assert!(
                r > TOL,
                "{name} reads {r:.3e} ε at {}, dt {dt:.4e} (dt/τ {ratio:.3e}), {fixture}, not above \
                 step_reversal_tol {TOL} ε: test 3 does not discriminate there",
                R::NAME
            );
        }
    }
}

/// dd test 3's controls, RK4 and the asymmetric Yoshida-4, at f64 and f32 over the domains of lower edges `edge64` and
/// `edge32` and the register's upper edge.
fn check_domain(edge64: f64, edge32: f64) {
    let y4a = "Yoshida-4 asymmetric (w₁, w₁, w₀)";
    let upper = upper_edge();
    check_discriminates_at::<f64>("RK4", rk4, rk4, (edge64, upper));
    check_discriminates_at::<f32>("RK4", rk4, rk4, (edge32, upper));
    check_discriminates_at::<f64>(y4a, y4_asymmetric, y4_asymmetric, (edge64, upper));
    check_discriminates_at::<f32>(y4a, y4_asymmetric, y4_asymmetric, (edge32, upper));
}

#[test]
fn step_reversibility_domain() {
    check_domain(domain_edge::<f64>(), domain_edge::<f32>());
}

negative_control!(
    step_reversibility_domain,
    "the f32 edge taken down to dt/τ 0.2, where RK4 reads under the criterion",
    expected = "test 3 does not discriminate there",
    check_domain(domain_edge::<f64>(), 0.2)
);

/// The integrator's occupants and their constants, written from the requirements, not from the
/// implementation:
/// - The occupant table, transcribed here from integrator_contract Part 2 and Part 2a, against what each
///   built occupant advertises and binds by default; controls: Yoshida-4 `step_reversible` false, KDK
///   `run_reversible` true.
/// - Euler is in no tier default and no production list, and is the debug selection's.
/// - The profile's readers return Part 2's definition (drift, the two reversibility gates,
///   cost, the error exponent and FTLE confidence), each read from the profile.
/// - The constants: the shipped constants parse from dd_integrator §3.2's printed digits; Yoshida-4's `w₁` is the
///   correctly rounded f64 of `1/(2 − 2^{1/3})`, checked exactly; `w₀` is bitwise `1 − 2w₁` and `w₀ + 2w₁ == 1.0`;
///   Yoshida-6's `w₀ = 1 − 2(w₁ + w₂ + w₃)`; the kicks are `(d_{i−1} + dᵢ)/2`; controls: printed digits that
///   are not correctly rounded, and `w₁`'s f64 neighbour.
/// - The citation: the Yoshida blocks carry Yoshida (1990)'s citation, Yoshida-6 its Table 1, solution A; the negative
///   weights are Yoshida-4's `w₀` and Yoshida-6's `w₁`.
/// - The order conditions, evaluated exactly in rational arithmetic on the shipped f64 constants, the
///   nested fifth-order one by an independent BCH expansion in the free algebra truncated at weight 5; and the
///   convergence order on a Kepler-embedded fixture of the test's own, with the 4th-significant-digit controls.
/// - Step reversibility: dd §5 test 3 per dt over a dense grid of `dt/τ` inside the criterion's domain, on the test's
///   own fixtures, at f64 and f32: KDK, Yoshida-4 and Yoshida-6 at or below `step_reversal_tol`, and the asymmetric
///   controls (RK4, and Yoshida-4 with its stages made asymmetric `(w₁, w₁, w₀)`) above it at each dt, not only on the
///   worst residual, over the closed domain `[edge, step_reversal_edge_max]` at 16 points per decade with both edges,
///   and the top decade at 64; the tolerance and the three edges are read from the register through `validation`.
///   `τ` is the step's, as `step_reversal_tol` defines it: the least two-body time over every position at which test 3
///   evaluates the force, recorded by the test's own f64 rules of dd §3.2, checked to end where the shipped steps end. The
///   fixtures include two approaching pairs, which the start's `τ` does not see; the upper-edge control reads `τ` from
///   the start alone and fails there.
mod occupant_constants {
    use std::collections::BTreeMap;

    use kernel::occupant::table::{default_occupant, table, Binding, Built, Tier};
    use kernel::occupant::{
        CapabilityProfile, DebugOccupant, Geom, Occupant, Selection, State, StepReal,
        StepperCoefficients,
    };
    use kernel::physics::energy::energy;
    use num_bigint::BigInt;
    use num_rational::BigRational;
    use spirv_std::num_traits::{Signed, ToPrimitive, Zero};
    use validation::{
        negative_control, STEP_REVERSAL_EDGE_F32, STEP_REVERSAL_EDGE_F64, STEP_REVERSAL_EDGE_MAX,
        STEP_REVERSAL_TOL,
    };

    // ── The table ────────────────────────────────────────────────────────────────────────────────────────────────────

    /// A default binding as Part 2 / Part 2a's last column gives it.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Default_ {
        Tiers(Tier, Tier),
        Validation,
        Debug,
        CloseEncounter,
        Future,
    }

    /// One row as the test transcribes it: name, order, force evals, symplectic, step-reversible, run-reversible, owns time
    /// mapping, default.
    type Spec = (&'static str, u32, u32, bool, bool, bool, bool, Default_);

    /// integrator_contract Part 2's five rows and Part 2a's two ("The table gains two rows"), transcribed by the test. Part 2's
    /// steppers own no time mapping (the wrapper's model); both Aarseth–Zare rows do (Part 2a).
    const SPEC: [Spec; 7] = [
        ("Euler", 1, 1, false, false, false, false, Default_::Debug),
        (
            "KDK",
            2,
            1,
            true,
            true,
            false,
            false,
            Default_::Tiers(Tier::Potato, Tier::Low),
        ),
        (
            "Yoshida-4",
            4,
            3,
            true,
            true,
            false,
            false,
            Default_::Tiers(Tier::Medium, Tier::High),
        ),
        (
            "Yoshida-6",
            6,
            7,
            true,
            true,
            false,
            false,
            Default_::Tiers(Tier::Ultra, Tier::Extreme),
        ),
        (
            "RK4",
            4,
            4,
            false,
            false,
            false,
            false,
            Default_::Validation,
        ),
        (
            "AZ+RK4",
            4,
            4,
            false,
            false,
            false,
            true,
            Default_::CloseEncounter,
        ),
        ("AZ+TTL", 2, 1, true, true, false, true, Default_::Future),
    ];

    fn spec_profile(s: &Spec) -> CapabilityProfile {
        CapabilityProfile {
            order: s.1,
            force_evals: s.2,
            symplectic: s.3,
            step_reversible: s.4,
            run_reversible: s.5,
            owns_time_mapping: s.6,
        }
    }

    fn binding_of(b: Binding) -> Default_ {
        match b {
            Binding::Tiers { from, to } => Default_::Tiers(from, to),
            Binding::ValidationCrossCheck => Default_::Validation,
            Binding::DebugOnly => Default_::Debug,
            Binding::CloseEncounter => Default_::CloseEncounter,
            Binding::AllowedFuture => Default_::Future,
        }
    }

    /// What the build advertises, row by row in Part 2 / Part 2a's order: the profile each built occupant's own selection
    /// returns (the table's for the two Aarseth–Zare rows, not built here), its default, and whether it is built.
    fn advertised() -> Vec<(CapabilityProfile, Default_, bool)> {
        table()
            .iter()
            .map(|row| {
                let (profile, built) = match row.built {
                    Built::Stepper(sel) => {
                        assert_eq!(
                            sel.profile(),
                            row.profile,
                            "{}'s selection advertises a profile other than its row's",
                            row.name
                        );
                        (sel.profile(), true)
                    }
                    Built::Regularised | Built::NotBuilt => (row.profile, false),
                };
                (profile, binding_of(row.binding), built)
            })
            .collect()
    }

    /// The advertised rows equal the test's transcription; the five steppers are built and AZ + TTL is not.
    fn check_table(rows: &[(CapabilityProfile, Default_, bool)]) {
        assert_eq!(rows.len(), SPEC.len(), "the table has {} rows", rows.len());
        for (spec, (profile, default, _)) in SPEC.iter().zip(rows) {
            let want = spec_profile(spec);
            assert_eq!(
                want.step_reversible, profile.step_reversible,
                "{}'s step_reversible differs from Part 2",
                spec.0
            );
            assert_eq!(
                want.run_reversible, profile.run_reversible,
                "{}'s run_reversible differs from Part 2",
                spec.0
            );
            assert_eq!(*profile, want, "{}'s profile differs from Part 2", spec.0);
            assert_eq!(*default, spec.7, "{}'s default differs from Part 2", spec.0);
        }
        let built: Vec<bool> = rows.iter().map(|r| r.2).collect();
        assert_eq!(
            built,
            [true, true, true, true, true, false, false],
            "built rows"
        );
    }

    #[test]
    fn occupant_profiles_equal_part_2() {
        check_table(&advertised());
        // Each production occupant and the debug one, through its own enum, equal the transcription by name.
        let by_name: BTreeMap<&str, CapabilityProfile> =
            SPEC.iter().map(|s| (s.0, spec_profile(s))).collect();
        assert_eq!(Occupant::Kdk.profile(), by_name["KDK"]);
        assert_eq!(Occupant::Yoshida4.profile(), by_name["Yoshida-4"]);
        assert_eq!(Occupant::Yoshida6.profile(), by_name["Yoshida-6"]);
        assert_eq!(Occupant::Rk4.profile(), by_name["RK4"]);
        assert_eq!(DebugOccupant::Euler.profile(), by_name["Euler"]);
        // Exactly one run-reversible occupant exists, logH's TTL mode, which is not a stepper: none here.
        assert!(SPEC.iter().all(|s| !s.5));
    }

    negative_control!(
        occupant_profiles_equal_part_2,
        "a table giving Yoshida-4 step_reversible false",
        expected = "Yoshida-4's step_reversible differs from Part 2",
        {
            let mut rows = advertised();
            rows[2].0.step_reversible = false;
            check_table(&rows);
        }
    );

    mod kdk_run_reversible {
        use super::*;
        negative_control!(
            occupant_profiles_equal_part_2,
            "a table giving KDK run_reversible true",
            expected = "KDK's run_reversible differs from Part 2",
            {
                let mut rows = advertised();
                rows[1].0.run_reversible = true;
                check_table(&rows);
            }
        );
    }

    /// Each tier's default stepper is Part 2's (KDK Potato–Low, Yoshida-4 Medium–High, Yoshida-6 Ultra–Extreme), and no
    /// tier default and no production occupant is Euler; Euler is the debug selection.
    fn check_defaults(default: impl Fn(Tier) -> Selection, production: &[Selection]) {
        let euler = DebugOccupant::Euler.profile();
        for t in Tier::ALL {
            let want = match t {
                Tier::Potato | Tier::Low => Occupant::Kdk,
                Tier::Medium | Tier::High => Occupant::Yoshida4,
                Tier::Ultra | Tier::Extreme => Occupant::Yoshida6,
            };
            let got = default(t);
            assert!(
                got.profile() != euler && !matches!(got, Selection::Debug(_)),
                "tier {t:?} defaults to Euler"
            );
            assert_eq!(got, Selection::Production(want), "tier {t:?}'s default");
        }
        for s in production {
            assert!(
                !matches!(s, Selection::Debug(_)) && s.profile() != euler,
                "the production list offers Euler"
            );
        }
    }

    fn production() -> Vec<Selection> {
        Occupant::PRODUCTION
            .iter()
            .map(|&o| Selection::Production(o))
            .collect()
    }

    #[test]
    fn occupant_euler_debug_only() {
        check_defaults(
            |t| Selection::Production(default_occupant(t)),
            &production(),
        );
        assert_eq!(DebugOccupant::DEBUG, [DebugOccupant::Euler]);
        assert_eq!(
            Selection::Debug(DebugOccupant::Euler).profile(),
            spec_profile(&SPEC[0])
        );
        assert!(!Selection::Debug(DebugOccupant::Euler).profile().symplectic);
        // The production list is exactly Part 2's other four steppers.
        assert_eq!(
            Occupant::PRODUCTION,
            [
                Occupant::Kdk,
                Occupant::Yoshida4,
                Occupant::Yoshida6,
                Occupant::Rk4
            ]
        );
    }

    negative_control!(
        occupant_euler_debug_only,
        "a production list offering Euler",
        expected = "the production list offers Euler",
        {
            let mut p = production();
            p.push(Selection::Debug(DebugOccupant::Euler));
            check_defaults(|t| Selection::Production(default_occupant(t)), &p);
        }
    );

    mod euler_default {
        use super::*;
        negative_control!(
            occupant_euler_debug_only,
            "Potato defaulting to Euler",
            expected = "tier Potato defaults to Euler",
            check_defaults(
                |t| match t {
                    Tier::Potato => Selection::Debug(DebugOccupant::Euler),
                    t => Selection::Production(default_occupant(t)),
                },
                &production()
            )
        );
    }

    // ── The readers ──────────────────────────────────────────────────────────────────────────────────────────────────

    /// What Part 2 says a feature reads from a profile, written from its text: drift is a dynamics diagnostic on a
    /// symplectic occupant; the reversibility diagnostic gates on `step_reversible`, the reversibility test on
    /// `run_reversible`; a run's cost is `total_substeps · force_evals`; the error exponent is `order`; FTLE confidence is
    /// `(symplectic, saturated, order)`.
    fn check_readers(exponent: impl Fn(&CapabilityProfile) -> u32) {
        for s in &SPEC {
            let p = spec_profile(s);
            assert_eq!(p.drift_reads_dynamics(), s.3, "{}: drift", s.0);
            assert_eq!(p.reversibility_diagnostic(), s.4, "{}: diagnostic", s.0);
            assert_eq!(p.reversibility_test(), s.5, "{}: test", s.0);
            assert_eq!(p.substeps_follow_wrapper(), !s.6, "{}: substep law", s.0);
            for n in [0u32, 1, 7, u32::MAX] {
                assert_eq!(
                    p.force_evaluations(n),
                    u64::from(n) * u64::from(s.2),
                    "{}: cost of {n}",
                    s.0
                );
            }
            assert_eq!(
                p.error_exponent(),
                exponent(&p),
                "{}: the error exponent is not the order",
                s.0
            );
            for sat in [false, true] {
                let f = p.ftle_confidence(sat);
                assert_eq!(
                    (f.volume_preserving, f.saturated, f.error_exponent),
                    (s.3, sat, s.1),
                    "{}: FTLE confidence",
                    s.0
                );
            }
        }
    }

    #[test]
    fn capability_profile_readers() {
        check_readers(|p| p.order);
        // Part 2 carries the definition the readers implement.
        let contract = include_str!("../../../docs/contracts/principia_integrator_contract.md");
        let part2 = contract
            .split("## Part 2 — Occupants and the capability profile")
            .nth(1)
            .and_then(|s| s.split("\n## ").next())
            .expect("Part 2");
        for needle in [
            "What the profile's `order` sets",
            "REQ-INT-078",
            "total_substeps_log2",
            "**FTLE confidence**",
        ] {
            assert!(part2.contains(needle), "Part 2 lacks {needle}");
        }
    }

    negative_control!(
        capability_profile_readers,
        "an error exponent read as force_evals",
        expected = "the error exponent is not the order",
        check_readers(|p| p.force_evals)
    );

    // ── The constants ────────────────────────────────────────────────────────────────────────────────────────────────

    fn parse(s: &str) -> f64 {
        s.replace('−', "-").parse().expect("a printed digit string")
    }

    /// `x` exactly, as a rational.
    fn q(x: f64) -> BigRational {
        BigRational::from_float(x).expect("finite")
    }

    /// Yoshida-4's identity: `w₀` bitwise `1 − 2w₁` and `w₀ + 2w₁` exactly 1 in f64.
    fn check_y4_identity(w1: f64, w0: f64) {
        assert_eq!(
            w0.to_bits(),
            (1.0 - 2.0 * w1).to_bits(),
            "w₀ is not 1 − 2w₁"
        );
        let sum = w0 + 2.0 * w1;
        assert!(sum == 1.0, "w₀ + 2w₁ = {sum:?}, not 1.0");
    }

    /// `w` is the correctly rounded f64 of `x = 1/(2 − 2^{1/3})`: `x` lies strictly between the midpoints of `w` with its
    /// neighbours. `x ↦ 2 − 1/x` is increasing on `x > 0`, and so is cubing, so `lo < x < hi` iff
    /// `(2 − 1/lo)³ < 2 < (2 − 1/hi)³`, in exact rationals.
    fn check_correctly_rounded(w: f64) {
        let (below, above) = (
            f64::from_bits(w.to_bits() - 1),
            f64::from_bits(w.to_bits() + 1),
        );
        let two = BigRational::from_integer(BigInt::from(2));
        let lo = (q(below) + q(w)) / &two;
        let hi = (q(w) + q(above)) / &two;
        let c = |m: &BigRational| {
            let t = &two - m.recip();
            &t * &t * &t
        };
        assert!(
            c(&lo) < two && two < c(&hi),
            "w₁ = {w:?} is not 1/(2 − 2^(1/3)) correctly rounded"
        );
    }

    #[test]
    fn occupant_coefficients_yoshida4() {
        let (w1, w0) = (f64::YOSHIDA4_W1, f64::YOSHIDA4_W0);
        assert_eq!(w1.to_bits(), parse("1.3512071919596575").to_bits());
        assert_eq!(w0.to_bits(), parse("−1.702414383919315").to_bits());
        check_y4_identity(w1, w0);
        check_correctly_rounded(w1);
        // The kicks [w₁/2, (w₀+w₁)/2, (w₀+w₁)/2, w₁/2].
        assert_eq!(f64::YOSHIDA4_KICK_1.to_bits(), (w1 / 2.0).to_bits());
        assert_eq!(f64::YOSHIDA4_KICK_2.to_bits(), ((w0 + w1) / 2.0).to_bits());
    }

    negative_control!(
        occupant_coefficients_yoshida4,
        "'s interim digits, 1.3512071919596578 and −1.7024143839193157",
        expected = "0.9999999999999998, not 1.0",
        {
            let (w1, w0) = (parse("1.3512071919596578"), parse("−1.7024143839193157"));
            let sum = w0 + 2.0 * w1;
            assert!(
                sum == 0.9999999999999998,
                "the interim digits sum to {sum:?}"
            );
            // Their w₀ is not 1 − 2w₁ either; the sum is the requirement's named failure, checked first.
            assert!(sum == 1.0, "w₀ + 2w₁ = {sum:?}, not 1.0");
            check_y4_identity(w1, w0);
        }
    );

    mod y4_not_correctly_rounded {
        use super::*;
        negative_control!(
            occupant_coefficients_yoshida4,
            "w₁'s f64 neighbour above",
            expected = "is not 1/(2 − 2^(1/3)) correctly rounded",
            check_correctly_rounded(f64::from_bits(f64::YOSHIDA4_W1.to_bits() + 1))
        );
    }

    mod y4_interim_not_correctly_rounded {
        use super::*;
        negative_control!(
            occupant_coefficients_yoshida4,
            "'s interim w₁, 1.3512071919596578",
            expected = "is not 1/(2 − 2^(1/3)) correctly rounded",
            check_correctly_rounded(parse("1.3512071919596578"))
        );
    }

    /// Yoshida-6's weights: the printed `w₁`, `w₂`, `w₃`, and `w₀ = 1 − 2(w₁ + w₂ + w₃)` in f64, which §3.2 prints to 15
    /// significant digits.
    fn check_y6(w: [f64; 4]) {
        let [w1, w2, w3, w0] = w;
        assert_eq!(w1.to_bits(), parse("−1.17767998417887").to_bits(), "w₁");
        assert_eq!(w2.to_bits(), parse("0.235573213359357").to_bits(), "w₂");
        assert_eq!(w3.to_bits(), parse("0.784513610477560").to_bits(), "w₃");
        assert_eq!(
            w0.to_bits(),
            (1.0 - 2.0 * (w1 + w2 + w3)).to_bits(),
            "w₀ is not 1 − 2(w₁ + w₂ + w₃)"
        );
        // The printed w₀, 1.31518632068391, is w₀ to its 15 digits.
        assert!(
            (w0 - 1.31518632068391).abs() <= 0.5e-14,
            "w₀ = {w0:?} does not print as 1.31518632068391"
        );
    }

    #[test]
    fn occupant_coefficients_yoshida6() {
        let w = [
            f64::YOSHIDA6_W1,
            f64::YOSHIDA6_W2,
            f64::YOSHIDA6_W3,
            f64::YOSHIDA6_W0,
        ];
        check_y6(w);
        // The kicks cᵢ = (d_{i−1} + dᵢ)/2 of d = [w₃, w₂, w₁, w₀, w₁, w₂, w₃], d₀ = d₈ = 0.
        let d = [w[2], w[1], w[0], w[3], w[0], w[1], w[2]];
        let c: Vec<f64> = (0..8)
            .map(|i| {
                let a = if i == 0 { 0.0 } else { d[i - 1] };
                let b = if i == 7 { 0.0 } else { d[i] };
                (a + b) / 2.0
            })
            .collect();
        let shipped = [
            f64::YOSHIDA6_KICK_1,
            f64::YOSHIDA6_KICK_2,
            f64::YOSHIDA6_KICK_3,
            f64::YOSHIDA6_KICK_4,
        ];
        for i in 0..4 {
            assert_eq!(shipped[i].to_bits(), c[i].to_bits(), "kick {}", i + 1);
            assert_eq!(
                c[i].to_bits(),
                c[7 - i].to_bits(),
                "kick {} symmetric",
                i + 1
            );
        }
    }

    negative_control!(
        occupant_coefficients_yoshida6,
        "w₀ taken as the printed 1.31518632068391 rather than computed",
        expected = "w₀ is not 1 − 2(w₁ + w₂ + w₃)",
        check_y6([
            f64::YOSHIDA6_W1,
            f64::YOSHIDA6_W2,
            f64::YOSHIDA6_W3,
            1.31518632068391
        ])
    );

    mod y6_w3_digit {
        use super::*;
        negative_control!(
            occupant_coefficients_yoshida6,
            "w₃ with its last printed digit changed",
            expected = "w₃",
            check_y6([
                f64::YOSHIDA6_W1,
                f64::YOSHIDA6_W2,
                0.784513610477561,
                f64::YOSHIDA6_W0
            ])
        );
    }

    // ── The citation ─────────────────────────────────────────────────────────────────────────────────────────────────

    /// `source` carries Yoshida (1990)'s citation, and `extra`.
    fn check_citation(what: &str, source: &str, extra: &str) {
        // The text with its comment markers and markdown emphasis removed and its line breaks joined.
        let plain = source
            .lines()
            .map(|l| {
                l.trim()
                    .trim_start_matches("//!")
                    .trim_start_matches("///")
                    .trim()
            })
            .collect::<Vec<_>>()
            .join(" ")
            .replace('*', "");
        for needle in [
            "Yoshida, H. (1990)",
            "Construction of higher order symplectic integrators",
            "Phys. Lett. A 150, 262–268",
            extra,
        ] {
            assert!(
                plain.contains(needle),
                "{what} lacks the citation: {needle}"
            );
        }
    }

    #[test]
    fn yoshida6_published() {
        check_citation(
            "yoshida6.rs",
            include_str!("../src/occupant/yoshida6.rs"),
            "Table 1, solution A",
        );
        check_citation(
            "yoshida4.rs",
            include_str!("../src/occupant/yoshida4.rs"),
            "1 / (2 − 2^{1/3})",
        );
        // The section that prints the digits carries it too.
        let dd = include_str!("../../../docs/design/principia_dd_integrator.md");
        let s32 = dd
            .split("### 3.2 Occupants")
            .nth(1)
            .and_then(|s| s.split("### 3.3").next())
            .expect("§3.2");
        check_citation("dd §3.2", s32, "Table 1, solution A");
        // The negative weight's label: Yoshida-4's w₀ and Yoshida-6's w₁, the others positive.
        const {
            assert!(f64::YOSHIDA4_W0 < 0.0 && f64::YOSHIDA4_W1 > 0.0);
            assert!(f64::YOSHIDA6_W1 < 0.0);
            assert!(f64::YOSHIDA6_W0 > 0.0 && f64::YOSHIDA6_W2 > 0.0 && f64::YOSHIDA6_W3 > 0.0);
        }
        assert!(
            !include_str!("../../../docs/contracts/principia_integrator_contract.md")
                .lines()
                .any(|l| l.contains("w₂ < 0") && !l.contains("*Was:*"))
        );
    }

    negative_control!(
        yoshida6_published,
        "the KDK block, which cites nothing",
        expected = "lacks the citation",
        check_citation(
            "kdk.rs",
            include_str!("../src/occupant/kdk.rs"),
            "Table 1, solution A"
        )
    );

    // ── The order conditions, exactly ────────────────────────────────────────────────────────────────────────────────

    /// The Yoshida-4 bound and the Yoshida-6 bound on the order conditions' residuals.
    const Y4_BOUND: f64 = 3e-15;
    const Y6_BOUND: f64 = 5e-14;

    /// A non-commutative polynomial in `A₁`, `A₃`, `A₅` (letters 1, 3, 5, of weights 1, 3, 5), truncated at weight 5.
    type Poly = BTreeMap<Vec<u8>, BigRational>;

    fn weight(w: &[u8]) -> u32 {
        w.iter().map(|&l| u32::from(l)).sum()
    }

    fn add_into(a: &mut Poly, b: &Poly, k: &BigRational) {
        for (w, c) in b {
            let e = a.entry(w.clone()).or_insert_with(BigRational::zero);
            *e += c * k;
        }
        a.retain(|_, c| !c.is_zero());
    }

    fn mul(a: &Poly, b: &Poly) -> Poly {
        let mut out = Poly::new();
        for (wa, ca) in a {
            for (wb, cb) in b {
                if weight(wa) + weight(wb) <= 5 {
                    let mut w = wa.clone();
                    w.extend_from_slice(wb);
                    let e = out.entry(w).or_insert_with(BigRational::zero);
                    *e += ca * cb;
                }
            }
        }
        out.retain(|_, c| !c.is_zero());
        out
    }

    fn one() -> Poly {
        Poly::from([(Vec::new(), BigRational::from_integer(1.into()))])
    }

    fn int(n: i64) -> BigRational {
        BigRational::from_integer(n.into())
    }

    /// `exp(x)`, `x` without constant term, truncated at weight 5.
    fn exp(x: &Poly) -> Poly {
        // term = x^k / k!
        let mut out = one();
        let mut term = one();
        for k in 1..=5 {
            let mut next = Poly::new();
            add_into(&mut next, &mul(&term, x), &(int(1) / int(k)));
            term = next;
            add_into(&mut out, &term, &int(1));
        }
        out
    }

    /// `log(y)`, `y` with constant term 1, truncated at weight 5.
    fn log(y: &Poly) -> Poly {
        let mut z = y.clone();
        add_into(&mut z, &one(), &int(-1));
        let mut out = Poly::new();
        let mut term = one();
        for k in 1..=5i64 {
            term = mul(&term, &z);
            let sign = if k % 2 == 1 { 1 } else { -1 };
            add_into(&mut out, &term, &(int(sign) / int(k)));
        }
        out
    }

    /// The composition of symmetric second-order steps `S(wᵢh) = exp(wᵢA₁ + wᵢ³A₃ + wᵢ⁵A₅)` (the `h` powers carried by
    /// the weights), its logarithm's coefficient of `[A₁,[A₁,A₃]] = A₁A₁A₃ − 2A₁A₃A₁ + A₃A₁A₁`, read off the word `A₁A₁A₃`,
    /// which no other weight-5 Lie element in these letters contains (the only other is `A₅`).
    fn nested(w: &[BigRational]) -> BigRational {
        let mut y = one();
        for wi in w {
            let w3 = wi * wi * wi;
            let w5 = &w3 * wi * wi;
            let x = Poly::from([(vec![1], wi.clone()), (vec![3], w3), (vec![5], w5)]);
            y = mul(&y, &exp(&x));
        }
        let l = log(&y);
        // The log of a symmetric composition is odd: no weight-2 or weight-4 terms (a check of the algebra itself).
        assert!(
            l.keys().all(|k| weight(k) % 2 == 1),
            "the composition's log has even terms"
        );
        let c113 = l
            .get(&vec![1, 1, 3])
            .cloned()
            .unwrap_or_else(BigRational::zero);
        let c131 = l
            .get(&vec![1, 3, 1])
            .cloned()
            .unwrap_or_else(BigRational::zero);
        let c311 = l
            .get(&vec![3, 1, 1])
            .cloned()
            .unwrap_or_else(BigRational::zero);
        assert!(
            c131 == -(int(2) * &c113) && c311 == c113,
            "the weight-5 part in A₁, A₃ is not a multiple of [A₁,[A₁,A₃]]"
        );
        c113
    }

    fn ratio(a: &BigRational, b: &BigRational) -> f64 {
        (a.abs() / b.abs()).to_f64().expect("finite")
    }

    /// The order conditions of the drift sequence `d`, exactly on its f64 values: `|Σw − 1|`, `|Σw³|/Σ|w|³`, and, when
    /// `sixth`, `|Σw⁵|/Σ|w|⁵` and the nested one; each at most `bound`.
    fn check_conditions(what: &str, d: &[f64], bound: f64, sixth: bool) -> Vec<f64> {
        let w: Vec<BigRational> = d.iter().map(|&x| q(x)).collect();
        let a: Vec<BigRational> = w.iter().map(|x| x.abs()).collect();
        let pow = |v: &[BigRational], n: u32| -> BigRational {
            v.iter()
                .map(|x| (0..n).fold(int(1), |acc, _| acc * x))
                .fold(BigRational::zero(), |acc, x| acc + x)
        };
        let mut r = vec![
            (pow(&w, 1) - int(1)).abs().to_f64().expect("finite"),
            ratio(&pow(&w, 3), &pow(&a, 3)),
        ];
        if sixth {
            r.push(ratio(&pow(&w, 5), &pow(&a, 5)));
            r.push(ratio(&nested(&w), &nested(&a)));
        }
        println!(
            "{what}: order-condition residuals {:?}",
            r.iter().map(|x| format!("{x:.3e}")).collect::<Vec<_>>()
        );
        for (i, x) in r.iter().enumerate() {
            assert!(
                *x <= bound,
                "{what}: condition {i} reads {x:.3e}, which exceeds {bound:e}"
            );
        }
        r
    }

    fn y4_d(w1: f64, w0: f64) -> Vec<f64> {
        vec![w1, w0, w1]
    }

    fn y6_d(w1: f64, w2: f64, w3: f64) -> Vec<f64> {
        let w0 = 1.0 - 2.0 * (w1 + w2 + w3);
        vec![w3, w2, w1, w0, w1, w2, w3]
    }

    #[test]
    fn yoshida_order_conditions() {
        // The digit mover the controls use moves the digit it names.
        assert!((moved(1.3512071919596575, 15, 1.0) - 1.3512071919596675).abs() < 1e-15);
        assert!((moved(-1.17767998417887, 13, -1.0) - -1.17767998417987).abs() < 1e-15);
        let r4 = check_conditions(
            "Yoshida-4",
            &y4_d(f64::YOSHIDA4_W1, f64::YOSHIDA4_W0),
            Y4_BOUND,
            false,
        );
        assert_eq!(r4[0], 0.0, ": Σw = 1 exactly");
        let r6 = check_conditions(
            "Yoshida-6",
            &y6_d(f64::YOSHIDA6_W1, f64::YOSHIDA6_W2, f64::YOSHIDA6_W3),
            Y6_BOUND,
            true,
        );
        // The BCH expansion is not vacuous: on Yoshida-4, a fourth-order composition, the fifth-order conditions read
        // order 1, far from rounding.
        let w: Vec<BigRational> = y4_d(f64::YOSHIDA4_W1, f64::YOSHIDA4_W0)
            .iter()
            .map(|&x| q(x))
            .collect();
        let a: Vec<BigRational> = w.iter().map(|x| x.abs()).collect();
        let n4 = ratio(&nested(&w), &nested(&a));
        println!("Yoshida-4's nested fifth-order condition (not one of its conditions): {n4:.3e}");
        assert!(n4 > 1e-3, "the nested condition is vacuous");
        assert_eq!(r6.len(), 4);
    }

    /// `x` moved by `k` units of its `n`th significant digit.
    fn moved(x: f64, n: i32, k: f64) -> f64 {
        let e = x.abs().log10().floor() as i32;
        x + k * 10f64.powi(e - n + 1)
    }

    macro_rules! condition_control {
        ($name:ident, $what:literal, $d:expr, $bound:expr, $sixth:expr) => {
            mod $name {
                use super::*;
                negative_control!(
                    yoshida_order_conditions,
                    $what,
                    expected = "which exceeds",
                    {
                        check_conditions($what, &$d, $bound, $sixth);
                    }
                );
            }
        };
    }

    // Yoshida-4: each coefficient one unit of its 15th significant digit, each way (w₀ not recomputed: recomputing it
    // restores Σw = 1 and leaves Σw³ the only condition, which the 15th digit of w₁ moves by ~1e-14 too).
    condition_control!(
        y4_w1_up,
        "Yoshida-4 w₁ +1 unit of digit 15",
        y4_d(moved(f64::YOSHIDA4_W1, 15, 1.0), f64::YOSHIDA4_W0),
        Y4_BOUND,
        false
    );
    condition_control!(
        y4_w1_down,
        "Yoshida-4 w₁ −1 unit of digit 15",
        y4_d(moved(f64::YOSHIDA4_W1, 15, -1.0), f64::YOSHIDA4_W0),
        Y4_BOUND,
        false
    );
    condition_control!(
        y4_w0_up,
        "Yoshida-4 w₀ +1 unit of digit 15",
        y4_d(f64::YOSHIDA4_W1, moved(f64::YOSHIDA4_W0, 15, 1.0)),
        Y4_BOUND,
        false
    );
    condition_control!(
        y4_w0_down,
        "Yoshida-4 w₀ −1 unit of digit 15",
        y4_d(f64::YOSHIDA4_W1, moved(f64::YOSHIDA4_W0, 15, -1.0)),
        Y4_BOUND,
        false
    );
    condition_control!(
        y4_w1_up_recomputed,
        "Yoshida-4 w₁ +1 unit of digit 15, w₀ recomputed",
        {
            let w1 = moved(f64::YOSHIDA4_W1, 15, 1.0);
            y4_d(w1, 1.0 - 2.0 * w1)
        },
        Y4_BOUND,
        false
    );
    // Yoshida-6: w₁, w₂, w₃ one unit of their 13th significant digit, each way, w₀ recomputed.
    condition_control!(
        y6_w1_up,
        "Yoshida-6 w₁ +1 unit of digit 13",
        y6_d(
            moved(f64::YOSHIDA6_W1, 13, 1.0),
            f64::YOSHIDA6_W2,
            f64::YOSHIDA6_W3
        ),
        Y6_BOUND,
        true
    );
    condition_control!(
        y6_w1_down,
        "Yoshida-6 w₁ −1 unit of digit 13",
        y6_d(
            moved(f64::YOSHIDA6_W1, 13, -1.0),
            f64::YOSHIDA6_W2,
            f64::YOSHIDA6_W3
        ),
        Y6_BOUND,
        true
    );
    condition_control!(
        y6_w2_up,
        "Yoshida-6 w₂ +1 unit of digit 13",
        y6_d(
            f64::YOSHIDA6_W1,
            moved(f64::YOSHIDA6_W2, 13, 1.0),
            f64::YOSHIDA6_W3
        ),
        Y6_BOUND,
        true
    );
    condition_control!(
        y6_w2_down,
        "Yoshida-6 w₂ −1 unit of digit 13",
        y6_d(
            f64::YOSHIDA6_W1,
            moved(f64::YOSHIDA6_W2, 13, -1.0),
            f64::YOSHIDA6_W3
        ),
        Y6_BOUND,
        true
    );
    condition_control!(
        y6_w3_up,
        "Yoshida-6 w₃ +1 unit of digit 13",
        y6_d(
            f64::YOSHIDA6_W1,
            f64::YOSHIDA6_W2,
            moved(f64::YOSHIDA6_W3, 13, 1.0)
        ),
        Y6_BOUND,
        true
    );
    condition_control!(
        y6_w3_down,
        "Yoshida-6 w₃ −1 unit of digit 13",
        y6_d(
            f64::YOSHIDA6_W1,
            f64::YOSHIDA6_W2,
            moved(f64::YOSHIDA6_W3, 13, -1.0)
        ),
        Y6_BOUND,
        true
    );

    // ── Steppers written here (dd §3.2), for the controls ────────────────────────────────────────────────────────────

    /// A precision: the kernel's two.
    trait Pr: StepReal + Into<f64> {
        const EPS: f64;
        const NAME_: &'static str;
        fn of(x: f64) -> Self;
    }

    impl Pr for f64 {
        const EPS: f64 = f64::EPSILON;
        const NAME_: &'static str = "f64";
        fn of(x: f64) -> f64 {
            x
        }
    }

    impl Pr for f32 {
        const EPS: f64 = f32::EPSILON as f64;
        const NAME_: &'static str = "f32";
        fn of(x: f64) -> f32 {
            x as f32
        }
    }

    /// The composition of KDK steps with drift sequence `d` (weights in f64, rounded once to `R`), written here from
    /// dd §3.2: kicks `cᵢ = (d_{i−1} + dᵢ)/2`, `d₀ = d_{n+1} = 0`; a kick is `p ← p + h·m·a(r)`, a drift `r ← r + h·p/m`.
    fn compose<R: Pr>(d: &[f64], s: &State<R>, dt: R) -> State<R> {
        let n = d.len();
        let c: Vec<R> = (0..=n)
            .map(|i| {
                let a = if i == 0 { 0.0 } else { d[i - 1] };
                let b = if i == n { 0.0 } else { d[i] };
                R::of((a + b) / 2.0)
            })
            .collect();
        let mut st = *s;
        for i in 0..=n {
            let a = Geom::new(&st.m, &st.r).accel;
            let h = c[i] * dt;
            for ((p, &m), a) in st.p.iter_mut().zip(&st.m).zip(&a) {
                for (pk, &ak) in p.iter_mut().zip(a) {
                    *pk = *pk + h * (m * ak);
                }
            }
            if i < n {
                let h = R::of(d[i]) * dt;
                for ((r, &m), p) in st.r.iter_mut().zip(&st.m).zip(&st.p) {
                    for (rk, &pk) in r.iter_mut().zip(p) {
                        *rk = *rk + h * (pk / m);
                    }
                }
            }
        }
        st
    }

    /// One `STEP` of a shipped occupant.
    fn shipped<R: Pr>(o: Selection, s: &State<R>, dt: R) -> State<R> {
        o.step(s, dt, &Geom::new(&s.m, &s.r)).0
    }

    // ── The convergence order (dd §5 test 1a) ────────────────────────────────────────────────────────────────────────

    /// The test's Kepler-embedded fixture: bodies 0 and 1, masses 0.6 and 0.4, on a Kepler orbit of semi-major axis 1 and
    /// eccentricity 0.6 started at apocentre about their centre of mass, and body 2 of mass `10⁻¹²` (`m₂ → ε`) at rest
    /// 40 away. Returns the state and the pair's period `2π√(a³/(m₀ + m₁))`.
    fn kepler() -> (State<f64>, f64) {
        let (m0, m1, a, e): (f64, f64, f64, f64) = (0.6, 0.4, 1.0, 0.6);
        let mt = m0 + m1;
        let ra = a * (1.0 + e);
        let va = (mt * (1.0 - e) / (a * (1.0 + e))).sqrt();
        let mu = m0 * m1 / mt;
        let s = State {
            m: [m0, m1, 1e-12],
            r: [[-ra * m1 / mt, 0.0], [ra * m0 / mt, 0.0], [0.0, 40.0]],
            p: [[0.0, -mu * va], [0.0, mu * va], [0.0, 0.0]],
        };
        (s, std::f64::consts::TAU * (a * a * a / mt).sqrt())
    }

    fn energy_of(s: &State<f64>) -> f64 {
        energy(&s.m, &s.p, &Geom::new(&s.m, &s.r).pair)
    }

    /// `max_t |E(t) − E₀|/|E₀|` over one orbit at `n` steps per orbit.
    fn max_energy_error(step: &dyn Fn(&State<f64>, f64) -> State<f64>, n: usize) -> f64 {
        let (mut s, period) = kepler();
        let e0 = energy_of(&s);
        let dt = period / n as f64;
        let mut worst = 0.0f64;
        for _ in 0..n {
            s = step(&s, dt);
            worst = worst.max(((energy_of(&s) - e0) / e0).abs());
        }
        worst
    }

    /// The least-squares slope of `log err` against `log dt` over the ladder `ns` (steps per orbit).
    fn fitted_order(
        what: &str,
        step: &dyn Fn(&State<f64>, f64) -> State<f64>,
        ns: &[usize],
    ) -> f64 {
        let pts: Vec<(f64, f64)> = ns
            .iter()
            .map(|&n| {
                let e = max_energy_error(step, n);
                println!("{what}: {n} steps per orbit, max relative energy error {e:.3e}");
                ((1.0 / n as f64).ln(), e.ln())
            })
            .collect();
        let k = pts.len() as f64;
        let (mx, my) = (
            pts.iter().map(|p| p.0).sum::<f64>() / k,
            pts.iter().map(|p| p.1).sum::<f64>() / k,
        );
        let slope = pts.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum::<f64>()
            / pts.iter().map(|p| (p.0 - mx).powi(2)).sum::<f64>();
        println!("{what}: fitted order {slope:.3}");
        slope
    }

    /// The test's ladders, steps per orbit, a factor 2^(1/2) apart: Yoshida-4's and Yoshida-6's, each above rounding.
    const Y4_LADDER: [usize; 5] = [400, 566, 800, 1131, 1600];
    const Y6_LADDER: [usize; 5] = [200, 283, 400, 566, 800];

    fn check_order(
        what: &str,
        step: &dyn Fn(&State<f64>, f64) -> State<f64>,
        ns: &[usize],
        want: f64,
    ) {
        let p = fitted_order(what, step, ns);
        assert!(
            p.round() == want,
            "{what}'s fitted order {p:.3} does not round to {want}"
        );
    }

    #[test]
    fn yoshida_convergence_order() {
        let y4 =
            |s: &State<f64>, dt: f64| shipped(Selection::Production(Occupant::Yoshida4), s, dt);
        let y6 =
            |s: &State<f64>, dt: f64| shipped(Selection::Production(Occupant::Yoshida6), s, dt);
        // The controls' 4th-significant-digit change: 1.351… → 1.352…, −1.177… → −1.176…, 0.2355… → 0.2356….
        assert!((digit4(f64::YOSHIDA4_W1) - 1.3522071919596575).abs() < 1e-15);
        assert!((digit4(f64::YOSHIDA6_W1) - -1.17667998417887).abs() < 1e-15);
        assert!((digit4(f64::YOSHIDA6_W2) - 0.235673213359357).abs() < 1e-15);
        check_order("Yoshida-4", &y4, &Y4_LADDER, 4.0);
        check_order("Yoshida-6", &y6, &Y6_LADDER, 6.0);
        // The test's own composition with the shipped weights fits the same orders, so the controls below change only a digit.
        let d4 = y4_d(f64::YOSHIDA4_W1, f64::YOSHIDA4_W0);
        let d6 = y6_d(f64::YOSHIDA6_W1, f64::YOSHIDA6_W2, f64::YOSHIDA6_W3);
        check_order(
            "own composition, Yoshida-4",
            &|s: &State<f64>, dt: f64| compose(&d4, s, dt),
            &Y4_LADDER,
            4.0,
        );
        check_order(
            "own composition, Yoshida-6",
            &|s: &State<f64>, dt: f64| compose(&d6, s, dt),
            &Y6_LADDER,
            6.0,
        );
    }

    /// `x` with its 4th significant digit changed by one.
    fn digit4(x: f64) -> f64 {
        moved(x, 4, 1.0)
    }

    macro_rules! order_control {
        ($name:ident, $what:literal, $d:expr, $ladder:expr, $want:expr) => {
            mod $name {
                use super::*;
                negative_control!(
                    yoshida_convergence_order,
                    $what,
                    expected = "does not round to",
                    {
                        let d = $d;
                        check_order(
                            $what,
                            &|s: &State<f64>, dt: f64| compose(&d, s, dt),
                            &$ladder,
                            $want,
                        );
                    }
                );
            }
        };
    }

    order_control!(
        y4_w1_digit4,
        "Yoshida-4 w₁ with its 4th significant digit changed, w₀ recomputed",
        {
            let w1 = digit4(f64::YOSHIDA4_W1);
            y4_d(w1, 1.0 - 2.0 * w1)
        },
        Y4_LADDER,
        4.0
    );
    order_control!(
        y6_w1_digit4,
        "Yoshida-6 w₁ with its 4th significant digit changed, w₀ recomputed",
        y6_d(digit4(f64::YOSHIDA6_W1), f64::YOSHIDA6_W2, f64::YOSHIDA6_W3),
        Y6_LADDER,
        6.0
    );
    order_control!(
        y6_w2_digit4,
        "Yoshida-6 w₂ with its 4th significant digit changed, w₀ recomputed",
        y6_d(f64::YOSHIDA6_W1, digit4(f64::YOSHIDA6_W2), f64::YOSHIDA6_W3),
        Y6_LADDER,
        6.0
    );
    order_control!(
        y6_w3_digit4,
        "Yoshida-6 w₃ with its 4th significant digit changed, w₀ recomputed",
        y6_d(f64::YOSHIDA6_W1, f64::YOSHIDA6_W2, digit4(f64::YOSHIDA6_W3)),
        Y6_LADDER,
        6.0
    );

    // ── dd §5 test 3, per dt ─────────────────────────────────────────────────────────────────────────────────────────

    /// The criterion, `k` in `k·ε_R` (provisional until M3).
    const TOL: f64 = STEP_REVERSAL_TOL.number();

    /// The test's fixtures, none of them the implementer's: a hierarchical triple (a tight 0–1 binary, the third orbiting it),
    /// an equilateral Lagrange configuration in rigid rotation, Burrau's (3, 4, 5) Pythagorean start at rest, and two
    /// approaching pairs. The first: equal masses 1, bodies 0 and 1 a unit apart moving at each other with speed 1 at
    /// impact parameter 0.05 (a near-parabolic encounter), the third at rest 5 away. The second: unequal masses 2 and 0.5,
    /// 1.2 apart at impact parameter 0.02, momenta ±2 (speeds 1 and 4, zero total momentum), the third, mass 1, at rest 4
    /// away. The start's positions do not show an approach: within one step a pair can pass far closer than
    /// it starts.
    fn fixtures<R: Pr>() -> Vec<(&'static str, State<R>)> {
        let st = |m: [f64; 3], r: [[f64; 2]; 3], p: [[f64; 2]; 3]| State {
            m: m.map(R::of),
            r: r.map(|v| v.map(R::of)),
            p: p.map(|v| v.map(R::of)),
        };
        // Lagrange: equal masses 1 on a circle of radius ρ = 1/√3·side, side 1, ω² = 3m/side³ = 3.
        let (side, w) = (1.0f64, 3.0f64.sqrt());
        let rho = side / 3.0f64.sqrt();
        let ang = |k: f64| k * std::f64::consts::TAU / 3.0 + 0.3;
        let lag_r = [0.0, 1.0, 2.0].map(|k| [rho * ang(k).cos(), rho * ang(k).sin()]);
        let lag_p = lag_r.map(|r| [-w * r[1], w * r[0]]);
        vec![
            (
                "hierarchical",
                st(
                    [0.5, 0.45, 0.05],
                    [[-0.095, 0.01], [0.105, -0.011], [1.5, 0.4]],
                    [[0.03, -0.62], [-0.025, 0.618], [-0.005, 0.002]],
                ),
            ),
            ("lagrange", st([1.0, 1.0, 1.0], lag_r, lag_p)),
            (
                "burrau",
                st(
                    [3.0, 4.0, 5.0],
                    [[1.0, 3.0], [-2.0, -1.0], [1.0, -1.0]],
                    [[0.0; 2]; 3],
                ),
            ),
            (
                "approach",
                st(
                    [1.0, 1.0, 1.0],
                    [[-0.5, 0.0], [0.5, 0.05], [0.0, 5.0]],
                    [[1.0, 0.0], [-1.0, 0.0], [0.0, 0.0]],
                ),
            ),
            (
                "unequal approach",
                st(
                    [2.0, 0.5, 1.0],
                    [[-0.6, 0.0], [0.6, 0.02], [0.0, -4.0]],
                    [[2.0, 0.0], [-2.0, 0.0], [0.0, 0.0]],
                ),
            ),
        ]
    }

    /// Three bodies' positions.
    type Pos = [[f64; 2]; 3];

    /// The shortest two-body time at positions `r`, `min √(r³/(G m_pair))` over the three pairs, `G = 1`,
    /// `m_pair = mᵢ + mⱼ` (step_reversal_tol's definition).
    fn tau_at(m: &[f64; 3], r: &Pos) -> f64 {
        [(0, 1), (1, 2), (0, 2)]
            .iter()
            .map(|&(i, j)| {
                let (dx, dy) = (r[i][0] - r[j][0], r[i][1] - r[j][1]);
                let d = (dx * dx + dy * dy).sqrt();
                (d * d * d / (m[i] + m[j])).sqrt()
            })
            .fold(f64::INFINITY, f64::min)
    }

    /// A rule of dd §3.2 as the test writes it, at f64: a composition of KDK steps with drift sequence `d` (KDK `[1]`), or RK4.
    #[derive(Clone, Copy)]
    enum Rule {
        Drifts(&'static [f64]),
        Rk4,
    }

    const KDK_D: [f64; 1] = [1.0];
    const Y4_D: [f64; 3] = [f64::YOSHIDA4_W1, f64::YOSHIDA4_W0, f64::YOSHIDA4_W1];
    const Y4_ASYM_D: [f64; 3] = [f64::YOSHIDA4_W1, f64::YOSHIDA4_W1, f64::YOSHIDA4_W0];
    const Y6_D: [f64; 7] = [
        f64::YOSHIDA6_W3,
        f64::YOSHIDA6_W2,
        f64::YOSHIDA6_W1,
        f64::YOSHIDA6_W0,
        f64::YOSHIDA6_W1,
        f64::YOSHIDA6_W2,
        f64::YOSHIDA6_W3,
    ];

    fn accel(m: &[f64; 3], r: &Pos, at: &mut Vec<Pos>) -> Pos {
        at.push(*r);
        Geom::new(m, r).accel
    }

    impl Rule {
        /// One f64 step of the rule from `s`, each position at which it evaluates the force pushed onto `at`: for a
        /// composition the start's and each drift's end (the closing kick's is the step's end); for RK4 its four stages'
        /// and the step's end (the next step's first).
        fn step(self, s: &State<f64>, dt: f64, at: &mut Vec<Pos>) -> State<f64> {
            let m = s.m;
            match self {
                Rule::Drifts(d) => {
                    let n = d.len();
                    let mut st = *s;
                    for i in 0..=n {
                        let a = accel(&m, &st.r, at);
                        let c = (if i == 0 { 0.0 } else { d[i - 1] }
                            + if i == n { 0.0 } else { d[i] })
                            / 2.0;
                        st.p = std::array::from_fn(|b| {
                            std::array::from_fn(|k| st.p[b][k] + c * dt * m[b] * a[b][k])
                        });
                        if i < n {
                            st.r = std::array::from_fn(|b| {
                                std::array::from_fn(|k| st.r[b][k] + d[i] * dt * st.p[b][k] / m[b])
                            });
                        }
                    }
                    st
                }
                Rule::Rk4 => {
                    // ẏ = (p/m, m·a(r)) on y = (r, p).
                    let mut f = |r: &Pos, p: &Pos| -> (Pos, Pos) {
                        let a = accel(&m, r, at);
                        let v: Pos = std::array::from_fn(|b| [p[b][0] / m[b], p[b][1] / m[b]]);
                        let fp: Pos = std::array::from_fn(|b| [m[b] * a[b][0], m[b] * a[b][1]]);
                        (v, fp)
                    };
                    let add = |x: &Pos, h: f64, k: &Pos| -> Pos {
                        std::array::from_fn(|b| [x[b][0] + h * k[b][0], x[b][1] + h * k[b][1]])
                    };
                    let (r, p) = (s.r, s.p);
                    let (k1r, k1p) = f(&r, &p);
                    let (k2r, k2p) = f(&add(&r, dt / 2.0, &k1r), &add(&p, dt / 2.0, &k1p));
                    let (k3r, k3p) = f(&add(&r, dt / 2.0, &k2r), &add(&p, dt / 2.0, &k2p));
                    let (k4r, k4p) = f(&add(&r, dt, &k3r), &add(&p, dt, &k3p));
                    let comb = |x: &Pos, a: &Pos, b: &Pos, c: &Pos, d: &Pos| -> Pos {
                        std::array::from_fn(|i| {
                            std::array::from_fn(|k| {
                                x[i][k]
                                    + dt / 6.0 * (a[i][k] + 2.0 * b[i][k] + 2.0 * c[i][k] + d[i][k])
                            })
                        })
                    };
                    let out = State {
                        m,
                        r: comb(&r, &k1r, &k2r, &k3r, &k4r),
                        p: comb(&p, &k1p, &k2p, &k3p, &k4p),
                    };
                    at.push(out.r);
                    out
                }
            }
        }
    }

    /// How `τ` is read: the step's (the criterion's), or the start state's positions alone (as it was read
    /// before the step's own force evaluations were used, for the control).
    #[derive(Clone, Copy, PartialEq)]
    enum Tau {
        Step,
        Start,
    }

    /// The step's shortest two-body time at `dt`: the least [`tau_at`] over every position at which test 3 evaluates the
    /// force, `STEP(dt)` from `s` and `STEP(dt)` from its momentum-negated result, the start's included, at f64.
    fn step_tau(rule: Rule, s: &State<f64>, dt: f64) -> f64 {
        let mut at = Vec::new();
        let forward = rule.step(s, dt, &mut at);
        rule.step(&negate(&forward), dt, &mut at);
        at.iter()
            .map(|r| tau_at(&s.m, r))
            .fold(f64::INFINITY, f64::min)
    }

    /// The `dt` at which `rule`'s test 3 from `s` reads `dt/τ = x`, `τ` the step's, by bisection in `log dt` over
    /// `[10⁻⁴·x·τ₀, (1 + 10⁻⁹)·x·τ₀]`, `τ₀` the start's: at the top `dt/τ ≥ x`, the start's positions being among the
    /// step's (the `10⁻⁹` absorbs the rounding of `dt/τ` where the start's `τ` is the step's). Returns
    /// the bracket's end at or above `x` when `up`, else the end below it, and its `dt/τ`.
    fn dt_at(rule: Rule, s: &State<f64>, x: f64, up: bool) -> (f64, f64) {
        let tau0 = tau_at(&s.m, &s.r);
        let ratio = |dt: f64| dt / step_tau(rule, s, dt);
        let (mut lo, mut hi) = (1e-4 * x * tau0, (1.0 + 1e-9) * x * tau0);
        assert!(
            ratio(hi) >= x && ratio(lo) < x,
            "the bracket holds dt/τ = {x}"
        );
        for _ in 0..60 {
            let mid = (lo * hi).sqrt();
            if ratio(mid) >= x {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        let dt = if up { hi } else { lo };
        (dt, ratio(dt))
    }

    /// The `dt` at which test 3 from `s` reads `dt/τ = x`, with `τ` read as `tau`, and its `dt/τ`: for the step's, from
    /// [`dt_at`], the bracket's end at or above `x` at the lower edge `lower`, below it elsewhere; for the start's,
    /// `x·τ₀`.
    fn placed(rule: Rule, s: &State<f64>, x: f64, lower: f64, tau: Tau) -> (f64, f64) {
        match tau {
            Tau::Step => dt_at(rule, s, x, x <= lower),
            Tau::Start => (x * tau_at(&s.m, &s.r), x),
        }
    }

    fn negate<R: Pr>(s: &State<R>) -> State<R> {
        State {
            m: s.m,
            r: s.r,
            p: s.p.map(|v| v.map(|x| -x)),
        }
    }

    fn flat<R: Pr>(s: &State<R>) -> Vec<f64> {
        s.r.iter()
            .chain(s.p.iter())
            .flat_map(|v| v.iter().map(|&x| x.into()))
            .collect()
    }

    fn rel<R: Pr>(a: &State<R>, b: &State<R>) -> f64 {
        let (a, b) = (flat(a), flat(b));
        let diff = a
            .iter()
            .zip(&b)
            .map(|(x, y)| (x - y).powi(2))
            .sum::<f64>()
            .sqrt();
        diff / b.iter().map(|y| y * y).sum::<f64>().sqrt()
    }

    /// dd test 3's residual: `STEP(dt)`, negate `p`, `STEP(dt)`, negate `p`, its Euclidean distance from the start over
    /// `(r, p)` divided by the start's norm, in units of `R`'s epsilon. No projection, no substepping.
    fn residual<R: Pr>(step: &dyn Fn(&State<R>, R) -> State<R>, s: &State<R>, dt: R) -> f64 {
        rel(&negate(&step(&negate(&step(s, dt)), dt)), s) / R::EPS
    }

    /// The domain's upper edge, `step_reversal_edge_max` (provisional until M3), at both precisions.
    fn edge_max() -> f64 {
        STEP_REVERSAL_EDGE_MAX.number()
    }

    /// The `dt/τ` of a grid from `lower` to `upper`: `lower` itself, then `n` points per decade, then `upper` itself.
    fn grid_to(lower: f64, upper: f64, n: f64) -> Vec<f64> {
        let mut v = vec![lower];
        let mut x = lower;
        while x * 10f64.powf(1.0 / n) < upper {
            x *= 10f64.powf(1.0 / n);
            v.push(x);
        }
        v.push(upper);
        v
    }

    /// The `dt/τ` at which the per-dt check runs from a lower edge: the closed domain `[edge, step_reversal_edge_max]`,
    /// both edges included, at 16 points per decade.
    fn grid(edge: f64) -> Vec<f64> {
        grid_to(edge, edge_max(), 16.0)
    }

    /// The domain's lower edge at `R`: `step_reversal_edge_f64` or `step_reversal_edge_f32` (provisional until
    /// M3).
    fn edge<R: Pr>() -> f64 {
        if R::EPS == f64::EPSILON {
            STEP_REVERSAL_EDGE_F64.number()
        } else {
            STEP_REVERSAL_EDGE_F32.number()
        }
    }

    /// The cells, fixture by `dt/τ` of `ratios`, at which `step` at `R` fails: reads above [`TOL`] when `reversible`,
    /// at or below it when a control. With [`Tau::Step`], each cell's `dt` is the one at which `rule`'s step reads that
    /// `dt/τ` (the bracket's end inside `[edge, step_reversal_edge_max]`), and a cell whose `dt/τ` falls outside it fails;
    /// with [`Tau::Start`], `dt = x·τ₀`. Each residual is printed.
    fn per_dt<R: Pr>(
        name: &str,
        step: &dyn Fn(&State<R>, R) -> State<R>,
        rule: Rule,
        tau: Tau,
        ratios: &[f64],
        reversible: bool,
    ) -> Vec<String> {
        let mut failed = Vec::new();
        let (lower, upper) = (edge::<R>(), edge_max());
        for ((fixture, s), (_, s64)) in fixtures::<R>().into_iter().zip(fixtures::<f64>()) {
            for &x in ratios {
                let (dt, ratio) = placed(rule, &s64, x, lower, tau);
                if tau == Tau::Step && !(lower <= ratio && ratio <= upper) {
                    failed.push(format!(
                        "{name}, {fixture}: dt/τ {x:.4e} placed at {ratio:.4e}, outside the domain"
                    ));
                    continue;
                }
                let r = residual(step, &s, R::of(dt));
                let bad = if reversible { r > TOL } else { r <= TOL };
                println!(
                    "{name} at {}, {fixture}, dt {dt:.4e}, dt/τ {ratio:.4e}: {r:.3e} ε{}",
                    R::NAME_,
                    if bad { "  <- FAILS" } else { "" }
                );
                if bad {
                    failed.push(format!(
                        "{name} at {}, {fixture}, dt {dt:.4e}, dt/τ {ratio:.4e}: {r:.3e} ε",
                        R::NAME_
                    ));
                }
            }
        }
        failed
    }

    /// No cell failed; `what` says how a failing cell fails.
    fn check_cells(failed: &[String], what: &str) {
        assert!(
            failed.is_empty(),
            "{what} step_reversal_tol {TOL} ε at {} cell(s): {failed:#?}",
            failed.len()
        );
    }

    fn y4_asymmetric<R: Pr>(s: &State<R>, dt: R) -> State<R> {
        compose(&Y4_ASYM_D, s, dt)
    }

    fn rk4<R: Pr>(s: &State<R>, dt: R) -> State<R> {
        shipped(Selection::Production(Occupant::Rk4), s, dt)
    }

    fn controls_at<R: Pr>(ratios: &[f64]) -> Vec<String> {
        let mut f = per_dt::<R>("RK4", &rk4::<R>, Rule::Rk4, Tau::Step, ratios, false);
        f.extend(per_dt::<R>(
            "Yoshida-4 asymmetric (w₁, w₁, w₀)",
            &y4_asymmetric::<R>,
            Rule::Drifts(&Y4_ASYM_D),
            Tau::Step,
            ratios,
            false,
        ));
        f
    }

    const NOT_ABOVE: &str = "a control reads not above";
    const EXCEEDS: &str = "a step-reversible occupant's residual exceeds";

    /// The asymmetric controls read above `step_reversal_tol` at each `dt` inside the domain, `τ` each control's own
    /// step's, at f64 and f32 (physics's request): the per-dt form of the criterion's "the asymmetric controls above it at
    /// the same dt".
    #[test]
    fn step_reversibility_controls_per_dt() {
        assert!(TOL > 0.0 && edge::<f64>() > 0.0 && edge::<f32>() > edge::<f64>());
        assert!(edge_max() > edge::<f32>(), "the f32 domain is empty");
        let mut f = controls_at::<f64>(&grid(edge::<f64>()));
        f.extend(controls_at::<f32>(&grid(edge::<f32>())));
        check_cells(&f, NOT_ABOVE);
    }

    negative_control!(
        step_reversibility_controls_per_dt,
        "the controls at f64, dt/τ a decade below the f64 edge, placed by the start's τ",
        expected = "a control reads not above",
        {
            let x = [edge::<f64>() / 10.0];
            let mut f = per_dt::<f64>("RK4", &rk4::<f64>, Rule::Rk4, Tau::Start, &x, false);
            f.extend(per_dt::<f64>(
                "Yoshida-4 asymmetric",
                &y4_asymmetric::<f64>,
                Rule::Drifts(&Y4_ASYM_D),
                Tau::Start,
                &x,
                false,
            ));
            check_cells(&f, NOT_ABOVE)
        }
    );

    /// The step-reversible occupants, each with the test's f64 rule of dd §3.2 whose force evaluations give its step's `τ`.
    fn reversible() -> [(&'static str, Occupant, Rule); 3] {
        [
            ("KDK", Occupant::Kdk, Rule::Drifts(&KDK_D)),
            ("Yoshida-4", Occupant::Yoshida4, Rule::Drifts(&Y4_D)),
            ("Yoshida-6", Occupant::Yoshida6, Rule::Drifts(&Y6_D)),
        ]
    }

    fn reversible_at<R: Pr>(ratios: &[f64], tau: Tau) -> Vec<String> {
        let mut f = Vec::new();
        for (name, o, rule) in reversible() {
            f.extend(per_dt::<R>(
                name,
                &|s: &State<R>, dt: R| shipped(Selection::Production(o), s, dt),
                rule,
                tau,
                ratios,
                true,
            ));
        }
        f
    }

    /// KDK, Yoshida-4 and Yoshida-6 return each fixture within `step_reversal_tol` at each `dt` inside the domain, `τ` the
    /// step's, at f64 and f32, negative weights included.
    #[test]
    fn step_reversibility_per_dt() {
        let mut f = reversible_at::<f64>(&grid(edge::<f64>()), Tau::Step);
        f.extend(reversible_at::<f32>(&grid(edge::<f32>()), Tau::Step));
        check_cells(&f, EXCEEDS);
    }

    negative_control!(
        step_reversibility_per_dt,
        "Yoshida-4 with its stages made asymmetric (w₁, w₁, w₀), at f64",
        expected = "a step-reversible occupant's residual exceeds",
        check_cells(
            &per_dt::<f64>(
                "Yoshida-4 asymmetric",
                &y4_asymmetric::<f64>,
                Rule::Drifts(&Y4_ASYM_D),
                Tau::Step,
                &grid(edge::<f64>()),
                true
            ),
            EXCEEDS
        )
    );

    /// The domain's top decade at `R`, from `step_reversal_edge_max/10` or `R`'s lower edge, whichever is higher, to
    /// `step_reversal_edge_max`, at 64 points per decade.
    fn top<R: Pr>() -> Vec<f64> {
        grid_to(edge::<R>().max(edge_max() / 10.0), edge_max(), 64.0)
    }

    /// The domain's top decade ([`top`]): where a
    /// step's stages carry a pair closer than the start's positions show (Burrau's start at rest, the approaches), KDK, Yoshida-4 and Yoshida-6 return each fixture within `step_reversal_tol`, `τ` the step's, at f64 and
    /// f32.
    #[test]
    fn step_reversibility_upper_edge() {
        // The fixtures reach what the start's `τ` misses: on Burrau's start and the approaches, each step at the upper
        // edge passes a pair closer than the start shows, so the step's `τ` places a shorter `dt` than the start's.
        for (_, _, rule) in reversible() {
            for (fixture, s) in fixtures::<f64>() {
                let x = edge_max();
                let step = placed(rule, &s, x, edge::<f64>(), Tau::Step).0;
                let start = placed(rule, &s, x, edge::<f64>(), Tau::Start).0;
                println!("{fixture}: dt at dt/τ {x}, step's τ {step:.4e}, start's {start:.4e}");
                if fixture == "burrau" || fixture.ends_with("approach") {
                    // 10⁻⁶ keeps a rounding-level difference from counting.
                    assert!(
                    step < start * (1.0 - 1e-6),
                    "{fixture}: the step's τ places dt {step:.4e}, not below the start's {start:.4e}"
                );
                }
            }
        }
        let mut f = reversible_at::<f64>(&top::<f64>(), Tau::Step);
        f.extend(reversible_at::<f32>(&top::<f32>(), Tau::Step));
        check_cells(&f, EXCEEDS);
    }

    negative_control!(
        step_reversibility_upper_edge,
        "the same grid with τ read from the start's positions alone, blind to an approaching pair",
        expected = "a step-reversible occupant's residual exceeds",
        check_cells(&reversible_at::<f64>(&top::<f64>(), Tau::Start), EXCEEDS)
    );

    /// The step's `τ` is read from the shipped step's own force evaluations: the test's f64 rule of dd §3.2 for each occupant
    /// ends where the shipped occupant's f64 step ends, from each fixture at the domain's upper edge, to `10⁻⁹` of the
    /// state's norm (a few ulps of the coefficients, amplified by the step's conditioning), so the positions it records
    /// are the shipped step's.
    fn check_rules(rules: &[(&str, Selection, Rule)]) {
        for &(name, o, rule) in rules {
            for (fixture, s) in fixtures::<f64>() {
                let (dt, _) = dt_at(rule, &s, edge_max(), false);
                let d = rel(&shipped(o, &s, dt), &rule.step(&s, dt, &mut Vec::new()));
                println!("{name}, {fixture}, dt {dt:.4e}: rule against shipped {d:.3e}");
                assert!(
                    d <= 1e-9,
                    "{name}'s rule is not the shipped step on {fixture}: {d:.3e}"
                );
            }
        }
    }

    #[test]
    fn step_tau_positions_are_the_steps() {
        let mut rules: Vec<(&str, Selection, Rule)> = reversible()
            .iter()
            .map(|&(n, o, r)| (n, Selection::Production(o), r))
            .collect();
        rules.push(("RK4", Selection::Production(Occupant::Rk4), Rule::Rk4));
        check_rules(&rules);
    }

    negative_control!(
        step_tau_positions_are_the_steps,
        "Yoshida-4's stages recorded in the asymmetric order (w₁, w₁, w₀)",
        expected = "is not the shipped step",
        check_rules(&[(
            "Yoshida-4",
            Selection::Production(Occupant::Yoshida4),
            Rule::Drifts(&Y4_ASYM_D)
        )])
    );
}
