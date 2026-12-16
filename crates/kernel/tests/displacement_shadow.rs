//! The FTLE shadow's joint step on the default occupant, Heggie × RK4 (`kernel::regularisation::heggie_joint`;
//! dd_integrator §3.8, "Heggie × RK4's joint step and its displacement"):
//! - `displacement_shadow_same_time`: on a joint-step run, at every renormalisation the shadow's elapsed physical time
//!   equals the sample's, bit for bit, at f32 and f64, on three orbits, the clocks having moved apart between;
//!   control: a renormalisation that rescales without resynchronising, the shadow advanced by the sample's `Δτ` alone.
//! - `displacement_shadow_sample_bitwise`: the joint step leaves the sample exactly RK4's step on Heggie's system,
//!   at f32 and f64; control: held against KDK's.
//! - `displacement_shadow_equal_time_separation`: the resynchronised `J·δy` is the separation of an absolute shadow,
//!   marched on its own and brought to the sample's physical time, to second order in the separation; control: `J·δy`
//!   read without the resynchronisation.
//! - `displacement_shadow_frozen_energy`: the joint step's `δy` is the absolute shadow's state less the sample's, the
//!   shadow marched under its own frozen energy, but for rounding; control: the displacement's `δh` dropped.
//! - `displacement_shadow_tangent`: `J` against a central difference of the return to the Cartesian state, with the
//!   floor at `TINY` off, on, and at the kink; `J` after the start the Cartesian offset in the centre-of-mass frame;
//!   control: `J` read at twice the displacement.
//! - `displacement_shadow_resync`: `J` of the resynchronised displacement is §3.8's Cartesian rule,
//!   `δx − f(x)·δt`; control: `δt` zeroed with no move.
//! - `displacement_shadow_rescale`: the rescaled displacement's `‖J·δy‖` is `δ₀`, its `δt` scaled, its `δh` the rescaled
//!   shadow's energy offset; control: `δh` kept from before the rescale.
//!
//! Each test has a registered negative control naming the panic it expects.

use kernel::driver::benettin::offset;
use kernel::occupant::State;
use kernel::regularisation::az::AzReal;
use kernel::regularisation::form::{Flow, Form};
use kernel::regularisation::heggie::{register, HgP, HgQ, HgRegistered, HgSystem, DEFAULT_TIME};
use kernel::regularisation::heggie_joint::{
    cartesian, joint_step, renormalise, rescale, resynchronise, separation, start, HgDisplacement,
};
use validation::measure::benettin::{burrau, figure_eight};
use validation::negative_control;

// ── Fixtures ───────────────────────────────────────────────────────────────────────────────────────────────────

/// A precision the tests run at.
trait P: AzReal + Into<f64> {
    fn of(x: f64) -> Self;
}

impl P for f32 {
    fn of(x: f64) -> f32 {
        x as f32
    }
}

impl P for f64 {
    fn of(x: f64) -> f64 {
        x
    }
}

/// A generic bound triple at unequal masses `(1, 0.8, 1.3)`, moved to its centre of mass and momentum.
fn triple() -> State<f64> {
    let m = [1.0, 0.8, 1.3];
    let r = [[-0.6, 0.1], [0.5, -0.35], [0.15, 0.6]];
    let vel = [[0.05, 0.3], [-0.25, -0.1], [0.1, -0.2]];
    let total: f64 = m.iter().sum();
    let rc = [0, 1].map(|c| (0..3).map(|i| m[i] * r[i][c]).sum::<f64>() / total);
    let pc = [0, 1].map(|c| (0..3).map(|i| m[i] * vel[i][c]).sum::<f64>());
    State {
        m,
        r: [0, 1, 2].map(|i| [0, 1].map(|c| r[i][c] - rc[c])),
        p: [0, 1, 2].map(|i| [0, 1].map(|c| m[i] * vel[i][c] - m[i] * pc[c] / total)),
    }
}

/// The fixture states, in the centre-of-mass frame: Burrau's rest start, the figure-eight and [`triple`].
fn states() -> Vec<State<f64>> {
    let ic = |o: validation::measure::benettin::Orbit| State {
        m: o.ic.m,
        r: o.ic.r,
        p: o.ic.p,
    };
    vec![ic(burrau()), ic(figure_eight(1.0)), triple()]
}

/// `s` at `R`.
fn cast<R: P>(s: &State<f64>) -> State<R> {
    State {
        m: s.m.map(R::of),
        r: s.r.map(|v| v.map(R::of)),
        p: s.p.map(|v| v.map(R::of)),
    }
}

/// The floor `TINY` the tests register with: below every `Rᵢ` the runs reach.
fn tiny<R: P>() -> R {
    R::of(1e-30)
}

/// `s` registered under Heggie's default time transformation (Eq. 22).
fn registered<R: P>(s: &State<f64>) -> HgRegistered<R> {
    register(&cast::<R>(s), tiny(), DEFAULT_TIME)
}

/// §3.8's Cartesian offset `‖δ₀‖·u`.
fn offset_of<R: P>(m: [R; 3], delta_0: R) -> State<R> {
    let zero = State {
        m,
        r: [[R::default(); 2]; 3],
        p: [[R::default(); 2]; 3],
    };
    offset(&zero, delta_0)
}

/// The physical step each joint step of a run is sized to: `dτ = PHYS_STEP / g(y)`.
const PHYS_STEP: f64 = 1e-3;

/// `dτ` for the sample at `q`: `PHYS_STEP / (dt/dτ)`.
fn dtau<R: P>(system: &HgSystem<R>, q: &HgQ<R>) -> R {
    R::of(PHYS_STEP) / system.dt_dtau(q)
}

/// A state's twelve components at f64.
fn flat<R: P>(s: &State<R>) -> Vec<f64> {
    s.r.iter()
        .chain(s.p.iter())
        .flatten()
        .map(|&x| x.into())
        .collect()
}

/// The Euclidean norm of a flat vector.
fn norm(x: &[f64]) -> f64 {
    x.iter().map(|v| v * v).sum::<f64>().sqrt()
}

/// `‖a − b‖ / ‖b‖`.
fn rel(a: &[f64], b: &[f64]) -> f64 {
    let d: Vec<f64> = a.iter().zip(b).map(|(x, y)| x - y).collect();
    norm(&d) / norm(b)
}

/// The regularised components `(Q, t, P)` at f64.
fn reg<R: P>(q: &HgQ<R>, p: &HgP<R>) -> Vec<f64> {
    q.q.iter()
        .flatten()
        .chain(core::iter::once(&q.t))
        .chain(p.p.iter().flatten())
        .map(|&x| x.into())
        .collect()
}

