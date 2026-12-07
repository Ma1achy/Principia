//! The wrapper, the `ADVANCE` seam and the per-substep callback (`kernel::driver::{wrapper, advance, cadence}`;
//! integrator_contract Part 1, Part 2a, Part 3, Part 5; dd_integrator §4, seams 3 and 4), over every occupant
//! (Euler, KDK, Yoshida-4, Yoshida-6, RK4) at f64 and f32, on ICs decoded from fuzzed latent controls:
//! - `same_spec_twice`: the same IC and sim key integrated twice give bit-identical `SimState`s.
//! - `seam4_occupant_swap`: the wrapper's trace, each `ADVANCE` call's `(t_now, t_target, N_sub, d²)`, the substeps
//!   reported and the cadence's calls, is the same function of the state for every occupant: each `N_sub` is the law's
//!   on the quantised `d²` of the state the call starts from, the times step 0, 1, … on the integer grid, and where the
//!   table forces `N_sub` the whole trace is identical across occupants, a `done` stop included, while their states
//!   differ.
//! - `cadence_callback_count`: the callback's calls equal the `STEP` calls an occupant made, the run stopped by `done`
//!   or not.
//! - `advance_equals_nsub_steps`: `ADVANCE(t, t + 1)` at `N_sub` is `N_sub` `STEP` calls at `dt_macro / N_sub`, bit for
//!   bit, `t_target = t + 2` is twice that, and a target not after `t` takes no step.
//! - `total_substeps_honest`: the `total_substeps` the run reports is the callback's calls, and differs from `Σ N_sub`
//!   where `done` stopped a macro-step part-way.
//! - `seam3_every_chart`: a sample of every chart of the registry, decoded at fuzzed `(u, v)`, integrates through the
//!   one wrapper to the same bits as its `(m, r, p)` copied out of the decode as bare numbers; the run is labelled.
//! - `advance_seam_r19`: for every stepper with regularisation `none`, `owns_time_mapping` is false and the callback is
//!   called once per substep.
//! - `wrapper_horizon_counter`: the loop runs `horizon_steps` macro-steps, writes `bounded` and `t_end_step` at the
//!   horizon, `running` when `done` stopped it, and `saturated` where `N_sub` reached `N_max`.
//!
//! - `wrapper_cadence_hooks`: the wrapper's own cadence counts one call per substep, is never done while detection finds
//!   nothing, and its hooks project the state, so its march differs from an empty cadence's.
//!
//! **Domain** (pitfalls §10): the wrapper's loop at `r_coll = 0`, where its collision detector never fires
//! (`collision.rs` has the detector), over short horizons; what it shows is the loop's and the seam's, not a
//! trajectory's physics. The projection and the monitor the cadence runs are `monitor.rs`'s.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::fmt::Debug;
use std::marker::PhantomData;

use kernel::chart::burrau::{Burrau, EuclidPlane};
use kernel::chart::invariant::{Invariant, WarpReal};
use kernel::chart::mixed::{Alpha, ZMu1};
use kernel::chart::{
    BurrauThetaDeltaM, BurrauThetaK, BurrauThetaLz, Chart, ChartDecode, InvariantLE, InvariantLK,
    Latent, MassSimplex, Mixed, ShapeMap, ShapeSphere, REGISTRY,
};
use kernel::decode::{self, Ic};
use kernel::driver::advance::{Advance, AdvanceParams, AdvanceReal, Advanced, Cadence};
use kernel::driver::cadence::WrapperCadence;
use kernel::driver::nsub_table::{thresholds, NsubConfig};
use kernel::driver::substep::{d2_quantised, n_sub, NsubThresholds};
use kernel::driver::wrapper::{integrate, integrate_with, monitored, WrapperReal, WrapperUniforms};
use kernel::generated::links::{Defaults, LinkReal};
use kernel::generated::nsub_thresholds::NSUB_TABLE_ROWS;
use kernel::occupant::euler::Euler;
use kernel::occupant::kdk::Kdk;
use kernel::occupant::rk4::Rk4;
use kernel::occupant::yoshida4::Yoshida4;
use kernel::occupant::yoshida6::Yoshida6;
use kernel::occupant::{CapabilityProfile, Geom, State, Stepper};
use kernel::payload::{
    pa_d_min_is_unset, sd_dmin_pair, sd_saturated, sd_state, tm_t_dmin_step, tm_t_end_step,
    SimStateBaseOf, SD_DMIN_PAIR_SENTINEL, STATE_BOUNDED, STATE_RUNNING,
};
use kernel::stage::decode::sample;
use proptest::prelude::*;
use spirv_std::glam::UVec4;
use validation::{negative_control, GAMMA_K, K_MAX, MASS_SIMPLEX_EPS_M};

// ── Precisions, occupants, sim keys and ICs ─────────────────────────────────────────────────────────────────────

/// A precision the wrapper runs at, with the decoder's bounds, and its bits.
trait P: WrapperReal + LinkReal + WarpReal + From<f32> + Into<f64> + Debug {
    const LABEL: &'static str;
    fn bits(self) -> u64;
    fn from_bits(bits: u64) -> Self;
}

impl P for f32 {
    const LABEL: &'static str = "f32";
    fn bits(self) -> u64 {
        u64::from(self.to_bits())
    }
    fn from_bits(bits: u64) -> Self {
        f32::from_bits(bits as u32)
    }
}

impl P for f64 {
    const LABEL: &'static str = "f64";
    fn bits(self) -> u64 {
        self.to_bits()
    }
    fn from_bits(bits: u64) -> Self {
        f64::from_bits(bits)
    }
}

/// The f32 `x` at `R`, exactly.
fn of<R: P>(x: f32) -> R {
    <R as From<f32>>::from(x)
}

/// Runs `$check::<Occupant, $r>(name, args…)` for every occupant, the debug Euler with the four production steppers.
macro_rules! every_occupant {
    ($check:ident, $r:ty $(, $arg:expr)*) => {{
        $check::<Euler, $r>("Euler" $(, $arg)*);
        $check::<Kdk, $r>("KDK" $(, $arg)*);
        $check::<Yoshida4, $r>("Yoshida-4" $(, $arg)*);
        $check::<Yoshida6, $r>("Yoshida-6" $(, $arg)*);
        $check::<Rk4, $r>("RK4" $(, $arg)*);
    }};
}

/// Every occupant's profile, by name.
fn profiles() -> [(&'static str, CapabilityProfile); 5] {
    [
        ("Euler", Euler::profile()),
        ("KDK", Kdk::profile()),
        ("Yoshida-4", Yoshida4::profile()),
        ("Yoshida-6", Yoshida6::profile()),
        ("RK4", Rk4::profile()),
    ]
}

/// Which `N_sub` table a sim key carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Table {
    /// The default sim key's (`r_sub = 0.05`, `γ_sub = 1.5`, `N_max = 64`).
    Default,
    /// Every threshold 0, so no `d²` is below one: `N_sub = 1` throughout.
    One,
    /// Every threshold the largest finite f32, so every finite `d²` is below them all: `N_sub = N_max` throughout.
    Cap(u32),
}

/// Every threshold `x`.
fn flat(x: f32) -> NsubThresholds {
    NsubThresholds {
        rows: [UVec4::splat(x.to_bits()); NSUB_TABLE_ROWS],
    }
}

/// A sim key: `dt_macro`, `horizon_steps` and the table.
fn uniforms<R: P>(dt_macro: f32, horizon_steps: u32, table: Table) -> WrapperUniforms<R> {
    let (thresholds, n_max) = match table {
        Table::Default => (
            thresholds(&NsubConfig::DEFAULT).expect("the default sim key generates"),
            NsubConfig::DEFAULT.n_max,
        ),
        Table::One => (flat(0.0), NsubConfig::DEFAULT.n_max),
        Table::Cap(n_max) => (flat(f32::MAX), n_max),
    };
    WrapperUniforms {
        dt_macro: of::<R>(dt_macro),
        horizon_steps,
        n_max,
        thresholds,
    }
}

/// The IC the default links decode from the latent controls `z`, at `R`.
fn ic<R: P>(z: [f32; 8]) -> Ic<R> {
    decode::decode::<Defaults, R>(&decode::Latent::new(z.map(of::<R>))).ic
}

/// The latent controls, each on `[−1.5, 1.5]`.
fn any_z() -> impl Strategy<Value = [f32; 8]> {
    proptest::array::uniform8(-1.5f32..1.5)
}

/// A sim key: `dt_macro` 1e-3 or 4e-3, a horizon of 1 to 24 macro-steps, and one of the tables.
fn any_key() -> impl Strategy<Value = (f32, u32, Table)> {
    (
        prop_oneof![Just(1e-3f32), Just(4e-3f32)],
        1u32..=24,
        prop_oneof![
            Just(Table::Default),
            Just(Table::One),
            (1u32..=6).prop_map(Table::Cap),
        ],
    )
}

/// The `SimState`'s bits, field by field.
fn bits<R: P>(s: &SimStateBaseOf<R>) -> Vec<u64> {
    let mut out: Vec<u64> =
        s.r.iter()
            .chain(s.p.iter())
            .flatten()
            .map(|x| x.bits())
            .collect();
    out.extend([s.S, s.theta, s.mean_y, s.C_ty, s.E_0, s.Lz_0, s.closure_min].map(P::bits));
    out.extend([s.packed_a, s.packed_b, s.times, s.total_substeps].map(u64::from));
    out.extend([s.closure_step, s._reserved].map(u64::from));
    out
}

/// A state's and its force evaluation's bits.
fn state_bits<R: P>(s: &State<R>, g: &Geom<R>) -> Vec<u64> {
    let mut out: Vec<u64> = s.m.iter().map(|x| x.bits()).collect();
    out.extend(
        s.r.iter()
            .chain(s.p.iter())
            .chain(g.accel.iter())
            .flatten()
            .map(|x| x.bits()),
    );
    out
}

// ── Test cadences and occupants ─────────────────────────────────────────────────────────────────────────────────

/// A cadence that counts its calls, changes nothing, and is done from its `stop`-th call on, if any.
#[derive(Clone, Copy, Debug, Default)]
struct Probe {
    calls: u32,
    stop: Option<u32>,
}

impl Probe {
    fn stopping_at(stop: Option<u32>) -> Self {
        Probe { calls: 0, stop }
    }
}

impl<R> Cadence<R> for Probe {
    fn after_step(&mut self, _state: &mut State<R>, _geom: &mut Geom<R>) {
        self.calls += 1;
    }

    fn done(&self) -> bool {
        self.stop.is_some_and(|k| self.calls >= k)
    }
}

thread_local! {
    /// The `STEP` calls [`Counted`] has made on this thread.
    static STEPS: Cell<u32> = const { Cell::new(0) };
    /// The `ADVANCE` calls [`Traced`] has recorded on this thread.
    static TRACE: RefCell<Vec<Record>> = const { RefCell::new(Vec::new()) };
}

