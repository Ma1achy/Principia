//! The acute-angle Burrau charts and the strips (`kernel::chart::burrau_acute`; chart_reference §4.5, §5.1), each
//! decode check at the f64 and the f32 instantiation natively:
//! - `burrau_theta_*`: `ν(θ) = sec θ − tan θ` inverts `θ(ν)` on `(0, π/2)`; `Φ_θ,K`'s momenta are §2's construction at
//!   `L_z = 0`, `K(v)`; `Φ_θ,L_z` holds `K` fixed and sweeps `L_z` over `[−λ_L·√(2K), λ_L·√(2K)]`, feasible at its
//!   edges; the register's proposed defaults lie inside `(0, π/2)`, symmetric about `π/4`; validation, the flags, names
//!   and axes.
//! - `burrau_delta_m_strip_*`: the `v = 0` row's masses are the Burrau masses and the `v = 1` row's `m_target`, the
//!   default target equal masses; the triangle is the Burrau one under the blended masses, at rest; validation.
//! - `burrau_quotients_*`: the full-range Euclid chart and the full-range acute-angle charts are `DoubleCover`, a folded
//!   acute-angle chart bijective, their values differ and are shown in the chart labels, and the shape-fraction guard
//!   refuses the full-range charts.
//! - `burrau_acute_full_range`: each chart decodes `θ` and `π/2 − θ` to the same triangle with its legs swapped, both
//!   valid: the twin is the leg-swap image, bodies 1 and 2 exchanged and mirrored, up to the rotation signed `C` removes.
//!
//! **Domain** (pitfalls §10): the decode alone, its inputs held fixed; no trajectory.

use std::f64::consts::{FRAC_PI_2, FRAC_PI_4};

use crate::decode_support::*;
use kernel::chart::burrau::{acute_angle, decode_plane, embed, isosceles_nu, nu_image};
use kernel::chart::burrau_acute::{
    decode_delta_m, decode_theta_k, decode_theta_lz, jacobi, nu_of, theta_image, theta_of,
};
use kernel::chart::invariant::{l_max, WarpReal};
use kernel::chart::{
    admit_shape_fraction, write_dump_header, AxisMeta, BlockTouch, Burrau, BurrauThetaDeltaM,
    BurrauThetaK, BurrauThetaLz, Chart, ChartDecode, ChartLabel, Constraint, EuclidPlane,
    StatisticRefused, SystemImage, ValidationResult,
};
use kernel::decode::invariant::{construct_expansion, infeasible, Outcome};
use kernel::decode::mass::from_masses;
use kernel::decode::{Decoded, Latent};
use kernel::generated::links::Defaults;
use kernel::stage::decode::sample;
use validation::{
    negative_control, prop, BURRAU_THETA_LZ_FRACTION, BURRAU_THETA_LZ_K, BURRAU_THETA_MAX,
    BURRAU_THETA_MIN, EUCLID_M_MAX, EUCLID_M_MIN, EUCLID_NU_MAX, EUCLID_NU_MIN, GAMMA_K, K_MAX,
};

/// `|Σpᵢ|` in units of `eps·Σ|pᵢ|`, at most (the proposed tolerance, as in `invariant_construction.rs`).
const TOL_P: f64 = 4.0;
/// `|L_z(p) − L_z|` in units of `eps·(|L_z| + √(2K*))`, at most (proposed).
const TOL_L: f64 = 4.0;
/// `|K(p) − K*|` in units of `eps·K*`, at most (proposed).
const TOL_K: f64 = 8.0;

/// A precision under test.
trait Q: P + WarpReal {
    const LABEL: &'static str;
}

impl Q for f64 {
    const LABEL: &'static str = "f64";
}

impl Q for f32 {
    const LABEL: &'static str = "f32";
}

/// The register's proposed `θ` range, at `R`.
fn theta_range<R: Q>() -> [R; 2] {
    [
        R::of(BURRAU_THETA_MIN.number()),
        R::of(BURRAU_THETA_MAX.number()),
    ]
}

/// `Φ_θ,K` at the register's defaults: the proposed `θ` range and the warp's `K_max`, `γ_K`.
fn theta_k<R: Q>() -> BurrauThetaK<R> {
    BurrauThetaK {
        theta_range: theta_range(),
        k_max: R::of(K_MAX.number()),
        gamma_k: R::of(GAMMA_K.number()),
    }
}

/// `Φ_θ,L_z` at the register's defaults.
fn theta_lz<R: Q>() -> BurrauThetaLz<R> {
    BurrauThetaLz {
        theta_range: theta_range(),
        k: R::of(BURRAU_THETA_LZ_K.number()),
        lz_fraction: R::of(BURRAU_THETA_LZ_FRACTION.number()),
    }
}

/// The δm strip on the proposed `θ` range, toward equal masses.
fn delta_m<R: Q>() -> BurrauThetaDeltaM<R> {
    BurrauThetaDeltaM {
        theta_range: theta_range(),
        m_target: BurrauThetaDeltaM::<R>::equal_masses(),
    }
}

/// The Euclid plane at the register's defaults (chart_reference §4.5).
fn plane() -> EuclidPlane<f64> {
    EuclidPlane {
        m_range: [EUCLID_M_MIN.number(), EUCLID_M_MAX.number()],
        nu_range: [EUCLID_NU_MIN.number(), EUCLID_NU_MAX.number()],
    }
}

/// The `(ν, K)` chart on `nu_range` under the register's warp defaults.
fn nu_k(nu_range: [f64; 2]) -> Burrau<f64> {
    Burrau {
        nu_range,
        k_max: K_MAX.number(),
        gamma_k: GAMMA_K.number(),
    }
}

/// `(Σpᵢ, L_z(p), K(p))` of a decode, and the scale `Σ|pᵢ|` its `Σpᵢ` is measured against.
fn invariants<R: Q>(d: &Decoded<R>) -> ([f64; 2], f64, f64, f64) {
    let (m, r, p) = (d.ic.m, d.ic.r, d.ic.p);
    let sum = [
        p[0][0].f() + p[1][0].f() + p[2][0].f(),
        p[0][1].f() + p[1][1].f() + p[2][1].f(),
    ];
    let scale = p.iter().flatten().map(|x| x.f().abs()).sum();
    let lz = (0..3)
        .map(|i| r[i][0].f() * p[i][1].f() - r[i][1].f() * p[i][0].f())
        .sum();
    let kin = (0..3)
        .map(|i| (p[i][0].f().powi(2) + p[i][1].f().powi(2)) / (2.0 * m[i].f()))
        .sum();
    (sum, scale, lz, kin)
}

/// The edge coordinates every check runs at, with the fuzz between them.
const EDGES: [f64; 6] = [0.0, 1.0, 0.5, 0.25, 0.75, 0.999];

// ── burrau_theta ─────────────────────────────────────────────────────────────────────────────────────────────────────

/// The `ν(θ)` under check.
type NuOf = fn(f64) -> f64;

/// `ν(θ)` inverts `θ(ν)` on `(0, π/2)`: `θ(ν(θ)) = θ` within 8 eps absolute, at f64 and f32, from `θ = 10⁻⁶` to
/// `π/2 − 10⁻⁶`; `ν(θ(ν)) = ν` on `(0, 1)` likewise; `ν(θ)` is `sec θ − tan θ` within 8 eps, `ν(π/4) = √2 − 1`,
/// `ν(arctan(3/4)) = 1/2`, the classical point, and `ν(arctan(4/3)) = 1/3`, its leg-swapped twin; the leg swap
/// `ν(π/2 − θ) = (1 − ν(θ))/(1 + ν(θ))` within 8 eps; and `ν` falls from 1 to 0 across the range.
fn check_inverts(nu_f64: NuOf) {
    let mut thetas: Vec<f64> = (0..=400).map(|i| FRAC_PI_2 * i as f64 / 400.0).collect();
    thetas[0] = 1e-6;
    thetas[400] = FRAC_PI_2 - 1e-6;
    thetas.extend([BURRAU_THETA_MIN.number(), BURRAU_THETA_MAX.number(), 1e-3]);
    let mut last = 1.0;
    let mut sorted = thetas.clone();
    sorted.sort_by(f64::total_cmp);
    for &theta in &sorted {
        let nu = nu_f64(theta);
        assert!(
            nu < last && nu > 0.0,
            "ν({theta:e}) = {nu} is not in (0, 1), falling"
        );
        last = nu;
        let back = acute_angle(nu);
        assert!(
            (back - theta).abs() <= 8.0 * f64::EPSILON,
            "θ(ν(θ)) at θ = {theta:e}, f64: {back:e}"
        );
        // `sec θ − tan θ` as `tan(π/4 − θ/2)`, the same function: computed directly it cancels as `θ → π/2`.
        let direct = (FRAC_PI_4 - theta / 2.0).tan();
        assert!(
            (nu - direct).abs() <= 8.0 * f64::EPSILON,
            "ν(θ) = {nu} is not sec θ − tan θ = {direct} at θ = {theta:e}"
        );
        let twin = nu_f64(FRAC_PI_2 - theta);
        assert!(
            (twin - (1.0 - nu) / (1.0 + nu)).abs() <= 8.0 * f64::EPSILON,
            "ν(π/2 − θ) = {twin} is not the leg swap of ν(θ) = {nu} at θ = {theta:e}"
        );
        let t32 = theta as f32;
        let back32 = theta_of(nu_of(t32));
        assert!(
            (back32 - t32).abs() <= 8.0 * f32::EPSILON,
            "θ(ν(θ)) at θ = {theta:e}, f32: {back32:e}"
        );
    }
    for i in 1..=400 {
        let nu = i as f64 / 401.0;
        let back = nu_f64(theta_of(nu));
        assert!(
            (back - nu).abs() <= 8.0 * f64::EPSILON,
            "ν(θ(ν)) at ν = {nu}: {back}"
        );
    }
    assert!((nu_f64(FRAC_PI_4) - isosceles_nu()).abs() <= 2.0 * f64::EPSILON);
    assert!((nu_f64((0.75f64).atan()) - 0.5).abs() <= 2.0 * f64::EPSILON);
    assert!((nu_f64((4.0f64 / 3.0).atan()) - 1.0 / 3.0).abs() <= 2.0 * f64::EPSILON);
}

#[test]
fn burrau_theta_nu_inverts() {
    check_inverts(nu_of);
}

negative_control!(
    burrau_theta_nu_inverts,
    "sec θ + tan θ in place of sec θ − tan θ must fail the check",
    expected = "is not in (0, 1)",
    check_inverts(|t| 1.0 / t.cos() + t.tan())
);

/// A `Φ_θ,K` decode under check.
type ThetaKDecode<R> = fn(&BurrauThetaK<R>, R, R) -> (Decoded<R>, Outcome);

/// `Φ_θ,K` at `(u, v)` is the shared blocks with §2's construction at `L_z = 0`, `K* = K(v)`: its masses the embed's at
/// `ν(θ(u))`, its momenta [`construct_expansion`]'s, bit for bit, the
/// outcome feasible; and they meet `L_z(p) = 0`, `K(p) = K*` and `Σpᵢ = 0` within the tolerances above.
fn check_theta_k<R: Q>(dec: ThetaKDecode<R>, u: f64, v: f64) {
    let chart = theta_k::<R>();
    let (u, v) = (R::of(u), R::of(v));
    let (d, outcome) = dec(&chart, u, v);
    let at = format!("(u, v) = ({:e}, {:e}) at {}", u.f(), v.f(), R::LABEL);
    let nu = chart.nu(u);
    let k = chart.kinetic(v);
    assert_eq!(
        d.ic.m,
        embed(nu).m,
        "the masses are not the embed's at {at}"
    );
    let c = construct_expansion(&d.masses, &d.config, R::zero(), k);
    assert_eq!(
        d.ic.p, c.p,
        "the momenta are not the construction's at {at}"
    );
    assert_eq!(outcome, Outcome::Feasible, "the outcome at {at}");
    let (sum, scale, lz, kin) = invariants(&d);
    let eps = R::eps();
    assert!(
        lz.abs() <= TOL_L * eps * (2.0 * k.f()).sqrt().max(f64::MIN_POSITIVE),
        "L_z(p) = {lz:e}, not 0, at {at}"
    );
    assert!(
        (kin - k.f()).abs() <= TOL_K * eps * k.f(),
        "K(p) = {kin:e}, K* = {:e} at {at}",
        k.f()
    );
    assert!(
        sum[0].abs().max(sum[1].abs()) <= TOL_P * eps * f64::max(scale, f64::MIN_POSITIVE),
        "Σpᵢ = {sum:?} at {at}"
    );
}