/// A renormalisation: the displacement after it and the `δ` it read.
type Renorm<R> =
    fn(&HgSystem<R>, &HgQ<R>, &HgP<R>, &HgDisplacement<R>, R) -> (HgDisplacement<R>, R);

// ── displacement_shadow_same_time ──────────────────────────────────────────────────────────────────────────────

/// A joint-step run of each fixture at `R`: `‖δ₀‖ = 1e-5`, 2000 joint steps of `dτ = PHYS_STEP/g`, renormalised by
/// `renorm` every 50. At each renormalisation the shadow's elapsed physical time, the sample's clock plus `δt`, must
/// be the sample's, bit for bit; over the run the clocks must have moved apart before some renormalisation.
fn check_same_time<R: P>(renorm: Renorm<R>) {
    for s in states() {
        let HgRegistered {
            system,
            mut q,
            mut p,
        } = registered::<R>(&s);
        let delta_0 = R::of(1e-5);
        let mut d = start(&system, &q, &p, &offset_of(system.m, delta_0));
        let (mut renorms, mut apart) = (0, false);
        for n in 1..=2000 {
            let h = dtau(&system, &q);
            (q, p, d) = joint_step(&system, &q, &p, &d, h);
            if n % 50 == 0 {
                apart |= d.q.t != R::default();
                (d, _) = renorm(&system, &q, &p, &d, delta_0);
                let shadow_t = q.t + d.q.t;
                assert!(
                    shadow_t.into().to_bits() == q.t.into().to_bits(),
                    "the shadow's elapsed physical time {:e} is not the sample's {:e}",
                    shadow_t.into(),
                    q.t.into()
                );
                renorms += 1;
            }
        }
        assert_eq!(renorms, 40, "the renormalisations");
        assert!(apart, "the run never moved the clocks apart");
    }
}

#[test]
fn displacement_shadow_same_time() {
    check_same_time::<f32>(renormalise);
    check_same_time::<f64>(renormalise);
}

negative_control!(
    displacement_shadow_same_time,
    "a renormalisation that rescales without resynchronising leaves the shadow at its own Δτ's time",
    expected = "is not the sample's",
    check_same_time::<f64>(rescale)
);

// ── displacement_shadow_sample_bitwise ─────────────────────────────────────────────────────────────────────────

/// Along a 300-step joint run of each fixture at `R`, every joint step's sample is `form`'s step from the same state,
/// bit for bit.
fn check_bitwise<R: P>(form: Form) {
    for s in states() {
        let HgRegistered {
            system,
            mut q,
            mut p,
        } = registered::<R>(&s);
        let mut d = start(&system, &q, &p, &offset_of(system.m, R::of(1e-4)));
        for _ in 0..300 {
            let h = dtau(&system, &q);
            let (sq, sp) = form.step(&system, &q, &p, h);
            (q, p, d) = joint_step(&system, &q, &p, &d, h);
            let bits = |x: Vec<f64>| x.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
            assert!(
                bits(reg(&q, &p)) == bits(reg(&sq, &sp)),
                "the joint step's sample is not its RK4 step's"
            );
        }
    }
}

#[test]
fn displacement_shadow_sample_bitwise() {
    check_bitwise::<f32>(Form::Rk4);
    check_bitwise::<f64>(Form::Rk4);
}

negative_control!(
    displacement_shadow_sample_bitwise,
    "the joint step held against KDK's step on Heggie's system",
    expected = "is not its RK4 step's",
    check_bitwise::<f64>(Form::Kdk)
);

// ── displacement_shadow_equal_time_separation ──────────────────────────────────────────────────────────────────

/// What the run reads as the Cartesian displacement at a renormalisation.
type Read = fn(&HgSystem<f64>, &HgQ<f64>, &HgP<f64>, &HgDisplacement<f64>) -> State<f64>;

/// The resynchronised `J·δy`, §3.8's read.
fn resynced(s: &HgSystem<f64>, q: &HgQ<f64>, p: &HgP<f64>, d: &HgDisplacement<f64>) -> State<f64> {
    cartesian(s, q, p, &resynchronise(s, q, p, d))
}

/// `J·δy` as carried, no resynchronisation: the control's read.
#[cfg(feature = "controls")]
fn unsynced(s: &HgSystem<f64>, q: &HgQ<f64>, p: &HgP<f64>, d: &HgDisplacement<f64>) -> State<f64> {
    cartesian(s, q, p, d)
}

/// At f64, `‖δ₀‖ = 1e-7`: over ten intervals of 100 joint steps of each fixture, an absolute shadow started at each
/// interval's `y + δy` with its own system (energy `h + δh`) is marched by the same `dτ`s, then by one RK4 step of
/// `(t − t')/g(y')` to the sample's clock `t`. Its Cartesian state less the sample's must be `read`'s displacement
/// within `1e-4` relative: the resynchronisation's dropped terms are second order in the separation, `O(δ)` relative,
/// about `1e-5` at the separations reached, and the absolute difference's rounding `ε·‖x‖/δ`, about `1e-9`.
/// [`separation`] must read that norm within the same bound.
fn check_equal_time(read: Read) {
    for s in states() {
        let HgRegistered {
            system,
            mut q,
            mut p,
        } = registered::<f64>(&s);
        let delta_0 = 1e-7;
        let mut d = start(&system, &q, &p, &offset_of(system.m, delta_0));
        for _ in 0..10 {
            let shadow = HgSystem {
                h: system.h + d.h,
                ..system
            };
            let mut sq = HgSystem::q_add(&q, 1.0, &d.q);
            let mut sp = HgSystem::p_add(&p, 1.0, &d.p);
            for _ in 0..100 {
                let h = dtau(&system, &q);
                (sq, sp) = Form::Rk4.step(&shadow, &sq, &sp, h);
                (q, p, d) = joint_step(&system, &q, &p, &d, h);
            }
            let back = (q.t - sq.t) / shadow.dt_dtau(&sq);
            let (eq, ep) = Form::Rk4.step(&shadow, &sq, &sp, back);
            let sep: Vec<f64> = flat(&shadow.image(&eq, &ep))
                .iter()
                .zip(flat(&system.image(&q, &p)))
                .map(|(a, b)| a - b)
                .collect();
            let err = rel(&flat(&read(&system, &q, &p, &d)), &sep);
            assert!(
                err < 1e-4,
                "J·δy is not the shadow's separation at the sample's time: {err:.3e} relative"
            );
            let read_err = (separation(&system, &q, &p, &d) - norm(&sep)).abs() / norm(&sep);
            assert!(read_err < 1e-4, "the read's δ misses by {read_err:.3e}");
            (d, _) = renormalise(&system, &q, &p, &d, delta_0);
        }
    }
}