/// The stepper `S`, counting its `STEP` calls into [`STEPS`].
struct Counted<S>(PhantomData<S>);

impl<S: Stepper> Stepper for Counted<S> {
    fn profile() -> CapabilityProfile {
        S::profile()
    }

    fn step<R: kernel::occupant::StepReal>(
        s: &State<R>,
        dt: R,
        geom: &Geom<R>,
    ) -> (State<R>, Geom<R>) {
        STEPS.set(STEPS.get() + 1);
        S::step(s, dt, geom)
    }
}

/// One `ADVANCE` call as the wrapper made it: its times, its `N_sub`, the quantised `d²` of the state it started from,
/// and the substeps the occupant reported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Event {
    t_now: u32,
    t_target: u32,
    n_sub: u32,
    d2: u32,
    substeps: u32,
}

/// One `ADVANCE` call as [`Traced`] records it: the event with the `d²` not yet formed, and the positions the call
/// started from, at the run's float type.
struct Record {
    event: Event,
    start: Box<dyn Any>,
}

/// The occupant `A`, recording each `ADVANCE` call into [`TRACE`].
struct Traced<A>(PhantomData<A>);

impl<A: Advance> Advance for Traced<A> {
    fn advance<R: AdvanceReal, C: Cadence<R>>(
        state: &State<R>,
        geom: &Geom<R>,
        t_now: u32,
        t_target: u32,
        params: &AdvanceParams<R>,
        cadence: &mut C,
    ) -> Advanced<R> {
        let out = A::advance(state, geom, t_now, t_target, params, cadence);
        TRACE.with_borrow_mut(|t| {
            t.push(Record {
                event: Event {
                    t_now,
                    t_target,
                    n_sub: params.n_sub,
                    d2: 0,
                    substeps: out.substeps,
                },
                start: Box::new(state.r),
            })
        });
        out
    }
}

/// The trace of one run of `A` at `R`, with `cadence`, each event's `d²` the quantised `d²` of the positions its call
/// started from, and the run's `SimState`.
fn traced<A: Advance, R: P, C: Cadence<R>>(
    ic: &Ic<R>,
    u: &WrapperUniforms<R>,
    cadence: &mut C,
) -> (Vec<Event>, SimStateBaseOf<R>) {
    TRACE.with_borrow_mut(Vec::clear);
    let out = integrate_with::<Traced<A>, R, C>(ic, u, cadence);
    let trace = TRACE.with_borrow_mut(std::mem::take);
    let events = trace
        .into_iter()
        .map(|r| {
            let start = r
                .start
                .downcast_ref::<[[R; 2]; 3]>()
                .expect("the run's float type");
            Event {
                d2: d2_quantised(start).to_bits(),
                ..r.event
            }
        })
        .collect();
    (events, out)
}

/// The occupant `S`, calling the cadence after every other step only: an occupant that omits the call.
#[cfg(feature = "controls")]
struct Skipper<S>(PhantomData<S>);

#[cfg(feature = "controls")]
impl<S: Stepper> Advance for Skipper<S> {
    fn advance<R: AdvanceReal, C: Cadence<R>>(
        state: &State<R>,
        geom: &Geom<R>,
        _t_now: u32,
        _t_target: u32,
        params: &AdvanceParams<R>,
        cadence: &mut C,
    ) -> Advanced<R> {
        let dt = params.dt_macro / R::count(params.n_sub);
        let (mut s, mut g) = (*state, *geom);
        let mut taken = 0;
        while taken < params.n_sub && !cadence.done() {
            STEPS.set(STEPS.get() + 1);
            (s, g) = S::step(&s, dt, &g);
            if taken % 2 == 0 {
                cadence.after_step(&mut s, &mut g);
            }
            taken += 1;
        }
        Advanced {
            state: s,
            geom: g,
            substeps: taken,
        }
    }
}

/// The occupant `S`, reporting the `span · N_sub` steps it was asked for rather than those it took.
#[cfg(feature = "controls")]
struct Liar<S>(PhantomData<S>);

#[cfg(feature = "controls")]
impl<S: Stepper> Advance for Liar<S> {
    fn advance<R: AdvanceReal, C: Cadence<R>>(
        state: &State<R>,
        geom: &Geom<R>,
        t_now: u32,
        t_target: u32,
        params: &AdvanceParams<R>,
        cadence: &mut C,
    ) -> Advanced<R> {
        let out = <S as Advance>::advance(state, geom, t_now, t_target, params, cadence);
        Advanced {
            substeps: (t_target - t_now) * params.n_sub,
            ..out
        }
    }
}

/// The occupant `S`, with an occupant-specific branch on the path: one more substep for a fourth-order occupant.
#[cfg(feature = "controls")]
struct Branchy<S>(PhantomData<S>);

#[cfg(feature = "controls")]
impl<S: Stepper> Advance for Branchy<S> {
    fn advance<R: AdvanceReal, C: Cadence<R>>(
        state: &State<R>,
        geom: &Geom<R>,
        t_now: u32,
        t_target: u32,
        params: &AdvanceParams<R>,
        cadence: &mut C,
    ) -> Advanced<R> {
        let extra = u32::from(S::profile().order == 4);
        let params = AdvanceParams {
            n_sub: params.n_sub + extra,
            ..*params
        };
        <S as Advance>::advance(state, geom, t_now, t_target, &params, cadence)
    }
}

/// The occupant `S`, calling the cadence twice after each step.
#[cfg(feature = "controls")]
struct Twice<S>(PhantomData<S>);

#[cfg(feature = "controls")]
impl<S: Stepper> Advance for Twice<S> {
    fn advance<R: AdvanceReal, C: Cadence<R>>(
        state: &State<R>,
        geom: &Geom<R>,
        t_now: u32,
        t_target: u32,
        params: &AdvanceParams<R>,
        cadence: &mut C,
    ) -> Advanced<R> {
        let mut inner = Doubled(cadence);
        <S as Advance>::advance(state, geom, t_now, t_target, params, &mut inner)
    }
}

/// A cadence that calls the cadence it wraps twice per call.
#[cfg(feature = "controls")]
struct Doubled<'a, C>(&'a mut C);

#[cfg(feature = "controls")]
impl<R, C: Cadence<R>> Cadence<R> for Doubled<'_, C> {
    fn after_step(&mut self, state: &mut State<R>, geom: &mut Geom<R>) {
        self.0.after_step(state, geom);
        self.0.after_step(state, geom);
    }

    fn done(&self) -> bool {
        self.0.done()
    }
}

// ── same_spec_twice ──────────────────────────────────────────────────────────────────────────────────────────────

/// `render`, run twice, gives the same bits.
fn check_twice<R: P>(label: &str, mut render: impl FnMut() -> SimStateBaseOf<R>) {
    let (a, b) = (bits(&render()), bits(&render()));
    assert_eq!(
        a, b,
        "{label}: the same spec rendered twice is not bit-identical"
    );
}

fn twice<A: Advance, R: P>(name: &str, z: [f32; 8], key: (f32, u32, Table)) {
    let ic = ic::<R>(z);
    let u = uniforms::<R>(key.0, key.1, key.2);
    check_twice(&format!("{name} at {}", R::LABEL), || {
        integrate::<A, R>(&ic, &u)
    });
}

#[test]
fn same_spec_twice() {
    validation::prop::run(&(any_z(), any_key()), |(z, key)| {
        every_occupant!(twice, f64, z, key);
        every_occupant!(twice, f32, z, key);
        Ok(())
    });
}

negative_control!(
    same_spec_twice,
    "a render whose horizon follows a counter read afresh on each render, as a wall clock would be",
    expected = "is not bit-identical",
    {
        let run = Cell::new(0u32);
        let ic = ic::<f64>([0.3; 8]);
        check_twice("clocked", || {
            run.set(run.get() + 1);
            integrate::<Kdk, f64>(&ic, &uniforms(1e-3, 4 + run.get(), Table::Default))
        });
    }
);

// ── seam4_occupant_swap ──────────────────────────────────────────────────────────────────────────────────────────

/// One occupant's run in the swap: its name, the wrapper's trace, the callback's calls and the final state's bits.
struct Run {
    name: &'static str,
    trace: Vec<Event>,
    calls: u32,
    state: Vec<u64>,
}

/// The run of `A` on `ic` under `u`, stopped at the `stop`-th callback if any, with each call's law checked: from
/// macro-step `k` to `k + 1`, its `N_sub` the law's on the quantised `d²` of the state it started from.
fn swap_run<A: Advance, R: P>(
    name: &'static str,
    ic: &Ic<R>,
    u: &WrapperUniforms<R>,
    stop: Option<u32>,
) -> Run {
    let mut probe = Probe::stopping_at(stop);
    let (trace, out) = traced::<A, R, Probe>(ic, u, &mut probe);
    for (k, e) in trace.iter().enumerate() {
        let k = k as u32;
        assert_eq!(
            (e.t_now, e.t_target),
            (k, k + 1),
            "{name}: call {k} is not from macro-step {k} to {}",
            k + 1
        );
        assert_eq!(
            e.n_sub,
            n_sub(f32::from_bits(e.d2), &u.thresholds, u.n_max),
            "{name}: call {k}'s N_sub is not the law's on its d²"
        );
    }
    Run {
        name,
        trace,
        calls: probe.calls,
        state: out
            .r
            .iter()
            .chain(out.p.iter())
            .flatten()
            .map(|x| x.bits())
            .collect(),
    }
}

/// A trace's branch decisions: each call's times, its `N_sub` and the substeps taken, without the `d²` its `N_sub`
/// was read from, which is the occupant's arithmetic.
fn decisions(trace: &[Event]) -> Vec<[u32; 4]> {
    trace
        .iter()
        .map(|e| [e.t_now, e.t_target, e.n_sub, e.substeps])
        .collect()
}

/// Every run's branch decisions and calls are the first's, and, where `distinct`, every two runs' final states differ.
fn check_swap(runs: &[Run], distinct: bool) {
    let first = &runs[0];
    for r in &runs[1..] {
        assert_eq!(
            (decisions(&r.trace), r.calls),
            (decisions(&first.trace), first.calls),
            "the wrapper's branch trace differs between {} and {}",
            first.name,
            r.name
        );
    }
    if distinct {
        for (i, a) in runs.iter().enumerate() {
            for b in &runs[i + 1..] {
                assert_ne!(
                    a.state, b.state,
                    "{} and {} reach the same state: the swap changed no arithmetic",
                    a.name, b.name
                );
            }
        }
    }
}

