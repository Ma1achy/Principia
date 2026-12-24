//! The hover trace: the pixel under the cursor marched as the field marches it, its path on the plane, on a worker.
//! Pass criteria, written before the runs:
//!
//! - **The IC is the engine's sample.** For every texel of a quad, the trace's start is, bit for bit, the f32 the field
//!   narrows its decode of that texel to (the decode built here from `first_slice::Quad::uv` and the field's decode key, not the
//!   trace's own), widened, and its chart point is `first_slice::Quad::uv`'s. Control: the same comparison against the texel
//!   mirrored in `y`, the flip a pointer mapping gets wrong.
//! - **The trace ends where the field says.** For every texel of a 16 × 16 quad, and of an 8 × 8 quad under another
//!   occupant, the complete trace's outcome is the field's outcome for that texel, equal as `(state, detail)`. Control:
//!   the field of a shorter horizon, whose outcomes differ at some texel.
//! - **The path starts at the texel.** The first projected point is the texel's chart point within `START_TOL`,
//!   `10⁻⁴`: the IC is the decode's f32 rounding, which the encode returns to a few f32 ulps. Control: the point
//!   against the chart point mirrored in `v`.
//! - **A budget cuts the march.** A budget of `b` boundaries gives a trace of `b + 1` states (the IC and the `b`
//!   boundaries), incomplete, with no outcome; the same texel without it is complete, longer than `b + 1` states and
//!   has the field's outcome. Control: the budget ignored.
//! - **The stop ends the march at its next step.** A stop that trips after `K` polls gives an incomplete trace with no
//!   outcome, shorter than the whole march. Control: a stop that never trips.
//! - **The tap changes nothing.** The field's `Marcher::sample` outcome and the traced march's are equal bit for bit
//!   at every texel (the same as the second criterion, but through the one march the field itself runs).
//! - **The line is smooth.** On a fixed fixture (the anchor view's texel (8, 8) of a 16 × 16 quad, horizon 12), at a figure
//!   of 1000 px per plane unit, no two consecutive points are more than `GAP` (2 px) apart where the line is in the
//!   view, and the line turns by at most `TURN_BOUND`, 0.6 rad, between two consecutive segments. Control: the same
//!   line cut to its sync boundaries, which turns by far more and runs farther between points.
//! - **The first point is the hovered pixel.** The line's first point is the texel's chart point within `1e-9`: the
//!   f64 decode projected back. Control: the point mirrored in `v`.
//! - **The dense output is the orbit.** The Hermite midstate between two states of the exact homothetic-free Lagrange
//!   orbit, `STEP` apart, is within `1e-6` of the orbit at the midpoint, in every position. Control: the linear
//!   midpoint, whose error is far larger.
//! - **A new cursor position cancels the old run.** The service's worker runs a job that spins until its stop reads
//!   true; a second request makes it read true, the job returns having seen it, and only the second's trace is
//!   delivered. Control: the second request is the first's key, which starts nothing, so the first job never sees a
//!   stop and the test finds it still waiting.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use kernel::chart::Latent;
use kernel::encode::project::project;
use kernel::generated::links::Defaults;
use validation::negative_control;

use super::*;
use crate::contract::sim_config::{Horizon, Integrator, Regularisation, Stepper, Window};
use crate::decode_dispatch::decode_only_with;
use crate::field::{Cpu, FieldBackend};
use crate::first_slice::{narrow, Quad as SliceQuad};
use crate::quadtree::Quad;

/// The start view's eight values (01_main.png's `z₀`), `q₁ = z_α`, `q₂ = z_β`.
fn anchor(horizon: f64) -> SimConfig {
    let unit = |k: usize| core::array::from_fn(|i| if i == k { 1.0f32 } else { 0.0 });
    let quad = SliceQuad {
        chart: Latent {
            z0: [0.18, 0.317_576_94, 0.0, -0.227, 0.0, 0.312, 0.333, 0.333],
            q1: unit(0),
            q2: unit(1),
        },
        window: Window::SQUARE,
        size: [1, 1],
    };
    SimConfig {
        horizon: Horizon::at(horizon),
        ..quad.sim_key()
    }
}

/// The farthest two points of a line may be apart: 2 px of a 1000 px figure over a unit window.
const GAP: f64 = 0.002;

/// The key of the root quad of `n × n` texels of `sim`, texel `texel`.
fn key(sim: &SimConfig, n: usize, texel: [usize; 2], budget: Option<u32>) -> HoverKey {
    let quad = Quad::root(n);
    HoverKey {
        sim: quad.sim(sim),
        size: quad.size(),
        texel,
        budget,
        gap: GAP,
        view: [-0.5, -0.5, 1.5, 1.5],
        start: None,
    }
}

/// `key` with no smoothing of the line: the tests of the march read none.
fn coarse(key: HoverKey) -> HoverKey {
    HoverKey { gap: 1e9, ..key }
}

fn never() -> bool {
    false
}

/// The texel's chart point and its IC as the field decodes and narrows them, built from the quad, not from the trace.
fn field_sample(key: &HoverKey, texel: [usize; 2]) -> ([f64; 2], kernel::decode::Ic<f64>) {
    let quad = SliceQuad {
        chart: crate::field::latent(&key.sim),
        window: key.sim.chart.window,
        size: key.size,
    };
    let i = texel[1] * key.size[0] + texel[0];
    let uv = quad.uv(i);
    let decode_key = SimConfig {
        kernel_variant: key.sim.kernel_variant,
        ..quad.sim_key()
    };
    let out = decode_only_with::<Latent<f32>, Defaults>(&quad.chart, uv, &decode_key, None)
        .expect("a decode");
    (uv, widen_ic(&narrow(&out.ic)))
}

