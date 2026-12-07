//! The `place` arm of the blend's backwards table (the chart audit's open item O4): the share still wrong after `place`
//! refines the table's answer, beside the table's own wrong share by route and the folded share.
//!
//! **Measurement and criteria, written before any run.** The latent chart to the exponential-map sphere at `s = 0.25`,
//! `0.5` and `0.75`, 256 × 256 samples at `t = 0` (the blend's own states, so on its image), tables of 64 and 128
//! nodes, scan 16. Each sample is searched by the baked route and by the scan; the table's answer is *wrong* where its
//! node's value is farther from the query than the exhaustive search's. `place` then refines each route's node (the
//! seed) and its answer is *wrong* where its residual exceeds the lock's tolerance, `128·ε` in the block metric (the state
//! is on the image, so the refined residual is held to it). Reported: per blend and table size, the table's wrong share
//! by route, the folded share (the signed fold indicator on a 64 × 64 probe grid; the share of samples in a folded key
//! cell), and `place`'s wrong share from each seed, inside and outside folded cells.
//!
//! PASS if, on every blend and table size, `place`'s wrong share from the scan seed is at most the scan's own and at
//! most 0.005 % outside folded cells (the criterion the table's own measurement used). EXPLAINED DIVERGENCE if the excess
//! lies in folded cells; UNEXPLAINED otherwise. Reported either way; the gate is that the run has the wrong shares it is
//! measured against.
//!
//! Positive control, either failing voids the run: the seed returned unrefined (`max_iterations = 0`) must show a larger
//! wrong share than `place` on at least one blend; the table off by one node must raise the table's wrong share.

use engine::backwards_table::{Found, Route, Table};
use engine::blend_place::place_blend;
use engine::contract::sim_config::Plane;
use engine::path::blend::{
    fold_indicator, Blend, Blocks, ChartLeaves, Forward, LatentLeaves, Leaves, Pixel,
};
use engine::path::{BlendPath, View};
use kernel::chart::lock_solve::{Damping, Spec};
use kernel::chart::{Latent, ShapeSphere};
use kernel::decode::Ic;
use kernel::encode::place::{blocks, Reading, Settings};
use kernel::generated::links::{Defaults, LinkParams};
use validation::first_slice::{Preset, GRIDS};
use validation::negative_control;

use crate::path_shim;
use path_shim::sim_of;

const SCAN: usize = 16;
const SIDE: usize = 256;
const THREADS: usize = 4;
const TOLERANCE: f64 = 128.0 * f64::EPSILON;

/// The step of a blend's central-difference slopes, in the address.
const STEP: f64 = 1e-6;

