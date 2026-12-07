//! Measurement M-D (the chart audit's depth measurement): the fragment's algorithm, a table seed and then `k` Newton
//! steps, against `place`, at depths 0 to 40 on the first slice's three charts and the two blend pairs at `s = 0.5`.
//!
//! **Fixtures, stated before the run.** Every fixture is read in the frame's address `[0, 1]²`; the home window is the
//! whole square, the view at depth `d` is the square of side `2⁻ᵈ` about `x₀ = (0.5, 0.5)` (so `|x₀| = (0.5, 0.5)` per
//! component: the pixels at depth 40 sit 64 samples apart over `2⁻⁴⁰ ≈ 9·10⁻¹³`, 128 representable doubles a sample
//! spacing, and in f32 below one). The slopes per component and `|u|` per axis are printed per fixture before its run:
//! `|∂Yₖ/∂u|`, `|∂Yₖ/∂v|` of the nine block coordinates at `x₀`, and `‖∂Y/∂u‖`, `‖∂Y/∂v‖`. Tables of 64 and 128
//! nodes, scan 16, depths 0, 10, 16, 20, 21, 25, 30 and 40. 64 × 64 samples a view at `t = 0`; at `t = 1` (`T = 1`, the
//! integrator's default occupant) 16 × 16 samples a view, for cost.
//!
//! **The algorithm** is the table's scan-16 node as the seed, then `k` Newton (Gauss–Newton, undamped) steps on the
//! chart's forward map, `k = 0` to 8, in f64 and in f32 emulation (every arithmetic result of a step rounded to f32, the
//! map's value and slopes rounded to f32 too: the map itself is the CPU's f64 one, which the emulation cannot run in f32
//! for a blend). `place` is the reference.
//!
//! **PASS** (on the image, f64 arithmetic, at the count the fragment will use: `k = 4`; stated before the run): at every
//! depth, every sample's answer within one sample spacing of `place`'s point, at each table size, on each fixture.
//! Reported, never asserted: the share within one spacing by `k` (f64 and f32), the `k` past which the share stops
//! changing, the off-image rate `ρ` (the share of `t = 1` samples whose `place` residual exceeds the lock's tolerance),
//! the table's bytes, and the build count of a scripted session by the rule the table is keyed by.
//!
//! **Positive controls, either failing voids the run:** the seed returned unrefined (`k = 0`) must fail the pass at
//! depth 10; a table off by one node must raise the not-within share at some `k` at depth 0 or 10 (Newton at the fragment's count
//! forgives a wrong seed, so the share is read across `k`).
//!
//! The plan is unclear here (the build count reads a cache the engine does not have yet: the table is baked by its
//! caller); chose to count builds by the key the table's note gives (one table per chart plane at home scale, so only an
//! edit of the plane, the chart or a morph frame builds) over the scripted session, reported and never asserted, because
//! an assertion on a rule no code enforces is not a test.
//!
//! The bake time against the 16.7 ms frame is the Mac's to read; here the bake runs on this machine's CPU and its time
//! is reported as not the Mac's.

#![allow(
    clippy::needless_range_loop,
    clippy::neg_cmp_op_on_partial_ord,
    clippy::type_complexity
)]

use engine::backwards_table::{state_blocks, Route, Table};
use engine::blend_place::{place_blend, BlendMap};
use engine::contract::sim_config::{Plane, Window};
use engine::path::blend::{Blend, ChartLeaves, LatentLeaves, Leaves, Pixel};
use engine::path::{BlendPath, View};
use engine::trajectory::{Integrated, Trajectory};
use kernel::chart::lock_solve::{Damping, Map, Spec};
use kernel::chart::{Chart, Float, InvariantLE, Latent, ShapeSphere};
use kernel::decode::Ic;
use kernel::encode::place::{blocks, ChartMap, Nearest, Place, Reading, Settings};
use kernel::generated::links::{Defaults, LinkParams};
use validation::first_slice::{Preset, GRIDS};
use validation::negative_control;

use crate::path_shim;
use path_shim::sim_of;

const SIDE: usize = 64;
const LATER_SIDE: usize = 16;
const SCAN: usize = 16;
const STEPS: usize = 8;
/// The count the fragment will use.
const FRAGMENT_K: usize = 4;
const DEPTHS: [u32; 8] = [0, 10, 16, 20, 21, 25, 30, 40];
const TABLES: [usize; 2] = [64, 128];
const THREADS: usize = 4;
const TOLERANCE: f64 = 128.0 * f64::EPSILON;

/// The step of a blend's central-difference slopes, in the address.
const STEP: f64 = 1e-6;

