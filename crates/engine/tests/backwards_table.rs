//! The backwards table on the CPU (`engine::backwards_table`).
//!
//! - `backwards_table_cpu`: for the latent chart, the shape sphere's exponential map and the `(L_z, E)` chart, a table of
//!   64 × 64 nodes with 64 × 64 key cells and a scan of 16 returns every forward node to its own cell by each route, and
//!   the time reverse of every node is found as itself. Measured beside it (reported, never asserted): at `t = 0` and
//!   after a run, 256 × 256 samples, the share a route answers worse than an exhaustive search of the same table, and
//!   the round trip's error in cells.
//! - `backwards_table_blend`: the latent chart to the exponential-map sphere at `s = 0.25, 0.5, 0.75`, tables of 64 and
//!   128, scan 16, 256 × 256 samples at `t = 0`: the wrong share by route, and the folded share by the signed fold
//!   indicator. Every node returns to its own cell on every blend too.
//! - `backwards_table_size_gauge`: states on each chart's image, each also taken at a size `I ≠ 1`: the node found at
//!   `I ≠ 1` is the one found at `I = 1`, and the found node's decode is the state's canonical form.
//!
//! **Criteria, written before any run.**
//!
//! 1. *Gate.* Every forward node returns to its own cell: the query of node `i`'s own value finds distance exactly 0 and
//!    node `i`, or a node of the same value bit for bit (the chart's clamped or saturated edges decode many nodes to one
//!    state, so a duplicate stands for the node). By each of the baked route, the scan and the exhaustive search. The
//!    control is a table off by one node.
//! 2. *Measurement, `backwards_table_cpu`.* PASS if the scan's wrong share at `t = 0` is at most the prototype's figure
//!    for the kind of chart, plus half a unit of the figure's last printed digit: 0.00 % (so at most 0.005 %) on the
//!    latent chart and the sphere, 0.12 % (at most 0.125 %) on `(L_z, E)`. EXPLAINED DIVERGENCE if worse with a named
//!    cause; else UNEXPLAINED. A wrong answer is a node whose value is farther from the query than the exhaustive
//!    search's. An outside figure: reported, never blocking. After a run (horizon 1, every eighth sample on each axis,
//!    which is 32 × 32 states, for cost): reported, none asserted.
//! 3. *Measurement, `backwards_table_blend`.* PASS if the scan's wrong share outside folded cells is at most 0.005 % (the
//!    plain charts' 0.00 %). EXPLAINED DIVERGENCE if the excess lies in folded cells or has another named cause. A
//!    sample is in a folded cell where its own node is on the fold indicator's minority side or its key cell is folded.
//!    Positive control: a table off by one node must raise the scan's wrong share, or the run is void.
//! 4. *Size gauge.* The node found at `I ≠ 1` is the node found at `I = 1`, at distance at most `1e-9` in the blocks'
//!    metric, and the found node's decode equals the state's canonical form within `1e-9` in every coordinate. The scale
//!    gauge's rounding is about `1e-15`, and the unrescaled lookup misses by order 1, so the tolerance sits between them
//!    with room each side. The control is the lookup of the unrescaled state.

use engine::backwards_table::{forward_of, reversed, state_blocks, Found, Route, Table};
use engine::contract::sim_config::{Plane, SimConfig, Window};
use engine::decode_dispatch::decode_only_with;
use engine::first_slice::Quad;
use engine::path::blend::{fold_indicator, Blend, Blocks, ChartLeaves, Forward, LatentLeaves};
use engine::path::{BlendPath, View};
use engine::trajectory::{Integrated, Trajectory};
use kernel::canon;
use kernel::chart::shape_sphere::{ShapeMap, ShapeSphere};
use kernel::chart::{InvariantLE, Latent};
use kernel::decode::{Degenerate, Ic};
use kernel::generated::links::Defaults;
use validation::first_slice::{Preset, GRIDS, SIDE};
use validation::negative_control;

use crate::path_shim;
use path_shim::sim_of;

const SCAN: usize = 16;
const TABLE: usize = 64;
const THREADS: usize = 4;

/// The plane's decode at a chart address: the canonical state and its tag.
type Decode = Box<dyn Fn([f64; 2]) -> Option<(Ic<f64>, Option<Degenerate>)> + Sync>;

struct Case {
    name: &'static str,
    /// The prototype's wrong share, in percent.
    prototype: f64,
    decode: Decode,
}

impl Case {
    fn forward(&self, p: [f64; 2]) -> Option<[f64; 9]> {
        (self.decode)(p).and_then(|(ic, tag)| forward_of(&ic, tag))
    }

