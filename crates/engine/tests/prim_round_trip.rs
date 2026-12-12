//! The 6 Nov primitives that are algebra on a state (design § 3.1, § 12 `prim_round_trip`), on the CPU.
//!
//! **Criteria, written before the first run.**
//! - `forward(inverse(x)) = x` on 12 decodes (`z` drawn as in `registry.rs`, seed 23), two targets each,
//!   `x₀ + 0.03·s` and `x₀ − 0.01·s`, `s = max(|x₀|, 0.05)`. At f64 the state is the f64 decode; at f32 it is the f32
//!   decode read as f64, and the inverse's result is rounded to f32 (positions and momenta) before the forward is read
//!   back: the miss is the storage rounding the f32 chart would see.
//! - Tolerance per sample: `64·eps·max(1, |x|, mag)`, `eps` the format's, `mag` the row's sum of absolute terms (the
//!   backward-error scale: `Σ|r||p|` for `h`, the Saari parts and `L_ρ`; `K` for `K_shape`; `L²·(K + |U|)` for `L²E`),
//!   so a cancellation is charged to its terms and not to the result. An angle's miss is wrapped.
//! - The row's `Holds`, read back from the state, within `256·eps·max(1, |held|)`.
//! - Every row of the module has a case; a row with no case fails by name.
//! - Controls: the target off by `1e-3·max(1, |x|)` fires on every row; an inverse started from a state moved by 0.02
//!   in every control breaks the read-back of the `Holds` on every row; test-local wrong inverses (`K_ρ` scaling both
//!   Jacobi vectors, `L_ρ` moving `p_λ`, `v₀` moving `p_λ`) are caught by the read-back.
//! - The rows of § 3.2 (`α₂`, `β₁`, `Z`, `σ`) follow the same rule with the scale at 1: `64·eps·max(1, |x|)`. Their `Holds`:
//!   the other coefficient (positions and masses read back as for any momentum row), and for the focal pair the other
//!   focal coordinate, the side of the bisector and the orientation.
//! - Sums: `K_ρ + K_λ = K`, `L_ρ + L_λ = L_z`, `K_dil + K_rot + K_shape = K`, each within `64·eps64·max(1, K)`.

use engine::chart_authoring::registry::{primitive_rows, Registry, Row};
use kernel::chazy::{chazy_qk, kepler, ma_stable, Playhead};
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
fn unit(a: V) -> [f64; 2] {
    let n = len(a);
    [a[0] / n, a[1] / n]
}
fn perp(a: V) -> V {
    [-a[1], a[0]]
}

fn draws(n: usize, seed: u64) -> Vec<[f64; 8]> {
    let mut s = seed;
    let mut next = || {
        s = s
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((s >> 11) as f64 / (1u64 << 53) as f64) * 2.4 - 1.2
    };
    (0..n).map(|_| std::array::from_fn(|_| next())).collect()
}

fn decoded64(z: [f64; 8]) -> Ic<f64> {
    decode::<Defaults, f64>(&Controls::new(z)).ic
}

/// The f32 decode of `z`, read as f64.
fn decoded32(z: [f64; 8]) -> Ic<f64> {
    let d = decode::<Defaults, f32>(&Controls::new(z.map(|x| x as f32))).ic;
    Ic {
        m: d.m.map(f64::from),
        r: d.r.map(|v| v.map(f64::from)),
        p: d.p.map(|v| v.map(f64::from)),
    }
}

/// `ic` rounded to f32 storage.
fn round32(ic: &Ic<f64>) -> Ic<f64> {
    let f = |x: f64| f64::from(x as f32);
    Ic {
        m: ic.m.map(f),
        r: ic.r.map(|v| v.map(f)),
        p: ic.p.map(|v| v.map(f)),
    }
}

// ── The oracle: the quantities, written here independently of the module ──────────────────────────────────────────

fn jac(ic: &Ic<f64>) -> (V, V, V, V) {
    let [m0, m1, _] = ic.m;
    let s = m0 + m1;
    let rho = [ic.r[1][0] - ic.r[0][0], ic.r[1][1] - ic.r[0][1]];
    let c01 = [
        (m0 * ic.r[0][0] + m1 * ic.r[1][0]) / s,
        (m0 * ic.r[0][1] + m1 * ic.r[1][1]) / s,
    ];
    let lam = [ic.r[2][0] - c01[0], ic.r[2][1] - c01[1]];
    let p_rho = [
        (m0 * ic.p[1][0] - m1 * ic.p[0][0]) / s,
        (m0 * ic.p[1][1] - m1 * ic.p[0][1]) / s,
    ];
    (rho, lam, p_rho, ic.p[2])
}

/// `ρ̂` and the mass-weighted momentum block along it, `(p_ρ·ρ̂/√μ_ρ, p_λ·ρ̂/√μ_λ)`.
fn mh_block(ic: &Ic<f64>) -> (V, f64, f64) {
    let (rho, _, p_rho, p_lam) = jac(ic);
    let [m0, m1, m2] = ic.m;
    let (mu_rho, mu_lam) = (m0 * m1 / (m0 + m1), m2 * (m0 + m1) / (m0 + m1 + m2));
    let u = unit(rho);
    (
        u,
        dot(p_rho, u) / mu_rho.sqrt(),
        dot(p_lam, u) / mu_lam.sqrt(),
    )
}

fn inertia(ic: &Ic<f64>) -> f64 {
    (0..3).map(|i| ic.m[i] * dot(ic.r[i], ic.r[i])).sum()
}
fn kin(ic: &Ic<f64>) -> f64 {
    (0..3)
        .map(|i| dot(ic.p[i], ic.p[i]) / (2.0 * ic.m[i]))
        .sum()
}
fn pot(ic: &Ic<f64>) -> f64 {
    let d = |i: usize, j: usize| len([ic.r[i][0] - ic.r[j][0], ic.r[i][1] - ic.r[j][1]]);
    -(ic.m[0] * ic.m[1] / d(0, 1) + ic.m[0] * ic.m[2] / d(0, 2) + ic.m[1] * ic.m[2] / d(1, 2))
}
fn lz(ic: &Ic<f64>) -> f64 {
    (0..3).map(|i| cross(ic.r[i], ic.p[i])).sum()
}
fn radial(ic: &Ic<f64>) -> f64 {
    (0..3).map(|i| dot(ic.r[i], ic.p[i])).sum()
}
fn abs_terms(ic: &Ic<f64>) -> f64 {
    (0..3).map(|i| len(ic.r[i]) * len(ic.p[i])).sum()
}

