//! Heggie (`kernel::regularisation::heggie`; integrator_contract Part 2b § "Heggie: the equations, the time
//! transformations, the maps and the step control (transcribed)", § "The time-reversal maps", Part 1, Part 6); the
//! system's own checks, needing no march, are in `heggie_system`:
//! - `heggie_pairs`: Heggie × every stepper under Eq. 20 and Eq. 22 marches a fixture state across a sync boundary as a
//!   direct march, registered once at `t = 0`, its state finite and moved and its profile its form's; the default time
//!   transformation is Eq. 22. Controls: a stepper that takes no step does not land, and a default of Eq. 20.
//! - `heggie_march_*`: the step control's checks. The march registered once, `h` held, landing on each boundary at
//!   `k·Δ_sync` (control: a march re-registered at a boundary); the explicit
//!   finiteness exit at entry and mid-interval, the state latched finite (control: the test removed); the step budget
//!   ending the march latched (control: a budget that does not bind); the floor signal on `dt/dτ < TINY` or `Rᵢ < TINY`
//!   at its edges (control: the reference's `Rᵢ` arm alone); the entry-cap hit, the predictive limit and the clamp at
//!   their edges; the explicit test on every component; the rate of `t` and `dt/dτ` bitwise one expression (control:
//!   `R₀R₁R₂/S^{3/2}`, which differs in the last bit); the budget helper at its edges.
//! - `heggie_march_landing`: the landing with no tolerance (Part 2b, Heggie's step 8) on a
//!   scripted clock: the secant's stops, the bisection, the closing step, the overshoot's edge and `dt_max` (control:
//!   the retakes off, a step past the boundary kept).
//! - `heggie_landing_state`, `heggie_landing_reported`: Heggie × RK4 lands on each boundary with the state's own clock
//!   the boundary's, bitwise, the time reported `k·Δ_sync` (controls: the clock-only landing, its state left overshot;
//!   a stored state whose clock differs from the boundary it reports). The convergence order across η runs
//!   under the criterion below, written before it ran, on `T/8` sync intervals with the
//!   predictive step limit set not to bind (`heggie_landing_order`; control: the clock-only landing under the same
//!   interval and setting, which must still read as a landing defect).
//! - `regularised_step_reversibility_logh`, `…_logh_complete`: the same test's logH arms, each time mode with its own
//!   leapfrog and with RK4, through logH's map, with a flipped-flag and a left-out control of their own.
//! - `regularised_step_reversibility`: dd_integrator §5's test 3 on Heggie × RK4 (Eq. 20 and Eq. 22) and Aarseth–Zare +
//!   RK4, each through its time-reversal map, on its full state, at the reversibility criterion inside its domain: each
//!   residual and verdict printed, each verdict against the pair's profile; at the same `dt`, Cartesian RK4 and
//!   an asymmetric Yoshida-4 (`w₁, w₁, w₀`) read not reversible. Controls: a profile with one flag flipped, and a
//!   measurement set with one built occupant left out (the set's Heggie and Aarseth–Zare arms).

use std::cell::RefCell;

use kernel::driver::advance::Cadence;
use kernel::occupant::euler::Euler;
use kernel::occupant::kdk::Kdk;
use kernel::occupant::rk4::Rk4;
use kernel::occupant::yoshida4::Yoshida4;
use kernel::occupant::yoshida6::Yoshida6;
use kernel::occupant::{CapabilityProfile, Geom, State, Stepper};
use kernel::regularisation::az::{self, AzP, AzQ, AzReal, AzStepper, AzSystem, End, ExplicitTest};
use kernel::regularisation::dt_max::DtMaxReport;
use kernel::regularisation::form::{Flow, Form};
use kernel::regularisation::heggie::{
    self as hg, march, register, reversed, step_size, HgAdvanced, HgP, HgParams, HgQ, HgRegistered,
    HgStepper, HgSystem, HgWatch, DEFAULT_TIME,
};
use kernel::regularisation::logh::{self as lh, LhP, LhQ, LhRegistered, LhStepper};
use kernel::regularisation::pairs::{HeggieTime, LogHMode};
use validation::az::{self as vaz, Diagnosis, FloorCriterion};
use validation::{
    negative_control, STEP_REVERSAL_EDGE_F32, STEP_REVERSAL_EDGE_F64, STEP_REVERSAL_EDGE_MAX,
    STEP_REVERSAL_TOL,
};

// ── Fixtures ───────────────────────────────────────────────────────────────────────────────────────────────────

/// `x` at `R`'s width.
fn v<R: AzReal>(x: f64) -> R {
    R::at_width(x as f32, x)
}

/// Test values for the step control: `η = 0.01`, `Δ_sync = 1/8`, the reference's `TINY`, the predictive limit's
/// `f = 0.02`, a budget that does not bind, and the landing in force (Part 2b, Heggie's step 8: the clamp, the
/// secant's 4 retakes and the bisection's 64 halvings), under `time`. Test inputs, not calibrations.
fn params<R: AzReal>(time: HeggieTime) -> HgParams<R> {
    HgParams {
        eta: v(0.01),
        delta_sync: v(0.125),
        delta_ref: v(0.125),
        tiny: R::at_width(1e-37, 1e-300),
        predictive_f: v(0.02),
        step_budget_rate: v(1e7),
        n_min: 1_000_000,
        clamp: true,
        secant_tries: 4,
        bisect_tries: 64,
        time,
    }
}

/// A generic bound triple at unequal masses `(1, 0.8, 1.3)`, moved to its centre of mass and momentum.
fn triple<R: AzReal>() -> State<R> {
    let m = [1.0, 0.8, 1.3];
    let r = [[-0.6, 0.1], [0.5, -0.35], [0.15, 0.6]];
    let vel = [[0.05, 0.3], [-0.25, -0.1], [0.1, -0.2]];
    let total: f64 = m.iter().sum();
    let mut rc = [0.0; 2];
    let mut pc = [0.0; 2];
    for i in 0..3 {
        for c in 0..2 {
            rc[c] += m[i] * r[i][c] / total;
            pc[c] += m[i] * vel[i][c];
        }
    }
    State {
        m: m.map(v),
        r: [0, 1, 2].map(|i| [0, 1].map(|c| v(r[i][c] - rc[c]))),
        p: [0, 1, 2].map(|i| [0, 1].map(|c| v(m[i] * vel[i][c] - m[i] * pc[c] / total))),
    }
}

/// A cadence that keeps nothing and never ends the march.
struct Quiet;

impl<R> Cadence<R> for Quiet {
    fn after_step(&mut self, _state: &mut State<R>, _geom: &mut Geom<R>) {}
    fn done(&self) -> bool {
        false
    }
}

/// The largest component of `a − b` over positions and momenta, relative to the largest of `b`'s.
fn state_diff(a: &State<f64>, b: &State<f64>) -> f64 {
    let flat =
        |s: &State<f64>| -> Vec<f64> { s.r.iter().chain(s.p.iter()).flatten().copied().collect() };
    let (x, y) = (flat(a), flat(b));
    let scale = y.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    x.iter()
        .zip(&y)
        .fold(0.0f64, |m, (p, q)| m.max((p - q).abs()))
        / scale
}

/// Whether every position and momentum of `s` is finite.
fn finite_state(s: &State<f64>) -> bool {
    s.r.iter()
        .chain(s.p.iter())
        .flatten()
        .all(|x| x.is_finite())
}

// ── heggie_pairs ───────────────────────────────────────────────────────────────────────────────────────────────

/// What one pair's march gave.
struct PairRun {
    name: &'static str,
    out: HgAdvanced<f64>,
    profile: CapabilityProfile,
    form: CapabilityProfile,
}

/// Heggie × `S` under `time` from [`triple`] to the first boundary.
fn pair_run<S: HgStepper>(name: &'static str, time: HeggieTime, form: Form) -> PairRun {
    let mut p = params::<f64>(time);
    p.n_min = 5_000;
    p.step_budget_rate = 0.0;
    PairRun {
        name,
        out: march::<S, f64, Quiet, ExplicitTest>(&triple(), 1, &p, &mut Quiet, &mut ExplicitTest),
        profile: hg::profile::<S>(),
        form: form.pair_profile(),
    }
}

/// Each run landed on boundary 1 at its time exactly, still marching, its state finite and moved from the start, the
/// cadence having followed its steps, and its profile its form's.
fn check_pairs(runs: &[PairRun]) {
    let s0 = triple::<f64>();
    for r in runs {
        assert_eq!(
            r.out.count.end,
            End::Marching,
            "{}: did not land: {:?}",
            r.name,
            r.out.count.end
        );
        assert_eq!(
            (r.out.boundary, r.out.t),
            (1, 0.125),
            "{}: did not land on boundary 1",
            r.name
        );
        assert!(
            finite_state(&r.out.state),
            "{}: the state is not finite",
            r.name
        );
        assert!(
            state_diff(&r.out.state, &s0) > 1e-3,
            "{}: the state did not move",
            r.name
        );
        assert!(
            r.out.count.accepted > 0,
            "{}: the cadence followed no step",
            r.name
        );
        assert_eq!(
            r.profile, r.form,
            "{}: the profile is not its form's",
            r.name
        );
        println!(
            "heggie_pairs: {}: {} steps, |ΔE_reg/E| {:.3e}",
            r.name,
            r.out.count.steps,
            ((r.out.regularised() - r.out.system.h) / r.out.system.h).abs()
        );
    }
}

/// Heggie's default time transformation is Eq. 22 at n = 3/2.
fn check_default(time: HeggieTime) {
    assert_eq!(
        time,
        HeggieTime::Eq22,
        "the default time transformation is not Eq. 22"
    );
}

/// Every stepper's run under `time`.
fn every_pair(time: HeggieTime) -> Vec<PairRun> {
    vec![
        pair_run::<Euler>("Euler", time, Form::Euler),
        pair_run::<Kdk>("KDK", time, Form::Kdk),
        pair_run::<Yoshida4>("Yoshida-4", time, Form::Yoshida4),
        pair_run::<Yoshida6>("Yoshida-6", time, Form::Yoshida6),
        pair_run::<Rk4>("RK4", time, Form::Rk4),
    ]
}

#[test]
fn heggie_pairs() {
    check_pairs(&every_pair(HeggieTime::Eq20));
    check_pairs(&every_pair(HeggieTime::Eq22));
}

#[test]
fn heggie_pairs_default() {
    check_default(DEFAULT_TIME);
}

/// A stepper that takes no step: the control's.
#[cfg(feature = "controls")]
struct NoStep;

#[cfg(feature = "controls")]
impl HgStepper for NoStep {
    fn pair_profile() -> CapabilityProfile {
        Form::Rk4.pair_profile()
    }

    fn regularised_step<R: AzReal>(
        _system: &HgSystem<R>,
        q: &HgQ<R>,
        p: &HgP<R>,
        _h: R,
    ) -> (HgQ<R>, HgP<R>) {
        (*q, *p)
    }
}

negative_control!(
    heggie_pairs,
    "a stepper that takes no step, which never lands",
    expected = "did not land",
    check_pairs(&[pair_run::<NoStep>("no step", DEFAULT_TIME, Form::Rk4)])
);

negative_control!(
    heggie_pairs_default,
    "a default of Eq. 20",
    expected = "the default time transformation is not Eq. 22",
    check_default(HeggieTime::Eq20)
);

// ── heggie_march: registration once, the landings, the ends ────────────────────────────────────────────────────

/// The march to boundary 4 from `s0` as `run` gives it: registered once (`h` bitwise the registration's), landing on
/// boundary 4 at `4·Δ_sync` exactly, still marching, its regularised energy held within `1e-8`.
fn check_once(out: &HgAdvanced<f64>, s0: &State<f64>) {
    let HgRegistered {
        system: registered, ..
    } = register(s0, 1e-300, DEFAULT_TIME);
    assert_eq!(
        out.system.h.to_bits(),
        registered.h.to_bits(),
        "h changed: the march re-registered"
    );
    assert_eq!(
        (out.boundary, out.t, out.count.end),
        (4, 0.5, End::Marching),
        "the march did not land on 4"
    );
    let drift = ((out.regularised() - out.system.h) / out.system.h).abs();
    assert!(drift < 1e-8, "the regularised energy drifted {drift:.3e}");
}

#[test]
fn heggie_march_registered_once() {
    let s0 = triple::<f64>();
    let out = march::<Rk4, f64, Quiet, ExplicitTest>(
        &s0,
        4,
        &params(DEFAULT_TIME),
        &mut Quiet,
        &mut ExplicitTest,
    );
    check_once(&out, &s0);
    let mid = march::<Rk4, f64, Quiet, ExplicitTest>(
        &s0,
        2,
        &params(DEFAULT_TIME),
        &mut Quiet,
        &mut ExplicitTest,
    );
    assert_eq!((mid.boundary, mid.t), (2, 0.25), "boundary 2 at 2·Δ_sync");
}

negative_control!(
    heggie_march_registered_once,
    "a march re-registered at boundary 2, its second half from the Cartesian state there",
    expected = "h changed",
    {
        let s0 = triple::<f64>();
        let p = params(DEFAULT_TIME);
        let half =
            march::<Rk4, f64, Quiet, ExplicitTest>(&s0, 2, &p, &mut Quiet, &mut ExplicitTest);
        let mut out = march::<Rk4, f64, Quiet, ExplicitTest>(
            &half.state,
            2,
            &p,
            &mut Quiet,
            &mut ExplicitTest,
        );
        out.boundary = 4;
        out.t = 0.5;
        check_once(&out, &s0)
    }
);