fn widen_ic(ic: &kernel::decode::Ic<f32>) -> kernel::decode::Ic<f64> {
    kernel::decode::Ic {
        m: ic.m.map(f64::from),
        r: ic.r.map(|v| v.map(f64::from)),
        p: ic.p.map(|v| v.map(f64::from)),
    }
}

fn bits(ic: &kernel::decode::Ic<f64>) -> Vec<u64> {
    ic.m.iter()
        .chain(ic.r.iter().flatten())
        .chain(ic.p.iter().flatten())
        .map(|v| v.to_bits())
        .collect()
}

/// Every texel of an 8 × 8 quad: the trace's start and chart point are the sample's at `sample_at(texel)`.
fn check_ic(sample_at: impl Fn([usize; 2], usize) -> [usize; 2]) {
    let sim = anchor(2.0);
    let n = 8;
    for y in 0..n {
        for x in 0..n {
            let k = key(&sim, n, [x, y], Some(1));
            let trace = trace(&k, &never).expect("a trace");
            let (uv, ic) = field_sample(&k, sample_at([x, y], n));
            assert_eq!(
                trace.uv, uv,
                "texel {x},{y}: the chart point is not the field's"
            );
            assert_eq!(
                bits(&trace.ic),
                bits(&ic),
                "texel {x},{y}: the IC is not the field's sample"
            );
        }
    }
}

#[test]
fn the_hover_ic_is_the_engines_sample() {
    check_ic(|t, _| t);
}

negative_control!(
    the_hover_ic_is_the_engines_sample,
    "the sample of the texel mirrored in y, as a flipped pointer mapping reads",
    expected = "the chart point is not the field's",
    check_ic(|t, n| [t[0], n - 1 - t[1]])
);

/// Every complete trace of an `n × n` quad of `sim` ends as `field` says.
fn check_outcomes(sim: &SimConfig, n: usize, field_of: &SimConfig) {
    let quad = Quad::root(n);
    let field = Cpu
        .field(&quad.sim(field_of), quad.size())
        .expect("a field");
    for y in 0..n {
        for x in 0..n {
            let t = trace(&coarse(key(sim, n, [x, y], None)), &never).expect("a trace");
            assert!(t.complete, "texel {x},{y}: not run to its end");
            let o = field.at(x, y);
            assert_eq!(
                t.outcome.map(|o| (o.state, o.detail)),
                Some((o.state, o.detail)),
                "texel {x},{y}: the trace ends differently from the field"
            );
        }
    }
}

#[test]
fn the_trace_ends_as_the_field_does() {
    let sim = anchor(10.0);
    check_outcomes(&sim, 16, &sim);
    let other = SimConfig {
        integrator: Integrator {
            regularisation: Regularisation::LogH,
            stepper: Stepper::Yoshida4,
        },
        ..sim
    };
    check_outcomes(&other, 8, &other);
}

negative_control!(
    the_trace_ends_as_the_field_does,
    "the trace of one horizon against the field of a shorter one",
    expected = "the trace ends differently from the field",
    {
        let sim = anchor(10.0);
        check_outcomes(&sim, 16, &anchor(0.5));
    }
);

/// The tap reads and changes nothing: the field's own march and the traced one end as the same `(outcome)`.
#[test]
fn the_tap_changes_nothing() {
    let sim = anchor(10.0);
    let k = key(&sim, 8, [0, 0], None);
    let marcher = Marcher::new(&k.sim, k.size, false).expect("a marcher");
    for i in 0..marcher.len() {
        let (plain, _) = marcher.sample(i).expect("a sample");
        let (x, y) = (i % k.size[0], i / k.size[0]);
        let t = trace(
            &HoverKey {
                texel: [x, y],
                ..k.clone()
            },
            &never,
        )
        .expect("a trace");
        assert_eq!(
            t.outcome,
            Some(plain),
            "sample {i}: the tap moved the march"
        );
    }
}

negative_control!(
    the_tap_changes_nothing,
    "a tap that stops the march at its first boundary",
    expected = "the tap moved the march",
    {
        let sim = anchor(10.0);
        let k = key(&sim, 8, [0, 0], Some(1));
        let marcher = Marcher::new(&k.sim, k.size, false).expect("a marcher");
        for i in 0..marcher.len() {
            let (plain, _) = marcher.sample(i).expect("a sample");
            let (x, y) = (i % k.size[0], i / k.size[0]);
            let t = trace(
                &HoverKey {
                    texel: [x, y],
                    ..k.clone()
                },
                &never,
            )
            .expect("a trace");
            assert_eq!(
                t.outcome,
                Some(plain),
                "sample {i}: the tap moved the march"
            );
        }
    }
);

/// The bound of the start: the first projected point against the texel's chart point.
const START_TOL: f64 = 1e-4;

