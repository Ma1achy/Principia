//! The invariant-momentum construction (`kernel::decode::invariant`; chart_reference §2.2; dd_decoder §3.4, §5 test 8),
//! each check at the f64 and the f32 instantiation natively:
//! - `invariant_construction_targets`: the decoder's `construct_expansion`, over random `(u, v)` through §2.1's warp and a grid
//!   of `(L_z, K*)`, near `K* → K_min` included, at fixed decoded configurations with unequal masses (PIT-9), and over
//!   20 random warp pairs at each of 20 000 fuzzed decoded configurations: `Σpᵢ = 0`, `L_z(p) = L_z` and `K(p) = K*`,
//!   within the proposed tolerances ([`TOL_P`], [`TOL_L`], [`TOL_K`]), whose worst residuals it prints,
//!   with the worst `|I_c − 1|` (decoder test 8; chart_reference §5.2).
//! - `invariant_construction_feasibility_exact`: `infeasible(I, K*, L_z)` is `2·I·K* < L_z²` in exact arithmetic, against
//!   an integer reference, over near-boundary triples at every scale, subnormals included, sparse-bit triples whose
//!   difference lands in each limb column, the exponent cases `E = −4 … 4`, zeros and signs; an f32 triple widened to
//!   f64 takes the same branch.
//! - `invariant_construction_infeasible_tagged`: a pair with `K* < L_z²/2` is `Infeasible`, exactly on that inequality
//!   (`K* = L_z²/2` is feasible with `a = 0`, one ulp below is not), labelled `decode_failed`/3, never dropped or NaN,
//!   its momenta the rigid rotation; it takes precedence over `DEGENERATE`.
//! - `invariant_construction_projection`: `project` removes a field's CoM drift and angular momentum, and takes a
//!   pure drift and a pure rigid rotation to 0.
//! - `invariant_construction_binade`: each operand's sign, zero flag and `s·2^e` read from its bits, exactly,
//!   subnormals included, and the limbs of `s`, each on its grid, summing to `s`.
//! - `invariant_construction_entries`: the two compute entry points, called natively, write what the construction gives.
//! - `invariant_construction_targets_property`, `_targets_edge`: the same targets in double-double residuals (the check's
//!   own rounding does not enter), over a property sweep of the warp and a grid at the parabola's edge, ulps included.
//! - `invariant_construction_tag_across_precisions`: f32 and f64 tag the same pairs infeasible.
//! - `invariant_construction_follows_the_expansion`: the momenta equal an independent f64 transcription of §2.2 under
//!   the expansion seed, which the three invariants alone cannot see.
//!
//! **The tolerances** (proposed): each residual is in
//! units of the precision's `eps` times its scale: `|Σpᵢ|` of `Σ|pᵢ|`, `|L_z(p) − L_z|` of `|L_z| + √(2K*)` (the rigid
//! part and the mixed part, `|L(w)| ≤ √I‖w‖_m = 1`), and `|K(p) − K*|` of `K*`. The residuals are formed in f64 from the
//! construction's output, so at f32 they measure the f32 construction alone. **The bound on `K`:** the construction
//! takes `I = 1`, so the rigid part's energy is `L_z²·I_c/2` with `I_c = Σmᵢ‖rᵢ‖²` of the rounded positions, and the
//! `K` residual is at most `|I_c − 1|` (in eps, `L_z²/2 ≤ K*`) plus the construction's own rounding; the check prints
//! the worst `|I_c − 1|` beside it.
//!
//! **Domain** (pitfalls §10): the construction alone, its inputs held fixed; no trajectory.

mod decode_support;

use decode_support::*;
use kernel::decode::config::Config;
use kernel::decode::invariant::{
    self, construct_expansion, infeasible, infeasible_label, Binade, Construction, ExactSign,
    Outcome, Seed,
};
use kernel::decode::mass::{self, Masses};
use kernel::decode::{self as dec, Latent};
use kernel::generated::links::*;
use kernel::payload::STATE_DECODE_FAILED;
use proptest::prelude::*;
use spirv_std::glam::UVec3;
use validation::decode_f32_eps::SplitMix;
use validation::negative_control;

/// `|Σpᵢ|` in units of `eps·Σ|pᵢ|`, at most (proposed).
const TOL_P: f64 = 4.0;
/// `|L_z(p) − L_z|` in units of `eps·(|L_z| + √(2K*))`, at most (proposed).
const TOL_L: f64 = 4.0;
/// `|K(p) − K*|` in units of `eps·K*`, at most (proposed).
const TOL_K: f64 = 8.0;

// ── Precisions and the exact reference ──────────────────────────────────────────────────────────────────────────

/// A precision under test, with its bit layout.
trait Q: P + ExactSign {
    /// The fraction's width.
    const FRAC: u32;
    /// The exponent field's bias.
    const BIAS: i64;
    /// The float of the given bits.
    fn raw(bits: u64) -> Self;
}

impl Q for f64 {
    const FRAC: u32 = 52;
    const BIAS: i64 = 1023;
    fn raw(bits: u64) -> Self {
        f64::from_bits(bits)
    }
}

impl Q for f32 {
    const FRAC: u32 = 23;
    const BIAS: i64 = 127;
    fn raw(bits: u64) -> Self {
        f32::from_bits(bits as u32)
    }
}

/// The positive float of exponent field `field` and fraction `fraction`.
fn make<R: Q>(field: i64, fraction: u64) -> R {
    R::raw(((field as u64) << R::FRAC) | (fraction & ((1u64 << R::FRAC) - 1)))
}

/// `x` moved `n` representable values along the positive axis (`x > 0` finite, the result too).
fn step<R: Q>(x: R, n: i64) -> R {
    R::raw((x.bits() as i64 + n) as u64)
}

/// `±mant·2^exp` of a finite f64, exactly.
fn parts(x: f64) -> (bool, u128, i64) {
    let b = x.to_bits();
    let field = ((b >> 52) & 0x7FF) as i64;
    let fraction = (b & ((1 << 52) - 1)) as u128;
    let neg = b >> 63 != 0;
    if field == 0 {
        (neg, fraction, -1074)
    } else {
        (neg, fraction | (1 << 52), field - 1075)
    }
}

/// `2·i·k < l²` in exact (integer) arithmetic, for finite `i`, `k`, `l`.
fn reference(i: f64, k: f64, l: f64) -> bool {
    let (ni, mi, ei) = parts(i);
    let (nk, mk, ek) = parts(k);
    let (_, ml, el) = parts(l);
    if mi == 0 || mk == 0 {
        return ml != 0;
    }
    if ni != nk {
        return true;
    }
    let (a, ea) = (mi * mk, ei + ek + 1);
    let (b, eb) = (ml * ml, 2 * el);
    if b == 0 {
        return false;
    }
    let len = |x: u128| 128 - i64::from(x.leading_zeros());
    let (ta, tb) = (len(a) + ea, len(b) + eb);
    if ta != tb {
        return ta < tb;
    }
    if ea >= eb {
        (a << (ea - eb)) < b
    } else {
        a < (b << (eb - ea))
    }
}