    fn table(&self, side: usize) -> Table {
        Table::bake(side, side, |p| self.forward(p))
    }
}

fn plain<C: Preset + Sync + Send + 'static>(name: &'static str, prototype: f64) -> Case {
    let quad: Quad<C> = C::quad(GRIDS[0], [SIDE, SIDE]);
    let key: SimConfig = quad.sim_key();
    Case {
        name,
        prototype,
        decode: Box::new(move |[s, t]| {
            let out =
                decode_only_with::<C, Defaults>(&quad.chart, quad.window.at(s, t), &key, None)
                    .ok()?;
            Some((out.ic, out.degenerate))
        }),
    }
}

fn cases() -> Vec<Case> {
    vec![
        plain::<Latent<f32>>("latent", 0.0),
        plain::<ShapeSphere<f32>>("shape sphere, exponential map", 0.0),
        plain::<InvariantLE<f32>>("(L_z, E)", 0.12),
    ]
}

// ── helpers ────────────────────────────────────────────────────────────────────────────────────────────────────────

/// `f` of each item, on `THREADS` threads, in order.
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

/// The values of a table's nodes.
fn values(table: &Table) -> Vec<Option<[f64; 9]>> {
    (0..table.side() * table.side())
        .map(|k| table.node(k).copied())
        .collect()
}

/// A table with each node holding the next node's value: off by one node.
fn off_by_one(table: &Table) -> Table {
    let v = values(table);
    let n = v.len();
    Table::from_nodes(
        table.side(),
        table.keys(),
        (0..n).map(|k| v[(k + 1) % n]).collect(),
    )
}

/// Gate: every node's own value returns to the node, by each route.
fn check_own_cell(table: &Table, truth: &[Option<[f64; 9]>]) {
    for (i, v) in truth.iter().enumerate() {
        let Some(v) = v else { continue };
        for route in [Route::Baked, Route::Scan(SCAN), Route::Exhaustive] {
            let f = table.find(v, route).expect("a filled table answers");
            let same = f.node == i || truth[f.node] == Some(*v);
            assert!(
                f.distance == 0.0 && same,
                "forward node {i} does not return to its own cell by {route:?}: found node {} at distance {}",
                f.node,
                f.distance
            );
        }
    }
}

/// The distance from `q` to `v`.
fn distance(q: &[f64; 9], v: &[f64; 9]) -> f64 {
    q.iter()
        .zip(v)
        .map(|(a, b)| (a - b) * (a - b))
        .sum::<f64>()
        .sqrt()
}

/// What a sample's search answered, and what the reference answered.
struct Answer {
    /// The exhaustive search's distance over the true table.
    best: f64,
    baked: Found,
    scan: Found,
    /// The sample's own node and key cell are folded.
    folded: bool,
}

struct Query {
    q: [f64; 9],
    point: Option<[f64; 2]>,
}

/// Every query's answers by each route of `table`, judged against the exhaustive search of `truth` (the table the
/// values came from; `table` itself unless it is the off-by-one control).
fn answers(table: &Table, truth: &Table, queries: &[Query]) -> Vec<Answer> {
    par(queries, |query| {
        let best = truth
            .find(&query.q, Route::Exhaustive)
            .expect("filled")
            .distance;
        let own = query.point.map(|p| {
            let at = |c: f64| ((c * truth.side() as f64) as usize).min(truth.side() - 1);
            at(p[1]) * truth.side() + at(p[0])
        });
        let folded =
            own.is_some_and(|k| truth.node_folded(k)) || truth.cell_folded(truth.key(&query.q));
        Answer {
            best,
            baked: table.find(&query.q, Route::Baked).expect("filled"),
            scan: table.find(&query.q, Route::Scan(SCAN)).expect("filled"),
            folded,
        }
    })
}

/// A route's answer is wrong where the node's true value is farther from the query than the exhaustive search's.
fn wrong(truth: &Table, query: &Query, a: &Answer, f: &Found) -> bool {
    match truth.node(f.node) {
        Some(v) => distance(&query.q, v) > a.best,
        None => true,
    }
}

struct Shares {
    n: usize,
    baked: f64,
    scan: f64,
    scan_outside_folds: f64,
    in_folds: f64,
    cells_mean: f64,
    cells_max: f64,
}