fn check_start(mirror: bool) {
    let sim = anchor(2.0);
    let n = 8;
    let mut placed = 0;
    for y in 0..n {
        for x in 0..n {
            let t = trace(&key(&sim, n, [x, y], Some(1)), &never).expect("a trace");
            let Some(Some(p)) = t.points.first().copied() else {
                continue;
            };
            placed += 1;
            let want = if mirror {
                [t.uv[0], 1.0 - t.uv[1]]
            } else {
                t.uv
            };
            let off = (p[0] - want[0]).abs().max((p[1] - want[1]).abs());
            assert!(
                off <= START_TOL,
                "texel {x},{y}: the path starts {off:e} from the texel"
            );
        }
    }
    assert!(placed > n * n / 2, "{placed} of the texels placed");
}

#[test]
fn the_path_starts_at_the_texel() {
    check_start(false);
}

negative_control!(
    the_path_starts_at_the_texel,
    "the start compared to the texel mirrored in v",
    expected = "the path starts",
    check_start(true)
);

/// A texel whose march runs past `at` boundaries: found by trying the quad's texels.
fn long_texel(sim: &SimConfig, at: usize) -> [usize; 2] {
    let n = 8;
    for y in 0..n {
        for x in 0..n {
            let t = trace(&coarse(key(sim, n, [x, y], None)), &never).expect("a trace");
            if t.times.len() > at + 1 && t.complete {
                return [x, y];
            }
        }
    }
    panic!("no texel marches past {at} boundaries");
}

fn check_budget(budget: Option<u32>) {
    let sim = anchor(10.0);
    let texel = long_texel(&sim, 5);
    let cut = trace(&key(&sim, 8, texel, budget), &never).expect("a trace");
    assert!(!cut.complete, "the budget did not cut the march");
    assert_eq!(
        cut.times.len(),
        4,
        "the cut trace has the IC and 3 boundaries"
    );
    assert_eq!(cut.outcome, None, "a cut march decided nothing");
}

#[test]
fn a_budget_cuts_the_march_and_the_dwell_finishes_it() {
    check_budget(Some(3));
    let sim = anchor(10.0);
    let texel = long_texel(&sim, 5);
    let full = trace(&key(&sim, 8, texel, None), &never).expect("a trace");
    let cut = trace(&key(&sim, 8, texel, Some(3)), &never).expect("a trace");
    assert!(full.complete && full.outcome.is_some() && full.times.len() > 4);
    // The cut trace is the full one's prefix, bit for bit.
    assert_eq!(cut.times[..], full.times[..4]);
    assert_eq!(cut.points[..], full.points[..cut.points.len()]);
}

negative_control!(
    a_budget_cuts_the_march_and_the_dwell_finishes_it,
    "a march with no budget",
    expected = "the budget did not cut the march",
    check_budget(None)
);

fn check_stop(trips_after: usize) {
    let sim = anchor(10.0);
    let texel = long_texel(&sim, 5);
    let polls = AtomicUsize::new(0);
    let stop = || polls.fetch_add(1, Ordering::Relaxed) >= trips_after;
    let t = trace(&key(&sim, 8, texel, None), &stop).expect("a trace");
    assert!(!t.complete, "the stop did not end the march");
    assert_eq!(t.outcome, None);
}

#[test]
fn a_stop_ends_the_march_at_its_next_step() {
    check_stop(20);
}

negative_control!(
    a_stop_ends_the_march_at_its_next_step,
    "a stop that trips after more polls than the march makes",
    expected = "the stop did not end the march",
    check_stop(usize::MAX)
);

/// A runner that returns a bare trace for `key`, after running `spin` while its stop reads false.
fn stub(key: &HoverKey) -> Trace {
    Trace {
        texel: key.texel,
        uv: [0.0; 2],
        ic: widen_ic(&kernel::decode::Ic {
            m: [0.0; 3],
            r: [[0.0; 2]; 3],
            p: [[0.0; 2]; 3],
        }),
        ic64: widen_ic(&kernel::decode::Ic {
            m: [0.0; 3],
            r: [[0.0; 2]; 3],
            p: [[0.0; 2]; 3],
        }),
        degenerate: None,
        times: vec![0.0],
        states: Vec::new(),
        points: vec![None],
        ink: vec![1.0],
        marks: Vec::new(),
        outcome: None,
        complete: true,
        parts_at: None,
        seams: 0,
        steps: 0,
        closest: f64::INFINITY,
        word: None,
        vertices: Vec::new(),
    }
}

fn check_cancel(second: [usize; 2]) {
    let sim = anchor(10.0);
    let first = key(&sim, 8, [1, 1], None);
    let started = Arc::new(AtomicBool::new(false));
    let saw_stop = Arc::new(AtomicBool::new(false));
    let runner: Arc<Runner> = {
        let (started, saw_stop) = (Arc::clone(&started), Arc::clone(&saw_stop));
        Arc::new(move |k: &HoverKey, stop: &dyn Fn() -> bool| {
            if k.texel == [1, 1] {
                started.store(true, Ordering::Release);
                let end = Instant::now() + Duration::from_secs(2);
                while Instant::now() < end {
                    if stop() {
                        saw_stop.store(true, Ordering::Release);
                        break;
                    }
                    std::thread::yield_now();
                }
            }
            Ok(stub(k))
        })
    };
    let service = HoverService::with_runner(runner);
    assert!(service.request(&first));
    while !started.load(Ordering::Acquire) {
        std::thread::yield_now();
    }
    service.request(&key(&sim, 8, second, None));
    assert!(service.wait_idle(Duration::from_secs(30)), "never idle");
    assert!(
        saw_stop.load(Ordering::Acquire),
        "the old run was not cancelled"
    );
    let delivered = service.take().expect("the newest trace");
    assert_eq!(delivered.key.texel, second, "an older trace was delivered");
}

