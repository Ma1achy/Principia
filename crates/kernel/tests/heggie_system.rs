//! Heggie's regularised system (`kernel::regularisation::heggie`; integrator_contract Part 2b § "Heggie: the equations,
//! the time transformations, the maps and the step control (transcribed)", § "The time-reversal maps",
//! Part 1), and the energies Aarseth–Zare's march reports:
//! - `heggie_system_round_trip`: Cartesian → regularised → Cartesian at unequal masses, the registered `h` and the
//!   regularised energy against the Cartesian energy, and Eq. 7's relative velocities against the image's; control: a
//!   quarter-turned `Q₀`.
//! - `heggie_system_gamma_anchor`: `Γ* = (E − h)·R₀R₁R₂`, `E` the Cartesian energy of the image, at an `h` off the
//!   energy; control: two reduced masses swapped.
//! - `heggie_system_rates_fd`: the rates under Eq. 20 and Eq. 22 against a central difference of the Hamiltonian (`Γ*`,
//!   `Γ*·S^{−3/2}`) over random states, `dt/dτ` against `−∂/∂h`; control: a momentum rate's sign flipped.
//! - `heggie_system_dt_dtau`, `heggie_system_floors`: `dt/dτ` under each time transformation and the floors at `TINY`
//!   of `S`, `|qᵢ|` and `Rᵢ`; controls: Eq. 20's `dt/dτ` read for Eq. 22's, and an unfloored `Rᵢ`.
//! - `heggie_system_reversed`, `heggie_system_flow`, `heggie_system_default`: the time-reversal map an involution
//!   negating `P` and `t`, the flow's sums, and the default time transformation Eq. 22; controls: a map keeping
//!   `t`, a sum dropping the clock, and a default of Eq. 20.
//! - `az_energy_reported`: Aarseth–Zare's march reports the `E` of its first registration and the regularised energy
//!   where it ended; control: the last registration's `E` read for the first's.

use kernel::driver::advance::Cadence;
use kernel::occupant::rk4::Rk4;
use kernel::occupant::{Geom, State};
use kernel::regularisation::az::{self, AzCount, AzParams, ExplicitTest};
use kernel::regularisation::form::Flow;
use kernel::regularisation::heggie::{
    register, reversed, HgP, HgQ, HgRegistered, HgSystem, DEFAULT_TIME,
};
use kernel::regularisation::pairs::HeggieTime;
use validation::negative_control;

// ── Fixtures ───────────────────────────────────────────────────────────────────────────────────────────────────

/// A generic bound triple at unequal masses `(1, 0.8, 1.3)`, moved to its centre of mass and momentum.
fn triple() -> State<f64> {
    let m = [1.0, 0.8, 1.3];
    let r = [[-0.6, 0.1], [0.5, -0.35], [0.15, 0.6]];
    let vel = [[0.05, 0.3], [-0.25, -0.1], [0.1, -0.2]];
    let total: f64 = m.iter().sum();
    let mut rc = [0.0; 2];
    let mut pc = [0.0; 2];
    for i in 0..3 {
        for c in 0..2 {
            rc[c] += m[i] * r[i][c] / total;
            pc[c] += m[i] * vel[i][c];
        }
    }
    State {
        m,
        r: [0, 1, 2].map(|i| [0, 1].map(|c| r[i][c] - rc[c])),
        p: [0, 1, 2].map(|i| [0, 1].map(|c| m[i] * vel[i][c] - m[i] * pc[c] / total)),
    }
}

/// The physical energy of `s`.
fn energy(s: &State<f64>) -> f64 {
    let kinetic: f64 = (0..3)
        .map(|i| (s.p[i][0].powi(2) + s.p[i][1].powi(2)) / (2.0 * s.m[i]))
        .sum();
    let potential: f64 = [(0, 1), (0, 2), (1, 2)]
        .iter()
        .map(|&(i, j)| s.m[i] * s.m[j] / (s.r[i][0] - s.r[j][0]).hypot(s.r[i][1] - s.r[j][1]))
        .sum();
    kinetic - potential
}

/// The largest component of `a − b` over positions and momenta, relative to the largest of `b`'s.
fn state_diff(a: &State<f64>, b: &State<f64>) -> f64 {
    let flat =
        |s: &State<f64>| -> Vec<f64> { s.r.iter().chain(s.p.iter()).flatten().copied().collect() };
    let (x, y) = (flat(a), flat(b));
    let scale = y.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    x.iter()
        .zip(&y)
        .fold(0.0f64, |m, (p, q)| m.max((p - q).abs()))
        / scale
}

/// A state with `Rᵢ = Qᵢₓ²` set by `q = [Q₀ₓ, Q₁ₓ, Q₂ₓ]` on the x axis, unit masses, `h = −1`.
fn at_r(q: [f64; 3], time: HeggieTime, tiny: f64) -> (HgSystem<f64>, HgQ<f64>, HgP<f64>) {
    (
        HgSystem::new([1.0; 3], -1.0, tiny, time),
        HgQ {
            q: q.map(|x| [x, 0.0]),
            t: 0.0,
        },
        HgP {
            p: [[0.5, 0.0], [0.0; 2], [0.0; 2]],
        },
    )
}

// ── The maps and the energy ────────────────────────────────────────────────────────────────────────────────────

/// The round trip of [`triple`] through registration and back within `1e-14` relative; the registered `h` and the
/// regularised energy the Cartesian energy within `1e-14`; Eq. 7's relative velocities the image's `vⱼ − vₖ` within
/// `1e-14`; the clock at `0`. `turn` quarter-turns `Q₀` first, the control's.
fn check_round_trip(turn: bool) {
    let s = triple();
    for time in [HeggieTime::Eq20, HeggieTime::Eq22] {
        let HgRegistered { system, mut q, p } = register(&s, 1e-300, time);
        assert_eq!(
            (q.t, system.time),
            (0.0, time),
            "the registration's clock and time"
        );
        if turn {
            q.q[0] = [-q.q[0][1], q.q[0][0]];
        }
        let back = system.image(&q, &p);
        let d = state_diff(&back, &s);
        assert!(d < 1e-14, "the round trip misses the state by {d:.3e}");
        assert_eq!(back.m, s.m, "the masses");
        let e = energy(&s);
        assert!(
            ((system.h - e) / e).abs() < 1e-14,
            "h is not the Cartesian energy"
        );
        assert!(
            ((system.energy(&q, &p) - e) / e).abs() < 1e-14,
            "the regularised energy is not the Cartesian"
        );
        let (_, pv) = system.phys(&q, &p);
        let vel = system.q_dot(&pv);
        let w = |i: usize| [back.p[i][0] / back.m[i], back.p[i][1] / back.m[i]];
        for (i, (j, k)) in [(1, 2), (2, 0), (0, 1)].into_iter().enumerate() {
            let rel = [w(j)[0] - w(k)[0], w(j)[1] - w(k)[1]];
            let dv = (vel[i][0] - rel[0]).hypot(vel[i][1] - rel[1]) / rel[0].hypot(rel[1]);
            assert!(dv < 1e-14, "Eq. 7's q̇{i} misses vⱼ − vₖ by {dv:.3e}");
        }
    }
}

#[test]
fn heggie_system_round_trip() {
    check_round_trip(false);
}

negative_control!(
    heggie_system_round_trip,
    "Q₀ quarter-turned, which maps q₀ to −q₀",
    expected = "the round trip misses the state",
    check_round_trip(true)
);

/// `Γ*` against `(E − h)·R₀R₁R₂` at [`triple`]'s registration with `h` moved `0.3` off the energy, `E` the Cartesian
/// energy of the image (an anchor independent of the kernel's Eq. 6), within `1e-12` of `h·R₀R₁R₂`; `swap` swaps `μ₀`
/// and `μ₁` first, the control's.
fn check_gamma_anchor(swap: bool) {
    for time in [HeggieTime::Eq20, HeggieTime::Eq22] {
        let r = register(&triple(), 1e-300, time);
        let mut system = HgSystem {
            h: r.system.h + 0.3,
            ..r.system
        };
        if swap {
            system.mu = [system.mu[1], system.mu[0], system.mu[2]];
        }
        let rr: Vec<f64> = r.q.q.iter().map(|x| x[0] * x[0] + x[1] * x[1]).collect();
        let product = rr[0] * rr[1] * rr[2];
        let e = energy(&system.image(&r.q, &r.p));
        let want = (e - system.h) * product;
        let got = system.gamma(&r.q, &r.p);
        assert!(
            (got - want).abs() <= 1e-12 * (system.h * product).abs(),
            "Γ* {got:.6e} is not (E − h)·R₀R₁R₂ {want:.6e}"
        );
    }
}