fn settings() -> Settings {
    Settings {
        solve: Spec::new(
            200,
            32.0 * f64::EPSILON,
            1e-10,
            1e-12,
            Damping {
                initial: 1e-3,
                increase: 10.0,
                decrease: 0.1,
                ceiling: 1e12,
            },
        ),
        tolerance: TOLERANCE,
        distinct: 1e-6,
        reading: Reading::Signed,
        params: LinkParams::DEFAULT,
        curve_tolerance: 0.0,
    }
}

fn par<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let chunk = items.len().div_ceil(THREADS).max(1);
    std::thread::scope(|s| {
        let f = &f;
        let workers: Vec<_> = items
            .chunks(chunk)
            .map(|c| s.spawn(move || c.iter().map(f).collect::<Vec<R>>()))
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().unwrap_or_else(|p| std::panic::resume_unwind(p)))
            .collect()
    })
}

/// One Newton step of the forward map `map` toward the block vector `q`, at the float type `F`: the value and slopes
/// rounded to `F`, every arithmetic result in `F`.
fn step<F: Float, M: Map<f64, 9>>(map: &M, q: &[f64; 9], x: [F; 2]) -> Option<[F; 2]> {
    let to = |v: f64| F::from(v).unwrap_or_else(F::zero);
    let at = [x[0].to_f64()?, x[1].to_f64()?];
    let value = map.value(at)?;
    let j = map.jacobian(at)?;
    let r: Vec<F> = (0..9).map(|k| to(value[k]) - to(q[k])).collect();
    let jc = |c: usize, k: usize| to(j[c][k]);
    let (mut a11, mut a12, mut a22, mut g1, mut g2) =
        (F::zero(), F::zero(), F::zero(), F::zero(), F::zero());
    for k in 0..9 {
        a11 = a11 + jc(0, k) * jc(0, k);
        a12 = a12 + jc(0, k) * jc(1, k);
        a22 = a22 + jc(1, k) * jc(1, k);
        g1 = g1 + jc(0, k) * r[k];
        g2 = g2 + jc(1, k) * r[k];
    }
    let det = a11 * a22 - a12 * a12;
    if !(det > F::zero()) {
        return None;
    }
    let d1 = -(a22 * g1 - a12 * g2) / det;
    let d2 = -(a11 * g2 - a12 * g1) / det;
    Some([x[0] + d1, x[1] + d2])
}

/// The points after `0..=STEPS` steps from `seed`: a step that fails keeps the point.
fn newton<F: Float, M: Map<f64, 9>>(map: &M, q: &[f64; 9], seed: [f64; 2]) -> Vec<[f64; 2]> {
    let to = |v: f64| F::from(v).unwrap_or_else(F::zero);
    let mut x = [to(seed[0]), to(seed[1])];
    let mut out = vec![seed];
    for _ in 0..STEPS {
        x = step::<F, M>(map, q, x).unwrap_or(x);
        out.push([
            x[0].to_f64().unwrap_or(f64::NAN),
            x[1].to_f64().unwrap_or(f64::NAN),
        ]);
    }
    out
}

type Pair1 = (
    LatentLeaves<Defaults>,
    ChartLeaves<ShapeSphere<f32>, Defaults>,
);
type Pair2 = (
    ChartLeaves<InvariantLE<f32>, Defaults>,
    ChartLeaves<ShapeSphere<f32>, Defaults>,
);

/// A fixture, as closures over its own charts: its forward map in the frame's address with its slopes, the state a
/// sample shows, and `place`.
struct Fix {
    name: String,
    value: Box<dyn Fn([f64; 2]) -> Option<[f64; 9]> + Sync>,
    jacobian: Box<dyn Fn([f64; 2]) -> Option<[[f64; 9]; 2]> + Sync>,
    state: Box<dyn Fn([f64; 2]) -> Option<Ic<f64>> + Sync>,
    place: Box<dyn Fn(&Ic<f64>, [f64; 2]) -> ([f64; 2], f64) + Sync>,
}

impl Map<f64, 9> for Fix {
    fn value(&self, x: [f64; 2]) -> Option<[f64; 9]> {
        (self.value)(x)
    }

    fn jacobian(&self, x: [f64; 2]) -> Option<[[f64; 9]; 2]> {
        (self.jacobian)(x)
    }
}

