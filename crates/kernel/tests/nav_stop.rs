//! Navigation stops at the edge and never leaves the manifold under fuzzed edits: [`kernel::chart::nav::nav_stop`],
//! the one generic stop over the `Chart` trait and `validate`, on the gallery's charts.
//!
//! **`nav_stop_at_edge_*`**: a pan on the invariant `(L_z, E)` chart under the linear option, from a
//! feasible centre toward `|L_z| > √(2I(E − U))`, stops at a centre that validates while the next f64 along the path
//! fails, the report naming layer 2 and the constraint; the mass simplex's centre moved toward a zero mass, and its one
//! physical slice, `ν₀`, toward a zero side, stop with every mass `> 0`; a held `K` sliced below 0 stops at `K₀ ≥ 0`;
//! a tilt and a zoom with no centre edit pass unchanged; a lock on a forbidden pixel is refused; a
//! parameter edit whose boundary lies at `λ ≈ 10⁻⁶` stops at adjacent f64s within 62 steps; on the latent chart nothing
//! stops; a pan on the shape sphere's exponential map far enough that its point `n` overflows stops on `Φ`, the
//! decoded configuration finite at the stop and not past it, and one large but short of the overflow is taken whole;
//! the shape sphere's inertia edited to `10³⁰⁸`, −1 or 0 stops on `Φ`, what it builds finite at the stop and not past
//! it; and a pan on the invariant charts past the overflow edge of `K(t)` stops on `Φ` with the edge between the stop
//! and the next value along the path, a lock on the edge taken and one f64 past it refused, and on their linear and
//! mixed `Mapped` forms, whose `validate` does not decode, a pan to `v = f64::MAX` stops on `Φ` likewise; `RestStart`
//! and `HeldLz` keep the `Φ` check of the chart they wrap; and a rest start's held momentum control sliced to NaN or
//! ±∞ stops on `Φ` where it was, one sliced to ±`f64::MAX` taken whole, its decode a system; and an inertia edit
//! between finite ends more than `f64::MAX` apart stops at the edge, not where it began. Controls: a stop that
//! keeps the requested value, a stop one bisection step short, a per-chart override, a centre check that reads `map`
//! alone, the shape sphere's point alone, an invariant chart's frozen controls alone, or a linear mapped invariant
//! chart's `map` alone, a wrapper that drops the wrapped chart's `Φ` check, and a rest start whose `Φ` check is the
//! wrapped chart's alone, and a path that forms the difference of its ends first.
//!
//! **`nav_fuzz_never_leaves*`**: on every gallery chart a seeded sequence of pan, slice, zoom, tilt and
//! lock edits, each through the stop, leaves a centre that validates; on the invariant and Burrau `K` charts and
//! `Φ_θ,L_z` (its `L_z` an energy-type axis; its held `K`), warped, every pixel of a 65 × 65 grid over
//! `[0,1]²` whose own `(a, b)` lie in the square validates at every tilt reached, under every tilt configuration, and
//! each run validates at least one such pixel past its start (the every-pixel claim is read over the chart's square).
//! Where the view's centre lies in the square, every grid pixel's `(a, b)` does too under Lean
//! each axis, with two targets or with one angle set, each angle within ±90°, and that is
//! asserted; a centre outside the square, which the stop admits where it is a system (a held `K₀ = 0`),
//! takes the pixels between it and the window out of the square, past the edge, and the every-pixel claim does not
//! read them. Past 90°, Tip as sheet's range, a turned window's pixel can leave the square, and the in-square arm
//! holds. Under the linear option infeasible pixels appear and each is classified not a system. Controls: the stop
//! disabled, the in-square claim asserted without the centre in the square, and the linear arm run warped or read as
//! a system.
//!
//! The draws are SplitMix64 from fixed seeds, each printed. `I = 1` throughout (the canonical-frame decode).

use std::fmt::Debug;

use kernel::chart::construction::{LzChart, RestChart, HELD_K, NU0};
use kernel::chart::hidden::Hidden;
use kernel::chart::invariant::Invariant;
use kernel::chart::mixed::{Alpha, PRhoX};
use kernel::chart::nav::{nav_stop, Check, Edit, Field, Stop, View};
use kernel::chart::{
    Burrau, BurrauThetaDeltaM, BurrauThetaK, BurrauThetaLz, Chart, ChartOut, Constraint,
    EuclidPlane, Float, HeldK, HeldLz, InvariantLE, InvariantLK, Mapped, Mapping, MassSimplex,
    Mixed, RestStart, ShapeMap, ShapeSphere, ValidationResult,
};
use kernel::decode::Degenerate;
use kernel::generated::links::{Defaults, LinkParams};
use validation::{
    negative_control, BURRAU_THETA_LZ_FRACTION, BURRAU_THETA_LZ_K, BURRAU_THETA_MAX,
    BURRAU_THETA_MIN, EUCLID_M_MAX, EUCLID_M_MIN, EUCLID_NU_MAX, EUCLID_NU_MIN, GAMMA_K, K_MAX,
    MASS_SIMPLEX_EPS_M,
};

/// The link parameters every check here reads: the defaults.
const P: LinkParams<f64> = LinkParams::DEFAULT;
/// A view's centre off `(½, ½)`.
const C: [f64; 2] = [0.37, 0.61];
/// The bound on the bisection's steps: the f64s of `[0, 1]` number fewer than 2⁶². They number `0x3FF0…0 + 1`, just
/// under 2⁶², so halving their bit patterns' interval to adjacent ends takes 61 or 62 steps, by where the edge lies.
const MAX_STEPS: u32 = 62;

// ── The independent check ─────────────────────────────────────────────────────────────────────────────────────────

/// What fails at a view's centre, read from the chart alone: `Φ` where there is no view or its `Φ` is not finite
/// (`Chart::phi_finite`, which `nav_stop_at_edge_shape_overflow` checks against the decode), else `validate`'s
/// constraint; none where the centre passes.
fn verdict<C: Chart<Param = f64>>(view: Option<View<C>>) -> Option<Check> {
    let Some(View {
        chart,
        centre: [u, v],
    }) = view
    else {
        return Some(Check::Phi);
    };
    if !chart.phi_finite(u, v) {
        return Some(Check::Phi);
    }
    match chart.validate_params(u, v, &P) {
        ValidationResult::Valid => None,
        ValidationResult::Project { failed, .. }
        | ValidationResult::Clamp { failed, .. }
        | ValidationResult::Reject { failed } => Some(Check::Failed(failed)),
    }
}

/// The stop of a path from `from` to `to`, checked against the chart alone: the value is on the path at
/// its `λ`; its centre validates; where it stopped, the next f64 above `λ` fails with the check reported, after 61 or
/// 62 steps; where it did not, the value is the one asked for.
fn check_stop<V, C>(what: &str, from: V, to: V, view: impl Fn(V) -> Option<View<C>>, stop: &Stop<V>)
where
    V: Field + PartialEq + Debug,
    C: Chart<Param = f64>,
{
    assert!(
        stop.value == from.along(to, stop.lambda),
        "{what}: the stop {:?} is not on the edit's path at λ = {}",
        stop.value,
        stop.lambda
    );
    assert_eq!(
        verdict(view(stop.value)),
        None,
        "{what}: the stopped centre {:?} fails validate",
        stop.value
    );
    match stop.stopped {
        None => assert!(
            stop.value == to && stop.lambda == 1.0,
            "{what}: taken whole at λ = {}, not the value asked for",
            stop.lambda
        ),
        Some(check) => {
            let next = stop.lambda.next_up();
            assert_eq!(
                verdict(view(from.along(to, next))),
                Some(check),
                "{what}: λ = {} is not adjacent to a failing value naming {check:?}",
                stop.lambda
            );
            assert!(
                (MAX_STEPS - 1..=MAX_STEPS).contains(&stop.steps),
                "{what}: {} bisection steps, not the 61 or 62 that halve the bit patterns of [0, 1] to adjacent f64s",
                stop.steps
            );
        }
    }
}

/// A stand-in stop for the controls: the generic bisection, ended one step short: before the last step that moved its
/// valid end, so the end kept is short of the one the full bisection reaches.
fn one_step_short<V, C>(from: V, to: V, view: impl Fn(V) -> Option<View<C>>) -> Stop<V>
where
    V: Field,
    C: Chart<Param = f64>,
{
    let mut ends = vec![(0u64, None)];
    let (mut lo, mut hi, mut failed) = (0u64, 1f64.to_bits(), None);
    while hi - lo > 1 {
        let mid = lo + (hi - lo) / 2;
        match verdict(view(from.along(to, f64::from_bits(mid)))) {
            None => {
                ends.push((lo, failed));
                lo = mid;
            }
            Some(at) => {
                hi = mid;
                failed = Some(at);
            }
        }
    }
    let (lo, failed) = ends.pop().expect("a step that moved the valid end");
    let lambda = f64::from_bits(lo);
    Stop {
        value: from.along(to, lambda),
        lambda,
        steps: 0,
        stopped: failed.or(verdict(view(to))),
    }
}

// ── The charts ────────────────────────────────────────────────────────────────────────────────────────────────────

fn invariant() -> Invariant<f64> {
    Invariant {
        z_cfg: [0.3, -0.5],
        z_mass: [0.7, -0.4],
        k_max: 1.0,
        gamma_k: 1.5,
    }
}

type LeMapped = Mapped<InvariantLE<f64>, Defaults>;
type LkMapped = Mapped<InvariantLK<f64>, Defaults>;

/// `(L_z, E)` under the linear option on both axes.
fn le_linear() -> LeMapped {
    Mapped::new(InvariantLE(invariant()), [Mapping::Linear; 2])
}

fn lk_linear() -> LkMapped {
    Mapped::new(InvariantLK(invariant()), [Mapping::Linear; 2])
}

fn simplex(nu0: f64) -> MassSimplex<f64> {
    MassSimplex {
        nu0,
        eps_m: MASS_SIMPLEX_EPS_M.number(),
    }
}

fn theta_range() -> [f64; 2] {
    [BURRAU_THETA_MIN.number(), BURRAU_THETA_MAX.number()]
}

fn theta_lz() -> BurrauThetaLz<f64> {
    BurrauThetaLz {
        theta_range: theta_range(),
        k: BURRAU_THETA_LZ_K.number(),
        lz_fraction: BURRAU_THETA_LZ_FRACTION.number(),
    }
}

/// The view of `chart` about the centre `c`.
fn at<C>(chart: C, c: [f64; 2]) -> Option<View<C>> {
    Some(View { chart, centre: c })
}

// ── The stop: the linear option's pan ────────────────────────────────────────────────────────────────────────────

/// The linear `(L_z, E)` chart's parabola at the row `t = ½`: `L_z = (2s − 1)·√(2·K_max)` against
/// `L_max = √(2·K_max·t)`, so the edge is `s = ½ + ½·√t`.
fn le_edge() -> f64 {
    0.5 + 0.5 * 0.5f64.sqrt()
}

/// The linear `(L_z, E)` chart's view about the centre `c`.
fn le_view(c: [f64; 2]) -> Option<View<LeMapped>> {
    at(le_linear(), c)
}

/// The stop under test of a path on the linear `(L_z, E)` chart.
fn le_stop(from: [f64; 2], to: [f64; 2]) -> Stop<[f64; 2]> {
    nav_stop(Edit::Path { from, to }, le_view, &P)
}