#[test]
fn burrau_theta_k_lz_zero() {
    for &u in &EDGES {
        for &v in &EDGES {
            check_theta_k::<f64>(decode_theta_k, u, v);
            check_theta_k::<f32>(decode_theta_k, u, v);
        }
    }
    prop::run(&(0.0f64..=1.0, 0.0f64..=1.0), |(u, v)| {
        check_theta_k::<f64>(decode_theta_k, u, v);
        check_theta_k::<f32>(decode_theta_k, u, v);
        Ok(())
    });
    // At K = 0 the construction gives the rest start: the bottom row is the Euclid plane's system at the same ν.
    let c = theta_k::<f64>();
    let nu = c.nu(0.4);
    let row = EuclidPlane {
        nu_range: [nu, nu],
        ..plane()
    };
    assert_eq!(
        decode_theta_k(&c, 0.4, 0.0).0.ic,
        decode_plane(&row, 0.0).ic
    );
}

negative_control!(
    burrau_theta_k_lz_zero,
    "momenta built at L_z = 0.05 must fail the check",
    expected = "the momenta are not the construction's",
    check_theta_k::<f64>(
        |chart, u, v| {
            let lz = BurrauThetaLz {
                theta_range: chart.theta_range,
                k: chart.kinetic(v),
                lz_fraction: 1.0,
            };
            let at = 0.5 + 0.05 / (2.0 * lz.lz_max::<f64>());
            decode_theta_lz(&lz, u, at)
        },
        0.4,
        0.7
    )
);

/// A `Φ_θ,L_z` decode under check.
type ThetaLzDecode<R> = fn(&BurrauThetaLz<R>, R, R) -> (Decoded<R>, Outcome);

/// `Φ_θ,L_z` at `(u, v)` holds `K` fixed: `K(p) = K` at every `v`, `L_z(p) = L_z(v) = (2v − 1)·λ_L·L_max(K)`,
/// `Σpᵢ = 0`, within the tolerances above; its momenta are [`construct_expansion`]'s at `(L_z(v), K)`, the outcome feasible, the edges `v ∈ {0, 1}` included, where `L_z = ∓λ_L·L_max(K)`, and `L_max(K)² ≤ 2K`.
fn check_theta_lz<R: Q>(dec: ThetaLzDecode<R>, chart: &BurrauThetaLz<R>, u: f64, v: f64) {
    let (u, v) = (R::of(u), R::of(v));
    let (d, outcome) = dec(chart, u, v);
    let at = format!("(u, v) = ({:e}, {:e}) at {}", u.f(), v.f(), R::LABEL);
    let k = chart.kinetic::<R>();
    let target = chart.lz(v);
    let (sum, scale, lz, kin) = invariants(&d);
    let eps = R::eps();
    assert!(
        (kin - k.f()).abs() <= TOL_K * eps * k.f(),
        "K(p) = {kin:e}, not the fixed K = {:e}, at {at}",
        k.f()
    );
    assert!(
        (lz - target.f()).abs() <= TOL_L * eps * (target.f().abs() + (2.0 * k.f()).sqrt()),
        "L_z(p) = {lz:e}, L_z(v) = {:e} at {at}",
        target.f()
    );
    assert!(
        sum[0].abs().max(sum[1].abs()) <= TOL_P * eps * f64::max(scale, f64::MIN_POSITIVE),
        "Σpᵢ = {sum:?} at {at}"
    );
    let nu = chart.nu(u);
    let c = construct_expansion(&d.masses, &d.config, target, k);
    assert_eq!(
        d.ic.p, c.p,
        "the momenta are not the construction's at {at}"
    );
    assert_eq!(outcome, Outcome::Feasible, "the outcome at {at}");
    assert_eq!(
        d.ic.m,
        embed(nu).m,
        "the masses are not the embed's at {at}"
    );
    let half = chart.lz_max::<R>();
    let l = l_max(k);
    assert!(
        !infeasible(R::one(), k, l) && half.f() <= l.f(),
        "L_max(K) = {:e} at {at}",
        l.f()
    );
    if v.f() == 0.0 || v.f() == 1.0 {
        assert_eq!(
            target.f().abs(),
            half.f(),
            "the edge's L_z at {at} is not ±λ_L·L_max(K)"
        );
    }
}

#[test]
fn burrau_theta_lz_holds_k() {
    let half = BurrauThetaLz {
        lz_fraction: 0.5,
        ..theta_lz::<f64>()
    };
    let hot = BurrauThetaLz {
        k: 0.9,
        ..theta_lz::<f32>()
    };
    for &u in &EDGES {
        for &v in &EDGES {
            check_theta_lz::<f64>(decode_theta_lz, &theta_lz(), u, v);
            check_theta_lz::<f32>(decode_theta_lz, &theta_lz(), u, v);
            check_theta_lz::<f64>(decode_theta_lz, &half, u, v);
            check_theta_lz::<f32>(decode_theta_lz, &hot, u, v);
        }
    }
    prop::run(&(0.0f64..=1.0, 0.0f64..=1.0), |(u, v)| {
        check_theta_lz::<f64>(decode_theta_lz, &theta_lz(), u, v);
        check_theta_lz::<f32>(decode_theta_lz, &theta_lz(), u, v);
        Ok(())
    });
    // The band spans ±√(2K) at the default λ_L = 1, to rounding.
    let c = theta_lz::<f64>();
    let span = (2.0 * c.k).sqrt();
    assert!((c.lz(1.0) - span).abs() <= 2.0 * f64::EPSILON * span);
    assert!((c.lz(0.0) + span).abs() <= 2.0 * f64::EPSILON * span);
    assert_eq!(c.lz(0.5), 0.0);
}

negative_control!(
    burrau_theta_lz_holds_k,
    "a K that grows with v must fail the check",
    expected = "not the fixed K",
    check_theta_lz::<f64>(
        |chart, u, v| {
            let warmer = BurrauThetaLz {
                k: chart.k * (1.0 + v),
                ..*chart
            };
            decode_theta_lz(&warmer, u, v)
        },
        &theta_lz(),
        0.3,
        0.8
    )
);

/// The register's proposed defaults: `θ_min` is `θ(31/32)` (the Euclid plane's `ν_max`) rounded to f32, `θ_max` the f32
/// nearest `π/2 − θ_min`, both f32-exact and inside `(0, π/2)` at f32 and f64, so the range is symmetric about `π/4` to
/// within half an f32 ulp of `θ_max` and the leg swap maps it onto itself; `K > 0` and `λ_L ∈ (0, 1]`; and on a 65 × 65
/// grid with its edges, every `Φ_θ,L_z` pixel is feasible at both precisions, `L_z(v)² ≤ 2K` exactly.
fn check_defaults(theta: [f64; 2], k: f64, fraction: f64) {
    let [lo, hi] = theta;
    assert_eq!(
        lo,
        f64::from(acute_angle(EUCLID_NU_MAX.number()) as f32),
        "θ_min"
    );
    assert_eq!(f64::from(lo as f32), lo, "θ_min is not f32-exact");
    assert_eq!(f64::from(hi as f32), hi, "θ_max is not f32-exact");
    assert!(
        hi < FRAC_PI_2 && (hi as f32) < std::f32::consts::FRAC_PI_2,
        "θ_max not below π/2"
    );
    let half_ulp = f64::from((hi as f32).next_up() - hi as f32) / 2.0;
    assert!(
        (lo + hi - FRAC_PI_2).abs() <= half_ulp,
        "θ_min + θ_max is not π/2: {:e}",
        lo + hi - FRAC_PI_2
    );
    assert!(lo > 0.0 && lo < hi, "θ_min");
    assert!(k > 0.0 && fraction > 0.0 && fraction <= 1.0, "K or λ_L");
    let c = BurrauThetaLz {
        theta_range: theta,
        k,
        lz_fraction: fraction,
    };
    let narrow = BurrauThetaLz {
        theta_range: theta.map(|x| x as f32),
        k: k as f32,
        lz_fraction: fraction as f32,
    };
    for i in 0..=64 {
        for j in 0..=64 {
            let (u, v) = (i as f64 / 64.0, j as f64 / 64.0);
            assert_eq!(
                decode_theta_lz(&c, u, v).1,
                Outcome::Feasible,
                "f64 at ({u}, {v})"
            );
            assert_eq!(
                decode_theta_lz(&narrow, u as f32, v as f32).1,
                Outcome::Feasible,
                "f32 at ({u}, {v})"
            );
        }
    }
}

#[test]
fn burrau_theta_default_range() {
    check_defaults(
        [BURRAU_THETA_MIN.number(), BURRAU_THETA_MAX.number()],
        BURRAU_THETA_LZ_K.number(),
        BURRAU_THETA_LZ_FRACTION.number(),
    );
}

negative_control!(
    burrau_theta_default_range,
    "the fold left in, θ_max the largest f32 below π/4, must fail the check",
    expected = "θ_min + θ_max is not π/2",
    check_defaults(
        [
            BURRAU_THETA_MIN.number(),
            f64::from(std::f32::consts::FRAC_PI_4.next_down())
        ],
        BURRAU_THETA_LZ_K.number(),
        BURRAU_THETA_LZ_FRACTION.number(),
    )
);

