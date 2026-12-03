//! The clamp below the floor as the evaluator draws it: `engine::edge::floor`.
//!
//! **Criteria**, written before the first run:
//! - C1: a drawn pixel's momenta are bitwise the construction's infeasible arm's (the same decode with the tag
//!   cleared); on a spin axis a pixel with `K* > 0` past `L_max` is the unfold's and is not drawn (its tag stays), with
//!   the spin held it is drawn;
//! - C2: on drawn pixels `Σpᵢ` and `L_z(p) − L_z` are within `1e-12`, and `K(p) = L_z²/2I` within `1e-12` (the rigid
//!   rotation's kinetic energy; the pixel's own `K*` is below it);
//! - C3: on the `L_z = 0` column `p = 0` exactly, equal to the rest start; for `|L_z|` from `1e-3` down to `1e-300` the
//!   decoded `L_z(p)` has the pixel's own sign;
//! - C5 (the spin held, so `K* > 0` below the floor is drawn too): on a 33² grid of `(L_z, K)` cells, each at its own configuration, every cell with `K < L_z²/2I` is a drawn
//!   system (tag cleared, counted `Clamped`, `NotCounted` in the area statistics) whose momenta are the rigid rotation
//!   at its own spin and its own configuration; the cell refused, and the window centre's configuration, each fail;
//! - C6: a drawn pixel carries the flag "clamped to the floor" and `E' = U + L_z²/2I`; the share of drawn cells with
//!   `E' ≥ 0` is reported;
//! - C7: a drawn pixel is not lockable, and `engine::lock::validate` still tags the pair infeasible.

use engine::edge::area::count;
use engine::edge::floor::{draw, share, Drawn, Spin, FLAG};
use engine::edge::{Count, Kind};
use kernel::chart::invariant::{Invariant, InvariantBlocks};
use kernel::chart::InvariantLK;
use kernel::decode::{decode_with, Decoded, Degenerate, Latent};
use kernel::generated::links::Defaults;

fn latent() -> Latent<f64> {
    Latent::<f64>::new([0.3, 0.7, 0.0, 0.0, 0.0, 0.0, 0.2, -0.4])
}

fn decode_at(lz: f64, k: f64) -> Decoded<f64> {
    decode_with(&mut InvariantBlocks::<Defaults, f64>::new(lz, k), &latent())
}

fn bits(d: &Decoded<f64>) -> Vec<u64> {
    d.ic.p.iter().flatten().map(|x| x.to_bits()).collect()
}

fn spin(d: &Decoded<f64>) -> f64 {
    (0..3)
        .map(|i| d.ic.r[i][0] * d.ic.p[i][1] - d.ic.r[i][1] * d.ic.p[i][0])
        .sum()
}

fn kinetic(d: &Decoded<f64>) -> f64 {
    (0..3)
        .map(|i| (d.ic.p[i][0].powi(2) + d.ic.p[i][1].powi(2)) / (2.0 * d.ic.m[i]))
        .sum()
}

fn sum_p(d: &Decoded<f64>) -> f64 {
    (0..3).map(|i| d.ic.p[i][0]).sum::<f64>().abs()
        + (0..3).map(|i| d.ic.p[i][1]).sum::<f64>().abs()
}

/// `clear`: the arm that draws; false leaves the tag on.
fn check_c1(clear: bool) {
    for (lz, k) in [(1.0, -0.5), (-2.0, 0.0), (0.75, -1e-3)] {
        let raw = decode_at(lz, k);
        assert_eq!(raw.degenerate, Some(Degenerate::InvariantInfeasible));
        let d = if clear {
            draw(raw, [0.5, 0.5], lz, k, Spin::Axis)
        } else {
            Drawn {
                resolved: engine::edge::Resolved::own([0.5, 0.5]),
                floor: None,
                decoded: raw,
            }
        };
        assert_eq!(d.decoded.degenerate, None, "c1: ({lz}, {k}) is a system");
        assert_eq!(bits(&d.decoded), bits(&raw), "c1: momenta bitwise");
        assert_eq!(d.resolved.applied, Some(Kind::Clamp));
    }
    // K* > 0 past L_max is the unfold's, not drawn here.
    let raw = decode_at(3.0, 1.0);
    let d = draw(raw, [0.5, 0.5], 3.0, 1.0, Spin::Axis);
    assert_eq!(d.decoded.degenerate, Some(Degenerate::InvariantInfeasible));
    assert!(d.floor.is_none() && d.resolved.applied.is_none());
    // The same pair with the spin held is below the floor 4.5: drawn.
    assert!(draw(raw, [0.5, 0.5], 3.0, 1.0, Spin::Held).floor.is_some());
}

#[test]
fn edge_clamp_floor_c1_momenta() {
    check_c1(true);
}

validation::negative_control!(
    edge_clamp_floor_c1_momenta,
    "the tag left on: a refused pixel",
    expected = "c1: (1, -0.5) is a system",
    check_c1(false)
);

