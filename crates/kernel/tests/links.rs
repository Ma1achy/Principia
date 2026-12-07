//! The generated link functions (`kernel::generated::links`; dd_generation_root §3.9, §5 test 8) and chart
//! constants (`kernel::generated::constants`):
//! - `link_properties_cover_every_entry`: the links under test here are every generated entry.
//! - `link_properties_a_constraint`: §5 test 8 (a), fuzzed at f32 and f64 across the domain, saturation included:
//!   simplex outputs positive and summing to 1, interval outputs in range, half-line outputs positive.
//! - `link_properties_b_round_trip`: (b), `f(f⁻¹(f(x)))` against `f(x)` in physical units, within the ε clamp's
//!   tolerance (inverse_encode Part 4), at f32 and f64.
//! - `link_properties_c_log_det`: (c), the analytic log-det against the numeric Jacobian's log volume factor, `log |J|`
//!   or, for the 3×2 simplex Jacobian, `log √det(JᵀJ)`, at f64.
//! - `link_properties_d_c1`: (d), the central-difference derivative continuous along a fine grid through saturation.
//! - `link_properties_log_det_finite`: every log-det finite at f32 and f64 for every finite control up to 10³⁰, far
//!   past where `exp` and `cosh` overflow, and the two precisions agreeing to f32 round-off (walls W7, W9).
//! - `link_properties_log_det_half_max`: the edge of that range, per float (§3.9): finite for one control at
//!   `|x| ≤ MAX/2`, and for two at `|z₁| = |z₂| = MAX/4` and at `(MAX/2, 0)` in either order; one float past,
//!   where the computed `2|x|` or `2|z₁| + 2|z₂|` overflows, −∞ for an entry with a `log sech²` term (within half an
//!   ulp of where its true value passes `−MAX`), and finite up to `MAX` for the others.
//! - `link_selection_defaults_resolve_by_name`: the baked defaults are the named entries.
//! - `chart_constants_values`: the generated constants equal their specified values at f32 and f64.
//! - `chart_constants_source_scan`: no float literal of a chart constant's value in `crates/kernel/src/{decode,encode}`,
//!   in either module form (`decode.rs` or `decode/`).
//!
//! Each property is a check over a link behind function pointers, so its control runs the same check on a link broken
//! for it. The step and tolerances of (c) and (d) are a calibration: the values here are the proposal, with the
//! measured discrepancy per link as evidence, unconfirmed until the M2 gate.

use std::path::Path;

use kernel::generated::constants::ChartConstants;
use kernel::generated::links::*;
use proptest::prelude::*;
#[cfg(feature = "controls")]
use std::f64::consts::{FRAC_PI_2, PI};
use validation::{negative_control, prop};

// ── The links under test ────────────────────────────────────────────────────────────────────────────────────────

/// A link at f64 and f32, behind function pointers, with its codomain's constraint and bounds.
#[derive(Clone, Copy)]
struct Under {
    name: &'static str,
    codomain: &'static str,
    constraint: Constraint,
    lo: f64,
    hi: f64,
    /// The size of the values its computation rounds, so the scale of its absolute round-off: 1 for the simplex,
    /// the larger end's magnitude for an interval, and 0 for a line, whose round-off is relative to its value.
    scale: f64,
    controls: usize,
    forward64: fn(&[f64]) -> Vec<f64>,
    inverse64: fn(&[f64]) -> Vec<f64>,
    log_det64: fn(&[f64]) -> f64,
    forward32: fn(&[f32]) -> Vec<f32>,
    inverse32: fn(&[f32]) -> Vec<f32>,
    log_det32: fn(&[f32]) -> f32,
}

fn under<const C: usize, const P: usize, L: Link<C, P>>() -> Under {
    Under {
        name: L::NAME,
        codomain: <L::Codomain as Codomain>::NAME,
        constraint: <L::Codomain as Codomain>::CONSTRAINT,
        lo: <L::Codomain as Codomain>::LO,
        hi: <L::Codomain as Codomain>::HI,
        scale: match <L::Codomain as Codomain>::CONSTRAINT {
            Constraint::Simplex => 1.0,
            Constraint::Bounded | Constraint::Symmetric => {
                let (lo, hi) = (<L::Codomain as Codomain>::LO, <L::Codomain as Codomain>::HI);
                lo.abs().max(hi.abs())
            }
            Constraint::Positive | Constraint::Unbounded | Constraint::Periodic => 0.0,
        },
        controls: C,
        forward64: |v| L::forward::<f64>(v.try_into().expect("the controls")).to_vec(),
        inverse64: |v| L::inverse::<f64>(v.try_into().expect("the components")).to_vec(),
        log_det64: |v| L::log_det::<f64>(v.try_into().expect("the controls")),
        forward32: |v| L::forward::<f32>(v.try_into().expect("the controls")).to_vec(),
        inverse32: |v| L::inverse::<f32>(v.try_into().expect("the components")).to_vec(),
        log_det32: |v| L::log_det::<f32>(v.try_into().expect("the controls")),
    }
}

/// `v` at the float `R`, for the broken links of the controls.
#[cfg(feature = "controls")]
fn num<R: LinkReal>(v: f64) -> R {
    R::from(v).expect("a finite f64 converts")
}

/// Every generated entry, in registry order.
fn registry() -> Vec<Under> {
    vec![
        under::<2, 3, SoftmaxTanh>(),
        under::<2, 3, StickBreaking>(),
        under::<1, 1, SigmoidAlpha>(),
        under::<1, 1, TanhAlpha>(),
        under::<1, 1, SoftsignAlpha>(),
        under::<1, 1, SigmoidQ>(),
        under::<1, 1, TanhQ>(),
        under::<1, 1, SoftsignQ>(),
        under::<1, 1, Softplus>(),
        under::<1, 1, Exp>(),
        under::<1, 1, Identity>(),
        under::<1, 1, PeriodicBeta>(),
    ]
}

/// The links under test are `names`, each once, in order.
fn check_covers(under: &[Under], names: &[&str]) {
    let tested: Vec<&str> = under.iter().map(|u| u.name).collect();
    assert_eq!(
        tested, names,
        "the links under test are not every generated entry"
    );
}

#[test]
fn link_properties_cover_every_entry() {
    check_covers(&registry(), &NAMES);
}

negative_control!(
    link_properties_cover_every_entry,
    "a list missing an entry must fail the cover check",
    expected = "the links under test are not every generated entry",
    check_covers(&registry()[1..], &NAMES)
);

// ── The domain ──────────────────────────────────────────────────────────────────────────────────────────────────

/// The fuzzed control range at f64 and f32: `|x| ≤ ⌊ln MAX⌋`, the widest over which `exp` stays finite, so every link
/// is saturated well inside it (σ by `|x| ≈ 17` at f32, 37 at f64).
const X64: f64 = 709.0;
const X32: f64 = 88.0;

/// A control drawn across the domain: from all of it, from the transition into saturation, or from the centre.
fn control() -> impl Strategy<Value = (usize, f64)> {
    (0usize..3, -1.0f64..=1.0)
}

/// The control `(k, u)` draws at the range `x_max`.
fn at((k, u): (usize, f64), x_max: f64) -> f64 {
    u * [x_max, 40.0, 4.0][k]
}

/// Fixed controls besides the fuzzed ones: the domain's ends, saturation and the centre.
fn fixed(x_max: f64) -> Vec<f64> {
    vec![
        -x_max, -40.0, -20.0, -10.0, -1.0, 0.0, 1.0, 10.0, 20.0, 40.0, x_max,
    ]
}

/// Every pair of fixed controls, or each fixed control, for a link of `controls` controls.
fn fixed_points(controls: usize, x_max: f64) -> Vec<Vec<f64>> {
    let xs = fixed(x_max);
    if controls == 1 {
        xs.iter().map(|&x| vec![x]).collect()
    } else {
        xs.iter()
            .flat_map(|&a| xs.iter().map(move |&b| vec![a, b]))
            .collect()
    }
}

/// Runs `check` on `u` at each fixed point and fuzzed point of its controls, at f64's domain and f32's.
fn over_domain(u: &Under, check: impl Fn(&Under, &[f64], f64)) {
    for x_max in [X64, X32] {
        for x in fixed_points(u.controls, x_max) {
            check(u, &x, x_max);
        }
    }
    let draws = proptest::collection::vec(control(), u.controls);
    prop::run(&draws, |d| {
        for x_max in [X64, X32] {
            let x: Vec<f64> = d.iter().map(|&c| at(c, x_max)).collect();
            check(u, &x, x_max);
        }
        Ok(())
    });
}

// ── (a) Constraint preservation ─────────────────────────────────────────────────────────────────────────────────

/// `y` satisfies `u`'s constraint at a float of machine epsilon `eps`: simplex outputs finite, positive and summing to
/// 1 within the sum's round-off, `4·eps`; interval outputs finite and in the closed `[u.lo, u.hi]`, compared at the
/// exact bounds in f64, not their rounded images, at f32 as at f64 (the f32 bounds round toward zero, dd_decoder
/// §3.2; §5 test 8 (a)), which a saturated control may reach but never pass; half-line outputs finite and positive;
/// real-line outputs finite.
fn check_constraint(u: &Under, x: &[f64], y: &[f64], eps: f64) {
    let at = |what: &str| {
        format!(
            "{} at {x:?} gives {y:?}, {what} (constraint not preserved)",
            u.name
        )
    };
    assert!(y.iter().all(|v| v.is_finite()), "{}", at("not finite"));
    match u.constraint {
        Constraint::Simplex => {
            assert!(y.iter().all(|&m| m > 0.0), "{}", at("a mass not positive"));
            let sum: f64 = y.iter().sum();
            assert!(
                (sum - 1.0).abs() <= 4.0 * eps,
                "{}",
                at("masses not summing to 1")
            );
        }
        Constraint::Bounded | Constraint::Symmetric => {
            assert!(
                y.iter().all(|&v| u.lo <= v && v <= u.hi),
                "{}",
                at("out of range")
            );
        }
        Constraint::Positive => assert!(y.iter().all(|&v| v > 0.0), "{}", at("not positive")),
        Constraint::Unbounded | Constraint::Periodic => {}
    }
}

/// (a) at f64 and, where `x` is within f32's domain, at f32.
fn check_a(u: &Under, x: &[f64], x_max: f64) {
    if x_max == X64 {
        check_constraint(u, x, &(u.forward64)(x), f64::EPSILON);
    } else {
        let x32: Vec<f32> = x.iter().map(|&v| v as f32).collect();
        let y: Vec<f64> = (u.forward32)(&x32).iter().map(|&v| v as f64).collect();
        check_constraint(u, x, &y, f32::EPSILON as f64);
    }
}

#[test]
fn link_properties_a_constraint() {
    for u in registry() {
        over_domain(&u, check_a);
    }
}

/// A bounded link onto `α` that overshoots its range by 1%: `y = 1.01·(π/2)·σ(x)`.
#[cfg(feature = "controls")]
struct Overshoot;

#[cfg(feature = "controls")]
impl Link<1, 1> for Overshoot {
    const NAME: &'static str = "overshoot";
    type Codomain = Alpha;
    fn forward<R: LinkReal>(v: [R; 1]) -> [R; 1] {
        let [y] = SigmoidAlpha::forward(v);
        [y * num::<R>(1.01)]
    }
    fn inverse<R: LinkReal>(v: [R; 1]) -> [R; 1] {
        SigmoidAlpha::inverse(v)
    }
    fn log_det<R: LinkReal>(v: [R; 1]) -> R {
        SigmoidAlpha::log_det(v)
    }
}

/// Softmax of unsaturated logits `5·z`, which underflows a mass to 0.
#[cfg(feature = "controls")]
struct BareSoftmax;

#[cfg(feature = "controls")]
impl Link<2, 3> for BareSoftmax {
    const NAME: &'static str = "bare_softmax";
    type Codomain = Mass;
    fn forward<R: LinkReal>(v: [R; 2]) -> [R; 3] {
        let e = |z: R| (z * R::MU_MAX).exp();
        let total = R::one() + e(v[0]) + e(v[1]);
        [R::one() / total, e(v[0]) / total, e(v[1]) / total]
    }
    fn inverse<R: LinkReal>(v: [R; 3]) -> [R; 2] {
        SoftmaxTanh::inverse(v)
    }
    fn log_det<R: LinkReal>(v: [R; 2]) -> R {
        SoftmaxTanh::log_det(v)
    }
}

negative_control!(
    link_properties_a_constraint,
    "a bounded link overshooting its range must fail the constraint check",
    expected = "out of range",
    over_domain(&under::<1, 1, Overshoot>(), check_a)
);

/// `sigmoid_alpha` with the round-to-nearest f32 image of π/2, `num(FRAC_PI_2)·σ(x)`: at f32 `num` rounds π/2 to the
/// nearest, `0x3FC9_0FDB`, above π/2, which a saturated control reaches (the generated image rounds toward zero).
#[cfg(feature = "controls")]
struct NearestPi;

#[cfg(feature = "controls")]
impl Link<1, 1> for NearestPi {
    const NAME: &'static str = "nearest_pi";
    type Codomain = Alpha;
    fn forward<R: LinkReal>(v: [R; 1]) -> [R; 1] {
        let s = R::one() / (R::one() + (-v[0]).exp());
        [num::<R>(FRAC_PI_2) * s]
    }
    fn inverse<R: LinkReal>(v: [R; 1]) -> [R; 1] {
        SigmoidAlpha::inverse(v)
    }
    fn log_det<R: LinkReal>(v: [R; 1]) -> R {
        SigmoidAlpha::log_det(v)
    }
}

#[cfg(feature = "controls")]
mod nearest_pi_constraint_control {
    use super::*;

    negative_control!(
        link_properties_a_constraint,
        "the round-to-nearest f32 image of π/2 passes the exact bound and must fail the constraint check",
        expected = "out of range",
        over_domain(&under::<1, 1, NearestPi>(), check_a)
    );
}

#[cfg(feature = "controls")]
mod simplex_constraint_control {
    use super::*;

    negative_control!(
        link_properties_a_constraint,
        "unsaturated softmax underflows a mass to 0 and must fail the positivity check",
        expected = "a mass not positive",
        over_domain(&under::<2, 3, BareSoftmax>(), check_a)
    );
}

// ── (b) Round trip in physical units ────────────────────────────────────────────────────────────────────────────

/// The clamp's tolerance in `u`'s physical units: how far the ε clamp can move a value that saturated past it
/// (inverse_encode Part 4). The mass inverse clamps the logits at `(1 − ε_μ)·μ_max`, moving each by at most
/// `ε_μ·μ_max`, and a mass by less; an interval's inverse clamps `s` or `u` within `ε` of its end, moving `y` by at
/// most `ε·(b − a)`; the lines and the periodic `β` have no clamp, so nothing.
fn clamp_tolerance(u: &Under) -> f64 {
    match u.codomain {
        "mass" => f64::EPS_MU * f64::MU_MAX,
        "alpha" => f64::EPS_Z * (u.hi - u.lo),
        "momentum" => f64::EPS_Q * (u.hi - u.lo),
        _ => 0.0,
    }
}

/// `|xₖ·∂fᵢ/∂xₖ|` summed over the controls `k`, for each component `i` of `u`'s forward at `x`: how far one ulp of
/// relative error in representing the control moves `yᵢ`, over `eps` (PIT-9). The derivative is a central
/// difference at f64 of step `10⁻⁷·max(1, |xₖ|)`, backward where the forward step overflows.
fn sensitivity(u: &Under, x: &[f64]) -> Vec<f64> {
    let y = (u.forward64)(x);
    let mut out = vec![0.0; y.len()];
    for k in 0..x.len() {
        let h = 1e-7 * x[k].abs().max(1.0);
        let at = |d: f64| {
            let mut v = x.to_vec();
            v[k] += d;
            (u.forward64)(&v)
        };
        let (plus, minus) = (at(h), at(-h));
        let (plus, width) = if plus.iter().all(|v| v.is_finite()) {
            (plus, 2.0 * h)
        } else {
            (y.clone(), h)
        };
        for (i, o) in out.iter_mut().enumerate() {
            *o += x[k].abs() * ((plus[i] - minus[i]) / width).abs();
        }
    }
    out
}

/// `f(f⁻¹(y))` against `y = f(x)`, in physical units, within the clamp's tolerance and the round-off: the
/// computation's own, `4·eps` of its scale and of `|y|`, and that of representing the control, which moves `yᵢ` by
/// `eps·Σₖ|xₖ·∂fᵢ/∂xₖ|` ([`sensitivity`]; PIT-9), so `4·eps·(scale + |yᵢ| + Σₖ|xₖ·∂fᵢ/∂xₖ|)`; the smallest normal is
/// a floor for subnormal `y`.
fn check_round_trip(u: &Under, x: &[f64], y: &[f64], again: &[f64], eps: f64, tiny: f64) {
    let moved = sensitivity(u, x);
    for ((a, b), m) in y.iter().zip(again).zip(&moved) {
        let tol = clamp_tolerance(u) + 4.0 * eps * (u.scale + a.abs() + m) + tiny;
        assert!(
            (a - b).abs() <= tol,
            "{} at {x:?}: f(x) = {y:?}, f(f⁻¹(f(x))) = {again:?}: off by {} > {tol} (round trip)",
            u.name,
            (a - b).abs()
        );
    }
}