#[test]
fn heggie_system_gamma_anchor() {
    check_gamma_anchor(false);
}

negative_control!(
    heggie_system_gamma_anchor,
    "μ₀ and μ₁ swapped, a mispaired reduced mass",
    expected = "is not (E − h)·R₀R₁R₂",
    check_gamma_anchor(true)
);

// ── The rates against the Hamiltonian ──────────────────────────────────────────────────────────────────────────

/// SplitMix64: a deterministic stream of draws on `[lo, hi]`.
struct Draws(u64);

impl Draws {
    fn next(&mut self, lo: f64, hi: f64) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        lo + (hi - lo) * ((z >> 11) as f64 / (1u64 << 53) as f64)
    }
}

/// The system and state at a flat `x = (Q₀, Q₁, Q₂, P₀, P₁, P₂, h)`.
fn at(x: &[f64], m: [f64; 3], time: HeggieTime) -> (HgSystem<f64>, HgQ<f64>, HgP<f64>) {
    let v = |i: usize| [x[i], x[i + 1]];
    (
        HgSystem::new(m, x[12], 1e-300, time),
        HgQ {
            q: [v(0), v(2), v(4)],
            t: 0.0,
        },
        HgP {
            p: [v(6), v(8), v(10)],
        },
    )
}

/// The Hamiltonian in fictitious time at `x`: `Γ*` under Eq. 20, `Γ*·S^{−3/2}` under Eq. 22.
fn hamiltonian(x: &[f64], m: [f64; 3], time: HeggieTime) -> f64 {
    let (s, q, p) = at(x, m, time);
    let g = s.gamma(&q, &p);
    match time {
        HeggieTime::Eq20 => g,
        HeggieTime::Eq22 => {
            let sum: f64 = q.q.iter().map(|v| v[0] * v[0] + v[1] * v[1]).sum();
            g / (sum * sum.sqrt())
        }
    }
}

/// The largest discrepancy, over 32 random states under `time`, between the rates (`dQ/dτ = ∂Γ/∂P`, `dP/dτ = −∂Γ/∂Q`,
/// `dt/dτ = −∂Γ/∂h`) and a central difference at relative step `1e-6`, over the largest analytic rate; `flip` flips
/// `dP₀ₓ/dτ`, the control's.
fn rates_discrepancy(time: HeggieTime, flip: bool) -> f64 {
    let mut d = Draws(7);
    let mut worst = 0.0f64;
    for _ in 0..32 {
        let m = [d.next(0.3, 3.0), d.next(0.3, 3.0), d.next(0.3, 3.0)];
        let mut x: Vec<f64> = (0..6).map(|_| d.next(-1.2, 1.2)).collect();
        x.extend((0..6).map(|_| d.next(-1.0, 1.0)));
        x.push(d.next(-3.0, 1.0));
        let (s, q, p) = at(&x, m, time);
        let (dq, mut dp) = s.rates_of(&q, &p);
        assert_eq!(
            s.rates(&q, &p),
            (dq, dp),
            "the flow's rates are not rates_of"
        );
        assert_eq!(
            (s.q_rate(&q, &p), s.p_rate(&q, &p)),
            (dq, dp),
            "the flow's rates apart"
        );
        if flip {
            dp.p[0][0] = -dp.p[0][0];
        }
        let central = |c: usize| {
            let h = 1e-6 * x[c].abs().max(1.0);
            let (mut up, mut down) = (x.clone(), x.clone());
            up[c] += h;
            down[c] -= h;
            (hamiltonian(&up, m, time) - hamiltonian(&down, m, time)) / (up[c] - down[c])
        };
        let mut analytic: Vec<f64> = dq.q.iter().flatten().copied().collect();
        analytic.extend(dp.p.iter().flatten());
        analytic.push(dq.t);
        let mut fd: Vec<f64> = (6..12).map(central).collect();
        fd.extend((0..6).map(|c| -central(c)));
        fd.push(-central(12));
        let scale = analytic.iter().fold(0.0f64, |a, v| a.max(v.abs()));
        let off = analytic
            .iter()
            .zip(&fd)
            .fold(0.0f64, |a, (u, w)| a.max((u - w).abs()));
        worst = worst.max(off / scale);
    }
    worst
}

/// Each time transformation's rates within `1e-8` of the central difference.
fn check_rates(flip: bool) {
    for time in [HeggieTime::Eq20, HeggieTime::Eq22] {
        let d = rates_discrepancy(time, flip);
        println!("heggie_system_rates_fd: {time:?}: discrepancy {d:.3e}");
        assert!(
            d < 1e-8,
            "{time:?}'s rates miss the finite difference by {d:.3e}"
        );
    }
}

#[test]
fn heggie_system_rates_fd() {
    check_rates(false);
}

negative_control!(
    heggie_system_rates_fd,
    "a momentum rate's sign flipped",
    expected = "rates miss the finite difference",
    check_rates(true)
);

// ── The time transformations and the floors ────────────────────────────────────────────────────────────────────

/// `dt/dτ`: `R₀R₁R₂` under Eq. 20, `R₀R₁R₂/S^{3/2}` under Eq. 22 (read under `time22`, the control's Eq. 20), `S`
/// floored at `TINY` below it.
fn check_dt_dtau(time22: HeggieTime) {
    let (s20, q, _) = at_r([1.0, 2.0, 0.5], HeggieTime::Eq20, 1e-300);
    let (s22, _, _) = at_r([1.0, 2.0, 0.5], time22, 1e-300);
    let sum: f64 = 1.0 + 4.0 + 0.25;
    assert_eq!(s20.dt_dtau(&q), 1.0, "dt/dτ under Eq. 20");
    assert_eq!(
        s22.dt_dtau(&q),
        1.0 / (sum * sum.sqrt()),
        "dt/dτ under Eq. 22"
    );
    let (floor, low, _) = at_r([0.1, 0.1, 0.1], HeggieTime::Eq22, 0.25);
    let r = 0.1 * 0.1;
    assert_eq!(
        floor.dt_dtau(&low),
        r * r * r / (0.25 * 0.5),
        "S below TINY floored to it"
    );
}

#[test]
fn heggie_system_dt_dtau() {
    check_dt_dtau(HeggieTime::Eq22);
}

negative_control!(
    heggie_system_dt_dtau,
    "Eq. 20's dt/dτ read for Eq. 22's",
    expected = "dt/dτ under Eq. 22",
    check_dt_dtau(HeggieTime::Eq20)
);

/// The floors at `TINY = 1/4`: the relative momentum `pᵢ = L(Qᵢ)Pᵢ/(2·max(Rᵢ, TINY))` below the floor and above it, and
/// the energy's `mⱼmₖ/max(|qᵢ|, TINY)`; `floor` is the floor the expected values divide by (the control's 0 leaves `Rᵢ`
/// unfloored).
fn check_floors(floor: f64) {
    let (s, q, p) = at_r([0.1, 1.0, 1.0], HeggieTime::Eq20, 0.25);
    let (qv, pv) = s.phys(&q, &p);
    let r0 = 0.1 * 0.1;
    assert_eq!(qv[0], [r0, 0.0], "q₀ = L(Q₀)Q₀");
    assert_eq!(
        pv[0],
        [0.1 * 0.5 / (2.0 * r0.max(floor)), 0.0],
        "p₀ with R₀ below TINY"
    );
    assert_eq!(pv[1], [0.0, 0.0], "p₁");
    let (s, q, p) = at_r([1.0, 1.0, 1.0], HeggieTime::Eq20, 0.25);
    assert_eq!(s.phys(&q, &p).1[0], [0.25, 0.0], "p₀ with R₀ above TINY");
    let e = s.energy_relative(&[[0.0; 2], [1.0, 0.0], [-1.0, 0.0]], &[[0.0; 2]; 3]);
    assert_eq!(
        e,
        -(1.0 / 0.25) - 1.0 - 1.0,
        "|q₀| = 0 floored at TINY in the energy"
    );
}

