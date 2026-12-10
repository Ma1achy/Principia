//! Region D's plane on the CPU (composition design § 8.2 to § 8.6): the third-body chart's decode against the import's
//! canonical state, eq. 8's edges, eq. 3's momenta at `√ℓ`, `I = 1`, the stereographic identity and the signed half.
//! Every criterion is written before its run.
//!
//! - `region_d_plane_table1`: each Table 1 row's `(ξ, η)`, decoded at eq. 3's velocities, equals the import's state
//!   (`validation::import::unit_state`, then `C`) in each of its 15 floats within `LITERATURE_IMPORT_TOL`·ε·max(1,|want|).
//!   Controls: bodies 0 and 1 swapped; `q` not scaled by `√ℓ`.
//! - `region_d_plane_edges`: the corners and edges of eq. 8 decode to their named shapes: the equilateral apex (three
//!   equal sides), the isosceles edge `ξ = 0` (`r₀₂ = r₁₂`), the arc (`r₀₂ = r₀₁`), the collinear edge (every `y` = 0), the
//!   collision corner (`r₁₂ = 0`), each within 16 ε; `in_region_d` takes each edge's inside and refuses its outside.
//! - `region_d_plane_inertia`: `I = 1` to 8 ε at every pixel of a grid over the box, at equal and unequal masses.
//! - `region_d_plane_stereographic`: at 200 random masses and points, `(ξ − d, η) = √(μ_ρ/μ_λ)(n_v, n_w)/(1 + n_u)`
//!   from the decoded state's signed `n̂`, within 64 ε·max(1,|x|). Controls: `μ_ρ/μ_λ` inverted; `d` dropped.
//! - `region_d_plane_stereographic_grid`: over a 33 × 33 grid of the window `[−1.5, 1.5]²`, at 3:4:5 and at equal masses, the
//!   decoded state's `tan α·e^{iβ}` (`λ̃/ρ̃` read from the weighted Jacobi vectors) equals `ζ = √(μ_λ/μ_ρ)·((u − δ) + iv)`,
//!   `δ = (m₂ − m₁)/(2(m₁ + m₂))` in the owner's 1-based masses, as complex numbers within 64 ε·max(1, |ζ|). Controls: the
//!   same test with δ dropped must fail at 3:4:5 and pass at `m₁ = m₂` (both asserted), and `n₂`, `n₃` swapped.
//! - `region_d_plane_landmarks`: each landmark of the free-fall plane at equal masses (the two Euler points off the middle,
//!   the 1–3 and 2–3 collisions, both Lagrange points, body 3 in the middle) decodes to its shape vector within 32 ε, and a
//!   pixel at `|w| = 10⁷` is the chord `2/√(1 + |ζ|²)` from the 1–2 collision `(−1, 0, 0)`, the point at infinity, to 64 ε.
//!   Control: the two collision rows exchanged.
//! - `region_d_plane_signed`: at rest and at eq. 3, a pixel with `η < 0` is `Π` of the `(ξ, −η)` pixel's state within
//!   4 ε, its `λ̃_y < 0` kept and, at eq. 3, `L_z` opposite; a pixel with `η ≥ 0` is bit-identical to `C` of the plane's
//!   state. Control: a decode ending in a fold onto `η ≥ 0`.
//!
//! The collinear-perpendicular Jacobi plane `(a, c; L)` (`kernel::chart::JacobiAc`, the line `η = 0` of this plane with
//! the paper's momenta) is read here too, against Janković, Dmitrašinović & Šuvakov 2020 (Comput. Phys. Commun. 250,
//! 107052), eqs. 3 to 5, and the atlas's collinear starts (`fixtures/atlas/threebodyorbits_ics.csv`). Criteria, written
//! before the runs:
//! - `jacobi_ac_table3`: Table 3's first row `(L, a, c) = (0.7, 0.427052524289, −1.336907801590)`, `b = 1`, decoded
//!   at f64: eq. 5's `E` is −1.693181911887 within 1e-9, `L_z > 0`, and the scale-free `L²|E|` of the canonical state
//!   (G = M = 1) is the paper's `L²|E|/3⁵` within 1e-12 relative. Controls: axes transposed; `d` taken as `L`.
//! - `jacobi_ac_negative_a`: at `a < 0`, the paper's collinear start with the pair reversed, the same invariant holds
//!   with eq. 4 at `|a|`, within 1e-12. Control: the momentum scale taken at `|a|` (the mirror system).
//! - `jacobi_ac_landmarks`: `a = √3` is the 2–3 collision (`r₀₂/r₀₁ = 0` within 16ε), `a = 1/√3` has the middle body
//!   equidistant (`r₀₂ = r₀₁` within 16ε), `a → 0` the 1–2 collision (`r₀₁/r₀₂ = 2a/√3` at `a = 10⁻⁴` within 1e-9
//!   relative to `r₀₁/r₀₂` at `ξ`). Control: `a = 1/√2` read as the equidistant one.
//! - `jacobi_ac_round_trip_f64` and `_f32`: `coords_of(decode_at(a, c, L)) = (a, c, L)` over a grid, within 1e-11 at f64
//!   and 1e-3 at f32, times `max(1, |x|)`. Controls: axes transposed (f64); bodies 0 and 1 crossed before the
//!   inverse (f32).
//! - `jacobi_ac_signed_l`: `L_z` of the canonical state has the sign of the paper's `L` and `L = 0` has `L_z = 0`
//!   within 16ε. Control: `L → |L|`.
//! - `jacobi_ac_atlas_cross_check`: every equal-mass collinear start with `v ∥ ŷ` of the atlas CSV (reflected, with
//!   time reversal, where the outer body is on the right): the paper's `(a, c, L)` computed from its Jacobi
//!   definitions agrees with `coords_of` of the state in the plane's gauge within 1e-8·max(1,|x|), `decode_at` of it
//!   is that state's canonical form within 1e-8, and `L²|E|` is the start's own `L²|E|/3⁵`, from its Cartesian numbers, within 1e-8 relative.
//!   Control: no reflection of the starts whose outer body is on the right.
//! - `jacobi_ac_hidden_l`: a tilt on hidden coordinate 2 equals decoding at `L + d`, bit for bit; `sliced` sets `L`.
//!   Control: the offset applied to `c`.

use kernel::canon::{self, lambda_t_y, reflect};
use kernel::chart::hidden::{Hidden, Shift, Tiltable};
use kernel::chart::jacobi_ac::{self, JacobiAc};
use kernel::chart::third_body::{self, jacobi_momentum, ThirdBody};
use kernel::chart::{Chart, ValidationResult};
use kernel::decode::mass::{self, Masses};
use kernel::decode::{Decoded, Ic};
use kernel::generated::links::Defaults;
use kernel::generated::links::LinkParams;
use kernel::shape::weighted_jacobi;
use validation::import::{in_region_d, table1, unit_state, RegionD};
use validation::negative_control;

const EPS: f64 = f64::EPSILON;
const TOL: f64 = 256.0;

fn read(p: &str) -> String {
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    std::fs::read_to_string(root.join(p)).unwrap_or_else(|e| panic!("cannot read {p}: {e}"))
}

fn masses(m: [f64; 3]) -> Masses<f64> {
    mass::from_masses(m)
}

fn equal() -> Masses<f64> {
    let t = 1.0 / 3.0;
    masses([t, t, t])
}

/// The chart whose single pixel is `(ξ, η)` exactly (half-widths 0).
fn at(m: &Masses<f64>, q: [f64; 4], xi: f64, eta: f64) -> ThirdBody<f64> {
    ThirdBody {
        m: m.m,
        q,
        centre: [xi, eta],
        half: [0.0, 0.0],
    }
}

fn decode(c: &ThirdBody<f64>) -> Decoded<f64> {
    c.decode::<Defaults, f64>(0.5, 0.5)
}

fn flat(ic: &Ic<f64>) -> Vec<f64> {
    ic.r.iter().chain(&ic.p).flatten().copied().collect()
}

/// Eq. 3's `q̄` at equal masses, from the import's `p̂`.
fn eq3_q() -> [f64; 4] {
    let d = RegionD::parse(&read("fixtures/anosova/region_d.json")).unwrap();
    let s = d.start("eq. 3", 0.1, 0.5).unwrap();
    jacobi_momentum(&equal(), unit_state(&s).unwrap().p)
}

fn miss(got: &Ic<f64>, want: &Ic<f64>) -> f64 {
    flat(got)
        .iter()
        .zip(flat(want))
        .map(|(g, w)| (g - w).abs() / (TOL * EPS * w.abs().max(1.0)))
        .fold(0.0, f64::max)
}

#[derive(Clone, Copy, PartialEq)]
#[cfg_attr(not(feature = "controls"), allow(dead_code))]
enum Fault {
    None,
    SwapBodies,
    UnscaledQ,
}

