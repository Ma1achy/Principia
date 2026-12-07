//! The invariant charts `(L_z, E)` and `(L_z, K)` (`kernel::chart::invariant`; chart_reference §2, §2.1, §5.1, §5.2),
//! each check at the f64 and the f32 instantiation natively:
//! - `invariant_warp_feasible`: no `(u, v)` in `[0,1]²` gives `K* < K_min` under the warp, on both charts: the warp's
//!   targets pass the construction's exact test and the chart's decode is `Feasible`, over random `(u, v)`, warp
//!   parameters and frozen configurations, and over every edge `s ∈ {0, 1}` on a fine grid of `t`, where a rounded
//!   `√(2K)` above the exact root would put `L_z² > 2K` (chart_reference §5.2, "Feasibility").
//! - `invariant_warp_formula`: `K(t) = K_max·t^γ_K`, `L_max(t)` the largest float with `L_max² ≤ 2K` within the steps
//!   it takes from the rounded root, `L_z(s, t) = (2s − 1)·L_max(t)`; `E(t) = U + K(t)` on `(L_z, E)`.
//! - `invariant_chart_decode_targets`: the chart's decode is the shared decoder with the construction on the decoded
//!   masses and configuration, under the expansion seed `w = r/√I`, bit for bit, and its
//!   descriptor the decoded IC's; it meets
//!   `Σpᵢ = 0`, `L_z(p) = L_z` and `K(p) = K*` within the proposed tolerances below over random `(u, v)`, near
//!   `K* → K_min` included; the two charts decode alike (chart_reference §5.2).
//! - `invariant_chart_validate`: `Valid` on `[0,1]²` and above it; `t < 0` and `s ∉ [0, 1]` projected onto the
//!   feasible region, naming each chart's constraint; a non-finite coordinate rejected (chart_reference §5.1).
//! - `invariant_chart_forbids_energy_normalisation`: both charts set the flag and carry their names into the dump
//!   header (chart_reference §0.6, §5.1).
//! - `invariant_chart_stage`: the uniform round-trips the chart; the decode stage's compute entry points for both
//!   charts, called natively, write each sample's decode, the chart's own, and nothing past the last.
//!
//! **Domain** (pitfalls §10): the decode alone, its inputs held fixed; no trajectory.

mod decode_support;

use decode_support::*;
use kernel::chart::invariant::{self, warp, Invariant, Targets, WarpReal};
use kernel::chart::{
    write_dump_header, Chart, ChartDecode, Constraint, InvariantLE, InvariantLK, ValidationResult,
};
use kernel::decode::invariant::{construct_expansion, infeasible, Outcome};
use kernel::decode::{config, mass, Decoded};
use kernel::generated::links::*;
use kernel::stage::decode::{
    descriptor_words, flags, ic_words, invariant_le_defaults, invariant_lk_defaults,
    read_descriptor, read_ic, sample, untag, DecodeMode, DecodeUniforms, DecodeVariant,
    InvariantLEDefaults, InvariantLKDefaults, UniformChart,
};
use proptest::prelude::*;
use spirv_std::glam::UVec3;
use validation::decode_f32_eps::SplitMix;
use validation::{negative_control, prop, GAMMA_K, K_MAX};

/// `|Σpᵢ|` in units of `eps·Σ|pᵢ|`, at most (proposed; as `invariant_construction.rs`'s).
const TOL_P: f64 = 4.0;
/// `|L_z(p) − L_z|` in units of `eps·(|L_z| + √(2K*))`, at most (proposed).
const TOL_L: f64 = 4.0;
/// `|K(p) − K*|` in units of `eps·K*`, at most (proposed).
const TOL_K: f64 = 8.0;

/// A precision under test.
trait Q: P + WarpReal {
    const LABEL: &'static str;
    /// The next float above a positive finite `self`.
    fn up(self) -> Self;
}

impl Q for f64 {
    const LABEL: &'static str = "f64";
    fn up(self) -> Self {
        f64::from_bits(self.to_bits() + 1)
    }
}

impl Q for f32 {
    const LABEL: &'static str = "f32";
    fn up(self) -> Self {
        f32::from_bits(self.to_bits() + 1)
    }
}

/// The frozen configurations the checks run at: the golden IC's (`z = 0`, the seed rule's `z_α = 0`), unequal masses
/// (PIT-9), a hierarchical triple and a wide inner pair, each `(z_α, z_β, z_μ₁, z_μ₂)`.
const FROZEN: [[f64; 4]; 6] = [
    [0.0, 0.0, 0.0, 0.0],
    [0.3, -0.5, 0.7, -0.4],
    [1.8, 0.4, -1.0, 1.2],
    [-1.5, 1.0, 0.2, 0.9],
    [-0.25, -1.75, 1.5, 1.5],
    [-1e-30, 0.6, -2.0, 0.1],
];

/// The chart parameters `(z_α, z_β, z_μ₁, z_μ₂)` under `(K_max, γ_K)`, at `R`.
fn inv<R: Q>(z: [f64; 4], k_max: f64, gamma_k: f64) -> Invariant<R> {
    Invariant {
        z_cfg: [R::of(z[0]), R::of(z[1])],
        z_mass: [R::of(z[2]), R::of(z[3])],
        k_max: R::of(k_max),
        gamma_k: R::of(gamma_k),
    }
}

/// The register's proposed warp defaults.
fn defaults() -> (f64, f64) {
    (K_MAX.number(), GAMMA_K.number())
}

/// A warp under check: `(K_max, γ_K, s, t)` to the targets.
type Warp<R> = fn(R, R, R, R) -> Targets<R>;

// ── invariant_warp_feasible ──────────────────────────────────────────────────────────────────────────────────────

/// At `(s, t)` under `(K_max, γ_K)`: the targets `warp` gives pass the exact test `2·I·K* ≥ L_z²`, and both charts'
/// decodes at the frozen `z` are `Feasible` (the charts decode through the kernel's own warp).
fn check_point<R: Q>(warp: Warp<R>, z: [f64; 4], k_max: f64, gamma_k: f64, s: R, t: R) {
    let t_ = warp(R::of(k_max), R::of(gamma_k), s, t);
    assert!(
        !infeasible(R::one(), t_.k, t_.lz),
        "infeasible under the warp at (s, t) = ({:e}, {:e}), K_max = {k_max}, γ_K = {gamma_k} ({}): K* = {:e}, \
         L_z = {:e}",
        s.f(),
        t.f(),
        R::LABEL,
        t_.k.f(),
        t_.lz.f()
    );
    let c = inv::<R>(z, k_max, gamma_k);
    for (name, outcome) in [
        (
            "InvariantLE",
            invariant::decode::<Defaults, R, _>(&InvariantLE(c), s, t).1,
        ),
        (
            "InvariantLK",
            invariant::decode::<Defaults, R, _>(&InvariantLK(c), s, t).1,
        ),
    ] {
        assert_eq!(
            outcome,
            Outcome::Feasible,
            "{name}'s decode at (s, t) = ({:e}, {:e}) is not feasible ({})",
            s.f(),
            t.f(),
            R::LABEL
        );
    }
}