// ── The triples ─────────────────────────────────────────────────────────────────────────────────────────────────

/// A positive float with exponent field in `lo..=hi` and a random fraction.
fn rand_pos<R: Q>(g: &mut SplitMix, lo: i64, hi: i64) -> R {
    let field = lo + (g.next_u64() % (hi - lo + 1) as u64) as i64;
    make(field, g.next_u64())
}

/// A fraction with at most three bits set.
fn sparse(g: &mut SplitMix, frac: u32) -> u64 {
    (0..g.next_u64() % 4).fold(0, |f, _| f | 1 << (g.next_u64() % u64::from(frac)))
}

/// `K* ≈ L_z²/(2I)` at precision `R`, stepped up to 3 values either way: triples on both sides of the boundary at every
/// scale, `I` near 1 and anywhere, subnormal `K*`, `L_z` and `I` among them.
fn near_boundary<R: Q>(g: &mut SplitMix, n: usize) -> Vec<(R, R, R)> {
    let top = 2 * R::BIAS;
    let mut out = Vec::new();
    while out.len() < n {
        let i: R = match g.next_u64() % 4 {
            0 => R::one(),
            1 => rand_pos(g, R::BIAS - 3, R::BIAS + 3),
            2 => rand_pos(g, 0, 3),
            _ => rand_pos(g, 1, top),
        };
        let l: R = rand_pos(g, 0, top);
        let k0 = R::of(l.f() * l.f() / (2.0 * i.f()));
        if !(k0.f().is_finite() && k0.f() > 0.0) {
            continue;
        }
        let k = step(k0, (g.next_u64() % 7) as i64 - 3);
        if k.f().is_finite() && k.f() > 0.0 {
            out.push((i, k, l));
        }
    }
    out
}

/// Sparse-bit significands around 1, so `2IK* − L_z²` is often exactly 0 or lands in one limb column.
fn sparse_triples<R: Q>(g: &mut SplitMix, n: usize) -> Vec<(R, R, R)> {
    (0..n)
        .map(|_| {
            let (ei, ek) = ((g.next_u64() % 3) as i64 - 1, (g.next_u64() % 3) as i64 - 2);
            let i = make::<R>(R::BIAS + ei, sparse(g, R::FRAC));
            let k = make::<R>(R::BIAS + ek, sparse(g, R::FRAC));
            (i, k, make::<R>(R::BIAS, sparse(g, R::FRAC)))
        })
        .collect()
}

/// `L_z = 1 + 2^−j`, `I = 1`, `K* = ½ + 2^−j` and its neighbours: `2IK* − L_z² = −2^−2j`, the exact difference in
/// each column `j` reaches, and one value up.
fn column_triples<R: Q>() -> Vec<(R, R, R)> {
    (1..=i64::from(R::FRAC))
        .flat_map(|j| {
            let l = make::<R>(R::BIAS, 1 << (i64::from(R::FRAC) - j));
            let k = R::of(0.5 + (2f64).powi(-(j as i32)));
            [
                (R::one(), k, l),
                (R::one(), step(k, 1), l),
                (R::one(), step(k, -1), l),
            ]
        })
        .collect()
}

/// `E = e_I + e_K + 1 − 2e_L` from −4 to 4 at the extreme significands `1`, `1 + ulp`, `1.5`, `2 − ulp`.
fn exponent_triples<R: Q>() -> Vec<(R, R, R)> {
    let top = (1u64 << R::FRAC) - 1;
    let sigs = [0, 1, 1 << (R::FRAC - 1), top];
    let mut out = Vec::new();
    for e in -4i64..=4 {
        for &a in &sigs {
            for &b in &sigs {
                for &c in &sigs {
                    out.push((
                        make::<R>(R::BIAS, a),
                        make::<R>(R::BIAS + e - 1, b),
                        make::<R>(R::BIAS, c),
                    ));
                }
            }
        }
    }
    out
}

/// Zeros, signs, the smallest subnormal and the largest finite value, in every combination.
fn sign_triples<R: Q>() -> Vec<(R, R, R)> {
    let tiny = R::raw(1);
    let big = make::<R>(2 * R::BIAS, u64::MAX);
    let vals = [
        R::zero(),
        -R::zero(),
        tiny,
        -tiny,
        R::one(),
        -R::one(),
        big,
        -big,
    ];
    let mut out = Vec::new();
    for &i in &vals {
        for &k in &vals {
            for &l in &vals {
                out.push((i, k, l));
            }
        }
    }
    out
}

/// Every family of triples.
fn triples<R: Q>(seed: u64) -> Vec<(R, R, R)> {
    let mut g = SplitMix::new(seed);
    let mut t = near_boundary::<R>(&mut g, 40_000);
    t.extend(sparse_triples::<R>(&mut g, 40_000));
    t.extend(column_triples::<R>());
    t.extend(exponent_triples::<R>());
    t.extend(sign_triples::<R>());
    t
}

/// A feasibility test under check: `(I, K*, L_z) → infeasible`.
type Test<R> = fn(R, R, R) -> bool;

/// `test` agrees with the exact reference on every triple; returns how many were infeasible.
fn check_exact<R: Q>(ts: &[(R, R, R)], test: Test<R>) -> usize {
    let mut short = 0;
    for &(i, k, l) in ts {
        let want = reference(i.f(), k.f(), l.f());
        assert_eq!(
            test(i, k, l),
            want,
            "the test at (I, K*, L_z) = ({:e}, {:e}, {:e}) ({}) differs from the exact 2IK* < L_z² ({want})",
            i.f(),
            k.f(),
            l.f(),
            R::NAME
        );
        short += usize::from(want);
    }
    short
}

#[test]
fn invariant_construction_feasibility_exact() {
    let t64 = triples::<f64>(64);
    let n64 = check_exact(&t64, infeasible::<f64>);
    let t32 = triples::<f32>(32);
    let n32 = check_exact(&t32, infeasible::<f32>);
    for &(i, k, l) in &t32 {
        assert_eq!(
            infeasible(i as f64, k as f64, l as f64),
            infeasible(i, k, l),
            "f64 and f32 take different branches at ({i:e}, {k:e}, {l:e})"
        );
    }
    assert!(
        n64 > t64.len() / 4 && n64 < 3 * t64.len() / 4,
        "f64: {n64} of {} infeasible",
        t64.len()
    );
    assert!(
        n32 > t32.len() / 4 && n32 < 3 * t32.len() / 4,
        "f32: {n32} of {} infeasible",
        t32.len()
    );
}

negative_control!(
    invariant_construction_feasibility_exact,
    "the rounded comparison K* < L_z·L_z/(2I) at f32 must fail",
    expected = "differs from the exact",
    {
        check_exact(&triples::<f32>(32), |i, k, l| k < l * l / (2.0 * i));
    }
);