#[test]
fn moving_the_cursor_cancels_the_old_run() {
    check_cancel([2, 3]);
}

negative_control!(
    moving_the_cursor_cancels_the_old_run,
    "the second request is the first's key, so nothing is cancelled",
    expected = "the old run was not cancelled",
    check_cancel([1, 1])
);

/// A request for a key already asked starts nothing; one for the texel the cursor left and came back to does.
#[test]
fn clearing_forgets_the_key() {
    let sim = anchor(10.0);
    let k = key(&sim, 8, [1, 1], None);
    let service =
        HoverService::with_runner(Arc::new(|k: &HoverKey, _: &dyn Fn() -> bool| Ok(stub(k))));
    assert!(service.request(&k));
    assert!(!service.request(&k), "the same key started a job");
    service.clear();
    assert!(service.request(&k), "a key after a clear started no job");
    assert!(service.wait_idle(Duration::from_secs(30)));
}

negative_control!(
    clearing_forgets_the_key,
    "a request repeated without a clear in between",
    expected = "a key after a clear started no job",
    {
        let sim = anchor(10.0);
        let k = key(&sim, 8, [1, 1], None);
        let service =
            HoverService::with_runner(Arc::new(|k: &HoverKey, _: &dyn Fn() -> bool| Ok(stub(k))));
        assert!(service.request(&k));
        assert!(service.request(&k), "a key after a clear started no job");
    }
);

/// Pass criteria, written before the run: once the worker has finished a job, the service reads busy until its trace is
/// taken, and idle after. Control: the trace taken before busy is read, which the check sees as an idle service with no
/// trace in hand, the state a frame loop would stop on.
fn check_busy_until_taken(take_first: bool) {
    let sim = anchor(10.0);
    let service =
        HoverService::with_runner(Arc::new(|k: &HoverKey, _: &dyn Fn() -> bool| Ok(stub(k))));
    assert!(service.request(&key(&sim, 8, [1, 1], None)));
    assert!(service.wait_idle(Duration::from_secs(30)), "never idle");
    if take_first {
        service.take();
    }
    assert!(
        service.busy(),
        "a delivered trace not yet taken reads as idle"
    );
    assert!(service.take().is_some(), "no trace delivered");
    assert!(!service.busy(), "busy with its trace taken");
}

#[test]
fn a_delivered_trace_keeps_the_service_busy_until_taken() {
    check_busy_until_taken(false);
}

negative_control!(
    a_delivered_trace_keeps_the_service_busy_until_taken,
    "the trace taken before busy is read",
    expected = "a delivered trace not yet taken reads as idle",
    check_busy_until_taken(true)
);

/// The most the line may turn between two consecutive segments, in radians.
const TURN_BOUND: f64 = 0.6;

/// Pixels per plane unit of the fixture's figure.
const PX: f64 = 1000.0;

fn smooth_fixture() -> Trace {
    let sim = anchor(12.0);
    trace(&key(&sim, 16, [8, 8], None), &never).expect("a trace")
}

/// The farthest two consecutive points are apart and the most the line turns, over the stretches of `points` in the
/// view (`[-0.5, 1.5]²`), a point of `None` ending a stretch.
fn roughness(points: &[Option<[f64; 2]>]) -> (f64, f64) {
    let inside = |p: &[f64; 2]| p.iter().all(|c| (-0.5..=1.5).contains(c));
    let (mut far, mut turn) = (0.0f64, 0.0f64);
    for w in points.windows(3) {
        if let [Some(a), Some(b), Some(c)] = [w[0], w[1], w[2]] {
            if inside(&a) && inside(&b) && inside(&c) {
                far = far
                    .max(((b[0] - a[0]).hypot(b[1] - a[1])).max((c[0] - b[0]).hypot(c[1] - b[1])));
                turn = turn.max(path::turning(a, b, c));
            }
        }
    }
    (far, turn)
}

fn check_smooth(boundaries_only: bool) {
    let t = smooth_fixture();
    let points: Vec<Option<[f64; 2]>> = if boundaries_only {
        t.marks.iter().map(|&(_, at)| t.points[at]).collect()
    } else {
        t.points.clone()
    };
    let (far, turn) = roughness(&points);
    assert!(
        far * PX <= GAP * PX * (1.0 + 1e-9),
        "two points {:.1} px apart",
        far * PX
    );
    assert!(turn <= TURN_BOUND, "the line turns by {turn:.2} rad");
}

#[test]
fn the_line_is_smooth_where_it_is_seen() {
    check_smooth(false);
}

negative_control!(
    the_line_is_smooth_where_it_is_seen,
    "the line cut to its sync boundaries",
    expected = "px apart",
    check_smooth(true)
);

fn check_first_point(mirror: bool) {
    let sim = anchor(4.0);
    for texel in [[0, 0], [3, 12], [8, 8], [15, 15]] {
        let t = trace(&coarse(key(&sim, 16, texel, Some(2))), &never).expect("a trace");
        let Some(Some(p)) = t.points.first().copied() else {
            panic!("texel {texel:?}: no first point");
        };
        let at = if mirror {
            [t.uv[0], 1.0 - t.uv[1]]
        } else {
            t.uv
        };
        assert!(
            (p[0] - at[0]).abs() < 1e-9 && (p[1] - at[1]).abs() < 1e-9,
            "texel {texel:?}: the line starts at {p:?}, not at the hovered point {at:?}"
        );
    }
}