fn check_table1(fault: Fault) {
    let d = RegionD::parse(&read("fixtures/anosova/region_d.json")).unwrap();
    let rows = table1(&read("fixtures/anosova/table1.csv")).unwrap();
    let q = eq3_q();
    let mut worst = 0.0f64;
    for r in &rows {
        let s = d.start(&format!("N = {}", r.n), r.xi(), r.eta()).unwrap();
        let mut want = canon::canonicalise(&unit_state(&s).unwrap()).ic;
        if fault == Fault::SwapBodies {
            want.r.swap(0, 1);
            want.p.swap(0, 1);
        }
        let m = equal();
        let mut got = decode(&at(&m, q, r.xi(), r.eta())).ic;
        if fault == Fault::UnscaledQ {
            let k = third_body::ell(&m, r.xi(), r.eta()).sqrt();
            for p in &mut got.p {
                *p = [p[0] / k, p[1] / k];
            }
        }
        worst = worst.max(miss(&got, &want));
    }
    println!(
        "region_d_plane_table1: {} rows, worst miss {:.3} of the {TOL}ε budget",
        rows.len(),
        worst
    );
    assert!(
        worst <= 1.0,
        "a Table 1 row misses the import's state: {worst}"
    );
}

#[test]
fn region_d_plane_table1() {
    check_table1(Fault::None);
}
negative_control!(
    region_d_plane_table1,
    "bodies 0 and 1 swapped",
    expected = "misses the import's state",
    check_table1(Fault::SwapBodies)
);

#[test]
fn region_d_plane_q_scale() {
    check_table1(Fault::None);
}
negative_control!(
    region_d_plane_q_scale,
    "q not scaled by √ℓ",
    expected = "misses the import's state",
    check_table1(Fault::UnscaledQ)
);

fn check_edges(apex_shift: f64) {
    let m = equal();
    let side =
        |ic: &Ic<f64>, a: usize, b: usize| (ic.r[a][0] - ic.r[b][0]).hypot(ic.r[a][1] - ic.r[b][1]);
    let tol = 16.0 * EPS;
    let apex = decode(&at(&m, [0.0; 4], apex_shift, 3f64.sqrt() / 2.0)).ic;
    assert!(
        (side(&apex, 0, 1) - side(&apex, 0, 2)).abs() < tol * 4.0,
        "the apex is not equilateral"
    );
    assert!((side(&apex, 0, 1) - side(&apex, 1, 2)).abs() < tol * 4.0);
    let iso = decode(&at(&m, [0.0; 4], 0.0, 0.3)).ic;
    assert!((side(&iso, 0, 2) - side(&iso, 1, 2)).abs() < tol * 4.0);
    let (xi, eta) = (0.3, (1.0f64 - 0.8 * 0.8).sqrt());
    let arc = decode(&at(&m, [0.0; 4], xi, eta)).ic;
    assert!((side(&arc, 0, 2) - side(&arc, 0, 1)).abs() < tol * 4.0);
    let col = decode(&at(&m, [0.0; 4], 0.2, 0.0)).ic;
    assert!(col.r.iter().all(|r| r[1].abs() < tol));
    let hit = decode(&at(&m, [0.0; 4], 0.5, 0.0)).ic;
    assert!(side(&hit, 1, 2) < tol);
    for (x, y, inside) in [
        (0.0, 0.5, true),
        (-1e-9, 0.5, false),
        (0.2, 0.0, true),
        (0.2, -1e-9, false),
        (0.3, 0.6 - 1e-9, true),
        (0.3, 0.6 + 1e-9, false),
    ] {
        assert_eq!(in_region_d(x, y), inside, "eq. 8 at ({x}, {y})");
    }
}

#[test]
fn region_d_plane_edges() {
    check_edges(0.0);
}
negative_control!(
    region_d_plane_edges,
    "the apex off the isosceles line",
    expected = "the apex is not equilateral",
    check_edges(0.05)
);

/// An LCG draw in `[0, 1)`.
fn rnd(s: &mut u64) -> f64 {
    *s = s
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    (*s >> 11) as f64 / (1u64 << 53) as f64
}

fn random_masses(s: &mut u64) -> Masses<f64> {
    let w = [0.05 + rnd(s), 0.05 + rnd(s), 0.05 + rnd(s)];
    let t = w[0] + w[1] + w[2];
    masses([w[0] / t, w[1] / t, w[2] / t])
}

fn check_inertia(raw: bool) {
    let mut s = 7;
    let mut worst = 0.0f64;
    for k in 0..30 {
        let m = if k == 0 {
            equal()
        } else {
            random_masses(&mut s)
        };
        for i in 0..=10 {
            for j in 0..=10 {
                let (xi, eta) = (-0.5 + i as f64 / 10.0, -0.866 + 1.732 * j as f64 / 10.0);
                let ic = match raw {
                    true => third_body::physical(&m, xi, eta, [0.0; 4]),
                    false => decode(&at(&m, [0.0; 4], xi, eta)).ic,
                };
                let inertia: f64 = (0..3)
                    .map(|b| ic.m[b] * (ic.r[b][0].powi(2) + ic.r[b][1].powi(2)))
                    .sum();
                worst = worst.max((inertia - 1.0).abs() / EPS);
            }
        }
    }
    println!("region_d_plane_inertia: worst |I − 1| = {worst:.2} ε");
    assert!(worst <= 8.0, "I ≠ 1: {worst} ε");
}

#[test]
fn region_d_plane_inertia() {
    check_inertia(false);
}
negative_control!(
    region_d_plane_inertia,
    "the state before C, whose I is ℓ²",
    expected = "I ≠ 1",
    check_inertia(true)
);

fn check_eq3_momenta(scaled: bool) {
    let q = eq3_q();
    println!("eq. 3's q̄ = {q:?}");
    assert!((q[2] - -0.0745).abs() < 1e-4 && q[0] == 0.0 && q[1] == 0.0 && q[3] == 0.0);
    let m = equal();
    for (xi, eta) in [(0.1, 0.5), (0.4, 0.1), (0.0, 0.8)] {
        let d = decode(&at(&m, q, xi, eta));
        let k = third_body::ell(&m, xi, eta).sqrt();
        let want = q[2] * if scaled { k } else { 1.0 };
        assert!(
            (d.momentum.p_lambda[0] - want).abs() <= 8.0 * EPS * want.abs(),
            "p_λ is √ℓ·q̄"
        );
        assert!((d.ic.p[2][0] - want).abs() <= 8.0 * EPS * want.abs());
    }
}

#[derive(Clone, Copy, PartialEq)]
#[cfg_attr(not(feature = "controls"), allow(dead_code))]
enum Stereo {
    Right,
    Inverted,
    NoD,
}

fn check_stereographic(f: Stereo) {
    let mut s = 99;
    let mut worst = 0.0f64;
    for _ in 0..200 {
        let m = random_masses(&mut s);
        let (xi, eta) = (4.0 * rnd(&mut s) - 2.0, 2.0 * rnd(&mut s));
        let ic = decode(&at(&m, [0.0; 4], xi, eta)).ic;
        let (rho_t, lambda_t) = weighted_jacobi(ic.r, ic.m);
        let n = kernel::shape::shape_vec(rho_t, lambda_t);
        let [mu_rho, mu_lambda] = third_body::reduced(&m);
        let ratio = match f {
            Stereo::Inverted => (mu_lambda / mu_rho).sqrt(),
            _ => (mu_rho / mu_lambda).sqrt(),
        };
        let d = if f == Stereo::NoD {
            0.0
        } else {
            third_body::offset(&m)
        };
        let got = [d + ratio * n[1] / (1.0 + n[0]), ratio * n[2] / (1.0 + n[0])];
        worst = worst
            .max((got[0] - xi).abs() / (EPS * xi.abs().max(1.0)))
            .max((got[1] - eta).abs() / (EPS * eta.abs().max(1.0)));
    }
    println!("region_d_plane_stereographic: worst {worst:.2} ε");
    assert!(
        worst <= 64.0,
        "the stereographic identity misses: {worst} ε"
    );
}

#[test]
fn region_d_plane_stereographic() {
    check_stereographic(Stereo::Right);
}
negative_control!(
    region_d_plane_stereographic,
    "μ_ρ/μ_λ inverted",
    expected = "stereographic identity misses",
    check_stereographic(Stereo::Inverted)
);
#[test]
fn region_d_plane_stereographic_d() {
    check_stereographic(Stereo::Right);
}
negative_control!(
    region_d_plane_stereographic_d,
    "d dropped at unequal masses",
    expected = "stereographic identity misses",
    check_stereographic(Stereo::NoD)
);

#[test]
fn region_d_plane_eq3_momenta() {
    check_eq3_momenta(true);
}
negative_control!(
    region_d_plane_eq3_momenta,
    "q̄ taken without √ℓ",
    expected = "p_λ is √ℓ·q̄",
    check_eq3_momenta(false)
);