/// `p`'s parts: the dilation part, the rigid part.
fn parts(ic: &Ic<f64>) -> ([V; 3], [V; 3]) {
    let i = inertia(ic);
    let (c, d) = (radial(ic) / i, lz(ic) / i);
    (
        std::array::from_fn(|k| [c * ic.m[k] * ic.r[k][0], c * ic.m[k] * ic.r[k][1]]),
        std::array::from_fn(|k| {
            let j = perp(ic.r[k]);
            [d * ic.m[k] * j[0], d * ic.m[k] * j[1]]
        }),
    )
}

/// The momenta's rest beside `p_ρ`'s part along `ρ`, mass-weighted as one unit vector: `(p_ρ⊥/√μ_ρ, p_λ/√μ_λ)`.
fn pair_rest_unit(ic: &Ic<f64>) -> Vec<f64> {
    let (rho, _, p_rho, p_lam) = jac(ic);
    let [m0, m1, m2] = ic.m;
    let (mu_rho, mu_lam) = (m0 * m1 / (m0 + m1), m2 * (m0 + m1) / (m0 + m1 + m2));
    let u = unit(rho);
    let a = dot(p_rho, u);
    let across = [p_rho[0] - a * u[0], p_rho[1] - a * u[1]];
    let v = [
        across[0] / mu_rho.sqrt(),
        across[1] / mu_rho.sqrt(),
        p_lam[0] / mu_lam.sqrt(),
        p_lam[1] / mu_lam.sqrt(),
    ];
    let n = v.iter().map(|x| x * x).sum::<f64>().sqrt();
    v.iter().map(|x| x / n).collect()
}

/// Zare & Chesley's `P₁`: `p_ρ`'s part along `ρ` over `√(2μ_ρ|U|)`.
fn zc_p1(ic: &Ic<f64>) -> f64 {
    let (rho, _, p_rho, _) = jac(ic);
    let [m0, m1, _] = ic.m;
    dot(p_rho, unit(rho)) / (2.0 * m0 * m1 / (m0 + m1) * -pot(ic)).sqrt()
}

fn flat3(v: [V; 3]) -> Vec<f64> {
    v.iter().flatten().copied().collect()
}

fn is_config(row: &str) -> bool {
    matches!(
        row,
        "γ₀" | "γ₁"
            | "γ₂"
            | "φ₁ − φ₀"
            | "φ₂ − φ₀"
            | "signed area"
            | "elongation"
            | "distance to the equilateral shape"
            | "Z"
            | "σ"
    )
}

/// The quantities a row's inverse holds, beside the masses and positions.
fn held(row: &str, ic: &Ic<f64>) -> Vec<f64> {
    let (rho, lam, p_rho, p_lam) = jac(ic);
    let (dil, rig) = parts(ic);
    let mut out: Vec<f64> = ic.m.to_vec();
    // A configuration row moves the positions; every other row holds them.
    if !is_config(row) {
        out.extend(ic.r.iter().flatten());
    }
    let rest = |k: usize| [ic.p[k][0] - rig[k][0], ic.p[k][1] - rig[k][1]];
    let rest_unit: Vec<f64> = {
        let v: Vec<f64> = (0..3).flat_map(rest).collect();
        let n = v.iter().map(|x| x * x).sum::<f64>().sqrt();
        v.iter().map(|x| x / n).collect()
    };
    let extra: Vec<f64> = match row {
        "K_ρ" => [p_lam.to_vec(), unit(p_rho).to_vec()].concat(),
        "K_λ" => [p_rho.to_vec(), unit(p_lam).to_vec()].concat(),
        "L_ρ" => [
            vec![dot(p_rho, unit(rho)[..].try_into().unwrap())],
            p_lam.to_vec(),
        ]
        .concat(),
        "L_λ" => [
            vec![dot(p_lam, unit(lam)[..].try_into().unwrap())],
            p_rho.to_vec(),
        ]
        .concat(),
        "h" | "K_dil" => {
            let mut v = vec![lz(ic)];
            v.extend((0..3).flat_map(|k| [ic.p[k][0] - dil[k][0], ic.p[k][1] - dil[k][1]]));
            v
        }
        "K_rot" => (0..3).flat_map(rest).collect(),
        "K_shape" => [flat3(dil), flat3(rig)].concat(),
        "L²E" => [vec![kin(ic) + pot(ic)], rest_unit].concat(),
        // The rigid rotation is rebuilt whole: the positions and masses are all it holds.
        "k" => vec![],
        // Each of Zare & Chesley's pair holds the other, and the rest of the momenta turns as one.
        "Q₁" => [vec![zc_p1(ic)], pair_rest_unit(ic)].concat(),
        "P₁" => [vec![kin(ic)], pair_rest_unit(ic)].concat(),
        // `R_MH` scales the momenta whole: their direction, as one vector, is held.
        "R_MH" => {
            let v = flat3([ic.p[0], ic.p[1], ic.p[2]]);
            let n = v.iter().map(|x| x * x).sum::<f64>().sqrt();
            v.iter().map(|x| x / n).collect()
        }
        // `θ_MH` turns the block along `ρ̂` at its own length: the parts across `ρ̂` and that length are held.
        "θ_MH" => {
            let (u, a, b) = mh_block(ic);
            vec![cross(u, p_rho), cross(u, p_lam), a.hypot(b)]
        }
        "L_ρ/L_z" => vec![lz(ic), dot(p_rho, unit(rho)), dot(p_lam, unit(lam))],
        "v₀" => [p_lam.to_vec(), unit(ic.p[0]).to_vec()].concat(),
        "v₁" => [p_lam.to_vec(), unit(ic.p[1]).to_vec()].concat(),
        "v₂" | "v₂/v_esc" => [p_rho.to_vec(), unit(ic.p[2]).to_vec()].concat(),
        "ψ₀" => [p_lam.to_vec(), vec![len(ic.p[0])]].concat(),
        "ψ₁" => [p_lam.to_vec(), vec![len(ic.p[1])]].concat(),
        "ψ₂" => [p_rho.to_vec(), vec![len(ic.p[2])]].concat(),
        "γ_ρ" => [vec![len(p_rho)], p_lam.to_vec()].concat(),
        "γ_λ" => [vec![len(p_lam)], p_rho.to_vec()].concat(),
        "γ₀" => vec![interior(ic, 1)],
        "γ₁" => vec![interior(ic, 2)],
        "γ₂" => vec![interior(ic, 0)],
        "φ₁ − φ₀" => vec![gaps(ic).1],
        "φ₂ − φ₀" => vec![gaps(ic).0],
        "signed area" => {
            let n = nvec(ic);
            vec![n[1].atan2(n[0])]
        }
        "elongation" => {
            let n = nvec(ic);
            vec![n[1].atan2(n[0]), n[2].signum()]
        }
        "distance to the equilateral shape" => {
            let (n, k) = (nvec(ic), equilateral(ic.m));
            let c = n[0] * k[0] + n[1] * k[1] + n[2] * k[2];
            let u: Vec<f64> = (0..3).map(|i| n[i] - c * k[i]).collect();
            let un = u.iter().map(|x| x * x).sum::<f64>().sqrt();
            u.iter().map(|x| x / un).collect()
        }
        "α₂" => vec![tm_coefficient(ic, 1)],
        "β₁" => vec![tm_coefficient(ic, 0)],
        "Z" => [vec![focal(ic).1], focal_signs(ic).to_vec()].concat(),
        "σ" => [vec![focal(ic).0], focal_signs(ic).to_vec()].concat(),
        "a_in" | "e_in" => {
            let (k, _) = orbits(ic);
            let radial = dot(rho, p_rho).signum();
            let other = if row == "a_in" { k.e } else { k.a };
            vec![
                other,
                radial,
                cross(rho, p_rho).signum(),
                p_lam[0],
                p_lam[1],
            ]
        }
        "a_out" | "e_out" => {
            let (_, k) = orbits(ic);
            let radial = dot(lam, p_lam).signum();
            let other = if row == "a_out" { k.e } else { k.a };
            vec![
                other,
                radial,
                cross(lam, p_lam).signum(),
                p_rho[0],
                p_rho[1],
            ]
        }
        other => panic!("{other}: no read-back of its Holds"),
    };
    out.extend(extra);
    // The configuration rows hold the momentum controls: the state's momenta in the canonical frame.
    if is_config(row) {
        let z = kernel::encode::encode::<Defaults, f64>(ic).z.z;
        out.extend([z[2], z[3], z[4], z[5]]);
    }
    out
}

