//! The backwards table on an extended chart (`engine::backwards_table_extended`): `InvariantLE` with its spin edges
//! unfolded, a table of sheet 1 only, a state looked up as itself and as its time reverse.
//!
//! - `backwards_table_extended`: the gate. The forward nodes of both sheets, 192 × 64 at `s̃ = −1 + (i + ½)/64`,
//!   `t = (j + ½)/64`, each looked up in the 64 × 64 table of the square by the baked route, the scan of 16 and the
//!   exhaustive search.
//! - `backwards_table_extended_measure`: the earlier backwards-table measurement's set-up (256 × 256 samples, table 64, scan 16) over
//!   `s̃ ∈ [−1, 2]`, at `t = 0` of the run and after it. Reported, never asserted but for the void checks.
//!
//! **Criteria, written before any run.**
//!
//! 1. *Gate.* Each node's block vector, looked up with `find_either` by each route, is found at distance at most
//!    `1e-12·max(1, ‖q‖₂)` (exactly 0 on sheet 1: the node is its own bits; sheet 2 is sheet 1's reverse at the mirrored
//!    spin, whose positions are the same bits and whose momenta differ by rounding only). A return is correct if its
//!    address (sheet and chart point, [`Address`]) equals the sample's resolved one: the sampled cell, which for a
//!    period-equivalent sample (`s̃` a whole period of 2 away) is the same address. Otherwise it is accepted only where
//!    the returned state equals the sample's (positions `==` per component, `‖Δp‖₂ ≤ 1e-12·‖p‖₂`)
//!    and either both states are at rest (every momentum exactly 0: the rest row) or the sample or the return sits in
//!    the outermost column of the square, `i = 0` or `63` (the fold columns). An equal-state return outside those
//!    fails, and so does a return of a different state. Also: two samples a period apart decode to the same bits, and
//!    off the fold columns the table's reversal flag is the state's sheet read by `state_sheet`.
//! 2. *Controls.* The lookup without the time reverse must fail the gate on sheet 2; the repeat (sheet 1 where the
//!    chart shows sheet 2) must fail it as an equal-state return outside the allowed cells.
//! 3. *Measurement.* The wrong share of the scan (a worse match than the exhaustive search of the same table, both
//!    through `find_either`) and the round trip's error in cells (Chebyshev, to the nearest representative node,
//!    [`nearest_node`]), for pixels within 2 pixels of a fold (`|s̃ − f| ≤ 2·3/256`, `f ∈ {−1, 0, 1, 2}`) and for the
//!    rest. PASS if the rest's wrong share is at most the same run's figure over the square alone (`s̃ ∈ [0, 1]`);
//!    EXPLAINED DIVERGENCE if worse with a named cause; else UNEXPLAINED. The near-fold share is reported, not judged.
//!    Void unless a table off by one node raises the scan's wrong share.

use engine::backwards_table::{reversed, state_blocks, Route, Table, Vector};
use engine::backwards_table_extended::{
    address, bake, lookup, nearest_node, sample, state_at, Address, Sample,
};
use engine::edge::Sheet;
use engine::trajectory::{Integrated, Trajectory};
use kernel::chart::invariant::Invariant;
use kernel::chart::InvariantLE;
use kernel::decode::invariant::{state_sheet, Sheet as KSheet};
use kernel::decode::Ic;
use validation::{negative_control, GAMMA_K, K_MAX};

const TABLE: usize = 64;
const SCAN: usize = 16;
const SAMPLES: usize = 256;
const THREADS: usize = 4;
const TOL: f64 = 1e-12;

fn chart() -> InvariantLE<f64> {
    InvariantLE(Invariant {
        z_cfg: [0.4, -0.233_868_08],
        z_mass: [0.2, -0.5],
        k_max: K_MAX.number(),
        gamma_k: GAMMA_K.number(),
    })
}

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

type Pixel = fn(&InvariantLE<f64>, [f64; 2]) -> Sample;

fn norm(v: &[f64]) -> f64 {
    v.iter().map(|x| x * x).sum::<f64>().sqrt()
}

fn momenta(ic: &Ic<f64>) -> Vec<f64> {
    ic.p.iter().flatten().copied().collect()
}

/// Two states are equal where their positions are equal per component and `‖Δp‖₂ ≤ 1e-12·‖p‖₂`.
fn equal_state(a: &Ic<f64>, b: &Ic<f64>) -> bool {
    let (pa, pb) = (momenta(a), momenta(b));
    let n = norm(&pa);
    let near = match n == 0.0 {
        true => pa == pb,
        false => norm(&pa.iter().zip(&pb).map(|(x, y)| x - y).collect::<Vec<_>>()) <= TOL * n,
    };
    a.r == b.r && near
}