fn shares(truth: &Table, queries: &[Query], answers: &[Answer]) -> Shares {
    let n = queries.len();
    let mut s = Shares {
        n,
        baked: 0.0,
        scan: 0.0,
        scan_outside_folds: 0.0,
        in_folds: 0.0,
        cells_mean: 0.0,
        cells_max: 0.0,
    };
    for (q, a) in queries.iter().zip(answers) {
        s.baked += f64::from(wrong(truth, q, a, &a.baked));
        let scan_wrong = wrong(truth, q, a, &a.scan);
        s.scan += f64::from(scan_wrong);
        s.scan_outside_folds += f64::from(scan_wrong && !a.folded);
        s.in_folds += f64::from(a.folded);
        if let Some(p) = q.point {
            let at = truth.point(a.scan.node);
            let cells = (p[0] - at[0]).abs().max((p[1] - at[1]).abs()) * truth.side() as f64;
            s.cells_mean += cells;
            s.cells_max = s.cells_max.max(cells);
        }
    }
    let pct = |x: f64| 100.0 * x / n as f64;
    Shares {
        n,
        baked: pct(s.baked),
        scan: pct(s.scan),
        scan_outside_folds: pct(s.scan_outside_folds),
        in_folds: pct(s.in_folds),
        cells_mean: s.cells_mean / n as f64,
        cells_max: s.cells_max,
    }
}

/// The 256 × 256 sample points of the plane, each with the case's forward value.
fn grid_queries(forward: impl Fn([f64; 2]) -> Option<[f64; 9]> + Sync, side: usize) -> Vec<Query> {
    let points: Vec<[f64; 2]> = (0..side * side)
        .map(|k| {
            [
                ((k % side) as f64 + 0.5) / side as f64,
                ((k / side) as f64 + 0.5) / side as f64,
            ]
        })
        .collect();
    par(&points, |p| {
        forward(*p).map(|q| Query { q, point: Some(*p) })
    })
    .into_iter()
    .flatten()
    .collect()
}

fn verdict(share: f64, prototype: f64, cause: Option<&str>) -> String {
    let limit = prototype + 0.005;
    match (share <= limit, cause) {
        (true, _) => format!("PASS ({share:.4} % <= {limit:.3} %)"),
        (false, Some(c)) => format!("EXPLAINED DIVERGENCE ({share:.4} % > {limit:.3} %): {c}"),
        (false, None) => format!("UNEXPLAINED ({share:.4} % > {limit:.3} %)"),
    }
}

// ── backwards_table_cpu ────────────────────────────────────────────────────────────────────────────────────────────

/// The time reverse of every node's value is found as that node's own value, by the exhaustive search.
fn check_time_reverse(table: &Table, either: bool) {
    for k in 0..table.side() * table.side() {
        let Some(v) = table.node(k) else { continue };
        let q = reversed(v);
        let f = match either {
            true => table.find_either(&q, Route::Exhaustive),
            false => table.find(&q, Route::Exhaustive),
        }
        .expect("filled");
        assert!(
            f.distance == 0.0,
            "the time reverse of node {k} is not found: nearest at {}",
            f.distance
        );
    }
}

fn run_states(case: &Case, table: &Table) -> Vec<Query> {
    let provider = Integrated::new(1.0).expect("a horizon");
    let stride = 8;
    let points: Vec<[f64; 2]> = (0..SIDE / stride)
        .flat_map(|j| {
            (0..SIDE / stride).map(move |i| {
                [
                    ((i * stride) as f64 + 0.5) / SIDE as f64,
                    ((j * stride) as f64 + 0.5) / SIDE as f64,
                ]
            })
        })
        .collect();
    let _ = table;
    par(&points, |p| {
        let (ic, tag) = (case.decode)(*p)?;
        carries_start(&ic, tag)?;
        let start = Integrated::held(&ic);
        let run = Trajectory::new(&provider, start, 1.0).ok()?;
        let end = run.state(run.last()).ok()?;
        Some(Query {
            q: state_blocks(&end),
            point: None,
        })
    })
    .into_iter()
    .flatten()
    .collect()
}

fn carries_start(ic: &Ic<f64>, tag: Option<Degenerate>) -> Option<()> {
    forward_of(ic, tag).map(|_| ())
}