/// A pan from `(½, ½)` toward `s = 1` on the linear `(L_z, E)` chart, taken by `take`, and toward `s = 0` on the linear
/// `(L_z, K)` one.
fn check_linear_pan(take: fn([f64; 2], [f64; 2]) -> Stop<[f64; 2]>) {
    let le = le_view;
    let (from, to) = ([0.5, 0.5], [1.0, 0.5]);
    let stop = take(from, to);
    check_stop("(L_z, E) linear pan", from, to, le, &stop);
    let check = stop.stopped.expect("the pan crosses the parabola");
    assert_eq!(check, Check::Failed(Constraint::LzEParabola));
    assert_eq!(check.layer(), Some(2), "the report names layer 2");
    assert_eq!(stop.value[1], 0.5, "a pan along s keeps t");
    assert!(
        (stop.value[0] - le_edge()).abs() < 1e-12,
        "the stop at s = {} is not the parabola's edge {}",
        stop.value[0],
        le_edge()
    );
    println!(
        "(L_z, E) linear: stopped at s = {:?} (λ = {:?}) after {} steps, {check:?}, layer {:?}",
        stop.value[0],
        stop.lambda,
        stop.steps,
        check.layer()
    );
    let lk = |c: [f64; 2]| at(lk_linear(), c);
    let to = [0.0, 0.5];
    let stop = nav_stop(Edit::Path { from, to }, lk, &P);
    check_stop("(L_z, K) linear pan", from, to, lk, &stop);
    assert_eq!(stop.stopped, Some(Check::Failed(Constraint::KAboveLzBound)));
    assert!((stop.value[0] - (1.0 - le_edge())).abs() < 1e-12);
}

#[test]
fn nav_stop_at_edge_linear_pan() {
    check_linear_pan(le_stop);
}

negative_control!(
    nav_stop_at_edge_linear_pan,
    "a stop that keeps the requested value leaves a centre that fails validate",
    expected = "the stopped centre",
    check_linear_pan(|_, to| Stop {
        value: to,
        lambda: 1.0,
        steps: 0,
        stopped: None
    })
);

mod short {
    use super::*;
    negative_control!(
        nav_stop_at_edge_linear_pan,
        "a stop one bisection step short is not adjacent to the failing value",
        expected = "is not adjacent to a failing value",
        check_linear_pan(|from, to| one_step_short(from, to, le_view))
    );
}

// ── The stop: the mass simplex and the held K ────────────────────────────────────────────────────────────────────

/// The decoded masses at a view's centre.
fn masses<C: Chart<Param = f64>>(view: &View<C>) -> [f64; 3] {
    let [u, v] = view.centre;
    view.chart.decode::<Defaults, f64>(u, v).ic.m
}

/// `stop`, or with `kept` the requested value `to` in its place (a control's).
fn keep<V>(stop: Stop<V>, to: V, kept: bool) -> Stop<V> {
    if kept {
        Stop { value: to, ..stop }
    } else {
        stop
    }
}

/// The mass simplex (its hidden coordinates are `ν₀` and the momentum controls): its centre moved toward each zero
/// mass, and `ν₀` sliced toward each zero side, `ν₀ ∉ (0, 1)`. Each stops with every decoded mass `> 0`, the report
/// layer 2's. `kept` keeps the requested values (the control).
fn check_simplex(kept: bool) {
    let chart = RestStart::new(simplex(0.5));
    let pan = |c: [f64; 2]| at(chart, c);
    for to in [[-0.4, C[1]], [1.3, C[1]], [C[0], 1.4]] {
        let stop = keep(nav_stop(Edit::Path { from: C, to }, pan, &P), to, kept);
        let view = pan(stop.value).unwrap();
        let m = masses(&view);
        assert!(
            m.iter().all(|&m| m > 0.0),
            "a move toward a zero mass stops at masses {m:?}"
        );
        check_stop("the mass simplex's centre", C, to, pan, &stop);
        assert_eq!(stop.stopped, Some(Check::Failed(Constraint::MassBuffer)));
    }
    let slice = |nu: f64| chart.sliced(NU0, nu).and_then(|c| at(c, C));
    for to in [-0.5, 1.5] {
        let stop = keep(nav_stop(Edit::Path { from: 0.5, to }, slice, &P), to, kept);
        let view = slice(stop.value).unwrap();
        let m = masses(&view);
        assert!(
            stop.value > 0.0 && stop.value < 1.0 && m.iter().all(|&m| m > 0.0),
            "a slice of ν₀ toward {to} stops at ν₀ = {} with masses {m:?}",
            stop.value
        );
        check_stop("the mass simplex's ν₀", 0.5, to, slice, &stop);
        assert_eq!(stop.stopped, Some(Check::Failed(Constraint::BurrauNu)));
        println!(
            "mass simplex: ν₀ toward {to} stopped at {:?} after {} steps",
            stop.value, stop.steps
        );
    }
}

#[test]
fn nav_stop_at_edge_mass_simplex() {
    check_simplex(false);
}

negative_control!(
    nav_stop_at_edge_mass_simplex,
    "the requested values kept leave a zero mass or a zero side",
    expected = "stops at",
    check_simplex(true)
);

/// The held `K` of `Φ_θ,L_z` sliced toward `K < 0`, bare and held in either mode: the stop holds the centre at
/// `K₀ ≥ 0`. `kept` keeps the requested
/// value (the control).
fn check_held_k(kept: bool) {
    let bare = theta_lz();
    let held = HeldK::new(bare, K_MAX.number(), GAMMA_K.number());
    let linear = HeldK {
        mapping: Mapping::Linear,
        ..held
    };
    check_held_k_on("bare", bare, kept);
    check_held_k_on("warped", held, kept);
    check_held_k_on("linear", linear, kept);
}

/// [`check_held_k`] on one chart holding `K`.
fn check_held_k_on<H: Hidden<Param = f64> + Copy>(name: &str, chart: H, kept: bool) {
    let k0 = theta_lz().k;
    let to = -0.5;
    let view = |k: f64| chart.sliced(HELD_K, k).and_then(|c| at(c, C));
    let stop = keep(nav_stop(Edit::Path { from: k0, to }, view, &P), to, kept);
    assert!(
        stop.value >= 0.0 && stop.stopped.is_some(),
        "the {name} held K sliced toward {to} stops at K₀ = {}, {:?}",
        stop.value,
        stop.stopped
    );
    check_stop(name, k0, to, view, &stop);
    println!(
        "held K, {name}: stopped at K₀ = {:?} after {} steps, {:?}",
        stop.value, stop.steps, stop.stopped
    );
}

#[test]
fn nav_stop_at_edge_held_k() {
    check_held_k(false);
}

negative_control!(
    nav_stop_at_edge_held_k,
    "a held K slice that keeps the requested value leaves K₀ < 0",
    expected = "stops at K₀",
    check_held_k(true)
);

// ── The stop: tilt and zoom, the lock ─────────────────────────────────────────────────────────────────────────────

/// A lock on the linear `(L_z, E)` chart: on a forbidden pixel, past the parabola and below `t = 0`, refused with the
/// centre unchanged and the check named; on a pixel that is a system, taken. `as_path` passes the lock as a pan (the
/// control). And an edit from an accepted value that itself fails: taken where the value asked for passes, refused
/// where it fails.
fn check_lock(as_path: bool) {
    let le = |c: [f64; 2]| at(le_linear(), c);
    let edit = |from, to| {
        if as_path {
            Edit::Path { from, to }
        } else {
            Edit::Lock { from, to }
        }
    };
    for to in [[0.95, 0.5], [0.5, -0.2]] {
        let stop = nav_stop(edit(C, to), le, &P);
        assert!(
            stop.value == C && stop.lambda == 0.0 && stop.steps == 0,
            "a lock on the forbidden pixel {to:?} is not refused: {stop:?}"
        );
        assert_eq!(stop.stopped, verdict(le(to)));
        assert!(stop.stopped.is_some());
    }
    let to = [0.6, 0.8];
    let stop = nav_stop(edit(C, to), le, &P);
    assert_eq!(
        stop,
        Stop {
            value: to,
            lambda: 1.0,
            steps: 0,
            stopped: None
        }
    );
    let outside = [0.95, 0.5];
    let stop = nav_stop(Edit::Path { from: outside, to }, le, &P);
    assert!(stop.value == to && stop.stopped.is_none(), "{stop:?}");
    let stop = nav_stop(
        Edit::Path {
            from: outside,
            to: [0.97, 0.5],
        },
        le,
        &P,
    );
    assert!(
        stop.value == outside && stop.lambda == 0.0 && stop.steps == 0,
        "an edit from a failing value to a failing one is not refused: {stop:?}"
    );
    assert_eq!(stop.stopped, verdict(le([0.97, 0.5])));
}

#[test]
fn nav_stop_at_edge_lock() {
    check_lock(false);
}

negative_control!(
    nav_stop_at_edge_lock,
    "a lock passed as a path is stopped short of the pixel, not refused",
    expected = "is not refused",
    check_lock(true)
);

// ── The stop: a boundary at λ ≈ 10⁻⁶ ───────────────────────────────────────────────────────────────────────────────

/// A parameter edit, the mass simplex's `ν₀` from `10⁻⁶` to `10⁻⁶ − 1`, whose boundary `ν₀ = 0` lies at `λ ≈ 10⁻⁶`:
/// it stops at adjacent f64s within 62 steps (the bisection halves the bit patterns' interval: halving `λ` itself
/// never gets within 64 steps there).
/// `short` takes the stop one bisection step short (the control).
fn check_tiny(short: bool) {
    let (from, to) = (1e-6, 1e-6 - 1.0);
    let view = |nu: f64| at(simplex(nu), C);
    let stop = if short {
        one_step_short(from, to, view)
    } else {
        nav_stop(Edit::Path { from, to }, view, &P)
    };
    check_stop("ν₀ near 0", from, to, view, &stop);
    assert!(
        (stop.lambda - 1e-6).abs() < 1e-15,
        "the boundary at λ = {}",
        stop.lambda
    );
    assert_eq!(stop.stopped, Some(Check::Failed(Constraint::BurrauNu)));
    println!(
        "ν₀ from 1e-6: stopped at ν₀ = {:?}, λ = {:?}, after {} steps",
        stop.value, stop.lambda, stop.steps
    );
}

#[test]
fn nav_stop_at_edge_tiny_lambda() {
    check_tiny(false);
}

negative_control!(
    nav_stop_at_edge_tiny_lambda,
    "a stop one bisection step short of a boundary at λ ≈ 1e-6 is not adjacent",
    expected = "is not adjacent to a failing value",
    check_tiny(true)
);

// ── The stop: the latent chart, and Φ ──────────────────────────────────────────────────────────────────────────────

// ── The stop: one rule, and the report's layers ───────────────────────────────────────────────────────────────────

/// A chart's own remedy in place of the generic stop, registered for one chart by name: `validate`'s projection or
/// clamp of the requested centre, which a chart writing its own rule would take.
fn own_remedy<C: Chart<Param = f64>>(chart: &C, to: [f64; 2]) -> Stop<[f64; 2]> {
    let (value, failed) = match chart.validate(to[0], to[1]) {
        ValidationResult::Project { u, v, failed }
        | ValidationResult::Clamp { u, v, failed, .. } => ([u, v], failed),
        ValidationResult::Reject { failed } => (to, failed),
        ValidationResult::Valid => {
            return Stop {
                value: to,
                lambda: 1.0,
                steps: 0,
                stopped: None,
            }
        }
    };
    Stop {
        value,
        lambda: 1.0,
        steps: 0,
        stopped: Some(Check::Failed(failed)),
    }
}

/// The stop of a centre edit on `chart`, through the registry: the generic stop, or the override registered for the
/// chart's name.
fn stop_for<C: Chart<Param = f64> + Copy>(
    chart: C,
    from: [f64; 2],
    to: [f64; 2],
    overrides: &[&str],
) -> Stop<[f64; 2]> {
    if overrides.contains(&chart.name()) {
        own_remedy(&chart, to)
    } else {
        nav_stop(Edit::Path { from, to }, |c| at(chart, c), &P)
    }
}