fn lz(ic: &Ic<f64>) -> f64 {
    (0..3)
        .map(|i| ic.r[i][0] * ic.p[i][1] - ic.r[i][1] * ic.p[i][0])
        .sum()
}

fn check_signed(fold: bool) {
    let m = equal();
    let decode_signed = |q: [f64; 4], xi: f64, eta: f64| -> Ic<f64> {
        let ic = decode(&at(&m, q, xi, eta)).ic;
        match fold {
            true => reflect(&ic, lambda_t_y(ic.m, ic.r) < 0.0),
            false => ic,
        }
    };
    for (name, q) in [("rest", [0.0; 4]), ("eq. 3", eq3_q())] {
        let mut worst = 0.0f64;
        for (xi, eta) in [
            (0.1, 0.5),
            (0.4, 0.1),
            (0.0, 0.8),
            (-0.3, 0.4),
            (0.25, 0.02),
        ] {
            let below = decode_signed(q, xi, -eta);
            let above = decode(&at(&m, q, xi, eta)).ic;
            let mirrored = reflect(&above, true);
            worst = worst.max(
                flat(&below)
                    .iter()
                    .zip(flat(&mirrored))
                    .map(|(a, b)| (a - b).abs() / (EPS * b.abs().max(1.0)))
                    .fold(0.0, f64::max),
            );
            assert!(
                lambda_t_y(below.m, below.r) < 0.0,
                "{name}: λ̃_y < 0 is not kept at ({xi}, {})",
                -eta
            );
            if name == "eq. 3" {
                assert!(lz(&below) * lz(&above) < 0.0, "L_z not opposite");
            }
            let plain = canon::canonicalise(&third_body::physical(&m, xi, eta, q)).ic;
            assert_eq!(
                flat(&decode_signed(q, xi, eta)),
                flat(&plain),
                "η ≥ 0 is not C of the state"
            );
        }
        println!("region_d_plane_signed: {name}: worst Π miss {worst:.2} ε");
        assert!(
            worst <= 4.0,
            "{name}: the lower half is not Π of the upper: {worst} ε"
        );
    }
}

#[test]
fn region_d_plane_signed() {
    check_signed(false);
}
negative_control!(
    region_d_plane_signed,
    "a decode ending in a fold onto η ≥ 0",
    expected = "λ̃_y < 0 is not kept",
    check_signed(true)
);

// ── The mass-ratio chart (`kernel::chart::mass_ratio`) ──────────────────────────────────────────────────────────
//
// Criteria, written before the run:
// - `mass_ratio_round_trip`: over a 9 × 9 grid of the window `[−6, 0]²` (so `x ≠ y` off the diagonal), decode, then
//   `encode_at`, then the chart's own `coords`: the recovered `(x, y)` is the pixel's to 64 ε·max(1, |x|), at f64 and
//   at f32 (each at its own ε), and the decoded masses sum to 1 to 4 ε. Controls: the axes transposed (fails off the
//   diagonal); the second axis read from `m₁/m₀` again (a crossed partner).
// - `mass_ratio_landmarks`: `(0, 0)` decodes to masses `(⅓, ⅓, ⅓)` to 4 ε; Bengochea et al.'s masses `m₁/m₀ = 3.5e-4`,
//   `m₂/m₀ = 3.5e-4` (2011) and `3.5e-4`, `9.7e-5` (2013) are read back from the decoded state's masses to 16 ε
//   relative; on the held circular start every small body's orbit about body 0 has `v²r/(m₀ + mₖ) = 1` and `r·v = 0` to
//   64 ε (the printed orbit: the circular speed of the pair alone); the decode has Σp = 0, the CoM at the origin and
//   `I = 1` to 8 ε. Controls: speed fractions 0.9 (not circular); the two small ratios swapped at the unequal point.

use kernel::chart::mass_ratio::{axes_of, MassRatio};
use kernel::encode::by_kind::{ByKind, Coord};
use kernel::encode::encode_at;

#[derive(Clone, Copy, PartialEq)]
#[cfg_attr(not(feature = "controls"), allow(dead_code))]
enum RatioFault {
    None,
    Transposed,
    CrossedPartner,
}

macro_rules! ratio_round_trip {
    ($name:ident, $t:ty) => {
        fn $name(fault: RatioFault) {
            let eps = f64::from(<$t>::EPSILON);
            let chart = MassRatio::<$t> {
                pos: [-0.5, 2.0],
                spin: [1.0, 1.0],
                centre: [-3.0, -3.0],
                half: [3.0, 3.0],
            };
            let mut worst = 0.0f64;
            for i in 0..9 {
                for j in 0..9 {
                    let (u, v) = (i as $t / 8.0, j as $t / 8.0);
                    let d = chart.decode::<Defaults, $t>(u, v);
                    let sum: f64 = d.masses.m.iter().map(|&m| f64::from(m)).sum();
                    assert!((sum - 1.0).abs() <= 4.0 * eps, "masses sum to {sum}");
                    let e = encode_at::<Defaults, $t>(&d.ic, &LinkParams::DEFAULT);
                    let [Coord::At(a), Coord::At(b)] = chart.coords::<Defaults, $t>(&e) else {
                        panic!("the chart places every state");
                    };
                    let (a, b) = match fault {
                        RatioFault::None => (a, b),
                        RatioFault::Transposed => (b, a),
                        RatioFault::CrossedPartner => (a, a),
                    };
                    for (got, want) in [(a, u), (b, v)] {
                        let (x_got, x_want) =
                            (-3.0 + 6.0 * f64::from(got), -3.0 + 6.0 * f64::from(want));
                        worst = worst
                            .max((x_got - x_want).abs() / (64.0 * eps * x_want.abs().max(1.0)));
                    }
                }
            }
            println!(
                "mass_ratio_round_trip {}: worst {worst:.3} of the 64 ε budget",
                stringify!($t)
            );
            assert!(worst <= 1.0, "the round trip misses the pixel: {worst}");
        }
    };
}
ratio_round_trip!(ratio_trip_f64, f64);
ratio_round_trip!(ratio_trip_f32, f32);

#[test]
fn mass_ratio_round_trip() {
    ratio_trip_f64(RatioFault::None);
    ratio_trip_f32(RatioFault::None);
}
negative_control!(
    mass_ratio_round_trip,
    "the axes transposed",
    expected = "the round trip misses the pixel",
    ratio_trip_f64(RatioFault::Transposed)
);
negative_control!(
    mass_ratio_round_trip_partner,
    "the second axis read from the first's mass ratio",
    expected = "the round trip misses the pixel",
    ratio_trip_f32(RatioFault::CrossedPartner)
);

fn ratio_point(x: f64, y: f64, spin: f64) -> Decoded<f64> {
    MassRatio::<f64> {
        pos: [-0.5, 2.0],
        spin: [spin, spin],
        centre: [x, y],
        half: [0.0, 0.0],
    }
    .decode::<Defaults, f64>(0.5, 0.5)
}

fn check_ratio_landmarks(spin: f64, swap: bool) {
    let eps = EPS;
    let d = ratio_point(0.0, 0.0, 1.0);
    for m in d.ic.m {
        assert!(
            (m - 1.0 / 3.0).abs() <= 4.0 * eps,
            "(0, 0) is not equal masses: {m}"
        );
    }
    let (q1, q2) = (3.5e-4f64, 9.7e-5f64);
    for (a, b) in [(q1, q1), (q1, q2)] {
        let (a, b) = if swap { (b, a) } else { (a, b) };
        let d = ratio_point(a.log10(), b.log10(), 1.0);
        let got = [d.ic.m[1] / d.ic.m[0], d.ic.m[2] / d.ic.m[0]];
        for (g, w) in got
            .iter()
            .zip([q1, if a == q1 && b == q1 { q1 } else { q2 }])
        {
            assert!(
                (g / w - 1.0).abs() <= 16.0 * eps,
                "Bengochea's mass ratio {w:e} reads back as {g:e}"
            );
        }
        let m = d.ic.m;
        assert!(
            (axes_of(m)[0] - a.log10()).abs() <= 64.0 * eps,
            "the axis is not the pixel's"
        );
    }
    for (x, y) in [
        (-3.456, -3.456),
        (-3.456, -4.013),
        (-6.0, -6.0),
        (-1.0, -2.0),
    ] {
        let d = ratio_point(x, y, spin);
        let relative = |k: usize| {
            let r = [d.ic.r[k][0] - d.ic.r[0][0], d.ic.r[k][1] - d.ic.r[0][1]];
            let v = [
                d.ic.p[k][0] / d.ic.m[k] - d.ic.p[0][0] / d.ic.m[0],
                d.ic.p[k][1] / d.ic.m[k] - d.ic.p[0][1] / d.ic.m[0],
            ];
            let dist = r[0].hypot(r[1]);
            let speed2 = v[0] * v[0] + v[1] * v[1];
            (
                (speed2 * dist / (d.ic.m[0] + d.ic.m[k]) - 1.0).abs(),
                (r[0] * v[0] + r[1] * v[1]).abs() / (dist * speed2.sqrt()),
            )
        };
        // The body-0 velocity is the centre-of-mass boost of the held start, `−Σmₖvₖ`, small and subtracted exactly.
        for k in [1, 2] {
            let (circular, radial) = relative(k);
            assert!(
                circular <= 64.0 * eps && radial <= 64.0 * eps,
                "body {k} at ({x}, {y}) is not on a circular orbit about body 0: v²r/M − 1 = {circular:e}, radial {radial:e}"
            );
        }
        let total = (0..2)
            .map(|c| d.ic.p.iter().map(|p| p[c]).sum::<f64>().abs())
            .fold(0.0, f64::max);
        let com = (0..2)
            .map(|c| {
                d.ic.r
                    .iter()
                    .zip(d.ic.m)
                    .map(|(r, m)| r[c] * m)
                    .sum::<f64>()
                    .abs()
            })
            .fold(0.0, f64::max);
        let inertia: f64 =
            d.ic.r
                .iter()
                .zip(d.ic.m)
                .map(|(r, m)| m * (r[0] * r[0] + r[1] * r[1]))
                .sum();
        assert!(total <= 8.0 * eps, "Σp = {total:e}");
        assert!(com <= 8.0 * eps, "CoM = {com:e}");
        assert!((inertia - 1.0).abs() <= 8.0 * eps, "I = {inertia}");
    }
}