// ── Configurations ──────────────────────────────────────────────────────────────────────────────────────────────

/// A configuration from its masses, `ρ` and `λ`: `r₀₁ = −m₂λ`, `r₀ = r₀₁ − (m₁/M₀₁)ρ`, `r₁ = r₀₁ + (m₀/M₀₁)ρ`,
/// `r₂ = M₀₁λ` (chart_reference §0.2), the angles unused.
fn config_of<R: Q>(masses: &Masses<R>, rho: [R; 2], lambda: [R; 2]) -> Config<R> {
    let [m0, m1, m2] = masses.m;
    let m01 = masses.m01;
    let r01 = [-(m2 * lambda[0]), -(m2 * lambda[1])];
    let (w0, w1) = (m1 / m01, m0 / m01);
    Config {
        alpha: R::zero(),
        beta: R::zero(),
        rho_t: [R::zero(); 2],
        lambda_t: [R::zero(); 2],
        rho,
        lambda,
        r: [
            [r01[0] - w0 * rho[0], r01[1] - w0 * rho[1]],
            [r01[0] + w1 * rho[0], r01[1] + w1 * rho[1]],
            [m01 * lambda[0], m01 * lambda[1]],
        ],
    }
}

/// The decoded configurations at fixed controls: the golden IC's `z = 0`, then unequal masses under the defaults
/// (PIT-9) over the configuration controls' range, a tight inner pair and a wide one among them.
fn decoded<R: Q>() -> Vec<(Masses<R>, Config<R>)> {
    ZS.iter()
        .map(|z| {
            let full = [z[0], z[1], 0.0, 0.0, 0.0, 0.0, z[2], z[3]];
            let d = dec::decode::<Defaults, R>(&Latent::new(full.map(R::of)));
            (d.masses, d.config)
        })
        .collect()
}

/// The fixed decoded configurations' controls, `z_α z_β z_μ₁ z_μ₂` (the latent's config block, then its mass block).
const ZS: [[f64; 4]; 10] = [
    [0.0; 4],
    [0.3, -0.7, 0.8, -0.4],
    [-1.2, 1.9, -0.6, 1.1],
    [2.5, 0.2, 1.5, 0.3],
    [-2.0, -2.5, -1.3, -0.9],
    [0.9, 3.0, 0.4, 2.0],
    [5.0, -1.0, 0.2, -3.0],
    [-5.0, 4.0, -2.5, 0.7],
    [1.0, -6.0, 3.0, 3.0],
    [-3.5, 0.5, -3.0, -3.0],
];

/// The masses and configuration decoded at `R` from controls `z_α z_β z_μ₁ z_μ₂`, given at f32 and widened, as the
/// GPU and the CPU read one input.
fn decode_at<R: Q>(z: [f32; 4]) -> (Masses<R>, Config<R>) {
    let z = z.map(|x| R::of(f64::from(x)));
    let masses = mass::decode::<Defaults, R>([z[2], z[3]]);
    let config = kernel::decode::config::decode::<Defaults, R>([z[0], z[1]], &masses);
    (masses, config)
}

/// Fuzzed controls `z_α z_β z_μ₁ z_μ₂`, each uniform on `[−6, 6]`, at f32.
fn fuzzed(seed: u64, n: usize) -> Vec<[f32; 4]> {
    let mut g = SplitMix::new(seed);
    (0..n)
        .map(|_| {
            [0; 4].map(|_| ((g.next_u64() >> 40) as f64 / (1u64 << 24) as f64 * 12.0 - 6.0) as f32)
        })
        .collect()
}

// ── invariant_construction_targets ──────────────────────────────────────────────────────────────────────────────

/// A construction under check.
type Construct<R> = fn(&Masses<R>, &Config<R>, R, R) -> Construction<R>;

/// The fuzzed configurations of the targets check, and the pairs at each.
const FUZZ: (usize, usize) = (20_000, 20);

/// `n` pairs through §2.1's warp at random `(s, t)`, `(K_max, γ)` drawn from the grid's three.
fn warp_pairs(g: &mut SplitMix, n: usize) -> Vec<(f64, f64)> {
    let mut unit = || (g.next_u64() >> 11) as f64 / (1u64 << 53) as f64;
    (0..n)
        .map(|_| {
            let (k_max, gamma) =
                [(1.0f64, 1.0), (0.5, 2.5), (40.0, 1.5)][(unit() * 3.0) as usize % 3];
            let (s, t) = (unit(), unit());
            let k = k_max * f64::powf(t, gamma);
            ((2.0 * s - 1.0) * (2.0 * k).sqrt(), k)
        })
        .collect()
}

/// The `(L_z, K*)` pairs: §2.1's warp `K = K_max·t^γ`, `L_z = (2s − 1)·√(2IK)` at random `(s, t)` and at `s` near 0 and
/// 1, and a grid of `K*` and `L_z/√(2K*)`, both edges of the parabola included.
fn pairs(seed: u64) -> Vec<(f64, f64)> {
    let mut g = SplitMix::new(seed);
    let mut unit = || (g.next_u64() >> 11) as f64 / (1u64 << 53) as f64;
    let mut out = Vec::new();
    for (k_max, gamma) in [(1.0f64, 1.0), (0.5, 2.5), (40.0, 1.5)] {
        for _ in 0..1000 {
            let (s, t) = (unit(), unit());
            let k = k_max * f64::powf(t, gamma);
            out.push(((2.0 * s - 1.0) * (2.0 * k).sqrt(), k));
        }
        for s in [0.0, 1e-9, 1e-5, 1.0 - 1e-5, 1.0 - 1e-9, 1.0] {
            let k = k_max * f64::powf(unit(), gamma);
            out.push(((2.0 * s - 1.0) * (2.0 * k).sqrt(), k));
        }
    }
    for k in [0.0f64, 1e-6, 1e-3, 0.1, 1.0, 10.0, 1e3] {
        for f in [0.0, 0.25, 0.5, 0.9, 0.999, 1.0 - 2e-7, 1.0] {
            out.push((f * (2.0 * k).sqrt(), k));
            out.push((-f * (2.0 * k).sqrt(), k));
        }
    }
    out
}

/// The residuals of one construction, each in its unit (the module's note): `(Σp, L_z, K)`.
fn residuals<R: Q>(
    masses: &Masses<R>,
    config: &Config<R>,
    lz: R,
    k: R,
    c: &Construction<R>,
) -> [f64; 3] {
    let m = masses.m.map(|x| x.f());
    let r = config.r.map(|v| v.map(|x| x.f()));
    let p = c.p.map(|v| v.map(|x| x.f()));
    let (lz, k) = (lz.f(), k.f());
    let sum = [p[0][0] + p[1][0] + p[2][0], p[0][1] + p[1][1] + p[2][1]];
    let size: f64 = p.iter().map(|v| v[0].abs() + v[1].abs()).sum();
    let l: f64 = (0..3).map(|i| r[i][0] * p[i][1] - r[i][1] * p[i][0]).sum();
    let kin: f64 = (0..3)
        .map(|i| (p[i][0] * p[i][0] + p[i][1] * p[i][1]) / (2.0 * m[i]))
        .sum();
    let eps = R::eps();
    let over = |d: f64, scale: f64| if d == 0.0 { 0.0 } else { d / (eps * scale) };
    [
        over(sum[0].abs() + sum[1].abs(), size),
        over((l - lz).abs(), lz.abs() + (2.0 * k).sqrt()),
        over((kin - k).abs(), k),
    ]
}