#[test]
fn displacement_shadow_equal_time_separation() {
    check_equal_time(resynced);
}

negative_control!(
    displacement_shadow_equal_time_separation,
    "J·δy read with δt carried, the flow component ẋ·δt left in",
    expected = "is not the shadow's separation at the sample's time",
    check_equal_time(unsynced)
);

// ── displacement_shadow_frozen_energy ──────────────────────────────────────────────────────────────────────────

/// At f64, `‖δ₀‖ = 1e-6`: over 200 joint steps of each fixture, `δy` (positions, clock and momenta) must be the
/// absolute shadow's state less the sample's within `1e-6` relative, the shadow started at `y + δy₀` and marched by RK4
/// under its own system, energy `h + δh`: the stages are the same and only the rounding of the two subtractions
/// differs, `ε·‖y‖/‖δy‖`, about `1e-10` a step. `keep_h` false drops `δh` from the joint step's displacement, the
/// control's.
fn check_frozen_energy(keep_h: bool) {
    for s in states() {
        let HgRegistered {
            system,
            mut q,
            mut p,
        } = registered::<f64>(&s);
        let d0 = start(&system, &q, &p, &offset_of(system.m, 1e-6));
        let shadow = HgSystem {
            h: system.h + d0.h,
            ..system
        };
        let mut sq = HgSystem::q_add(&q, 1.0, &d0.q);
        let mut sp = HgSystem::p_add(&p, 1.0, &d0.p);
        let mut d = HgDisplacement {
            h: if keep_h { d0.h } else { 0.0 },
            ..d0
        };
        for _ in 0..200 {
            let h = dtau(&system, &q);
            (sq, sp) = Form::Rk4.step(&shadow, &sq, &sp, h);
            (q, p, d) = joint_step(&system, &q, &p, &d, h);
        }
        let diff: Vec<f64> = reg(&sq, &sp)
            .iter()
            .zip(reg(&q, &p))
            .map(|(a, b)| a - b)
            .collect();
        let err = rel(&reg(&d.q, &d.p), &diff);
        assert!(
            err < 1e-6,
            "δy is not the shadow's own-energy march less the sample's: {err:.3e} relative"
        );
    }
}

#[test]
fn displacement_shadow_frozen_energy() {
    check_frozen_energy(true);
}

negative_control!(
    displacement_shadow_frozen_energy,
    "the shadow marched at the sample's frozen energy",
    expected = "is not the shadow's own-energy march",
    check_frozen_energy(false)
);

// ── displacement_shadow_tangent ────────────────────────────────────────────────────────────────────────────────

/// A seeded pseudo-random number in `[−1, 1)` (a 64-bit LCG), so the cases are fixed.
fn next(seed: &mut u64) -> f64 {
    *seed = seed
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    ((*seed >> 11) as f64 / (1u64 << 53) as f64) * 2.0 - 1.0
}

/// The map under test: `J·δy`.
type Map = fn(&HgSystem<f64>, &HgQ<f64>, &HgP<f64>, &HgDisplacement<f64>) -> State<f64>;

/// `J` read at twice the displacement: the control's map.
#[cfg(feature = "controls")]
fn doubled(s: &HgSystem<f64>, q: &HgQ<f64>, p: &HgP<f64>, d: &HgDisplacement<f64>) -> State<f64> {
    let two = HgDisplacement {
        q: HgSystem::q_add(&d.q, 1.0, &d.q),
        p: HgSystem::p_add(&d.p, 1.0, &d.p),
        h: d.h,
    };
    cartesian(s, q, p, &two)
}

/// At f64, on each fixture registered and on eight seeded displacements of all twelve regularised components:
/// `j(δy)` against the central difference `(image(y + εδy) − image(y − εδy))/2ε`, `ε = 1e-6`, within `1e-7` relative
/// (the difference's truncation `O(ε²)` and rounding `O(1e-16/ε)`), with `TINY` below every `Rᵢ` and above every
/// `Rᵢ`, the floor then constant; at `TINY` exactly the least `Rᵢ`, where the floor is the identity, `J` is the unfloored
/// one's, bit for bit. Then `j` after [`start`] is the Cartesian offset less its centre-of-mass parts within `1e-13`,
/// and the start's `δt` is 0 and its `δh` the shadow's energy less the sample's, bit for bit.
fn check_tangent(j: Map) {
    let mut seed = 7;
    for s in states() {
        let HgRegistered { system, q, p } = registered::<f64>(&s);
        for _ in 0..8 {
            let d = HgDisplacement {
                q: HgQ {
                    q: [[0.0; 2]; 3].map(|_| [next(&mut seed), next(&mut seed)]),
                    t: next(&mut seed),
                },
                p: HgP {
                    p: [[0.0; 2]; 3].map(|_| [next(&mut seed), next(&mut seed)]),
                },
                h: 0.0,
            };
            for floor in [1e-300, 1e3] {
                let sys = HgSystem {
                    tiny: floor,
                    ..system
                };
                let eps = 1e-6;
                let at = |e: f64| {
                    flat(&sys.image(&HgSystem::q_add(&q, e, &d.q), &HgSystem::p_add(&p, e, &d.p)))
                };
                let fd: Vec<f64> = at(eps)
                    .iter()
                    .zip(at(-eps))
                    .map(|(a, b)| (a - b) / (2.0 * eps))
                    .collect();
                let err = rel(&flat(&j(&sys, &q, &p, &d)), &fd);
                assert!(
                    err < 1e-7,
                    "J·δy misses the image's derivative by {err:.3e} at TINY {floor:e}"
                );
            }
            let least =
                q.q.iter()
                    .map(|u| u[0] * u[0] + u[1] * u[1])
                    .fold(f64::INFINITY, f64::min);
            let kink = HgSystem {
                tiny: least,
                ..system
            };
            let open = HgSystem {
                tiny: 0.0,
                ..system
            };
            assert!(
                flat(&j(&kink, &q, &p, &d)) == flat(&j(&open, &q, &p, &d)),
                "J at the floor's kink is not the unfloored map's"
            );
        }
        let dx = State {
            m: s.m,
            r: [[0.0; 2]; 3].map(|_| [next(&mut seed), next(&mut seed)]),
            p: [[0.0; 2]; 3].map(|_| [next(&mut seed), next(&mut seed)]),
        };
        let total: f64 = s.m.iter().sum();
        let com = [0, 1].map(|c| (0..3).map(|i| s.m[i] * dx.r[i][c]).sum::<f64>() / total);
        let mean = [0, 1].map(|c| (0..3).map(|i| dx.p[i][c]).sum::<f64>() / 3.0);
        let want = State {
            m: s.m,
            r: dx.r.map(|v| [v[0] - com[0], v[1] - com[1]]),
            p: dx.p.map(|v| [v[0] - mean[0], v[1] - mean[1]]),
        };
        let d0 = start(&system, &q, &p, &dx);
        let back = j(&system, &q, &p, &d0);
        let err = rel(&flat(&back), &flat(&want));
        assert!(
            err < 1e-13,
            "J·start(δx) is not δx in the centre-of-mass frame: {err:.3e}"
        );
        let dh = system.energy(
            &HgSystem::q_add(&q, 1.0, &d0.q),
            &HgSystem::p_add(&p, 1.0, &d0.p),
        ) - system.energy(&q, &p);
        assert!(
            d0.q.t == 0.0 && d0.h == dh && dh != 0.0,
            "the start's δt is not 0 or its δh not the shadow's energy offset"
        );
    }
}

