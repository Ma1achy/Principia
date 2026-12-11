//! Two measurements of a trace on a blend, off the chart's surface, where almost every trace vertex is (P2, P4), and the
//! time to place a long trace on a blend frame (P3). All three are reported, never gates: no pass line is set for the
//! owner's numbers, and no fallback is picked here. The test asserts only that the harness measures what it claims.
//!
//! **Definitions, written before any run.**
//! - *Unit.* A distance on the picture is the distance between two frame addresses, as a fraction of the picture's
//!   width (the address square is the picture: each end chart's home window at zoom 1 is the unit square). It is read
//!   in px at 512, 1024 and 1920 wide, each at that picture's own width, from the same run.
//! - *Seeded pixels.* `SEED` draws 16 addresses per pair in `[0.1, 0.9]²` by splitmix64. Each is a pixel of the start
//!   chart (the blend at `s = 0`); a pixel whose decode has a mass under `1e-3` or a non-finite block is redrawn.
//! - *A pinned trace.* The pixel's decoded masses (normalised to sum 1) give one Lagrange fixture of each member, the
//!   circular and the elliptic (`e = 0.5`), at `DIVISIONS` boundaries per period, horizon one period; its boundary
//!   states, the fixture's own output steps, are integrated once and placed again at every `s`, from the seeds
//!   (previous vertex's point, the window centre, the pixel).
//! - *P2.* Per vertex placed at both, the distance between its point at `s = 0` and at `s = 1e-6`, and, apart, at
//!   `s = 1` and at `s = 1 − 1e-6`: median and worst, as a fraction of width and in px.
//! - *P4.* At `s = 0.25`, `0.5`, `0.75`: the distribution (min, median, p90, p99, max) of the distances between
//!   neighbouring vertices placed, as a fraction of width; the share over 8 px at each picture size, against the same
//!   share of the trace placed on each end chart (`s = 0` and `s = 1`); the median and worst residual.
//! - *P3.* `P3_VERTICES` = 5000 placed in sequence, one thread, each from the previous point: a trace a long
//!   session draws (a few thousand vertices fills a full-width picture several times over). Warm: one untimed run,
//!   then the slowest of five. The time per vertex is that over the vertices.
//!
//! **Labels, read against these references, never gated.** *PASS*: P2's worst jump at an end is at most 1 px at 1920
//! (`1/1920` of width); P4's blend share over 8 px at each size is at most the larger of the two ends' shares.
//! *EXPLAINED DIVERGENCE*: the reference is exceeded, and, for P2 between `s = 0` and `1e-6`, the end read by the
//! nearest point (the blend's own route) agrees with `1e-6` to the reference, so the jump is the encode route's against
//! the nearest point's; in any other P2 row every vertex over the reference lies at a fold; for P4,
//! the blend's share falls to the references' once the gaps that touch a vertex placed at a fold are removed.
//! *UNEXPLAINED* otherwise. Two diagnostics read beside the labels: P2 with the start end read by the nearest point
//! (the route difference between the encode and the blend), and each vertex placed alone from 25 seeds (a continuation
//! in a local minimum); P4's blend share is also EXPLAINED where the 25-seed gaps meet the references.
//!
//! *Unplaced tally (diagnostic, no pass line; criterion written before its run).* Per pair, for the traces at
//! `s = 0`, `s = 1e-6` and each blend share, the vertices by outcome: placed, placed but not finite, `Left`,
//! `IllConditioned`. The tally is complete when its four counts sum to the vertices placed; a tally that drops an
//! outcome fails that sum.
//!
//! The plan is unclear here on three points; chose (1) the Lagrange fixtures, one member pair per pixel, taking the
//! pixel's masses, because a fixture refuses any other start and the figure-eight's quantum is its period (every
//! boundary is its start, one distinct vertex, no gaps); (2) the gap as the address distance, a picture taken square
//! at every size, because the unit is a fraction of width; (3) the trace length 5000.

use engine::blend_place::{place_blend, BlendMap};
use engine::contract::sim_config::Plane;
use engine::path::blend::{Blend, ChartLeaves, LatentLeaves, Leaves, Pixel};
use engine::path::{BlendPath, View};
use engine::trajectory::{Lagrange, Member, Trajectory};
use kernel::chart::lock_solve::{Damping, Map as _, Spec};
use kernel::chart::{InvariantLE, Latent, ShapeSphere};
use kernel::decode::Ic;
use kernel::encode::place::{blocks, Nearest, Place, Reading, Settings, Status};
use kernel::generated::links::{Defaults, LinkParams};
use std::fmt::Write as _;
use std::time::Instant;
use validation::first_slice::{Preset, GRIDS};
use validation::negative_control;