/// Every pair at every decoded configuration, the fixed ones with [`pairs`] and [`FUZZ`]'s fuzzed ones with random
/// pairs through the warp: the outcome is the exact test's, and a feasible construction meets its targets within the
/// tolerances. It records each configuration's `|I_c − 1|`, `I_c = Σmᵢ‖rᵢ‖²` of the rounded positions, in eps.
fn check_targets<R: Q>(build: Construct<R>, worst: &Worst) {
    let fixed: Vec<[f32; 4]> = ZS.iter().map(|z| z.map(|x| x as f32)).collect();
    let grid = pairs(9);
    let mut g = SplitMix::new(31);
    for (n, z) in fixed.iter().chain(&fuzzed(29, FUZZ.0)).enumerate() {
        let (masses, config) = decode_at::<R>(*z);
        let inertia: f64 = (0..3)
            .map(|i| masses.m[i].f() * (config.r[i][0].f().powi(2) + config.r[i][1].f().powi(2)))
            .sum();
        worst.see(
            &format!("{} |I_c − 1|", R::NAME),
            (inertia - 1.0).abs() / R::eps(),
        );
        let pairs = if n < fixed.len() {
            grid.clone()
        } else {
            warp_pairs(&mut g, FUZZ.1)
        };
        for (lz, k) in pairs {
            let (lz, k) = (R::of(lz), R::of(k));
            let c = build(&masses, &config, lz, k);
            let feasible = !reference(1.0, k.f(), lz.f());
            assert_eq!(
                c.outcome == Outcome::Feasible,
                feasible,
                "the outcome at (L_z, K*) = ({:e}, {:e}) is {:?}",
                lz.f(),
                k.f(),
                c.outcome
            );
            if !feasible {
                continue;
            }
            let [rp, rl, rk] = residuals(&masses, &config, lz, k, &c);
            worst.see(&format!("{} Σp", R::NAME), rp);
            worst.see(&format!("{} L_z", R::NAME), rl);
            worst.see(&format!("{} K", R::NAME), rk);
            let at = format!(
                "at (L_z, K*) = ({:e}, {:e}), z = {z:?} ({})",
                lz.f(),
                k.f(),
                R::NAME
            );
            assert!(rp <= TOL_P, "Σp is {rp} eps of Σ|p| {at}");
            assert!(rl <= TOL_L, "L_z(p) misses L_z by {rl} eps {at}");
            assert!(rk <= TOL_K, "K(p) misses K* by {rk} eps {at}");
        }
    }
}

/// `pᵢ = mᵢ(L_z·J rᵢ + a·wᵢ)`: the rigid rotation at `a = 0`, and a control's broken construction.
fn assemble<R: Q>(m: [R; 3], r: &[[R; 2]; 3], lz: R, a: R, w: &[[R; 2]; 3]) -> [[R; 2]; 3] {
    std::array::from_fn(|i| {
        let rot = [-r[i][1], r[i][0]];
        [0, 1].map(|d| m[i] * (lz * rot[d] + a * w[i][d]))
    })
}

#[test]
fn invariant_construction_targets() {
    let worst = Worst::default();
    check_targets::<f64>(construct_expansion::<f64>, &worst);
    check_targets::<f32>(construct_expansion::<f32>, &worst);
    worst.print("invariant_construction_targets");
}

negative_control!(
    invariant_construction_targets,
    "a construction whose a is 1e-4 too large must miss K*",
    expected = "misses K*",
    check_targets::<f64>(
        |m, c, lz, k| {
            let out = construct_expansion(m, c, lz, k);
            Construction {
                p: assemble(m.m, &c.r, lz, out.a * 1.0001, &out.w),
                ..out
            }
        },
        &Worst::default()
    )
);

mod targets_pit9 {
    use super::*;

    negative_control!(
        invariant_construction_targets,
        "a projection whose CoM drift is taken with m₀ and m₁ swapped must fail Σp = 0 at unequal masses (PIT-9)",
        expected = "Σp is",
        check_targets::<f64>(
            |m, c, lz, k| {
                let out = construct_expansion(m, c, lz, k);
                let swapped = [m.m[1], m.m[0], m.m[2]];
                let w = invariant::project(swapped, &c.r, &c.r);
                let norm = invariant::mass_norm2(m.m, &w).sqrt();
                let w = w.map(|wi| wi.map(|x| x / norm));
                Construction {
                    p: assemble(m.m, &c.r, lz, out.a, &w),
                    ..out
                }
            },
            &Worst::default()
        )
    );
}

// ── invariant_construction_infeasible_tagged ────────────────────────────────────────────────────────────────────

/// `L_z` with at most 12 significant bits, so `L_z²/2` is exact at both precisions.
const SHORT: [f64; 6] = [0.75, -1.375, 0.001953125, 3.5, -0.0625, 1.0];

/// Each pair is tagged as the exact test says, `K* = L_z²/2` feasible with `a = 0` and one value below infeasible;
/// infeasible momenta are finite and the rigid rotation; the label is `decode_failed`/3; infeasibility takes precedence
/// over `DEGENERATE`.
fn check_tagged<R: Q>(build: Construct<R>) {
    let mut g = SplitMix::new(17);
    let mut cases = Vec::new();
    for &l in &SHORT {
        let (lz, edge) = (R::of(l), R::of(l * l / 2.0));
        assert_eq!(edge.f(), l * l / 2.0, "L_z²/2 is exact");
        cases.push((lz, edge, Outcome::Feasible));
        cases.push((lz, step(edge, -1), Outcome::Infeasible));
        cases.push((lz, step(edge, 1), Outcome::Feasible));
        cases.push((lz, R::zero(), Outcome::Infeasible));
        cases.push((lz, -R::one(), Outcome::Infeasible));
    }
    for _ in 0..2000 {
        let l = (g.next_u64() >> 11) as f64 / (1u64 << 50) as f64 - 4.0;
        let lz = R::of(l);
        let k = step(R::of(lz.f() * lz.f() / 2.0), (g.next_u64() % 5) as i64 - 2);
        let want = if reference(1.0, k.f(), lz.f()) {
            Outcome::Infeasible
        } else {
            Outcome::Feasible
        };
        cases.push((lz, k, want));
    }
    let coincident = mass::from_masses([0.25, 0.25, 0.5].map(R::of));
    let point = config_of(&coincident, [R::zero(); 2], [R::zero(); 2]);
    let mut configs = decoded::<R>();
    configs.push((coincident, point));
    for (masses, config) in &configs {
        let degenerate = config.r == point.r;
        for &(lz, k, want) in &cases {
            let c = build(masses, config, lz, k);
            let want = if degenerate && want == Outcome::Feasible {
                Outcome::Degenerate
            } else {
                want
            };
            let at = format!("at (L_z, K*) = ({:e}, {:e}) ({})", lz.f(), k.f(), R::NAME);
            assert_eq!(c.outcome, want, "the tag {at}");
            assert!(
                c.p.iter().flatten().all(|x| x.f().is_finite()),
                "a non-finite momentum {at}: {:?}",
                c.p
            );
            if want != Outcome::Feasible {
                assert_eq!(c.a, R::zero(), "a is not 0 {at}");
                let still = [[R::zero(); 2]; 3];
                let rigid = assemble(masses.m, &config.r, lz, R::zero(), &still);
                assert_eq!(c.p, rigid, "the momenta are not the rigid rotation {at}");
            }
            if want == Outcome::Feasible
                && k == R::of(lz.f() * lz.f() / 2.0)
                && SHORT.contains(&lz.f())
            {
                assert_eq!(c.a, R::zero(), "a at K* = L_z²/2 {at}");
            }
        }
    }
    assert_eq!(
        infeasible_label(),
        (STATE_DECODE_FAILED, 3),
        "the infeasible label"
    );
}