#[test]
fn displacement_shadow_tangent() {
    check_tangent(cartesian);
}

negative_control!(
    displacement_shadow_tangent,
    "J read at twice the displacement",
    expected = "misses the image's derivative",
    check_tangent(doubled)
);

// ── displacement_shadow_resync ─────────────────────────────────────────────────────────────────────────────────

/// A resynchronisation under test.
type Resync = fn(&HgSystem<f64>, &HgQ<f64>, &HgP<f64>, &HgDisplacement<f64>) -> HgDisplacement<f64>;

/// `δt` zeroed with no move: the control's.
#[cfg(feature = "controls")]
fn zeroed(
    _: &HgSystem<f64>,
    _: &HgQ<f64>,
    _: &HgP<f64>,
    d: &HgDisplacement<f64>,
) -> HgDisplacement<f64> {
    HgDisplacement {
        q: HgQ { q: d.q.q, t: 0.0 },
        ..*d
    }
}

/// The physical-time vector field at `x`, `f(x) = (p/m, m·a(r))`, Newtonian, `G = 1`.
fn field(x: &State<f64>) -> Vec<f64> {
    let mut v = vec![0.0; 12];
    for i in 0..3 {
        for c in 0..2 {
            v[2 * i + c] = x.p[i][c] / x.m[i];
        }
        for j in 0..3 {
            if i != j {
                let d = [x.r[j][0] - x.r[i][0], x.r[j][1] - x.r[i][1]];
                let n3 = d[0].hypot(d[1]).powi(3);
                for c in 0..2 {
                    v[6 + 2 * i + c] += x.m[i] * x.m[j] * d[c] / n3;
                }
            }
        }
    }
    v
}

/// At f64, on each fixture after 300 joint steps, with `δt` set to `1e-6` beside the carried displacement: `resync`
/// must leave `δt = 0` and `J·δy` §3.8's Cartesian rule, `J·δy − f(x)·δt`, within `1e-9` of `‖f(x)·δt‖` (`J·F(y)` is
/// `g·f(x)` on the sample's energy surface, so the rule holds but for rounding and the energy's own drift).
fn check_resync(resync: Resync) {
    for s in states() {
        let HgRegistered {
            system,
            mut q,
            mut p,
        } = registered::<f64>(&s);
        let mut d = start(&system, &q, &p, &offset_of(system.m, 1e-6));
        for _ in 0..300 {
            let h = dtau(&system, &q);
            (q, p, d) = joint_step(&system, &q, &p, &d, h);
        }
        let dt = 1e-6;
        d.q.t = dt;
        let out = resync(&system, &q, &p, &d);
        assert_eq!(out.q.t, 0.0, "δt after the resynchronisation");
        let f = field(&system.image(&q, &p));
        let want: Vec<f64> = flat(&cartesian(&system, &q, &p, &d))
            .iter()
            .zip(&f)
            .map(|(a, b)| a - b * dt)
            .collect();
        let got = flat(&cartesian(&system, &q, &p, &out));
        let miss: Vec<f64> = got.iter().zip(&want).map(|(a, b)| a - b).collect();
        let err = norm(&miss) / (norm(&f) * dt);
        assert!(
            err < 1e-9,
            "J of the resynchronised δy is not δx − f(x)·δt: {err:.3e}"
        );
    }
}

#[test]
fn displacement_shadow_resync() {
    check_resync(resynchronise);
}

negative_control!(
    displacement_shadow_resync,
    "δt zeroed with no move along the flow",
    expected = "is not δx − f(x)·δt",
    check_resync(zeroed)
);

// ── displacement_shadow_rescale ────────────────────────────────────────────────────────────────────────────────

/// A rescale under test.
type Rescale = Renorm<f64>;

/// The rescale with `δh` kept from before it: the control's.
#[cfg(feature = "controls")]
fn kept(
    s: &HgSystem<f64>,
    q: &HgQ<f64>,
    p: &HgP<f64>,
    d: &HgDisplacement<f64>,
    delta_0: f64,
) -> (HgDisplacement<f64>, f64) {
    let (out, delta) = rescale(s, q, p, d, delta_0);
    (HgDisplacement { h: d.h, ..out }, delta)
}

/// At f64, on each fixture after 300 joint steps, the separation grown from `‖δ₀‖ = 1e-6`, with `δt = 1e-7` set:
/// `rescale` must return `δ = ‖J·δy‖` bit for bit, leave `‖J·δy‖ = δ₀` within `1e-14` relative, scale `δt` by `δ₀/δ`
/// bit for bit, and re-form `δh` as the rescaled shadow's energy less the sample's, bit for bit.
fn check_rescale(rescale: Rescale) {
    for s in states() {
        let HgRegistered {
            system,
            mut q,
            mut p,
        } = registered::<f64>(&s);
        let delta_0 = 1e-6;
        let mut d = start(&system, &q, &p, &offset_of(system.m, delta_0));
        for _ in 0..300 {
            let h = dtau(&system, &q);
            (q, p, d) = joint_step(&system, &q, &p, &d, h);
        }
        d.q.t = 1e-7;
        let before = norm(&flat(&cartesian(&system, &q, &p, &d)));
        let (out, delta) = rescale(&system, &q, &p, &d, delta_0);
        let x = cartesian(&system, &q, &p, &d);
        let r2: f64 = x.r.iter().map(|v| v[0] * v[0] + v[1] * v[1]).sum();
        let p2: f64 = x.p.iter().map(|v| v[0] * v[0] + v[1] * v[1]).sum();
        assert_eq!(delta, (r2 + p2).sqrt(), "δ is not ‖J·δy‖");
        assert!(
            ((before - delta) / delta).abs() < 1e-15,
            "δ in the read side's order"
        );
        let after = norm(&flat(&cartesian(&system, &q, &p, &out)));
        assert!(
            ((after - delta_0) / delta_0).abs() < 1e-14,
            "‖J·δy‖ after the rescale is {after:e}, not δ₀"
        );
        assert_eq!(out.q.t, (delta_0 / delta) * 1e-7, "δt is not scaled");
        let e = |q: &HgQ<f64>, p: &HgP<f64>| system.energy(q, p);
        let dh = e(
            &HgSystem::q_add(&q, 1.0, &out.q),
            &HgSystem::p_add(&p, 1.0, &out.p),
        ) - e(&q, &p);
        assert!(
            out.h == dh && dh != d.h,
            "δh is not the rescaled shadow's energy offset"
        );
    }
}