fn check_c2(tol: f64) {
    for (lz, k) in [(1.0, -0.5), (-2.0, 0.0), (0.75, -1e-3)] {
        let d = draw(decode_at(lz, k), [0.5, 0.5], lz, k, Spin::Axis).decoded;
        let i: f64 = (0..3)
            .map(|j| d.ic.m[j] * (d.ic.r[j][0].powi(2) + d.ic.r[j][1].powi(2)))
            .sum();
        assert!(sum_p(&d) < tol, "c2: Σp = {}", sum_p(&d));
        assert!((spin(&d) - lz).abs() < tol, "c2: L_z(p) = {}", spin(&d));
        assert!(
            (kinetic(&d) - lz * lz / (2.0 * i)).abs() < tol,
            "c2: K(p) = {} against {}",
            kinetic(&d),
            lz * lz / (2.0 * i)
        );
    }
}

#[test]
fn edge_clamp_floor_c2_checks() {
    check_c2(1e-12);
}

validation::negative_control!(
    edge_clamp_floor_c2_checks,
    "a tolerance below machine precision",
    expected = "c2:",
    check_c2(1e-20)
);

fn check_c3(rest: impl Fn(Decoded<f64>) -> Decoded<f64>) {
    let d = draw(decode_at(0.0, -0.3), [0.5, 0.5], 0.0, -0.3, Spin::Axis);
    assert!(d.floor.is_some(), "c3: the L_z = 0 column is drawn");
    let d = rest(d.decoded);
    assert!(d.ic.p.iter().flatten().all(|&x| x == 0.0), "c3: p = 0");
    for lz in [1e-3, 1e-9, 1e-30, 1e-300] {
        for sign in [1.0, -1.0] {
            let want = sign * lz;
            let d = draw(decode_at(want, -0.3), [0.5, 0.5], want, -0.3, Spin::Axis);
            assert!(d.floor.is_some());
            assert_eq!(
                spin(&d.decoded).is_sign_negative(),
                want.is_sign_negative(),
                "c3: sign at {want}"
            );
            assert_ne!(spin(&d.decoded), 0.0, "c3: sign at {want} is not lost");
        }
    }
}

#[test]
fn edge_clamp_floor_c3_zero_column() {
    check_c3(|d| d);
}

validation::negative_control!(
    edge_clamp_floor_c3_zero_column,
    "a clamp that moves the spin to a fixed value",
    expected = "c3: p = 0",
    check_c3(|mut d| {
        d.ic.p[0][0] = 1.0;
        d
    })
);

// ── C5, C6: the spin held, each cell at its own configuration ──
//
// A grid of `(L_z, K)` cells with the configuration control varying across it,
// the vertical value a linear `K` in `(0, 1]` and `L_z` in `[-2, 2]`: the cells with `K < L_z²/2` are below the floor.

fn cell_latent(u: f64) -> Latent<f64> {
    Latent::<f64>::new([0.1 + 0.8 * u, 0.7, 0.0, 0.0, 0.0, 0.0, 0.2, -0.4])
}

const CENTRE_U: f64 = 0.37;

#[derive(Clone, Copy, PartialEq)]
enum Arm {
    Drawn,
    Refused,
    CentreConfig,
}

/// Every cell of a 33² grid: the drawn cells and their report.
fn check_grid(arm: Arm) -> Vec<Drawn> {
    let centre = decode_with(
        &mut InvariantBlocks::<Defaults, f64>::new(0.0, 0.5),
        &cell_latent(CENTRE_U),
    );
    let mut all = Vec::new();
    let (mut floor, mut feasible) = (0, 0);
    for j in 0..33 {
        for i in 0..33 {
            let (u, w) = ((f64::from(i) + 0.5) / 33.0, (f64::from(j) + 0.5) / 33.0);
            let (lz, k) = (-2.0 + 4.0 * u, w);
            let raw = decode_with(
                &mut InvariantBlocks::<Defaults, f64>::new(lz, k),
                &cell_latent(u),
            );
            let d = if arm == Arm::Refused {
                Drawn {
                    resolved: engine::edge::Resolved::own([u, w]),
                    floor: None,
                    decoded: raw,
                }
            } else {
                draw(raw, [u, w], lz, k, Spin::Held)
            };
            if raw.degenerate.is_none() {
                assert!(
                    lz * lz / 2.0 <= k,
                    "c5: a cell below the floor is left feasible"
                );
                feasible += 1;
                assert!(d.floor.is_none(), "c5: a feasible cell is not drawn");
                continue;
            }
            floor += 1;
            assert!(lz * lz / 2.0 > k, "c5: a drawn cell is below the floor");
            assert!(d.decoded.degenerate.is_none(), "c5: ({u}, {w}) is a system");
            assert_eq!(d.resolved.count, Count::Clamped, "c5: counted clamped");
            assert_eq!(
                count(&d.resolved, false, true),
                kernel::chart::energy::Count::NotCounted,
                "c5: out of the count"
            );
            let m = if arm == Arm::CentreConfig {
                &centre
            } else {
                &raw
            };
            let want = |i: usize| {
                [
                    m.ic.m[i] * (lz * -m.ic.r[i][1]),
                    m.ic.m[i] * (lz * m.ic.r[i][0]),
                ]
            };
            for body in 0..3 {
                assert_eq!(
                    d.decoded.ic.p[body],
                    want(body),
                    "c5: ({u}, {w}) momentum {body} is the rigid rotation at its own configuration"
                );
            }
            assert_eq!(d.flag(), Some(FLAG));
            assert!(!d.lockable(), "c7: not lockable");
            all.push(d);
        }
    }
    assert!(
        floor > 30 && feasible > 30,
        "c5: both met: {floor}, {feasible}"
    );
    all
}