#[test]
fn mass_ratio_landmarks() {
    check_ratio_landmarks(1.0, false);
}
negative_control!(
    mass_ratio_landmarks,
    "speed fractions 0.9: not circular",
    expected = "is not on a circular orbit",
    check_ratio_landmarks(0.9, false)
);
negative_control!(
    mass_ratio_landmarks_swapped,
    "the two small ratios swapped",
    expected = "reads back as",
    check_ratio_landmarks(1.0, true)
);

// Pass criterion, written before the run. `validate` clamps a ratio past the parameter type's limit: an `f32` chart at
// `log₁₀ m₁/m₀ = -5` (past `limits_f32()[0] = -4`) clamps to -4 and reports the first axis moved, while the `f64` chart
// at the same point is valid; both clamp at their own side, `+1`, to 0 (the ladder measures `m₁, m₂ ≤ m₀` only). A
// non-finite ratio is refused. Control: the f32 chart read against the f64 limit stays valid at -5, which the
// assertion that it clamps refuses.

macro_rules! ratio_validate {
    ($t:ty, $expect_clamped:expr) => {{
        let chart = MassRatio::<$t> {
            pos: [-0.5, 2.0],
            spin: [1.0, 1.0],
            centre: [-5.0, -1.0],
            half: [0.0, 0.0],
        };
        match chart.validate(0.5, 0.5) {
            ValidationResult::Clamp { moved, .. } => {
                assert!($expect_clamped, "an in-limit ratio at -5 was clamped");
                assert_eq!(moved, [true, false]);
            }
            _ => assert!(
                !$expect_clamped,
                "a ratio at -5 past its limit is not clamped"
            ),
        }
    }};
}

fn check_ratio_validate(f32_limits_for_f32: bool) {
    ratio_validate!(f32, f32_limits_for_f32);
    ratio_validate!(f64, false);
    let up = MassRatio::<f64> {
        pos: [-0.5, 2.0],
        spin: [1.0, 1.0],
        centre: [1.0, -1.0],
        half: [0.0, 0.0],
    };
    let ValidationResult::Clamp { moved, .. } = up.validate(0.5, 0.5) else {
        panic!("a ratio above 0 is past the measured range and not clamped");
    };
    assert_eq!(moved, [true, false]);
    let bad = MassRatio::<f64> {
        centre: [f64::NAN, 0.0],
        ..up
    };
    assert!(matches!(
        bad.validate(0.5, 0.5),
        ValidationResult::Reject { .. }
    ));
}

#[test]
fn mass_ratio_validate_limits() {
    check_ratio_validate(true);
}
negative_control!(
    mass_ratio_validate_limits,
    "the f32 chart held to the f64 limit",
    expected = "was clamped",
    check_ratio_validate(false)
);
/// `ζ` of a decoded state: `tan α·e^{iβ}` with `tan α = |λ̃|/|ρ̃|` and `β` the angle of `λ̃` from `ρ̃`, as `(re, im)`.
fn zeta_of(ic: &Ic<f64>) -> [f64; 2] {
    let (rho_t, lambda_t) = weighted_jacobi(ic.r, ic.m);
    let tan_alpha = lambda_t[0].hypot(lambda_t[1]) / rho_t[0].hypot(rho_t[1]);
    let beta = (rho_t[0] * lambda_t[1] - rho_t[1] * lambda_t[0])
        .atan2(rho_t[0] * lambda_t[0] + rho_t[1] * lambda_t[1]);
    [tan_alpha * beta.cos(), tan_alpha * beta.sin()]
}

#[derive(Clone, Copy, PartialEq)]
#[cfg_attr(not(feature = "controls"), allow(dead_code))]
enum Owner {
    Right,
    NoDelta,
    SwapN,
}

/// The worst complex miss, in ε·max(1, |ζ|), of the decoded `ζ` against `√(μ_λ/μ_ρ)((u − δ) + iv)` over a 33 × 33 grid
/// of `[−1.5, 1.5]²` at masses `m` (a ratio, normalised here).
fn grid_miss(m: [f64; 3], f: Owner) -> f64 {
    let t = m[0] + m[1] + m[2];
    let ms = masses([m[0] / t, m[1] / t, m[2] / t]);
    // The owner's 1-based masses: body 1 is `m[0]`, body 2 `m[1]`.
    let delta = (ms.m[1] - ms.m[0]) / (2.0 * (ms.m[0] + ms.m[1]));
    let [mu_rho, mu_lambda] = third_body::reduced(&ms);
    let scale = (mu_lambda / mu_rho).sqrt();
    let mut worst = 0.0f64;
    for i in 0..33 {
        for j in 0..33 {
            let (u, v) = (-1.5 + 3.0 * i as f64 / 32.0, -1.5 + 3.0 * j as f64 / 32.0);
            let d = if f == Owner::NoDelta { 0.0 } else { delta };
            let want = [scale * (u - d), scale * v];
            let ic = decode(&at(&ms, [0.0; 4], u, v)).ic;
            let got = match f {
                // `n₂` and `n₃` exchanged is `ζ → i·conj(ζ)`.
                Owner::SwapN => {
                    let z = zeta_of(&ic);
                    [z[1], z[0]]
                }
                _ => zeta_of(&ic),
            };
            let size = want[0].hypot(want[1]).max(1.0);
            worst = worst.max((got[0] - want[0]).hypot(got[1] - want[1]) / (EPS * size));
        }
    }
    worst
}

fn check_owner_stereographic(m: [f64; 3], f: Owner) {
    let worst = grid_miss(m, f);
    println!("region_d_plane_stereographic_grid: {m:?}: worst {worst:.2} ε");
    assert!(
        worst <= 64.0,
        "the owner's stereographic identity misses: {worst} ε"
    );
}

#[test]
fn region_d_plane_stereographic_grid() {
    // Equal masses and 3:4:5 both hold; dropping δ is invisible at m₁ = m₂ (here 0.3 : 0.3 : 0.4, so the mass factor
    // is still not 1) and visible at 3:4:5, which is the only way the control can bite.
    check_owner_stereographic([1.0, 1.0, 1.0], Owner::Right);
    check_owner_stereographic([3.0, 4.0, 5.0], Owner::Right);
    check_owner_stereographic([6.0, 8.0, 10.0], Owner::Right);
    check_owner_stereographic([3.0, 3.0, 4.0], Owner::Right);
    check_owner_stereographic([3.0, 3.0, 4.0], Owner::NoDelta);
    assert!(
        grid_miss([3.0, 4.0, 5.0], Owner::NoDelta) > 64.0,
        "dropping δ is invisible at 3:4:5, so the control cannot bite"
    );
}
negative_control!(
    region_d_plane_stereographic_grid,
    "δ dropped at 3:4:5, after δ dropped passes at m₁ = m₂",
    expected = "the owner's stereographic identity misses",
    {
        assert!(
            grid_miss([3.0, 3.0, 4.0], Owner::NoDelta) <= 64.0,
            "control set-up: dropping δ must pass at m₁ = m₂"
        );
        check_owner_stereographic([3.0, 4.0, 5.0], Owner::NoDelta)
    }
);
#[test]
fn region_d_plane_stereographic_grid_swap() {
    check_owner_stereographic([3.0, 4.0, 5.0], Owner::Right);
}
negative_control!(
    region_d_plane_stereographic_grid_swap,
    "n₂ and n₃ exchanged",
    expected = "the owner's stereographic identity misses",
    check_owner_stereographic([3.0, 4.0, 5.0], Owner::SwapN)
);

