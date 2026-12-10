//! Region D's targets in their own coordinates (composition design § 8.8, "Every target, with its test"). Each row's
//! printed `(ξ, η)` (or its printed positions) goes through the third-body plane's decode and back through the exact
//! read-back. Criteria:
//!
//! - Round trip: the read-back of the decoded state's blocks `ρ̃, λ̃` equals `(ξ, η)` within `4·ε·max(1, |ξ|, |η|)`,
//!   at f64 and at f32 (ε of that float).
//! - Positions: the ratio form read from the decoded positions, any frame, within `16·ε·max(1, |ξ|, |η|)` at f64.
//! - Oracle, independent of the round trip: the decoded state's side ratios `(r₀₂/r₀₁, r₁₂/r₀₁)` equal the paper's,
//!   computed in the paper's own frame from its printed positions, within 16 ε relative; the sign of the signed area
//!   is the paper's.
//! - Masses: the decoded state carries the paper's masses body by body (the plane is geometric: the masses fix which body
//!   sits where, not where the triangle is), within 4 ε relative.
//! - Energy, on every Agekyan–Anosova row at eq. 3's velocities: eq. 4's `E` equals the decoded state's, rescaled to
//!   the paper's units by `G·M²·E_c/ℓ`, within 64 ε relative.
//! - Burrau's printed triangle reads back as the printed `(0.14, 0.48)` within `4·ε·max(1, |ξ|, |η|)`.
//!
//! Controls: `d` dropped on both sides (the round trip still closes; the oracle must fail), bodies 0 and 1 swapped at
//! unequal masses (same, by the masses), `η` mirrored on both sides (same, by orientation), and a sign flipped in the read-back on the
//! `ξ < 0` side only (the round trip must fail, which only Anosova 1969's rows at negative `ξ′` can see).

use engine::chart_authoring::native::{
    geometric_positions, plane_of_positions, plane_of_state, separations,
};
use engine::chart_authoring::region_d::{RegionD, Velocities};
use kernel::chart::third_body::{ell, offset, ThirdBody};
use kernel::chart::Chart;
use kernel::decode::mass;
use kernel::generated::links::Defaults;
use validation::import::RegionD as AaDef;
use validation::import::{canonical_invariants, energy_eq4, table1, Rescale};
use validation::negative_control;

#[derive(Clone, Copy, PartialEq, Debug)]
#[cfg_attr(not(feature = "controls"), allow(dead_code))]
enum Fault {
    None,
    DropD,
    SwapBodies,
    MirrorEta,
    SignOneSide,
    PositionsRead,
    EnergyLambda,
}

struct Row {
    name: String,
    /// The paper's masses.
    m: [f64; 3],
    /// The paper's printed positions, in its own frame.
    paper: [[f64; 2]; 3],
    xi: f64,
    eta: f64,
    /// An Agekyan–Anosova row: decoded at eq. 3's velocities and held to eq. 4.
    aa: bool,
}

fn read(p: &str) -> String {
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    std::fs::read_to_string(root.join(p)).unwrap_or_else(|e| panic!("cannot read {p}: {e}"))
}

fn geometric(name: &str, m: [f64; 3], xi: f64, eta: f64, aa: bool) -> Row {
    Row {
        name: name.to_owned(),
        m,
        paper: geometric_positions(xi, eta),
        xi,
        eta,
        aa,
    }
}

fn normalised(m: [f64; 3]) -> [f64; 3] {
    let t = m[0] + m[1] + m[2];
    m.map(|x| x / t)
}

