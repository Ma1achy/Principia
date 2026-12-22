//! The shape-divergence comparison: four runs of one IC, the f32 two through the survey's own lane in chunks of one
//! interval (here its lanes on the host, as no GPU kernel is built for these tests), the f64 two by `computeIC`'s
//! march (honesty_precision §3; trajectory_viewing §5).
//!
//! Pass criteria, written before the first run:
//! - **Where it runs** (`shape_divergence_overlay_hosts`): the Inspector and a pinned or kept trajectory run it, the
//!   Trajectory panel following the cursor does not. Control: a policy that runs it on hover.
//! - **One request, both f32 runs** (`shape_divergence_overlay_dispatch`): one request to the service dispatches one job
//!   and delivers a comparison holding the f32 run and its nudged twin, each starting from the f32 IC (the nudged one
//!   differing from it in every component of `r` and `p` by one ulp, a zero to the least normal f32), and the two f64 runs. Control: the nudged
//!   twin read from the un-nudged run.
//! - **The trace is the survey's march** (`shape_divergence_overlay_is_the_survey`): the f32 run's fate and `t_end` are
//!   those of the survey's own march of the same narrowed IC in its default chunk, bit for bit. Control: the f32 run
//!   nudged, compared against the un-nudged survey march, which must differ somewhere on a chaotic IC.
//! - **A stopped run stops** (`shape_divergence_overlay_stops`): an f64 run whose `stop` already says stop gives
//!   nothing, rather than marching its fate to the horizon. Control: a `stop` that never says stop.
//! - **The comparison's times are the runs' grid** (`shape_divergence_overlay_grid`): under a sim key whose `Δ_sync` is
//!   not the default (1/16), every run's last landing reads at a time within one `Δ_sync` before its `t_end`. Control:
//!   the same runs compared on the compiled-in default grid, 1/8.
//! - **The fates read on that grid** (`shape_divergence_overlay_grid_fates`): the same runs, the f32 run made the f64
//!   one with its shape flipped from landing 300 on (`t` 18.75 on the grid, before the runs settle at 20), read
//!   "agree after parting". Control: compared on the default grid, where landing 300 is at 37.5, past the end.
//! - **A fate past the comparison is not "settled"** (`shape_divergence_overlay_fates_unseen`): the same runs, the f32
//!   run made the f64 one ended at `t = 5` (its landings to 5, the same class), the f64 run ending at 20 and no parting
//!   before 5, read "agree, but one run ended first", not "settled". Control: the f32 run ended within one `Δ_sync` of
//!   the f64 run's end, which reads "settled".
//! - **A periodic IC coincides** (`shape_divergence_overlay_periodic`): the figure-eight (Chenciner & Montgomery,
//!   Simó's digits, in its interior labelling, its velocities divided by `√(GM)` as the masses are made ratios), injected
//!   directly, marched to `T = 16`, past one period `T₈·√3·λ^{3/2}` (`λ` the scale `C` gives it): the f64 run is the
//!   figure-eight, every body at the landing nearest one period within `v_max·|t − period| + 10⁻³` of its start; the f32–f64 chord stays at most [`FAITHFUL`]
//!   (10⁻³) at every landing both reach, so "faithful until" reads none; and in real space every body's `|r₃₂ − r₆₄|`
//!   over the configuration's extent stays at most 10⁻³. At least 50 landings are compared. Control: the f32 run started
//!   from the figure-eight with body 0 moved by 10⁻², which must fail.

use std::sync::Arc;
use std::time::{Duration, Instant};

use engine::contract::sim_config::{Horizon, SimConfig, Window};
use engine::first_slice::{narrow, uniforms_for, Quad};
use engine::flat_grid::{cpu_rounds, survey_uniforms, Chunk, Slots};
use engine::inspector::gpu_trace::{
    self, compare, run_f32, run_f64, runs_for, Host, OnHost, Run, Start, TraceKey, TraceService,
    FAITHFUL, PARTED,
};
use engine::inspector::ic_edit::PlainIc;
use engine::inspector::readouts::as_built;
use engine::precision::built_ic;
use engine::variants::plain_lane;
use kernel::chart::Latent;
use kernel::decode::Ic;
use kernel::payload::{sd_detail, sd_state, tm_t_end_step};
use kernel::stage::survey::load_state;
use validation::negative_control;