/// The shape vector of the decoded pixel `(ξ, η)` at equal masses and rest.
fn shape_at(xi: f64, eta: f64) -> [f64; 3] {
    let ic = decode(&at(&equal(), [0.0; 4], xi, eta)).ic;
    let (rho_t, lambda_t) = weighted_jacobi(ic.r, ic.m);
    kernel::shape::shape_vec(rho_t, lambda_t)
}

fn check_landmarks(swap_collisions: bool) {
    let h = 3f64.sqrt() / 2.0;
    let mut rows = vec![
        ("Euler, body 3 in the middle", [0.0, 0.0], [1.0, 0.0, 0.0]),
        ("Euler, body 1 in the middle", [-1.5, 0.0], [-0.5, -h, 0.0]),
        ("Euler, body 2 in the middle", [1.5, 0.0], [-0.5, h, 0.0]),
        ("collision 1–3", [-0.5, 0.0], [0.5, -h, 0.0]),
        ("collision 2–3", [0.5, 0.0], [0.5, h, 0.0]),
        ("Lagrange, anticlockwise", [0.0, h], [0.0, 0.0, 1.0]),
        ("Lagrange, clockwise", [0.0, -h], [0.0, 0.0, -1.0]),
    ];
    if swap_collisions {
        let (a, b) = (rows[3].2, rows[4].2);
        rows[3].2 = b;
        rows[4].2 = a;
    }
    for (name, [xi, eta], want) in rows {
        let got = shape_at(xi, eta);
        let miss = (0..3)
            .map(|k| (got[k] - want[k]).abs() / EPS)
            .fold(0.0, f64::max);
        println!("region_d_plane_landmarks: {name}: {miss:.2} ε");
        assert!(
            miss <= 32.0,
            "landmark {name} misses its shape vector: {miss} ε"
        );
    }
}

/// The point at infinity is not a pixel. Written before the run: a pixel at `|w| = 10⁷` along `v = 0` is the chord
/// `2/√(1 + |ζ|²)` from the pole `(−1, 0, 0)` (the stereographic image of ζ, first order in 1/|ζ|), `ζ = √(μ_λ/μ_ρ)|w|`,
/// to within 64 ε, at equal masses and at 3:4:5. `wrong_factor` takes ζ without the mass factor (the control).
fn check_chord(m: [f64; 3], wrong_factor: bool) {
    let t = m[0] + m[1] + m[2];
    let ms = masses([m[0] / t, m[1] / t, m[2] / t]);
    let delta = third_body::offset(&ms);
    let [mu_rho, mu_lambda] = third_body::reduced(&ms);
    let factor = if wrong_factor {
        1.0
    } else {
        (mu_lambda / mu_rho).sqrt()
    };
    let zeta = factor * 1.0e7;
    let ic = decode(&at(&ms, [0.0; 4], delta + 1.0e7, 0.0)).ic;
    let (rho_t, lambda_t) = weighted_jacobi(ic.r, ic.m);
    let far = kernel::shape::shape_vec(rho_t, lambda_t);
    let chord = ((far[0] + 1.0).powi(2) + far[1].powi(2) + far[2].powi(2)).sqrt();
    let want = 2.0 / (1.0 + zeta * zeta).sqrt();
    println!("region_d_plane_landmarks: {m:?} |w| = 10⁷: chord {chord:e}, formula {want:e}");
    assert!(
        (chord - want).abs() <= 64.0 * EPS,
        "landmark infinity misses: {chord:e} against {want:e}"
    );
}

#[test]
fn region_d_plane_landmarks() {
    check_landmarks(false);
}
negative_control!(
    region_d_plane_landmarks,
    "the two collision rows exchanged",
    expected = "misses its shape vector",
    check_landmarks(true)
);
negative_control!(
    region_d_plane_landmarks_chord,
    "ζ without the mass factor at 3:4:5",
    expected = "landmark infinity misses",
    check_chord([3.0, 4.0, 5.0], true)
);
#[test]
fn region_d_plane_landmarks_chord() {
    check_chord([1.0; 3], false);
    check_chord([3.0, 4.0, 5.0], false);
}

// ---- the collinear-perpendicular Jacobi plane (a, c; L) -------------------------------------------------------

const SQRT3: f64 = 1.732_050_807_568_877_2;

fn jac(l: f64, a: f64, c: f64) -> JacobiAc<f64> {
    JacobiAc {
        l,
        centre: [a, c],
        half: [0.0, 0.0],
    }
}

fn jac_ic(a: f64, c: f64, l: f64) -> Ic<f64> {
    jac(l, a, c).decode::<Defaults, f64>(0.5, 0.5).ic
}

/// The paper's eq. 5 at `b = 1`, with eq. 4's `|a ± √3|` and `|a|` so that it also reads `a < 0`.
fn paper_energy(a: f64, c: f64, l: f64) -> f64 {
    let d = l - a * c;
    let v = 2f64.sqrt() / (a + SQRT3).abs()
        + 2f64.sqrt() / (a - SQRT3).abs()
        + 1.0 / (2f64.sqrt() * a.abs());
    0.5 * (c * c + d * d) - v
}

/// `(E, L_z)` of a state at `G = 1`.
fn energy_lz(ic: &Ic<f64>) -> (f64, f64) {
    let t: f64 = (0..3)
        .map(|i| (ic.p[i][0].powi(2) + ic.p[i][1].powi(2)) / (2.0 * ic.m[i]))
        .sum();
    let dist = |i: usize, j: usize| {
        ((ic.r[i][0] - ic.r[j][0]).powi(2) + (ic.r[i][1] - ic.r[j][1]).powi(2)).sqrt()
    };
    let u = -(ic.m[0] * ic.m[1] / dist(0, 1)
        + ic.m[0] * ic.m[2] / dist(0, 2)
        + ic.m[1] * ic.m[2] / dist(1, 2));
    (t + u, lz(ic))
}

#[derive(Clone, Copy, PartialEq)]
#[cfg_attr(not(feature = "controls"), allow(dead_code))]
enum JFault {
    None,
    Transposed,
    DLikeL,
    AbsScale,
    Equidistant,
    CrossedPair,
    AbsL,
    TiltOnC,
    NoReflect,
}

/// The decode the checks use, with the control's fault in it.
fn jac_decode(f: JFault, a: f64, c: f64, l: f64) -> Ic<f64> {
    match f {
        JFault::Transposed => jac_ic(c, a, l),
        JFault::DLikeL => jac_ic(a, c, l + a * c),
        JFault::AbsL => jac_ic(a, c, l.abs()),
        JFault::AbsScale => {
            // The momentum scale at `|a|`: the block of the mirror system on the same configuration.
            let m = jacobi_ac::equal_masses::<f64>();
            let q = jacobi_ac::jacobi_block(a.abs(), c, l);
            third_body::decode_at(&m, jacobi_ac::xi_of(a), 0.0, q).ic
        }
        _ => jac_ic(a, c, l),
    }
}

fn check_table3(f: JFault) {
    let (a, c, l) = (0.427052524289, -1.336907801590, 0.7);
    let e_paper = paper_energy(a, c, l);
    assert!(
        (e_paper - -1.693181911887).abs() <= 1e-9,
        "eq. 5 gives {e_paper}"
    );
    let ic = jac_decode(f, a, c, l);
    let (e, lzc) = energy_lz(&ic);
    let want = l * l * e_paper.abs() / 243.0;
    let got = lzc * lzc * e.abs();
    println!("jacobi_ac_table3: E_c {e:.9}, L_c {lzc:.9}, L²|E| {got:.15e} against {want:.15e}");
    assert!(lzc > 0.0, "L_z is not positive for L > 0");
    assert!(
        ((got - want) / want).abs() <= 1e-12,
        "the invariant L²|E| misses the paper's: {got} against {want}"
    );
}

#[test]
fn jacobi_ac_table3() {
    check_table3(JFault::None);
}
negative_control!(
    jacobi_ac_table3,
    "axes transposed",
    expected = "misses the paper's",
    check_table3(JFault::Transposed)
);
#[test]
fn jacobi_ac_table3_d() {
    check_table3(JFault::None);
}
negative_control!(
    jacobi_ac_table3_d,
    "d taken as L",
    expected = "misses the paper's",
    check_table3(JFault::DLikeL)
);