#[test]
fn invariant_construction_infeasible_tagged() {
    check_tagged::<f64>(construct_expansion::<f64>);
    check_tagged::<f32>(construct_expansion::<f32>);
}

negative_control!(
    invariant_construction_infeasible_tagged,
    "a construction that tests K* ≤ L_z²/2 must fail at the boundary",
    expected = "the tag",
    check_tagged::<f64>(|m, c, lz, k| {
        let out = construct_expansion(m, c, lz, k);
        if k == lz * lz / 2.0 && out.outcome == Outcome::Feasible {
            Construction {
                outcome: Outcome::Infeasible,
                ..out
            }
        } else {
            out
        }
    })
);

mod tagged_nan {
    use super::*;

    negative_control!(
        invariant_construction_infeasible_tagged,
        "a construction that takes √(2(K* − K_min)) where infeasible must fail on its NaN",
        expected = "a non-finite momentum",
        check_tagged::<f64>(|m, c, lz, k| {
            let out = construct_expansion(m, c, lz, k);
            let a = f64::sqrt(2.0 * k - lz * lz);
            Construction {
                p: assemble(m.m, &c.r, lz, a, &out.w),
                ..out
            }
        })
    );
}

// ── invariant_construction_projection ───────────────────────────────────────────────────────────────────────────

/// A projection under check: `(m, r, v) → w⁽²⁾`.
type Projection<R> = fn([R; 3], &[[R; 2]; 3], &[[R; 2]; 3]) -> [[R; 2]; 3];

/// On each decoded configuration (`I = 1` to rounding), `project` takes arbitrary velocities, a drift and a turn
/// included, to a field with no CoM drift `Σ mᵢwᵢ` and no angular momentum `L(w)`, each to 16 eps of the input's size,
/// and takes a pure drift and a pure rigid rotation to 0.
fn check_projection<R: Q>(project: Projection<R>) {
    let mut g = SplitMix::new(23);
    let mut unit = || R::of((g.next_u64() >> 11) as f64 / (1u64 << 52) as f64 - 1.0);
    for (masses, config) in decoded::<R>() {
        let (m, r) = (masses.m, config.r);
        let drift = [unit(), unit()];
        let turn = unit();
        let rigid = |i: usize| [-(turn * r[i][1]), turn * r[i][0]];
        let mut fields = vec![[drift; 3], [rigid(0), rigid(1), rigid(2)]];
        for _ in 0..50 {
            fields.push([0; 3].map(|_| [unit(), unit()]));
        }
        for (n, v) in fields.iter().enumerate() {
            let v = if n > 1 {
                [0, 1, 2].map(|i| {
                    [
                        v[i][0] + drift[0] + rigid(i)[0],
                        v[i][1] + drift[1] + rigid(i)[1],
                    ]
                })
            } else {
                *v
            };
            let w = project(m, &r, &v);
            let (mf, rf, wf) = (
                m.map(|x| x.f()),
                r.map(|x| x.map(|y| y.f())),
                w.map(|x| x.map(|y| y.f())),
            );
            let size: f64 = v.iter().flatten().map(|x| x.f().abs()).sum::<f64>() * 4.0;
            let tol = 16.0 * R::eps() * size;
            let at = format!("field {n} at m = {:?} ({})", masses.m, R::NAME);
            let drift_left = mf.iter().zip(&wf).fold([0.0f64; 2], |c, (mi, wi)| {
                [c[0] + mi * wi[0], c[1] + mi * wi[1]]
            });
            for c in drift_left {
                assert!(c.abs() <= tol, "the CoM drift {c:e} is left in {at}");
            }
            let l: f64 = (0..3)
                .map(|i| mf[i] * (rf[i][0] * wf[i][1] - rf[i][1] * wf[i][0]))
                .sum();
            assert!(l.abs() <= tol, "the angular momentum {l:e} is left in {at}");
            if n < 2 {
                let left: f64 = wf.iter().flatten().map(|x| x.abs()).sum();
                assert!(left <= tol, "a pure drift or turn leaves {left:e} in {at}");
            }
        }
    }
}

#[test]
fn invariant_construction_projection() {
    check_projection::<f64>(invariant::project::<f64>);
    check_projection::<f32>(invariant::project::<f32>);
}

negative_control!(
    invariant_construction_projection,
    "a projection that adds the CoM drift instead of removing it must fail",
    expected = "the CoM drift",
    check_projection::<f64>(|m, r, v| {
        let c = [0, 1].map(|d| (0..3).map(|i| m[i] * v[i][d]).sum::<f64>());
        invariant::project(m, r, v).map(|wi| [wi[0] + 2.0 * c[0], wi[1] + 2.0 * c[1]])
    })
);

// ── invariant_construction_binade ───────────────────────────────────────────────────────────────────────────────

/// A binade reader under check.
type Reader<R> = fn(R) -> Binade<R>;

