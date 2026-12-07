//! UV addressing and IC space (coordinate conventions note, "The three coordinate spaces"; chart_decoder_contract
//! Part 3): the view's addresses are unsigned, `[0,1]²`, and the latent chart's
//! placement `z(s,t) = z₀ + (2s−1)·q₁ + (2t−1)·q₂` puts them into IC space signed and centred on `z₀`, the scale in `q`.
//!
//! - UV `(½, ½)` is `z₀`, whatever the basis;
//! - UV `(0, 0)` is `z₀ − q₁ − q₂` and UV `(1, 1)` is `z₀ + q₁ + q₂`;
//! - at any `z₀`, the address of every IC of the view is non-negative, and so is its quad index: the sign lives in the
//!   placement, never in the address.

use kernel::chart::{Chart, Latent};
use validation::negative_control;

type Z = [f64; 8];

/// Centres across IC space: the golden IC at the origin, far negative, far positive, mixed.
const CENTRES: [Z; 4] = [
    [0.0; 8],
    [-1e3; 8],
    [1e3; 8],
    [-5.0, 2.5, -0.75, 4.0, -3.0, 0.0, -1.25, 6.0],
];

/// An oblique basis, zoomed: the scale lives in `q`.
fn basis() -> (Z, Z) {
    (
        [0.3, -0.1, 0.2, 0.0, 0.05, -0.4, 0.1, 0.2],
        [-0.1, 0.25, 0.1, 0.3, -0.2, 0.0, 0.15, -0.05],
    )
}

fn chart(z0: Z) -> Latent<f64> {
    let (q1, q2) = basis();
    Latent { z0, q1, q2 }
}

/// The IC at the view address `(s, t)`.
fn ic(chart: &Latent<f64>, s: f64, t: f64) -> Z {
    chart.map::<f64>(s, t).z.z
}

#[test]
fn uv_ic_space_centre_is_z0() {
    for z0 in CENTRES {
        assert_eq!(ic(&chart(z0), 0.5, 0.5), z0, "UV (½, ½) is not z₀");
    }
}

negative_control!(
    uv_ic_space_centre_is_z0,
    "the corner is not the centre",
    expected = "is not z₀",
    {
        let z0 = CENTRES[1];
        assert_eq!(ic(&chart(z0), 0.0, 0.5), z0, "UV (½, ½) is not z₀");
    }
);

/// A placement of the view address `(s, t)` into IC space.
type Place = fn(&Latent<f64>, f64, f64) -> Z;

/// UV `(0, 0)` is `z₀ − q₁ − q₂` and UV `(1, 1)` is `z₀ + q₁ + q₂` on `c` under `place`.
fn check_corners(c: &Latent<f64>, place: Place) {
    let low: Z = std::array::from_fn(|i| c.z0[i] - c.q1[i] - c.q2[i]);
    let high: Z = std::array::from_fn(|i| c.z0[i] + c.q1[i] + c.q2[i]);
    assert_eq!(place(c, 0.0, 0.0), low, "UV (0, 0) is not z₀ − q₁ − q₂");
    assert_eq!(place(c, 1.0, 1.0), high, "UV (1, 1) is not z₀ + q₁ + q₂");
}

#[test]
fn uv_ic_space_corner_is_z0_minus_q1_minus_q2() {
    for z0 in CENTRES {
        check_corners(&chart(z0), ic);
        check_corners(&chart(z0).zoomed(0.125), ic);
    }
}

negative_control!(
    uv_ic_space_corner_is_z0_minus_q1_minus_q2,
    "an unsigned placement, z₀ + s·q₁ + t·q₂, puts UV (0, 0) at z₀",
    expected = "is not z₀ − q₁ − q₂",
    check_corners(&chart(CENTRES[3]), |c, s, t| std::array::from_fn(|i| c.z0
        [i]
        + s * c.q1[i]
        + t * c.q2[i]))
);

/// The view address of the IC `z` of chart `c`: `(s, t)` with `z − z₀ = (2s−1)·q₁ + (2t−1)·q₂`, solved by the 2×2
/// normal equations of the basis.
fn address(c: &Latent<f64>, z: &Z) -> (f64, f64) {
    let dot = |a: &Z, b: &Z| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
    let d: Z = std::array::from_fn(|i| z[i] - c.z0[i]);
    let (g11, g12, g22) = (dot(&c.q1, &c.q1), dot(&c.q1, &c.q2), dot(&c.q2, &c.q2));
    let (b1, b2) = (dot(&c.q1, &d), dot(&c.q2, &d));
    let det = g11 * g22 - g12 * g12;
    let a = (b1 * g22 - b2 * g12) / det;
    let b = (b2 * g11 - b1 * g12) / det;
    ((a + 1.0) / 2.0, (b + 1.0) / 2.0)
}