#[test]
fn heggie_system_floors() {
    check_floors(0.25);
}

negative_control!(
    heggie_system_floors,
    "R₀ left unfloored",
    expected = "p₀ with R₀ below TINY",
    check_floors(0.0)
);

// ── The map, the flow, the default ─────────────────────────────────────────────────────────────────────────────

/// The map `(Q, P, t) → (Q, −P, −t)`, an involution bitwise, as `map` gives it (the control's keeps `t`).
fn check_reversed(map: impl Fn(&HgQ<f64>, &HgP<f64>) -> (HgQ<f64>, HgP<f64>)) {
    let r = register(&triple(), 1e-300, DEFAULT_TIME);
    let q = HgQ { t: 0.375, ..r.q };
    let (a, b) = map(&q, &r.p);
    assert_eq!(a.q, q.q, "the map moves Q");
    assert_eq!(a.t, -q.t, "the map does not negate t");
    for i in 0..3 {
        assert_eq!(
            b.p[i],
            [-r.p.p[i][0], -r.p.p[i][1]],
            "the map does not negate P{i}"
        );
    }
    assert_eq!(map(&a, &b), (q, r.p), "the map is not an involution");
}

#[test]
fn heggie_system_reversed() {
    check_reversed(reversed);
}

negative_control!(
    heggie_system_reversed,
    "a map that keeps t",
    expected = "the map does not negate t",
    check_reversed(|q, p| (HgQ { t: q.t, ..*q }, reversed(q, p).1))
);

/// The flow's sums on every component: `q + h·dq`, `p + h·dp` and the weighted `k₀ + 2k₁ + 2k₂ + k₃`, the clock
/// included; `add_q` is the position sum read (the control's drops the clock).
fn check_flow(add_q: impl Fn(&HgQ<f64>, f64, &HgQ<f64>) -> HgQ<f64>) {
    let q = |a: f64| HgQ {
        q: [[a, a + 1.0], [a + 2.0, a + 3.0], [a + 4.0, a + 5.0]],
        t: a + 6.0,
    };
    let p = |a: f64| HgP {
        p: [[a, a + 1.0], [a + 2.0, a + 3.0], [a + 4.0, a + 5.0]],
    };
    let sum_q = add_q(&q(1.0), 2.0, &q(10.0));
    for (i, x) in sum_q.q.iter().flatten().enumerate() {
        assert_eq!(
            *x,
            (1.0 + i as f64) + 2.0 * (10.0 + i as f64),
            "q + h·dq, component {i}"
        );
    }
    assert_eq!(sum_q.t, 7.0 + 2.0 * 16.0, "the clock in q + h·dq");
    let sum_p = <HgSystem<f64> as Flow<f64>>::p_add(&p(1.0), 2.0, &p(10.0));
    for (i, x) in sum_p.p.iter().flatten().enumerate() {
        assert_eq!(
            *x,
            (1.0 + i as f64) + 2.0 * (10.0 + i as f64),
            "p + h·dp, component {i}"
        );
    }
    let k = [q(1.0), q(10.0), q(100.0), q(1000.0)];
    let wq = <HgSystem<f64> as Flow<f64>>::q_weighted(2.0, [&k[0], &k[1], &k[2], &k[3]]);
    let want = |a: [f64; 4], i: f64| (a[0] + i) + 2.0 * (a[1] + i) + 2.0 * (a[2] + i) + (a[3] + i);
    for (i, x) in wq.q.iter().flatten().enumerate() {
        assert_eq!(
            *x,
            want([1.0, 10.0, 100.0, 1000.0], i as f64),
            "weighted q, component {i}"
        );
    }
    assert_eq!(
        wq.t,
        want([1.0, 10.0, 100.0, 1000.0], 6.0),
        "the weighted clock"
    );
    let kp = [p(1.0), p(10.0), p(100.0), p(1000.0)];
    let wp = <HgSystem<f64> as Flow<f64>>::p_weighted(2.0, [&kp[0], &kp[1], &kp[2], &kp[3]]);
    for (i, x) in wp.p.iter().flatten().enumerate() {
        assert_eq!(
            *x,
            want([1.0, 10.0, 100.0, 1000.0], i as f64),
            "weighted p, component {i}"
        );
    }
}

#[test]
fn heggie_system_flow() {
    check_flow(<HgSystem<f64> as Flow<f64>>::q_add);
}

negative_control!(
    heggie_system_flow,
    "a position sum that drops the clock",
    expected = "the clock in q + h·dq",
    check_flow(|q, h, dq| HgQ {
        t: q.t,
        ..<HgSystem<f64> as Flow<f64>>::q_add(q, h, dq)
    })
);

/// Heggie's default time transformation is Eq. 22 at n = 3/2.
fn check_default(time: HeggieTime) {
    assert_eq!(
        time,
        HeggieTime::Eq22,
        "the default time transformation is not Eq. 22"
    );
}

#[test]
fn heggie_system_default() {
    check_default(DEFAULT_TIME);
}

negative_control!(
    heggie_system_default,
    "a default of Eq. 20",
    expected = "the default time transformation is not Eq. 22",
    check_default(HeggieTime::Eq20)
);

// ── Aarseth–Zare's reported energies ───────────────────────────────────────────────────────────────────────────

/// A cadence that keeps nothing and never ends the march.
struct Quiet;

impl<R> Cadence<R> for Quiet {
    fn after_step(&mut self, _state: &mut State<R>, _geom: &mut Geom<R>) {}
    fn done(&self) -> bool {
        false
    }
}

/// Test values for Aarseth–Zare's step control at f64 (the reference's `TINY`; the landing bisection's 64 halvings,
/// Part 2b, step 6), a budget that does not bind.
fn az_params() -> AzParams<f64> {
    AzParams {
        eta: 0.01,
        delta_sync: 0.125,
        tiny: 1e-300,
        predictive_f: 0.02,
        step_budget_rate: 1e7,
        n_min: 1_000_000,
        clamp: true,
        secant_tries: 4,
        bisect_tries: 64,
    }
}

/// A march of [`triple`] to boundary 3 reports `registered`, the `E` of its first registration, bitwise, and
/// `regularised`, the energy of its last interval's regularised end, which a re-registration of its final state gives
/// back within `1e-12`; `first` is the registration read as the first (the control's is the last), and no march reports
/// both as `0`.
fn check_az_energy(first: impl Fn(&State<f64>, &State<f64>) -> State<f64>) {
    let p = az_params();
    let s0 = triple();
    let out = az::march::<Rk4, f64, Quiet, ExplicitTest>(
        &s0,
        0,
        3,
        AzCount::new(),
        &p,
        &mut Quiet,
        &mut ExplicitTest,
    );
    assert_eq!(out.boundary, 3, "the march did not land on 3");
    let (sys0, q0, p0) = az::register(&first(&s0, &out.state), p.tiny);
    assert_eq!(
        out.registered.to_bits(),
        sys0.e.to_bits(),
        "registered is not the first registration's E"
    );
    assert!(
        ((sys0.energy(&q0, &p0) - sys0.e) / sys0.e).abs() < 1e-14,
        "the energy at registration is not E"
    );
    let (sys1, _, _) = az::register(&out.state, p.tiny);
    assert!(
        ((out.regularised - sys1.e) / sys1.e).abs() < 1e-12,
        "regularised {:e} is not the final state's energy {:e}",
        out.regularised,
        sys1.e
    );
    assert_ne!(out.regularised, 0.0, "no regularised energy reported");
}

#[test]
fn az_energy_reported() {
    check_az_energy(|s0, _| *s0);
}

negative_control!(
    az_energy_reported,
    "the last registration read as the first",
    expected = "registered is not the first registration's E",
    check_az_energy(|_, last| *last)
);