fn rows() -> Vec<Row> {
    let mut out = Vec::new();
    for r in table1(&read("fixtures/anosova/table1.csv")).unwrap() {
        out.push(geometric(
            &format!("AA N={}", r.n),
            [1.0; 3],
            r.xi(),
            r.eta(),
            true,
        ));
    }
    for line in read("fixtures/region_d_native/li_liao.csv").lines().skip(1) {
        let f: Vec<&str> = line.split(',').collect();
        let v: Vec<f64> = f[1..].iter().map(|x| x.parse().unwrap()).collect();
        out.push(geometric(
            &format!("LL {}", f[0]),
            [v[0], v[1], v[2]],
            v[3],
            v[4],
            false,
        ));
    }
    // Anosova 1969's Table 1, rows 1 and 51, at both signs of ξ′ (the sign is the labelling, assigned by the paper).
    for (name, m, xi, eta) in [
        (
            "AN-1 row 1 (9,3,1)",
            [9.0, 3.0, 1.0],
            1.530844530,
            0.281758510,
        ),
        (
            "AN-1 row 51 (3,3,1)",
            [3.0, 3.0, 1.0],
            9.897502790,
            0.351546184,
        ),
    ] {
        out.push(geometric(name, m, xi, eta, false));
        out.push(geometric(&format!("{name} ξ′<0"), m, -xi, eta, false));
    }
    // Burrau: bodies m = 3, 4, 5 at their printed corners; its native coordinates are read from them.
    let paper = [[1.0, 3.0], [-2.0, -1.0], [1.0, -1.0]];
    let m = [3.0, 4.0, 5.0];
    let [xi, eta] = plane_of_positions(normalised(m), paper);
    out.push(Row {
        name: "Burrau (3,4,5)".to_owned(),
        m,
        paper,
        xi,
        eta,
        aa: false,
    });
    out
}

/// The scale a tolerance is measured against.
fn scale(xi: f64, eta: f64) -> f64 {
    1.0f64.max(xi.abs()).max(eta.abs())
}

/// The preset's chart at `(ξ, η)`, one pixel, at the row's velocities.
fn chart(m: [f64; 3], xi: f64, eta: f64, aa: bool) -> ThirdBody<f64> {
    let q = if aa {
        RegionD::equal(Velocities::Eq3).q_bar()
    } else {
        [0.0; 4]
    };
    ThirdBody {
        m,
        q,
        centre: [xi, eta],
        half: [0.0, 0.0],
    }
}

/// The forward map under `fault`.
fn forward(row: &Row, fault: Fault) -> kernel::decode::Decoded<f64> {
    let mut m = normalised(row.m);
    let (mut xi, mut eta) = (row.xi, row.eta);
    match fault {
        Fault::DropD => xi += offset(&mass::from_masses(m)),
        Fault::SwapBodies => m.swap(0, 1),
        Fault::MirrorEta => eta = -eta,
        _ => {}
    }
    chart(m, xi, eta, row.aa).decode::<Defaults, f64>(0.5, 0.5)
}

/// The read-back under `fault`.
fn inverse(ic: &kernel::decode::Ic<f64>, fault: Fault) -> [f64; 2] {
    let [mut xi, mut eta] = plane_of_state(ic);
    match fault {
        Fault::DropD => xi -= offset(&mass::from_masses(ic.m)),
        Fault::MirrorEta => eta = -eta,
        Fault::SignOneSide if xi < 0.0 => eta = -eta,
        _ => {}
    }
    [xi, eta]
}