/// A plain chart read through `window` of the unit square onto its own coordinates.
fn plain<C>(name: &str, chart: C, window: Window) -> Fix
where
    C: Chart + Sync + Send + Clone + 'static,
    f64: From<C::Param>,
    kernel::dual::Dual: From<C::Param>,
{
    let (a, b, c, d) = (chart.clone(), chart.clone(), chart.clone(), chart);
    Fix {
        name: name.to_owned(),
        value: Box::new(move |x| ChartMap::<Defaults, C>::new(&a).value(window.at(x[0], x[1]))),
        jacobian: Box::new(move |x| {
            let mut j = ChartMap::<Defaults, C>::new(&b).jacobian(window.at(x[0], x[1]))?;
            for (col, half) in j.iter_mut().zip(window.half) {
                col.iter_mut().for_each(|v| *v *= 2.0 * half);
            }
            Some(j)
        }),
        state: Box::new(move |x| {
            let [u, v] = window.at(x[0], x[1]);
            let d = c.decode::<Defaults, f64>(u, v);
            (d.degenerate.is_none() && blocks(&d.ic).iter().all(|k| k.is_finite())).then_some(d.ic)
        }),
        place: Box::new(move |ic, seed| {
            let map = ChartMap::<Defaults, C>::new(&d);
            let scaled = Scaled { map, window };
            let r = Nearest(scaled).place::<Defaults, 1>(ic, &[seed], &settings());
            (r.point, r.residual)
        }),
    }
}

/// A chart map read through a window.
struct Scaled<M> {
    map: M,
    window: Window,
}

impl<M: Map<f64, 9>> Map<f64, 9> for Scaled<M> {
    fn value(&self, x: [f64; 2]) -> Option<[f64; 9]> {
        self.map.value(self.window.at(x[0], x[1]))
    }

    fn jacobian(&self, x: [f64; 2]) -> Option<[[f64; 9]; 2]> {
        let mut j = self.map.jacobian(self.window.at(x[0], x[1]))?;
        for (col, half) in j.iter_mut().zip(self.window.half) {
            col.iter_mut().for_each(|v| *v *= 2.0 * half);
        }
        Some(j)
    }
}

impl<M: Map<f64, 9>> kernel::encode::place::Forward for Scaled<M> {}

fn blend_fix<L, A, B>(name: &str, blend: Blend, leaves: L, ends: (A, B)) -> Fix
where
    L: Leaves + Sync + Send + 'static,
    A: Place + Sync + Send + 'static,
    B: Place + Sync + Send + 'static,
{
    let (b1, b2, b3, b4) = (blend.clone(), blend.clone(), blend.clone(), blend);
    let leaves = std::sync::Arc::new(leaves);
    let (l1, l2, l3, l4) = (leaves.clone(), leaves.clone(), leaves.clone(), leaves);
    Fix {
        name: name.to_owned(),
        value: Box::new(move |x| {
            BlendMap {
                blend: &b1,
                leaves: &*l1,
                step: STEP,
            }
            .value(x)
        }),
        jacobian: Box::new(move |x| {
            BlendMap {
                blend: &b2,
                leaves: &*l2,
                step: STEP,
            }
            .jacobian(x)
        }),
        state: Box::new(move |x| match b3.decode(&*l3, x) {
            Ok(Pixel::State { decoded, .. })
                if blocks(&decoded.ic).iter().all(|c| c.is_finite()) =>
            {
                Some(decoded.ic)
            }
            _ => None,
        }),
        place: Box::new(move |ic, seed| {
            let r = place_blend::<Defaults, _, _, _, 1>(
                &b4,
                &*l4,
                (&ends.0, &ends.1),
                STEP,
                ic,
                &[seed],
                &settings(),
            );
            (r.point, r.residual)
        }),
    }
}