/// The address `(s, t)` and its quad index at depth `depth` are non-negative, to the rounding `tol` of recovering
/// the address from an IC.
fn check_non_negative(s: f64, t: f64, depth: u32) {
    let tol = 1e-9;
    let cells = f64::from(2u32.pow(depth));
    let index = [(s * cells + tol).floor(), (t * cells + tol).floor()];
    assert!(
        s >= -tol && t >= -tol && index.iter().all(|i| *i >= 0.0),
        "a negative address ({s}, {t}), quad {index:?}"
    );
}

#[test]
fn uv_ic_space_addresses_are_non_negative_at_any_z0() {
    let grid = [0.0, 0.125, 0.5, 0.875, 1.0];
    for z0 in CENTRES {
        let c = chart(z0);
        for s in grid {
            for t in grid {
                let (a, b) = address(&c, &ic(&c, s, t));
                assert!(
                    (a - s).abs() <= 1e-9 && (b - t).abs() <= 1e-9,
                    "the address ({a}, {b}) is not the view's ({s}, {t})"
                );
                check_non_negative(a, b, 6);
            }
        }
        // IC space is signed: a view centred far negative holds negative ICs at non-negative addresses.
        if z0[0] < 0.0 {
            assert!(ic(&c, 1.0, 1.0)[0] < 0.0, "IC space is not signed");
        }
    }
}

negative_control!(
    uv_ic_space_addresses_are_non_negative_at_any_z0,
    "an address read as the IC itself, not its offset from z₀, goes negative at a negative z₀",
    expected = "a negative address",
    {
        let c = chart(CENTRES[1]);
        let z = ic(&c, 0.5, 0.5);
        check_non_negative(z[0], z[1], 6);
    }
);

/// The coordinate spaces (coordinate conventions note, "The three coordinate spaces"; chart_decoder
/// contract Part 3), written from the spec: the view's addresses stay unsigned `[0,1]²`, and IC space is
/// signed and centred on `z₀` by the placement `z₀ + (2s−1)·q₁ + (2t−1)·q₂`.
///
/// - UV `(½, ½)` is `z₀` and UV `(0, 0)` is `z₀ − q₁ − q₂`, at every centre and basis, at f64 and at f32;
/// - the address → IC-offset map does not depend on `z₀`, so a view at any centre, however negative, is addressed by
///   the same non-negative `[0,1]²` addresses and unsigned quad indices, and recovering the address of any IC in the
///   view gives a non-negative one.
mod coordinate_spaces {
    use kernel::chart::{Chart as _, Latent};
    use validation::negative_control;

    type Z = [f64; 8];

    /// A deterministic pseudo-random vector in `[−1, 1]⁸` (a 64-bit LCG).
    fn draw(seed: &mut u64) -> Z {
        std::array::from_fn(|_| {
            *seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((*seed >> 11) as f64 / (1u64 << 53) as f64) * 2.0 - 1.0
        })
    }

    /// Charts at centres from far negative to far positive, with generic non-orthogonal bases of mixed scale.
    fn charts() -> Vec<Latent<f64>> {
        let mut seed = 0x5_014_u64;
        let mut out = Vec::new();
        for shift in [-1e6, -37.5, -1.0, 0.0, 2.0, 1e6] {
            for zoom in [1.0, 0.03125] {
                let z0 = draw(&mut seed).map(|x| x + shift);
                let q1 = draw(&mut seed).map(|x| x * zoom);
                let q2 = draw(&mut seed).map(|x| x * zoom);
                out.push(Latent { z0, q1, q2 });
            }
        }
        out
    }

    fn place(c: &Latent<f64>, s: f64, t: f64) -> Z {
        c.map::<f64>(s, t).z.z
    }

    /// UV `(½, ½)` → `z₀` and UV `(0, 0)` → `z₀ − q₁ − q₂` under `place`.
    fn check_centre_and_corner(c: &Latent<f64>, place: fn(&Latent<f64>, f64, f64) -> Z) {
        assert_eq!(place(c, 0.5, 0.5), c.z0, "UV (½, ½) does not land on z₀");
        let corner = place(c, 0.0, 0.0);
        for (k, got) in corner.iter().enumerate() {
            let want = c.z0[k] - c.q1[k] - c.q2[k];
            assert!(
                (got - want).abs() <= 1e-15 * want.abs().max(1.0),
                "UV (0, 0) is not z₀ − q₁ − q₂ at component {k}: {got} vs {want}"
            );
        }
    }

    #[test]
    fn uv_ic_space_centre_and_corner() {
        for c in charts() {
            check_centre_and_corner(&c, place);
            // The far corner and the signed IC space: UV (1, 1) is z₀ + q₁ + q₂.
            let far = place(&c, 1.0, 1.0);
            for (k, got) in far.iter().enumerate() {
                let want = c.z0[k] + c.q1[k] + c.q2[k];
                assert!((got - want).abs() <= 1e-15 * want.abs().max(1.0));
            }
        }
    }

    negative_control!(
        uv_ic_space_centre_and_corner,
        "an unsigned placement z₀ + s·q₁ + t·q₂ puts UV (½, ½) off z₀",
        expected = "does not land on z₀",
        check_centre_and_corner(&charts()[0], |c, s, t| std::array::from_fn(|k| c.z0[k]
            + s * c.q1[k]
            + t * c.q2[k]))
    );