#[test]
fn backwards_table_cpu() {
    for case in cases() {
        let table = case.table(TABLE);
        let truth = values(&table);
        assert!(
            table.filled() > TABLE * TABLE / 2,
            "{}: a mostly empty plane",
            case.name
        );
        check_own_cell(&table, &truth);
        check_time_reverse(&table, true);

        let queries = grid_queries(|p| case.forward(p), SIDE);
        let a = answers(&table, &table, &queries);
        let s = shares(&table, &queries, &a);
        eprintln!(
            "{} t=0: {} samples, wrong baked {:.4} %, scan {:.4} %; in folded cells {:.2} %; round trip {:.3} cells mean, {:.3} max; {}",
            case.name,
            s.n,
            s.baked,
            s.scan,
            s.in_folds,
            s.cells_mean,
            s.cells_max,
            verdict(s.scan, case.prototype, None)
        );

        let run = run_states(&case, &table);
        let a = answers(&table, &table, &run);
        let s = shares(&table, &run, &a);
        eprintln!(
            "{} after a run (T = 1): {} states, wrong baked {:.4} %, scan {:.4} %",
            case.name, s.n, s.baked, s.scan
        );
    }
}

negative_control!(
    backwards_table_cpu,
    "a table off by one node",
    expected = "does not return to its own cell",
    {
        let table = cases().remove(0).table(TABLE);
        check_own_cell(&off_by_one(&table), &values(&table));
    }
);

mod time_reverse_control {
    use super::*;

    negative_control!(
        backwards_table_cpu,
        "the time reverse looked up without trying it",
        expected = "the time reverse of node",
        check_time_reverse(&cases().remove(0).table(TABLE), false)
    );
}

// ── backwards_table_blend ──────────────────────────────────────────────────────────────────────────────────────────

fn plane_a() -> Plane {
    Plane {
        z0: [0.3, -0.0, 0.1, -0.2, 0.05, 0.0, 0.4, -0.25],
        q1: [0.7, 0.2, -0.0, 0.1, 0.0, 0.0, 0.05, 0.0],
        q2: [0.037, 0.333, 0.111, -0.074, 0.0, 0.037, 0.0, -0.0],
    }
}

fn sphere() -> ShapeSphere<f64> {
    ShapeSphere {
        map: ShapeMap::Exponential,
        n0: [-1.0, 0.0, 0.0],
        e1: [0.0, 1.0, 0.0],
        e2: [0.0, 0.0, 1.0],
        scale: 1.0,
        inertia: 1.0,
        phase: 0.0,
        z_mass: [0.0, 0.0],
        z_mom: [0.0; 4],
    }
}

type BlendLeaves = (
    LatentLeaves<Defaults>,
    ChartLeaves<ShapeSphere<f64>, Defaults>,
);

/// The latent chart to the exponential-map sphere at `s`.
fn blend_at(s: f64) -> (Blend, BlendLeaves) {
    let mut sim = sim_of(&plane_a());
    sim.chart.window = Window {
        centre: [0.5, 0.5],
        half: [0.5, 0.5],
    };
    let to = View::kernel(&sphere(), sim).expect("the shape sphere is a registry chart");
    let blend = Blend::new(
        View::latent(sim_of(&plane_a())),
        to,
        BlendPath::BlockLine,
        s,
    )
    .expect("a blend");
    let leaves = (
        LatentLeaves::new(),
        ChartLeaves::new(sphere()).expect("a registry chart"),
    );
    (blend, leaves)
}

fn blend_forward(blend: &Blend, leaves: &BlendLeaves, p: [f64; 2]) -> Option<[f64; 9]> {
    match blend.forward(leaves, p) {
        Ok(Forward::Point { blocks, .. }) => Some(Blocks::vector(&blocks)),
        _ => None,
    }
}

fn run_blend(table: &Table, truth_table: &Table, queries: &[Query], tag: &str) -> Shares {
    let a = answers(table, truth_table, queries);
    let s = shares(truth_table, queries, &a);
    eprintln!(
        "{tag}: {} samples, wrong baked {:.4} %, scan {:.4} %, scan outside folded cells {:.4} %; samples in folded cells {:.2} %",
        s.n, s.baked, s.scan, s.scan_outside_folds, s.in_folds
    );
    s
}