/// `n` values of `t` on `[0, 1]`: the evenly spaced grid `j/(n − 1)` and the floats next to 0 and 1.
fn ts<R: Q>(n: u32) -> Vec<R> {
    let mut out: Vec<R> = (0..n)
        .map(|j| R::of(f64::from(j) / f64::from(n - 1)))
        .collect();
    let tiny = R::of(f64::from(f32::MIN_POSITIVE));
    out.extend([R::zero(), tiny, R::one(), R::one() - R::of(R::eps() / 2.0)]);
    out
}

/// The warp over its whole domain at `R`: random `(u, v)`, `(K_max, γ_K)` and frozen `z`, and both edges `s ∈ {0, 1}`
/// on a fine grid of `t`, at the defaults and at a spread of parameters.
fn check_feasible<R: Q>(warp: Warp<R>) {
    let (k0, g0) = defaults();
    let params = [
        (k0, g0),
        (1.0, 1.0),
        (0.37, 1.0),
        (40.0, 1.5),
        (1e-3, 3.25),
        (7.5, 8.0),
    ];
    for &(k_max, gamma_k) in &params {
        for t in ts::<R>(1 << 12) {
            for s in [R::zero(), R::one()] {
                check_point::<R>(warp, FROZEN[1], k_max, gamma_k, s, t);
            }
        }
    }
    let strategy = (
        0.0f64..=1.0,
        0.0f64..=1.0,
        prop_oneof![Just(k0), 1e-4f64..=1e3],
        prop_oneof![Just(g0), Just(1.0), 1.0f64..=8.0],
        0usize..FROZEN.len(),
        any::<bool>(),
    );
    prop::run(&strategy, |(u, v, k_max, gamma_k, z, edge)| {
        let s = if edge { u.round() } else { u };
        check_point::<R>(warp, FROZEN[z], k_max, gamma_k, R::of(s), R::of(v));
        Ok(())
    });
}

#[test]
fn invariant_warp_feasible() {
    check_feasible::<f64>(warp::<f64>);
    check_feasible::<f32>(warp::<f32>);
}

/// §2.1's warp with the rounded root unchecked, `L_max = √(2K)`: at an edge `s ∈ {0, 1}` a root rounded up gives
/// `L_z² > 2K`.
#[cfg(feature = "controls")]
fn rounded_root<R: Q>(k_max: R, gamma_k: R, s: R, t: R) -> Targets<R> {
    let k = k_max * t.powf(gamma_k);
    let l_max = (k + k).sqrt();
    Targets {
        k,
        l_max,
        lz: (s + s - R::one()) * l_max,
    }
}

negative_control!(
    invariant_warp_feasible,
    "a warp whose L_max is the rounded √(2K), unchecked, is infeasible at an edge",
    expected = "infeasible under the warp",
    check_feasible::<f32>(rounded_root::<f32>)
);

// ── invariant_warp_formula ───────────────────────────────────────────────────────────────────────────────────────

/// `warp` at `R` is §2.1's: `K = K_max·t^γ_K` as written; `L_max` within four floats below the rounded root, with
/// `L_max² ≤ 2K` exactly and the next float up past it unless it is the rounded root itself; `L_z = (2s − 1)·L_max`;
/// and `E(t) = U + K(t)` on `(L_z, E)`.
fn check_formula<R: Q>(warp: Warp<R>) {
    let (k0, g0) = defaults();
    let mut g = SplitMix::new(7);
    let mut unit = || R::of((g.next_u64() >> 11) as f64 / (1u64 << 53) as f64);
    for (k_max, gamma_k) in [(k0, g0), (1.0, 1.0), (40.0, 1.5)] {
        let (km, gk) = (R::of(k_max), R::of(gamma_k));
        for _ in 0..4096 {
            let (s, t) = (unit(), unit());
            let got = warp(km, gk, s, t);
            let ctx = format!(
                "at (s, t) = ({:e}, {:e}), K_max = {k_max}, γ_K = {gamma_k} ({})",
                s.f(),
                t.f(),
                R::LABEL
            );
            assert_eq!(got.k, km * t.power(gk), "K(t) is not K_max·t^γ_K {ctx}");
            let root = (got.k + got.k).sqrt();
            assert!(
                got.l_max <= root && R::ulps(got.l_max, root) <= 4,
                "L_max {:e} is not within four floats below √(2K) {:e} {ctx}",
                got.l_max.f(),
                root.f()
            );
            assert!(!infeasible(R::one(), got.k, got.l_max), "L_max² > 2K {ctx}");
            if got.l_max != root {
                assert!(
                    infeasible(R::one(), got.k, got.l_max.up()),
                    "L_max {:e} is stepped below a feasible float {ctx}",
                    got.l_max.f()
                );
            }
            assert_eq!(
                got.lz,
                (s + s - R::one()) * got.l_max,
                "L_z is not (2s − 1)·L_max {ctx}"
            );
            let le = InvariantLE(inv::<R>(FROZEN[0], k_max, gamma_k));
            let u = R::of(-0.25);
            assert_eq!(le.energy(u, t), u + got.k, "E(t) is not U + K(t) {ctx}");
        }
    }
}

#[test]
fn invariant_warp_formula() {
    check_formula::<f64>(warp::<f64>);
    check_formula::<f32>(warp::<f32>);
}

/// A warp with `K` linear in `t`, `γ_K` ignored.
#[cfg(feature = "controls")]
fn linear<R: Q>(k_max: R, _gamma_k: R, s: R, t: R) -> Targets<R> {
    warp(k_max, R::one(), s, t)
}

negative_control!(
    invariant_warp_formula,
    "a warp ignoring γ_K is not K_max·t^γ_K",
    expected = "K(t) is not K_max·t^γ_K",
    check_formula::<f64>(linear::<f64>)
);

// ── invariant_chart_decode_targets (chart_reference §5.2) ────────────────────────────────────────────────────────

/// A chart decode under check: the chart, `(u, v)`, to the decode and the construction's outcome.
type ChartDecodeFn<R> = fn(&InvariantLE<R>, R, R) -> (Decoded<R>, Outcome);