#[test]
fn displacement_shadow_rescale() {
    check_rescale(rescale);
}

negative_control!(
    displacement_shadow_rescale,
    "δh kept from before the rescale",
    expected = "is not the rescaled shadow's energy offset",
    check_rescale(kept)
);

/// The test for the displacement form of the FTLE shadow as dd_integrator §3.8 defines it, written from the definition, not
/// from the code.
/// - `start_exact` (§3.8 "Start"): the displacement form starts at `δ⃗₀ = ‖δ₀‖·u`, each component exact
///   (`±‖δ₀‖/2` on the positions `u` moves, zero elsewhere), so `x₀ + δ⃗₀` is the offset `offset(x₀, ‖δ₀‖)` bit for bit;
///   at f32 and f64, at ‖δ₀‖ = 3e-3, 1e-5 and 1e-20 (far below half an ulp of the state, where `x'₀ − x₀` would be
///   zero), on Burrau, the figure-eight and Lagrange at (0.5, 0.3, 0.2), in both (a1) and (a2). Control: the absolute
///   form's `δ⃗₀ = x'₀ − x₀`, which loses the offset at 1e-20 at f32, fails.
/// - `shadow_own_com_lagrange_displacement` (§3.8 "Its projection", §3.4): after a run in the displacement form at unequal masses,
///   the shadow `x + δ⃗` has its own centre of mass and total momentum at zero, to rounding: `δ⃗` is projected by the same
///   linear map as `x`. `u` puts the shadow's CoM `‖δ₀‖·(m₀ − m₁, m₁ − m₂)/(2M)` off the sample's at the start, so a
///   projection of `x` alone leaves it there. Control: the unprojected start, `offset(x₀, ‖δ₀‖)`, fails. A state NaN
///   on one position or momentum axis, centred on the other, fails too (`own_com_reads_every_*_axis`).
/// - `detector_watches_shadow` (§3.8 "Its energy and collision test"): in the displacement form the
///   shadow's detector reads `x + δ⃗`, not `x`: on a close pair that `u` brings closer, its least `d²` at `r_coll = 0`
///   is below the sample's; at an `r_coll` between the two it fires, and the shadow marches on, its `r_sh`, `p_sh`
///   and `S` bit for bit those at `r_coll = 0`, the sample's fields the base tier's and its FTLE finite (it only
///   watches). Control: a detector that read the sample's `x` (its least `d²` the sample's own) fails.
/// - `displacement_is_chosen` (the default, (a1)): `Displacement`
///   with no parameter is `Displacement<Plain>`. Control: `Displacement<CancellationFree>` fails.
///
/// **Domain** (pitfalls §10): Yoshida-4, the `shadow-form` gate's occupant, at `r_coll = 0` except in the detector test.
mod displacement_form {

    use kernel::driver::march::march_detecting;
    use std::any::TypeId;

    use kernel::decode::Ic;
    use kernel::detect::collision::CollisionRadius;
    use kernel::driver::benettin::{
        offset, Benettin, BenettinParams, CancellationFree, Displacement, Plain, ShadowForm,
    };
    use kernel::driver::cadence::WrapperCadence;
    use kernel::driver::march::WrapperReal;
    use kernel::occupant::yoshida4::Yoshida4;
    use kernel::occupant::State;
    use kernel::payload::{sd_state, tm_t_end_step, STATE_COLLISION};
    use validation::drift::{ic_at, sim_key, AsR};
    use validation::measure::benettin::{burrau, figure_eight, lagrange, Orbit};
    use validation::negative_control;

    /// A precision the tests run at.
    trait P: WrapperReal + Into<f64> + std::fmt::Debug + 'static {}
    impl P for f32 {}
    impl P for f64 {}

    fn state<R: Copy>(ic: &Ic<R>) -> State<R> {
        State {
            m: ic.m,
            r: ic.r,
            p: ic.p,
        }
    }

    fn bits<R: Into<f64> + Copy>(s: &State<R>) -> Vec<u64> {
        s.r.iter()
            .chain(s.p.iter())
            .flatten()
            .map(|&v| v.into().to_bits())
            .collect()
    }

    fn orbits() -> [Orbit; 3] {
        [
            burrau(),
            figure_eight(1.0),
            lagrange("Lagrange, (0.5, 0.3, 0.2)", [0.5, 0.3, 0.2], 1.0),
        ]
    }

    // ── start_exact (§3.8 "Start") ─────────────────────────────────────────────────────────────────────────────

    /// The start's `δ⃗₀` of a form, at the sample's `x₀`.
    type Start<R> = fn(&Ic<R>, BenettinParams<R>) -> State<R>;

    fn start_of<R: P, F: ShadowForm>(ic: &Ic<R>, prm: BenettinParams<R>) -> State<R> {
        Benettin::<R, F>::new(ic, CollisionRadius::none(), prm).offset_from(&state(ic))
    }

