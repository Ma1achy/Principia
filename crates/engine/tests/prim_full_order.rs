//! The rows of the full order's table (design § 3.2) that `prim_round_trip` does not read: Tanikawa–Mikkola's
//! `L_com = 0`, the three overlays, and Routh's `γ` branch. CPU, f64.
//!
//! **Criteria, written before the first run.**
//! - `L_com = 0`: 40 random triples (masses in `[0.05, 1]`, positions in `[−1, 1]²`, `(α₂, β₁)` in `[−1, 1]²`), the state
//!   built by the `α₂` row's inverse and then the `β₁` row's. `L_com = Σ mᵢ Rᵢ × Vᵢ`, `Rᵢ` from the mass-weighted
//!   centre, from `ic.p/ic.m` and written here, not read from the module, is within `64·eps·Σ mᵢ|Rᵢ||Vᵢ|`. The total
//!   momentum is within the same scale of zero (the boost). Both coefficients read back within `64·eps·max(1, |x|)`.
//!   Controls: the same family built with `R` from the centroid, and the right state read with an unweighted sum,
//!   both have `|L_com|` above `1e-4·Σ mᵢ|Rᵢ||Vᵢ|` somewhere in the sample.
//! - Overlays on 12 decodes of `prim_round_trip`'s draws, each against its own independent reading within
//!   `64·eps·max(1, |x|)`: `b` from the relative velocity, the tidal ratio from the distance of body 2 by Apollonius'
//!   theorem, `R_H` from the sorted sides. Controls: the tidal ratio squared, `b` from the whole kinetic energy.
//! - Routh's `γ`: from a state on the lower branch (`m₂/M = 0.6`, `m₀ = m₁`) and one on the upper (`m₂/M = 0.1`), the
//!   inverse at `γ·(1 ± 0.02)` keeps `m₂` within 0.05 of where it was, `γ` back within `64·eps`, `m₁/m₀` held. Control:
//!   the lower root always, which jumps the upper state to the other branch.

use engine::chart_authoring::registry::Registry;
use kernel::decode::{decode, Ic, Latent as Controls};
use kernel::generated::links::Defaults;
use validation::negative_control;

type V = [f64; 2];

fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn cross(a: V, b: V) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn len(a: V) -> f64 {
    dot(a, a).sqrt()
}

struct Lcg(u64);

impl Lcg {
    fn next(&mut self, lo: f64, hi: f64) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        lo + (hi - lo) * ((self.0 >> 11) as f64 / (1u64 << 53) as f64)
    }
}

fn row(name: &str) -> engine::chart_authoring::registry::Row {
    *Registry::standard().row(name).expect("row")
}

fn call(name: &str, ic: &Ic<f64>, x: f64) -> Ic<f64> {
    (row(name).invert.expect("inverse"))(ic, x).expect("a state")
}

/// Where the `Rᵢ` are measured from.
#[derive(Clone, Copy)]
#[cfg_attr(not(feature = "controls"), allow(dead_code))]
enum Centre {
    /// The mass-weighted centre: the true centre of mass.
    Mass,
    /// The unweighted mean of the positions.
    Centroid,
}

fn centre_of(ic: &Ic<f64>, c: Centre) -> V {
    let w = |i: usize| match c {
        Centre::Mass => ic.m[i],
        Centre::Centroid => 1.0,
    };
    let s: f64 = (0..3).map(w).sum();
    [
        (0..3).map(|i| w(i) * ic.r[i][0]).sum::<f64>() / s,
        (0..3).map(|i| w(i) * ic.r[i][1]).sum::<f64>() / s,
    ]
}

/// The family `V₁ = −2αR₁ + βR₂`, `V₂ = αR₁ − 2βR₂`, `V₃ = −V₁ − V₂`, `R` from `c`, the total momentum removed.
#[cfg_attr(not(feature = "controls"), allow(dead_code))]
fn family(ic: &Ic<f64>, alpha: f64, beta: f64, c: Centre) -> Ic<f64> {
    let o = centre_of(ic, c);
    let r: Vec<V> = (0..3)
        .map(|i| [ic.r[i][0] - o[0], ic.r[i][1] - o[1]])
        .collect();
    let w1 = [
        -2.0 * alpha * r[0][0] + beta * r[1][0],
        -2.0 * alpha * r[0][1] + beta * r[1][1],
    ];
    let w2 = [
        alpha * r[0][0] - 2.0 * beta * r[1][0],
        alpha * r[0][1] - 2.0 * beta * r[1][1],
    ];
    let w = [w1, w2, [-w1[0] - w2[0], -w1[1] - w2[1]]];
    let m: f64 = ic.m.iter().sum();
    let boost = [
        (0..3).map(|i| ic.m[i] * w[i][0]).sum::<f64>() / m,
        (0..3).map(|i| ic.m[i] * w[i][1]).sum::<f64>() / m,
    ];
    let mut out = *ic;
    for (i, wi) in w.iter().enumerate() {
        out.p[i] = [ic.m[i] * (wi[0] - boost[0]), ic.m[i] * (wi[1] - boost[1])];
    }
    out
}

