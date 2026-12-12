//! The fixed sync quantum (`kernel::regularisation::sync`; integrator_contract Part 2a § "The sync grid is a fixed
//! quantum of physical time"): one grid `t = k·Δ_sync`, the march stopping only on it, so live march, catch-up and
//! re-boot reach the same state bitwise. Every arm runs Heggie, Aarseth–Zare and logH, each × RK4, through the seam's
//! `ADVANCE` with the trajectory's carried buffer (`Advance::advance_carrying`), at the register's `Δ_sync`, at 0.1 and
//! at 0.2, at f64 and f32:
//! - `sync_quantum_bitwise`: on Burrau's close-encounter fixture, at the horizons `T = 50` and `T = 200` (their
//!   `dt_macro`), the state and the carried buffer reached at each boundary by one `ADVANCE` from `t = 0` (catch-up), by
//!   `ADVANCE` calls each advancing the target by a fixed increment of physical time, a frame of 23 ms and 0.29, neither a
//!   multiple of `Δ_sync`, every target off the grid (live), and by a re-boot from `t = 0` after a pause, are bitwise
//!   identical; and each call's state is the direct march's at the latest boundary at or before its target, so an
//!   off-grid target returns the boundary before it. Control: a march that sizes its steps from the call's target, an
//!   interval of its own landing on each frame target.
//! - `sync_quantum_bitwise_horizons`: the boundary states at `T = 50` and at `T = 200` are bitwise identical, the same
//!   boundaries reached through each horizon's macro-steps. Control: a grid of `t_max / n_sync`, which differs between
//!   the two horizons.
//! - `sync_quantum_bitwise_collision`: a copy that collides between boundaries (two bodies falling head-on) latches at
//!   the firing step: `ADVANCE` returns the state the cadence fired on, the call reports it short, and live, catch-up
//!   and re-boot agree bitwise, in the state and in the carried buffer. Control: a march that carries the collided copy
//!   on to the next boundary.
//! - `sync_quantum_bitwise_collision_t_end`: the march's `t_end` there is the firing step's time, strictly between the
//!   boundary before it and the one after. Control: `t_end` held back to the previous boundary.
//! - `sync_quantum_bitwise_budget`: on a step budget that runs out after a few boundaries, live calls by a frame end
//!   where one call ends, bitwise: the running step total crosses the calls in the carried buffer, for
//!   Aarseth–Zare too. Control: a seam that starts the total afresh at each call.
//! - `sync_quantum_reference`: Heggie × RK4 and logH × RK4 on the figure-eight, steps sized from `Δ_ref = 1/8`: the
//!   states at the common times of `Δ_sync = 1/8` and `1/16` differ by less than a quarter of the march's own error.
//!   Control: the `1/16` arm's steps sized from its `Δ_sync`.
//!
//! Each number a check reads is printed.

use kernel::driver::advance::{Advance, AdvanceParams, Cadence, Reached};
#[cfg(feature = "controls")]
use kernel::driver::advance::{AdvanceReal, Advanced};
use kernel::driver::carried::Carried;
use kernel::driver::wrapper::WrapperReal;
use kernel::generated::constants::DELTA_SYNC;
use kernel::occupant::rk4::Rk4;
use kernel::occupant::{Geom, State};
use kernel::regularisation::az::{
    self as az, AarsethZare, AzConfig, AzCount, AzParams, AzReal, End, ExplicitTest,
};
use kernel::regularisation::heggie::{self as hg, Heggie, HgConfig, HgParams, DEFAULT_TIME};
use kernel::regularisation::logh::{self as lh, LhConfig, LhParams, LogH};
use kernel::regularisation::pairs::LogHMode;
use kernel::regularisation::sync;
use kernel::regularisation::Composed;
use validation::negative_control;

// ── Precisions ─────────────────────────────────────────────────────────────────────────────────────────────────