/// Validation on the acute-angle charts: inside `[0,1]²` every point is `Valid`; `θ ∉ (0, π/2)` and a non-finite
/// `u` are rejected (`BurrauTheta`), `θ = π/4`, `θ = 1` (past π/4), `10⁻⁸` and `π/2 − 10⁻⁸` valid; `Φ_θ,K`'s `v < 0` is projected to
/// `v = 0` (`KNonNegative`), `v > 1` valid; `Φ_θ,L_z`'s infeasible `v` is projected to the band's edge
/// (`KAboveLzBound`), the feasible band past `[0, 1]` at `λ_L < 1` valid; a non-finite `v` rejected naming the vertical
/// axis' constraint; and a `θ` so small that `ν` rounds to 1, `a = 0`, rejected by layer 3 (`DecodedMassPositive`).
fn check_validate(k: &BurrauThetaK<f64>, lz: &BurrauThetaLz<f64>) {
    let reject = |failed| ValidationResult::Reject { failed };
    for &x in &EDGES {
        for &y in &EDGES {
            assert_eq!(
                k.validate(x, y),
                ValidationResult::Valid,
                "Φ_θ,K at ({x}, {y})"
            );
            assert_eq!(
                lz.validate(x, y),
                ValidationResult::Valid,
                "Φ_θ,L_z at ({x}, {y})"
            );
        }
    }
    let wide_k = BurrauThetaK {
        theta_range: [0.0, 1.0],
        ..*k
    };
    let wide_lz = BurrauThetaLz {
        theta_range: [0.0, 1.0],
        ..*lz
    };
    let above = FRAC_PI_2.next_up();
    for theta in [0.0, -0.25, above, 2.0] {
        assert_eq!(
            wide_k.validate(theta, 0.5),
            reject(Constraint::BurrauTheta),
            "Φ_θ,K at θ = {theta}"
        );
        assert_eq!(
            wide_lz.validate(theta, 0.5),
            reject(Constraint::BurrauTheta),
            "Φ_θ,L_z at θ = {theta}"
        );
    }
    for theta in [FRAC_PI_4, 1.0, 1e-8, FRAC_PI_2 - 1e-8] {
        assert_eq!(
            wide_k.validate(theta, 0.5),
            ValidationResult::Valid,
            "Φ_θ,K at θ = {theta:e}"
        );
        assert_eq!(
            wide_lz.validate(theta, 0.5),
            ValidationResult::Valid,
            "Φ_θ,L_z at θ = {theta:e}"
        );
    }
    // θ = 10⁻¹⁷: ν = 1/(1 + θ) rounds to 1, so a = 0 and the lightest mass is 0.
    assert_eq!(
        wide_k.validate(1e-17, 0.5),
        reject(Constraint::DecodedMassPositive)
    );
    assert_eq!(
        wide_lz.validate(1e-17, 0.5),
        reject(Constraint::DecodedMassPositive)
    );
    assert_eq!(
        k.validate(0.5, 3.0),
        ValidationResult::Valid,
        "Φ_θ,K above K_max"
    );
    assert_eq!(
        k.validate(0.3, -0.5),
        ValidationResult::Project {
            u: 0.3,
            v: 0.0,
            failed: Constraint::KNonNegative
        }
    );
    assert_eq!(
        k.validate(0.3, -f64::MIN_POSITIVE),
        ValidationResult::Project {
            u: 0.3,
            v: 0.0,
            failed: Constraint::KNonNegative
        }
    );
    assert_eq!(
        k.validate(0.5, 1e200),
        reject(Constraint::MomentumZero),
        "Φ_θ,K at v = 1e200"
    );
    for (v, edge) in [
        (1.25, 1.0),
        (1.0f64.next_up(), 1.0),
        (-0.5, 0.0),
        (-1e-15, 0.0),
    ] {
        assert_eq!(
            lz.validate(0.6, v),
            ValidationResult::Project {
                u: 0.6,
                v: edge,
                failed: Constraint::KAboveLzBound
            },
            "Φ_θ,L_z at v = {v:e}"
        );
    }
    let band = BurrauThetaLz {
        lz_fraction: 0.5,
        ..*lz
    };
    for v in [1.25, 1.5, -0.5, -0.25] {
        assert_eq!(
            band.validate(0.6, v),
            ValidationResult::Valid,
            "λ_L = 1/2 at v = {v}"
        );
    }
    for (v, edge) in [(1.75, 1.5), (-0.75, -0.5)] {
        assert_eq!(
            band.validate(0.6, v),
            ValidationResult::Project {
                u: 0.6,
                v: edge,
                failed: Constraint::KAboveLzBound
            },
            "λ_L = 1/2 at v = {v}"
        );
    }
    // λ_L = 0.3: the band's edges ½ ± ½/0.3 are not dyadic, and the projection lands on a feasible v at most a few
    // floats inside them.
    let odd = BurrauThetaLz {
        lz_fraction: 0.3,
        ..*lz
    };
    for v in [3.0, -3.0] {
        match odd.validate(0.6, v) {
            ValidationResult::Project {
                u: 0.6,
                v: t,
                failed: Constraint::KAboveLzBound,
            } => {
                let edge = 0.5 + 0.5 / 0.3 * v.signum();
                assert!(
                    (t - edge).abs() <= 8.0 * f64::EPSILON * edge.abs(),
                    "λ_L = 0.3: {t} for {edge}"
                );
                assert!(
                    !infeasible(1.0, odd.k, odd.lz(t)),
                    "λ_L = 0.3: {t} is infeasible"
                );
                assert!(infeasible(
                    1.0,
                    odd.k,
                    odd.lz(t + 64.0 * f64::EPSILON * v.signum())
                ));
            }
            other => panic!("λ_L = 0.3 at v = {v}: {other:?}"),
        }
    }
    for (u, v, failed) in [
        (f64::NAN, 0.5, Constraint::BurrauTheta),
        (f64::INFINITY, 0.5, Constraint::BurrauTheta),
        (0.5, f64::NAN, Constraint::KAboveLzBound),
    ] {
        assert_eq!(lz.validate(u, v), reject(failed), "Φ_θ,L_z at ({u}, {v})");
    }
    for (u, v, failed) in [
        (f64::NAN, 0.5, Constraint::BurrauTheta),
        (0.5, f64::INFINITY, Constraint::KNonNegative),
    ] {
        assert_eq!(k.validate(u, v), reject(failed), "Φ_θ,K at ({u}, {v})");
    }
}

#[test]
fn burrau_theta_validate() {
    check_validate(&theta_k(), &theta_lz());
}

negative_control!(
    burrau_theta_validate,
    "a θ range past π/2 must fail the check",
    expected = "Φ_θ,K at (1, 0)",
    check_validate(
        &BurrauThetaK {
            theta_range: [0.1, 1.6],
            ..theta_k()
        },
        &theta_lz()
    )
);

/// The flags, names and axes: `Φ_θ,K` and `Φ_θ,L_z` forbid `η_E` (their energy is the construction's), the δm strip
/// does not (a rest start); each name goes into the dump header; `θ` writes the configuration and the masses, `K` and
/// `L_z` the momenta, δm the masses; no axis is annotation-only; each states the normalised convention; and the stage's
/// decode ([`sample`], through [`ChartDecode`]) is each chart's own.
fn check_flags(forbids: [bool; 3], names: &str) {
    assert_eq!(forbids, [true, true, false], "the η_E flags");
    let mut h = String::new();
    write_dump_header(&mut h, &theta_k::<f64>()).unwrap();
    write_dump_header(&mut h, &theta_lz::<f32>()).unwrap();
    write_dump_header(&mut h, &delta_m::<f64>()).unwrap();
    assert_eq!(h, names, "the dump headers");
}

#[test]
fn burrau_theta_flags() {
    check_flags(
        [
            theta_k::<f64>().forbids_energy_normalisation(),
            theta_lz::<f64>().forbids_energy_normalisation(),
            delta_m::<f64>().forbids_energy_normalisation(),
        ],
        "chart: BurrauThetaK\nchart: BurrauThetaLz\nchart: BurrauThetaDeltaM\n",
    );
    let block = |config, momentum, mass| AxisMeta {
        touches: BlockTouch {
            config,
            momentum,
            mass,
        },
        annotation: false,
    };
    let theta = block(true, false, true);
    assert_eq!(theta_k::<f64>().axes(), [theta, block(false, true, false)]);
    assert_eq!(theta_lz::<f64>().axes(), [theta, block(false, true, false)]);
    assert_eq!(delta_m::<f64>().axes(), [theta, block(false, false, true)]);
    let conventions = [
        theta_k::<f64>().convention_statement(),
        theta_lz::<f64>().convention_statement(),
        delta_m::<f64>().convention_statement(),
    ];
    assert!(conventions
        .iter()
        .all(|s| *s == kernel::burrau::CONVENTION_STATEMENT));
    assert_eq!(
        theta_k::<f32>().convention(),
        kernel::burrau::Convention::Normalised
    );
    assert_eq!(
        theta_lz::<f32>().convention(),
        kernel::burrau::Convention::Normalised
    );
    assert_eq!(
        delta_m::<f32>().convention(),
        kernel::burrau::Convention::Normalised
    );
    let (k, lz, dm) = (theta_k::<f32>(), theta_lz::<f32>(), delta_m::<f32>());
    assert_eq!(
        sample::<_, Defaults, f32>(&k, 0.3, 0.6).ic,
        decode_theta_k(&k, 0.3, 0.6).0.ic
    );
    assert_eq!(
        sample::<_, Defaults, f32>(&lz, 0.3, 0.6).ic,
        decode_theta_lz(&lz, 0.3, 0.6).0.ic
    );
    assert_eq!(
        sample::<_, Defaults, f32>(&dm, 0.3, 0.6).ic,
        decode_delta_m(&dm, 0.3, 0.6).ic
    );
    assert_eq!(
        dm.decode_at::<Defaults, f32>(0.3, 0.6),
        decode_delta_m(&dm, 0.3, 0.6)
    );
    assert_eq!(k.map::<f32>(0.3, 0.6).z, Latent::new([0.0; 8]));
    assert_eq!(lz.map::<f32>(0.3, 0.6).z, Latent::new([0.0; 8]));
    assert_eq!(dm.map::<f32>(0.3, 0.6).z, Latent::new([0.0; 8]));
}

negative_control!(
    burrau_theta_flags,
    "a Φ_θ,L_z that allows η_E must fail the check",
    expected = "the η_E flags",
    check_flags([true, false, false], "")
);

// ── burrau_delta_m_strip ─────────────────────────────────────────────────────────────────────────────────────────────

/// The masses under check, `(chart, u, v) → m(u, v)`.
type Blend<R> = fn(&BurrauThetaDeltaM<R>, R, R) -> [R; 3];

/// The `v = 0` row's masses equal the Burrau masses at `ν(θ(u))` and the `v = 1` row's `m_target`, exactly, as the
/// chart gives them and as the decode carries them (`d.ic.m`), at f64 and f32 and for the default target, equal masses
/// `(1, 1, 1)/3`, and another; and in between each mass is the blend `(1 − v)·m_Burrau + v·m_target` within 2 eps.
fn check_rows<R: Q>(masses: Blend<R>) {
    let equal = R::one() / R::of(3.0);
    assert_eq!(
        BurrauThetaDeltaM::<R>::equal_masses(),
        [equal; 3],
        "the default target"
    );
    let other = BurrauThetaDeltaM {
        m_target: [R::of(0.5), R::of(0.25), R::of(0.25)],
        ..delta_m::<R>()
    };
    for chart in [delta_m::<R>(), other] {
        for i in 0..=32 {
            let u = R::of(i as f64 / 32.0);
            let burrau = embed(chart.nu(u)).m;
            let at = format!("u = {:e} at {}", u.f(), R::LABEL);
            assert_eq!(
                masses(&chart, u, R::zero()),
                burrau,
                "the v = 0 row at {at}"
            );
            assert_eq!(
                masses(&chart, u, R::one()),
                chart.m_target,
                "the v = 1 row at {at}"
            );
            assert_eq!(
                decode_delta_m(&chart, u, R::zero()).ic.m,
                burrau,
                "the decoded v = 0 row at {at}"
            );
            assert_eq!(
                decode_delta_m(&chart, u, R::one()).ic.m,
                chart.m_target,
                "the decoded v = 1 row at {at}"
            );
            for j in 1..8 {
                let v = j as f64 / 8.0;
                let m = masses(&chart, u, R::of(v));
                for k in 0..3 {
                    let want = (1.0 - v) * burrau[k].f() + v * chart.m_target[k].f();
                    assert!(
                        (m[k].f() - want).abs() <= 2.0 * R::eps(),
                        "m{k} at v = {v}, {at}: {:e}, not the blend {want:e}",
                        m[k].f()
                    );
                }
            }
        }
    }
}

#[test]
fn burrau_delta_m_strip_rows() {
    check_rows::<f64>(BurrauThetaDeltaM::masses);
    check_rows::<f32>(BurrauThetaDeltaM::masses);
}

negative_control!(
    burrau_delta_m_strip_rows,
    "a blend that runs the other way, v·m_Burrau + (1 − v)·m_target, must fail the check",
    expected = "the v = 0 row",
    check_rows::<f64>(|c, u, v| {
        let b = embed(c.nu(u)).m;
        let t = c.m_target;
        [0, 1, 2].map(|k| v * b[k] + (1.0 - v) * t[k])
    })
);