/// `a.max(b)`, refusing a NaN `b`, which `f64::max` would drop silently.
fn finite_max(a: f64, b: f64) -> f64 {
    assert!(!b.is_nan(), "a NaN measurement");
    a.max(b)
}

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

/// The figure-eight's period in the sim's time for its built state `ic`: `T₈·√(GM)·λ^{3/2}`, the masses made ratios of
/// `M = 3` with `G = 1` and `C` scaling lengths by `λ` (dd_validation_orbits §2, "The recorded rescale").
fn period(ic: &Ic<f64>) -> f64 {
    let f = ledger::fixtures::figure_eight();
    let built = libm::hypot(ic.r[0][0] - ic.r[2][0], ic.r[0][1] - ic.r[2][1]);
    let lambda = built / (2.0 * libm::hypot(f.x1[0], f.x1[1]));
    f.period * libm::sqrt(3.0) * lambda * libm::sqrt(lambda)
}

/// The figure-eight, interior labelling (`validation::ground_truth::tiers::figure_eight`), as built and injected.
fn figure_eight(moved: f64) -> Ic<f64> {
    let f = ledger::fixtures::figure_eight();
    let [x, y] = f.x1;
    // `PlainIc` reads masses as ratios and keeps `v`, so the published velocities are divided by `√(GM)`.
    let root = libm::sqrt(3.0);
    let v3 = f.v3.map(|v| v / root);
    let v1 = [-v3[0] / 2.0, -v3[1] / 2.0];
    let ic = PlainIc {
        m: [1.0; 3],
        r: [[x + moved, y], [0.0, 0.0], [-x, -y]],
        v: [v1, v3, v1],
    };
    built_ic(&as_built(&ic).expect("a state"))
}

/// A chaotic latent point: the default chart's centre.
const CHAOTIC: [f64; 8] = [0.4, -0.3, 0.8, 0.1, -0.6, 0.2, 0.3, -0.2];

fn check_hosts(policy: fn(Host) -> bool) {
    assert!(policy(Host::Inspector), "the Inspector does not run it");
    assert!(policy(Host::Pinned), "a pinned trajectory does not run it");
    assert!(
        !policy(Host::Following),
        "the panel runs it while following the cursor"
    );
}

#[test]
fn shape_divergence_overlay_hosts() {
    check_hosts(runs_for);
}

negative_control!(
    shape_divergence_overlay_hosts,
    "a policy that runs it on hover",
    expected = "while following the cursor",
    check_hosts(|_| true)
);

/// One request's comparison; its nudged f32 run read from the un-nudged one where `twin_unnudged`.
fn check_dispatch(twin_unnudged: bool) {
    let service = TraceService::spawn(Arc::new(OnHost));
    let sim = key(2.0);
    let start = Start::Latent(CHAOTIC);
    service.request(TraceKey {
        sim: sim.clone(),
        start,
        marks: (FAITHFUL, PARTED),
    });
    let until = Instant::now() + Duration::from_secs(600);
    let delivered = loop {
        if let Some(d) = service.take() {
            break d;
        }
        assert!(Instant::now() < until, "no comparison in 600 s");
        std::thread::sleep(Duration::from_millis(20));
    };
    let c = delivered.result.expect("a comparison");
    assert!(!c.on_gpu);
    let (ic64, _) = start.decoded(&sim).expect("a decode");
    let ic32 = narrow(&ic64);
    let widen = |x: f32| f64::from(x);
    assert_eq!(c.f32.ic.r, ic32.r.map(|v| v.map(widen)));
    assert_eq!(c.f32.ic.p, ic32.p.map(|v| v.map(widen)));
    let twin = if twin_unnudged { &c.f32 } else { &c.f32_nudged };
    for (a, b) in c
        .f32
        .ic
        .r
        .iter()
        .chain(&c.f32.ic.p)
        .flatten()
        .zip(twin.ic.r.iter().chain(&twin.ic.p).flatten())
    {
        assert_eq!(
            *b as f32,
            if *a == 0.0 {
                f32::MIN_POSITIVE
            } else {
                (*a as f32).next_up()
            },
            "a component not nudged by one ulp"
        );
    }
    assert_eq!(c.f64.ic, ic64);
    assert!(c.f32.landings.len() > 1 && c.f64.landings.len() > 1);
    assert_eq!(c.f32_f64.chords.first().map(|c| c.0), Some(0));
}