/// Every chart's centre edit across its edge is the one rule's: on the stop's path at its `λ`, adjacent to the
/// failing value. A chart whose own `validate` would project or clamp the point (the mass simplex, the linear energy
/// charts, the Burrau family's bounded axes) still stops on the path, not at its remedy. `overrides` registers a
/// chart's own rule by name (the control).
fn check_one_rule(overrides: &[&str]) {
    let to = [1.5, 1.5];
    macro_rules! case {
        ($chart:expr) => {{
            let chart = $chart;
            let stop = stop_for(chart, C, to, overrides);
            check_stop(chart.name(), C, to, |c| at(chart, c), &stop);
            assert!(stop.stopped.is_some(), "{} does not stop", chart.name());
        }};
    }
    case!(le_linear());
    case!(lk_linear());
    case!(simplex(0.5));
    case!(EuclidPlane {
        m_range: [EUCLID_M_MIN.number(), EUCLID_M_MAX.number()],
        nu_range: [EUCLID_NU_MIN.number(), EUCLID_NU_MAX.number()],
    });
    case!(BurrauThetaK {
        theta_range: theta_range(),
        k_max: K_MAX.number(),
        gamma_k: GAMMA_K.number(),
    });
    case!(Mixed::<Alpha, PRhoX, f64>::new(
        [0.0; 8],
        [0.4, 1.2],
        [-0.5, 0.5]
    ));
}

#[test]
fn nav_stop_at_edge_one_rule() {
    check_one_rule(&[]);
}

negative_control!(
    nav_stop_at_edge_one_rule,
    "a per-chart override registered for the mass simplex stops at its own clamp, off the edit's path",
    expected = "is not on the edit's path",
    check_one_rule(&["MassSimplex"])
);

// ── The stop: Φ built outside `map` ───────────────────────────────────────────────────────────────────────────────

/// Whether every mass, position and momentum a view's chart decodes at its centre is finite.
fn decodes_finite<C: Chart<Param = f64>>(view: Option<View<C>>) -> bool {
    let View {
        chart,
        centre: [u, v],
    } = view.expect("a view");
    let ic = chart.decode::<Defaults, f64>(u, v).ic;
    let rp = ic.r.iter().chain(&ic.p).flatten();
    ic.m.iter().chain(rp).all(|x| x.is_finite())
}

/// The shape sphere with its centre check reading `map` and its point `n` alone, not the configuration [`place`]
/// builds from `n` at the chart's inertia, nor the momenta: the stop without the chart's own `Chart::phi_finite` on a
/// chart-parameter edit (the control).
///
/// [`place`]: kernel::chart::shape_sphere::place
#[derive(Clone, Copy)]
struct PointOnly(ShapeSphere<f64>);

impl Chart for PointOnly {
    type Param = f64;

    fn map<F: Float + From<f64>>(&self, u: F, v: F) -> ChartOut<F> {
        self.0.map(u, v)
    }

    fn name(&self) -> &str {
        "PointOnly"
    }

    fn decode<S, R>(&self, u: R, v: R) -> kernel::decode::Decoded<R>
    where
        S: kernel::generated::links::Selection,
        R: kernel::generated::links::LinkReal + kernel::payload::PayloadReal + From<f64>,
    {
        self.0.decode::<S, R>(u, v)
    }

    fn phi_finite(&self, u: f64, v: f64) -> bool {
        let map = self.0.map::<f64>(u, v).z.z;
        map.iter().chain(&self.0.point(u, v)).all(|x| x.is_finite())
    }

    fn validate(&self, u: f64, v: f64) -> ValidationResult {
        self.0.validate(u, v)
    }
}

/// Whether the shape sphere's decode at a view's centre is finite in what it builds: the configuration it places (`ρ̃`,
/// `λ̃`, `r`), the momenta it gauges by `I^{−1/4}`, and the decoded state. At inertia 0 the state's three bodies sit at
/// the origin and its momenta are infinite before the state is formed.
fn builds_finite<C: Chart<Param = f64>>(view: Option<View<C>>) -> bool {
    let View {
        chart,
        centre: [u, v],
    } = view.expect("a view");
    let d = chart.decode::<Defaults, f64>(u, v);
    let c = &d.config;
    let config = c
        .rho_t
        .iter()
        .chain(&c.lambda_t)
        .chain(c.r.iter().flatten());
    decodes_finite(Some(View {
        chart,
        centre: [u, v],
    })) && config
        .chain(d.momentum.p.iter().flatten())
        .all(|x| x.is_finite())
}

/// An edit of the shape sphere's inertia from 1 to `to`, its centre held at `c`, through the stop, on the chart `wrap`
/// builds. Where `to` decodes finite it is taken whole; where it does not, the stop is on `Φ`, its decode finite, and
/// the next f64 of `λ` past it decodes non-finite. Returns whether `to` decoded finite.
fn check_inertia_edit<C: Chart<Param = f64>>(
    name: &str,
    base: ShapeSphere<f64>,
    c: [f64; 2],
    to: f64,
    wrap: impl Fn(ShapeSphere<f64>) -> C,
) -> bool {
    let view = |inertia: f64| at(wrap(ShapeSphere { inertia, ..base }), c);
    let stop = nav_stop(Edit::Path { from: 1.0, to }, view, &P);
    let finite = builds_finite(view(to));
    if finite {
        assert_eq!(
            stop.stopped, None,
            "{name}: the inertia edit 1 → {to:e} at {c:?}, finite, stops"
        );
    } else {
        assert_eq!(
            stop.stopped,
            Some(Check::Phi),
            "{name}: the stop takes the inertia edit 1 → {to:e} at {c:?} whole"
        );
        assert!(
            builds_finite(view(stop.value)),
            "{name}: the stop at inertia {:e} decodes non-finite",
            stop.value
        );
        let past = 1.0.along(to, stop.lambda.next_up());
        assert!(
            !builds_finite(view(past)),
            "{name}: inertia {past:e}, past the stop, decodes finite"
        );
        println!(
            "{name}: inertia 1 → {to:e} at {c:?} stopped at {:e} after {} steps",
            stop.value, stop.steps
        );
    }
    check_stop(name, 1.0, to, view, &stop);
    finite
}

/// The `Φ` check at the centre under a chart-parameter edit: the shape sphere's inertia edited from 1 to `10³⁰⁸`,
/// which overflows `inverse`'s `inertia·(1 + |n₀|)` where `|n₀|` is near 1, to −1, which has no `√a`, and to 0, where the
/// momenta's `I^{−1/4}` is infinite, on the spherical map at three centres and the exponential at `(½, ½)`, and to
/// `10²⁰⁰`, finite, taken whole. `point_only` checks the centre by `map` and the point alone (the control).
fn check_shape_inertia(point_only: bool) {
    let spherical = shape(ShapeMap::Spherical, std::f64::consts::FRAC_PI_4);
    let exponential = shape(ShapeMap::Exponential, std::f64::consts::FRAC_PI_4);
    let cases = [
        (spherical, [0.0, 0.5]),
        (spherical, [0.5, 0.5]),
        (spherical, [0.3, 0.7]),
        (exponential, [0.5, 0.5]),
    ];
    for (base, c) in cases {
        let name = format!("{:?} at {c:?}", base.map);
        for to in [1e308, -1.0, 0.0, 1e200] {
            let finite = if point_only {
                check_inertia_edit(&name, base, c, to, PointOnly)
            } else {
                check_inertia_edit(&name, base, c, to, |s| s)
            };
            if to <= 0.0 {
                assert!(!finite, "{name}: inertia {to:e} decodes finite");
            }
            if to == 1e200 {
                assert!(finite, "{name}: inertia 1e200 decodes non-finite");
            }
        }
    }
    let probe = ShapeSphere {
        inertia: 1e308,
        ..spherical
    };
    assert!(
        !builds_finite(at(probe, [0.0, 0.5])),
        "inertia 1e308 at (0, ½) decodes finite: the overflow arm does not bind"
    );
}

#[test]
fn nav_stop_at_edge_shape_inertia() {
    check_shape_inertia(false);
}

negative_control!(
    nav_stop_at_edge_shape_inertia,
    "a centre check that reads the shape sphere's point alone takes a non-finite inertia whole",
    expected = "the stop takes the inertia edit",
    check_shape_inertia(true)
);

/// A field whose path is `from + λ·(to − from)` as written, the difference formed first (the control): it is ±∞ where
/// finite ends of opposite signs lie more than `f64::MAX` apart, and every value past `λ = 0` with it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Naive(f64);

impl Field for Naive {
    fn along(self, to: Self, lambda: f64) -> Self {
        if lambda == 0.0 {
            self
        } else if lambda == 1.0 {
            to
        } else {
            Naive(self.0 + lambda * (to.0 - self.0))
        }
    }
}

/// The stop's last valid value along a path whose finite ends lie more than `f64::MAX` apart: the shape sphere's
/// inertia edited from `10³⁰⁷`, a system, to `−f64::MAX`. Every inertia between `10³⁰⁷` and 0 is on the path and half
/// of `10³⁰⁷` is a system, so the stop moves, to the last positive inertia that builds finite, the next f64 of `λ`
/// failing `Φ`. And the path itself: its ends bitwise at `λ = 0` and 1, its midpoint finite, a path whose difference
/// is finite `from + λ·(to − from)` bitwise, and a non-finite end as before, NaN from an infinite `from` and `to`'s
/// infinity toward an infinite `to`. `naive` forms the difference first (the control).
fn check_wide_span(naive: bool) {
    let base = shape(ShapeMap::Spherical, std::f64::consts::FRAC_PI_4);
    let view = |inertia: f64| at(ShapeSphere { inertia, ..base }, [0.5, 0.5]);
    let (from, to) = (1e307, -f64::MAX);
    assert!(
        (to - from).is_infinite(),
        "{from:e} and {to:e} differ by a finite value: the wide arm does not bind"
    );
    for inertia in [from, from / 2.0] {
        assert_eq!(
            verdict(view(inertia)),
            None,
            "inertia {inertia:e} is not a system"
        );
    }
    let stop = if naive {
        let stop = nav_stop(
            Edit::Path {
                from: Naive(from),
                to: Naive(to),
            },
            |inertia: Naive| view(inertia.0),
            &P,
        );
        Stop {
            value: stop.value.0,
            lambda: stop.lambda,
            steps: stop.steps,
            stopped: stop.stopped,
        }
    } else {
        nav_stop(Edit::Path { from, to }, view, &P)
    };
    assert!(
        stop.lambda > 0.0 && stop.value < from / 2.0,
        "the inertia edit {from:e} → {to:e} stays short of the edge, at {:e} (λ = {}), though half of it is a system",
        stop.value,
        stop.lambda
    );
    assert_eq!(stop.stopped, Some(Check::Phi));
    assert!(
        stop.value > 0.0,
        "the stop at inertia {:e} is not positive",
        stop.value
    );
    check_stop("inertia across zero", from, to, view, &stop);
    println!(
        "inertia {from:e} → {to:e}: stopped at {:e} (λ = {:?}) after {} steps",
        stop.value, stop.lambda, stop.steps
    );

    assert_eq!(from.along(to, 0.0).to_bits(), from.to_bits());
    assert_eq!(from.along(to, 1.0).to_bits(), to.to_bits());
    let mid = from.along(to, 0.5);
    assert_eq!(
        mid,
        0.5 * from + 0.5 * to,
        "the midpoint of {from:e} and {to:e}"
    );
    assert!(mid.is_finite() && mid < 0.0);
    assert_eq!(
        [from, 0.1].along([to, 0.7], 0.5),
        [mid, 0.1.along(0.7, 0.5)],
        "an array's path is each component's"
    );
    // A finite difference: the path as written, bitwise, which the two-product form is not here.
    let (a, b, lambda) = (0.1f64, 0.7f64, 0.3f64);
    let written = a + lambda * (b - a);
    assert_ne!(
        written.to_bits(),
        ((1.0 - lambda) * a + lambda * b).to_bits(),
        "the two forms agree at ({a}, {b}, {lambda}): the case tells nothing"
    );
    assert_eq!(a.along(b, lambda).to_bits(), written.to_bits());
    // A non-finite end, as before: no straight line from an infinite value, and an infinite `to` reached at once.
    assert!(f64::INFINITY.along(1.0, 0.5).is_nan());
    assert!(f64::NEG_INFINITY.along(f64::INFINITY, 0.5).is_nan());
    assert_eq!(1.0.along(f64::INFINITY, 0.5), f64::INFINITY);
    assert_eq!(1.0.along(f64::NEG_INFINITY, 0.5), f64::NEG_INFINITY);
    assert!(1.0.along(f64::NAN, 0.5).is_nan());
}