/// (b) at f64 and f32.
fn check_b(u: &Under, x: &[f64], x_max: f64) {
    if x_max == X64 {
        let y = (u.forward64)(x);
        let again = (u.forward64)(&(u.inverse64)(&y));
        check_round_trip(u, x, &y, &again, f64::EPSILON, f64::MIN_POSITIVE);
    } else {
        let x32: Vec<f32> = x.iter().map(|&v| v as f32).collect();
        let y = (u.forward32)(&x32);
        let again = (u.forward32)(&(u.inverse32)(&y));
        let widen = |v: &[f32]| v.iter().map(|&a| a as f64).collect::<Vec<_>>();
        let (eps, tiny) = (f32::EPSILON as f64, f32::MIN_POSITIVE as f64);
        check_round_trip(u, &widen(&x32), &widen(&y), &widen(&again), eps, tiny);
    }
}

#[test]
fn link_properties_b_round_trip() {
    for u in registry() {
        over_domain(&u, check_b);
    }
}

/// `π·σ(x)`, the forward of the controls below: a sigmoid onto `[0, π]`, a link no block selects.
#[cfg(feature = "controls")]
fn sigmoid_onto_pi<R: LinkReal>(v: [R; 1]) -> [R; 1] {
    [num::<R>(PI) / (R::one() + (-v[0]).exp())]
}

/// `log (π·σ(x)·(1 − σ(x)))`, the log-det of [`sigmoid_onto_pi`].
#[cfg(feature = "controls")]
fn sigmoid_onto_pi_log_det<R: LinkReal>(v: [R; 1]) -> R {
    let s = R::one() / (R::one() + (-v[0]).exp());
    (num::<R>(PI) * s * (R::one() - s)).ln()
}

/// σ onto `β` whose inverse clamps `s` at `10⁻³`, not `ε_z`.
#[cfg(feature = "controls")]
struct WideClamp;

#[cfg(feature = "controls")]
impl Link<1, 1> for WideClamp {
    const NAME: &'static str = "wide_clamp";
    type Codomain = Beta;
    fn forward<R: LinkReal>(v: [R; 1]) -> [R; 1] {
        sigmoid_onto_pi(v)
    }
    fn inverse<R: LinkReal>(v: [R; 1]) -> [R; 1] {
        let eps = num::<R>(1e-3);
        let s = (v[0] / num::<R>(PI)).max(eps).min(R::one() - eps);
        [(s / (R::one() - s)).ln()]
    }
    fn log_det<R: LinkReal>(v: [R; 1]) -> R {
        sigmoid_onto_pi_log_det(v)
    }
}

/// σ onto `β` whose inverse clamps `s` at `4·ε_z`: off by `3·ε_z·π` in saturation, beyond the clamp's tolerance but
/// inside the `4·eps·|x|·|y|` term (b) once allowed at f32, `1.3·10⁻⁴` at `|x| = 88`.
#[cfg(feature = "controls")]
struct FourEpsClamp;

#[cfg(feature = "controls")]
impl Link<1, 1> for FourEpsClamp {
    const NAME: &'static str = "four_eps_clamp";
    type Codomain = Beta;
    fn forward<R: LinkReal>(v: [R; 1]) -> [R; 1] {
        sigmoid_onto_pi(v)
    }
    fn inverse<R: LinkReal>(v: [R; 1]) -> [R; 1] {
        let eps = num::<R>(4.0) * R::EPS_Z;
        let s = (v[0] / num::<R>(PI)).max(eps).min(R::one() - eps);
        [(s / (R::one() - s)).ln()]
    }
    fn log_det<R: LinkReal>(v: [R; 1]) -> R {
        sigmoid_onto_pi_log_det(v)
    }
}

#[cfg(feature = "controls")]
mod round_trip_tightness_control {
    use super::*;

    negative_control!(
        link_properties_b_round_trip,
        "an inverse clamping at 4·ε_z must fail (b) at f32 too, where |x|·|y| once hid it",
        expected = "(round trip)",
        over_domain(&under::<1, 1, FourEpsClamp>(), |u, x, x_max| {
            if x_max == X32 {
                check_b(u, x, x_max)
            }
        })
    );
}

negative_control!(
    link_properties_b_round_trip,
    "an inverse clamping at 10⁻³ moves a saturated value past the ε clamp's tolerance",
    expected = "(round trip)",
    over_domain(&under::<1, 1, WideClamp>(), check_b)
);

// ── (c) The log-det against a numeric Jacobian ──────────────────────────────────────────────────────────────────

/// The proposed (c) (unconfirmed until the M2 gate): the central-difference step, the control range
/// the comparison spans, and the tolerance on `|analytic − numeric|` of the log volume factor, beside the numeric
/// Jacobian's own round-off ([`c_allowance`]).
///
/// The comparison spans `±C_RANGE`, but it resolves an error only where the round-off allowance is small: as a forward
/// saturates its Jacobian's columns shrink, the allowance grows, and past a radius that depends on the link (about
/// 1.3 for `softmax_tanh`, 5 for tanh, 9 for σ, all of ±20 for softsign and the lines) (c) cannot fire (PIT-3).
/// [`resolved_radius`] measures it per link, and the evidence prints it.
const C_STEP: f64 = 1e-5;
const C_RANGE: f64 = 20.0;
const C_TOL: f64 = 1e-5;

/// The numeric Jacobian of `u`'s forward at `x`, by central differences of step [`C_STEP`], column `k` the derivative
/// along control `k`, with each column's round-off bound: each value it differences is off by at most 16 ulps of
/// `max(|f|, scale)`, so each entry by at most `16·eps·max(|f|, scale)/h`.
fn jacobian(u: &Under, x: &[f64]) -> Vec<(Vec<f64>, f64)> {
    (0..u.controls)
        .map(|k| {
            let at = |d: f64| {
                let mut v = x.to_vec();
                v[k] += d;
                (u.forward64)(&v)
            };
            let (plus, minus) = (at(C_STEP), at(-C_STEP));
            let size = plus
                .iter()
                .chain(&minus)
                .fold(u.scale, |m, v| m.max(v.abs()));
            let col = plus
                .iter()
                .zip(&minus)
                .map(|(p, m)| (p - m) / (2.0 * C_STEP))
                .collect();
            (col, 16.0 * f64::EPSILON * size / C_STEP)
        })
        .collect()
}

/// The log of the volume factor of the Jacobian whose columns are `cols`: `log |J|` for one column of one row, and
/// `log √det(JᵀJ)` otherwise.
fn log_volume(cols: &[(Vec<f64>, f64)]) -> f64 {
    let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(p, q)| p * q).sum::<f64>();
    match cols {
        [(c, _)] if c.len() == 1 => c[0].abs().ln(),
        [(a, _), (b, _)] => 0.5 * (dot(a, a) * dot(b, b) - dot(a, b) * dot(a, b)).ln(),
        _ => unreachable!("one control onto one value, or two onto the simplex"),
    }
}

/// The allowance on the log-det's gap: [`C_TOL`], and the numeric log volume's round-off, each column's entry bound
/// over its length, twice, `√P` entries to a column.
fn c_allowance(cols: &[(Vec<f64>, f64)]) -> f64 {
    let rounding: f64 = cols
        .iter()
        .map(|(c, noise)| {
            let len = c.iter().map(|v| v * v).sum::<f64>().sqrt();
            2.0 * (c.len() as f64).sqrt() * noise / len
        })
        .sum();
    C_TOL + rounding
}

/// `|analytic − numeric|` of `u`'s log-det at `x`, and its allowance.
fn log_det_gap(u: &Under, x: &[f64]) -> (f64, f64) {
    let cols = jacobian(u, x);
    let gap = ((u.log_det64)(x) - log_volume(&cols)).abs();
    (gap, c_allowance(&cols))
}

/// `u`'s analytic log-det matches the numeric Jacobian's within the allowance at `x`.
fn check_c(u: &Under, x: &[f64]) {
    let (gap, allowance) = log_det_gap(u, x);
    assert!(
        gap <= allowance,
        "{} at {x:?}: log-det {} against the numeric {}: off by {gap} > {allowance} (log-det)",
        u.name,
        (u.log_det64)(x),
        log_volume(&jacobian(u, x))
    );
}

/// The grid of `n + 1` controls per axis across `±C_RANGE`.
fn c_grid(controls: usize, n: usize) -> Vec<Vec<f64>> {
    let xs: Vec<f64> = (0..=n)
        .map(|i| -C_RANGE + 2.0 * C_RANGE * i as f64 / n as f64)
        .collect();
    if controls == 1 {
        xs.iter().map(|&x| vec![x]).collect()
    } else {
        xs.iter()
            .flat_map(|&a| xs.iter().map(move |&b| vec![a, b]))
            .collect()
    }
}

/// (c) over a grid and fuzzed controls across `±C_RANGE`.
fn check_c_over(u: &Under) {
    for x in c_grid(u.controls, 64) {
        check_c(u, &x);
    }
    let draws = proptest::collection::vec(-C_RANGE..=C_RANGE, u.controls);
    prop::run(&draws, |x| {
        check_c(u, &x);
        Ok(())
    });
}

#[test]
fn link_properties_c_log_det() {
    for u in registry() {
        check_c_over(&u);
    }
}

/// σ onto `α` whose log-det leaves out the width `π/2`: the log of `σ'`, not of the volume factor.
#[cfg(feature = "controls")]
struct NoWidth;

#[cfg(feature = "controls")]
impl Link<1, 1> for NoWidth {
    const NAME: &'static str = "no_width";
    type Codomain = Alpha;
    fn forward<R: LinkReal>(v: [R; 1]) -> [R; 1] {
        SigmoidAlpha::forward(v)
    }
    fn inverse<R: LinkReal>(v: [R; 1]) -> [R; 1] {
        SigmoidAlpha::inverse(v)
    }
    fn log_det<R: LinkReal>(v: [R; 1]) -> R {
        SigmoidAlpha::log_det(v) - num::<R>(FRAC_PI_2).ln()
    }
}

/// The simplex link whose log-det is `log |det|` of its first two rows, without the area element's `√3`.
#[cfg(feature = "controls")]
struct NoAreaElement;

#[cfg(feature = "controls")]
impl Link<2, 3> for NoAreaElement {
    const NAME: &'static str = "no_area_element";
    type Codomain = Mass;
    fn forward<R: LinkReal>(v: [R; 2]) -> [R; 3] {
        SoftmaxTanh::forward(v)
    }
    fn inverse<R: LinkReal>(v: [R; 3]) -> [R; 2] {
        SoftmaxTanh::inverse(v)
    }
    fn log_det<R: LinkReal>(v: [R; 2]) -> R {
        SoftmaxTanh::log_det(v) - num::<R>(3.0).sqrt().ln()
    }
}

negative_control!(
    link_properties_c_log_det,
    "a bounded log-det without the width must fail the numeric comparison",
    expected = "(log-det)",
    check_c_over(&under::<1, 1, NoWidth>())
);

#[cfg(feature = "controls")]
mod area_element_control {
    use super::*;

    negative_control!(
        link_properties_c_log_det,
        "a simplex log-det without the area element's √3 must fail the numeric comparison",
        expected = "(log-det)",
        check_c_over(&under::<2, 3, NoAreaElement>())
    );
}

// ── The log-det across the whole domain ─────────────────────────────────────────────────────────────────────────

/// Control magnitudes the log-det is checked at: the centre, the transition, both floats' overflow points of `exp`
/// and `cosh` (`|x| ≈ 44`, 89 at f32; 355, 710 at f64), and far past them.
const LD_MAGNITUDES: [f64; 17] = [
    0.0, 0.5, 1.0, 4.0, 10.0, 20.0, 44.5, 45.0, 88.0, 89.0, 100.0, 355.0, 710.0, 1e3, 1e6, 1e10,
    1e30,
];

/// The round-off allowance between `u`'s f32 and f64 log-dets at the same f32 control: `16·eps₃₂` of the size of the
/// values it sums, `1 + |log-det| + Σ|xₖ|` (each `log sech²` sums terms of size `|x|`).
fn ld_allowance(ld: f64, x: &[f64]) -> f64 {
    16.0 * f32::EPSILON as f64 * (1.0 + ld.abs() + x.iter().map(|v| v.abs()).sum::<f64>())
}

/// `u`'s log-det at `x`, an f32 control, is finite at f32 and at f64, and the two agree within [`ld_allowance`]
/// (walls W7 and W9: every control here is far inside the edge [`check_ld_half_max`] checks, past which a
/// `log sech²` entry's log-det is −∞).
fn check_ld_at(u: &Under, x: &[f64]) {
    let x32: Vec<f32> = x.iter().map(|&v| v as f32).collect();
    let (ld32, ld64) = ((u.log_det32)(&x32) as f64, (u.log_det64)(x));
    assert!(
        ld64.is_finite() && ld32.is_finite(),
        "{} at {x:?}: log-det {ld64} at f64, {ld32} at f32 (not finite)",
        u.name
    );
    let allowance = ld_allowance(ld64, x);
    assert!(
        (ld32 - ld64).abs() <= allowance,
        "{} at {x:?}: log-det {ld32} at f32 against {ld64} at f64: off by {} > {allowance} (precisions disagree)",
        u.name,
        (ld32 - ld64).abs()
    );
}

/// [`check_ld_at`] at every signed magnitude of [`LD_MAGNITUDES`] (each pair, for two controls), and at controls
/// fuzzed log-uniformly in magnitude up to 10³⁰, each control rounded to f32 first.
fn check_ld_over(u: &Under) {
    let xs: Vec<f64> = LD_MAGNITUDES
        .iter()
        .flat_map(|&m| [m, -m])
        .map(|v| v as f32 as f64)
        .collect();
    let points: Vec<Vec<f64>> = if u.controls == 1 {
        xs.iter().map(|&x| vec![x]).collect()
    } else {
        xs.iter()
            .flat_map(|&a| xs.iter().map(move |&b| vec![a, b]))
            .collect()
    };
    for x in points {
        check_ld_at(u, &x);
    }
    let draws = proptest::collection::vec((-3.0f64..=30.0, any::<bool>()), u.controls);
    prop::run(&draws, |d| {
        let x: Vec<f64> = d
            .iter()
            .map(|&(e, neg)| (if neg { -1.0 } else { 1.0 } * 10f64.powf(e)) as f32 as f64)
            .collect();
        check_ld_at(u, &x);
        Ok(())
    });
}

#[test]
fn link_properties_log_det_finite() {
    for u in registry() {
        check_ld_over(&u);
    }
}

/// tanh onto `α` whose log-det is `log(c/cosh² x)`, the overflowing form: `cosh` overflows at f32 past `|x| ≈ 89`.
#[cfg(feature = "controls")]
struct CoshLogDet;

#[cfg(feature = "controls")]
impl Link<1, 1> for CoshLogDet {
    const NAME: &'static str = "cosh_log_det";
    type Codomain = Alpha;
    fn forward<R: LinkReal>(v: [R; 1]) -> [R; 1] {
        TanhAlpha::forward(v)
    }
    fn inverse<R: LinkReal>(v: [R; 1]) -> [R; 1] {
        TanhAlpha::inverse(v)
    }
    fn log_det<R: LinkReal>(v: [R; 1]) -> R {
        let c = v[0].cosh();
        (num::<R>(FRAC_PI_2 / 2.0) / (c * c)).ln()
    }
}

/// tanh onto `α` whose f32 log-det is off by 10⁻³.
#[cfg(feature = "controls")]
struct F32Drift;

#[cfg(feature = "controls")]
impl Link<1, 1> for F32Drift {
    const NAME: &'static str = "f32_drift";
    type Codomain = Alpha;
    fn forward<R: LinkReal>(v: [R; 1]) -> [R; 1] {
        TanhAlpha::forward(v)
    }
    fn inverse<R: LinkReal>(v: [R; 1]) -> [R; 1] {
        TanhAlpha::inverse(v)
    }
    fn log_det<R: LinkReal>(v: [R; 1]) -> R {
        let drift = if R::epsilon() > num::<R>(1e-10) {
            num::<R>(1e-3)
        } else {
            R::zero()
        };
        TanhAlpha::log_det(v) + drift
    }
}

negative_control!(
    link_properties_log_det_finite,
    "a log-det through 1/cosh² is −∞ at f32 past |x| ≈ 89",
    expected = "(not finite)",
    check_ld_over(&under::<1, 1, CoshLogDet>())
);

#[cfg(feature = "controls")]
mod log_det_precision_control {
    use super::*;

    negative_control!(
        link_properties_log_det_finite,
        "an f32 log-det off by 10⁻³ must fail the agreement check",
        expected = "(precisions disagree)",
        check_ld_over(&under::<1, 1, F32Drift>())
    );
}