fn swap<R: P>(z: [f32; 8], key: (f32, u32, Table), stop: Option<u32>) {
    let ic = ic::<R>(z);
    let u = uniforms::<R>(key.0, key.1, key.2);
    let runs = vec![
        swap_run::<Euler, R>("Euler", &ic, &u, stop),
        swap_run::<Kdk, R>("KDK", &ic, &u, stop),
        swap_run::<Yoshida4, R>("Yoshida-4", &ic, &u, stop),
        swap_run::<Yoshida6, R>("Yoshida-6", &ic, &u, stop),
        swap_run::<Rk4, R>("RK4", &ic, &u, stop),
    ];
    // Where the table forces `N_sub`, no decision reads the occupant's arithmetic, so the traces must agree; under the
    // default table each occupant's decisions read its own states, and the law was checked call by call above.
    if key.2 != Table::Default {
        check_swap(&runs, R::LABEL == "f64" && stop.is_none());
    }
}

#[test]
fn seam4_occupant_swap() {
    let stop = proptest::option::of(1u32..=60);
    validation::prop::run(&(any_z(), any_key(), stop), |(z, key, stop)| {
        swap::<f64>(z, key, stop);
        swap::<f32>(z, key, stop);
        Ok(())
    });
}

negative_control!(
    seam4_occupant_swap,
    "a branch on the occupant's order in the path the wrapper drives",
    expected = "the wrapper's branch trace differs",
    {
        let ic = ic::<f64>([0.3; 8]);
        let u = uniforms::<f64>(1e-3, 6, Table::Cap(2));
        check_swap(
            &[
                swap_run::<Branchy<Kdk>, f64>("KDK", &ic, &u, None),
                swap_run::<Branchy<Yoshida4>, f64>("Yoshida-4", &ic, &u, None),
            ],
            true,
        );
    }
);

#[test]
fn seam4_occupant_swap_distinct() {
    let ic = ic::<f64>([0.3; 8]);
    let u = uniforms::<f64>(1e-3, 6, Table::Cap(2));
    let runs: Vec<Run> = vec![
        swap_run::<Euler, f64>("Euler", &ic, &u, None),
        swap_run::<Kdk, f64>("KDK", &ic, &u, None),
        swap_run::<Yoshida4, f64>("Yoshida-4", &ic, &u, None),
        swap_run::<Yoshida6, f64>("Yoshida-6", &ic, &u, None),
        swap_run::<Rk4, f64>("RK4", &ic, &u, None),
    ];
    check_swap(&runs, true);
}

negative_control!(
    seam4_occupant_swap_distinct,
    "the same occupant swapped for itself changes no arithmetic",
    expected = "the swap changed no arithmetic",
    {
        let ic = ic::<f64>([0.3; 8]);
        let u = uniforms::<f64>(1e-3, 6, Table::Cap(2));
        check_swap(
            &[
                swap_run::<Kdk, f64>("KDK", &ic, &u, None),
                swap_run::<Kdk, f64>("KDK again", &ic, &u, None),
            ],
            true,
        );
    }
);

// ── cadence_callback_count ───────────────────────────────────────────────────────────────────────────────────────

fn check_calls(name: &str, calls: u32, steps: u32) {
    assert_eq!(
        calls, steps,
        "{name}: callback invocations {calls} != internal steps taken {steps}"
    );
}

/// The callback's calls against `A`'s `STEP` calls, counted by `A` itself into [`STEPS`], under a [`Probe`] stopping
/// at `stop` and under the wrapper's own cadence.
fn calls_run<A: Advance, R: P>(name: &str, ic: &Ic<R>, u: &WrapperUniforms<R>, stop: Option<u32>) {
    STEPS.set(0);
    let mut probe = Probe::stopping_at(stop);
    integrate_with::<A, R, Probe>(ic, u, &mut probe);
    check_calls(name, probe.calls, STEPS.get());
    STEPS.set(0);
    let mut own = WrapperCadence::new(&ic.m, &ic.r, &ic.p);
    integrate_with::<A, R, WrapperCadence<R>>(ic, u, &mut own);
    check_calls(name, own.invocations(), STEPS.get());
}

fn callbacks<S: Stepper, R: P>(name: &str, z: [f32; 8], key: (f32, u32, Table), stop: Option<u32>) {
    let ic = ic::<R>(z);
    let u = uniforms::<R>(key.0, key.1, key.2);
    calls_run::<Counted<S>, R>(name, &ic, &u, stop);
    assert!(STEPS.get() >= key.1, "{name}: fewer steps than macro-steps");
}

#[test]
fn cadence_callback_count() {
    let stop = proptest::option::of(1u32..=60);
    validation::prop::run(&(any_z(), any_key(), stop), |(z, key, stop)| {
        every_occupant!(callbacks, f64, z, key, stop);
        every_occupant!(callbacks, f32, z, key, stop);
        Ok(())
    });
}

negative_control!(
    cadence_callback_count,
    "an occupant that calls the cadence after every other step only",
    expected = "callback invocations",
    calls_run::<Skipper<Kdk>, f64>(
        "Skipper",
        &ic([0.3; 8]),
        &uniforms(1e-3, 4, Table::Cap(3)),
        None
    )
);

// ── advance_equals_nsub_steps ────────────────────────────────────────────────────────────────────────────────────

/// `n` `STEP` calls of `S` at `dt` from `(s, g)`.
fn steps<S: Stepper, R: P>(s: &State<R>, g: &Geom<R>, dt: R, n: u32) -> (State<R>, Geom<R>) {
    (0..n).fold((*s, *g), |(s, g), _| S::step(&s, dt, &g))
}

/// `out` is `want` bit for bit, after `n` steps, with `calls` callbacks.
fn check_advance<R: P>(
    name: &str,
    out: &Advanced<R>,
    want: &(State<R>, Geom<R>),
    n: u32,
    calls: u32,
) {
    assert_eq!(
        state_bits(&out.state, &out.geom),
        state_bits(&want.0, &want.1),
        "{name}: ADVANCE is not {n} STEP calls bit for bit"
    );
    assert_eq!(
        out.substeps, n,
        "{name}: ADVANCE reports {} substeps, not {n}",
        out.substeps
    );
    assert_eq!(calls, n, "{name}: {calls} callbacks for {n} substeps");
}

/// `ADVANCE` of `S` from `t` to `target` at `N_sub = n`, and its callbacks.
fn advance_once<S: Stepper, R: P>(
    s: &State<R>,
    g: &Geom<R>,
    t: u32,
    target: u32,
    dt_macro: R,
    n: u32,
) -> (Advanced<R>, u32) {
    let mut probe = Probe::default();
    let params = AdvanceParams { dt_macro, n_sub: n };
    let out = <S as Advance>::advance(s, g, t, target, &params, &mut probe);
    (out, probe.calls)
}

fn nsub_steps<S: Stepper, R: P>(name: &str, z: [f32; 8], n: u32, t: u32, dt: f32) {
    let name = &format!("{name} at {}, N_sub {n}, t {t}", R::LABEL);
    let ic = ic::<R>(z);
    let s = State {
        m: ic.m,
        r: ic.r,
        p: ic.p,
    };
    let g = Geom::new(&s.m, &s.r);
    let dt_macro = of::<R>(dt);
    let h = dt_macro / of::<R>(n as f32);
    let (out, calls) = advance_once::<S, R>(&s, &g, t, t + 1, dt_macro, n);
    check_advance(name, &out, &steps::<S, R>(&s, &g, h, n), n, calls);
    let (out, calls) = advance_once::<S, R>(&s, &g, t, t + 2, dt_macro, n);
    check_advance(name, &out, &steps::<S, R>(&s, &g, h, 2 * n), 2 * n, calls);
    let (out, calls) = advance_once::<S, R>(&s, &g, t, t, dt_macro, n);
    check_advance(name, &out, &(s, g), 0, calls);
    if t > 0 {
        let (out, calls) = advance_once::<S, R>(&s, &g, t, t - 1, dt_macro, n);
        check_advance(name, &out, &(s, g), 0, calls);
    }
}

#[test]
fn advance_equals_nsub_steps() {
    let dt = prop_oneof![Just(1e-3f32), Just(4e-3f32), Just(0.05f32)];
    validation::prop::run(&(any_z(), 1u32..=64, 0u32..65535, dt), |(z, n, t, dt)| {
        every_occupant!(nsub_steps, f64, z, n, t, dt);
        every_occupant!(nsub_steps, f32, z, n, t, dt);
        Ok(())
    });
}

negative_control!(
    advance_equals_nsub_steps,
    "ADVANCE compared with one STEP too many",
    expected = "STEP calls bit for bit",
    {
        let ic = ic::<f64>([0.3; 8]);
        let s = State {
            m: ic.m,
            r: ic.r,
            p: ic.p,
        };
        let g = Geom::new(&s.m, &s.r);
        let (out, calls) = advance_once::<Kdk, f64>(&s, &g, 5, 6, 1e-3, 4);
        check_advance(
            "KDK",
            &out,
            &steps::<Kdk, f64>(&s, &g, 1e-3 / 4.0, 5),
            4,
            calls,
        );
    }
);

// ── total_substeps_honest ────────────────────────────────────────────────────────────────────────────────────────

fn check_reported(name: &str, reported: u32, calls: u32) {
    assert_eq!(
        reported, calls,
        "{name}: reported total_substeps {reported} != callback invocations {calls}"
    );
}

/// `A`'s reported `total_substeps` against the callback's calls, under a [`Probe`] stopping at `stop` and under the
/// wrapper's own cadence.
fn reported_run<A: Advance, R: P>(
    name: &str,
    ic: &Ic<R>,
    u: &WrapperUniforms<R>,
    stop: Option<u32>,
) {
    let mut probe = Probe::stopping_at(stop);
    let out = integrate_with::<A, R, Probe>(ic, u, &mut probe);
    check_reported(name, out.total_substeps, probe.calls);
    let mut own = WrapperCadence::new(&ic.m, &ic.r, &ic.p);
    let out = integrate_with::<A, R, WrapperCadence<R>>(ic, u, &mut own);
    check_reported(name, out.total_substeps, own.invocations());
    assert_eq!(
        integrate::<A, R>(ic, u),
        monitored(out, &own),
        "{name}: integrate is not integrate_with under the wrapper's cadence"
    );
}

fn honest<A: Advance, R: P>(name: &str, z: [f32; 8], key: (f32, u32, Table), stop: Option<u32>) {
    reported_run::<A, R>(name, &ic::<R>(z), &uniforms::<R>(key.0, key.1, key.2), stop);
}

#[test]
fn total_substeps_honest() {
    let stop = proptest::option::of(1u32..=60);
    validation::prop::run(&(any_z(), any_key(), stop), |(z, key, stop)| {
        every_occupant!(honest, f64, z, key, stop);
        every_occupant!(honest, f32, z, key, stop);
        Ok(())
    });
}

negative_control!(
    total_substeps_honest,
    "an occupant reporting the steps it was asked for, stopped by done part-way through a macro-step",
    expected = "reported total_substeps",
    reported_run::<Liar<Kdk>, f64>(
        "Liar",
        &ic([0.3; 8]),
        &uniforms(1e-3, 4, Table::Cap(3)),
        Some(4)
    )
);