fn check(fault: Fault) {
    let (mut worst_rt, mut worst_pos, mut worst_sep) = (0.0f64, 0.0f64, 0.0f64);
    let aa = AaDef::parse(&read("fixtures/anosova/region_d.json")).unwrap();
    let mut worst_e = 0.0f64;
    for row in rows() {
        let d = forward(&row, fault);
        let [xi, eta] = inverse(&d.ic, fault);
        let miss = (xi - row.xi).abs().max((eta - row.eta).abs())
            / (4.0 * f64::EPSILON * scale(row.xi, row.eta));
        worst_rt = worst_rt.max(miss);
        assert!(
            miss <= 1.0,
            "{}: the round trip misses by {miss} of its 4 ε budget: ({xi}, {eta}) for ({}, {})",
            row.name,
            row.xi,
            row.eta
        );

        let (want, want_sign) = separations(row.paper);
        let (got, got_sign) = separations(d.ic.r);
        let sep = (0..2)
            .map(|k| (got[k] - want[k]).abs() / (16.0 * f64::EPSILON * want[k]))
            .fold(0.0, f64::max);
        worst_sep = worst_sep.max(sep);
        assert!(
            sep <= 1.0,
            "{}: the separations differ from the paper's frame: {got:?} against {want:?}",
            row.name
        );
        let masses = (0..3)
            .map(|k| {
                (d.ic.m[k] - normalised(row.m)[k]).abs()
                    / (4.0 * f64::EPSILON * normalised(row.m)[k])
            })
            .fold(0.0, f64::max);
        assert!(
            masses <= 1.0,
            "{}: the masses differ from the paper's body by body: {:?} against {:?}",
            row.name,
            d.ic.m,
            normalised(row.m)
        );
        assert_eq!(
            got_sign, want_sign,
            "{}: the orientation differs from the paper's",
            row.name
        );

        let [mut px, py] = plane_of_positions(d.ic.m, d.ic.r);
        if fault == Fault::PositionsRead {
            px += 1e-13;
        }
        let pos = (px - row.xi).abs().max((py - row.eta).abs())
            / (16.0 * f64::EPSILON * scale(row.xi, row.eta));
        worst_pos = worst_pos.max(pos);
        assert!(
            pos <= 1.0,
            "{}: the positions' read misses by {pos}",
            row.name
        );

        if row.aa {
            let r = Rescale {
                mass: 3.0,
                g: aa.g,
                lambda: (1.0 / ell(&mass::from_masses(normalised(row.m)), row.xi, row.eta))
                    * if fault == Fault::EnergyLambda {
                        1.0 + 1e-9
                    } else {
                        1.0
                    },
            };
            let got = r.energy(canonical_invariants(&d.ic).e);
            let want = energy_eq4(&aa, row.xi, row.eta);
            let e = ((got - want) / want).abs() / (64.0 * f64::EPSILON);
            worst_e = worst_e.max(e);
            assert!(
                e <= 1.0,
                "{}: eq. 4's energy {want} against {got}",
                row.name
            );
        }
    }
    if fault == Fault::None {
        println!(
            "region_d_native: worst round trip {worst_rt:.2}, positions {worst_pos:.2}, separations {worst_sep:.2}, \
             energy {worst_e:.2} of their budgets"
        );
    }
}

#[test]
fn region_d_native() {
    check(Fault::None);
}
negative_control!(
    region_d_native,
    "d dropped on both sides",
    expected = "separations differ from the paper's frame",
    check(Fault::DropD)
);
#[cfg(feature = "controls")]
mod region_d_native_swap {
    use super::*;

    negative_control!(
        region_d_native,
        "bodies 0 and 1 swapped at unequal masses",
        expected = "masses differ from the paper's body by body",
        check(Fault::SwapBodies)
    );
}
#[cfg(feature = "controls")]
mod region_d_native_mirror {
    use super::*;

    negative_control!(
        region_d_native,
        "η mirrored on both sides",
        expected = "orientation differs from the paper's",
        check(Fault::MirrorEta)
    );
}
#[cfg(feature = "controls")]
mod region_d_native_one_side {
    use super::*;

    negative_control!(
        region_d_native,
        "a sign flipped in the read-back on the ξ < 0 side only",
        expected = "round trip misses",
        check(Fault::SignOneSide)
    );
}

#[test]
fn region_d_native_burrau() {
    burrau(Fault::None);
}
fn burrau(fault: Fault) {
    let mut paper = [[1.0, 3.0], [-2.0, -1.0], [1.0, -1.0]];
    if fault == Fault::SwapBodies {
        paper.swap(0, 1);
    }
    let [xi, eta] = plane_of_positions(normalised([3.0, 4.0, 5.0]), paper);
    let miss = (xi - 0.14).abs().max((eta - 0.48).abs()) / (4.0 * f64::EPSILON * scale(xi, eta));
    println!("region_d_native: Burrau reads ({xi}, {eta}), {miss:.2} of its 4 ε budget");
    assert!(miss <= 1.0, "Burrau reads ({xi}, {eta}), not (0.14, 0.48)");
}
negative_control!(
    region_d_native_burrau,
    "Burrau's bodies 0 and 1 swapped in the printed triangle",
    expected = "not (0.14, 0.48)",
    burrau(Fault::SwapBodies)
);