#[test]
fn backwards_table_blend() {
    for s in [0.25, 0.5, 0.75] {
        let (blend, leaves) = blend_at(s);
        let queries = grid_queries(|p| blend_forward(&blend, &leaves, p), SIDE);
        for side in [64, 128] {
            let table = Table::bake(side, side, |p| blend_forward(&blend, &leaves, p));
            let truth = values(&table);
            check_own_cell(&table, &truth);
            let folds = fold_indicator(&blend, &leaves, side).expect("a fold indicator");
            assert_eq!(
                table.folds().folded.to_bits(),
                folds.folded.to_bits(),
                "the table's fold flag is the fold indicator's"
            );
            let tag = format!(
                "blend s={s} table {side}: folded share {:.2} % undefined {:.2} %",
                100.0 * folds.folded,
                100.0 * folds.undefined
            );
            let measured = run_blend(&table, &table, &queries, &tag);
            eprintln!(
                "  scan, outside folded cells: {}",
                verdict(measured.scan_outside_folds, 0.0, None)
            );
            let shifted = off_by_one(&table);
            // Every sixteenth sample: the control's wrong share is near 100 %, so it needs no more.
            let few: Vec<Query> = queries
                .iter()
                .step_by(16)
                .map(|q| Query {
                    q: q.q,
                    point: q.point,
                })
                .collect();
            let control = run_blend(&shifted, &table, &few, "  off by one node");
            assert!(
                control.scan > measured.scan,
                "the run is void: a table off by one node did not raise the scan's wrong share ({:.4} % against {:.4} %)",
                control.scan,
                measured.scan
            );
        }
    }
}

negative_control!(
    backwards_table_blend,
    "a blend's table off by one node",
    expected = "does not return to its own cell",
    {
        let (blend, leaves) = blend_at(0.5);
        let table = Table::bake(TABLE, TABLE, |p| blend_forward(&blend, &leaves, p));
        check_own_cell(&off_by_one(&table), &values(&table));
    }
);

// ── backwards_table_size_gauge ─────────────────────────────────────────────────────────────────────────────────────

const GAUGE_TOLERANCE: f64 = 1e-9;
const SIZES: [f64; 3] = [0.25, 4.0, 9.0];

/// `ic` at the moment of inertia `i` times its own: the similarity map's inverse, `r√i`, `p/i^{¼}`.
fn at_size(ic: &Ic<f64>, i: f64) -> Ic<f64> {
    let root = i.sqrt();
    let quarter = root.sqrt();
    Ic {
        m: ic.m,
        r: ic.r.map(|v| v.map(|c| c * root)),
        p: ic.p.map(|v| v.map(|c| c / quarter)),
    }
}

fn lookup(table: &Table, ic: &Ic<f64>) -> Found {
    table
        .find(&state_blocks(ic), Route::Exhaustive)
        .expect("filled")
}

/// The unrescaled state's blocks, read as if it were at `I = 1`.
#[cfg(feature = "controls")]
fn lookup_unrescaled(table: &Table, ic: &Ic<f64>) -> Found {
    table
        .find(&Blocks::of(ic).vector(), Route::Exhaustive)
        .expect("filled")
}

fn max_gap(a: &Ic<f64>, b: &Ic<f64>) -> f64 {
    let flat = |x: &Ic<f64>| -> Vec<f64> {
        x.m.iter()
            .chain(x.r.iter().flatten())
            .chain(x.p.iter().flatten())
            .copied()
            .collect()
    };
    flat(a)
        .iter()
        .zip(flat(b))
        .map(|(x, y)| (x - y).abs())
        .fold(0.0, f64::max)
}

fn check_size_gauge(find: fn(&Table, &Ic<f64>) -> Found) {
    for case in cases() {
        let table = case.table(TABLE);
        for j in (4..TABLE).step_by(8) {
            for i in (4..TABLE).step_by(8) {
                let node = j * TABLE + i;
                let p = table.point(node);
                let Some((ic, _)) = (case.decode)(p) else {
                    continue;
                };
                let home = lookup(&table, &ic);
                for size in SIZES {
                    let big = at_size(&ic, size);
                    let i_in = canon::canonicalise(&big).i_in;
                    assert!(
                        (i_in - size).abs() <= 1e-9 * size,
                        "the fixture is at I = {i_in}, not {size}"
                    );
                    let found = find(&table, &big);
                    assert!(
                        found.node == home.node && found.distance <= GAUGE_TOLERANCE,
                        "{}: node {node} at I = {size}: the node found ({} at {}) differs from the one found at I = 1 ({})",
                        case.name,
                        found.node,
                        found.distance,
                        home.node
                    );
                    let (decoded, _) = (case.decode)(table.point(found.node)).expect("a state");
                    let gap = max_gap(&decoded, &canon::canonicalise(&big).ic);
                    assert!(
                        gap <= GAUGE_TOLERANCE,
                        "{}: node {node} at I = {size}: the decode differs from the canonical form by {gap}",
                        case.name
                    );
                }
            }
        }
    }
}

#[test]
fn backwards_table_size_gauge() {
    check_size_gauge(lookup);
}

negative_control!(
    backwards_table_size_gauge,
    "the lookup of the unrescaled state",
    expected = "differs from the one found at I = 1",
    check_size_gauge(lookup_unrescaled)
);