/// The row's backward-error scale `mag`.
fn mag(row: &str, ic: &Ic<f64>) -> f64 {
    let t = abs_terms(ic);
    let i = inertia(ic);
    match row {
        "L_ρ" | "L_λ" => {
            let (rho, lam, p_rho, p_lam) = jac(ic);
            if row == "L_ρ" {
                len(rho) * len(p_rho)
            } else {
                len(lam) * len(p_lam)
            }
        }
        "h" => t * i.powf(-0.25),
        "K_dil" | "K_rot" => t * t / (2.0 * i),
        "K_shape" => kin(ic),
        "γ₀" | "γ₁" | "γ₂" => {
            1.0 / (0..3)
                .map(|i| interior(ic, i).sin())
                .fold(f64::INFINITY, f64::min)
        }
        "φ₁ − φ₀" | "φ₂ − φ₀" => {
            let (g1, _) = gaps(ic);
            let d = |i: usize| len(ic.r[i]);
            let rmax = (0..3).map(d).fold(0.0, f64::max);
            let rmin = (0..3).map(d).fold(f64::INFINITY, f64::min);
            (rmax / rmin).max(1.0) / g1.sin().abs()
        }
        "distance to the equilateral shape" => 1.0 / oracle(row, ic).sin().abs().max(1e-3),
        // `a = −M/2ε` and `e` read `ε`, a difference of `½v²` and `M/r`: charged its cancellation.
        "a_in" | "e_in" | "a_out" | "e_out" => {
            let (k, o) = (orbits(ic), orbits(ic));
            let (kk, r, v) = if row.ends_with("in") {
                let (rho, _, p_rho, _) = jac(ic);
                (
                    k.0,
                    len(rho),
                    len(p_rho) / (ic.m[0] * ic.m[1] / (ic.m[0] + ic.m[1])),
                )
            } else {
                let (_, lam, _, p_lam) = jac(ic);
                (o.1, len(lam), len(p_lam) / (ic.m[2] * (ic.m[0] + ic.m[1])))
            };
            let mass = if row.ends_with("in") {
                ic.m[0] + ic.m[1]
            } else {
                1.0
            };
            let eps = (0.5 * v * v - mass / r).abs();
            let scale = 0.5 * v * v + mass / r;
            let kappa = scale / eps;
            if row.starts_with('a') {
                kk.a.abs() * kappa
            } else {
                kappa
            }
        }
        "L²E" => lz(ic).powi(2) * (kin(ic) + pot(ic).abs()),
        _ => 1.0,
    }
}

/// The interior angle at body `i`, by the law of cosines.
fn interior(ic: &Ic<f64>, i: usize) -> f64 {
    let d = |a: usize, b: usize| len([ic.r[a][0] - ic.r[b][0], ic.r[a][1] - ic.r[b][1]]);
    let (j, k) = ((i + 1) % 3, (i + 2) % 3);
    let (a, b, c) = (d(j, k), d(i, j), d(i, k));
    ((b * b + c * c - a * a) / (2.0 * b * c))
        .clamp(-1.0, 1.0)
        .acos()
}

/// The bodies' polar angles about the centre of mass, from body 0's: `(φ₁ − φ₀, φ₂ − φ₀)` in `[0, 2π)`.
fn gaps(ic: &Ic<f64>) -> (f64, f64) {
    let m: f64 = ic.m.iter().sum();
    let c = [
        (0..3).map(|i| ic.m[i] * ic.r[i][0]).sum::<f64>() / m,
        (0..3).map(|i| ic.m[i] * ic.r[i][1]).sum::<f64>() / m,
    ];
    let phi: Vec<f64> = (0..3)
        .map(|i| (ic.r[i][1] - c[1]).atan2(ic.r[i][0] - c[0]))
        .collect();
    let w = |x: f64| x.rem_euclid(std::f64::consts::TAU);
    (w(phi[1] - phi[0]), w(phi[2] - phi[0]))
}