/// A δm decode under check.
type DeltaMDecode<R> = fn(&BurrauThetaDeltaM<R>, R, R) -> Decoded<R>;

/// The δm strip at `(u, v)` is the Burrau triangle at `ν(θ(u))` under the blended masses, at rest: the decoded
/// positions have the right angle at body 0 and the legs in the ratio `a : b` of the embed (within 64 eps), the CoM at
/// the origin and `I = 1` (within 16 eps); the Jacobi vectors are [`jacobi`]'s, `λ_x = −(m₁/M₀₁)·a/c`, so at `v = 0`
/// within 4 eps of §4.2's, `ρ`, the masses and the positions unchanged; every momentum is 0; the descriptor is the
/// shared one of the decoded IC; `Σmᵢ = 1` within 4 eps; and the `v = 0` row decodes as the Euclid
/// plane's rest start at the same `ν`, within 64 eps.
fn check_geometry<R: Q>(dec: DeltaMDecode<R>, u: f64, v: f64) {
    let chart = delta_m::<R>();
    let (u, v) = (R::of(u), R::of(v));
    let d = dec(&chart, u, v);
    let at = format!("(u, v) = ({:e}, {:e}) at {}", u.f(), v.f(), R::LABEL);
    let eps = R::eps();
    let r = d.ic.r.map(|p| p.map(|x| x.f()));
    let m = d.ic.m.map(|x| x.f());
    let leg = |i: usize| [r[i][0] - r[0][0], r[i][1] - r[0][1]];
    let (l1, l2) = (leg(1), leg(2));
    let n1 = l1[0].hypot(l1[1]);
    let n2 = l2[0].hypot(l2[1]);
    let dot = (l1[0] * l2[0] + l1[1] * l2[1]) / (n1 * n2);
    assert!(
        dot.abs() <= 64.0 * eps,
        "the angle at body 0 is not right at {at}: cos = {dot:e}"
    );
    let system = embed(chart.nu(u));
    let ratio = system.rho[0].f() / system.lambda[1].f();
    assert!(
        (n1 / n2 - ratio).abs() <= 64.0 * eps * ratio,
        "the legs' ratio {:e} is not a/b = {ratio:e} at {at}",
        n1 / n2
    );
    let com = [0, 1].map(|c| (0..3).map(|i| m[i] * r[i][c]).sum::<f64>());
    let inertia: f64 = (0..3)
        .map(|i| m[i] * (r[i][0].powi(2) + r[i][1].powi(2)))
        .sum();
    assert!(
        com[0].abs().max(com[1].abs()) <= 16.0 * eps,
        "the CoM {com:?} at {at}"
    );
    assert!(
        (inertia - 1.0).abs() <= 16.0 * eps,
        "I = {inertia:e} at {at}"
    );
    assert!(
        d.ic.p.iter().flatten().all(|x| x.f() == 0.0),
        "a momentum is not 0 at {at}"
    );
    assert!(
        (m.iter().sum::<f64>() - 1.0).abs() <= 4.0 * eps,
        "Σmᵢ at {at}"
    );
    let masses = from_masses(chart.masses(u, v));
    let under = jacobi(&system, &masses);
    let (rho, lambda) = (under.rho, under.lambda);
    let w = masses.m[1].f() / (masses.m[0].f() + masses.m[1].f());
    assert_eq!(rho, system.rho, "ρ at {at}");
    assert_eq!(
        (under.m, under.r),
        (system.m, system.r),
        "jacobi changed more than λ at {at}"
    );
    assert_eq!(
        d.descriptor,
        kernel::decode::descriptor::describe_decoded(&d.ic, &d.config),
        "the descriptor is not the decoded IC's, its rho_angle the configuration's (R-628) at {at}"
    );
    assert!(
        (lambda[0].f() + w * system.rho[0].f()).abs() <= 4.0 * eps,
        "λ_x at {at}"
    );
    assert_eq!(lambda[1], system.lambda[1], "λ_y at {at}");
    if v.f() == 0.0 {
        assert!(
            (lambda[0].f() - system.lambda[0].f()).abs() <= 4.0 * eps,
            "λ at v = 0 is not §4.2's at {at}"
        );
        let nu = chart.nu(u);
        let row = EuclidPlane {
            m_range: [R::one(), R::of(2.0)],
            nu_range: [nu, nu],
        };
        let rest = decode_plane(&row, R::zero());
        let gap = rest
            .ic
            .r
            .iter()
            .flatten()
            .zip(d.ic.r.iter().flatten())
            .map(|(a, b)| (a.f() - b.f()).abs())
            .fold(0.0, f64::max);
        assert!(
            gap <= 64.0 * eps,
            "the v = 0 row is {gap:e} from the Euclid plane's at {at}"
        );
    }
}

#[test]
fn burrau_delta_m_strip_geometry() {
    for &u in &EDGES {
        for &v in &EDGES {
            check_geometry::<f64>(decode_delta_m, u, v);
            check_geometry::<f32>(decode_delta_m, u, v);
        }
    }
    prop::run(&(0.0f64..=1.0, 0.0f64..=1.0), |(u, v)| {
        check_geometry::<f64>(decode_delta_m, u, v);
        check_geometry::<f32>(decode_delta_m, u, v);
        Ok(())
    });
}

negative_control!(
    burrau_delta_m_strip_geometry,
    "the Burrau masses' λ under the blended masses must fail the check",
    expected = "is not right",
    check_geometry::<f64>(
        |c, u, v| {
            let mut d = decode_delta_m(c, u, v);
            let s = embed(c.nu(u));
            let masses = from_masses(c.masses(u, v));
            d.ic.r = kernel::decode::config::from_jacobi(&masses, s.rho, s.lambda).r;
            d
        },
        0.2,
        1.0
    )
);

/// Validation on the δm strip: inside `[0,1]²` every point is `Valid`; past it the blend continues, valid while
/// every mass is positive (`v = 2` toward equal masses) and rejected where one is zero or negative (`MassPositive`;
/// `v = 4`, `v = −3`, and either side of the `v` where `m₀` reaches 0); `θ ∉ (0, π/2)` and a non-finite `u` rejected
/// (`BurrauTheta`), a non-finite `v` naming `MassPositive`; a `θ` so small that `ν` rounds to 1, at `v = 0`, rejected
/// for its zero Burrau mass (`MassPositive`).
fn check_delta_m_validate(c: &BurrauThetaDeltaM<f64>) {
    let reject = |failed| ValidationResult::Reject { failed };
    for &x in &EDGES {
        for &y in &EDGES {
            assert_eq!(
                c.validate(x, y),
                ValidationResult::Valid,
                "δm at ({x}, {y})"
            );
        }
    }
    assert_eq!(c.validate(0.0, 2.0), ValidationResult::Valid, "δm at v = 2");
    for v in [4.0, -3.0, f64::NAN] {
        assert_eq!(
            c.validate(0.0, v),
            reject(Constraint::MassPositive),
            "δm at v = {v}"
        );
    }
    // The mass that reaches 0 first past v = 1 is m₀ (the heaviest, c/(a+b+c)), at v = 1 + m_t/(m_B − m_t).
    let b = embed(c.nu(0.0f64)).m;
    let zero_at = 1.0 + (1.0 / 3.0) / (b[0] - 1.0 / 3.0);
    assert_eq!(
        c.validate(0.0, zero_at * (1.0 + 1e-9)),
        reject(Constraint::MassPositive)
    );
    assert_eq!(
        c.validate(0.0, zero_at * (1.0 - 1e-9)),
        ValidationResult::Valid
    );
    let wide = BurrauThetaDeltaM {
        theta_range: [0.0, 1.0],
        ..*c
    };
    for theta in [0.0, -0.5, FRAC_PI_2.next_up(), 2.0] {
        assert_eq!(
            wide.validate(theta, 0.5),
            reject(Constraint::BurrauTheta),
            "δm at θ = {theta}"
        );
    }
    for theta in [FRAC_PI_4, 1.0, FRAC_PI_2 - 1e-8] {
        assert_eq!(
            wide.validate(theta, 0.5),
            ValidationResult::Valid,
            "δm at θ = {theta}"
        );
    }
    assert_eq!(
        wide.validate(f64::NAN, 0.5),
        reject(Constraint::BurrauTheta)
    );
    // θ = 10⁻¹⁷: ν rounds to 1, so the Burrau masses' lightest is 0, and the v = 0 row's blend has a zero mass.
    assert_eq!(wide.validate(1e-17, 0.0), reject(Constraint::MassPositive));
}

#[test]
fn burrau_delta_m_strip_validate() {
    check_delta_m_validate(&delta_m());
}

negative_control!(
    burrau_delta_m_strip_validate,
    "a target with a zero mass must fail the check",
    expected = "δm at (0, 1)",
    check_delta_m_validate(&BurrauThetaDeltaM {
        m_target: [0.5, 0.5, 0.0],
        ..delta_m()
    })
);

// ── burrau_quotients ─────────────────────────────────────────────────────────────────────────────────────────────────

/// The `system_image` values and labels: the Euclid plane at its default range and the `(ν, K)` chart on it are
/// `DoubleCover`, and so are the acute-angle charts on their default range, which reaches both sides of `π/4`; a range
/// on one side of `π/4`, the fold's, is bijective, so the two values differ; a `ν` range reaching both sides of
/// `√2 − 1` is `DoubleCover`, one ending at it or on one side bijective; each label shows the chart's name, its value
/// and its quotient, "shape × labelling" or "shape only".
fn check_images(full: SystemImage, folded: SystemImage, label: &str) {
    assert_eq!(
        full,
        SystemImage::DoubleCover,
        "the full-range chart's system_image"
    );
    assert_eq!(
        folded,
        SystemImage::Bijective,
        "the folded chart's system_image"
    );
    assert_ne!(full, folded);
    assert_eq!(
        label,
        "EuclidPlane · system_image DoubleCover · shape × labelling: both leg orderings, a shape covered twice as two \
         labelled systems",
        "the Euclid plane's label"
    );
}

#[test]
fn burrau_quotients_system_image() {
    let p = plane();
    let folded = BurrauThetaK {
        theta_range: [BURRAU_THETA_MIN.number(), FRAC_PI_4],
        ..theta_k::<f64>()
    };
    check_images(
        p.system_image(),
        folded.system_image(),
        &p.label().to_string(),
    );
    let shape_only = "shape only: one leg ordering, each shape covered once";
    let both =
        "shape × labelling: both leg orderings, a shape covered twice as two labelled systems";
    for (label, name) in [
        (theta_k::<f64>().label(), "BurrauThetaK"),
        (theta_lz::<f64>().label(), "BurrauThetaLz"),
        (delta_m::<f64>().label(), "BurrauThetaDeltaM"),
    ] {
        assert_eq!(
            label,
            ChartLabel {
                name,
                image: SystemImage::DoubleCover,
                quotient: both
            }
        );
        assert_eq!(
            label.to_string(),
            format!("{name} · system_image DoubleCover · {both}")
        );
    }
    assert_eq!(theta_lz::<f32>().system_image(), SystemImage::DoubleCover);
    assert_eq!(delta_m::<f32>().system_image(), SystemImage::DoubleCover);
    assert_eq!(
        folded.label().to_string(),
        format!("BurrauThetaK · system_image bijective · {shape_only}")
    );
    for (range, image) in [
        ([0.1, FRAC_PI_4], SystemImage::Bijective),
        ([FRAC_PI_4, 1.5], SystemImage::Bijective),
        ([0.1, FRAC_PI_4.next_up()], SystemImage::DoubleCover),
        ([FRAC_PI_4.next_down(), 1.5], SystemImage::DoubleCover),
    ] {
        assert_eq!(theta_image(range), image, "θ range {range:?}");
    }
    let full = nu_k([EUCLID_NU_MIN.number(), EUCLID_NU_MAX.number()]);
    assert_eq!(full.system_image(), SystemImage::DoubleCover);
    assert!(full
        .label()
        .to_string()
        .starts_with("Burrau · system_image DoubleCover · shape × labelling"));
    let s = isosceles_nu();
    assert_eq!(s, 2.0f64.sqrt() - 1.0);
    assert!((acute_angle(s) - FRAC_PI_4).abs() <= 2.0 * f64::EPSILON);
    for (range, image) in [
        ([s, 0.9], SystemImage::Bijective),
        ([0.1, s], SystemImage::Bijective),
        ([0.5, 0.9], SystemImage::Bijective),
        ([0.1, 0.3], SystemImage::Bijective),
        ([s.next_down(), 0.9], SystemImage::DoubleCover),
        ([0.1, s.next_up()], SystemImage::DoubleCover),
        ([0.3, 0.5], SystemImage::DoubleCover),
    ] {
        assert_eq!(nu_image(range), image, "ν range {range:?}");
        assert_eq!(nu_k(range).system_image(), image, "(ν, K) on {range:?}");
        let e = EuclidPlane {
            nu_range: range,
            ..plane()
        };
        assert_eq!(e.system_image(), image, "Euclid plane on {range:?}");
    }
    assert_eq!(
        EuclidPlane {
            nu_range: [0.5, 0.9],
            ..plane()
        }
        .label()
        .to_string(),
        format!("EuclidPlane · system_image bijective · {shape_only}")
    );
    assert_eq!(SystemImage::NToOne(2).to_string(), "2-to-1");
    assert_eq!(SystemImage::RayDegenerate.to_string(), "ray-degenerate");
}