#[test]
fn nav_stop_at_edge_wide_span() {
    check_wide_span(false);
}

negative_control!(
    nav_stop_at_edge_wide_span,
    "a path that forms the difference of its ends first leaves an edit across more than f64::MAX where it was",
    expected = "stays short of the edge",
    check_wide_span(true)
);

/// A view's decode at its centre is a system: not degenerate, every momentum finite.
fn decodes_system<C: Chart<Param = f64>>(view: Option<View<C>>) -> bool {
    let View {
        chart,
        centre: [u, v],
    } = view.expect("a view");
    let d = chart.decode::<Defaults, f64>(u, v);
    d.degenerate.is_none() && d.ic.p.iter().flatten().all(|x| x.is_finite())
}

/// A mapped invariant chart with its centre check reading `map` alone, the frozen controls, not the rule's decode: the
/// stop without the linear option's own `Chart::phi_finite` (the control).
#[derive(Clone, Copy)]
struct ControlsOnly<C>(C);

impl<C: Chart<Param = f64>> Chart for ControlsOnly<C> {
    type Param = f64;

    fn map<F: Float + From<f64>>(&self, u: F, v: F) -> ChartOut<F> {
        self.0.map(u, v)
    }

    fn name(&self) -> &str {
        "ControlsOnly"
    }

    fn decode<S, R>(&self, u: R, v: R) -> kernel::decode::Decoded<R>
    where
        S: kernel::generated::links::Selection,
        R: kernel::generated::links::LinkReal + kernel::payload::PayloadReal + From<f64>,
    {
        self.0.decode::<S, R>(u, v)
    }

    fn validate(&self, u: f64, v: f64) -> ValidationResult {
        self.0.validate(u, v)
    }

    fn validate_params(&self, u: f64, v: f64, p: &LinkParams<f64>) -> ValidationResult {
        self.0.validate_params(u, v, p)
    }
}

/// A pan of the view's centre along `v` from `(½, ½)` to `(½, f64::MAX)` on a mapped invariant chart whose vertical
/// axis is linear: it stops on `Φ`, a system at the stop and, at the next value along the path, a centre `validate`
/// accepts whose decode is `INVARIANT_INFEASIBLE`: the overflow edge, which the linear `validate` does not decode.
fn check_linear_overflow_pan<C: Chart<Param = f64>>(
    name: &str,
    view: impl Fn([f64; 2]) -> Option<View<C>>,
) {
    let from = [0.5, 0.5];
    let to = [0.5, f64::MAX];
    let stop = nav_stop(Edit::Path { from, to }, &view, &P);
    assert_eq!(
        stop.stopped,
        Some(Check::Phi),
        "{name}: the stop takes the linear pan to v = f64::MAX, past the overflow edge, whole"
    );
    check_stop(name, from, to, &view, &stop);
    assert!(
        decodes_system(view(stop.value)),
        "{name}: the stop {:?} decodes degenerate",
        stop.value
    );
    let past = from.along(to, stop.lambda.next_up());
    let View {
        chart,
        centre: [u, v],
    } = view(past).expect("a view");
    assert_eq!(
        chart.validate_params(u, v, &P),
        ValidationResult::Valid,
        "{name}: the next value along the path {past:?} fails validate, not Φ"
    );
    assert_eq!(
        chart.decode::<Defaults, f64>(u, v).degenerate,
        Some(Degenerate::InvariantInfeasible),
        "{name}: the next value along the path {past:?} is not INVARIANT_INFEASIBLE"
    );
    println!(
        "{name}: stopped at v = {:?} (λ = {:?}), the next value along the path {:?}",
        stop.value[1], stop.lambda, past[1]
    );
}

/// The `Φ` check at the centre on the mapped invariant charts under the linear option past the overflow edge:
/// `(L_z, E)` and `(L_z, K)` linear on both axes, and `(L_z, E)` warped in `L_z`, linear in `E`; `map_only` checks
/// each centre by `map` alone (the control).
fn check_linear_overflow(map_only: bool) {
    let mixed: LeMapped = Mapped::new(InvariantLE(invariant()), [Mapping::Warped, Mapping::Linear]);
    if map_only {
        check_linear_overflow_pan("(L_z, E) linear, map alone", |c| {
            at(ControlsOnly(le_linear()), c)
        });
        check_linear_overflow_pan("(L_z, K) linear, map alone", |c| {
            at(ControlsOnly(lk_linear()), c)
        });
        check_linear_overflow_pan("(L_z, E) warped L_z, linear E, map alone", |c| {
            at(ControlsOnly(mixed), c)
        });
    }
    check_linear_overflow_pan("(L_z, E) linear", le_view);
    check_linear_overflow_pan("(L_z, K) linear", |c| at(lk_linear(), c));
    check_linear_overflow_pan("(L_z, E) warped L_z, linear E", |c| at(mixed, c));
}

#[test]
fn nav_stop_at_edge_linear_overflow() {
    check_linear_overflow(false);
}

negative_control!(
    nav_stop_at_edge_linear_overflow,
    "a centre check that reads a linear mapped invariant chart's map alone takes the pan past the overflow edge whole",
    expected = "past the overflow edge, whole",
    check_linear_overflow(true)
);

// ── The stop: a wrapped chart's own `Φ` check ────────────────────────────────────────────────────────────────────

/// Where [`Gate`]'s `Φ` check fails: past `u = 0.4`.
const GATE: f64 = 0.4;

/// A registered chart, the mass simplex or the Burrau `(ν, K)` chart, whose `Chart::phi_finite` is its own: false
/// past `u =` [`GATE`], as an override that reads a block built outside `map` would be. Everything else is the chart's.
#[derive(Clone, Copy)]
struct Gate<C>(C);

impl<C: Chart<Param = f64>> Chart for Gate<C> {
    type Param = f64;

    fn map<F: Float + From<f64>>(&self, u: F, v: F) -> ChartOut<F> {
        self.0.map(u, v)
    }

    fn name(&self) -> &str {
        "Gate"
    }

    fn phi_finite(&self, u: f64, _v: f64) -> bool {
        u <= GATE
    }

    fn validate(&self, u: f64, v: f64) -> ValidationResult {
        self.0.validate(u, v)
    }
}

impl RestChart for Gate<MassSimplex<f64>> {
    fn decode_moving<S, R>(
        &self,
        u: R,
        v: R,
        z_mom: [R; 4],
        shift: &kernel::chart::hidden::Shift<R>,
        p: &LinkParams<R>,
    ) -> kernel::decode::Decoded<R>
    where
        S: kernel::generated::links::Selection,
        R: kernel::generated::links::LinkReal + kernel::payload::PayloadReal + From<f64>,
    {
        self.0.decode_moving::<S, R>(u, v, z_mom, shift, p)
    }
}

impl LzChart for Gate<Burrau<f64>> {
    fn kinetic_at<F: Float + kernel::Real + From<f64>>(&self, v: F) -> F {
        self.0.kinetic_at(v)
    }

    fn k_max_at<F: Float + From<f64>>(&self) -> F {
        self.0.k_max_at()
    }

    fn check_axes(&self, u: f64, v: f64) -> ValidationResult {
        self.0.check_axes(u, v)
    }

    fn refused_axes(&self, a: f64, b: f64) -> Option<Constraint> {
        self.0.refused_axes(a, b)
    }

    fn decode_lz<R>(&self, u: R, lz: R, k: R) -> kernel::decode::Decoded<R>
    where
        R: kernel::generated::links::LinkReal + kernel::payload::PayloadReal + From<f64>,
    {
        self.0.decode_lz(u, lz, k)
    }
}

/// A wrapper that forwards `map` and `validate` but not `Chart::phi_finite`, so the wrapped chart's own check is lost
/// (the control).
#[derive(Clone, Copy)]
struct Dropping<C>(C);

impl<C: Chart<Param = f64>> Chart for Dropping<C> {
    type Param = f64;

    fn map<F: Float + From<f64>>(&self, u: F, v: F) -> ChartOut<F> {
        self.0.map(u, v)
    }

    fn name(&self) -> &str {
        self.0.name()
    }

    fn validate(&self, u: f64, v: f64) -> ValidationResult {
        self.0.validate(u, v)
    }
}

/// A pan along `u` from `C` to `u = 0.43`, across [`GATE`], on a wrapper of a [`Gate`]d chart: it stops on `Φ` at the
/// gate, the wrapper keeping the chart's own `Φ` check. `drop` puts the wrapper inside [`Dropping`] (the control).
fn check_wrapped_pan<W: Chart<Param = f64> + Copy>(name: &str, wrapper: W, drop: bool) {
    let to = [0.43, C[1]];
    if drop {
        let view = |c: [f64; 2]| at(Dropping(wrapper), c);
        let stop = nav_stop(Edit::Path { from: C, to }, view, &P);
        assert_eq!(
            stop.stopped,
            Some(Check::Phi),
            "{name}: the wrapper drops the chart's own Φ check"
        );
    }
    let view = |c: [f64; 2]| at(wrapper, c);
    let stop = nav_stop(Edit::Path { from: C, to }, view, &P);
    assert_eq!(
        stop.stopped,
        Some(Check::Phi),
        "{name}: the wrapper drops the chart's own Φ check"
    );
    check_stop(name, C, to, view, &stop);
    assert!(
        stop.value[0] <= GATE && C.along(to, stop.lambda.next_up())[0] > GATE,
        "{name}: the stop {:?} is not at the gate u = {GATE}",
        stop.value
    );
}

/// The `Φ` check at the centre through the wrapping charts: `RestStart` over a gated mass simplex and `HeldLz`,
/// warped and linear, over a gated `(ν, K)` chart, each forwarding the chart's own `Chart::phi_finite`. `drop` reads
/// it through a wrapper that does not (the control).
fn check_wrapped_phi(drop: bool) {
    check_wrapped_pan("RestStart", RestStart::new(Gate(simplex(0.5))), drop);
    let held = HeldLz::new(Gate(nu_k()));
    check_wrapped_pan("HeldLz, warped", held, drop);
    let linear = HeldLz {
        mapping: Mapping::Linear,
        ..held
    };
    check_wrapped_pan("HeldLz, linear", linear, drop);
}

#[test]
fn nav_stop_at_edge_wrapped_phi() {
    check_wrapped_phi(false);
}

negative_control!(
    nav_stop_at_edge_wrapped_phi,
    "a wrapper that does not forward the chart's own Φ check takes the pan across it whole",
    expected = "drops the chart's own Φ check",
    check_wrapped_phi(true)
);

// ── The stop: a rest start's held momentum controls ──────────────────────────────────────────────────────────────

/// A rest start whose `Φ` check is the wrapped chart's alone, its held momentum controls unread (the control).
/// Everything else is the rest start's.
#[derive(Clone, Copy)]
struct Unheld<C>(RestStart<C, f64>);

impl<C: RestChart<Param = f64>> Chart for Unheld<C> {
    type Param = f64;

    fn map<F: Float + From<f64>>(&self, u: F, v: F) -> ChartOut<F> {
        self.0.map(u, v)
    }

    fn name(&self) -> &str {
        self.0.name()
    }