fn settings(max_iterations: u32) -> Settings {
    Settings {
        solve: Spec::new(
            max_iterations,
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

type Leaf = (
    LatentLeaves<Defaults>,
    ChartLeaves<ShapeSphere<f32>, Defaults>,
);

fn blend_at(s: f64) -> (Blend, Leaf, Latent<f64>, ShapeSphere<f32>) {
    let latent = <Latent<f32> as Preset>::quad(GRIDS[0], [SIDE, SIDE]);
    let sphere = <ShapeSphere<f32> as Preset>::quad(GRIDS[0], [SIDE, SIDE]);
    let plane = Plane {
        z0: latent.chart.z0.map(f64::from),
        q1: latent.chart.q1.map(f64::from),
        q2: latent.chart.q2.map(f64::from),
    };
    let mut sim = sim_of(&plane);
    sim.chart.window = sphere.window;
    let to = View::kernel(&sphere.chart, sim).expect("a registry chart");
    let blend =
        Blend::new(View::latent(sim_of(&plane)), to, BlendPath::BlockLine, s).expect("a blend");
    let leaves = (
        LatentLeaves::new(),
        ChartLeaves::new(sphere.chart).expect("a registry chart"),
    );
    let end = Latent {
        z0: plane.z0,
        q1: plane.q1,
        q2: plane.q2,
    };
    (blend, leaves, end, sphere.chart)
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

fn forward<L: Leaves>(blend: &Blend, leaves: &L, p: [f64; 2]) -> Option<[f64; 9]> {
    match blend.forward(leaves, p) {
        Ok(Forward::Point { blocks, .. }) => Some(Blocks::vector(&blocks)),
        _ => None,
    }
}

fn distance(a: &[f64; 9], b: &[f64; 9]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y) * (x - y))
        .sum::<f64>()
        .sqrt()
}

struct Sample {
    ic: Ic<f64>,
    q: [f64; 9],
}

fn samples<L: Leaves + Sync>(blend: &Blend, leaves: &L) -> Vec<Sample> {
    let points: Vec<[f64; 2]> = (0..SIDE * SIDE)
        .map(|k| {
            [
                ((k % SIDE) as f64 + 0.5) / SIDE as f64,
                ((k / SIDE) as f64 + 0.5) / SIDE as f64,
            ]
        })
        .collect();
    par(&points, |p| match blend.decode(leaves, *p) {
        Ok(Pixel::State { decoded, .. }) if blocks(&decoded.ic).iter().all(|c| c.is_finite()) => {
            Some(Sample {
                q: blocks(&decoded.ic),
                ic: decoded.ic,
            })
        }
        _ => None,
    })
    .into_iter()
    .flatten()
    .collect()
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

#[derive(Default, Debug, Clone, Copy)]
struct Counts {
    n: usize,
    table_baked: usize,
    table_scan: usize,
    /// The table off by one node: its scan's wrong share.
    off_scan: usize,
    folded: usize,
    place_baked: usize,
    place_scan: usize,
    place_scan_outside: usize,
    unrefined_scan: usize,
    unrefined_scan_outside: usize,
}

fn measure(s: f64, side: usize) -> Counts {
    let (blend, leaves, a, b) = blend_at(s);
    let truth = Table::bake(side, side, |p| forward(&blend, &leaves, p));
    let off = off_by_one(&truth);
    let queries = samples(&blend, &leaves);
    let refine = settings(200);
    let unrefined = settings(0);
    let rows = par(&queries, |sample| {
        let best = truth
            .find(&sample.q, Route::Exhaustive)
            .expect("filled")
            .distance;
        let wrong = |f: &Found| {
            truth
                .node(f.node)
                .is_none_or(|v| distance(&sample.q, v) > best)
        };
        let baked = truth.find(&sample.q, Route::Baked).expect("filled");
        let scan = truth.find(&sample.q, Route::Scan(SCAN)).expect("filled");
        let off_scan = off.find(&sample.q, Route::Scan(SCAN)).expect("filled");
        let folded = truth.cell_folded(truth.key(&sample.q));
        let run = |f: &Found, spec| {
            let r = place_blend::<Defaults, _, _, _, 1>(
                &blend,
                &leaves,
                (&a, &b),
                STEP,
                &sample.ic,
                &[truth.point(f.node)],
                spec,
            );
            r.residual.is_nan() || r.residual > TOLERANCE
        };
        (
            wrong(&baked),
            wrong(&scan),
            wrong(&off_scan),
            folded,
            run(&baked, &refine),
            run(&scan, &refine),
            run(&scan, &unrefined),
        )
    });
    let mut c = Counts {
        n: rows.len(),
        ..Counts::default()
    };
    for (tb, ts, to, folded, pb, ps, us) in rows {
        c.table_baked += usize::from(tb);
        c.table_scan += usize::from(ts);
        c.off_scan += usize::from(to);
        c.folded += usize::from(folded);
        c.place_baked += usize::from(pb);
        c.place_scan += usize::from(ps);
        c.place_scan_outside += usize::from(ps && !folded);
        c.unrefined_scan += usize::from(us);
        c.unrefined_scan_outside += usize::from(us && !folded);
    }
    c
}

fn pct(x: usize, n: usize) -> f64 {
    100.0 * x as f64 / n as f64
}

/// Every blend and table size, measured once for the run's tests, with the fold indicator's share beside it.
fn measurements() -> &'static Vec<(f64, usize, f64, Counts)> {
    static ALL: std::sync::OnceLock<Vec<(f64, usize, f64, Counts)>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        let mut all = Vec::new();
        for s in [0.25, 0.5, 0.75] {
            let (blend, leaves, ..) = blend_at(s);
            let folds = fold_indicator(&blend, &leaves, 64).expect("a fold indicator");
            for side in [64, 128] {
                let c = measure(s, side);
                println!(
                    "s = {s}, table {side}: {} samples; table wrong baked {:.4} %, scan {:.4} %, off by one node {:.4} %; in folded cells {:.2} % (fold indicator {:.3}); place from baked wrong {:.4} %, from scan {:.4} % (outside folded cells {:.4} %); seed unrefined wrong {:.2} % (outside {:.2} %)",
                    c.n,
                    pct(c.table_baked, c.n),
                    pct(c.table_scan, c.n),
                    pct(c.off_scan, c.n),
                    pct(c.folded, c.n),
                    folds.folded,
                    pct(c.place_baked, c.n),
                    pct(c.place_scan, c.n),
                    pct(c.place_scan_outside, c.n),
                    pct(c.unrefined_scan, c.n),
                    pct(c.unrefined_scan_outside, c.n),
                );
                all.push((s, side, folds.folded, c));
            }
        }
        all
    })
}

/// The gate on the post-`place` wrong share, from `place` refined or, for the control, left unrefined.
fn gate(refined: bool) {
    let all = measurements();
    for (s, side, _, c) in all {
        let (wrong, outside) = if refined {
            (c.place_scan, c.place_scan_outside)
        } else {
            (c.unrefined_scan, c.unrefined_scan_outside)
        };
        assert!(
            pct(outside, c.n) <= 0.005 && wrong <= c.table_scan.max(1),
            "s = {s}, table {side}: place's wrong share from the scan seed outside folded cells is {:.4} %, over 0.005 %",
            pct(outside, c.n)
        );
    }
}

#[test]
fn backwards_table_blend_place() {
    gate(true);
    let all = measurements();
    // The positive controls, either failing voids the run.
    assert!(
        all.iter().any(|(.., c)| c.unrefined_scan > c.place_scan),
        "the seed returned unrefined is no worse than place: the run is void"
    );
    assert!(
        all.iter().all(|(.., c)| c.off_scan > c.table_scan),
        "a table off by one node did not raise the table's wrong share: the run is void"
    );
}

negative_control!(
    backwards_table_blend_place,
    "place stopped before it refines (the seed returned) must leave a wrong share over the criterion",
    expected = "outside folded cells is",
    gate(false)
);