/// `read` gives each value's sign bit, zero flag and `|x| = s·2^e`, `s ∈ [1, 2)`, exactly, subnormals included; and
/// `s`'s limbs sum to `s`, each on its grid and below its bound (`w` = 8 at f32, 18 at f64).
fn check_binade<R: Q>(read: Reader<R>) {
    let w: i32 = if R::FRAC == 23 { 8 } else { 18 };
    let mut g = SplitMix::new(11);
    let mut xs = vec![
        R::zero(),
        R::raw(1),
        R::raw(0x15),
        R::one(),
        R::of(1.5),
        make::<R>(2 * R::BIAS, u64::MAX),
    ];
    xs.extend((0..2000).map(|_| R::raw(g.next_u64() & ((1u64 << (R::FRAC + 4)) - 1))));
    xs.extend((0..2000).map(|_| rand_pos::<R>(&mut g, 0, 2 * R::BIAS)));
    for x in xs.clone().into_iter().chain(xs.into_iter().map(|x| -x)) {
        let b = read(x);
        let at = format!("at {:e} ({})", x.f(), R::NAME);
        assert_eq!(b.negative, x.f().is_sign_negative(), "the sign flag {at}");
        assert_eq!(b.zero, x.f() == 0.0, "the zero flag {at}");
        if x.f() == 0.0 {
            continue;
        }
        assert!(
            (1.0..2.0).contains(&b.s.f()),
            "s = {} is not in [1, 2) {at}",
            b.s.f()
        );
        let scaled = b.s.f() * 2f64.powi(b.e / 2) * 2f64.powi(b.e - b.e / 2);
        assert_eq!(scaled, x.f().abs(), "s·2^e {at}");
        let l = b.s.limbs().map(|v| v.f());
        assert_eq!(l[0] + l[1] + l[2], b.s.f(), "the limbs' sum {at}");
        for (a, v) in l.iter().enumerate() {
            let grid = 2f64.powi(-(a as i32 + 1) * w + 1);
            assert_eq!((v / grid).fract(), 0.0, "limb {a} is off its grid {at}");
            assert!(
                *v >= 0.0 && *v < 2.0 * 2f64.powi(-(a as i32) * w),
                "limb {a} = {v:e} {at}"
            );
        }
    }
}

#[test]
fn invariant_construction_binade() {
    check_binade::<f64>(<f64 as ExactSign>::binade);
    check_binade::<f32>(<f32 as ExactSign>::binade);
}

negative_control!(
    invariant_construction_binade,
    "a reader whose sign flag is inverted must fail",
    expected = "the sign flag",
    check_binade::<f32>(|x| Binade {
        negative: !x.binade().negative,
        ..x.binade()
    })
);

// ── invariant_construction_entries ──────────────────────────────────────────────────────────────────────────────

/// The feasibility entry point.
type FeasibilityEntry = fn(UVec3, &[u32], &mut [u32]);

/// `feasibility` and `construct_defaults`, called natively, write the f32 test and construction at each sample and
/// nothing past the last.
fn check_entries(feasibility: FeasibilityEntry, construct_entry: FeasibilityEntry) {
    let ts: Vec<(f32, f32, f32)> = triples::<f32>(5).into_iter().step_by(97).collect();
    let input: Vec<u32> = ts
        .iter()
        .flat_map(|&(i, k, l)| [i.to_bits(), k.to_bits(), l.to_bits()])
        .collect();
    let mut out = vec![7u32; ts.len() + 1];
    for n in 0..=ts.len() as u32 {
        feasibility(UVec3::new(n, 0, 0), &input, &mut out);
    }
    for (n, &(i, k, l)) in ts.iter().enumerate() {
        assert_eq!(
            out[n],
            u32::from(infeasible(i, k, l)),
            "feasibility word {n}"
        );
    }
    assert_eq!(out[ts.len()], 7, "feasibility wrote past its input");

    let samples: [[f32; 6]; 4] = [
        [0.8, -0.4, 0.3, -0.7, 0.5, 0.2],
        [0.8, -0.4, 0.3, -0.7, 0.5, 0.1],
        [0.0, 0.0, 0.0, 0.0, -1.5, 3.0],
        [-1.3, 2.0, 1.1, 0.4, 0.0, 0.0],
    ];
    let input: Vec<u32> = samples.iter().flatten().map(|x| x.to_bits()).collect();
    let words = invariant::construct_out_words();
    assert_eq!(invariant::construct_in_words(), 6, "the input words");
    let mut out = vec![7u32; words * (samples.len() + 1)];
    for n in 0..=samples.len() as u32 {
        construct_entry(UVec3::new(n, 0, 0), &input, &mut out);
    }
    for (n, s) in samples.iter().enumerate() {
        let masses = mass::decode::<Defaults, f32>([s[0], s[1]]);
        let config = kernel::decode::config::decode::<Defaults, f32>([s[2], s[3]], &masses);
        let c = construct_expansion(&masses, &config, s[4], s[5]);
        let want: Vec<u32> =
            c.p.iter()
                .flatten()
                .map(|x| x.to_bits())
                .chain([
                    invariant::outcome_word(c.outcome),
                    invariant::seed_word(c.seed),
                ])
                .collect();
        assert_eq!(
            out[words * n..words * (n + 1)],
            want[..],
            "construction sample {n}"
        );
    }
    assert!(
        out[words * samples.len()..].iter().all(|&w| w == 7),
        "the construction wrote past its input"
    );
    let words_of = [
        (Outcome::Feasible, 0),
        (Outcome::Infeasible, 1),
        (Outcome::Degenerate, 2),
    ];
    for (o, w) in words_of {
        assert_eq!(invariant::outcome_word(o), w, "{o:?}'s word");
    }
    let seeds = [(None, 4), (Some(Seed::Expansion), 5)];
    for (s, w) in seeds {
        assert_eq!(invariant::seed_word(s), w, "{s:?}'s word");
    }
}

#[test]
fn invariant_construction_entries() {
    check_entries(invariant::feasibility, invariant::construct_defaults);
}

negative_control!(
    invariant_construction_entries,
    "a feasibility entry that writes the comparison's negation must fail",
    expected = "feasibility word",
    check_entries(
        |id, i, o| {
            invariant::feasibility(id, i, o);
            let n = id.x as usize;
            if n < o.len() && n < i.len() / 3 {
                o[n] ^= 1;
            }
        },
        invariant::construct_defaults
    )
);

// ── invariant_construction_follows_the_expansion ───────────────────────────────────────────────────────────────