/// The mass-weighted Jacobi vectors.
fn weighted(ic: &Ic<f64>) -> (V, V) {
    let (rho, lam, _, _) = jac(ic);
    let [m0, m1, m2] = ic.m;
    let (a, b) = ((m0 * m1 / (m0 + m1)).sqrt(), (m2 * (m0 + m1)).sqrt());
    ([a * rho[0], a * rho[1]], [b * lam[0], b * lam[1]])
}

/// The shape vector `n`, from the weighted Jacobi vectors' Gram matrix.
fn nvec(ic: &Ic<f64>) -> [f64; 3] {
    let (r, l) = weighted(ic);
    let (a, b, p, q) = (dot(r, r), dot(l, l), dot(r, l), cross(r, l));
    let i = a + b;
    [(a - b) / i, 2.0 * p / i, 2.0 * q / i]
}

/// The principal moments `(I₁, I₂)`, `I₁ ≤ I₂`, of `ρ̃ρ̃ᵀ + λ̃λ̃ᵀ`.
fn moments(ic: &Ic<f64>) -> (f64, f64) {
    let (r, l) = weighted(ic);
    let (xx, yy, xy) = (
        r[0] * r[0] + l[0] * l[0],
        r[1] * r[1] + l[1] * l[1],
        r[0] * r[1] + l[0] * l[1],
    );
    let (t, d) = (xx + yy, ((xx - yy) / 2.0).hypot(xy));
    ((t / 2.0 - d).max(0.0), t / 2.0 + d)
}

/// The equilateral triangle `L⁺`'s shape vector at the masses: bodies 0, 1, 2 at `(0,0)`, `(1,0)`, `(½, √3/2)`.
fn equilateral(m: [f64; 3]) -> [f64; 3] {
    let e = Ic {
        m,
        r: [[0.0, 0.0], [1.0, 0.0], [0.5, 3f64.sqrt() / 2.0]],
        p: [[0.0; 2]; 3],
    };
    nvec(&e)
}

/// The kernel's two-body elements of the inner pair 0, 1 and of body 2 about their centre of mass.
fn orbits(ic: &Ic<f64>) -> (kernel::chazy::Kepler<f64>, kernel::chazy::Kepler<f64>) {
    let v = |i: usize| [ic.p[i][0] / ic.m[i], ic.p[i][1] / ic.m[i]];
    let [m0, m1, m2] = ic.m;
    let s = m0 + m1;
    let c = [
        (m0 * ic.r[0][0] + m1 * ic.r[1][0]) / s,
        (m0 * ic.r[0][1] + m1 * ic.r[1][1]) / s,
    ];
    let w = [
        (m0 * v(0)[0] + m1 * v(1)[0]) / s,
        (m0 * v(0)[1] + m1 * v(1)[1]) / s,
    ];
    (
        kepler(
            [ic.r[1][0] - ic.r[0][0], ic.r[1][1] - ic.r[0][1]],
            [v(1)[0] - v(0)[0], v(1)[1] - v(0)[1]],
            s,
        ),
        kepler(
            [ic.r[2][0] - c[0], ic.r[2][1] - c[1]],
            [v(2)[0] - w[0], v(2)[1] - w[1]],
            s + m2,
        ),
    )
}

/// `(Z, σ)` read in the frame of the foci: body 2's offset from their midpoint along and across their axis.
fn focal(ic: &Ic<f64>) -> (f64, f64) {
    let ax = [ic.r[1][0] - ic.r[0][0], ic.r[1][1] - ic.r[0][1]];
    let d = len(ax);
    let mid = [
        0.5 * (ic.r[0][0] + ic.r[1][0]),
        0.5 * (ic.r[0][1] + ic.r[1][1]),
    ];
    let off = [ic.r[2][0] - mid[0], ic.r[2][1] - mid[1]];
    let (xi, eta) = (dot(off, ax) / (d * d), cross(ax, off) / (d * d));
    let (a, b) = (len([xi + 0.5, eta]), len([xi - 0.5, eta]));
    ((a - b).abs() / (a + b), a + b)
}

/// The sign of `r₂₀ − r₂₁`, and the orientation: what the focal rows hold beside the other coordinate.
fn focal_signs(ic: &Ic<f64>) -> [f64; 2] {
    let d = |i: usize| len([ic.r[2][0] - ic.r[i][0], ic.r[2][1] - ic.r[i][1]]);
    let ax = [ic.r[1][0] - ic.r[0][0], ic.r[1][1] - ic.r[0][1]];
    let off = [ic.r[2][0] - ic.r[0][0], ic.r[2][1] - ic.r[0][1]];
    [
        if d(0) < d(1) { -1.0 } else { 1.0 },
        cross(ax, off).signum(),
    ]
}

/// The Tanikawa–Mikkola coefficient read off `V_a − V₃ = −3·coefficient·R_a`, `R` from the mass-weighted centre,
/// written without forming the centre.
fn tm_coefficient(ic: &Ic<f64>, a: usize) -> f64 {
    let m: f64 = ic.m.iter().sum();
    let ra = [
        (0..3)
            .map(|j| ic.m[j] * (ic.r[a][0] - ic.r[j][0]))
            .sum::<f64>()
            / m,
        (0..3)
            .map(|j| ic.m[j] * (ic.r[a][1] - ic.r[j][1]))
            .sum::<f64>()
            / m,
    ];
    let v = |i: usize| [ic.p[i][0] / ic.m[i], ic.p[i][1] / ic.m[i]];
    let d = [v(a)[0] - v(2)[0], v(a)[1] - v(2)[1]];
    -dot(d, ra) / (3.0 * dot(ra, ra))
}