/// A watch that reports every state finite: the control's, the explicit test removed.
#[cfg(feature = "controls")]
struct NoTest;

#[cfg(feature = "controls")]
impl<R> HgWatch<R> for NoTest {
    fn finite(&mut self, _q: &HgQ<R>, _p: &HgP<R>) -> bool {
        true
    }
}

/// The march of a state whose second body has no mass, so its first step is not finite, with the watch `X` and a budget
/// of 5 steps.
fn massless<X: HgWatch<f64>>(watch: &mut X) -> HgAdvanced<f64> {
    let mut s = triple::<f64>();
    s.m[1] = 0.0;
    let mut p = params::<f64>(DEFAULT_TIME);
    p.n_min = 5;
    p.step_budget_rate = 0.0;
    march::<Rk4, f64, Quiet, X>(&s, 1, &p, &mut Quiet, watch)
}

/// The march ended at the explicit finiteness test, its state latched finite, after `steps` steps.
fn check_non_finite(out: &HgAdvanced<f64>, steps: u32) {
    assert!(
        finite_state(&out.state),
        "a non-finite state was carried past the finiteness test"
    );
    assert_eq!(
        out.count.end,
        End::NonFinite,
        "the march did not end at the finiteness test"
    );
    assert_eq!(
        out.count.steps, steps,
        "the march took {} steps",
        out.count.steps
    );
}

#[test]
fn heggie_march_non_finite() {
    // Mid-interval: the first step is not finite, the state latched at the registration's image.
    let out = massless(&mut ExplicitTest);
    check_non_finite(&out, 1);
    assert_eq!(out.count.non_finite_entries, 0, "a finite entry counted");
    // At entry: two bodies coincide, so dt/dτ is 0 there and the march ends before any step.
    let mut s = triple::<f64>();
    s.r[1] = s.r[0];
    let out = march::<Rk4, f64, Quiet, ExplicitTest>(
        &s,
        1,
        &params(DEFAULT_TIME),
        &mut Quiet,
        &mut ExplicitTest,
    );
    check_non_finite(&out, 0);
    assert_eq!(
        (out.count.non_finite_entries, out.boundary),
        (1, 0),
        "the entry is counted, the boundary not reached"
    );
}

negative_control!(
    heggie_march_non_finite,
    "the march without its finiteness test, which carries the non-finite state on",
    expected = "a non-finite state was carried past the finiteness test",
    check_non_finite(&massless(&mut NoTest), 1)
);

/// The march from [`triple`] with a budget of `n_min` steps at rate 0: spent after `n_min + 1` steps, ended
/// [`End::Exhausted`], its state latched short of the boundary.
fn check_exhausted(n_min: u32) {
    let mut p = params::<f64>(DEFAULT_TIME);
    p.n_min = n_min;
    p.step_budget_rate = 0.0;
    let out =
        march::<Rk4, f64, Quiet, ExplicitTest>(&triple(), 1, &p, &mut Quiet, &mut ExplicitTest);
    assert_eq!(out.count.end, End::Exhausted, "the budget was not spent");
    assert_eq!(
        (out.count.steps, out.count.accepted, out.boundary),
        (4, 4, 0),
        "the budget's steps"
    );
    assert!(
        out.t > 0.0 && out.t < 0.125,
        "the time short of the boundary: {}",
        out.t
    );
}

#[test]
fn heggie_march_exhausted() {
    check_exhausted(3);
}

negative_control!(
    heggie_march_exhausted,
    "a budget that does not bind",
    expected = "the budget was not spent",
    check_exhausted(1_000_000)
);

// ── heggie_march: the step's size ──────────────────────────────────────────────────────────────────────────────

/// A state with `Rᵢ = Qᵢₓ²` set by `q = [Q₀ₓ, Q₁ₓ, Q₂ₓ]` on the x axis, unit masses, `h = −1`, the momenta
/// `P = [(0.5, 0), 0, 0]`: at `Qᵢ = (1, 0)` the relative momenta are `(0.25, 0), 0, 0` and Eq. 7's velocities
/// `(0.5, 0), (−0.25, 0), (−0.25, 0)`, so `v_max = 0.5` exactly.
fn at_r(q: [f64; 3], time: HeggieTime, tiny: f64) -> (HgSystem<f64>, HgQ<f64>, HgP<f64>) {
    (
        HgSystem::new([1.0; 3], -1.0, tiny, time),
        HgQ {
            q: q.map(|x| [x, 0.0]),
            t: 0.0,
        },
        HgP {
            p: [[0.5, 0.0], [0.0; 2], [0.0; 2]],
        },
    )
}

/// [`params`] at the system's floor and time.
fn params_at(s: &HgSystem<f64>) -> HgParams<f64> {
    HgParams {
        tiny: s.tiny,
        ..params(s.time)
    }
}

/// The floor signal at `TINY = 2⁻¹⁰` against `signal`: on `dt/dτ < TINY` with every `Rᵢ ≥ TINY`, on `R₀ < TINY` alone,
/// off with `R₀` exactly `TINY` and `dt/dτ` above, off with every value above, under Eq. 20 and Eq. 22; and off at
/// `dt/dτ` exactly `TINY` under Eq. 20.
fn check_floor(signal: impl Fn(&HgSystem<f64>, &HgQ<f64>, &HgP<f64>) -> bool) {
    let tiny = 2f64.powi(-10);
    let edge = 2f64.powi(-5); // edge² = TINY.
    for time in [HeggieTime::Eq20, HeggieTime::Eq22] {
        let cases = [
            (
                "dt/dτ below TINY, every Rᵢ above",
                [2.0 * edge, 0.25, 0.25],
                true,
            ),
            ("R₀ below TINY alone", [0.5 * edge, 16.0, 16.0], true),
            ("R₁ below TINY alone", [16.0, 0.5 * edge, 16.0], true),
            ("R₂ below TINY alone", [16.0, 16.0, 0.5 * edge], true),
            ("R₀ at TINY, dt/dτ above", [edge, 16.0, 16.0], false),
            ("every value above", [0.5, 1.0, 1.0], false),
        ];
        for (what, q, want) in cases {
            let (s, q, p) = at_r(q, time, tiny);
            assert_eq!(
                signal(&s, &q, &p),
                want,
                "the floor signal, {what}, under {time:?}"
            );
        }
    }
    let (s, q, p) = at_r([0.25, 0.25, 0.5], HeggieTime::Eq20, tiny);
    assert_eq!(s.dt_dtau(&q), tiny, "the case's dt/dτ");
    assert!(
        !signal(&s, &q, &p),
        "the floor signal, dt/dτ at TINY, under Eq20"
    );
}

#[test]
fn heggie_march_floor_signal() {
    check_floor(|s, q, p| step_size(s, q, p, 1.0, &params_at(s)).floored);
}

negative_control!(
    heggie_march_floor_signal,
    "the reference's signal, Rᵢ < TINY alone, which misses a floored dt/dτ",
    expected = "the floor signal, dt/dτ below TINY",
    check_floor(|_, q, _| q.q.iter().any(|x| x[0] * x[0] < 2f64.powi(-10)))
);

/// The step's size from [`at_r`] at `Qᵢ = (1, 0)`, `dt/dτ = 1`: the per-step size `c₀ = η·Δ/d` against the entry size
/// at, above and below it (the cap hit only below); the predictive limit `f·d_min/(v_max·dt/dτ) = 2f`, off at `f = 0`,
/// `f < 0` and a denominator of 0, cutting where it is smaller than `c₀` and not where it equals or exceeds it; the
/// clamp at the interval's end and past it, and with the clamp off.
fn check_step_size() {
    let (s, q, p) = at_r([1.0, 1.0, 1.0], HeggieTime::Eq20, 1e-300);
    let mut pr = params::<f64>(HeggieTime::Eq20);
    pr.predictive_f = 0.0;
    let c0 = pr.eta * pr.delta_sync;
    for (entry, h, cap) in [
        (c0, c0, false),
        (2.0 * c0, c0, false),
        (0.5 * c0, 0.5 * c0, true),
    ] {
        let z = step_size(&s, &q, &p, entry, &pr);
        assert_eq!(
            (z.h, z.cap_hit, z.by_limit, z.floored),
            (h, cap, false, false),
            "the size at entry {entry}"
        );
    }
    assert_eq!(
        hg::predictive(&s, &q, &p, 1.0),
        (2.0, true),
        "the limit at f = 1"
    );
    let (s4, q4, p4) = at_r([2.0, 2.0, 2.0], HeggieTime::Eq20, 1e-300);
    assert_eq!(
        hg::predictive(&s4, &q4, &p4, 1.0),
        (0.25, true),
        "the limit at d_min = 4, v_max = 1/4, dt/dτ = 64"
    );
    assert!(!hg::predictive(&s, &q, &p, 0.0).1, "the limit on at f = 0");
    assert!(!hg::predictive(&s, &q, &p, -1.0).1, "the limit on at f < 0");
    let still = HgP { p: [[0.0; 2]; 3] };
    assert!(
        !hg::predictive(&s, &q, &still, 1.0).1,
        "the limit on at a denominator of 0"
    );
    let far = HgQ {
        q: [[f64::INFINITY, 0.0], [1.0, 0.0], [1.0, 0.0]],
        t: 0.0,
    };
    assert!(
        !hg::predictive(&s, &far, &p, 1.0).1,
        "the limit on at a denominator not finite"
    );
    for (f, cut) in [(0.25 * c0, true), (0.5 * c0, false), (c0, false)] {
        pr.predictive_f = f;
        let z = step_size(&s, &q, &p, 1.0, &pr);
        assert_eq!(z.by_limit, cut, "the limit's cut at f = {f}");
        assert_eq!(z.h, if cut { 2.0 * f } else { c0 }, "the size at f = {f}");
    }
    pr.predictive_f = 0.0;
    let near = HgQ {
        t: pr.delta_sync - 1e-4,
        ..q
    };
    assert_eq!(
        step_size(&s, &near, &p, 1.0, &pr).h,
        pr.delta_sync - near.t,
        "the clamp"
    );
    let past = HgQ {
        t: 2.0 * pr.delta_sync,
        ..q
    };
    assert_eq!(
        step_size(&s, &past, &p, 1.0, &pr).h,
        0.0,
        "the clamp past the boundary"
    );
    pr.clamp = false;
    assert_eq!(
        step_size(&s, &near, &p, 1.0, &pr).h,
        c0,
        "the size with no clamp"
    );
}

#[test]
fn heggie_march_step_size() {
    check_step_size();
}

negative_control!(
    heggie_march_step_size,
    "the step's size read at a state whose dt/dτ is 2, the per-step size halved",
    expected = "the size at entry",
    {
        let (s, q, p) = at_r([1.0, 2f64.sqrt(), 1.0], HeggieTime::Eq20, 1e-300);
        let pr = HgParams {
            predictive_f: 0.0,
            ..params::<f64>(HeggieTime::Eq20)
        };
        let c0 = pr.eta * pr.delta_sync;
        let z = step_size(&s, &q, &p, c0, &pr);
        assert_eq!(
            (z.h, z.cap_hit, z.by_limit, z.floored),
            (c0, false, false, false),
            "the size at entry {c0}"
        )
    }
);

/// The explicit finiteness test refuses a NaN in each of the thirteen components and passes a finite state; `skip`
/// leaves component `skip` finite, the control's.
fn check_explicit(skip: Option<usize>) {
    let HgRegistered { q, p, .. } = register(&triple::<f64>(), 1e-300, DEFAULT_TIME);
    assert!(
        HgWatch::finite(&mut ExplicitTest, &q, &p),
        "a finite state refused"
    );
    for i in 0..13 {
        let (mut q1, mut p1) = (q, p);
        let nan = if Some(i) == skip { 0.5 } else { f64::NAN };
        match i {
            0..=5 => q1.q[i / 2][i % 2] = nan,
            6 => q1.t = nan,
            _ => p1.p[(i - 7) / 2][(i - 7) % 2] = nan,
        }
        assert!(
            !HgWatch::finite(&mut ExplicitTest, &q1, &p1),
            "a NaN in component {i} passed"
        );
    }
}

#[test]
fn heggie_march_explicit_test() {
    check_explicit(None);
}

negative_control!(
    heggie_march_explicit_test,
    "the clock's component left finite",
    expected = "a NaN in component 6 passed",
    check_explicit(Some(6))
);

/// A stepper whose step advances only the clock, by the physical step `h·dt/dτ` times a scripted factor (1 once the
/// script runs out).
struct Scripted;

thread_local! {
    /// The factors [`Scripted`] reads, one per step (each test thread its own).
    static FACTORS: RefCell<Vec<f64>> = const { RefCell::new(Vec::new()) };
}

impl HgStepper for Scripted {
    fn pair_profile() -> CapabilityProfile {
        Form::Rk4.pair_profile()
    }