    /// `δ⃗₀` is `‖δ₀‖·u` exactly (§3.8: `u` is `+½` on body 0's x, `−½` on body 1's x, `+½` on body 1's y, `−½` on body 2's
    /// y, zero elsewhere), and `x₀ + δ⃗₀` is `offset(x₀, ‖δ₀‖)` bit for bit, for `start` at `R`.
    fn check_start_at<R: P>(name: &str, start: Start<R>)
    where
        f64: AsR<R>,
    {
        for orbit in orbits() {
            let ic = ic_at::<R>(&orbit.ic);
            let x = state(&ic);
            for d0 in [3e-3, 1e-5, 1e-20] {
                let d: R = d0.to_r();
                let prm = BenettinParams {
                    delta_0: d,
                    n_renorm: 1,
                };
                let delta = start(&ic, prm);
                let h: f64 = d.into() / 2.0;
                let want = [[h, 0.0], [-h, h], [0.0, -h]];
                for (i, row) in want.iter().enumerate() {
                    for (k, &w) in row.iter().enumerate() {
                        let got: f64 = delta.r[i][k].into();
                        assert!(
                        got.to_bits() == w.to_bits(),
                        "{name}, {}, ‖δ₀‖ = {d0:e}: δ⃗₀ r[{i}][{k}] = {got:e}, not ‖δ₀‖·u = {w:e}",
                        orbit.name
                    );
                        let p: f64 = delta.p[i][k].into();
                        assert!(
                            p.to_bits() == 0,
                            "{name}, {}, ‖δ₀‖ = {d0:e}: δ⃗₀ p[{i}][{k}] = {p:e}, not ‖δ₀‖·u = 0",
                            orbit.name
                        );
                    }
                }
                let shadow = State {
                    m: x.m,
                    r: [0, 1, 2].map(|i| [0, 1].map(|k| x.r[i][k] + delta.r[i][k])),
                    p: [0, 1, 2].map(|i| [0, 1].map(|k| x.p[i][k] + delta.p[i][k])),
                };
                assert!(
                    bits(&shadow) == bits(&offset(&x, d)),
                    "{name}, {}, ‖δ₀‖ = {d0:e}: x₀ + δ⃗₀ is not the offset, bit for bit",
                    orbit.name
                );
            }
        }
    }

    fn check_start(f32_start: Start<f32>, f64_start: Start<f64>) {
        check_start_at::<f32>("f32", f32_start);
        check_start_at::<f64>("f64", f64_start);
    }

    #[test]
    fn start_exact() {
        check_start(
            start_of::<f32, Displacement<Plain>>,
            start_of::<f64, Displacement<Plain>>,
        );
        check_start(
            start_of::<f32, Displacement<CancellationFree>>,
            start_of::<f64, Displacement<CancellationFree>>,
        );
    }

    negative_control!(
        start_exact,
        "a δ⃗₀ formed as x'₀ − x₀, which loses an offset below the state's ulp, must fail",
        expected = "not ‖δ₀‖·u",
        check_start(
            start_of::<f32, kernel::driver::benettin::Absolute>,
            start_of::<f64, kernel::driver::benettin::Absolute>,
        )
    );

    // ── shadow_own_com_lagrange_displacement (§3.8 "Its projection") ─────────────────────────────────────────────────────────────────

    /// The shadow `x + δ⃗` at the end of a displacement-form run on Lagrange at (0.5, 0.3, 0.2), with the run's sample.
    fn shadow_after_run() -> (State<f64>, State<f64>) {
        let orbit = lagrange("Lagrange, (0.5, 0.3, 0.2)", [0.5, 0.3, 0.2], 2.0);
        let ic = ic_at::<f64>(&orbit.ic);
        let key = sim_key::<f64>(orbit.horizon);
        let prm = BenettinParams {
            delta_0: 3e-3,
            n_renorm: 50,
        };
        let (out, b) = crate::march_support::ftle_with::<Yoshida4, f64, Displacement>(
            &ic,
            &key,
            CollisionRadius::none(),
            prm,
            false,
        );
        assert!(
            tm_t_end_step(out.times) > 100,
            "fixture: the run is too short"
        );
        let x = State {
            m: ic.m,
            r: out.r,
            p: out.p,
        };
        (b.shadow(&x), x)
    }

    /// The larger of `|a|` and `|b|`, or infinity if either is not finite: `f64::max` drops a NaN and would return the
    /// other axis's value, so a state NaN on one axis would read as centred.
    fn abs_max(a: f64, b: f64) -> f64 {
        if a.is_finite() && b.is_finite() {
            a.abs().max(b.abs())
        } else {
            f64::INFINITY
        }
    }

    /// `|R_com|` and `|P_com|` of `s`, componentwise maxima, infinite if any component is not finite.
    fn com(s: &State<f64>) -> (f64, f64) {
        let m = s.m;
        let total = m[0] + m[1] + m[2];
        let r = [0, 1].map(|k| (m[0] * s.r[0][k] + m[1] * s.r[1][k] + m[2] * s.r[2][k]) / total);
        let p = [0, 1].map(|k| s.p[0][k] + s.p[1][k] + s.p[2][k]);
        (abs_max(r[0], r[1]), abs_max(p[0], p[1]))
    }

    /// The shadow's own CoM and momentum are zero to rounding. The bound, 1e-12, is f64 rounding on states of order one
    /// with a wide margin; an unprojected `δ⃗` keeps its CoM at `‖δ₀‖·(m₀ − m₁)/(2M)` = 3e-4 here, eight decades above.
    fn check_own_com(shadow: &State<f64>) {
        let (r, p) = com(shadow);
        assert!(
        r <= 1e-12 && p <= 1e-12,
        "the shadow x + δ⃗ is not projected by its own R_com, P_com: |R_com| = {r:e}, |P_com| = {p:e}"
    );
    }

    #[test]
    fn shadow_own_com_lagrange_displacement() {
        let (shadow, x) = shadow_after_run();
        let (rx, px) = com(&x);
        assert!(
            rx <= 1e-12 && px <= 1e-12,
            "fixture: the sample is off its CoM frame"
        );
        check_own_com(&shadow);
    }

    /// Lagrange at (0.5, 0.3, 0.2) at its start, in its CoM frame, with `nan` put on one axis of one field: a state
    /// whose CoM reads zero on the other axis must not pass for a projected one.
    fn centred_with(nan: fn(&mut State<f64>)) -> State<f64> {
        let orbit = lagrange("Lagrange, (0.5, 0.3, 0.2)", [0.5, 0.3, 0.2], 2.0);
        let mut s = state(&ic_at::<f64>(&orbit.ic));
        nan(&mut s);
        s
    }

    #[test]
    fn own_com_reads_every_position_axis() {
        check_own_com(&centred_with(|_| {}));
    }

    negative_control!(
        own_com_reads_every_position_axis,
        "a shadow NaN on one position axis, centred on the other, must fail",
        expected = "not projected by its own R_com",
        check_own_com(&centred_with(|s| s.r[0][0] = f64::NAN))
    );

    #[test]
    fn own_com_reads_every_momentum_axis() {
        check_own_com(&centred_with(|_| {}));
    }

    negative_control!(
        own_com_reads_every_momentum_axis,
        "a shadow NaN on one momentum axis, its momenta zero on the other, must fail",
        expected = "not projected by its own R_com",
        check_own_com(&centred_with(|s| s.p[1][1] = f64::NAN))
    );

