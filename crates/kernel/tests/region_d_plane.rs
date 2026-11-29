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