/// The expansion construction transcribed at f64 from the doc, `M` and `I` recomputed from the masses and positions:
/// the seed velocities `vᵢ = rᵢ` (`flipped` negates body 0's, the control's wrong direction), the CoM drift and rigid
/// rotation projected out, normalised, then `pᵢ = mᵢ(ω·J rᵢ + a·wᵢ)`.
fn expansion_transcribed(
    m: [f64; 3],
    r: [[f64; 2]; 3],
    lz: f64,
    k: f64,
    flipped: bool,
) -> [[f64; 2]; 3] {
    let jv = |v: [f64; 2]| [-v[1], v[0]];
    let big_m: f64 = m.iter().sum();
    let inertia: f64 = (0..3)
        .map(|i| m[i] * (r[i][0] * r[i][0] + r[i][1] * r[i][1]))
        .sum();
    let v: Vec<[f64; 2]> = (0..3)
        .map(|i| {
            let s = if flipped && i == 0 { -1.0 } else { 1.0 };
            [s * r[i][0], s * r[i][1]]
        })
        .collect();
    let c = [
        (0..3).map(|i| m[i] * v[i][0]).sum::<f64>() / big_m,
        (0..3).map(|i| m[i] * v[i][1]).sum::<f64>() / big_m,
    ];
    let w1: Vec<[f64; 2]> = (0..3).map(|i| [v[i][0] - c[0], v[i][1] - c[1]]).collect();
    let beta = (0..3)
        .map(|i| m[i] * (r[i][0] * w1[i][1] - r[i][1] * w1[i][0]))
        .sum::<f64>()
        / inertia;
    let w2: Vec<[f64; 2]> = (0..3)
        .map(|i| {
            let jr = jv(r[i]);
            [w1[i][0] - beta * jr[0], w1[i][1] - beta * jr[1]]
        })
        .collect();
    let norm = (0..3)
        .map(|i| m[i] * (w2[i][0].powi(2) + w2[i][1].powi(2)))
        .sum::<f64>()
        .sqrt();
    let omega = lz / inertia;
    let a = (2.0 * (k - lz * lz / (2.0 * inertia))).max(0.0).sqrt();
    std::array::from_fn(|i| {
        let jr = jv(r[i]);
        [0, 1].map(|x| m[i] * (omega * jr[x] + a * w2[i][x] / norm))
    })
}

/// At f64 on decoded configurations and feasible pairs, the construction's momenta are the transcription's to the
/// `L_z` tolerance's scale, `4·eps·(|L_z| + √(2K*))` per component.
fn check_follows_the_expansion(flipped: bool) {
    let mut g = SplitMix::new(20922);
    let mut unit = || (g.next_u64() >> 11) as f64 / (1u64 << 53) as f64;
    for _ in 0..500 {
        let z = [0; 4].map(|_| (unit() * 8.0 - 4.0) as f32);
        let (masses, config) = decode_at::<f64>(z);
        let lz = (unit() - 0.5) * 2.0;
        let k = lz * lz * 0.6 + 0.05 + unit();
        let c = construct_expansion(&masses, &config, lz, k);
        let p = expansion_transcribed(masses.m, config.r, lz, k, flipped);
        let tol = TOL_L * f64::EPSILON * (lz.abs() + (2.0 * k).sqrt());
        for (i, (got, want)) in c.p.iter().zip(&p).enumerate() {
            for x in 0..2 {
                let d = (got[x] - want[x]).abs();
                assert!(
                    d <= tol,
                    "z={z:?} L_z={lz} K*={k}: p[{i}][{x}] differs from the transcription's by {d:e} (tolerance {tol:e})"
                );
            }
        }
    }
}

#[test]
fn invariant_construction_follows_the_expansion() {
    check_follows_the_expansion(false);
}

negative_control!(
    invariant_construction_follows_the_expansion,
    "a transcription with body 0's seed velocity negated must differ from the construction",
    expected = "differs from the transcription's",
    check_follows_the_expansion(true)
);

// ── invariant_construction_targets_exact ────────────────────────────────────────────────────────────────────────

/// An unevaluated sum `hi + lo`, enough to form a residual of f64 inputs without the check's own rounding mattering.
#[derive(Clone, Copy)]
struct Dd(f64, f64);

impl Dd {
    fn zero() -> Self {
        Dd(0.0, 0.0)
    }
    fn add(self, x: f64) -> Self {
        let s = self.0 + x;
        let bb = s - self.0;
        let err = (self.0 - (s - bb)) + (x - bb);
        let lo = self.1 + err;
        let hi = s + lo;
        Dd(hi, lo - (hi - s))
    }
    fn add_prod(self, a: f64, b: f64) -> Self {
        let p = a * b;
        let e = a.mul_add(b, -p);
        self.add(p).add(e)
    }
    fn div(self, m: f64) -> Self {
        let q1 = self.0 / m;
        let r = (-q1).mul_add(m, self.0) + self.1;
        Dd(q1, 0.0).add(r / m)
    }
    fn value(self) -> f64 {
        self.0 + self.1
    }
}

/// The residuals of a construction in double-double, each in units of `eps` times its scale: `(Σp, L_z, K)`. Unlike
/// [`residuals`], the check's own rounding does not enter.
fn exact_residuals<R: Q>(
    m: [R; 3],
    r: [[R; 2]; 3],
    p: [[R; 2]; 3],
    lz: R,
    k: R,
) -> (f64, f64, f64) {
    let (lz, k) = (lz.f(), k.f());
    let mut sx = Dd::zero();
    let mut sy = Dd::zero();
    let mut l = Dd::zero().add(-lz);
    let mut two_k = Dd::zero().add(-2.0 * k);
    let mut size = 0.0;
    for i in 0..3 {
        let (px, py) = (p[i][0].f(), p[i][1].f());
        let (rx, ry) = (r[i][0].f(), r[i][1].f());
        sx = sx.add(px);
        sy = sy.add(py);
        size += px.abs() + py.abs();
        l = l.add_prod(rx, py).add_prod(-ry, px);
        two_k = two_k.add(
            Dd::zero()
                .add_prod(px, px)
                .add_prod(py, py)
                .div(m[i].f())
                .value(),
        );
    }
    let sum = sx.value().abs().max(sy.value().abs());
    let eps = R::eps();
    let rp = if size == 0.0 { sum } else { sum / (eps * size) };
    let l_scale = lz.abs() + (2.0 * k).max(0.0).sqrt();
    let rl = if l_scale == 0.0 {
        l.value().abs()
    } else {
        l.value().abs() / (eps * l_scale)
    };
    let rk = if k == 0.0 {
        two_k.value().abs()
    } else {
        (two_k.value() / 2.0).abs() / (eps * k)
    };
    (rp, rl, rk)
}

/// A feasible construction meets its targets in double-double residuals, to the proposed tolerances.
fn check_exact_targets<R: Q>(
    masses: &Masses<R>,
    config: &Config<R>,
    c: &Construction<R>,
    lz: R,
    k: R,
    at: &str,
) {
    assert_eq!(
        c.outcome,
        Outcome::Feasible,
        "{at}: a feasible pair is not Feasible"
    );
    let (rp, rl, rk) = exact_residuals(masses.m, config.r, c.p, lz, k);
    assert!(rp <= TOL_P, "{at}: Σp is {rp} eps of Σ|p|");
    assert!(rl <= TOL_L, "{at}: L_z(p) misses L_z by {rl} eps");
    assert!(rk <= TOL_K, "{at}: K(p) misses K* by {rk} eps");
}