    fn regularised_step<R: AzReal>(
        system: &HgSystem<R>,
        q: &HgQ<R>,
        p: &HgP<R>,
        h: R,
    ) -> (HgQ<R>, HgP<R>) {
        let f = FACTORS.with_borrow_mut(|f| if f.is_empty() { 1.0 } else { f.remove(0) });
        (
            HgQ {
                t: q.t + h * system.dt_dtau(q) * v::<R>(f),
                ..*q
            },
            *p,
        )
    }
}

/// One interval's march of [`Scripted`] reading `factors`, from an equilateral triangle of unit masses at rest, with
/// `η = 1` and `Δ_sync = d/8`, `d` the registration's `dt/dτ` under Eq. 20, so that the first step's size is `1/8`
/// exactly and a step's clock lands on exact multiples of `Δ_sync` for power-of-two factors; no predictive limit, the
/// secant's `tries`, the bisection's `halvings` and the clamp `clamp`. The march and its `Δ_sync`.
fn scripted(factors: &[f64], tries: u32, halvings: u32, clamp: bool) -> (HgAdvanced<f64>, f64) {
    FACTORS.with_borrow_mut(|f| *f = factors.to_vec());
    let y = 3f64.sqrt() / 6.0;
    let s = State {
        m: [1.0; 3],
        r: [[0.0, 2.0 * y], [-0.5, -y], [0.5, -y]],
        p: [[0.0; 2]; 3],
    };
    let HgRegistered { system, q, .. } = register(&s, 1e-300, HeggieTime::Eq20);
    let mut pr = params::<f64>(HeggieTime::Eq20);
    pr.eta = 1.0;
    pr.delta_sync = system.dt_dtau(&q) / 8.0;
    pr.delta_ref = pr.delta_sync;
    pr.predictive_f = 0.0;
    pr.secant_tries = tries;
    pr.bisect_tries = halvings;
    pr.clamp = clamp;
    pr.n_min = 200;
    pr.step_budget_rate = 0.0;
    let out =
        march::<Scripted, f64, Quiet, ExplicitTest>(&s, 1, &pr, &mut Quiet, &mut ExplicitTest);
    FACTORS.with_borrow_mut(|f| f.clear());
    (out, pr.delta_sync)
}

/// The march landed on boundary 1, still marching, its stored state's own clock the boundary's, bitwise.
fn landed(out: &HgAdvanced<f64>, delta: f64, what: &str) {
    assert_eq!(
        (out.count.end, out.boundary, out.q.t.to_bits()),
        (End::Marching, 1, delta.to_bits()),
        "{what}: did not land with the state's clock on the boundary (clock {:e}, Δ {delta:e})",
        out.q.t
    );
}

/// The landing with no tolerance on a scripted clock (Part 2b, Heggie's step 8), with the secant's `tries` and the
/// bisection's `halvings` (the occupant's 4 and 64; the control's 0 and 0).
fn check_landing(tries: u32, halvings: u32) {
    let (c, d) = scripted(&[0.5], tries, halvings, true);
    landed(&c, d, "short by half, then the clamped step");
    assert_eq!(c.count.steps, 2, "short by half: two steps");
    let (c, d) = scripted(&[2.0, 2.0], tries, halvings, true);
    assert_eq!(
        (c.count.steps, c.q.t.to_bits()),
        (2, d.to_bits()),
        "past by double, one retake that lands"
    );
    landed(&c, d, "past by double");
    let (c, d) = scripted(&[2.0, 0.0], tries, halvings, true);
    landed(&c, d, "a retake whose clock stands still");
    assert_eq!(
        (c.count.steps, c.count.closings),
        (3, 1),
        "a retake whose clock stands still stops the secant, kept short and closed by a step"
    );
    let (c, d) = scripted(&[2.0, 2.0], 0, halvings, true);
    landed(&c, d, "the secant off");
    assert_eq!(
        (c.count.steps, c.count.most_bisections),
        (2, 1),
        "the secant off, one halving that lands"
    );
    let doubling = [2.0, 4.0, 8.0, 16.0, 32.0];
    let (c, d) = scripted(&doubling, tries, halvings, true);
    landed(&c, d, "the secant spent past the boundary");
    assert_eq!(c.count.closings, 1, "the bisection kept a step short");
    assert!(
        c.count.most_bisections > 40 && c.count.most_bisections < 64,
        "the bisection ran to a bracket one step wide: {} halvings",
        c.count.most_bisections
    );
    let (c, d) = scripted(&doubling, tries, 3, true);
    landed(&c, d, "the bisection's cap");
    assert_eq!(
        (c.count.most_bisections, c.count.closings),
        (3, 1),
        "the bisection stops at its cap"
    );
    let (c, d) = scripted(&[2.0, f64::NEG_INFINITY], 0, halvings, true);
    landed(&c, d, "a halving whose clock is −∞");
    assert_eq!(c.count.closings, 1, "a clock of −∞ kept");
    let (c, d) = scripted(&[2.0, f64::NAN], 0, halvings, true);
    landed(&c, d, "a halving whose clock is NaN");
    let (c, _) = scripted(&[2.0, f64::NAN], tries, halvings, true);
    assert_eq!(
        (c.count.end, c.count.steps),
        (End::NonFinite, 2),
        "a retake whose clock is NaN stops the secant, and the finiteness test ends the march"
    );
}

#[test]
fn heggie_march_landing() {
    check_landing(4, 64);
}

negative_control!(
    heggie_march_landing,
    "the retakes off: a step past the boundary kept, the clock set over it",
    expected = "past by double, one retake that lands",
    check_landing(0, 0)
);

/// The overshoot's edge and `dt_max`, with the retakes off so that a step past the boundary is kept: past twice the
/// interval with the clamp on is an overshoot; with it off, or at twice the interval exactly, it is not; `dt_max` is
/// the physical step. `edge` is the factor read at twice the interval (the control's is past it).
fn check_overshoot(edge: f64) {
    let (c, _) = scripted(&[2.5], 0, 0, true);
    assert_eq!(
        c.count.overshoots, 1,
        "past twice the interval is an overshoot"
    );
    let (c, _) = scripted(&[2.5], 0, 0, false);
    assert_eq!(
        c.count.overshoots, 0,
        "an overshoot counted with the clamp off"
    );
    let (c, delta) = scripted(&[edge], 0, 0, true);
    assert_eq!(c.count.overshoots, 0, "twice the interval is not past it");
    assert_eq!(
        c.count.dt_max.report(),
        DtMaxReport::Largest {
            dt_max: 2.0 * delta,
            skipped: 0
        },
        "dt_max the physical step"
    );
}

#[test]
fn heggie_march_overshoot() {
    check_overshoot(2.0);
}

negative_control!(
    heggie_march_overshoot,
    "a step just past twice the interval read as the edge",
    expected = "twice the interval is not past it",
    check_overshoot(2.0 + 2.0 * f64::EPSILON)
);

/// The rate of `t` the equations of motion give and `d` read as `dt/dτ` agree bitwise, under Eq. 20 and Eq. 22, at the
/// registration of [`triple`] and at states scaled from it (Part 2b, Heggie's step 5: the clamp and the step one `d`).
fn check_rate_of_t(d: impl Fn(&HgSystem<f64>, &HgQ<f64>) -> f64) {
    for time in [HeggieTime::Eq20, HeggieTime::Eq22] {
        let HgRegistered { system, q, p } = register(&triple::<f64>(), 1e-300, time);
        for i in 0..64 {
            let a = 1.0 + f64::from(i) * 0.0371;
            let b = 1.0 - f64::from(i) * 0.0113;
            let qs = HgQ {
                q: [
                    [q.q[0][0] * a, q.q[0][1]],
                    [q.q[1][0], q.q[1][1] * b],
                    [q.q[2][0] * b, q.q[2][1] * a],
                ],
                t: 0.0,
            };
            let rate = system.rates_of(&qs, &p).0.t;
            assert_eq!(
                rate.to_bits(),
                d(&system, &qs).to_bits(),
                "the rate of t differs from dt/dτ under {time:?} at state {i}: {rate:e}"
            );
        }
    }
}

#[test]
fn heggie_march_rate_of_t() {
    check_rate_of_t(HgSystem::dt_dtau);
}

negative_control!(
    heggie_march_rate_of_t,
    "dt/dτ read as R₀R₁R₂/S^{3/2}, which differs from the rate in the last bit",
    expected = "the rate of t differs from dt/dτ under Eq22",
    check_rate_of_t(|s, q| {
        let r: Vec<f64> = q.q.iter().map(|x| x[0] * x[0] + x[1] * x[1]).collect();
        let product = r[0] * r[1] * r[2];
        match s.time {
            HeggieTime::Eq20 => product,
            HeggieTime::Eq22 => {
                let sum = (r[0] + r[1] + r[2]).max(s.tiny);
                product / (sum * sum.sqrt())
            }
        }
    })
);

/// The step budget's helper at its edges, `f` read as it: over only past `max(N_min, rate·t)`, at `N_min` and at
/// `rate·t`, and a NaN allowance spent (Aarseth–Zare's `over_budget` calls it at its values).
fn check_allowance(f: impl Fn(u32, f64, f64, u32) -> bool) {
    assert!(!f(100, 0.05, 1000.0, 100), "at N_min, not over");
    assert!(f(101, 0.05, 1000.0, 100), "past N_min");
    assert!(
        !f(200, 0.2, 1000.0, 100),
        "at the allowance rate·t, not over"
    );
    assert!(f(201, 0.2, 1000.0, 100), "past rate·t");
    assert!(f(0, f64::NAN, 1000.0, 100), "a NaN allowance is spent");
}

#[test]
fn heggie_march_budget() {
    check_allowance(az::over_allowance::<f64>);
}

negative_control!(
    heggie_march_budget,
    "a budget spent at its allowance, not past it",
    expected = "at N_min, not over",
    check_allowance(|s, t, r, n| f64::from(s) >= (r * t).max(f64::from(n)))
);

// ── heggie_landing: Heggie × RK4 lands with its state ─────────────────────────────────────────────────────────────

/// Heggie × RK4 from [`triple`] under the default time transformation to boundary `k`, with the secant's `tries` and
/// the bisection's `halvings`.
fn rk4_to(k: u32, tries: u32, halvings: u32) -> HgAdvanced<f64> {
    let mut p = params::<f64>(DEFAULT_TIME);
    p.secant_tries = tries;
    p.bisect_tries = halvings;
    march::<Rk4, f64, Quiet, ExplicitTest>(&triple(), k, &p, &mut Quiet, &mut ExplicitTest)
}

/// A march reported at boundary `k` landed there: the time `k·Δ_sync`, the stored state's own clock the boundary's,
/// bitwise, and the Cartesian state the image of that stored state.
fn check_landed(out: &HgAdvanced<f64>, k: u32) {
    let delta = 0.125;
    assert_eq!(
        (out.count.end, out.boundary, out.t),
        (End::Marching, k, f64::from(k) * delta),
        "the march did not report boundary {k}"
    );
    assert_eq!(
        out.q.t.to_bits(),
        delta.to_bits(),
        "the stored state's own clock is not the boundary it reports, {k}: {:e} against {delta:e}",
        out.q.t
    );
    assert_eq!(
        out.state,
        out.system.image(&out.q, &out.p),
        "the state reported is not the stored state's image"
    );
}

/// Heggie × RK4 lands on boundaries 1 to 8, each with its state, a landing having retaken a step on the way (from boundary
/// 5 on, at these values).
fn check_rk4_landings(tries: u32, halvings: u32) {
    let mut retook = false;
    for k in 1..=8 {
        let out = rk4_to(k, tries, halvings);
        check_landed(&out, k);
        retook |= out.count.steps > out.count.accepted;
        println!(
            "heggie_landing_state: boundary {k}: {} steps, {} kept, {} closings, most halvings {}",
            out.count.steps, out.count.accepted, out.count.closings, out.count.most_bisections
        );
    }
    assert!(
        retook,
        "no landing retook a step: the landing is not exercised"
    );
}

#[test]
fn heggie_landing_state() {
    check_rk4_landings(4, 64);
}

negative_control!(
    heggie_landing_state,
    "the clock-only landing: the clamped step's state kept where it overshoots, the clock set to the boundary over it",
    expected = "the stored state's own clock is not the boundary it reports",
    check_rk4_landings(0, 0)
);

/// A landed march's report, `tamper` applied to it first.
fn check_reported(tamper: impl Fn(&mut HgAdvanced<f64>)) {
    for k in 1..=8 {
        let mut out = rk4_to(k, 4, 64);
        tamper(&mut out);
        check_landed(&out, k);
    }
}

#[test]
fn heggie_landing_reported() {
    check_reported(|_| {});
}

negative_control!(
    heggie_landing_reported,
    "a stored state advanced past the boundary it reports by one further step, its image with it",
    expected = "the stored state's own clock is not the boundary it reports",
    check_reported(|out| {
        let (q, p) = <Rk4 as HgStepper>::regularised_step(&out.system, &out.q, &out.p, 1e-3);
        out.q = q;
        out.p = p;
        out.state = out.system.image(&q, &p);
    })
);

// ── heggie_landing: the convergence order ───────────────────────────────────────────────────────────────────────

/// The convergence ladder: the whole η range [0.02, 0.001].
const LADDER: [f64; 10] = [
    0.02, 0.014, 0.01, 0.007, 0.005, 0.0035, 0.0025, 0.0017, 0.0012, 0.001,
];

/// The reference run's `η`.
const REFERENCE_ETA: f64 = 1e-4;