#[test]
fn the_first_point_is_the_hovered_pixel() {
    check_first_point(false);
}

negative_control!(
    the_first_point_is_the_hovered_pixel,
    "the point mirrored in v",
    expected = "not at the hovered point",
    check_first_point(true)
);

fn check_dense_output(linear: bool) {
    use crate::trajectory::{Lagrange, Member};
    let l = Lagrange::new([0.5, 0.3, 0.2], Member::Circular, 8.0);
    let (t0, h) = (0.3, 0.125);
    let state = |t: f64| {
        let ic = l.at(t);
        kernel::occupant::State {
            m: ic.m,
            r: ic.r,
            p: ic.p,
        }
    };
    let (a, b, exact) = (state(t0), state(t0 + h), state(t0 + h / 2.0));
    let mid = if linear {
        let mut s = a;
        for i in 0..3 {
            for k in 0..2 {
                s.r[i][k] = 0.5 * (a.r[i][k] + b.r[i][k]);
            }
        }
        s
    } else {
        path::midstate(&a.m, &a, &b, h)
    };
    let worst = (0..3)
        .flat_map(|i| (0..2).map(move |k| (i, k)))
        .map(|(i, k)| (mid.r[i][k] - exact.r[i][k]).abs())
        .fold(0.0, f64::max);
    assert!(worst < 1e-6, "the midstate is {worst:.1e} off the orbit");
}

#[test]
fn the_dense_output_is_the_orbit() {
    check_dense_output(false);
}

negative_control!(
    the_dense_output_is_the_orbit,
    "the linear midpoint",
    expected = "off the orbit",
    check_dense_output(true)
);

fn check_tail_times(held: bool) {
    use crate::trajectory::{Lagrange, Member};
    let l = Lagrange::new([0.5, 0.3, 0.2], Member::Circular, 8.0);
    let at = |t: f64, boundary: bool| {
        let ic = l.at(t);
        path::Vertex {
            t: boundary.then_some(t),
            state: kernel::occupant::State {
                m: ic.m,
                r: ic.r,
                p: ic.p,
            },
        }
    };
    // Two boundaries, then three steps of the next interval the march was cut inside of.
    let truth = [0.0, 0.125, 0.15, 0.2, 0.24];
    let vertices: Vec<_> = truth
        .iter()
        .enumerate()
        .map(|(k, &t)| at(t, k < 2))
        .collect();
    let mut got = path::times(&vertices);
    if held {
        for n in 2..got.len() {
            got[n] = got[1];
        }
    }
    let worst = truth
        .iter()
        .zip(&got)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f64::max);
    assert!(worst < 1e-3, "the tail's times are {worst:.1e} off");
}

#[test]
fn the_states_after_the_last_boundary_have_times() {
    check_tail_times(false);
}

negative_control!(
    the_states_after_the_last_boundary_have_times,
    "the tail held at the last boundary's time",
    expected = "the tail's times are",
    check_tail_times(true)
);

/// Criteria for the Trajectory panel's sample, written before the runs:
///
/// - **The word is the field's.** For every texel of a 16 × 16 quad at horizon 12, the complete trace's word is, bit for
///   bit, the word `Cpu::stored` records for that texel, and at least one texel's word is not empty (else the check
///   proves nothing). Control: the word of the texel mirrored in `y`, which differs at some texel.
/// - **The spelling.** `a·b` reads "ab"; `a·A` reduces to the empty word and reads "ε". Control: letters read in the
///   order `a, b, A, B`.
/// - **The pinned IC is the hovered texel's.** The trace of the IC a texel's sample reports (`computeIC`) starts at that
///   IC within `PIN_TOL` (the latent z is rounded once to f32), ends in the same outcome and carries the same word.
///   Control: the IC of the mirrored texel, whose start is farther than `PIN_TOL`.
const PIN_TOL: f64 = 1e-5;

fn check_word(mirror: bool) {
    let sim = anchor(12.0);
    let n = 16;
    let quad = Quad::root(n);
    let stored = crate::field::stored(&quad.sim(&sim), quad.size()).expect("a stored field");
    let mut nonempty = 0;
    for y in 0..n {
        for x in 0..n {
            let t = trace(&key(&sim, n, [x, y], None), &never).expect("a trace");
            let at = if mirror { n - 1 - y } else { y };
            let want = stored.record(x, at).word;
            if want != [0; 4] {
                nonempty += 1;
            }
            assert_eq!(
                t.word,
                Some(want),
                "texel {x},{y}: the word is not the field's"
            );
        }
    }
    assert!(nonempty > 0, "no texel has a word: nothing was checked");
}

#[test]
fn the_trace_word_is_the_fields() {
    check_word(false);
}

negative_control!(
    the_trace_word_is_the_fields,
    "the stored word of the texel mirrored in y",
    expected = "the word is not the field's",
    check_word(true)
);