/// The entries whose log-det has a `log sech²` term, about `log 4 − 2|x|`, so −∞ where `2·Σ|xₖ|` passes `MAX`.
const SECH2: [&str; 4] = ["softmax_tanh", "stick_breaking", "tanh_alpha", "tanh_q"];

/// The controls at the edge of §3.9's finite range, as multiples `(sign, edge)` per control, an edge being `MAX/2`,
/// `MAX/4` or `MAX`, or the next float above one of them (`+`); `0` is the centre. Inside: one control at `±MAX/2`, or
/// both at `±MAX/4` (`2·Σ|xₖ| = MAX`), or one at `±MAX/2` and the other 0. Past: one control the next float above
/// `MAX/2`, or both the next float above `MAX/4` (`2·Σ|xₖ|` one ulp of `MAX` past it), and one control at `±MAX`.
#[derive(Clone, Copy, Debug)]
enum Edge {
    Zero,
    Half,
    Quarter,
    AboveHalf,
    AboveQuarter,
    Max,
}

fn edge64(e: Edge) -> f64 {
    let above = |v: f64| f64::from_bits(v.to_bits() + 1);
    match e {
        Edge::Zero => 0.0,
        Edge::Half => f64::MAX / 2.0,
        Edge::Quarter => f64::MAX / 4.0,
        Edge::AboveHalf => above(f64::MAX / 2.0),
        Edge::AboveQuarter => above(f64::MAX / 4.0),
        Edge::Max => f64::MAX,
    }
}

fn edge32(e: Edge) -> f32 {
    let above = |v: f32| f32::from_bits(v.to_bits() + 1);
    match e {
        Edge::Zero => 0.0,
        Edge::Half => f32::MAX / 2.0,
        Edge::Quarter => f32::MAX / 4.0,
        Edge::AboveHalf => above(f32::MAX / 2.0),
        Edge::AboveQuarter => above(f32::MAX / 4.0),
        Edge::Max => f32::MAX,
    }
}

/// Every signing of `edges`, one edge per control.
fn signed(edges: &[Edge]) -> Vec<Vec<(f64, Edge)>> {
    edges.iter().fold(vec![vec![]], |acc, &e| {
        acc.into_iter()
            .flat_map(|p| {
                [1.0, -1.0].map(|s| {
                    let mut q = p.clone();
                    q.push((s, e));
                    q
                })
            })
            .collect()
    })
}

/// `u`'s log-det at `x` at f64 and at f32.
fn ld_at_edge(u: &Under, x: &[(f64, Edge)]) -> (f64, f64) {
    let x64: Vec<f64> = x.iter().map(|&(s, e)| s * edge64(e)).collect();
    let x32: Vec<f32> = x.iter().map(|&(s, e)| s as f32 * edge32(e)).collect();
    ((u.log_det64)(&x64), f64::from((u.log_det32)(&x32)))
}

/// `u`'s log-det at the edge of §3.9's finite range ([`Edge`]), at each float: finite inside; past it, −∞ when
/// `sech2` (the computed `2|x|` or `2|z₁| + 2|z₂|` overflows there), else finite, as it is with one control at `±MAX`.
fn check_ld_half_max(u: &Under, sech2: bool) {
    use Edge::*;
    let (inside, past): (Vec<Vec<Edge>>, Vec<Vec<Edge>>) = if u.controls == 1 {
        (vec![vec![Half]], vec![vec![AboveHalf], vec![Max]])
    } else {
        (
            vec![vec![Quarter, Quarter], vec![Half, Zero], vec![Zero, Half]],
            vec![
                vec![AboveQuarter, AboveQuarter],
                vec![AboveHalf, Zero],
                vec![Zero, AboveHalf],
                vec![Max, Zero],
            ],
        )
    };
    for x in inside.iter().flat_map(|e| signed(e)) {
        let (l64, l32) = ld_at_edge(u, &x);
        assert!(
            l64.is_finite() && l32.is_finite(),
            "{} at {x:?}: log-det {l64} at f64, {l32} at f32 (not finite inside the edge)",
            u.name
        );
    }
    for x in past.iter().flat_map(|e| signed(e)) {
        let (l64, l32) = ld_at_edge(u, &x);
        if sech2 {
            assert!(
                l64 == f64::NEG_INFINITY && l32 == f64::NEG_INFINITY,
                "{} at {x:?}: log-det {l64} at f64, {l32} at f32 (not −∞ past the edge)",
                u.name
            );
        } else {
            assert!(
                l64.is_finite() && l32.is_finite(),
                "{} at {x:?}: log-det {l64} at f64, {l32} at f32 (not finite up to MAX)",
                u.name
            );
        }
    }
}

#[test]
fn link_properties_log_det_half_max() {
    for u in registry() {
        check_ld_half_max(&u, SECH2.contains(&u.name));
    }
}

negative_control!(
    link_properties_log_det_half_max,
    "a log-det through 1/cosh² is −∞ well inside the edge",
    expected = "(not finite inside the edge)",
    check_ld_half_max(&under::<1, 1, CoshLogDet>(), true)
);

#[cfg(feature = "controls")]
mod half_max_sech2_control {
    use super::*;

    negative_control!(
        link_properties_log_det_half_max,
        "a log sech² entry checked as finite up to MAX must fail past the edge",
        expected = "(not finite up to MAX)",
        check_ld_half_max(&under::<1, 1, TanhAlpha>(), false)
    );
}

#[cfg(feature = "controls")]
mod half_max_finite_control {
    use super::*;

    negative_control!(
        link_properties_log_det_half_max,
        "an entry finite up to MAX checked as −∞ past the edge must fail",
        expected = "(not −∞ past the edge)",
        check_ld_half_max(&under::<1, 1, SigmoidAlpha>(), true)
    );
}

// ── (d) C¹ ──────────────────────────────────────────────────────────────────────────────────────────────────────

/// The proposed (d) (unconfirmed until the M2 gate): the central-difference step, the grid's spacing
/// and range, and the tolerance `τ` on the change of the derivative between neighbouring grid points, relative to
/// its size: `|D(x + δ) − D(x)| ≤ τ·max(|D(x)|, |D(x + δ)|)`, beside each difference's own round-off,
/// `16·eps·max(|f|, scale)/h`, as in (c).
const D_STEP: f64 = 1e-5;
const D_SPACING: f64 = 1e-3;
const D_RANGE: f64 = 40.0;
const D_TOL: f64 = 1e-2;

/// The second controls a simplex link's other control is swept at.
const D_ACROSS: [f64; 7] = [-30.0, -3.0, -0.5, 0.0, 0.7, 3.0, 30.0];

/// The derivative of `u`'s forward along control `k` at `x`, by central differences, and the round-off bound of
/// each component.
fn derivative(u: &Under, x: &[f64], k: usize) -> (Vec<f64>, Vec<f64>) {
    let at = |d: f64| {
        let mut v = x.to_vec();
        v[k] += d;
        (u.forward64)(&v)
    };
    let (plus, minus) = (at(D_STEP), at(-D_STEP));
    let d = plus
        .iter()
        .zip(&minus)
        .map(|(p, m)| (p - m) / (2.0 * D_STEP))
        .collect();
    let noise = plus
        .iter()
        .zip(&minus)
        .map(|(p, m)| 16.0 * f64::EPSILON * p.abs().max(m.abs()).max(u.scale) / D_STEP)
        .collect();
    (d, noise)
}

/// The largest change of `u`'s derivative along control `k` between neighbouring points of the line through `base`,
/// as a share of `τ`'s allowance: above 1 is a kink. The line is swept across `±D_RANGE` at spacing `D_SPACING`.
fn worst_kink(u: &Under, base: &[f64], k: usize) -> (f64, f64) {
    let n = (2.0 * D_RANGE / D_SPACING).round() as usize;
    let point = |i: usize| {
        let mut v = base.to_vec();
        v[k] = -D_RANGE + D_SPACING * i as f64;
        v
    };
    let mut worst = (0.0, 0.0);
    let mut prev = derivative(u, &point(0), k);
    for i in 1..=n {
        let next = derivative(u, &point(i), k);
        for c in 0..prev.0.len() {
            let (a, b) = (prev.0[c], next.0[c]);
            let allowance = D_TOL * a.abs().max(b.abs()) + prev.1[c] + next.1[c];
            let share = if allowance > 0.0 {
                (a - b).abs() / allowance
            } else {
                0.0
            };
            if share > worst.0 {
                worst = (share, point(i)[k]);
            }
        }
        prev = next;
    }
    worst
}

/// Each line `(base, k)` (d) sweeps for `u`.
fn d_lines(u: &Under) -> Vec<(Vec<f64>, usize)> {
    if u.controls == 1 {
        return vec![(vec![0.0], 0)];
    }
    D_ACROSS
        .iter()
        .flat_map(|&other| [(vec![0.0, other], 0), (vec![other, 0.0], 1)])
        .collect()
}

/// `u`'s derivative changes by no more than `τ`'s allowance between neighbouring grid points of every line.
fn check_d(u: &Under) {
    for (base, k) in d_lines(u) {
        let (share, at) = worst_kink(u, &base, k);
        assert!(
            share <= 1.0,
            "{}: along control {k} through {base:?} the derivative jumps at {at} by {share} × the allowance (C¹)",
            u.name
        );
    }
}

#[test]
fn link_properties_d_c1() {
    for u in registry() {
        check_d(&u);
    }
}

/// The hard sigmoid onto `α`, `(π/2)·clamp(½ + x/4, 0, 1)`: continuous, with σ's centre slope, but kinked at ±2.
#[cfg(feature = "controls")]
struct HardSigmoid;

#[cfg(feature = "controls")]
impl Link<1, 1> for HardSigmoid {
    const NAME: &'static str = "hard_sigmoid";
    type Codomain = Alpha;
    fn forward<R: LinkReal>(v: [R; 1]) -> [R; 1] {
        let s = (num::<R>(0.5) + v[0] / num::<R>(4.0))
            .max(R::zero())
            .min(R::one());
        [num::<R>(FRAC_PI_2) * s]
    }
    fn inverse<R: LinkReal>(v: [R; 1]) -> [R; 1] {
        SigmoidAlpha::inverse(v)
    }
    fn log_det<R: LinkReal>(v: [R; 1]) -> R {
        SigmoidAlpha::log_det(v)
    }
}

negative_control!(
    link_properties_d_c1,
    "a link kinked at ±2 must fail the C¹ check",
    expected = "(C¹)",
    check_d(&under::<1, 1, HardSigmoid>())
);

// ── The evidence for the (c) and (d) calibration ────────────────────────────────────────────────────────────────

/// The largest (c) gap and (d) share of each of `links`, printed for the calibration's evidence (run with
/// `--nocapture`), each within its proposed tolerance.
fn check_evidence(links: &[Under]) {
    println!(
        "REQ-GEN-025 evidence (proposed, R-71): (c) h = {C_STEP}, |z| <= {C_RANGE}, tol {C_TOL}; \
         (d) h = {D_STEP}, spacing {D_SPACING}, |z| <= {D_RANGE}, tau = {D_TOL}"
    );
    for u in links {
        let gaps: Vec<(f64, f64)> = c_grid(u.controls, 64)
            .iter()
            .map(|x| log_det_gap(u, x))
            .collect();
        // The gap where the numeric Jacobian resolves it: its round-off under a tenth of the tolerance.
        let gap = gaps
            .iter()
            .filter(|g| g.1 - C_TOL <= 0.1 * C_TOL)
            .map(|g| g.0)
            .fold(0.0f64, f64::max);
        let c_share = gaps.iter().map(|g| g.0 / g.1).fold(0.0f64, f64::max);
        let tight = resolved_radius(u, 2.0 * C_TOL);
        let loose = resolved_radius(u, 1e-2);
        let share = d_lines(u)
            .iter()
            .map(|(b, k)| worst_kink(u, b, *k).0)
            .fold(0.0f64, f64::max);
        println!(
            "  {:<16} (c) max resolved gap = {gap:.3e}, max gap/allowance = {c_share:.3}, \
             resolves 2·tol within |z| <= {tight:.3}, 1e-2 within |z| <= {loose:.3}   \
             (d) max change/allowance = {share:.3}",
            u.name
        );
        assert!(
            c_share <= 1.0 && share <= 1.0,
            "{} exceeds a proposed tolerance (evidence)",
            u.name
        );
    }
}

/// The radius within which (c) resolves a log-det error of `size`: the largest `r` of the (c) grid such that every
/// grid point with `max |zₖ| ≤ r` has an allowance of at most `size`. Past it the numeric Jacobian's round-off,
/// which grows as the forward saturates and its columns shrink, swamps an error of that size (PIT-3).
fn resolved_radius(u: &Under, size: f64) -> f64 {
    let radius = |x: &[f64]| x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let grid = c_grid(u.controls, 64);
    let first_unresolved = grid
        .iter()
        .filter(|x| log_det_gap(u, x).1 > size)
        .map(|x| radius(x))
        .fold(f64::INFINITY, f64::min);
    grid.iter()
        .map(|x| radius(x))
        .filter(|&r| r < first_unresolved)
        .fold(0.0f64, f64::max)
}

#[test]
fn link_properties_evidence() {
    check_evidence(&registry());
}

negative_control!(
    link_properties_evidence,
    "a link breaking (c) exceeds the proposed tolerance in the evidence",
    expected = "exceeds a proposed tolerance (evidence)",
    check_evidence(&[under::<1, 1, NoWidth>()])
);

// ── Selection ───────────────────────────────────────────────────────────────────────────────────────────────────

/// `ids` are dd_decoder §3's defaults, in `Selection`'s order: mass = softmax ∘ `μ_max·tanh`, `α` = sigmoid, `β` =
/// `periodic_beta` (not `sigmoid_beta`), free momentum = sigmoid.
fn check_defaults(ids: [&str; 7]) {
    assert_eq!(
        ids,
        [
            "softmax_tanh",
            "sigmoid_alpha",
            "periodic_beta",
            "sigmoid_q",
            "sigmoid_q",
            "sigmoid_q",
            "sigmoid_q"
        ],
        "the baked defaults are not dd_decoder §3's"
    );
}

#[test]
fn link_selection_defaults_resolve_by_name() {
    check_defaults(<Defaults as Selection>::LINK_IDS);
}

negative_control!(
    link_selection_defaults_resolve_by_name,
    "a selection with tanh for α is not the defaults",
    expected = "the baked defaults are not dd_decoder §3's",
    check_defaults(
        <Select<SoftmaxTanh, TanhAlpha, PeriodicBeta, SigmoidQ, SigmoidQ, SigmoidQ, SigmoidQ> as Selection>::LINK_IDS
    )
);

// ── The chart constants ─────────────────────────────────────────────────────────────────────────────────────────

/// `got`, the chart constants in `ChartConstants`' order at some float, read as f64, are their specified values at
/// that float: `μ_max = 5`, `q_max = 2`, `α_min = 0`, `ε_μ = ε_z = ε_q = 10⁻⁶`, `δ_λ = 10⁻¹²`, `ε_w = 10⁻¹⁰` and
/// `ε_M01 = 10⁻⁵` (provisional), each rounded once to the float by `round`.
fn check_chart_constants(got: [f64; 9], round: fn(f64) -> f64) {
    let want = [5.0, 2.0, 0.0, 1e-6, 1e-6, 1e-6, 1e-12, 1e-10, 1e-5].map(round);
    assert_eq!(got, want, "the chart constants are not REQ-DEC-009's");
}

/// The chart constants at `R`, as f64.
fn chart_constants<R: ChartConstants + Into<f64>>() -> [f64; 9] {
    [
        R::MU_MAX,
        R::Q_MAX,
        R::ALPHA_MIN,
        R::EPS_MU,
        R::EPS_Z,
        R::EPS_Q,
        R::DELTA_LAMBDA,
        R::EPS_W,
        R::EPS_M01,
    ]
    .map(Into::into)
}

#[test]
fn chart_constants_values() {
    check_chart_constants(chart_constants::<f64>(), |v| v);
    check_chart_constants(chart_constants::<f32>(), |v| v as f32 as f64);
}

negative_control!(
    chart_constants_values,
    "μ_max = 4, the IC Inspector's value before R-10, must fail the check",
    expected = "the chart constants are not REQ-DEC-009's",
    {
        let mut got = chart_constants::<f64>();
        got[0] = 4.0;
        check_chart_constants(got, |v| v)
    }
);

