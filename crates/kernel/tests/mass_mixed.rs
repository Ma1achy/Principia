//! The ternary mass plot and the mixed-axis charts (`kernel::chart::mass_simplex`, `kernel::chart::mixed`;
//! chart_reference §1.3, §4.4, §4.5; inverse_encode_contract § "Chart-aware validation"), each check at the f64 and the
//! f32 instantiation natively where it decodes:
//! - `ternary_mass_*`: every pixel's masses are `≥ ε_m` and sum to 1; the masses are the shear's, buffered; the
//!   geometry is the Burrau triangle at `ν₀` under every pixel's masses, at rest; the Burrau marker lands at the Burrau
//!   masses; validation is the buffered simplex, decided exactly at the edge.
//! - `mixed_axis_*`: the `(α, p_ρ)` chart decodes through the shared decoder, its axes the decoder's own `α` and `p_ρ`,
//!   the other six frozen; a latent axis places `z` directly; feasibility is the conjunction of both axes' checks.
//! - `per_pixel_mass_stage_*`: each chart whose masses vary per pixel has a decode-stage entry point, whose native call
//!   is the chart's own decode, and a uniform that round-trips its parameters.
//! - `per_pixel_mass_declared_*`: every chart declares `requires_per_pixel_mass`, true exactly for the ternary plot, the
//!   Burrau family, a mixed chart with a mass axis and the latent chart, whose type cannot say.
//! - `per_pixel_mass_trait_decode_*`: on each chart that declares it and whose masses its type decides, the trait's
//!   `Chart::decode` is the decode stage's `ChartDecode::decode_at`, and its masses vary per pixel; on the
//!   invariant charts, which declare no per-pixel mass, the trait decode is `decode_at` too.
//!
//! **Domain** (pitfalls §10): the decode alone, its inputs held fixed; no trajectory.

mod decode_support;

use decode_support::*;
use kernel::burrau::System;
use kernel::chart::burrau::{embed, RestBlocks};
use kernel::chart::invariant::{Invariant, WarpReal};
use kernel::chart::mass_simplex::{self, masses, system};
use kernel::chart::mixed::{
    Alpha, Beta, Coordinate, PLambdaX, PLambdaY, PRhoX, PRhoY, Quantity, ZAlpha, ZBeta, ZMu1, ZMu2,
    ZQ0, ZQ1, ZQ2, ZQ3,
};
use kernel::chart::shape_sphere::ShapeMap;
use kernel::chart::{
    family_label, BlockTouch, Burrau, BurrauThetaDeltaM, BurrauThetaK, BurrauThetaLz, Chart,
    ChartDecode, ChartOut, Constraint, EuclidPlane, InvariantLE, InvariantLK,
    Latent as LatentChart, MassSimplex, Mixed, ShapeSphere, ValidationResult,
};
use kernel::decode::{self, mass, Decoded, Latent};
use kernel::generated::links::*;
use kernel::stage::decode::{
    burrau_defaults, descriptor_words, euclid_plane_defaults, flags, ic_words,
    mass_simplex_defaults, mixed_mu1_alpha_defaults, read_descriptor, read_ic, sample, untag,
    BurrauDefaults, DecodeMode, DecodeUniforms, DecodeVariant, EuclidPlaneDefaults,
    MassSimplexDefaults, MixedMu1AlphaDefaults, UniformChart,
};
use spirv_std::glam::UVec3;
use validation::{negative_control, MASS_SIMPLEX_EPS_M};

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

/// The register's `ε_m` (chart_reference §4.5).
fn eps_m() -> f64 {
    MASS_SIMPLEX_EPS_M.number()
}

/// The ternary plot at `ν₀` under the register's `ε_m`, at `R`.
fn ternary<R: Q>(nu0: f64) -> MassSimplex<R> {
    MassSimplex {
        nu0: R::of(nu0),
        eps_m: R::of(eps_m()),
    }
}

/// The points of `[0,1]²` checked: a 33 × 33 lattice, edges and corners included, and the points a hair inside each
/// edge.
fn grid() -> Vec<(f64, f64)> {
    let mut t: Vec<f64> = (0..=32).map(|i| i as f64 / 32.0).collect();
    t.extend([1e-12, 1.0 - 1e-12, 0.3]);
    t.iter()
        .flat_map(|&u| t.iter().map(move |&v| (u, v)))
        .collect()
}

/// The shapes `ν₀` checked: the classical `1/2`, its leg swap `1/3`, and three others.
const NUS: [f64; 5] = [0.5, 1.0 / 3.0, 0.2, 0.7, 0.9];

// ── ternary_mass ────────────────────────────────────────────────────────────────────────────────────────────────

/// The buffered masses at `(u, v)` under `ε`, behind a function pointer so a control runs the check on a broken map.
type MassFn<R> = fn(R, R, R) -> [R; 3];

/// Over the grid, `f`'s masses at `R` are each `≥ ε_m` and sum to 1 within 4 `eps`.
fn check_buffer<R: Q>(f: MassFn<R>) {
    let eps = R::of(eps_m());
    for (u, v) in grid() {
        let m = f(eps, R::of(u), R::of(v));
        for (i, x) in m.iter().enumerate() {
            assert!(
                *x >= eps,
                "mass {i} = {} below ε_m at ({u}, {v}) at {}",
                x.f(),
                R::LABEL
            );
        }
        let sum = m.iter().map(|x| x.f()).sum::<f64>();
        assert!(
            (sum - 1.0).abs() <= 4.0 * R::eps(),
            "the masses sum to {sum} at ({u}, {v}) at {}",
            R::LABEL
        );
    }
}

#[test]
fn ternary_mass_buffered_simplex() {
    check_buffer::<f64>(masses);
    check_buffer::<f32>(masses);
    // The map is §4.5's: the shear `x = u`, `y = (1 − u)·v`, `m₀ = 1 − x − y`, then `(1 − 3ε)·m + ε`, against the
    // formula at f64, and the f32 map within its rounding of it.
    let e = eps_m();
    for (u, v) in grid() {
        let (x, y) = (u, (1.0 - u) * v);
        let raw = [1.0 - x - y, x, y];
        let want = raw.map(|m| (1.0 - 3.0 * e) * m + e);
        let got = masses(e, u, v);
        for i in 0..3 {
            assert!(
                (got[i] - want[i]).abs() <= 4.0 * f64::EPSILON,
                "mass {i} at ({u}, {v}): {} against {}",
                got[i],
                want[i]
            );
            let narrow = masses(e as f32, u as f32, v as f32)[i] as f64;
            assert!(
                (narrow - want[i]).abs() <= 4.0 * f32::EPSILON as f64,
                "f32 mass {i} at ({u}, {v}): {narrow} against {}",
                want[i]
            );
        }
        // The chart's masses are the function's under its own ε_m.
        assert_eq!(ternary::<f64>(0.5).masses(u, v), got);
    }
    // The corners: each mass reaches the buffer and the opposite face `1 − 2ε_m`.
    let corner = |u: f64, v: f64| masses(e, u, v);
    assert_eq!(corner(0.0, 0.0), [1.0 - 2.0 * e, e, e]);
    assert_eq!(corner(1.0, 0.0)[1], (1.0 - 3.0 * e) + e);
    assert_eq!(corner(0.0, 1.0)[2], (1.0 - 3.0 * e) + e);
}

negative_control!(
    ternary_mass_buffered_simplex,
    "the shear without the buffer must fail the ε_m floor",
    expected = "below ε_m",
    check_buffer::<f64>(|_, u, v| [1.0 - u - (1.0 - u) * v, u, (1.0 - u) * v])
);

/// The system the geometry under test gives at `ν₀` and masses `m`.
type GeometryFn<R> = fn(R, [R; 3]) -> System<R>;

/// At every grid point and `ν₀`, the decode of `f`'s system at the buffered masses, at rest: the masses are the map's,
/// untagged, every momentum 0; the triangle has its right angle at body 0 and legs in the ratio `a : b` of the Burrau
/// triangle at `ν₀`, within 64 `eps`, at unequal masses (PIT-9).
fn check_geometry<R: Q>(f: GeometryFn<R>) {
    for nu in NUS {
        let chart = ternary::<R>(nu);
        let (a, b) = (1.0 - nu * nu, 2.0 * nu);
        for (u, v) in grid() {
            let m = chart.masses(R::of(u), R::of(v));
            let mut blocks = RestBlocks::new(f(R::of(nu), m));
            let d = decode::decode_with(&mut blocks, &Latent::new([R::zero(); 8]));
            assert_eq!(d.ic.m, m, "the masses at ({u}, {v}), ν₀ = {nu}");
            assert_eq!(d.degenerate, None, "a tag at ({u}, {v}), ν₀ = {nu}");
            assert!(
                d.ic.p.iter().flatten().all(|p| *p == R::zero()),
                "a momentum at ({u}, {v}), ν₀ = {nu}: {:?}",
                d.ic.p
            );
            let r: Vec<[f64; 2]> = d.ic.r.iter().map(|p| [p[0].f(), p[1].f()]).collect();
            let leg1 = [r[1][0] - r[0][0], r[1][1] - r[0][1]];
            let leg2 = [r[2][0] - r[0][0], r[2][1] - r[0][1]];
            let n1 = leg1[0].hypot(leg1[1]);
            let n2 = leg2[0].hypot(leg2[1]);
            let cos = (leg1[0] * leg2[0] + leg1[1] * leg2[1]) / (n1 * n2);
            let tol = 64.0 * R::eps();
            assert!(
                cos.abs() <= tol,
                "no right angle at body 0 at ({u}, {v}), ν₀ = {nu}, {}: cos = {cos}",
                R::LABEL
            );
            assert!(
                ((n1 / n2) / (a / b) - 1.0).abs() <= tol,
                "the legs' ratio {} is not a/b = {} at ({u}, {v}), ν₀ = {nu}, {}",
                n1 / n2,
                a / b,
                R::LABEL
            );
        }
    }
}

#[test]
fn ternary_mass_geometry_at_rest() {
    check_geometry::<f64>(system);
    check_geometry::<f32>(system);
    // The chart's decode is that system's, at rest, through every entry; `Φ` hands over the zero vector.
    for nu in NUS {
        let chart = ternary::<f64>(nu);
        for (u, v) in grid() {
            let mut blocks = RestBlocks::new(system(nu, chart.masses(u, v)));
            let want = decode::decode_with(&mut blocks, &Latent::new([0.0; 8]));
            assert_eq!(mass_simplex::decode(&chart, u, v), want);
            assert_eq!(Chart::decode::<Defaults, f64>(&chart, u, v), want);
            assert_eq!(chart.decode_at::<Tanhs, f64>(u, v), want);
            assert_eq!(sample::<_, Defaults, f64>(&chart, u, v).ic, want.ic);
            assert_eq!(
                chart.map::<f64>(u, v),
                ChartOut {
                    z: Latent::new([0.0; 8])
                }
            );
        }
    }
    // At the Burrau masses the system is §4.2's, `λ` included.
    let burrau = embed(0.5);
    assert_eq!(system(0.5, burrau.m), burrau);
}