/// The sync intervals over one period: 8 of `T/8`, for this check only; the figure-eight closure gate stays on
/// `T/32`.
const INTERVALS: u32 = 8;

/// The predictive step limit's `f`, set not to bind (a stated measurement setting): at `f ≤ 0` the limit is
/// `+∞` (Part 2b's step 6), in place of the default `f = 0.02`.
const PREDICTIVE_F: f64 = 0.0;

/// RK4's order and the margin a pass lies within.
const ORDER: (f64, f64) = (4.0, 0.5);

/// The round-off floor and its fit: `F = max(1e-12, |ref − ref(η = 1.25e-4)|)`, a rung fitted only
/// where its error exceeds `10·F`, at least 3 rungs, and an order below 3.0 a landing defect.
fn criterion() -> FloorCriterion {
    FloorCriterion {
        stated: 1e-12,
        second_eta: 1.25e-4,
        factor: 10.0,
        min_rungs: 3,
        defect_below: 3.0,
    }
}

/// Heggie × RK4 on the figure-eight over one period on `INTERVALS` sync intervals of `T/INTERVALS` at `eta`, Eq. 22,
/// the predictive limit off (`PREDICTIVE_F`), `TINY = 1e-300`, a budget that does not bind, the clamp on, and the retakes on (4 and 64) or
/// off (the clock-only landing).
fn eight(eta: f64, retakes: bool) -> HgAdvanced<f64> {
    let o = vaz::orbit().expect("the figure-eight fixture");
    let s0 = vaz::figure_eight::<f64>(&o);
    let p = HgParams {
        eta,
        delta_sync: o.period / f64::from(INTERVALS),
        delta_ref: o.period / f64::from(INTERVALS),
        tiny: 1e-300,
        predictive_f: PREDICTIVE_F,
        step_budget_rate: 0.0,
        n_min: u32::MAX,
        clamp: true,
        secant_tries: if retakes { 4 } else { 0 },
        bisect_tries: if retakes { 64 } else { 0 },
        time: DEFAULT_TIME,
    };
    march::<Rk4, f64, Quiet, ExplicitTest>(&s0, INTERVALS, &p, &mut Quiet, &mut ExplicitTest)
}

/// The convergence order of Heggie × RK4's figure-eight across [`LADDER`], the landing's retakes on or off, fitted
/// above the round-off floor and diagnosed by the criterion; every rung printed. Passes only on an order within
/// [`ORDER`]'s margin.
fn check_order(retakes: bool) {
    let what = if retakes {
        "the landing"
    } else {
        "the clock-only landing"
    };
    let o = vaz::orbit().expect("the figure-eight fixture");
    let s0 = vaz::positions(&vaz::figure_eight::<f64>(&o));
    let fc = criterion();
    let reference = eight(REFERENCE_ETA, true);
    let second = eight(fc.second_eta, true);
    let end = vaz::positions(&reference.state);
    let measured = vaz::distance(&end, &vaz::positions(&second.state));
    println!(
        "heggie_landing_order ({what}): reference η {REFERENCE_ETA}: boundary {}, {:?}, {} steps; second η {}: \
         boundary {}; measured floor {measured:.3e}, F = {:.3e}, fitted above {:.3e}",
        reference.boundary,
        reference.count.end,
        reference.count.steps,
        fc.second_eta,
        second.boundary,
        measured.max(fc.stated),
        fc.factor * measured.max(fc.stated)
    );
    let mut rungs = Vec::new();
    for eta in LADDER {
        let r = eight(eta, retakes);
        let e = vaz::distance(&vaz::positions(&r.state), &end);
        rungs.push((eta, e));
        println!(
            "heggie_landing_order ({what}): η {eta}: error {e:.3e}{}, boundary {} {:?}, {} steps ({} kept), {} \
             closings, most halvings {}, predictive binds {}, closure {:.3e}",
            if e > fc.factor * measured.max(fc.stated) { " (fitted)" } else { "" },
            r.boundary,
            r.count.end,
            r.count.steps,
            r.count.accepted,
            r.count.closings,
            r.count.most_bisections,
            r.count.predictive_bound,
            vaz::distance(&vaz::positions(&r.state), &s0)
        );
    }
    let d = vaz::diagnose_floor(&rungs, measured, &fc, ORDER.0, ORDER.1);
    let line = vaz::diagnosis_line(d, &fc, ORDER.0, ORDER.1);
    println!("heggie_landing_order ({what}): {line}");
    assert!(
        matches!(d, Diagnosis::Within { .. }),
        "heggie_landing_order ({what}): {line}"
    );
}

#[test]
fn heggie_landing_order() {
    check_order(true);
}

negative_control!(
    heggie_landing_order,
    "the clock-only landing (R-1007's control, re-run under R-1021's `T/8` interval and predictive setting): the \
     clamped step's state kept where it overshoots, the clock set to the boundary over it, whose order must fall and \
     still read as a landing defect",
    expected = "heggie_landing_order (the clock-only landing): a landing defect: the order fitted above the round-off floor",
    check_order(false)
);

// ── regularised_step_reversibility ─────────────────────────────────────────────────────────────────────────────

/// A precision test 3 runs at.
trait P: AzReal + Into<f64> {
    const EPS: f64;
    /// The domain's lower edge of the reversibility criterion.
    fn edge() -> f64;
}

impl P for f64 {
    const EPS: f64 = f64::EPSILON;
    fn edge() -> f64 {
        STEP_REVERSAL_EDGE_F64.number()
    }
}

impl P for f32 {
    const EPS: f64 = f32::EPSILON as f64;
    fn edge() -> f64 {
        STEP_REVERSAL_EDGE_F32.number()
    }
}

/// A flow's three pair separations and pair masses at a position.
type Pairs<F> = fn(&F, &<F as Flow<f64>>::Q) -> [(f64, f64); 3];

/// A flow that records the pair separations and pair masses at every evaluation, for the step's `τ`.
struct Recording<'a, F: Flow<f64>> {
    flow: &'a F,
    pairs: Pairs<F>,
    taus: RefCell<Vec<f64>>,
}

impl<F: Flow<f64>> Recording<'_, F> {
    fn record(&self, q: &F::Q) {
        for (d, m) in (self.pairs)(self.flow, q) {
            self.taus.borrow_mut().push((d * d * d / m).sqrt());
        }
    }
}

impl<F: Flow<f64>> Flow<f64> for Recording<'_, F> {
    type Q = F::Q;
    type P = F::P;
    fn q_rate(&self, q: &F::Q, p: &F::P) -> F::Q {
        self.record(q);
        self.flow.q_rate(q, p)
    }
    fn p_rate(&self, q: &F::Q, p: &F::P) -> F::P {
        self.record(q);
        self.flow.p_rate(q, p)
    }
    fn rates(&self, q: &F::Q, p: &F::P) -> (F::Q, F::P) {
        self.record(q);
        self.flow.rates(q, p)
    }
    fn q_add(q: &F::Q, h: f64, dq: &F::Q) -> F::Q {
        F::q_add(q, h, dq)
    }
    fn p_add(p: &F::P, h: f64, dp: &F::P) -> F::P {
        F::p_add(p, h, dp)
    }
    fn q_weighted(two: f64, k: [&F::Q; 4]) -> F::Q {
        F::q_weighted(two, k)
    }
    fn p_weighted(two: f64, k: [&F::P; 4]) -> F::P {
        F::p_weighted(two, k)
    }
}

/// Heggie's three pairs: `Rᵢ = |qᵢ|` and `mⱼ + mₖ`.
fn hg_pairs(s: &HgSystem<f64>, q: &HgQ<f64>) -> [(f64, f64); 3] {
    let r = |i: usize| q.q[i][0] * q.q[i][0] + q.q[i][1] * q.q[i][1];
    let [m0, m1, m2] = s.m;
    [(r(0), m1 + m2), (r(1), m2 + m0), (r(2), m0 + m1)]
}

/// Aarseth–Zare's three pairs: `A`, `B`, `|R₃|` and their masses.
fn az_pairs(s: &AzSystem<f64>, q: &AzQ<f64>) -> [(f64, f64); 3] {
    let (a, b) = AzSystem::ab(q);
    let (r1, r2) = (az::lc(q.u1), az::lc(q.u2));
    let r3 = (r2[0] - r1[0]).hypot(r2[1] - r1[1]);
    let [ma, mb, mc] = s.mabc;
    [(a, ma + mb), (b, ma + mc), (r3, mb + mc)]
}

/// One measurement: the occupant, `dt/τ` (the step's `τ`), `dt`, the residual in `ε`, and the verdict.
#[derive(Clone, Debug)]
struct Measured {
    name: &'static str,
    ratio: f64,
    dt: f64,
    residual: f64,
    verdict: bool,
}

/// The test's target `dt/τ` at `R`, `τ` the start's: `0.1` at f64 and `0.6` at f32, inside each domain (the measured
/// ratio, with the step's `τ`, is checked to be).
fn target<R: P>() -> f64 {
    if R::EPS == f64::EPSILON {
        0.1
    } else {
        0.6
    }
}

/// `x` relative distance between two flat vectors over `y`'s norm.
fn rel(x: &[f64], y: &[f64]) -> f64 {
    let n = y.iter().map(|a| a * a).sum::<f64>().sqrt();
    x.iter()
        .zip(y)
        .map(|(a, b)| (a - b) * (a - b))
        .sum::<f64>()
        .sqrt()
        / n
}

/// Test 3 on Heggie × RK4 under `time` at `R`, from [`triple`]: a fictitious step `h` sized so the physical step reads
/// `dt/τ` near [`target`], `τ` the step's at f64; `STEP(h)`, `Θ`, `STEP(h)`, `Θ`, the residual on the full state.
fn measure_heggie<R: P>(name: &'static str, time: HeggieTime) -> Measured {
    let flat = |q: &HgQ<R>, p: &HgP<R>| -> Vec<f64> {
        q.q.iter()
            .flatten()
            .chain(std::iter::once(&q.t))
            .chain(p.p.iter().flatten())
            .map(|&x| x.into())
            .collect()
    };
    let HgRegistered {
        system: s64,
        q: q64,
        p: p64,
    } = register(&triple::<f64>(), 1e-300, time);
    let tau0 = hg_pairs(&s64, &q64)
        .iter()
        .map(|&(d, m)| (d * d * d / m).sqrt())
        .fold(f64::INFINITY, f64::min);
    let h64 = target::<R>() * tau0 / s64.dt_dtau(&q64);
    let rec = Recording {
        flow: &s64,
        pairs: hg_pairs,
        taus: RefCell::new(Vec::new()),
    };
    let (q1, p1) = Form::Rk4.step(&rec, &q64, &p64, h64);
    let (qr, pr) = reversed(&q1, &p1);
    let _ = Form::Rk4.step(&rec, &qr, &pr, h64);
    let tau = rec
        .taus
        .borrow()
        .iter()
        .copied()
        .fold(f64::INFINITY, f64::min);
    let dt = q1.t;
    let HgRegistered { system: s, q, p } =
        register(&triple::<R>(), R::at_width(1e-37, 1e-300), time);
    let h: R = v(h64);
    let (a, b) = <Rk4 as HgStepper>::regularised_step(&s, &q, &p, h);
    let (a, b) = reversed(&a, &b);
    let (a, b) = <Rk4 as HgStepper>::regularised_step(&s, &a, &b, h);
    let (a, b) = reversed(&a, &b);
    let residual = rel(&flat(&a, &b), &flat(&q, &p)) / R::EPS;
    Measured {
        name,
        ratio: dt / tau,
        dt,
        residual,
        verdict: residual <= STEP_REVERSAL_TOL.number(),
    }
}

/// Aarseth–Zare's time-reversal map (Part 2b § "The time-reversal maps"): `(u, p, t) → (u, −p, −t)`.
fn az_reversed<R: AzReal>(q: &AzQ<R>, p: &AzP<R>) -> (AzQ<R>, AzP<R>) {
    let neg = |x: [R; 2]| [-x[0], -x[1]];
    (
        AzQ { t: -q.t, ..*q },
        AzP {
            p1: neg(p.p1),
            p2: neg(p.p2),
        },
    )
}

/// Test 3 on Aarseth–Zare + RK4 at `R`, as [`measure_heggie`].
fn measure_az<R: P>(name: &'static str) -> Measured {
    let flat = |q: &AzQ<R>, p: &AzP<R>| -> Vec<f64> {
        [
            q.u1[0], q.u1[1], q.u2[0], q.u2[1], q.t, p.p1[0], p.p1[1], p.p2[0], p.p2[1],
        ]
        .map(Into::into)
        .to_vec()
    };
    let (s64, q64, p64) = az::register(&triple::<f64>(), 1e-300);
    let tau0 = az_pairs(&s64, &q64)
        .iter()
        .map(|&(d, m)| (d * d * d / m).sqrt())
        .fold(f64::INFINITY, f64::min);
    let (a0, b0) = AzSystem::ab(&q64);
    let h64 = target::<R>() * tau0 / (a0 * b0);
    let rec = Recording {
        flow: &s64,
        pairs: az_pairs,
        taus: RefCell::new(Vec::new()),
    };
    let (q1, p1) = Form::Rk4.step(&rec, &q64, &p64, h64);
    let (qr, pr) = az_reversed(&q1, &p1);
    let _ = Form::Rk4.step(&rec, &qr, &pr, h64);
    let tau = rec
        .taus
        .borrow()
        .iter()
        .copied()
        .fold(f64::INFINITY, f64::min);
    let dt = q1.t;
    let (s, q, p) = az::register(&triple::<R>(), R::at_width(1e-37, 1e-300));
    let h: R = v(h64);
    let (a, b) = <Rk4 as AzStepper>::regularised_step(&s, &q, &p, h);
    let (a, b) = az_reversed(&a, &b);
    let (a, b) = <Rk4 as AzStepper>::regularised_step(&s, &a, &b, h);
    let (a, b) = az_reversed(&a, &b);
    let residual = rel(&flat(&a, &b), &flat(&q, &p)) / R::EPS;
    Measured {
        name,
        ratio: dt / tau,
        dt,
        residual,
        verdict: residual <= STEP_REVERSAL_TOL.number(),
    }
}

