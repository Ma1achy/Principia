//! The binary-plus-single scattering chart: its definitions (`b_max`, `v_crit`, the phase at pericentre passage, the
//! pull-in and its tidal error), its four axes as registry rows, and Heggie & Sweatman 1991's preset. CPU, f64.
//!
//! **Criteria, written before the first run.** Each test has a control: the same check on a state or a definition built
//! the obvious wrong way, which must fail.
//!
//! - `scattering_chart_pull_in`: over 5 setups (equal masses at `e = 0` and `0.5`; masses `(0.2, 0.3, 0.5)` and
//!   `(0.1, 0.1, 0.8)` at `e = 0`; `(0.4, 0.05, 0.55)` at `e = 0.3`) and starts spanning `v_∞/v_crit ∈ [0.2, 3]`,
//!   `b/b_max ∈ [−1, 1]` (with `0` and `±1`), every phase and orientation: the single is at `d₀` from the binary's centre
//!   of mass within `1e-12·d₀`; the total momentum is under `1e-13`; the single's relative orbit has specific energy
//!   `v_∞²/2` and angular momentum `b·v_∞`, each within `1e-11` of its scale (energy `max(v_∞², M/d₀)`). Control: the
//!   single arrives at `v_∞` and not `v₀` (the fall from infinity left out): the energy criterion fails.
//! - `scattering_chart_round_trip`: `read(decode(p)) = p` within `1e-10` (phase and orientation modulo `2π`, the
//!   orientation not for a circular binary), on the starts above. Control: a read that ignores the sign of `b`.
//! - `scattering_chart_phase`: the phase is the binary's mean anomaly when the single is at its pericentre. An independent
//!   oracle integrates the single's point-mass orbit and the binary's Kepler orbit together by RK4 (`dt = T_b/4000`, the
//!   crossing found by 60 bisections of the last step) from the state at `d₀` to the single's pericentre and reads the
//!   binary's mean anomaly from its elements there: it equals the start's phase within `1e-6`. Control: the phase read off
//!   the state with no flight time carried differs from it by more than `1e-3` somewhere.
//! - `scattering_chart_b_max`: at `|b/b_max| = 1` the single's pericentre, from its energy and angular momentum, is
//!   `q_max = 3a` within `1e-9` relative; at `b = 0` it is 0 (`< 1e-9 a`); smaller `|b|` has a smaller pericentre.
//!   Control: a `b_max` without gravitational focusing (`b_max = q_max`) puts the pericentre off `3a` by over 1%.
//! - `scattering_chart_v_crit`: at `v_∞/v_crit = 1` the total energy of the three bodies is zero up to the binary's
//!   quadrupole at `d₀`: `|E| ≤ 2 m₂ μ_b a²(1 + e)²/d₀³` (the quadrupole potential is at most `m₂ μ_b ρ²/R³`, the factor 2
//!   covering the octupole). Control: the `v_crit` of the binary's reduced mass in place of the single's puts `|E|` over
//!   that bound.
//! - `scattering_chart_tidal`: `ε(d₀) ≤ 1e-3` on the five setups, and the single's actual acceleration (from the three-body
//!   force, relative to the binary's centre of mass) differs from the point-mass one by at most `8ε(d₀)` of it at 64 binary
//!   phases; the largest ratio is printed. Control: the same at `d = 2a`, where `ε(d)` no longer bounds it.
//! - `scattering_chart_sign`: `b > 0` has the single's angular momentum along the binary's, `b < 0` against it, `b = 0`
//!   has the single's position and velocity parallel (`|R × V| < 1e-13·|R||V|`). Control: the sign flipped.
//! - `scattering_chart_pull_in_limit`: a start whose pericentre is beyond `d` is `BeyondPullIn`, one just inside is a
//!   state. Control: the same start at `1.01·` the pericentre refused.
//! - `scattering_chart_rows`: the four rows are registered, their forwards read a decoded start's numbers within `1e-10`,
//!   and each row's inverse sets its own number to `x` within `1e-10` and leaves the other three within `1e-9` (the
//!   orientation row has no inverse at a circular binary). Control: the phase row's inverse written into the orientation.
//! - `scattering_chart_axes`: the pair `(b/b_max, binary phase)` validates as a chart spec; the pair `(b/b_max, b/b_max)`
//!   does not. Control: a spec of two rows that do not validate accepted.
//! - `scattering_chart_heggie_sweatman`: the preset's equal masses, total energy zero up to the tidal bound of
//!   `scattering_chart_v_crit`, over its window's corners and centre. Control: `v_∞ = 1.5 v_crit`.

