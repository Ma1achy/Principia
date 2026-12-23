//! One start's f64 march a few landings at a time (`engine::hover::stepped`): what Listen hears and draws.
//!
//! Pass criteria, fixed before the first run. The starts are the figure-eight and Burrau's (masses 3:4:5 at rest); the
//! pairs none × RK4, logH × RK4 and Heggie × RK4.
//! - **Cut anywhere, one march** (`stepped_run_cut`): taken 1 and 7 landings at a time, a march gives the samples, the
//!   line's vertices and the ending it gives in one go, bit for bit. Control: against the march of a start one ulp away.
//! - **The hover line's march** (`stepped_run_is_the_line`): its vertices are `hover::run`'s, bit for bit, whole and under
//!   a budget. Control: a budget one landing longer.
//! - **Running on is the same run** (`stepped_run_goes_on`): the march to `T = 40` begins with the march to `T = 20`, bit
//!   for bit, in its samples (the shorter one's last is a sample of the longer, or falls between two) and its vertices.
//!   Control: the longer march of a start one ulp away.
//! - **Past the map's horizon** (`stepped_run_past_the_map`): the march of a key with the horizon 20 sent to 60 is the
//!   march of the key with the horizon 60, bit for bit, its ending included; and it goes to 400, past what a map may,
//!   through every state the march to 60 goes through (`stepped_run_past_the_map_is_the_same_march`).
//!   Control: sent a landing short.
//! - **Its line is thinned to what shows** (`stepped_run_thinned_line`): of a run's line to t = 60, every point in the view
//!   is within `gap / 4` of a kept piece, no kept piece crosses the view more than that from the whole line, each
//!   boundary's mark is on the same point as before, and fewer than half the points are left. Control: thinned at eight
//!   times the gap.
//! - **It ends as the Inspector's does** (`stepped_run_ending`): the ending is the Inspector's march's `state` and
//!   `detail`, Burrau's a collision; a budget-cut march has none. Control: Burrau under a horizon short of the collision.
//! - **Its times are the steps' own** (`stepped_run_times`): with every step sampled, each sample's state is on the
//!   Inspector's path at a time within 10⁻⁵ of its own, and the times rise. Control: the times moved by a stored tick.

use engine::contract::sample::Start;
use engine::contract::sim_config::{
    Horizon, Integrator, Regularisation, SimConfig, Stepper, Window,
};
use engine::field::occupant::bind;
use engine::first_slice::Quad;
use engine::hover::stepped::{Marched64, SteppedRun};
use kernel::chart::Latent;
use kernel::decode::Ic;
use kernel::payload::{sd_detail, sd_state, STATE_COLLISION};
use validation::negative_control;

const PAIRS: [Regularisation; 3] = [
    Regularisation::None,
    Regularisation::LogH,
    Regularisation::Heggie,
];

fn sim(t: f64, regularisation: Regularisation) -> SimConfig {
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
        integrator: Integrator {
            regularisation,
            stepper: Stepper::Rk4,
        },
        ..quad.sim_key()
    }
}

fn eight() -> Ic<f64> {
    let s = 1.0 / libm::sqrt(3.0);
    let v = [-0.93240737 * s, -0.86473146 * s];
    let r = [-0.97000436, 0.24308753];
    let m = 1.0 / 3.0;
    Ic {
        m: [m; 3],
        r: [r, [-r[0], -r[1]], [0.0; 2]],
        p: [
            [-0.5 * m * v[0], -0.5 * m * v[1]],
            [-0.5 * m * v[0], -0.5 * m * v[1]],
            [m * v[0], m * v[1]],
        ],
    }
}

fn burrau() -> Ic<f64> {
    // 3:4:5 at (1, 3), (−2, −1), (1, −1), whose centre of mass is the origin.
    Ic {
        m: [3.0 / 12.0, 4.0 / 12.0, 5.0 / 12.0],
        r: [[1.0, 3.0], [-2.0, -1.0], [1.0, -1.0]],
        p: [[0.0; 2]; 3],
    }
}