fn oracle(row: &str, ic: &Ic<f64>) -> f64 {
    let (rho, lam, p_rho, p_lam) = jac(ic);
    let [m0, m1, m2] = ic.m;
    let (mu_rho, mu_lam) = (m0 * m1 / (m0 + m1), m2 * (m0 + m1) / (m0 + m1 + m2));
    let i = inertia(ic);
    let ang = |a: V, p: V| libm::atan2(cross(a, p), dot(a, p));
    match row {
        "K_ρ" => dot(p_rho, p_rho) / (2.0 * mu_rho),
        "K_λ" => dot(p_lam, p_lam) / (2.0 * mu_lam),
        "L_ρ" => cross(rho, p_rho),
        "L_λ" => cross(lam, p_lam),
        "h" => radial(ic) * i.powf(-0.25),
        "K_dil" => radial(ic).powi(2) / (2.0 * i),
        "K_rot" => lz(ic).powi(2) / (2.0 * i),
        "K_shape" => kin(ic) - radial(ic).powi(2) / (2.0 * i) - lz(ic).powi(2) / (2.0 * i),
        "L²E" => -lz(ic).powi(2) * (kin(ic) + pot(ic)),
        "k" => kin(ic) / -pot(ic),
        "Q₁" => {
            let d = 1.0 - kin(ic) / -pot(ic);
            d.signum() * d.abs().sqrt()
        }
        "P₁" => zc_p1(ic),
        "R_MH" => 2.5 * (1.0 + kin(ic) / pot(ic)),
        "θ_MH" => {
            let (_, a, b) = mh_block(ic);
            libm::atan2(b, a)
        }
        "L_ρ/L_z" => cross(rho, p_rho) / lz(ic),
        "v₀" => len(ic.p[0]) / m0,
        "v₁" => len(ic.p[1]) / m1,
        "v₂" => len(ic.p[2]) / m2,
        "ψ₀" => ang(rho, ic.p[0]),
        "ψ₁" => ang(rho, ic.p[1]),
        "ψ₂" => ang(rho, ic.p[2]),
        "γ_ρ" => ang(rho, p_rho),
        "γ_λ" => ang(lam, p_lam),
        "v₂/v_esc" => chazy_qk(ic.m, ic.r, ic.p)[2].sqrt(),
        "γ₀" => interior(ic, 0),
        "γ₁" => interior(ic, 1),
        "γ₂" => interior(ic, 2),
        "φ₁ − φ₀" => gaps(ic).0,
        "φ₂ − φ₀" => gaps(ic).1,
        "signed area" => {
            let (r, l) = weighted(ic);
            0.5 * cross(rho, lam) / (dot(r, r) + dot(l, l))
        }
        "elongation" => {
            let (e1, e2) = moments(ic);
            e1 / e2
        }
        "distance to the equilateral shape" => {
            let k = equilateral(ic.m);
            let n = nvec(ic);
            (n[0] * k[0] + n[1] * k[1] + n[2] * k[2])
                .clamp(-1.0, 1.0)
                .acos()
        }
        "α₂" => tm_coefficient(ic, 0),
        "β₁" => tm_coefficient(ic, 1),
        "Z" => focal(ic).0,
        "σ" => focal(ic).1,
        "a_in" => orbits(ic).0.a,
        "e_in" => orbits(ic).0.e,
        "a_out" => orbits(ic).1.a,
        "e_out" => orbits(ic).1.e,
        other => panic!("{other}: no oracle"),
    }
}

// ── The cases ─────────────────────────────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mutation {
    None,
    /// The target off by `1e-3·max(1, |x|)`.
    Target,
    /// The inverse started from a state moved by 0.02 in every control, the `Holds` read against the original.
    MovedStart,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Width {
    F64,
    F32,
}

fn eps(w: Width) -> f64 {
    match w {
        Width::F64 => f64::EPSILON,
        Width::F32 => f64::from(f32::EPSILON),
    }
}

type Inverse = fn(&Ic<f64>, f64) -> Option<Ic<f64>>;

/// The worst `miss/tol` and `held/tol` ratios (each `≤ 1` passes), or the first failure.
fn run(row: &Row, inverse: Inverse, w: Width, m: Mutation) -> Result<(f64, f64, f64, f64), String> {
    let f = row.forward.expect("forward");
    let angle = row.angle_like;
    let (mut worst_miss, mut worst_held) = (0.0f64, 0.0f64);
    let (mut eps_miss, mut eps_held) = (0.0f64, 0.0f64);
    let mut used = 0;
    for z in draws(if needs_many(row.name) { 120 } else { 12 }, 23) {
        let ic = if w == Width::F32 {
            decoded32(z)
        } else {
            decoded64(z)
        };
        // `L²E` and Zare & Chesley's pair are read where the system is bound: the momenta scaled to `Q = 0.5` (`E = U/2`).
        let ic = if matches!(row.name, "L²E" | "Q₁" | "P₁") {
            bound(&ic)
        } else {
            ic
        };
        // The independent oracle must agree with the registered forward.
        let now = f(&ic);
        let want = oracle(row.name, &ic);
        // The oracle reads the state's own velocities, the forward the Jacobi momenta, which agree where `Σp = 0`:
        // to the storage's rounding.
        if (now - want).abs() > 16.0 * eps(w) * now.abs().max(1.0).max(mag(row.name, &ic)) {
            return Err(format!(
                "{}: forward {now} against the oracle {want}",
                row.name
            ));
        }
        // Rows with a pole or an edge are drawn only where the target has a state.
        let step = now.abs().max(0.05);
        for x in [now + 0.03 * step, now - 0.01 * step] {
            if !feasible(row.name, &ic, x) {
                continue;
            }
            used += 1;
            let asked = if m == Mutation::Target {
                x + 1e-3 * x.abs().max(1.0)
            } else {
                x
            };
            let start = if m == Mutation::MovedStart {
                let moved = z.map(|c| c + 0.02);
                if w == Width::F32 {
                    decoded32(moved)
                } else {
                    decoded64(moved)
                }
            } else {
                ic
            };
            let Some(out) = inverse(&start, asked) else {
                return Err(format!("{}: no state at {asked} from a draw", row.name));
            };
            let out = if w == Width::F32 { round32(&out) } else { out };
            let tol = 64.0 * eps(w) * x.abs().max(1.0).max(mag(row.name, &ic));
            let mut miss = f(&out) - x;
            if angle {
                miss = (miss + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU)
                    - std::f64::consts::PI;
            }
            let (a, b) = (held(row.name, &ic), held(row.name, &out));
            let scale = a.iter().fold(1.0f64, |s, v| s.max(v.abs()));
            let htol = 256.0 * eps(w) * scale;
            let resid = a
                .iter()
                .zip(&b)
                .map(|(p, q)| (p - q).abs())
                .fold(0.0, f64::max);
            worst_miss = worst_miss.max(miss.abs() / tol);
            worst_held = worst_held.max(resid / htol);
            eps_miss = eps_miss.max(miss.abs() / (eps(w) * x.abs().max(1.0)));
            eps_held = eps_held.max(resid / (eps(w) * scale));
            if miss.is_nan() || miss.abs() > tol {
                return Err(format!(
                    "{}: forward(inverse(x)) misses by {miss:e}, tolerance {tol:e}",
                    row.name
                ));
            }
            if resid.is_nan() || resid > htol {
                return Err(format!(
                    "{}: its Holds read back off by {resid:e}, tolerance {htol:e}",
                    row.name
                ));
            }
        }
    }
    if used < 10 {
        return Err(format!(
            "{}: only {used} of 24 targets have a state",
            row.name
        ));
    }
    Ok((worst_miss, worst_held, eps_miss, eps_held))
}