fn check_spelling(order: [char; 4]) {
    let word = |symbols: &[u32]| {
        let mut w = kernel::payload::fgw_pack([0; 4], 0);
        let (mut prev, mut packed) = (kernel::payload::FGW_NO_SYMBOL, 0);
        for &s in symbols {
            let a = kernel::word::append::fgw_append(w, prev, packed, s);
            (w, prev, packed) = (a.word, a.prev, a.packed_a);
        }
        w
    };
    let spell = |w| {
        sample::spell(w)
            .chars()
            .map(|c| match c {
                'a' => order[0],
                'b' => order[1],
                'A' => order[2],
                'B' => order[3],
                other => other,
            })
            .collect::<String>()
    };
    assert_eq!(spell(word(&[0, 2])), "ab", "the spelling is not a, b, A, B");
    assert_eq!(spell(word(&[0, 1])), "ε", "the empty word is not ε");
}

#[test]
fn a_word_is_spelled_in_its_letters() {
    check_spelling(['a', 'b', 'A', 'B']);
}

negative_control!(
    a_word_is_spelled_in_its_letters,
    "the letters taken in the order a, A, b, B",
    expected = "the spelling is not a, b, A, B",
    check_spelling(['a', 'A', 'b', 'B'])
);

fn far(a: &kernel::decode::Ic<f64>, b: &kernel::decode::Ic<f64>) -> f64 {
    bits_f(a)
        .into_iter()
        .zip(bits_f(b))
        .map(|(x, y)| (x - y).abs())
        .fold(0.0, f64::max)
}

fn bits_f(ic: &kernel::decode::Ic<f64>) -> Vec<f64> {
    ic.m.iter()
        .chain(ic.r.iter().flatten())
        .chain(ic.p.iter().flatten())
        .copied()
        .collect()
}

fn check_pin(mirror: bool) {
    let sim = anchor(12.0);
    let n = 16;
    for texel in [[3, 5], [8, 8], [12, 2], [6, 13]] {
        let k = key(&sim, n, texel, None);
        let hovered = trace(&k, &never).expect("a trace");
        let from = if mirror {
            trace(&key(&sim, n, [texel[0], n - 1 - texel[1]], None), &never).expect("a trace")
        } else {
            hovered.clone()
        };
        let z = sample::of(&from, [0.0; 2], 12.0, 12.0).ic;
        let pinned = trace_ic(&k.sim, z, &never).expect("a pinned trace");
        let d = far(&pinned.ic64, &hovered.ic64);
        assert!(
            d <= PIN_TOL,
            "texel {texel:?}: the pinned start is {d:e} off"
        );
        assert_eq!(
            pinned.outcome.map(|o| (o.state, o.detail)),
            hovered.outcome.map(|o| (o.state, o.detail)),
            "texel {texel:?}: the pinned outcome is not the hovered one"
        );
        assert_eq!(
            pinned.word, hovered.word,
            "texel {texel:?}: the pinned word"
        );
    }
}

#[test]
fn a_pinned_ic_is_the_hovered_texels() {
    check_pin(false);
}

negative_control!(
    a_pinned_ic_is_the_hovered_texels,
    "the IC of the texel mirrored in y",
    expected = "the pinned start is",
    check_pin(true)
);

/// **The shape path is signed.** Three equal masses on a line with the third body off it by `y`, `y` = +0.3, 0, −0.3: the
/// sphere's polar angle φ is below π/2, π/2 within 1e-12 (collinear: `n₃ = 0`), and above π/2, and `z = cos φ` has the
/// signs +, 0, −. Control: the path drawn from the canonical representative's `|n₃|`, which bounces at the equator.
fn check_signed(fold: bool) {
    let phis: Vec<f64> = [0.3, 0.0, -0.3]
        .into_iter()
        .map(|y| {
            let ic = kernel::decode::Ic {
                m: [1.0; 3],
                r: [[-1.0, 0.0], [1.0, 0.0], [0.2, y]],
                p: [[0.0; 2]; 3],
            };
            let phi = sample::shape_of(&ic)[1];
            if fold {
                core::f64::consts::FRAC_PI_2 - (core::f64::consts::FRAC_PI_2 - phi).abs()
            } else {
                phi
            }
        })
        .collect();
    let half = core::f64::consts::FRAC_PI_2;
    assert!(phis[0] < half - 0.1, "φ before the syzygy: {}", phis[0]);
    assert!(
        (phis[1] - half).abs() < 1e-12,
        "φ at the syzygy: {}",
        phis[1]
    );
    assert!(
        phis[2] > half + 0.1,
        "the path does not cross the equator: φ after the syzygy is {}",
        phis[2]
    );
}

#[test]
fn the_shape_path_crosses_a_syzygy_signed() {
    check_signed(false);
}

negative_control!(
    the_shape_path_crosses_a_syzygy_signed,
    "φ from |n₃|, which bounces at the equator",
    expected = "does not cross the equator",
    check_signed(true)
);

// Pass criteria for the third-body chart's trace, written before the runs:
//
// - **The collision is the exit.** A state with bodies 0 and 1 together (`ρ = 0`) has no plane point: `plane_point` is
//   `None`. The same state with them 10⁻⁹ apart is placed, far outside the window (`|ξ| > 10⁶`), never clamped to its
//   edge. Control: a placement that takes `project`'s point whether or not it placed (0 at the collision).
// - **The free-fall trace starts at the texel.** A trace of a free-fall key starts at the texel's `(ξ, η)` within
//   `1e-7` (the held chart's f32 masses move the decode by 6·10⁻⁹); only the first point is checked. Control: the point mirrored in `η`.

fn free_fall_held() -> Held {
    let mut sim = anchor(4.0);
    sim.chart.id =
        crate::contract::sim_config::ChartId::third_body([1.0 / 3.0; 3]).expect("masses");
    Held::of(&sim).expect("the chart")
}