/// Test 3 on logH × `S` in `mode` at `R`, from [`triple`], through logH's map `(r, p, t, W) → (r, −p, −t, W)`
/// ([`lh::reversed`]): `STEP(h)`, `Θ`, `STEP(h)`, `Θ`, the residual on the full state `(r, t, p, W)`. `h` is found at
/// f64 so that the step's `dt/τ` reads [`target`], `τ = √(d³/(mᵢ + mⱼ))` the shortest two-body time over the pairs at
/// the step's two ends, and the same `h` is taken at `R`.
fn measure_logh<R: P, S: LhStepper>(name: &'static str, mode: LogHMode) -> Measured {
    let flat = |q: &LhQ<R>, p: &LhP<R>| -> Vec<f64> {
        q.r.iter()
            .flatten()
            .chain(std::iter::once(&q.t))
            .chain(p.p.iter().flatten())
            .chain(std::iter::once(&p.w))
            .map(|&x| x.into())
            .collect()
    };
    let LhRegistered {
        system: s64,
        q: q64,
        p: p64,
    } = lh::register(&triple::<f64>(), 1e-300, mode);
    let tau = |q: &LhQ<f64>| -> f64 {
        [(1, 2), (2, 0), (0, 1)]
            .iter()
            .map(|&(i, j)| {
                let d = (q.r[i][0] - q.r[j][0]).hypot(q.r[i][1] - q.r[j][1]);
                (d * d * d / (s64.m[i] + s64.m[j])).sqrt()
            })
            .fold(f64::INFINITY, f64::min)
    };
    let once = |h: f64| -> (f64, f64) {
        let (q1, _) = S::regularised_step(&s64, &q64, &p64, h);
        (q1.t, tau(&q64).min(tau(&q1)))
    };
    let mut h64 = target::<R>() * tau(&q64) / s64.dt_ds(&p64);
    for _ in 0..8 {
        let (dt, tau) = once(h64);
        h64 *= target::<R>() * tau / dt;
    }
    let (dt, tau) = once(h64);
    let LhRegistered { system: s, q, p } =
        lh::register(&triple::<R>(), R::at_width(1e-37, 1e-300), mode);
    let h: R = v(h64);
    let (a, b) = S::regularised_step(&s, &q, &p, h);
    let (a, b) = lh::reversed(&a, &b);
    let (a, b) = S::regularised_step(&s, &a, &b, h);
    let (a, b) = lh::reversed(&a, &b);
    let residual = rel(&flat(&a, &b), &flat(&q, &p)) / R::EPS;
    Measured {
        name,
        ratio: dt / tau,
        dt,
        residual,
        verdict: residual <= STEP_REVERSAL_TOL.number(),
    }
}

/// logH's built pairs, each time mode with logH's own leapfrog (× KDK) and with RK4, and their profiles'
/// `step_reversible`.
fn built_logh() -> Vec<(&'static str, bool)> {
    vec![
        (
            "logH × KDK",
            lh::profile::<Kdk>(LogHMode::LogH).step_reversible,
        ),
        (
            "logH-TTL × KDK",
            lh::profile::<Kdk>(LogHMode::Ttl).step_reversible,
        ),
        (
            "logH × RK4",
            lh::profile::<Rk4>(LogHMode::LogH).step_reversible,
        ),
        (
            "logH-TTL × RK4",
            lh::profile::<Rk4>(LogHMode::Ttl).step_reversible,
        ),
    ]
}

/// The built regularised occupants and their profiles' `step_reversible`: Heggie's and Aarseth–Zare's, then logH's
/// ([`built_logh`]).
fn built() -> Vec<(&'static str, bool)> {
    let mut all = built_other();
    all.extend(built_logh());
    all
}

/// Heggie × RK4 under each time transformation, and Aarseth–Zare + RK4.
fn built_other() -> Vec<(&'static str, bool)> {
    vec![
        (
            "Heggie × RK4 (Eq. 20)",
            hg::profile::<Rk4>().step_reversible,
        ),
        (
            "Heggie × RK4 (Eq. 22)",
            hg::profile::<Rk4>().step_reversible,
        ),
        (
            "Aarseth–Zare + RK4",
            <Rk4 as AzStepper>::pair_profile().step_reversible,
        ),
    ]
}