    fn phi_finite(&self, u: f64, v: f64) -> bool {
        self.0.chart.phi_finite(u, v)
    }

    fn validate(&self, u: f64, v: f64) -> ValidationResult {
        self.0.validate(u, v)
    }

    fn validate_params(&self, u: f64, v: f64, p: &LinkParams<f64>) -> ValidationResult {
        self.0.validate_params(u, v, p)
    }
}

/// The edit `edit` of the momentum control `k` of `chart`, through the stop; `unheld` reads the centre through
/// [`Unheld`] (the control).
fn held_stop<C: RestChart<Param = f64>>(
    chart: RestStart<C, f64>,
    k: u32,
    edit: Edit<f64>,
    unheld: bool,
) -> Stop<f64> {
    if unheld {
        let view = |x: f64| chart.sliced(k, x).and_then(|c| at(Unheld(c), C));
        nav_stop(edit, view, &P)
    } else {
        let view = |x: f64| chart.sliced(k, x).and_then(|c| at(c, C));
        nav_stop(edit, view, &P)
    }
}

/// Each held momentum control of the rest start `chart` sliced from `0.3`: toward NaN, `+∞` and `−∞`, whose decode's
/// momenta are NaN (NaN) or whose control is no finite `Φ` (±∞, as on a latent chart's `map`), the path stops on `Φ`
/// where it was and a lock is refused; toward ±`f64::MAX`, the greatest finite control, it is taken whole. The
/// accepted centre decodes to a system each time.
fn check_held_controls_on<C: RestChart<Param = f64>>(
    name: &str,
    chart: RestStart<C, f64>,
    unheld: bool,
) {
    let from = 0.3;
    for k in 2..6 {
        let view = |x: f64| chart.sliced(k, x).and_then(|c| at(c, C));
        for to in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let stop = held_stop(chart, k, Edit::Path { from, to }, unheld);
            assert!(
                stop.stopped == Some(Check::Phi) && stop.value == from,
                "{name}: the held control {k} sliced toward {to} stops at {}, {:?}, not on Φ where it was",
                stop.value,
                stop.stopped
            );
            check_stop(name, from, to, view, &stop);
            let lock = held_stop(chart, k, Edit::Lock { from, to }, unheld);
            assert!(
                lock.stopped == Some(Check::Phi) && lock.value == from && lock.steps == 0,
                "{name}: the held control {k} locked on {to} stops at {}, {:?}, not on Φ where it was",
                lock.value,
                lock.stopped
            );
            assert!(
                decodes_system(view(stop.value)),
                "{name}: the held control {k} stopped at {} decodes to no system",
                stop.value
            );
        }
        for to in [f64::MAX, f64::MIN] {
            let stop = held_stop(chart, k, Edit::Path { from, to }, unheld);
            assert!(
                stop.stopped.is_none() && stop.value == to,
                "{name}: the held control {k} sliced to the finite {to} is not taken whole: {}, {:?}",
                stop.value,
                stop.stopped
            );
            assert!(
                decodes_system(view(stop.value)),
                "{name}: the held control {k} at {to} decodes to no system"
            );
        }
    }
}

/// The `Φ` check at the centre on the rest starts' own hidden coordinates: the mass simplex,
/// the Euclid plane and the δm strip, each momentum control ([`check_held_controls_on`]). `unheld` reads the centre
/// by the wrapped chart's `Φ` check alone (the control).
fn check_held_controls(unheld: bool) {
    check_held_controls_on("mass simplex", RestStart::new(simplex(0.5)), unheld);
    let plane = EuclidPlane {
        m_range: [EUCLID_M_MIN.number(), EUCLID_M_MAX.number()],
        nu_range: [EUCLID_NU_MIN.number(), EUCLID_NU_MAX.number()],
    };
    check_held_controls_on("Euclid plane", RestStart::new(plane), unheld);
    let delta_m = BurrauThetaDeltaM {
        theta_range: theta_range(),
        m_target: BurrauThetaDeltaM::<f64>::equal_masses(),
    };
    check_held_controls_on("Φ_θ,δm", RestStart::new(delta_m), unheld);
}

#[test]
fn nav_stop_at_edge_held_controls() {
    check_held_controls(false);
}

negative_control!(
    nav_stop_at_edge_held_controls,
    "a rest start that checks only the wrapped chart's Φ takes a held momentum control of NaN whole",
    expected = "not on Φ where it was",
    check_held_controls(true)
);

/// The report's layer: 3 for decode sanity, 2 for every other constraint, none for `Φ`. `swap` reads `ComAtOrigin` as
/// layer 2 (the control).
fn check_layers(swap: bool) {
    use Constraint::*;
    let layer3 = [DecodedMassPositive, ComAtOrigin, MomentumZero];
    let layer2 = [
        LzEParabola,
        KNonNegative,
        KAboveLzBound,
        MassPositive,
        MassSum,
        MassBuffer,
        ShapeTheta,
        ShapePhi,
        BurrauNu,
        AxisDomain,
        BurrauTheta,
    ];
    for c in layer3 {
        let want = if swap && c == ComAtOrigin { 2 } else { 3 };
        assert_eq!(Check::Failed(c).layer(), Some(want), "{c:?}'s layer");
    }
    for c in layer2 {
        assert_eq!(Check::Failed(c).layer(), Some(2), "{c:?}'s layer");
    }
    assert_eq!(Check::Phi.layer(), None);
}

#[test]
fn nav_stop_at_edge_layers() {
    check_layers(false);
}

negative_control!(
    nav_stop_at_edge_layers,
    "a decode-sanity constraint read as layer 2 fails",
    expected = "ComAtOrigin's layer",
    check_layers(true)
);

fn shape(map: ShapeMap, scale: f64) -> ShapeSphere<f64> {
    ShapeSphere {
        map,
        n0: [0.0, 0.0, 1.0],
        e1: [1.0, 0.0, 0.0],
        e2: [0.0, 1.0, 0.0],
        scale,
        inertia: 1.0,
        phase: 0.0,
        z_mass: [0.3, -0.4],
        z_mom: [0.2, -0.1, 0.15, 0.05],
    }
}

fn nu_k() -> Burrau<f64> {
    Burrau {
        nu_range: [EUCLID_NU_MIN.number(), EUCLID_NU_MAX.number()],
        k_max: K_MAX.number(),
        gamma_k: GAMMA_K.number(),
    }
}

/// The navigation stop and the chart-aware validation, written from the requirements, not from the
/// implementation.
///
/// - **The edge to the bit**: on a chart written here, one `nav_stop` has never seen (so the rule
///   is generic over the `Chart` trait and `validate`, no chart carrying its own), whose `validate` fails past a wall
///   placed at a chosen f64, a path whose fraction `λ` equals the coordinate stops at exactly the last valid f64, the
///   next f64 failing, within 62 steps, for walls from the smallest subnormal to the f64 just below 1, and for walls
///   drawn at random over the bit patterns of `(0, 1)`. Control: a bisection that halves `λ` itself, not its bit
///   pattern, misses a wall at small `λ`.
/// - **The report's layer** (inverse_encode_contract § "Chart-aware validation"): layer 3 for decode sanity, layer
///   2 for every chart-feasibility constraint, none where `Φ` fails; a centre with no view or a non-finite `Φ` counts
///   as failing.
/// - **The lock**: refused on a pixel that is not a system, the centre unchanged; taken on one that is.
/// - **The latent chart**: nothing stops, at any `z₀` or zoom.
/// - **Tilt**: anchor-preserving, it passes with no centre edit, even from a centre on the edge.
/// - **The fuzz**: seeded pans and locks through the stop on the charts whose centres can leave the
///   manifold (the linear `(L_z, E)` and `(L_z, K)` charts, the mass simplex), 1000 per chart, the centre validating
///   after every edit and the stop binding; control: the stop disabled reaches an invalid centre.
/// - **The 65 × 65 grid**: warped, every pixel of the invariant charts validates, untilted and under Lean
///   each axis; linear, infeasible pixels appear and each is classified not a system. Control: the linear grid read
///   as all valid fails.
mod stop_and_validation {
    use kernel::chart::invariant::Invariant;
    use kernel::chart::nav::{nav_stop, Check, Edit, Field, Stop, View};
    use kernel::chart::{
        Chart, ChartOut, Constraint, Float, InvariantLE, InvariantLK, Latent, Mapped, Mapping,
        MassSimplex, RestStart, ValidationResult,
    };
    use kernel::decode;
    use kernel::generated::links::{Defaults, LinkParams};
    use validation::{negative_control, GAMMA_K, K_MAX, MASS_SIMPLEX_EPS_M};

    const P: LinkParams<f64> = LinkParams::DEFAULT;

    /// The f64s of `[0, 1]` number fewer than 2⁶², so at most 62 halvings of their bit patterns' interval.
    const MAX_STEPS: u32 = 62;