/// A precision the tests run at.
trait P: WrapperReal + AzReal + Into<f64> + core::fmt::Debug {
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

/// `x`'s bits, widened exactly.
fn b<R: P>(x: R) -> u64 {
    Into::<f64>::into(x).to_bits()
}

// ── The occupants' values ──────────────────────────────────────────────────────────────────────────────────────

/// Heggie's test values, as `tests/heggie_seam.rs` takes them (`η = 0.01`, the reference's `TINY`, `f = 0.02`, a
/// budget that does not bind, the landing in force, Eq. 22), on the sync quantum `delta`. Test inputs.
fn hg_values<R: AzReal>(delta: f64) -> HgParams<R> {
    HgParams {
        eta: R::at_width(0.01, 0.01),
        delta_sync: R::at_width(delta as f32, delta),
        delta_ref: R::at_width(delta as f32, delta),
        tiny: R::at_width(1e-37, 1e-300),
        predictive_f: R::at_width(0.02, 0.02),
        step_budget_rate: R::at_width(1e7, 1e7),
        n_min: 1_000_000,
        clamp: true,
        secant_tries: 4,
        bisect_tries: 64,
        time: DEFAULT_TIME,
    }
}

/// Aarseth–Zare's, the same values on `delta`.
fn az_values<R: AzReal>(delta: f64) -> AzParams<R> {
    let v = hg_values::<R>(delta);
    AzParams {
        eta: v.eta,
        delta_sync: v.delta_sync,
        tiny: v.tiny,
        predictive_f: v.predictive_f,
        step_budget_rate: v.step_budget_rate,
        n_min: v.n_min,
        clamp: v.clamp,
        secant_tries: v.secant_tries,
        bisect_tries: v.bisect_tries,
    }
}

/// logH's, the same values on `delta`, in the logH mode.
fn lh_values<R: AzReal>(delta: f64) -> LhParams<R> {
    let v = hg_values::<R>(delta);
    LhParams {
        eta: v.eta,
        delta_sync: v.delta_sync,
        delta_ref: v.delta_ref,
        tiny: v.tiny,
        predictive_f: v.predictive_f,
        step_budget_rate: v.step_budget_rate,
        n_min: v.n_min,
        clamp: v.clamp,
        secant_tries: v.secant_tries,
        bisect_tries: v.bisect_tries,
        mode: LogHMode::LogH,
    }
}

/// A configuration of all three regularisations on one sync quantum.
trait Quantum: HgConfig + AzConfig + LhConfig {
    /// The sync quantum, `Δ_sync`.
    const DELTA: f64;
}

/// Declares `$name`, the three regularisations' values on the quantum `$delta`.
macro_rules! quantum {
    ($(#[$doc:meta])* $name:ident, $delta:expr) => {
        $(#[$doc])*
        struct $name;

        impl Quantum for $name {
            const DELTA: f64 = $delta;
        }

        impl HgConfig for $name {
            fn controls<R: AzReal>() -> (R, R) {
                (R::at_width($delta as f32, $delta), kernel::regularisation::sync::eta::<R>())
            }

            fn params<R: AzReal>(delta_sync: R, eta: R) -> HgParams<R> {
                HgParams {
                    eta,
                    delta_sync,
                    ..hg_values($delta)
                }
            }
        }

        impl AzConfig for $name {
            fn controls<R: AzReal>() -> (R, R) {
                (R::at_width($delta as f32, $delta), kernel::regularisation::sync::eta::<R>())
            }

            fn params<R: AzReal>(delta_sync: R, eta: R) -> AzParams<R> {
                AzParams {
                    eta,
                    delta_sync,
                    ..az_values($delta)
                }
            }
        }

        impl LhConfig for $name {
            fn controls<R: AzReal>() -> (R, R) {
                (R::at_width($delta as f32, $delta), kernel::regularisation::sync::eta::<R>())
            }

            fn params<R: AzReal>(delta_sync: R, eta: R) -> LhParams<R> {
                LhParams {
                    eta,
                    delta_sync,
                    ..lh_values($delta)
                }
            }
        }
    };
}

quantum!(
    /// The register's `Δ_sync`, the proposed value.
    Register,
    DELTA_SYNC
);
quantum!(
    /// The second value run, 0.1.
    Tenth,
    0.1
);
quantum!(
    /// The value Aarseth–Zare's proposed sync-quantum calibration picks in its own test, 0.2.
    Fifth,
    0.2
);
#[cfg(feature = "controls")]
quantum!(
    /// A grid of `t_max / n_sync` at `T = 50`, `n_sync = 400`: 1/8. Never the occupant's; a control's.
    PerSync50,
    50.0 / 400.0
);
#[cfg(feature = "controls")]
quantum!(
    /// The same grid at `T = 200`: 1/2. Never the occupant's; a control's.
    PerSync200,
    200.0 / 400.0
);

/// Heggie × RK4 on `Q`.
type Hg<Q> = Composed<Rk4, Heggie<Q>>;
/// Aarseth–Zare × RK4 on `Q`.
type Az<Q> = Composed<Rk4, AarsethZare<Q>>;
/// logH × RK4 on `Q`.
type Lh<Q> = Composed<Rk4, LogH<Q>>;

/// Which regularisation a march is: the direct march it is checked against.
#[derive(Clone, Copy, Debug)]
enum Kind {
    Heggie,
    AarsethZare,
    LogH,
}

/// The direct march of `s` on `Q`'s values under `kind` to boundary `k_target`, the cadence `cadence` after each step:
/// the occupant's own march, registered at `t = 0` (Heggie, logH) or at every boundary (Aarseth–Zare), with no seam.
/// Returns the state, the boundary it stands on, its physical time and how it ended.
fn direct<Q: Quantum, R: P, C: Cadence<R>>(
    kind: Kind,
    s: &State<R>,
    k_target: u32,
    cadence: &mut C,
) -> (State<R>, u32, R, End) {
    match kind {
        Kind::Heggie => {
            let out = hg::march::<Rk4, R, C, ExplicitTest>(
                s,
                k_target,
                &<Q as HgConfig>::seam(),
                cadence,
                &mut ExplicitTest,
            );
            (out.state, out.boundary, out.t, out.count.end)
        }
        Kind::AarsethZare => {
            let out = az::march::<Rk4, R, C, ExplicitTest>(
                s,
                0,
                k_target,
                AzCount::new(),
                &<Q as AzConfig>::seam(),
                cadence,
                &mut ExplicitTest,
            );
            (out.state, out.boundary, out.t, out.count.end)
        }
        Kind::LogH => {
            let out = lh::march::<Rk4, R, C, ExplicitTest>(
                s,
                k_target,
                &<Q as LhConfig>::seam(),
                cadence,
                &mut ExplicitTest,
            );
            (out.state, out.boundary, out.t, out.count.end)
        }
    }
}

// ── Fixtures ───────────────────────────────────────────────────────────────────────────────────────────────────

/// Burrau's three bodies of masses 3, 4, 5 on their triangle, with small momenta summing to zero, in the gauge `M = 1`
/// (masses over 12, lengths over 5), as `tests/heggie_seam.rs` takes them: a close encounter before `t = 2`
/// ([`close_encounter`] measures it).
fn burrau<R: P>() -> State<R> {
    let m = [3.0 / 12.0, 4.0 / 12.0, 5.0 / 12.0];
    let r = [[1.0, 3.0], [-2.0, -1.0], [1.0, -1.0]].map(|x: [f64; 2]| x.map(|c| c / 5.0));
    let p = [[0.03, -0.01], [-0.02, 0.04], [-0.01, -0.03]];
    State {
        m: m.map(R::of),
        r: r.map(|x| x.map(R::of)),
        p: p.map(|x: [f64; 2]| x.map(R::of)),
    }
}

/// The two-body radial collision (dd_validation_orbits § 2, the radial-collision gate's fixture): two masses 1/3 from
/// rest at `(±1/2, 0)` falling head-on, the third at rest at `(0, 20)`, centred on the centre of mass. The pair collides
/// near `t = 1.36`, between boundaries at each quantum (1.25 and 1.375 at 1/8; 1.3 and 1.4 at 0.1; 1.2 and 1.4 at 0.2).
fn radial<R: P>() -> State<R> {
    let m = [1.0 / 3.0; 3];
    let y = 20.0 / 3.0;
    let r = [[-0.5, -y], [0.5, -y], [0.0, 20.0 - y]];
    State {
        m: m.map(R::of),
        r: r.map(|x: [f64; 2]| x.map(R::of)),
        p: [[R::of(0.0); 2]; 3],
    }
}

/// The least pairwise separation of `s`, in f64.
fn separation<R: P>(s: &State<R>) -> f64 {
    let r = s.r.map(|x| x.map(Into::<f64>::into));
    let d = |i: usize, j: usize| (r[i][0] - r[j][0]).hypot(r[i][1] - r[j][1]);
    d(0, 1).min(d(0, 2)).min(d(1, 2))
}

/// The bits of a state's positions and momenta.
fn state_bits<R: P>(s: &State<R>) -> Vec<u64> {
    s.r.iter()
        .chain(s.p.iter())
        .flatten()
        .map(|&x| b(x))
        .collect()
}

/// The bits of the state and of the carried buffer: the occupant's numbers, its step total, its re-registrations and
/// whether it registered.
fn bits<R: P>(s: &State<R>, c: &Carried<R>) -> Vec<u64> {
    let mut v = state_bits(s);
    v.extend(c.x.iter().map(|&x| b(x)));
    v.extend([c.steps, c.re_registrations, c.registered].map(u64::from));
    v
}

// ── Cadences ───────────────────────────────────────────────────────────────────────────────────────────────────

/// A cadence that never ends the march, keeping the least separation it saw and the states at the sync boundaries the
/// march reported landing on ([`Cadence::sample`]).
#[derive(Default)]
struct Free {
    least: f64,
    landed: Vec<(u32, Vec<u64>)>,
}

impl Free {
    fn new() -> Self {
        Free {
            least: f64::INFINITY,
            landed: Vec::new(),
        }
    }
}

impl<R: P> Cadence<R> for Free {
    fn after_step(&mut self, state: &mut State<R>, _geom: &mut Geom<R>) {
        self.least = self.least.min(separation(state));
    }
    fn done(&self) -> bool {
        false
    }
    fn sample(&mut self, state: &State<R>, index: u32, _quantum: R) {
        self.landed.push((index, state_bits(state)));
    }
}

/// The collision radius the collision arm fires at, `r_coll`'s default, `10⁻³`.
const R_COLL: f64 = 1e-3;

/// A cadence that ends the march once a pair is inside [`R_COLL`] (Part 7's collision, here measured in f64 on the
/// state the step left), keeping the state it fired on. With `heed` false it keeps the firing state and never ends the
/// march (a control's: the copy carried on).
struct Colliding {
    heed: bool,
    fired: Option<Vec<u64>>,
}

impl Colliding {
    fn new() -> Self {
        Colliding {
            heed: true,
            fired: None,
        }
    }
}

impl<R: P> Cadence<R> for Colliding {
    fn after_step(&mut self, state: &mut State<R>, _geom: &mut Geom<R>) {
        if self.fired.is_none() && separation(state) < R_COLL {
            self.fired = Some(state_bits(state));
        }
    }
    fn done(&self) -> bool {
        self.heed && self.fired.is_some()
    }
}

// ── The seam ───────────────────────────────────────────────────────────────────────────────────────────────────

/// A horizon: `T` and its macro-step, `dt_macro = max(10⁻³, T/65535)` (`engine::contract::sim_uniforms::
/// dt_macro_for`, whose one-ulp raise neither horizon here needs).
#[derive(Clone, Copy, Debug)]
struct Horizon {
    t: f64,
    dt: f64,
}

impl Horizon {
    fn of(t: f64) -> Self {
        Horizon {
            t,
            dt: (t / 65535.0).max(1e-3),
        }
    }
}

/// The two horizons the grid is checked across.
const HORIZONS: [f64; 2] = [50.0, 200.0];

/// One trajectory through the seam: its state, force evaluation, carried buffer and the macro-step index it stands at.
struct Seam<R> {
    state: State<R>,
    geom: Geom<R>,
    carried: Carried<R>,
    index: u32,
}

impl<R: P> Seam<R> {
    /// A trajectory at `t = 0`, its buffer unregistered.
    fn fresh(s: &State<R>) -> Self {
        Seam {
            state: *s,
            geom: Geom::new(&s.m, &s.r),
            carried: Carried::unregistered(),
            index: 0,
        }
    }

    /// One `ADVANCE` of `A` from where the trajectory stands to the macro-step `target` at `dt_macro = dt`.
    fn call<A: Advance, C: Cadence<R>>(
        &mut self,
        target: u32,
        dt: f64,
        cadence: &mut C,
    ) -> Reached {
        let params = AdvanceParams {
            dt_macro: R::of(dt),
            n_sub: 1,
        };
        let (out, reached) = A::advance_carrying(
            &self.state,
            &self.geom,
            self.index,
            target,
            &params,
            cadence,
            &mut self.carried,
        );
        self.state = out.state;
        self.geom = out.geom;
        self.index = target;
        reached
    }

    fn bits(&self) -> Vec<u64> {
        bits(&self.state, &self.carried)
    }
}

/// The least distance in physical time a target keeps from the grid, so that the f32 product `index·dt_macro` (its
/// `dt_macro` rounded once, the product once: under `10⁻⁶` at the times here) cannot fall on the other side of a
/// boundary from the f64 one. A fixture input, not a threshold.
const OFF_GRID: f64 = 1e-5;

/// The boundary the macro-step `index` at `dt` stands after on a grid of `delta`, decided in f64: `k` with `k·delta`
/// at least [`OFF_GRID`] before `index·dt` and `(k + 1)·delta` at least [`OFF_GRID`] after it. Panics, naming the
/// target, where `index·dt` is within [`OFF_GRID`] of a boundary: such a target is not off the grid.
fn off_grid(index: u32, dt: f64, delta: f64) -> u32 {
    let t = f64::from(index) * dt;
    let k = (t / delta).floor();
    let (below, above) = (t - k * delta, (k + 1.0) * delta - t);
    assert!(
        below >= OFF_GRID && above >= OFF_GRID,
        "the target {index} (t = {t}) is within {OFF_GRID} of the grid of {delta}: {below}, {above}"
    );
    k as u32
}

/// The least macro-step index whose time is at least [`OFF_GRID`] past `t`.
fn index_past(t: f64, dt: f64) -> u32 {
    let mut m = (t / dt).floor() as u32;
    while f64::from(m) * dt - t < OFF_GRID {
        m += 1;
    }
    m
}

/// A frame's increment of physical time, 23 ms (about 43 Hz): at `T = 50` its 23 macro-steps share no factor with the
/// 125 of 1/8, the 100 of 0.1 or the 200 of 0.2, so no target before `t = 2` lies on any of the grids ([`off_grid`]
/// checks each, at both horizons). A fixture input.
const FRAME: f64 = 0.023;

/// The macro-steps of the least increment at `dt` whose physical time is at least `t`.
fn increment(t: f64, dt: f64) -> u32 {
    (t / dt).ceil() as u32
}

/// The grid time the bitwise arms reach, past Burrau's close encounter at each quantum: boundary 16 at 1/8, 20 at 0.1,
/// 10 at 0.2.
const T_GRID: f64 = 2.0;

/// The boundary of the grid time `t` on a grid of `delta`, which it must be.
fn boundary_of(t: f64, delta: f64) -> u32 {
    let k = (t / delta).round();
    assert!(
        (k * delta - t).abs() < 1e-12,
        "{t} is no boundary of the grid of {delta}"
    );
    k as u32
}

/// The boundary states of one occupant at one horizon: each reached in one `ADVANCE` from `t = 0` to a target just
/// past it (catch-up), `0 ..= K`.
type Boundaries = Vec<Vec<u64>>;

/// Catch-up at the horizon `h`: for each boundary `k` of `delta` up to `t_grid`, one `ADVANCE` of `A` from `t = 0` to
/// the first macro-step past `k·delta`, off the grid. The state and the buffer at each.
fn catch_up<A: Advance, R: P>(s: &State<R>, h: Horizon, delta: f64, t_grid: f64) -> Boundaries {
    (0..=boundary_of(t_grid, delta))
        .map(|k| {
            let target = index_past(f64::from(k) * delta, h.dt);
            assert_eq!(off_grid(target, h.dt, delta), k);
            let mut seam = Seam::fresh(s);
            let reached = seam.call::<A, _>(target, h.dt, &mut Free::new());
            assert_eq!(reached, Reached::Target, "catch-up to boundary {k}");
            seam.bits()
        })
        .collect()
}

/// `seam`'s calls of `A`, each advancing the target by `n` macro-steps at `dt`, until a target stands after boundary
/// `last`, or would stand past it; each call's state and buffer checked against the catch-up's at the boundary at or before its target. `what`
/// names the arm in a failure.
fn march_by<A: Advance, R: P>(
    what: &str,
    seam: &mut Seam<R>,
    n: u32,
    h: Horizon,
    delta: f64,
    last: u32,
    reference: &Boundaries,
) {
    let mut go = true;
    while go {
        let target = seam.index + n;
        let k = off_grid(target, h.dt, delta);
        if k > last {
            break;
        }
        go = k < last;
        let reached = seam.call::<A, _>(target, h.dt, &mut Free::new());
        assert_eq!(reached, Reached::Target, "{what}: the call to {target}");
        assert!(
            seam.bits() == reference[k as usize],
            "{what}: the state at the target {target} (t = {}, boundary {k}) differs from the catch-up's at boundary \
             {k}: live march, catch-up and re-boot are not one march",
            f64::from(target) * h.dt
        );
    }
}

/// The march's own boundary states for `kind` on `Q`, from one direct march of `s` to boundary `last` (no seam), the
/// state at each boundary as the march reports landing there; `0` is `s`. Also the least separation it passed.
fn landings<Q: Quantum, R: P>(kind: Kind, s: &State<R>, last: u32) -> (Vec<Vec<u64>>, f64) {
    let mut free = Free::new();
    let (end, k, _, how) = direct::<Q, R, Free>(kind, s, last, &mut free);
    assert_eq!(
        (k, how),
        (last, End::Marching),
        "the direct march to {last}"
    );
    let mut out = vec![state_bits(s)];
    for (i, (index, bits)) in free.landed.iter().enumerate() {
        assert_eq!(*index as usize, i + 1, "the landings in order");
        out.push(bits.clone());
    }
    assert_eq!(out.last(), Some(&state_bits(&end)), "the last landing");
    (out, free.least)
}

/// `A` on `kind` and `Q`, at `R`, at the horizon `h`: catch-up, live march by a frame and by 0.29, and a re-boot
/// from `t = 0` after a pause, bitwise at every boundary to [`T_GRID`]; and each boundary state the direct march's.
/// Returns the catch-up's boundary states.
fn check_marches<A: Advance, Q: Quantum, R: P>(kind: Kind, h: Horizon) -> Boundaries {
    let s = burrau::<R>();
    let delta = Q::DELTA;
    let last = boundary_of(T_GRID, delta);
    let name = format!("{kind:?} × RK4, Δ_sync = {delta}, T = {}, {}", h.t, R::NAME);
    let reference = catch_up::<A, R>(&s, h, delta, T_GRID);
    let (frame, wide) = (increment(FRAME, h.dt), increment(0.29, h.dt));
    for n in [frame, wide] {
        assert!(
            (f64::from(n) * h.dt / delta).fract() != 0.0,
            "the increment {n} is a multiple of Δ_sync"
        );
        march_by::<A, R>(
            &format!("{name}, live by {n}"),
            &mut Seam::fresh(&s),
            n,
            h,
            delta,
            last,
            &reference,
        );
    }
    // The re-boot: live by frames to the pause, about halfway; the trajectory evicted, nothing it held read again; then
    // one call from `t = 0` to the pause's target and frames again from there.
    let mut live = Seam::fresh(&s);
    march_by::<A, R>(
        &format!("{name}, before the pause"),
        &mut live,
        frame,
        h,
        delta,
        last / 2,
        &reference,
    );
    let pause = live.index;
    let mut rebooted = Seam::fresh(&s);
    let reached = rebooted.call::<A, _>(pause, h.dt, &mut Free::new());
    assert_eq!(reached, Reached::Target, "{name}: the re-boot's first call");
    let k = off_grid(pause, h.dt, delta);
    assert!(
        rebooted.bits() == reference[k as usize],
        "{name}: the re-boot to {pause} differs from the catch-up's at boundary {k}: live march, catch-up and re-boot \
         are not one march"
    );
    march_by::<A, R>(
        &format!("{name}, re-booted"),
        &mut rebooted,
        frame,
        h,
        delta,
        last,
        &reference,
    );
    // Each catch-up state is the direct march's at its boundary: an off-grid target returns the boundary before it.
    let (own, least) = landings::<Q, R>(kind, &s, last);
    for (k, (seam, own)) in reference.iter().zip(&own).enumerate() {
        assert!(
            seam[..own.len()] == own[..],
            "{name}: one ADVANCE to just past boundary {k} does not return the direct march's state there"
        );
    }
    println!(
        "{name}: {} boundaries, live by {frame} and {wide} macro-steps and re-booted at {pause} bitwise; least \
         separation {least:.3e}",
        last + 1
    );
    reference
}

/// [`check_marches`] at both horizons, for one occupant on one quantum at one precision.
fn check_both<A: Advance, Q: Quantum, R: P>(kind: Kind) {
    for t in HORIZONS {
        check_marches::<A, Q, R>(kind, Horizon::of(t));
    }
}

/// The least separation Burrau's fixture must pass below to be a close encounter: `r_close`'s default, 0.01, the
/// wrapper's close-encounter counting distance. Fixed before the run.
const CLOSE: f64 = 0.01;

/// Burrau's fixture passes below [`CLOSE`] before [`T_GRID`] (measured on the direct Heggie march at f64).
fn close_encounter() {
    let last = boundary_of(T_GRID, DELTA_SYNC);
    let (_, least) = landings::<Register, f64>(Kind::Heggie, &burrau(), last);
    println!("Burrau's fixture: least separation {least:.3e} before t = {T_GRID}");
    assert!(
        least < CLOSE,
        "Burrau's fixture passes no closer than {least}, not a close encounter"
    );
}

/// Every occupant, quantum and precision through [`check_both`].
fn check_all() {
    close_encounter();
    check_both::<Hg<Register>, Register, f64>(Kind::Heggie);
    check_both::<Hg<Register>, Register, f32>(Kind::Heggie);
    check_both::<Hg<Tenth>, Tenth, f64>(Kind::Heggie);
    check_both::<Hg<Tenth>, Tenth, f32>(Kind::Heggie);
    check_both::<Hg<Fifth>, Fifth, f64>(Kind::Heggie);
    check_both::<Hg<Fifth>, Fifth, f32>(Kind::Heggie);
    check_both::<Az<Register>, Register, f64>(Kind::AarsethZare);
    check_both::<Az<Register>, Register, f32>(Kind::AarsethZare);
    check_both::<Az<Tenth>, Tenth, f64>(Kind::AarsethZare);
    check_both::<Az<Tenth>, Tenth, f32>(Kind::AarsethZare);
    check_both::<Az<Fifth>, Fifth, f64>(Kind::AarsethZare);
    check_both::<Az<Fifth>, Fifth, f32>(Kind::AarsethZare);
    check_both::<Lh<Register>, Register, f64>(Kind::LogH);
    check_both::<Lh<Register>, Register, f32>(Kind::LogH);
    check_both::<Lh<Tenth>, Tenth, f64>(Kind::LogH);
    check_both::<Lh<Tenth>, Tenth, f32>(Kind::LogH);
    check_both::<Lh<Fifth>, Fifth, f64>(Kind::LogH);
    check_both::<Lh<Fifth>, Fifth, f32>(Kind::LogH);
}

#[test]
fn sync_quantum_bitwise() {
    assert_eq!(
        sync::delta_sync::<f64>(),
        0.125,
        "the register's Δ_sync, the proposal's"
    );
    check_all();
}

/// Heggie on `Q` with each call's interval sized from its own target: the march lands on every frame target, its steps
/// sized from the call's span, not from `Δ_sync`. Never an occupant; a control's.
#[cfg(feature = "controls")]
struct FrameSized<Q>(core::marker::PhantomData<Q>);

#[cfg(feature = "controls")]
impl<Q: Quantum> Advance for FrameSized<Q> {
    fn advance<R: AdvanceReal, C: Cadence<R>>(
        state: &State<R>,
        geom: &Geom<R>,
        t_now: u32,
        t_target: u32,
        params: &AdvanceParams<R>,
        cadence: &mut C,
    ) -> Advanced<R> {
        let mut none = Carried::unregistered();
        Self::advance_carrying(state, geom, t_now, t_target, params, cadence, &mut none).0
    }

    fn advance_carrying<R: AdvanceReal, C: Cadence<R>>(
        state: &State<R>,
        _geom: &Geom<R>,
        t_now: u32,
        t_target: u32,
        params: &AdvanceParams<R>,
        cadence: &mut C,
        carried: &mut Carried<R>,
    ) -> (Advanced<R>, Reached) {
        let span = R::count(t_target) * params.dt_macro - R::count(t_now) * params.dt_macro;
        let values = HgParams {
            delta_sync: span,
            delta_ref: span,
            ..<Q as HgConfig>::seam::<R>()
        };
        if carried.registered == 0 {
            let fresh = hg::register(state, values.tiny, values.time);
            hg::carry(carried, &fresh.q, &fresh.p, fresh.system.h, 0);
        }
        let (q, p, h) = hg::carried_state(carried);
        if t_target == t_now {
            let geom = Geom::new(&state.m, &state.r);
            return (
                Advanced {
                    state: *state,
                    geom,
                    substeps: 0,
                },
                Reached::Target,
            );
        }
        let system = hg::HgSystem::new(state.m, h, values.tiny, values.time);
        let from = hg::HgStanding {
            q,
            p,
            boundary: 0,
            count: hg::HgCount {
                steps: carried.steps,
                ..hg::HgCount::new()
            },
        };
        let out = hg::march_on::<Rk4, R, C, ExplicitTest>(
            &system,
            state,
            from,
            1,
            &values,
            cadence,
            &mut ExplicitTest,
        );
        hg::carry(carried, &out.q, &out.p, h, out.count.steps);
        (
            Advanced {
                state: out.state,
                geom: out.geom,
                substeps: out.count.accepted,
            },
            Reached::Target,
        )
    }
}

negative_control!(
    sync_quantum_bitwise,
    "a march that sizes its steps from each call's target, landing on the off-grid frame targets, must differ from \
     the catch-up and fail",
    expected = "live march, catch-up and re-boot are not one march",
    {
        check_marches::<FrameSized<Register>, Register, f64>(Kind::Heggie, Horizon::of(50.0));
    }
);

// ── The horizons ───────────────────────────────────────────────────────────────────────────────────────────────

/// `A50` at `T = 50` on the quantum `delta50` and `A200` at `T = 200` on `delta200`, at `R`: the catch-up's state at
/// every time that is a boundary of both grids, up to [`T_GRID`], bitwise the same. `A50` and `A200` are one occupant
/// unless a control's grid follows the horizon.
fn check_horizons<A50: Advance, A200: Advance, R: P>(name: &str, (delta50, delta200): (f64, f64)) {
    let s = burrau::<R>();
    let at50 = catch_up::<A50, R>(&s, Horizon::of(50.0), delta50, T_GRID);
    let at200 = catch_up::<A200, R>(&s, Horizon::of(200.0), delta200, T_GRID);
    let mut common = 0;
    for (k, state) in at50.iter().enumerate() {
        let t = k as f64 * delta50;
        let j = (t / delta200).round();
        if (j * delta200 - t).abs() < 1e-12 {
            common += 1;
            assert!(
                *state == at200[j as usize],
                "{name}, {}: the state at t = {t} differs between the horizons T = 50 and T = 200",
                R::NAME
            );
        }
    }
    assert!(common > 1, "{name}: no common time past 0");
    println!(
        "{name}, {}: {common} boundary states bitwise the same at T = 50 (dt_macro {}) and T = 200 (dt_macro {})",
        R::NAME,
        Horizon::of(50.0).dt,
        Horizon::of(200.0).dt
    );
}

/// [`check_horizons`] for one occupant on one quantum at both precisions.
fn check_horizons_both<A: Advance>(name: &str, delta: f64) {
    check_horizons::<A, A, f64>(name, (delta, delta));
    check_horizons::<A, A, f32>(name, (delta, delta));
}

#[test]
fn sync_quantum_bitwise_horizons() {
    check_horizons_both::<Hg<Register>>("Heggie × RK4, Δ_sync = 1/8", Register::DELTA);
    check_horizons_both::<Hg<Tenth>>("Heggie × RK4, Δ_sync = 0.1", Tenth::DELTA);
    check_horizons_both::<Hg<Fifth>>("Heggie × RK4, Δ_sync = 0.2", Fifth::DELTA);
    check_horizons_both::<Az<Register>>("Aarseth–Zare × RK4, Δ_sync = 1/8", Register::DELTA);
    check_horizons_both::<Az<Tenth>>("Aarseth–Zare × RK4, Δ_sync = 0.1", Tenth::DELTA);
    check_horizons_both::<Az<Fifth>>("Aarseth–Zare × RK4, Δ_sync = 0.2", Fifth::DELTA);
    check_horizons_both::<Lh<Register>>("logH × RK4, Δ_sync = 1/8", Register::DELTA);
    check_horizons_both::<Lh<Tenth>>("logH × RK4, Δ_sync = 0.1", Tenth::DELTA);
    check_horizons_both::<Lh<Fifth>>("logH × RK4, Δ_sync = 0.2", Fifth::DELTA);
}

negative_control!(
    sync_quantum_bitwise_horizons,
    "a grid of t_max / n_sync, 1/8 at T = 50 and 1/2 at T = 200, must give different states at a common time and fail",
    expected = "differs between the horizons",
    check_horizons::<Hg<PerSync50>, Hg<PerSync200>, f64>(
        "Heggie × RK4, Δ_sync = T/400",
        (PerSync50::DELTA, PerSync200::DELTA),
    )
);

// ── A collision between boundaries ─────────────────────────────────────────────────────────────────────────────

/// How a march that collided ended: its state's bits, the boundary it stood after, its `t_end`, and the state the
/// cadence fired on.
struct Collided {
    state: Vec<u64>,
    boundary: u32,
    t_end: f64,
    fired: Vec<u64>,
}

/// The collided copy is latched at the firing step: its state is the one the cadence fired on, and its `t_end` is that
/// step's time, strictly between the boundary before it and the one after on the grid of `delta`.
fn check_latched(name: &str, c: &Collided, delta: f64) {
    assert!(
        c.state == c.fired,
        "{name}: the collided copy is not latched at the firing step"
    );
    let (before, after) = (
        f64::from(c.boundary) * delta,
        f64::from(c.boundary + 1) * delta,
    );
    assert!(
        before < c.t_end && c.t_end < after,
        "{name}: t_end {} is not the firing step's time, strictly between the boundaries {before} and {after}",
        c.t_end
    );
}

/// The direct march of the radial collision on `Q` under `kind` at `R`, to a boundary well past the collision, its
/// cadence heeded (`heed`) or not; with `heed` false the march stops at boundary `stop`.
fn collided<Q: Quantum, R: P>(kind: Kind, heed: bool, stop: u32) -> Collided {
    let mut cadence = Colliding::new();
    cadence.heed = heed;
    let (state, boundary, t_end, end) =
        direct::<Q, R, Colliding>(kind, &radial(), stop, &mut cadence);
    if heed {
        assert_eq!(end, End::Done, "the direct march ended by the collision");
    }
    Collided {
        state: state_bits(&state),
        boundary,
        t_end: t_end.into(),
        fired: cadence.fired.expect("the pair collided"),
    }
}

/// The boundary the collision arm marches to, past the collision near `t = 1.36` at each quantum: `t = 2`.
fn past(delta: f64) -> u32 {
    boundary_of(T_GRID, delta)
}

/// The radial collision on `Q` under `kind` at `R` through the seam of `A` at the horizon `h`: one `ADVANCE` to
/// [`T_GRID`] (catch-up), calls by a frame (live), and a re-boot from `t = 0` after a pause before the collision
/// then frames again, each until a call reports the march short. The state and buffer bitwise the same in the three,
/// each the state its cadence fired on, and the direct march's latched one.
fn check_collision<A: Advance, Q: Quantum, R: P>(kind: Kind, h: Horizon) {
    let delta = Q::DELTA;
    let name = format!("{kind:?} × RK4, Δ_sync = {delta}, T = {}, {}", h.t, R::NAME);
    let s = radial::<R>();
    let end = index_past(T_GRID, h.dt);
    let mut one = Seam::fresh(&s);
    let mut cadence = Colliding::new();
    let reached = one.call::<A, _>(end, h.dt, &mut cadence);
    assert_eq!(
        reached,
        Reached::Short,
        "{name}: catch-up stopped by the collision"
    );
    let catch_up = (
        one.bits(),
        cadence.fired.clone().expect("the pair collided"),
    );
    // Live and re-booted: calls by a frame until one reports the march short; `from` the re-boot's one first call.
    let by_frames = |mut seam: Seam<R>, mut cadence: Colliding| {
        let n = increment(FRAME, h.dt);
        // As the wrapper's loop: no call once the cadence is done.
        while !Cadence::<R>::done(&cadence) {
            assert!(seam.index < end, "{name}: no collision before t = {T_GRID}");
            let reached = seam.call::<A, _>(seam.index + n, h.dt, &mut cadence);
            assert!(
                reached == Reached::Target || Cadence::<R>::done(&cadence),
                "{name}: a call ended {reached:?} with no collision"
            );
        }
        (seam.bits(), cadence.fired.expect("the pair collided"))
    };
    let live = by_frames(Seam::fresh(&s), Colliding::new());
    let pause = index_past(0.7, h.dt);
    let mut rebooted = Seam::fresh(&s);
    let mut cadence = Colliding::new();
    assert_eq!(
        rebooted.call::<A, _>(pause, h.dt, &mut cadence),
        Reached::Target,
        "{name}: the pause is before the collision"
    );
    let rebooted = by_frames(rebooted, cadence);
    for (arm, (bits, fired)) in [("live", &live), ("re-booted", &rebooted)] {
        assert!(
            *bits == catch_up.0,
            "{name}: the {arm} march's latched state differs from the catch-up's"
        );
        assert!(
            *fired == catch_up.1,
            "{name}: the {arm} march fired on another state"
        );
    }
    let direct = collided::<Q, R>(kind, true, past(delta));
    let (t_end, boundary, state_len) = (direct.t_end, direct.boundary, direct.state.len());
    assert!(
        catch_up.0[..state_len] == direct.state[..],
        "{name}: ADVANCE does not return the direct march's latched state"
    );
    check_latched(
        &name,
        &Collided {
            state: catch_up.0[..state_len].to_vec(),
            fired: catch_up.1.clone(),
            ..direct
        },
        delta,
    );
    println!(
        "{name}: latched at t_end = {:.6} (boundaries {} and {}), live, catch-up and re-boot bitwise",
        t_end,
        f64::from(boundary) * delta,
        f64::from(boundary + 1) * delta
    );
}

/// [`check_collision`] for one occupant on one quantum at both precisions and both horizons.
fn check_collision_all<A: Advance, Q: Quantum>(kind: Kind) {
    for t in HORIZONS {
        check_collision::<A, Q, f64>(kind, Horizon::of(t));
        check_collision::<A, Q, f32>(kind, Horizon::of(t));
    }
}

#[test]
fn sync_quantum_bitwise_collision() {
    check_collision_all::<Hg<Register>, Register>(Kind::Heggie);
    check_collision_all::<Hg<Tenth>, Tenth>(Kind::Heggie);
    check_collision_all::<Hg<Fifth>, Fifth>(Kind::Heggie);
    check_collision_all::<Az<Register>, Register>(Kind::AarsethZare);
    check_collision_all::<Az<Tenth>, Tenth>(Kind::AarsethZare);
    check_collision_all::<Az<Fifth>, Fifth>(Kind::AarsethZare);
    check_collision_all::<Lh<Register>, Register>(Kind::LogH);
    check_collision_all::<Lh<Tenth>, Tenth>(Kind::LogH);
    check_collision_all::<Lh<Fifth>, Fifth>(Kind::LogH);
}

negative_control!(
    sync_quantum_bitwise_collision,
    "a march that carries the collided copy on to the next boundary must not read as latched and fail",
    expected = "is not latched at the firing step",
    {
        let at = collided::<Register, f64>(Kind::Heggie, true, past(Register::DELTA));
        let on = collided::<Register, f64>(Kind::Heggie, false, at.boundary + 1);
        check_latched("Heggie, carried on", &on, Register::DELTA);
    }
);

/// [`check_latched`]'s `t_end` arm on the direct marches: each kind, quantum and precision.
fn check_t_end(hold_back: bool) {
    let each = |kind: Kind, delta: f64, c: Collided, precision: &str| {
        let c = if hold_back {
            Collided {
                t_end: f64::from(c.boundary) * delta,
                ..c
            }
        } else {
            c
        };
        let name = format!("{kind:?} × RK4, Δ_sync = {delta}, {precision}");
        check_latched(&name, &c, delta);
        println!(
            "{name}: t_end = {:.9}, after boundary {}",
            c.t_end, c.boundary
        );
    };
    for kind in [Kind::Heggie, Kind::AarsethZare, Kind::LogH] {
        let (r, t) = (Register::DELTA, Tenth::DELTA);
        each(
            kind,
            r,
            collided::<Register, f64>(kind, true, past(r)),
            "f64",
        );
        each(
            kind,
            r,
            collided::<Register, f32>(kind, true, past(r)),
            "f32",
        );
        each(kind, t, collided::<Tenth, f64>(kind, true, past(t)), "f64");
        each(kind, t, collided::<Tenth, f32>(kind, true, past(t)), "f32");
        let f = Fifth::DELTA;
        each(kind, f, collided::<Fifth, f64>(kind, true, past(f)), "f64");
        each(kind, f, collided::<Fifth, f32>(kind, true, past(f)), "f32");
    }
}

#[test]
fn sync_quantum_bitwise_collision_t_end() {
    check_t_end(false);
}

negative_control!(
    sync_quantum_bitwise_collision_t_end,
    "a t_end held back to the boundary before the collision must not read as the firing step's time and fail",
    expected = "is not the firing step's time",
    check_t_end(true)
);

// ── The step budget across calls ───────────────────────────────────────────────────────────────────────────────

/// The step total [`Tight`] allows: more than any one interval of Burrau's march takes and fewer than the march to
/// [`T_GRID`] takes together, both of which [`check_budget`] asserts, so that only a total carried across calls spends
/// it where the one call does. A fixture input, not a threshold.
const TIGHT_STEPS: u32 = 1000;

/// [`Register`]'s values on a budget of [`TIGHT_STEPS`] steps at rate 0.
struct Tight;

impl Quantum for Tight {
    const DELTA: f64 = DELTA_SYNC;
}

impl HgConfig for Tight {
    fn params<R: AzReal>(delta_sync: R, eta: R) -> HgParams<R> {
        HgParams {
            eta,
            delta_sync,
            n_min: TIGHT_STEPS,
            step_budget_rate: R::default(),
            ..hg_values(DELTA_SYNC)
        }
    }
}

impl AzConfig for Tight {
    fn params<R: AzReal>(delta_sync: R, eta: R) -> AzParams<R> {
        AzParams {
            eta,
            delta_sync,
            n_min: TIGHT_STEPS,
            step_budget_rate: R::default(),
            ..az_values(DELTA_SYNC)
        }
    }
}

impl LhConfig for Tight {
    fn params<R: AzReal>(delta_sync: R, eta: R) -> LhParams<R> {
        LhParams {
            eta,
            delta_sync,
            n_min: TIGHT_STEPS,
            step_budget_rate: R::default(),
            ..lh_values(DELTA_SYNC)
        }
    }
}

/// `A` on [`Tight`] at `R`, `T = 50`: one `ADVANCE` to [`T_GRID`] (catch-up) runs out of budget after its first
/// interval; live calls by a frame, stopped at the first that reports the budget spent, end bitwise where it did.
fn check_budget<A: Advance, R: P>(name: &str) {
    let h = Horizon::of(50.0);
    let s = burrau::<R>();
    let mut one = Seam::fresh(&s);
    let reached = one.call::<A, _>(index_past(T_GRID, h.dt), h.dt, &mut Free::new());
    assert_eq!(
        reached,
        Reached::Exhausted,
        "{name}: the budget binds before t = {T_GRID}"
    );
    let n = increment(FRAME, h.dt);
    let mut live = Seam::fresh(&s);
    let mut reached = Reached::Target;
    let end = index_past(T_GRID, h.dt);
    while reached == Reached::Target && live.index + n < end {
        reached = live.call::<A, _>(live.index + n, h.dt, &mut Free::new());
    }
    let after = off_grid(live.index, h.dt, DELTA_SYNC);
    assert!(
        after > 1,
        "{name}: the budget ran out in the first interval, at boundary {after}"
    );
    println!(
        "{name}: catch-up and live ({n} macro-steps a call) both {reached:?}, live in its call to boundary {after}; \
         live bitwise {}",
        live.bits() == one.bits()
    );
    assert_eq!(
        reached,
        Reached::Exhausted,
        "{name}: the live march ended {reached:?}"
    );
    assert!(
        live.bits() == one.bits(),
        "{name}: the live march spends its budget elsewhere than the catch-up: the step total is not carried"
    );
}

#[test]
fn sync_quantum_bitwise_budget() {
    check_budget::<Hg<Tight>, f64>("Heggie × RK4, f64");
    check_budget::<Lh<Tight>, f64>("logH × RK4, f64");
    check_budget::<Az<Tight>, f64>("Aarseth–Zare × RK4, f64");
    check_budget::<Hg<Tight>, f32>("Heggie × RK4, f32");
    check_budget::<Lh<Tight>, f32>("logH × RK4, f32");
    check_budget::<Az<Tight>, f32>("Aarseth–Zare × RK4, f32");
}

/// `A` with the running step total dropped from the buffer before each call, so each call's budget starts afresh. Never
/// an occupant; a control's (Aarseth–Zare's seam before it carried the total).
#[cfg(feature = "controls")]
struct Forgetful<A>(core::marker::PhantomData<A>);

#[cfg(feature = "controls")]
impl<A: Advance> Advance for Forgetful<A> {
    fn advance<R: AdvanceReal, C: Cadence<R>>(
        state: &State<R>,
        geom: &Geom<R>,
        t_now: u32,
        t_target: u32,
        params: &AdvanceParams<R>,
        cadence: &mut C,
    ) -> Advanced<R> {
        A::advance(state, geom, t_now, t_target, params, cadence)
    }

    fn advance_carrying<R: AdvanceReal, C: Cadence<R>>(
        state: &State<R>,
        geom: &Geom<R>,
        t_now: u32,
        t_target: u32,
        params: &AdvanceParams<R>,
        cadence: &mut C,
        carried: &mut Carried<R>,
    ) -> (Advanced<R>, Reached) {
        carried.steps = 0;
        A::advance_carrying(state, geom, t_now, t_target, params, cadence, carried)
    }
}

negative_control!(
    sync_quantum_bitwise_budget,
    "a seam that starts its step total afresh at each call never spends the budget the one call spends, and must fail",
    expected = "the live march ended Target",
    check_budget::<Forgetful<Az<Tight>>, f64>("Aarseth–Zare × RK4, the total dropped")
);

/// The Aarseth–Zare occupant's terminal on a landing step, written from integrator contract Part 2a § "The
/// sync grid is a fixed quantum of physical time": "a terminal event … still latches at the step it fires on, and
/// the copy's march ends there", not from the implementation:
/// - `done_on_each_landing`: Aarseth–Zare + RK4 marched over four sync boundaries, with a terminal that fires
///   on the landing step of the first, second and third interval in turn, at f32 and f64. The march ends at that step:
///   its state is bitwise the landing state of the same march run to that boundary with no terminal, its accepted steps
///   are that march's, its time is that boundary's exactly (the landing takes no tolerance), the end is `Done`, and the
///   march never registered past the landing (re-registrations equal to the boundaries landed on, so no registration of
///   the next interval was made).
///
/// The negative control runs the same check with a terminal whose `done` is first seen one read late, the landing
/// step's own read missed: the march then registers the next interval before it stops, and the check fails.
mod landing_terminal {
    #[cfg(feature = "controls")]
    use std::cell::Cell;

    use kernel::driver::advance::Cadence;
    use kernel::occupant::rk4::Rk4;
    use kernel::occupant::{Geom, State};
    use kernel::regularisation::az::{march, AzCount, AzParams, AzReal, End, ExplicitTest};
    use validation::negative_control;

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

    /// Step control values for the test: `η = 0.01`, `Δ_sync = 1/8` (exact in binary), `TINY` `1e-37` / `1e-300`,
    /// `f = 0.02`, a budget no march here comes near, the landing clamp and retakes on (the secant's 4, the bisection's 64,
    /// Part 2b). The `|R₃|` floor is `TINY` and the landing takes no tolerance.
    fn params<R: AzReal>() -> AzParams<R> {
        AzParams {
            eta: R::at_width(0.01, 0.01),
            delta_sync: R::at_width(0.125, 0.125),
            tiny: R::at_width(1e-37, 1e-300),
            predictive_f: R::at_width(0.02, 0.02),
            step_budget_rate: R::at_width(1e7, 1e7),
            n_min: 1_000_000,
            clamp: true,
            secant_tries: 4,
            bisect_tries: 64,
        }
    }

    /// Three bodies of masses 3, 4, 5 (over 12) on Burrau's triangle (lengths over 5), with small momenta summing to zero.
    fn burrau<R: P>() -> State<R> {
        let m = [3.0 / 12.0, 4.0 / 12.0, 5.0 / 12.0];
        let r = [[1.0, 3.0], [-2.0, -1.0], [1.0, -1.0]].map(|x: [f64; 2]| x.map(|c| c / 5.0));
        let p = [[0.03, -0.01], [-0.02, 0.04], [-0.01, -0.03]];
        State {
            m: m.map(R::of),
            r: r.map(|x| x.map(R::of)),
            p: p.map(|x| x.map(R::of)),
        }
    }

    /// The bits of a state's positions and momenta.
    fn bits<R: P>(s: &State<R>) -> Vec<u64> {
        s.r.iter()
            .chain(s.p.iter())
            .flatten()
            .map(|&x| Into::<f64>::into(x).to_bits())
            .collect()
    }

    /// A cadence that is never done.
    struct Never;

    impl<R> Cadence<R> for Never {
        fn after_step(&mut self, _state: &mut State<R>, _geom: &mut Geom<R>) {}
        fn done(&self) -> bool {
            false
        }
    }

    /// A terminal that fires once `n` steps have been kept: done from the read after the `n`-th step on.
    struct FiresAt {
        n: u32,
        kept: u32,
    }

    impl<R> Cadence<R> for FiresAt {
        fn after_step(&mut self, _state: &mut State<R>, _geom: &mut Geom<R>) {
            self.kept += 1;
        }
        fn done(&self) -> bool {
            self.kept >= self.n
        }
    }

    /// A terminal that fires once `n` steps have been kept, but whose first read after firing reports not done (a
    /// control's: the landing step's own read missed).
    #[cfg(feature = "controls")]
    struct SeenLate {
        n: u32,
        kept: u32,
        missed: Cell<bool>,
    }

    #[cfg(feature = "controls")]
    impl<R> Cadence<R> for SeenLate {
        fn after_step(&mut self, _state: &mut State<R>, _geom: &mut Geom<R>) {
            self.kept += 1;
        }
        fn done(&self) -> bool {
            if self.kept < self.n {
                false
            } else if !self.missed.get() {
                self.missed.set(true);
                false
            } else {
                true
            }
        }
    }

    /// The terminal cadence under test, built to fire at `n` kept steps.
    type Terminal<C> = fn(u32) -> C;

    /// For each boundary `j` in 1..=3 at `R`: the march from boundary 0 to 4 with a terminal that fires on interval `j`'s
    /// landing step ends at that step, latched (see the module's note).
    fn check_each_landing<R: P, C: Cadence<R>>(terminal: Terminal<C>) {
        let s = burrau::<R>();
        let prm = params::<R>();
        let delta: f64 = prm.delta_sync.into();
        for j in 1..=3u32 {
            let reference = march::<Rk4, R, Never, ExplicitTest>(
                &s,
                0,
                j,
                AzCount::new(),
                &prm,
                &mut Never,
                &mut ExplicitTest,
            );
            assert_eq!(
                (reference.boundary, reference.count.end),
                (j, End::Marching),
                "the fixture lands on boundary {j} with no terminal"
            );
            let n = reference.count.accepted;
            let mut c = terminal(n);
            let out = march::<Rk4, R, C, ExplicitTest>(
                &s,
                0,
                4,
                AzCount::new(),
                &prm,
                &mut c,
                &mut ExplicitTest,
            );
            assert_eq!(
            out.count.re_registrations, j,
            "a terminal on boundary {j}'s landing step ends the march there, no later interval registered"
        );
            assert_eq!(out.count.end, End::Done, "the march ended on the terminal");
            assert_eq!(
                out.count.accepted, n,
                "no step is kept past the landing step the terminal fired on (boundary {j})"
            );
            assert_eq!(
                bits(&out.state),
                bits(&reference.state),
                "the latched state is boundary {j}'s landing state"
            );
            let t: f64 = out.t.into();
            let at = f64::from(j) * delta;
            // No landing tolerance: the time is the boundary's exactly (`j·Δ_sync`, exact for `Δ_sync = 1/8`).
            assert_eq!(
                t, at,
                "the latched time {t} is boundary {j}'s, {at}, exactly"
            );
        }
    }

    #[test]
    fn done_on_each_landing() {
        check_each_landing::<f64, FiresAt>(|n| FiresAt { n, kept: 0 });
        check_each_landing::<f32, FiresAt>(|n| FiresAt { n, kept: 0 });
    }

    negative_control!(
        done_on_each_landing,
        "the terminal's done seen one read late, the landing step's read missed",
        expected = "ends the march there, no later interval registered",
        check_each_landing::<f64, SeenLate>(|n| SeenLate {
            n,
            kept: 0,
            missed: Cell::new(false),
        })
    );
}

/// The seam end (the `Reached` seam), written from integrator contract Part 2a
/// § "The sync grid is a fixed quantum of physical time", Part 2a § "What this preserves, and what it costs",
/// payload §2 (`t_end_step`, `sim_failed` and its detail) and §4 (one Welford sample per completed macro-step), not
/// from the implementation:
/// - `seam_non_finite_latches`, `seam_exhausted_latches`: a terminal "still latches at the step it
///   fires on, and the copy's march ends there" (that section's bullet). A scripted occupant, through the wrapper,
///   ends its march at its fourth call, after three completed calls whose steps were never `N_sub`: the run stops at
///   once (no further call), `t_end_step = 3`, the Welford co-moments those of exactly the three completed states, the
///   state the one the occupant latched; non-finite is `sim_failed` with detail 2 (a finite state, payload §2), a spent
///   budget `running`.
/// - `seam_failed_over_collision`: `sim_failed` takes precedence: a march that ends non-finite on the step a
///   collision fires stays `sim_failed` through the monitored write, `dmin_pair` its sentinel; the same step reported
///   short is labelled `collision`, so the fixture does fire one.
/// - `sync_grid_routes`: "live march, catch-up and re-boot after eviction reach the same state at the same grid
///   time, bitwise", the grid independent of frame timing: Aarseth–Zare + RK4 through the wrapper at macro-steps
///   `1/16, 1/8, 3/32, 3/16, 0.1, 1/4, 3/8, 1/2` gives the same `r`, `p` and step total at each grid time, at f32 and
///   f64; every macro-step completed (`t_end_step = horizon_steps`, `bounded`); and at `dt_macro = 3/16` the Welford
///   samples are the boundary states `t = 1/8` and `t = 3/8`, as the playhead reads them.
/// - `none_bitwise_every_stepper`: `none` composed with each of Euler, KDK, RK4, Yoshida-4 and Yoshida-6 is
///   bitwise the stepper's own run through the wrapper, at f32 and f64, under a cadence done at every substep of the
///   first three macro-steps and never, and through the monitored write with and without a collision radius.
///
/// Each check takes the code under test as a function, so its negative control runs the same check on a faulty
/// one.
mod seam_end {
    use std::fmt::Debug;

    use kernel::decode::Ic;
    use kernel::detect::collision::CollisionRadius;
    use kernel::driver::advance::{
        Advance, AdvanceParams, AdvanceReal, Advanced, Cadence, Reached,
    };
    use kernel::driver::substep::NsubThresholds;
    use kernel::driver::welford::{self, Welford};
    use kernel::driver::wrapper::{
        integrate_detecting, integrate_with, WrapperReal, WrapperUniforms,
    };
    use kernel::generated::nsub_thresholds::NSUB_TABLE_ROWS;
    use kernel::occupant::euler::Euler;
    use kernel::occupant::kdk::Kdk;
    use kernel::occupant::rk4::Rk4;
    use kernel::occupant::yoshida4::Yoshida4;
    use kernel::occupant::yoshida6::Yoshida6;
    use kernel::occupant::{CapabilityProfile, Geom, State, Stepper};
    use kernel::payload::{
        sd_detail, sd_dmin_pair, sd_state, tm_t_end_step, SimStateBaseOf, SD_DMIN_PAIR_SENTINEL,
        STATE_BOUNDED, STATE_COLLISION, STATE_RUNNING, STATE_SIM_FAILED,
    };
    use kernel::regularisation::az::{AarsethZare, AzConfig, AzParams, AzReal};
    use kernel::regularisation::{Composed, Kind, NoRegularisation, Regularisation};
    use kernel::shape::shape;
    use spirv_std::glam::UVec4;
    use validation::negative_control;

    // ── Fixtures ───────────────────────────────────────────────────────────────────────────────────────────────────

    /// A precision the tests run at.
    trait P: AzReal + WrapperReal + Debug {
        fn of(x: f64) -> Self;
        fn bits(self) -> u64;
    }

    impl P for f32 {
        fn of(x: f64) -> f32 {
            x as f32
        }
        fn bits(self) -> u64 {
            u64::from(self.to_bits())
        }
    }

    impl P for f64 {
        fn of(x: f64) -> f64 {
            x
        }
        fn bits(self) -> u64 {
            self.to_bits()
        }
    }

    /// Burrau's masses 3, 4, 5 on their triangle with small momenta summing to zero, in the gauge `M = 1` (masses over 12,
    /// lengths over 5): every pair at least 0.6 apart.
    fn burrau<R: P>() -> Ic<R> {
        let m = [3.0 / 12.0, 4.0 / 12.0, 5.0 / 12.0];
        let r = [[1.0, 3.0], [-2.0, -1.0], [1.0, -1.0]].map(|x: [f64; 2]| x.map(|c| c / 5.0));
        let p = [[0.03, -0.01], [-0.02, 0.04], [-0.01, -0.03]];
        Ic {
            m: m.map(R::of),
            r: r.map(|x| x.map(R::of)),
            p: p.map(|x| x.map(R::of)),
        }
    }

    /// A sim key: `dt_macro`, `horizon_steps`, `N_max = 4`, every `N_sub` threshold the largest finite f32.
    fn key<R: P>(dt_macro: f64, horizon_steps: u32) -> WrapperUniforms<R> {
        WrapperUniforms {
            dt_macro: R::of(dt_macro),
            horizon_steps,
            n_max: 4,
            thresholds: NsubThresholds {
                rows: [UVec4::splat(f32::MAX.to_bits()); NSUB_TABLE_ROWS],
            },
        }
    }

    /// The bits of `r` and `p`.
    fn rp_bits<R: P>(r: &[[R; 2]; 3], p: &[[R; 2]; 3]) -> Vec<u64> {
        r.iter()
            .chain(p.iter())
            .flatten()
            .map(|x| x.bits())
            .collect()
    }

    /// A cadence that counts its calls and is done from its `n`-th on (never, at `u32::MAX`).
    struct DoneAfter {
        n: u32,
        calls: u32,
    }

    impl DoneAfter {
        fn new(n: u32) -> Self {
            DoneAfter { n, calls: 0 }
        }
    }

    impl<R> Cadence<R> for DoneAfter {
        fn after_step(&mut self, _state: &mut State<R>, _geom: &mut Geom<R>) {
            self.calls += 1;
        }
        fn done(&self) -> bool {
            self.calls >= self.n
        }
    }

    /// Aarseth–Zare test values (test inputs, not the calibrations): `η = 0.01`, `Δ_sync = 1/8` (exact in binary), the
    /// reference's `TINY`, which is also the `|R₃|` floor, the predictive limit's `f = 0.02`, a budget that does not
    /// bind, the clamp and the landing's retakes on (the secant's 4, the bisection's 64, Part 2b); the landing takes no
    /// tolerance.
    struct Grid;

    impl AzConfig for Grid {
        fn params<R: AzReal>(delta_sync: R, eta: R) -> AzParams<R> {
            AzParams {
                eta,
                delta_sync,
                tiny: R::at_width(1e-37, 1e-300),
                predictive_f: R::at_width(0.02, 0.02),
                step_budget_rate: R::at_width(1e7, 1e7),
                n_min: 1_000_000,
                clamp: true,
                secant_tries: 4,
                bisect_tries: 64,
            }
        }
    }

    /// Aarseth–Zare + RK4.
    type AzRk4 = Composed<Rk4, AarsethZare<Grid>>;

    /// `A` read by the stepper's rule alone (the default `advance_reaching`): its end dropped (a control's).
    #[cfg(feature = "controls")]
    struct ByCount<A>(core::marker::PhantomData<A>);

    #[cfg(feature = "controls")]
    impl<A: Advance> Advance for ByCount<A> {
        fn advance<R: AdvanceReal, C: Cadence<R>>(
            state: &State<R>,
            geom: &Geom<R>,
            t_now: u32,
            t_target: u32,
            params: &AdvanceParams<R>,
            cadence: &mut C,
        ) -> Advanced<R> {
            A::advance(state, geom, t_now, t_target, params, cadence)
        }
    }

    /// `A` with every call reported as its target reached (a control's).
    #[cfg(feature = "controls")]
    struct AlwaysTarget<A>(core::marker::PhantomData<A>);

    #[cfg(feature = "controls")]
    impl<A: Advance> Advance for AlwaysTarget<A> {
        fn advance<R: AdvanceReal, C: Cadence<R>>(
            state: &State<R>,
            geom: &Geom<R>,
            t_now: u32,
            t_target: u32,
            params: &AdvanceParams<R>,
            cadence: &mut C,
        ) -> Advanced<R> {
            A::advance(state, geom, t_now, t_target, params, cadence)
        }

        fn advance_reaching<R: AdvanceReal, C: Cadence<R>>(
            state: &State<R>,
            geom: &Geom<R>,
            t_now: u32,
            t_target: u32,
            params: &AdvanceParams<R>,
            cadence: &mut C,
        ) -> (Advanced<R>, Reached) {
            (
                A::advance(state, geom, t_now, t_target, params, cadence),
                Reached::Target,
            )
        }
    }

    // ── A scripted occupant that owns its time mapping ─────────────────────────────────────────────────────────────

    /// The ends a [`Script`] reports at its firing call.
    const SHORT: u8 = 1;
    const NON_FINITE: u8 = 2;
    const EXHAUSTED: u8 = 3;

    fn end_of(end: u8) -> Reached {
        match end {
            SHORT => Reached::Short,
            NON_FINITE => Reached::NonFinite,
            EXHAUSTED => Reached::Exhausted,
            _ => Reached::Target,
        }
    }

    /// One scripted call's move: body 0 shifted by `1/64` in `x`, which changes the shape.
    fn moved<R: AdvanceReal>(s: &State<R>) -> State<R> {
        let mut s = *s;
        s.r[0][0] = s.r[0][0] + R::count(1) / R::count(64);
        s
    }

    /// A stand-in regularisation (owning its time mapping, `KIND` Aarseth–Zare): every call before `t_now = FIRE` moves the
    /// state ([`moved`]), runs the cadence once, reports 3 steps (never the wrapper's `N_sub`, 4 or 1) and its target
    /// reached. The call at `FIRE` reports `END`: with `COLLIDE` it moves body 1 to `1/128` from body 0 and runs the
    /// cadence there, one step; without, it takes no step and returns its state as it was. Later calls move as before, so
    /// a wrapper that ran on past an ended march would show it.
    struct Script<const FIRE: u32, const END: u8, const COLLIDE: bool>;

    impl<const FIRE: u32, const END: u8, const COLLIDE: bool> Regularisation
        for Script<FIRE, END, COLLIDE>
    {
        const KIND: Kind = Kind::AarsethZare;

        fn profile<S: Stepper>() -> CapabilityProfile {
            AarsethZare::<Grid>::profile::<S>()
        }

        fn advance<S: Stepper, R: AdvanceReal, C: Cadence<R>>(
            state: &State<R>,
            geom: &Geom<R>,
            t_now: u32,
            t_target: u32,
            params: &AdvanceParams<R>,
            cadence: &mut C,
        ) -> Advanced<R> {
            Self::advance_reaching::<S, R, C>(state, geom, t_now, t_target, params, cadence).0
        }

        fn advance_reaching<S: Stepper, R: AdvanceReal, C: Cadence<R>>(
            state: &State<R>,
            _geom: &Geom<R>,
            t_now: u32,
            _t_target: u32,
            _params: &AdvanceParams<R>,
            cadence: &mut C,
        ) -> (Advanced<R>, Reached) {
            if t_now == FIRE {
                if COLLIDE {
                    let mut s = *state;
                    s.r[1] = [s.r[0][0] + R::count(1) / R::count(128), s.r[0][1]];
                    let mut g = Geom::new(&s.m, &s.r);
                    cadence.after_step(&mut s, &mut g);
                    return (
                        Advanced {
                            state: s,
                            geom: g,
                            substeps: 1,
                        },
                        end_of(END),
                    );
                }
                return (
                    Advanced {
                        state: *state,
                        geom: Geom::new(&state.m, &state.r),
                        substeps: 0,
                    },
                    end_of(END),
                );
            }
            let mut s = moved(state);
            let mut g = Geom::new(&s.m, &s.r);
            cadence.after_step(&mut s, &mut g);
            (
                Advanced {
                    state: s,
                    geom: g,
                    substeps: 3,
                },
                Reached::Target,
            )
        }
    }

    /// The wrapper's run of `ic` under `uniforms` with the cadence `C`.
    type Run<C> = fn(&Ic<f64>, &WrapperUniforms<f64>, &mut C) -> SimStateBaseOf<f64>;

    fn run_by<A: Advance, C: Cadence<f64>>(
        ic: &Ic<f64>,
        uniforms: &WrapperUniforms<f64>,
        cadence: &mut C,
    ) -> SimStateBaseOf<f64> {
        integrate_with::<A, f64, C>(ic, uniforms, cadence)
    }

    /// The script's states after its first `n` calls, and the Welford co-moments of those `n` macro-steps at
    /// `dt_macro = 1/16`: a sample at every landing, every second macro-step (`Δ_sync = 1/8`), its count the landings.
    fn model(n: u32) -> (State<f64>, Welford<f64>) {
        let ic = burrau::<f64>();
        let n_0 = shape(ic.r, ic.m);
        let mut s = State {
            m: ic.m,
            r: ic.r,
            p: ic.p,
        };
        let mut w = Welford::default();
        for k in 1..=n {
            s = moved(&s);
            if k.is_multiple_of(2) {
                w = w.update(welford::y(s.r, s.m, n_0), k / 2, 1.0 / 8.0);
            }
        }
        (s, w)
    }

    /// A march ended at the fourth call (`t_now = 3`) of eight, through the wrapper: the run is `expected`, latched there.
    fn check_latch(run: Run<DoneAfter>, expected: u32, what: &str) {
        let ic = burrau::<f64>();
        let mut cadence = DoneAfter::new(u32::MAX);
        let out = run(&ic, &key(1.0 / 16.0, 8), &mut cadence);
        assert_eq!(
            sd_state(out.packed_a),
            expected,
            "{what}: state {}",
            sd_state(out.packed_a)
        );
        assert_eq!(
            tm_t_end_step(out.times),
            3,
            "the run latches at the macro-step its march ended in, which is not completed"
        );
        assert_eq!(cadence.calls, 3, "an ended march is never run on");
        assert_eq!(out.total_substeps, 9, "the steps the occupant reported");
        let (s, w) = model(3);
        assert_eq!(
            rp_bits(&out.r, &out.p),
            rp_bits(&s.r, &s.p),
            "the state is the one the occupant latched"
        );
        assert_eq!(
            (out.mean_y.to_bits(), out.C_ty.to_bits()),
            (w.mean_y.to_bits(), w.c_ty.to_bits()),
            "one Welford sample per landing, none for the interval that ended"
        );
        assert!(w.mean_y != 0.0, "the sample sees the shape move");
    }

    // ── Tests ──────────────────────────────────────────────────────────────────────────────────────────────────────

    type NonFiniteAt3 = Composed<Rk4, Script<3, NON_FINITE, false>>;
    type ExhaustedAt3 = Composed<Rk4, Script<3, EXHAUSTED, false>>;

    fn check_non_finite(run: Run<DoneAfter>, monitored: fn(&Ic<f64>) -> SimStateBaseOf<f64>) {
        check_latch(
            run,
            STATE_SIM_FAILED,
            "a march ended non-finite fails the run",
        );
        let mut cadence = DoneAfter::new(u32::MAX);
        let out = run(&burrau(), &key(1.0 / 16.0, 8), &mut cadence);
        assert_eq!(
            sd_detail(out.packed_a),
            2,
            "a non-finite end on a finite state is detail 2"
        );
        let full = monitored(&burrau());
        assert_eq!(
            sd_state(full.packed_a),
            STATE_SIM_FAILED,
            "monitored keeps sim_failed"
        );
        assert_eq!(sd_detail(full.packed_a), 2, "monitored keeps the detail");
        assert_eq!(tm_t_end_step(full.times), 3, "monitored keeps t_end_step");
        assert_eq!(
            sd_dmin_pair(full.packed_a),
            SD_DMIN_PAIR_SENTINEL,
            "a failed run's dmin_pair is its sentinel"
        );
    }

    fn monitored_non_finite(ic: &Ic<f64>) -> SimStateBaseOf<f64> {
        integrate_detecting::<NonFiniteAt3, f64>(ic, &key(1.0 / 16.0, 8), CollisionRadius::none())
    }

    #[test]
    fn seam_non_finite_latches() {
        check_non_finite(run_by::<NonFiniteAt3, DoneAfter>, monitored_non_finite);
    }

    negative_control!(
        seam_non_finite_latches,
        "the march's end dropped, the occupant read by the stepper's rule",
        expected = "a march ended non-finite fails the run",
        check_non_finite(run_by::<ByCount<NonFiniteAt3>, DoneAfter>, |ic| {
            integrate_detecting::<ByCount<NonFiniteAt3>, f64>(
                ic,
                &key(1.0 / 16.0, 8),
                CollisionRadius::none(),
            )
        })
    );

    #[test]
    fn seam_exhausted_latches() {
        check_latch(
            run_by::<ExhaustedAt3, DoneAfter>,
            STATE_RUNNING,
            "a spent budget stops the copy as it stood",
        );
    }

    negative_control!(
        seam_exhausted_latches,
        "the march ended one call later than the check expects",
        expected = "the run latches at the macro-step its march ended in",
        check_latch(
            run_by::<Composed<Rk4, Script<4, EXHAUSTED, false>>, DoneAfter>,
            STATE_RUNNING,
            "a spent budget stops the copy as it stood",
        )
    );

    /// The run of `ic` with the wrapper's own cadence at collision radius `r_coll = 1/20`, its monitored fields written.
    type Detecting = fn(&Ic<f64>) -> SimStateBaseOf<f64>;

    fn detecting<A: Advance>(ic: &Ic<f64>) -> SimStateBaseOf<f64> {
        integrate_detecting::<A, f64>(ic, &key(1.0 / 16.0, 8), CollisionRadius::from_r_coll(0.05))
    }

    /// `sim_failed` takes precedence: the march ended non-finite on the step a collision fired stays `sim_failed`.
    fn check_failed_over_collision(failing: Detecting) {
        let out = failing(&burrau());
        assert_eq!(
            sd_state(out.packed_a),
            STATE_SIM_FAILED,
            "sim_failed first over a collision: state {}",
            sd_state(out.packed_a)
        );
        assert_eq!(sd_detail(out.packed_a), 2, "the failure's detail");
        assert_eq!(
            sd_dmin_pair(out.packed_a),
            SD_DMIN_PAIR_SENTINEL,
            "a failed run's dmin_pair is its sentinel"
        );
        assert_eq!(
            tm_t_end_step(out.times),
            3,
            "latched at the step it fired on"
        );
    }

    #[test]
    fn seam_failed_over_collision() {
        let short = detecting::<Composed<Rk4, Script<3, SHORT, true>>>(&burrau());
        assert_eq!(
            sd_state(short.packed_a),
            STATE_COLLISION,
            "the fixture's step fires a collision"
        );
        assert_eq!(tm_t_end_step(short.times), 3);
        check_failed_over_collision(detecting::<Composed<Rk4, Script<3, NON_FINITE, true>>>);
    }

    negative_control!(
        seam_failed_over_collision,
        "the same colliding step reported short, not non-finite",
        expected = "sim_failed first over a collision",
        check_failed_over_collision(detecting::<Composed<Rk4, Script<3, SHORT, true>>>)
    );

    // ── The fixed sync grid through the wrapper ──────────────────────────────────────────────────────────────────────

    /// The wrapper's run by an occupant under a quiet cadence.
    type GridRun<R> = fn(&Ic<R>, &WrapperUniforms<R>) -> SimStateBaseOf<R>;

    fn quiet<A: Advance, R: P>(ic: &Ic<R>, uniforms: &WrapperUniforms<R>) -> SimStateBaseOf<R> {
        integrate_with::<A, R, DoneAfter>(ic, uniforms, &mut DoneAfter::new(u32::MAX))
    }

    /// Every `(dt_macro, horizon_steps)` in `routes` reaches, by the march stopping only on the grid, the same grid time:
    /// each run's macro-steps all completed and the run `bounded`, and every run's `r`, `p` and step total bitwise the
    /// first's.
    fn check_routes<R: P>(run: GridRun<R>, routes: &[(f64, u32)]) -> SimStateBaseOf<R> {
        let ic = burrau::<R>();
        let first = run(&ic, &key(routes[0].0, routes[0].1));
        assert!(first.total_substeps > 0, "the march stepped");
        for &(dt, h) in routes {
            let out = run(&ic, &key(dt, h));
            assert_eq!(
                tm_t_end_step(out.times),
                h,
                "every macro-step whose march landed on the grid is completed (dt_macro {dt})"
            );
            assert_eq!(sd_state(out.packed_a), STATE_BOUNDED, "dt_macro {dt}");
            assert_eq!(
            (rp_bits(&out.r, &out.p), out.total_substeps),
            (rp_bits(&first.r, &first.p), first.total_substeps),
            "live march, catch-up and re-boot reach the same state bitwise: dt_macro {dt} × {h} against {:?}",
            routes[0]
        );
        }
        first
    }

    /// Routes to `t = 3/8`, the boundary `k = 3`: each's last target at or after it and before `t = 1/2`.
    const TO_3_8: [(f64, u32); 6] = [
        (0.125, 3),
        (0.0625, 7),
        (0.1875, 2),
        (0.09375, 4),
        (0.1, 4),
        (0.375, 1),
    ];

    /// Routes to `t = 1/2`, the boundary `k = 4`.
    const TO_1_2: [(f64, u32); 4] = [(0.125, 4), (0.0625, 8), (0.25, 2), (0.5, 1)];

    fn check_grid<R: P>(run: GridRun<R>, to_3_8: &[(f64, u32)]) {
        let at_3_8 = check_routes(run, to_3_8);
        let at_1_2 = check_routes(run, &TO_1_2);
        assert_ne!(
            rp_bits(&at_3_8.r, &at_3_8.p),
            rp_bits(&at_1_2.r, &at_1_2.p),
            "the two grid times differ"
        );
        // At dt_macro = 1/16 the two landings, every second macro-step, sample the boundary states t = 1/8 and t = 1/4,
        // at spacing Δ_sync.
        let ic = burrau::<R>();
        let n_0 = shape(ic.r, ic.m);
        let b1 = run(&ic, &key(0.125, 1));
        let b2 = run(&ic, &key(0.125, 2));
        let h = R::of(0.125);
        let w = Welford::default()
            .update(welford::y(b1.r, ic.m, n_0), 1, h)
            .update(welford::y(b2.r, ic.m, n_0), 2, h);
        let out = run(&ic, &key(0.0625, 4));
        assert_eq!(
        (out.mean_y.bits(), out.C_ty.bits()),
        (w.mean_y.bits(), w.c_ty.bits()),
        "one Welford sample per landing, on the boundary state it reached: {:?} {:?} against {:?} {:?}",
        out.mean_y,
        out.C_ty,
        w.mean_y,
        w.c_ty
    );
    }

    #[test]
    fn sync_grid_routes() {
        check_grid::<f64>(quiet::<AzRk4, f64>, &TO_3_8);
        check_grid::<f32>(quiet::<AzRk4, f32>, &TO_3_8);
    }

    negative_control!(
        sync_grid_routes,
        "the march's end dropped, a macro-step completed only at N_sub steps",
        expected = "every macro-step whose march landed on the grid is completed",
        check_grid::<f64>(quiet::<ByCount<AzRk4>, f64>, &TO_3_8)
    );

    #[test]
    fn sync_grid_routes_differ() {
        check_grid::<f64>(quiet::<AzRk4, f64>, &TO_3_8);
    }

    negative_control!(
        sync_grid_routes_differ,
        "a route to t = 1/2 among the routes to t = 3/8",
        expected = "live march, catch-up and re-boot reach the same state bitwise",
        check_grid::<f64>(quiet::<AzRk4, f64>, &[(0.125, 3), (0.0625, 7), (0.0625, 8)])
    );

    // ── `none` is the stepper ──────────────────────────────────────────────────────────────────────────────────────

    type NoneRun<R> = fn(&Ic<R>, &WrapperUniforms<R>, &mut DoneAfter) -> SimStateBaseOf<R>;
    type NoneMonitored<R> = fn(&Ic<R>, &WrapperUniforms<R>, CollisionRadius) -> SimStateBaseOf<R>;

    fn with<A: Advance, R: P>(
        ic: &Ic<R>,
        uniforms: &WrapperUniforms<R>,
        cadence: &mut DoneAfter,
    ) -> SimStateBaseOf<R> {
        integrate_with::<A, R, DoneAfter>(ic, uniforms, cadence)
    }

    fn monitored<A: Advance, R: P>(
        ic: &Ic<R>,
        uniforms: &WrapperUniforms<R>,
        radius: CollisionRadius,
    ) -> SimStateBaseOf<R> {
        integrate_detecting::<A, R>(ic, uniforms, radius)
    }

    /// The run by `pair` is the run by `own`, bitwise in every field, under a cadence done at its `k`-th call for each `k`
    /// over the first three macro-steps' substeps and never, and through the monitored write.
    fn check_none<R: P>(
        (pair, own): (NoneRun<R>, NoneRun<R>),
        (pair_m, own_m): (NoneMonitored<R>, NoneMonitored<R>),
        name: &str,
    ) {
        let ic = burrau::<R>();
        let uniforms = key::<R>(1.0 / 16.0, 8);
        for k in (1..=13).chain([u32::MAX]) {
            let (mut a, mut b) = (DoneAfter::new(k), DoneAfter::new(k));
            let x = pair(&ic, &uniforms, &mut a);
            let y = own(&ic, &uniforms, &mut b);
            assert_eq!(
                (format!("{x:?}"), a.calls),
                (format!("{y:?}"), b.calls),
                "none is bitwise the stepper's own run: {name}, done at call {k}"
            );
        }
        for radius in [CollisionRadius::none(), CollisionRadius::from_r_coll(0.3)] {
            let x = pair_m(&ic, &uniforms, radius);
            let y = own_m(&ic, &uniforms, radius);
            assert_eq!(
                format!("{x:?}"),
                format!("{y:?}"),
                "none is bitwise the stepper's own run: {name}, monitored"
            );
        }
    }

    macro_rules! none_matches {
        ($s:ty, $r:ty) => {
            check_none::<$r>(
                (with::<Composed<$s, NoRegularisation>, $r>, with::<$s, $r>),
                (
                    monitored::<Composed<$s, NoRegularisation>, $r>,
                    monitored::<$s, $r>,
                ),
                concat!(stringify!($s), " at ", stringify!($r)),
            )
        };
    }

    #[test]
    fn none_bitwise_every_stepper() {
        none_matches!(Euler, f32);
        none_matches!(Euler, f64);
        none_matches!(Kdk, f32);
        none_matches!(Kdk, f64);
        none_matches!(Rk4, f32);
        none_matches!(Rk4, f64);
        none_matches!(Yoshida4, f32);
        none_matches!(Yoshida4, f64);
        none_matches!(Yoshida6, f32);
        none_matches!(Yoshida6, f64);
    }

    negative_control!(
        none_bitwise_every_stepper,
        "none read with every call its target reached",
        expected = "none is bitwise the stepper's own run",
        check_none::<f64>(
            (
                with::<AlwaysTarget<Composed<Kdk, NoRegularisation>>, f64>,
                with::<Kdk, f64>,
            ),
            (
                monitored::<Composed<Kdk, NoRegularisation>, f64>,
                monitored::<Kdk, f64>,
            ),
            "Kdk with every call counted",
        )
    );
}

/// A terminal on the landing step of a call's own target boundary, written from integrator contract
/// Part 2a § "The sync grid is a fixed quantum of physical time" ("a terminal event …
/// still latches at the step it fires on, and the copy's march ends there"; "ADVANCE … advances to the latest boundary
/// at or before `t_target`"), Part 2a's exact step-index timing invariant (`t_end_step` the completed-macro-step count,
/// latched at a terminal) and payload §4 (one Welford sample per completed macro-step), not from the implementation:
/// - `terminal_on_target_landing`: Aarseth–Zare + RK4 through the wrapper over eight macro-steps, at f32 and
///   f64, at `dt_macro = Δ_sync` and `dt_macro = 2·Δ_sync`, with a terminal that fires on the step landing on the
///   third macro-step's boundary. That step reaches the boundary, so the third macro-step is completed: the run is
///   bitwise the same wrapper run stopped by its horizon at three macro-steps (`r`, `p`, step total, `t_end_step = 3`
///   and the Welford co-moments of three samples), the cadence never run again, and the run not failed. A terminal one
///   step earlier, short of that boundary, completes only two: bitwise the run with a horizon of two macro-steps, its
///   state that of the step it fired on.
///
/// The negative control runs the same check with a seam that reads every call whose cadence is done as short of
/// its target: the third macro-step is then dropped and the check fails.
mod target_boundary_terminal {
    use std::fmt::Debug;

    use kernel::decode::Ic;
    use kernel::driver::advance::{Advance, Cadence};
    #[cfg(feature = "controls")]
    use kernel::driver::advance::{AdvanceParams, AdvanceReal, Advanced, Reached};
    use kernel::driver::substep::NsubThresholds;
    use kernel::driver::wrapper::{integrate_with, WrapperReal, WrapperUniforms};
    use kernel::generated::nsub_thresholds::NSUB_TABLE_ROWS;
    use kernel::occupant::rk4::Rk4;
    use kernel::occupant::{Geom, State};
    use kernel::payload::{sd_state, tm_t_end_step, SimStateBaseOf, STATE_SIM_FAILED};
    use kernel::regularisation::az::{AarsethZare, AzConfig, AzParams, AzReal};
    use kernel::regularisation::Composed;
    use spirv_std::glam::UVec4;
    use validation::negative_control;

    /// A precision the tests run at.
    trait P: AzReal + WrapperReal + Debug {
        fn of(x: f64) -> Self;
        fn bits(self) -> u64;
    }

    impl P for f32 {
        fn of(x: f64) -> f32 {
            x as f32
        }
        fn bits(self) -> u64 {
            u64::from(self.to_bits())
        }
    }

    impl P for f64 {
        fn of(x: f64) -> f64 {
            x
        }
        fn bits(self) -> u64 {
            self.to_bits()
        }
    }

    /// Burrau's masses 3, 4, 5 on their triangle with small momenta summing to zero, in the gauge `M = 1` (masses over 12,
    /// lengths over 5).
    fn burrau<R: P>() -> Ic<R> {
        let m = [3.0 / 12.0, 4.0 / 12.0, 5.0 / 12.0];
        let r = [[1.0, 3.0], [-2.0, -1.0], [1.0, -1.0]].map(|x: [f64; 2]| x.map(|c| c / 5.0));
        let p = [[0.03, -0.01], [-0.02, 0.04], [-0.01, -0.03]];
        Ic {
            m: m.map(R::of),
            r: r.map(|x| x.map(R::of)),
            p: p.map(|x| x.map(R::of)),
        }
    }

    /// A sim key: `dt_macro`, `horizon_steps`, `N_max = 4`, every `N_sub` threshold the largest finite f32.
    fn key<R: P>(dt_macro: f64, horizon_steps: u32) -> WrapperUniforms<R> {
        WrapperUniforms {
            dt_macro: R::of(dt_macro),
            horizon_steps,
            n_max: 4,
            thresholds: NsubThresholds {
                rows: [UVec4::splat(f32::MAX.to_bits()); NSUB_TABLE_ROWS],
            },
        }
    }

    /// A cadence that counts its calls and is done from its `n`-th on (never, at `u32::MAX`).
    struct DoneAfter {
        n: u32,
        calls: u32,
    }

    impl DoneAfter {
        fn new(n: u32) -> Self {
            DoneAfter { n, calls: 0 }
        }
    }

    impl<R> Cadence<R> for DoneAfter {
        fn after_step(&mut self, _state: &mut State<R>, _geom: &mut Geom<R>) {
            self.calls += 1;
        }
        fn done(&self) -> bool {
            self.calls >= self.n
        }
    }

    /// Aarseth–Zare test values (test inputs, not the calibrations): `η = 0.01`, `Δ_sync = 1/8` (exact in binary), the
    /// reference's `TINY`, which also floors `|R₃|`, the predictive limit's `f = 0.02`, a budget that does not bind, the
    /// clamp and the landing's retakes on (the secant's 4, the bisection's 64, Part 2b). The landing takes no tolerance.
    struct Grid;

    impl AzConfig for Grid {
        fn params<R: AzReal>(delta_sync: R, eta: R) -> AzParams<R> {
            AzParams {
                eta,
                delta_sync,
                tiny: R::at_width(1e-37, 1e-300),
                predictive_f: R::at_width(0.02, 0.02),
                step_budget_rate: R::at_width(1e7, 1e7),
                n_min: 1_000_000,
                clamp: true,
                secant_tries: 4,
                bisect_tries: 64,
            }
        }
    }

    /// Aarseth–Zare + RK4.
    type AzRk4 = Composed<Rk4, AarsethZare<Grid>>;

    /// A seam that reads every call whose cadence is done as short of its target (a control's).
    #[cfg(feature = "controls")]
    struct DoneIsShort<A>(core::marker::PhantomData<A>);

    #[cfg(feature = "controls")]
    impl<A: Advance> Advance for DoneIsShort<A> {
        fn advance<R: AdvanceReal, C: Cadence<R>>(
            state: &State<R>,
            geom: &Geom<R>,
            t_now: u32,
            t_target: u32,
            params: &AdvanceParams<R>,
            cadence: &mut C,
        ) -> Advanced<R> {
            A::advance(state, geom, t_now, t_target, params, cadence)
        }

        fn advance_reaching<R: AdvanceReal, C: Cadence<R>>(
            state: &State<R>,
            geom: &Geom<R>,
            t_now: u32,
            t_target: u32,
            params: &AdvanceParams<R>,
            cadence: &mut C,
        ) -> (Advanced<R>, Reached) {
            let (out, reached) = A::advance_reaching(state, geom, t_now, t_target, params, cadence);
            if reached == Reached::Target && cadence.done() {
                (out, Reached::Short)
            } else {
                (out, reached)
            }
        }
    }

    /// The wrapper's run by `A` at `R`.
    fn run<A: Advance, R: P>(
        dt_macro: f64,
        horizon: u32,
        cadence: &mut DoneAfter,
    ) -> SimStateBaseOf<R> {
        integrate_with::<A, R, DoneAfter>(&burrau::<R>(), &key::<R>(dt_macro, horizon), cadence)
    }

    /// The bits a run is compared on: `r`, `p`, the step total, `t_end_step` and the Welford co-moments.
    fn fingerprint<R: P>(out: &SimStateBaseOf<R>) -> Vec<u64> {
        let mut v: Vec<u64> = out
            .r
            .iter()
            .chain(out.p.iter())
            .flatten()
            .map(|x| x.bits())
            .collect();
        v.push(u64::from(out.total_substeps));
        v.push(u64::from(tm_t_end_step(out.times)));
        v.push(out.mean_y.bits());
        v.push(out.C_ty.bits());
        v
    }

    /// The check at `R` and `dt_macro`, the seam `A` under test; the reference runs are Aarseth–Zare + RK4's own.
    fn check<A: Advance, R: P>(dt_macro: f64) {
        // The reference: the run stopped by its horizon after three macro-steps, no terminal; its cadence calls are the
        // steps up to and including the one landing on the third boundary.
        let mut free3 = DoneAfter::new(u32::MAX);
        let three = run::<AzRk4, R>(dt_macro, 3, &mut free3);
        assert_eq!(
            tm_t_end_step(three.times),
            3,
            "the reference completes three macro-steps"
        );
        let mut free2 = DoneAfter::new(u32::MAX);
        let two = run::<AzRk4, R>(dt_macro, 2, &mut free2);
        let n = free3.calls;
        assert!(
            n > free2.calls + 1,
            "the third macro-step takes more than one step"
        );

        let mut on_landing = DoneAfter::new(n);
        let got = run::<A, R>(dt_macro, 8, &mut on_landing);
        assert_eq!(
        tm_t_end_step(got.times),
        3,
        "a terminal on the landing step of the target boundary completes that macro-step (dt_macro = {dt_macro})"
    );
        assert_eq!(
        fingerprint(&got),
        fingerprint(&three),
        "the run is the three completed macro-steps, bitwise, its third Welford sample the landing state"
    );
        assert_eq!(on_landing.calls, n, "an ended march is never run on");
        assert_ne!(
            sd_state(got.packed_a),
            STATE_SIM_FAILED,
            "a terminal on a landing is not a failure"
        );

        // One step earlier, short of the boundary: two macro-steps completed, the state that of the step fired on.
        let mut early = DoneAfter::new(n - 1);
        let short = run::<A, R>(dt_macro, 8, &mut early);
        assert_eq!(
            tm_t_end_step(short.times),
            2,
            "a terminal short of the target boundary leaves that macro-step uncompleted"
        );
        assert_eq!(
            (short.mean_y.bits(), short.C_ty.bits()),
            (two.mean_y.bits(), two.C_ty.bits()),
            "no Welford sample for the macro-step not completed"
        );
        assert_ne!(
            fingerprint(&short)[..12],
            fingerprint(&three)[..12],
            "the earlier terminal latches a state short of the boundary"
        );
        assert_eq!(early.calls, n - 1, "an ended march is never run on");
    }

    fn check_all(f32_at: fn(f64), f64_at: fn(f64)) {
        for dt_macro in [0.125, 0.25] {
            f32_at(dt_macro);
            f64_at(dt_macro);
        }
    }

    #[test]
    fn terminal_on_target_landing() {
        check_all(check::<AzRk4, f32>, check::<AzRk4, f64>);
    }

    negative_control!(
        terminal_on_target_landing,
        "every call whose cadence is done read as short of its target",
        expected =
            "a terminal on the landing step of the target boundary completes that macro-step",
        check_all(
            check::<DoneIsShort<AzRk4>, f32>,
            check::<DoneIsShort<AzRk4>, f64>,
        )
    );
}

// ── sync_quantum_reference ─────────────────────────────────────────────────────────────────────────────────────

/// Heggie's and logH's steps sized from the fixed reference quantum `Δ_ref`, not from `Δ_sync`: at `Δ_ref = 1/8`, the
/// marches at `Δ_sync = 1/8` and `1/16` reach the same states at their common times `k/8`, up to the extra landings.
mod sync_quantum_reference {
    use super::*;
    use validation::az::{self as vaz, Quiet};

    /// The step factor. Off the floor and the cap, a step is `η·Δ_ref` of physical time, so `η = 0.04` takes 12.5
    /// steps per `1/16` interval: the extra landing's clamped step is a few percent of the steps, which the line
    /// assumes, while RK4's error to `t = 4` stays near `1e-10`, far above round-off. At `η = 0.32` (1.5 steps per
    /// `1/16` interval) the clamped steps are a third of all steps and the arms differ by 0.30 of the error.
    const ETA: f64 = 0.04;

    /// The reference run's step factor: 16 times finer, so its own error is about `16⁴` times smaller.
    const TRUTH_ETA: f64 = ETA / 16.0;

    /// The common times, `k/8` for `k` in `1..=BOUNDARIES`: to `t = 4`.
    const BOUNDARIES: u32 = 32;

    /// The pass line, written before the first run: at every common time the two `Δ_sync` arms' states differ by less
    /// than a quarter of the coarse march's largest error against the reference. Sized from `Δ_ref`, the steps between
    /// landings are the same in both arms and only the extra clamped step in each `1/16` interval moves the state, a
    /// few percent of the error; sized from `Δ_sync`, the steps of the `1/16` arm halve, its error falls about 16-fold,
    /// and the arms differ by about 15/16 of the error.
    const LINE: f64 = 0.25;

    /// The largest component difference of positions and momenta.
    fn apart(a: &State<f64>, b: &State<f64>) -> f64 {
        let mut d = 0.0f64;
        for i in 0..3 {
            for c in 0..2 {
                d = d.max((a.r[i][c] - b.r[i][c]).abs());
                d = d.max((a.p[i][c] - b.p[i][c]).abs());
            }
        }
        d
    }

    /// Where a march ended: the state, its kept steps and its entry-cap hits.
    type Reached = (State<f64>, u32, u32);

    /// A regulariser's march from `s` to boundary `k` at `(Δ_sync, Δ_ref, η)`, the predictive limit off so the step is
    /// the `η` rule's alone.
    type Marcher = fn(&State<f64>, u32, f64, f64, f64) -> Reached;

    fn heggie(s: &State<f64>, k: u32, delta_sync: f64, delta_ref: f64, eta: f64) -> Reached {
        let p = HgParams {
            eta,
            delta_sync,
            delta_ref,
            predictive_f: 0.0,
            ..hg_values::<f64>(DELTA_SYNC)
        };
        let out =
            hg::march::<Rk4, f64, Quiet, ExplicitTest>(s, k, &p, &mut Quiet, &mut ExplicitTest);
        assert_eq!(
            (out.boundary, out.count.end),
            (k, End::Marching),
            "Heggie lands on boundary {k}"
        );
        (out.state, out.count.accepted, out.count.cap_hits)
    }

    fn logh(s: &State<f64>, k: u32, delta_sync: f64, delta_ref: f64, eta: f64) -> Reached {
        let p = LhParams {
            eta,
            delta_sync,
            delta_ref,
            predictive_f: 0.0,
            ..lh_values::<f64>(DELTA_SYNC)
        };
        let out =
            lh::march::<Rk4, f64, Quiet, ExplicitTest>(s, k, &p, &mut Quiet, &mut ExplicitTest);
        assert_eq!(
            (out.boundary, out.count.end),
            (k, End::Marching),
            "logH lands on boundary {k}"
        );
        (out.state, out.count.accepted, out.count.cap_hits)
    }

    /// `march` on the figure-eight at `Δ_sync = 1/8` and `1/16`, the second arm's steps sized from `Δ_ref = 1/8`, or,
    /// with `from_sync`, from its own `Δ_sync`; every common time's error and difference printed, and the line checked.
    fn check(name: &str, march: Marcher, from_sync: bool) {
        let o = vaz::orbit().expect("the figure-eight fixture");
        let s0 = vaz::figure_eight::<f64>(&o);
        let (coarse, fine) = (DELTA_SYNC, DELTA_SYNC / 2.0);
        let fine_ref = if from_sync { fine } else { coarse };
        let (mut worst_error, mut worst_apart) = (0.0f64, 0.0f64);
        for k in 1..=BOUNDARIES {
            let (truth, _, _) = march(&s0, k, coarse, coarse, TRUTH_ETA);
            let (a, a_kept, a_caps) = march(&s0, k, coarse, coarse, ETA);
            let (b, b_kept, b_caps) = march(&s0, 2 * k, fine, fine_ref, ETA);
            let (error, gap) = (apart(&a, &truth), apart(&a, &b));
            println!(
                "{name}: t = {:.3}: error {error:.3e}, Δ_sync 1/8 against 1/16 {gap:.3e}; kept steps {a_kept} \
                 against {b_kept}, cap hits {a_caps} against {b_caps}",
                f64::from(k) * coarse
            );
            worst_error = worst_error.max(error);
            worst_apart = worst_apart.max(gap);
        }
        let line = LINE * worst_error;
        println!(
            "{name}: largest difference {worst_apart:.3e} ({:.3} of the error), line {line:.3e} ({LINE} of the largest \
             error {worst_error:.3e})",
            worst_apart / worst_error
        );
        assert!(
            worst_apart < line,
            "{name}: Δ_sync 1/8 and 1/16 differ by {worst_apart:.3e}, past the line {line:.3e}"
        );
    }

    #[test]
    fn sync_quantum_reference_heggie() {
        check("Heggie × RK4", heggie, false);
    }

    negative_control!(
        sync_quantum_reference_heggie,
        "Heggie's 1/16 arm's steps sized from its own Δ_sync must move its states by most of the error and fail",
        expected = "Heggie × RK4: Δ_sync 1/8 and 1/16 differ by",
        check("Heggie × RK4", heggie, true)
    );

    #[test]
    fn sync_quantum_reference_logh() {
        check("logH × RK4", logh, false);
    }

    negative_control!(
        sync_quantum_reference_logh,
        "logH's 1/16 arm's steps sized from its own Δ_sync must move its states by most of the error and fail",
        expected = "logH × RK4: Δ_sync 1/8 and 1/16 differ by",
        check("logH × RK4", logh, true)
    );
}

/// The event ticks (`kernel::driver::ticks`; docs/design/principia_one_march.md, "Event times keep 0.001
/// resolution"): every tick the march can store inside interval `k`, from its landing's to the clamp's end, reads back
/// as `k` landings completed through the read side's `n_land = ⌊t·τ/Δ_sync⌋` (`kernel::payload::landings`), at the
/// default `Δ_sync = 1/8` (`Δ_sync/τ = 125`) and at the figure-eight's `Δ_sync = T/n` (not a whole number of ticks), at
/// both widths and at a stretched tick. Control: a tick unclamped at an interval's end, one interval's ticks past its
/// landing, reads one landing too many.
mod ticks {
    use kernel::driver::ticks::Ticks;
    use validation::negative_control;

    /// The figure-eight's period over 50, `T/n`, and the stretched tick of `T = 100`.
    const EIGHT: f64 = 6.325_913_985_258_88 / 50.0;

    /// Every interval to `landings` under `(delta, tau)`: its landing's tick, each offset into it up to past its end,
    /// the clamp's or (`unclamped`) the raw sum, read back.
    fn check<R: kernel::driver::wrapper::WrapperReal>(
        delta: R,
        tau: R,
        landings: u32,
        unclamped: bool,
    ) {
        let ticks = Ticks::new(delta, tau);
        let mut last = 0;
        for k in 0..landings {
            let span = ticks.span(k);
            assert!(span.hi > span.lo, "interval {k} holds no tick");
            assert!(
                k == 0 || span.lo > last,
                "landing {k}'s tick is not after the last"
            );
            last = span.lo;
            assert_eq!(ticks.landings(span.lo), k, "landing {k}'s own tick");
            for off in [0, 1, span.hi - span.lo - 1, span.hi - span.lo, u32::MAX] {
                let t = if unclamped {
                    span.lo.saturating_add(off)
                } else {
                    span.inside(off)
                };
                assert_eq!(
                    ticks.landings(t),
                    k,
                    "a tick {off} into interval {k} reads another interval"
                );
            }
        }
    }

    fn all(unclamped: bool) {
        check::<f32>(0.125, 0.001, 400, unclamped);
        check::<f64>(0.125, 0.001, 400, unclamped);
        check::<f32>(EIGHT as f32, 0.001, 500, unclamped);
        check::<f64>(EIGHT, 0.001, 500, unclamped);
        check::<f32>(0.125, (100.0 / 65535.0) as f32, 800, unclamped);
        check::<f64>(0.125, 100.0 / 65535.0, 800, unclamped);
    }

    #[test]
    fn ticks_stay_in_their_interval() {
        // The default's integer form and the `T/n` grid's ceilings, each printed once.
        let d = Ticks::<f32>::new(0.125, 0.001);
        let e = Ticks::<f64>::new(EIGHT, 0.001);
        println!(
            "default: landing 1 at tick {}, 80 at {}; T/n: landing 1 at {}, 50 at {}",
            d.landing(1),
            d.landing(80),
            e.landing(1),
            e.landing(50)
        );
        all(false);
    }

    negative_control!(
        ticks_stay_in_their_interval,
        "an unclamped tick at an interval's end reads one landing too many",
        expected = "reads another interval",
        all(true)
    );
}