    negative_control!(
        shadow_own_com_lagrange_displacement,
        "a shadow whose δ⃗ is not projected (the unprojected start offset) must fail",
        expected = "not projected by its own R_com",
        {
            let orbit = lagrange("Lagrange, (0.5, 0.3, 0.2)", [0.5, 0.3, 0.2], 2.0);
            let x = state(&ic_at::<f64>(&orbit.ic));
            check_own_com(&offset(&x, 3e-3))
        }
    );

    // ── detector_watches_shadow (§3.8) ─────────────────────────────────────────────────────────────────────────

    /// A close pair, bodies 0 and 1 at separation 0.03 on the x axis in a near-circular orbit, body 2 far off: `u` moves
    /// body 0 by `+½‖δ₀‖` and body 1 by `−½‖δ₀‖` along the pair's axis, so the shadow's pair starts `‖δ₀‖` closer.
    fn close_pair() -> Ic<f64> {
        let p = (2.0f64 / 3.0 / 0.03).sqrt() / 2.0 / 3.0;
        Ic {
            m: [1.0 / 3.0; 3],
            r: [[-0.015, 0.0], [0.015, 0.0], [0.0, 1.0]],
            p: [[0.0, -p], [0.0, p], [0.0, 0.0]],
        }
    }

    fn pair_params() -> BenettinParams<f64> {
        BenettinParams {
            delta_0: 1e-3,
            n_renorm: 10,
        }
    }

    /// The sample's and the displacement-form shadow's least `d²` over a run at `r_coll = 0`, each its own detector's.
    fn least_d2() -> (f32, f32) {
        let ic = close_pair();
        let key = sim_key::<f64>(1.0);
        let mut cadence = WrapperCadence::new(&ic.m, &ic.r, &ic.p);
        let mut shadow =
            Benettin::<f64, Displacement>::new(&ic, CollisionRadius::none(), pair_params());
        crate::march_support::with_co_loop::<Yoshida4, f64, _, _>(
            &ic,
            &key,
            &mut cadence,
            &mut shadow,
        );
        (
            cadence.detector().latch().d2(),
            shadow.cadence().detector().latch().d2(),
        )
    }

    fn fields(r: &[[f64; 2]; 3], p: &[[f64; 2]; 3]) -> Vec<u64> {
        r.iter()
            .chain(p.iter())
            .flatten()
            .map(|v| v.to_bits())
            .collect()
    }

    /// `(sample_d2, shadow_d2)` the least `d²` the sample's and the shadow's detectors latched at `r_coll = 0`.
    fn check_watches(sample_d2: f32, shadow_d2: f32) {
        assert!(
        shadow_d2 < sample_d2,
        "the shadow's detector does not read x + δ⃗: its least d² {shadow_d2} is not below the sample's {sample_d2}"
    );
        let ic = close_pair();
        let key = sim_key::<f64>(1.0);
        let radius = CollisionRadius::from_squared(0.5 * (shadow_d2 + sample_d2));
        let (free, _) = crate::march_support::ftle_with::<Yoshida4, f64, Displacement>(
            &ic,
            &key,
            CollisionRadius::none(),
            pair_params(),
            false,
        );
        let (s, b) = crate::march_support::ftle_with::<Yoshida4, f64, Displacement>(
            &ic,
            &key,
            radius,
            pair_params(),
            false,
        );
        assert!(
            b.cadence().detector().fired(),
            "the shadow's detector did not fire at an r_coll only the shadow comes inside"
        );
        assert!(
        fields(&s.r_sh, &s.p_sh) == fields(&free.r_sh, &free.p_sh)
            && s.S.to_bits() == free.S.to_bits(),
        "the shadow stopped at its own terminal: r_sh, p_sh or S differ from the run at r_coll = 0"
    );
        let base = march_detecting::<Yoshida4, f64>(
            &ic,
            &crate::march_support::grid::<Yoshida4, _>(&key),
            radius,
            false,
            u32::MAX,
        );
        assert!(
            fields(&s.r, &s.p) == fields(&base.r, &base.p)
                && s.packed_a == base.packed_a
                && s.times == base.times
                && sd_state(s.packed_a) != STATE_COLLISION,
            "the shadow's terminal reached the sample"
        );
        assert!(s.S.is_finite(), "the shadow's sum {} is not finite", s.S);
    }

    #[test]
    fn detector_watches_shadow() {
        let (sample, shadow) = least_d2();
        check_watches(sample, shadow);
    }

    negative_control!(
        detector_watches_shadow,
        "a shadow detector that read the sample's x, not x + δ⃗, must fail",
        expected = "does not read x + δ⃗",
        {
            let (sample, _) = least_d2();
            check_watches(sample, sample)
        }
    );

    // ── displacement_is_chosen (the recorded choice) ───────────────────────────────────────────────────────────

    fn check_chosen(chosen: TypeId) {
        assert!(
            TypeId::of::<Displacement>() == chosen,
            "`Displacement` does not name the form's measurement chose, (a1)"
        );
    }

    #[test]
    fn displacement_is_chosen() {
        check_chosen(TypeId::of::<Displacement<Plain>>());
    }

    negative_control!(
        displacement_is_chosen,
        "the form the measurement did not choose, (a2), must fail",
        expected = "does not name the form",
        check_chosen(TypeId::of::<Displacement<CancellationFree>>())
    );
}

/// The test for (a1)'s precision floor, as dd_integrator §3.8 states it, written from the definition, not from the code.
/// - `a1_floor` (§3.8 "(a1)'s precision floor"): at f32, where each pair's displacement `eₖ` lies below half
///   the rounding step of its separation `dₖ` (`‖eₖ‖ ≲ ε‖dₖ‖/2`), `dₖ + eₖ` rounds to `dₖ` and (a1)'s difference is
///   exactly 0, per pair and in the accelerations' change: the shadow drifts force-free. Checked at displacements of
///   1e-9, 1e-12 and 1e-20 in many directions; above the floor (1e-5) the difference is not 0. Control: (a2) held to
///   the floor, its difference formed from `eₖ` and not 0 there, fails.
/// - `a2_below_floor` (§3.8: "(a2), formed from `eₖ`, keeps about `ε` relative whatever `‖eₖ‖/‖dₖ‖`"): at
///   f32, at the same displacements below (a1)'s floor, (a2)'s per-pair difference is within `256·ε₃₂` of the
///   linearised difference `e/n³ − 3d(d·e)/n⁵` formed in f64 (its second-order remainder, `‖e‖/‖d‖ ≤ 1e-8` relative,
///   far below the bound). Control: (a1), which reads 0 there, fails.
///
/// **Domain** (pitfalls §10): a fixed triangle with every separation component at least 0.4 in magnitude, so the
/// floor is at least `ε₃₂·0.4/2 ≈ 2.4e-8` per component; a displacement of size `s` puts each `eₖ` component within
/// `2s`.
mod precision_floor {
    use kernel::physics::difference::{CancellationFree, ForceDifference, Plain};
    use kernel::physics::PairGeom;
    use validation::negative_control;