use std::f64::consts::{PI, TAU};

use engine::chart_authoring::registry::{AxisSpec, ChartSpec, Registry};
use engine::chart_authoring::scattering::{read, HeggieSweatman1991, Params, Refusal, Setup};
use engine::chart_authoring::validate::validate_spec;
use kernel::decode::Ic;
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
fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1]]
}

fn setups() -> Vec<Setup> {
    let mk = |m: [f64; 3], e: f64| {
        let s: f64 = m.iter().sum();
        Setup {
            m: m.map(|x| x / s),
            a: 1.0,
            e,
        }
    };
    vec![
        Setup::equal(0.0),
        Setup::equal(0.5),
        mk([0.2, 0.3, 0.5], 0.0),
        mk([0.1, 0.1, 0.8], 0.0),
        mk([0.4, 0.05, 0.55], 0.3),
    ]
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

fn starts(seed: u64) -> Vec<Params> {
    let mut g = Lcg(seed);
    let mut out = vec![
        Params {
            v_inf: 1.0,
            b: 0.0,
            phase: 0.3,
            orientation: 1.0,
        },
        Params {
            v_inf: 0.2,
            b: 1.0,
            phase: 5.0,
            orientation: 2.0,
        },
        Params {
            v_inf: 3.0,
            b: -1.0,
            phase: 1.0,
            orientation: 4.0,
        },
    ];
    for _ in 0..24 {
        out.push(Params {
            v_inf: g.next(0.2, 3.0),
            b: g.next(-1.0, 1.0),
            phase: g.next(0.0, TAU),
            orientation: g.next(0.0, TAU),
        });
    }
    out
}

/// The single's position and velocity about the binary's centre of mass, and the binary's relative vector and velocity,
/// from the bodies alone.
fn parts(ic: &Ic<f64>) -> (V, V, V, V) {
    let (m0, m1) = (ic.m[0], ic.m[1]);
    let mb = m0 + m1;
    let v = |i: usize| [ic.p[i][0] / ic.m[i], ic.p[i][1] / ic.m[i]];
    let c = |f: &dyn Fn(usize) -> V| {
        [
            (m0 * f(0)[0] + m1 * f(1)[0]) / mb,
            (m0 * f(0)[1] + m1 * f(1)[1]) / mb,
        ]
    };
    (
        sub(ic.r[2], c(&|i| ic.r[i])),
        sub(v(2), c(&|i| v(i))),
        sub(ic.r[1], ic.r[0]),
        sub(v(1), v(0)),
    )
}

fn angle_diff(a: f64, b: f64) -> f64 {
    (a - b + PI).rem_euclid(TAU) - PI
}

// ── The pull-in ──────────────────────────────────────────────────────────────────────────────────────────────────

/// Which build the pull-in check reads.
#[derive(Clone, Copy)]
#[cfg_attr(not(feature = "controls"), allow(dead_code))]
enum Fall {
    /// The decoder's.
    Decoded,
    /// The single's relative speed set to `v_∞`: no fall from infinity.
    NoFall,
}

fn check_pull_in(fall: Fall) {
    let mut worst = 0.0f64;
    for s in setups() {
        let mass: f64 = s.m.iter().sum();
        for p in starts(7) {
            let mut ic = s.decode(p).expect("a state");
            let v_inf = p.v_inf * s.v_crit();
            let b = p.b * s.b_max(v_inf);
            if matches!(fall, Fall::NoFall) {
                // The single's relative velocity scaled to `v_∞`, the binary's centre of mass recoiling to keep `Σp = 0`.
                let (_, v_rel, _, _) = parts(&ic);
                let k = v_inf / len(v_rel);
                let mb = ic.m[0] + ic.m[1];
                let old_vb = [
                    (ic.p[0][0] + ic.p[1][0]) / mb,
                    (ic.p[0][1] + ic.p[1][1]) / mb,
                ];
                let new_v2 = [
                    ic.p[2][0] / ic.m[2] - (1.0 - k) * v_rel[0] * mb / mass,
                    ic.p[2][1] / ic.m[2] - (1.0 - k) * v_rel[1] * mb / mass,
                ];
                let new_vb = [-ic.m[2] * new_v2[0] / mb, -ic.m[2] * new_v2[1] / mb];
                for c in 0..2 {
                    ic.p[2][c] = ic.m[2] * new_v2[c];
                    for i in 0..2 {
                        ic.p[i][c] += ic.m[i] * (new_vb[c] - old_vb[c]);
                    }
                }
            }
            let (r, v, _, _) = parts(&ic);
            let d = s.d0();
            let at = (len(r) - d).abs() / d;
            let p_tot = (0..2)
                .map(|c| (0..3).map(|i| ic.p[i][c]).sum::<f64>().abs())
                .fold(0.0, f64::max);
            let energy = 0.5 * dot(v, v) - mass / len(r);
            let e_miss = (energy - 0.5 * v_inf * v_inf).abs() / (v_inf * v_inf).max(mass / d);
            let h_miss = (cross(r, v).abs() - b.abs() * v_inf).abs() / (b.abs() * v_inf).max(1e-3);
            worst = worst.max(at / 1e-12).max(p_tot / 1e-13);
            assert!(at <= 1e-12, "the single is off d₀ by {at:e}");
            assert!(p_tot <= 1e-13, "the momentum is {p_tot:e}");
            assert!(
                e_miss <= 1e-11,
                "the single's energy is off the fall from infinity by {e_miss:e}"
            );
            assert!(h_miss <= 1e-11, "the angular momentum is off by {h_miss:e}");
        }
    }
    println!(
        "scattering_chart_pull_in: worst of distance and momentum {worst:.3} of its tolerance"
    );
}

#[test]
fn scattering_chart_pull_in() {
    check_pull_in(Fall::Decoded);
}

negative_control!(
    scattering_chart_pull_in,
    "the single arrives at v_∞ and not v₀: the fall from infinity left out",
    expected = "the single's energy is off the fall from infinity",
    check_pull_in(Fall::NoFall)
);

// ── Bad masses are refused ───────────────────────────────────────────────────────────────────────────────────────

fn check_bad_masses() {
    let p = Params {
        v_inf: 1.0,
        b: 0.5,
        phase: 1.0,
        orientation: 0.5,
    };
    for m in [[0.5, 0.5, -0.1], [0.5, 0.5, f64::NAN], [0.5, 0.5, 0.0]] {
        let s = Setup { m, a: 1.0, e: 0.3 };
        assert!(
            s.decode(p).is_err(),
            "a setup with masses {m:?} was decoded and not refused"
        );
    }
}

#[test]
fn scattering_chart_bad_masses() {
    check_bad_masses();
}

// The control decodes valid masses, which the check's assertion rejects as not refused.
negative_control!(
    scattering_chart_bad_masses,
    "valid masses are decoded, so the refusal assertion fires",
    expected = "was decoded and not refused",
    {
        let p = Params {
            v_inf: 1.0,
            b: 0.5,
            phase: 1.0,
            orientation: 0.5,
        };
        let s = Setup {
            m: [0.5, 0.5, 0.2],
            a: 1.0,
            e: 0.3,
        };
        assert!(
            s.decode(p).is_err(),
            "a setup with masses {:?} was decoded and not refused",
            s.m
        );
    }
);

// ── The round trip ───────────────────────────────────────────────────────────────────────────────────────────────

fn check_round_trip(ignore_sign: bool) {
    let mut worst = 0.0f64;
    for s in setups() {
        for p in starts(11) {
            let ic = s.decode(p).expect("a state");
            let got = read(&ic).expect("a binary and a single").params;
            let b = if ignore_sign { got.b.abs() } else { got.b };
            let mut miss = [
                (got.v_inf - p.v_inf).abs(),
                (b - p.b).abs(),
                angle_diff(got.phase, p.phase).abs(),
            ]
            .to_vec();
            if s.e > 0.0 {
                miss.push(angle_diff(got.orientation, p.orientation).abs());
            }
            let m = miss.into_iter().fold(0.0, f64::max);
            worst = worst.max(m);
            assert!(m <= 1e-10, "the start reads back off by {m:e}");
        }
    }
    println!("scattering_chart_round_trip: worst read-back miss {worst:e} (tolerance 1e-10)");
}

#[test]
fn scattering_chart_round_trip() {
    check_round_trip(false);
}

negative_control!(
    scattering_chart_round_trip,
    "a read that ignores the sign of b",
    expected = "the start reads back off",
    check_round_trip(true)
);

// ── The phase at pericentre passage, by integration ──────────────────────────────────────────────────────────────

/// The binary's mean anomaly read from its relative vector and velocity.
fn mean_anomaly(rho: V, rho_dot: V, mb: f64) -> f64 {
    let (r, h) = (len(rho), cross(rho, rho_dot));
    let e_vec = [
        rho_dot[1] * h / mb - rho[0] / r,
        -rho_dot[0] * h / mb - rho[1] / r,
    ];
    let e = len(e_vec);
    let eps = 0.5 * dot(rho_dot, rho_dot) - mb / r;
    let a = -mb / (2.0 * eps);
    if e < 1e-9 {
        return rho[1].atan2(rho[0]);
    }
    let omega = e_vec[1].atan2(e_vec[0]);
    let (c, s) = (omega.cos(), omega.sin());
    let in_peri = [c * rho[0] + s * rho[1], -s * rho[0] + c * rho[1]];
    let big = (in_peri[1] / (a * (1.0 - e * e).sqrt())).atan2(in_peri[0] / a + e);
    big - e * big.sin()
}

/// One RK4 step of the single's point-mass orbit (`R, V`, field `−M R/|R|³`) and the binary's (`ρ, ρ̇`, `−M_b ρ/|ρ|³`).
fn rk4(y: [f64; 8], dt: f64, mass: f64, mb: f64) -> [f64; 8] {
    let f = |y: &[f64; 8]| {
        let (r3, p3) = (
            (y[0] * y[0] + y[1] * y[1]).powf(1.5),
            (y[4] * y[4] + y[5] * y[5]).powf(1.5),
        );
        [
            y[2],
            y[3],
            -mass * y[0] / r3,
            -mass * y[1] / r3,
            y[6],
            y[7],
            -mb * y[4] / p3,
            -mb * y[5] / p3,
        ]
    };
    let add = |a: &[f64; 8], k: &[f64; 8], h: f64| std::array::from_fn(|i| a[i] + h * k[i]);
    let k1 = f(&y);
    let k2 = f(&add(&y, &k1, dt / 2.0));
    let k3 = f(&add(&y, &k2, dt / 2.0));
    let k4 = f(&add(&y, &k3, dt));
    std::array::from_fn(|i| y[i] + dt / 6.0 * (k1[i] + 2.0 * k2[i] + 2.0 * k3[i] + k4[i]))
}

/// The binary's mean anomaly when the single is at its pericentre, integrated from the state `ic`.
fn phase_by_integration(ic: &Ic<f64>) -> (f64, f64) {
    let mass: f64 = ic.m.iter().sum();
    let mb = ic.m[0] + ic.m[1];
    let (r, v, rho, rho_dot) = parts(ic);
    let a = -mb / (2.0 * (0.5 * dot(rho_dot, rho_dot) - mb / len(rho)));
    let period = TAU * (a * a * a / mb).sqrt();
    let dt = period / 4000.0;
    let mut y = [
        r[0], r[1], v[0], v[1], rho[0], rho[1], rho_dot[0], rho_dot[1],
    ];
    let radial = |y: &[f64; 8]| y[0] * y[2] + y[1] * y[3];
    for _ in 0..4_000_000 {
        let next = rk4(y, dt, mass, mb);
        if radial(&y) < 0.0 && radial(&next) >= 0.0 {
            let (mut lo, mut hi) = (0.0, dt);
            for _ in 0..60 {
                let mid = 0.5 * (lo + hi);
                if radial(&rk4(y, mid, mass, mb)) < 0.0 {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            let at = rk4(y, 0.5 * (lo + hi), mass, mb);
            return (
                mean_anomaly([at[4], at[5]], [at[6], at[7]], mb),
                at[1].atan2(at[0]),
            );
        }
        y = next;
    }
    panic!("the single never reached its pericentre");
}

#[derive(Clone, Copy)]
#[cfg_attr(not(feature = "controls"), allow(dead_code))]
enum Carry {
    /// The flight time to pericentre carried.
    Carried,
    /// The binary's mean anomaly read at `d₀` and called the phase.
    Uncarried,
}

fn check_phase(carry: Carry) {
    let mut worst = 0.0f64;
    let mut largest_gap = 0.0f64;
    for s in [Setup::equal(0.0), Setup::equal(0.5), setups()[4]] {
        // `b = 0` has no pericentre to integrate to.
        for p in starts(13).into_iter().filter(|p| p.b != 0.0).take(6) {
            let ic = s.decode(p).expect("a state");
            let (_, _, rho, rho_dot) = parts(&ic);
            let at_d0 = mean_anomaly(rho, rho_dot, ic.m[0] + ic.m[1]);
            let (at_pericentre, direction) = phase_by_integration(&ic);
            // A circular binary has no periapsis: its phase is its azimuth from the single's pericentre direction.
            let at_pericentre = if s.e == 0.0 {
                at_pericentre - direction
            } else {
                at_pericentre
            };
            let at_d0 = if s.e == 0.0 { at_d0 - direction } else { at_d0 };
            let want = match carry {
                Carry::Carried => at_pericentre,
                Carry::Uncarried => at_d0,
            };
            let miss = angle_diff(want, p.phase).abs();
            largest_gap = largest_gap.max(angle_diff(at_d0, p.phase).abs());
            worst = worst.max(miss);
            assert!(
                miss <= 1e-6,
                "the phase at pericentre passage is off by {miss:e}"
            );
        }
    }
    println!("scattering_chart_phase: worst miss {worst:e} (tolerance 1e-6); the flight carries the phase up to {largest_gap:.3} rad");
}

#[test]
fn scattering_chart_phase() {
    check_phase(Carry::Carried);
}

negative_control!(
    scattering_chart_phase,
    "the binary's phase read at d₀, no flight time carried",
    expected = "the phase at pericentre passage is off",
    check_phase(Carry::Uncarried)
);

// ── b_max ────────────────────────────────────────────────────────────────────────────────────────────────────────

/// The single's pericentre from its energy and angular momentum alone.
fn pericentre(ic: &Ic<f64>) -> f64 {
    let (r, v, _, _) = parts(ic);
    let mass: f64 = ic.m.iter().sum();
    let h = cross(r, v);
    let eps = 0.5 * dot(v, v) - mass / len(r);
    let e = (1.0 + 2.0 * eps * h * h / (mass * mass)).sqrt();
    h * h / mass / (1.0 + e)
}

fn check_b_max(focusing: bool) {
    for s in setups() {
        for v in [0.3, 1.0, 2.5] {
            let scale = if focusing {
                1.0
            } else {
                s.q_max() / s.b_max(v * s.v_crit())
            };
            let at_max = s
                .decode(Params {
                    v_inf: v,
                    b: scale,
                    phase: 0.4,
                    orientation: 0.9,
                })
                .expect("a state");
            let miss = (pericentre(&at_max) - 3.0 * s.a).abs() / (3.0 * s.a);
            assert!(miss <= 1e-9, "b_max's pericentre is off 3a by {miss:e}");
            let radial = s
                .decode(Params {
                    v_inf: v,
                    b: 0.0,
                    phase: 0.4,
                    orientation: 0.9,
                })
                .expect("a state");
            assert!(pericentre(&radial) < 1e-9 * s.a, "b = 0 is not radial");
            let mut last = 0.0;
            for b in [0.1, 0.3, 0.6, 0.9] {
                let q = pericentre(
                    &s.decode(Params {
                        v_inf: v,
                        b,
                        phase: 0.4,
                        orientation: 0.9,
                    })
                    .expect("a state"),
                );
                assert!(q > last, "the pericentre does not grow with b");
                last = q;
            }
        }
    }
}

#[test]
fn scattering_chart_b_max() {
    check_b_max(true);
}

negative_control!(
    scattering_chart_b_max,
    "a b_max without gravitational focusing",
    expected = "b_max's pericentre is off 3a",
    check_b_max(false)
);

// ── v_crit and the total energy ──────────────────────────────────────────────────────────────────────────────────

fn total_energy(ic: &Ic<f64>) -> f64 {
    let k: f64 = (0..3).map(|i| 0.5 * dot(ic.p[i], ic.p[i]) / ic.m[i]).sum();
    let u: f64 = [(0, 1), (0, 2), (1, 2)]
        .iter()
        .map(|&(i, j)| ic.m[i] * ic.m[j] / len(sub(ic.r[i], ic.r[j])))
        .sum();
    k - u
}

fn quadrupole_bound(s: &Setup) -> f64 {
    let mb = s.m[0] + s.m[1];
    let mu = s.m[0] * s.m[1] / mb;
    let reach = s.a * (1.0 + s.e);
    2.0 * s.m[2] * mu * reach * reach / s.d0().powi(3)
}

fn check_v_crit(wrong: bool) {
    for s in setups() {
        let mb = s.m[0] + s.m[1];
        let wrong_crit = {
            // The binary's reduced mass in the single's place: `½μ_b v² = m₀m₁/(2a)`.
            let mu_b = s.m[0] * s.m[1] / mb;
            (s.m[0] * s.m[1] / (s.a * mu_b)).sqrt()
        };
        let v = if wrong { wrong_crit / s.v_crit() } else { 1.0 };
        for b in [0.0, 0.5, -0.8] {
            let ic = s
                .decode(Params {
                    v_inf: v,
                    b,
                    phase: 1.1,
                    orientation: 2.2,
                })
                .expect("a state");
            let e = total_energy(&ic).abs();
            assert!(
                e <= quadrupole_bound(&s),
                "the total energy is {e:e} at v_crit, not zero to the tidal bound"
            );
        }
    }
}

#[test]
fn scattering_chart_v_crit() {
    check_v_crit(false);
}

negative_control!(
    scattering_chart_v_crit,
    "the binary's reduced mass in v_crit in place of the single's",
    expected = "the total energy is",
    check_v_crit(true)
);

// ── The tidal error ──────────────────────────────────────────────────────────────────────────────────────────────

/// The relative acceleration of the single against the binary's centre of mass, from the three-body force, and the
/// point mass's, the larger over the point mass's.
fn acceleration_miss(ic: &Ic<f64>) -> f64 {
    let acc = |i: usize| {
        let mut a = [0.0, 0.0];
        for j in 0..3 {
            if j != i {
                let d = sub(ic.r[j], ic.r[i]);
                let r3 = len(d).powi(3);
                a[0] += ic.m[j] * d[0] / r3;
                a[1] += ic.m[j] * d[1] / r3;
            }
        }
        a
    };
    let mb = ic.m[0] + ic.m[1];
    let c: V = [
        (ic.m[0] * acc(0)[0] + ic.m[1] * acc(1)[0]) / mb,
        (ic.m[0] * acc(0)[1] + ic.m[1] * acc(1)[1]) / mb,
    ];
    let (r, _, _, _) = parts(ic);
    let mass: f64 = ic.m.iter().sum();
    let actual = sub(acc(2), c);
    let point = [-mass * r[0] / len(r).powi(3), -mass * r[1] / len(r).powi(3)];
    len(sub(actual, point)) / len(point)
}

fn check_tidal(distance_over_a: Option<f64>) {
    let mut worst = 0.0f64;
    for s in setups() {
        let d = distance_over_a.map_or(s.d0(), |x| x * s.a);
        assert!(
            distance_over_a.is_some() || s.tidal_error(d) <= 1e-3,
            "ε(d₀) is {:e}",
            s.tidal_error(d)
        );
        for k in 0..64 {
            let p = Params {
                v_inf: 1.0,
                b: 0.2,
                phase: TAU * f64::from(k) / 64.0,
                orientation: 0.7,
            };
            let ic = s.decode_at(p, d).expect("a state");
            let ratio = acceleration_miss(&ic) / s.tidal_error(d);
            worst = worst.max(ratio);
            assert!(
                ratio <= 8.0,
                "the tidal acceleration is {ratio:.2}× ε, past 8×"
            );
        }
    }
    println!("scattering_chart_tidal: largest actual/ε ratio {worst:.3} (criterion ≤ 8)");
}

#[test]
fn scattering_chart_tidal() {
    check_tidal(None);
}

negative_control!(
    scattering_chart_tidal,
    "the same at d = 2a, where ε(d) no longer bounds the miss",
    expected = "the tidal acceleration is",
    check_tidal(Some(2.0))
);

// ── The sense of b ───────────────────────────────────────────────────────────────────────────────────────────────

fn check_sign(flip: bool) {
    for s in setups() {
        for b in [0.4, -0.4] {
            let ic = s
                .decode(Params {
                    v_inf: 1.0,
                    b,
                    phase: 0.8,
                    orientation: 0.3,
                })
                .expect("a state");
            let (r, v, rho, rho_dot) = parts(&ic);
            let (h_single, h_binary) = (cross(r, v), cross(rho, rho_dot));
            let prograde = h_single * h_binary > 0.0;
            assert!(prograde == ((b > 0.0) != flip), "the sense of b is wrong");
        }
        let radial = s
            .decode(Params {
                v_inf: 1.0,
                b: 0.0,
                phase: 0.8,
                orientation: 0.3,
            })
            .expect("a state");
        let (r, v, _, _) = parts(&radial);
        assert!(
            cross(r, v).abs() < 1e-13 * len(r) * len(v),
            "b = 0 has a tangential velocity"
        );
    }
}

#[test]
fn scattering_chart_sign() {
    check_sign(false);
}

negative_control!(
    scattering_chart_sign,
    "the sense of b flipped",
    expected = "the sense of b is wrong",
    check_sign(true)
);

// ── The pull-in's limit ──────────────────────────────────────────────────────────────────────────────────────────

fn check_limit(slack: f64) {
    let s = Setup::equal(0.0);
    let p = Params {
        v_inf: 1.0,
        b: 1.0,
        phase: 0.0,
        orientation: 0.0,
    };
    let at_max = s.decode(p).expect("a state");
    let q = pericentre(&at_max);
    assert_eq!(
        s.decode_at(p, q * 0.99),
        Err(Refusal::BeyondPullIn),
        "no refusal inside the pericentre"
    );
    assert!(
        s.decode_at(p, q * slack).is_ok(),
        "a start at {slack}× its pericentre is refused"
    );
}

#[test]
fn scattering_chart_pull_in_limit() {
    check_limit(1.01);
}

negative_control!(
    scattering_chart_pull_in_limit,
    "a start at 0.5× its pericentre expected to be a state",
    expected = "is refused",
    check_limit(0.5)
);

// ── The rows ─────────────────────────────────────────────────────────────────────────────────────────────────────

const NAMES: [&str; 4] = ["v_∞/v_crit", "b/b_max", "binary phase", "orientation u"];

fn component(p: &Params, i: usize) -> f64 {
    [p.v_inf, p.b, p.phase, p.orientation][i]
}

fn check_rows(swap_inverse: bool) {
    let registry = Registry::standard();
    for s in [Setup::equal(0.0), Setup::equal(0.4)] {
        for p in starts(17).into_iter().take(8) {
            let ic = s.decode(p).expect("a state");
            for (i, name) in NAMES.iter().enumerate() {
                let row = registry.row(name).expect("a registered row");
                let now = (row.forward.expect("a forward"))(&ic);
                let circular = s.e == 0.0;
                if i == 3 && circular {
                    assert_eq!(now, 0.0, "a circular binary reads orientation 0");
                    assert!(
                        (row.invert.expect("an inverse"))(&ic, 1.0).is_none(),
                        "the circular orientation has an inverse"
                    );
                    continue;
                }
                let miss = if i >= 2 {
                    angle_diff(now, component(&p, i)).abs()
                } else {
                    (now - component(&p, i)).abs()
                };
                assert!(
                    miss <= 1e-10,
                    "{name}: the forward reads {now}, the start has {}",
                    component(&p, i)
                );
                let target = [0.7, 0.35, 2.5, 4.0][i];
                let which = if swap_inverse && i == 3 { 2 } else { i };
                let inv = registry
                    .row(NAMES[which])
                    .expect("a row")
                    .invert
                    .expect("an inverse");
                let out = inv(&ic, target).expect("a state");
                let got = read(&out).expect("a start").params;
                for (j, _) in NAMES.iter().enumerate() {
                    if j == 3 && circular {
                        continue;
                    }
                    let want = if j == i { target } else { component(&p, j) };
                    let have = component(&got, j);
                    let m = if j >= 2 {
                        angle_diff(have, want).abs()
                    } else {
                        (have - want).abs()
                    };
                    assert!(
                        m <= 1e-9,
                        "{name}: the inverse leaves {} off by {m:e}",
                        NAMES[j]
                    );
                }
            }
        }
    }
    assert!(Registry::with([]).is_ok(), "the rows pass the row check");
}

#[test]
fn scattering_chart_rows() {
    check_rows(false);
}

negative_control!(
    scattering_chart_rows,
    "the phase row's inverse written into the orientation",
    expected = "the inverse leaves",
    check_rows(true)
);

// ── The axes as a chart spec ─────────────────────────────────────────────────────────────────────────────────────

fn check_axes(second: &str) {
    let registry = Registry::standard();
    let spec = ChartSpec::new(AxisSpec::pick("b/b_max"), AxisSpec::pick(second), [0.0; 8]);
    assert!(
        validate_spec(&registry, &spec).is_ok(),
        "the pair is refused: {:?}",
        validate_spec(&registry, &spec).err()
    );
}

#[test]
fn scattering_chart_axes() {
    check_axes("binary phase");
    check_axes("v_∞/v_crit");
}

negative_control!(
    scattering_chart_axes,
    "b/b_max against itself accepted",
    expected = "the pair is refused",
    check_axes("b/b_max")
);

// ── Heggie & Sweatman 1991 ───────────────────────────────────────────────────────────────────────────────────────

fn check_heggie_sweatman(v: f64) {
    let preset = HeggieSweatman1991::new();
    let s = preset.setup;
    assert!(
        s.m.iter().all(|m| (m - 1.0 / 3.0).abs() < 1e-15),
        "the masses are not equal"
    );
    assert_eq!(
        preset.axes(),
        ["b/b_max", "binary phase"],
        "the preset's axes"
    );
    let [b_win, phase_win] = preset.window();
    for b in [b_win[0], 0.0, b_win[1]] {
        for phase in [
            phase_win[0],
            0.5 * (phase_win[0] + phase_win[1]),
            phase_win[1],
        ] {
            let ic = s
                .decode(Params {
                    v_inf: v * preset.centre.v_inf,
                    b,
                    phase,
                    orientation: preset.centre.orientation,
                })
                .expect("a state");
            let e = total_energy(&ic).abs();
            assert!(
                e <= quadrupole_bound(&s),
                "the preset's total energy is {e:e}, not zero"
            );
        }
    }
}

#[test]
fn scattering_chart_heggie_sweatman() {
    check_heggie_sweatman(1.0);
}

negative_control!(
    scattering_chart_heggie_sweatman,
    "v_∞ = 1.5 v_crit: the energy is not zero",
    expected = "the preset's total energy is",
    check_heggie_sweatman(1.5)
);

// ── The measurement: Heggie & Sweatman's plane, integrated, with f_col ───────────────────────────────────────────────

/// `ic` rescaled to `I = Σ mᵢ|rᵢ|² = 1` about the centre of mass at `G = 1`: lengths by `1/√I`, momenta by `√√I`, as the
/// decoder's output is, which the CPU field's march expects.
fn rescaled(ic: &Ic<f64>) -> Ic<f64> {
    let inertia: f64 = (0..3).map(|i| ic.m[i] * dot(ic.r[i], ic.r[i])).sum();
    let length = inertia.sqrt();
    let mut out = *ic;
    for i in 0..3 {
        for c in 0..2 {
            out.r[i][c] = ic.r[i][c] / length;
            out.p[i][c] = ic.p[i][c] * length.sqrt();
        }
    }
    out
}

/// The outcome of every pixel of an `n × n` map of the preset's window, `None` for a pixel with no state.
fn map(n: usize, beyond_pull_in: bool) -> Vec<Option<(u32, u32)>> {
    use engine::field::{boundaries, heggie_params, outcome};
    use engine::first_slice::{narrow, uniforms};
    let preset = HeggieSweatman1991::new();
    let [b_win, phase_win] = preset.window();
    let horizon = 50.0;
    let radius = uniforms(horizon).expect("the default horizon").radius;
    let params = heggie_params();
    let k = boundaries(horizon, &params);
    let mut out = Vec::new();
    for j in 0..n {
        for i in 0..n {
            let b = b_win[0] + (b_win[1] - b_win[0]) * (i as f64 + 0.5) / n as f64;
            let phase = phase_win[0] + (phase_win[1] - phase_win[0]) * (j as f64 + 0.5) / n as f64;
            let p = Params {
                phase,
                b,
                ..preset.centre
            };
            let state = if beyond_pull_in {
                preset.setup.decode_at(p, 0.5)
            } else {
                preset.setup.decode(p)
            };
            out.push(state.ok().map(|ic| {
                let o = outcome(&narrow(&rescaled(&ic)), None, radius, k, &params);
                (o.state, o.detail)
            }));
        }
    }
    out
}

fn check_map(beyond_pull_in: bool) {
    use engine::f_col::{f_col, is_regular};
    let n = 8;
    let pixels = map(n, beyond_pull_in);
    assert!(
        pixels.iter().all(Option::is_some),
        "a pixel of the preset's window has no state"
    );
    let classes: Vec<(u32, u32)> = pixels.into_iter().flatten().collect();
    let f = f_col(&classes, n, n);
    let regular = f.iter().filter(|&&x| is_regular(x)).count();
    let mut distinct = classes.clone();
    distinct.sort_unstable();
    distinct.dedup();
    println!(
        "scattering_chart_map: {n}×{n} pixels of Heggie & Sweatman's plane, {} outcome classes, {regular} of {} pixels regular (f_col > 2/3), mean f_col {:.3}",
        distinct.len(),
        n * n,
        f.iter().sum::<f64>() / f.len() as f64
    );
}

#[test]
fn scattering_chart_map() {
    check_map(false);
}

negative_control!(
    scattering_chart_map,
    "the pull-in at 0.5a, inside the binary: no pixel has a state",
    expected = "has no state",
    check_map(true)
);