negative_control!(
    ternary_mass_geometry_at_rest,
    "the Burrau λ held while the masses move must fail the right angle",
    expected = "no right angle at body 0",
    check_geometry::<f64>(|nu, m| System { m, ..embed(nu) })
);

/// The marker under test.
type MarkerFn = fn(&MassSimplex<f64>) -> [f64; 2];

/// At every `ν₀`, `f`'s marker decodes to the Burrau masses `(c, b, a)/(a+b+c)` within 4 `eps`, and lies inside
/// `[0,1]²`.
fn check_marker(f: MarkerFn) {
    for nu in NUS {
        let chart = ternary::<f64>(nu);
        let [u, v] = f(&chart);
        assert!(
            (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v),
            "the marker ({u}, {v}) at ν₀ = {nu} is outside [0,1]²"
        );
        let got = Chart::decode::<Defaults, f64>(&chart, u, v).ic.m;
        let (a, b, c) = (1.0 - nu * nu, 2.0 * nu, 1.0 + nu * nu);
        let want = [c, b, a].map(|x| x / (a + b + c));
        for i in 0..3 {
            assert!(
                (got[i] - want[i]).abs() <= 4.0 * f64::EPSILON,
                "the marker's mass {i} at ν₀ = {nu} is {}, not the Burrau mass {}",
                got[i],
                want[i]
            );
        }
    }
}

#[test]
fn ternary_mass_burrau_marker() {
    check_marker(MassSimplex::marker);
    // At ν₀ = 1/2, the classical Burrau masses (5, 4, 3)/12.
    let chart = ternary::<f64>(0.5);
    let [u, v] = chart.marker();
    let m = chart.masses(u, v);
    for (got, want) in m.iter().zip([5.0 / 12.0, 4.0 / 12.0, 3.0 / 12.0]) {
        assert!((got - want).abs() <= 4.0 * f64::EPSILON, "{m:?}");
    }
}

negative_control!(
    ternary_mass_burrau_marker,
    "a marker that does not undo the buffer must miss the Burrau masses",
    expected = "not the Burrau mass",
    check_marker(|c| {
        let m = embed(c.nu0).m;
        [m[1], m[2] / (1.0 - m[1])]
    })
);

/// The validation under test.
type ValidateFn = fn(&MassSimplex<f64>, f64, f64) -> ValidationResult;

/// A clamp onto `(u, v)` with `moved`, naming the buffered simplex.
fn clamp(u: f64, v: f64, moved: [bool; 2]) -> ValidationResult {
    ValidationResult::Clamp {
        u,
        v,
        moved,
        failed: Constraint::MassBuffer,
    }
}

/// `f` accepts `[0,1]²` and the edge `u = 1`, and clamps every other point onto `[0,1]²`, a point within `ε_m` of an
/// edge included, where the buffered masses are still positive; a non-finite coordinate is rejected.
fn check_validate(f: ValidateFn) {
    let chart = ternary::<f64>(0.5);
    let e = eps_m();
    for (u, v) in grid() {
        assert_eq!(f(&chart, u, v), ValidationResult::Valid, "({u}, {v})");
    }
    for v in [-3.0, -e, 0.5, 1.0 + e, 7.0] {
        assert_eq!(f(&chart, 1.0, v), ValidationResult::Valid, "(1, {v})");
    }
    let cases = [
        ((-e / 2.0, 0.5), clamp(0.0, 0.5, [true, false])),
        ((-1e-300, 0.25), clamp(0.0, 0.25, [true, false])),
        ((0.5, -e / 2.0), clamp(0.5, 0.0, [false, true])),
        ((0.5, 1.0 + e / 2.0), clamp(0.5, 1.0, [false, true])),
        ((1.0 + e / 2.0, 0.5), clamp(1.0, 0.5, [true, false])),
        ((1.5, 1.0), clamp(1.0, 1.0, [true, false])),
        ((1.5, 0.0), clamp(1.0, 0.0, [true, false])),
        ((1.5, 1.5), clamp(1.0, 1.0, [true, true])),
        ((1.5, -0.5), clamp(1.0, 0.0, [true, true])),
        ((-0.5, 2.0), clamp(0.0, 1.0, [true, true])),
    ];
    for ((u, v), want) in cases {
        // Within ε_m of the edge the buffered masses are positive, so only the raw masses' signs decide.
        assert_eq!(f(&chart, u, v), want, "({u}, {v}) must clamp");
        if let ValidationResult::Clamp { u: cu, v: cv, .. } = want {
            assert_eq!(f(&chart, cu, cv), ValidationResult::Valid);
            let d = Chart::decode::<Defaults, f64>(&chart, cu, cv);
            assert!(d.ic.r.iter().flatten().all(|x| x.is_finite()));
        }
    }
    for (u, v) in [
        (f64::NAN, 0.5),
        (0.5, f64::INFINITY),
        (f64::NEG_INFINITY, 0.0),
    ] {
        assert_eq!(
            f(&chart, u, v),
            ValidationResult::Reject {
                failed: Constraint::MassBuffer
            },
            "({u}, {v})"
        );
    }
}

#[test]
fn ternary_mass_validate() {
    check_validate(|c, u, v| c.validate(u, v));
    // The geometry needs ν₀ ∈ (0, 1), whatever the point.
    for nu in [0.0, 1.0, -0.5, 1.5, f64::NAN] {
        assert_eq!(
            ternary::<f64>(nu).validate(0.5, 0.5),
            ValidationResult::Reject {
                failed: Constraint::BurrauNu
            },
            "ν₀ = {nu}"
        );
    }
    for nu in [f64::MIN_POSITIVE, 1.0 - f64::EPSILON / 2.0] {
        assert_eq!(
            ternary::<f64>(nu).validate(0.5, 0.5),
            ValidationResult::Valid
        );
    }
    // At f32 parameters the check reads them widened.
    assert_eq!(
        ternary::<f32>(0.5).validate(1.5, 0.5),
        clamp(1.0, 0.5, [true, false])
    );
}

negative_control!(
    ternary_mass_validate,
    "a check of buffered mᵢ > 0 must let a point within ε_m of the edge through",
    expected = "must clamp",
    check_validate(|c, u, v| {
        if !(u.is_finite() && v.is_finite()) {
            return ValidationResult::Reject {
                failed: Constraint::MassBuffer,
            };
        }
        if c.masses(u, v).iter().all(|m| *m > 0.0) || u == 1.0 {
            ValidationResult::Valid
        } else {
            let (cu, cv) = (u.clamp(0.0, 1.0), v.clamp(0.0, 1.0));
            clamp(cu, cv, [cu != u, cv != v])
        }
    })
);

/// At every corner of `[0,1]²`, `chart`'s f32 decode is untagged, its `M₀₁` at least the floor `2ε_m`, which lies
/// above `ε_M01`.
fn check_corners(chart: MassSimplex<f32>) {
    for (u, v) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
        let d = Chart::decode::<Defaults, f32>(&chart, u, v);
        assert_eq!(d.degenerate, None, "a tag at the corner ({u}, {v})");
        assert!(
            d.masses.m01.f() >= 2.0 * eps_m() * (1.0 - 1e-6),
            "M₀₁ at ({u}, {v})"
        );
    }
}

#[test]
fn ternary_mass_flags() {
    let chart = ternary::<f64>(0.5);
    assert_eq!(chart.name(), "MassSimplex");
    assert!(chart.requires_per_pixel_mass());
    assert!(!chart.forbids_energy_normalisation());
    check_corners(ternary::<f32>(0.5));
}

negative_control!(
    ternary_mass_flags,
    "the plot with no buffer must reach M01_TINY at a corner",
    expected = "a tag at the corner",
    check_corners(MassSimplex {
        nu0: 0.5,
        eps_m: 0.0
    })
);

// ── mixed_axis ──────────────────────────────────────────────────────────────────────────────────────────────────

/// The `(α, p_ρ)` chart.
type AlphaPRho<R> = Mixed<Alpha, PRhoX, R>;

/// The frozen controls: unequal masses (PIT-9), and the two coordinates the axes set at values no axis gives.
const FROZEN: [f64; 8] = [3.0, 0.4, -4.0, -0.3, 0.7, 0.2, 0.8, -0.5];

/// The `(α, p_ρ)` chart on `α ∈ [0.05, 1.5]`, `p_ρ,x ∈ [−1.8, 1.8]`, at `R`.
fn alpha_prho<R: Q>() -> AlphaPRho<R> {
    Mixed::new(at(FROZEN), at([0.05, 1.5]), at([-1.8, 1.8]))
}

/// A mixed chart's decode under test.
type MixedDecodeFn<R> = fn(&AlphaPRho<R>, R, R) -> Decoded<R>;

/// Over the grid, `f`'s decode has the decoder's `α` at the horizontal axis's value and `p_ρ,x` at the vertical's,
/// within 8 `eps` of their ranges; every other output of the decoder is the frozen controls'; and at those unequal
/// masses `Σpᵢ = 0` and `p_ρ = (m₀p₁ − m₁p₀)/M₀₁`, the inner pair's Jacobi momentum read back off the particles (PIT-9).
fn check_shared<R: Q>(f: MixedDecodeFn<R>) {
    let chart = alpha_prho::<R>();
    let axes = alpha_prho::<f64>();
    let frozen: [R; 8] = at(FROZEN);
    let masses = mass::decode::<Defaults, R>([frozen[6], frozen[7]]);
    let [beta] = PeriodicBeta::forward([frozen[1]]);
    let q = [frozen[3], frozen[4], frozen[5]].map(|z| SigmoidQ::forward([z])[0]);
    for (u, v) in grid() {
        let d = f(&chart, R::of(u), R::of(v));
        let (alpha, p) = (axes.h(u), axes.v(v));
        let tol = 8.0 * R::eps();
        assert!(
            (d.config.alpha.f() - alpha).abs() <= tol * 1.5,
            "α = {} is not the axis's {alpha} at ({u}, {v}), {}",
            d.config.alpha.f(),
            R::LABEL
        );
        assert!(
            (d.momentum.p_rho[0].f() - p).abs() <= tol * 2.0,
            "p_ρ,x = {} is not the axis's {p} at ({u}, {v}), {}",
            d.momentum.p_rho[0].f(),
            R::LABEL
        );
        assert_eq!(d.masses, masses, "the masses at ({u}, {v})");
        assert_eq!(d.config.beta, beta, "β at ({u}, {v})");
        assert_eq!(
            [d.momentum.q[1], d.momentum.q[2], d.momentum.q[3]],
            q,
            "the frozen momenta at ({u}, {v})"
        );
        let m = d.ic.m.map(|x| x.f());
        let pp: Vec<[f64; 2]> = d.ic.p.iter().map(|x| [x[0].f(), x[1].f()]).collect();
        let scale: f64 = pp.iter().flatten().map(|x| x.abs()).sum::<f64>() + 1.0;
        for (k, p_rho) in d.momentum.p_rho.iter().enumerate() {
            let sum = pp[0][k] + pp[1][k] + pp[2][k];
            assert!(
                sum.abs() <= 8.0 * R::eps() * scale,
                "Σp = {sum} at ({u}, {v})"
            );
            let back = (m[0] * pp[1][k] - m[1] * pp[0][k]) / (m[0] + m[1]);
            assert!(
                (back - p_rho.f()).abs() <= 8.0 * R::eps() * scale,
                "p_ρ read back off the particles is {back}, not {} at ({u}, {v})",
                p_rho.f()
            );
        }
    }
}