/// The f32 arm: the same rows through `ThirdBody<f32>`, read back from the blocks at f32, within `4·ε₃₂`.
fn f32_arm(fault: Fault) {
    let mut worst = 0.0f32;
    for row in rows() {
        let mut m = normalised(row.m).map(|x| x as f32);
        let (mut xi, mut eta) = (row.xi as f32, row.eta as f32);
        if fault == Fault::SwapBodies {
            m.swap(0, 1);
        }
        let c = ThirdBody::<f32> {
            m,
            q: [0.0; 4],
            centre: [xi, eta],
            half: [0.0, 0.0],
        };
        let d = c.decode::<Defaults, f32>(0.5, 0.5);
        let mut got = plane_of_state(&d.ic);
        if fault == Fault::DropD {
            got[0] -= offset(&mass::from_masses(d.ic.m));
        }
        let want_m = normalised(row.m).map(|x| x as f32);
        assert!(
            (0..3).all(|k| (d.ic.m[k] - want_m[k]).abs() <= 4.0 * f32::EPSILON * want_m[k]),
            "{}: the f32 masses differ from the paper's body by body",
            row.name
        );
        xi = row.xi as f32;
        eta = row.eta as f32;
        let miss = (got[0] - xi).abs().max((got[1] - eta).abs())
            / (4.0 * f32::EPSILON * 1.0f32.max(xi.abs()).max(eta.abs()));
        worst = worst.max(miss);
        assert!(miss <= 1.0, "{}: the f32 read misses by {miss}", row.name);
    }
    if fault == Fault::None {
        println!("region_d_native: f32 worst {worst:.2} of its 4 ε budget");
    }
}

#[test]
fn region_d_native_f32() {
    f32_arm(Fault::None);
}
negative_control!(
    region_d_native_f32,
    "bodies 0 and 1 swapped at unequal masses, f32",
    expected = "f32 masses differ from the paper's",
    f32_arm(Fault::SwapBodies)
);

#[cfg(feature = "controls")]
mod region_d_native_positions {
    use super::*;

    negative_control!(
        region_d_native,
        "the positions' read perturbed",
        expected = "positions' read misses",
        check(Fault::PositionsRead)
    );
}

#[cfg(feature = "controls")]
mod region_d_native_energy {
    use super::*;

    negative_control!(
        region_d_native,
        "the rescale's λ wrong by 10⁻⁹",
        expected = "eq. 4's energy",
        check(Fault::EnergyLambda)
    );
}

#[cfg(feature = "controls")]
mod region_d_native_f32_read {
    use super::*;

    negative_control!(
        region_d_native_f32,
        "d dropped in the f32 read only",
        expected = "the f32 read misses",
        f32_arm(Fault::DropD)
    );
}

// The free-fall plane's round trip and scale. Pass criteria, written before the run: over a 33 × 33 grid of
// `[−1.5, 1.5]²`, at equal masses and at 3:4:5, `(ξ, η) → IC → (ξ, η)` closes within `4·ε·max(1, |ξ|, |η|)` at f64 and at
// f32 (`ε` of that float). Scale: the read-back of the IC with every position multiplied by `2^k`, `k = ±30`, equals the
// unscaled read-back within `4·ε·max(1, |ξ|, |η|)` (a ratio of the state's own vectors, so it cannot depend on the size).
// Controls: a read-back that drops `δ` at 3:4:5 (the round trip must fail), and a read-back that is `ρ̃·λ̃` without the
// division by `|ρ̃|²`, which closes nothing at `k = 0` either, so the control asserts the scale arm alone with the true
// read-back at `k = 0` (the scale arm must fail).

fn free_fall_grid() -> Vec<[f64; 2]> {
    (0..33)
        .flat_map(|j| (0..33).map(move |i| [-1.5 + 0.09375 * i as f64, -1.5 + 0.09375 * j as f64]))
        .collect()
}

