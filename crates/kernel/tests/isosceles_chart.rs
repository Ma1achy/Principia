//! The isosceles section chart (`kernel::chart::isosceles`) against Zare & Chesley 1998 (Chaos 8, 475), eq. 11, built
//! independently here in their own units. Criteria, written before the runs:
//!
//! - `isosceles_eq11`: at the paper's units (`G = 1`, `2(m₁ + 4m₃) = 1`, `h = −1/8`) and at two mass ratios (`m₃ = m₁`
//!   and `m₃ = 2m₁`), over a grid of the open half-disc, the paper's state (`x = Q₁²`, `u = P₁/(2Q₁)`, `y = 0`,
//!   `v = P₂/α` with eq. 11's `+` root, the masses scaled to `Σm = 1` with the velocities by `1/√M`), canonicalised by
//!   `C`, equals the chart's decode at the masses `m/M` in each of its 12 position and momentum floats within
//!   `64 ε·max(1, |want|)`. Control: the paper's `u` with its sign flipped (the pair closing where it separates).
//! - `isosceles_round_trip`: `coordinates(decode(Q₁, P₁)) = (Q₁, P₁)` over the same grid within `1e-12`. Control: `P₁`'s
//!   sign flipped before the decode.
//! - `isosceles_domain`: `validate` accepts the open half-disc and refuses `Q₁ ≤ 0`, the outside of the circle and a pair
//!   of unequal masses; every point of a 49 × 49 grid over `[−3, 3]²` decodes finite; `(−Q₁, −P₁)` decodes bit for bit as
//!   `(Q₁, P₁)` (Levi-Civita's two sheets); on the circle `p_λ = 0` (the third body at rest in the middle, the
//!   collinear triple collision; `√` of a rounding, so within `1e-7·|p_ρ|`). Control: the other sheet read as `(−Q₁, P₁)`.

use kernel::canon;
use kernel::chart::isosceles::{self, Isosceles};
use kernel::chart::{Chart, ValidationResult};
use kernel::decode::mass;
use kernel::decode::Ic;
use kernel::generated::links::Defaults;
use validation::negative_control;

/// The open half-disc's grid points.
fn grid() -> Vec<[f64; 2]> {
    let mut out = Vec::new();
    for i in 1..10 {
        for j in -9..10 {
            let (q1, p1) = (f64::from(i) / 10.0, f64::from(j) / 10.0);
            if q1 * q1 + p1 * p1 < 1.0 {
                out.push([q1, p1]);
            }
        }
    }
    out
}

/// The paper's state at `(Q₁, P₁)` for pair mass `m1` and apex mass `m3` with `2(m₁ + 4m₃) = 1`, its masses scaled to
/// `Σm = 1`, then `C`. `flip` reverses the pair's `u`.
fn paper_state(m1: f64, m3: f64, q1: f64, p1: f64, flip: bool) -> Ic<f64> {
    assert!((2.0 * (m1 + 4.0 * m3) - 1.0).abs() < 1e-15);
    let big_m = 2.0 * m1 + m3;
    let alpha = m3 / big_m;
    let x = q1 * q1;
    let u = p1 / (2.0 * q1) * if flip { -1.0 } else { 1.0 };
    // Eq. 11 at the paper's units: the radicand is 1 − Q₁² − P₁².
    let p2 = alpha.sqrt() / (2.0 * q1) * (1.0 - q1 * q1 - p1 * p1).sqrt();
    let v = p2 / alpha;
    // Bodies 0 and 1 at (∓x, 0), the apex at the origin; the pair's mid-point moves with −(m₃/M)v, the apex with (2m₁/M)v.
    let vel = [
        [-u, -m3 / big_m * v],
        [u, -m3 / big_m * v],
        [0.0, 2.0 * m1 / big_m * v],
    ];
    let m = [m1 / big_m, m1 / big_m, m3 / big_m];
    let s = 1.0 / big_m.sqrt();
    let ic = Ic {
        m,
        r: [[-x, 0.0], [x, 0.0], [0.0, 0.0]],
        p: core::array::from_fn(|i| [m[i] * vel[i][0] * s, m[i] * vel[i][1] * s]),
    };
    canon::canonicalise(&ic).ic
}