#[test]
fn mixed_axis_alpha_prho_shared_decoder() {
    check_shared::<f64>(Chart::decode::<Defaults, f64>);
    check_shared::<f32>(Chart::decode::<Defaults, f32>);
    // `Φ_mixed(u, v) = D(z(u, v))`: the shared decoder on the frozen controls with `z_α` the α link's inverse at the
    // axis's value and `z_q0` the q₀ link's, under each selection, through every entry.
    let chart = alpha_prho::<f64>();
    for (u, v) in grid() {
        let mut z = FROZEN;
        z[0] = SigmoidAlpha::inverse([chart.h(u)])[0];
        z[2] = SigmoidQ::inverse([chart.v(v)])[0];
        assert_eq!(chart.controls::<Defaults, f64>(u, v), z);
        let want = decode::decode::<Defaults, f64>(&Latent::new(z));
        assert_eq!(Chart::decode::<Defaults, f64>(&chart, u, v), want);
        assert_eq!(chart.decode_at::<Defaults, f64>(u, v), want);
        assert_eq!(sample::<_, Defaults, f64>(&chart, u, v).ic, want.ic);
        let mut z = FROZEN;
        z[0] = TanhAlpha::inverse([chart.h(u)])[0];
        z[2] = TanhQ::inverse([chart.v(v)])[0];
        assert_eq!(chart.controls::<Tanhs, f64>(u, v), z);
        let d = Chart::decode::<Tanhs, f64>(&chart, u, v);
        assert_eq!(d, decode::decode::<Tanhs, f64>(&Latent::new(z)));
        assert!(
            (d.config.alpha - chart.h(u)).abs() <= 1e-13,
            "tanh α at ({u}, {v})"
        );
        // `map` places no derived axis: both of this chart's coordinates stay frozen.
        assert_eq!(chart.map::<f64>(u, v).z, Latent::new(FROZEN));
    }
}

negative_control!(
    mixed_axis_alpha_prho_shared_decoder,
    "decoding map's controls, which leave a derived axis frozen, must miss the axis's α",
    expected = "is not the axis's",
    check_shared::<f64>(|c, u, v| decode::decode::<Defaults, f64>(&c.map(u, v).z))
);

/// The `(α, p_ρ)` chart's validation under test.
type MixedValidateFn = fn(&AlphaPRho<f64>, f64, f64) -> ValidationResult;

/// A clamp onto `(u, v)` with `moved`, naming an axis's domain.
fn axis_clamp(u: f64, v: f64, moved: [bool; 2]) -> ValidationResult {
    ValidationResult::Clamp {
        u,
        v,
        moved,
        failed: Constraint::AxisDomain,
    }
}

/// On `α ∈ [−0.3, 1.9]`, `p_ρ,x ∈ [−2.5, 2.5]`, past both domains: `f` is valid where both axes are in their domains and
/// clamps each axis that is not, alone or together, onto where it meets its edge, the clamped point valid and its decode
/// on the edge; a non-finite coordinate is rejected.
fn check_conjunction(f: MixedValidateFn) {
    let chart: AlphaPRho<f64> = Mixed::new(FROZEN, [-0.3, 1.9], [-2.5, 2.5]);
    let edge_u = |alpha: f64| (alpha + 0.3) / 2.2;
    let edge_v = |p: f64| (p + 2.5) / 5.0;
    assert_eq!(f(&chart, 0.5, 0.5), ValidationResult::Valid);
    let lo = edge_u(0.0);
    let hi_u = edge_u(core::f64::consts::FRAC_PI_2);
    let hi_v = edge_v(2.0);
    let lo_v = edge_v(-2.0);
    let cases = [
        ((0.0, 0.5), [true, false], (lo, 0.5)),
        ((1.0, 0.5), [true, false], (hi_u, 0.5)),
        ((0.5, 1.0), [false, true], (0.5, hi_v)),
        ((0.5, 0.0), [false, true], (0.5, lo_v)),
        ((0.0, 1.0), [true, true], (lo, hi_v)),
        ((1.0, 0.0), [true, true], (hi_u, lo_v)),
    ];
    for ((u, v), moved, (cu, cv)) in cases {
        let got = f(&chart, u, v);
        let ValidationResult::Clamp {
            u: gu,
            v: gv,
            moved: gm,
            failed,
        } = got
        else {
            panic!("({u}, {v}) past an axis's domain must clamp, not {got:?}");
        };
        assert_eq!((gm, failed), (moved, Constraint::AxisDomain), "({u}, {v})");
        assert!(
            (gu - cu).abs() <= 1e-12 && (gv - cv).abs() <= 1e-12,
            "({u}, {v}) clamped to ({gu}, {gv}), not ({cu}, {cv})"
        );
        assert_eq!(f(&chart, gu, gv), ValidationResult::Valid, "({gu}, {gv})");
        let d = Chart::decode::<Defaults, f64>(&chart, gu, gv);
        assert!(d
            .ic
            .r
            .iter()
            .chain(&d.ic.p)
            .flatten()
            .all(|x| x.is_finite()));
        assert!((0.0..=core::f64::consts::FRAC_PI_2).contains(&chart.h(gu)));
        assert!((-2.0..=2.0).contains(&chart.v(gv)));
    }
    for (u, v) in [(f64::NAN, 0.5), (0.5, f64::INFINITY)] {
        assert_eq!(
            f(&chart, u, v),
            ValidationResult::Reject {
                failed: Constraint::AxisDomain
            },
            "({u}, {v})"
        );
    }
}

#[test]
fn mixed_axis_feasibility_conjunction() {
    check_conjunction(|c, u, v| c.validate(u, v));
    // The domains are closed: α at 0 and π/2 and p at ±q_max are valid; one ulp past either is clamped, back inside.
    let exact: AlphaPRho<f64> =
        Mixed::new(FROZEN, [0.0, core::f64::consts::FRAC_PI_2], [-2.0, 2.0]);
    for (u, v) in [(0.0, 0.0), (1.0, 1.0), (0.0, 1.0), (1.0, 0.0)] {
        assert_eq!(exact.validate(u, v), ValidationResult::Valid, "({u}, {v})");
    }
    assert_eq!(
        exact.validate(1.0f64.next_up(), 0.5),
        axis_clamp(1.0, 0.5, [true, false])
    );
    assert_eq!(
        exact.validate(0.5, -1e-12),
        axis_clamp(0.5, 0.0, [false, true])
    );
    // A reversed range clamps the same way.
    let reversed: AlphaPRho<f64> = Mixed::new(FROZEN, [1.9, -0.3], [2.5, -2.5]);
    for (u, v) in [(0.0, 0.5), (1.0, 0.5), (0.5, 0.0), (0.5, 1.0)] {
        let ValidationResult::Clamp { u: cu, v: cv, .. } = reversed.validate(u, v) else {
            panic!("({u}, {v}) on the reversed chart must clamp");
        };
        assert_eq!(reversed.validate(cu, cv), ValidationResult::Valid);
    }
    // Where the edge's `t` rounds to an `α` a hair past the edge, the clamp steps inward, from either edge, on a rising
    // and a falling range: each clamped point is valid and its `α` in `[0, π/2]`.
    for (lo, hi, u) in [
        (-0.7984536338313981, 2.7864072317121256, 1.0),
        (2.803925140313406, 0.4888151182640976, 1.5),
        (-0.9347690644652089, 2.5847349240453705, 0.0),
        (2.934716228582044, 0.22785132669049601, 0.0),
    ] {
        let chart: Mixed<Alpha, ZQ0, f64> = Mixed::new(FROZEN, [lo, hi], [0.0, 1.0]);
        let edge = if lo + (hi - lo) * u > 1.0 {
            core::f64::consts::FRAC_PI_2
        } else {
            0.0
        };
        let naive = (edge - lo) / (hi - lo);
        let x = lo + (hi - lo) * naive;
        assert!(
            !(0.0..=core::f64::consts::FRAC_PI_2).contains(&x),
            "[{lo}, {hi}]: no rounding past the edge"
        );
        let ValidationResult::Clamp { u: cu, .. } = chart.validate(u, 0.5) else {
            panic!("[{lo}, {hi}] at u = {u} must clamp");
        };
        assert!(
            (0.0..=core::f64::consts::FRAC_PI_2).contains(&chart.h(cu)),
            "[{lo}, {hi}]: {}",
            chart.h(cu)
        );
        assert_eq!(chart.validate(cu, 0.5), ValidationResult::Valid);
        assert!(
            (cu - naive).abs() <= 4.0 * f64::EPSILON,
            "[{lo}, {hi}]: {cu} far from {naive}"
        );
    }
    // A range of no width past the domain has nowhere to clamp to.
    let pinned: AlphaPRho<f64> = Mixed::new(FROZEN, [2.0, 2.0], [0.0, 1.0]);
    assert_eq!(
        pinned.validate(0.5, 0.5),
        ValidationResult::Reject {
            failed: Constraint::AxisDomain
        }
    );
    let unbounded: AlphaPRho<f64> = Mixed::new(FROZEN, [-1e308, 1e308], [0.0, 1.0]);
    assert_eq!(
        unbounded.validate(0.0, 0.5),
        ValidationResult::Reject {
            failed: Constraint::AxisDomain
        }
    );
    let inside: AlphaPRho<f64> = Mixed::new(FROZEN, [1.0, 1.0], [0.0, 1.0]);
    assert_eq!(inside.validate(0.5, 0.5), ValidationResult::Valid);
    // A latent axis takes any finite z, and is refused only where its value is not finite.
    let latent: Mixed<ZBeta, ZQ3, f64> = Mixed::new(FROZEN, [-1e300, 1e300], [-50.0, 50.0]);
    assert_eq!(latent.validate(0.9, -3.0), ValidationResult::Valid);
    assert_eq!(
        latent.validate(1e10, 0.5),
        ValidationResult::Reject {
            failed: Constraint::AxisDomain
        }
    );
    // At f32 parameters the check reads them widened.
    let narrow: AlphaPRho<f32> = Mixed::new(at(FROZEN), [-0.3, 1.9], [-2.5, 2.5]);
    assert!(matches!(
        narrow.validate(0.0, 0.5),
        ValidationResult::Clamp {
            moved: [true, false],
            ..
        }
    ));
}

negative_control!(
    mixed_axis_feasibility_conjunction,
    "a check of the horizontal axis alone must let the vertical axis past its domain",
    expected = "must clamp",
    check_conjunction(
        |c, u, v| Mixed::<Alpha, ZQ0, f64>::new(c.frozen, c.h_range, c.v_range).validate(u, v)
    )
);