/// The kernel's.
fn kernel_decode<R: Q>(c: &InvariantLE<R>, u: R, v: R) -> (Decoded<R>, Outcome) {
    invariant::decode::<Defaults, R, _>(c, u, v)
}

/// The residuals of a decode's momenta against `(L_z, K*)`, each in its unit: `(Σp, L_z, K)`.
fn residuals<R: Q>(d: &Decoded<R>, lz: R, k: R) -> [f64; 3] {
    let m = d.ic.m.map(|x| x.f());
    let r = d.ic.r.map(|v| v.map(|x| x.f()));
    let p = d.ic.p.map(|v| v.map(|x| x.f()));
    let (lz, k) = (lz.f(), k.f());
    let sum = [p[0][0] + p[1][0] + p[2][0], p[0][1] + p[1][1] + p[2][1]];
    let size: f64 = p.iter().map(|v| v[0].abs() + v[1].abs()).sum();
    let l: f64 = (0..3).map(|i| r[i][0] * p[i][1] - r[i][1] * p[i][0]).sum();
    let kin: f64 = (0..3)
        .map(|i| (p[i][0] * p[i][0] + p[i][1] * p[i][1]) / (2.0 * m[i]))
        .sum();
    let over = |d: f64, scale: f64| {
        if d == 0.0 {
            0.0
        } else {
            d / (R::eps() * scale)
        }
    };
    [
        over(sum[0].abs() + sum[1].abs(), size),
        over((l - lz).abs(), lz.abs() + (2.0 * k).sqrt()),
        over((kin - k).abs(), k),
    ]
}

/// The decode at `(u, v)` of the `(L_z, E)` chart at frozen `z`: the shared blocks and the construction under the seed
/// in force (the expansion `w = r/√I`), bit for bit; `(L_z, K)` the same; and the targets met within the tolerances.
fn check_decode_point<R: Q>(decode: ChartDecodeFn<R>, z: [f64; 4], u: R, v: R, worst: &Worst) {
    let (k0, g0) = defaults();
    let c = inv::<R>(z, k0, g0);
    let (got, outcome) = decode(&InvariantLE(c), u, v);
    let t = c.targets(u, v);
    let masses = mass::decode::<Defaults, R>(c.z_mass);
    let cfg = config::decode::<Defaults, R>(c.z_cfg, &masses);
    let want = construct_expansion(&masses, &cfg, t.lz, t.k);
    let ctx = format!(
        "at (u, v) = ({:e}, {:e}), z = {z:?} ({})",
        u.f(),
        v.f(),
        R::LABEL
    );
    assert_eq!(
        (got.ic.p, outcome),
        (want.p, want.outcome),
        "the chart's decode is not the construction under the expansion seed {ctx}"
    );
    assert_eq!(
        (got.masses, got.config, got.ic.m, got.ic.r),
        (masses, cfg, masses.m, cfg.r),
        "the chart's mass and configuration are not the shared blocks' {ctx}"
    );
    check_jacobi(&got, &ctx);
    assert_eq!(
        got.descriptor,
        kernel::decode::descriptor::describe_decoded(&got.ic, &got.config),
        "the descriptor is not the decoded IC's, its rho_angle the configuration's (R-628) {ctx}"
    );
    let lk = invariant::decode::<Defaults, R, _>(&InvariantLK(c), u, v);
    assert_eq!(lk.0, got, "(L_z, K) and (L_z, E) decode differently {ctx}");
    assert_eq!(
        InvariantLE(c).decode_at::<Defaults, R>(u, v),
        got,
        "ChartDecode is not the chart's decode {ctx}"
    );
    let [rp, rl, rk] = residuals(&got, t.lz, t.k);
    worst.see(&format!("{} Σp", R::LABEL), rp);
    worst.see(&format!("{} L_z", R::LABEL), rl);
    worst.see(&format!("{} K", R::LABEL), rk);
    assert!(rp <= TOL_P, "Σp is {rp} eps of Σ|p| {ctx}");
    assert!(rl <= TOL_L, "L_z(p) misses L_z by {rl} eps {ctx}");
    assert!(rk <= TOL_K, "K(p) misses K* by {rk} eps {ctx}");
}

/// The momentum block's record of the construction: its particle momenta are the IC's, `p_λ = p₂` and `q = (p_ρ,
/// p_λ)` exactly, and §0.3's map takes `(p_ρ, p_λ)` back to `p` within rounding.
fn check_jacobi<R: Q>(d: &Decoded<R>, ctx: &str) {
    let mo = &d.momentum;
    assert_eq!(mo.p, d.ic.p, "the momentum block's p is not the IC's {ctx}");
    assert_eq!(mo.p_lambda, d.ic.p[2], "p_λ is not p₂ {ctx}");
    assert_eq!(
        mo.q,
        [mo.p_rho[0], mo.p_rho[1], mo.p_lambda[0], mo.p_lambda[1]],
        "q is not (p_ρ, p_λ) {ctx}"
    );
    let back = kernel::decode::momentum::to_particles(&d.masses, mo.p_rho, mo.p_lambda);
    let size: f64 = d.ic.p.iter().flatten().map(|x| x.f().abs()).sum();
    for (b, p) in back.iter().flatten().zip(d.ic.p.iter().flatten()) {
        assert!(
            (b.f() - p.f()).abs() <= 4.0 * R::eps() * size.max(f64::MIN_POSITIVE),
            "(p_ρ, p_λ) do not map back to p: {:e} for {:e} {ctx}",
            b.f(),
            p.f()
        );
    }
}

fn check_decode<R: Q>(decode: ChartDecodeFn<R>, worst: &Worst) {
    for z in FROZEN {
        for s in [0.0, 1e-6, 0.25, 0.5, 0.75, 1.0 - 1e-6, 1.0] {
            for t in [0.0, 1e-3, 0.1, 0.5, 0.9, 1.0] {
                check_decode_point(decode, z, R::of(s), R::of(t), worst);
            }
        }
    }
    let strategy = (0.0f64..=1.0, 0.0f64..=1.0, 0usize..FROZEN.len());
    prop::run(&strategy, |(u, v, z)| {
        check_decode_point(decode, FROZEN[z], R::of(u), R::of(v), worst);
        Ok(())
    });
}

#[test]
fn invariant_chart_decode_targets() {
    let worst = Worst::default();
    check_decode::<f64>(kernel_decode::<f64>, &worst);
    check_decode::<f32>(kernel_decode::<f32>, &worst);
    worst.print("invariant_chart_decode_targets");
}