    // ── A seeded generator (SplitMix64) ───────────────────────────────────────────────────────────────────────────────

    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        }

        /// Uniform in `[lo, hi)`.
        fn range(&mut self, lo: f64, hi: f64) -> f64 {
            lo + (hi - lo) * ((self.next() >> 11) as f64 / (1u64 << 53) as f64)
        }
    }

    // ── The independent verdict, from the chart alone ─────────────────────────────────────────────────────────────────

    /// What fails at a view's centre (A1): `Φ` where there is no view or its output is not finite, else `validate`'s
    /// constraint (layers 2 and 3); none where the centre passes.
    fn verdict<C: Chart<Param = f64>>(view: Option<View<C>>) -> Option<Check> {
        let view = match view {
            Some(v) => v,
            None => return Some(Check::Phi),
        };
        let [u, v] = view.centre;
        if view
            .chart
            .map::<f64>(u, v)
            .z
            .z
            .iter()
            .any(|x| !x.is_finite())
        {
            return Some(Check::Phi);
        }
        match view.chart.validate_params(u, v, &P) {
            ValidationResult::Valid => None,
            ValidationResult::Project { failed, .. }
            | ValidationResult::Clamp { failed, .. }
            | ValidationResult::Reject { failed } => Some(Check::Failed(failed)),
        }
    }

    // ── A chart nav_stop has never seen ───────────────────────────────────────────────────────────────────────────────

    /// A chart written here: `validate` passes for `u ∈ [lo, hi]` and fails outside with `constraint`; with `nan`, `Φ`
    /// returns NaN outside instead, `validate` passing everywhere.
    #[derive(Clone, Copy, Debug)]
    struct Wall {
        lo: f64,
        hi: f64,
        constraint: Constraint,
        nan: bool,
    }

    impl Wall {
        fn inside(&self, u: f64) -> bool {
            u >= self.lo && u <= self.hi
        }
    }

    impl Chart for Wall {
        type Param = f64;

        fn map<F: Float + From<f64>>(&self, u: F, v: F) -> ChartOut<F> {
            let uf: f64 = u.to_f64().unwrap_or(f64::NAN);
            let fill = if self.nan && !self.inside(uf) {
                F::nan()
            } else {
                v
            };
            ChartOut {
                z: decode::Latent::new([fill; 8]),
            }
        }

        fn name(&self) -> &str {
            "Wall"
        }

        fn validate(&self, u: f64, _v: f64) -> ValidationResult {
            if self.nan || self.inside(u) {
                ValidationResult::Valid
            } else {
                ValidationResult::Reject {
                    failed: self.constraint,
                }
            }
        }
    }

    fn wall(lo: f64, hi: f64, constraint: Constraint) -> Wall {
        Wall {
            lo,
            hi,
            constraint,
            nan: false,
        }
    }

    /// The view at centre `(x, ½)`.
    fn wall_view(w: Wall) -> impl Fn(f64) -> Option<View<Wall>> {
        move |x| {
            Some(View {
                chart: w,
                centre: [x, 0.5],
            })
        }
    }

    /// The navigation stop, checked against the chart alone: on the path at its `λ`; its centre validates; where it
    /// stopped, the next f64 above `λ` fails with the check reported, within 62 steps; where it did not, the value asked
    /// for, taken whole.
    fn assert_stop<V, C>(
        what: &str,
        from: V,
        to: V,
        view: &impl Fn(V) -> Option<View<C>>,
        stop: &Stop<V>,
    ) where
        V: Field + PartialEq + std::fmt::Debug,
        C: Chart<Param = f64>,
    {
        assert!(
            stop.value == from.along(to, stop.lambda),
            "{what}: the stop is off the path"
        );
        assert_eq!(
            verdict(view(stop.value)),
            None,
            "{what}: the accepted centre {:?} fails validate",
            stop.value
        );
        assert!(stop.steps <= MAX_STEPS, "{what}: {} steps", stop.steps);
        match stop.stopped {
            None => assert!(
                stop.value == to && stop.lambda == 1.0,
                "{what}: not taken whole"
            ),
            Some(check) => {
                let next = from.along(to, stop.lambda.next_up());
                assert_eq!(
                    verdict(view(next)),
                    Some(check),
                    "{what}: λ = {:e} is not the last valid f64",
                    stop.lambda
                );
            }
        }
    }

    /// The edge cases and seeded walls; `stop` the stop under test.
    /// A stop of a path on the wall chart: `nav_stop`, or a control's.
    type WallStop = fn(Edit<f64>, &dyn Fn(f64) -> Option<View<Wall>>) -> Stop<f64>;

    fn check_edge_to_the_bit(stop: WallStop) {
        let mut edges = vec![
            f64::from_bits(1),
            1e-300,
            f64::MIN_POSITIVE,
            1e-6,
            0.25,
            0.5,
            1.0f64.next_down(),
        ];
        let seed = 0x5EED_2038_u64;
        println!("seed {seed:#x}");
        let mut rng = Rng(seed);
        for _ in 0..300 {
            let bits = rng.next() % 1f64.to_bits();
            edges.push(f64::from_bits(bits.max(1)));
        }
        for edge in edges {
            let w = wall(f64::NEG_INFINITY, edge, Constraint::LzEParabola);
            let view = wall_view(w);
            // from 0 to 1, the coordinate is the fraction itself, so the last valid λ is the wall.
            let s = stop(Edit::Path { from: 0.0, to: 1.0 }, &view);
            assert_stop("wall", 0.0, 1.0, &view, &s);
            assert_eq!(
                s.lambda, edge,
                "the stop at λ = {:e} is not the wall {edge:e}",
                s.lambda
            );
            assert_eq!(s.value, edge);
            assert_eq!(s.stopped, Some(Check::Failed(Constraint::LzEParabola)));
            // The reverse direction: from 1 toward 0 with the wall below.
            let w = wall(edge, f64::INFINITY, Constraint::MassBuffer);
            let view = wall_view(w);
            let s = stop(Edit::Path { from: 1.0, to: 0.0 }, &view);
            assert_stop("reverse wall", 1.0, 0.0, &view, &s);
            assert!(s.value >= edge && s.stopped == Some(Check::Failed(Constraint::MassBuffer)));
        }
    }

    fn real_stop(edit: Edit<f64>, view: &dyn Fn(f64) -> Option<View<Wall>>) -> Stop<f64> {
        nav_stop(edit, view, &P)
    }

    #[test]
    fn nav_stop_at_edge_to_the_bit() {
        check_edge_to_the_bit(real_stop);
    }

    /// The reading physics review F4 corrected: bisection halving `λ` itself, 64 steps. Used only by the control.
    #[cfg(feature = "controls")]
    fn halving_lambda(edit: Edit<f64>, view: &dyn Fn(f64) -> Option<View<Wall>>) -> Stop<f64> {
        let Edit::Path { from, to } = edit else {
            unreachable!()
        };
        let (mut lo, mut hi, mut failed) = (0.0f64, 1.0f64, verdict(view(to)));
        for _ in 0..64 {
            let mid = 0.5 * (lo + hi);
            match verdict(view(from.along(to, mid))) {
                None => lo = mid,
                Some(c) => {
                    hi = mid;
                    failed = Some(c);
                }
            }
        }
        Stop {
            value: from.along(to, lo),
            lambda: lo,
            // Reported within the bound, so the control isolates the adjacency check.
            steps: MAX_STEPS,
            stopped: failed,
        }
    }

    negative_control!(
        nav_stop_at_edge_to_the_bit,
        "a bisection that halves λ itself never reaches adjacent f64s at a wall near λ = 0",
        expected = "is not the last valid f64",
        check_edge_to_the_bit(halving_lambda)
    );

    // ── The report's layer, and Φ ─────────────────────────────────────────────────────────────────────────────────────

    /// inverse_encode_contract § "Chart-aware validation": layer 3, decode sanity; layer 2, chart feasibility.
    const LAYERS: [(Constraint, u8); 14] = [
        (Constraint::LzEParabola, 2),
        (Constraint::KNonNegative, 2),
        (Constraint::KAboveLzBound, 2),
        (Constraint::MassPositive, 2),
        (Constraint::MassSum, 2),
        (Constraint::MassBuffer, 2),
        (Constraint::ShapeTheta, 2),
        (Constraint::ShapePhi, 2),
        (Constraint::BurrauNu, 2),
        (Constraint::AxisDomain, 2),
        (Constraint::BurrauTheta, 2),
        (Constraint::DecodedMassPositive, 3),
        (Constraint::ComAtOrigin, 3),
        (Constraint::MomentumZero, 3),
    ];

    fn check_layers(table: &[(Constraint, u8)]) {
        for &(c, layer) in table {
            let view = wall_view(wall(f64::NEG_INFINITY, 0.3, c));
            let s = nav_stop(Edit::Path { from: 0.0, to: 1.0 }, &view, &P);
            assert_stop("layer", 0.0, 1.0, &view, &s);
            let check = s.stopped.expect("the wall stops the edit");
            assert_eq!(check, Check::Failed(c));
            assert_eq!(check.layer(), Some(layer), "{c:?}: the report's layer");
        }
    }

    #[test]
    fn nav_stop_at_edge_reports_layer() {
        check_layers(&LAYERS);
    }

    negative_control!(
        nav_stop_at_edge_reports_layer,
        "decode sanity read as layer 2 is caught",
        expected = "the report's layer",
        check_layers(&[(Constraint::DecodedMassPositive, 2)])
    );

    fn check_phi(stop: WallStop) {
        // Φ non-finite past the wall, validate passing everywhere.
        let w = Wall {
            lo: f64::NEG_INFINITY,
            hi: 0.7,
            constraint: Constraint::LzEParabola,
            nan: true,
        };
        let view = wall_view(w);
        let s = stop(Edit::Path { from: 0.1, to: 0.9 }, &view);
        assert_stop("Φ non-finite", 0.1, 0.9, &view, &s);
        assert_eq!(s.stopped, Some(Check::Phi));
        assert_eq!(Check::Phi.layer(), None);
        assert!(
            s.value <= 0.7 && 0.7 - s.value < 1e-15,
            "the stop at {} is not at the wall",
            s.value
        );
        // No view can be built past the wall.
        let none = |x: f64| {
            (x <= 0.4).then_some(View {
                chart: wall(f64::NEG_INFINITY, f64::INFINITY, Constraint::MassSum),
                centre: [x, 0.5],
            })
        };
        let s = stop(Edit::Path { from: 0.0, to: 1.0 }, &none);
        assert_stop("no view", 0.0, 1.0, &none, &s);
        assert_eq!(s.stopped, Some(Check::Phi));
        assert_eq!(s.lambda, 0.4);
    }

    #[test]
    fn nav_stop_at_edge_phi_fails() {
        check_phi(real_stop);
    }

    /// A stop blind to `Φ`: it consults `validate` alone, at the target, and takes the edit whole where that passes (a
    /// missing view read as passing). Used only by the control.
    #[cfg(feature = "controls")]
    fn phi_blind(edit: Edit<f64>, view: &dyn Fn(f64) -> Option<View<Wall>>) -> Stop<f64> {
        let Edit::Path { from, to } = edit else {
            unreachable!()
        };
        let passes = view(to).is_none_or(|v| {
            let [u, w] = v.centre;
            matches!(v.chart.validate_params(u, w, &P), ValidationResult::Valid)
        });
        let (value, lambda) = if passes { (to, 1.0) } else { (from, 0.0) };
        Stop {
            value,
            lambda,
            steps: 0,
            stopped: None,
        }
    }

    negative_control!(
        nav_stop_at_edge_phi_fails,
        "a stop blind to Φ accepts a centre where Φ is not finite, or has no view",
        expected = "fails validate",
        check_phi(phi_blind)
    );

    // ── The lock ──────────────────────────────────────────────────────────────────────────────────────────────────────

    type LeMapped = Mapped<InvariantLE<f64>, Defaults>;
    type LkMapped = Mapped<InvariantLK<f64>, Defaults>;

    fn invariant() -> Invariant<f64> {
        Invariant {
            z_cfg: [0.4, -0.3],
            z_mass: [0.2, 0.6],
            k_max: K_MAX.number(),
            gamma_k: GAMMA_K.number(),
        }
    }

    fn le(mapping: Mapping) -> LeMapped {
        Mapped::new(InvariantLE(invariant()), [mapping; 2])
    }

    fn lk(mapping: Mapping) -> LkMapped {
        Mapped::new(InvariantLK(invariant()), [mapping; 2])
    }

    fn at<C>(chart: C) -> impl Fn([f64; 2]) -> Option<View<C>>
    where
        C: Copy,
    {
        move |c| Some(View { chart, centre: c })
    }

    /// A lock, or with `lock` false a pan (the control's).
    fn lock_or_pan<V>(lock: bool, from: V, to: V) -> Edit<V> {
        if lock {
            Edit::Lock { from, to }
        } else {
            Edit::Path { from, to }
        }
    }

    fn check_lock(lock: bool) {
        let edit = |from, to| lock_or_pan(lock, from, to);
        // The wall chart: a lock past the wall is refused, the centre unchanged.
        let view = wall_view(wall(f64::NEG_INFINITY, 0.5, Constraint::MassPositive));
        let s = nav_stop(edit(0.2, 0.9), &view, &P);
        assert!(
            s.value == 0.2 && s.stopped == Some(Check::Failed(Constraint::MassPositive)),
            "a lock on a pixel that is not a system is not refused: {s:?}"
        );
        let s = nav_stop(edit(0.2, 0.45), &view, &P);
        assert_eq!(s.value, 0.45, "a lock on a system is taken");
        // The linear (L_z, E) chart: a pixel far outside the parabola, then a feasible one.
        let v = at(le(Mapping::Linear));
        let from = [0.5, 0.6];
        let forbidden_px = [0.02, 0.1];
        assert!(
            verdict(v(forbidden_px)).is_some(),
            "the fixture's pixel is forbidden"
        );
        let s = nav_stop(lock_or_pan(lock, from, forbidden_px), &v, &P);
        assert!(
            s.value == from && s.stopped.is_some(),
            "a lock on a pixel that is not a system is not refused: {s:?}"
        );
    }

    #[test]
    fn nav_stop_at_edge_lock() {
        check_lock(true);
    }

    negative_control!(
        nav_stop_at_edge_lock,
        "a lock passed as a pan is stopped part-way, not refused with the centre unchanged",
        expected = "is not refused",
        check_lock(false)
    );

    // ── The latent chart: nothing stops ───────────────────────────────────────────────────────────────────────────────

    fn check_latent<C: Chart<Param = f64> + Copy>(other: Option<C>) {
        let mut rng = Rng(0x001A_7E47_u64);
        let draw = |rng: &mut Rng, s: f64| core::array::from_fn::<f64, 8, _>(|_| rng.range(-s, s));
        for i in 0..200 {
            let q1 = draw(&mut rng, 3.0);
            let q2 = draw(&mut rng, 3.0);
            let from = draw(&mut rng, 5.0);
            let to = draw(&mut rng, if i % 2 == 0 { 50.0 } else { 5.0 });
            let view = |z0: [f64; 8]| {
                Some(View {
                    chart: Latent { z0, q1, q2 },
                    centre: [0.5, 0.5],
                })
            };
            let s = nav_stop(Edit::Path { from, to }, view, &P);
            assert!(
                s.stopped.is_none() && s.value == to && s.steps == 0,
                "a pan on the latent chart stopped: {s:?}"
            );
            // Zoom about the centre, in and out by 10⁶.
            let zoom = |k: f64| {
                Some(View {
                    chart: Latent { z0: from, q1, q2 }.zoomed(k),
                    centre: [0.5, 0.5],
                })
            };
            for to in [1e-6, 1e6] {
                let s = nav_stop(Edit::Path { from: 1.0, to }, zoom, &P);
                assert!(
                    s.stopped.is_none() && s.value == to && s.steps == 0,
                    "a zoom stopped: {s:?}"
                );
            }
        }
        if let Some(chart) = other {
            let v = at(chart);
            let s = nav_stop(
                Edit::Path {
                    from: [0.5, 0.5],
                    to: [1.5, 0.5],
                },
                &v,
                &P,
            );
            assert!(
                s.stopped.is_none(),
                "a pan on the latent chart stopped: {s:?}"
            );
        }
    }

    #[test]
    fn nav_stop_at_edge_latent_nothing_stops() {
        check_latent::<LeMapped>(None);
    }

    negative_control!(
        nav_stop_at_edge_latent_nothing_stops,
        "the same check on a linear (L_z, E) chart sees a stop",
        expected = "on the latent chart stopped",
        check_latent(Some(le(Mapping::Linear)))
    );

    // ── Tilt passes with no centre edit ───────────────────────────────────────────────────────────────────────────────

    // ── The fuzz ──────────────────────────────────────────────────────────────────────────────────────────────────────

    /// ≥ 1000 edits per chart, as the requirement's verification asks.
    const EDITS: u32 = 1000;

    /// Seeded pans (three in four) and locks from a valid centre to one drawn over `[−0.5, 1.5]²`, each through the stop,
    /// or taken whole with `disabled`; the centre must validate after each. Returns (stops, refusals).
    fn fuzz<C: Chart<Param = f64> + Copy>(
        name: &str,
        chart: C,
        start: [f64; 2],
        seed: u64,
        disabled: bool,
    ) -> (u32, u32) {
        println!("{name}: seed {seed:#x}, {EDITS} edits");
        let view = at(chart);
        assert_eq!(verdict(view(start)), None, "{name}: the start is valid");
        let mut rng = Rng(seed);
        let mut centre = start;
        let (mut stops, mut refusals) = (0, 0);
        for i in 0..EDITS {
            let to = [rng.range(-0.5, 1.5), rng.range(-0.5, 1.5)];
            let lock = rng.next().is_multiple_of(4);
            let edit = if lock {
                Edit::Lock { from: centre, to }
            } else {
                Edit::Path { from: centre, to }
            };
            let s = if disabled {
                Stop {
                    value: to,
                    lambda: 1.0,
                    steps: 0,
                    stopped: None,
                }
            } else {
                nav_stop(edit, &view, &P)
            };
            if s.stopped.is_some() {
                if s.value == centre {
                    refusals += 1;
                } else {
                    stops += 1;
                }
            }
            centre = s.value;
            assert_eq!(
                verdict(view(centre)),
                None,
                "{name}: edit {i} left the manifold at {centre:?}"
            );
        }
        println!("{name}: {stops} stopped, {refusals} refused");
        (stops, refusals)
    }

    fn check_fuzz(disabled: bool) {
        let (s, r) = fuzz(
            "(L_z, E) linear",
            le(Mapping::Linear),
            [0.5, 0.5],
            0xC6_0001,
            disabled,
        );
        assert!(s > 0 && r > 0, "the fuzz never reached the edge");
        let (s, r) = fuzz(
            "(L_z, K) linear",
            lk(Mapping::Linear),
            [0.5, 0.5],
            0xC6_0002,
            disabled,
        );
        assert!(s > 0 && r > 0, "the fuzz never reached the edge");
        let simplex = RestStart::new(MassSimplex {
            nu0: 0.5,
            eps_m: MASS_SIMPLEX_EPS_M.number(),
        });
        let (s, r) = fuzz("mass simplex", simplex, [0.4, 0.3], 0xC6_0003, disabled);
        assert!(s > 0 && r > 0, "the fuzz never reached the edge");
        // And on the mass simplex every decoded mass stays positive at the final centre's neighbours too: checked per edit
        // by validate above; check the decode once more at fresh valid stops.
        let view = at(simplex);
        let mut rng = Rng(0xC6_0004);
        for _ in 0..200 {
            let to = [rng.range(-1.0, 2.0), rng.range(-1.0, 2.0)];
            let s = nav_stop(
                Edit::Path {
                    from: [0.4, 0.3],
                    to,
                },
                &view,
                &P,
            );
            let m = simplex.decode::<Defaults, f64>(s.value[0], s.value[1]).ic.m;
            assert!(
                m.iter().all(|&m| m > 0.0),
                "a stop at {:?} has masses {m:?}",
                s.value
            );
        }
    }

    #[test]
    fn nav_fuzz_never_leaves() {
        check_fuzz(false);
    }

    negative_control!(
        nav_fuzz_never_leaves,
        "the fuzz with the stop disabled reaches an invalid centre",
        expected = "left the manifold",
        check_fuzz(true)
    );

    // ── The 65 × 65 grid, warped and linear ───────────────────────────────────────────────────────────────────────────
}