fn check_negative_a(f: JFault) {
    let mut worst = 0.0f64;
    for (a, c, l) in [(-0.3, -1.2, 0.8), (-0.9, 0.7, -0.4), (-2.4, 1.9, 0.2)] {
        let ic = jac_decode(f, a, c, l);
        let (e, lzc) = energy_lz(&ic);
        let want = l * l * paper_energy(a, c, l).abs() / 243.0;
        let got = lzc * lzc * e.abs();
        worst = worst.max(((got - want) / want).abs());
    }
    println!("jacobi_ac_negative_a: worst relative miss {worst:.2e}");
    assert!(worst <= 1e-12, "the a < 0 invariant misses: {worst}");
}

#[test]
fn jacobi_ac_negative_a() {
    check_negative_a(JFault::None);
}
negative_control!(
    jacobi_ac_negative_a,
    "the momentum scale at |a|",
    expected = "the a < 0 invariant misses",
    check_negative_a(JFault::AbsScale)
);

/// `|r_ij|` of a state.
fn dist(ic: &Ic<f64>, i: usize, j: usize) -> f64 {
    ((ic.r[i][0] - ic.r[j][0]).powi(2) + (ic.r[i][1] - ic.r[j][1]).powi(2)).sqrt()
}

fn check_jacobi_landmarks(f: JFault) {
    let eps16 = 16.0 * EPS;
    let collision = jac_ic(SQRT3, -1.0, 0.5);
    let r = dist(&collision, 0, 2) / dist(&collision, 0, 1);
    assert!(r <= eps16, "a = √3: r₀₂/r₀₁ = {r}, not a 2–3 collision");
    let a = if f == JFault::Equidistant {
        1.0 / 2f64.sqrt()
    } else {
        1.0 / SQRT3
    };
    let mid = jac_ic(a, -1.0, 0.5);
    let r = dist(&mid, 0, 2) / dist(&mid, 0, 1);
    assert!(
        (r - 1.0).abs() <= eps16,
        "a = 1/√3: r₀₂/r₀₁ = {r}, the middle body is not equidistant"
    );
    let a = 1e-4;
    let near = jac_ic(a, -1.0, 0.5);
    let r = dist(&near, 0, 1) / dist(&near, 0, 2);
    let want = 1.0 / (SQRT3 / (2.0 * a) - 0.5);
    assert!(
        ((r - want) / want).abs() <= 1e-9,
        "a = 1e-4: r₀₁/r₀₂ = {r}, want {want}"
    );
    println!("jacobi_ac_landmarks: all three within their budgets");
}

#[test]
fn jacobi_ac_landmarks() {
    check_jacobi_landmarks(JFault::None);
}
negative_control!(
    jacobi_ac_landmarks,
    "a = 1/√2 read as the equidistant one",
    expected = "the middle body is not equidistant",
    check_jacobi_landmarks(JFault::Equidistant)
);

fn grid() -> Vec<[f64; 3]> {
    let mut v = Vec::new();
    for a in [0.1, 0.2, 0.29, 0.427, 0.8, 1.2, 1.7, 2.5] {
        for c in [-2.9, -1.3, 0.0, 0.7, 2.0] {
            for l in [-0.9, 0.0, 0.9] {
                v.push([a, c, l]);
            }
        }
    }
    v
}

fn check_round_trip_f64(f: JFault) {
    let mut worst = 0.0f64;
    for [a, c, l] in grid() {
        let got = jacobi_ac::coords_of(&jac_decode(f, a, c, l));
        for (g, w) in got.iter().zip([a, c, l]) {
            worst = worst.max((g - w).abs() / w.abs().max(1.0));
        }
    }
    println!("jacobi_ac_round_trip_f64: worst {worst:.2e} of 1e-11");
    assert!(worst <= 1e-11, "the round trip misses: {worst}");
}

#[test]
fn jacobi_ac_round_trip_f64() {
    check_round_trip_f64(JFault::None);
}
negative_control!(
    jacobi_ac_round_trip_f64,
    "axes transposed",
    expected = "the round trip misses",
    check_round_trip_f64(JFault::Transposed)
);

fn check_round_trip_f32(f: JFault) {
    let mut worst = 0.0f64;
    for [a, c, l] in grid() {
        let chart = JacobiAc::<f32> {
            l: l as f32,
            centre: [a as f32, c as f32],
            half: [0.0, 0.0],
        };
        let mut ic = chart.decode::<Defaults, f32>(0.5, 0.5).ic;
        if f == JFault::CrossedPair {
            ic.r.swap(0, 1);
            ic.p.swap(0, 1);
        }
        let got = jacobi_ac::coords_of(&ic);
        for (g, w) in got.iter().zip([a, c, l]) {
            worst = worst.max((f64::from(*g) - w).abs() / w.abs().max(1.0));
        }
    }
    println!("jacobi_ac_round_trip_f32: worst {worst:.2e} of 1e-3");
    assert!(worst <= 1e-3, "the f32 round trip misses: {worst}");
}

#[test]
fn jacobi_ac_round_trip_f32() {
    check_round_trip_f32(JFault::None);
}
negative_control!(
    jacobi_ac_round_trip_f32,
    "bodies 0 and 1 crossed before the inverse",
    expected = "the f32 round trip misses",
    check_round_trip_f32(JFault::CrossedPair)
);

fn check_signed_l(f: JFault) {
    for (a, c) in [(0.2, -1.8), (0.5, 0.3), (1.4, 1.1)] {
        for l in [0.9, -0.9] {
            let (_, lzc) = energy_lz(&jac_decode(f, a, c, l));
            assert!(
                lzc * l > 0.0,
                "L_z = {lzc} has not the sign of L = {l} at (a, c) = ({a}, {c})"
            );
        }
        let (_, zero) = energy_lz(&jac_decode(f, a, c, 0.0));
        assert!(zero.abs() <= 16.0 * EPS, "L = 0 has L_z = {zero}");
    }
}

#[test]
fn jacobi_ac_signed_l() {
    check_signed_l(JFault::None);
}
negative_control!(
    jacobi_ac_signed_l,
    "L → |L|",
    expected = "has not the sign of L",
    check_signed_l(JFault::AbsL)
);

fn read_csv_rows() -> Vec<std::collections::HashMap<String, String>> {
    let text = read("fixtures/atlas/threebodyorbits_ics.csv");
    let mut lines = text.lines();
    let head: Vec<&str> = lines.next().unwrap().split(',').collect();
    lines
        .map(|l| {
            head.iter()
                .map(|h| h.to_string())
                .zip(l.split(',').map(str::to_string))
                .collect()
        })
        .collect()
}

