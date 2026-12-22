//! One pixel's f32 and f64 traces and where they part (`engine::inspector::traces`), the f32 one on the survey's lanes
//! on the host, as these tests build no GPU kernel.
//!
//! Pass criteria:
//! - **Both traces and a divergence time** (`inspector_traces`): on the Burrau start (the `(ν, K)` chart at `ν = ½`,
//!   `K = 0`: masses 3:4:5 opposite sides 3:4:5, at rest) and on a start of the same chart that parts (`ν = 7/16`,
//!   `K = K_max/36`), to `T = 50`, both traces have landings, the divergence time is the first landing whose chord is past
//!   "parted at", and the separation starts under 10⁻⁶. The Burrau start collides before its traces part, both traces
//!   in the same pair, and has no divergence time; the other has one, a growth rate over 0, and a separation past 0.1. Each
//!   trace is, bit for bit, the run it is alone: neither reads the other. Control: the f32 trace pulled halfway to the f64 one.
//! - **Match-integrator binds the f32 run's occupant at f64** (`inspector_match_integrator`): under none × KDK, logH ×
//!   RK4 and Heggie × RK4, on two sync grids, the f64 trace is the march of the occupant named by its type, the f32
//!   trace the lane of the same occupant, bit for bit, and no two occupants give one trace. The adaptive mode's trace is
//!   RK45's and none of theirs. Control: the f64 trace always marched by the default occupant.
//! - **The pixel's own system** (`inspector_traces_field_decode`): on a latent plane off zero, under the default key, with
//!   `L_z` held, under the `tanh_q` momentum link, and one period past a repeating axis's first, both traces start from
//!   the decode the field marches (`Marcher::decoded`), bit for bit, at 16 pixels, and the last three keys each move
//!   some start by over 10⁻³ or, for the period, some bit. Controls: a decode that reads neither hold nor links, and one at
//!   the unreduced point.
//! - **A stop is heard** (`inspector_traces_stop`): `stop` set once the f32 trace is done stops the f64 one, in each
//!   mode. Control: a stop never set.
//! - **Marks the other way round** (`inspector_growth_marks_reversed`) give no rate. Control: the marks in order.
//! - **The trace's dispatches** (`trace_chunked`): the figure-eight to `T = 200`, 1600 landings, takes one dispatch a
//!   landing, each ending at the next landing; and at every landing where the same march stops under the register's
//!   chunk and under one of 8000 units of work, the trace has the same `r` and `p`, bit for bit, both marches
//!   stopping more than twice and the second one inside `T/2`. Controls: a trace dispatched once to the horizon, one
//!   split in two, and the bounded marches started one ulp away.

use std::sync::atomic::{AtomicU32, Ordering};

use engine::contract::sim_config::{
    Horizon, Integrator, Regularisation, SimConfig, Stepper, Window,
};
use engine::field::chart::{Decode, Held};
use engine::field::occupant::{bound, FieldLogH, FieldValues};
use engine::field::{FieldError, Marcher};
use engine::first_slice::{narrow, MarchKey, Quad};
use engine::flat_grid::{cpu_rounds, survey_uniforms, Chunk, Slots};
use engine::hover::path::Walk;
use engine::inspector::gpu_trace::{
    run_f32, run_f64, Landing, Left, OnHost, Rounds, Run, Start, FAITHFUL, PARTED,
};
use engine::inspector::traces::{traces, Mode, Traces};
use engine::precision::rk45::{Rk45End, Rk45Params};
use engine::precision::{decode_only, march_key};
use engine::variants::plain_lane;
use kernel::chart::{Burrau, Latent};
use kernel::decode::Ic;
use kernel::generated::links::Defaults;
use kernel::occupant::kdk::Kdk;
use kernel::occupant::rk4::Rk4;
use kernel::occupant::State;
use kernel::payload::STATE_COLLISION;
use kernel::regularisation::heggie::Heggie;
use kernel::regularisation::logh::LogH;
use kernel::regularisation::{Composed, NoRegularisation};
use kernel::stage::decode::DecodeOut;
use validation::negative_control;

const MARKS: (f64, f64) = (FAITHFUL, PARTED);

fn chart() -> Burrau<f64> {
    Burrau {
        nu_range: [0.25, 0.75],
        k_max: 1.0,
        gamma_k: 2.0,
    }
}

/// The f64 chart, which the field holds at f32, decoded under the default links.
struct Wide(Burrau<f64>);