/// Stopped at the 4th callback with `N_sub = 3`: 4 substeps reported, two macro-steps begun, where `Σ N_sub` is 6, and
/// one completed, the `t_end_step` stored (integrator_contract Part 5).
fn check_mid_macro<A: Advance>(name: &str) {
    let mut probe = Probe::stopping_at(Some(4));
    let out = integrate_with::<A, f64, Probe>(
        &ic([0.3; 8]),
        &uniforms(1e-3, 4, Table::Cap(3)),
        &mut probe,
    );
    assert_eq!(
        (out.total_substeps, tm_t_end_step(out.times)),
        (4, 1),
        "{name}: a run stopped at the 4th of 3-substep macro-steps does not report 4 substeps over 1 completed macro-step"
    );
}

#[test]
fn total_substeps_honest_mid_macro() {
    check_mid_macro::<Kdk>("KDK");
    check_mid_macro::<Rk4>("RK4");
}

negative_control!(
    total_substeps_honest_mid_macro,
    "an occupant reporting Σ N_sub",
    expected = "does not report 4 substeps",
    check_mid_macro::<Liar<Kdk>>("Liar")
);

// ── seam3_every_chart ────────────────────────────────────────────────────────────────────────────────────────────

/// A check run on a chart.
trait Visit {
    fn chart<C: ChartDecode + Chart<Param = f32>>(&mut self, chart: &C);
}

/// One chart of each kind the registry names, with parameters as the decode tests take them.
fn every_chart(v: &mut impl Visit) {
    use validation::{
        BURRAU_THETA_LZ_FRACTION, BURRAU_THETA_LZ_K, BURRAU_THETA_MAX, BURRAU_THETA_MIN,
        EUCLID_M_MAX, EUCLID_M_MIN, EUCLID_NU_MAX, EUCLID_NU_MIN,
    };
    let k_max = K_MAX.number() as f32;
    let gamma_k = GAMMA_K.number() as f32;
    let theta_range = [
        BURRAU_THETA_MIN.number() as f32,
        BURRAU_THETA_MAX.number() as f32,
    ];
    let invariant = Invariant {
        z_cfg: [0.4, -0.3],
        z_mass: [0.2, -0.5],
        k_max,
        gamma_k,
    };
    v.chart(&Latent {
        z0: [0.3, -0.2, 0.1, 0.4, -0.3, 0.2, 0.5, -0.1],
        q1: [0.5, 0.0, 0.2, 0.0, 0.0, 0.1, 0.0, 0.3],
        q2: [0.0, 0.5, 0.0, -0.2, 0.1, 0.0, 0.2, 0.0],
    });
    v.chart(&ShapeSphere {
        map: ShapeMap::Spherical,
        n0: [0.0, 0.0, 1.0],
        e1: [1.0, 0.0, 0.0],
        e2: [0.0, 1.0, 0.0],
        scale: 1.2,
        inertia: 1.0,
        phase: 0.0,
        z_mass: [0.2, -0.3],
        z_mom: [0.1, -0.2, 0.3, 0.0],
    });
    v.chart(&Burrau {
        nu_range: [0.05, 0.95],
        k_max,
        gamma_k,
    });
    v.chart(&EuclidPlane {
        m_range: [EUCLID_M_MIN.number() as f32, EUCLID_M_MAX.number() as f32],
        nu_range: [EUCLID_NU_MIN.number() as f32, EUCLID_NU_MAX.number() as f32],
    });
    v.chart(&BurrauThetaK {
        theta_range,
        k_max,
        gamma_k,
    });
    v.chart(&BurrauThetaLz {
        theta_range,
        k: BURRAU_THETA_LZ_K.number() as f32,
        lz_fraction: BURRAU_THETA_LZ_FRACTION.number() as f32,
    });
    v.chart(&BurrauThetaDeltaM {
        theta_range,
        m_target: [0.25, 0.375, 0.375],
    });
    v.chart(&InvariantLE(invariant));
    v.chart(&InvariantLK(invariant));
    v.chart(&MassSimplex {
        nu0: 0.5,
        eps_m: MASS_SIMPLEX_EPS_M.number() as f32,
    });
    v.chart(&Mixed::<ZMu1, Alpha, f32>::new(
        [0.3, -0.2, 0.1, 0.4, -0.3, 0.2, 0.5, -0.1],
        [-2.0, 2.0],
        [0.1, 1.4],
    ));
}

/// What drives a decoded IC through the integrator: given the IC and the name of the chart that decoded it.
type Drive<R> = fn(&Ic<R>, &str) -> SimStateBaseOf<R>;

/// The sim key the seam-3 runs take.
fn seam3_key<R: P>() -> WrapperUniforms<R> {
    uniforms(4e-3, 4, Table::Default)
}

/// Each chart decoded at `uv` at `R`, driven by `drive`, and the same `(m, r, p)` as bare numbers driven by the
/// wrapper under `A`: the bits agree, and the run is labelled.
struct Seam3<A, R: P> {
    uv: [f32; 2],
    drive: Drive<R>,
    visited: BTreeSet<String>,
    occupant: PhantomData<A>,
}

impl<A: Advance, R: P> Visit for Seam3<A, R> {
    fn chart<C: ChartDecode + Chart<Param = f32>>(&mut self, chart: &C) {
        let name = chart.name().to_owned();
        let decoded = sample::<C, Defaults, R>(chart, of::<R>(self.uv[0]), of::<R>(self.uv[1])).ic;
        let got = (self.drive)(&decoded, &name);
        let want = integrate::<A, R>(&bare(&decoded), &seam3_key());
        assert_eq!(
            bits(&got),
            bits(&want),
            "chart {name} at {:?}, {}: the integrator's output depends on more than (m, r, p)",
            self.uv,
            R::LABEL
        );
        assert_eq!(
            sd_state(got.packed_a),
            STATE_BOUNDED,
            "chart {name}: the run is not labelled bounded at its horizon"
        );
        self.visited.insert(name);
    }
}

/// `ic`'s fifteen numbers written out as bits and read back into a new IC: nothing of the decode but `(m, r, p)`.
fn bare<R: P>(ic: &Ic<R>) -> Ic<R> {
    let words: Vec<u64> =
        ic.m.iter()
            .chain(ic.r.iter().flatten())
            .chain(ic.p.iter().flatten())
            .map(|x| x.bits())
            .collect();
    let at = |k: usize| R::from_bits(words[k]);
    Ic {
        m: [at(0), at(1), at(2)],
        r: [[at(3), at(4)], [at(5), at(6)], [at(7), at(8)]],
        p: [[at(9), at(10)], [at(11), at(12)], [at(13), at(14)]],
    }
}

/// The wrapper under `A`, which reads the IC alone.
fn wrapper_drive<A: Advance, R: P>(ic: &Ic<R>, _chart: &str) -> SimStateBaseOf<R> {
    integrate::<A, R>(ic, &seam3_key())
}

/// Every chart at `uv` under `A` at `R`, driven by `drive`; the charts visited are the registry.
fn seam3_with<A: Advance, R: P>(uv: [f32; 2], drive: Drive<R>) {
    let mut v = Seam3::<A, R> {
        uv,
        drive,
        visited: BTreeSet::new(),
        occupant: PhantomData,
    };
    every_chart(&mut v);
    let registry: BTreeSet<String> = REGISTRY.iter().map(|s| s.to_string()).collect();
    assert_eq!(
        v.visited, registry,
        "the charts driven are not the registry"
    );
}

fn seam3<A: Advance, R: P>(_name: &str, uv: [f32; 2]) {
    seam3_with::<A, R>(uv, wrapper_drive::<A, R>);
}

#[test]
fn seam3_every_chart() {
    validation::prop::run(&(0f32..=1.0, 0f32..=1.0), |(u, v)| {
        every_occupant!(seam3, f64, [u, v]);
        every_occupant!(seam3, f32, [u, v]);
        Ok(())
    });
}

/// A drive that reads the chart's name: a longer horizon for the Burrau chart.
#[cfg(feature = "controls")]
fn chart_aware(ic: &Ic<f64>, chart: &str) -> SimStateBaseOf<f64> {
    let mut key = seam3_key::<f64>();
    key.horizon_steps += u32::from(chart == "Burrau");
    integrate::<Kdk, f64>(ic, &key)
}

negative_control!(
    seam3_every_chart,
    "an integration that learns the chart's name",
    expected = "depends on more than (m, r, p)",
    seam3_with::<Kdk, f64>([0.4, 0.6], chart_aware)
);

// ── advance_seam_r19 ─────────────────────────────────────────────────────────────────────────────────────────────

/// For a stepper with regularisation `none`, `owns_time_mapping` is false; one `ADVANCE` at `N_sub = n` calls the
/// cadence `n` times, once after each of its `n` substeps.
fn check_r19<A: Advance>(name: &str, profile: CapabilityProfile, n: u32) {
    assert!(
        !profile.owns_time_mapping,
        "{name} with regularisation none reports owns_time_mapping"
    );
    let ic = ic::<f64>([0.3, -0.2, 0.1, 0.4, -0.3, 0.2, 0.5, -0.1]);
    let s = State {
        m: ic.m,
        r: ic.r,
        p: ic.p,
    };
    let g = Geom::new(&s.m, &s.r);
    let mut probe = Probe::default();
    let params = AdvanceParams {
        dt_macro: 1e-3,
        n_sub: n,
    };
    let out = A::advance(&s, &g, 7, 8, &params, &mut probe);
    assert_eq!(
        (probe.calls, out.substeps),
        (n, n),
        "{name}: the cadence is not called once per substep"
    );
}

fn r19<S: Stepper, R: P>(name: &str, n: u32) {
    check_r19::<S>(name, S::profile(), n);
}

#[test]
fn advance_seam_r19() {
    for n in [1, 2, 3, 17, 64] {
        every_occupant!(r19, f64, n);
    }
    for (name, profile) in profiles() {
        assert!(!profile.owns_time_mapping, "{name} owns its time mapping");
    }
}

negative_control!(
    advance_seam_r19,
    "an occupant calling the cadence twice per substep",
    expected = "is not called once per substep",
    check_r19::<Twice<Kdk>>("Twice", Kdk::profile(), 3)
);

// ── wrapper_horizon_counter ──────────────────────────────────────────────────────────────────────────────────────