/// The navigation stop on the invariant charts under the linear option, written from the stop's rule
/// ("accept a pan … or chart-parameter edit only if the chart's centre … still passes validate's layers 2 and 3, a
/// centre whose Φ fails counting as failing") and the linear option's ("a linear mapping is an option per axis, its
/// infeasible pixels 'not a system' and the navigation stop keeping the centre feasible"), not from the
/// implementation.
///
/// The oracle is the decode at the accepted centre, never the chart's own report: what the stop accepts must decode to
/// a three-body system, every mass positive and finite, every position and momentum finite, and no `DEGENERATE`
/// reason, and must validate. Probes, on `Mapped` `(L_z, E)` and `(L_z, K)` with every per-axis mix that has a linear
/// axis (the option is per axis): far pans in seeded directions at magnitudes up to `f64::MAX`, straight up,
/// down and sideways, and `K_max` / `γ_K` edits toward huge, zero and negative targets.
///
/// The arm binds: some target is not a system and the stop is shown to hold short of it. Control: the stop disabled
/// (each edit taken whole) accepts a centre that is not a system.
mod linear_option {
    use kernel::chart::invariant::Invariant;
    use kernel::chart::nav::{nav_stop, Edit, Field, Stop, View};
    use kernel::chart::{Chart, InvariantLE, InvariantLK, Mapped, Mapping, ValidationResult};
    use kernel::generated::links::{Defaults, LinkParams};
    use validation::{negative_control, GAMMA_K, K_MAX};

    const P: LinkParams<f64> = LinkParams::DEFAULT;

    /// The per-axis mixes with at least one linear axis.
    const MIXES: [[Mapping; 2]; 3] = [
        [Mapping::Linear, Mapping::Linear],
        [Mapping::Warped, Mapping::Linear],
        [Mapping::Linear, Mapping::Warped],
    ];

    /// SplitMix64, seeded.
    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        }

        fn unit(&mut self) -> f64 {
            (self.next() >> 11) as f64 / (1u64 << 53) as f64
        }
    }

    /// Whether a view exists and its centre decodes to a system.
    fn is_system<C: Chart<Param = f64>>(view: &Option<View<C>>) -> bool {
        let Some(View {
            chart,
            centre: [u, v],
        }) = view
        else {
            return false;
        };
        let d = chart.decode::<Defaults, f64>(*u, *v);
        d.degenerate.is_none()
            && d.ic.m.iter().all(|m| m.is_finite() && *m > 0.0)
            && d.ic
                .r
                .iter()
                .chain(&d.ic.p)
                .flatten()
                .all(|x| x.is_finite())
    }

    fn validates<C: Chart<Param = f64>>(view: &Option<View<C>>) -> bool {
        view.as_ref().is_some_and(|w| {
            w.chart.validate_params(w.centre[0], w.centre[1], &P) == ValidationResult::Valid
        })
    }

    /// Edits from `from` to each target through the stop (or taken whole when `disabled`): every accepted value must be
    /// a system and validate. Returns (targets not a system, of those held short).
    fn edits<V, C>(
        name: &str,
        view: &dyn Fn(V) -> Option<View<C>>,
        from: V,
        targets: &[V],
        disabled: bool,
    ) -> (u32, u32)
    where
        V: Field + PartialEq + core::fmt::Debug,
        C: Chart<Param = f64>,
    {
        assert!(is_system(&view(from)), "{name}: the start is not a system");
        assert!(
            validates(&view(from)),
            "{name}: the start does not validate"
        );
        let (mut bad, mut held) = (0, 0);
        for &to in targets {
            let s: Stop<V> = if disabled {
                Stop {
                    value: to,
                    lambda: 1.0,
                    steps: 0,
                    stopped: None,
                }
            } else {
                nav_stop(Edit::Path { from, to }, view, &P)
            };
            if !is_system(&view(to)) {
                bad += 1;
                if s.value != to {
                    held += 1;
                }
            }
            if s.stopped.is_none() {
                assert_eq!(
                    s.value, to,
                    "{name}: an unstopped edit to {to:?} moved elsewhere"
                );
            } else {
                assert!(
                    s.steps <= 62,
                    "{name}: {} bisection steps for {to:?}",
                    s.steps
                );
            }
            let accepted = view(s.value);
            assert!(
                is_system(&accepted),
                "{name}: the stop accepted {:?} (edit to {to:?}, {:?}), which is not a system",
                s.value,
                s.stopped
            );
            assert!(
                validates(&accepted),
                "{name}: the stop accepted {:?} (edit to {to:?}), which does not validate",
                s.value
            );
        }
        println!("{name}: {bad} targets not a system, {held} held short");
        (bad, held)
    }

    fn invariant() -> Invariant<f64> {
        Invariant {
            z_cfg: [0.4, -0.3],
            z_mass: [0.2, 0.6],
            k_max: K_MAX.number(),
            gamma_k: GAMMA_K.number(),
        }
    }

    const MAGS: [f64; 9] = [0.5, 2.0, 10.0, 1e10, 1e100, 1e200, 1e300, 1e308, f64::MAX];

    const SCALARS: [f64; 12] = [
        2.0,
        1e10,
        1e100,
        1e300,
        f64::MAX,
        1e-300,
        0.0,
        -1e-300,
        -1.0,
        -1e10,
        -1e308,
        -f64::MAX,
    ];

    fn pan_targets(seed: u64) -> Vec<[f64; 2]> {
        let mut rng = Rng(seed);
        let mut out = Vec::new();
        for &m in &MAGS {
            for _ in 0..4 {
                let a = rng.unit() * core::f64::consts::TAU;
                out.push([0.5 + 0.5 * m * a.cos(), 0.5 + 0.5 * m * a.sin()]);
            }
            out.push([0.5, 0.5 + 0.5 * m]);
            out.push([0.5, 0.5 - 0.5 * m]);
            out.push([0.5 + 0.5 * m, 0.5]);
        }
        out.push([0.5, f64::MAX]);
        out
    }

    fn run<I: Copy>(
        label: &str,
        make: impl Fn(Invariant<f64>) -> I,
        seed: u64,
        disabled: bool,
    ) -> (u32, u32)
    where
        Mapped<I, Defaults>: Chart<Param = f64> + Copy,
    {
        let mut total = (0, 0);
        for (k, mix) in MIXES.iter().enumerate() {
            let name = format!("{label} {mix:?}");
            let chart = Mapped::<I, Defaults>::new(make(invariant()), *mix);
            let s = seed + k as u64;
            println!("{name}: pan seed {s:#x}");
            let mut add = |r: (u32, u32)| total = (total.0 + r.0, total.1 + r.1);
            add(edits(
                &format!("{name}: pan"),
                &|c| Some(View { chart, centre: c }),
                [0.5, 0.5],
                &pan_targets(s),
                disabled,
            ));
            let base = invariant();
            let at = |inv: Invariant<f64>| {
                Some(View {
                    chart: Mapped::<I, Defaults>::new(make(inv), *mix),
                    centre: [0.5, 0.5],
                })
            };
            add(edits(
                &format!("{name}: K_max"),
                &|x: f64| at(Invariant { k_max: x, ..base }),
                base.k_max,
                &SCALARS,
                disabled,
            ));
            add(edits(
                &format!("{name}: γ_K"),
                &|x: f64| at(Invariant { gamma_k: x, ..base }),
                base.gamma_k,
                &SCALARS,
                disabled,
            ));
        }
        total
    }

    fn check(disabled: bool) {
        let le = run("(L_z, E)", InvariantLE, 0x0038_1E00, disabled);
        let lk = run("(L_z, K)", InvariantLK, 0x0038_1C00, disabled);
        for (name, (bad, held)) in [("(L_z, E)", le), ("(L_z, K)", lk)] {
            // Under the linear option a far pan reaches infeasible or overflowing centres.
            assert!(
                bad > 0,
                "{name}: no target is not a system: the probe never reached the edge"
            );
            if !disabled {
                assert!(held > 0, "{name}: the stop never held an edit short");
            }
        }
    }

    #[test]
    fn nav_stop_at_edge_linear_centre_is_a_system() {
        check(false);
    }

    negative_control!(
    nav_stop_at_edge_linear_centre_is_a_system,
    "the stop disabled, each edit taken whole, accepts a centre that is not a system on a linear invariant chart",
    expected = "which is not a system",
    check(true)
);
}