/// Heggie's regularised system, built to integrator_contract Part 2b § "Heggie: the equations, the time
/// transformations, the maps and the step control (transcribed)", § "The time-reversal maps", and Part 1 § "COM
/// projection and invariant monitoring"; and the energies Aarseth–Zare's march reports.
///
/// Written from the contract, not from the implementation. Every anchor is computed here, outside
/// the code under test:
/// - `round_trip`: random Cartesian states at unequal masses, registered and returned, give back the state; the
///   relative vectors `qᵢ = rⱼ − rₖ`, `Rᵢ = |Qᵢ|² = |qᵢ|`, Eq. 8b's `pᵢ = (mⱼvⱼ − mₖvₖ)/3`, the clock at `0`, the
///   registered `h` and the regularised energy against the Cartesian energy computed here; control: a quarter-turned `Q₀`.
/// - `energy_off_registration`: at momenta other than the registered ones, the regularised energy is the
///   Cartesian energy of the image, and Eq. 7's relative velocities are the image's `vⱼ − vₖ`; control: the momenta of
///   the image built with two masses swapped.
/// - `gamma_anchor`: `Γ* = (E − h)·R₀R₁R₂`, `E` the Cartesian energy of the image computed here, at an `h` off
///   the energy, and `Γ* = 0` at registration; control: two masses swapped in the system.
/// - `rates_fd`: the rates under Eq. 20 and Eq. 22 against a central difference, step `1e-6`, within `1e-8`, of
///   the Hamiltonian transcribed here from Part 2b (`Γ*`, `Γ** = Γ*·S^{−3/2}`), and `dt/dτ = −∂/∂h`; controls: a momentum
///   rate's sign flipped, and Eq. 22's rates read against `Γ*` (the control term dropped).
/// - `dt_dtau`: `dt/dτ` under each transformation, unfloored itself, and `S` floored at `TINY`; control: Eq. 20's
///   `dt/dτ` read for Eq. 22's.
/// - `floors`: the return and energy finite at `Rᵢ = 0`, `|qᵢ| = 0`; control: `TINY = 0`.
/// - `reversal`: the time-reversal map is an involution, keeps `Q`, negates `P` and `t`, and reverses the
///   equations (`Q̇` odd in `P`, `Ṗ` and `ṫ` even), its image the ordinary time reversal; control: a map negating `Q`.
/// - `flow_sums`: the flow's sums on known values, the clock included; and `rates` equals `(q_rate, p_rate)`;
///   control: a weighted sum with the weights `1, 1, 1, 1`.
/// - `default_eq22`: the default time transformation is Eq. 22; control: Eq. 20 as the default.
/// - `az_energy_reported`: Aarseth–Zare's march reports its first registration's `E` bitwise and the
///   regularised energy where it ended, against the Cartesian energy of the end state computed here; `0`, `0` where no
///   interval was marched; control: the end state's registration read for the first.
///
/// The comparisons other than the finite difference are identities, checked at f64 round-off (`ROUND`, a few hundred
/// ulps on O(1) quantities); the finite difference's step and tolerance are given
/// values (`FD_STEP`, `FD_TOL`), not derived here.
mod regularised_system {
    use kernel::driver::advance::Cadence;
    use kernel::occupant::rk4::Rk4;
    use kernel::occupant::{Geom, State};
    use kernel::regularisation::az::{self, AzCount, AzParams, ExplicitTest};
    use kernel::regularisation::form::Flow;
    use kernel::regularisation::heggie::{register, reversed, HgP, HgQ, HgSystem, DEFAULT_TIME};
    use kernel::regularisation::pairs::HeggieTime;
    use validation::negative_control;

    /// The f64 round-off bound for the identities (relative, on O(1) quantities).
    const ROUND: f64 = 1e-12;
    /// The finite-difference step.
    const FD_STEP: f64 = 1e-6;
    /// The finite-difference tolerance.
    const FD_TOL: f64 = 1e-8;
    /// A floor far below every separation drawn here, so it never acts outside the floor test.
    const TINY: f64 = 1e-300;

    // ── Independent helpers ──────────────────────────────────────────────────────────────────────────────────────────

    /// A xorshift generator, so the draws are fixed.
    struct Rng(u64);