/// The float literals of `source`, by line: tokens with a decimal point, an exponent or a float suffix, after its
/// comments and strings are blanked; an integer, such as an array length or index, is not one.
fn float_literals(source: &str) -> Vec<(usize, String)> {
    let mut code = String::new();
    let mut chars = source.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '/' if chars.peek() == Some(&'/') => {
                for d in chars.by_ref() {
                    if d == '\n' {
                        code.push('\n');
                        break;
                    }
                }
            }
            '"' => {
                while let Some(d) = chars.next() {
                    match d {
                        '\\' => {
                            chars.next();
                        }
                        '"' => break,
                        '\n' => code.push('\n'),
                        _ => {}
                    }
                }
            }
            _ => code.push(c),
        }
    }
    let mut found = Vec::new();
    for (n, line) in code.lines().enumerate() {
        let b = line.as_bytes();
        let mut i = 0;
        while i < b.len() {
            let starts = b[i].is_ascii_digit()
                && (i == 0
                    || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_' || b[i - 1] == b'.'));
            if !starts {
                i += 1;
                continue;
            }
            let mut j = i;
            while j < b.len()
                && (b[j].is_ascii_alphanumeric()
                    || b[j] == b'_'
                    || (b[j] == b'.' && b.get(j + 1).is_some_and(u8::is_ascii_digit))
                    || ((b[j] == b'-' || b[j] == b'+') && matches!(b[j - 1], b'e' | b'E')))
            {
                j += 1;
            }
            let token = &line[i..j];
            if token.contains('.')
                || token.contains(['e', 'E'])
                || token.ends_with("f32")
                || token.ends_with("f64")
            {
                found.push((n + 1, token.to_owned()));
            }
            i = j;
        }
    }
    found
}

/// The chart constants' values.
const CHART_VALUES: [f64; 9] = [5.0, 2.0, 0.0, 1e-6, 1e-6, 1e-6, 1e-12, 1e-10, 1e-5];

/// No float literal in `files` (path and source) equals a chart constant's value: the formulae name the constants.
fn check_no_constant_literals(files: &[(String, String)]) {
    for (path, source) in files {
        for (line, token) in float_literals(source) {
            let digits = token
                .trim_end_matches("f32")
                .trim_end_matches("f64")
                .replace('_', "");
            if let Ok(v) = digits.parse::<f64>() {
                assert!(
                    !CHART_VALUES.contains(&v),
                    "{path}:{line}: the literal `{token}` is a chart constant's value; name the constant (REQ-DEC-009)"
                );
            }
        }
    }
}

/// Every `.rs` file under `dir`, recursively, with its path; none if `dir` does not exist.
fn sources(dir: &Path) -> Vec<(String, String)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            files.extend(sources(&path));
        } else if path.extension().is_some_and(|x| x == "rs") {
            let source = std::fs::read_to_string(&path).expect("a source reads");
            files.push((path.display().to_string(), source));
        }
    }
    files
}

/// The decode and encode sources under `src`, in either module form: `decode.rs` and every `.rs` file under `decode/`,
/// and the same for `encode`.
fn scanned(src: &Path) -> Vec<(String, String)> {
    let mut files = Vec::new();
    for module in ["decode", "encode"] {
        let file = src.join(format!("{module}.rs"));
        if let Ok(source) = std::fs::read_to_string(&file) {
            files.push((file.display().to_string(), source));
        }
        files.extend(sources(&src.join(module)));
    }
    files
}