fn at_rest(ic: &Ic<f64>) -> bool {
    momenta(ic).iter().all(|p| *p == 0.0)
}

fn column(address: &Address) -> usize {
    ((address.at[0] * TABLE as f64) as usize).min(TABLE - 1)
}

fn on_fold_column(a: &Address) -> bool {
    matches!(column(a), 0 | 63)
}

#[derive(Default, Debug)]
struct Counts {
    own: usize,
    rest: usize,
    fold: usize,
    sheet_two: usize,
}

/// The gate over the forward nodes of both sheets.
fn check_nodes(pixel: Pixel, either: bool) -> Counts {
    let c = chart();
    let table = bake(&c, TABLE, TABLE);
    assert!(
        table.filled() > TABLE * TABLE / 2,
        "a mostly empty table: {} nodes",
        table.filled()
    );
    let nodes: Vec<[f64; 2]> = (0..3 * TABLE * TABLE)
        .map(|k| {
            [
                -1.0 + ((k % (3 * TABLE)) as f64 + 0.5) / TABLE as f64,
                ((k / (3 * TABLE)) as f64 + 0.5) / TABLE as f64,
            ]
        })
        .collect();
    let outcomes = par(&nodes, |at| {
        let s = pixel(&c, *at);
        let q = s.blocks?;
        let mut results = Vec::new();
        for route in [Route::Baked, Route::Scan(SCAN), Route::Exhaustive] {
            let (found, addr) = match either {
                true => lookup(&table, &q, route).expect("a filled table answers"),
                false => {
                    let f = table.find(&q, route).expect("a filled table answers");
                    (f, address(&table, &f))
                }
            };
            results.push((route, found, addr));
        }
        Some((*at, s, q, results))
    });
    let mut counts = Counts::default();
    for (at, s, q, results) in outcomes.into_iter().flatten() {
        for (route, found, addr) in results {
            let limit = TOL * norm(&q).max(1.0);
            assert!(
                found.distance <= limit,
                "{at:?} does not return to its own cell by {route:?}: nearest at {} > {limit}",
                found.distance
            );
            if addr == s.resolved {
                if route == Route::Exhaustive {
                    counts.own += 1;
                    counts.sheet_two += usize::from(s.resolved.sheet == Sheet::Two);
                }
                continue;
            }
            let returned = state_at(&c, &addr);
            assert!(
                equal_state(&s.ic, &returned),
                "{at:?} by {route:?} returns {addr:?}, a different state from the sample's {:?}: not the sampled cell",
                s.resolved
            );
            let rest = at_rest(&s.ic) && at_rest(&returned);
            let fold = on_fold_column(&s.resolved) || on_fold_column(&addr);
            assert!(
                rest || fold,
                "{at:?} by {route:?} returns {addr:?} of equal state outside the fold columns and the rest row: the sampled cell is {:?}",
                s.resolved
            );
            if route == Route::Exhaustive {
                counts.rest += usize::from(rest);
                counts.fold += usize::from(!rest && fold);
            }
        }
    }
    counts
}

/// Two samples a whole period apart are one system on one sheet, bit for bit; off the fold columns the table's
/// reversal flag is the state's sheet.
fn check_period_and_sheet() {
    let c = chart();
    let table = bake(&c, TABLE, TABLE);
    for j in 0..TABLE {
        for i in 0..TABLE {
            let t = (j as f64 + 0.5) / TABLE as f64;
            let s0 = -1.0 + (i as f64 + 0.5) / TABLE as f64;
            let (a, b) = (sample(&c, [s0, t]), sample(&c, [s0 + 2.0, t]));
            assert!(
                a.resolved == b.resolved && a.blocks == b.blocks && a.ic == b.ic,
                "samples {s0} and {} are a period apart but not the same system",
                s0 + 2.0
            );
        }
    }
    for k in 0..3 * TABLE * TABLE {
        let at = [
            -1.0 + ((k % (3 * TABLE)) as f64 + 0.5) / TABLE as f64,
            ((k / (3 * TABLE)) as f64 + 0.5) / TABLE as f64,
        ];
        let s = sample(&c, at);
        let Some(q) = s.blocks else { continue };
        if on_fold_column(&s.resolved) {
            continue;
        }
        let (found, _) = lookup(&table, &q, Route::Exhaustive).expect("filled");
        let sheet = state_sheet(s.ic.m, &s.ic.r, &s.ic.p);
        assert_eq!(
            (sheet == KSheet::Two, found.reversed),
            (
                s.resolved.sheet == Sheet::Two,
                s.resolved.sheet == Sheet::Two
            ),
            "{at:?}: the state's sheet, the chart's and the table's reversal flag disagree"
        );
    }
}