#[cfg(feature = "controls")]
fn nudged(mut ic: Ic<f64>) -> Ic<f64> {
    ic.r[0][0] = ic.r[0][0].next_up();
    ic
}

fn go(ic: &Ic<f64>, sim: &SimConfig, budget: Option<u32>, by: u32, gap: f64) -> Marched64 {
    let mut march = SteppedRun::new(&Start::new(ic, None), sim, budget, gap).expect("a run");
    while !march.advance(by) {}
    march.finish()
}

fn check_cut(whole: &Marched64, cut: &Marched64) {
    assert!(whole.run.t.len() > 50, "too few samples to compare");
    assert!(whole == cut, "the cut march is not the whole one");
}

#[test]
fn stepped_run_cut() {
    for (ic, t) in [(eight(), 8.0), (burrau(), 60.0)] {
        for pair in PAIRS {
            let sim = sim(t, pair);
            let whole = go(&ic, &sim, None, u32::MAX, 0.01);
            for by in [1, 7] {
                check_cut(&whole, &go(&ic, &sim, None, by, 0.01));
            }
        }
    }
}

negative_control!(
    stepped_run_cut,
    "the march of a start one ulp away",
    expected = "is not the whole one",
    {
        let sim = sim(8.0, Regularisation::Heggie);
        let whole = go(&eight(), &sim, None, u32::MAX, 0.01);
        check_cut(&whole, &go(&nudged(eight()), &sim, None, 7, 0.01))
    }
);

fn check_line(ic: &Ic<f64>, sim: &SimConfig, budget: Option<u32>, line: Option<u32>) {
    let drawn = engine::hover::run(ic, None, sim, line, &|| false).expect("a line");
    assert!(
        go(ic, sim, budget, 5, 0.01).vertices == drawn.vertices,
        "the run's vertices are not the line's"
    );
}

#[test]
fn stepped_run_is_the_line() {
    for ic in [eight(), burrau()] {
        for pair in PAIRS {
            for budget in [None, Some(24)] {
                check_line(&ic, &sim(8.0, pair), budget, budget);
            }
        }
    }
}

negative_control!(
    stepped_run_is_the_line,
    "a line marched a landing further",
    expected = "are not the line's",
    check_line(
        &eight(),
        &sim(8.0, Regularisation::Heggie),
        Some(24),
        Some(25)
    )
);

fn check_goes_on(short: &Marched64, long: &Marched64) {
    // The shorter march's last sample is there whatever the gap, so the longer one need not have it.
    let n = short.run.t.len() - 1;
    assert!(n > 50 && long.run.t.len() > n && long.vertices.len() > short.vertices.len());
    let on = long.run.t[..n] == short.run.t[..n]
        && long.run.r[..n] == short.run.r[..n]
        && long.run.v[..n] == short.run.v[..n]
        && long.vertices[..short.vertices.len()] == short.vertices[..];
    assert!(on, "the longer march does not begin with the shorter one");
}

#[test]
fn stepped_run_goes_on() {
    for ic in [eight(), burrau()] {
        for pair in PAIRS {
            let to = |t| go(&ic, &sim(t, pair), None, u32::MAX, 0.01);
            check_goes_on(&to(20.0), &to(40.0));
        }
    }
}

negative_control!(
    stepped_run_goes_on,
    "the longer march of a start one ulp away",
    expected = "does not begin with the shorter one",
    {
        let to = |ic: Ic<f64>, t| go(&ic, &sim(t, Regularisation::Heggie), None, u32::MAX, 0.01);
        check_goes_on(&to(eight(), 20.0), &to(nudged(eight()), 40.0))
    }
);