/// The chart edit's stop on an edit whose finite ends lie more than `f64::MAX` apart, written from the
/// edit-stop requirement ("an edit that would cross must stop at the last valid value along its own path, found by
/// bisection on the edit's fraction λ ∈ [0, 1] … until the two ends are adjacent f64 values (at most 62 steps), the
/// valid end kept, and must report the layer and the constraint that stopped it"), not from the implementation.
///
/// The probe is the shape sphere's inertia, a system at every positive value tried here and none at a negative one,
/// edited from a huge positive value to a huge negative one, the two finite and their difference past
/// `f64::MAX`. The path is the straight segment between them; it crosses zero at `λ* = from / (from − to)`, strictly
/// inside `(0, 1)`, and every value before the crossing is positive. The oracle is that geometry and the decode at the
/// accepted value, never the path the implementation computes:
/// - the accepted value decodes to a system and validates;
/// - it is the *last* valid value: two adjacent f64s of `[0, 1]` differ by at most `ε/2`, so the valid end of the
///   bisection lies within one such step of the crossing, an inertia no more than `4ε·(|from| + |to|)` above zero
///   (the step itself, and the rounding of a value of that magnitude, each bounded by `ε·(|from| + |to|)`);
/// - its `λ` is the fraction of the segment it sits at, `(from − value) / (from − to)`, formed on halved ends so
///   nothing overflows, to `4ε`;
/// - at most 62 steps, the check named;
/// - on a two-component field, the component the edit leaves alone keeps its value bitwise.
///
/// The premise binds: each start, and a ladder of inertias from it down to the bound, are asserted systems, so the
/// valid part of the path reaches the bound. Control: a field whose path forms `to − from` first, infinite here, puts
/// every interior value at −∞ and the stop stays where it began.
mod wide_span {
    use kernel::chart::nav::{nav_stop, Edit, Field, Stop, View};
    use kernel::chart::{Chart, ShapeMap, ShapeSphere, ValidationResult};
    use kernel::generated::links::{Defaults, LinkParams};
    use validation::negative_control;

    const P: LinkParams<f64> = LinkParams::DEFAULT;

    /// Whether the view's centre decodes to a system: masses positive and finite, positions and momenta finite, no
    /// degenerate reason.
    fn is_system<C: Chart<Param = f64>>(view: &View<C>) -> bool {
        let d = view
            .chart
            .decode::<Defaults, f64>(view.centre[0], view.centre[1]);
        d.degenerate.is_none()
            && d.ic.m.iter().all(|m| m.is_finite() && *m > 0.0)
            && d.ic
                .r
                .iter()
                .chain(&d.ic.p)
                .flatten()
                .all(|x| x.is_finite())
    }

    fn validates<C: Chart<Param = f64>>(view: &View<C>) -> bool {
        view.chart
            .validate_params(view.centre[0], view.centre[1], &P)
            == ValidationResult::Valid
    }

    fn shape(map: ShapeMap) -> ShapeSphere<f64> {
        ShapeSphere {
            map,
            n0: [0.0, 0.6, 0.8],
            e1: [1.0, 0.0, 0.0],
            e2: [0.0, 0.8, -0.6],
            scale: 0.7,
            inertia: 1.3,
            phase: 0.2,
            z_mass: [0.1, -0.2],
            z_mom: [0.3, 0.0, -0.25, 0.1],
        }
    }

    fn view(map: ShapeMap, inertia: f64, phase: f64) -> View<ShapeSphere<f64>> {
        View {
            chart: ShapeSphere {
                inertia,
                phase,
                ..shape(map)
            },
            centre: [0.5, 0.5],
        }
    }

    /// A scalar field whose path is `from + λ·(to − from)` with the difference formed first (the control): −∞ at every
    /// interior `λ` once the ends lie more than `f64::MAX` apart.
    #[derive(Clone, Copy, Debug, PartialEq)]
    struct DifferenceFirst(f64);

    impl Field for DifferenceFirst {
        fn along(self, to: Self, lambda: f64) -> Self {
            if lambda == 0.0 {
                self
            } else if lambda == 1.0 {
                to
            } else {
                DifferenceFirst(self.0 + lambda * (to.0 - self.0))
            }
        }
    }

    /// The ends of the edits: each start a positive inertia, each target negative, their difference past `f64::MAX`.
    const ENDS: [(f64, f64); 4] = [
        (1e307, -f64::MAX),
        (1e307, -1.75e308),
        (5e307, -1.4e308),
        (2e306, -f64::MAX),
    ];

    /// What the edit-stop requirement asks of the stop of an inertia edit `from → to` across zero.
    fn assert_last_valid(name: &str, map: ShapeMap, from: f64, to: f64, phase: f64, s: &Stop<f64>) {
        let bound = 4.0 * f64::EPSILON * from.abs() + 4.0 * f64::EPSILON * to.abs();
        assert!(
            s.stopped.is_some(),
            "{name}: the edit {from:e} → {to:e} ends at a negative inertia and was not stopped"
        );
        assert!(
            s.steps <= 62,
            "{name}: {} bisection steps, more than 62",
            s.steps
        );
        let at = view(map, s.value, phase);
        assert!(
            is_system(&at) && validates(&at),
            "{name}: the stop accepted inertia {:e}, which is not a system",
            s.value
        );
        assert!(
        s.value > 0.0 && s.value <= bound,
        "{name}: the edit {from:e} → {to:e} stopped at inertia {:e} (λ = {:e}), not the last valid value: every \
         inertia down to {bound:e} is on the path and a system",
        s.value,
        s.lambda
    );
        let fraction = (from / 2.0 - s.value / 2.0) / (from / 2.0 - to / 2.0);
        assert!(
            (s.lambda - fraction).abs() <= 4.0 * f64::EPSILON,
            "{name}: the stop reports λ = {:e}, its value {:e} sits at {fraction:e} of the path",
            s.lambda,
            s.value
        );
        assert!(
            s.lambda > 0.0 && s.lambda < 1.0,
            "{name}: a stop at λ = {}",
            s.lambda
        );
    }

    fn check(difference_first: bool) {
        for map in [ShapeMap::Spherical, ShapeMap::Exponential] {
            for (from, to) in ENDS {
                let name = format!("{map:?} inertia {from:e} → {to:e}");
                assert!(
                from.is_finite() && to.is_finite() && (to - from).is_infinite(),
                "{name}: the ends are not finite and more than f64::MAX apart: the case tells nothing"
            );
                let bound = 4.0 * f64::EPSILON * from.abs() + 4.0 * f64::EPSILON * to.abs();
                // The premise: the valid part of the path reaches the bound.
                let mut rung = from;
                while rung > bound {
                    let at = view(map, rung, 0.2);
                    assert!(
                    is_system(&at) && validates(&at),
                    "{name}: inertia {rung:e}, between the start and the bound, is not a system"
                );
                    rung /= 8.0;
                }
                let at = view(map, bound, 0.2);
                assert!(
                    is_system(&at) && validates(&at),
                    "{name}: the bound {bound:e} is not a system"
                );
                assert!(
                    !is_system(&view(map, to, 0.2)),
                    "{name}: the negative inertia asked for is a system: the edit crosses no edge"
                );

                let s: Stop<f64> = if difference_first {
                    let s = nav_stop(
                        Edit::Path {
                            from: DifferenceFirst(from),
                            to: DifferenceFirst(to),
                        },
                        |x: DifferenceFirst| Some(view(map, x.0, 0.2)),
                        &P,
                    );
                    Stop {
                        value: s.value.0,
                        lambda: s.lambda,
                        steps: s.steps,
                        stopped: s.stopped,
                    }
                } else {
                    nav_stop(
                        Edit::Path { from, to },
                        |x: f64| Some(view(map, x, 0.2)),
                        &P,
                    )
                };
                println!(
                    "{name}: stopped at {:e} (λ = {:e}, {} steps, {:?}), bound {bound:e}",
                    s.value, s.lambda, s.steps, s.stopped
                );
                assert_last_valid(&name, map, from, to, 0.2, &s);

                if !difference_first {
                    // The same edit as one of two components, the phase left alone.
                    let phase = 0.2f64;
                    let pair = nav_stop(
                        Edit::Path {
                            from: [from, phase],
                            to: [to, phase],
                        },
                        |x: [f64; 2]| Some(view(map, x[0], x[1])),
                        &P,
                    );
                    assert_eq!(
                        pair.value[1].to_bits(),
                        phase.to_bits(),
                        "{name}: the phase, which the edit leaves alone, moved"
                    );
                    let scalar = Stop {
                        value: pair.value[0],
                        lambda: pair.lambda,
                        steps: pair.steps,
                        stopped: pair.stopped,
                    };
                    assert_last_valid(
                        &format!("{name} (with the phase)"),
                        map,
                        from,
                        to,
                        phase,
                        &scalar,
                    );

                    // A lock across the same span is refused, the value unchanged.
                    let lock = nav_stop(
                        Edit::Lock { from, to },
                        |x: f64| Some(view(map, x, 0.2)),
                        &P,
                    );
                    assert_eq!(
                        lock.value.to_bits(),
                        from.to_bits(),
                        "{name}: a refused lock moved"
                    );
                    assert!(
                        lock.stopped.is_some(),
                        "{name}: a lock on a negative inertia was taken"
                    );
                }
            }
        }
    }

    #[test]
    fn nav_stop_at_edge_span_past_f64_max() {
        check(false);
    }

    negative_control!(
    nav_stop_at_edge_span_past_f64_max,
    "a path that forms the difference of its ends first leaves an edit across more than f64::MAX where it began",
    expected = "not the last valid value",
    check(true)
);
}