#[test]
fn shape_divergence_overlay_dispatch() {
    check_dispatch(false);
}

negative_control!(
    shape_divergence_overlay_dispatch,
    "the nudged twin read from the un-nudged f32 run",
    expected = "not nudged by one ulp",
    check_dispatch(true)
);

/// The f32 run (nudged where `nudged`) against the survey's own march of the un-nudged narrowed IC in its default chunk.
fn check_is_the_survey(nudged: bool) {
    let sim = key(5.0);
    let start = Start::Latent(CHAOTIC);
    let run: Run = run_f32(&OnHost, &sim, &start, nudged, &|| false)
        .expect("a run")
        .expect("not stopped");
    let (ic64, degenerate) = start.decoded(&sim).expect("a decode");
    let key = uniforms_for(&sim).expect("a key");
    let mut slots = Slots::with_capacity(1);
    slots.push(
        &narrow(&ic64),
        degenerate,
        key.radius,
        key.loop_values.horizon_steps,
    );
    let lane = plain_lane(sim.integrator).expect("a lane");
    let u = Chunk::MARCH
        .applied_to(survey_uniforms(&key, 1).expect("uniforms"), sim.integrator)
        .marching_words(true);
    let (b, _) = cpu_rounds(lane, &u, &key.loop_values.thresholds, &slots, |_, _| true);
    let s = load_state(&b.states, 0);
    let t_end = f64::from(tm_t_end_step(s.times)) * f64::from(key.loop_values.dt_macro);
    let last = run.landings.last().expect("a landing");
    println!(
        "f32 run: state {} detail {} t_end {} landings {}; survey: state {} detail {} t_end {t_end}",
        run.state,
        run.detail,
        run.t_end,
        last.k,
        sd_state(s.packed_a),
        sd_detail(s.packed_a)
    );
    assert_eq!(
        (run.state, run.detail, run.t_end.to_bits()),
        (sd_state(s.packed_a), sd_detail(s.packed_a), t_end.to_bits()),
        "the trace is not the survey's march"
    );
    let end = kernel::stage::survey::load_mark(&b.marks, 0);
    assert_eq!(
        last.r,
        end.mark.r.map(|v| v.map(f64::from)),
        "the trace is not the survey's march"
    );
}

#[test]
fn shape_divergence_overlay_is_the_survey() {
    check_is_the_survey(false);
}

negative_control!(
    shape_divergence_overlay_is_the_survey,
    "the f32 run nudged against the un-nudged survey march",
    expected = "the trace is not the survey's march",
    check_is_the_survey(true)
);

/// The sync grid the grid check marches on: not the default, and finer, so a comparison on the default reads every
/// landing at twice its time.
const GRID: f64 = 0.0625;

/// The comparison of `CHAOTIC` under a sim key on [`GRID`], to `T = 20`, or the same runs compared on the compiled-in
/// default grid.
fn on_grid(default_grid: bool) -> gpu_trace::Comparison {
    let sim = SimConfig {
        horizon: Horizon {
            delta_sync: GRID,
            ..Horizon::at(20.0)
        },
        ..key(20.0)
    };
    let c = compare(
        &OnHost,
        &sim,
        &Start::Latent(CHAOTIC),
        (FAITHFUL, PARTED),
        &|| false,
    )
    .expect("a comparison")
    .expect("not stopped");
    if !default_grid {
        return c;
    }
    let runs = [
        c.f32.clone(),
        c.f32_nudged.clone(),
        c.f64.clone(),
        c.f64_nudged.clone(),
    ];
    gpu_trace::Comparison::of(
        runs,
        c.on_gpu,
        kernel::regularisation::sync::delta_sync::<f64>(),
        (FAITHFUL, PARTED),
    )
}