fn check_ending(ic: &Ic<f64>, sim: &SimConfig, want: u32) {
    let marched = (bind(sim.integrator).expect("a pair").marched)(ic, None, sim).expect("a march");
    let word = marched.sim_state.packed_a;
    let ending = go(ic, sim, None, 11, 0.01).ending.map(|e| e.outcome());
    println!("ending {ending:?}");
    assert_eq!(
        ending,
        Some((sd_state(word), sd_detail(word))),
        "not the Inspector's ending"
    );
    assert_eq!(sd_state(word), want, "not the ending expected");
}

#[test]
fn stepped_run_ending() {
    check_ending(
        &burrau(),
        &sim(60.0, Regularisation::Heggie),
        STATE_COLLISION,
    );
    let cut = go(
        &burrau(),
        &sim(60.0, Regularisation::Heggie),
        Some(24),
        11,
        0.01,
    );
    assert_eq!(cut.ending, None, "a cut march decided something");
}

negative_control!(
    stepped_run_ending,
    "a horizon short of the collision",
    expected = "not the ending expected",
    check_ending(
        &burrau(),
        &sim(20.0, Regularisation::Heggie),
        STATE_COLLISION
    )
);

fn check_times(regularisation: Regularisation, off: f64) {
    let sim = sim(8.0, regularisation);
    let ic = eight();
    let marched = (bind(sim.integrator).expect("a pair").marched)(&ic, None, &sim).expect("a path");
    let run = go(&ic, &sim, None, u32::MAX, 0.0).run;
    let mut path = marched.path.iter().zip(&marched.times);
    let mut worst = 0.0_f64;
    for (t, r) in run.t.iter().zip(&run.r) {
        let (_, at) = path
            .find(|(s, _)| s.r == *r)
            .expect("the sample is on the Inspector's path");
        worst = worst.max((t + off - at).abs());
    }
    println!(
        "{regularisation:?}: {} samples, worst {worst:e}",
        run.t.len()
    );
    assert!(run.t.windows(2).all(|w| w[1] > w[0]), "a time falls back");
    assert!(worst < 1e-5, "a sample's time is {worst} off its step's");
}

#[test]
fn stepped_run_times() {
    for pair in PAIRS {
        check_times(pair, 0.0);
    }
}

negative_control!(
    stepped_run_times,
    "the times moved by a stored tick",
    expected = "off its step's",
    check_times(Regularisation::Heggie, 1e-3)
);

fn check_past(to: f64) {
    let start = Start::new(&eight(), None);
    let map = sim(20.0, Regularisation::Heggie);
    let mut sent = SteppedRun::to(&start, &map, to, None, 0.01).expect("a run");
    while !sent.advance(9) {}
    let whole = go(
        &eight(),
        &sim(60.0, Regularisation::Heggie),
        None,
        u32::MAX,
        0.01,
    );
    assert!(sent.finish() == whole, "not the march to its own horizon");
}

/// Fails unless every state `near` marched through is `far`'s, bit for bit.
fn check_same_march(near: &Marched64, far: &Marched64) {
    let n = near.vertices.len();
    assert!(n > 1000 && far.vertices.len() > n);
    assert!(
        near.vertices[..] == far.vertices[..n],
        "the longer march is another march"
    );
}

#[test]
fn stepped_run_past_the_map_is_the_same_march() {
    let map = sim(20.0, Regularisation::Heggie);
    let start = Start::new(&eight(), None);
    // The recorded times' tick is coarser over the landings to 400; the march is not.
    let run = |to| {
        let mut run = SteppedRun::to(&start, &map, to, None, 0.01).expect("a run");
        while !run.advance(u32::MAX) {}
        run.finish()
    };
    check_same_march(&run(60.0), &run(400.0));
}

negative_control!(
    stepped_run_past_the_map_is_the_same_march,
    "a start an ulp away",
    expected = "the longer march is another march",
    {
        let run = |ic: &Ic<f64>, t| go(ic, &sim(t, Regularisation::Heggie), None, u32::MAX, 0.01);
        check_same_march(&run(&eight(), 20.0), &run(&nudged(eight()), 60.0))
    }
);

