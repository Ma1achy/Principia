//! The third-body pair's closed inverses (composition design § 8.2, § 8.3, § 12), at f64 and f32: the plane `(ξ, η)`
//! through the decode, the side ratios and the interior angles. Criteria, written before the first run:
//!
//! - **Plane** (state → `(ξ, η)` → state is the decode's inverse): `forward(inverse(x)) = x`, i.e. `plane_of(decode(x)) = x`,
//!   within `16·ε·max(1, |ξ|, |η|)/min(1, η)` per axis, on 441 grid points over the box `ξ ∈ [−½, ½]`,
//!   `η ∈ [0.05, 0.85]` inside the lens, at 3 mass sets, each at rest and at eq. 3's `q̄`. Each case reads back its
//!   `Holds`: the masses exactly, and `q/√ℓ = q̄` within `8ε`.
//! - **Sides**, **angles**: the row's inverse then its forward reproduces the row's value within `16·ε·max(1, |x|)/min(1, η)`.
//! - **Controls**, one named mutation per row that fires there: `d` dropped in the plane's inverse (fires at unequal
//!   masses); an exponent changed on the sides' `a²` (`a^1.9`); the angles' second cotangent taken as the first.
//! - V5 (do the angles and side ratios share the plane's entry, a warp word on it): they do iff their f32 worst is within
//!   the same budget as the plane's; the measured worsts are printed for the PR.
//!
//! - **Šuvakov plane** (`suvakov_plane_round_trip`): `velocity_of(decode_at(m₃, v)) = v` within `64·ε·max(1, |v|)` per axis,
//!   at f64 and f32, on 441 velocities over `[−1, 1]²` at each of the eight `m₃`, and the decode of the read-back
//!   velocity is the state within `64·ε·max(1, |x|)` in every float. Controls: the axes transposed; the outer partner
//!   crossed (bodies 0 and 2 swapped before the inverse). `suvakov_plane_off_chart`: a third-body state at `(0, 0)` and
//!   one at `(3/2, 0)` with `q̄_ρ` altered are off the chart; control: the tolerance opened to 10.

use kernel::chart::suvakov_plane;
use kernel::chart::third_body::{
    self, angles_of, decode_at, plane_from_angles, plane_from_sides, plane_of, sides_of,
};
use kernel::decode::mass::{self, Masses};
use kernel::generated::links::LinkReal;
use kernel::payload::PayloadReal;
use spirv_std::num_traits::Float;
use validation::negative_control;

#[derive(Clone, Copy, PartialEq)]
#[cfg_attr(not(feature = "controls"), allow(dead_code))]
enum Fault {
    None,
    NoD,
    SidesExponent,
    AnglesCot,
}

fn num<R: Float>(x: f64) -> R {
    R::from(x).unwrap()
}

/// Worst `miss/budget` per row over the sample, `[plane, sides, angles]`; `budget ≤ 1` passes.
fn sweep<R: LinkReal + PayloadReal + Float>(fault: Fault) -> [f64; 3] {
    let eps = R::epsilon().to_f64().unwrap();
    let mut worst = [0.0f64; 3];
    let mass_sets: [[f64; 3]; 3] = [
        [1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0],
        [0.5, 0.3, 0.2],
        [0.1, 0.6, 0.3],
    ];
    for m in mass_sets {
        let masses: Masses<R> = mass::from_masses([num(m[0]), num(m[1]), num(m[2])]);
        for q in [[0.0; 4], [0.0, 0.0, -0.0745, 0.0]] {
            for i in 0..21 {
                for j in 0..21 {
                    let xi = -0.5 + i as f64 / 20.0;
                    let eta = 0.05 + 0.8 * j as f64 / 20.0;
                    if (xi.abs() + 0.5).powi(2) + eta * eta > 1.0 {
                        continue;
                    }
                    let scale = xi.abs().max(eta).max(1.0);
                    let budget = 16.0 * eps * scale / eta.min(1.0);
                    let qr: [R; 4] = q.map(num);
                    let d = decode_at(&masses, num(xi), num(eta), qr);
                    // Holds: the masses exactly; q = √ℓ·q̄.
                    assert!(d.ic.m == masses.m, "the masses moved");
                    let k = third_body::ell(&masses, num::<R>(xi), num::<R>(eta)).sqrt();
                    for (a, qa) in qr.iter().enumerate() {
                        let back = (d.momentum.q[a] / k - *qa).abs().to_f64().unwrap();
                        assert!(back <= 8.0 * eps * 0.0745 + 1e-30, "q̄ not read back");
                    }
                    let mut got = plane_of(&masses, &d.ic);
                    if fault == Fault::NoD {
                        got[0] = got[0] - third_body::offset(&masses);
                    }
                    let miss = |g: R, w: f64| (g.to_f64().unwrap() - w).abs() / budget;
                    worst[0] = worst[0].max(miss(got[0], xi)).max(miss(got[1], eta));

                    let [a, b] = sides_of::<R>(num(xi), num(eta));
                    let [a_in, b_in] = match fault {
                        Fault::SidesExponent => [a.powf(num(1.9)), b.powf(num(1.9))],
                        _ => [a, b],
                    };
                    let [sx, se] = plane_from_sides(a_in, b_in);
                    let [a2, b2] = sides_of::<R>(sx, se);
                    let sb = |x: R, w: R| (x - w).abs().to_f64().unwrap() / budget;
                    worst[1] = worst[1].max(sb(a2, a)).max(sb(b2, b));

                    let [g0, g1] = angles_of::<R>(num(xi), num(eta));
                    let [ax, ae] = match fault {
                        Fault::AnglesCot => plane_from_angles(g0, g0),
                        _ => plane_from_angles(g0, g1),
                    };
                    let [h0, h1] = angles_of::<R>(ax, ae);
                    worst[2] = worst[2].max(sb(h0, g0)).max(sb(h1, g1));
                }
            }
        }
    }
    worst
}