negative_control!(
    burrau_quotients_system_image,
    "a Euclid plane labelled bijective must fail the check",
    expected = "the full-range chart's system_image",
    check_images(
        SystemImage::Bijective,
        SystemImage::Bijective,
        "EuclidPlane · system_image bijective"
    )
);

/// The shape-fraction guard under check.
type Guard = fn(SystemImage) -> Result<(), StatisticRefused>;

/// The guard refuses a shape fraction on the full-range charts (the Euclid plane and the acute-angle charts at their
/// default ranges, `DoubleCover`) and on a ray-degenerate one, and admits it on a folded acute-angle chart (bijective)
/// and on an n-to-1 chart.
fn check_guard(guard: Guard) {
    assert_eq!(
        guard(plane().system_image()),
        Err(StatisticRefused::ShapeFractionOnDoubleCover),
        "a shape fraction on the full-range chart"
    );
    assert_eq!(
        guard(nu_k([EUCLID_NU_MIN.number(), EUCLID_NU_MAX.number()]).system_image()),
        Err(StatisticRefused::ShapeFractionOnDoubleCover),
        "a shape fraction on the full-range (ν, K) chart"
    );
    for image in [
        theta_k::<f64>().system_image(),
        theta_lz::<f64>().system_image(),
        delta_m::<f64>().system_image(),
    ] {
        assert_eq!(
            guard(image),
            Err(StatisticRefused::ShapeFractionOnDoubleCover),
            "a shape fraction on a full-range acute-angle chart"
        );
    }
    assert_eq!(
        guard(SystemImage::RayDegenerate),
        Err(StatisticRefused::ShapeFractionOnRayDegenerate)
    );
    let folded = BurrauThetaK {
        theta_range: [BURRAU_THETA_MIN.number(), FRAC_PI_4],
        ..theta_k::<f64>()
    };
    for image in [folded.system_image(), SystemImage::NToOne(2)] {
        assert_eq!(guard(image), Ok(()), "a shape fraction on {image}");
    }
}

#[test]
fn burrau_quotients_fraction_guard() {
    check_guard(admit_shape_fraction);
}

negative_control!(
    burrau_quotients_fraction_guard,
    "a guard that admits every chart must fail the check",
    expected = "a shape fraction on the full-range chart",
    check_guard(|_| Ok(()))
);

// ── burrau_acute_full_range ──────────────────────────────────────────────────────────────────────────────────────

/// The leg swap on a decoded state: bodies 1 and 2 exchanged (each mass the side opposite its body, so the legs `a` and
/// `b` swap with them), then mirrored, since exchanging two vertices of a triangle reverses its orientation. Signed `C`
/// removes rotation but not the mirror, so neither part alone is a symmetry of these charts.
fn leg_swap(ic: &kernel::decode::Ic<f64>) -> kernel::decode::Ic<f64> {
    let mut out = *ic;
    out.m.swap(1, 2);
    out.r.swap(1, 2);
    out.p.swap(1, 2);
    out.r = out.r.map(|r| [r[0], -r[1]]);
    out.p = out.p.map(|p| [p[0], -p[1]]);
    out
}

/// The bare body swap 1 ↔ 2, not mirrored.
fn swap_only(ic: &kernel::decode::Ic<f64>) -> kernel::decode::Ic<f64> {
    let mut out = *ic;
    out.m.swap(1, 2);
    out.r.swap(1, 2);
    out.p.swap(1, 2);
    out
}

/// The bare mirror, no swap.
fn mirror_only(ic: &kernel::decode::Ic<f64>) -> kernel::decode::Ic<f64> {
    let mut out = *ic;
    out.r = out.r.map(|r| [r[0], -r[1]]);
    out.p = out.p.map(|p| [p[0], -p[1]]);
    out
}

/// `max |a − b|` over the masses, positions and momenta of two states, after signed `C` on each.
fn signed_c_distance(a: &kernel::decode::Ic<f64>, b: &kernel::decode::Ic<f64>) -> f64 {
    let (a, b) = (
        kernel::canon::canonicalise(a).ic,
        kernel::canon::canonicalise(b).ic,
    );
    let flat = |x: &kernel::decode::Ic<f64>| {
        let mut v: Vec<f64> = x.m.to_vec();
        v.extend(x.r.iter().flatten());
        v.extend(x.p.iter().flatten());
        v
    };
    flat(&a)
        .iter()
        .zip(flat(&b))
        .map(|(x, y)| (x - y).abs())
        .fold(0.0, f64::max)
}

/// One acute-angle chart as the full-range check reads it: its decode, its validation, and the twin of `(u, v)`.
struct FullRange<'a> {
    name: &'static str,
    decode: Box<dyn Fn(f64, f64) -> kernel::decode::Ic<f64> + 'a>,
    valid: Box<dyn Fn(f64, f64) -> bool + 'a>,
    twin: fn(f64, f64) -> (f64, f64),
}

/// The twin tolerance: signed `C` of the decode at the twin against signed `C` of the leg-swap image, absolute, on
/// quantities of magnitude ≤ about 10 (positions at `I = 1` with a lightest mass of 1/64): a few hundred eps of
/// rounding through the decode and `C`, times the states' sensitivity.
const TWIN_TOL: f64 = 1e-11;