fn check_eq11(flip: bool) {
    // m₃ = m₁ and m₃ = 2m₁ at 2(m₁ + 4m₃) = 1.
    for (m1, m3) in [(0.1, 0.1), (1.0 / 18.0, 1.0 / 9.0)] {
        let big_m = 2.0 * m1 + m3;
        let m = mass::from_masses([m1 / big_m, m1 / big_m, m3 / big_m]);
        for [q1, p1] in grid() {
            let want = paper_state(m1, m3, q1, p1, flip);
            let got = isosceles::decode_at(&m, q1, p1).ic;
            for (w, g) in want.r.iter().chain(&want.p).zip(got.r.iter().chain(&got.p)) {
                for k in 0..2 {
                    assert!(
                        (w[k] - g[k]).abs() <= 64.0 * f64::EPSILON * w[k].abs().max(1.0),
                        "({q1}, {p1}) at m₃/m₁ = {}: {g:?} misses eq. 11's state {w:?}",
                        m3 / m1
                    );
                }
            }
        }
    }
}

#[test]
fn isosceles_eq11() {
    check_eq11(false);
}

negative_control!(
    isosceles_eq11,
    "the paper's u with its sign flipped",
    expected = "misses eq. 11's state",
    check_eq11(true)
);

fn check_round_trip(flip: bool) {
    let t = 1.0 / 3.0;
    let m = mass::from_masses([t, t, t]);
    let mut worst = 0.0f64;
    for [q1, p1] in grid() {
        let p_in = if flip { -p1 } else { p1 };
        let ic = isosceles::decode_at(&m, q1, p_in).ic;
        let got = isosceles::coordinates(&ic).expect("a bound start");
        let miss = (got[0] - q1).abs().max((got[1] - p1).abs());
        worst = worst.max(miss);
        assert!(
            miss <= 1e-12,
            "({q1}, {p1}) reads back as {got:?}, not round"
        );
    }
    println!("isosceles_round_trip: worst miss {worst:e}");
}

#[test]
fn isosceles_round_trip() {
    check_round_trip(false);
}

negative_control!(
    isosceles_round_trip,
    "P₁'s sign flipped before the decode",
    expected = "not round",
    check_round_trip(true)
);

fn check_domain(other_sheet_p_sign: f64) {
    let t = 1.0 / 3.0;
    let chart = Isosceles {
        m: [t, t, t],
        centre: [0.0, 0.0],
        half: [3.0, 3.0],
    };
    let valid = |c: &Isosceles<f64>, q1: f64, p1: f64| {
        let [u, v] = [(q1 + 3.0) / 6.0, (p1 + 3.0) / 6.0];
        matches!(c.validate(u, v), ValidationResult::Valid)
    };
    assert!(valid(&chart, 0.5, 0.5) && valid(&chart, 0.999, 0.0) && valid(&chart, 0.6, -0.8));
    assert!(!valid(&chart, 0.0, 0.5), "Q₁ = 0 is accepted");
    assert!(!valid(&chart, -0.5, 0.5), "Q₁ < 0 is accepted");
    assert!(
        !valid(&chart, 0.8, 0.8),
        "a point outside the circle is accepted"
    );
    let unequal = Isosceles {
        m: [0.25, 0.35, 0.4],
        ..chart
    };
    assert!(!valid(&unequal, 0.5, 0.5), "an unequal pair is accepted");
    for i in 0..49 {
        for j in 0..49 {
            let (u, v) = (f64::from(i) / 48.0, f64::from(j) / 48.0);
            assert!(chart.phi_finite(u, v), "({u}, {v}) decodes non-finite");
        }
    }
    let m = mass::from_masses([t, t, t]);
    for [q1, p1] in grid() {
        let a = isosceles::decode_at(&m, q1, p1).ic;
        let b = isosceles::decode_at(&m, -q1, other_sheet_p_sign * p1).ic;
        let bits = |ic: &Ic<f64>| {
            ic.r.iter()
                .chain(&ic.p)
                .flatten()
                .map(|x| x.to_bits())
                .collect::<Vec<_>>()
        };
        assert!(
            bits(&a) == bits(&b),
            "({q1}, {p1}) and its other sheet decode apart"
        );
    }
    for th in [0.1f64, 0.7, 1.2, -0.4, -1.3] {
        let (q1, p1) = (libm::cos(th), libm::sin(th));
        let q = isosceles::momentum_block(&m, q1, p1);
        // `P₁²/(1 − Q₁²)` rounds to either side of 1, so `p_λ` is `√` of a rounding at most.
        assert!(
            q[3].abs() <= 1e-7 * q[0].abs(),
            "on the circle at θ = {th}, p_λ = {} is not 0",
            q[3]
        );
    }
    let _ = chart.decode::<Defaults, f64>(0.5, 0.5);
}

#[test]
fn isosceles_domain() {
    check_domain(-1.0);
}

negative_control!(
    isosceles_domain,
    "the other sheet read as (−Q₁, P₁)",
    expected = "decode apart",
    check_domain(1.0)
);
