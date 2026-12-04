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
    let src = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("chart_constants_scan")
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