/// A run of `h` macro-steps under `table`, whose `N_sub` is `n`, stopped at the `stop`-th callback if any: the trace,
/// the counter, the label and the payload fields the wrapper writes.
fn check_horizon(h: u32, table: Table, n: u32, stop: Option<u32>) {
    let ic = ic::<f64>([0.3; 8]);
    let u = uniforms::<f64>(1e-3, h, table);
    let mut probe = Probe::stopping_at(stop);
    let (trace, out) = traced::<Kdk, f64, Probe>(&ic, &u, &mut probe);
    let substeps = stop.map_or(h * n, |k| k.min(h * n));
    let begun = substeps.div_ceil(n);
    let label = if stop.is_some_and(|k| k <= h * n) {
        STATE_RUNNING
    } else {
        STATE_BOUNDED
    };
    let what = format!("{h} macro-steps at N_sub {n}, stop {stop:?}");
    assert_eq!(
        trace.len() as u32,
        begun,
        "{what}: {} ADVANCE calls, not {begun}",
        trace.len()
    );
    assert_eq!(
        tm_t_end_step(out.times),
        substeps / n,
        "{what}: t_end_step is not the completed macro-steps"
    );
    assert_eq!(
        out.total_substeps, substeps,
        "{what}: total_substeps is not {substeps}"
    );
    assert_eq!(
        sd_state(out.packed_a),
        label,
        "{what}: the run is not labelled {label}"
    );
    assert_eq!(
        sd_saturated(out.packed_a),
        begun > 0 && n == u.n_max,
        "{what}: saturated is not set exactly where N_sub reached N_max"
    );
    assert!(
        pa_d_min_is_unset(out.packed_a),
        "{what}: d_min is not unset"
    );
    assert_eq!(
        sd_dmin_pair(out.packed_a),
        SD_DMIN_PAIR_SENTINEL,
        "{what}: dmin_pair is not its sentinel"
    );
    assert_eq!(
        tm_t_dmin_step(out.times),
        0,
        "{what}: t_dmin_step is written"
    );
    let moved = begun > 0;
    assert_eq!(
        (out.r, out.p) != (ic.r, ic.p),
        moved,
        "{what}: the state written is not where the march stopped"
    );
}

#[test]
fn wrapper_horizon_counter() {
    for h in [0, 1, 2, 7] {
        check_horizon(h, Table::One, 1, None);
        check_horizon(h, Table::Cap(3), 3, None);
        check_horizon(h, Table::Cap(1), 1, None);
    }
    for stop in [1, 2, 3, 4, 5, 6, 7] {
        check_horizon(2, Table::Cap(3), 3, Some(stop));
        check_horizon(5, Table::One, 1, Some(stop));
    }
}

negative_control!(
    wrapper_horizon_counter,
    "a horizon checked for one macro-step more than its counter",
    expected = "ADVANCE calls, not",
    {
        let ic = ic::<f64>([0.3; 8]);
        let u = uniforms::<f64>(1e-3, 3, Table::One);
        let (trace, _) = traced::<Kdk, f64, Probe>(&ic, &u, &mut Probe::default());
        assert_eq!(trace.len(), 4, "{} ADVANCE calls, not 4", trace.len());
    }
);

/// The wrapper's own cadence counts one call per substep and is never done while its hooks detect nothing.
fn check_own_cadence(c: &WrapperCadence<f64>, substeps: u32) {
    assert!(
        !Cadence::<f64>::done(c),
        "the wrapper's cadence is done with nothing detected"
    );
    assert_eq!(
        c.invocations(),
        substeps,
        "the wrapper's cadence counted {} calls over {substeps} substeps",
        c.invocations()
    );
}

#[test]
fn wrapper_cadence_hooks() {
    let ic = ic::<f64>([0.3; 8]);
    let u = uniforms::<f64>(1e-3, 5, Table::Cap(2));
    let mut own = WrapperCadence::new(&ic.m, &ic.r, &ic.p);
    let a = integrate_with::<Kdk, f64, WrapperCadence<f64>>(&ic, &u, &mut own);
    check_own_cadence(&own, 10);
    let b = integrate_with::<Kdk, f64, Probe>(&ic, &u, &mut Probe::default());
    assert_ne!(
        bits(&a),
        bits(&b),
        "the wrapper's hooks left the march as an empty cadence's"
    );
    let mut s = State {
        m: ic.m,
        r: [[0.25, -0.5], [0.125, 0.75], [-0.375, 0.0625]],
        p: [[0.5, 0.25], [-0.125, 0.375], [0.0625, -0.25]],
    };
    let mut g = Geom::new(&s.m, &s.r);
    let before = state_bits(&s, &g);
    own.project(&mut s, &mut g);
    assert!(!own.detector().fired(), "the detector fired at r_coll = 0");
    assert_ne!(
        state_bits(&s, &g),
        before,
        "the projection left a state off the CoM frame unmoved"
    );
    assert_eq!(
        state_bits(&s, &g)[15..],
        state_bits(&s, &Geom::new(&s.m, &s.r))[15..],
        "the projection did not re-form the force evaluation at the projected positions"
    );
}

negative_control!(
    wrapper_cadence_hooks,
    "a cadence's count checked against one substep too many",
    expected = "calls over",
    {
        let ic = ic::<f64>([0.3; 8]);
        let u = uniforms::<f64>(1e-3, 5, Table::Cap(2));
        let mut own = WrapperCadence::new(&ic.m, &ic.r, &ic.p);
        integrate_with::<Kdk, f64, WrapperCadence<f64>>(&ic, &u, &mut own);
        check_own_cadence(&own, 11);
    }
);

/// From the requirements and integrator_contract Part 1's loop, not from the implementation. The
/// oracle is this file's own transcription of Part 1's pseudocode (`contract_loop`): `macro` from 0 while
/// `macro < horizon_steps and not done`, `N_sub` from the substep law on the quantised `d²` of the state the macro-step
/// starts from, an inner `while s < N_sub and not done` of `STEP` at `dt_macro / N_sub` with the cadence after each.
/// Every occupant (Euler, KDK, Yoshida-4, Yoshida-6, RK4), f64 and f32.
///
/// - Determinism (`same_spec_twice`): the same IC and sim key integrated twice, with other ICs integrated between,
///   give bit-identical `SimState`s. Control: a sim key one ulp of `dt_macro` away is caught as a different render.
/// - The wrapper is the contract loop (`wrapper_is_contract_loop`): `integrate` equals the contract loop bit
///   for bit (state, `total_substeps`, `t_end_step` the completed macro-steps, `bounded`, `saturated`), for every
///   occupant through the one loop, stopped by `done` or not. `t_end_step` is `step_count`, the completed macro-steps
///   (integrator_contract Part 5, "Exact step-index timing invariant"; payload §2; generation_root's `t_end_step` row):
///   a macro-step `done` cut short is begun, not completed. Controls: the oracle run with another occupant is caught,
///   and so is the begun count in place of the completed one on a run stopped mid-macro-step.
/// - The seam-4 trace (`seam4_trace_shared`): the wrapper's calls into `ADVANCE`,
///   `(t_now, t_target, dt_macro, N_sub)`, are identical across occupants where the table forces `N_sub`, while their
///   end states differ (only the stepper's arithmetic changes). Control: a trace from another horizon is caught.
/// - One callback per step (`cadence_once_per_step`): steps are counted by the stepper itself, not by
///   the cadence; the cadence's calls equal them and the reported `total_substeps` equals them. Controls: an occupant
///   that skips the callback once, and one that over-reports its substeps, are both caught.
/// - The horizon (`horizon_integer_count`): at `N_sub = 1`, the run takes exactly `horizon_steps` macro-steps for
///   horizons up to 65535, whatever `dt_macro`. Control: a count off by one is caught.
/// - `ADVANCE` (`advance_is_nsub_steps`): for KDK, Yoshida-4 and Yoshida-6 (and the other steppers),
///   `ADVANCE(t, t+1)` at `N_sub` equals `N_sub` `STEP` calls at `dt_macro / N_sub`, bit for bit, at any grid index `t`.
///   Control: `N_sub − 1` steps is caught.
/// - Time (`steppers_do_not_own_time`): every stepper, regularisation none, reports `owns_time_mapping` false.
/// - The IC alone drives the kernel (`seam3_charts_same_kernel`, `visit_order_free`): samples of several charts,
///   decoded at fuzzed `(u, v)`, integrate to the contract loop's bits on their `(m, r, p)` alone; the entry point and the
///   `STEP` signature, coerced to function pointers, take no chart and no neighbour state; a batch of ICs integrated
///   forwards and backwards gives each IC the same bits. Control: two different ICs are caught as different.
///
/// **Domain** (pitfalls §10): the wrapper's loop and its cadence, on short horizons from decoded ICs; it shows the
/// loop's and the seam's behaviour, not the physics of a trajectory.
mod march_loop {
    use std::any::Any;
    use std::cell::{Cell, RefCell};
    use std::fmt::Debug;
    use std::marker::PhantomData;

    use kernel::chart::burrau::Burrau;
    use kernel::chart::invariant::WarpReal;
    use kernel::chart::{Chart, ChartDecode, Latent, MassSimplex, ShapeMap, ShapeSphere};
    use kernel::decode::{self, Ic};
    use kernel::driver::advance::{Advance, AdvanceParams, AdvanceReal, Advanced, Cadence};
    use kernel::driver::nsub_table::{thresholds, NsubConfig};
    use kernel::driver::substep::{d2_quantised, n_sub, NsubThresholds};
    use kernel::driver::wrapper::{integrate, integrate_with, WrapperReal, WrapperUniforms};
    use kernel::generated::links::{Defaults, LinkReal};
    use kernel::generated::nsub_thresholds::NSUB_TABLE_ROWS;
    use kernel::occupant::euler::Euler;
    use kernel::occupant::kdk::Kdk;
    use kernel::occupant::rk4::Rk4;
    use kernel::occupant::yoshida4::Yoshida4;
    use kernel::occupant::yoshida6::Yoshida6;
    use kernel::occupant::{CapabilityProfile, Geom, State, StepReal, Stepper};
    use kernel::payload::{
        sd_saturated, sd_state, tm_t_end_step, SimStateBaseOf, STATE_BOUNDED, STATE_RUNNING,
    };
    use kernel::stage::decode::sample;
    use proptest::prelude::*;
    use spirv_std::glam::UVec4;
    use validation::{negative_control, GAMMA_K, K_MAX, MASS_SIMPLEX_EPS_M};

    // ── Precisions, sim keys, ICs ──────────────────────────────────────────────────────────────────────────────────

    trait Q: WrapperReal + LinkReal + WarpReal + From<f32> + Debug {
        fn bits64(self) -> u64;
    }

    impl Q for f32 {
        fn bits64(self) -> u64 {
            u64::from(self.to_bits())
        }
    }

    impl Q for f64 {
        fn bits64(self) -> u64 {
            self.to_bits()
        }
    }

    fn q<R: Q>(x: f32) -> R {
        <R as From<f32>>::from(x)
    }

    /// The `N_sub` table a sim key carries: the default sim key's, or every threshold one value.
    #[derive(Clone, Copy, Debug)]
    enum Table {
        Default,
        /// All thresholds +0: no `d²` is below one, so `N_sub = 1`.
        Unit,
        /// All thresholds `f32::MAX`: every finite `d²` is below them, so `N_sub = N_max`, here the given value.
        Forced(u32),
    }