/// The `(z_β, z_q3)` chart on `z_β ∈ [−2, 3]`, `z_q3 ∈ [4, −1]`.
type Latents = Mixed<ZBeta, ZQ3, f64>;

/// A latent chart's placement under test.
type PlaceFn = fn(&Latents, f64, f64) -> [f64; 8];

/// Over the grid, `f` places `z_β = −2 + 5u` and `z_q3 = 4 − 5v` and keeps the frozen rest: a latent axis is kind 1,
/// `z_k` itself on its range; the decode is the shared decoder's on that `z`.
fn check_latent(f: PlaceFn) {
    let chart: Latents = Mixed::new(FROZEN, [-2.0, 3.0], [4.0, -1.0]);
    for (u, v) in grid() {
        let mut z = FROZEN;
        z[1] = -2.0 + 5.0 * u;
        z[5] = 4.0 - 5.0 * v;
        assert_eq!(f(&chart, u, v), z, "the controls at ({u}, {v})");
        assert_eq!(
            Chart::decode::<Defaults, f64>(&chart, u, v),
            decode::decode::<Defaults, f64>(&Latent::new(z))
        );
    }
}

#[test]
fn mixed_axis_latent_axes() {
    check_latent(|c, u, v| c.map::<f64>(u, v).z.z);
    check_latent(|c, u, v| c.controls::<Defaults, f64>(u, v));
    // A mass axis and a derived axis: `map` places the mass control, `controls` both.
    let chart: Mixed<ZMu1, Alpha, f64> = Mixed::new(FROZEN, [-1.0, 1.0], [0.2, 1.2]);
    let mut z = FROZEN;
    z[6] = 0.0;
    assert_eq!(chart.map::<f64>(0.5, 0.5).z, Latent::new(z));
    z[0] = SigmoidAlpha::inverse([0.7])[0];
    assert_eq!(chart.controls::<Defaults, f64>(0.5, 0.5), z);
    // Each axis sets its own coordinate and no other.
    fn coordinate<H: Quantity>() -> (Coordinate, bool) {
        (H::COORDINATE, H::DERIVED)
    }
    use Coordinate as C;
    assert_eq!(
        [
            coordinate::<ZAlpha>(),
            coordinate::<ZBeta>(),
            coordinate::<ZQ0>(),
            coordinate::<ZQ1>(),
            coordinate::<ZQ2>(),
            coordinate::<ZQ3>(),
            coordinate::<ZMu1>(),
            coordinate::<ZMu2>(),
            coordinate::<Alpha>(),
            coordinate::<Beta>(),
            coordinate::<PRhoX>(),
            coordinate::<PRhoY>(),
            coordinate::<PLambdaX>(),
            coordinate::<PLambdaY>(),
        ],
        [
            (C::ZAlpha, false),
            (C::ZBeta, false),
            (C::ZQ0, false),
            (C::ZQ1, false),
            (C::ZQ2, false),
            (C::ZQ3, false),
            (C::ZMu1, false),
            (C::ZMu2, false),
            (C::ZAlpha, true),
            (C::ZBeta, true),
            (C::ZQ0, true),
            (C::ZQ1, true),
            (C::ZQ2, true),
            (C::ZQ3, true),
        ]
    );
    // Each derived axis is set through its own link's inverse and its domain is that link's codomain.
    // Each derived axis is set through its own link's inverse; the vertical mass axis, pinned at 0.8, sets `z_μ2`.
    let x = 0.3;
    fn controls<H: Quantity>(x: f64) -> [f64; 8] {
        Mixed::<H, ZMu2, f64>::new(FROZEN, [x, x], [0.8, 0.8]).controls::<Defaults, f64>(0.0, 0.0)
    }
    let place = |k: usize, w: f64| {
        let mut z = FROZEN;
        z[k] = w;
        z[7] = 0.8;
        z
    };
    let q = SigmoidQ::inverse([x])[0];
    assert_eq!(controls::<Beta>(x), place(1, PeriodicBeta::inverse([x])[0]));
    assert_eq!(controls::<PRhoX>(x), place(2, q));
    assert_eq!(controls::<PRhoY>(x), place(3, q));
    assert_eq!(controls::<PLambdaX>(x), place(4, q));
    assert_eq!(controls::<PLambdaY>(x), place(5, q));
    assert_eq!(controls::<ZQ1>(x), place(3, x));
    assert_eq!(
        <Alpha as Quantity>::DOMAIN,
        [0.0, core::f64::consts::FRAC_PI_2]
    );
    // `β`'s domain is the circle's one period.
    assert_eq!(<Beta as Quantity>::DOMAIN, [0.0, core::f64::consts::TAU]);
    for d in [
        <PRhoX as Quantity>::DOMAIN,
        <PRhoY as Quantity>::DOMAIN,
        <PLambdaX as Quantity>::DOMAIN,
        <PLambdaY as Quantity>::DOMAIN,
    ] {
        assert_eq!(d, [-2.0, 2.0]);
    }
    assert_eq!(
        <ZMu1 as Quantity>::DOMAIN,
        [f64::NEG_INFINITY, f64::INFINITY]
    );
}

negative_control!(
    mixed_axis_latent_axes,
    "a placement with the axes swapped must fail",
    expected = "the controls at",
    check_latent(|c, u, v| c.map::<f64>(v, u).z.z)
);

/// The block-touch set under test.
type TouchFn = fn(Coordinate) -> BlockTouch;

/// `f` puts `z_α`, `z_β` in the configuration block, `z_q0` … `z_q3` in the momentum block and `z_μ1`, `z_μ2` in the
/// mass block, each in one block only.
fn check_touches(f: TouchFn) {
    let touch = |config, momentum, mass| BlockTouch {
        config,
        momentum,
        mass,
    };
    use Coordinate as C;
    for (c, want) in [
        (C::ZAlpha, touch(true, false, false)),
        (C::ZBeta, touch(true, false, false)),
        (C::ZQ0, touch(false, true, false)),
        (C::ZQ1, touch(false, true, false)),
        (C::ZQ2, touch(false, true, false)),
        (C::ZQ3, touch(false, true, false)),
        (C::ZMu1, touch(false, false, true)),
        (C::ZMu2, touch(false, false, true)),
    ] {
        assert_eq!(f(c), want, "the block of {c:?}");
    }
}

#[test]
fn mixed_axis_metadata() {
    let a = alpha_prho::<f64>();
    assert_eq!(a.name(), "Mixed");
    assert!(!a.forbids_energy_normalisation());
    let touch = |config, momentum, mass| BlockTouch {
        config,
        momentum,
        mass,
    };
    let axes = a.axes();
    assert_eq!(
        (axes[0].touches, axes[1].touches),
        (touch(true, false, false), touch(false, true, false))
    );
    assert!(!axes[0].annotation && !axes[1].annotation);
    assert_eq!(family_label(axes), "2-swept chart");
    let m: Mixed<ZMu1, ZQ2, f64> = Mixed::new(FROZEN, [0.0, 1.0], [0.0, 1.0]);
    assert_eq!(
        (m.axes()[0].touches, m.axes()[1].touches),
        (touch(false, false, true), touch(false, true, false))
    );
    check_touches(Coordinate::touches);
    // Equality reads every parameter; the label names both axes.
    let b = a;
    assert_eq!(a, b);
    assert_ne!(a, Mixed::new([0.0; 8], a.h_range, a.v_range));
    assert_ne!(a, Mixed::new(a.frozen, [0.0, 1.0], a.v_range));
    assert_ne!(a, Mixed::new(a.frozen, a.h_range, [0.0, 1.0]));
    let label = format!("{a:?}");
    assert!(
        label.starts_with("Mixed")
            && label.contains("\"alpha\"")
            && label.contains("\"p_rho_x\"")
            && label.contains("frozen")
            && label.contains("h_range")
            && label.contains("v_range"),
        "{label}"
    );
}

negative_control!(
    mixed_axis_metadata,
    "a block-touch set that puts the mass controls in the momentum block must fail",
    expected = "the block of ZMu1",
    check_touches(|c| {
        let t = c.touches();
        BlockTouch {
            momentum: t.momentum | t.mass,
            mass: false,
            ..t
        }
    })
);

// ── per_pixel_mass_declared ─────────────────────────────────────────────────────────────────────────────────────

/// A chart that declares nothing beyond the trait's required items.
struct Undeclared;

impl Chart for Undeclared {
    type Param = f64;
    fn map<F: spirv_std::num_traits::Float + From<f64>>(&self, _u: F, _v: F) -> ChartOut<F> {
        ChartOut {
            z: Latent::new([F::zero(); 8]),
        }
    }
    fn name(&self) -> &str {
        "Undeclared"
    }
    fn validate(&self, _u: f64, _v: f64) -> ValidationResult {
        ValidationResult::Valid
    }
}

#[test]
fn per_pixel_mass_declared_by_every_chart() {
    let invariant = Invariant {
        z_cfg: [0.0, 0.0],
        z_mass: [0.3, -0.2],
        k_max: 1.0,
        gamma_k: 2.0,
    };
    let sphere = ShapeSphere {
        map: ShapeMap::Spherical,
        n0: [0.0, 0.0, 1.0],
        e1: [1.0, 0.0, 0.0],
        e2: [0.0, 1.0, 0.0],
        scale: 1.0,
        inertia: 1.0,
        phase: 0.0,
        z_mass: [0.3, -0.2],
        z_mom: [0.0; 4],
    };
    let latent = LatentChart {
        z0: [0.0; 8],
        q1: [0.0; 8],
        q2: [0.0; 8],
    };
    let declared = [
        (
            "MassSimplex",
            ternary::<f64>(0.5).requires_per_pixel_mass(),
            true,
        ),
        (
            "Burrau",
            Burrau {
                nu_range: [0.1, 0.9],
                k_max: 1.0,
                gamma_k: 2.0,
            }
            .requires_per_pixel_mass(),
            true,
        ),
        (
            "EuclidPlane",
            EuclidPlane {
                m_range: [1.0, 32.0],
                nu_range: [0.1, 0.9],
            }
            .requires_per_pixel_mass(),
            true,
        ),
        (
            "BurrauThetaK",
            theta_k::<f64>().requires_per_pixel_mass(),
            true,
        ),
        (
            "BurrauThetaLz",
            theta_lz::<f64>().requires_per_pixel_mass(),
            true,
        ),
        (
            "BurrauThetaDeltaM",
            delta_m::<f64>().requires_per_pixel_mass(),
            true,
        ),
        (
            "Mixed (z_μ1, α)",
            Mixed::<ZMu1, Alpha, f64>::new(FROZEN, [0.0, 1.0], [0.1, 1.0])
                .requires_per_pixel_mass(),
            true,
        ),
        (
            "Mixed (α, z_μ2)",
            Mixed::<Alpha, ZMu2, f64>::new(FROZEN, [0.1, 1.0], [0.0, 1.0])
                .requires_per_pixel_mass(),
            true,
        ),
        (
            "Mixed (z_μ1, z_μ2)",
            Mixed::<ZMu1, ZMu2, f64>::new(FROZEN, [0.0, 1.0], [0.0, 1.0]).requires_per_pixel_mass(),
            true,
        ),
        (
            "Mixed (α, p_ρ)",
            alpha_prho::<f64>().requires_per_pixel_mass(),
            false,
        ),
        (
            "Mixed (z_β, z_q3)",
            Mixed::<ZBeta, ZQ3, f64>::new(FROZEN, [0.0, 1.0], [0.0, 1.0]).requires_per_pixel_mass(),
            false,
        ),
        ("Latent", latent.requires_per_pixel_mass(), true),
        ("ShapeSphere", sphere.requires_per_pixel_mass(), false),
        (
            "InvariantLE",
            InvariantLE(invariant).requires_per_pixel_mass(),
            false,
        ),
        (
            "InvariantLK",
            InvariantLK(invariant).requires_per_pixel_mass(),
            false,
        ),
        (
            "the trait's default",
            Undeclared.requires_per_pixel_mass(),
            true,
        ),
    ];
    for (name, got, want) in declared {
        assert_eq!(got, want, "{name} declares requires_per_pixel_mass = {got}");
    }
    // Each declaration is the masses' behaviour, wherever the chart's type decides it.
    fn behaves<C: Chart<Param = f64>>(chart: &C) {
        check_flag_is_masses(chart, chart.requires_per_pixel_mass());
    }
    behaves(&ternary::<f64>(0.5));
    behaves(&Mixed::<ZMu1, Alpha, f64>::new(
        FROZEN,
        [-1.0, 1.0],
        [0.1, 1.4],
    ));
    behaves(&Mixed::<Alpha, ZMu2, f64>::new(
        FROZEN,
        [0.1, 1.4],
        [-1.0, 1.0],
    ));
    behaves(&alpha_prho::<f64>());
    behaves(&Mixed::<ZBeta, ZQ3, f64>::new(
        FROZEN,
        [0.0, 1.0],
        [0.0, 1.0],
    ));
    behaves(&sphere);
    behaves(&Burrau {
        nu_range: [0.1, 0.9],
        k_max: 1.0,
        gamma_k: 2.0,
    });
    behaves(&theta_k::<f64>());
    behaves(&theta_lz::<f64>());
    behaves(&delta_m::<f64>());
    behaves(&EuclidPlane {
        m_range: [1.0, 32.0],
        nu_range: [0.1, 0.9],
    });
}