fn check_atlas(f: JFault) {
    let mut n = 0;
    let (mut worst_coords, mut worst_state, mut worst_inv) = (0.0f64, 0.0f64, 0.0f64);
    for row in read_csv_rows() {
        let num = |k: &str| row.get(k).and_then(|s| s.parse::<f64>().ok());
        let (Some(m1), Some(m2), Some(m3)) = (num("m1"), num("m2"), num("m3")) else {
            continue;
        };
        if m1 != 1.0 || m2 != 1.0 || m3 != 1.0 {
            continue;
        }
        let get =
            |p: &str| -> Option<Vec<f64>> { (1..=3).map(|i| num(&format!("{p}{i}"))).collect() };
        let (Some(mut x), Some(y), Some(vx), Some(mut vy)) =
            (get("pub_x"), get("pub_y"), get("pub_vx"), get("pub_vy"))
        else {
            continue;
        };
        if y.iter().chain(&vx).any(|t| t.abs() > 1e-9) {
            continue;
        }
        // The outer body: the one farthest from the other two's mean.
        let outer = (0..3)
            .max_by(|&i, &j| {
                let far = |k: usize| {
                    let o: Vec<usize> = (0..3).filter(|&t| t != k).collect();
                    (x[k] - 0.5 * (x[o[0]] + x[o[1]])).abs()
                };
                far(i).partial_cmp(&far(j)).unwrap()
            })
            .unwrap();
        let inner: Vec<usize> = (0..3).filter(|&t| t != outer).collect();
        let mean = 0.5 * (x[inner[0]] + x[inner[1]]);
        if x[outer] > mean && f != JFault::NoReflect {
            for t in 0..3 {
                x[t] = -x[t];
                vy[t] = -vy[t];
            }
        }
        // Paper body 1 is the inner right, 2 the inner left, 3 the outer.
        let (p1, p2) = if x[inner[0]] > x[inner[1]] {
            (inner[0], inner[1])
        } else {
            (inner[1], inner[0])
        };
        let p3 = outer;
        let b_raw = (x[p1] + x[p2] - 2.0 * x[p3]) / 6f64.sqrt();
        if b_raw <= 0.0 {
            // Only the no-reflect control gets here: the paper's `b > 0` has no such start.
            panic!("the atlas start has b = {b_raw} <= 0: misses the plane");
        }
        let s = 1.0 / b_raw;
        let a = s * (x[p1] - x[p2]) / 2f64.sqrt();
        let c = s.powf(-0.5) * (vy[p1] - vy[p2]) / 2f64.sqrt();
        let d = s.powf(-0.5) * (vy[p1] + vy[p2] - 2.0 * vy[p3]) / 6f64.sqrt();
        let l = a * c + d;
        // The same start as a state at masses ⅓ and `G = 1`, built without the Jacobi blocks: our body 0 is the
        // paper's 2, body 1 its 1, body 2 its 3; momenta scale by κ^{3/2} with κ = ⅓.
        let kap = 3f64.powf(-1.5);
        let order = [p2, p1, p3];
        let mean_x = (x[0] + x[1] + x[2]) / 3.0;
        let ic = Ic {
            m: [1.0 / 3.0; 3],
            r: order.map(|i| [x[i] - mean_x, 0.0]),
            p: order.map(|i| [0.0, kap * vy[i]]),
        };
        let want = canon::canonicalise(&ic).ic;
        let [ga, gc, gl] = jacobi_ac::coords_of(&ic);
        for (g, w) in [ga, gc, gl].iter().zip([a, c, l]) {
            worst_coords = worst_coords.max((g - w).abs() / w.abs().max(1.0));
        }
        let got = jac_ic(a, c, l);
        let flat_miss = flat(&got)
            .iter()
            .zip(flat(&want))
            .map(|(g, w)| (g - w).abs() / w.abs().max(1.0))
            .fold(0.0, f64::max);
        worst_state = worst_state.max(flat_miss);
        // The start's own `E` and `L` at unit masses and `G = 1`, from its Cartesian numbers: the dimensionless
        // `L²|E|/M⁵`, M = 3. (The CSV's `E_recomp`, `L_recomp` are of the refined start, 5·10⁻⁶ away.)
        let pair = |i: usize, j: usize| (x[i] - x[j]).abs();
        let e_raw = 0.5 * (vy[0] * vy[0] + vy[1] * vy[1] + vy[2] * vy[2])
            - (1.0 / pair(0, 1) + 1.0 / pair(0, 2) + 1.0 / pair(1, 2));
        let l_raw: f64 = (0..3).map(|i| (x[i] - mean_x) * vy[i]).sum();
        let (e, lzc) = energy_lz(&got);
        let want_inv = l_raw * l_raw * e_raw.abs() / 243.0;
        worst_inv = worst_inv.max((((lzc * lzc * e.abs()) - want_inv) / want_inv).abs());
        n += 1;
    }
    println!(
        "jacobi_ac_atlas_cross_check: {n} starts, worst coords {worst_coords:.2e}, state {worst_state:.2e}, L²|E| {worst_inv:.2e}"
    );
    assert!(n >= 20, "only {n} collinear starts were read");
    assert!(
        worst_coords <= 1e-8 && worst_state <= 1e-8 && worst_inv <= 1e-8,
        "an atlas start misses the plane: coords {worst_coords}, state {worst_state}, invariant {worst_inv}"
    );
}

#[test]
fn jacobi_ac_atlas_cross_check() {
    check_atlas(JFault::None);
}
negative_control!(
    jacobi_ac_atlas_cross_check,
    "no reflection of the starts whose outer body is on the right",
    expected = "misses the plane",
    check_atlas(JFault::NoReflect)
);

fn check_hidden(f: JFault) {
    let chart = jac(0.4, 0.3, -1.5);
    let hidden = (0..8).filter(|&k| chart.hidden(k)).collect::<Vec<_>>();
    assert_eq!(
        hidden,
        vec![2],
        "the hidden coordinates are {hidden:?}, not [2]"
    );
    let target = if f == JFault::TiltOnC { 3 } else { 2 };
    let shift = Shift::one(target, 0.25);
    let got = chart
        .decode_shifted::<Defaults, f64>(0.5, 0.5, &shift, &LinkParams::DEFAULT)
        .ic;
    let want = jac(0.65, 0.3, -1.5).decode::<Defaults, f64>(0.5, 0.5).ic;
    assert_eq!(flat(&got), flat(&want), "the tilt is not a shift of L");
    let sliced = chart.sliced(2, 0.65).unwrap();
    assert_eq!(sliced.l, 0.65);
    assert!(chart.sliced(3, 0.65).is_none());
}

#[test]
fn jacobi_ac_hidden_l() {
    check_hidden(JFault::None);
}
negative_control!(
    jacobi_ac_hidden_l,
    "the offset on another coordinate",
    expected = "the tilt is not a shift of L",
    check_hidden(JFault::TiltOnC)
);

/// `validate` accepts `a > 0`; the control reads a ≤ 0 as accepted too.
fn check_jacobi_validate(nonpositive_ok: bool) {
    for (a, ok) in [
        (0.2, true),
        (1.7, true),
        (0.0, nonpositive_ok),
        (-0.5, nonpositive_ok),
    ] {
        let v = jac(0.9, a, -1.0).validate(0.5, 0.5);
        assert_eq!(v == ValidationResult::Valid, ok, "a = {a}");
    }
}

#[test]
fn jacobi_ac_validate() {
    check_jacobi_validate(false);
}

negative_control!(
    jacobi_ac_validate,
    "a ≤ 0 read as valid",
    expected = "a = 0",
    check_jacobi_validate(true)
);

// ── The Mikkola–Hietarinta collinear chart (`kernel::chart::mikkola_hietarinta`) ─────────────────────────────────────
//
// Criteria, written before their first run; `TOL` is this file's 256 ε.
//
// - `mh_chart_eqs_5_6`: at `R ∈ {0.3, 1.3, 2.3}` and `θ ∈ {20°, 70°, 90°, 160°}`, equal masses, the decode equals the state
//   built from the paper's own equations (Mikkola & Hietarinta 1989, pp. 2–3, eqs. 2, 5 and 6: unit masses, `x₁ = −R`,
//   `x₀ = 0`, `x₂ = R`, `T = 2.5/R − 1`, `q̇₁ = 2√T cos(θ − π/3)`, `q̇₂ = 2√T cos(θ + π/3)`, centre-of-mass velocity zero),
//   relabelled (their bodies 1, 2, 0 are this chart's 0, 1, 2), the masses brought to `Σ = 1` and `C` applied: each of the
//   15 floats within `TOL·ε·max(1, |want|)`. Control: their `q̇₁` and `q̇₂` exchanged.
// - `mh_chart_virial`: the decoded state's `T/|U|` is `1 − R/2.5` within `64 ε`, every `y` is exactly 0 and `L_z = 0`.
//   Control: `R_MAX` read as 2.
// - `mh_chart_landmarks`: at `θ = 0` and `π` the middle body's momentum is exactly 0 and the outer two are opposite and
//   outward (`0`) or inward (`π`), the homothetic Euler motion; at `θ = π/2` `ρ̇ = 0`: `p₀ = p₁ = −p₂/2`; at `R = 5/2` every
//   momentum is 0, each within `64 ε·max|p|`. Control: `θ` moved by 0.01 rad.
// - `mh_chart_round_trip`: `coordinates(decode_at(R, θ)) = (R, θ)` at f64 within `64 ε·max(1, |x|)` and at f32 within
//   `256 ε₃₂·max(1, |x|)`, `θ` taken modulo `2π`, on 8 × 12 points of `R ∈ (0, 5/2)`, `θ ∈ (−π, π]`; a state off the chart
//   (a third-body plane point off `(0, 0)`, or a momentum with a `y` part) has no coordinates. Control: the two axes
//   transposed.
// - `mh_chart_domain`: `R ≤ 5/2` is valid and `R > 5/2` rejected, where `T` would be imaginary. Control: the validity
//   read with `R_MAX = 3`.

use kernel::chart::mikkola_hietarinta::{coordinates, decode_at as mh_decode};
use kernel::chart::MikkolaHietarinta;

const MH_RS: [f64; 3] = [0.3, 1.3, 2.3];
const MH_DEG: [f64; 4] = [20.0, 70.0, 90.0, 160.0];

/// The chart whose single pixel is `(R, θ)`, equal masses.
fn mh_at(r: f64, theta: f64) -> MikkolaHietarinta<f64> {
    let t = 1.0 / 3.0;
    MikkolaHietarinta {
        m: [t, t, t],
        centre: [r, theta],
        half: [0.0, 0.0],
    }
}

fn mh_state(r: f64, theta: f64) -> Ic<f64> {
    mh_at(r, theta).decode::<Defaults, f64>(0.5, 0.5).ic
}