/// A decode whose construction runs on the second sheet: not the chart's own construction.
#[cfg(feature = "controls")]
fn other_sheet<R: Q>(c: &InvariantLE<R>, u: R, v: R) -> (Decoded<R>, Outcome) {
    let (mut d, outcome) = kernel_decode(c, u, v);
    let t = c.0.targets(u, v);
    d.ic.p = kernel::decode::invariant::construct_expansion_on(
        &d.masses,
        &d.config,
        t.lz,
        t.k,
        kernel::decode::invariant::Sheet::Two,
    )
    .p;
    (d, outcome)
}

negative_control!(
    invariant_chart_decode_targets,
    "a decode on the second sheet is not the chart's construction",
    expected = "is not the construction under the expansion seed",
    check_decode::<f64>(other_sheet::<f64>, &Worst::default())
);

// ── invariant_chart_validate ─────────────────────────────────────────────────────────────────────────────────────

/// A chart's `validate` under check.
type Validate = fn(&dyn Fn(f64, f64) -> ValidationResult, f64, f64) -> ValidationResult;

/// The chart's own `validate`.
fn own(v: &dyn Fn(f64, f64) -> ValidationResult, x: f64, y: f64) -> ValidationResult {
    v(x, y)
}

/// `validate` of a chart whose constraints are `low` (for `t < 0`) and `wide` (for `s ∉ [0, 1]`).
fn check_validate(
    validate: Validate,
    chart: &dyn Fn(f64, f64) -> ValidationResult,
    low: Constraint,
    wide: Constraint,
) {
    let v = |x: f64, y: f64| validate(chart, x, y);
    for s in [0.0, 1e-300, 0.3, 0.5, 1.0 - 1e-16, 1.0] {
        for t in [0.0, 1e-300, 0.4, 1.0, 1.5, 1e30] {
            assert_eq!(v(s, t), ValidationResult::Valid, "({s}, {t}) is not valid");
        }
    }
    for (s, t, want_s) in [
        (-0.1, 0.5, 0.0),
        (1.5, 0.5, 1.0),
        (1.0 + f64::EPSILON, 0.5, 1.0),
        (-1e-300, 0.0, 0.0),
        (1e30, 2.0, 1.0),
    ] {
        assert_eq!(
            v(s, t),
            ValidationResult::Project {
                u: want_s,
                v: t,
                failed: wide
            },
            "({s}, {t}): |L_z| > L_max is not projected onto the parabola"
        );
    }
    for (s, t, want_s) in [
        (0.4, -1e-300, 0.4),
        (0.4, -0.5, 0.4),
        (-2.0, -1.0, 0.0),
        (3.0, -1.0, 1.0),
    ] {
        assert_eq!(
            v(s, t),
            ValidationResult::Project {
                u: want_s,
                v: 0.0,
                failed: low
            },
            "({s}, {t}): t < 0 is not projected onto the apex"
        );
    }
    for (s, t, failed) in [
        (f64::NAN, 0.5, wide),
        (f64::INFINITY, 0.5, wide),
        (0.5, f64::NAN, low),
        (0.5, f64::NEG_INFINITY, low),
        (0.5, f64::INFINITY, low),
        (f64::NAN, f64::NAN, low),
    ] {
        assert_eq!(
            v(s, t),
            ValidationResult::Reject { failed },
            "({s}, {t}): a non-finite coordinate is not rejected"
        );
    }
}

fn check_validate_both(validate: Validate) {
    let (k0, g0) = defaults();
    let c = inv::<f64>(FROZEN[1], k0, g0);
    check_validate(
        validate,
        &|x, y| InvariantLE(c).validate(x, y),
        Constraint::LzEParabola,
        Constraint::LzEParabola,
    );
    check_validate(
        validate,
        &|x, y| InvariantLK(c).validate(x, y),
        Constraint::KNonNegative,
        Constraint::KAboveLzBound,
    );
}

#[test]
fn invariant_chart_validate() {
    check_validate_both(own);
}

/// A `validate` that projects `t > 1` down to the top edge, as if the axis's bound were a constraint.
#[cfg(feature = "controls")]
fn top_clamped(v: &dyn Fn(f64, f64) -> ValidationResult, x: f64, y: f64) -> ValidationResult {
    if y > 1.0 && y.is_finite() && (0.0..=1.0).contains(&x) {
        ValidationResult::Project {
            u: x,
            v: 1.0,
            failed: Constraint::LzEParabola,
        }
    } else {
        v(x, y)
    }
}

negative_control!(
    invariant_chart_validate,
    "a validate refusing the feasible t > 1 side fails",
    expected = "is not valid",
    check_validate_both(top_clamped)
);

// ── invariant_chart_forbids_energy_normalisation (chart_reference §0.6) ──────────────────────────────────────────

/// Each chart's flag, name and dump header, as `(flag, name, header)`.
fn check_flags(charts: &[(bool, &str, String)]) {
    for (want, (flag, name, header)) in ["InvariantLE", "InvariantLK"].iter().zip(charts) {
        assert!(*flag, "{name} does not forbid energy normalisation");
        assert_eq!(name, want, "the chart's name");
        assert_eq!(header, &format!("chart: {want}\n"), "{want}'s dump header");
    }
}

fn header<C: Chart>(c: &C) -> String {
    let mut s = String::new();
    write_dump_header(&mut s, c).expect("the header writes");
    s
}

#[test]
fn invariant_chart_forbids_energy_normalisation() {
    let c = inv::<f32>(FROZEN[0], 1.0, 2.0);
    let (le, lk) = (InvariantLE(c), InvariantLK(c));
    check_flags(&[
        (le.forbids_energy_normalisation(), le.name(), header(&le)),
        (lk.forbids_energy_normalisation(), lk.name(), header(&lk)),
    ]);
}

negative_control!(
    invariant_chart_forbids_energy_normalisation,
    "the latent chart's flag, false, in the (L_z, K) chart's place fails",
    expected = "does not forbid energy normalisation",
    {
        let c = inv::<f32>(FROZEN[0], 1.0, 2.0);
        let le = InvariantLE(c);
        let latent = kernel::chart::Latent::<f32> {
            z0: [0.0; 8],
            q1: [0.0; 8],
            q2: [0.0; 8],
        };
        check_flags(&[
            (le.forbids_energy_normalisation(), le.name(), header(&le)),
            (
                latent.forbids_energy_normalisation(),
                "InvariantLK",
                "chart: InvariantLK\n".to_owned(),
            ),
        ])
    }
);

// ── invariant_chart_stage ────────────────────────────────────────────────────────────────────────────────────────

/// A decode stage compute entry point, called natively.
type Entry = fn(UVec3, &DecodeUniforms, &[f32], &mut [u32], &mut [u32], &mut [u32]);