/// Whether `chart`'s masses vary over the grid is `flag`, the declaration under check.
fn check_flag_is_masses<C: Chart<Param = f64>>(chart: &C, flag: bool) {
    let at = |u, v| Chart::decode::<Defaults, f64>(chart, u, v).ic.m;
    let varies = grid().into_iter().any(|(u, v)| at(u, v) != at(0.5, 0.5));
    assert_eq!(
        varies,
        flag,
        "{}'s masses vary: {varies}, its declaration {flag}",
        chart.name()
    );
}

negative_control!(
    per_pixel_mass_declared_by_every_chart,
    "a mass-axis chart's masses checked against a declaration of false must fail",
    expected = "masses vary: true",
    check_flag_is_masses(
        &Mixed::<Alpha, ZMu2, f64>::new(FROZEN, [0.1, 1.4], [-1.0, 1.0]),
        false
    )
);

// ── per_pixel_mass_trait_decode ─────────────────────────────────────────────────────────────────────────────────

/// A chart's decode under the default links, behind a function pointer so a control runs the check on a broken one.
type TraitDecodeFn<C, R> = fn(&C, R, R) -> Decoded<R>;

/// Over the grid at `R`, `f` (the trait's [`Chart::decode`] under check) is [`ChartDecode::decode_at`], IC, label and
/// descriptor, compared by their `Debug` forms, which round-trip every float and its sign, NaN included.
fn check_trait_decode<R: Q, C: ChartDecode<Param = R>>(chart: &C, f: TraitDecodeFn<C, R>) {
    for (u, v) in grid() {
        let (u, v) = (R::of(u), R::of(v));
        let got = format!("{:?}", f(chart, u, v));
        let want = format!("{:?}", ChartDecode::decode_at::<Defaults, R>(chart, u, v));
        assert!(
            got == want,
            "{}'s Chart::decode is not its decode_at at ({}, {}) at {}",
            chart.name(),
            u.f(),
            v.f(),
            R::LABEL
        );
    }
}

/// `chart` declares `requires_per_pixel_mass`, and its trait [`Chart::decode`] gives more than one mass triple over
/// the grid at `R`.
fn check_trait_masses_vary<R: Q, C: Chart<Param = R>>(chart: &C) {
    assert!(
        chart.requires_per_pixel_mass(),
        "{} does not declare requires_per_pixel_mass",
        chart.name()
    );
    let mut masses: Vec<String> = grid()
        .into_iter()
        .map(|(u, v)| {
            format!(
                "{:?}",
                Chart::decode::<Defaults, R>(chart, R::of(u), R::of(v)).ic.m
            )
        })
        .collect();
    masses.sort();
    masses.dedup();
    assert!(
        masses.len() > 1,
        "{}'s Chart::decode gives {} mass triple(s) over the grid at {}",
        chart.name(),
        masses.len(),
        R::LABEL
    );
}

/// The `(ν, K)` chart checked.
fn nu_k<R: Q>() -> Burrau<R> {
    Burrau {
        nu_range: [R::of(0.1), R::of(0.9)],
        k_max: R::of(1.0),
        gamma_k: R::of(2.0),
    }
}

/// The acute-angle range checked, inside `(0, π/4]`.
fn theta_range<R: Q>() -> [R; 2] {
    [R::of(0.2), R::of(core::f64::consts::FRAC_PI_4)]
}

/// The `(θ, K)` chart checked.
fn theta_k<R: Q>() -> BurrauThetaK<R> {
    BurrauThetaK {
        theta_range: theta_range(),
        k_max: R::of(1.0),
        gamma_k: R::of(2.0),
    }
}

/// The `(θ, L_z)` chart checked.
fn theta_lz<R: Q>() -> BurrauThetaLz<R> {
    BurrauThetaLz {
        theta_range: theta_range(),
        k: R::of(0.5),
        lz_fraction: R::of(0.9),
    }
}

/// The δm strip checked, toward equal masses.
fn delta_m<R: Q>() -> BurrauThetaDeltaM<R> {
    BurrauThetaDeltaM {
        theta_range: theta_range(),
        m_target: BurrauThetaDeltaM::<R>::equal_masses(),
    }
}

/// The Euclid plane checked.
fn euclid<R: Q>() -> EuclidPlane<R> {
    EuclidPlane {
        m_range: [R::of(1.0), R::of(32.0)],
        nu_range: [R::of(0.1), R::of(0.9)],
    }
}

/// The mixed charts with a mass axis: on the horizontal axis, on the vertical, and on both.
type MassAxisCharts<R> = (
    Mixed<ZMu1, Alpha, R>,
    Mixed<Alpha, ZMu2, R>,
    Mixed<ZMu1, ZMu2, R>,
);

/// The mixed charts with a mass axis checked.
fn mass_axis_charts<R: Q>() -> MassAxisCharts<R> {
    (
        Mixed::new(at(FROZEN), at([-1.0, 1.0]), at([0.1, 1.4])),
        Mixed::new(at(FROZEN), at([0.1, 1.4]), at([-1.0, 1.0])),
        Mixed::new(at(FROZEN), at([-1.0, 1.0]), at([-1.0, 1.0])),
    )
}

/// [`check_trait_decode`] on every chart that declares `requires_per_pixel_mass` and whose masses its type decides,
/// at `R`.
fn check_trait_decodes<R: Q>()
where
    f64: From<R>,
{
    let (h, v, both) = mass_axis_charts::<R>();
    check_trait_decode(&ternary::<R>(0.5), Chart::decode::<Defaults, R>);
    check_trait_decode(&nu_k::<R>(), Chart::decode::<Defaults, R>);
    check_trait_decode(&euclid::<R>(), Chart::decode::<Defaults, R>);
    check_trait_decode(&theta_k::<R>(), Chart::decode::<Defaults, R>);
    check_trait_decode(&theta_lz::<R>(), Chart::decode::<Defaults, R>);
    check_trait_decode(&delta_m::<R>(), Chart::decode::<Defaults, R>);
    check_trait_decode(&h, Chart::decode::<Defaults, R>);
    check_trait_decode(&v, Chart::decode::<Defaults, R>);
    check_trait_decode(&both, Chart::decode::<Defaults, R>);
}

#[test]
fn per_pixel_mass_trait_decode_is_decode_at() {
    check_trait_decodes::<f64>();
    check_trait_decodes::<f32>();
}

negative_control!(
    per_pixel_mass_trait_decode_is_decode_at,
    "the trait's default decode on the (ν, K) chart, the shared decoder on Φ's zero vector, must fail the check",
    expected = "Burrau's Chart::decode is not its decode_at",
    check_trait_decode(&nu_k::<f64>(), |c, u, v| decode::decode::<Defaults, f64>(
        &c.map(u, v).z
    ))
);

/// [`check_trait_masses_vary`] on the same charts at `R`.
fn check_trait_masses<R: Q>()
where
    f64: From<R>,
{
    let (h, v, both) = mass_axis_charts::<R>();
    check_trait_masses_vary(&ternary::<R>(0.5));
    check_trait_masses_vary(&nu_k::<R>());
    check_trait_masses_vary(&euclid::<R>());
    check_trait_masses_vary(&theta_k::<R>());
    check_trait_masses_vary(&theta_lz::<R>());
    check_trait_masses_vary(&delta_m::<R>());
    check_trait_masses_vary(&h);
    check_trait_masses_vary(&v);
    check_trait_masses_vary(&both);
}

#[test]
fn per_pixel_mass_trait_decode_varies() {
    check_trait_masses::<f64>();
    check_trait_masses::<f32>();
}

negative_control!(
    per_pixel_mass_trait_decode_varies,
    "a declared chart whose masses are held, the latent chart with no sweep, must fail the check",
    expected = "Latent's Chart::decode gives 1 mass triple(s)",
    check_trait_masses_vary(&LatentChart {
        z0: [0.0; 8],
        q1: [0.0; 8],
        q2: [0.0; 8],
    })
);

/// The invariant charts' frozen part checked: a mass point off the equal masses.
fn invariant_part<R: Q>() -> Invariant<R> {
    Invariant {
        z_cfg: [R::of(0.4), R::of(-0.3)],
        z_mass: [R::of(0.3), R::of(-0.2)],
        k_max: R::of(1.0),
        gamma_k: R::of(2.0),
    }
}

/// [`check_trait_decode`] on the invariant charts at `R`: they declare no per-pixel mass, but their trait decode is
/// still the construction's.
fn check_invariant_trait_decodes<R: Q>() {
    check_trait_decode(
        &InvariantLE(invariant_part::<R>()),
        Chart::decode::<Defaults, R>,
    );
    check_trait_decode(
        &InvariantLK(invariant_part::<R>()),
        Chart::decode::<Defaults, R>,
    );
}