fn check(row: usize, fault: Fault) {
    let w64 = sweep::<f64>(fault);
    let w32 = sweep::<f32>(fault);
    println!(
        "closed_inverse_round_trip: worst/budget [plane, sides, angles]: f64 {w64:?}, f32 {w32:?}"
    );
    let name = ["plane", "sides", "angles"][row];
    for (p, w) in [("f64", w64), ("f32", w32)] {
        assert!(
            w[row] <= 1.0,
            "the {name} round trip misses at {p}: {} of its budget",
            w[row]
        );
    }
}

#[test]
fn closed_inverse_round_trip() {
    check(0, Fault::None);
}
negative_control!(
    closed_inverse_round_trip,
    "d dropped in the plane's inverse",
    expected = "plane round trip misses",
    check(0, Fault::NoD)
);

#[test]
fn closed_inverse_round_trip_sides() {
    check(1, Fault::None);
}
negative_control!(
    closed_inverse_round_trip_sides,
    "an exponent changed on the sides",
    expected = "sides round trip misses",
    check(1, Fault::SidesExponent)
);

#[test]
fn closed_inverse_round_trip_angles() {
    check(2, Fault::None);
}
negative_control!(
    closed_inverse_round_trip_angles,
    "the second cotangent taken as the first",
    expected = "angles round trip misses",
    check(2, Fault::AnglesCot)
);

#[derive(Clone, Copy, PartialEq)]
#[cfg_attr(not(feature = "controls"), allow(dead_code))]
enum SuvakovFault {
    None,
    Transposed,
    CrossedPartner,
}

fn suvakov_sweep<R: LinkReal + PayloadReal + Float>(fault: SuvakovFault) {
    let eps = R::epsilon().to_f64().unwrap();
    let tol: R = num(1e3 * eps);
    let mut worst = 0.0f64;
    for m3 in [0.5, 0.75, 1.0, 2.0, 4.0, 5.0, 8.0, 10.0] {
        for i in 0..21 {
            for j in 0..21 {
                let v = [-1.0 + i as f64 / 10.0, -1.0 + j as f64 / 10.0];
                let vr: [R; 2] = v.map(num);
                let d = suvakov_plane::decode_at(num::<R>(m3), vr);
                let mut ic = d.ic;
                if fault == SuvakovFault::CrossedPartner {
                    ic.r.swap(0, 2);
                    ic.p.swap(0, 2);
                    ic.m.swap(0, 2);
                }
                let Some(mut back) = suvakov_plane::velocity_of(&ic, tol) else {
                    worst = f64::INFINITY;
                    continue;
                };
                if fault == SuvakovFault::Transposed {
                    back.swap(0, 1);
                }
                for a in 0..2 {
                    let miss = (back[a].to_f64().unwrap() - v[a]).abs()
                        / (64.0 * eps * v[a].abs().max(1.0));
                    worst = worst.max(miss);
                }
                let again = suvakov_plane::decode_at(num::<R>(m3), back).ic;
                for (x, y) in again
                    .r
                    .iter()
                    .chain(&again.p)
                    .flatten()
                    .zip(ic.r.iter().chain(&ic.p).flatten())
                {
                    let (x, y) = (x.to_f64().unwrap(), y.to_f64().unwrap());
                    worst = worst.max((x - y).abs() / (64.0 * eps * y.abs().max(1.0)));
                }
            }
        }
    }
    println!("suvakov_plane_round_trip: worst/budget {worst:.3} at ε = {eps:e}");
    assert!(worst <= 1.0, "the Šuvakov plane round trip misses: {worst}");
}

#[test]
fn suvakov_plane_round_trip() {
    suvakov_sweep::<f64>(SuvakovFault::None);
    suvakov_sweep::<f32>(SuvakovFault::None);
}
negative_control!(
    suvakov_plane_round_trip,
    "the axes transposed",
    expected = "round trip misses",
    suvakov_sweep::<f64>(SuvakovFault::Transposed)
);
negative_control!(
    suvakov_plane_round_trip_partner,
    "the outer partner crossed",
    expected = "round trip misses",
    suvakov_sweep::<f64>(SuvakovFault::CrossedPartner)
);

fn suvakov_off_chart(tol: f64) {
    let m = mass::from_masses([0.4f64, 0.2, 0.4]);
    let at = |xi: f64, q: [f64; 4]| third_body::decode_at(&m, xi, 0.0, q).ic;
    let on = suvakov_plane::decode_at(1.0, [0.3, 0.1]).ic;
    assert!(
        suvakov_plane::velocity_of(&on, tol).is_some(),
        "the chart's own state is refused"
    );
    // The outer masses unequal, everything else the chart's own.
    let mut lopsided = on;
    lopsided.m[2] *= 1.01;
    for ic in [at(0.0, [0.0; 4]), at(1.5, [0.2, 0.0, 0.1, 0.0]), lopsided] {
        assert!(
            suvakov_plane::velocity_of(&ic, tol).is_none(),
            "an off-chart state is accepted"
        );
    }
}

#[test]
fn suvakov_plane_off_chart() {
    suvakov_off_chart(1e-9);
}
negative_control!(
    suvakov_plane_off_chart,
    "the tolerance opened to 10",
    expected = "an off-chart state is accepted",
    suvakov_off_chart(10.0)
);