    /// Chart `c` narrowed to f32.
    fn narrow(c: &Latent<f64>) -> Latent<f32> {
        Latent {
            z0: c.z0.map(|x| x as f32),
            q1: c.q1.map(|x| x as f32),
            q2: c.q2.map(|x| x as f32),
        }
    }

    fn place_f32(c: &Latent<f32>, s: f32, t: f32) -> [f32; 8] {
        c.map::<f32>(s, t).z.z
    }

    /// UV `(½, ½)` → `z₀` exactly at f32 under `place`.
    fn check_centre_f32(c: &Latent<f32>, place: fn(&Latent<f32>, f32, f32) -> [f32; 8]) {
        assert_eq!(place(c, 0.5, 0.5), c.z0, "UV (½, ½) is not z₀ at f32");
    }

    #[test]
    fn uv_ic_space_centre_is_z0_at_f32() {
        for c in charts() {
            check_centre_f32(&narrow(&c), place_f32);
        }
    }

    negative_control!(
        uv_ic_space_centre_is_z0_at_f32,
        "an unsigned f32 placement z₀ + s·q₁ + t·q₂ puts UV (½, ½) off z₀",
        expected = "is not z₀ at f32",
        check_centre_f32(&narrow(&charts()[0]), |c, s, t| std::array::from_fn(|k| c
            .z0[k]
            + s * c.q1[k]
            + t * c.q2[k]))
    );

    /// The address `(s, t)` of the IC `z` of chart `c`, solved from `z − z₀ = (2s−1)·q₁ + (2t−1)·q₂` by the normal
    /// equations.
    fn address(c: &Latent<f64>, z: &Z) -> (f64, f64) {
        let dot = |a: &Z, b: &Z| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
        let d: Z = std::array::from_fn(|k| z[k] - c.z0[k]);
        let (g11, g12, g22) = (dot(&c.q1, &c.q1), dot(&c.q1, &c.q2), dot(&c.q2, &c.q2));
        let (b1, b2) = (dot(&c.q1, &d), dot(&c.q2, &d));
        let det = g11 * g22 - g12 * g12;
        (
            ((b1 * g22 - b2 * g12) / det + 1.0) / 2.0,
            ((b2 * g11 - b1 * g12) / det + 1.0) / 2.0,
        )
    }

    /// Every quad at depth `depth`, indexed by unsigned `(i, j)`, holds the view's ICs at non-negative addresses, and its
    /// IC offsets from `z₀` are the same at every centre.
    fn check_addresses(c: &Latent<f64>, origin: &Latent<f64>, depth: u32) {
        let n: u32 = 1 << depth;
        for i in 0..n {
            for j in 0..n {
                let (s, t) = (
                    (f64::from(i) + 0.5) / f64::from(n),
                    (f64::from(j) + 0.5) / f64::from(n),
                );
                let z = place(c, s, t);
                let (a, b) = address(c, &z);
                let tol = 1e-9 * c.z0.iter().fold(1.0_f64, |m, x| m.max(x.abs()));
                assert!(
                a >= 0.0 && b >= 0.0 && a <= 1.0 && b <= 1.0,
                "quad ({i}, {j}) holds an IC at the address ({a}, {b}), outside unsigned [0,1]²"
            );
                assert!((a - s).abs() <= tol && (b - t).abs() <= tol);
                let here: Z = std::array::from_fn(|k| z[k] - c.z0[k]);
                let there: Z = std::array::from_fn(|k| place(origin, s, t)[k] - origin.z0[k]);
                for k in 0..8 {
                    assert!(
                        (here[k] - there[k]).abs() <= tol,
                        "the offset of address ({s}, {t}) depends on z₀"
                    );
                }
            }
        }
    }

    #[test]
    fn uv_ic_space_addresses_unsigned_at_any_z0() {
        for c in charts() {
            let origin = Latent { z0: [0.0; 8], ..c };
            check_addresses(&c, &origin, 3);
            // IC space is signed: at a far-negative centre every IC in the view is negative, its address is not.
            if c.z0.iter().all(|x| *x < -1e5) {
                assert!(place(&c, 1.0, 1.0).iter().all(|x| *x < 0.0));
            }
        }
    }

    negative_control!(
    uv_ic_space_addresses_unsigned_at_any_z0,
    "addressing the view by IC value, not offset from z₀, needs negative addresses at a negative centre",
    expected = "outside unsigned [0,1]²",
    {
        let c = charts()[0];
        // Treat the IC itself as the address: z₀ = −1e6 gives a negative one.
        let z = place(&c, 0.5, 0.5);
        let (a, b) = (z[0], z[1]);
        assert!(
            a >= 0.0 && b >= 0.0 && a <= 1.0 && b <= 1.0,
            "quad (0, 0) holds an IC at the address ({a}, {b}), outside unsigned [0,1]²"
        );
    }
);
}