/// Runs `entry` natively over `uv`, three invocations past the last sample among them, with `chart`'s uniform, and checks each sample against the stage's `sample` for the
/// chart `V::Chart`, and the uniform's round trip.
fn check_stage<V: DecodeVariant>(entry: Entry, chart: V::Chart)
where
    V::Chart: PartialEq + core::fmt::Debug,
{
    let rows = chart.uniform();
    assert_eq!(
        V::Chart::from_uniform(&rows),
        chart,
        "the uniform does not round-trip the chart"
    );
    let uv: Vec<f32> = [
        [0.0, 0.0],
        [1.0, 1.0],
        [0.0, 0.7],
        [1.0, 0.3],
        [0.25, 0.9],
        [0.5, 0.5],
    ]
    .into_iter()
    .flatten()
    .collect();
    let n = uv.len() / 2;
    let uniforms = DecodeUniforms {
        chart: rows,
        flags: [flags(DecodeMode::Full), 0, 0, 0].into(),
        energy: Default::default(),
    };
    let mut ic = vec![0; n * ic_words()];
    let mut tags = vec![u32::MAX; n];
    let mut descriptors = vec![0; n * descriptor_words()];
    for i in 0..n as u32 + 3 {
        entry(
            UVec3::new(i, 0, 0),
            &uniforms,
            &uv,
            &mut ic,
            &mut tags,
            &mut descriptors,
        );
    }
    for i in 0..n {
        let want = sample::<V::Chart, V::Links, f32>(&chart, uv[2 * i], uv[2 * i + 1]);
        let got = (
            read_ic(&ic, i),
            untag(tags[i]),
            read_descriptor(&descriptors, i),
        );
        assert!(
            got.0 == want.ic && got.1 == Ok(want.degenerate) && got.2 == want.descriptor,
            "sample {i}: the entry point's decode is not the chart's"
        );
    }
}

/// A chart of the defaults at the frozen `z`, as the kernel holds it.
fn stage_chart(z: [f64; 4]) -> Invariant<f32> {
    let (k0, g0) = defaults();
    inv::<f32>(z, k0, g0)
}

#[test]
fn invariant_chart_stage() {
    for z in FROZEN {
        check_stage::<InvariantLEDefaults>(invariant_le_defaults, InvariantLE(stage_chart(z)));
        check_stage::<InvariantLKDefaults>(invariant_lk_defaults, InvariantLK(stage_chart(z)));
    }
    assert_eq!(
        InvariantLEDefaults::ENTRY,
        "stage_decode_invariant_le_defaults"
    );
    assert_eq!(
        InvariantLKDefaults::ENTRY,
        "stage_decode_invariant_lk_defaults"
    );
}

negative_control!(
    invariant_chart_stage,
    "the latent chart's entry point on the (L_z, E) uniform is not the chart's decode",
    expected = "the entry point's decode is not the chart's",
    check_stage::<InvariantLEDefaults>(
        kernel::stage::decode::latent_defaults,
        InvariantLE(stage_chart(FROZEN[1]))
    )
);

/// The invariant charts' warp, written from the requirements (chart_reference §2, §2.1, §2.2, §5.2), not
/// from the implementation. Each check runs at the f64 and the f32 instantiation of the one source, natively.
/// - `warp_follows_section_2_1` (f64), `warp_follows_section_2_1_f32`: the targets are §2.1's warp, `K(t) = K_max·t^γ_K`, `L_max(t) = √(2·I·K(t))`
///   (`I = 1` on the canonical-frame decode, §2.2), `L_z(s, t) = (2s − 1)·L_max(t)`, and on `(L_z, E)` the axis is
///   `E(t) = U + K(t)`, against an independent f64 transcription; over random `K_max > 0`, `γ_K ≥ 1` (non-integer
///   included) and `(s, t) ∈ [0,1]²`.
/// - `warp_feasible_lz_e`, `warp_feasible_lz_k`: the feasibility property (chart_reference §5.2): no
///   `(u, v) ∈ [0,1]²` produces `K* < K_min`, on both charts, over random frozen configurations and masses, `K_max`,
///   `γ_K`, with the square's edges and corners drawn on purpose. Checked twice: the construction's own outcome through
///   the chart's decode is never `Infeasible`, and `2·K* ≥ L_z²` holds exactly, decided here without rounding (an f32
///   product is exact in f64; an f64 square is split error-free by `fma`). The chart fixes geometry and mass (§2):
///   every pixel's masses and positions equal, bit for bit, those of the chart's centre pixel.
/// - `warp_reaches_the_parabola`: the warp maps the square *onto* the feasible interior (§2.1): the edge
///   columns `s ∈ {0, 1}` lie on the parabola `|L_z| = √(2K)` to rounding, the centre column on `L_z = 0`, and the row
///   `t = 0` at the apex `(L_z, K) = (0, 0)`, the rest start; just past `s = 1` the decode is infeasible (§2.1:
///   `|2s − 1| > 1` gives `K* < K_min`), so the square's edge is the parabola, not inside it.
/// - `flags`: both invariant charts declare `forbids_energy_normalisation`, and the latent chart does not
///   (§0.6, §5.1).
///
/// **Tolerances**: the exact feasibility test has none (§2.2, "no rounding at the decision"). The warp's transcription
/// is compared within a few `eps` of the instantiation, the rounding of the few operations §2.1 writes (a `powf`, a
/// product, a square root), not a value picked to pass: `K` to `8·eps·K`, `L_max` to `8·eps·√(2K)`, `L_z` to
/// `8·eps·L_max`; the edge column's reach to `16·eps·√(2K)`.
///
/// **Domain** (pitfalls §10): the stateless decode, its inputs held fixed; no trajectory.
///
/// Each test has a registered negative control naming the panic it expects.
mod invariant_warp {
    use std::fmt::Debug;

    use kernel::chart::invariant::{self, Invariant, Targets, WarpReal};
    use kernel::chart::{Chart, InvariantLE, InvariantLK, Latent, ValidationResult};
    use kernel::decode::invariant::Outcome;
    use kernel::decode::{self as dec, Decoded};
    use kernel::generated::links::{Defaults, LinkReal};
    use kernel::payload::PayloadReal;
    use proptest::prelude::*;
    use validation::negative_control;
    use validation::prop;

    // ── Precisions ──────────────────────────────────────────────────────────────────────────────────────────────────

    /// An instantiation under test.
    trait Q: WarpReal + LinkReal + PayloadReal + Copy + Debug + PartialOrd {
        const EPS: f64;
        const LABEL: &'static str;
        fn f(self) -> f64;
        fn of(x: f64) -> Self;
        /// Whether `2·k ≥ l²` holds exactly.
        fn exactly_feasible(k: Self, l: Self) -> bool;
    }