#[test]
fn chart_constants_source_scan() {
    check_no_constant_literals(&scanned(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src")));
}

negative_control!(
    chart_constants_source_scan,
    "a decode.rs file writing μ_max as 5.0 must fail the scan",
    expected = "is a chart constant's value",
    check_no_constant_literals(&scan_fixture("mu_file", "decode.rs"))
);

/// A source tree with one file at `path` (relative to its `src`) writing μ_max as `5.0`, scanned.
fn scan_fixture(name: &str, path: &str) -> Vec<(String, String)> {
    let src = validation::scratch_path!("chart_constants_scan")
        .join(name)
        .join("src");
    let _ = std::fs::remove_dir_all(&src);
    let file = src.join(path);
    std::fs::create_dir_all(file.parent().expect("a parent")).expect("the fixture's directory");
    std::fs::write(&file, "let mu = R::from(5.0).unwrap() * z.tanh();\n")
        .expect("the fixture writes");
    scanned(&src)
}

/// The scan reads each module form: `decode.rs`, `decode/…`, `encode.rs` and `encode/…`. Each fixture is a tree of
/// its own, named by `tag` and its index, so tests running side by side don't share one.
fn check_scans_both_forms(tag: &str, paths: &[&str]) {
    for (i, path) in paths.iter().enumerate() {
        let files = scan_fixture(&format!("{tag}_{i}"), path);
        assert!(
            files.iter().any(|(p, _)| Path::new(p).ends_with(path)),
            "the scan does not read `{path}`"
        );
    }
}

#[test]
fn chart_constants_source_scan_reads_both_module_forms() {
    check_scans_both_forms(
        "forms",
        &[
            "decode.rs",
            "decode/mass.rs",
            "encode.rs",
            "encode/inverse/q.rs",
        ],
    );
}

negative_control!(
    chart_constants_source_scan_reads_both_module_forms,
    "a file outside decode and encode is not scanned",
    expected = "the scan does not read",
    check_scans_both_forms("outside", &["render.rs"])
);

/// On the kernel side (`kernel::generated::links`, `kernel::generated::constants`), written from the requirements,
/// not from the implementation: - The link requirements (dd_generation_root §5 test 8; chart_decoder_contract §
/// "Three hard requirements on any registered link"): per link, (a) constraint preservation for all inputs including
/// saturation, (b) the inverse round trip within the ε clamp's tolerance in physical units, (c) the analytic log-det
/// against an independent Jacobian, the log of the volume factor (`log |f'|`, or `log √det(JᵀJ)` for the 3×2 simplex
/// Jacobian), and (d) C¹. - Each generated link's forward is the formula §3.9 and dd_decoder §3 give for it,
/// evaluated here from the docs. - Selection: the baked defaults are mass = softmax ∘ μ_max·tanh, α = sigmoid, β =
/// the periodic link (`β = z_β + π/2`, an angle over the full circle; *was:* "config = sigmoid"), free momentum =
/// sigmoid, and the selection is a type, so another selection is another variant. - The chart constants: the
/// generated chart constants are μ_max = 5, q_max = 2, α_min = 0, ε_μ = ε_z = ε_q = 10⁻⁶, δ_λ = 10⁻¹², ε_w = 10⁻¹⁰ at
/// f32 and f64, and no decode/encode source, nor the generated link bodies, writes one as a literal.
mod generated_links {
    use std::cmp::Ordering;
    use std::collections::BTreeSet;
    use std::num::FpCategory;
    use std::ops::{Add, Div, Mul, Neg, Rem, Sub};
    use std::path::Path;

    use kernel::generated::constants::ChartConstants;
    #[cfg(feature = "controls")]
    use kernel::generated::links::LinkReal;
    use kernel::generated::links::{
        Codomain, Defaults, Exp, Identity, Link, Literals, PeriodicBeta, Select, Selection,
        SigmoidAlpha, SigmoidQ, SoftmaxTanh, Softplus, SoftsignAlpha, SoftsignQ, StickBreaking,
        TanhAlpha, TanhQ, NAMES,
    };
    use kernel::Real;
    use proptest::prelude::*;
    use spirv_std::num_traits::{Float, Num, One, ToPrimitive, Zero};
    use validation::{negative_control, prop};

    // ── The chart constants, from the requirement ───────────────────────────────────────────────────────────────────

    const MU_MAX: f64 = 5.0;
    const Q_MAX: f64 = 2.0;
    const ALPHA_MIN: f64 = 0.0;
    const EPS: f64 = 1e-6;
    const DELTA_LAMBDA: f64 = 1e-12;
    const EPS_W: f64 = 1e-10;

    // ── A dual number: the value and its two partial derivatives ────────────────────────────────────────────────────

    /// `v + d₀·ε₀ + d₁·ε₁`, the value of a function and its partials with respect to the (at most two) controls.
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    struct D {
        v: f64,
        d: [f64; 2],
    }

    const fn k(v: f64) -> D {
        D { v, d: [0.0, 0.0] }
    }

    impl D {
        /// `self` as the outer function `g` applied: value `g(v)`, derivative `g'(v)·d`.
        fn chain(self, value: f64, slope: f64) -> D {
            D {
                v: value,
                d: [slope * self.d[0], slope * self.d[1]],
            }
        }
    }

    impl PartialOrd for D {
        fn partial_cmp(&self, other: &D) -> Option<Ordering> {
            self.v.partial_cmp(&other.v)
        }
    }

    impl Add for D {
        type Output = D;
        fn add(self, o: D) -> D {
            D {
                v: self.v + o.v,
                d: [self.d[0] + o.d[0], self.d[1] + o.d[1]],
            }
        }
    }

    impl Sub for D {
        type Output = D;
        fn sub(self, o: D) -> D {
            D {
                v: self.v - o.v,
                d: [self.d[0] - o.d[0], self.d[1] - o.d[1]],
            }
        }
    }

    impl Mul for D {
        type Output = D;
        fn mul(self, o: D) -> D {
            D {
                v: self.v * o.v,
                d: [
                    self.d[0] * o.v + self.v * o.d[0],
                    self.d[1] * o.v + self.v * o.d[1],
                ],
            }
        }
    }

    impl Div for D {
        type Output = D;
        fn div(self, o: D) -> D {
            let q = self.v / o.v;
            D {
                v: q,
                d: [
                    (self.d[0] - q * o.d[0]) / o.v,
                    (self.d[1] - q * o.d[1]) / o.v,
                ],
            }
        }
    }

    impl Rem for D {
        type Output = D;
        fn rem(self, _: D) -> D {
            unused("rem")
        }
    }

    impl Neg for D {
        type Output = D;
        fn neg(self) -> D {
            D {
                v: -self.v,
                d: [-self.d[0], -self.d[1]],
            }
        }
    }

    /// An operation the links are not expected to use: reaching one fails loudly rather than differentiating wrongly.
    fn unused(what: &str) -> ! {
        panic!("the dual number does not implement `{what}`; a generated link now uses it")
    }

    impl Zero for D {
        fn zero() -> D {
            k(0.0)
        }
        fn is_zero(&self) -> bool {
            self.v == 0.0
        }
    }

    impl One for D {
        fn one() -> D {
            k(1.0)
        }
    }

    impl Num for D {
        type FromStrRadixErr = ();
        fn from_str_radix(_: &str, _: u32) -> Result<D, ()> {
            Err(())
        }
    }

    impl ToPrimitive for D {
        fn to_i64(&self) -> Option<i64> {
            self.v.to_i64()
        }
        fn to_u64(&self) -> Option<u64> {
            self.v.to_u64()
        }
        fn to_f64(&self) -> Option<f64> {
            Some(self.v)
        }
    }

    impl spirv_std::num_traits::NumCast for D {
        fn from<T: ToPrimitive>(n: T) -> Option<D> {
            n.to_f64().map(k)
        }
    }

    impl Float for D {
        fn nan() -> D {
            k(f64::NAN)
        }
        fn infinity() -> D {
            k(f64::INFINITY)
        }
        fn neg_infinity() -> D {
            k(f64::NEG_INFINITY)
        }
        fn neg_zero() -> D {
            k(-0.0)
        }
        fn min_value() -> D {
            k(f64::MIN)
        }
        fn min_positive_value() -> D {
            k(f64::MIN_POSITIVE)
        }
        fn max_value() -> D {
            k(f64::MAX)
        }
        fn is_nan(self) -> bool {
            self.v.is_nan()
        }
        fn is_infinite(self) -> bool {
            self.v.is_infinite()
        }
        fn is_finite(self) -> bool {
            self.v.is_finite()
        }
        fn is_normal(self) -> bool {
            self.v.is_normal()
        }
        fn classify(self) -> FpCategory {
            self.v.classify()
        }
        fn floor(self) -> D {
            unused("floor")
        }
        fn ceil(self) -> D {
            unused("ceil")
        }
        fn round(self) -> D {
            unused("round")
        }
        fn trunc(self) -> D {
            unused("trunc")
        }
        fn fract(self) -> D {
            unused("fract")
        }
        fn abs(self) -> D {
            if self.v < 0.0 {
                -self
            } else {
                self
            }
        }
        fn signum(self) -> D {
            k(self.v.signum())
        }
        fn is_sign_positive(self) -> bool {
            self.v.is_sign_positive()
        }
        fn is_sign_negative(self) -> bool {
            self.v.is_sign_negative()
        }
        fn mul_add(self, a: D, b: D) -> D {
            self * a + b
        }
        fn recip(self) -> D {
            k(1.0) / self
        }
        fn powi(self, n: i32) -> D {
            let v = self.v.powi(n);
            self.chain(v, f64::from(n) * self.v.powi(n - 1))
        }
        fn powf(self, _: D) -> D {
            unused("powf")
        }
        fn sqrt(self) -> D {
            let v = self.v.sqrt();
            self.chain(v, 0.5 / v)
        }
        fn exp(self) -> D {
            let v = self.v.exp();
            self.chain(v, v)
        }
        fn exp2(self) -> D {
            unused("exp2")
        }
        fn ln(self) -> D {
            self.chain(self.v.ln(), 1.0 / self.v)
        }
        fn log(self, _: D) -> D {
            unused("log")
        }
        fn log2(self) -> D {
            unused("log2")
        }
        fn log10(self) -> D {
            unused("log10")
        }
        /// f64's `max`: the other operand when one is NaN.
        fn max(self, o: D) -> D {
            if self.v.is_nan() || o.v > self.v {
                o
            } else {
                self
            }
        }
        /// f64's `min`: the other operand when one is NaN.
        fn min(self, o: D) -> D {
            if self.v.is_nan() || o.v < self.v {
                o
            } else {
                self
            }
        }
        fn abs_sub(self, _: D) -> D {
            unused("abs_sub")
        }
        fn cbrt(self) -> D {
            unused("cbrt")
        }
        fn hypot(self, _: D) -> D {
            unused("hypot")
        }
        fn sin(self) -> D {
            unused("sin")
        }
        fn cos(self) -> D {
            unused("cos")
        }
        fn tan(self) -> D {
            unused("tan")
        }
        fn asin(self) -> D {
            unused("asin")
        }
        fn acos(self) -> D {
            unused("acos")
        }
        fn atan(self) -> D {
            unused("atan")
        }
        fn atan2(self, _: D) -> D {
            unused("atan2")
        }
        fn sin_cos(self) -> (D, D) {
            unused("sin_cos")
        }
        fn exp_m1(self) -> D {
            self.chain(self.v.exp_m1(), self.v.exp())
        }
        fn ln_1p(self) -> D {
            self.chain(self.v.ln_1p(), 1.0 / (1.0 + self.v))
        }
        fn sinh(self) -> D {
            self.chain(self.v.sinh(), self.v.cosh())
        }
        fn cosh(self) -> D {
            self.chain(self.v.cosh(), self.v.sinh())
        }
        fn tanh(self) -> D {
            // sech² x, not 1 − tanh² x, which cancels where tanh saturates.
            let c = self.v.cosh();
            self.chain(self.v.tanh(), 1.0 / (c * c))
        }
        fn asinh(self) -> D {
            unused("asinh")
        }
        fn acosh(self) -> D {
            unused("acosh")
        }
        fn atanh(self) -> D {
            self.chain(self.v.atanh(), 1.0 / (1.0 - self.v * self.v))
        }
        fn integer_decode(self) -> (u64, i16, i8) {
            unused("integer_decode")
        }
    }

    impl Real for D {
        const NAME: &'static str = "dual";
    }

    /// The chart constants at the dual number: f64's, with zero derivative.
    impl ChartConstants for D {
        const MU_MAX: D = k(<f64 as ChartConstants>::MU_MAX);
        const Q_MAX: D = k(<f64 as ChartConstants>::Q_MAX);
        const ALPHA_MIN: D = k(<f64 as ChartConstants>::ALPHA_MIN);
        const EPS_MU: D = k(<f64 as ChartConstants>::EPS_MU);
        const EPS_Z: D = k(<f64 as ChartConstants>::EPS_Z);
        const EPS_Q: D = k(<f64 as ChartConstants>::EPS_Q);
        const DELTA_LAMBDA: D = k(<f64 as ChartConstants>::DELTA_LAMBDA);
        const EPS_W: D = k(<f64 as ChartConstants>::EPS_W);
        const EPS_M01: D = k(<f64 as ChartConstants>::EPS_M01);
    }

    /// The registry's literals at the dual number: f64's, with zero derivative.
    impl Literals for D {
        const LIT_0: D = k(<f64 as Literals>::LIT_0);
        const LIT_1: D = k(<f64 as Literals>::LIT_1);
        const LIT_2: D = k(<f64 as Literals>::LIT_2);
        const LIT_3: D = k(<f64 as Literals>::LIT_3);
        const LIT_4: D = k(<f64 as Literals>::LIT_4);
        const LIT_5: D = k(<f64 as Literals>::LIT_5);
        const LIT_6: D = k(<f64 as Literals>::LIT_6);
        const LIT_7: D = k(<f64 as Literals>::LIT_7);
        const PI_IMAGE: D = k(<f64 as Literals>::PI_IMAGE);
    }

    // ── The links under test, behind function pointers ──────────────────────────────────────────────────────────────

    /// A link at f64, f32 and the dual number.
    #[derive(Clone, Copy)]
    struct Under {
        name: &'static str,
        codomain: &'static str,
        controls: usize,
        f64_forward: fn(&[f64]) -> Vec<f64>,
        f64_inverse: fn(&[f64]) -> Vec<f64>,
        f64_log_det: fn(&[f64]) -> f64,
        f32_forward: fn(&[f32]) -> Vec<f32>,
        f32_inverse: fn(&[f32]) -> Vec<f32>,
        f32_log_det: fn(&[f32]) -> f32,
        dual_forward: fn(&[D]) -> Vec<D>,
    }

    fn one<L: Link<1, 1>>() -> Under {
        Under {
            name: L::NAME,
            codomain: <L::Codomain as Codomain>::NAME,
            controls: 1,
            f64_forward: |x| L::forward([x[0]]).to_vec(),
            f64_inverse: |y| L::inverse([y[0]]).to_vec(),
            f64_log_det: |x| L::log_det([x[0]]),
            f32_forward: |x| L::forward([x[0]]).to_vec(),
            f32_inverse: |y| L::inverse([y[0]]).to_vec(),
            f32_log_det: |x| L::log_det([x[0]]),
            dual_forward: |x| L::forward([x[0]]).to_vec(),
        }
    }

    fn two<L: Link<2, 3>>() -> Under {
        Under {
            name: L::NAME,
            codomain: <L::Codomain as Codomain>::NAME,
            controls: 2,
            f64_forward: |x| L::forward([x[0], x[1]]).to_vec(),
            f64_inverse: |y| L::inverse([y[0], y[1], y[2]]).to_vec(),
            f64_log_det: |x| L::log_det([x[0], x[1]]),
            f32_forward: |x| L::forward([x[0], x[1]]).to_vec(),
            f32_inverse: |y| L::inverse([y[0], y[1], y[2]]).to_vec(),
            f32_log_det: |x| L::log_det([x[0], x[1]]),
            dual_forward: |x| L::forward([x[0], x[1]]).to_vec(),
        }
    }

    /// Every generated link type.
    fn generated() -> Vec<Under> {
        vec![
            two::<SoftmaxTanh>(),
            two::<StickBreaking>(),
            one::<SigmoidAlpha>(),
            one::<TanhAlpha>(),
            one::<SoftsignAlpha>(),
            one::<SigmoidQ>(),
            one::<TanhQ>(),
            one::<SoftsignQ>(),
            one::<Softplus>(),
            one::<Exp>(),
            one::<Identity>(),
            one::<PeriodicBeta>(),
        ]
    }

    // ── The specification, from the docs ────────────────────────────────────────────────────────────────────────────

    /// A codomain: the simplex, a closed interval `[lo, hi]` (open in exact arithmetic, reached at float saturation),
    /// the half-line or the line.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Kind {
        Simplex,
        Interval(f64, f64),
        Half,
        Line,
    }

    /// What the docs say of one link.
    #[derive(Clone, Copy)]
    struct Spec {
        name: &'static str,
        codomain: &'static str,
        kind: Kind,
        /// How far, in physical units, the inverse's ε clamp can move a value it clamps (inverse_encode Part 3; §3.9).
        clamp: f64,
        /// The control range the inverse reaches from the closed codomain through its ε clamp: (c) and (d) run over it.
        reach: f64,
        /// The forward, as the docs write it.
        forward: fn(&[f64]) -> Vec<f64>,
    }

    fn sigma(x: f64) -> f64 {
        1.0 / (1.0 + (-x).exp())
    }

    /// softmax(0, μ₁, μ₂), μₖ = μ_max·tanh zₖ (dd_decoder §3.1; §3.9's simplex row).
    fn softmax_tanh_doc(z: &[f64]) -> Vec<f64> {
        let (e1, e2) = ((MU_MAX * z[0].tanh()).exp(), (MU_MAX * z[1].tanh()).exp());
        let t = 1.0 + e1 + e2;
        vec![1.0 / t, e1 / t, e2 / t]
    }

    /// Stick-breaking (§3.9's definition): s, u = ½(1 + (1 − ε_μ) tanh zₖ), m = (1 − s, s(1 − u), su).
    fn stick_doc(z: &[f64]) -> Vec<f64> {
        let s = 0.5 * (1.0 + (1.0 - EPS) * z[0].tanh());
        let u = 0.5 * (1.0 + (1.0 - EPS) * z[1].tanh());
        vec![1.0 - s, s * (1.0 - u), s * u]
    }

    /// The softsign `u = x/(2 + |x|)` of §3.9's heavier-tailed bounded link.
    fn softsign(x: f64) -> f64 {
        x / (2.0 + x.abs())
    }

    const HALF_PI: f64 = std::f64::consts::FRAC_PI_2;

    /// artanh(1 − ε): the control the tanh-type inverses reach at their clamp.
    fn reach_tanh() -> f64 {
        (1.0 - EPS).atanh()
    }

    /// logit(1 − ε): the control σ's inverse reaches at its clamp.
    fn reach_sigmoid() -> f64 {
        ((1.0 - EPS) / EPS).ln()
    }

    /// 2u/(1 − |u|) at u = 1 − ε: the control softsign's inverse reaches at its clamp.
    fn reach_softsign() -> f64 {
        2.0 * (1.0 - EPS) / EPS
    }

    /// The f64 control range over which `exp` and σ stay normal, `|x| ≤ 700`: the inverse `log` of every normal positive
    /// value lies in it, to within the normal range's ends.
    const REACH_LINE: f64 = 700.0;

    /// The docs' fifteen entries: §3.9's six rows, registered once per block codomain, the two mass-link definitions
    /// (softmax_tanh and stick-breaking), and the periodic `β` link. `periodic_beta` maps onto `beta`, a periodic angle with no
    /// bound, so its kind here is the line's: every finite control gives a finite angle, with no clamp.
    fn specs() -> Vec<Spec> {
        let alpha = Kind::Interval(ALPHA_MIN, HALF_PI - ALPHA_MIN);
        let q = Kind::Interval(-Q_MAX, Q_MAX);
        let width = |k: Kind| match k {
            Kind::Interval(a, b) => b - a,
            _ => unreachable!(),
        };
        vec![
            Spec {
                name: "softmax_tanh",
                codomain: "mass",
                kind: Kind::Simplex,
                // The clamp moves each logit by at most ε_μ·μ_max, and a mass by at most a quarter of that per logit.
                clamp: EPS * MU_MAX,
                reach: reach_tanh(),
                forward: softmax_tanh_doc,
            },
            Spec {
                name: "stick_breaking",
                codomain: "mass",
                kind: Kind::Simplex,
                // The clamp moves 2v − 1 from at most 1 (a face of the closed simplex) to (1 − ε_μ)², so each of s and u
                // by at most ε_μ, and a mass, at most s·u, by at most the sum of their moves.
                clamp: 2.0 * EPS,
                reach: reach_tanh(),
                forward: stick_doc,
            },
            Spec {
                name: "sigmoid_alpha",
                codomain: "alpha",
                kind: alpha,
                clamp: EPS * width(alpha),
                reach: reach_sigmoid(),
                forward: |x| vec![ALPHA_MIN + (HALF_PI - 2.0 * ALPHA_MIN) * sigma(x[0])],
            },
            Spec {
                name: "tanh_alpha",
                codomain: "alpha",
                kind: alpha,
                clamp: EPS * width(alpha) / 2.0,
                reach: reach_tanh(),
                forward: |x| vec![ALPHA_MIN + (HALF_PI / 2.0 - ALPHA_MIN) * (1.0 + x[0].tanh())],
            },
            Spec {
                name: "softsign_alpha",
                codomain: "alpha",
                kind: alpha,
                clamp: EPS * width(alpha) / 2.0,
                reach: reach_softsign(),
                forward: |x| vec![ALPHA_MIN + (HALF_PI / 2.0 - ALPHA_MIN) * (1.0 + softsign(x[0]))],
            },
            Spec {
                name: "sigmoid_q",
                codomain: "momentum",
                kind: q,
                clamp: EPS * width(q),
                reach: reach_sigmoid(),
                // dd_decoder §3.4: qₖ = q_max·(2σ(z) − 1).
                forward: |x| vec![Q_MAX * (2.0 * sigma(x[0]) - 1.0)],
            },
            Spec {
                name: "tanh_q",
                codomain: "momentum",
                kind: q,
                clamp: EPS * width(q) / 2.0,
                reach: reach_tanh(),
                forward: |x| vec![Q_MAX * x[0].tanh()],
            },
            Spec {
                name: "softsign_q",
                codomain: "momentum",
                kind: q,
                clamp: EPS * width(q) / 2.0,
                reach: reach_softsign(),
                forward: |x| vec![Q_MAX * softsign(x[0])],
            },
            Spec {
                name: "softplus",
                codomain: "half_line",
                kind: Kind::Half,
                clamp: 0.0,
                reach: REACH_LINE,
                // log(1 + eˣ), as x + log(1 + e⁻ˣ) where eˣ would overflow.
                forward: |x| {
                    let v = x[0];
                    vec![if v > 30.0 {
                        v + (-v).exp().ln_1p()
                    } else {
                        v.exp().ln_1p()
                    }]
                },
            },
            Spec {
                name: "exp",
                codomain: "half_line",
                kind: Kind::Half,
                clamp: 0.0,
                reach: REACH_LINE,
                forward: |x| vec![x[0].exp()],
            },
            Spec {
                name: "identity",
                codomain: "real_line",
                kind: Kind::Line,
                clamp: 0.0,
                reach: 1e300,
                forward: |x| vec![x[0]],
            },
            Spec {
                name: "periodic_beta",
                codomain: "beta",
                kind: Kind::Line,
                clamp: 0.0,
                reach: 1e300,
                // dd_decoder §3.2: β = z_β + π/2, the offset onto the angle, read modulo 2π by the decode.
                forward: |x| vec![x[0] + HALF_PI],
            },
        ]
    }

    fn spec(name: &str) -> Spec {
        specs()
            .into_iter()
            .find(|s| s.name == name)
            .unwrap_or_else(|| panic!("no entry `{name}` in §3.9"))
    }

    /// The scale of a link's absolute round-off: 1 on the simplex, the width on an interval, none on a line (whose
    /// round-off is relative to its value).
    fn scale(kind: Kind) -> f64 {
        match kind {
            Kind::Simplex => 1.0,
            Kind::Interval(a, b) => b - a,
            Kind::Half | Kind::Line => 0.0,
        }
    }

    // ── The inputs ──────────────────────────────────────────────────────────────────────────────────────────────────

    /// Fixed controls across a float of largest finite value `max`: the centre, small, the transition into
    /// saturation, the clamps' reaches, deep saturation and the float's end, each of both signs.
    fn fixed(max: f64) -> Vec<f64> {
        let mags = [
            0.0,
            1e-300,
            1e-30,
            1e-8,
            0.25,
            1.0,
            3.0,
            reach_tanh(),
            10.0,
            reach_sigmoid(),
            20.0,
            40.0,
            88.0,
            100.0,
            700.0,
            709.0,
            1e4,
            reach_softsign(),
            1e10,
            1e30,
            1e300,
            max,
        ];
        mags.iter()
            .filter(|m| **m <= max)
            .flat_map(|&m| [m, -m])
            .collect()
    }

    /// The controls of a link with `controls` controls: each fixed control, or each pair of them.
    fn points(controls: usize, max: f64) -> Vec<Vec<f64>> {
        let xs = fixed(max);
        if controls == 1 {
            xs.iter().map(|&x| vec![x]).collect()
        } else {
            xs.iter()
                .flat_map(|&a| xs.iter().map(move |&b| vec![a, b]))
                .collect()
        }
    }

    /// A fuzzed control: log-uniform in magnitude from 10⁻⁸ to the float's end, or uniform across the centre.
    fn control() -> impl Strategy<Value = (bool, f64, f64, bool)> {
        (any::<bool>(), -8.0f64..308.0, -50.0f64..50.0, any::<bool>())
    }

    fn draw((neg, e, u, centre): (bool, f64, f64, bool), max: f64) -> f64 {
        if centre {
            u
        } else {
            let m = 10f64.powf(e).min(max);
            if neg {
                -m
            } else {
                m
            }
        }
    }

    /// `check` at every fixed point and fuzzed point of `u`'s controls, at f64's range and f32's.
    fn over_inputs(u: &Under, check: impl Fn(&Under, &[f64], bool)) {
        for wide in [true, false] {
            let max = if wide { f64::MAX } else { f64::from(f32::MAX) };
            for x in points(u.controls, max) {
                check(u, &x, wide);
            }
        }
        let draws = proptest::collection::vec(control(), u.controls);
        prop::run(&draws, |d| {
            for wide in [true, false] {
                let max = if wide { f64::MAX } else { f64::from(f32::MAX) };
                let x: Vec<f64> = d.iter().map(|&c| draw(c, max)).collect();
                check(u, &x, wide);
            }
            Ok(())
        });
    }

    /// The largest finite input at which a half-line link's exact output is finite at the float: ln(MAX).
    fn half_line_input_ok(spec: &Spec, x: &[f64], wide: bool) -> bool {
        let ln_max = if wide {
            f64::MAX.ln()
        } else {
            f64::from(f32::MAX).ln()
        };
        spec.kind != Kind::Half || x[0] <= ln_max
    }

    fn f32s(x: &[f64]) -> Vec<f32> {
        x.iter().map(|&v| v as f32).collect()
    }

    fn f64s(x: &[f32]) -> Vec<f64> {
        x.iter().map(|&v| f64::from(v)).collect()
    }

    // ── Coverage ────────────────────────────────────────────────────────────────────────────────────────────────────

    /// Every generated entry is one of the docs' entries, onto the docs' codomain, and every docs entry is generated.
    fn check_coverage(under: &[Under], names: &[&str]) {
        let tested: BTreeSet<&str> = under.iter().map(|u| u.name).collect();
        let listed: BTreeSet<&str> = names.iter().copied().collect();
        let documented: BTreeSet<&str> = specs().iter().map(|s| s.name).collect();
        assert_eq!(
            tested, listed,
            "the links under test are not the generated NAMES (coverage)"
        );
        assert_eq!(
            listed, documented,
            "the generated entries are not §3.9's entries (coverage)"
        );
        for u in under {
            assert_eq!(
                u.codomain,
                spec(u.name).codomain,
                "{} maps onto `{}`, not §3.9's codomain (coverage)",
                u.name,
                u.codomain
            );
        }
    }

    #[test]
    fn link_properties_cover_every_entry() {
        check_coverage(&generated(), &NAMES);
    }

    negative_control!(
        link_properties_cover_every_entry,
        "a generated entry left out of the links under test must fail coverage",
        expected = "(coverage)",
        check_coverage(&generated()[1..], &NAMES)
    );

    // ── The forward is the docs' formula ────────────────────────────────────────────────────────────────────────────

    /// `u`'s f64 forward against the docs' formula, at `x`, to the round-off of a few operations on its scale: 16 ulps
    /// of the larger of the value and its codomain's scale.
    fn check_forward(u: &Under, x: &[f64]) {
        let s = spec(u.name);
        let got = (u.f64_forward)(x);
        let want = (s.forward)(x);
        for (g, w) in got.iter().zip(&want) {
            let tol = 16.0 * f64::EPSILON * (scale(s.kind) + w.abs()) + f64::MIN_POSITIVE;
            assert!(
                (g - w).abs() <= tol || (g == w),
                "{} at {x:?}: forward {got:?}, the docs' formula {want:?} (forward formula)",
                u.name
            );
        }
    }

    #[test]
    fn link_forward_is_the_docs_formula() {
        for u in generated() {
            over_inputs(&u, |u, x, wide| {
                if wide && half_line_input_ok(&spec(u.name), x, wide) {
                    check_forward(u, x);
                }
            });
        }
    }

    negative_control!(
        link_forward_is_the_docs_formula,
        "tanh_q checked against sigmoid_q's formula must fail: c·tanh x is not c·(2σ(x) − 1)",
        expected = "(forward formula)",
        check_forward(
            &Under {
                name: "sigmoid_q",
                ..one::<TanhQ>()
            },
            &[1.0]
        )
    );

    // ── (a) Constraint preservation ─────────────────────────────────────────────────────────────────────────────────

    /// `y = f(x)` satisfies `u`'s constraint at a float of epsilon `eps` and largest finite value `max`: on the simplex,
    /// finite, strictly positive, summing to 1 within the sum's round-off (each of three quotients within 3 ulps, and
    /// two additions: 16 ulps); on an interval, within the closed bounds at their exact values, at f32 as at f64, not
    /// their f32-rounded images (the f32 images of π/2 and π are generated rounded toward zero, so a saturated control may
    /// reach a bound but never pass it); on the half-line, finite and not negative; on the line, finite.
    fn check_constraint(u: &Under, x: &[f64], y: &[f64], eps: f64) {
        let s = spec(u.name);
        let fail = |why: &str| -> ! { panic!("{} at {x:?}: {y:?} {why} (constraint)", u.name) };
        if y.iter().any(|v| !v.is_finite()) {
            fail("is not finite");
        }
        match s.kind {
            Kind::Simplex => {
                if y.iter().any(|&m| m <= 0.0) {
                    fail("has a mass not strictly positive");
                }
                if (y.iter().sum::<f64>() - 1.0).abs() > 16.0 * eps {
                    fail("does not sum to 1");
                }
            }
            Kind::Interval(lo, hi) => {
                if y[0] < lo || y[0] > hi {
                    fail(&format!("leaves [{lo}, {hi}]"));
                }
            }
            Kind::Half => {
                if y[0] < 0.0 {
                    fail("is negative");
                }
            }
            Kind::Line => {}
        }
    }

    fn check_a(u: &Under, x: &[f64], wide: bool) {
        if !half_line_input_ok(&spec(u.name), x, wide) {
            return;
        }
        if wide {
            check_constraint(u, x, &(u.f64_forward)(x), f64::EPSILON);
        } else {
            let y = f64s(&(u.f32_forward)(&f32s(x)));
            check_constraint(u, x, &y, f64::from(f32::EPSILON));
        }
    }

    #[test]
    fn link_properties_a_constraint() {
        for u in generated() {
            over_inputs(&u, check_a);
        }
    }

    /// `v` at the float `R`.
    #[cfg(feature = "controls")]
    fn lit<R: LinkReal>(v: f64) -> R {
        <R as spirv_std::num_traits::NumCast>::from(v).expect("a float converts")
    }

    /// A link onto α that escapes it: (π/2)·(1.5σ(x) − 0.25), which leaves (0, π/2) at both ends.
    #[cfg(feature = "controls")]
    struct EscapingAlpha;

    #[cfg(feature = "controls")]
    impl Link<1, 1> for EscapingAlpha {
        const NAME: &'static str = "sigmoid_alpha";
        type Codomain = <SigmoidAlpha as Link<1, 1>>::Codomain;
        fn forward<R: LinkReal>(v: [R; 1]) -> [R; 1] {
            let one = R::one();
            let s = one / (one + (-v[0]).exp());
            let three_halves = lit::<R>(1.5);
            let quarter = lit::<R>(0.25);
            [lit::<R>(HALF_PI) * (three_halves * s - quarter)]
        }
        fn inverse<R: LinkReal>(v: [R; 1]) -> [R; 1] {
            SigmoidAlpha::inverse(v)
        }
        fn log_det<R: LinkReal>(v: [R; 1]) -> R {
            SigmoidAlpha::log_det(v)
        }
    }

    /// A simplex link whose masses do not sum to 1: stick-breaking with its last mass `s` in place of `s·u`.
    #[cfg(feature = "controls")]
    struct LeakySimplex;

    #[cfg(feature = "controls")]
    impl Link<2, 3> for LeakySimplex {
        const NAME: &'static str = "stick_breaking";
        type Codomain = <StickBreaking as Link<2, 3>>::Codomain;
        fn forward<R: LinkReal>(v: [R; 2]) -> [R; 3] {
            let m = StickBreaking::forward(v);
            [m[0], m[1], m[1] + m[2]]
        }
        fn inverse<R: LinkReal>(v: [R; 3]) -> [R; 2] {
            StickBreaking::inverse(v)
        }
        fn log_det<R: LinkReal>(v: [R; 2]) -> R {
            StickBreaking::log_det(v)
        }
    }

    negative_control!(
        link_properties_a_constraint,
        "a bounded link that leaves its interval at saturation must fail (a)",
        expected = "(constraint)",
        over_inputs(&one::<EscapingAlpha>(), check_a)
    );

    /// σ onto α with the round-to-nearest f32 image of π/2 as its width, `fl(π/2)·σ(x)`: `fl(π/2)` (bits `0x3FC9_0FDB`)
    /// lies above π/2, so a saturated f32 control passes the exact bound, which the generated round-toward-zero image
    /// never does.
    #[cfg(feature = "controls")]
    struct NearestHalfPiAlpha;

    #[cfg(feature = "controls")]
    impl Link<1, 1> for NearestHalfPiAlpha {
        const NAME: &'static str = "sigmoid_alpha";
        type Codomain = <SigmoidAlpha as Link<1, 1>>::Codomain;
        fn forward<R: LinkReal>(v: [R; 1]) -> [R; 1] {
            let one = R::one();
            [lit::<R>(HALF_PI) * (one / (one + (-v[0]).exp()))]
        }
        fn inverse<R: LinkReal>(v: [R; 1]) -> [R; 1] {
            SigmoidAlpha::inverse(v)
        }
        fn log_det<R: LinkReal>(v: [R; 1]) -> R {
            SigmoidAlpha::log_det(v)
        }
    }

    #[cfg(feature = "controls")]
    mod nearest_half_pi {
        use super::*;

        negative_control!(
        link_properties_a_constraint,
        "the round-to-nearest f32 image of π/2 passes α's exact upper bound at saturation and must fail (a)",
        expected = "leaves [0, 1.5707963267948966]",
        over_inputs(&one::<NearestHalfPiAlpha>(), check_a)
    );
    }

    negative_control!(
        link_properties_a_constraint_simplex,
        "a simplex link whose masses do not sum to 1 must fail (a)",
        expected = "does not sum to 1",
        over_inputs(&two::<LeakySimplex>(), check_a)
    );

    #[test]
    fn link_properties_a_constraint_simplex() {
        for u in generated().iter().filter(|u| u.controls == 2) {
            over_inputs(u, check_a);
        }
    }

    // ── (b) The inverse round trip, in physical units ───────────────────────────────────────────────────────────────

    /// `y` against `again`, both in physical units, within the ε clamp's move and the round-off: 16 ulps of the scale
    /// and of `|y|` (forward and inverse each a few operations) and, on the half-line, where `exp` and `softplus` turn one
    /// ulp of the recovered control into `|x|` ulps of the value, 16·(1 + |x|) ulps of `|y|`; the float's smallest normal
    /// is a floor for a subnormal `y`.
    fn check_round_trip(u: &Under, x: &[f64], y: &[f64], again: &[f64], eps: f64, tiny: f64) {
        let s = spec(u.name);
        let span = if s.kind == Kind::Half {
            1.0 + x[0].abs()
        } else {
            1.0
        };
        for (a, b) in y.iter().zip(again) {
            let tol = s.clamp + 16.0 * eps * (scale(s.kind) + span * a.abs()) + tiny;
            assert!(
            b.is_finite() && (a - b).abs() <= tol,
            "{} at {x:?}: f(x) = {y:?}, f(f⁻¹(f(x))) = {again:?}, off by more than {tol} (round trip)",
            u.name
        );
        }
    }

    fn check_b(u: &Under, x: &[f64], wide: bool) {
        if !half_line_input_ok(&spec(u.name), x, wide) {
            return;
        }
        if wide {
            let y = (u.f64_forward)(x);
            let again = (u.f64_forward)(&(u.f64_inverse)(&y));
            check_round_trip(u, x, &y, &again, f64::EPSILON, f64::MIN_POSITIVE);
        } else {
            let y = (u.f32_forward)(&f32s(x));
            let again = (u.f32_forward)(&(u.f32_inverse)(&y));
            let (eps, tiny) = (f64::from(f32::EPSILON), f64::from(f32::MIN_POSITIVE));
            check_round_trip(u, x, &f64s(&y), &f64s(&again), eps, tiny);
        }
    }

    #[test]
    fn link_properties_b_round_trip() {
        for u in generated() {
            over_inputs(&u, check_b);
        }
    }

    /// σ onto α with a clamp a thousand times ε_z: its round trip moves a saturated α by (π/2)·10⁻³, past the ε clamp's
    /// tolerance.
    #[cfg(feature = "controls")]
    struct LooseClampAlpha;

    #[cfg(feature = "controls")]
    impl Link<1, 1> for LooseClampAlpha {
        const NAME: &'static str = "sigmoid_alpha";
        type Codomain = <SigmoidAlpha as Link<1, 1>>::Codomain;
        fn forward<R: LinkReal>(v: [R; 1]) -> [R; 1] {
            SigmoidAlpha::forward(v)
        }
        fn inverse<R: LinkReal>(v: [R; 1]) -> [R; 1] {
            let one = R::one();
            let eps = lit::<R>(1e-3);
            let s = ((v[0] - lit::<R>(ALPHA_MIN)) / lit::<R>(HALF_PI - 2.0 * ALPHA_MIN))
                .max(eps)
                .min(one - eps);
            [(s / (one - s)).ln()]
        }
        fn log_det<R: LinkReal>(v: [R; 1]) -> R {
            SigmoidAlpha::log_det(v)
        }
    }

    negative_control!(
        link_properties_b_round_trip,
        "an inverse clamped at 10⁻³ instead of ε_z must fail (b)",
        expected = "(round trip)",
        over_inputs(&one::<LooseClampAlpha>(), check_b)
    );

    /// From the physical side: on an interval, `f(f⁻¹(y))` is `y` clamped into the interval, within the ε clamp's move,
    /// for `y` across the closed interval and beyond it (inverse_encode Part 3: `|q_k| > q_max` → clamp); the inverse is
    /// finite there (chart_decoder_contract: "a conditioned inverse").
    fn check_interval_encode(u: &Under) {
        let s = spec(u.name);
        let Kind::Interval(a, b) = s.kind else {
            return;
        };
        let w = b - a;
        let mut ys = vec![
            a - w,
            a - 1e-9,
            a,
            a + 1e-12,
            a + EPS * w,
            b - EPS * w,
            b - 1e-12,
        ];
        ys.extend([b, b + 1e-9, b + w]);
        ys.extend((0..=200).map(|i| a + w * f64::from(i) / 200.0));
        for y in ys {
            let z = (u.f64_inverse)(&[y]);
            assert!(
                z[0].is_finite(),
                "{} at y = {y}: f⁻¹(y) = {z:?} (encode)",
                u.name
            );
            let again = (u.f64_forward)(&z)[0];
            let want = y.clamp(a, b);
            let tol = s.clamp + 16.0 * f64::EPSILON * w;
            assert!(
                (again - want).abs() <= tol,
                "{} at y = {y}: f(f⁻¹(y)) = {again}, want {want} within {tol} (encode)",
                u.name
            );
        }
    }

    #[test]
    fn link_properties_b_encode_interval() {
        for u in generated() {
            check_interval_encode(&u);
        }
    }

    negative_control!(
        link_properties_b_encode_interval,
        "an inverse clamped at 10⁻³ instead of ε_z must fail the encode round trip",
        expected = "(encode)",
        check_interval_encode(&one::<LooseClampAlpha>())
    );

    /// Points of the closed simplex: its corners, its edges' midpoints and near-corner points, and a barycentric grid.
    fn simplex_points() -> Vec<[f64; 3]> {
        let mut ms = vec![
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.5, 0.5, 0.0],
            [0.5, 0.0, 0.5],
            [0.0, 0.5, 0.5],
            [1.0 - 2e-300, 1e-300, 1e-300],
            [1e-300, 1.0 - 2e-300, 1e-300],
            [1e-300, 1e-300, 1.0 - 2e-300],
        ];
        let n = 40;
        for i in 0..=n {
            for j in 0..=n - i {
                let (a, b) = (f64::from(i) / f64::from(n), f64::from(j) / f64::from(n));
                ms.push([a, b, 1.0 - a - b]);
            }
        }
        ms
    }

    /// On the simplex: the inverse is finite at every point of the closed simplex, at f64 and f32, and the decoded masses
    /// satisfy the constraint; where `exact` (a link that reaches within ε_μ/2 of every edge and corner, §3.9),
    /// `f(f⁻¹(m))` is `m` within the clamp's move.
    fn check_simplex_encode(u: &Under, exact: bool) {
        let s = spec(u.name);
        for m in simplex_points() {
            let z = (u.f64_inverse)(&m);
            assert!(
                z.iter().all(|v| v.is_finite()),
                "{} at m = {m:?}: f⁻¹(m) = {z:?} (simplex encode)",
                u.name
            );
            let z32 = (u.f32_inverse)(&f32s(&m));
            assert!(
                z32.iter().all(|v| v.is_finite()),
                "{} at m = {m:?}: f32 f⁻¹(m) = {z32:?} (simplex encode)",
                u.name
            );
            let again = (u.f64_forward)(&z);
            check_constraint(u, &z, &again, f64::EPSILON);
            if exact {
                for (a, b) in m.iter().zip(&again) {
                    let tol = s.clamp + 16.0 * f64::EPSILON;
                    assert!(
                    (a - b).abs() <= tol,
                    "{} at m = {m:?}: f(f⁻¹(m)) = {again:?}, off by more than {tol} (simplex encode)",
                    u.name
                );
                }
            }
        }
    }

    #[test]
    fn link_properties_b_encode_simplex() {
        check_simplex_encode(&two::<SoftmaxTanh>(), false);
        check_simplex_encode(&two::<StickBreaking>(), true);
    }

    negative_control!(
    link_properties_b_encode_simplex,
    "softmax_tanh, which stops at mass ratios e^(±2μ_max), held to the edge-reaching round trip must fail",
    expected = "(simplex encode)",
    check_simplex_encode(
        &Under {
            name: "stick_breaking",
            ..two::<SoftmaxTanh>()
        },
        true
    )
);

    // ── (c) The analytic log-det against the Jacobian ───────────────────────────────────────────────────────────────

    /// The tolerance of test 8 (c), the proposed value, unconfirmed until the M2 gate. The Jacobian
    /// here is exact to round-off, so the discrepancy measured against it is the log-det's own.
    const C_TOL: f64 = 1e-5;

    /// The log of the forward's volume factor at `x`, from the dual Jacobian: `log |f'|` for one control, and for the
    /// simplex's 3×2 `J`, `log √det(JᵀJ)`, the area element, which is `log ‖J₁ × J₂‖`.
    fn log_volume(u: &Under, x: &[f64]) -> f64 {
        let seeded: Vec<D> = x
            .iter()
            .enumerate()
            .map(|(i, &v)| {
                let mut d = [0.0; 2];
                d[i] = 1.0;
                D { v, d }
            })
            .collect();
        let y = (u.dual_forward)(&seeded);
        if u.controls == 1 {
            y[0].d[0].abs().ln()
        } else {
            let a: Vec<f64> = y.iter().map(|m| m.d[0]).collect();
            let b: Vec<f64> = y.iter().map(|m| m.d[1]).collect();
            let cross = [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ];
            cross.iter().map(|c| c * c).sum::<f64>().sqrt().ln()
        }
    }

    /// The controls (c) and (d) run over for `u`: a grid across the clamp's reach, a finer grid across the centre, and
    /// the reach's ends, per control.
    fn c_axis(reach: f64) -> Vec<f64> {
        let mut xs: Vec<f64> = (-20..=20).map(|i| reach * f64::from(i) / 20.0).collect();
        xs.extend(
            (-40..=40)
                .map(|i| f64::from(i) / 4.0)
                .filter(|x| x.abs() <= reach),
        );
        xs
    }

    fn c_points(u: &Under) -> Vec<Vec<f64>> {
        let xs = c_axis(spec(u.name).reach);
        if u.controls == 1 {
            xs.iter().map(|&x| vec![x]).collect()
        } else {
            let coarse: Vec<f64> = xs.iter().copied().step_by(3).collect();
            coarse
                .iter()
                .flat_map(|&a| coarse.iter().map(move |&b| vec![a, b]))
                .collect()
        }
    }

    /// The largest |analytic − Jacobian| over `u`'s domain; fails above [`C_TOL`].
    fn check_c(u: &Under) -> f64 {
        let mut worst = 0.0f64;
        for x in c_points(u) {
            let analytic = (u.f64_log_det)(&x);
            let jacobian = log_volume(u, &x);
            let gap = (analytic - jacobian).abs();
            assert!(
            analytic.is_finite() && gap <= C_TOL,
            "{} at {x:?}: log-det {analytic}, the Jacobian's log volume factor {jacobian} (log-det)",
            u.name
        );
            worst = worst.max(gap);
        }
        worst
    }

    #[test]
    fn link_properties_c_log_det() {
        for u in generated() {
            let worst = check_c(&u);
            println!(
                "{}: max |log-det − log volume| = {worst:e} over |x| ≤ {:e}",
                u.name,
                spec(u.name).reach
            );
        }
    }

    /// softmax_tanh with `log det(JᵀJ)` for its log-det: the volume factor's square, where the log-det must
    /// be the log of the volume factor itself, `log √det(JᵀJ)`.
    #[cfg(feature = "controls")]
    struct NoRootSimplex;

    #[cfg(feature = "controls")]
    impl Link<2, 3> for NoRootSimplex {
        const NAME: &'static str = "softmax_tanh";
        type Codomain = <SoftmaxTanh as Link<2, 3>>::Codomain;
        fn forward<R: LinkReal>(v: [R; 2]) -> [R; 3] {
            SoftmaxTanh::forward(v)
        }
        fn inverse<R: LinkReal>(v: [R; 3]) -> [R; 2] {
            SoftmaxTanh::inverse(v)
        }
        fn log_det<R: LinkReal>(v: [R; 2]) -> R {
            let two = R::one() + R::one();
            two * SoftmaxTanh::log_det(v)
        }
    }

    negative_control!(
        link_properties_c_log_det,
        "a simplex log-det of log det(JᵀJ), without's square root, must fail (c)",
        expected = "(log-det)",
        {
            check_c(&two::<NoRootSimplex>());
        }
    );

    // ── The log-det's value across the whole domain, at f64 and f32 ─────────────────────────────────────────────────

    /// `softplus t = log(1 + eᵗ)`, written so that no step overflows.
    fn softplus(t: f64) -> f64 {
        t.max(0.0) + (-t.abs()).exp().ln_1p()
    }

    /// `log σ(x) = −softplus(−x)`.
    fn log_sigma(x: f64) -> f64 {
        -softplus(-x)
    }

    /// `log sech² x`: `sech² x = 4/(eˣ + e⁻ˣ)² = 4e^(−2|x|)/(1 + e^(−2|x|))²`, so
    /// `log sech² x = log 4 − 2|x| − 2·log(1 + e^(−2|x|))`; it is below the float's range only where the exact value is.
    fn log_sech2(x: f64) -> f64 {
        4f64.ln() - 2.0 * x.abs() - 2.0 * (-2.0 * x.abs()).exp().ln_1p()
    }

    /// `(v, 1 − v)` for §3.9's stick fraction `v = ½(1 + (1 − ε_μ)·tanh z)`, each a ratio of sums of positive terms, so
    /// that neither cancels against 1 (with `w = e^(−2|z|)`, `v = ((1 − ε/2) + (ε/2)·w)/(1 + w)` for `z ≥ 0`, and the two
    /// numerators swapped for `z < 0`).
    fn stick_half(z: f64) -> (f64, f64) {
        let w = (-2.0 * z.abs()).exp();
        let big = (1.0 - EPS / 2.0) + EPS / 2.0 * w;
        let small = EPS / 2.0 + (1.0 - EPS / 2.0) * w;
        let (v, rest) = if z >= 0.0 { (big, small) } else { (small, big) };
        (v / (1.0 + w), rest / (1.0 + w))
    }

    /// §3.9's log-det column for the entry `name` at `x`, evaluated at f64 in forms that neither overflow nor cancel
    /// before the exact value does: σ's `log((b − a)·σ(x)·σ(−x))`, tanh's `log(c·sech² x)`, softsign's
    /// `log(2c) − 2 log(2 + |x|)`, softplus's `log σ(x)`, exp's `x`, identity's 0, softmax_tanh's
    /// `½ log 3 + Σᵢ log mᵢ + 2 log μ_max + log sech² z₁ + log sech² z₂` and stick-breaking's
    /// `log(√3/4·(1 − ε_μ)²·s·sech² z₁·sech² z₂)`: each the log of the volume factor.
    fn log_det_doc(name: &str, x: &[f64]) -> f64 {
        let s = spec(name);
        let width = match s.kind {
            Kind::Interval(a, b) => b - a,
            _ => f64::NAN,
        };
        match name {
            "softmax_tanh" => {
                let m = softmax_tanh_doc(x);
                0.5 * 3f64.ln()
                    + m.iter().map(|v| v.ln()).sum::<f64>()
                    + 2.0 * MU_MAX.ln()
                    + log_sech2(x[0])
                    + log_sech2(x[1])
            }
            "stick_breaking" => {
                (3f64.sqrt() / 4.0).ln()
                    + 2.0 * (1.0 - EPS).ln()
                    + stick_half(x[0]).0.ln()
                    + log_sech2(x[0])
                    + log_sech2(x[1])
            }
            "sigmoid_alpha" | "sigmoid_q" => width.ln() + log_sigma(x[0]) + log_sigma(-x[0]),
            "tanh_alpha" | "tanh_q" => (width / 2.0).ln() + log_sech2(x[0]),
            "softsign_alpha" | "softsign_q" => width.ln() - 2.0 * (2.0 + x[0].abs()).ln(),
            "softplus" => log_sigma(x[0]),
            "exp" => x[0],
            // The periodic link is an offset: its derivative is 1 everywhere.
            "identity" | "periodic_beta" => 0.0,
            other => panic!("`{other}` has no log-det in §3.9 (log-det value)"),
        }
    }

    /// The reference [`log_det_doc`] against the plain formulae where those do not overflow or cancel (`|x| ≤ 15`): a
    /// check of the check.
    fn check_reference() {
        for x in (-60..=60).map(|i| f64::from(i) / 4.0) {
            let plain_sech2 = (1.0 / (x.cosh() * x.cosh())).ln();
            let plain_sigma = (sigma(x) * sigma(-x)).ln();
            assert!(
                (log_sech2(x) - plain_sech2).abs() <= 1e-12 * (1.0 + plain_sech2.abs())
                    && (log_sigma(x) + log_sigma(-x) - plain_sigma).abs()
                        <= 1e-12 * (1.0 + plain_sigma.abs()),
                "the reference log sech² or log σ at {x} is not the plain formula (log-det value)"
            );
            if x.abs() <= 3.0 {
                let (v, rest) = stick_half(x);
                let plain = 0.5 * (1.0 + (1.0 - EPS) * x.tanh());
                assert!(
                    (v - plain).abs() <= 1e-15 && (rest - (1.0 - plain)).abs() <= 1e-15,
                    "the reference stick fraction at {x} is not §3.9's (log-det value)"
                );
            }
        }
    }

    /// `u`'s log-det at `x` (f64 when `wide`, else at f32 on `x` rounded to f32) against §3.9's value there, evaluated at
    /// f64 by [`log_det_doc`] (walls W7 and W9, measure honesty and totality, as §3.9's "overflow-free forms" paragraph
    /// reads them). Where the exact value is well inside the float's range (`|value| ≤ MAX/4`), the log-det is finite
    /// and within 64 ulps of the float on the size of the terms it sums, `1 + |value| + Σ|xₖ|`; where the reference is at
    /// or beyond `4·MAX`, it is the infinity of its sign. At f32 that is the float's correct rounding of a value far past
    /// f32's range. At f64, `4·MAX` is itself infinite, so the branch is where the reference's own f64 evaluation
    /// overflows, which is within half an ulp of where the exact value leaves the range but not always on it (a rounding
    /// tie in the sum of two `log sech²` terms), and the infinity is the overflow §3.9's forms give there, not always the
    /// correct rounding. Between, either; never NaN.
    fn check_log_det_value(u: &Under, x: &[f64], wide: bool) {
        let (got, x, eps, max) = if wide {
            ((u.f64_log_det)(x), x.to_vec(), f64::EPSILON, f64::MAX)
        } else {
            let x32 = f32s(x);
            (
                f64::from((u.f32_log_det)(&x32)),
                f64s(&x32),
                f64::from(f32::EPSILON),
                f64::from(f32::MAX),
            )
        };
        let want = log_det_doc(u.name, &x);
        let size = (1.0 + want.abs() + x.iter().map(|v| v.abs()).sum::<f64>()).min(f64::MAX);
        let tol = 64.0 * eps * size;
        let close = got.is_finite() && (got - want).abs() <= tol;
        let overflowed = got.is_infinite() && got.signum() == want.signum();
        let ok = if want.abs() <= max / 4.0 {
            close
        } else if want.abs() >= 4.0 * max {
            overflowed
        } else {
            close || overflowed
        };
        assert!(
            ok,
            "{} at {x:?} ({}): log-det {got}, §3.9's {want}, allowed {tol} (log-det value)",
            u.name,
            if wide { "f64" } else { "f32" }
        );
    }

    #[test]
    fn link_log_det_value_whole_domain() {
        check_reference();
        for u in generated() {
            over_inputs(&u, check_log_det_value);
        }
    }

    /// tanh onto α whose log-det is floored at −80: finite at both floats, and the two agree, but it is not the volume
    /// factor's log past `|x| ≈ 40`, where `log sech² x ≈ log 4 − 2|x|`.
    #[cfg(feature = "controls")]
    struct FlooredLogDet;

    #[cfg(feature = "controls")]
    impl Link<1, 1> for FlooredLogDet {
        const NAME: &'static str = "tanh_alpha";
        type Codomain = <TanhAlpha as Link<1, 1>>::Codomain;
        fn forward<R: LinkReal>(v: [R; 1]) -> [R; 1] {
            TanhAlpha::forward(v)
        }
        fn inverse<R: LinkReal>(v: [R; 1]) -> [R; 1] {
            TanhAlpha::inverse(v)
        }
        fn log_det<R: LinkReal>(v: [R; 1]) -> R {
            TanhAlpha::log_det(v).max(lit::<R>(-80.0))
        }
    }

    negative_control!(
        link_log_det_value_whole_domain,
        "a tanh log-det floored at −80, finite and equal at both floats, must fail past |x| ≈ 40",
        expected = "(log-det value)",
        over_inputs(&one::<FlooredLogDet>(), check_log_det_value)
    );

    // ── (d) C¹ ──────────────────────────────────────────────────────────────────────────────────────────────────────

    /// The partials of `u`'s forward along control `k` at `x`, one per physical component.
    fn partials(u: &Under, x: &[f64], k: usize) -> Vec<f64> {
        let seeded: Vec<D> = x
            .iter()
            .enumerate()
            .map(|(i, &v)| {
                let mut d = [0.0; 2];
                d[i] = f64::from(u8::from(i == k));
                D { v, d }
            })
            .collect();
        (u.dual_forward)(&seeded)
            .iter()
            .map(|m| m.d[0] + m.d[1])
            .collect()
    }

    /// `max |∂f(x + h·e_k) − ∂f(x − h·e_k)|` and the largest partial seen.
    fn spread(u: &Under, x: &[f64], k: usize, h: f64) -> (f64, f64) {
        let at = |s: f64| {
            let mut p = x.to_vec();
            p[k] += s * h;
            partials(u, &p, k)
        };
        let (l, r) = (at(-1.0), at(1.0));
        let gap = l
            .iter()
            .zip(&r)
            .fold(0.0f64, |m, (a, b)| m.max((a - b).abs()));
        let size = l.iter().chain(&r).fold(0.0f64, |m, a| m.max(a.abs()));
        (gap, size)
    }

    /// (d) at each point of `u`'s domain and along each control: the derivative's spread across the point at h shrinks
    /// at least by half at h/10 (a C¹ link's shrinks tenfold, a jump's not at all), or is round-off (64 ulps of the
    /// derivative).
    fn check_d(u: &Under) {
        for x in c_points(u) {
            for k in 0..u.controls {
                let h = 1e-3 * x[k].abs().max(1.0);
                let (wide, size) = spread(u, &x, k, h);
                let (narrow, _) = spread(u, &x, k, h / 10.0);
                let floor = 64.0 * f64::EPSILON * size + f64::MIN_POSITIVE;
                assert!(
                narrow <= wide / 2.0 || narrow <= floor,
                "{} at {x:?} along control {k}: the derivative's jump across the point is {wide:e} at h = {h:e} \
                 and {narrow:e} at h/10 (C¹)",
                u.name
            );
            }
        }
    }

    #[test]
    fn link_properties_d_c1() {
        for u in generated() {
            check_d(&u);
        }
    }

    /// A link onto α with a kink at 0: σ(max(x, 0)) onto α, whose derivative jumps from 0 to a quarter of the width.
    #[cfg(feature = "controls")]
    struct KinkedAlpha;

    #[cfg(feature = "controls")]
    impl Link<1, 1> for KinkedAlpha {
        const NAME: &'static str = "sigmoid_alpha";
        type Codomain = <SigmoidAlpha as Link<1, 1>>::Codomain;
        fn forward<R: LinkReal>(v: [R; 1]) -> [R; 1] {
            SigmoidAlpha::forward([v[0].max(R::zero())])
        }
        fn inverse<R: LinkReal>(v: [R; 1]) -> [R; 1] {
            SigmoidAlpha::inverse(v)
        }
        fn log_det<R: LinkReal>(v: [R; 1]) -> R {
            SigmoidAlpha::log_det(v)
        }
    }

    negative_control!(
        link_properties_d_c1,
        "a link with a kink at 0 must fail (d)",
        expected = "(C¹)",
        check_d(&one::<KinkedAlpha>())
    );

    // ── Selection ───────────────────────────────────────────────────────────────────────────────────────────────────

    /// A selection's link ids are dd_decoder §3's defaults: mass = softmax ∘ μ_max·tanh, α = sigmoid, β = the periodic
    /// link (*was:* "config = sigmoid"), free momentum = sigmoid.
    fn check_defaults(ids: [&str; 7]) {
        let want = [
            "softmax_tanh",
            "sigmoid_alpha",
            "periodic_beta",
            "sigmoid_q",
            "sigmoid_q",
            "sigmoid_q",
            "sigmoid_q",
        ];
        assert_eq!(
            ids, want,
            "the selection is not dd_decoder §3's defaults (defaults)"
        );
    }

    /// The default selection's links decode as dd_decoder §3 writes them, through the selection's associated types.
    fn defaults_decode<S: Selection>() {
        for x in [-3.0, -0.5, 0.0, 0.7, 4.0] {
            let m = <S::MassLink as Link<2, 3>>::forward([x, -x / 2.0]);
            for (got, want) in m.iter().zip(softmax_tanh_doc(&[x, -x / 2.0])) {
                assert!(
                    (got - want).abs() <= 8.0 * f64::EPSILON,
                    "mass at {x} (defaults)"
                );
            }
            let a = <S::AlphaLink as Link<1, 1>>::forward([x])[0];
            assert!(
                (a - HALF_PI * sigma(x)).abs() <= 4.0 * f64::EPSILON,
                "α at {x} (defaults)"
            );
            let b = <S::BetaLink as Link<1, 1>>::forward([x])[0];
            assert!(
                (b - (x + HALF_PI)).abs() <= 8.0 * f64::EPSILON,
                "β at {x} (defaults)"
            );
            for q in [
                <S::Q0Link as Link<1, 1>>::forward([x])[0],
                <S::Q1Link as Link<1, 1>>::forward([x])[0],
                <S::Q2Link as Link<1, 1>>::forward([x])[0],
                <S::Q3Link as Link<1, 1>>::forward([x])[0],
            ] {
                let want = Q_MAX * (2.0 * sigma(x) - 1.0);
                assert!(
                    (q - want).abs() <= 8.0 * f64::EPSILON,
                    "q at {x}: {q} (defaults)"
                );
            }
        }
    }

    #[test]
    fn link_selection_defaults() {
        check_defaults(<Defaults as Selection>::LINK_IDS);
        defaults_decode::<Defaults>();
        // Another selection is another type, with its own ids: the selection is baked per block.
        type Swapped =
            Select<StickBreaking, TanhAlpha, PeriodicBeta, TanhQ, SigmoidQ, SoftsignQ, TanhQ>;
        assert_eq!(
            <Swapped as Selection>::LINK_IDS,
            [
                "stick_breaking",
                "tanh_alpha",
                "periodic_beta",
                "tanh_q",
                "sigmoid_q",
                "softsign_q",
                "tanh_q"
            ]
        );
    }

    negative_control!(
    link_selection_defaults,
    "a selection with tanh for a free momentum is not the defaults",
    expected = "(defaults)",
    check_defaults(
        <Select<SoftmaxTanh, SigmoidAlpha, PeriodicBeta, TanhQ, SigmoidQ, SigmoidQ, SigmoidQ> as Selection>::LINK_IDS
    )
);

    // ── The chart constants ─────────────────────────────────────────────────────────────────────────────────────────

    /// The generated constants, in the order μ_max, q_max, α_min, ε_μ, ε_z, ε_q, δ_λ, ε_w, against the requirement's.
    fn check_constants(got: [f64; 8], at: fn(f64) -> f64) {
        let want = [MU_MAX, Q_MAX, ALPHA_MIN, EPS, EPS, EPS, DELTA_LAMBDA, EPS_W];
        for (g, w) in got.iter().zip(want) {
            assert!(
                g.to_bits() == at(w).to_bits(),
                "the generated chart constants {got:?} are not's {want:?} (constants)"
            );
        }
    }

    fn constants<R: ChartConstants + Into<f64>>() -> [f64; 8] {
        [
            R::MU_MAX.into(),
            R::Q_MAX.into(),
            R::ALPHA_MIN.into(),
            R::EPS_MU.into(),
            R::EPS_Z.into(),
            R::EPS_Q.into(),
            R::DELTA_LAMBDA.into(),
            R::EPS_W.into(),
        ]
    }

    #[test]
    fn chart_constants_values() {
        check_constants(constants::<f64>(), |v| v);
        check_constants(constants::<f32>(), |v| f64::from(v as f32));
    }

    negative_control!(
        chart_constants_values,
        "ε_q = 10⁻⁵ is not's value",
        expected = "(constants)",
        {
            let mut c = constants::<f64>();
            c[5] = 1e-5;
            check_constants(c, |v| v)
        }
    );

    /// The numbers of the float literals in Rust `source`, comments and strings dropped.
    fn literals(source: &str) -> Vec<(usize, f64)> {
        let mut found = Vec::new();
        for (n, line) in source.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            let mut cleaned = String::new();
            let mut in_str = false;
            for c in code.chars() {
                if c == '"' {
                    in_str = !in_str;
                } else if !in_str {
                    cleaned.push(c);
                }
            }
            let b: Vec<char> = cleaned.chars().collect();
            let mut i = 0;
            while i < b.len() {
                let starts = b[i].is_ascii_digit()
                    && (i == 0
                        || !(b[i - 1].is_alphanumeric() || b[i - 1] == '_' || b[i - 1] == '.'));
                if !starts {
                    i += 1;
                    continue;
                }
                let mut j = i;
                while j < b.len()
                    && (b[j].is_ascii_alphanumeric()
                        || b[j] == '_'
                        || (b[j] == '.' && b.get(j + 1).is_some_and(|c| c.is_ascii_digit()))
                        || ((b[j] == '-' || b[j] == '+') && matches!(b[j - 1], 'e' | 'E')))
                {
                    j += 1;
                }
                let token: String = b[i..j].iter().filter(|c| **c != '_').collect();
                let digits = token.trim_end_matches("f32").trim_end_matches("f64");
                let is_float = token.contains('.')
                    || token.contains(['e', 'E'])
                    || token.ends_with("f32")
                    || token.ends_with("f64");
                if is_float {
                    if let Ok(v) = digits.parse::<f64>() {
                        found.push((n + 1, v));
                    }
                }
                i = j;
            }
        }
        found
    }

    /// No file of `files` writes μ_max, ε_μ = ε_z = ε_q, δ_λ or ε_w as a float literal (q_max's 2 and α_min's 0 are also
    /// every formula's own numbers, so a scan cannot tell them apart; their names are checked through the registry's
    /// trees in ledger's tests).
    fn check_no_literals(files: &[(String, String)]) {
        for (path, source) in files {
            for (line, v) in literals(source) {
                assert!(
                ![MU_MAX, EPS, DELTA_LAMBDA, EPS_W].contains(&v),
                "{path}:{line}: the literal {v:e} is a chart constant's value; the formulae name it (literal)"
            );
            }
        }
    }

    /// Every `.rs` file under `dir` whose path, below `dir`, names decode or encode, as a directory or a file.
    fn decode_encode_sources(dir: &Path, root: &Path, out: &mut Vec<(String, String)>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                decode_encode_sources(&path, root, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let rel = path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .display()
                    .to_string();
                if rel.contains("decode") || rel.contains("encode") {
                    let source = std::fs::read_to_string(&path).expect("a kernel source reads");
                    out.push((rel, source));
                }
            }
        }
    }

    #[test]
    fn chart_constants_named_not_written() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        decode_encode_sources(&src, &src, &mut files);
        // The generated link functions are the decode's and encode's link formulae (§3.9): they too read each constant by
        // name.
        let links = src.join("generated").join("links.rs");
        files.push((
            "generated/links.rs".to_owned(),
            std::fs::read_to_string(links).expect("the generated links read"),
        ));
        check_no_literals(&files);
    }

    negative_control!(
        chart_constants_named_not_written,
        "an encode file writing ε_μ as 1e-6 must fail the scan",
        expected = "(literal)",
        check_no_literals(&[(
            "encode.rs".to_owned(),
            "let cap = (1.0 - 1e-6) * R::MU_MAX; // clamp\n".to_owned()
        )])
    );
}