fn check_grid(default_grid: bool) {
    let c = on_grid(default_grid);
    for run in [&c.f32, &c.f32_nudged, &c.f64, &c.f64_nudged] {
        let last = run.landings.last().expect("a landing").k;
        let t = c.time(last);
        println!("last landing {last} at t {t}; t_end {}", run.t_end);
        assert!(
            t <= run.t_end + 1e-9 && run.t_end < t + GRID + 1e-9,
            "a landing's time is not when the run reached it: landing {last} at {t}, t_end {}",
            run.t_end
        );
    }
}

#[test]
fn shape_divergence_overlay_grid() {
    check_grid(false);
}

negative_control!(
    shape_divergence_overlay_grid,
    "the same runs compared on the compiled-in default grid",
    expected = "a landing's time is not when the run reached it",
    check_grid(true)
);

/// The landing the f32 run is made to part at in the fates check: before the runs settle at `T = 20` on [`GRID`]
/// (18.75), after it on the default grid (37.5).
const PARTS_AT: u32 = 300;

fn check_grid_fates(default_grid: bool) {
    let c = on_grid(default_grid);
    let mut f32 = c.f64.clone();
    for landing in f32.landings.iter_mut().filter(|l| l.k >= PARTS_AT) {
        landing.n = landing.n.map(|x| -x);
    }
    let c = gpu_trace::Comparison::of(
        [
            f32,
            c.f32_nudged.clone(),
            c.f64.clone(),
            c.f64_nudged.clone(),
        ],
        c.on_gpu,
        c.quantum,
        (FAITHFUL, PARTED),
    );
    let settled = c.f32.t_end.min(c.f64.t_end);
    println!(
        "fates {:?}; f32–f64 parted at {:?}; settled {settled}",
        c.fates(),
        c.f32_f64.parted_at
    );
    assert_eq!(
        c.f32_f64.parted_at,
        Some(PARTS_AT),
        "the made-up parting is not where it was put"
    );
    assert_eq!(
        c.fates(),
        gpu_trace::Fates::AgreeAfterParting,
        "the fates do not read on the runs' grid"
    );
}

#[test]
fn shape_divergence_overlay_grid_fates() {
    check_grid_fates(false);
}

negative_control!(
    shape_divergence_overlay_grid_fates,
    "the same runs compared on the compiled-in default grid",
    expected = "the fates do not read on the runs' grid",
    check_grid_fates(true)
);

fn check_fates_unseen(f32_end: f64) {
    let c = on_grid(false);
    let mut f32 = c.f64.clone();
    f32.landings.retain(|l| c.time(l.k) <= f32_end);
    f32.t_end = f32_end;
    let c = gpu_trace::Comparison::of(
        [
            f32,
            c.f32_nudged.clone(),
            c.f64.clone(),
            c.f64_nudged.clone(),
        ],
        c.on_gpu,
        c.quantum,
        (FAITHFUL, PARTED),
    );
    println!(
        "t_end f32 {} f64 {}; parted at {:?}; fates {:?}",
        c.f32.t_end,
        c.f64.t_end,
        c.f32_f64.parted_at,
        c.fates()
    );
    assert!(c.agree() && c.f32_f64.parted_at.is_none());
    assert_eq!(
        c.fates(),
        gpu_trace::Fates::AgreeUnseen,
        "a fate past the comparison reads settled"
    );
}

#[test]
fn shape_divergence_overlay_fates_unseen() {
    check_fates_unseen(5.0);
}

negative_control!(
    shape_divergence_overlay_fates_unseen,
    "the f32 run ended within one Δ_sync of the f64 run",
    expected = "a fate past the comparison reads settled",
    check_fates_unseen(20.0 - GRID / 2.0)
);