    impl Q for f64 {
        const EPS: f64 = f64::EPSILON;
        const LABEL: &'static str = "f64";
        fn f(self) -> f64 {
            self
        }
        fn of(x: f64) -> Self {
            x
        }
        fn exactly_feasible(k: f64, l: f64) -> bool {
            // l² = hi + lo exactly (fma split), 2k exact. Far from hi the comparison is decided by hi alone (|lo| is at
            // most half an ulp of hi); within a factor 2 of it, 2k − hi is exact (Sterbenz) and is compared with lo.
            let hi = l * l;
            let lo = l.mul_add(l, -hi);
            let two_k = k + k;
            if two_k >= hi + hi {
                true
            } else if two_k + two_k <= hi {
                false
            } else {
                two_k - hi >= lo
            }
        }
    }

    impl Q for f32 {
        const EPS: f64 = f32::EPSILON as f64;
        const LABEL: &'static str = "f32";
        fn f(self) -> f64 {
            f64::from(self)
        }
        fn of(x: f64) -> Self {
            x as f32
        }
        fn exactly_feasible(k: f32, l: f32) -> bool {
            let l = f64::from(l);
            2.0 * f64::from(k) >= l * l
        }
    }

    // ── The charts ──────────────────────────────────────────────────────────────────────────────────────────────────

    fn inv<R: Q>(z: [f64; 4], k_max: f64, gamma_k: f64) -> Invariant<R> {
        Invariant {
            z_cfg: [R::of(z[0]), R::of(z[1])],
            z_mass: [R::of(z[2]), R::of(z[3])],
            k_max: R::of(k_max),
            gamma_k: R::of(gamma_k),
        }
    }

    /// A chart's decode at `(u, v)` and the construction's outcome.
    type Decode<R> = fn(&Invariant<R>, R, R) -> (Decoded<R>, Outcome);

    fn decode_le<R: Q>(c: &Invariant<R>, u: R, v: R) -> (Decoded<R>, Outcome) {
        invariant::decode::<Defaults, R, _>(&InvariantLE(*c), u, v)
    }

    fn decode_lk<R: Q>(c: &Invariant<R>, u: R, v: R) -> (Decoded<R>, Outcome) {
        invariant::decode::<Defaults, R, _>(&InvariantLK(*c), u, v)
    }

    /// The targets at `(s, t)`, as the chart computes them.
    type Warp<R> = fn(&Invariant<R>, R, R) -> Targets<R>;

    fn chart_warp<R: Q>(c: &Invariant<R>, s: R, t: R) -> Targets<R> {
        c.targets(s, t)
    }

    // ── warp_follows_section_2_1 ────────────────────────────────────────────────────────────────────────────

    /// §2.1 transcribed at f64 from the instantiation's own parameters: `(K, L_max, L_z)`.
    fn section_2_1(k_max: f64, gamma_k: f64, s: f64, t: f64) -> [f64; 3] {
        let k = k_max * t.powf(gamma_k);
        let l_max = (2.0 * 1.0 * k).sqrt();
        [k, l_max, (2.0 * s - 1.0) * l_max]
    }

    fn check_section_2_1<R: Q>(warp: Warp<R>, k_max: f64, gamma_k: f64, s: f64, t: f64) {
        let c = inv::<R>([0.0; 4], k_max, gamma_k);
        let (s, t) = (R::of(s), R::of(t));
        let got = warp(&c, s, t);
        let [k, l_max, lz] = section_2_1(c.k_max.f(), c.gamma_k.f(), s.f(), t.f());
        let e = R::EPS;
        let ctx = format!(
            "{}: K_max = {k_max}, γ_K = {gamma_k}, (s, t) = ({:?}, {:?})",
            R::LABEL,
            s,
            t
        );
        assert!(
            (got.k.f() - k).abs() <= 8.0 * e * k,
            "K(t) is not K_max·t^γ_K: {:?} against {k}; {ctx}",
            got.k
        );
        assert!(
            (got.l_max.f() - l_max).abs() <= 8.0 * e * l_max,
            "L_max(t) is not √(2·I·K(t)): {:?} against {l_max}; {ctx}",
            got.l_max
        );
        assert!(
            (got.lz.f() - lz).abs() <= 8.0 * e * l_max,
            "L_z(s, t) is not (2s − 1)·L_max(t): {:?} against {lz}; {ctx}",
            got.lz
        );
        // The (L_z, E) chart's vertical axis is E(t) = U + K(t), U the frozen configuration's potential.
        for u_pot in [-0.192, -1.5, 0.0] {
            let want = u_pot + k;
            let got_e = InvariantLE(c).energy(R::of(u_pot), t).f();
            assert!(
                (got_e - want).abs() <= 8.0 * e * (u_pot.abs() + k).max(e),
                "E(t) is not U + K(t): {got_e} against {want} at U = {u_pot}; {ctx}"
            );
        }
    }

    fn check_follows<R: Q>(warp: Warp<R>) {
        let strategy = (0.01f64..10.0, 1.0f64..4.0, 0.0f64..=1.0, 0.0f64..=1.0);
        prop::run(&strategy, |(k_max, gamma_k, s, t)| {
            check_section_2_1::<R>(warp, k_max, gamma_k, s, t);
            Ok(())
        });
        for (k_max, gamma_k) in [(1.0, 1.0), (1.0, 2.0), (0.37, 2.5), (5.0, 3.0)] {
            for s in [0.0, 0.25, 0.5, 1.0] {
                for t in [0.0, 1e-3, 0.5, 1.0] {
                    check_section_2_1::<R>(warp, k_max, gamma_k, s, t);
                }
            }
        }
    }

    #[test]
    fn warp_follows_section_2_1() {
        check_follows::<f64>(chart_warp::<f64>);
    }

    #[test]
    fn warp_follows_section_2_1_f32() {
        check_follows::<f32>(chart_warp::<f32>);
    }

    /// A warp with `K = K_max·t^(1/γ_K)`: the exponent inverted.
    #[cfg(feature = "controls")]
    fn inverted_exponent<R: Q>(c: &Invariant<R>, s: R, t: R) -> Targets<R> {
        let flipped = Invariant {
            gamma_k: R::of(1.0 / c.gamma_k.f()),
            ..*c
        };
        flipped.targets(s, t)
    }

    negative_control!(
        warp_follows_section_2_1,
        "A warp whose exponent is inverted is not §2.1's",
        expected = "K(t) is not K_max·t^γ_K",
        check_follows::<f64>(inverted_exponent::<f64>)
    );