    fn flat(x: f32) -> NsubThresholds {
        NsubThresholds {
            rows: [UVec4::splat(x.to_bits()); NSUB_TABLE_ROWS],
        }
    }

    fn key<R: Q>(dt_macro: f32, horizon_steps: u32, table: Table) -> WrapperUniforms<R> {
        let (thresholds, n_max) = match table {
            Table::Default => (
                thresholds(&NsubConfig::DEFAULT).expect("default table"),
                NsubConfig::DEFAULT.n_max,
            ),
            Table::Unit => (flat(0.0), NsubConfig::DEFAULT.n_max),
            Table::Forced(n) => (flat(f32::MAX), n),
        };
        WrapperUniforms {
            dt_macro: q(dt_macro),
            horizon_steps,
            n_max,
            thresholds,
        }
    }

    fn decoded<R: Q>(z: [f32; 8]) -> Ic<R> {
        decode::decode::<Defaults, R>(&decode::Latent::new(z.map(q::<R>))).ic
    }

    fn z_strategy() -> impl Strategy<Value = [f32; 8]> {
        proptest::array::uniform8(-1.4f32..1.4)
    }

    fn key_strategy() -> impl Strategy<Value = (f32, u32, Table)> {
        (
            prop_oneof![Just(1e-3f32), Just(2.5e-3f32), Just(1e-2f32)],
            1u32..=20,
            prop_oneof![
                Just(Table::Default),
                Just(Table::Unit),
                (1u32..=5).prop_map(Table::Forced)
            ],
        )
    }

    fn sim_bits<R: Q>(s: &SimStateBaseOf<R>) -> Vec<u64> {
        let mut v: Vec<u64> =
            s.r.iter()
                .chain(s.p.iter())
                .flatten()
                .map(|x| x.bits64())
                .collect();
        v.extend([
            u64::from(s.packed_a),
            u64::from(s.times),
            u64::from(s.total_substeps),
        ]);
        v
    }

    fn state_bits<R: Q>(r: &[[R; 2]; 3], p: &[[R; 2]; 3]) -> Vec<u64> {
        r.iter()
            .chain(p.iter())
            .flatten()
            .map(|x| x.bits64())
            .collect()
    }

    // ── Cadences and instrumented occupants ────────────────────────────────────────────────────────────────────────

    /// A cadence that counts its calls and is done after `stop` calls (never, for `None`).
    #[derive(Default)]
    struct StopAfter {
        calls: u32,
        stop: Option<u32>,
    }

    impl StopAfter {
        fn new(stop: Option<u32>) -> Self {
            StopAfter { calls: 0, stop }
        }
    }

    impl<R> Cadence<R> for StopAfter {
        fn after_step(&mut self, _state: &mut State<R>, _geom: &mut Geom<R>) {
            self.calls += 1;
        }
        fn done(&self) -> bool {
            self.stop.is_some_and(|k| self.calls >= k)
        }
    }

    thread_local! {
        /// `STEP` calls made by [`Counted`] steppers on this thread.
        static STEPS: Cell<u32> = const { Cell::new(0) };
        /// The wrapper's calls into [`Spy`]: `(t_now, t_target, dt_macro bits, N_sub)`.
        static TRACE: RefCell<Vec<(u32, u32, u64, u32)>> = const { RefCell::new(Vec::new()) };
    }

    /// A stepper that counts its own `STEP` calls, independently of any cadence.
    struct Counted<S>(PhantomData<S>);

    impl<S: Stepper> Stepper for Counted<S> {
        fn profile() -> CapabilityProfile {
            S::profile()
        }
        fn step<R: StepReal>(s: &State<R>, dt: R, geom: &Geom<R>) -> (State<R>, Geom<R>) {
            STEPS.with(|c| c.set(c.get() + 1));
            S::step(s, dt, geom)
        }
    }

    fn reset_steps() {
        STEPS.with(|c| c.set(0));
    }

    fn steps_taken() -> u32 {
        STEPS.with(Cell::get)
    }