fn check_periodic(moved: f64) {
    let sim = key(16.0);
    let comparison = compare(
        &OnHost,
        &sim,
        &Start::State(figure_eight(0.0)),
        (FAITHFUL, PARTED),
        &|| false,
    )
    .expect("a comparison")
    .expect("not stopped");
    let f32 = if moved == 0.0 {
        comparison.f32.clone()
    } else {
        run_f32(
            &OnHost,
            &sim,
            &Start::State(figure_eight(moved)),
            false,
            &|| false,
        )
        .expect("a run")
        .expect("not stopped")
    };
    let pair = gpu_trace::Pair::of(&f32, &comparison.f64, FAITHFUL, PARTED);
    assert!(
        pair.chords.len() >= 50,
        "{} landings compared",
        pair.chords.len()
    );
    let worst = pair.chords.iter().map(|c| c.1).fold(0.0, finite_max);
    let mut real = 0.0f64;
    for a in &f32.landings {
        let Some(b) = comparison.f64.landings.iter().find(|b| b.k == a.k) else {
            continue;
        };
        let extent = (0..3)
            .map(|i| libm::hypot(b.r[i][0], b.r[i][1]))
            .fold(0.0, finite_max);
        for i in 0..3 {
            real = finite_max(
                real,
                libm::hypot(a.r[i][0] - b.r[i][0], a.r[i][1] - b.r[i][1]) / extent,
            );
        }
    }
    println!(
        "figure-eight to T = 16: {} landings; worst chord {worst:.3e}; worst real-space gap / extent {real:.3e}; \
         faithful until {:?}; f32 {} {} t_end {}, f64 {} {} t_end {}",
        pair.chords.len(),
        pair.faithful_until,
        f32.state,
        f32.detail,
        f32.t_end,
        comparison.f64.state,
        comparison.f64.detail,
        comparison.f64.t_end
    );
    let ic = &comparison.f64.ic;
    let period = period(ic);
    let speed = (0..3)
        .map(|i| libm::hypot(ic.p[i][0], ic.p[i][1]) / ic.m[i])
        .fold(0.0, finite_max);
    let near = comparison
        .f64
        .landings
        .iter()
        .min_by(|a, b| {
            let gap = |l: &gpu_trace::Landing| (comparison.time(l.k) - period).abs();
            gap(a).total_cmp(&gap(b))
        })
        .expect("a landing");
    let dt = (comparison.time(near.k) - period).abs();
    let closure = (0..3)
        .map(|i| libm::hypot(near.r[i][0] - ic.r[i][0], near.r[i][1] - ic.r[i][1]))
        .fold(0.0, finite_max);
    println!(
        "f64 closure at the landing {dt:.3e} from one period {period:.6}: {closure:.3e}, bound {:.3e}",
        speed * dt + 1e-3
    );
    assert!(
        closure <= speed * dt + 1e-3,
        "the f64 run is not the figure-eight: {closure:.3e} from its start after one period"
    );
    assert!(
        worst <= FAITHFUL,
        "the curves part on the sphere: {worst:.3e}"
    );
    assert!(real <= 1e-3, "the curves part in real space: {real:.3e}");
}

#[test]
fn shape_divergence_overlay_periodic() {
    check_periodic(0.0);
}

negative_control!(
    shape_divergence_overlay_periodic,
    "the f32 run started with body 0 moved by 1e-2",
    expected = "the curves part",
    check_periodic(1e-2)
);

fn check_stops(stop: fn() -> bool) {
    let run = run_f64(&key(5.0), &Start::Latent(CHAOTIC), false, &stop).expect("a run");
    assert!(run.is_none(), "the f64 run did not stop");
}

#[test]
fn shape_divergence_overlay_stops() {
    check_stops(|| true);
}

negative_control!(
    shape_divergence_overlay_stops,
    "a stop that never says stop",
    expected = "did not stop",
    check_stops(|| false)
);