    /// A warp whose `L_z` axis spans `(2s − 1)·L_max/2`: half the parabola's width.
    #[cfg(feature = "controls")]
    fn half_width<R: Q>(c: &Invariant<R>, s: R, t: R) -> Targets<R> {
        let w = c.targets(s, t);
        Targets {
            lz: R::of(w.lz.f() / 2.0),
            ..w
        }
    }

    negative_control!(
        warp_follows_section_2_1_f32,
        "A warp whose L_z spans half the parabola is not §2.1's",
        expected = "L_z(s, t) is not (2s − 1)·L_max(t)",
        check_follows::<f32>(half_width::<f32>)
    );

    // ── warp_feasible ───────────────────────────────────────────────────────────────────────────────────────

    /// A coordinate in `[0, 1]`, the edges and their neighbours drawn often.
    fn coord() -> impl Strategy<Value = f64> {
        prop_oneof![
            3 => 0.0f64..=1.0,
            1 => proptest::sample::select(vec![
                0.0,
                1.0,
                0.5,
                f64::MIN_POSITIVE,
                1e-30,
                1e-7,
                1.0 - f64::EPSILON / 2.0,
                1.0 - f32::EPSILON as f64 / 2.0,
                f32::EPSILON as f64,
                0.999_999,
            ]),
        ]
    }

    /// The pixel `(u, v)` of `c` under `decode` and `warp`: the construction feasible and `2·K* ≥ L_z²` exactly, the
    /// masses and positions those of the centre pixel.
    fn check_pixel<R: Q>(
        decode: Decode<R>,
        warp: Warp<R>,
        c: &Invariant<R>,
        u: R,
        v: R,
        chart: &str,
    ) {
        let ctx = format!(
            "{} {chart}: z = ({:?}, {:?}), K_max = {:?}, γ_K = {:?}, (u, v) = ({:?}, {:?})",
            R::LABEL,
            c.z_cfg,
            c.z_mass,
            c.k_max,
            c.gamma_k,
            u,
            v
        );
        let t = warp(c, u, v);
        assert!(
            R::exactly_feasible(t.k, t.lz),
            "the warp produces K* < K_min: K* = {:?}, L_z = {:?}; {ctx}",
            t.k,
            t.lz
        );
        let (d, outcome) = decode(c, u, v);
        assert!(
            outcome != Outcome::Infeasible,
            "the decode finds the pixel infeasible; {ctx}"
        );
        let (centre, _) = decode(c, R::of(0.5), R::of(0.5));
        let bits = |ic: &dec::Ic<R>| {
            (
                ic.m.map(|m| m.f().to_bits()),
                ic.r.map(|r| r.map(|x| x.f().to_bits())),
            )
        };
        assert!(
        bits(&d.ic) == bits(&centre.ic),
        "the chart does not fix geometry and mass: m = {:?}, r = {:?} against the centre's {:?}, {:?}; {ctx}",
        d.ic.m,
        d.ic.r,
        centre.ic.m,
        centre.ic.r
    );
    }

    fn check_feasible<R: Q>(decode: Decode<R>, warp: Warp<R>, chart: &str) {
        let z = || -3.0f64..3.0;
        let strategy = (
            [z(), z(), z(), z()],
            prop_oneof![1 => Just(1.0f64), 3 => 1e-3f64..20.0],
            prop_oneof![1 => Just(1.0f64), 1 => Just(2.0f64), 3 => 1.0f64..5.0],
            coord(),
            coord(),
        );
        prop::run(&strategy, |(z, k_max, gamma_k, u, v)| {
            let c = inv::<R>(z, k_max, gamma_k);
            check_pixel::<R>(decode, warp, &c, R::of(u), R::of(v), chart);
            Ok(())
        });
        // The registered defaults, on a grid with every edge and corner.
        let k_max = validation::K_MAX.number();
        let gamma_k = validation::GAMMA_K.number();
        let n = 65;
        for z in [
            [0.0; 4],
            [0.3, -0.5, 0.7, -0.4],
            [1.8, 0.4, -1.0, 1.2],
            [-2.5, 2.0, 2.0, -2.0],
        ] {
            let c = inv::<R>(z, k_max, gamma_k);
            for j in 0..n {
                for i in 0..n {
                    let (u, v) = (i as f64 / (n - 1) as f64, j as f64 / (n - 1) as f64);
                    check_pixel::<R>(decode, warp, &c, R::of(u), R::of(v), chart);
                }
            }
        }
    }

    #[test]
    fn warp_feasible_lz_e() {
        check_feasible::<f64>(decode_le::<f64>, chart_warp::<f64>, "(L_z, E)");
        check_feasible::<f32>(decode_le::<f32>, chart_warp::<f32>, "(L_z, E)");
    }

    #[test]
    fn warp_feasible_lz_k() {
        check_feasible::<f64>(decode_lk::<f64>, chart_warp::<f64>, "(L_z, K)");
        check_feasible::<f32>(decode_lk::<f32>, chart_warp::<f32>, "(L_z, K)");
    }

    /// The warp with `L_max` a few ulps above the root, nothing held to `L_max² ≤ 2K`.
    #[cfg(feature = "controls")]
    fn rounded_root<R: Q>(c: &Invariant<R>, s: R, t: R) -> Targets<R> {
        let k = R::of(c.k_max.f() * t.f().powf(c.gamma_k.f()));
        let l_max = R::of((2.0 * k.f()).sqrt() * (1.0 + 4.0 * R::EPS));
        Targets {
            k,
            l_max,
            lz: R::of((2.0 * s.f() - 1.0) * l_max.f()),
        }
    }

    /// The decode of the targets of [`rounded_root`]: the construction given `L_z` a few ulps outside the parabola.
    #[cfg(feature = "controls")]
    fn decode_rounded_root<R: Q>(c: &Invariant<R>, u: R, v: R) -> (Decoded<R>, Outcome) {
        let t = rounded_root(c, u, v);
        let mut blocks = invariant::InvariantBlocks::<Defaults, R>::new(t.lz, t.k);
        let d = dec::decode_with(&mut blocks, &InvariantLE(*c).map(u, v).z);
        (d, blocks.outcome())
    }

    negative_control!(
        warp_feasible_lz_e,
        "A warp whose edge columns lie a few ulps outside the parabola produces K* < K_min",
        expected = "the warp produces K* < K_min",
        check_feasible::<f32>(decode_le::<f32>, rounded_root::<f32>, "(L_z, E)")
    );

    /// The same, with the exact check skipped: the decode's own outcome must catch it.
    fn check_decode_only<R: Q>(decode: Decode<R>) {
        let c = inv::<R>([0.3, -0.5, 0.7, -0.4], 1.0, 2.0);
        for u in [0.0, 1.0] {
            let (_, outcome) = decode(&c, R::of(u), R::of(0.75));
            assert!(
                outcome != Outcome::Infeasible,
                "the decode finds the pixel infeasible at u = {u}"
            );
        }
    }