/// `ic` with its momenta scaled to `Q = 2K/|U| = 0.5`.
fn bound(ic: &Ic<f64>) -> Ic<f64> {
    let c = (0.25 * -pot(ic) / kin(ic)).sqrt();
    let mut out = *ic;
    out.p = ic.p.map(|p| [c * p[0], c * p[1]]);
    out
}

/// Whether `L²E`'s inverse has a state at `x`: the part of the momenta off `Jr` keeps energy once `L_z` is set.
fn l2e_feasible(ic: &Ic<f64>, x: f64) -> bool {
    let (i, e) = (inertia(ic), kin(ic) + pot(ic));
    let rest_now = kin(ic) - lz(ic).powi(2) / (2.0 * i);
    e < 0.0 && x >= 0.0 && rest_now > 0.0 && kin(ic) - x / -e / (2.0 * i) > 0.0
}

/// Whether the row has a state at `x` from `ic`, by its own domain (an independent statement of it).
/// Rows whose domain is a fraction of the draws (the centre of mass inside the triangle is about a quarter).
fn needs_many(row: &str) -> bool {
    matches!(
        row,
        "φ₁ − φ₀" | "φ₂ − φ₀" | "a_in" | "e_in" | "a_out" | "e_out"
    )
}

fn feasible(row: &str, ic: &Ic<f64>, x: f64) -> bool {
    use std::f64::consts::{PI, TAU};
    match row {
        "L²E" => l2e_feasible(ic, x),
        // The rest beside the pair's part along its line keeps energy: `P₁² < 1 − Q₁²`.
        "Q₁" => (0.0..=1.0).contains(&x) && zc_p1(ic).powi(2) < 1.0 - x * x,
        "P₁" => x * x < kin(ic) / -pot(ic),
        "γ₀" | "γ₁" | "γ₂" => {
            let i = match row {
                "γ₀" => 0,
                "γ₁" => 1,
                _ => 2,
            };
            x > 0.0 && x + interior(ic, (i + 1) % 3) < PI
        }
        // Every gap between neighbouring rays under π: the centre of mass inside the triangle.
        "φ₁ − φ₀" | "φ₂ − φ₀" => {
            let (g1, g2) = gaps(ic);
            let (a, b) = if row == "φ₁ − φ₀" {
                (x.rem_euclid(TAU), g2)
            } else {
                (g1, x.rem_euclid(TAU))
            };
            let mut t = [0.0, a, b];
            t.sort_by(f64::total_cmp);
            t[1] - t[0] < PI && t[2] - t[1] < PI && TAU - t[2] < PI
        }
        "signed area" => {
            (4.0 * (ic.m[0] * ic.m[1] / (ic.m[0] + ic.m[1]) * ic.m[2] * (ic.m[0] + ic.m[1])).sqrt()
                * x)
                .abs()
                < 1.0
        }
        "elongation" => (0.0..=1.0).contains(&x),
        // `|τ| = Zσ < 1` and `σ > 1`: a triangle with the third body off the axis.
        "Z" => x >= 0.0 && x * focal(ic).1 < 1.0,
        "σ" => x > 1.0 && focal(ic).0 * x < 1.0,
        "distance to the equilateral shape" => (0.0..=PI).contains(&x),
        "a_in" | "e_in" | "a_out" | "e_out" => {
            let (k, r, old) = if row.ends_with("in") {
                (
                    orbits(ic).0,
                    len(jac(ic).0),
                    if row == "a_in" {
                        orbits(ic).0.a
                    } else {
                        orbits(ic).0.e
                    },
                )
            } else {
                (
                    orbits(ic).1,
                    len(jac(ic).1),
                    if row == "a_out" {
                        orbits(ic).1.a
                    } else {
                        orbits(ic).1.e
                    },
                )
            };
            let (a, e) = if row.starts_with('a') {
                (x, k.e)
            } else {
                (k.a, x)
            };
            // The new orbit passes through `r`: between its apsides (an ellipse), or beyond its periapsis.
            let q = a * (1.0 - e);
            let ok = if a > 0.0 {
                e < 1.0 && q <= r && r <= a * (1.0 + e)
            } else {
                e > 1.0 && r >= q
            };
            let _ = old;
            // `a` must not cross the parabola between `x₀` and `x`.
            a.is_finite() && a * k.a > 0.0 && ok
        }
        _ => true,
    }
}

fn rows() -> Vec<Row> {
    primitive_rows().filter(|r| r.invert.is_some()).collect()
}