#[test]
fn per_pixel_mass_trait_decode_invariant() {
    check_invariant_trait_decodes::<f64>();
    check_invariant_trait_decodes::<f32>();
}

negative_control!(
    per_pixel_mass_trait_decode_invariant,
    "the trait's default decode on the (L_z, E) chart, the shared decoder on Φ's frozen controls, must fail the check",
    expected = "InvariantLE's Chart::decode is not its decode_at",
    check_trait_decode(&InvariantLE(invariant_part::<f64>()), |c, u, v| {
        decode::decode::<Defaults, f64>(&c.map(u, v).z)
    })
);

// ── per_pixel_mass_stage ────────────────────────────────────────────────────────────────────────────────────────

/// A decode stage compute entry point, called natively.
type Entry = fn(UVec3, &DecodeUniforms, &[f32], &mut [u32], &mut [u32], &mut [u32]);

/// `chart`'s uniform round-trips it, and `entry`, called natively over a few points and three invocations past them,
/// writes at each point the stage's `sample` of `V::Chart`: its `(m, r, p)`, label and descriptor.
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

/// The ternary plot as the kernel holds it.
fn stage_ternary() -> MassSimplex<f32> {
    ternary::<f32>(0.4)
}

#[test]
fn per_pixel_mass_stage_entry_points() {
    check_stage::<MassSimplexDefaults>(mass_simplex_defaults, stage_ternary());
    check_stage::<BurrauDefaults>(
        burrau_defaults,
        Burrau {
            nu_range: [0.1, 0.8],
            k_max: 1.5,
            gamma_k: 2.0,
        },
    );
    check_stage::<EuclidPlaneDefaults>(
        euclid_plane_defaults,
        EuclidPlane {
            m_range: [2.0, 16.0],
            nu_range: [0.2, 0.7],
        },
    );
    check_stage::<MixedMu1AlphaDefaults>(
        mixed_mu1_alpha_defaults,
        Mixed::new(at(FROZEN), [-1.5, 1.0], [0.2, 1.3]),
    );
    assert_eq!(
        [
            MassSimplexDefaults::ENTRY,
            BurrauDefaults::ENTRY,
            EuclidPlaneDefaults::ENTRY,
            MixedMu1AlphaDefaults::ENTRY,
        ],
        [
            "stage_decode_mass_simplex_defaults",
            "stage_decode_burrau_defaults",
            "stage_decode_euclid_plane_defaults",
            "stage_decode_mixed_mu1_alpha_defaults",
        ]
    );
}

negative_control!(
    per_pixel_mass_stage_entry_points,
    "the latent chart's entry point on the ternary plot's uniform is not the chart's decode",
    expected = "the entry point's decode is not the chart's",
    check_stage::<MassSimplexDefaults>(kernel::stage::decode::latent_defaults, stage_ternary())
);

/// The ternary plot, the mixed `(α, p_ρ)` chart and the per-pixel mass flags, written from the
/// requirements (chart_reference §1.3, §4.4, §4.5; chart_decoder_contract § "The four axis kinds";
/// inverse_encode_contract § "Chart-aware validation"; lowering Part 3 "Mass source"), not from the implementation.
/// Each decode check runs at the f64 and the f32 instantiation of the one source, natively.
/// - `ternary_masses`: over a 65 × 65 lattice of `[0,1]²` (edges and corners included) and a
///   low-discrepancy interior set, every pixel's decoded masses are `≥ ε_m` and sum to 1, and they are §4.5's formula
///   evaluated here: `x = u`, `y = (1 − u)v`, `(m₀, m₁, m₂) = (1 − x − y, x, y)`, `m ← (1 − 3ε_m)m + ε_m`; the default
///   `ε_m` is `10⁻⁴`.
/// - `ternary_geometry`: the geometry is fixed at `ν₀`: at every pixel the decoded triangle has
///   its right angle at body 0 and sides opposite bodies 0, 1, 2 in the ratio `c : b : a` of `ν₀`'s Burrau triangle
///   (`a = 1 − ν₀²`, `b = 2ν₀`, `c = 1 + ν₀²`; mass `i` is the side opposite body `i`); every momentum is zero.
/// - `ternary_marker`: the Burrau marker lies in `[0,1]²` and the decode there gives the Burrau
///   masses `(c, b, a)/(a + b + c)` (at `ν₀ = 1/2`, `(5, 4, 3)/12`).
/// - `ternary_validate` (inverse_encode_contract layer 2, "Mass simplex"): every point of `[0,1]²` is valid;
///   any point whose raw masses leave the simplex (some `mᵢ < 0`) is not; `ν₀ ∉ (0, 1)` is refused; a clamp lands on a
///   valid point.
/// - `mixed_alpha_prho`: the `(α, p_ρ)` chart decodes through the shared decoder: its decode
///   is bit-identical to `kernel::decode::decode` on `z(u, v)`, the frozen controls with `z_α` and `z_q0` set through
///   the selection's own link inverses at `α(u) = lo + (hi − lo)u`, `p_ρ(v)` likewise; the decoded `α` and `p_ρ,x` are
///   the axes' values to within one pixel's step of the axis.
/// - `mixed_feasibility` (inverse_encode layer 2 "Mixed-axis charts inherit both axes'
///   constraints"): on a lattice reaching past both axes' domains (`α ∈ [0, π/2]`, `p ∈ [−q_max, q_max]`), validate is
///   `Valid` exactly where both axes are inside their domains; outside, a clamp moves exactly the failing axes and lands
///   on a valid point; an axis that is a latent coordinate adds no constraint.
/// - `per_pixel_mass_flags`: the ternary plot, the `(ν, K)` chart, the Euclid plane and mixed
///   charts with a mass axis declare `requires_per_pixel_mass`; each chart that declares it *false* has bit-identical
///   masses at every pixel, so a uniform mass describes it; each mass-varying chart's masses do vary, from its decode.
///
/// **Tolerances.** Every quantity compared has magnitude at most a few and comes from a handful of operations: `RND =
/// 64` eps absolute (relative for ratios), a rounding bound, as the mixed-chart checks state it. The axis round trip is held to
/// the pixel step, the axis's own resolution, with no constant. `ε_m` is the register's `mass_simplex_eps_m`.
///
/// **Domain** (pitfalls §10): the stateless decode, its inputs held fixed; no trajectory. The GPU half of the per-pixel
/// mass check is the implementer's `engine/tests/per_pixel_mass_gpu.rs`.
///
/// Each test has a registered negative control naming the panic it expects.
mod ternary_and_mixed {
    use std::fmt::Debug;

    use kernel::chart::invariant::{Invariant, WarpReal};
    use kernel::chart::mixed::{Alpha, PRhoX, ZMu1, ZMu2, ZQ0};
    use kernel::chart::shape_sphere::ShapeMap;
    use kernel::chart::{
        Burrau, Chart, ChartDecode, EuclidPlane, InvariantLE, InvariantLK, MassSimplex, Mixed,
        ShapeSphere, ValidationResult,
    };
    use kernel::decode::{self, Decoded, Latent};
    use kernel::generated::links::{Codomain, Defaults, Link, LinkReal, Momentum, Selection};
    use kernel::payload::PayloadReal;
    use validation::{
        negative_control, EUCLID_M_MAX, EUCLID_M_MIN, EUCLID_NU_MAX, EUCLID_NU_MIN, GAMMA_K, K_MAX,
        MASS_SIMPLEX_EPS_M,
    };

    /// Rounding bound, in eps (the module's note).
    const RND: f64 = 64.0;

    // ── Precisions ──────────────────────────────────────────────────────────────────────────────────────────────────

    trait Q:
        LinkReal + PayloadReal + WarpReal + Copy + Debug + PartialEq + PartialOrd + From<Self>
    {
        const EPS: f64;
        const LABEL: &'static str;
        fn f(self) -> f64;
        fn of(x: f64) -> Self;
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
    }

    impl Q for f32 {
        const EPS: f64 = f32::EPSILON as f64;
        const LABEL: &'static str = "f32";
        fn f(self) -> f64 {
            self as f64
        }
        fn of(x: f64) -> Self {
            x as f32
        }
    }

    /// A deterministic low-discrepancy sequence on `(0, 1)`.
    fn golden(i: usize, k: f64) -> f64 {
        (0.5 + i as f64 * k).fract()
    }

    /// The 65 × 65 lattice of `[0,1]²`, then 400 interior points.
    fn pixels() -> Vec<(f64, f64)> {
        let mut out = Vec::new();
        for i in 0..=64 {
            for j in 0..=64 {
                out.push((i as f64 / 64.0, j as f64 / 64.0));
            }
        }
        for i in 0..400 {
            out.push((
                golden(i, 0.618_033_988_749_894_9),
                golden(i, 0.754_877_666_246_692_7),
            ));
        }
        out
    }

    fn eps_m() -> f64 {
        MASS_SIMPLEX_EPS_M.number()
    }

    /// The Burrau triangle's sides at `ν` (chart_reference §4.5).
    fn sides(nu: f64) -> (f64, f64, f64) {
        (1.0 - nu * nu, 2.0 * nu, 1.0 + nu * nu)
    }

    /// §4.5's buffered simplex masses at `(u, v)`, in f64, from the corpus's formula.
    fn formula(eps: f64, u: f64, v: f64) -> [f64; 3] {
        let x = u;
        let y = (1.0 - u) * v;
        let raw = [1.0 - x - y, x, y];
        raw.map(|m| (1.0 - 3.0 * eps) * m + eps)
    }

    fn ternary<R: Q>(nu0: f64, eps: f64) -> MassSimplex<R> {
        MassSimplex {
            nu0: R::of(nu0),
            eps_m: R::of(eps),
        }
    }

    fn ternary_decode<R: Q>(chart: &MassSimplex<R>, u: f64, v: f64) -> Decoded<R>
    where
        f64: From<R>,
    {
        Chart::decode::<Defaults, R>(chart, R::of(u), R::of(v))
    }

    // ── The ternary plot: the masses ───────────────────────────────────────────────────────────────────────────────────

    /// Every pixel's masses are `≥ want_floor`, sum to 1 and are the formula's at `formula_eps`.
    fn check_masses<R: Q>(chart_eps: f64, want_floor: f64, formula_eps: f64)
    where
        f64: From<R>,
    {
        let chart = ternary::<R>(0.5, chart_eps);
        let tol = RND * R::EPS;
        let floor = R::of(want_floor);
        for (u, v) in pixels() {
            let d = ternary_decode(&chart, u, v);
            let m = d.ic.m;
            for (k, mk) in m.iter().enumerate() {
                assert!(
                    *mk >= floor,
                    "{}: mass {k} at ({u}, {v}) is {mk:?}, below ε_m",
                    R::LABEL
                );
            }
            let sum: f64 = m.iter().map(|x| x.f()).sum();
            assert!(
                (sum - 1.0).abs() <= tol,
                "{}: the masses at ({u}, {v}) sum to {sum}",
                R::LABEL
            );
            // The pixel's own (u, v) at this precision, so the formula sees what the chart saw.
            let want = formula(formula_eps, R::of(u).f(), R::of(v).f());
            for k in 0..3 {
                assert!(
                    (m[k].f() - want[k]).abs() <= tol,
                    "{}: mass {k} at ({u}, {v}) is {:?}, the formula's {}",
                    R::LABEL,
                    m[k],
                    want[k]
                );
            }
            assert_eq!(d.degenerate, None, "{}: DEGENERATE at ({u}, {v})", R::LABEL);
        }
    }