/// The generated links' closed codomains on the kernel side (`kernel::generated::links`), written from dd_decoder
/// §3.2, §3.4 and dd_generation_root §3.9, not from the implementation: - the f32 images of π/2 and π the generated
/// links use are `fl↓(π/2)` and `fl↓(π)`, the largest f32 not above each, bits `0x3FC9_0FDA` and `0x4049_0FDA`; the
/// f64 images are the nearest f64 values, which lie below; - every bounded link's output, at f32 and f64, saturated
/// controls included, lies in the closed codomain at the exact bounds (α ∈ [0, π/2], β ∈ [0, π], q ∈ [−q_max, q_max],
/// q_max = 2), compared against π itself, not against a float image of it; - each lower end is reached where the
/// link's output underflows, and `q` reaches `±q_max` at saturation ("the range is closed").
mod closed_codomains {
    use std::cmp::Ordering;

    #[cfg(feature = "controls")]
    use kernel::generated::links::LinkReal;
    use kernel::generated::links::{
        Link, SigmoidAlpha, SigmoidQ, SoftsignAlpha, SoftsignQ, TanhAlpha, TanhQ,
    };
    use validation::negative_control;

    // ── π, exactly enough ───────────────────────────────────────────────────────────────────────────────────────────

    /// ⌊π·10³⁰⌋: π = 3.141592653589793238462643383279502884…
    const PI_E30: u128 = 3_141_592_653_589_793_238_462_643_383_279;
    /// ⌊π·10²⁰⌋, for f64 values, whose 53-bit mantissas leave no room for 10³⁰ in a u128.
    const PI_E20: u128 = 314_159_265_358_979_323_846;