fn check_all(registry: &Registry, w: Width) {
    // Every row of the module has a case.
    let missing: Vec<&str> = primitive_rows()
        .filter(|r| registry.row(r.name).is_none())
        .map(|r| r.name)
        .collect();
    assert!(
        missing.is_empty(),
        "rows with an inverse and no case: {missing:?}"
    );
    let tag = if w == Width::F64 { "f64" } else { "f32" };
    for row in rows() {
        let inv = row.invert.expect("inverse");
        match run(&row, inv, w, Mutation::None) {
            Ok((miss, held, em, eh)) => println!(
                "prim_round_trip {tag}: {}: worst miss {em:.2} eps ({miss:.3} of its tolerance), holds {eh:.2} eps ({held:.3})",
                row.name
            ),
            Err(e) => panic!("a round trip fails: {e}"),
        }
        assert!(
            run(&row, inv, w, Mutation::Target).is_err(),
            "{}: its target mutation does not fire",
            row.name
        );
        assert!(
            run(&row, inv, w, Mutation::MovedStart).is_err(),
            "{}: the moved start does not break its Holds read-back",
            row.name
        );
    }
}

#[test]
fn prim_round_trip() {
    check_all(&Registry::standard(), Width::F64);
}

#[test]
fn prim_round_trip_f32() {
    check_all(&Registry::standard(), Width::F32);
}

/// `K_ρ` as a wrong inverse: both Jacobi vectors scaled, `K_ρ` right and `p_λ` not held.
fn wrong_k_rho(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    let row = Registry::standard().row("K_ρ").copied()?;
    let right = (row.invert?)(ic, x)?;
    let c = 1.0 + 0.05;
    let mut out = right;
    // Scale everything, then restore K_ρ by the row's own inverse: p_λ is now off.
    out.p = out.p.map(|p| [c * p[0], c * p[1]]);
    (row.invert?)(&out, x)
}

fn wrong_l_rho(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    // L_ρ right, and p_λ's part across λ moved too: L_z is not held.
    let row = Registry::standard().row("L_ρ").copied()?;
    let mut out = (row.invert?)(ic, x)?;
    let (_, lam, p_rho, _) = jac(&out);
    let [m0, m1, _] = out.m;
    let s = m0 + m1;
    let p2 = [
        out.p[2][0] + 0.1 * perp(lam)[0],
        out.p[2][1] + 0.1 * perp(lam)[1],
    ];
    out.p[2] = p2;
    out.p[0] = [-m0 / s * p2[0] - p_rho[0], -m0 / s * p2[1] - p_rho[1]];
    out.p[1] = [-m1 / s * p2[0] + p_rho[0], -m1 / s * p2[1] + p_rho[1]];
    Some(out)
}

fn wrong_v0(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    // v₀ set by scaling the momenta of bodies 0 and 2, body 1 taking the rest: p_λ is not held.
    let n = len(ic.p[0]);
    let mut out = *ic;
    let c = ic.m[0] * x / n;
    out.p[0] = [c * ic.p[0][0], c * ic.p[0][1]];
    out.p[2] = [c * ic.p[2][0], c * ic.p[2][1]];
    out.p[1] = [-(out.p[0][0] + out.p[2][0]), -(out.p[0][1] + out.p[2][1])];
    Some(out)
}

#[cfg(feature = "controls")]
fn broken32(name: &str, inverse: Inverse) {
    let registry = Registry::standard();
    let row = *registry.row(name).expect("row");
    if let Err(e) = run(&row, inverse, Width::F32, Mutation::None) {
        panic!("a round trip fails: {e}");
    }
}

#[cfg(feature = "controls")]
fn broken(name: &str, inverse: Inverse) {
    let registry = Registry::standard();
    let row = *registry.row(name).expect("row");
    if let Err(e) = run(&row, inverse, Width::F64, Mutation::None) {
        panic!("a round trip fails: {e}");
    }
}

fn check_wrong(use_right: bool) {
    // A wrong inverse of each family is caught by the read-back, by name.
    for (name, wrong) in [
        ("K_ρ", wrong_k_rho as Inverse),
        ("L_ρ", wrong_l_rho),
        ("v₀", wrong_v0),
    ] {
        let row = *Registry::standard().row(name).unwrap();
        let inv = if use_right {
            row.invert.unwrap()
        } else {
            wrong
        };
        let r = run(&row, inv, Width::F64, Mutation::None);
        assert!(
            matches!(&r, Err(e) if e.contains("Holds read back off")),
            "{name}: a wrong hold is not caught: {r:?}"
        );
    }
}

#[test]
fn prim_round_trip_wrong_inverses() {
    check_wrong(false);
}

negative_control!(
    prim_round_trip_wrong_inverses,
    "the right inverses offered as the wrong ones: nothing is caught",
    expected = "not caught",
    check_wrong(true)
);

negative_control!(
    prim_round_trip,
    "K_ρ scaling both Jacobi vectors is accepted as a round trip",
    expected = "Holds read back off",
    broken("K_ρ", wrong_k_rho)
);
negative_control!(
    prim_round_trip_f32,
    "v₀ moving p_λ is accepted as a round trip at f32",
    expected = "Holds read back off",
    broken32("v₀", wrong_v0)
);
#[test]
fn prim_sums() {
    check_sums(false);
}

fn check_sums(wrong: bool) {
    let reg = Registry::standard();
    let f = |n: &str, ic: &Ic<f64>| (reg.row(n).unwrap().forward.unwrap())(ic);
    for z in draws(12, 31) {
        let ic = decoded64(z);
        let tol = 64.0 * f64::EPSILON * kin(&ic).max(1.0);
        let k = f("K_ρ", &ic) + f(if wrong { "K_ρ" } else { "K_λ" }, &ic) - kin(&ic);
        let l = f("L_ρ", &ic) + f("L_λ", &ic) - lz(&ic);
        let s = f("K_dil", &ic) + f("K_rot", &ic) + f("K_shape", &ic) - kin(&ic);
        assert!(k.abs() <= tol, "K_ρ + K_λ − K = {k:e}");
        assert!(l.abs() <= tol, "L_ρ + L_λ − L_z = {l:e}");
        assert!(s.abs() <= tol, "the Saari sum − K = {s:e}");
    }
}