fn pair_state(gap: f64) -> kernel::decode::Ic<f64> {
    kernel::decode::Ic {
        m: [1.0 / 3.0; 3],
        r: [[0.0, 0.0], [gap, 0.0], [0.3, 1.0]],
        p: [[0.0; 2]; 3],
    }
}

fn check_collision_exit(ignore_unplaced: bool) {
    let held = free_fall_held();
    let place = |ic: &kernel::decode::Ic<f64>| {
        if !ignore_unplaced {
            return plane_point(&held, ic);
        }
        let e = encode::<Defaults, f64>(ic);
        let Held::ThirdBody(c) = &held else {
            unreachable!()
        };
        Some(project::<Defaults, f64, _>(c, &e, 0.0).point)
    };
    assert!(
        place(&pair_state(0.0)).is_none(),
        "the collision of bodies 0 and 1 was placed at {:?}",
        place(&pair_state(0.0))
    );
    let near = place(&pair_state(1e-9)).expect("a state 1e-9 from the collision is placed");
    assert!(
        near[0].abs().max(near[1].abs()) > 1e6,
        "the near-collision state is at {near:?}, not far outside the window"
    );
}

#[test]
fn the_third_body_trace_breaks_at_the_collision() {
    check_collision_exit(false);
}

negative_control!(
    the_third_body_trace_breaks_at_the_collision,
    "a placement that ignores whether the state placed",
    expected = "was placed at",
    check_collision_exit(true)
);

fn check_free_fall_start(mirror: bool) {
    let mut sim = anchor(4.0);
    sim.chart.id =
        crate::contract::sim_config::ChartId::third_body([1.0 / 3.0; 3]).expect("masses");
    sim.chart.window = Window {
        centre: [0.0; 2],
        half: [1.5; 2],
    };
    for texel in [[3, 12], [8, 8], [15, 1]] {
        let t = trace(&coarse(key(&sim, 16, texel, Some(2))), &never).expect("a trace");
        let Some(Some(p)) = t.points.first().copied() else {
            panic!("texel {texel:?}: no first point");
        };
        let at = if mirror { [t.uv[0], -t.uv[1]] } else { t.uv };
        assert!(
            (p[0] - at[0]).abs() < 1e-7 && (p[1] - at[1]).abs() < 1e-7,
            "texel {texel:?}: the line starts at {p:?}, not at the hovered point {at:?}"
        );
    }
}

#[test]
fn the_free_fall_trace_starts_at_the_texel() {
    check_free_fall_start(false);
}

negative_control!(
    the_free_fall_trace_starts_at_the_texel,
    "the point mirrored in eta",
    expected = "not at the hovered point",
    check_free_fall_start(true)
);

// Pass criteria for a trace on the side-ratio plane, written before the run:
// - Over the preset's window a trace starts at its texel's side ratios within 1e-12: the held window is exact at f32, so
//   the decode and the encode back are each a few f64 eps. Control: the two ratios swapped.
// - A texel whose sides close no triangle has no trace. Control: a texel that is one is not refused.

fn side_ratio_anchor() -> SimConfig {
    let mut sim = anchor(4.0);
    sim.chart = crate::outcome_presets::Preset::SideRatio.sim().chart;
    sim
}

fn check_side_ratio_start(swap: bool) {
    let sim = side_ratio_anchor();
    for texel in [[4, 5], [8, 8], [13, 9]] {
        let t = trace(&coarse(key(&sim, 16, texel, Some(2))), &never).expect("a trace");
        let p = plane_point(&Held::of(&sim).expect("the chart"), &t.ic64).expect("placed");
        let at = if swap { [t.uv[1], t.uv[0]] } else { t.uv };
        assert_eq!(
            t.points.first().copied().flatten(),
            Some(t.uv),
            "texel {texel:?}: the line does not start at it"
        );
        assert!(
            (p[0] - at[0]).abs() < 1e-12 && (p[1] - at[1]).abs() < 1e-12,
            "texel {texel:?}: its state has the side ratios {p:?}, not {at:?}"
        );
    }
}

#[test]
fn the_side_ratio_trace_starts_at_the_texel() {
    check_side_ratio_start(false);
}

negative_control!(
    the_side_ratio_trace_starts_at_the_texel,
    "the two ratios swapped",
    expected = "its state has the side ratios",
    check_side_ratio_start(true)
);

fn check_side_ratio_refusal(texel: [usize; 2]) {
    let sim = side_ratio_anchor();
    let refused = trace(&coarse(key(&sim, 16, texel, Some(2))), &never).is_err();
    assert!(refused, "texel {texel:?}, no triangle, has a trace");
}

#[test]
fn no_triangle_has_no_trace() {
    check_side_ratio_refusal([1, 14]);
}

negative_control!(
    no_triangle_has_no_trace,
    "the equilateral texel, a system",
    expected = "has a trace",
    check_side_ratio_refusal([8, 8])
);

// Pass criteria for a pinned IC and the free-fall plane, written before the run:
// - A pinned IC is a latent point, so `trace_ic` of a free-fall key (which reads no plane) is refused with an error
//   naming the latent chart, not marched from the window's centre. Control: the same call on the latent chart is not
//   refused.
// - A hover trace under a free-fall quad's key starts at the texel's point in the anchor's ±1.5 window, within 1e-7, on
//   the root and a finer quad. Control: the key whose window is the cell's own rectangle on the unit square starts
//   inside [0, 1]².