#[test]
fn stepped_run_past_the_map() {
    check_past(60.0);
    let map = sim(20.0, Regularisation::Heggie);
    let start = Start::new(&eight(), None);
    let mut far = SteppedRun::to(&start, &map, 400.0, None, 0.01).expect("a run");
    while !far.advance(u32::MAX) {}
    let far = far.finish();
    assert_eq!(far.ending.map(|e| e.state), Some(1), "not bounded at 400");
    assert!((far.run.t_end() - 400.0).abs() < 1e-9);
}

negative_control!(
    stepped_run_past_the_map,
    "sent a landing short",
    expected = "not the march to its own horizon",
    check_past(60.0 - 0.125)
);

/// How far `p` is from the piece `a`–`b`.
fn off(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let long = d[0] * d[0] + d[1] * d[1];
    let along = ((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / long.max(f64::MIN_POSITIVE);
    let u = along.clamp(0.0, 1.0);
    f64::hypot(a[0] + u * d[0] - p[0], a[1] + u * d[1] - p[1])
}

fn check_thinned(by: f64) {
    use engine::hover::path::Drawing;
    let (gap, view) = (1.0 / 256.0, [-1.5, -1.5, 1.5, 1.5]);
    let mut sim = sim(20.0, Regularisation::Heggie);
    sim.plane.q1[0] = 1.0;
    sim.plane.q2[1] = 1.0;
    let start = Start::new(&eight(), None);
    let mut run = SteppedRun::to(&start, &sim, 60.0, None, 0.01).expect("a run");
    while !run.advance(u32::MAX) {}
    let vertices = run.finish().vertices;
    let chart = engine::hover::placer(&sim).expect("a chart");
    let mut drawing = Drawing::new(&chart, &vertices, None);
    while drawing.piece(&chart, &vertices, gap, view) {}
    let whole = drawing.out;
    let thin = whole.thinned(by * gap, view);
    let inside = |p: [f64; 2]| (0..2).all(|k| view[k] <= p[k] && p[k] <= view[k + 2]);
    let mut seen = 0;
    // Between two boundaries the kept points are a run of the whole line's.
    assert_eq!(whole.marks.len(), thin.marks.len());
    for (w, t) in whole.marks.windows(2).zip(thin.marks.windows(2)) {
        assert!(w[0].0 == t[0].0 && whole.points[w[0].1] == thin.points[t[0].1]);
        let all = &whole.points[w[0].1..=w[1].1];
        let kept: Vec<[f64; 2]> = thin.points[t[0].1..=t[1].1]
            .iter()
            .filter_map(|p| p.at)
            .collect();
        for p in all.iter().filter_map(|p| p.at).filter(|p| inside(*p)) {
            let far = kept
                .windows(2)
                .map(|k| off(p, k[0], k[1]))
                .fold(f64::INFINITY, f64::min);
            assert!(far <= gap / 4.0, "a point {far} off the thinned line");
            seen += 1;
        }
        let all: Vec<[f64; 2]> = all.iter().filter_map(|p| p.at).collect();
        for k in kept.windows(2) {
            let mid = [(k[0][0] + k[1][0]) / 2.0, (k[0][1] + k[1][1]) / 2.0];
            if inside(mid) {
                let far = all
                    .windows(2)
                    .map(|k| off(mid, k[0], k[1]))
                    .fold(f64::INFINITY, f64::min);
                assert!(far <= gap / 4.0, "a kept piece {far} off the whole line");
            }
        }
    }
    println!(
        "{} of {} points, {seen} in view",
        thin.points.len(),
        whole.points.len()
    );
    assert!(seen > 1000, "only {seen} points in view");
    assert!(2 * thin.points.len() < whole.points.len());
}

#[test]
fn stepped_run_thinned_line() {
    check_thinned(1.0);
}

negative_control!(
    stepped_run_thinned_line,
    "thinned at eight times the gap",
    expected = "off the thinned line",
    check_thinned(8.0)
);