impl Decode for Wide {
    fn decode(&self, uv: [f64; 2], key: &SimConfig) -> Result<DecodeOut<f64>, FieldError> {
        decode_only::<_, Defaults>(&self.0, uv, key).map_err(|e| FieldError::Decode(e.0))
    }
}

/// `ν = ½`, `K = 0`.
const BURRAU: [f64; 2] = [0.5, 0.0];

/// `ν = 7/16`, `K = K_max/36`: its traces part.
const PARTS: [f64; 2] = [0.375, 1.0 / 6.0];

fn key(t: f64) -> SimConfig {
    let quad = Quad {
        chart: Latent::<f32> {
            z0: [0.0; 8],
            q1: [0.0; 8],
            q2: [0.0; 8],
        },
        window: Window::SQUARE,
        size: [1, 1],
    };
    SimConfig {
        horizon: Horizon::at(t),
        ..quad.sim_key()
    }
}

fn inspect(sim: &SimConfig, uv: [f64; 2], mode: Mode) -> Traces {
    traces(&OnHost, (&Wide(chart()), uv), sim, mode, MARKS, &|| false)
        .expect("the traces")
        .expect("not stopped")
}

fn check_burrau(ic: &Ic<f64>) {
    let far = |i: usize, j: usize| libm::hypot(ic.r[i][0] - ic.r[j][0], ic.r[i][1] - ic.r[j][1]);
    // Each mass and the side opposite it.
    let mut pairs = [
        (ic.m[0], far(1, 2)),
        (ic.m[1], far(0, 2)),
        (ic.m[2], far(0, 1)),
    ];
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (n, (m, side)) in (3..).zip(pairs) {
        let n = f64::from(n);
        assert!((m * 12.0 - n).abs() < 1e-12, "masses {:?}", ic.m);
        assert!(
            (side / pairs[0].1 * 3.0 - n).abs() < 1e-12,
            "the side opposite mass {n} is {side}"
        );
    }
    assert_eq!(ic.p, [[0.0; 2]; 3], "not at rest");
}

fn check_traces(uv: [f64; 2], pull: f64) {
    let sim = key(50.0);
    let mut t = inspect(&sim, uv, Mode::MatchIntegrator);
    println!(
        "{uv:?} to T = 50: f32 {} landings, f64 {}; faithful until {:?}, parted at {:?}; growth {:?}; separation last \
         {:?}",
        t.f32.landings.len(),
        t.f64.landings.len(),
        t.pair.faithful_until.map(|k| f64::from(k) * t.quantum),
        t.divergence_time(),
        t.growth,
        t.separation.last()
    );
    for (a, b) in t.f32.landings.iter_mut().zip(&t.f64.landings) {
        for i in 0..3 {
            for j in 0..2 {
                a.r[i][j] += pull * (b.r[i][j] - a.r[i][j]);
            }
        }
    }
    let out = decode_only::<_, Defaults>(&chart(), uv, &sim).expect("a decode");
    let start = Start::State(out.ic);
    let alone32 = run_f32(&OnHost, &sim, &start, false, &|| false)
        .expect("a run")
        .expect("not stopped");
    let alone64 = run_f64(&sim, &start, false, &|| false)
        .expect("a run")
        .expect("not stopped");
    assert_eq!(t.f32, alone32, "the f32 trace is not its own run, unmoved");
    assert_eq!(t.f64, alone64, "the f64 trace is not its own run, unmoved");
    let first = t.pair.chords.iter().find(|c| c.1 > PARTED);
    assert_eq!(
        t.divergence_time(),
        first.map(|c| f64::from(c.0) * sim.horizon.delta_sync)
    );
    assert!(t.separation[0].1 < 1e-6, "{:?}", t.separation[0]);
    if uv == BURRAU {
        check_burrau(&out.ic);
        assert_eq!(t.divergence_time(), None);
        assert_eq!((t.f32.state, t.f32.detail), (STATE_COLLISION, t.f64.detail));
        assert_eq!(t.f64.state, STATE_COLLISION);
    } else {
        assert!(t.divergence_time().is_some(), "the traces do not part");
        assert!(t.separation.iter().any(|s| s.1 > 0.1));
        assert!(t.growth.is_some_and(|g| g > 0.0 && g.is_finite()));
    }
}

#[test]
fn inspector_traces() {
    check_traces(BURRAU, 0.0);
    check_traces(PARTS, 0.0);
}

negative_control!(
    inspector_traces,
    "the f32 trace pulled halfway to the f64 one",
    expected = "the f32 trace is not its own run, unmoved",
    check_traces(PARTS, 0.5)
);