use crate::path_shim;
use path_shim::sim_of;

const SEED: u64 = 0x2100_5EED_0000_0001;
const PIXELS: usize = 16;
const DIVISIONS: f64 = 256.0;
const ECCENTRICITY: f64 = 0.5;
const DELTA: f64 = 1e-6;
const SHARES: [f64; 3] = [0.25, 0.5, 0.75];
const WIDTHS: [f64; 3] = [512.0, 1024.0, 1920.0];
const GAP_PX: f64 = 8.0;
const P3_VERTICES: usize = 5000;
const P3_RUNS: usize = 5;
const TOLERANCE: f64 = 128.0 * f64::EPSILON;
const STEP: f64 = 1e-6;
const SIDE: usize = 64;
/// One pixel at the widest picture, as a fraction of width: P2's reference.
const ONE_PX: f64 = 1.0 / 1920.0;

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

// ── The two pairs ──────────────────────────────────────────────────────────────────────────────────────────────────

trait Pair {
    fn name(&self) -> &'static str;
    fn blend(&self, s: f64) -> Blend;
    /// The vertices of `states` placed on the blend frame at `s`, from `start`.
    fn place_with(
        &self,
        blend: &Blend,
        states: &[Ic<f64>],
        start: [f64; 2],
        mode: Mode,
    ) -> Vec<Vertex>;
    /// The distance, in the block metric, from `ic` to the blend's image at `point`.
    fn residual_at(&self, blend: &Blend, ic: &Ic<f64>, point: [f64; 2]) -> Option<f64>;
    fn place(&self, blend: &Blend, states: &[Ic<f64>], start: [f64; 2]) -> Vec<Vertex> {
        self.place_with(blend, states, start, Mode::Chain)
    }
    /// The state of the start chart's pixel `at`.
    fn pixel(&self, at: [f64; 2]) -> Option<Ic<f64>>;
}

/// How a trace is placed: each vertex from the previous one's point (what a trace does); the same, with the ends read
/// by the blend's nearest point too (the route difference at `s = 0` and `1`); each vertex alone, from a 5 × 5 grid
/// of seeds (a continuation stuck in a local minimum shows against it).
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Chain,
    NearestChain,
    Grid,
}

struct Frame<L, A, B> {
    name: &'static str,
    zero: Blend,
    leaves: L,
    ends: (A, B),
}

#[derive(Clone, Copy, Debug)]
struct Vertex {
    point: [f64; 2],
    residual: f64,
    /// More than one point within tolerance: the chart folds here.
    folded: bool,
    /// Placed, finite.
    ok: bool,
    status: Status,
}