fn check_pin_refused(latent: bool) {
    let mut sim = anchor(4.0);
    if !latent {
        sim.chart.id =
            crate::contract::sim_config::ChartId::third_body([3.0, 4.0, 5.0]).expect("masses");
    }
    let refused = trace_ic(&sim, [0.0; 8], &never).is_err();
    assert!(refused, "the pinned start was not refused on this chart");
}

#[test]
fn a_pinned_start_is_refused_off_the_latent_chart() {
    check_pin_refused(false);
}

negative_control!(
    a_pinned_start_is_refused_off_the_latent_chart,
    "the latent chart, where a pinned start is traced",
    expected = "was not refused",
    check_pin_refused(true)
);

fn check_quad_hover(cell_alone: bool) {
    let mut sim = anchor(4.0);
    sim.chart.id =
        crate::contract::sim_config::ChartId::third_body([3.0, 4.0, 5.0]).expect("masses");
    sim.chart.window = Window {
        centre: [0.0; 2],
        half: [1.5; 2],
    };
    for address in [
        crate::quadtree::QuadAddress::root(),
        crate::quadtree::QuadAddress {
            level: 1,
            i: 1,
            j: 0,
        },
    ] {
        let quad = Quad { address, n: 16 };
        let texel = [3, 12];
        let mut k = coarse(key(&sim, 16, texel, Some(2)));
        k.sim = quad.sim(&sim);
        if cell_alone {
            k.sim.chart.window = address.window();
        }
        let t = trace(&k, &never).expect("a trace");
        let plane = quad.sample(texel[0], texel[1]);
        let want = sim.chart.window.at(plane[0], plane[1]);
        let Some(Some(p)) = t.points.first().copied() else {
            panic!("no first point");
        };
        assert!(
            (p[0] - want[0]).abs() < 1e-7 && (p[1] - want[1]).abs() < 1e-7,
            "the quad {address:?} starts the line at {p:?}, not at the anchor window's {want:?}"
        );
    }
}

#[test]
fn a_free_fall_quads_trace_starts_in_the_anchors_window() {
    check_quad_hover(false);
}

negative_control!(
    a_free_fall_quads_trace_starts_in_the_anchors_window,
    "the cell's own rectangle on the unit square as the quad's window",
    expected = "not at the anchor window's",
    check_quad_hover(true)
);

// Pass criteria for the line through a near-collision, written before the run: two vertices, the second with bodies 0
// and 1 10⁻⁶ apart (placed at |ξ| up to 10⁹, far outside the view) and the first well apart. `line` returns (it ends: the
// recursion is cut by its depth and point limits), with `depth ≤ MAX_DEPTH`, `points ≤ MAX_POINTS + 1 + vertices`, and
// more than 3 points (the piece was refined, not left a chord). Control: a cap of 3 points.

fn check_near_collision(cap: usize) {
    use super::path::{line, Vertex, MAX_DEPTH, MAX_POINTS};
    let held = free_fall_held();
    let state = |gap: f64| {
        let ic = kernel::decode::Ic {
            m: [1.0 / 3.0; 3],
            r: [[0.0, 0.0], [gap, 0.0], [0.3, 1.0]],
            p: [[0.0, 0.0], [0.0, 0.0], [0.0, 0.0]],
        };
        kernel::occupant::State {
            m: ic.m,
            r: ic.r,
            p: ic.p,
        }
    };
    let vertices = [
        Vertex {
            t: Some(0.0),
            state: state(0.8),
        },
        Vertex {
            t: Some(1.0),
            state: state(1e-6),
        },
    ];
    let out = line(&held, &vertices, None, 0.05, [-1.5, -1.5, 1.5, 1.5]);
    assert!(out.depth <= MAX_DEPTH, "depth {} past the limit", out.depth);
    assert!(
        out.points.len() <= cap.min(MAX_POINTS + 1 + vertices.len()),
        "the line has {} points, past the cap {cap}",
        out.points.len()
    );
    assert!(out.points.len() > 3, "the piece was left a chord");
}

#[test]
fn a_line_through_a_near_collision_ends() {
    check_near_collision(usize::MAX);
}

negative_control!(
    a_line_through_a_near_collision_ends,
    "a cap of 3 points",
    expected = "past the cap",
    check_near_collision(3)
);

/// Pass criterion, written before the run: a trace of a key naming the mass simplex is refused with a decode error, as a
/// key naming the latent chart is not. Control: the same key on the latent chart, which must trace.
fn check_other_chart_refused(simplex: bool) {
    let mut sim = anchor(1.0);
    if simplex {
        sim.chart.id = crate::contract::sim_config::ChartId::MassSimplex {
            nu0: 0.3,
            eps_m: 1e-4,
            tilt: None,
        };
    }
    let out = trace(&key(&sim, 4, [1, 1], None), &never);
    assert!(
        matches!(&out, Err(HoverError::Field(FieldError::Decode(_)))),
        "the trace of a key naming the mass simplex was not refused: {:?}",
        out.as_ref().map(|_| ())
    );
}

#[test]
fn a_key_naming_another_chart_is_refused() {
    check_other_chart_refused(true);
}

negative_control!(
    a_key_naming_another_chart_is_refused,
    "the same key on the latent chart",
    expected = "was not refused",
    check_other_chart_refused(false)
);