    /// `m·2⁻ˢ` against `π/k` (k = 1 or 2), exactly: compares `m·k·10ᵈ` with `π·10ᵈ·2ˢ`, bracketed by the truncated
    /// decimals `[P·2ˢ, (P + 1)·2ˢ)`. Panics if the bracket straddles the float (never for a float with < 60 bits).
    fn cmp_pi(m: u128, s: u32, k: u128) -> Ordering {
        let (p, scale) = if m < 1 << 25 {
            (PI_E30, 10u128.pow(30))
        } else {
            (PI_E20, 10u128.pow(20))
        };
        let lhs = m * k * scale;
        let lo = p << s;
        let hi = (p + 1) << s;
        if lhs < lo {
            Ordering::Less
        } else if lhs >= hi {
            Ordering::Greater
        } else {
            panic!("π's decimals do not decide m = {m}, s = {s}")
        }
    }

    /// A positive normal f32 as `(m, s)`, its value `m·2⁻ˢ`.
    fn parts32(v: f32) -> (u128, u32) {
        assert!(
            v.is_normal() && v > 0.0 && v < 4.0,
            "{v} is not in [2⁻¹²⁶, 4)"
        );
        let b = v.to_bits();
        let e = ((b >> 23) & 0xff) as i32 - 127;
        (u128::from((b & 0x7f_ffff) | 0x80_0000), (23 - e) as u32)
    }

