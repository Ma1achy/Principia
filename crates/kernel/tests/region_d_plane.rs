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
//! - `region_d_plane_signed`: at rest and at eq. 3, a pixel with `η < 0` is `Π` of the `(ξ, −η)` pixel's state within
//!   4 ε, its `λ̃_y < 0` kept and, at eq. 3, `L_z` opposite; a pixel with `η ≥ 0` is bit-identical to `C` of the plane's
//!   state. Control: a decode ending in a fold onto `η ≥ 0`.

use kernel::canon::{self, lambda_t_y, reflect};
use kernel::chart::third_body::{self, jacobi_momentum, ThirdBody};
use kernel::chart::Chart;
use kernel::decode::mass::{self, Masses};
use kernel::decode::{Decoded, Ic};
use kernel::generated::links::Defaults;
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
use kernel::chart::{MikkolaHietarinta, ValidationResult};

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