impl<L: Leaves, A: Place, B: Place> Pair for Frame<L, A, B> {
    fn name(&self) -> &'static str {
        self.name
    }

    fn blend(&self, s: f64) -> Blend {
        self.zero.at(s).expect("a share in [0, 1]")
    }

    fn place_with(
        &self,
        blend: &Blend,
        states: &[Ic<f64>],
        start: [f64; 2],
        mode: Mode,
    ) -> Vec<Vertex> {
        let spec = settings();
        let map = BlendMap {
            blend,
            leaves: &self.leaves,
            step: STEP,
        };
        let mut grid = [[0.0; 2]; 25];
        for (k, g) in grid.iter_mut().enumerate() {
            *g = [0.1 + 0.2 * (k % 5) as f64, 0.1 + 0.2 * (k / 5) as f64];
        }
        let mut prev = start;
        states
            .iter()
            .map(|ic| {
                let (point, residual, count, status) = match mode {
                    Mode::Grid => {
                        let p = place_blend::<Defaults, _, _, _, 25>(
                            blend,
                            &self.leaves,
                            (&self.ends.0, &self.ends.1),
                            STEP,
                            ic,
                            &grid,
                            &spec,
                        );
                        (p.point, p.residual, p.count, p.status)
                    }
                    Mode::NearestChain => {
                        let seeds = [prev, [0.5, 0.5], start];
                        let p = Nearest(BlendMap { ..map }).place::<Defaults, 3>(ic, &seeds, &spec);
                        (p.point, p.residual, p.count, p.status)
                    }
                    Mode::Chain => {
                        let seeds = [prev, [0.5, 0.5], start];
                        let p = place_blend::<Defaults, _, _, _, 3>(
                            blend,
                            &self.leaves,
                            (&self.ends.0, &self.ends.1),
                            STEP,
                            ic,
                            &seeds,
                            &spec,
                        );
                        (p.point, p.residual, p.count, p.status)
                    }
                };
                let ok = status == Status::Placed
                    && point.iter().all(|c| c.is_finite())
                    && residual.is_finite();
                if ok {
                    prev = point;
                }
                Vertex {
                    point,
                    residual,
                    folded: count > 1,
                    ok,
                    status,
                }
            })
            .collect()
    }

    fn residual_at(&self, blend: &Blend, ic: &Ic<f64>, point: [f64; 2]) -> Option<f64> {
        let v = BlendMap {
            blend,
            leaves: &self.leaves,
            step: STEP,
        }
        .value(point)?;
        let t = blocks(ic);
        Some(
            v.iter()
                .zip(&t)
                .map(|(a, b)| (a - b) * (a - b))
                .sum::<f64>()
                .sqrt(),
        )
    }

    fn pixel(&self, at: [f64; 2]) -> Option<Ic<f64>> {
        match self.zero.decode(&self.leaves, at) {
            Ok(Pixel::State { decoded, .. })
                if blocks(&decoded.ic).iter().all(|c| c.is_finite()) =>
            {
                Some(decoded.ic)
            }
            _ => None,
        }
    }
}

fn plane_of(chart: &Latent<f32>) -> Plane {
    Plane {
        z0: chart.z0.map(f64::from),
        q1: chart.q1.map(f64::from),
        q2: chart.q2.map(f64::from),
    }
}

type Leaf1 = (
    LatentLeaves<Defaults>,
    ChartLeaves<ShapeSphere<f32>, Defaults>,
);

/// The latent chart to the exponential-map sphere.
fn pair1() -> Frame<Leaf1, Latent<f64>, ShapeSphere<f32>> {
    let latent = <Latent<f32> as Preset>::quad(GRIDS[0], [SIDE, SIDE]);
    let sphere = <ShapeSphere<f32> as Preset>::quad(GRIDS[0], [SIDE, SIDE]);
    let plane = plane_of(&latent.chart);
    let mut sim = sim_of(&plane);
    sim.chart.window = sphere.window;
    let to = View::kernel(&sphere.chart, sim).expect("a registry chart");
    let zero =
        Blend::new(View::latent(sim_of(&plane)), to, BlendPath::BlockLine, 0.0).expect("a blend");
    Frame {
        name: "latent to shape sphere",
        zero,
        leaves: (
            LatentLeaves::new(),
            ChartLeaves::new(sphere.chart).expect("a registry chart"),
        ),
        ends: (
            Latent {
                z0: plane.z0,
                q1: plane.q1,
                q2: plane.q2,
            },
            sphere.chart,
        ),
    }
}

type Leaf2 = (
    ChartLeaves<InvariantLE<f32>, Defaults>,
    ChartLeaves<ShapeSphere<f32>, Defaults>,
);

/// The `(L_z, E)` chart to the exponential-map sphere.
fn pair2() -> Frame<Leaf2, InvariantLE<f32>, ShapeSphere<f32>> {
    let invariant = <InvariantLE<f32> as Preset>::quad(GRIDS[0], [SIDE, SIDE]);
    let sphere = <ShapeSphere<f32> as Preset>::quad(GRIDS[0], [SIDE, SIDE]);
    let plane = plane_of(&<Latent<f32> as Preset>::quad(GRIDS[0], [SIDE, SIDE]).chart);
    let mut from = sim_of(&plane);
    from.chart.window = invariant.window;
    let mut to = sim_of(&plane);
    to.chart.window = sphere.window;
    let a = View::kernel(&invariant.chart, from).expect("a registry chart");
    let b = View::kernel(&sphere.chart, to).expect("a registry chart");
    let zero = Blend::new(a, b, BlendPath::BlockLine, 0.0).expect("a blend");
    Frame {
        name: "(L_z, E) to shape sphere",
        zero,
        leaves: (
            ChartLeaves::new(invariant.chart).expect("a registry chart"),
            ChartLeaves::new(sphere.chart).expect("a registry chart"),
        ),
        ends: (invariant.chart, sphere.chart),
    }
}