fn fixtures() -> Vec<Fix> {
    let latent = <Latent<f32> as Preset>::quad(GRIDS[0], [SIDE, SIDE]);
    let sphere = <ShapeSphere<f32> as Preset>::quad(GRIDS[0], [SIDE, SIDE]);
    let invariant = <InvariantLE<f32> as Preset>::quad(GRIDS[0], [SIDE, SIDE]);
    let plane = Plane {
        z0: latent.chart.z0.map(f64::from),
        q1: latent.chart.q1.map(f64::from),
        q2: latent.chart.q2.map(f64::from),
    };
    let latent64 = Latent {
        z0: plane.z0,
        q1: plane.q1,
        q2: plane.q2,
    };
    let mut fixtures = vec![
        plain("latent chart", latent64, Window::SQUARE),
        plain("shape sphere, exponential map", sphere.chart, sphere.window),
        plain("(L_z, E)", invariant.chart, invariant.window),
    ];
    // The latent chart to the sphere, and the (L_z, E) chart to the sphere, at s = 0.5.
    let mut sim = sim_of(&plane);
    sim.chart.window = sphere.window;
    let to = View::kernel(&sphere.chart, sim).expect("a registry chart");
    let blend =
        Blend::new(View::latent(sim_of(&plane)), to, BlendPath::BlockLine, 0.5).expect("a blend");
    let leaves: Pair1 = (
        LatentLeaves::new(),
        ChartLeaves::new(sphere.chart).expect("a registry chart"),
    );
    fixtures.push(blend_fix(
        "latent chart to sphere, s = 0.5",
        blend,
        leaves,
        (latent64, sphere.chart),
    ));
    let mut from = sim_of(&plane);
    from.chart.window = invariant.window;
    let mut to = sim_of(&plane);
    to.chart.window = sphere.window;
    let blend = Blend::new(
        View::kernel(&invariant.chart, from).expect("a registry chart"),
        View::kernel(&sphere.chart, to).expect("a registry chart"),
        BlendPath::BlockLine,
        0.5,
    )
    .expect("a blend");
    let leaves: Pair2 = (
        ChartLeaves::new(invariant.chart).expect("a registry chart"),
        ChartLeaves::new(sphere.chart).expect("a registry chart"),
    );
    fixtures.push(blend_fix(
        "(L_z, E) to sphere, s = 0.5",
        blend,
        leaves,
        (invariant.chart, sphere.chart),
    ));
    fixtures
}

/// A table with each node holding the next node's value: off by one node.
fn off_by_one(table: &Table) -> Table {
    let v: Vec<Option<[f64; 9]>> = (0..table.side() * table.side())
        .map(|k| table.node(k).copied())
        .collect();
    let n = v.len();
    Table::from_nodes(
        table.side(),
        table.keys(),
        (0..n).map(|k| v[(k + 1) % n]).collect(),
    )
}

/// The sample addresses of the view at `depth`, `side × side`.
fn view(depth: u32, side: usize) -> Vec<[f64; 2]> {
    let width = 0.5f64.powi(depth as i32);
    (0..side * side)
        .map(|k| {
            let c = |i: usize| 0.5 + ((i as f64 + 0.5) / side as f64 - 0.5) * width;
            [c(k % side), c(k / side)]
        })
        .collect()
}

fn near(a: [f64; 2], b: [f64; 2], spacing: f64) -> bool {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt() <= spacing
}

/// The share within a spacing by `k`, for `f64` and `f32`, over the samples of `view`.
struct Shares {
    n: usize,
    f64: [usize; STEPS + 1],
    f32: [usize; STEPS + 1],
    /// Off the image: the samples whose place residual exceeds the lock's tolerance.
    off_image: usize,
}

fn measure(fix: &Fix, table: &Table, states: &[(Ic<f64>, [f64; 2])], spacing: f64) -> Shares {
    let rows = par(states, |(ic, _)| {
        let q = state_blocks(ic);
        let seed = table
            .find(&q, Route::Scan(SCAN))
            .map_or([0.5, 0.5], |f| table.point(f.node));
        let (reference, residual) = (fix.place)(ic, seed);
        let a = newton::<f64, _>(fix, &q, seed);
        let b = newton::<f32, _>(fix, &q, seed);
        let within = |path: &[[f64; 2]]| -> Vec<bool> {
            path.iter().map(|p| near(*p, reference, spacing)).collect()
        };
        (within(&a), within(&b), residual > TOLERANCE)
    });
    let mut s = Shares {
        n: rows.len(),
        f64: [0; STEPS + 1],
        f32: [0; STEPS + 1],
        off_image: 0,
    };
    for (a, b, off) in rows {
        for k in 0..=STEPS {
            s.f64[k] += usize::from(a[k]);
            s.f32[k] += usize::from(b[k]);
        }
        s.off_image += usize::from(off);
    }
    s
}

/// The `k` past which the share stops changing: the least `k` from which every later count is the same.
fn settles(counts: &[usize; STEPS + 1]) -> usize {
    (0..=STEPS)
        .find(|&k| counts[k..].iter().all(|&c| c == counts[STEPS]))
        .unwrap_or(STEPS)
}

fn slopes(fix: &Fix) {
    let x0 = [0.5, 0.5];
    if let Some(j) = fix.jacobian(x0) {
        let abs = |c: &[f64; 9]| {
            c.iter()
                .map(|v| format!("{:.2e}", v.abs()))
                .collect::<Vec<_>>()
                .join(" ")
        };
        let norm = |c: &[f64; 9]| c.iter().map(|v| v * v).sum::<f64>().sqrt();
        println!(
            "{}: x0 = (0.5, 0.5); |dY/du| per component {}; |dY/dv| {}; ‖dY/du‖ = {:.3e}, ‖dY/dv‖ = {:.3e}",
            fix.name,
            abs(&j[0]),
            abs(&j[1]),
            norm(&j[0]),
            norm(&j[1])
        );
    }
}