#[test]
fn backwards_table_extended() {
    check_period_and_sheet();
    let counts = check_nodes(sample, true);
    eprintln!("gate: {counts:?}");
    assert!(
        counts.sheet_two > 0,
        "no sheet-2 node was tested: the gate cannot see the time reverse"
    );
}

negative_control!(
    backwards_table_extended,
    "the lookup without the time reverse",
    expected = "does not return to its own cell",
    {
        check_nodes(sample, false);
    }
);

#[cfg(feature = "controls")]
mod repeat_control {
    use super::*;
    use kernel::chart::invariant::decode_on_sheet;
    use kernel::generated::links::Defaults;

    /// The repeat the unfold must not be: sheet 1 at the point where the chart shows sheet 2, expected address unchanged.
    fn repeat(c: &InvariantLE<f64>, at: [f64; 2]) -> Sample {
        let mut s = sample(c, at);
        let (d, _) =
            decode_on_sheet::<Defaults, f64, _>(c, s.resolved.at[0], s.resolved.at[1], KSheet::One);
        s.blocks = engine::backwards_table::forward_of(&d.ic, d.degenerate);
        s.ic = d.ic;
        s
    }

    negative_control!(
        backwards_table_extended,
        "the repeat: sheet 1 where the chart shows sheet 2",
        expected = "of equal state outside the fold columns",
        {
            check_nodes(repeat, true);
        }
    );
}

// ── the measurement ────────────────────────────────────────────────────────────────────────────────────────────────

struct Query {
    at: [f64; 2],
    q: Vector,
    expected: usize,
    near_fold: bool,
    in_square: bool,
}

struct Share {
    n: usize,
    wrong: usize,
    cells_sum: f64,
    cells_max: usize,
    trips: usize,
    /// Each wrong answer: where, the node row of the exhaustive best, its distance, and the scan's excess over it.
    log: Vec<String>,
}

impl Share {
    fn new() -> Self {
        Share {
            n: 0,
            wrong: 0,
            cells_sum: 0.0,
            cells_max: 0,
            trips: 0,
            log: Vec::new(),
        }
    }

    fn pct(&self) -> f64 {
        100.0 * self.wrong as f64 / self.n.max(1) as f64
    }

    fn report(&self, tag: &str) {
        let trip = match self.trips {
            0 => "round trip n/a (no expected node after a run)".to_string(),
            k => format!(
                "round trip {:.3} cells mean, {} max",
                self.cells_sum / k as f64,
                self.cells_max
            ),
        };
        eprintln!(
            "  {tag}: {} samples, scan wrong {:.4} %, {trip}",
            self.n,
            self.pct()
        );
        for line in &self.log {
            eprintln!("    wrong: {line}");
        }
    }
}

fn sample_points(stride: usize) -> Vec<[f64; 2]> {
    let pixel = 3.0 / SAMPLES as f64;
    (0..SAMPLES / stride)
        .flat_map(|j| {
            (0..SAMPLES / stride).map(move |i| {
                [
                    -1.0 + ((i * stride) as f64 + 0.5) * pixel,
                    ((j * stride) as f64 + 0.5) / SAMPLES as f64,
                ]
            })
        })
        .collect()
}

fn near_fold(s: f64) -> bool {
    [-1.0, 0.0, 1.0, 2.0]
        .iter()
        .any(|f| (s - f).abs() <= 2.0 * 3.0 / SAMPLES as f64)
}

fn queries(
    states: impl Fn([f64; 2]) -> Option<(Vector, Option<usize>)> + Sync,
    stride: usize,
) -> Vec<Query> {
    par(&sample_points(stride), |at| {
        states(*at).map(|(q, expected)| Query {
            at: *at,
            q,
            expected: expected.unwrap_or(usize::MAX),
            near_fold: near_fold(at[0]),
            in_square: (0.0..=1.0).contains(&at[0]),
        })
    })
    .into_iter()
    .flatten()
    .collect()
}

/// The distance from `q` to `v` as itself or as its time reverse, the nearer, summed as the table's own search sums it.
fn distance(q: &Vector, v: &Vector) -> f64 {
    let d = |q: &Vector| {
        q.iter()
            .zip(v)
            .map(|(a, b)| (a - b) * (a - b))
            .sum::<f64>()
            .sqrt()
    };
    d(q).min(d(&reversed(q)))
}