/// `L_com` of `ic`, `Rᵢ` from the mass-weighted centre, its weight each body's `mᵢ` (or 1 for the unweighted control),
/// and the scale `Σ wᵢ|Rᵢ||Vᵢ|` it is charged against.
fn l_com(ic: &Ic<f64>, weighted: bool) -> (f64, f64) {
    let o = centre_of(ic, Centre::Mass);
    let (mut l, mut scale) = (0.0, 0.0);
    for i in 0..3 {
        let w = if weighted { ic.m[i] } else { 1.0 };
        let r = [ic.r[i][0] - o[0], ic.r[i][1] - o[1]];
        let v = [ic.p[i][0] / ic.m[i], ic.p[i][1] / ic.m[i]];
        l += w * cross(r, v);
        scale += w * len(r) * len(v);
    }
    (l, scale)
}

#[cfg_attr(not(feature = "controls"), allow(dead_code))]
enum Build {
    /// The rows' own inverses.
    Rows,
    /// The family with `R` from the centroid.
    Centroid,
}

fn check_l_com(build: Build, weighted: bool) {
    let mut g = Lcg(41);
    let (mut worst, mut worst_p) = (0.0f64, 0.0f64);
    for _ in 0..40 {
        let m = [g.next(0.05, 1.0), g.next(0.05, 1.0), g.next(0.05, 1.0)];
        let r = [0, 1, 2].map(|_| [g.next(-1.0, 1.0), g.next(-1.0, 1.0)]);
        let (a, b) = (g.next(-1.0, 1.0), g.next(-1.0, 1.0));
        let ic = Ic {
            m,
            r,
            p: [[0.0; 2]; 3],
        };
        let out = match build {
            Build::Rows => call("β₁", &call("α₂", &ic, a), b),
            Build::Centroid => family(&ic, a, b, Centre::Centroid),
        };
        let (l, scale) = l_com(&out, weighted);
        let tol = 64.0 * f64::EPSILON * scale;
        worst = worst.max(l.abs() / scale);
        let sum_p = [
            out.p[0][0] + out.p[1][0] + out.p[2][0],
            out.p[0][1] + out.p[1][1] + out.p[2][1],
        ];
        worst_p = worst_p.max(len(sum_p) / scale);
        assert!(
            l.abs() <= tol,
            "L_com not zero: {l:e} against {tol:e} at masses {m:?}"
        );
        assert!(
            len(sum_p) <= tol,
            "total momentum not zero: {:e} against {tol:e}",
            len(sum_p)
        );
        if matches!(build, Build::Rows) {
            for (name, x) in [("α₂", a), ("β₁", b)] {
                let got = (row(name).forward.unwrap())(&out);
                assert!(
                    (got - x).abs() <= 64.0 * f64::EPSILON * x.abs().max(1.0),
                    "{name} reads back {got} for {x}"
                );
            }
        }
    }
    println!("prim_tm_l_com: worst |L_com|/scale {worst:.2e}, worst |Σp|/scale {worst_p:.2e}");
}

#[test]
fn prim_tm_l_com() {
    check_l_com(Build::Rows, true);
}

negative_control!(
    prim_tm_l_com,
    "R from the centroid: the mass-weighted L_com is not zero",
    expected = "L_com not zero",
    check_l_com(Build::Centroid, true)
);

#[cfg(feature = "controls")]
mod prim_tm_l_com_weighted {
    use super::*;

    negative_control!(
        prim_tm_l_com,
        "an unweighted sum of R × V: not zero for the true family",
        expected = "L_com not zero",
        check_l_com(Build::Rows, false)
    );
}

// ── Overlays ─────────────────────────────────────────────────────────────────────────────────────────────────────

fn decoded(z: [f64; 8]) -> Ic<f64> {
    decode::<Defaults, f64>(&Controls::new(z)).ic
}

fn d(ic: &Ic<f64>, i: usize, j: usize) -> f64 {
    len([ic.r[i][0] - ic.r[j][0], ic.r[i][1] - ic.r[j][1]])
}

fn b_ratio(ic: &Ic<f64>, whole: bool) -> f64 {
    let v = |i: usize| [ic.p[i][0] / ic.m[i], ic.p[i][1] / ic.m[i]];
    let rel = [v(1)[0] - v(0)[0], v(1)[1] - v(0)[1]];
    let mu = ic.m[0] * ic.m[1] / (ic.m[0] + ic.m[1]);
    let k = if whole {
        (0..3)
            .map(|i| dot(ic.p[i], ic.p[i]) / (2.0 * ic.m[i]))
            .sum()
    } else {
        0.5 * mu * dot(rel, rel)
    };
    let q = k / (ic.m[0] * ic.m[1] / d(ic, 0, 1));
    q / (1.0 + q)
}