// ── The overlays: forward only ────────────────────────────────────────────────────────────────────────────────────
//
// Criteria, written before the first run:
// - `hill_threshold` reproduces the doc's numbers: 25/972 at equal masses to 1e-12 relative; at `(0.6, 0.3, 0.1)` the
//   three thresholds 0.011599, 0.012261, 0.012917, each to 6e-7 (their printed precision).
// - The Mardling–Aarseth overlay is above 1 exactly where the kernel's `ma_stable` is true, on prograde and
//   retrograde hierarchies at separations 3 to 30 and on a compressed one, and the periapsis ratio equals `a_out(1 −
//   e_out)/a_in` of the kernel's elements; both blank (NaN) unless `a_in > 0`, `a_out > 0`, `e_out < 1`.
// - The Hill overlay is blank at `E ≥ 0` and reads −1 at `L_z = 0`.

use engine::chart_authoring::registry::elements::hill_threshold;

fn hierarchy(d: f64, big_d: f64, retrograde: bool) -> Ic<f64> {
    let m = [0.4, 0.3, 0.3];
    let s = m[0] + m[1];
    let big_m = 1.0;
    // Slightly faster than circular: `e` is a square root of a rounding residue at exactly circular.
    let v_in = 1.1 * (s / d).sqrt();
    let v_out = 1.1 * (big_m / big_d).sqrt() * if retrograde { 1.0 } else { -1.0 };
    let u = [v_out, 0.0];
    let v01 = [-m[2] * u[0] / big_m, 0.0];
    let v2 = [s * u[0] / big_m, 0.0];
    let v = [
        [v01[0], v01[1] - m[1] / s * v_in],
        [v01[0], v01[1] + m[0] / s * v_in],
        v2,
    ];
    let c = m[2] * big_d / big_m;
    Ic {
        m,
        r: [[-m[1] / s * d, -c], [m[0] / s * d, -c], [0.0, big_d - c]],
        p: std::array::from_fn(|i| [m[i] * v[i][0], m[i] * v[i][1]]),
    }
}

fn overlay(name: &str, ic: &Ic<f64>) -> f64 {
    (Registry::standard().row(name).unwrap().forward.unwrap())(ic)
}

fn check_hill_anchors(m_equal: [f64; 3], m_three: [f64; 3]) {
    let eq = hill_threshold(m_equal, 0);
    assert!(
        (eq / (25.0 / 972.0) - 1.0).abs() < 1e-12,
        "the Hill threshold at equal masses is {eq}, not 25/972 (anchor)"
    );
    let mut f: Vec<f64> = (0..3).map(|k| hill_threshold(m_three, k)).collect();
    f.sort_by(f64::total_cmp);
    for (got, want) in f.iter().zip([0.011599, 0.012261, 0.012917]) {
        assert!(
            (got - want).abs() < 6e-7,
            "the Hill thresholds {f:?} against the doc's (anchor)"
        );
    }
}

#[test]
fn prim_overlays_anchor() {
    check_hill_anchors([1.0 / 3.0; 3], [0.6, 0.3, 0.1]);
}

#[test]
fn prim_overlays() {
    check_overlays(1.0);
}

/// The overlays against the kernel; `skew` scales the Mardling–Aarseth overlay (the control breaks it).
fn check_overlays(skew: f64) {
    for retro in [false, true] {
        for big_d in [0.15, 0.3, 0.5, 1.0, 3.0] {
            let ic = hierarchy(0.05, big_d, retro);
            let ph = Playhead::from_momenta(ic.m, ic.r, ic.p, 0.0, 1.0, 0.0);
            let stable = ma_stable(&ph, 0, 1, 2);
            let value = skew * overlay("distance from Mardling–Aarseth", &ic);
            assert_eq!(
                value > 1.0,
                stable,
                "D = {big_d}, retro {retro}: overlay {value}, kernel {stable}"
            );
            let (ki, ko) = orbits(&ic);
            let want = ko.a * (1.0 - ko.e) / ki.a;
            let got = overlay("periapsis ratio", &ic);
            assert!(
                (got - want).abs() <= 1e-12 * want.abs().max(1.0),
                "periapsis ratio {got} against {want}"
            );
        }
    }
    // Both ends of the verdict are present (a table that only ever says one thing cannot fail).
    let near = overlay(
        "distance from Mardling–Aarseth",
        &hierarchy(0.05, 0.15, false),
    );
    let far = overlay(
        "distance from Mardling–Aarseth",
        &hierarchy(0.05, 3.0, false),
    );
    assert!(near < 1.0 && far > 1.0, "near {near}, far {far}");
    // Blank off the domain: a hyperbolic outer orbit.
    let mut hyper = hierarchy(0.05, 1.0, false);
    hyper.p[2] = [hyper.p[2][0] * 2.0, 0.0];
    hyper.p[0][0] -= hyper.p[2][0] / 2.0 * 0.0;
    assert!(overlay("distance from Mardling–Aarseth", &hyper).is_nan());
    // Hill: blank at E ≥ 0; −1 at L_z = 0.
    let unbound = decoded64(draws(1, 5)[0]);
    let unbound = bound_to(&unbound, 4.0);
    assert!(overlay("distance from Hill stability", &unbound).is_nan());
    let bound_state = bound(&decoded64(draws(1, 5)[0]));
    let registry = Registry::standard();
    let l0 = registry.row("L_z").unwrap();
    let still = (l0.invert.unwrap())(&bound_state, 0.0).unwrap();
    let still = bound(&still);
    assert!(lz(&still).abs() < 1e-12);
    assert!((overlay("distance from Hill stability", &still) + 1.0).abs() < 1e-12);
}

/// `ic` with its momenta scaled to `Q = 2K/|U| = q`.
fn bound_to(ic: &Ic<f64>, q: f64) -> Ic<f64> {
    let c = (q / 2.0 * -pot(ic) / kin(ic)).sqrt();
    let mut out = *ic;
    out.p = ic.p.map(|p| [c * p[0], c * p[1]]);
    out
}

negative_control!(
    prim_sums,
    "K_ρ added twice: the Jacobi split of K is not K",
    expected = "K_ρ + K_λ − K",
    check_sums(true)
);

negative_control!(
    prim_overlays_anchor,
    "the Hill threshold at unequal masses read as the equal-mass anchor",
    expected = "anchor",
    check_hill_anchors([0.4, 0.3, 0.3], [0.6, 0.3, 0.1])
);

negative_control!(
    prim_overlays,
    "the Mardling–Aarseth overlay scaled: it no longer agrees with the kernel's verdict",
    expected = "overlay",
    check_overlays(0.3)
);