#[test]
fn edge_clamp_floor_c5_held_spin() {
    let all = check_grid(Arm::Drawn);
    let (clamped, unbound) = share(&all);
    println!("clamp below the floor: {clamped} of 1089 cells drawn, {unbound} with E' >= 0");
    let e: Vec<_> = all.iter().filter_map(|d| d.floor).collect();
    assert!(e.iter().all(|f| f.e_prime.is_finite()), "c6: E' finite");
}

validation::negative_control!(
    edge_clamp_floor_c5_held_spin,
    "the cell left refused",
    expected = "c5:",
    {
        check_grid(Arm::Refused);
    }
);

#[test]
fn edge_clamp_floor_c5_own_configuration() {
    check_grid(Arm::Drawn);
}

validation::negative_control!(
    edge_clamp_floor_c5_own_configuration,
    "the window centre's configuration",
    expected = "c5:",
    {
        check_grid(Arm::CentreConfig);
    }
);

// ── C6, C7 ──

/// `undrawn`: the pixel left as the construction's tagged decode, never drawn.
fn check_c6_c7(undrawn: bool) {
    use engine::lock::{validate, Pixel, Tag};
    let (lz, k) = (1.0, -0.5);
    let mut d = draw(decode_at(lz, k), [0.5, 0.5], lz, k, Spin::Axis);
    if undrawn {
        d.floor = None;
    }
    let f = d.floor.expect("c6: the pixel is drawn");
    let i: f64 = (0..3)
        .map(|j| d.decoded.ic.m[j] * (d.decoded.ic.r[j][0].powi(2) + d.decoded.ic.r[j][1].powi(2)))
        .sum();
    let u = kernel::decode::descriptor::potential(&d.decoded.ic);
    assert_eq!(f.e_prime, u + lz * lz / (2.0 * i), "c6: E' = U + L_z²/2I");
    assert_eq!(f.unbound, f.e_prime >= 0.0);
    assert_eq!(d.flag(), Some("clamped to the floor"));
    let pixel = Pixel {
        chart: InvariantLK(Invariant {
            z_cfg: [0.3, 0.7],
            z_mass: [0.2, -0.4],
            k_max: 2.0,
            gamma_k: 1.5,
        }),
        lz,
        y: k,
    };
    let report = validate::<Defaults, _>(&[pixel], &pixel);
    assert!(
        matches!(report.tags[0], Tag::Infeasible { .. }),
        "c7: the lock still refuses the pair: {:?}",
        report.tags[0]
    );
    assert!(!d.lockable(), "c7");
    assert_eq!(
        engine::edge::area::pixel_kind(&d.resolved),
        engine::edge::area::PixelKind::Acted(Kind::Clamp, engine::edge::Sheet::One),
        "c6: the debug view shows the clamp kind"
    );
}

#[test]
fn edge_clamp_floor_c6_c7() {
    check_c6_c7(false);
}

validation::negative_control!(
    edge_clamp_floor_c6_c7,
    "the pixel left undrawn: no flag, no energy",
    expected = "c6: the pixel is drawn",
    check_c6_c7(true)
);

/// A non-finite `L_z` or `K*` that arrives with the infeasible tag is not drawn. `draw_anyway`: the control, which
/// skips the guard by drawing a finite stand-in.
fn check_non_finite(draw_anyway: bool) {
    let raw = decode_at(1.0, -0.5);
    for (lz, k) in [(f64::NAN, -0.5), (1.0, f64::NAN), (f64::INFINITY, -0.5)] {
        let (lz, k) = if draw_anyway { (1.0, -0.5) } else { (lz, k) };
        let d = draw(raw, [0.5, 0.5], lz, k, Spin::Held);
        assert!(
            d.floor.is_none() && d.decoded.degenerate.is_some(),
            "nan: ({lz}, {k}) is not drawn"
        );
    }
}

#[test]
fn edge_clamp_floor_non_finite() {
    check_non_finite(false);
}

validation::negative_control!(
    edge_clamp_floor_non_finite,
    "a finite stand-in drawn",
    expected = "nan:",
    check_non_finite(true)
);