    /// The triangle: separations (−0.5, 1.0), (−0.6, −0.6), (1.1, −0.4), every component at least 0.4 in magnitude.
    const R: [[f32; 2]; 3] = [[-0.5, 0.1], [0.6, -0.3], [0.1, 0.7]];
    const M: [f32; 3] = [0.5, 0.3, 0.2];

    /// Displacement sizes below (a1)'s floor at the triangle's separations.
    const BELOW: [f32; 3] = [1e-9, 1e-12, 1e-20];

    /// A deterministic displacement of the three bodies, each component in `[−size, size]`, not all zero.
    fn displacements(size: f32, seed: &mut u64) -> [[f32; 2]; 3] {
        let mut next = || {
            *seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            // In [−1, 1), never exactly 0 (an odd 23-bit numerator over 2^22, less 1).
            (((*seed >> 41) as i64 | 1) as f64 / (1u64 << 22) as f64 - 1.0) as f32
        };
        [
            [size * next(), size * next()],
            [size * next(), size * next()],
            [size * next(), size * next()],
        ]
    }

    /// Pair `k`'s displacement `eₖ = δrⱼ − δrᵢ`, under the pair convention `(i, j) = (1, 2), (2, 0),
    /// (0, 1)`.
    fn pair_e(dr: &[[f32; 2]; 3]) -> [[f32; 2]; 3] {
        [
            [dr[2][0] - dr[1][0], dr[2][1] - dr[1][1]],
            [dr[0][0] - dr[2][0], dr[0][1] - dr[2][1]],
            [dr[1][0] - dr[0][0], dr[1][1] - dr[0][1]],
        ]
    }

    fn terms<D: ForceDifference>(g: &PairGeom<f32>, e: &[[f32; 2]; 3]) -> [[f32; 2]; 3] {
        let (sep, d2, norm, cube) = (g.sep(), g.d2(), g.norm(), g.cube());
        [0, 1, 2].map(|k| D::term(sep[k], d2[k], norm[k], cube[k], e[k]))
    }

    fn check_floor<D: ForceDifference>() {
        let g = PairGeom::new(&R);
        // The fixture: every separation component is at least 0.4 in magnitude.
        for d in g.sep() {
            assert!(
                d.iter().all(|c| c.abs() >= 0.4),
                "fixture: a separation {d:?} has a component below 0.4"
            );
        }
        let mut seed = 72u64;
        for size in BELOW {
            for _ in 0..64 {
                let dr = displacements(size, &mut seed);
                let e = pair_e(&dr);
                // The fixture: each `eₖ` component is below half the rounding step of its separation's component.
                for (k, (d, ek)) in g.sep().iter().zip(&e).enumerate() {
                    for (c, (dc, ec)) in d.iter().zip(ek).enumerate() {
                        // Half the rounding step of `dc` is at least `ε·|dc|/4`.
                        let half_step = f32::EPSILON * dc.abs() / 4.0;
                        assert!(
                            *ec != 0.0 && ec.abs() < half_step,
                            "fixture: e[{k}][{c}] = {ec:e} is not below the floor {half_step:e}"
                        );
                    }
                }
                for (k, du) in terms::<D>(&g, &e).iter().enumerate() {
                    assert!(
                    du[0] == 0.0 && du[1] == 0.0,
                    "pair {k}'s difference at ‖δr‖ ≈ {size:e} is {du:?}: it is not 0 below the floor"
                );
                }
                let da = D::accel(&M, &g, &dr);
                assert!(
                da.iter().flatten().all(|&v| v == 0.0),
                "the accelerations' change at ‖δr‖ ≈ {size:e} is {da:?}: it is not 0 below the floor"
            );
            }
        }
        // Above the floor the difference is not 0: the floor is a floor, not a difference that is always 0.
        let dr = displacements(1e-5, &mut seed);
        let du = terms::<D>(&g, &pair_e(&dr));
        assert!(
            du.iter().all(|t| t[0] != 0.0 || t[1] != 0.0),
            "above the floor (‖δr‖ ≈ 1e-5) a pair's difference is 0: {du:?}"
        );
    }

    #[test]
    fn a1_floor() {
        check_floor::<Plain>();
    }

    negative_control!(
        a1_floor,
        "(a2), formed from e and not 0 below the floor, held to (a1)'s floor must fail",
        expected = "it is not 0 below the floor",
        check_floor::<CancellationFree>()
    );

    /// The linearised `u(d + e) − u(d)`, `e/n³ − 3d(d·e)/n⁵`, in f64.
    fn linear(d: [f32; 2], e: [f32; 2]) -> [f64; 2] {
        let (d, e) = (d.map(f64::from), e.map(f64::from));
        let n2 = d[0] * d[0] + d[1] * d[1];
        let n = n2.sqrt();
        let (n3, n5) = (n2 * n, n2 * n2 * n);
        let de = d[0] * e[0] + d[1] * e[1];
        [0, 1].map(|c| e[c] / n3 - 3.0 * d[c] * de / n5)
    }

    const BOUND: f64 = 256.0 * f32::EPSILON as f64;

    fn check_below_floor<D: ForceDifference>() {
        let g = PairGeom::new(&R);
        let mut seed = 271u64;
        for size in BELOW {
            for _ in 0..64 {
                let e = pair_e(&displacements(size, &mut seed));
                let got = terms::<D>(&g, &e);
                for (k, ((d, ek), du)) in g.sep().iter().zip(&e).zip(&got).enumerate() {
                    let want = linear(*d, *ek);
                    let err = (f64::from(du[0]) - want[0]).hypot(f64::from(du[1]) - want[1]);
                    let rel = err / want[0].hypot(want[1]);
                    assert!(
                    rel <= BOUND,
                    "pair {k} at ‖δr‖ ≈ {size:e}: relative error {rel:e} against the linearised difference, above \
                     {BOUND:e}"
                );
                }
            }
        }
    }

    #[test]
    fn a2_below_floor() {
        check_below_floor::<CancellationFree>();
    }

    negative_control!(
        a2_below_floor,
        "(a1), which reads 0 below its floor, held to (a2)'s precision must fail",
        expected = "relative error",
        check_below_floor::<Plain>()
    );
}