    #[test]
    fn ternary_masses() {
        assert_eq!(
            eps_m(),
            1e-4,
            "the default ε_m is chart_reference §4.5's 10⁻⁴"
        );
        check_masses::<f64>(eps_m(), eps_m(), eps_m());
        check_masses::<f32>(eps_m(), eps_m(), eps_m());
    }

    negative_control!(
        ternary_masses,
        "a chart with no buffer reaches 0 at the simplex's corners, below ε_m",
        expected = "below ε_m",
        check_masses::<f64>(0.0, eps_m(), 0.0)
    );

    negative_control!(
        ternary_masses_formula,
        "the formula at 3ε_m is not the chart's at ε_m",
        expected = "the formula's",
        check_masses::<f64>(eps_m(), 0.0, 3.0 * eps_m())
    );

    // ── The ternary plot: the geometry, fixed at ν₀, at rest ────────────────────────────────────────────────────────────

    fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
        ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
    }

    /// At every pixel the triangle is `want_nu`'s: right angle at body 0, sides opposite bodies 0, 1, 2 as `c : b : a`;
    /// every momentum 0.
    fn check_geometry<R: Q>(nu0: f64, want_nu: f64)
    where
        f64: From<R>,
    {
        let chart = ternary::<R>(nu0, eps_m());
        let (a, b, c) = sides(want_nu);
        let tol = RND * R::EPS;
        for (u, v) in pixels() {
            let d = ternary_decode(&chart, u, v);
            let r = d.ic.r.map(|p| p.map(|x| x.f()));
            let opp = [dist(r[1], r[2]), dist(r[2], r[0]), dist(r[0], r[1])];
            let want = [c, b, a];
            for k in 0..3 {
                let got = opp[k] / opp[0];
                let w = want[k] / want[0];
                assert!(
                (got - w).abs() <= tol,
                "{}: at ({u}, {v}) side opposite body {k} over the hypotenuse is {got}, the triangle's {w}",
                R::LABEL
            );
            }
            let e1 = [r[1][0] - r[0][0], r[1][1] - r[0][1]];
            let e2 = [r[2][0] - r[0][0], r[2][1] - r[0][1]];
            let cos = (e1[0] * e2[0] + e1[1] * e2[1]) / (opp[2] * opp[1]);
            assert!(
                cos.abs() <= tol,
                "{}: at ({u}, {v}) the angle at body 0 has cosine {cos}",
                R::LABEL
            );
            for (i, p) in d.ic.p.iter().enumerate() {
                assert!(
                    p[0] == R::of(0.0) && p[1] == R::of(0.0),
                    "{}: at ({u}, {v}) body {i} moves: {p:?}",
                    R::LABEL
                );
            }
        }
    }

    #[test]
    fn ternary_geometry() {
        for nu0 in [0.5, 0.25, 0.8, 1.0 / 3.0] {
            check_geometry::<f64>(nu0, nu0);
            check_geometry::<f32>(nu0, nu0);
        }
    }

    negative_control!(
        ternary_geometry,
        "the triangle at ν₀ = 1/2 is not the one at ν = 1/3",
        expected = "the triangle's",
        check_geometry::<f64>(0.5, 1.0 / 3.0)
    );

    // ── The ternary plot: the Burrau marker ────────────────────────────────────────────────────────────────────────────

    /// The marker of the chart at `nu0` lies in `[0,1]²`, and the decode there gives the Burrau masses at `want_nu`.
    fn check_marker<R: Q>(nu0: f64, want_nu: f64)
    where
        f64: From<R>,
    {
        let chart = ternary::<R>(nu0, eps_m());
        let [u, v] = chart.marker();
        assert!(
            (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v),
            "{}: the marker ({u}, {v}) is outside [0,1]²",
            R::LABEL
        );
        let (a, b, c) = sides(want_nu);
        let s = a + b + c;
        let want = [c / s, b / s, a / s];
        let m = ternary_decode(&chart, u, v).ic.m;
        for k in 0..3 {
            assert!(
                (m[k].f() - want[k]).abs() <= RND * R::EPS,
                "{}: at the marker mass {k} is {:?}, not the Burrau mass {}",
                R::LABEL,
                m[k],
                want[k]
            );
        }
    }

    #[test]
    fn ternary_marker() {
        // ν₀ = 1/2: the (3, 4, 5) triangle, masses (5, 4, 3)/12 (mass i the side opposite body i, body 0 at the right
        // angle).
        let (a, b, c) = sides(0.5);
        assert_eq!(
            [c / (a + b + c), b / (a + b + c), a / (a + b + c)],
            [5.0 / 12.0, 4.0 / 12.0, 3.0 / 12.0]
        );
        for nu0 in [0.5, 0.25, 0.8, 0.05, 0.95] {
            check_marker::<f64>(nu0, nu0);
            check_marker::<f32>(nu0, nu0);
        }
    }

    negative_control!(
        ternary_marker,
        "the marker at ν₀ = 1/2 is not where the masses of ν = 1/4 are",
        expected = "not the Burrau mass",
        check_marker::<f64>(0.5, 0.25)
    );

    // ── Layer 2 for the ternary plot ───────────────────────────────────────────────────────────────────────────────────

    /// Whether every raw mass of `(u, v)` is `≥ 0`, by §4.5's formula.
    fn raw_in_simplex(u: f64, v: f64) -> bool {
        let x = u;
        let y = (1.0 - u) * v;
        x >= 0.0 && y >= 0.0 && 1.0 - x - y >= 0.0
    }

    fn check_ternary_validate(eps: f64, in_simplex: fn(f64, f64) -> bool) {
        let chart = ternary::<f64>(0.5, eps);
        for i in 0..=40 {
            for j in 0..=40 {
                let (u, v) = (-0.5 + i as f64 / 20.0, -0.5 + j as f64 / 20.0);
                let res = chart.validate(u, v);
                let want = in_simplex(u, v);
                assert_eq!(
                    res == ValidationResult::Valid,
                    want,
                    "validate({u}, {v}) = {res:?}, the simplex says valid = {want}"
                );
                match res {
                    ValidationResult::Clamp { u: cu, v: cv, .. }
                    | ValidationResult::Project { u: cu, v: cv, .. } => {
                        assert_eq!(
                            chart.validate(cu, cv),
                            ValidationResult::Valid,
                            "the corrected point ({cu}, {cv}) of ({u}, {v}) is not valid"
                        );
                        let m = formula(eps, cu, cv);
                        assert!(
                            m.iter().all(|&x| x >= eps),
                            "masses below ε_m at the clamp {m:?}"
                        );
                    }
                    _ => {}
                }
            }
        }
        for nu0 in [0.0, 1.0, -0.2, 1.5, f64::NAN] {
            assert!(
                matches!(
                    ternary::<f64>(nu0, eps).validate(0.5, 0.5),
                    ValidationResult::Reject { .. }
                ),
                "ν₀ = {nu0} is not refused"
            );
        }
        assert!(
            matches!(
                chart.validate(f64::NAN, 0.5),
                ValidationResult::Reject { .. }
            ),
            "a NaN coordinate is not refused"
        );
    }

    #[test]
    fn ternary_validate() {
        check_ternary_validate(eps_m(), raw_in_simplex);
    }

    negative_control!(
        ternary_validate,
        "the whole plane is not the simplex",
        expected = "the simplex says valid",
        check_ternary_validate(eps_m(), |_, _| true)
    );

    // ── Mixed axes: the (α, p_ρ) chart ─────────────────────────────────────────────────────────────────────────────────

    type AlphaPRho<R> = Mixed<Alpha, PRhoX, R>;

    const FROZEN: [f64; 8] = [0.3, -0.4, 0.5, 0.25, -0.6, 0.1, 0.2, -0.3];
    const H_RANGE: [f64; 2] = [0.1, 1.4];
    const V_RANGE: [f64; 2] = [-1.5, 1.7];

    fn alpha_prho<R: Q>(h: [f64; 2], v: [f64; 2]) -> AlphaPRho<R> {
        Mixed::new(FROZEN.map(R::of), h.map(R::of), v.map(R::of))
    }

    fn lerp<R: Q>(r: [f64; 2], t: R) -> R {
        let (lo, hi) = (R::of(r[0]), R::of(r[1]));
        lo + (hi - lo) * t
    }

    /// The control `z` the `S` link maps to `x`, by the link's own inverse.
    fn alpha_control<R: Q>(x: R) -> R {
        <<Defaults as Selection>::AlphaLink as Link<1, 1>>::inverse([x])[0]
    }

    fn q0_control<R: Q>(x: R) -> R {
        <<Defaults as Selection>::Q0Link as Link<1, 1>>::inverse([x])[0]
    }

    /// The chart's decode is the shared decoder on `z(u, v)` built here: `z_α` at slot `alpha_slot`, `z_q0` at slot 2,
    /// the rest frozen. The decoded `α`, `p_ρ,x` are the axes' values to within one pixel step.
    fn check_alpha_prho<R: Q>(alpha_slot: usize)
    where
        f64: From<R>,
    {
        let chart = alpha_prho::<R>(H_RANGE, V_RANGE);
        let n = 64;
        for i in 0..=n {
            for j in 0..=n {
                let (u, v) = (R::of(i as f64 / n as f64), R::of(j as f64 / n as f64));
                let got = Chart::decode::<Defaults, R>(&chart, u, v);
                let alpha = lerp(H_RANGE, u);
                let p = lerp(V_RANGE, v);
                let mut z = FROZEN.map(R::of);
                z[alpha_slot] = alpha_control(alpha);
                z[2] = q0_control(p);
                let want = decode::decode::<Defaults, R>(&Latent::new(z));
                assert!(
                got.ic == want.ic
                    && got.descriptor == want.descriptor
                    && got.degenerate == want.degenerate,
                "{}: at ({u:?}, {v:?}) the chart's decode is not the shared decoder's on z(u, v)",
                R::LABEL
            );
                let step_a = (H_RANGE[1] - H_RANGE[0]) / n as f64;
                let step_p = (V_RANGE[1] - V_RANGE[0]) / n as f64;
                assert!(
                    (got.config.alpha.f() - alpha.f()).abs() < step_a,
                    "{}: the decoded α {:?} is not α(u) = {alpha:?}",
                    R::LABEL,
                    got.config.alpha
                );
                assert!(
                    (got.momentum.p_rho[0].f() - p.f()).abs() < step_p,
                    "{}: the decoded p_ρ,x {:?} is not p(v) = {p:?}",
                    R::LABEL,
                    got.momentum.p_rho[0]
                );
            }
        }
    }

    #[test]
    fn mixed_alpha_prho() {
        check_alpha_prho::<f64>(0);
        check_alpha_prho::<f32>(0);
        // The (α, p_ρ) chart has no mass axis: its masses are the frozen controls', and the shared decoder's.
        let chart = alpha_prho::<f64>(H_RANGE, V_RANGE);
        let a = Chart::decode::<Defaults, f64>(&chart, 0.1, 0.9).ic.m;
        let b = Chart::decode::<Defaults, f64>(&chart, 0.8, 0.2).ic.m;
        assert_eq!(a, b, "the (α, p_ρ) chart's masses vary with (u, v)");
    }

    negative_control!(
        mixed_alpha_prho,
        "a z with α's control in β's slot is not the chart's",
        expected = "is not the shared decoder's",
        check_alpha_prho::<f64>(1)
    );

    // ── Mixed axes: feasibility, the conjunction ───────────────────────────────────────────────────────────────────────

    fn alpha_ok(x: f64) -> bool {
        (0.0..=core::f64::consts::FRAC_PI_2).contains(&x)
    }

    fn p_ok(x: f64) -> bool {
        (-Momentum::HI..=Momentum::HI).contains(&x) && Momentum::LO == -Momentum::HI
    }

    /// On a lattice of `[−0.5, 1.5]²`, the `(α, p_ρ)` chart over ranges reaching past both domains: valid exactly where
    /// `expect` says, and a clamp moves exactly the failing axes onto a valid point.
    fn check_conjunction(expect: fn(bool, bool) -> bool) {
        // α(u) on [−0.5, 1.5] spans [−0.55, 2.05], past [0, π/2] both ways; p(v) spans [−4.7, 4.9], past [−2, 2].
        let chart = alpha_prho::<f64>(H_RANGE, V_RANGE);
        let mut seen = [[false; 2]; 2];
        for i in 0..=80 {
            for j in 0..=80 {
                let (u, v) = (-0.5 + i as f64 / 40.0, -0.5 + j as f64 / 40.0);
                let (ha, vp) = (
                    H_RANGE[0] + (H_RANGE[1] - H_RANGE[0]) * u,
                    V_RANGE[0] + (V_RANGE[1] - V_RANGE[0]) * v,
                );
                // Skip the lattice points within a rounding of an edge, where either answer is right.
                let near = |x: f64, e: f64| (x - e).abs() < 1e-9;
                if near(ha, 0.0)
                    || near(ha, core::f64::consts::FRAC_PI_2)
                    || near(vp, Momentum::HI)
                    || near(vp, -Momentum::HI)
                {
                    continue;
                }
                let (ok_h, ok_v) = (alpha_ok(ha), p_ok(vp));
                seen[ok_h as usize][ok_v as usize] = true;
                let res = chart.validate(u, v);
                let want = expect(ok_h, ok_v);
                assert_eq!(
                res == ValidationResult::Valid,
                want,
                "validate({u}, {v}) (α = {ha}, p = {vp}) = {res:?}, the conjunction says valid = {want}"
            );
                if let ValidationResult::Clamp {
                    u: cu,
                    v: cv,
                    moved,
                    ..
                } = res
                {
                    assert_eq!(
                        moved,
                        [!ok_h, !ok_v],
                        "the clamp of ({u}, {v}) moved {moved:?}"
                    );
                    assert_eq!(
                        cu == u,
                        ok_h,
                        "the clamp of ({u}, {v}) moved u wrongly: {cu}"
                    );
                    assert_eq!(
                        cv == v,
                        ok_v,
                        "the clamp of ({u}, {v}) moved v wrongly: {cv}"
                    );
                    assert_eq!(
                        chart.validate(cu, cv),
                        ValidationResult::Valid,
                        "the clamp ({cu}, {cv}) of ({u}, {v}) is not valid"
                    );
                }
            }
        }
        assert_eq!(seen, [[true; 2]; 2], "the lattice missed a quadrant");
        // A latent axis adds no constraint: (z_q0, α) is α's check alone.
        let latent_h: Mixed<ZQ0, Alpha, f64> = Mixed::new(FROZEN, [-50.0, 50.0], H_RANGE);
        for i in 0..=80 {
            for j in 0..=80 {
                let (u, v) = (-0.5 + i as f64 / 40.0, -0.5 + j as f64 / 40.0);
                let ha = H_RANGE[0] + (H_RANGE[1] - H_RANGE[0]) * v;
                if (ha).abs() < 1e-9 || (ha - core::f64::consts::FRAC_PI_2).abs() < 1e-9 {
                    continue;
                }
                let res = latent_h.validate(u, v);
                assert_eq!(
                    res == ValidationResult::Valid,
                    expect(alpha_ok(ha), true),
                    "(z_q0, α): validate({u}, {v}) = {res:?}, the conjunction disagrees"
                );
            }
        }
    }

    #[test]
    fn mixed_feasibility() {
        check_conjunction(|h, v| h && v);
    }

    negative_control!(
        mixed_feasibility,
        "feasibility is not α's check alone: the p_ρ axis's must be inherited too",
        expected = "the conjunction says valid",
        check_conjunction(|h, _| h)
    );

    // ── Every chart declares requires_per_pixel_mass ──────────────────────────────────────────────────────────────────

    /// The distinct mass triples `decode` gives at a 9 × 9 lattice of `[0,1]²`.
    fn mass_set(decode: &dyn Fn(f64, f64) -> Decoded<f64>) -> usize {
        let mut out = Vec::new();
        for i in 0..=8 {
            for j in 0..=8 {
                out.push(
                    decode(i as f64 / 8.0, j as f64 / 8.0)
                        .ic
                        .m
                        .map(f64::to_bits),
                );
            }
        }
        out.sort_unstable();
        out.dedup();
        out.len()
    }

    /// The chart's decode as the decode stage runs it, [`ChartDecode::decode_at`].
    fn stage<C: ChartDecode<Param = f64>>(chart: &C) -> impl Fn(f64, f64) -> Decoded<f64> + '_ {
        move |u, v| chart.decode_at::<Defaults, f64>(u, v)
    }

    /// `flag`, a chart's declaration, is `want`, and matches its masses under `decode`: declared false, one mass triple at
    /// every pixel; declared true and `varies`, more than one.
    fn check_flag(
        name: &str,
        flag: bool,
        decode: &dyn Fn(f64, f64) -> Decoded<f64>,
        want: bool,
        varies: bool,
    ) {
        assert_eq!(flag, want, "{name}: requires_per_pixel_mass is {flag}");
        let n = mass_set(decode);
        if !flag {
            assert_eq!(
                n, 1,
                "{name}: declares no per-pixel mass but its masses vary"
            );
        }
        if varies {
            assert!(n > 1, "{name}: one mass triple over the lattice");
        }
    }

    fn invariant() -> Invariant<f64> {
        Invariant {
            z_cfg: [0.2, -0.3],
            z_mass: [0.4, -0.1],
            k_max: K_MAX.number(),
            gamma_k: GAMMA_K.number(),
        }
    }

    fn check_flags(simplex_flag: bool) {
        let simplex = ternary::<f64>(0.5, eps_m());
        check_flag(
            "MassSimplex",
            simplex_flag,
            &stage(&simplex),
            simplex_flag,
            true,
        );
        let burrau = Burrau {
            nu_range: [EUCLID_NU_MIN.number(), EUCLID_NU_MAX.number()],
            k_max: K_MAX.number(),
            gamma_k: GAMMA_K.number(),
        };
        check_flag(
            "Burrau",
            burrau.requires_per_pixel_mass(),
            &stage(&burrau),
            true,
            true,
        );
        let plane = EuclidPlane {
            m_range: [EUCLID_M_MIN.number(), EUCLID_M_MAX.number()],
            nu_range: [EUCLID_NU_MIN.number(), EUCLID_NU_MAX.number()],
        };
        check_flag(
            "EuclidPlane",
            plane.requires_per_pixel_mass(),
            &stage(&plane),
            true,
            true,
        );
        let mu1_alpha: Mixed<ZMu1, Alpha, f64> = Mixed::new(FROZEN, [-2.0, 2.0], H_RANGE);
        check_flag(
            "Mixed<z_mu1, alpha>",
            mu1_alpha.requires_per_pixel_mass(),
            &stage(&mu1_alpha),
            true,
            true,
        );
        let alpha_mu2: Mixed<Alpha, ZMu2, f64> = Mixed::new(FROZEN, H_RANGE, [-2.0, 2.0]);
        check_flag(
            "Mixed<alpha, z_mu2>",
            alpha_mu2.requires_per_pixel_mass(),
            &stage(&alpha_mu2),
            true,
            true,
        );
        let mu1_mu2: Mixed<ZMu1, ZMu2, f64> = Mixed::new(FROZEN, [-2.0, 2.0], [-1.0, 1.5]);
        check_flag(
            "Mixed<z_mu1, z_mu2>",
            mu1_mu2.requires_per_pixel_mass(),
            &stage(&mu1_mu2),
            true,
            true,
        );
        // No mass axis: whatever each declares must agree with its masses.
        let a_p = alpha_prho::<f64>(H_RANGE, V_RANGE);
        let flag = a_p.requires_per_pixel_mass();
        check_flag("Mixed<alpha, p_rho_x>", flag, &stage(&a_p), flag, false);
        let le = InvariantLE(invariant());
        check_flag(
            "InvariantLE",
            le.requires_per_pixel_mass(),
            &stage(&le),
            le.requires_per_pixel_mass(),
            false,
        );
        let lk = InvariantLK(invariant());
        check_flag(
            "InvariantLK",
            lk.requires_per_pixel_mass(),
            &stage(&lk),
            lk.requires_per_pixel_mass(),
            false,
        );
        let sphere = ShapeSphere {
            map: ShapeMap::Spherical,
            n0: [0.0, 0.0, 1.0],
            e1: [1.0, 0.0, 0.0],
            e2: [0.0, 1.0, 0.0],
            scale: 1.0,
            inertia: 1.0,
            phase: 0.0,
            z_mass: [0.3, -0.2],
            z_mom: [0.0; 4],
        };
        let sphere_decode = |u: f64, v: f64| Chart::decode::<Defaults, f64>(&sphere, u, v);
        let flag = sphere.requires_per_pixel_mass();
        check_flag("ShapeSphere", flag, &sphere_decode, flag, false);
        // The latent chart with a mass direction must declare it.
        let latent = kernel::chart::Latent {
            z0: [0.0; 8],
            q1: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0],
            q2: [0.0; 8],
        };
        check_flag(
            "Latent (mass direction)",
            latent.requires_per_pixel_mass(),
            &stage(&latent),
            true,
            true,
        );
    }

    #[test]
    fn per_pixel_mass_flags() {
        let declared = ternary::<f64>(0.5, eps_m()).requires_per_pixel_mass();
        assert!(declared, "MassSimplex: requires_per_pixel_mass is false");
        check_flags(declared);
    }

    negative_control!(
        per_pixel_mass_flags,
        "a ternary plot declared without per-pixel mass is refused: its masses vary",
        expected = "declares no per-pixel mass but its masses vary",
        check_flags(false)
    );
}