    impl Rng {
        fn unit(&mut self) -> f64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 11) as f64 / (1u64 << 53) as f64
        }
        fn in_range(&mut self, lo: f64, hi: f64) -> f64 {
            lo + (hi - lo) * self.unit()
        }
    }

    /// A random planar three-body state at unequal masses in `[0.5, 2]`, moved to its centre of mass and momentum, its
    /// bodies at least `0.3` apart.
    fn random_state(rng: &mut Rng) -> State<f64> {
        loop {
            let m = [0, 1, 2].map(|_| rng.in_range(0.5, 2.0));
            let r = [0, 1, 2].map(|_| [rng.in_range(-1.0, 1.0), rng.in_range(-1.0, 1.0)]);
            let v = [0, 1, 2].map(|_| [rng.in_range(-0.6, 0.6), rng.in_range(-0.6, 0.6)]);
            let total: f64 = m.iter().sum();
            let rc = [0, 1].map(|c| (0..3).map(|i| m[i] * r[i][c]).sum::<f64>() / total);
            let vc = [0, 1].map(|c| (0..3).map(|i| m[i] * v[i][c]).sum::<f64>() / total);
            let s = State {
                m,
                r: [0, 1, 2].map(|i| [0, 1].map(|c| r[i][c] - rc[c])),
                p: [0, 1, 2].map(|i| [0, 1].map(|c| m[i] * (v[i][c] - vc[c]))),
            };
            if [(0, 1), (0, 2), (1, 2)]
                .iter()
                .all(|&(i, j)| dist(s.r[i], s.r[j]) > 0.3)
            {
                return s;
            }
        }
    }

    fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
        (a[0] - b[0]).hypot(a[1] - b[1])
    }

    /// The Cartesian energy of `s`, `G = 1` (Part 1's `E`).
    fn cartesian_energy(s: &State<f64>) -> f64 {
        let kinetic: f64 = (0..3)
            .map(|i| (s.p[i][0] * s.p[i][0] + s.p[i][1] * s.p[i][1]) / (2.0 * s.m[i]))
            .sum();
        let potential: f64 = [(0, 1), (0, 2), (1, 2)]
            .iter()
            .map(|&(i, j)| s.m[i] * s.m[j] / dist(s.r[i], s.r[j]))
            .sum();
        kinetic - potential
    }

    /// The potential's magnitude `Σ mᵢmⱼ/rᵢⱼ` of `s`.
    fn potential(s: &State<f64>) -> f64 {
        [(0, 1), (0, 2), (1, 2)]
            .iter()
            .map(|&(i, j)| s.m[i] * s.m[j] / dist(s.r[i], s.r[j]))
            .sum()
    }

    /// `(j, k)`, the cyclic successors of `i`.
    fn jk(i: usize) -> (usize, usize) {
        ((i + 1) % 3, (i + 2) % 3)
    }

    /// The largest component difference between two states, relative to the larger of `1` and the component.
    fn state_gap(a: &State<f64>, b: &State<f64>) -> f64 {
        let mut gap = 0.0f64;
        for i in 0..3 {
            for c in 0..2 {
                gap = gap.max((a.r[i][c] - b.r[i][c]).abs() / a.r[i][c].abs().max(1.0));
                gap = gap.max((a.p[i][c] - b.p[i][c]).abs() / a.p[i][c].abs().max(1.0));
            }
        }
        gap
    }

    fn rel(a: f64, b: f64) -> f64 {
        (a - b).abs() / b.abs().max(1.0)
    }

    /// `L(u)w`, the Levi-Civita matrix product, written here from the contract.
    fn l_mul(u: [f64; 2], w: [f64; 2]) -> [f64; 2] {
        [u[0] * w[0] - u[1] * w[1], u[1] * w[0] + u[0] * w[1]]
    }

    /// The flat vector `(Q₀, P₀, Q₁, P₁, Q₂, P₂)`: 12 numbers.
    fn flatten(q: &HgQ<f64>, p: &HgP<f64>) -> [f64; 12] {
        let mut x = [0.0; 12];
        for i in 0..3 {
            x[4 * i] = q.q[i][0];
            x[4 * i + 1] = q.q[i][1];
            x[4 * i + 2] = p.p[i][0];
            x[4 * i + 3] = p.p[i][1];
        }
        x
    }

    fn unflatten(x: &[f64; 12], t: f64) -> (HgQ<f64>, HgP<f64>) {
        (
            HgQ {
                q: [0, 1, 2].map(|i| [x[4 * i], x[4 * i + 1]]),
                t,
            },
            HgP {
                p: [0, 1, 2].map(|i| [x[4 * i + 2], x[4 * i + 3]]),
            },
        )
    }

    /// `Γ*` transcribed here from Part 2b: `Σᵢ RⱼRₖ|Pᵢ|²/(8μᵢ) − Σᵢ Rᵢ Wⱼ·Wₖ/(4mᵢ) − Σᵢ mⱼmₖ RⱼRₖ − h·R₀R₁R₂`,
    /// `Rᵢ = |Qᵢ|²`, `Wᵢ = L(Qᵢ)Pᵢ`, `μᵢ = mⱼmₖ/(mⱼ + mₖ)`.
    fn gamma_star(x: &[f64; 12], m: [f64; 3], h: f64) -> f64 {
        let q = |i: usize| [x[4 * i], x[4 * i + 1]];
        let p = |i: usize| [x[4 * i + 2], x[4 * i + 3]];
        let rr = |i: usize| q(i)[0] * q(i)[0] + q(i)[1] * q(i)[1];
        let w = |i: usize| l_mul(q(i), p(i));
        let dot = |a: [f64; 2], b: [f64; 2]| a[0] * b[0] + a[1] * b[1];
        let mut g = 0.0;
        for i in 0..3 {
            let (j, k) = jk(i);
            let mu = m[j] * m[k] / (m[j] + m[k]);
            g += rr(j) * rr(k) * dot(p(i), p(i)) / (8.0 * mu);
            g -= rr(i) * dot(w(j), w(k)) / (4.0 * m[i]);
            g -= m[j] * m[k] * rr(j) * rr(k);
        }
        g - h * rr(0) * rr(1) * rr(2)
    }

    /// The Hamiltonian of the time transformation: `Γ*` under Eq. 20, `Γ*·S^{−3/2}` under Eq. 22 (Part 2b).
    fn hamiltonian(x: &[f64; 12], m: [f64; 3], h: f64, time: HeggieTime) -> f64 {
        let g = gamma_star(x, m, h);
        match time {
            HeggieTime::Eq20 => g,
            HeggieTime::Eq22 => {
                let s: f64 = (0..3)
                    .map(|i| x[4 * i].powi(2) + x[4 * i + 1].powi(2))
                    .sum();
                g * s.powf(-1.5)
            }
        }
    }

    // ── The round trip and the energy at registration ───────────────────────────────────────────────────────────────

    /// Registers random states and returns them; `turn` quarter-turns `Q₀` before the return (`Q → (−Q₁, Q₀)` turns `q`
    /// by a half turn, so the return differs).
    fn check_round_trip(turn: bool) {
        let mut rng = Rng(0x5eed_08a1);
        for _ in 0..200 {
            let s = random_state(&mut rng);
            for time in [HeggieTime::Eq20, HeggieTime::Eq22] {
                let reg = register(&s, TINY, time);
                let mut q = reg.q;
                if turn {
                    q.q[0] = [-q.q[0][1], q.q[0][0]];
                }
                assert_eq!(reg.q.t, 0.0, "the clock is not 0 at registration");
                assert_eq!(
                    reg.system.time, time,
                    "the time transformation is not the one asked"
                );
                let back = reg.system.image(&q, &reg.p);
                assert_eq!(back.m, s.m, "the image's masses are not the state's");
                let gap = state_gap(&s, &back);
                assert!(gap < ROUND, "round trip gap {gap:e}");

                // The relative vectors and momenta (Part 2b, Eqs. 4, 8b), and Rᵢ = |Qᵢ|² = |qᵢ|.
                let (qv, pv) = reg.system.phys(&q, &reg.p);
                for i in 0..3 {
                    let (j, k) = jk(i);
                    for c in 0..2 {
                        let want_q = s.r[j][c] - s.r[k][c];
                        assert!(rel(qv[i][c], want_q) < ROUND, "q{i} is not r{j} − r{k}");
                        let want_p = (s.p[j][c] - s.p[k][c]) / 3.0;
                        assert!(rel(pv[i][c], want_p) < ROUND, "p{i} is not Eq. 8b's");
                    }
                    let ri = q.q[i][0].powi(2) + q.q[i][1].powi(2);
                    assert!(rel(ri, dist(s.r[j], s.r[k])) < ROUND, "R{i} is not |q{i}|");
                }

                // The registered h and the regularised energy are the Cartesian energy (Part 1).
                let e = cartesian_energy(&s);
                assert!(
                    rel(reg.system.h, e) < ROUND,
                    "h {} is not the Cartesian energy {e}",
                    reg.system.h
                );
                let e_reg = reg.system.energy(&q, &reg.p);
                assert!(
                    rel(e_reg, e) < ROUND,
                    "regularised energy {e_reg} is not the Cartesian {e}"
                );
            }
        }
    }

    #[test]
    fn round_trip() {
        check_round_trip(false);
    }

    negative_control!(
        round_trip,
        "Q₀ quarter-turned before the return",
        expected = "round trip gap",
        check_round_trip(true)
    );

    // ── Off registration: the energy and Eq. 7's velocities against the image ──────────────────────────────────────

    /// At the registered `Q` with random momenta `P`, the regularised energy is the Cartesian energy of the image, and
    /// Eq. 7's relative velocities of the returned `pᵢ` are the image's `vⱼ − vₖ`. `swap` reads the image's velocities
    /// with two masses swapped.
    fn check_off_registration(swap: bool) {
        let mut rng = Rng(0x0ff_5e7);
        for _ in 0..200 {
            let s = random_state(&mut rng);
            let reg = register(&s, TINY, DEFAULT_TIME);
            let p = HgP {
                p: [0, 1, 2].map(|_| [rng.in_range(-2.0, 2.0), rng.in_range(-2.0, 2.0)]),
            };
            let image = reg.system.image(&reg.q, &p);
            // The image is in the centre-of-mass frame of momentum.
            for c in 0..2 {
                let total: f64 = (0..3).map(|i| image.p[i][c]).sum();
                assert!(total.abs() < ROUND, "the image's momenta do not sum to 0");
            }
            let e = cartesian_energy(&image);
            let e_reg = reg.system.energy(&reg.q, &p);
            assert!(
                rel(e_reg, e) < ROUND,
                "energy {e_reg} off registration is not the image's {e}"
            );

            let (_, pv) = reg.system.phys(&reg.q, &p);
            let qdot = reg.system.q_dot(&pv);
            let mut m = image.m;
            if swap {
                m.swap(0, 2);
            }
            for (i, qdot_i) in qdot.iter().enumerate() {
                let (j, k) = jk(i);
                for (c, &got) in qdot_i.iter().enumerate() {
                    let want = image.p[j][c] / m[j] - image.p[k][c] / m[k];
                    assert!(
                        rel(got, want) < ROUND,
                        "Eq. 7's q̇{i} {} is not the image's v{j} − v{k} {want}",
                        got
                    );
                }
            }
        }
    }

    #[test]
    fn energy_off_registration() {
        check_off_registration(false);
    }

    negative_control!(
        energy_off_registration,
        "the image's velocities read with two masses swapped",
        expected = "Eq. 7's",
        check_off_registration(true)
    );

    // ── Γ* = (E − h)·R₀R₁R₂ ───────────────────────────────────────────────────────────────────────────────────────────

    /// `Γ*` of the system at random `P` and an `h` off the energy is `(E − h)·R₀R₁R₂`, `E` the Cartesian energy of the
    /// image; at registration (`h = E`), `Γ* = 0`. `swap` builds the system with `m₀` and `m₁` swapped.
    fn check_gamma(swap: bool) {
        let mut rng = Rng(0x6a33a);
        for _ in 0..200 {
            let s = random_state(&mut rng);
            let reg = register(&s, TINY, HeggieTime::Eq20);
            let scale: f64 = (0..3)
                .map(|i| reg.q.q[i][0].powi(2) + reg.q.q[i][1].powi(2))
                .product();
            let g0 = reg.system.gamma(&reg.q, &reg.p);
            // E = T − V cancels, so round-off is on the scale of T + V.
            let t_plus_v = cartesian_energy(&s) + 2.0 * potential(&s);
            assert!(
                g0.abs() < ROUND * scale * t_plus_v.max(1.0),
                "Γ* {g0:e} is not 0 at registration"
            );

            let h = rng.in_range(-3.0, 1.0);
            let mut m = s.m;
            if swap {
                m.swap(0, 1);
            }
            let system = HgSystem::new(m, h, TINY, HeggieTime::Eq20);
            let p = HgP {
                p: [0, 1, 2].map(|_| [rng.in_range(-2.0, 2.0), rng.in_range(-2.0, 2.0)]),
            };
            let image = reg.system.image(&reg.q, &p);
            let want = (cartesian_energy(&image) - h) * scale;
            let got = system.gamma(&reg.q, &p);
            assert!(
                rel(got, want) < ROUND,
                "Γ* {got} is not (E − h)·R₀R₁R₂ {want}"
            );
            // The transcription the finite difference reads is the same Γ*.
            let mine = gamma_star(&flatten(&reg.q, &p), s.m, h);
            assert!(
                rel(mine, want) < ROUND,
                "the test's Γ* {mine} is not (E − h)·R₀R₁R₂ {want}"
            );
        }
    }

    #[test]
    fn gamma_anchor() {
        check_gamma(false);
    }

    negative_control!(
        gamma_anchor,
        "two masses swapped in the system",
        expected = "is not (E − h)·R₀R₁R₂",
        check_gamma(true)
    );

    // ── The rates against a central difference of the Hamiltonian ───────────────────────────────────────────────────

    /// How a control corrupts the comparison.
    #[derive(Clone, Copy, PartialEq)]
    enum Fd {
        /// The comparison as the contract gives it.
        Honest,
        /// The momentum rates compared with `+∂H/∂Q`.
        SignFlipped,
        /// Eq. 22's rates compared with `Γ*`'s derivatives scaled by `S^{−3/2}`, the `3Γ*Qᵢ/S` term dropped.
        ControlTermDropped,
    }

    /// Over random states off the energy shell (random `Q`, `P`, `h`, masses), each rate of the time transformation
    /// against the central difference of its Hamiltonian at `FD_STEP`, within `FD_TOL`: `dQ/dτ = ∂H/∂P`, `dP/dτ = −∂H/∂Q`,
    /// `dt/dτ = −∂H/∂h`, and `dt/dτ` from [`HgSystem::dt_dtau`] the same.
    fn check_rates(time: HeggieTime, how: Fd) {
        let mut rng = Rng(0xfd_2026);
        let mut worst = 0.0f64;
        for _ in 0..300 {
            let m = [0, 1, 2].map(|_| rng.in_range(0.5, 2.0));
            let h = rng.in_range(-2.0, 0.5);
            let mut x = [0.0; 12];
            for v in x.iter_mut() {
                *v = rng.in_range(-1.0, 1.0);
            }
            let t = rng.in_range(-1.0, 1.0);
            let (q, p) = unflatten(&x, t);
            let system = HgSystem::new(m, h, TINY, time);
            let (dq, dp) = system.rates_of(&q, &p);
            let analytic = flatten(&dq, &dp);
            // The Hamiltonian the comparison reads.
            let ham = |y: &[f64; 12], hh: f64| match how {
                Fd::ControlTermDropped => hamiltonian(y, m, hh, HeggieTime::Eq20),
                _ => hamiltonian(y, m, hh, time),
            };
            let s: f64 = (0..3)
                .map(|i| x[4 * i].powi(2) + x[4 * i + 1].powi(2))
                .sum();
            let post = if how == Fd::ControlTermDropped && time == HeggieTime::Eq22 {
                s.powf(-1.5)
            } else {
                1.0
            };
            for n in 0..12 {
                let mut a = x;
                let mut b = x;
                a[n] += FD_STEP;
                b[n] -= FD_STEP;
                let d = post * (ham(&a, h) - ham(&b, h)) / (2.0 * FD_STEP);
                // n % 4 ∈ {0, 1}: a Q component, whose −∂H/∂Q is the P rate at n + 2; {2, 3}: a P component, whose ∂H/∂P is
                // the Q rate at n − 2.
                let (rate_index, want) = if n % 4 < 2 {
                    let sign = if how == Fd::SignFlipped { 1.0 } else { -1.0 };
                    (n, sign * d)
                } else {
                    (n, d)
                };
                let got = if n % 4 < 2 {
                    analytic[rate_index + 2]
                } else {
                    analytic[rate_index - 2]
                };
                let gap = (got - want).abs();
                worst = worst.max(gap);
                assert!(
                gap < FD_TOL,
                "{time:?}: rate of component {n} {got:e} against the finite difference {want:e}, gap {gap:e}"
            );
            }
            // dt/dτ = −∂H/∂h.
            let dh = -(ham(&x, h + FD_STEP) - ham(&x, h - FD_STEP)) / (2.0 * FD_STEP) * post;
            assert!(
                (dq.t - dh).abs() < FD_TOL,
                "{time:?}: dt/dτ {} is not −∂H/∂h {dh}",
                dq.t
            );
            // The same quantity, computed two ways (Eq. 22's `R₀R₁R₂·(1/S^{3/2})` and `R₀R₁R₂/S^{3/2}`), so within
            // round-off, not bitwise.
            assert!(
                rel(dq.t, system.dt_dtau(&q)) < ROUND,
                "the rate of t is not dt_dtau"
            );
        }
        println!(
            "{time:?}: worst rate against the finite difference {worst:e} (tolerance {FD_TOL:e})"
        );
    }

    #[test]
    fn rates_fd() {
        check_rates(HeggieTime::Eq20, Fd::Honest);
        check_rates(HeggieTime::Eq22, Fd::Honest);
    }

    negative_control!(
        rates_fd,
        "a momentum rate's sign flipped",
        expected = "against the finite difference",
        check_rates(HeggieTime::Eq20, Fd::SignFlipped)
    );

    #[cfg(feature = "controls")]
    mod rates_fd_eq22_control_term {
        use super::*;
        negative_control!(
            rates_fd,
            "Eq. 22's rates read against Γ*'s derivatives, the 3Γ*Qᵢ/S term dropped",
            expected = "Eq22: rate of component",
            check_rates(HeggieTime::Eq22, Fd::ControlTermDropped)
        );
    }

    // ── dt/dτ and the floors at TINY ───────────────────────────────────────────────────────────────────────────────

    /// `dt/dτ` at known `Rᵢ`: Eq. 20's `R₀R₁R₂`, Eq. 22's `R₀R₁R₂/S^{3/2}`, unfloored itself even when tiny, and `S`
    /// floored at `TINY`. `eq22` is the transformation read as Eq. 22's (the control's is Eq. 20).
    fn check_dt_dtau(eq22: HeggieTime) {
        // Rᵢ = |Qᵢ|² = 1, 4, 0.25: S = 5.25.
        let q = HgQ {
            q: [[0.6, 0.8], [0.0, 2.0], [0.3, -0.4]],
            t: 0.0,
        };
        let product = 1.0 * 4.0 * 0.25;
        let eq20 = HgSystem::new([1.0, 2.0, 3.0], -1.0, TINY, HeggieTime::Eq20);
        assert!(
            rel(eq20.dt_dtau(&q), product) < ROUND,
            "Eq. 20's dt/dτ is not R₀R₁R₂"
        );
        let sys22 = HgSystem::new([1.0, 2.0, 3.0], -1.0, TINY, eq22);
        let want = product / 5.25f64.powf(1.5);
        assert!(
            rel(sys22.dt_dtau(&q), want) < ROUND,
            "Eq. 22's dt/dτ {} is not R₀R₁R₂/S^(3/2) {want}",
            sys22.dt_dtau(&q)
        );

        // Near a triple collision: S = 3·1e-8 below TINY = 1e-6 is floored; dt/dτ itself is not.
        let small = HgQ {
            q: [[1e-4, 0.0], [0.0, 1e-4], [1e-4, 0.0]],
            t: 0.0,
        };
        let tiny = 1e-6;
        let product = 1e-24;
        let eq20 = HgSystem::new([1.0, 2.0, 3.0], -1.0, tiny, HeggieTime::Eq20);
        assert!(
            rel(eq20.dt_dtau(&small), product) < ROUND,
            "Eq. 20's dt/dτ is floored"
        );
        let sys22 = HgSystem::new([1.0, 2.0, 3.0], -1.0, tiny, eq22);
        let want = product / tiny.powf(1.5);
        assert!(
            (sys22.dt_dtau(&small) - want).abs() < ROUND * want,
            "Eq. 22's dt/dτ {:e} does not floor S at TINY ({want:e})",
            sys22.dt_dtau(&small)
        );
    }

    #[test]
    fn dt_dtau_test() {
        check_dt_dtau(HeggieTime::Eq22);
    }

    negative_control!(
        dt_dtau_test,
        "Eq. 20's dt/dτ read for Eq. 22's",
        expected = "Eq. 22's dt/dτ",
        check_dt_dtau(HeggieTime::Eq20)
    );

    /// At `Q₀ = 0` (`R₀ = 0`, `|q₀| = 0`) and at all `Q = 0` (`S = 0`), the return, the energy and the rates under both
    /// transformations are finite with `TINY = tiny`: `Rᵢ` and `|qᵢ|` are floored where they divide, `S` where it does.
    fn check_floors(tiny: f64) {
        let p = HgP {
            p: [[0.3, -0.2], [0.1, 0.5], [-0.4, 0.2]],
        };
        let one_zero = HgQ {
            q: [[0.0, 0.0], [0.5, 0.7], [-0.6, 0.2]],
            t: 0.0,
        };
        let all_zero = HgQ {
            q: [[0.0, 0.0]; 3],
            t: 0.0,
        };
        for time in [HeggieTime::Eq20, HeggieTime::Eq22] {
            let system = HgSystem::new([1.0, 0.8, 1.3], -0.7, tiny, time);
            for q in [one_zero, all_zero] {
                let (qv, pv) = system.phys(&q, &p);
                let finite = |v: &[[f64; 2]; 3]| v.iter().flatten().all(|x| x.is_finite());
                assert!(
                    finite(&qv) && finite(&pv),
                    "{time:?}: the return is not finite where Rᵢ = 0"
                );
                let e = system.energy(&q, &p);
                assert!(
                    e.is_finite(),
                    "{time:?}: the energy is not finite where |qᵢ| = 0"
                );
                let (dq, dp) = system.rates_of(&q, &p);
                let x = flatten(&dq, &dp);
                assert!(
                    x.iter().all(|v| v.is_finite()) && dq.t.is_finite(),
                    "{time:?}: the rates are not finite where S = 0"
                );
                assert!(
                    system.dt_dtau(&q).is_finite(),
                    "{time:?}: dt/dτ is not finite where S = 0"
                );
            }
            // Where Q₀ = 0 the return of p₀ is L(0)P₀/(2·TINY) = 0, and the energy's potential term m₁m₂/TINY.
            let (_, pv) = system.phys(&one_zero, &p);
            assert_eq!(pv[0], [0.0, 0.0], "p₀ is not 0 where Q₀ = 0");
        }
    }

    #[test]
    fn floors() {
        check_floors(1e-12);
    }

    negative_control!(
        floors,
        "TINY = 0, no floor",
        expected = "is not finite where",
        check_floors(0.0)
    );

    // ── The time-reversal map ──────────────────────────────────────────────────────────────────────────────────────

    /// `map` is the time-reversal map (Part 2b): an involution, `Q` kept, `P` and `t` negated, bitwise; the
    /// equations reversed under it (`Q̇(Q, −P) = −Q̇(Q, P)`, `Ṗ(Q, −P) = Ṗ(Q, P)`, `ṫ` unchanged), under both
    /// transformations; and its image the ordinary time reversal, positions kept and Cartesian momenta negated.
    fn check_reversal(map: impl Fn(&HgQ<f64>, &HgP<f64>) -> (HgQ<f64>, HgP<f64>)) {
        let mut rng = Rng(0x007e_7e5e);
        for _ in 0..100 {
            let s = random_state(&mut rng);
            let reg = register(&s, TINY, DEFAULT_TIME);
            let q = HgQ {
                t: rng.in_range(0.1, 2.0),
                ..reg.q
            };
            let (rq, rp) = map(&q, &reg.p);
            let (qq, pp) = map(&rq, &rp);
            assert_eq!((qq, pp), (q, reg.p), "the map is not an involution");
            for i in 0..3 {
                for c in 0..2 {
                    assert_eq!(rq.q[i][c].to_bits(), q.q[i][c].to_bits(), "Q is not kept");
                    assert_eq!(
                        rp.p[i][c].to_bits(),
                        (-reg.p.p[i][c]).to_bits(),
                        "P is not negated"
                    );
                }
            }
            assert_eq!(rq.t.to_bits(), (-q.t).to_bits(), "t is not negated");

            for time in [HeggieTime::Eq20, HeggieTime::Eq22] {
                let system = HgSystem { time, ..reg.system };
                let (dq, dp) = system.rates_of(&q, &reg.p);
                let (dq_r, dp_r) = system.rates_of(&rq, &rp);
                for i in 0..3 {
                    for c in 0..2 {
                        assert!(
                            (dq_r.q[i][c] + dq.q[i][c]).abs() <= ROUND * dq.q[i][c].abs().max(1.0),
                            "{time:?}: Q̇ is not reversed by the map"
                        );
                        assert!(
                            (dp_r.p[i][c] - dp.p[i][c]).abs() <= ROUND * dp.p[i][c].abs().max(1.0),
                            "{time:?}: Ṗ is not kept by the map"
                        );
                    }
                }
                assert_eq!(
                    dq_r.t.to_bits(),
                    dq.t.to_bits(),
                    "{time:?}: ṫ changed under the map"
                );
            }

            let a = reg.system.image(&q, &reg.p);
            let b = reg.system.image(&rq, &rp);
            for i in 0..3 {
                for c in 0..2 {
                    assert!(
                        rel(b.r[i][c], a.r[i][c]) < ROUND,
                        "the reversed image moved a body"
                    );
                    assert!(
                        rel(b.p[i][c], -a.p[i][c]) < ROUND,
                        "the reversed image's momenta are not negated"
                    );
                }
            }
        }
    }

    #[test]
    fn reversal() {
        check_reversal(reversed);
    }

    negative_control!(
        reversal,
        "a map negating Q and t, keeping P",
        expected = "is not",
        check_reversal(|q: &HgQ<f64>, p: &HgP<f64>| (
            HgQ {
                q: q.q.map(|v| [-v[0], -v[1]]),
                t: -q.t
            },
            *p
        ))
    );

    // ── The flow's sums and rates ─────────────────────────────────────────────────────────────────────────────────

    fn hq(base: f64) -> HgQ<f64> {
        HgQ {
            q: [
                [base, base + 1.0],
                [base + 2.0, base + 3.0],
                [base + 4.0, base + 5.0],
            ],
            t: base + 6.0,
        }
    }

    fn hp(base: f64) -> HgP<f64> {
        HgP {
            p: [
                [base, base + 1.0],
                [base + 2.0, base + 3.0],
                [base + 4.0, base + 5.0],
            ],
        }
    }

    /// The flow's sums on small integers (exact in f64): `q + h·dq` and `p + h·dp` by component, the clock among `Q`;
    /// `k₁ + 2k₂ + 2k₃ + k₄` by component with `two` the weight. `two` is the weight passed (the control's is `1`).
    fn check_flow(two: f64) {
        let a = HgSystem::<f64>::q_add(&hq(1.0), 0.5, &hq(10.0));
        let exp: [f64; 7] = core::array::from_fn(|n| (1.0 + n as f64) + 0.5 * (10.0 + n as f64));
        let got = [
            a.q[0][0], a.q[0][1], a.q[1][0], a.q[1][1], a.q[2][0], a.q[2][1], a.t,
        ];
        assert_eq!(got, exp, "q_add is not q + h·dq by component");
        let b = HgSystem::<f64>::p_add(&hp(1.0), -2.0, &hp(3.0));
        let gotp = [
            b.p[0][0], b.p[0][1], b.p[1][0], b.p[1][1], b.p[2][0], b.p[2][1],
        ];
        let expp: [f64; 6] = core::array::from_fn(|n| (1.0 + n as f64) - 2.0 * (3.0 + n as f64));
        assert_eq!(gotp, expp, "p_add is not p + h·dp by component");

        let (k1, k2, k3, k4) = (hq(1.0), hq(10.0), hq(100.0), hq(1000.0));
        let w = HgSystem::<f64>::q_weighted(two, [&k1, &k2, &k3, &k4]);
        let gotw = [
            w.q[0][0], w.q[0][1], w.q[1][0], w.q[1][1], w.q[2][0], w.q[2][1], w.t,
        ];
        let expw: [f64; 7] = core::array::from_fn(|n| {
            let n = n as f64;
            (1.0 + n) + 2.0 * (10.0 + n) + 2.0 * (100.0 + n) + (1000.0 + n)
        });
        assert_eq!(gotw, expw, "q_weighted is not k₁ + 2k₂ + 2k₃ + k₄");
        let (l1, l2, l3, l4) = (hp(1.0), hp(10.0), hp(100.0), hp(1000.0));
        let wp = HgSystem::<f64>::p_weighted(two, [&l1, &l2, &l3, &l4]);
        let gotwp = [
            wp.p[0][0], wp.p[0][1], wp.p[1][0], wp.p[1][1], wp.p[2][0], wp.p[2][1],
        ];
        let expwp: [f64; 6] = core::array::from_fn(|n| {
            let n = n as f64;
            (1.0 + n) + 2.0 * (10.0 + n) + 2.0 * (100.0 + n) + (1000.0 + n)
        });
        assert_eq!(gotwp, expwp, "p_weighted is not k₁ + 2k₂ + 2k₃ + k₄");

        // The flow's rates are the system's, both together and apart.
        let mut rng = Rng(0xf10e);
        let s = random_state(&mut rng);
        for time in [HeggieTime::Eq20, HeggieTime::Eq22] {
            let reg = register(&s, TINY, time);
            let (dq, dp) = reg.system.rates_of(&reg.q, &reg.p);
            assert_eq!(
                Flow::rates(&reg.system, &reg.q, &reg.p),
                (dq, dp),
                "rates is not rates_of"
            );
            assert_eq!(
                reg.system.q_rate(&reg.q, &reg.p),
                dq,
                "q_rate is not rates_of's"
            );
            assert_eq!(
                reg.system.p_rate(&reg.q, &reg.p),
                dp,
                "p_rate is not rates_of's"
            );
        }
    }

    #[test]
    fn flow_sums() {
        check_flow(2.0);
    }

    negative_control!(
        flow_sums,
        "a weighted sum with the weights 1, 1, 1, 1",
        expected = "is not k₁ + 2k₂ + 2k₃ + k₄",
        check_flow(1.0)
    );

    // ── The default time transformation ─────────────────────────────────────────────────────────────────────────────

    fn check_default(want: HeggieTime) {
        assert_eq!(
            DEFAULT_TIME, want,
            "the default time transformation is not Eq. 22"
        );
    }

    #[test]
    fn default_eq22() {
        check_default(HeggieTime::Eq22);
    }

    negative_control!(
        default_eq22,
        "Eq. 20 as the default",
        expected = "is not Eq. 22",
        check_default(HeggieTime::Eq20)
    );

    // ── Aarseth–Zare's reported energies ─────────────────────────────────────────────────────────────────────────────

    struct Quiet;

    impl<R> Cadence<R> for Quiet {
        fn after_step(&mut self, _state: &mut State<R>, _geom: &mut Geom<R>) {}
        fn done(&self) -> bool {
            false
        }
    }

    /// Aarseth–Zare's step control at f64 at test values: the reference's `TINY` and the landing bisection's 64
    /// halvings (Part 2b, step 6), a budget that does not bind.
    fn az_params() -> AzParams<f64> {
        AzParams {
            eta: 0.1,
            delta_sync: 0.1,
            tiny: 1e-300,
            predictive_f: 0.02,
            step_budget_rate: 1e7,
            n_min: 1_000_000,
            clamp: true,
            secant_tries: 4,
            bisect_tries: 64,
        }
    }

    /// How the reported energies are read.
    #[derive(Clone, Copy, PartialEq)]
    enum AzRead {
        /// As reported.
        Honest,
        /// The end state's registration read as the first's.
        EndAsFirst,
        /// `registered` read for `regularised`.
        RegisteredAsRegularised,
    }

    /// A march of random states from boundary 0 to 4 reports `registered` bitwise the `E` of the registration of its
    /// starting state, and `regularised` the energy where it ended, which is the Cartesian energy of its end state within
    /// round-off (`1e-11`, the image's cancellation included); a march of no interval reports `0`, `0`. The marches drift
    /// by more than that tolerance, so a `regularised` that repeats the registered energy cannot pass.
    fn check_az(read: AzRead) {
        let p = az_params();
        let mut rng = Rng(0xa2_e0);
        let mut landed = 0;
        let mut largest_drift = 0.0f64;
        for _ in 0..6 {
            let s0 = random_state(&mut rng);
            let out = az::march::<Rk4, f64, Quiet, ExplicitTest>(
                &s0,
                0,
                4,
                AzCount::new(),
                &p,
                &mut Quiet,
                &mut ExplicitTest,
            );
            if out.boundary != 4 {
                continue;
            }
            landed += 1;
            let first = if read == AzRead::EndAsFirst {
                out.state
            } else {
                s0
            };
            let (sys, _, _) = az::register(&first, p.tiny);
            assert_eq!(
                out.registered.to_bits(),
                sys.e.to_bits(),
                "registered {:e} is not the first registration's E {:e}",
                out.registered,
                sys.e
            );
            assert!(
                rel(out.registered, cartesian_energy(&s0)) < ROUND,
                "registered is not the starting state's Cartesian energy"
            );
            let regularised = if read == AzRead::RegisteredAsRegularised {
                out.registered
            } else {
                out.regularised
            };
            let e_end = cartesian_energy(&out.state);
            largest_drift = largest_drift.max(rel(e_end, out.registered));
            assert!(
                rel(regularised, e_end) < 1e-11,
                "regularised {regularised:e} is not the end state's energy {e_end:e}"
            );
        }
        println!("{landed} of 6 marches landed on 4; largest relative drift {largest_drift:e}");
        assert!(landed >= 4, "only {landed} of 6 marches landed");
        assert!(
            largest_drift > 1e-11,
            "no march drifted past the tolerance, so the check cannot discriminate"
        );
        let none = az::march::<Rk4, f64, Quiet, ExplicitTest>(
            &random_state(&mut rng),
            2,
            2,
            AzCount::new(),
            &p,
            &mut Quiet,
            &mut ExplicitTest,
        );
        assert_eq!(
            (none.registered, none.regularised),
            (0.0, 0.0),
            "a march of no interval reports energies"
        );
    }

    #[test]
    fn az_energy_reported() {
        check_az(AzRead::Honest);
    }

    negative_control!(
        az_energy_reported,
        "the end state's registration read as the first",
        expected = "is not the first registration's E",
        check_az(AzRead::EndAsFirst)
    );

    #[cfg(feature = "controls")]
    mod az_energy_reported_regularised {
        use super::*;
        negative_control!(
            az_energy_reported,
            "the registered energy read for the regularised one",
            expected = "is not the end state's energy",
            check_az(AzRead::RegisteredAsRegularised)
        );
    }
}