fn tidal(ic: &Ic<f64>, power: i32) -> f64 {
    let [m0, m1, m2] = ic.m;
    let s = m0 + m1;
    // Apollonius: the squared distance of body 2 from the pair's centre of mass.
    let d_out = ((m0 * d(ic, 2, 0).powi(2) + m1 * d(ic, 2, 1).powi(2)) / s
        - m0 * m1 * d(ic, 0, 1).powi(2) / (s * s))
        .sqrt();
    2.0 * m2 / s * (d(ic, 0, 1) / d_out).powi(power)
}

fn homology(ic: &Ic<f64>) -> f64 {
    let mut s = [d(ic, 0, 1), d(ic, 1, 2), d(ic, 0, 2)];
    s.sort_by(f64::total_cmp);
    s[0] / s[2]
}

fn check_overlays(b_whole: bool, tidal_power: i32) {
    let mut g = Lcg(23);
    let mut worst = 0.0f64;
    for _ in 0..12 {
        let z: [f64; 8] = std::array::from_fn(|_| g.next(-1.2, 1.2));
        let ic = decoded(z);
        for (name, want) in [
            ("binding ratio b", b_ratio(&ic, b_whole)),
            ("tidal ratio", tidal(&ic, tidal_power)),
            ("homology radius R_H", homology(&ic)),
        ] {
            let got = (row(name).forward.expect("forward"))(&ic);
            let tol = 64.0 * f64::EPSILON * want.abs().max(1.0);
            worst = worst.max((got - want).abs() / (f64::EPSILON * want.abs().max(1.0)));
            assert!(
                (got - want).abs() <= tol,
                "{name}: overlay misreads: {got} against {want}"
            );
        }
    }
    println!("prim_overlays_full_order: worst miss {worst:.2} eps");
}

#[test]
fn prim_full_order_overlays() {
    check_overlays(false, 3);
}

negative_control!(
    prim_full_order_overlays,
    "the tidal ratio squared and b from the whole kinetic energy are accepted",
    expected = "overlay misreads",
    check_overlays(true, 2)
);

// ── Routh's γ ────────────────────────────────────────────────────────────────────────────────────────────────────

fn masses_state(m: [f64; 3]) -> Ic<f64> {
    let r = Registry::standard();
    let seed = decoded([0.1; 8]);
    (r.row("m₁/m₀").unwrap().invert.unwrap())(&seed, m[1] / m[0])
        .and_then(|ic| (r.row("m₂/m₀").unwrap().invert.unwrap())(&ic, m[2] / m[0]))
        .expect("masses in the link's range")
}

fn gamma(m: [f64; 3]) -> f64 {
    let s: f64 = m.iter().sum();
    (m[0] * m[1] + m[0] * m[2] + m[1] * m[2]) / (s * s)
}

fn check_routh(lower_only: bool) {
    let f = row("Routh γ");
    let inv = f.invert.unwrap();
    for m in [[0.2, 0.2, 0.6], [0.45, 0.45, 0.1]] {
        let ic = masses_state(m);
        let g0 = (f.forward.unwrap())(&ic);
        assert!((g0 - gamma(ic.m)).abs() < 64.0 * f64::EPSILON);
        for k in [0.98, 1.02] {
            let x = g0 * k;
            let out = if lower_only {
                // The control: the lower root whatever the state's branch.
                let q = ic.m[1] / ic.m[0];
                let c = q / ((1.0 + q) * (1.0 + q));
                let s = (1.0 - (1.0 - 4.0 * (1.0 - c) * x).sqrt()) / (2.0 * (1.0 - c));
                let m0 = s / (1.0 + q);
                let mut o = ic;
                o.m = [m0, q * m0, 1.0 - s];
                Some(o)
            } else {
                inv(&ic, x)
            }
            .expect("a state");
            let m2_before = ic.m[2] / ic.m.iter().sum::<f64>();
            let m2_after = out.m[2] / out.m.iter().sum::<f64>();
            assert!(
                (m2_after - m2_before).abs() < 0.05,
                "Routh γ jumps branch: m₂/M {m2_before} to {m2_after}"
            );
            assert!(
                (gamma(out.m) - x).abs() <= 64.0 * f64::EPSILON,
                "γ reads back {} for {x}",
                gamma(out.m)
            );
            assert!(
                (out.m[1] / out.m[0] - ic.m[1] / ic.m[0]).abs() <= 64.0 * f64::EPSILON,
                "m₁/m₀ not held"
            );
        }
    }
}

#[test]
fn prim_routh_branch() {
    check_routh(false);
}

negative_control!(
    prim_routh_branch,
    "the lower root always: the upper state jumps branch",
    expected = "Routh γ jumps branch",
    check_routh(true)
);