    /// A positive normal f64 in [1, 4) as `(m, s)`.
    fn parts64(v: f64) -> (u128, u32) {
        assert!(
            v.is_normal() && (1.0..4.0).contains(&v),
            "{v} is not in [1, 4)"
        );
        let b = v.to_bits();
        let e = ((b >> 52) & 0x7ff) as i32 - 1023;
        (
            u128::from((b & 0xf_ffff_ffff_ffff) | 0x10_0000_0000_0000),
            (52 - e) as u32,
        )
    }

    /// `v` is `fl↓(π/k)`, the largest f32 not above π/k: below it, and the next f32 up above it.
    fn check_toward_zero(v: f32, k: u128, what: &str) {
        let (m, s) = parts32(v);
        let below = cmp_pi(m, s, k) == Ordering::Less;
        let next_above = cmp_pi(m + 1, s, k) == Ordering::Greater;
        assert!(
        below && next_above,
        "{what}: {v} (bits {:#010X}) is not fl↓(π/{k}), the largest f32 not above π/{k} (below: {below}; next \
         above: {next_above})",
        v.to_bits()
    );
    }

    /// `v` is the f64 nearest π/k: π/k lies within half an ulp of it, `(2m − 1)·2⁻⁽ˢ⁺¹⁾ < π/k < (2m + 1)·2⁻⁽ˢ⁺¹⁾`.
    fn check_nearest(v: f64, k: u128, what: &str) {
        let (m, s) = parts64(v);
        let lower = cmp_pi(2 * m - 1, s + 1, k) == Ordering::Less;
        let upper = cmp_pi(2 * m + 1, s + 1, k) == Ordering::Greater;
        assert!(lower && upper, "{what}: {v} is not the f64 nearest π/{k}");
    }

    // ── The f32 images are fl↓ and the f64 images the nearest ───────────────────────────────────────────────────────

    /// The image of π/2 `sigmoid_alpha` carries at a saturated control, `a + (b − a)·σ(x)` with `a = 0` (α_min = 0) and
    /// `σ = 1`, and the generated image of π at `R`.
    fn images<R: kernel::generated::links::LinkReal>(big: R) -> (R, R) {
        (SigmoidAlpha::forward([big])[0], R::PI_IMAGE)
    }

    fn check_f32_images(half_pi: f32, pi: f32) {
        check_toward_zero(half_pi, 2, "the f32 image of π/2");
        check_toward_zero(pi, 1, "the f32 image of π");
        assert_eq!(
            (half_pi.to_bits(), pi.to_bits()),
            (0x3FC9_0FDA, 0x4049_0FDA),
            "the f32 images' bits are not's"
        );
    }

    #[test]
    fn f32_pi_images_toward_zero() {
        let (half_pi, pi) = images(f32::MAX);
        check_f32_images(half_pi, pi);
    }

    negative_control!(
        f32_pi_images_toward_zero,
        "the round-to-nearest f32 images of π/2 and π (0x…0FDB) lie above them and must fail",
        expected = "is not fl↓(π/2)",
        check_f32_images(std::f32::consts::FRAC_PI_2, std::f32::consts::PI)
    );

    fn check_f64_images(half_pi: f64, pi: f64) {
        check_nearest(half_pi, 2, "the f64 image of π/2");
        check_nearest(pi, 1, "the f64 image of π");
        for (v, k) in [(half_pi, 2), (pi, 1)] {
            let (m, s) = parts64(v);
            assert_eq!(
                cmp_pi(m, s, k),
                Ordering::Less,
                "the f64 image of π/{k} is not below it"
            );
        }
    }

    #[test]
    fn f64_pi_images_nearest() {
        let (half_pi, pi) = images(f64::MAX);
        check_f64_images(half_pi, pi);
    }

    negative_control!(
        f64_pi_images_nearest,
        "the f64 one ulp below π is not the nearest and must fail",
        expected = "is not the f64 nearest π/1",
        check_f64_images(
            std::f64::consts::FRAC_PI_2,
            f64::from_bits(std::f64::consts::PI.to_bits() - 1)
        )
    );

    // ── The closed range at the exact bounds ────────────────────────────────────────────────────────────────────────

    /// A bounded codomain, from the docs (dd_decoder §3.2, §3.4: α_min = 0, q_max = 2).
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Range {
        /// `[0, π/k]`.
        ZeroToPiOver(u128),
        /// `[−2, 2]`.
        Q,
    }

    /// One bounded link, behind function pointers so a control can stand in.
    struct Bounded {
        name: &'static str,
        range: Range,
        f32: fn(f32) -> f32,
        f64: fn(f64) -> f64,
    }

    fn bounded<L: Link<1, 1>>(range: Range) -> Bounded {
        Bounded {
            name: L::NAME,
            range,
            f32: |x| L::forward([x])[0],
            f64: |x| L::forward([x])[0],
        }
    }

    /// The six bounded entries of dd_generation_root §3.9: σ, tanh and softsign onto α and q.
    fn all_bounded() -> Vec<Bounded> {
        use Range::{ZeroToPiOver, Q};
        vec![
            bounded::<SigmoidAlpha>(ZeroToPiOver(2)),
            bounded::<SigmoidQ>(Q),
            bounded::<TanhAlpha>(ZeroToPiOver(2)),
            bounded::<TanhQ>(Q),
            bounded::<SoftsignAlpha>(ZeroToPiOver(2)),
            bounded::<SoftsignQ>(Q),
        ]
    }

    /// The controls: saturated (the float's ends, and the onset of saturation for σ and tanh at f32 and f64), and a
    /// sweep of every magnitude from 2⁻²⁰ to 2¹²⁰ in steps of 2^(1/64), each with both signs.
    fn controls(max: f64) -> Vec<f64> {
        let mut x = vec![0.0, max, -max];
        let mut v = 2f64.powi(-20);
        while v < 2f64.powi(120) {
            x.push(v);
            x.push(-v);
            v *= 2f64.powf(1.0 / 64.0);
        }
        for k in 0..=4000 {
            let v = f64::from(k) * 0.01;
            x.push(v);
            x.push(-v);
        }
        x
    }

    /// `y` (a float's value, exactly, in f64) lies in `r` at its exact bounds.
    fn in_range(y: f64, r: Range) -> Result<(), String> {
        if !y.is_finite() {
            return Err(format!("{y} is not finite"));
        }
        match r {
            Range::Q if (-2.0..=2.0).contains(&y) => Ok(()),
            Range::Q => Err(format!("{y} leaves [−q_max, q_max]")),
            Range::ZeroToPiOver(_) if y < 0.0 => Err(format!("{y} is below 0")),
            Range::ZeroToPiOver(_) if y < 1.0 => Ok(()),
            Range::ZeroToPiOver(k) => {
                let (m, s) = parts64(y);
                if cmp_pi(m, s, k) == Ordering::Greater {
                    Err(format!("{y} passes π/{k}, the exact upper bound"))
                } else {
                    Ok(())
                }
            }
        }
    }

    fn check_closed(u: &Bounded) {
        for x in controls(f64::from(f32::MAX)) {
            let y = (u.f32)(x as f32);
            if let Err(e) = in_range(f64::from(y), u.range) {
                panic!("{} at f32 x = {x}: {e} (closed range)", u.name);
            }
        }
        for x in controls(f64::MAX) {
            let y = (u.f64)(x);
            if let Err(e) = in_range(y, u.range) {
                panic!("{} at f64 x = {x}: {e} (closed range)", u.name);
            }
        }
    }

    #[test]
    fn bounded_links_closed_at_exact_bounds() {
        for u in all_bounded() {
            check_closed(&u);
        }
    }

    /// `v` at the float `R`, rounded to nearest.
    #[cfg(feature = "controls")]
    fn lit<R: LinkReal>(v: f64) -> R {
        <R as spirv_std::num_traits::NumCast>::from(v).expect("a float converts")
    }

    /// σ onto β with the round-to-nearest image of π, `fl(π)·σ(x)`, which overshoots π at f32: the broken variant.
    #[cfg(feature = "controls")]
    fn nearest_beta<R: LinkReal>(x: R) -> R {
        let one = R::one();
        lit::<R>(std::f64::consts::PI) * (one / (one + (-x).exp()))
    }

    negative_control!(
    bounded_links_closed_at_exact_bounds,
    "a σ onto [0, π] with the round-to-nearest f32 image of π passes π at f32 saturation and must fail",
    expected = "passes π/1, the exact upper bound",
    check_closed(&Bounded {
        name: "nearest_beta",
        range: Range::ZeroToPiOver(1),
        f32: nearest_beta::<f32>,
        f64: nearest_beta::<f64>,
    })
);

    // ── The ends reached: the lower poles at underflow, q at ±q_max ─────────────────────────────────────────────────

    /// At f32 and f64, a control saturated downwards gives each lower end exactly (α = 0, β = 0, q = −q_max), and one
    /// saturated upwards gives q = +q_max exactly (dd_generation_root §3.9, "The closed range").
    fn check_ends(u: &Bounded) {
        let lo = match u.range {
            Range::Q => -2.0,
            Range::ZeroToPiOver(_) => 0.0,
        };
        for (x, y) in [
            (-f64::from(f32::MAX), f64::from((u.f32)(-f32::MAX))),
            (-f64::MAX, (u.f64)(-f64::MAX)),
        ] {
            assert!(
                y == lo,
                "{} at x = {x} gives {y}: it does not reach its lower end {lo} (ends)",
                u.name
            );
        }
        if u.range == Range::Q {
            for (x, y) in [
                (f64::from(f32::MAX), f64::from((u.f32)(f32::MAX))),
                (f64::MAX, (u.f64)(f64::MAX)),
            ] {
                assert!(
                    y == 2.0,
                    "{} at x = {x} gives {y}: it does not reach q_max (ends)",
                    u.name
                );
            }
        }
    }

    #[test]
    fn bounded_links_reach_their_ends() {
        for u in all_bounded() {
            check_ends(&u);
        }
    }

    /// σ onto q floored away from the lower end: `−q_max + 10⁻³ + (2q_max − 10⁻³)·σ(x)`.
    #[cfg(feature = "controls")]
    fn floored_q<R: kernel::generated::links::LinkReal>(x: R) -> R {
        let one = R::one();
        let two = one + one;
        let gap =
            one / (two * two * two * (two + two + one) * (two + two + one) * (two + two + one));
        -(two) + gap + (two + two - gap) * (one / (one + (-x).exp()))
    }

    negative_control!(
        bounded_links_reach_their_ends,
        "a link onto q that stops short of −q_max must fail",
        expected = "does not reach its lower end",
        check_ends(&Bounded {
            name: "floored_q",
            range: Range::Q,
            f32: floored_q::<f32>,
            f64: floored_q::<f64>,
        })
    );
}