/// On a 33 × 33 grid with its edges, each chart decodes `θ` and `π/2 − θ` to the same triangle with its legs swapped:
/// both points are valid, signed `C` of the decode at the twin is signed `C` of [`leg_swap`] of the decode within
/// [`TWIN_TOL`], and neither the bare swap nor the bare mirror is (each off by more than 1e-3 somewhere on the grid).
/// `image` is the leg swap under check.
fn check_full_range(
    charts: &[FullRange<'_>],
    image: fn(&kernel::decode::Ic<f64>) -> kernel::decode::Ic<f64>,
) {
    for c in charts {
        let (mut swap_gap, mut mirror_gap, mut worst) = (0.0f64, 0.0f64, 0.0f64);
        for i in 0..=32 {
            for j in 0..=32 {
                let (u, v) = (i as f64 / 32.0, j as f64 / 32.0);
                let (tu, tv) = (c.twin)(u, v);
                assert!(
                    (c.valid)(u, v) && (c.valid)(tu, tv),
                    "{}: ({u}, {v}) or its twin ({tu}, {tv}) is not drawn",
                    c.name
                );
                let here = (c.decode)(u, v);
                let there = (c.decode)(tu, tv);
                let d = signed_c_distance(&image(&here), &there);
                assert!(
                    d <= TWIN_TOL,
                    "{}: the twin of ({u}, {v}) at ({tu}, {tv}) is not its leg swap: {d:e}",
                    c.name
                );
                worst = worst.max(d);
                swap_gap = swap_gap.max(signed_c_distance(&swap_only(&here), &there));
                mirror_gap = mirror_gap.max(signed_c_distance(&mirror_only(&here), &there));
            }
        }
        eprintln!(
            "{}: twin against leg swap {worst:e} (tolerance {TWIN_TOL:e}); bare swap {swap_gap:e}, bare mirror {mirror_gap:e}",
            c.name
        );
        assert!(
            swap_gap > 1e-3 && mirror_gap > 1e-3,
            "{}: the bare swap ({swap_gap:e}) or the bare mirror ({mirror_gap:e}) matches the twin",
            c.name
        );
    }
}

/// The three charts on `[θ_min, π/2 − θ_min]` at f64, symmetric about `π/4` to f64's rounding, so `u ↦ 1 − u` is
/// `θ ↦ π/2 − θ`; a point is drawn where the chart's validation finds it `Valid` and, with `fold`, also `θ ≤ π/4`.
fn full_range_charts(fold: bool) -> [FullRange<'static>; 3] {
    let range = [
        BURRAU_THETA_MIN.number(),
        FRAC_PI_2 - BURRAU_THETA_MIN.number(),
    ];
    let k = BurrauThetaK {
        theta_range: range,
        ..theta_k::<f64>()
    };
    let lz = BurrauThetaLz {
        theta_range: range,
        ..theta_lz::<f64>()
    };
    let dm = BurrauThetaDeltaM {
        theta_range: range,
        ..delta_m::<f64>()
    };
    let folded = move |u: f64| fold && k.theta(u) > FRAC_PI_4;
    [
        FullRange {
            name: "Φ_θ,K",
            decode: Box::new(move |u, v| decode_theta_k(&k, u, v).0.ic),
            valid: Box::new(move |u, v| k.validate(u, v) == ValidationResult::Valid && !folded(u)),
            twin: |u, v| (1.0 - u, v),
        },
        // The mirror reverses `L_z`, so the twin is on the row `L_z → −L_z`.
        FullRange {
            name: "Φ_θ,L_z",
            decode: Box::new(move |u, v| decode_theta_lz(&lz, u, v).0.ic),
            valid: Box::new(move |u, v| lz.validate(u, v) == ValidationResult::Valid && !folded(u)),
            twin: |u, v| (1.0 - u, 1.0 - v),
        },
        FullRange {
            name: "δm",
            decode: Box::new(move |u, v| decode_delta_m(&dm, u, v).ic),
            valid: Box::new(move |u, v| dm.validate(u, v) == ValidationResult::Valid && !folded(u)),
            twin: |u, v| (1.0 - u, v),
        },
    ]
}

#[test]
fn burrau_acute_full_range() {
    check_full_range(&full_range_charts(false), leg_swap);
    // The default range at f32: every point of the grid and its twin decode to positive masses and finite states.
    for i in 0..=32 {
        for j in 0..=32 {
            let (u, v) = (i as f32 / 32.0, j as f32 / 32.0);
            for d in [
                decode_theta_k(&theta_k::<f32>(), u, v).0,
                decode_theta_lz(&theta_lz::<f32>(), u, v).0,
                decode_delta_m(&delta_m::<f32>(), u, v),
            ] {
                assert!(
                    d.ic.m.iter().all(|m| *m > 0.0)
                        && d.ic
                            .r
                            .iter()
                            .chain(&d.ic.p)
                            .flatten()
                            .all(|x| x.is_finite()),
                    "f32 at ({u}, {v}): {:?}",
                    d.ic
                );
            }
        }
    }
}

negative_control!(
    burrau_acute_full_range,
    "the fold left in, θ past π/4 not drawn, must fail the check",
    expected = "or its twin",
    check_full_range(&full_range_charts(true), leg_swap)
);

/// The second control arm: the leg swap undeclared, the bare body swap in its place.
#[cfg(feature = "controls")]
mod burrau_acute_full_range_swap_undeclared {
    use super::*;

    #[test]
    #[should_panic(expected = "is not its leg swap")]
    fn negative_control() {
        validation::control::run("is not its leg swap", || {
            check_full_range(&full_range_charts(false), swap_only)
        })
    }
}

/// The Burrau acute-angle charts, written from the spec (chart_reference §4.2, §4.3, §4.5, §5.4;
/// chart_decoder_contract Part 5), not from the implementation. Every decode check runs at f64 and f32 natively.
/// - `theta_nu`: `ν(θ)` is `sec θ − tan θ` (computed here directly, not as `cos/(1 + sin)`),
///   inverts `θ(ν) = atan2(1 − ν², 2ν)` on `(0, π/2)`, maps it onto `(0, 1)`, and the triangle with
///   §4.3's sides `(1 − ν², 2ν, 1 + ν²)` has acute angle `θ`.
/// - `theta_k`: `Φ_θ,K`'s decoded IC, read *geometrically*: right angle at body 0, the acute
///   angle at body 2 equal to `θ(u) = θ_min + (θ_max − θ_min)u`, each mass the side opposite its body over the
///   perimeter (§4.2), CoM at the origin, `I = 1` (§0.5), `Σp = 0`, `L_z(p) = 0`, `K(p) = K_max·v^γ_K`.
/// - `theta_lz`: `Φ_θ,L_z` at the register's proposed defaults: the same
///   geometry, `K(p) = K` at every `v`, `L_z(p) = (2v − 1)·λ_L·√(2IK)`, `|L_z| ≤ √(2IK)` with `I` measured on the
///   decode, and `validate` `Valid` on the whole grid, the edges of `[0,1]²` included.
/// - `delta_m`: the `v = 0` row's masses are the Burrau masses (computed here from the sides),
///   the `v = 1` row's `m_target` (default equal masses, and a non-default target), the blend linear between, `Σm = 1`,
///   every momentum 0, and the triangle the Burrau one (right angle at 0, angle `θ(u)` at 2) with the CoM of the
///   *blended* masses at the origin.
/// - `flags`: `Φ_θ,K` and `Φ_θ,L_z` forbid energy normalisation, the δm strip (a rest start) allows it (§0.6,
///   §4.5).
/// - `quotients`: a brute-force multiplicity count (does some shape appear twice in the chart's
///   `ν` range, through the leg swap `ν ↦ (1 − ν)/(1 + ν)`, checked to swap the legs?) decides `DoubleCover` against
///   bijective, on the Euclid plane's defaults, on several `(ν, K)` ranges, on the acute-angle charts' full range and on
///   a folded one; the values differ, each label shows its value and quotient ("shape × labelling" / "shape only",
///   §4.5), and the shape-fraction guard refuses the full-range charts and admits the folded one.
/// - `past_the_square` (§5.4): `θ` past `0` gives `ν > 1`, a negative mass, and is
///   refused; `θ` in `(π/4, π/2)` (the other leg ordering) is valid; `θ` past `π/2` gives `ν < 0`, a negative mass, and
///   is refused; δm past `v = 1` keeps `Σm = 1` and is valid until a
///   mass reaches 0, then refused; `L_z` past its edge at `λ_L < 1` stays feasible, at `λ_L = 1` it is not `Valid`.
///
/// **Tolerances.** The construction's `Σp`, `L_z` and `K` residuals are the decoder's proposed per-precision
/// tolerances (as `invariant_construction.rs` states them: 4, 4 and 8 eps). The geometric bounds are rounding bounds of
/// a few operations on quantities of magnitude ≤ 1 (positions with `I = 1`, masses, angles ≤ π/2): [`RND`] = 64 eps
/// absolute. `ν(θ)`'s are 16 eps, a handful of operations with no cancellation on `(0, π/2)` in either form.
///
/// **Domain** (pitfalls §10): the stateless decode, inputs held fixed; no trajectory. Each test has a registered
/// negative control naming the panic it expects.
mod acute_charts {
    use std::f64::consts::{FRAC_PI_2, FRAC_PI_4};
    use std::fmt::Debug;

    use kernel::chart::burrau_acute::{nu_of, theta_of};
    use kernel::chart::invariant::WarpReal;
    use kernel::chart::{
        admit_shape_fraction, Burrau, BurrauThetaDeltaM, BurrauThetaK, BurrauThetaLz, Chart,
        ChartDecode, Constraint, EuclidPlane, SystemImage, ValidationResult,
    };
    use kernel::decode::Decoded;
    use kernel::generated::links::{Defaults, LinkReal};
    use kernel::payload::PayloadReal;
    use validation::{
        negative_control, BURRAU_THETA_LZ_FRACTION, BURRAU_THETA_LZ_K, BURRAU_THETA_MAX,
        BURRAU_THETA_MIN, EUCLID_M_MAX, EUCLID_M_MIN, EUCLID_NU_MAX, EUCLID_NU_MIN, GAMMA_K, K_MAX,
    };

    /// Geometric rounding bound, eps, absolute (the module's note).
    const RND: f64 = 64.0;
    /// `|Σpᵢ|` in units of `eps·Σ|pᵢ|` (proposed).
    const TOL_P: f64 = 4.0;
    /// `|L_z(p) − L_z|` in units of `eps·(|L_z| + √(2K*))` (proposed).
    const TOL_L: f64 = 4.0;
    /// `|K(p) − K*|` in units of `eps·K*` (proposed).
    const TOL_K: f64 = 8.0;

    /// The coordinates every check visits, edges included.
    const GRID: [f64; 7] = [0.0, 0.125, 0.25, 0.5, 0.625, 0.875, 1.0];

    trait Q: LinkReal + PayloadReal + WarpReal + Copy + Debug + Into<f64> + From<Self> {
        const EPS: f64;
        const LABEL: &'static str;
        fn of(x: f64) -> Self;
    }

    impl Q for f64 {
        const EPS: f64 = f64::EPSILON;
        const LABEL: &'static str = "f64";
        fn of(x: f64) -> Self {
            x
        }
    }

    impl Q for f32 {
        const EPS: f64 = f32::EPSILON as f64;
        const LABEL: &'static str = "f32";
        fn of(x: f64) -> Self {
            x as f32
        }
    }

    // ── References, computed here from the corpus's formulae ────────────────────────────────────────────────────────

    /// §4.3's normalised sides `(a, b, c) = (1 − ν², 2ν, 1 + ν²)`.
    fn sides(nu: f64) -> [f64; 3] {
        [1.0 - nu * nu, 2.0 * nu, 1.0 + nu * nu]
    }

    /// §4.2's Burrau masses: each mass its opposite side over the perimeter, `(c, b, a)/(a + b + c)`.
    fn burrau_masses(nu: f64) -> [f64; 3] {
        let [a, b, c] = sides(nu);
        let p = a + b + c;
        [c / p, b / p, a / p]
    }

    /// `ν(θ) = sec θ − tan θ`, as `tan(π/4 − θ/2)`, the same function: computed directly, `sec θ` and `tan θ` both grow
    /// without bound as `θ → π/2` and their difference cancels.
    fn nu_ref(theta: f64) -> f64 {
        (FRAC_PI_4 - theta / 2.0).tan()
    }

    /// The angle at vertex `i` of the triangle `r`, between the other two.
    fn angle_at(r: [[f64; 2]; 3], i: usize) -> f64 {
        let (j, k) = ((i + 1) % 3, (i + 2) % 3);
        let e = [r[j][0] - r[i][0], r[j][1] - r[i][1]];
        let f = [r[k][0] - r[i][0], r[k][1] - r[i][1]];
        (e[0] * f[1] - e[1] * f[0])
            .abs()
            .atan2(e[0] * f[0] + e[1] * f[1])
    }

    fn wide<R: Q>(d: &Decoded<R>) -> ([f64; 3], [[f64; 2]; 3], [[f64; 2]; 3]) {
        let m = d.ic.m.map(Into::into);
        let r = d.ic.r.map(|x| x.map(Into::into));
        let p = d.ic.p.map(|x| x.map(Into::into));
        (m, r, p)
    }

    /// What a decode must be: the triangle at acute angle `theta`, the masses `m`, `L_z` and `K`.
    struct Want {
        theta: f64,
        m: [f64; 3],
        lz: f64,
        k: f64,
    }

    /// Checks the decode `d` against `want` (the module's note).
    fn check_decode<R: Q>(d: &Decoded<R>, want: &Want, at: &str) {
        let eps = R::EPS;
        let tag = format!("{} at {at}", R::LABEL);
        let (m, r, p) = wide(d);
        for (i, (got, w)) in m.iter().zip(want.m).enumerate() {
            assert!(
                (got - w).abs() <= RND * eps,
                "{tag}: mass {i} = {got} is not {w}"
            );
        }
        assert!(
            (m.iter().sum::<f64>() - 1.0).abs() <= RND * eps,
            "{tag}: Σm ≠ 1"
        );
        assert!(
            (angle_at(r, 0) - FRAC_PI_2).abs() <= RND * eps,
            "{tag}: the right angle is not at body 0: {}",
            angle_at(r, 0)
        );
        assert!(
            (angle_at(r, 2) - want.theta).abs() <= RND * eps,
            "{tag}: the acute angle at body 2 is {}, not θ = {}",
            angle_at(r, 2),
            want.theta
        );
        let com = [0, 1].map(|x| (0..3).map(|i| m[i] * r[i][x]).sum::<f64>());
        assert!(
            com.iter().all(|c| c.abs() <= RND * eps),
            "{tag}: the CoM {com:?} is not at the origin"
        );
        let inertia: f64 = (0..3)
            .map(|i| m[i] * (r[i][0] * r[i][0] + r[i][1] * r[i][1]))
            .sum();
        assert!(
            (inertia - 1.0).abs() <= RND * eps,
            "{tag}: I = {inertia} is not 1"
        );
        let sum = [0, 1].map(|x| (0..3).map(|i| p[i][x]).sum::<f64>());
        let scale: f64 = p.iter().flatten().map(|x| x.abs()).sum();
        assert!(
            sum.iter()
                .all(|s| s.abs() <= TOL_P * eps * scale.max(f64::MIN_POSITIVE)),
            "{tag}: Σp = {sum:?}"
        );
        let lz: f64 = (0..3).map(|i| r[i][0] * p[i][1] - r[i][1] * p[i][0]).sum();
        let kin: f64 = (0..3)
            .map(|i| (p[i][0] * p[i][0] + p[i][1] * p[i][1]) / (2.0 * m[i]))
            .sum();
        assert!(
            (lz - want.lz).abs() <= TOL_L * eps * (want.lz.abs() + (2.0 * want.k).sqrt()),
            "{tag}: L_z(p) = {lz}, not {}",
            want.lz
        );
        assert!(
            (kin - want.k).abs() <= TOL_K * eps * want.k,
            "{tag}: K(p) = {kin}, not {}",
            want.k
        );
    }

    fn theta_range() -> [f64; 2] {
        [BURRAU_THETA_MIN.number(), BURRAU_THETA_MAX.number()]
    }

    /// `θ(u)` on the chart's own (precision-rounded) range.
    fn theta_lin<R: Q>(range: [R; 2], u: f64) -> f64 {
        let [lo, hi]: [f64; 2] = range.map(Into::into);
        lo + (hi - lo) * u
    }

    // ── theta_nu ─────────────────────────────────────────────────────────────────────────────────────────────

    type Fun = fn(f64) -> f64;

    /// `nu` is `sec − tan` and `theta` inverts it on `(0, π/2)` (the module's note).
    fn check_theta_nu(nu: Fun, theta: Fun) {
        let iso = 2f64.sqrt() - 1.0;
        let n = 4096;
        let mut thetas: Vec<f64> = (1..n).map(|k| FRAC_PI_2 * k as f64 / n as f64).collect();
        thetas.extend([
            1e-6,
            1e-3,
            BURRAU_THETA_MIN.number(),
            BURRAU_THETA_MAX.number(),
        ]);
        let mut last = f64::INFINITY;
        let mut sorted = thetas.clone();
        sorted.sort_by(f64::total_cmp);
        for t in sorted {
            let v = nu(t);
            assert!(
                (v - nu_ref(t)).abs() <= 16.0 * f64::EPSILON,
                "ν({t}) = {v} is not sec θ − tan θ = {}",
                nu_ref(t)
            );
            assert!(
                (theta(v) - t).abs() <= 16.0 * f64::EPSILON,
                "θ(ν({t})) = {} does not invert ν",
                theta(v)
            );
            let [a, b, _] = sides(v);
            assert!(
                (a.atan2(b) - t).abs() <= 16.0 * f64::EPSILON,
                "the triangle at ν({t}) has acute angle {}",
                a.atan2(b)
            );
            assert!(v > 0.0 && v < 1.0, "ν({t}) = {v} is outside (0, 1)");
            assert!(v < last, "ν is not decreasing across (0, π/2) at θ = {t}");
            last = v;
        }
        assert!(
            (nu(FRAC_PI_4) - iso).abs() <= 4.0 * f64::EPSILON,
            "ν(π/4) is not √2 − 1"
        );
        assert!(
            (nu(0.75f64.atan()) - 0.5).abs() <= 4.0 * f64::EPSILON,
            "ν(arctan(3/4)) is not the classical 1/2"
        );
    }

    #[test]
    fn theta_nu() {
        check_theta_nu(nu_of::<f64>, theta_of::<f64>);
        // f32: the same source, within f32's rounding.
        for k in 1..512 {
            let t = FRAC_PI_2 * k as f64 / 512.0;
            let v = nu_of(t as f32) as f64;
            assert!(
                (v - nu_ref(t as f32 as f64)).abs() <= 16.0 * f32::EPSILON as f64,
                "f32 ν({t}) = {v}"
            );
            let back = theta_of(v as f32) as f64;
            assert!(
                (back - t).abs() <= 16.0 * f32::EPSILON as f64,
                "f32 θ(ν({t})) = {back}"
            );
        }
    }

    negative_control!(
        theta_nu,
        "sec θ + tan θ, the wrong sign, is not the acute-angle axis",
        expected = "is not sec θ − tan θ",
        check_theta_nu(|t| 1.0 / t.cos() + t.tan(), theta_of::<f64>)
    );

    // ── theta_k ──────────────────────────────────────────────────────────────────────────────────────────────

    fn theta_k<R: Q>() -> BurrauThetaK<R> {
        BurrauThetaK {
            theta_range: theta_range().map(R::of),
            k_max: R::of(K_MAX.number()),
            gamma_k: R::of(GAMMA_K.number()),
        }
    }

    fn check_theta_k<R: Q>(chart: &BurrauThetaK<R>, expect_range: [f64; 2])
    where
        f64: From<R>,
    {
        let (k_max, gamma): (f64, f64) = (chart.k_max.into(), chart.gamma_k.into());
        let range: [R; 2] = expect_range.map(R::of);
        for &u in &GRID {
            for &v in &GRID {
                let theta = theta_lin(range, u);
                let d = chart.decode_at::<Defaults, R>(R::of(u), R::of(v));
                let want = Want {
                    theta,
                    m: burrau_masses(nu_ref(theta)),
                    lz: 0.0,
                    k: k_max * v.powf(gamma),
                };
                check_decode(&d, &want, &format!("Φ_θ,K ({u}, {v})"));
            }
        }
    }

    #[test]
    fn theta_k_test() {
        check_theta_k(&theta_k::<f64>(), theta_range());
        check_theta_k(&theta_k::<f32>(), theta_range());
        // Another range and warp, inside the fold.
        let other = BurrauThetaK {
            theta_range: [0.2, 0.6],
            k_max: 0.5,
            gamma_k: 1.5,
        };
        check_theta_k(&other, [0.2, 0.6]);
    }

    negative_control!(
    theta_k_test,
    "a θ axis swept backwards (θ_max at u = 0) is not θ(u) = θ_min + (θ_max − θ_min)u: its masses are θ_max's",
    expected = "f64 at Φ_θ,K (0, 0): mass 0 =",
    check_theta_k(
        &BurrauThetaK {
            theta_range: [0.6, 0.2],
            k_max: 0.5,
            gamma_k: 1.5,
        },
        [0.2, 0.6]
    )
);

    negative_control!(
        theta_k_lz,
        "a decode with L_z ≠ 0 (Φ_θ,L_z at v = 1) fails Φ_θ,K's L_z = 0",
        expected = "L_z(p) =",
        {
            let lz = theta_lz::<f64>();
            let theta = theta_lin(lz.theta_range, 0.5);
            check_decode(
                &lz.decode_at::<Defaults, f64>(0.5, 1.0),
                &Want {
                    theta,
                    m: burrau_masses(nu_ref(theta)),
                    lz: 0.0,
                    k: BURRAU_THETA_LZ_K.number(),
                },
                "control",
            )
        }
    );

    negative_control!(
    theta_k_angle,
    "a decode whose acute angle is not the one asked for fails the geometric check, masses aside",
    expected = "the acute angle at body 2 is",
    {
        let k = theta_k::<f64>();
        let theta = theta_lin(k.theta_range, 0.5);
        check_decode(
            &k.decode_at::<Defaults, f64>(0.5, 0.5),
            &Want {
                theta: theta + 1e-3,
                m: burrau_masses(nu_ref(theta)),
                lz: 0.0,
                k: K_MAX.number() * 0.25,
            },
            "control",
        )
    }
);

    // ── theta_lz ─────────────────────────────────────────────────────────────────────────────────────────────

    fn theta_lz<R: Q>() -> BurrauThetaLz<R> {
        BurrauThetaLz {
            theta_range: theta_range().map(R::of),
            k: R::of(BURRAU_THETA_LZ_K.number()),
            lz_fraction: R::of(BURRAU_THETA_LZ_FRACTION.number()),
        }
    }

    /// `Φ_θ,L_z`'s decodes hold `K` at `k_fixed` and sweep `L_z` linearly, feasibly.
    fn check_theta_lz<R: Q, C: ChartDecode<Param = R>>(
        chart: &C,
        range: [R; 2],
        k_fixed: f64,
        fraction: f64,
    ) {
        let root = (2.0 * k_fixed).sqrt();
        for &u in &GRID {
            for &v in &GRID {
                let theta = theta_lin(range, u);
                let d = chart.decode_at::<Defaults, R>(R::of(u), R::of(v));
                let want = Want {
                    theta,
                    m: burrau_masses(nu_ref(theta)),
                    lz: (2.0 * v - 1.0) * fraction * root,
                    k: k_fixed,
                };
                let at = format!("Φ_θ,L_z ({u}, {v})");
                check_decode(&d, &want, &at);
                let (m, r, p) = wide(&d);
                let inertia: f64 = (0..3)
                    .map(|i| m[i] * (r[i][0] * r[i][0] + r[i][1] * r[i][1]))
                    .sum();
                let lz: f64 = (0..3).map(|i| r[i][0] * p[i][1] - r[i][1] * p[i][0]).sum();
                let kin: f64 = (0..3)
                    .map(|i| (p[i][0] * p[i][0] + p[i][1] * p[i][1]) / (2.0 * m[i]))
                    .sum();
                assert!(
                    lz.abs() <= (2.0 * inertia * kin).sqrt() * (1.0 + TOL_L * R::EPS),
                    "{}: |L_z| = {} exceeds √(2IK) at {at}",
                    R::LABEL,
                    lz.abs()
                );
            }
        }
    }

    #[test]
    fn theta_lz_test() {
        let c64 = theta_lz::<f64>();
        let c32 = theta_lz::<f32>();
        let (k, f) = (
            BURRAU_THETA_LZ_K.number(),
            BURRAU_THETA_LZ_FRACTION.number(),
        );
        // The register's proposed defaults are inside the feasible band: K > 0, λ_L ∈ (0, 1].
        assert!(k > 0.0 && f > 0.0 && f <= 1.0, "K = {k}, λ_L = {f}");
        check_theta_lz(&c64, c64.theta_range, k, f);
        check_theta_lz(&c32, c32.theta_range, k, f);
        for &u in &GRID {
            for &v in &GRID {
                assert_eq!(
                    c64.validate(u, v),
                    ValidationResult::Valid,
                    "Φ_θ,L_z at the defaults is not feasible at ({u}, {v})"
                );
            }
        }
    }

    negative_control!(
        theta_lz_test,
        "Φ_θ,K, whose K sweeps with v, does not hold K fixed",
        expected = "K(p) =",
        {
            let c = BurrauThetaK {
                theta_range: theta_range(),
                k_max: BURRAU_THETA_LZ_K.number(),
                gamma_k: 2.0,
            };
            check_theta_lz(&c, c.theta_range, BURRAU_THETA_LZ_K.number(), 0.0)
        }
    );

    // ── delta_m ──────────────────────────────────────────────────────────────────────────────────────────────

    /// The δm strip's rows: `(1 − v)·m_Burrau + v·target`, at rest, on the Burrau triangle (the module's note).
    fn check_delta_m<R: Q>(chart: &BurrauThetaDeltaM<R>, target: [f64; 3])
    where
        f64: From<R>,
    {
        for &u in &GRID {
            let theta = theta_lin(chart.theta_range, u);
            let mb = burrau_masses(nu_ref(theta));
            for &v in &[0.0, 0.25, 0.5, 1.0] {
                let d = chart.decode_at::<Defaults, R>(R::of(u), R::of(v));
                let m = std::array::from_fn(|i| (1.0 - v) * mb[i] + v * target[i]);
                check_decode(
                    &d,
                    &Want {
                        theta,
                        m,
                        lz: 0.0,
                        k: 0.0,
                    },
                    &format!("δm ({u}, {v})"),
                );
                let (_, _, p) = wide(&d);
                assert!(
                    p.iter().flatten().all(|&x| x == 0.0),
                    "{}: δm ({u}, {v}) is not at rest: {p:?}",
                    R::LABEL
                );
            }
        }
    }

    #[test]
    fn delta_m() {
        let third = 1.0 / 3.0;
        assert_eq!(
            BurrauThetaDeltaM::<f64>::equal_masses(),
            [third; 3],
            "the default target is not equal masses"
        );
        let def64 = BurrauThetaDeltaM {
            theta_range: theta_range(),
            m_target: BurrauThetaDeltaM::<f64>::equal_masses(),
        };
        let def32 = BurrauThetaDeltaM {
            theta_range: theta_range().map(|x| x as f32),
            m_target: BurrauThetaDeltaM::<f32>::equal_masses(),
        };
        check_delta_m(&def64, [third; 3]);
        check_delta_m(&def32, [third; 3]);
        let other = [0.5, 0.3, 0.2];
        check_delta_m(
            &BurrauThetaDeltaM {
                theta_range: [0.1, 0.7],
                m_target: other,
            },
            other,
        );
    }

    negative_control!(
        delta_m,
        "a strip toward (0.5, 0.3, 0.2) does not end at equal masses",
        expected = "is not",
        check_delta_m(
            &BurrauThetaDeltaM {
                theta_range: theta_range(),
                m_target: [0.5, 0.3, 0.2],
            },
            [1.0 / 3.0; 3]
        )
    );

    // ── flags ────────────────────────────────────────────────────────────────────────────────────────────────

    fn check_flags(got: [bool; 3]) {
        assert_eq!(
            got,
            [true, true, false],
            "forbids_energy_normalisation of (Φ_θ,K, Φ_θ,L_z, δm)"
        );
    }

    #[test]
    fn flags() {
        let dm = BurrauThetaDeltaM {
            theta_range: theta_range(),
            m_target: BurrauThetaDeltaM::<f64>::equal_masses(),
        };
        check_flags([
            theta_k::<f64>().forbids_energy_normalisation(),
            theta_lz::<f64>().forbids_energy_normalisation(),
            dm.forbids_energy_normalisation(),
        ]);
    }

    negative_control!(
        flags,
        "a δm strip that forbade η_E would not be the rest start §4.5 says",
        expected = "forbids_energy_normalisation of",
        check_flags([true, true, true])
    );

    // ── quotients ────────────────────────────────────────────────────────────────────────────────────────────

    /// The leg swap `ν ↦ (1 − ν)/(1 + ν)`.
    fn swap(nu: f64) -> f64 {
        (1.0 - nu) / (1.0 + nu)
    }

    /// Brute force: does some shape appear twice in `[lo, hi]`, as two labelled systems? A `ν` whose leg swap, a distinct
    /// `ν'`, is also in range. The swap is checked to swap the legs (sides proportional to `(b, a, c)`).
    fn covers_twice(lo: f64, hi: f64) -> bool {
        let n = 4000;
        let mut twice = false;
        for k in 0..=n {
            let nu = lo + (hi - lo) * k as f64 / n as f64;
            let s = swap(nu);
            let [a, b, c] = sides(nu);
            let [a2, b2, c2] = sides(s);
            assert!(
                (a2 / c2 - b / c).abs() < 1e-12 && (b2 / c2 - a / c).abs() < 1e-12,
                "ν ↦ (1 − ν)/(1 + ν) does not swap the legs at ν = {nu}"
            );
            twice |= (lo..=hi).contains(&s) && (s - nu).abs() > 1e-9;
        }
        twice
    }

    /// The charts' images and labels, by what the brute force finds: the Euclid plane's and the acute-angle charts'
    /// default ranges each hold a shape twice, `DoubleCover`, and refuse a shape fraction; `folded`, the acute-angle
    /// chart on `(0.1, π/4]`, holds each shape once, bijective, and admits it.
    fn check_quotients(
        plane: SystemImage,
        plane_label: &str,
        acute: [(SystemImage, String); 3],
        folded: (SystemImage, String),
    ) {
        let (lo, hi) = (EUCLID_NU_MIN.number(), EUCLID_NU_MAX.number());
        let want = if covers_twice(lo, hi) {
            SystemImage::DoubleCover
        } else {
            SystemImage::Bijective
        };
        assert_eq!(
            want,
            SystemImage::DoubleCover,
            "the brute force finds no shape twice in the Euclid plane's default range"
        );
        assert_eq!(plane, want, "the full-range Euclid chart's system_image");
        assert!(
            admit_shape_fraction(plane).is_err(),
            "a shape fraction on the full-range chart is admitted"
        );
        assert!(
            plane_label.contains("DoubleCover") && plane_label.contains("shape × labelling"),
            "the full-range chart's label does not show DoubleCover and its quotient: {plane_label}"
        );
        let [t_lo, t_hi] = theta_range();
        assert!(
            covers_twice(nu_ref(t_hi), nu_ref(t_lo)),
            "the brute force finds no shape twice in the acute-angle charts' default range"
        );
        for (image, label) in acute {
            assert_eq!(
                image,
                SystemImage::DoubleCover,
                "a full-range acute-angle chart: {label}"
            );
            assert!(
                admit_shape_fraction(image).is_err(),
                "a shape fraction on a full-range acute-angle chart is admitted: {label}"
            );
            assert!(
                label.contains("DoubleCover") && label.contains("shape × labelling"),
                "a full-range acute-angle chart's label does not show DoubleCover and its quotient: {label}"
            );
        }
        assert!(
            !covers_twice(nu_ref(FRAC_PI_4), nu_ref(0.1)),
            "the brute force finds a shape twice on the fold"
        );
        let (image, label) = folded;
        assert_eq!(image, SystemImage::Bijective, "a folded chart: {label}");
        assert_ne!(
            image, plane,
            "the two charts' system_image values are equal"
        );
        assert!(
            admit_shape_fraction(image).is_ok(),
            "a shape fraction on a folded chart is refused: {label}"
        );
        assert!(
            label.contains("bijective") && label.contains("shape only"),
            "a folded chart's label does not show bijective and its quotient: {label}"
        );
        assert_ne!(label, plane_label, "the labels do not differ");
    }

    fn plane() -> EuclidPlane<f64> {
        EuclidPlane {
            m_range: [EUCLID_M_MIN.number(), EUCLID_M_MAX.number()],
            nu_range: [EUCLID_NU_MIN.number(), EUCLID_NU_MAX.number()],
        }
    }

    fn acute() -> [(SystemImage, String); 3] {
        let k = theta_k::<f64>();
        let lz = theta_lz::<f64>();
        let dm = BurrauThetaDeltaM {
            theta_range: theta_range(),
            m_target: BurrauThetaDeltaM::<f64>::equal_masses(),
        };
        [
            (k.system_image(), k.label().to_string()),
            (lz.system_image(), lz.label().to_string()),
            (dm.system_image(), dm.label().to_string()),
        ]
    }

    fn folded() -> (SystemImage, String) {
        let k = BurrauThetaK {
            theta_range: [0.1, FRAC_PI_4],
            ..theta_k::<f64>()
        };
        (k.system_image(), k.label().to_string())
    }

    #[test]
    fn quotients() {
        let p = plane();
        check_quotients(p.system_image(), &p.label().to_string(), acute(), folded());
        let [lo, hi] = theta_range();
        assert!(lo > 0.0 && hi < FRAC_PI_2 && lo < hi, "θ range {lo}..{hi}");
        // The (ν, K) chart: the brute force decides every range.
        for range in [
            [0.05, 0.3],
            [0.45, 0.95],
            [0.3, 0.6],
            [1.0 / 32.0, 31.0 / 32.0],
            [0.2, 0.41],
        ] {
            let c = Burrau {
                nu_range: range,
                k_max: 1.0,
                gamma_k: 2.0,
            };
            let want = if covers_twice(range[0], range[1]) {
                SystemImage::DoubleCover
            } else {
                SystemImage::Bijective
            };
            assert_eq!(c.system_image(), want, "the (ν, K) chart on {range:?}");
            assert_eq!(
                admit_shape_fraction(c.system_image()).is_err(),
                want == SystemImage::DoubleCover,
                "the guard on the (ν, K) chart on {range:?}"
            );
        }
    }

    negative_control!(
        quotients,
        "a full-range chart labelled bijective is not what the brute force finds",
        expected = "the full-range Euclid chart's system_image",
        check_quotients(SystemImage::Bijective, "x", acute(), folded())
    );

    // ── past_the_square (§5.4) ───────────────────────────────────────────────────────────────────────────────

    fn rejected(r: ValidationResult) -> Option<Constraint> {
        match r {
            ValidationResult::Reject { failed } => Some(failed),
            _ => None,
        }
    }

    /// `validate_k` is `Φ_θ,K`'s `validate` on `range`.
    fn check_past(
        range: [f64; 2],
        validate_k: impl Fn(f64, f64) -> ValidationResult,
        dm: &BurrauThetaDeltaM<f64>,
    ) {
        // θ past 0: ν > 1, a = 1 − ν² < 0, a negative mass (§5.4's reasoning), and refused.
        let below = -0.05;
        assert!(
            nu_ref(below) > 1.0 && burrau_masses(nu_ref(below))[2] < 0.0,
            "θ < 0 does not give a negative mass"
        );
        let u_below = (below - range[0]) / (range[1] - range[0]);
        assert_eq!(
            rejected(validate_k(u_below, 0.5)),
            Some(Constraint::BurrauTheta),
            "θ < 0 is not refused"
        );
        // θ past π/4, inside π/2: the other leg ordering, positive masses, a system: valid.
        let past_fold = 1.0;
        assert!(burrau_masses(nu_ref(past_fold)).iter().all(|&m| m > 0.0));
        let u_past_fold = (past_fold - range[0]) / (range[1] - range[0]);
        assert_eq!(
            validate_k(u_past_fold, 0.5),
            ValidationResult::Valid,
            "θ in (π/4, π/2) is refused"
        );
        // θ past π/2: ν < 0, b = 2ν < 0, a negative mass, and refused.
        let above = 1.6;
        assert!(
            nu_ref(above) < 0.0 && burrau_masses(nu_ref(above))[1] < 0.0,
            "θ > π/2 does not give a negative mass"
        );
        let u_above = (above - range[0]) / (range[1] - range[0]);
        assert_eq!(
            rejected(validate_k(u_above, 0.5)),
            Some(Constraint::BurrauTheta),
            "θ > π/2 is not refused"
        );
        // δm past v = 1: the blend continues, Σm = 1, valid while every mass is positive.
        let m = dm.masses(0.9, 1.2);
        assert!(
            (m.iter().sum::<f64>() - 1.0).abs() < 1e-12,
            "δm past v = 1 loses Σm = 1"
        );
        assert!(m.iter().all(|&x| x > 0.0));
        assert_eq!(
            dm.validate(0.9, 1.2),
            ValidationResult::Valid,
            "δm at v = 1.2"
        );
        // ... until a mass reaches 0: far enough below v = 0 the blend moves past m_Burrau until its lightest mass is
        // negative.
        let far = -20.0;
        assert!(dm.masses(0.9, far).iter().any(|&x| x <= 0.0));
        assert_eq!(
            rejected(dm.validate(0.9, far)),
            Some(Constraint::MassPositive),
            "δm with a negative mass is not refused"
        );
    }

    #[test]
    fn past_the_square() {
        let k = BurrauThetaK {
            theta_range: [0.1, 1.4],
            k_max: 1.0,
            gamma_k: 2.0,
        };
        let dm = BurrauThetaDeltaM {
            theta_range: [0.1, 1.4],
            m_target: BurrauThetaDeltaM::<f64>::equal_masses(),
        };
        check_past(k.theta_range, |u, v| k.validate(u, v), &dm);
        // L_z past its edge: λ_L = 1/2 continues through feasible systems; λ_L = 1 does not stay Valid.
        let half = BurrauThetaLz {
            theta_range: [0.1, 1.4],
            k: 0.125,
            lz_fraction: 0.5,
        };
        assert_eq!(
            half.validate(0.5, 1.2),
            ValidationResult::Valid,
            "λ_L = 1/2 at v = 1.2"
        );
        assert_eq!(
            half.validate(0.5, -0.2),
            ValidationResult::Valid,
            "λ_L = 1/2 at v = −0.2"
        );
        let full = BurrauThetaLz {
            lz_fraction: 1.0,
            ..half
        };
        assert_ne!(
            full.validate(0.5, 1.2),
            ValidationResult::Valid,
            "λ_L = 1 at v = 1.2"
        );
        assert_ne!(
            full.validate(0.5, -0.2),
            ValidationResult::Valid,
            "λ_L = 1 at v = −0.2"
        );
    }

    negative_control!(
        past_the_square,
        "a validate that accepts every θ does not hatch θ past the domain",
        expected = "θ < 0 is not refused",
        check_past(
            [0.1, 1.4],
            |_, _| ValidationResult::Valid,
            &BurrauThetaDeltaM {
                theta_range: [0.1, 1.4],
                m_target: BurrauThetaDeltaM::<f64>::equal_masses(),
            }
        )
    );
}