    /// The bits of an f32 or f64 the occupant seam's generic float holds.
    fn any_bits<R: 'static>(x: &R) -> u64 {
        let x: &dyn Any = x;
        match (x.downcast_ref::<f64>(), x.downcast_ref::<f32>()) {
            (Some(d), _) => d.to_bits(),
            (_, Some(f)) => u64::from(f.to_bits()),
            _ => panic!("a float type other than f32 or f64"),
        }
    }

    /// An occupant that records each `ADVANCE` call the wrapper makes, then advances as `S`.
    struct Spy<S>(PhantomData<S>);

    impl<S: Stepper> Advance for Spy<S> {
        fn advance<R: AdvanceReal, C: Cadence<R>>(
            state: &State<R>,
            geom: &Geom<R>,
            t_now: u32,
            t_target: u32,
            params: &AdvanceParams<R>,
            cadence: &mut C,
        ) -> Advanced<R> {
            let dt_bits = any_bits(&params.dt_macro);
            TRACE.with_borrow_mut(|t| t.push((t_now, t_target, dt_bits, params.n_sub)));
            <S as Advance>::advance(state, geom, t_now, t_target, params, cadence)
        }
    }

    /// A defective occupant (a control's): steps `N_sub` times per macro-step but skips the callback after its last step.
    #[cfg(feature = "controls")]
    struct Skipper<S>(PhantomData<S>);

    #[cfg(feature = "controls")]
    impl<S: Stepper> Advance for Skipper<S> {
        fn advance<R: AdvanceReal, C: Cadence<R>>(
            state: &State<R>,
            geom: &Geom<R>,
            t_now: u32,
            t_target: u32,
            params: &AdvanceParams<R>,
            cadence: &mut C,
        ) -> Advanced<R> {
            let n = (t_target - t_now) * params.n_sub;
            let dt = params.dt_macro / R::count(params.n_sub);
            let (mut s, mut g) = (*state, *geom);
            let mut k = 0;
            while k < n {
                let (ns, ng) = Counted::<S>::step(&s, dt, &g);
                s = ns;
                g = ng;
                if k + 1 < n {
                    cadence.after_step(&mut s, &mut g);
                }
                k += 1;
            }
            Advanced {
                state: s,
                geom: g,
                substeps: k,
            }
        }
    }

    /// A defective occupant (a control's): advances as `S` but reports one substep more than it took.
    #[cfg(feature = "controls")]
    struct Overreport<S>(PhantomData<S>);

    #[cfg(feature = "controls")]
    impl<S: Stepper> Advance for Overreport<S> {
        fn advance<R: AdvanceReal, C: Cadence<R>>(
            state: &State<R>,
            geom: &Geom<R>,
            t_now: u32,
            t_target: u32,
            params: &AdvanceParams<R>,
            cadence: &mut C,
        ) -> Advanced<R> {
            let mut out =
                <Counted<S> as Advance>::advance(state, geom, t_now, t_target, params, cadence);
            out.substeps += 1;
            out
        }
    }

    /// Runs `$f::<Stepper, $r>(name, args…)` for each occupant.
    macro_rules! each_occupant {
    ($f:ident, $r:ty $(, $a:expr)*) => {{
        $f::<Euler, $r>("Euler" $(, $a)*);
        $f::<Kdk, $r>("KDK" $(, $a)*);
        $f::<Yoshida4, $r>("Yoshida-4" $(, $a)*);
        $f::<Yoshida6, $r>("Yoshida-6" $(, $a)*);
        $f::<Rk4, $r>("RK4" $(, $a)*);
    }};
}

    // ── The oracle: integrator_contract Part 1's loop, transcribed ─────────────────────────────────────────────────

    struct Oracle<R> {
        state: State<R>,
        steps: u32,
        /// `step_count`: the macro-steps whose `N_sub` substeps were all taken (Part 5; payload §2). The loop's counter
        /// `macro` bounds the loop only: it also counts a macro-step `done` cut short.
        completed: u32,
        saturated: bool,
        done: bool,
    }

    fn contract_loop<S: Stepper, R: Q, C: Cadence<R>>(
        ic: &Ic<R>,
        u: &WrapperUniforms<R>,
        cadence: &mut C,
    ) -> Oracle<R> {
        let mut state = State {
            m: ic.m,
            r: ic.r,
            p: ic.p,
        };
        let mut geom = Geom::new(&state.m, &state.r);
        let (mut macros, mut completed, mut steps, mut saturated) = (0u32, 0u32, 0u32, false);
        while macros < u.horizon_steps && !cadence.done() {
            let n = n_sub(d2_quantised(&state.r), &u.thresholds, u.n_max);
            saturated |= n == u.n_max;
            let dt = u.dt_macro / q::<R>(n as f32);
            let mut s = 0;
            while s < n && !cadence.done() {
                let (ns, ng) = S::step(&state, dt, &geom);
                state = ns;
                geom = ng;
                cadence.after_step(&mut state, &mut geom);
                s += 1;
                steps += 1;
            }
            completed += u32::from(s == n);
            macros += 1;
        }
        Oracle {
            state,
            steps,
            completed,
            saturated,
            done: cadence.done(),
        }
    }

    fn check_against_loop<R: Q>(who: &str, got: &SimStateBaseOf<R>, want: &Oracle<R>) {
        assert_eq!(
            state_bits(&got.r, &got.p),
            state_bits(&want.state.r, &want.state.p),
            "{who}: the wrapper's state differs from the contract loop's"
        );
        assert_eq!(
            got.total_substeps, want.steps,
            "{who}: total_substeps differs from the contract loop's step count"
        );
        assert_eq!(
            tm_t_end_step(got.times),
            want.completed,
            "{who}: t_end_step differs from the contract loop's completed macro-steps"
        );
        let label = if want.done {
            STATE_RUNNING
        } else {
            STATE_BOUNDED
        };
        assert_eq!(
            sd_state(got.packed_a),
            label,
            "{who}: the run's state label differs from the contract loop's"
        );
        assert_eq!(
            sd_saturated(got.packed_a),
            want.saturated,
            "{who}: saturated differs from the contract loop's"
        );
    }

    // ── The same spec twice ────────────────────────────────────────────────────────────────────────────────────────

    fn check_same_render<R: Q>(who: &str, a: &SimStateBaseOf<R>, b: &SimStateBaseOf<R>) {
        assert_eq!(
            sim_bits(a),
            sim_bits(b),
            "{who}: the re-render differs from the first render"
        );
    }

    fn twice<S: Stepper, R: Q>(name: &str, z: [f32; 8], other: [f32; 8], k: (f32, u32, Table)) {
        let u = key::<R>(k.0, k.1, k.2);
        let ic = decoded::<R>(z);
        let first = integrate::<S, R>(&ic, &u);
        let _ = integrate::<S, R>(&decoded::<R>(other), &u);
        let second = integrate::<S, R>(&ic, &u);
        check_same_render(name, &first, &second);
    }

    #[test]
    fn same_spec_twice() {
        validation::prop::run(
            &(z_strategy(), z_strategy(), key_strategy()),
            |(z, other, k)| {
                each_occupant!(twice, f64, z, other, k);
                each_occupant!(twice, f32, z, other, k);
                Ok(())
            },
        );
    }

    negative_control!(
        same_spec_twice,
        "a sim key one ulp of dt_macro away renders differently",
        expected = "the re-render differs",
        {
            let ic = decoded::<f64>([0.3, -0.2, 0.1, 0.4, -0.3, 0.2, 0.5, -0.1]);
            let u = key::<f64>(1e-2, 8, Table::Unit);
            let mut v = u;
            v.dt_macro = f64::from_bits(u.dt_macro.to_bits() + 1);
            check_same_render(
                "control",
                &integrate::<Kdk, f64>(&ic, &u),
                &integrate::<Kdk, f64>(&ic, &v),
            );
        }
    );

    // ── The wrapper is the contract loop ───────────────────────────────────────────────────────────────────────────

    fn against_loop<S: Stepper, R: Q>(
        name: &str,
        z: [f32; 8],
        k: (f32, u32, Table),
        stop: Option<u32>,
    ) {
        let u = key::<R>(k.0, k.1, k.2);
        let ic = decoded::<R>(z);
        let got = integrate_with::<S, R, _>(&ic, &u, &mut StopAfter::new(stop));
        let want = contract_loop::<S, R, _>(&ic, &u, &mut StopAfter::new(stop));
        check_against_loop(name, &got, &want);
        if stop.is_none() {
            // The wrapper's own cadence projects and monitors, and detection finds nothing yet, so it is never done: the same
            // as no stop.
            let own = contract_loop::<S, R, _>(
                &ic,
                &u,
                &mut kernel::driver::cadence::WrapperCadence::new(&ic.m, &ic.r, &ic.p),
            );
            check_against_loop(name, &integrate::<S, R>(&ic, &u), &own);
        }
    }

    #[test]
    fn wrapper_is_contract_loop() {
        let stop = prop_oneof![Just(None), (1u32..=40).prop_map(Some)];
        validation::prop::run(&(z_strategy(), key_strategy(), stop), |(z, k, stop)| {
            each_occupant!(against_loop, f64, z, k, stop);
            each_occupant!(against_loop, f32, z, k, stop);
            Ok(())
        });
    }

    negative_control!(
        wrapper_is_contract_loop,
        "the wrapper under Yoshida-4 against the loop under KDK",
        expected = "the wrapper's state differs from the contract loop's",
        {
            let ic = decoded::<f64>([0.3, -0.2, 0.1, 0.4, -0.3, 0.2, 0.5, -0.1]);
            let u = key::<f64>(1e-2, 6, Table::Default);
            let got = integrate::<Yoshida4, f64>(&ic, &u);
            let want = contract_loop::<Kdk, f64, _>(&ic, &u, &mut StopAfter::new(None));
            check_against_loop("control", &got, &want);
        }
    );

    mod begun_not_completed {
        use super::*;

        negative_control!(
        wrapper_is_contract_loop,
        "a run stopped at the 4th of 3-substep macro-steps, against the begun count (2) for t_end_step",
        expected = "t_end_step differs from the contract loop's completed macro-steps",
        {
            let ic = decoded::<f64>([0.3, -0.2, 0.1, 0.4, -0.3, 0.2, 0.5, -0.1]);
            let u = key::<f64>(1e-2, 6, Table::Forced(3));
            let got = integrate_with::<Kdk, f64, _>(&ic, &u, &mut StopAfter::new(Some(4)));
            let mut want = contract_loop::<Kdk, f64, _>(&ic, &u, &mut StopAfter::new(Some(4)));
            // 4 substeps of 3-substep macro-steps: one completed, a second begun and cut short.
            assert_eq!(want.completed, 1, "control: the stop is not mid-macro-step");
            want.completed = 2;
            check_against_loop("control", &got, &want);
        }
    );
    }

    mod horizon_one_longer {
        use super::*;

        negative_control!(
            wrapper_is_contract_loop,
            "the wrapper against the loop at a horizon one longer",
            expected = "differs from the contract loop",
            {
                let ic = decoded::<f64>([0.3, -0.2, 0.1, 0.4, -0.3, 0.2, 0.5, -0.1]);
                let u = key::<f64>(1e-2, 6, Table::Unit);
                let mut longer = u;
                longer.horizon_steps += 1;
                let got = integrate::<Kdk, f64>(&ic, &u);
                let want = contract_loop::<Kdk, f64, _>(&ic, &longer, &mut StopAfter::new(None));
                check_against_loop("control", &got, &want);
            }
        );
    }

    // ── The seam-4 trace is shared ─────────────────────────────────────────────────────────────────────────────────

    type Trace = Vec<(u32, u32, u64, u32)>;

    fn trace_of<S: Stepper, R: Q>(ic: &Ic<R>, u: &WrapperUniforms<R>) -> (Trace, Vec<u64>) {
        TRACE.with_borrow_mut(Vec::clear);
        let out = integrate::<Spy<S>, R>(ic, u);
        (
            TRACE.with_borrow_mut(std::mem::take),
            state_bits(&out.r, &out.p),
        )
    }

    fn check_trace(who: &str, trace: &Trace, horizon: u32, dt_bits: u64, n: u32) {
        let want: Trace = (0..horizon).map(|t| (t, t + 1, dt_bits, n)).collect();
        assert_eq!(
            trace, &want,
            "{who}: the wrapper's ADVANCE calls are not the shared trace"
        );
    }

    fn seam4<R: Q>(z: [f32; 8], dt: f32, horizon: u32, n: u32) {
        let u = key::<R>(dt, horizon, Table::Forced(n));
        let ic = decoded::<R>(z);
        let dt_bits = u.dt_macro.bits64();
        let runs = [
            ("Euler", trace_of::<Euler, R>(&ic, &u)),
            ("KDK", trace_of::<Kdk, R>(&ic, &u)),
            ("Yoshida-4", trace_of::<Yoshida4, R>(&ic, &u)),
            ("Yoshida-6", trace_of::<Yoshida6, R>(&ic, &u)),
            ("RK4", trace_of::<Rk4, R>(&ic, &u)),
        ];
        for (name, (trace, _)) in &runs {
            check_trace(name, trace, horizon, dt_bits, n);
        }
        // Only the arithmetic changes: the occupants' end states are not all one.
        let first = &runs[0].1 .1;
        assert!(
            runs.iter().any(|(_, (_, s))| s != first),
            "every occupant reached the same bits: the occupant is not the swapped piece"
        );
    }

    #[test]
    fn seam4_trace_shared() {
        validation::prop::run(
            &(
                z_strategy(),
                prop_oneof![Just(1e-3f32), Just(1e-2f32)],
                1u32..=12,
                1u32..=6,
            ),
            |(z, dt, h, n)| {
                seam4::<f64>(z, dt, h, n);
                seam4::<f32>(z, dt, h, n);
                Ok(())
            },
        );
    }

    negative_control!(
        seam4_trace_shared,
        "a trace taken at a horizon of 5 checked against a horizon of 6",
        expected = "are not the shared trace",
        {
            let u = key::<f64>(1e-2, 5, Table::Forced(3));
            let ic = decoded::<f64>([0.3, -0.2, 0.1, 0.4, -0.3, 0.2, 0.5, -0.1]);
            let (trace, _) = trace_of::<Kdk, f64>(&ic, &u);
            check_trace("control", &trace, 6, u.dt_macro.to_bits(), 3);
        }
    );

    // ── One callback per internal step, honestly reported ──────────────────────────────────────────────────────────

    fn check_cadence(who: &str, taken: u32, calls: u32, reported: u32) {
        assert_eq!(
            calls, taken,
            "{who}: callback invocations ({calls}) differ from the internal steps taken ({taken})"
        );
        assert_eq!(
        reported, taken,
        "{who}: reported total_substeps ({reported}) differs from the internal steps taken ({taken})"
    );
    }

    fn run_counted<A: Advance, R: Q>(
        who: &str,
        ic: &Ic<R>,
        u: &WrapperUniforms<R>,
        stop: Option<u32>,
    ) {
        reset_steps();
        let mut c = StopAfter::new(stop);
        let out = integrate_with::<A, R, _>(ic, u, &mut c);
        check_cadence(who, steps_taken(), c.calls, out.total_substeps);
    }

    fn per_step<S: Stepper, R: Q>(
        name: &str,
        z: [f32; 8],
        k: (f32, u32, Table),
        stop: Option<u32>,
    ) {
        let u = key::<R>(k.0, k.1, k.2);
        let ic = decoded::<R>(z);
        run_counted::<Counted<S>, R>(name, &ic, &u, stop);
        assert!(steps_taken() > 0, "{name}: no step was taken");
    }

    #[test]
    fn cadence_once_per_step() {
        let stop = prop_oneof![Just(None), (1u32..=40).prop_map(Some)];
        validation::prop::run(&(z_strategy(), key_strategy(), stop), |(z, k, stop)| {
            each_occupant!(per_step, f64, z, k, stop);
            each_occupant!(per_step, f32, z, k, stop);
            Ok(())
        });
    }

    negative_control!(
        cadence_once_per_step,
        "an occupant that skips the callback after its last substep",
        expected = "callback invocations",
        {
            let ic = decoded::<f64>([0.3, -0.2, 0.1, 0.4, -0.3, 0.2, 0.5, -0.1]);
            run_counted::<Skipper<Kdk>, f64>("skipper", &ic, &key(1e-2, 4, Table::Forced(3)), None);
        }
    );

    mod overreport {
        use super::*;

        negative_control!(
            cadence_once_per_step,
            "an occupant that reports one substep more than it took",
            expected = "reported total_substeps",
            {
                let ic = decoded::<f64>([0.3, -0.2, 0.1, 0.4, -0.3, 0.2, 0.5, -0.1]);
                run_counted::<Overreport<Yoshida6>, f64>(
                    "liar",
                    &ic,
                    &key(1e-2, 4, Table::Default),
                    None,
                );
            }
        );
    }

    // ── The horizon is an integer count ────────────────────────────────────────────────────────────────────────────

    fn check_macros(who: &str, horizon: u32, t_end: u32, steps: u32) {
        assert_eq!(t_end, horizon, "{who}: t_end_step is not horizon_steps");
        assert_eq!(
            steps, horizon,
            "{who}: the run did not take horizon_steps macro-steps"
        );
    }

    fn horizon_run<R: Q>(dt: f32, h: u32) {
        let ic = decoded::<R>([0.1, 0.2, -0.3, 0.0, 0.4, -0.1, 0.2, 0.3]);
        reset_steps();
        // A cadence with no terminal, so the count alone ends the run: under the wrapper's own, the escape detector ends
        // some of these marches first (Euler at `dt_macro = 0.1` throws the bodies apart, an escape at step 164 of 1000).
        let u = key(dt, h, Table::Unit);
        let out = integrate_with::<Counted<Euler>, R, _>(&ic, &u, &mut StopAfter::new(None));
        check_macros(
            &format!("dt_macro {dt}, horizon {h}"),
            h,
            tm_t_end_step(out.times),
            steps_taken(),
        );
        assert_eq!(sd_state(out.packed_a), STATE_BOUNDED);
    }

    #[test]
    fn horizon_integer_count() {
        // dt_macro values with no exact binary form, where a float `t += dt` against `T = h·dt` drifts across the edge.
        for dt in [1e-3f32, 0.1, 0.3, 1.0 / 3.0, 7e-3] {
            for h in [1u32, 2, 3, 7, 10, 99, 1000, 4097] {
                horizon_run::<f32>(dt, h);
                horizon_run::<f64>(dt, h);
            }
        }
        horizon_run::<f32>(1e-3, 65535);
    }

    negative_control!(
        horizon_integer_count,
        "a run one macro-step short of its horizon",
        expected = "t_end_step is not horizon_steps",
        check_macros("control", 10, 9, 9)
    );

    // ── ADVANCE is N_sub STEP calls ────────────────────────────────────────────────────────────────────────────────

    fn check_advance<R: Q>(who: &str, got: &Advanced<R>, want: &(State<R>, Geom<R>), n: u32) {
        assert_eq!(
            state_bits(&got.state.r, &got.state.p),
            state_bits(&want.0.r, &want.0.p),
            "{who}: ADVANCE differs from N_sub STEP calls"
        );
        assert_eq!(
            got.substeps, n,
            "{who}: ADVANCE reports a step count other than N_sub"
        );
    }

    fn steps_by_hand<S: Stepper, R: Q>(s0: &State<R>, dt: R, n: u32) -> (State<R>, Geom<R>) {
        let mut s = *s0;
        let mut g = Geom::new(&s.m, &s.r);
        for _ in 0..n {
            (s, g) = S::step(&s, dt, &g);
        }
        (s, g)
    }

    fn advance_vs_steps<S: Stepper, R: Q>(name: &str, z: [f32; 8], n: u32, t: u32, dt: f32) {
        let ic = decoded::<R>(z);
        let s0 = State {
            m: ic.m,
            r: ic.r,
            p: ic.p,
        };
        let g0 = Geom::new(&s0.m, &s0.r);
        let params = AdvanceParams {
            dt_macro: q::<R>(dt),
            n_sub: n,
        };
        let got = <S as Advance>::advance(&s0, &g0, t, t + 1, &params, &mut StopAfter::new(None));
        let want = steps_by_hand::<S, R>(&s0, q::<R>(dt) / q::<R>(n as f32), n);
        check_advance(name, &got, &want, n);
    }

    #[test]
    fn advance_is_nsub_steps() {
        validation::prop::run(
            &(
                z_strategy(),
                1u32..=64,
                0u32..65535,
                prop_oneof![Just(1e-3f32), Just(1e-2f32)],
            ),
            |(z, n, t, dt)| {
                each_occupant!(advance_vs_steps, f64, z, n, t, dt);
                each_occupant!(advance_vs_steps, f32, z, n, t, dt);
                Ok(())
            },
        );
    }

    negative_control!(
        advance_is_nsub_steps,
        "ADVANCE at N_sub = 4 against three STEP calls",
        expected = "ADVANCE differs from N_sub STEP calls",
        {
            let ic = decoded::<f64>([0.3, -0.2, 0.1, 0.4, -0.3, 0.2, 0.5, -0.1]);
            let s0 = State {
                m: ic.m,
                r: ic.r,
                p: ic.p,
            };
            let g0 = Geom::new(&s0.m, &s0.r);
            let params = AdvanceParams {
                dt_macro: 1e-2,
                n_sub: 4,
            };
            let got = <Kdk as Advance>::advance(&s0, &g0, 3, 4, &params, &mut StopAfter::new(None));
            check_advance(
                "control",
                &got,
                &steps_by_hand::<Kdk, f64>(&s0, 1e-2 / 4.0, 3),
                4,
            );
        }
    );

    // ── Steppers, regularisation none, do not own time ─────────────────────────────────────────────────────────────

    fn check_owns(who: &str, p: CapabilityProfile) {
        assert!(
            !p.owns_time_mapping,
            "{who}: a stepper with regularisation none reports owns_time_mapping"
        );
    }

    #[test]
    fn steppers_do_not_own_time() {
        for (name, p) in [
            ("Euler", Euler::profile()),
            ("KDK", Kdk::profile()),
            ("Yoshida-4", Yoshida4::profile()),
            ("Yoshida-6", Yoshida6::profile()),
            ("RK4", Rk4::profile()),
        ] {
            check_owns(name, p);
        }
    }

    negative_control!(
        steppers_do_not_own_time,
        "a KDK profile claiming owns_time_mapping",
        expected = "reports owns_time_mapping",
        {
            let mut p = Kdk::profile();
            p.owns_time_mapping = true;
            check_owns("control", p);
        }
    );

    // ── The IC alone drives the kernel ─────────────────────────────────────────────────────────────────────────────

    /// The entry point and the occupant's `STEP` as function pointers: their types name no chart, neighbour or parent
    /// state, only the decoded IC and the sim key's uniforms, and `(m, r, p)`, `dt` and the force evaluation.
    #[allow(clippy::type_complexity)]
    const _SIGNATURES: (
        fn(&Ic<f64>, &WrapperUniforms<f64>) -> SimStateBaseOf<f64>,
        fn(&Ic<f32>, &WrapperUniforms<f32>) -> SimStateBaseOf<f32>,
        fn(&State<f64>, f64, &Geom<f64>) -> (State<f64>, Geom<f64>),
    ) = (
        integrate::<Kdk, f64>,
        integrate::<Yoshida6, f32>,
        <Kdk as Stepper>::step::<f64>,
    );

    fn chart_run<C: ChartDecode + Chart<Param = f32>, R: Q>(chart: &C, uv: [f32; 2]) {
        let ic = sample::<C, Defaults, R>(chart, q::<R>(uv[0]), q::<R>(uv[1])).ic;
        let u = key::<R>(4e-3, 5, Table::Default);
        let got = integrate::<Kdk, R>(&ic, &u);
        let want = contract_loop::<Kdk, R, _>(
            &ic,
            &u,
            &mut kernel::driver::cadence::WrapperCadence::new(&ic.m, &ic.r, &ic.p),
        );
        check_against_loop(chart.name(), &got, &want);
    }

    fn charts<R: Q>(uv: [f32; 2]) {
        let k_max = K_MAX.number() as f32;
        let gamma_k = GAMMA_K.number() as f32;
        chart_run::<_, R>(
            &Latent {
                z0: [0.2, -0.1, 0.3, 0.1, -0.2, 0.4, 0.1, 0.0],
                q1: [0.4, 0.0, 0.0, 0.1, 0.0, 0.0, 0.2, 0.0],
                q2: [0.0, 0.3, 0.1, 0.0, 0.0, 0.2, 0.0, 0.1],
            },
            uv,
        );
        chart_run::<_, R>(
            &ShapeSphere {
                map: ShapeMap::Spherical,
                n0: [0.0, 0.0, 1.0],
                e1: [1.0, 0.0, 0.0],
                e2: [0.0, 1.0, 0.0],
                scale: 1.0,
                inertia: 1.0,
                phase: 0.0,
                z_mass: [0.1, 0.2],
                z_mom: [0.0, 0.1, -0.1, 0.2],
            },
            uv,
        );
        chart_run::<_, R>(
            &Burrau {
                nu_range: [0.1, 0.9],
                k_max,
                gamma_k,
            },
            uv,
        );
        chart_run::<_, R>(
            &MassSimplex {
                nu0: 0.4,
                eps_m: MASS_SIMPLEX_EPS_M.number() as f32,
            },
            uv,
        );
    }

    #[test]
    fn seam3_charts_same_kernel() {
        validation::prop::run(&(0f32..=1.0, 0f32..=1.0), |(u, v)| {
            charts::<f64>([u, v]);
            charts::<f32>([u, v]);
            Ok(())
        });
    }

    negative_control!(
        seam3_charts_same_kernel,
        "a sample's run checked against the loop on another IC",
        expected = "differs from the contract loop",
        {
            let u = key::<f64>(4e-3, 5, Table::Default);
            let got =
                integrate::<Kdk, f64>(&decoded([0.3, -0.2, 0.1, 0.4, -0.3, 0.2, 0.5, -0.1]), &u);
            let want = contract_loop::<Kdk, f64, _>(
                &decoded([0.3, -0.2, 0.1, 0.4, -0.3, 0.2, 0.5, 0.1]),
                &u,
                &mut StopAfter::new(None),
            );
            check_against_loop("control", &got, &want);
        }
    );

    fn check_order(who: &str, forward: &[Vec<u64>], backward: &[Vec<u64>]) {
        assert_eq!(
            forward, backward,
            "{who}: an IC's result depends on the order the batch was visited in"
        );
    }

    fn visit<R: Q>(zs: &[[f32; 8]]) {
        let u = key::<R>(2.5e-3, 6, Table::Default);
        let ics: Vec<Ic<R>> = zs.iter().map(|z| decoded::<R>(*z)).collect();
        let forward: Vec<Vec<u64>> = ics
            .iter()
            .map(|ic| sim_bits(&integrate::<Yoshida4, R>(ic, &u)))
            .collect();
        let mut backward: Vec<Vec<u64>> = ics
            .iter()
            .rev()
            .map(|ic| sim_bits(&integrate::<Yoshida4, R>(ic, &u)))
            .collect();
        backward.reverse();
        check_order("visit order", &forward, &backward);
    }

    #[test]
    fn visit_order_free() {
        validation::prop::run(&proptest::collection::vec(z_strategy(), 2..6), |zs| {
            visit::<f64>(&zs);
            visit::<f32>(&zs);
            Ok(())
        });
    }

    negative_control!(
        visit_order_free,
        "two different ICs compared as if one",
        expected = "depends on the order",
        {
            let u = key::<f64>(2.5e-3, 6, Table::Default);
            let a = sim_bits(&integrate::<Kdk, f64>(
                &decoded([0.3, -0.2, 0.1, 0.4, -0.3, 0.2, 0.5, -0.1]),
                &u,
            ));
            let b = sim_bits(&integrate::<Kdk, f64>(
                &decoded([0.1, -0.2, 0.1, 0.4, -0.3, 0.2, 0.5, -0.1]),
                &u,
            ));
            check_order("control", &[a], &[b]);
        }
    );
}