/// The paper's state, `q̇₁` and `q̇₂` from eq. 6 (`swap` exchanges them), relabelled onto this chart's bodies and
/// canonicalised. The masses are `1/3` each, so a velocity scales by `√(1/3)` and a unit-mass momentum by `(1/3)^{3/2}`.
fn mh_paper(r: f64, theta: f64, swap: bool) -> Ic<f64> {
    use std::f64::consts::FRAC_PI_3;
    let t = 2.5 / r - 1.0;
    let (mut q1, mut q2) = (
        2.0 * t.sqrt() * (theta - FRAC_PI_3).cos(),
        2.0 * t.sqrt() * (theta + FRAC_PI_3).cos(),
    );
    if swap {
        std::mem::swap(&mut q1, &mut q2);
    }
    // Their bodies 1, 0, 2 left to right, velocities of zero total.
    let v1 = -(2.0 * q1 + q2) / 3.0;
    let v0 = (q1 - q2) / 3.0;
    let v2 = (q1 + 2.0 * q2) / 3.0;
    let kappa = 1.0 / 3.0;
    let mom = |v: f64| [kappa * f64::sqrt(kappa) * v, 0.0];
    let ic = Ic {
        m: [kappa; 3],
        r: [[-r, 0.0], [r, 0.0], [0.0, 0.0]],
        p: [mom(v1), mom(v2), mom(v0)],
    };
    canon::canonicalise(&ic).ic
}

fn check_mh_paper(swap: bool) {
    let mut worst = 0.0f64;
    for r in MH_RS {
        for d in MH_DEG {
            let th = d.to_radians();
            worst = worst.max(miss(&mh_state(r, th), &mh_paper(r, th, swap)));
        }
    }
    println!("mh_chart_eqs_5_6: worst miss {worst:.3} of the {TOL}ε budget");
    assert!(
        worst <= 1.0,
        "the decode misses the paper's eq. 6 state: {worst}"
    );
}

#[test]
fn mh_chart_eqs_5_6() {
    check_mh_paper(false);
}
negative_control!(
    mh_chart_eqs_5_6,
    "q̇₁ and q̇₂ exchanged",
    expected = "misses the paper's eq. 6 state",
    check_mh_paper(true)
);

fn mh_kinetic(ic: &Ic<f64>) -> f64 {
    (0..3)
        .map(|i| (ic.p[i][0].powi(2) + ic.p[i][1].powi(2)) / (2.0 * ic.m[i]))
        .sum()
}

fn mh_potential(ic: &Ic<f64>) -> f64 {
    let d = |i: usize, j: usize| (ic.r[i][0] - ic.r[j][0]).hypot(ic.r[i][1] - ic.r[j][1]);
    ic.m[0] * ic.m[1] / d(0, 1) + ic.m[0] * ic.m[2] / d(0, 2) + ic.m[1] * ic.m[2] / d(1, 2)
}

fn check_mh_virial(r_max: f64) {
    let mut worst = 0.0f64;
    for r in MH_RS {
        for d in MH_DEG {
            let ic = mh_state(r, d.to_radians());
            let k = mh_kinetic(&ic) / mh_potential(&ic);
            worst = worst.max((k - (1.0 - r / r_max)).abs() / EPS);
            assert!(
                ic.r.iter().chain(&ic.p).all(|v| v[1] == 0.0),
                "a y component is not 0 at R = {r}, θ = {d}°"
            );
            assert!(lz(&ic) == 0.0, "L_z is not 0 at R = {r}, θ = {d}°");
        }
    }
    println!("mh_chart_virial: worst |T/|U| − (1 − R/R_MAX)| = {worst:.2} ε (limit 64)");
    assert!(worst <= 64.0, "T/|U| is not 1 − R/R_MAX: {worst} ε");
}

#[test]
fn mh_chart_virial() {
    check_mh_virial(2.5);
}
negative_control!(
    mh_chart_virial,
    "R_MAX read as 2",
    expected = "T/|U| is not 1 − R/R_MAX",
    check_mh_virial(2.0)
);

fn check_mh_landmarks(shift: f64) {
    let big = |ic: &Ic<f64>| ic.p.iter().flatten().fold(0.0f64, |a, x| a.max(x.abs()));
    let r = 1.3;
    for (theta, sign) in [(0.0, 1.0), (std::f64::consts::PI, -1.0)] {
        let ic = mh_state(r, theta + shift);
        let b = big(&ic);
        assert!(
            ic.p[2][0].abs() <= 64.0 * EPS * b && (ic.p[0][0] + ic.p[1][0]).abs() <= 64.0 * EPS * b,
            "the Euler motion at θ = {theta} is not homothetic: p = {:?}",
            ic.p
        );
        assert!(
            sign * ic.p[1][0] > 0.0 && sign * ic.p[0][0] < 0.0,
            "the Euler motion at θ = {theta} does not go {}",
            if sign > 0.0 { "outward" } else { "inward" }
        );
    }
    let ic = mh_state(r, std::f64::consts::FRAC_PI_2 + shift);
    let b = big(&ic);
    assert!(
        (ic.p[0][0] - ic.p[1][0]).abs() <= 64.0 * EPS * b
            && (ic.p[2][0] + 2.0 * ic.p[0][0]).abs() <= 64.0 * EPS * b,
        "ρ̇ is not 0 at θ = π/2: p = {:?}",
        ic.p
    );
    let rest = mh_state(2.5, 1.0 + shift);
    assert!(
        rest.p.iter().flatten().all(|x| x.abs() <= 64.0 * EPS),
        "the start at R = 5/2 is not at rest"
    );
}

#[test]
fn mh_chart_landmarks() {
    check_mh_landmarks(0.0);
}
negative_control!(
    mh_chart_landmarks,
    "θ moved by 0.01 rad",
    expected = "is not",
    check_mh_landmarks(0.01)
);

/// `(R, θ)` read back through `coordinates` from the decode at f64 and at f32; `transposed` reads the pair as `(θ, R)`.
fn check_mh_round_trip(transposed: bool) {
    use std::f64::consts::PI;
    let (mut w64, mut w32) = (0.0f64, 0.0f64);
    let wrap = |x: f64| (x + PI).rem_euclid(2.0 * PI) - PI;
    for i in 0..8 {
        for j in 0..12 {
            let r = 2.5 * (i as f64 + 0.5) / 8.0;
            let th = -PI + 2.0 * PI * (j as f64 + 1.0) / 12.0;
            let want = if transposed { [th, r] } else { [r, th] };
            let got = coordinates(&mh_state(r, th), 1e-9).expect("a chart state has coordinates");
            let scale = [want[0].abs().max(1.0), want[1].abs().max(1.0)];
            w64 = w64
                .max((got[0] - want[0]).abs() / (EPS * scale[0]))
                .max(wrap(got[1] - want[1]).abs() / (EPS * scale[1]));
            let t = 1.0f32 / 3.0;
            let d32 = mh_decode::<f32>(&mass::from_masses([t, t, t]), r as f32, th as f32);
            let got32 = coordinates(&d32.ic, 1e-4).expect("a chart state has coordinates at f32");
            let e32 = f64::from(f32::EPSILON);
            w32 = w32
                .max((f64::from(got32[0]) - f64::from(want[0] as f32)).abs() / (e32 * scale[0]))
                .max(
                    wrap(f64::from(got32[1]) - f64::from(want[1] as f32)).abs() / (e32 * scale[1]),
                );
        }
    }
    println!("mh_chart_round_trip: worst {w64:.2} ε (64) at f64, {w32:.2} ε (256) at f32");
    assert!(
        w64 <= 64.0 && w32 <= 256.0,
        "the round trip misses: {w64} ε at f64, {w32} ε at f32"
    );
    // Off the chart: a plane point off (0, 0), and a momentum with a y part.
    let m = equal();
    let off = decode(&at(&m, [0.3, 0.0, 0.2, 0.0], 0.2, 0.0)).ic;
    assert!(coordinates(&off, 1e-9).is_none(), "ξ ≠ 0 has coordinates");
    let up = decode(&at(&m, [0.3, 0.1, 0.2, 0.0], 0.0, 0.0)).ic;
    assert!(
        coordinates(&up, 1e-9).is_none(),
        "a y momentum has coordinates"
    );
}

#[test]
fn mh_chart_round_trip() {
    check_mh_round_trip(false);
}
negative_control!(
    mh_chart_round_trip,
    "the two axes transposed",
    expected = "the round trip misses",
    check_mh_round_trip(true)
);

fn check_mh_domain(r_max: f64) {
    for (r, want) in [(0.0, true), (1.0, true), (2.5, true), (2.6, false)] {
        let c = mh_at(r, 1.0);
        let valid = c.validate(0.5, 0.5) == ValidationResult::Valid;
        let read = r <= r_max;
        assert!(
            valid == want && read == want,
            "R = {r}: the chart says valid = {valid}, the domain's R_MAX = {r_max} says {read}, want {want}"
        );
    }
}

#[test]
fn mh_chart_domain() {
    check_mh_domain(2.5);
}
negative_control!(
    mh_chart_domain,
    "the validity read with R_MAX = 3",
    expected = "the domain's R_MAX",
    check_mh_domain(3.0)
);