/// A latent key whose plane crosses mass logits and momenta off zero, where the links disagree, `α` along `u`.
fn latent() -> SimConfig {
    let mut sim = key(0.5);
    sim.plane.z0 = [0.1, -0.2, 0.3, -0.1, 0.2, 0.4, 0.4, -0.3];
    sim.plane.q1 = [0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.5, 0.0];
    sim.plane.q2 = [0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.5];
    sim
}

fn keys() -> [(&'static str, SimConfig); 4] {
    let default = latent();
    let mut held = latent();
    held.chart.lz_star = Some(0.3);
    let mut linked = latent();
    linked.links.momenta = engine::contract::links::at_defaults("tanh_q");
    // `β` along `v`, and a window past its first period.
    let mut past = latent();
    past.plane.q2 = [0.0, 1.3, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    past.chart.window.centre[1] += 7.0;
    [
        ("default", default),
        ("L_z held", held),
        ("tanh_q", linked),
        ("past a period", past),
    ]
}

/// The largest component of `r` and `p` by which two starts differ.
fn apart(a: &Ic<f64>, b: &Ic<f64>) -> f64 {
    let of = |ic: &Ic<f64>| [ic.r, ic.p].concat().concat();
    of(a)
        .iter()
        .zip(&of(b))
        .fold(0.0, |m, (x, y)| f64::max(m, (x - y).abs()))
}

/// The chart as the traces take it, given the field's own and the pixel.
type Taken = fn(&Held, [f64; 2]) -> Box<dyn Decode>;

/// A decode under neither the hold nor the links.
struct Bare(Latent<f32>);

impl Decode for Bare {
    fn decode(&self, uv: [f64; 2], key: &SimConfig) -> Result<DecodeOut<f64>, FieldError> {
        decode_only::<_, Defaults>(&self.0, uv, key).map_err(|e| FieldError::Decode(e.0))
    }
}

fn plane(chart: &Held) -> Latent<f32> {
    match chart {
        Held::Latent(c) => *c,
        _ => panic!("not the latent chart"),
    }
}

fn check_field_decode(taken: Taken) {
    for (name, sim) in keys() {
        let field = Marcher::new(&sim, [4, 4], false).expect("a field");
        let mut moved = 0.0f64;
        for i in 0..16 {
            let uv = field.uv(i);
            let want = field.decoded(i).expect("the field's decode").ic;
            let t = traces(
                &OnHost,
                (&*taken(field.chart(), uv), uv),
                &sim,
                Mode::MatchIntegrator,
                MARKS,
                &|| false,
            )
            .expect("the traces")
            .expect("not stopped");
            assert_eq!(
                t.f64.ic, want,
                "{name}: the traces start from another system than the pixel's"
            );
            assert_eq!(t.f32.ic, widened(&narrow(&want)), "{name}");
            let bare = Bare(plane(field.chart()))
                .decode(uv, &sim)
                .expect("a decode")
                .ic;
            moved = moved.max(apart(&want, &bare));
        }
        println!("{name}: the bare decode is up to {moved:.3e} off");
        match name {
            "default" => assert_eq!(moved, 0.0),
            "past a period" => assert!(moved > 0.0, "the repeat moves no bit"),
            _ => assert!(moved > 1e-3, "{name} moves no start"),
        }
    }
}

fn widened(ic: &Ic<f32>) -> Ic<f64> {
    Ic {
        m: ic.m.map(f64::from),
        r: ic.r.map(|v| v.map(f64::from)),
        p: ic.p.map(|v| v.map(f64::from)),
    }
}

#[test]
fn inspector_traces_field_decode() {
    check_field_decode(|c, _| Box::new(*c));
}

#[cfg(feature = "controls")]
mod bare_decode {
    use super::*;
    negative_control!(
        inspector_traces_field_decode,
        "a decode that reads neither the hold nor the links",
        expected = "L_z held: the traces start from another system",
        check_field_decode(|c, _| Box::new(Bare(plane(c))))
    );
}

#[cfg(feature = "controls")]
mod unreduced {
    use super::*;

    /// The field's chart at its own point, whatever point it is given.
    struct At(Held, [f64; 2]);

    impl Decode for At {
        fn decode(&self, _: [f64; 2], key: &SimConfig) -> Result<DecodeOut<f64>, FieldError> {
            self.0.decode(self.1, key)
        }
    }

    negative_control!(
        inspector_traces_field_decode,
        "the decode at the unreduced point",
        expected = "past a period: the traces start from another system",
        check_field_decode(|c, uv| Box::new(At(*c, uv)))
    );
}

/// `heard` is whether the stop is ever set.
fn check_stop(heard: bool) {
    let sim = key(1.0);
    for mode in [Mode::MatchIntegrator, Mode::AdaptiveRk45(TOLERANCES)] {
        let asked = AtomicU32::new(0);
        let ask = |limit: u32| asked.fetch_add(1, Ordering::Relaxed) >= limit;
        let at = Start::State(inspect(&sim, PARTS, mode).f64.ic);
        run_f32(&OnHost, &sim, &at, false, &|| ask(u32::MAX))
            .expect("a run")
            .expect("not stopped");
        let single = asked.swap(0, Ordering::Relaxed);
        let limit = if heard { single + 2 } else { u32::MAX };
        let t = traces(&OnHost, (&Wide(chart()), PARTS), &sim, mode, MARKS, &|| {
            ask(limit)
        })
        .expect("the traces");
        assert!(asked.into_inner() > single, "the f64 trace never asked");
        assert!(t.is_none(), "{mode:?}: the f64 trace ran on past the stop");
    }
}

#[test]
fn inspector_traces_stop() {
    check_stop(true);
}

negative_control!(
    inspector_traces_stop,
    "a stop never set",
    expected = "ran on past the stop",
    check_stop(false)
);

fn check_reversed(marks: (f64, f64)) {
    let sim = key(50.0);
    let stop = || false;
    let t = traces(
        &OnHost,
        (&Wide(chart()), PARTS),
        &sim,
        Mode::MatchIntegrator,
        marks,
        &stop,
    )
    .expect("the traces")
    .expect("not stopped");
    assert!(t.pair.faithful_until.is_some() && t.pair.parted_at.is_some());
    assert_eq!(t.growth, None, "a rate between marks the other way round");
}

#[test]
fn inspector_growth_marks_reversed() {
    check_reversed((PARTED, FAITHFUL));
}

negative_control!(
    inspector_growth_marks_reversed,
    "the marks in order",
    expected = "a rate between marks the other way round",
    check_reversed(MARKS)
);

type Named = (Regularisation, Stepper, engine::field::occupant::Bound);

fn occupants() -> [Named; 3] {
    [
        (
            Regularisation::None,
            Stepper::Kdk,
            bound::<Composed<Kdk, NoRegularisation>>(),
        ),
        (
            Regularisation::LogH,
            Stepper::Rk4,
            bound::<Composed<Rk4, LogH<FieldLogH>>>(),
        ),
        (
            Regularisation::Heggie,
            Stepper::Rk4,
            bound::<Composed<Rk4, Heggie<FieldValues>>>(),
        ),
    ]
}

const TOLERANCES: Rk45Params = Rk45Params {
    rtol: 1e-12,
    atol: 1e-12,
    max_steps: 200_000,
};

/// A march's landings, `(r, p)`, the IC first. Don't compare with its `SimState`: that is the state's image through the
/// regularised coordinates, an ulp off the landing under logH.
struct Own(Vec<Phase>);

type Phase = ([[f64; 2]; 3], [[f64; 2]; 3]);

impl Walk for Own {
    fn at(&mut self, state: &State<f64>, boundary: Option<(u32, f64)>) {
        if boundary.is_some() {
            self.0.push((state.r, state.p));
        }
    }

    fn stop(&self) -> bool {
        false
    }
}

fn last(run: &Run) -> Landing {
    *run.landings.last().expect("a landing")
}

fn check_match(always_default: bool) {
    for delta_sync in [0.125, 0.25] {
        let mut ends = Vec::new();
        for (regularisation, stepper, named) in occupants() {
            let sim = SimConfig {
                integrator: Integrator {
                    regularisation,
                    stepper,
                },
                horizon: Horizon {
                    delta_sync,
                    ..Horizon::at(1.0)
                },
                ..key(1.0)
            };
            let mut t = inspect(&sim, BURRAU, Mode::MatchIntegrator);
            if always_default {
                let default = SimConfig {
                    integrator: Integrator::default(),
                    ..sim.clone()
                };
                t.f64 = inspect(&default, BURRAU, Mode::MatchIntegrator).f64;
            }
            let mut own = Own(vec![(t.f64.ic.r, t.f64.ic.p)]);
            (named.march64)(&t.f64.ic, &march_key(&sim).expect("a key"), &mut own);
            assert_eq!(
                t.f64
                    .landings
                    .iter()
                    .map(|l| (l.r, l.p))
                    .collect::<Vec<_>>(),
                own.0,
                "the f64 trace is not {regularisation:?} × {stepper:?}'s"
            );
            let lane = run_f32(&OnHost, &sim, &Start::State(t.f64.ic), false, &|| false)
                .expect("a run")
                .expect("not stopped");
            assert_eq!(t.f32, lane);
            assert_eq!(f64::from(last(&t.f32).k) * delta_sync, 1.0);
            let rk = inspect(&sim, BURRAU, Mode::AdaptiveRk45(TOLERANCES));
            assert_eq!(rk.reference, Some(Rk45End::Reached));
            assert_eq!(rk.f32, t.f32, "the mode moved the f32 trace");
            println!(
                "{regularisation:?} × {stepper:?}, Δ_sync {delta_sync}: separation at T = 1 from the f32 trace {:.3e}, \
                 of the f32 trace from RK45 {:.3e}",
                t.separation.last().expect("a landing").1,
                rk.separation.last().expect("a landing").1
            );
            ends.push(last(&t.f64).r);
            ends.push(last(&t.f32).r);
            ends.push(last(&rk.f64).r);
        }
        // RK45's own trace is one whatever the occupant; every other end is its occupant's alone.
        assert_eq!(ends[2], ends[5]);
        assert_eq!(ends[2], ends[8]);
        let mut own = vec![ends[2]];
        own.extend([0, 1, 3, 4, 6, 7].map(|i| ends[i]));
        for i in 0..own.len() {
            for j in 0..i {
                assert_ne!(own[i], own[j], "two occupants give one trace");
            }
        }
    }
}

#[test]
fn inspector_match_integrator() {
    check_match(false);
}

negative_control!(
    inspector_match_integrator,
    "the f64 trace always marched by the default occupant",
    expected = "the f64 trace is not",
    check_match(true)
);

/// How a trace is dispatched.
#[derive(Clone, Copy, Debug)]
enum Dispatched {
    /// As shipped.
    Shipped,
    /// A control's: in chunks of this many intervals and no work bound a landing could meet.
    #[cfg_attr(not(feature = "controls"), allow(dead_code))]
    Intervals(u32),
}

/// The host's lanes counting the dispatches, one more than the marks handed over.
struct Counted {
    how: Dispatched,
    dispatches: AtomicU32,
}

impl Rounds for Counted {
    fn rounds(
        &self,
        key: &MarchKey,
        integrator: Integrator,
        slots: &Slots,
        each: &mut dyn FnMut(&[u32]) -> bool,
    ) -> Result<Option<Left>, String> {
        self.dispatches.store(1, Ordering::Relaxed);
        let mut counted = |marks: &[u32]| {
            self.dispatches.fetch_add(1, Ordering::Relaxed);
            each(marks)
        };
        match self.how {
            Dispatched::Shipped => OnHost.rounds(key, integrator, slots, &mut counted),
            Dispatched::Intervals(n) => {
                let lane = plain_lane(integrator).expect("a lane");
                let u = survey_uniforms(key, slots.len() as u32)
                    .expect("uniforms")
                    .chunked(n, u32::MAX)
                    .marching_words(true);
                let (b, _) = cpu_rounds(lane, &u, &key.loop_values.thresholds, slots, |_, b| {
                    counted(&b.marks)
                });
                Ok(Some(Left {
                    states: b.states,
                    marks: b.marks,
                }))
            }
        }
    }

    fn on_gpu(&self) -> bool {
        false
    }
}

/// The figure-eight's trace to `T = 200` and its dispatches.
fn long_trace(sim: &SimConfig, how: Dispatched) -> (Run, u32) {
    let rounds = Counted {
        how,
        dispatches: AtomicU32::new(0),
    };
    let start = Start::State(validation::drift::figure_eight().ic);
    let run = run_f32(&rounds, sim, &start, false, &|| false)
        .expect("a run")
        .expect("not stopped");
    (run, rounds.dispatches.into_inner())
}

/// The same march's stops under `chunk`.
struct Stops(Chunk);

impl Rounds for Stops {
    fn rounds(
        &self,
        key: &MarchKey,
        integrator: Integrator,
        slots: &Slots,
        each: &mut dyn FnMut(&[u32]) -> bool,
    ) -> Result<Option<Left>, String> {
        let lane = plain_lane(integrator).expect("a lane");
        let u = self
            .0
            .applied_to(
                survey_uniforms(key, slots.len() as u32).expect("uniforms"),
                integrator,
            )
            .marching_words(true);
        let (b, _) = cpu_rounds(lane, &u, &key.loop_values.thresholds, slots, |_, b| {
            each(&b.marks)
        });
        Ok(Some(Left {
            states: b.states,
            marks: b.marks,
        }))
    }

    fn on_gpu(&self) -> bool {
        false
    }
}

/// `nudged` is whether the bounded marches start one ulp away.
fn check_chunked(how: Dispatched, nudged: bool) {
    let sim = key(200.0);
    let landings = 1600;
    let (trace, dispatches) = long_trace(&sim, how);
    println!(
        "T = 200, {how:?}: {} landings in {dispatches} dispatches",
        trace.landings.len() - 1
    );
    assert_eq!(
        dispatches, landings,
        "the trace is not one dispatch a landing"
    );
    let ks: Vec<u32> = trace.landings.iter().map(|l| l.k).collect();
    assert_eq!(ks, (0..=landings).collect::<Vec<_>>());
    let start = Start::State(validation::drift::figure_eight().ic);
    for chunk in [Chunk::MARCH, Chunk::work(8000).expect("a bound")] {
        let stops = run_f32(&Stops(chunk), &sim, &start, nudged, &|| false)
            .expect("a run")
            .expect("not stopped");
        println!("{chunk:?}: {} stops", stops.landings.len() - 1);
        assert!(stops.landings.len() > 3);
        if chunk != Chunk::MARCH {
            assert!(stops
                .landings
                .windows(2)
                .all(|w| w[1].k - w[0].k < landings / 2));
        }
        for l in &stops.landings {
            assert_eq!(
                *l, trace.landings[l.k as usize],
                "the series depends on the chunk"
            );
        }
        assert_eq!(
            (stops.state, stops.detail, stops.t_end),
            (trace.state, trace.detail, trace.t_end)
        );
    }
}

#[test]
fn trace_chunked() {
    check_chunked(Dispatched::Shipped, false);
}

#[cfg(feature = "controls")]
mod one_dispatch {
    use super::*;
    negative_control!(
        trace_chunked,
        "the trace dispatched once, to the horizon",
        expected = "the trace is not one dispatch a landing",
        check_chunked(Dispatched::Intervals(u32::MAX), false)
    );
}

#[cfg(feature = "controls")]
mod split_in_two {
    use super::*;
    negative_control!(
        trace_chunked,
        "the trace split in two",
        expected = "the trace is not one dispatch a landing",
        check_chunked(Dispatched::Intervals(800), false)
    );
}

#[cfg(feature = "controls")]
mod another_march {
    use super::*;
    negative_control!(
        trace_chunked,
        "the bounded marches started one ulp away",
        expected = "the series depends on the chunk",
        check_chunked(Dispatched::Shipped, true)
    );
}

/// Every component of `r` and `p` moves up by one normal f32, a zero and a subnormal to the least normal one, so a
/// device that flushes subnormals sees every component move.
fn check_nudge(nudge: fn(&Ic<f32>) -> Ic<f32>) {
    let least = f32::MIN_POSITIVE;
    let ic = Ic {
        m: [0.25f32, 0.25, 0.5],
        r: [[1.0, -f32::from_bits(1)], [0.0, -0.0], [least, -least]],
        p: [[0.0; 2], [least / 2.0, -least / 2.0], [1.5e-3, -7.25]],
    };
    let flushed = |x: f32| if x.is_subnormal() { 0.0 } else { x };
    let up = nudge(&ic);
    assert_eq!(up.m, ic.m);
    for (a, b) in
        ic.r.iter()
            .chain(&ic.p)
            .flatten()
            .zip(up.r.iter().chain(&up.p).flatten())
    {
        assert!(
            flushed(*b) > flushed(*a),
            "{a:e} is not nudged where subnormals are flushed: {b:e}"
        );
        if a.abs() > 2.0 * least {
            assert_eq!(*b, a.next_up());
        }
    }
}

#[test]
fn trace_nudge_survives_flushing() {
    check_nudge(engine::inspector::gpu_trace::nudge32);
}

negative_control!(
    trace_nudge_survives_flushing,
    "the nudge by next_up alone, which takes a zero to a subnormal",
    expected = "is not nudged where subnormals are flushed",
    check_nudge(|ic| Ic {
        m: ic.m,
        r: ic.r.map(|v| v.map(f32::next_up)),
        p: ic.p.map(|v| v.map(f32::next_up)),
    })
);