    #[test]
    fn warp_feasible_edge_decode() {
        check_decode_only::<f32>(decode_le::<f32>);
        check_decode_only::<f64>(decode_lk::<f64>);
    }

    negative_control!(
        warp_feasible_edge_decode,
        "The construction finds a pixel just outside the parabola infeasible",
        expected = "the decode finds the pixel infeasible",
        check_decode_only::<f64>(decode_rounded_root::<f64>)
    );

    /// An `(L_z, K)` chart whose configuration control moves with the pixel: geometry not fixed.
    #[cfg(feature = "controls")]
    fn unfixed<R: Q>(c: &Invariant<R>, u: R, v: R) -> (Decoded<R>, Outcome) {
        let moved = Invariant {
            z_cfg: [R::of(c.z_cfg[0].f() + u.f()), c.z_cfg[1]],
            ..*c
        };
        decode_lk(&moved, u, v)
    }

    negative_control!(
        warp_feasible_lz_k,
        "A chart whose configuration moves with the pixel does not fix geometry",
        expected = "the chart does not fix geometry and mass",
        check_feasible::<f64>(unfixed::<f64>, chart_warp::<f64>, "(L_z, K), moving")
    );

    // ── warp_reaches_the_parabola ───────────────────────────────────────────────────────────────────────────

    fn check_reaches<R: Q>(warp: Warp<R>, decode: Decode<R>) {
        for (k_max, gamma_k) in [(1.0, 2.0), (1.0, 1.0), (3.0, 2.7), (0.05, 1.5)] {
            let c = inv::<R>([0.3, -0.5, 0.7, -0.4], k_max, gamma_k);
            let ctx = |t: f64| format!("{}: K_max = {k_max}, γ_K = {gamma_k}, t = {t}", R::LABEL);
            // The apex row: (L_z, K) = (0, 0), the rest start.
            for s in [0.0, 0.5, 1.0] {
                let w = warp(&c, R::of(s), R::of(0.0));
                assert!(
                    w.k.f() == 0.0 && w.lz.f() == 0.0,
                    "the row t = 0 is not the apex: K = {:?}, L_z = {:?} at s = {s}; {}",
                    w.k,
                    w.lz,
                    ctx(0.0)
                );
            }
            for t in [1e-3, 0.1, 0.5, 0.9, 1.0] {
                let centre = warp(&c, R::of(0.5), R::of(t));
                assert!(
                    centre.lz.f() == 0.0,
                    "the centre column is not L_z = 0: {:?}; {}",
                    centre.lz,
                    ctx(t)
                );
                for s in [0.0, 1.0] {
                    let w = warp(&c, R::of(s), R::of(t));
                    let edge = (2.0 * w.k.f()).sqrt();
                    assert!(
                    w.lz.f().abs() >= edge * (1.0 - 16.0 * R::EPS),
                    "the edge column s = {s} does not reach the parabola: |L_z| = {:?} against √(2K) = {edge}; {}",
                    w.lz,
                    ctx(t)
                );
                    assert!(
                        (w.lz.f() > 0.0) == (s == 1.0),
                        "L_z's sign at s = {s} is not 2s − 1's: {:?}; {}",
                        w.lz,
                        ctx(t)
                    );
                }
                // Just past s = 1 the decode is infeasible (§2.1).
                let (_, outcome) = decode(&c, R::of(1.01), R::of(t));
                assert!(
                    outcome == Outcome::Infeasible,
                    "s = 1.01 is not infeasible: {outcome:?}; {}",
                    ctx(t)
                );
            }
            // Validation: inside the square every point is valid (layer 2 holds by the warp); past s it is not.
            let chart = InvariantLK(c);
            for (u, v) in [(0.0, 0.0), (1.0, 1.0), (0.0, 1.0), (1.0, 0.0), (0.5, 0.3)] {
                assert_eq!(
                    chart.validate(u, v),
                    ValidationResult::Valid,
                    "({u}, {v}) inside the square is not valid"
                );
            }
            for (u, v) in [(1.01, 0.5), (-0.01, 0.5), (0.5, -0.01)] {
                assert_ne!(
                    chart.validate(u, v),
                    ValidationResult::Valid,
                    "({u}, {v}) past the square is valid"
                );
            }
        }
    }

    #[test]
    fn warp_reaches_the_parabola() {
        check_reaches::<f64>(chart_warp::<f64>, decode_le::<f64>);
        check_reaches::<f32>(chart_warp::<f32>, decode_lk::<f32>);
    }

    /// A warp whose `L_z` spans 90% of the parabola: inside it, not onto it.
    #[cfg(feature = "controls")]
    fn shrunk<R: Q>(c: &Invariant<R>, s: R, t: R) -> Targets<R> {
        let w = c.targets(s, t);
        Targets {
            lz: R::of(w.lz.f() * 0.9),
            ..w
        }
    }

    negative_control!(
        warp_reaches_the_parabola,
        "A warp spanning 90% of the parabola does not map onto the feasible interior",
        expected = "does not reach the parabola",
        check_reaches::<f64>(shrunk::<f64>, decode_le::<f64>)
    );

    // ── flags ───────────────────────────────────────────────────────────────────────────────────────────────

    fn check_flags(charts: &[(&str, bool)]) {
        for (name, forbids) in charts {
            let want = name.starts_with("Invariant");
            assert_eq!(
                *forbids, want,
                "{name}'s forbids_energy_normalisation is {forbids}, §0.6 says {want}"
            );
        }
    }

    fn flags() -> Vec<(&'static str, bool)> {
        let c = inv::<f64>([0.0; 4], 1.0, 2.0);
        let latent = Latent::<f64> {
            z0: [0.0; 8],
            q1: [0.0; 8],
            q2: [0.0; 8],
        };
        vec![
            ("InvariantLE", InvariantLE(c).forbids_energy_normalisation()),
            ("InvariantLK", InvariantLK(c).forbids_energy_normalisation()),
            ("Latent", latent.forbids_energy_normalisation()),
        ]
    }

    #[test]
    fn flags_test() {
        let f = flags();
        assert_eq!(f[0].0, InvariantLE(inv::<f64>([0.0; 4], 1.0, 2.0)).name());
        assert_eq!(f[1].0, InvariantLK(inv::<f64>([0.0; 4], 1.0, 2.0)).name());
        check_flags(&f);
    }

    negative_control!(
        flags_test,
        "An invariant chart that allows η_E breaks §0.6",
        expected = "forbids_energy_normalisation is false",
        check_flags(&[("InvariantLK", false)])
    );
}