#[cfg(feature = "controls")]
fn read_back_without_division(ic: &kernel::decode::Ic<f64>) -> [f64; 2] {
    let (rho_t, lambda_t) = kernel::shape::weighted_jacobi(ic.r, ic.m);
    [
        rho_t[0] * lambda_t[0] + rho_t[1] * lambda_t[1],
        rho_t[0] * lambda_t[1] - rho_t[1] * lambda_t[0],
    ]
}

fn check_free_fall_round_trip(drop_delta: bool) {
    let mut worst = 0.0f64;
    for m in [[1.0; 3], [3.0, 4.0, 5.0]] {
        let m = normalised(m);
        for [xi, eta] in free_fall_grid() {
            let c = chart(m, xi, eta, false);
            let ic = c.decode::<Defaults, f64>(0.5, 0.5).ic;
            let mut got = plane_of_state(&ic);
            if drop_delta {
                got[0] -= offset(&mass::from_masses(ic.m));
            }
            let miss = (got[0] - xi).abs().max((got[1] - eta).abs())
                / (4.0 * f64::EPSILON * scale(xi, eta));
            worst = worst.max(miss);
            assert!(
                miss <= 1.0,
                "free-fall round trip at masses {m:?}, ({xi}, {eta}): misses by {miss:.2} of its 4 eps"
            );
            let c32 = ThirdBody::<f32> {
                m: m.map(|x| x as f32),
                q: [0.0; 4],
                centre: [xi as f32, eta as f32],
                half: [0.0; 2],
            };
            let d = c32.decode::<Defaults, f32>(0.5, 0.5);
            let mut g32 = plane_of_state(&d.ic);
            if drop_delta {
                g32[0] -= offset(&mass::from_masses(d.ic.m));
            }
            let (x32, y32) = (xi as f32, eta as f32);
            // The f32 chart holds masses at f32: the read-back inverts the f32 state's own masses.
            let miss32 = (g32[0] - x32).abs().max((g32[1] - y32).abs())
                / (4.0 * f32::EPSILON * 1.0f32.max(x32.abs()).max(y32.abs()));
            assert!(
                miss32 <= 1.0,
                "free-fall round trip at f32, masses {m:?}, ({xi}, {eta}): misses by {miss32:.2} of its 4 eps"
            );
        }
    }
    println!("free_fall_round_trip: f64 worst {worst:.2} of its 4 eps");
}

fn check_free_fall_scale(read: fn(&kernel::decode::Ic<f64>) -> [f64; 2]) {
    for m in [[1.0; 3], [3.0, 4.0, 5.0]] {
        let m = normalised(m);
        for [xi, eta] in free_fall_grid() {
            let ic = chart(m, xi, eta, false)
                .decode::<Defaults, f64>(0.5, 0.5)
                .ic;
            let base = read(&ic);
            for k in [-30, 30] {
                let f = 2.0f64.powi(k);
                let mut big = ic;
                big.r = big.r.map(|p| p.map(|x| x * f));
                let got = read(&big);
                let miss = (got[0] - base[0]).abs().max((got[1] - base[1]).abs())
                    / (4.0 * f64::EPSILON * scale(xi, eta));
                assert!(
                    miss <= 1.0,
                    "free-fall scale 2^{k} at masses {m:?}, ({xi}, {eta}): the read-back moves by {miss:.2} of its 4 eps"
                );
            }
        }
    }
}

#[test]
fn free_fall_round_trip() {
    check_free_fall_round_trip(false);
}

negative_control!(
    free_fall_round_trip,
    "a read-back that drops delta at 3:4:5",
    expected = "free-fall round trip",
    check_free_fall_round_trip(true)
);

#[test]
fn free_fall_scale() {
    check_free_fall_scale(plane_of_state);
}

negative_control!(
    free_fall_scale,
    "a read-back that is rho.lambda without dividing by |rho|^2",
    expected = "free-fall scale",
    {
        // The true read-back closes at k = 0 (above); only the scale arm sees the broken one.
        check_free_fall_round_trip(false);
        check_free_fall_scale(read_back_without_division);
    }
);