// ── The traces ─────────────────────────────────────────────────────────────────────────────────────────────────────

struct Trace {
    start: [f64; 2],
    states: Vec<Ic<f64>>,
}

fn splitmix(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn unit(state: &mut u64) -> f64 {
    (splitmix(state) >> 11) as f64 / (1u64 << 53) as f64
}

/// The boundary states of `member` at `masses` over `periods` periods, `divisions` boundaries per period.
fn states_of(masses: [f64; 3], member: Member, divisions: f64, periods: f64) -> Vec<Ic<f64>> {
    let lagrange = Lagrange::new(masses, member, divisions);
    let period = lagrange.period().expect("a periodic member");
    let trajectory =
        Trajectory::new(&lagrange, lagrange.start(), periods * period).expect("a trajectory");
    (0..=trajectory.last())
        .map(|k| trajectory.state(k).expect("a boundary"))
        .collect()
}

/// The 16 seeded pixels of `pair` and the traces of each (circular, elliptic).
fn traces(pair: &dyn Pair, seed: u64, pixels_wanted: usize) -> Vec<Trace> {
    let mut state = seed;
    let mut out = Vec::new();
    let mut pixels = 0;
    while pixels < pixels_wanted {
        let at = [0.1 + 0.8 * unit(&mut state), 0.1 + 0.8 * unit(&mut state)];
        let Some(ic) = pair.pixel(at) else { continue };
        let total: f64 = ic.m.iter().sum();
        let m = ic.m.map(|x| x / total);
        if !m.iter().all(|x| x.is_finite() && *x >= 1e-3) {
            continue;
        }
        pixels += 1;
        for member in [Member::Circular, Member::Elliptic { e: ECCENTRICITY }] {
            out.push(Trace {
                start: at,
                states: states_of(m, member, DIVISIONS, 1.0),
            });
        }
    }
    out
}

fn par<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let chunk = items.len().div_ceil(4).max(1);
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

/// Every trace placed on `pair` at `s`: one `Vec<Vertex>` a trace.
fn placed(pair: &dyn Pair_, blend: &Blend, traces: &[Trace], mode: Mode) -> Vec<Vec<Vertex>> {
    par(traces, |t| pair.place_with(blend, &t.states, t.start, mode))
}

/// `Pair` and `Sync`, for the worker threads.
trait Pair_: Pair + Sync {}
impl<T: Pair + Sync> Pair_ for T {}

// ── The statistics ─────────────────────────────────────────────────────────────────────────────────────────────────

fn distance(a: [f64; 2], b: [f64; 2]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

fn quantile(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return f64::NAN;
    }
    sorted[((sorted.len() - 1) as f64 * q).round() as usize]
}

fn sorted(mut v: Vec<f64>) -> Vec<f64> {
    v.sort_by(f64::total_cmp);
    v
}

/// The distances between neighbouring vertices both placed.
fn gaps(traces: &[Vec<Vertex>]) -> Vec<f64> {
    traces
        .iter()
        .flat_map(|t| {
            t.windows(2)
                .filter(|w| w[0].ok && w[1].ok)
                .map(|w| distance(w[0].point, w[1].point))
        })
        .collect()
}

/// The share of `gaps` over `GAP_PX` px at a picture `width` px wide.
fn share_over(gaps: &[f64], width: f64) -> f64 {
    if gaps.is_empty() {
        return f64::NAN;
    }
    gaps.iter().filter(|g| **g * width > GAP_PX).count() as f64 / gaps.len() as f64
}

/// `(jump, end residual, folded at either)` per vertex placed at both.
fn jumps(a: &[Vec<Vertex>], b: &[Vec<Vertex>]) -> Vec<(f64, f64, bool)> {
    a.iter()
        .zip(b)
        .flat_map(|(x, y)| {
            x.iter()
                .zip(y)
                .filter(|(p, q)| p.ok && q.ok)
                .map(|(p, q)| (distance(p.point, q.point), p.residual, p.folded || q.folded))
        })
        .collect()
}

fn px(fraction: f64) -> String {
    WIDTHS
        .iter()
        .map(|w| format!("{:.4}", fraction * w))
        .collect::<Vec<_>>()
        .join(" / ")
}

// ── The report ─────────────────────────────────────────────────────────────────────────────────────────────────────

struct Run {
    report: String,
    worst_p2_at_zero: f64,
}

/// One pair's P2 and P4. `displaced` places the second reading of P2 at `s = 0.5`, not `DELTA`: the harness's
/// sensitivity arm.
fn measure(pair: &dyn Pair_, displaced: bool, pixels: usize) -> Run {
    let mut out = String::new();
    let traces = traces(pair, SEED, pixels);
    let vertices: usize = traces.iter().map(|t| t.states.len()).sum();
    let at = |s: f64| placed(pair, &pair.blend(s), &traces, Mode::Chain);
    let zero_nearest = placed(pair, &pair.blend(0.0), &traces, Mode::NearestChain);
    let (zero, one) = (at(0.0), at(1.0));
    let near_zero = at(if displaced { 0.5 } else { DELTA });
    let near_one = at(1.0 - DELTA);
    writeln!(out, "### {}\n", pair.name()).unwrap();
    writeln!(out, "{} traces, {vertices} vertices.\n", traces.len()).unwrap();
    let mut worst_at_zero = 0.0;
    let nearest_agrees = jumps(&zero_nearest, &near_zero)
        .iter()
        .all(|j| j.0 <= ONE_PX);
    writeln!(out, "**P2** (jump between the end and the end ± 1e-6; fraction of width, then px at 512 / 1024 / 1920)\n").unwrap();
    for (label, end, near) in [
        ("s = 0 vs 1e-6", &zero, &near_zero),
        (
            "s = 0 read by the nearest point vs 1e-6",
            &zero_nearest,
            &near_zero,
        ),
        ("s = 1 vs 1 − 1e-6", &one, &near_one),
    ] {
        let all = jumps(end, near);
        let total: usize = end.iter().map(Vec::len).sum();
        let d = sorted(all.iter().map(|j| j.0).collect());
        let (median, worst) = (quantile(&d, 0.5), quantile(&d, 1.0));
        if label.starts_with("s = 0") {
            worst_at_zero = worst;
        }
        let over: Vec<_> = all.iter().filter(|j| j.0 > ONE_PX).collect();
        let explained = if label.starts_with("s = 0 vs") {
            nearest_agrees || over.iter().all(|j| j.2)
        } else {
            over.iter().all(|j| j.2)
        };
        let label_of = if over.is_empty() {
            "PASS"
        } else if explained {
            "EXPLAINED DIVERGENCE"
        } else {
            "UNEXPLAINED"
        };
        let on_image: Vec<f64> = sorted(
            all.iter()
                .filter(|j| j.1 <= TOLERANCE)
                .map(|j| j.0)
                .collect(),
        );
        writeln!(
            out,
            "- {label}: {} of {total} vertices placed at both; median {:.3e} ({} px), worst {:.3e} ({} px); {} over 1 px at 1920; end residual: {} vertices on the image (within {TOLERANCE:.2e}), their worst jump {:.3e}; {label_of}",
            all.len(),
            median,
            px(median),
            worst,
            px(worst),
            over.len(),
            on_image.len(),
            quantile(&on_image, 1.0),
        )
        .unwrap();
    }
    writeln!(out, "\n**Unplaced, by outcome**\n").unwrap();
    out.push_str(&tally_line("s = 0", &zero));
    out.push_str(&tally_line("s = 1e-6", &near_zero));
    out.push_str(&tally_line("s = 1", &one));
    for s in SHARES {
        out.push_str(&tally_line(
            &format!("s = {s}"),
            &placed(pair, &pair.blend(s), &traces, Mode::Chain),
        ));
    }
    writeln!(
        out,
        "\n**P4** (gaps between neighbouring vertices, fraction of width)\n"
    )
    .unwrap();
    let (a_gaps, b_gaps) = (sorted(gaps(&zero)), sorted(gaps(&one)));
    for (label, g) in [("end A (s = 0)", &a_gaps), ("end B (s = 1)", &b_gaps)] {
        writeln!(
            out,
            "- {label}: {} gaps; min {:.3e}, median {:.3e}, p90 {:.3e}, p99 {:.3e}, max {:.3e}; share over 8 px at 512 / 1024 / 1920: {}",
            g.len(),
            quantile(g, 0.0),
            quantile(g, 0.5),
            quantile(g, 0.9),
            quantile(g, 0.99),
            quantile(g, 1.0),
            shares(g),
        )
        .unwrap();
    }
    for s in SHARES {
        let on_blend = placed(pair, &pair.blend(s), &traces, Mode::Chain);
        let g = sorted(gaps(&on_blend));
        let r = sorted(
            on_blend
                .iter()
                .flatten()
                .filter(|v| v.ok)
                .map(|v| v.residual)
                .collect(),
        );
        let placed_count = r.len();
        let total: usize = on_blend.iter().map(Vec::len).sum();
        let within = |g: &[f64]| {
            WIDTHS
                .iter()
                .all(|w| share_over(g, *w) <= share_over(&a_gaps, *w).max(share_over(&b_gaps, *w)))
        };
        let clear = sorted(
            on_blend
                .iter()
                .flat_map(|t| t.windows(2))
                .filter(|w| w[0].ok && w[1].ok && !(w[0].folded || w[1].folded))
                .map(|w| distance(w[0].point, w[1].point))
                .collect(),
        );
        let alone = placed(pair, &pair.blend(s), &traces, Mode::Grid);
        let alone_gaps = sorted(gaps(&alone));
        let lower: Vec<f64> = sorted(
            on_blend
                .iter()
                .flatten()
                .zip(alone.iter().flatten())
                .filter(|(c, g)| c.ok && g.ok)
                .map(|(c, g)| c.residual - g.residual)
                .collect(),
        );
        let stuck = lower.iter().filter(|d| **d > 1e-6).count();
        // For each gap over 8 px at 512: how much worse the vertex's own state is shown by the neighbour's point
        // than by its own, relative to its own residual; near 0 is a tie between two branches of the nearest point.
        let mut ties = Vec::new();
        for (t, trace) in on_blend.iter().enumerate() {
            for k in 1..trace.len() {
                let (a, b) = (&trace[k - 1], &trace[k]);
                if a.ok && b.ok && distance(a.point, b.point) * WIDTHS[0] > GAP_PX {
                    if let Some(r) = pair.residual_at(&pair.blend(s), &traces[t].states[k], a.point)
                    {
                        ties.push((r - b.residual) / b.residual);
                    }
                }
            }
        }
        let ties = sorted(ties);
        let label_of = if within(&g) {
            "PASS"
        } else if within(&clear) {
            "EXPLAINED DIVERGENCE (the excess touches folds)"
        } else if within(&alone_gaps) {
            "EXPLAINED DIVERGENCE (the continuation sat in a local minimum the 25 seeds leave)"
        } else {
            "UNEXPLAINED"
        };
        let folded = on_blend.iter().flatten().filter(|v| v.folded).count();
        writeln!(
            out,
            "- blend s = {s}: {placed_count} of {total} vertices placed ({folded} at a fold); {} gaps; min {:.3e}, median {:.3e}, p90 {:.3e}, p99 {:.3e}, max {:.3e}; share over 8 px at 512 / 1024 / 1920: {}; residual median {:.3e}, worst {:.3e}; {label_of}",
            g.len(),
            quantile(&g, 0.0),
            quantile(&g, 0.5),
            quantile(&g, 0.9),
            quantile(&g, 0.99),
            quantile(&g, 1.0),
            shares(&g),
            quantile(&r, 0.5),
            quantile(&r, 1.0),
        )
        .unwrap();
        writeln!(
            out,
            "  - each vertex alone from 25 seeds: {} gaps, max {:.3e}, share over 8 px at 512 / 1024 / 1920: {}; {stuck} vertices where the 25 seeds find a residual lower by over 1e-6 (the difference: median {:.1e}, max {:.1e}); {} gaps over 8 px at 512 in the continuation, each vertex shown by the previous point costs a relative excess of median {:.1e}, max {:.1e} over its own residual",
            alone_gaps.len(),
            quantile(&alone_gaps, 1.0),
            shares(&alone_gaps),
            quantile(&lower, 0.5),
            quantile(&lower, 1.0),
            ties.len(),
            quantile(&ties, 0.5),
            quantile(&ties, 1.0),
        )
        .unwrap();
    }
    for (label, end) in [("end A", &zero), ("end B", &one)] {
        let r = sorted(
            end.iter()
                .flatten()
                .filter(|v| v.ok)
                .map(|v| v.residual)
                .collect(),
        );
        writeln!(
            out,
            "- {label} residual: median {:.3e}, worst {:.3e}",
            quantile(&r, 0.5),
            quantile(&r, 1.0)
        )
        .unwrap();
    }
    Run {
        report: out,
        worst_p2_at_zero: worst_at_zero,
    }
}

/// The vertices of `traces` by outcome: placed, placed but not finite, `Left`, `IllConditioned`.
fn tally(traces: &[Vec<Vertex>], skip_ill: bool) -> [usize; 4] {
    let mut n = [0; 4];
    for v in traces.iter().flatten() {
        match (v.status, v.ok) {
            (Status::Placed, true) => n[0] += 1,
            (Status::Placed, false) => n[1] += 1,
            (Status::Left, _) => n[2] += 1,
            (Status::IllConditioned, _) if !skip_ill => n[3] += 1,
            _ => {}
        }
    }
    n
}

fn tally_line(label: &str, traces: &[Vec<Vertex>]) -> String {
    let n = tally(traces, false);
    let total: usize = traces.iter().map(Vec::len).sum();
    assert_eq!(n.iter().sum::<usize>(), total, "the tally misses vertices");
    format!(
        "- {label}: {total} vertices: {} placed, {} placed not finite, {} left, {} ill-conditioned\n",
        n[0], n[1], n[2], n[3]
    )
}

fn shares(g: &[f64]) -> String {
    WIDTHS
        .iter()
        .map(|w| format!("{:.4}", share_over(g, *w)))
        .collect::<Vec<_>>()
        .join(" / ")
}

/// P3 on `pair` at `s = 0.5`: the slowest of five warm runs, in seconds, and the vertices placed.
fn p3(pair: &dyn Pair_, count: usize) -> (f64, usize, usize) {
    let masses = [0.3, 0.3, 0.4];
    let lagrange = Lagrange::new(
        masses,
        Member::Elliptic { e: ECCENTRICITY },
        count as f64 / 4.0,
    );
    let horizon = 5.0 * lagrange.period().expect("periodic");
    let trajectory = Trajectory::new(&lagrange, lagrange.start(), horizon).expect("a trajectory");
    let states: Vec<Ic<f64>> = (0..count as u64)
        .map(|k| trajectory.state(k).expect("a boundary"))
        .collect();
    let blend = pair.blend(0.5);
    let _ = pair.place(&blend, &states, [0.5, 0.5]);
    let mut slowest: f64 = 0.0;
    let mut n = 0;
    for _ in 0..P3_RUNS {
        let t = Instant::now();
        let v = pair.place(&blend, &states, [0.5, 0.5]);
        slowest = slowest.max(t.elapsed().as_secs_f64());
        n = v.iter().filter(|x| x.ok).count();
    }
    (slowest, n, states.len())
}

fn timing(count: usize) -> String {
    let mut out = String::from("### P3: time to place a trace on a blend frame, s = 0.5\n\n");
    for pair in [&pair1() as &dyn Pair_, &pair2()] {
        let (seconds, placed, _) = p3(pair, count);
        writeln!(
            out,
            "- {}: {count} vertices ({placed} placed), slowest of {P3_RUNS} warm runs {seconds:.4} s, {:.1} µs per vertex (one thread; no pass line)",
            pair.name(),
            1e6 * seconds / count as f64
        )
        .unwrap();
    }
    out
}

/// The full run (16 pixels, 5000 vertices) where `TRACE_FULL` is set; a small one otherwise, so that an unoptimised
/// test run stays short. The report is the full run's.
fn config() -> (usize, usize) {
    if std::env::var_os("TRACE_FULL").is_some() {
        (PIXELS, P3_VERTICES)
    } else {
        (1, 100)
    }
}

fn write_report(body: &str) {
    println!("{body}");
    if let Ok(path) = std::env::var("TRACE_REPORT_OUT") {
        std::fs::write(path, body).expect("the report path is writable");
    }
}

// ── The tests ──────────────────────────────────────────────────────────────────────────────────────────────────────

/// The harness reads known gaps in the right unit: a trace of known spacing, and a known displacement.
fn units(width_for_px: f64) {
    let line = |dx: f64, n: usize| -> Vec<Vertex> {
        (0..n)
            .map(|k| Vertex {
                point: [0.1 + dx * k as f64, 0.5],
                residual: 0.0,
                folded: false,
                ok: true,
                status: Status::Placed,
            })
            .collect()
    };
    // 10 gaps of 5/1024 and 10 of 9/1024 of the width: over 8 px at 1024 are exactly the second ten.
    let mut t = line(5.0 / 1024.0, 11);
    let last = t[10].point[0];
    let template = t[0];
    t.extend((1..=10).map(|k| Vertex {
        point: [last + 9.0 / 1024.0 * k as f64, 0.5],
        ..template
    }));
    let g = gaps(&[t]);
    assert_eq!(g.len(), 20);
    let share = share_over(&g, width_for_px);
    assert!(
        (share - 0.5).abs() < 1e-12,
        "the share over 8 px at {width_for_px} wide is {share}, not the 0.5 of the known gaps"
    );
    // 3 px at 1024 wide is a displacement of 3/1024, read as 3 px at that width.
    let moved = jumps(
        &[line(0.0, 4)],
        &[line(0.0, 4)
            .into_iter()
            .map(|v| Vertex {
                point: [v.point[0] + 3.0 / 1024.0, 0.5],
                ..v
            })
            .collect()],
    );
    assert!(
        (moved[0].0 * width_for_px - 3.0).abs() < 1e-9,
        "a displacement of 3 px at 1024 wide reads as {} px at {width_for_px}",
        moved[0].0 * width_for_px
    );
}

#[test]
fn trace_measurements_units() {
    units(1024.0);
}

negative_control!(
    trace_measurements_units,
    "a picture width other than the one the gaps were built at must misread the share and the displacement",
    expected = "the share over 8 px at",
    units(512.0)
);

/// The P2 reading sees a real displacement: the second reading at `s = 0.5` is 1 px or more at 512 on the first
/// pair; with `displaced` false it is the 1e-6 reading and the check does not apply.
fn sensitivity(displaced: bool) {
    let pair = pair1();
    let run = measure(&pair, displaced, config().0);
    assert!(
        run.worst_p2_at_zero * 512.0 >= 1.0,
        "the jump to the second reading is {:.3e} px at 512: the harness did not see a displacement",
        run.worst_p2_at_zero * 512.0
    );
}

#[test]
fn trace_measurements_report() {
    let mut body = String::from("## Traces on a blend: P2, P4 and P3\n\n");
    sensitivity(true);
    for pair in [&pair1() as &dyn Pair_, &pair2()] {
        let run = measure(pair, false, config().0);
        assert!(
            run.report.contains("vertices placed"),
            "the report has no placement counts"
        );
        body.push_str(&run.report);
        body.push('\n');
    }
    body.push_str(&timing(config().1));
    write_report(&body);
}

negative_control!(
    trace_measurements_report,
    "a second reading identical to the first (no displacement) must trip the harness's sensitivity check",
    expected = "the harness did not see a displacement",
    sensitivity(false)
);

/// P3's trace is the length the run states: the trace handed to the timing holds exactly that many states.
fn length(stated: usize) {
    let (seconds, _, held) = p3(&pair1(), config().1);
    assert!(seconds > 0.0);
    assert_eq!(
        held, stated,
        "the timed trace holds {held} vertices, not the stated {stated}"
    );
}

#[test]
fn trace_p3_length() {
    length(config().1);
}

negative_control!(
    trace_p3_length,
    "a stated length one over the trace's must fail the length check",
    expected = "not the stated",
    length(config().1 + 1)
);

#[test]
fn trace_tally_is_complete() {
    let v = |status| Vertex {
        point: [0.5, 0.5],
        residual: 0.0,
        folded: false,
        ok: status == Status::Placed,
        status,
    };
    let t = [vec![
        v(Status::Placed),
        v(Status::Left),
        v(Status::IllConditioned),
    ]];
    assert_eq!(tally(&t, false).iter().sum::<usize>(), 3);
}

negative_control!(
    trace_tally_is_complete,
    "a tally that drops an outcome must not sum to the vertices",
    expected = "assertion `left == right` failed",
    {
        let v = |status| Vertex {
            point: [0.5, 0.5],
            residual: 0.0,
            folded: false,
            ok: false,
            status,
        };
        let t = [vec![v(Status::IllConditioned), v(Status::Left)]];
        assert_eq!(tally(&t, true).iter().sum::<usize>(), 2);
    }
);