/// The shares: the square alone, the pixels near a fold, and the rest. `table` answers by the scan; `truth` (the table
/// the nodes came from, `table` itself unless it is the off-by-one control) judges: an answer is wrong where its node's
/// true value is farther from the query than the exhaustive search of `truth` finds.
fn measure(table: &Table, truth: &Table, queries: &[Query]) -> [Share; 3] {
    let answers = par(queries, |q| {
        let best = truth.find_either(&q.q, Route::Exhaustive).expect("filled");
        let scan = table.find_either(&q.q, Route::Scan(SCAN)).expect("filled");
        let worse = match truth.node(scan.node) {
            Some(v) => scan.node != best.node && distance(&q.q, v) > best.distance,
            None => true,
        };
        let line = format!(
            "s̃ {:.3}, t {:.3}: best node row {} at distance {:.4}, scan {} cells off by {:.4} %",
            q.at[0],
            q.at[1],
            best.node / truth.side(),
            best.distance,
            truth.cells_apart(best.node, scan.node),
            100.0 * (scan.distance - best.distance) / best.distance
        );
        (worse, scan, line)
    });
    let mut out = [Share::new(), Share::new(), Share::new()];
    for (q, (worse, scan, line)) in queries.iter().zip(&answers) {
        let mut tally = |k: usize| {
            let s = &mut out[k];
            s.n += 1;
            s.wrong += usize::from(*worse);
            if *worse && s.log.len() < 8 {
                s.log.push(line.clone());
            }
            if q.expected != usize::MAX {
                let cells = truth.cells_apart(q.expected, scan.node);
                s.trips += 1;
                s.cells_sum += cells as f64;
                s.cells_max = s.cells_max.max(cells);
            }
        };
        if q.in_square {
            tally(0);
        }
        tally(if q.near_fold { 1 } else { 2 });
    }
    out
}

fn verdict(rest: f64, square: f64) -> String {
    match rest <= square {
        true => format!("PASS ({rest:.4} % <= {square:.4} %)"),
        false => format!("WORSE ({rest:.4} % > {square:.4} %): the wrong answers are listed above, to be explained or left open"),
    }
}

fn off_by_one(table: &Table) -> Table {
    let v: Vec<Option<Vector>> = (0..table.side() * table.side())
        .map(|k| table.node(k).copied())
        .collect();
    let n = v.len();
    Table::from_nodes(
        table.side(),
        table.keys(),
        (0..n).map(|k| v[(k + 1) % n]).collect(),
    )
}

fn report(tag: &str, shares: &[Share; 3]) {
    eprintln!("{tag}:");
    shares[0].report("square alone");
    shares[1].report("within 2 pixels of a fold");
    shares[2].report("the rest");
    eprintln!(
        "  scan, the rest against the square: {}",
        verdict(shares[2].pct(), shares[0].pct())
    );
}

/// The run is void unless a table off by one node raises the scan's wrong share above the table's own.
fn void_unless_raised(own: &Share, control: &Share) {
    assert!(
        control.pct() > own.pct(),
        "the run is void: a table off by one node did not raise the scan's wrong share ({:.4} % against {:.4} %)",
        control.pct(),
        own.pct()
    );
}

fn few_queries(c: &InvariantLE<f64>) -> Vec<Query> {
    queries(|at| sample(c, at).blocks.map(|q| (q, None)), 4)
}

#[test]
fn backwards_table_extended_measure() {
    let c = chart();
    let table = bake(&c, TABLE, TABLE);
    let at_start = queries(
        |at| {
            let s = sample(&c, at);
            s.blocks
                .map(|q| (q, Some(nearest_node(&table, &s.resolved))))
        },
        1,
    );
    report(
        "extended chart at t = 0",
        &measure(&table, &table, &at_start),
    );

    let few = few_queries(&c);
    void_unless_raised(
        &measure(&table, &table, &few)[2],
        &measure(&off_by_one(&table), &table, &few)[2],
    );

    // After a run (horizon 1, every eighth sample on each axis, for cost): reported.
    let provider = Integrated::new(1.0).expect("a horizon");
    let run = queries(
        |at| {
            let s = sample(&c, at);
            s.blocks?;
            let run = Trajectory::new(&provider, Integrated::held(&s.ic), 1.0).ok()?;
            let end = run.state(run.last()).ok()?;
            Some((state_blocks(&end), None))
        },
        8,
    );
    report(
        "extended chart after a run (T = 1)",
        &measure(&table, &table, &run),
    );
}

negative_control!(
    backwards_table_extended_measure,
    "a table not off by one node",
    expected = "the run is void",
    {
        let c = chart();
        let table = bake(&c, TABLE, TABLE);
        let few = few_queries(&c);
        let own = measure(&table, &table, &few);
        void_unless_raised(&own[2], &measure(&table, &table, &few)[2]);
    }
);