/// One property case at `R`: controls `z`, warp inputs `(u, v, K_max, γ)`. A pair the exact test calls infeasible (the
/// warp's rounding at `u ∈ {0, 1}`) is tagged `Infeasible`; every other pair meets its targets.
fn property_case<R: Q>(z: [f32; 4], u: f64, v: f64, k_max: f64, gamma: f64) {
    let (masses, config) = decode_at::<R>(z);
    let k = k_max * v.powf(gamma);
    let lz = (2.0 * u - 1.0) * (2.0 * k).sqrt();
    let (lz, k) = (R::of(lz), R::of(k));
    let c = construct_expansion(&masses, &config, lz, k);
    let at = format!(
        "{} z={z:?} (u,v)=({u},{v}) K_max={k_max} γ={gamma}",
        R::NAME
    );
    if reference(1.0, k.f(), lz.f()) {
        assert_eq!(
            c.outcome,
            Outcome::Infeasible,
            "{at}: an infeasible pair is not tagged"
        );
    } else {
        check_exact_targets(&masses, &config, &c, lz, k, &at);
    }
}

#[test]
fn invariant_construction_targets_property() {
    let strategy = (
        proptest::array::uniform4(-4.0f32..4.0),
        prop_oneof![Just(0.0f64), Just(1.0f64), Just(0.5f64), 0.0f64..=1.0],
        prop_oneof![Just(1.0f64), Just(0.0f64), 0.0f64..=1.0],
        -6.0f64..6.0,
        prop_oneof![Just(1.0f64), Just(2.0f64), 1.0f64..4.0],
    )
        .prop_map(|(z, u, v, lk, g)| (z, u, v, 10f64.powf(lk), g));
    validation::prop::run(&strategy, |(z, u, v, k_max, g)| {
        property_case::<f64>(z, u, v, k_max, g);
        property_case::<f32>(z, u, v, k_max, g);
        Ok(())
    });
}

negative_control!(
    invariant_construction_targets_property,
    "a construction aimed at K*·(1 + 2⁻¹⁰) must miss K*",
    expected = "K(p) misses K*",
    {
        let (masses, config) = decode_at::<f64>([0.4, -1.1, 1.3, -0.7]);
        let (lz, k) = (-0.3, 1.0);
        let c = construct_expansion(&masses, &config, lz, k * (1.0 + 2f64.powi(-10)));
        check_exact_targets(&masses, &config, &c, lz, k, "control");
    }
);

/// The targets at the edge of the parabola, at one configuration: `K* = K_min·(1 + δ)`, `δ` from 0 through the last
/// ulps to 10³, stepped up to the first feasible value and two more; and `L_z = 0` with `K* ≥ 0`.
fn edge_grid<R: Q>(z: [f32; 4]) -> usize {
    let (masses, config) = decode_at::<R>(z);
    let mut n = 0;
    let lzs = [
        -2.5, -1.0, -0.375, -1e-3, 0.0, 1e-6, 0.125, 0.75, 1.0, 1.5, 3.0,
    ];
    let deltas = [
        0.0, 1e-15, 1e-12, 1e-9, 1e-7, 1e-5, 1e-3, 1e-1, 1.0, 10.0, 1e3,
    ];
    for &lz in &lzs {
        let lz = R::of(lz);
        let kmin = lz.f() * lz.f() / 2.0;
        for &d in &deltas {
            let mut k = R::of(kmin * (1.0 + d));
            while reference(1.0, k.f(), lz.f()) {
                k = step(k, 1);
            }
            // At L_z = 0 the edge is K* = 0 itself; the ulps above it are subnormal, where a relative residual has no
            // scale, so the edge is checked alone there.
            let edge = if kmin == 0.0 {
                vec![k]
            } else {
                vec![k, step(k, 1), step(k, 2)]
            };
            for kk in edge {
                let c = construct_expansion(&masses, &config, lz, kk);
                let at = format!("{} z={z:?} L_z={:e} K*={:e}", R::NAME, lz.f(), kk.f());
                check_exact_targets(&masses, &config, &c, lz, kk, &at);
                n += 1;
            }
        }
    }
    for &k in &[0.0, 1e-30, 1e-3, 1.0, 1e4] {
        let (lz, k) = (R::of(0.0), R::of(k));
        let c = construct_expansion(&masses, &config, lz, k);
        let at = format!("{} z={z:?} L_z=0 K*={:e}", R::NAME, k.f());
        check_exact_targets(&masses, &config, &c, lz, k, &at);
        n += 1;
    }
    n
}

#[test]
fn invariant_construction_targets_edge() {
    let mut n = 0;
    for z in ZS {
        let z = z.map(|x| x as f32);
        n += edge_grid::<f64>(z);
        n += edge_grid::<f32>(z);
    }
    assert!(n > 1000, "the grid is smaller than designed: {n}");
}

negative_control!(
    invariant_construction_targets_edge,
    "a momentum set carrying a CoM drift of 1e-9 must fail Σp = 0",
    expected = "Σp is",
    {
        let (masses, config) = decode_at::<f64>([-1.0, 0.3, 2.0, 1.5]);
        let mut c = construct_expansion(&masses, &config, 1.0, 0.75);
        c.p[2][0] += 1e-9;
        check_exact_targets(&masses, &config, &c, 1.0, 0.75, "control");
    }
);

// ── invariant_construction_tag_across_precisions ────────────────────────────────────────────────────────────────

/// The same f32 `(L_z, K*)` pairs, around `K_min` and on both sides, are tagged `Infeasible` alike by the f32 and the
/// f64 construction at each decoded configuration.
fn check_tag_agrees(build64: Construct<f64>) {
    for z in ZS {
        let z = z.map(|x| x as f32);
        let (m32, c32) = decode_at::<f32>(z);
        let (m64, c64) = decode_at::<f64>(z);
        for l in [
            0.0f32,
            1.0,
            -1.0,
            3.0,
            -0.5,
            1.5,
            2.0f32.powi(-60),
            1e-3,
            0.1,
            -7.3,
        ] {
            let kmin = (f64::from(l) * f64::from(l) / 2.0) as f32;
            for k in [
                kmin,
                step(kmin, -1),
                step(kmin, -2),
                step(kmin, 1),
                -1.0,
                -0.0,
                0.0,
                kmin * 0.5,
                kmin * 2.0,
            ] {
                let o32 = construct_expansion(&m32, &c32, l, k).outcome == Outcome::Infeasible;
                let o64 =
                    build64(&m64, &c64, f64::from(l), f64::from(k)).outcome == Outcome::Infeasible;
                assert_eq!(
                    o32, o64,
                    "z={z:?} L_z={l:e} K*={k:e}: f32 and f64 tag differently"
                );
            }
        }
    }
}

#[test]
fn invariant_construction_tag_across_precisions() {
    check_tag_agrees(construct_expansion::<f64>);
}

negative_control!(
    invariant_construction_tag_across_precisions,
    "an f64 construction that tests K* ≤ L_z²/2 must tag differently from f32 at the boundary",
    expected = "tag differently",
    check_tag_agrees(|m, c, lz, k| {
        let out = construct_expansion(m, c, lz, k);
        if k == lz * lz / 2.0 && out.outcome == Outcome::Feasible {
            Construction {
                outcome: Outcome::Infeasible,
                ..out
            }
        } else {
            out
        }
    })
);