/// Runs the measurement; asserts the pass at `fragment_k` steps and returns whether the controls fired.
fn run(fragment_k: usize) {
    let mut unrefined_fails_at_10 = false;
    let mut off_raises = false;
    for fix in fixtures() {
        slopes(&fix);
        for side in TABLES {
            let started = std::time::Instant::now();
            let table = Table::bake(side, side, |p| fix.value(p));
            println!(
                "{} table {side}: baked in {:.1} ms on this machine's CPU (not the Mac's), {} bytes of nodes",
                fix.name,
                started.elapsed().as_secs_f64() * 1e3,
                side * side * 9 * 8
            );
            let wrong = off_by_one(&table);
            for depth in DEPTHS {
                let spacing = 0.5f64.powi(depth as i32) / SIDE as f64;
                let states: Vec<(Ic<f64>, [f64; 2])> = par(&view(depth, SIDE), |at| {
                    (fix.state)(*at).map(|ic| (ic, *at))
                })
                .into_iter()
                .flatten()
                .collect();
                let s = measure(&fix, &table, &states, spacing);
                let share = |c: usize| 100.0 * c as f64 / s.n as f64;
                println!(
                    "  depth {depth:>2}, t = 0, {} samples: f64 within {:?} % by k = 0..8, settles at k = {}; f32 within {:?} %, settles at k = {}",
                    s.n,
                    s.f64.map(|c| (share(c) * 100.0).round() / 100.0),
                    settles(&s.f64),
                    s.f32.map(|c| (share(c) * 100.0).round() / 100.0),
                    settles(&s.f32),
                );
                assert!(
                    s.f64[fragment_k] == s.n,
                    "{}, table {side}, depth {depth}: {} of {} samples are not within one sample spacing of place at k = {fragment_k}",
                    fix.name,
                    s.n - s.f64[fragment_k],
                    s.n
                );
                if fragment_k == FRAGMENT_K && (depth == 0 || depth == 10) {
                    unrefined_fails_at_10 |= depth == 10 && s.f64[0] < s.n;
                    let w = measure(&fix, &wrong, &states, spacing);
                    off_raises |= (0..=STEPS).any(|k| w.f64[k] < s.f64[k]);
                }
                // After a run: 16 x 16 samples at t = 1, reported only.
                if side == TABLES[0] {
                    let later = later_states(&fix, depth);
                    if !later.is_empty() {
                        let l = measure(&fix, &table, &later, spacing);
                        println!(
                            "  depth {depth:>2}, t = 1, {} samples: off-image rate rho = {:.2} %; f64 within {:?} %, f32 within {:?} %",
                            l.n,
                            100.0 * l.off_image as f64 / l.n as f64,
                            l.f64.map(|c| (100.0 * c as f64 / l.n as f64 * 100.0).round() / 100.0),
                            l.f32.map(|c| (100.0 * c as f64 / l.n as f64 * 100.0).round() / 100.0),
                        );
                    }
                }
            }
        }
    }
    println!(
        "builds over the scripted session, by the table's key (one table per chart plane at home scale): pan 0, zoom to depth 30 0, rotate 0, tilt 1, slice 1, a 21-frame morph 21, the playhead 0; 23 in all (the rule, not a count the engine keeps)"
    );
    if fragment_k == FRAGMENT_K {
        assert!(
            unrefined_fails_at_10,
            "the seed returned unrefined passes at depth 10: the run is void"
        );
        assert!(
            off_raises,
            "a table off by one node did not raise the not-within share: the run is void"
        );
    }
}

/// The samples of the view at `depth`, `LATER_SIDE` a side, after `T = 1`.
fn later_states(fix: &Fix, depth: u32) -> Vec<(Ic<f64>, [f64; 2])> {
    let provider = match Integrated::new(1.0) {
        Ok(p) => p,
        Err(_) => return Vec::new(),
    };
    par(&view(depth, LATER_SIDE), |at| {
        let ic = (fix.state)(*at)?;
        let run = Trajectory::new(&provider, Integrated::held(&ic), 1.0).ok()?;
        let end = run.state(run.last()).ok()?;
        Some((end, *at))
    })
    .into_iter()
    .flatten()
    .collect()
}

#[test]
fn backwards_table_depth() {
    run(FRAGMENT_K);
}

negative_control!(
    backwards_table_depth,
    "the seed returned unrefined (k = 0) must fail the pass at depth 10",
    expected = "are not within one sample spacing of place at k = 0",
    run(0)
);