/// Every built occupant in `profiles` is in the measurement set.
fn check_complete(measured: &[Measured], profiles: &[(&'static str, bool)]) {
    for &(name, _) in profiles {
        assert!(
            measured.iter().any(|m| m.name == name),
            "{name} is missing from the measurement"
        );
    }
}

/// Every built occupant is measured, inside the criterion's domain, and its profile's `step_reversible` is its
/// verdict; a verdict other than the listed ones (Aarseth–Zare + RK4 false, logH's TTL leapfrog true) is printed for
/// the review queue.
fn check_measured(measured: &[Measured], profiles: &[(&'static str, bool)], edge: f64) {
    check_complete(measured, profiles);
    for &(name, flag) in profiles {
        let m = measured
            .iter()
            .find(|m| m.name == name)
            .expect("checked complete");
        assert!(
            edge <= m.ratio && m.ratio <= STEP_REVERSAL_EDGE_MAX.number(),
            "{name}: dt/τ {:.3e} is outside the criterion's domain",
            m.ratio
        );
        assert_eq!(
            flag, m.verdict,
            "{name}: its profile's step_reversible differs from its measured verdict"
        );
        if name == "Aarseth–Zare + RK4" && m.verdict {
            println!("REVIEW QUEUE: Aarseth–Zare + RK4 measured step-reversible, against R-500's listed false");
        }
        if name == "logH-TTL × KDK" && !m.verdict {
            println!("REVIEW QUEUE: logH's TTL leapfrog measured not step-reversible, against the listed true");
        }
    }
}

/// The Cartesian control at `dt` from [`triple`]: test 3's residual in `ε` of `step`, momentum negation for the map.
fn cartesian<R: P>(step: impl Fn(&State<R>, R, &Geom<R>) -> (State<R>, Geom<R>), dt: f64) -> f64 {
    let s = triple::<R>();
    let neg = |s: &State<R>| State {
        p: s.p.map(|x| [-x[0], -x[1]]),
        ..*s
    };
    let flat = |s: &State<R>| -> Vec<f64> {
        s.r.iter()
            .chain(s.p.iter())
            .flatten()
            .map(|&x| x.into())
            .collect()
    };
    let dt: R = v(dt);
    let (a, _) = step(&s, dt, &Geom::new(&s.m, &s.r));
    let a = neg(&a);
    let (b, _) = step(&a, dt, &Geom::new(&a.m, &a.r));
    rel(&flat(&neg(&b)), &flat(&s)) / R::EPS
}

/// An asymmetric Yoshida-4, the not-reversible control: the KDK steps at `w₁, w₁, w₀`.
fn asymmetric<R: P>(s: &State<R>, dt: R, g: &Geom<R>) -> (State<R>, Geom<R>) {
    let (s, g) = Kdk::step(s, R::YOSHIDA4_W1 * dt, g);
    let (s, g) = Kdk::step(&s, R::YOSHIDA4_W1 * dt, &g);
    Kdk::step(&s, R::YOSHIDA4_W0 * dt, &g)
}

/// The measurements at `R`, printed, with the Cartesian controls at each one's `dt`.
fn measure_all<R: P>() -> Vec<Measured> {
    let m = vec![
        measure_heggie::<R>("Heggie × RK4 (Eq. 20)", HeggieTime::Eq20),
        measure_heggie::<R>("Heggie × RK4 (Eq. 22)", HeggieTime::Eq22),
        measure_az::<R>("Aarseth–Zare + RK4"),
        measure_logh::<R, Kdk>("logH × KDK", LogHMode::LogH),
        measure_logh::<R, Kdk>("logH-TTL × KDK", LogHMode::Ttl),
        measure_logh::<R, Rk4>("logH × RK4", LogHMode::LogH),
        measure_logh::<R, Rk4>("logH-TTL × RK4", LogHMode::Ttl),
    ];
    let tol = STEP_REVERSAL_TOL.number();
    for x in &m {
        let rk4 = cartesian::<R>(Rk4::step, x.dt);
        let asym = cartesian::<R>(asymmetric, x.dt);
        println!(
            "regularised_step_reversibility at {}: {}: dt {:.4e} (dt/τ {:.3e}), residual {:.3e} ε, {}; at that dt \
             Cartesian RK4 {rk4:.3e} ε, the asymmetric Yoshida-4 {asym:.3e} ε (criterion {tol} ε)",
            std::any::type_name::<R>(),
            x.name,
            x.dt,
            x.ratio,
            x.residual,
            if x.verdict { "reversible" } else { "not reversible" }
        );
        assert!(
            rk4 > tol,
            "Cartesian RK4 reads reversible at {}'s dt",
            x.name
        );
        assert!(
            asym > tol,
            "the asymmetric Yoshida-4 reads reversible at {}'s dt",
            x.name
        );
    }
    m
}

#[test]
fn regularised_step_reversibility() {
    check_measured(&measure_all::<f64>(), &built(), f64::edge());
    check_measured(&measure_all::<f32>(), &built(), f32::edge());
}

negative_control!(
    regularised_step_reversibility,
    "a profile with Heggie × RK4 (Eq. 22)'s step_reversible flipped",
    expected = "its profile's step_reversible differs from its measured verdict",
    {
        let mut profiles = built();
        profiles[1].1 = !profiles[1].1;
        check_measured(&measure_all::<f64>(), &profiles, f64::edge())
    }
);

/// Every built regularised occupant is in the measurement set, at each precision.
#[test]
fn regularised_step_reversibility_complete() {
    check_complete(&measure_all::<f64>(), &built());
    check_complete(&measure_all::<f32>(), &built());
}

negative_control!(
    regularised_step_reversibility_complete,
    "a measurement set with Aarseth–Zare + RK4 left out",
    expected = "is missing from the measurement",
    {
        let mut m = measure_all::<f64>();
        m.retain(|x| x.name != "Aarseth–Zare + RK4");
        check_complete(&m, &built())
    }
);

/// logH's arms of the two tests above, with controls of their own: each time mode's leapfrog and RK4 is measured, and
/// its profile's `step_reversible` is its verdict. The criterion, the register's, written before the run: inside the
/// domain, a residual of at most `STEP_REVERSAL_TOL` (16) `ε` on the full state reads reversible; the leapfrog is
/// expected reversible in each mode and RK4 not.
#[test]
fn regularised_step_reversibility_logh() {
    check_measured(&measure_all::<f64>(), &built_logh(), f64::edge());
    check_measured(&measure_all::<f32>(), &built_logh(), f32::edge());
}

negative_control!(
    regularised_step_reversibility_logh,
    "a profile with logH's TTL leapfrog's step_reversible flipped",
    expected = "its profile's step_reversible differs from its measured verdict",
    {
        let mut profiles = built_logh();
        profiles[1].1 = !profiles[1].1;
        check_measured(&measure_all::<f64>(), &profiles, f64::edge())
    }
);

#[test]
fn regularised_step_reversibility_logh_complete() {
    check_complete(&measure_all::<f64>(), &built_logh());
    check_complete(&measure_all::<f32>(), &built_logh());
}

negative_control!(
    regularised_step_reversibility_logh_complete,
    "a measurement set with logH's TTL leapfrog left out",
    expected = "is missing from the measurement",
    {
        let mut m = measure_all::<f64>();
        m.retain(|x| x.name != "logH-TTL × KDK");
        check_complete(&m, &built_logh())
    }
);

/// Heggie's step control and landing built to integrator_contract Part 2b
/// § "Heggie: the equations, the time transformations, the maps and the step control (transcribed)", steps 1 to 10,
/// with the landing exact (no tolerance, the state landing with the clock), the step budget, and Part 6's floor signal
/// and entry-cap hits.
///
/// Written from the contract, not from the implementation. Every anchor is computed here:
/// - `landing`: Heggie × RK4 under Eq. 20 and Eq. 22, at f64 and f32, from a fixture triple of its own, lands
///   on each boundary 1 to 8: the stored state's own clock is `Δ_sync` bitwise, the stored Cartesian state is that
///   regularised state's image, the time reported `k·Δ_sync` bitwise, and no state the march keeps (every one its
///   finiteness test reads) has its clock past the boundary. Control: the landing off (the clamp off, both caps 0).
/// - `clamp_off`: the clamp off alone does not turn the landing off (step 8, "The setting that turns it off"):
///   still no kept clock past the boundary. Control: the clamp off with both caps 0.
/// - `registered_once`: the march registers once (one `registered` call) for any number of boundaries, `h` is
///   the registration's bitwise, and each boundary passes the landed `(Q, P)` into the next interval untouched, its clock
///   reset to `0` (steps 1, 2, 10). Control: a march re-registered at every boundary.
/// - `dt_dtau_random_states`: `dt/dτ` is `R₀R₁R₂` (Eq. 20) or `R₀R₁R₂/S^{3/2}` (Eq. 22), against `Rᵢ = |Qᵢ|²` computed here,
///   and the clamp's `dt/dτ` is bitwise the rate at which the step advances `t` (step 5). Control: Eq. 20's `dt/dτ` read
///   under Eq. 22.
/// - `predictive`: step 6's limit `f·d_min/(v_max·dt/dτ)` at random registered states, against the pair
///   separations and relative velocities of the Cartesian image computed here (`qᵢ = rⱼ − rₖ`, `q̇ᵢ = vⱼ − vₖ`), off
///   for `f ≤ 0` and at rest. Control: the relative velocities read as `vⱼ + vₖ`.
/// - `step_size`: step 5's rule at its edges, against the rule written out here: the entry cap's strict `>`,
///   the predictive cut, the clamp `max(dt_left − t, 0)/d` with the same floored `d`, and the floor signal on
///   `dt/dτ < TINY` and on `Rᵢ < TINY` each alone, strict. Control: the clamp read with the unfloored `dt/dτ`.
/// - `signals_counted`: in a march, the floor signals and entry-cap hits counted equal those tallied here from
///   each step's pre-floor `dt/dτ`, `S` and least `Rᵢ`, both nonzero. Control: the cap hit tallied with `≥`.
/// - `budget`: the budget's helper, over when the running total exceeds `max(N_min, rate·t)`, at its edges at
///   f64 and f32; the march ends `Exhausted`, latched, with no step after, and its allowance reads the time since
///   `t = 0`, not the interval clock. Control: a helper over at equality.
/// - `non_finite`: a state with two bodies coincident ends the march at entry (`dt/dτ = 0`), and a NaN in a
///   regularised position, momentum or the clock mid-interval ends it `NonFinite`, latched at the last finite state.
///   Control: a finiteness test that reads positions and momenta but not the clock.
///
/// The values marked "test value" are fixtures, not calibrations. The identities are checked bitwise where the contract
/// says bitwise, else at `ROUND`.
mod step_control {
    use std::cell::Cell;

    use kernel::driver::advance::Cadence;
    use kernel::occupant::rk4::Rk4;
    use kernel::occupant::{CapabilityProfile, Geom, State};
    use kernel::regularisation::az::{over_allowance, AzReal, End, ExplicitTest};
    use kernel::regularisation::form::Form;
    use kernel::regularisation::heggie::{
        march, predictive, register, step_size, HgAdvanced, HgP, HgParams, HgQ, HgStepper,
        HgSystem, HgWatch, DEFAULT_TIME,
    };
    use kernel::regularisation::pairs::HeggieTime;
    use validation::negative_control;

    /// The f64 round-off bound for identities between two orderings of the same arithmetic (relative, O(1) quantities).
    const ROUND: f64 = 1e-12;

    // ── Fixtures ─────────────────────────────────────────────────────────────────────────────────────────────────────

    /// A bound triple of the test's own at masses `(1, 0.6, 0.3)`, moved to its centre of mass and momentum (test value).
    fn fixture() -> ([f64; 3], [[f64; 2]; 3], [[f64; 2]; 3]) {
        let m = [1.0, 0.6, 0.3];
        let r = [[-0.45, 0.05], [0.55, -0.1], [0.05, 1.1]];
        let v = [[0.02, -0.18], [-0.05, 0.3], [0.1, 0.0]];
        let total: f64 = m.iter().sum();
        let mut rc = [0.0; 2];
        let mut vc = [0.0; 2];
        for i in 0..3 {
            for c in 0..2 {
                rc[c] += m[i] * r[i][c] / total;
                vc[c] += m[i] * v[i][c] / total;
            }
        }
        let r = [0, 1, 2].map(|i| [0, 1].map(|c| r[i][c] - rc[c]));
        let v = [0, 1, 2].map(|i| [0, 1].map(|c| v[i][c] - vc[c]));
        (m, r, v)
    }

    fn fixture64() -> State<f64> {
        let (m, r, v) = fixture();
        State {
            m,
            r,
            p: [0, 1, 2].map(|i| [0, 1].map(|c| m[i] * v[i][c])),
        }
    }

    fn fixture32() -> State<f32> {
        let s = fixture64();
        State {
            m: s.m.map(|x| x as f32),
            r: s.r.map(|v| v.map(|x| x as f32)),
            p: s.p.map(|v| v.map(|x| x as f32)),
        }
    }

    /// The occupant's landing in force (the clamp, the secant's 4 retakes, the bisection's 64 halvings; Part 2b step 8),
    /// the predictive limit's `f = 0.02`, and test values for `η`, `Δ_sync`, `TINY` and a budget that does not bind.
    fn params64(time: HeggieTime) -> HgParams<f64> {
        HgParams {
            eta: 0.02,
            delta_sync: 0.1,
            delta_ref: 0.1,
            tiny: 1e-300,
            predictive_f: 0.02,
            step_budget_rate: 0.0,
            n_min: 4_000_000,
            clamp: true,
            secant_tries: 4,
            bisect_tries: 64,
            time,
        }
    }

    fn params32(time: HeggieTime) -> HgParams<f32> {
        HgParams {
            eta: 0.02,
            delta_sync: 0.1,
            delta_ref: 0.1,
            tiny: 1e-37,
            predictive_f: 0.02,
            step_budget_rate: 0.0,
            n_min: 4_000_000,
            clamp: true,
            secant_tries: 4,
            bisect_tries: 64,
            time,
        }
    }

    /// A cadence that counts the steps it follows and never ends the march.
    #[derive(Default)]
    struct Counting(u32);

    impl<R> Cadence<R> for Counting {
        fn after_step(&mut self, _state: &mut State<R>, _geom: &mut Geom<R>) {
            self.0 += 1;
        }
        fn done(&self) -> bool {
            false
        }
    }

    /// A watch that records what the march tells it, its finiteness test the explicit one unless `skip_clock`, which
    /// leaves the clock unread (the control's).
    struct Recorder<R> {
        registrations: u32,
        kept: Vec<(HgQ<R>, HgP<R>)>,
        sized: Vec<(R, R, R)>,
        skip_clock: bool,
    }

    impl<R> Recorder<R> {
        fn new() -> Self {
            Recorder {
                registrations: 0,
                kept: Vec::new(),
                sized: Vec::new(),
                skip_clock: false,
            }
        }
    }

    impl<R: AzReal> HgWatch<R> for Recorder<R> {
        fn finite(&mut self, q: &HgQ<R>, p: &HgP<R>) -> bool {
            let ok = if self.skip_clock {
                let probe = HgQ {
                    t: R::default(),
                    ..*q
                };
                HgWatch::<R>::finite(&mut ExplicitTest, &probe, p)
            } else {
                HgWatch::<R>::finite(&mut ExplicitTest, q, p)
            };
            if ok {
                self.kept.push((*q, *p));
            }
            ok
        }
        fn registered(&mut self, _q: &HgQ<R>) {
            self.registrations += 1;
        }
        fn sized(&mut self, dt_dtau: R, s: R, r_least: R) {
            self.sized.push((dt_dtau, s, r_least));
        }
    }

    /// `Rᵢ = |Qᵢ|²`, computed here.
    fn rs(q: &HgQ<f64>) -> [f64; 3] {
        q.q.map(|u| u[0] * u[0] + u[1] * u[1])
    }

    /// `dt/dτ` written from Part 2b: `R₀R₁R₂`, or `R₀R₁R₂/S^{3/2}` with `S` floored at `TINY`.
    fn dt_dtau_here(q: &HgQ<f64>, time: HeggieTime, tiny: f64) -> f64 {
        let r = rs(q);
        let product = r[0] * r[1] * r[2];
        match time {
            HeggieTime::Eq20 => product,
            HeggieTime::Eq22 => product / r.iter().sum::<f64>().max(tiny).powf(1.5),
        }
    }

    /// The pair separations `|rⱼ − rₖ|` and relative velocities `|vⱼ − vₖ|` of a Cartesian state, `vᵢ = pᵢ/mᵢ`; with
    /// `wrong`, the velocities read as `vⱼ + vₖ` (the control's).
    fn pairs_here(s: &State<f64>, wrong: bool) -> ([f64; 3], [f64; 3]) {
        let v = [0, 1, 2].map(|i| [s.p[i][0] / s.m[i], s.p[i][1] / s.m[i]]);
        let mut d = [0.0; 3];
        let mut w = [0.0; 3];
        for i in 0..3 {
            let (j, k) = ((i + 1) % 3, (i + 2) % 3);
            d[i] = (s.r[j][0] - s.r[k][0]).hypot(s.r[j][1] - s.r[k][1]);
            w[i] = if wrong {
                (v[j][0] + v[k][0]).hypot(v[j][1] + v[k][1])
            } else {
                (v[j][0] - v[k][0]).hypot(v[j][1] - v[k][1])
            };
        }
        (d, w)
    }

    fn rel(a: f64, b: f64) -> f64 {
        (a - b).abs() / b.abs().max(f64::MIN_POSITIVE)
    }

    /// A xorshift generator, so the draws are fixed.
    struct Rng(u64);

    impl Rng {
        fn unit(&mut self) -> f64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 11) as f64 / (1u64 << 53) as f64
        }
        fn sym(&mut self, a: f64) -> f64 {
            a * (2.0 * self.unit() - 1.0)
        }
    }

    /// A random regularised state: `Qᵢ` and `Pᵢ` components in `[−1.5, 1.5]`, the clock `0`.
    fn random_state(rng: &mut Rng) -> (HgQ<f64>, HgP<f64>) {
        let mut v = || [rng.sym(1.5), rng.sym(1.5)];
        let q = HgQ {
            q: [v(), v(), v()],
            t: 0.0,
        };
        let p = HgP { p: [v(), v(), v()] };
        (q, p)
    }

    /// A random Cartesian state at masses `(1, 0.6, 0.3)`, positions in `[−1, 1]` and velocities in `[−0.5, 0.5]`, moved to
    /// its centre of mass and momentum, registered under `time`: a regularised state whose `qᵢ` close (`Σqᵢ = 0`).
    fn random_registered(rng: &mut Rng, time: HeggieTime) -> (HgSystem<f64>, HgQ<f64>, HgP<f64>) {
        let m = [1.0, 0.6, 0.3];
        let total: f64 = m.iter().sum();
        let r: [[f64; 2]; 3] = [0, 1, 2].map(|_| [rng.sym(1.0), rng.sym(1.0)]);
        let v: [[f64; 2]; 3] = [0, 1, 2].map(|_| [rng.sym(0.5), rng.sym(0.5)]);
        let rc = [0, 1].map(|c| (0..3).map(|i| m[i] * r[i][c]).sum::<f64>() / total);
        let vc = [0, 1].map(|c| (0..3).map(|i| m[i] * v[i][c]).sum::<f64>() / total);
        let s = State {
            m,
            r: [0, 1, 2].map(|i| [0, 1].map(|c| r[i][c] - rc[c])),
            p: [0, 1, 2].map(|i| [0, 1].map(|c| m[i] * (v[i][c] - vc[c]))),
        };
        let reg = register(&s, 1e-300, time);
        (reg.system, reg.q, reg.p)
    }

    // ── landing ──────────────────────────────────────────────────────────────────────────────────────────────

    /// Heggie × RK4 at f64 under `time` lands on each boundary 1 to 8 with the state's own clock the boundary's, under
    /// the landing settings `(clamp, secant, bisect)`.
    fn check_landing64(time: HeggieTime, landing: (bool, u32, u32)) {
        let s0 = fixture64();
        let mut p = params64(time);
        (p.clamp, p.secant_tries, p.bisect_tries) = landing;
        let delta = p.delta_sync;
        for k in 1..=8u32 {
            let mut watch = Recorder::new();
            let out: HgAdvanced<f64> = march::<Rk4, f64, Counting, Recorder<f64>>(
                &s0,
                k,
                &p,
                &mut Counting::default(),
                &mut watch,
            );
            let past = watch.kept.iter().map(|(q, _)| q.t).fold(0.0f64, f64::max);
            assert!(
                past <= delta,
                "{time:?}, k = {k}: a state kept past the boundary (clock {past:e}, Δ {delta:e})"
            );
            assert_eq!(
                (out.count.end, out.boundary),
                (End::Marching, k),
                "{time:?}: did not land on {k}"
            );
            assert_eq!(
                out.q.t.to_bits(),
                delta.to_bits(),
                "{time:?}, k = {k}: the stored state's own clock {:e} is not the boundary's",
                out.q.t
            );
            assert_eq!(
                out.t.to_bits(),
                (f64::from(k) * delta).to_bits(),
                "{time:?}, k = {k}: the time reported {:e} is not k·Δ_sync",
                out.t
            );
            assert_eq!(
            out.state,
            out.system.image(&out.q, &out.p),
            "{time:?}, k = {k}: the stored Cartesian state is not the image of the landed regularised state"
        );
            let landings = watch.kept.iter().filter(|(q, _)| q.t == delta).count();
            assert_eq!(landings, k as usize, "{time:?}: one landing per boundary");
        }
    }

    fn check_landing32(time: HeggieTime) {
        let s0 = fixture32();
        let p = params32(time);
        let delta = p.delta_sync;
        for k in 1..=8u32 {
            let mut watch = Recorder::new();
            let out = march::<Rk4, f32, Counting, Recorder<f32>>(
                &s0,
                k,
                &p,
                &mut Counting::default(),
                &mut watch,
            );
            let past = watch.kept.iter().map(|(q, _)| q.t).fold(0.0f32, f32::max);
            assert!(
                past <= delta,
                "f32 {time:?}, k = {k}: a state kept past the boundary"
            );
            assert_eq!(
                (
                    out.count.end,
                    out.boundary,
                    out.q.t.to_bits(),
                    out.t.to_bits()
                ),
                (
                    End::Marching,
                    k,
                    delta.to_bits(),
                    (k as f32 * delta).to_bits()
                ),
                "f32 {time:?}: did not land on {k} with the state's own clock the boundary's"
            );
            assert_eq!(out.state, out.system.image(&out.q, &out.p));
        }
    }

    #[test]
    fn landing_test() {
        for time in [HeggieTime::Eq20, HeggieTime::Eq22] {
            check_landing64(time, (true, 4, 64));
            check_landing32(time);
        }
    }

    negative_control!(
        landing_test,
        "the landing off: the clamp off and both caps 0, a step past the boundary kept",
        expected = "a state kept past the boundary",
        check_landing64(DEFAULT_TIME, (false, 0, 0))
    );

    // ── clamp_off ────────────────────────────────────────────────────────────────────────────────────────────

    /// With the clamp off and the retakes `(secant, bisect)`, no state the march keeps has its clock past the boundary; the
    /// march either lands with the state's own clock the boundary's or ends on its budget, latched.
    fn check_clamp_off(secant: u32, bisect: u32) {
        let s0 = fixture64();
        let mut p = params64(DEFAULT_TIME);
        p.clamp = false;
        p.secant_tries = secant;
        p.bisect_tries = bisect;
        p.n_min = 20_000;
        let mut watch = Recorder::new();
        let out = march::<Rk4, f64, Counting, Recorder<f64>>(
            &s0,
            2,
            &p,
            &mut Counting::default(),
            &mut watch,
        );
        let past = watch.kept.iter().map(|(q, _)| q.t).fold(0.0f64, f64::max);
        assert!(
            past <= p.delta_sync,
            "the clamp off: a state kept past the boundary (clock {past:e})"
        );
        assert!(
            out.q.t <= p.delta_sync,
            "the clamp off: the stored clock past the boundary"
        );
        if out.count.end == End::Marching {
            assert_eq!(out.q.t.to_bits(), p.delta_sync.to_bits());
        }
    }

    #[test]
    fn clamp_off() {
        check_clamp_off(4, 64);
        check_clamp_off(0, 64);
    }

    negative_control!(
        clamp_off,
        "the clamp off and both caps 0",
        expected = "a state kept past the boundary",
        check_clamp_off(0, 0)
    );

    // ── registered_once ──────────────────────────────────────────────────────────────────────────────────────

    /// What a march to `k` registered and kept; with `reregister`, the march to `k` run as `k` one-boundary marches, each
    /// registered from the last one's Cartesian state (the control's).
    fn run_to(k: u32, reregister: bool) -> (HgAdvanced<f64>, Recorder<f64>) {
        let p = params64(DEFAULT_TIME);
        let mut watch = Recorder::new();
        if reregister {
            let mut s = fixture64();
            let mut out = None;
            for _ in 0..k {
                let o = march::<Rk4, f64, Counting, Recorder<f64>>(
                    &s,
                    1,
                    &p,
                    &mut Counting::default(),
                    &mut watch,
                );
                s = o.state;
                out = Some(o);
            }
            (out.expect("k > 0"), watch)
        } else {
            let out = march::<Rk4, f64, Counting, Recorder<f64>>(
                &fixture64(),
                k,
                &p,
                &mut Counting::default(),
                &mut watch,
            );
            (out, watch)
        }
    }

    fn check_once(reregister: bool) {
        let registered = register(&fixture64(), 1e-300, DEFAULT_TIME).system;
        let (out, watch) = run_to(5, reregister);
        assert_eq!(
            watch.registrations, 1,
            "registered {} times, not once",
            watch.registrations
        );
        assert_eq!(
            out.system.h.to_bits(),
            registered.h.to_bits(),
            "h is not the registration's"
        );
        // Each landing is followed by the next interval's entry: the same (Q, P) bitwise, the clock reset to 0.
        let delta = params64(DEFAULT_TIME).delta_sync;
        let mut carried = 0;
        for w in watch.kept.windows(2) {
            if w[0].0.t == delta {
                assert_eq!(
                    w[1].0.t.to_bits(),
                    0f64.to_bits(),
                    "the clock not reset at the boundary"
                );
                assert_eq!(
                    (w[1].0.q, w[1].1.p),
                    (w[0].0.q, w[0].1.p),
                    "the boundary touched the regularised state"
                );
                carried += 1;
            }
        }
        assert_eq!(carried, 4, "four boundaries carried into a next interval");
    }

    #[test]
    fn registered_once() {
        check_once(false);
    }

    negative_control!(
        registered_once,
        "a march re-registered at every boundary",
        expected = "times, not once",
        check_once(true)
    );

    // ── dt_dtau ──────────────────────────────────────────────────────────────────────────────────────────────

    fn check_dt_dtau(read_as: Option<HeggieTime>) {
        let mut rng = Rng(0x3377_0001);
        for time in [HeggieTime::Eq20, HeggieTime::Eq22] {
            let sys = HgSystem::new([1.0, 0.6, 0.3], -0.7, 1e-300, time);
            for _ in 0..200 {
                let (q, p) = random_state(&mut rng);
                let here = dt_dtau_here(&q, read_as.unwrap_or(time), 1e-300);
                let d = sys.dt_dtau(&q);
                assert!(
                    rel(d, here) < ROUND,
                    "{time:?}: dt/dτ {d:e} against {here:e} written from Part 2b"
                );
                let rate = sys.rates_of(&q, &p).0.t;
                assert_eq!(
                    d.to_bits(),
                    rate.to_bits(),
                    "{time:?}: the clamp's dt/dτ {d:e} is not bitwise the rate of t {rate:e}"
                );
            }
        }
    }

    #[test]
    fn dt_dtau_random_states() {
        check_dt_dtau(None);
    }

    negative_control!(
        dt_dtau_random_states,
        "Eq. 20's dt/dτ read under Eq. 22",
        expected = "written from Part 2b",
        check_dt_dtau(Some(HeggieTime::Eq20))
    );

    // ── predictive ───────────────────────────────────────────────────────────────────────────────────────────

    fn check_predictive(wrong: bool) {
        let mut rng = Rng(0x3377_0002);
        for time in [HeggieTime::Eq20, HeggieTime::Eq22] {
            for _ in 0..200 {
                let (sys, q, p) = random_registered(&mut rng, time);
                let f = 0.02;
                let (d, w) = pairs_here(&sys.image(&q, &p), wrong);
                let d_min = d.iter().copied().fold(f64::INFINITY, f64::min);
                let v_max = w.iter().copied().fold(0.0, f64::max);
                let want = f * d_min / (v_max * dt_dtau_here(&q, time, 1e-300));
                let (lim, on) = predictive(&sys, &q, &p, f);
                assert!(on, "{time:?}: the limit off at a moving state");
                assert!(
                    rel(lim, want) < 1e-10,
                    "{time:?}: the predictive limit {lim:e} against f·d_min/(v_max·dt/dτ) {want:e}"
                );
                assert!(!predictive(&sys, &q, &p, 0.0).1, "the limit on at f = 0");
                assert!(!predictive(&sys, &q, &p, -0.02).1, "the limit on at f < 0");
            }
            // At rest, v_max = 0: no bound.
            let (sys, q, _) = random_registered(&mut rng, time);
            let rest = HgP { p: [[0.0; 2]; 3] };
            assert!(
                !predictive(&sys, &q, &rest, 0.02).1,
                "{time:?}: the limit on at rest"
            );
        }
    }

    #[test]
    fn predictive_test() {
        check_predictive(false);
    }

    negative_control!(
        predictive_test,
        "the relative velocities read as vⱼ + vₖ",
        expected = "the predictive limit",
        check_predictive(true)
    );

    // ── step_size ────────────────────────────────────────────────────────────────────────────────────────────

    /// Step 5's rule, written out here: `d = max(dt/dτ, TINY)`; `min(η·dt_left/d, entry)`; the predictive cut; the clamp
    /// `min(·, max(dt_left − t, 0)/d)`. With `unfloored_clamp`, the clamp divides by the unfloored `dt/dτ` (the control's).
    fn rule(
        sys: &HgSystem<f64>,
        q: &HgQ<f64>,
        p: &HgP<f64>,
        entry: f64,
        pr: &HgParams<f64>,
        unfloored_clamp: bool,
    ) -> f64 {
        let dt = sys.dt_dtau(q);
        let d = dt.max(pr.tiny);
        let mut h = (pr.eta * pr.delta_sync / d).min(entry);
        let (lim, on) = predictive(sys, q, p, pr.predictive_f);
        if on && lim < h {
            h = lim;
        }
        if pr.clamp {
            let c = if unfloored_clamp { dt } else { d };
            h = h.min((pr.delta_sync - q.t).max(0.0) / c);
        }
        h
    }

    fn check_step_size(unfloored_clamp: bool) {
        let s0 = fixture64();
        for time in [HeggieTime::Eq20, HeggieTime::Eq22] {
            let reg = register(&s0, 1e-300, time);
            let (sys, q0, p0) = (reg.system, reg.q, reg.p);
            let mut pr = params64(time);
            pr.predictive_f = 0.0;
            let d = sys.dt_dtau(&q0);
            let c0 = pr.eta * pr.delta_sync / d;
            // The entry cap: a hit only where η·dt_left/d > entry, strictly.
            for (entry, hit) in [(0.5 * c0, true), (c0, false), (2.0 * c0, false)] {
                let st = step_size(&sys, &q0, &p0, entry, &pr);
                assert_eq!(
                    (st.h.to_bits(), st.cap_hit, st.by_limit, st.floored),
                    (c0.min(entry).to_bits(), hit, false, false),
                    "{time:?}: the entry cap at entry {entry:e}, c₀ {c0:e}"
                );
            }
            // The clamp: the room left over d, never negative; off, the step is c₀.
            for frac in [0.25, 0.0, -0.5] {
                let q = HgQ {
                    t: pr.delta_sync - frac * c0 * d,
                    ..q0
                };
                let st = step_size(&sys, &q, &p0, 2.0 * c0, &pr);
                assert_eq!(
                    st.h.to_bits(),
                    rule(&sys, &q, &p0, 2.0 * c0, &pr, false).to_bits(),
                    "{time:?}: the clamp at {frac} of a step left"
                );
                assert!(
                    st.h >= 0.0 && st.h <= c0,
                    "{time:?}: the clamped step out of [0, c₀]"
                );
                let mut off = pr;
                off.clamp = false;
                assert_eq!(
                    step_size(&sys, &q, &p0, 2.0 * c0, &off).h.to_bits(),
                    c0.to_bits()
                );
            }
            // The predictive cut.
            let mut cut = pr;
            cut.predictive_f = 1e-9;
            let st = step_size(&sys, &q0, &p0, 2.0 * c0, &cut);
            let (lim, on) = predictive(&sys, &q0, &p0, 1e-9);
            assert!(
                on && lim < c0,
                "the fixture's limit at f = 1e-9 is below c₀"
            );
            assert_eq!(
                (st.h.to_bits(), st.by_limit),
                (lim.to_bits(), true),
                "{time:?}: the predictive cut"
            );
            cut.predictive_f = 1e9;
            let st = step_size(&sys, &q0, &p0, 2.0 * c0, &cut);
            assert_eq!(
                (st.h.to_bits(), st.by_limit),
                (c0.to_bits(), false),
                "{time:?}: a limit above c₀ cuts"
            );
        }
        // The floor signal, each arm alone, strict, on synthetic positions; and the clamp with the floored d.
        let zero_p = HgP { p: [[0.0; 2]; 3] };
        let a = 0.3f64.sqrt();
        // dt/dτ < TINY with every Rᵢ ≥ TINY: Rᵢ = 0.3, dt/dτ ≤ 0.027.
        let q = HgQ {
            q: [[a, 0.0], [0.0, a], [a, 0.0]],
            t: 0.0,
        };
        for time in [HeggieTime::Eq20, HeggieTime::Eq22] {
            let sys = HgSystem::new([1.0, 0.6, 0.3], -0.7, 0.05, time);
            let mut pr = params64(time);
            pr.tiny = 0.05;
            pr.predictive_f = 0.0;
            let dt = sys.dt_dtau(&q);
            assert!(
                dt < pr.tiny && rs(&q).iter().all(|&r| r >= pr.tiny),
                "fixture: the dt/dτ arm alone"
            );
            let st = step_size(&sys, &q, &zero_p, 1e9, &pr);
            assert!(st.floored, "{time:?}: dt/dτ < TINY not signalled");
            // Near the boundary the clamp divides by the floored d = TINY.
            let near = HgQ {
                t: pr.delta_sync - 1e-6,
                ..q
            };
            let st = step_size(&sys, &near, &zero_p, 1e9, &pr);
            assert_eq!(
                st.h.to_bits(),
                rule(&sys, &near, &zero_p, 1e9, &pr, unfloored_clamp).to_bits(),
                "{time:?}: the clamp with the floored d"
            );
        }
        // Rᵢ < TINY with dt/dτ ≥ TINY: R₀ = 1e-4, R₁ = R₂ = 100 under Eq. 20; and R₀ = TINY exactly is not a signal.
        let q = HgQ {
            q: [[0.01, 0.0], [10.0, 0.0], [0.0, 10.0]],
            t: 0.0,
        };
        let r0 = rs(&q)[0];
        for (tiny, signal) in [(2.0 * r0, true), (r0, false)] {
            let sys = HgSystem::new([1.0, 0.6, 0.3], -0.7, tiny, HeggieTime::Eq20);
            let mut pr = params64(HeggieTime::Eq20);
            pr.tiny = tiny;
            pr.predictive_f = 0.0;
            assert!(sys.dt_dtau(&q) >= tiny, "fixture: the Rᵢ arm alone");
            assert_eq!(
                step_size(&sys, &q, &zero_p, 1e9, &pr).floored,
                signal,
                "Rᵢ against TINY {tiny:e}: the floor signal"
            );
        }
    }

    #[test]
    fn step_size_test() {
        check_step_size(false);
    }

    negative_control!(
        step_size_test,
        "the clamp read with the unfloored dt/dτ",
        expected = "the clamp with the floored d",
        check_step_size(true)
    );

    // ── signals_counted ──────────────────────────────────────────────────────────────────────────────────────

    /// One interval of Heggie × RK4 (Eq. 20) from the Pythagorean triple (masses 3, 4, 5 at rest) scaled by 0.1, with
    /// `TINY` the median pre-floor `dt/dτ` of a run at a negligible floor, so the floor acts on some steps and not others.
    /// The counts against those tallied here from the steps' pre-floor values; with `ge`, the cap hit tallied with `≥`.
    fn check_signals(ge: bool) {
        let m = [3.0, 4.0, 5.0];
        let r0 = [[1.0, 3.0], [-2.0, -1.0], [1.0, -1.0]];
        let total: f64 = m.iter().sum();
        let c = [0, 1].map(|k| (0..3).map(|i| m[i] * r0[i][k]).sum::<f64>() / total);
        let s = State {
            m,
            r: r0.map(|r| [0.1 * (r[0] - c[0]), 0.1 * (r[1] - c[1])]),
            p: [[0.0; 2]; 3],
        };
        let mut pr = params64(HeggieTime::Eq20);
        pr.delta_sync = 0.004;
        pr.delta_ref = 0.004;
        pr.eta = 0.05;
        let mut probe = Recorder::new();
        march::<Rk4, f64, Counting, Recorder<f64>>(
            &s,
            1,
            &pr,
            &mut Counting::default(),
            &mut probe,
        );
        let mut ds: Vec<f64> = probe.sized.iter().map(|x| x.0).collect();
        ds.sort_by(f64::total_cmp);
        pr.tiny = ds[ds.len() / 2];
        // The floor also enters the conditioned inverse; it stays below every Levi-Civita half-norm here.
        assert!(
            pr.tiny < 0.1,
            "fixture: TINY {:e} small beside the separations",
            pr.tiny
        );
        let mut watch = Recorder::new();
        let out = march::<Rk4, f64, Counting, Recorder<f64>>(
            &s,
            1,
            &pr,
            &mut Counting::default(),
            &mut watch,
        );
        assert_eq!(out.boundary, 1, "the fixture interval lands");
        let entry = pr.eta * pr.delta_sync / watch.sized[0].0;
        let mut floors = 0;
        let mut hits = 0;
        let mut tallied = 0;
        for &(dt, _s, r_least) in &watch.sized {
            floors += u32::from(dt < pr.tiny || r_least < pr.tiny);
            let c0 = pr.eta * pr.delta_sync / dt.max(pr.tiny);
            hits += u32::from(c0 > entry);
            tallied += u32::from(if ge { c0 >= entry } else { c0 > entry });
        }
        let n = watch.sized.len() as u32;
        assert!(
            floors > 0 && floors < n,
            "fixture: the floor on some steps only ({floors} of {n})"
        );
        assert!(
            hits > 0 && hits < n,
            "fixture: cap hits on some steps only ({hits} of {n})"
        );
        assert_eq!(out.count.floored, floors, "the floor signals counted");
        assert_eq!(out.count.cap_hits, tallied, "the entry-cap hits counted");
    }

    #[test]
    fn signals_counted() {
        check_signals(false);
    }

    negative_control!(
        signals_counted,
        "the cap hit tallied with ≥ (the entry step itself counted)",
        expected = "the entry-cap hits counted",
        check_signals(true)
    );

    // ── budget ───────────────────────────────────────────────────────────────────────────────────────────────

    fn check_allowance(
        f64_over: impl Fn(u32, f64, f64, u32) -> bool,
        f32_over: impl Fn(u32, f32, f32, u32) -> bool,
    ) {
        // max(N_min, rate·t): N_min = 10 binding at t = 0 and below rate·t = 10.
        for (steps, t, rate, n_min, over) in [
            (10, 0.0, 0.0, 10, false),
            (11, 0.0, 0.0, 10, true),
            (0, 0.0, 0.0, 0, false),
            (1, 0.0, 0.0, 0, true),
            (100, 0.25, 400.0, 10, false),
            (101, 0.25, 400.0, 10, true),
            (200, 0.25, 400.0, 200, false),
            (201, 0.25, 400.0, 200, true),
        ] {
            assert_eq!(
                f64_over(steps, t, rate, n_min),
                over,
                "f64: {steps} steps against max({n_min}, {rate}·{t})"
            );
            assert_eq!(
                f32_over(steps, t as f32, rate as f32, n_min),
                over,
                "f32: {steps} steps against max({n_min}, {rate}·{t})"
            );
        }
    }

    /// A march under the budget `(n_min, rate)` to `k`, and the cadence's count.
    fn budget_run(k: u32, n_min: u32, rate: f64) -> (HgAdvanced<f64>, u32) {
        let mut p = params64(DEFAULT_TIME);
        p.n_min = n_min;
        p.step_budget_rate = rate;
        let mut cad = Counting::default();
        let out = march::<Rk4, f64, Counting, ExplicitTest>(
            &fixture64(),
            k,
            &p,
            &mut cad,
            &mut ExplicitTest,
        );
        (out, cad.0)
    }

    #[test]
    fn budget() {
        check_allowance(over_allowance::<f64>, over_allowance::<f32>);
        let delta = params64(DEFAULT_TIME).delta_sync;
        // A budget of 0 ends the march after its first step, latched there.
        let (out, followed) = budget_run(8, 0, 0.0);
        assert_eq!(
            (
                out.count.end,
                out.count.steps,
                out.boundary,
                followed,
                out.count.accepted
            ),
            (End::Exhausted, 1, 0, 1, 1),
            "a budget of 0: one step, then Exhausted"
        );
        assert_eq!(
            out.state,
            out.system.image(&out.q, &out.p),
            "the exhausted state latched"
        );
        assert_eq!(
            out.t.to_bits(),
            out.q.t.min(delta).to_bits(),
            "the exhausted time"
        );
        // The steps to boundary 1 and to boundary 2 under a budget that does not bind.
        let (one, _) = budget_run(1, 4_000_000, 0.0);
        let (two, _) = budget_run(2, 4_000_000, 0.0);
        let (s1, s2) = (one.count.steps, two.count.steps);
        assert_eq!((one.boundary, two.boundary), (1, 2));
        // N_min at half of interval 1's steps ends the march inside interval 1, latched; nothing follows it.
        let (out, followed) = budget_run(8, s1 / 2, 0.0);
        assert_eq!(
            (out.count.end, out.boundary),
            (End::Exhausted, 0),
            "N_min = s₁/2 binds in interval 1"
        );
        assert_eq!(
            followed, out.count.accepted,
            "a step followed after the budget ended the march"
        );
        assert!(
            out.count.steps > s1 / 2 && out.count.steps <= s1 / 2 + 1 + 4 + 64,
            "exhausted at its first excess"
        );
        // The allowance reads the time since t = 0: at boundary 1 it is rate·Δ_sync = 2·s₁, above the s₁ steps taken, so
        // interval 2 runs; read on the interval clock it would be N_min = s₁/2 there, and end the march.
        let rate = 2.0 * f64::from(s1) / delta;
        assert!(
            s2 <= 3 * s1,
            "fixture: interval 2 takes no more than twice interval 1's steps"
        );
        let (out, _) = budget_run(2, s1 / 2, rate);
        assert_eq!(
            (out.count.end, out.boundary),
            (End::Marching, 2),
            "the allowance read on the interval clock, not the time since t = 0"
        );
    }

    negative_control!(
        budget,
        "a helper over at equality",
        expected = "steps against max",
        check_allowance(
            |s, t, r, n| f64::from(s) >= (r * t).max(f64::from(n)),
            |s, t, r, n| s as f32 >= (r * t).max(n as f32),
        )
    );

    // ── non_finite ───────────────────────────────────────────────────────────────────────────────────────────

    /// Which component the poisoned stepper sets to NaN.
    #[derive(Clone, Copy, Debug)]
    enum Poison {
        Q,
        P,
        Clock,
    }

    thread_local! {
        static CALLS: Cell<u32> = const { Cell::new(0) };
        static POISON: Cell<Option<Poison>> = const { Cell::new(None) };
    }

    /// RK4 under Heggie, whose sixth step and every later one puts a NaN in the poisoned component.
    struct Poisoned;

    impl HgStepper for Poisoned {
        fn pair_profile() -> CapabilityProfile {
            Form::Rk4.pair_profile()
        }

        fn regularised_step<R: AzReal>(
            sys: &HgSystem<R>,
            q: &HgQ<R>,
            p: &HgP<R>,
            h: R,
        ) -> (HgQ<R>, HgP<R>) {
            let (mut q1, mut p1) = <Rk4 as HgStepper>::regularised_step(sys, q, p, h);
            let n = CALLS.get() + 1;
            CALLS.set(n);
            if n > 5 {
                let nan = R::default() / R::default();
                match POISON.get() {
                    Some(Poison::Q) => q1.q[1][0] = nan,
                    Some(Poison::P) => p1.p[2][1] = nan,
                    Some(Poison::Clock) => q1.t = nan,
                    None => {}
                }
            }
            (q1, p1)
        }
    }

    fn finite64(s: &State<f64>) -> bool {
        s.r.iter()
            .chain(s.p.iter())
            .flatten()
            .all(|x| x.is_finite())
    }

    fn check_non_finite(skip_clock: bool) {
        // Two bodies coincident: R₂ = 0, so the entry dt/dτ is 0 and the march ends before a step.
        let mut s = fixture64();
        s.r[1] = s.r[0];
        for time in [HeggieTime::Eq20, HeggieTime::Eq22] {
            let mut p = params64(time);
            p.n_min = 50;
            let out = march::<Rk4, f64, Counting, ExplicitTest>(
                &s,
                3,
                &p,
                &mut Counting::default(),
                &mut ExplicitTest,
            );
            assert_eq!(
                (
                    out.count.end,
                    out.count.non_finite_entries,
                    out.count.steps,
                    out.boundary
                ),
                (End::NonFinite, 1, 0, 0),
                "{time:?}: a zero entry dt/dτ"
            );
        }
        // A NaN mid-interval in each component: the march ends NonFinite, latched at the last finite state.
        for poison in [Poison::Q, Poison::P, Poison::Clock] {
            CALLS.set(0);
            POISON.set(Some(poison));
            let mut watch = Recorder::new();
            watch.skip_clock = skip_clock;
            let mut p = params64(DEFAULT_TIME);
            p.n_min = 50;
            let mut cad = Counting::default();
            let out = march::<Poisoned, f64, Counting, Recorder<f64>>(
                &fixture64(),
                3,
                &p,
                &mut cad,
                &mut watch,
            );
            POISON.set(None);
            assert_eq!(
                (out.count.end, out.boundary),
                (End::NonFinite, 0),
                "a NaN in {poison:?}: not ended by the finiteness test"
            );
            assert!(
                finite64(&out.state) && out.q.t.is_finite(),
                "{poison:?}: the latched state not finite"
            );
            let last = watch.kept.last().expect("a kept state");
            assert_eq!(
                (out.q, out.p),
                *last,
                "{poison:?}: latched at a state other than the last finite one"
            );
            assert_eq!(
                cad.0, 5,
                "{poison:?}: the cadence followed a step after the NaN"
            );
        }
    }

    #[test]
    fn non_finite() {
        check_non_finite(false);
    }

    negative_control!(
        non_finite,
        "a finiteness test that does not read the clock",
        expected = "not ended by the finiteness test",
        check_non_finite(true)
    );
}
