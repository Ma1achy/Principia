//! The seam measurement: whether two patched quads that share an edge meet as well there as samples do inside a quad.
//!
//! At levels 21 to 25 of a latent plane and of `(L_z, E)`, random quads and their right neighbours, one random row each,
//! 16 samples across. The last two samples of the left quad are the in-quad pair; its last and the neighbour's first are
//! the seam pair. Each pair is taken twice, from the patches' records and from the exact decode's.
//!
//! **The bound, derived before the run.** A patch is within `e = ½·h²·(|f_uu| + 2|f_uv| + |f_vv|) ≤ 2·F·h²` of the exact
//! decode in each component, `F` its largest second derivative. A record differs from the exact one only where a
//! rounding tie of f32 lies between the two, a chance of about `e/ulp` a component. At level 21 (`h = 2⁻²²`) with
//! `F ≤ 100`, `e ≤ 1.2e-11` against an ulp of about `6e-8`: 2e-4 a component, 3e-3 a record, quartering a level.
//!
//! **Criteria, written before the run**, for each chart and level:
//! 1. at most 1 % of the patched records differ from the exact ones, and none by more than one ulp in a component;
//! 2. the summed seam step of the patched records is within 1 % of the exact records' over the same edges;
//! 3. the summed seam step over the summed in-quad step is within the exact records' same ratio ± 1 %; that ratio itself
//!    is near 1, off it only by the draw of edges;
//! 4. the outcome flips across the seam are at most the in-quad flips plus three standard deviations of the two counts;
//!    the flips from moving one component of a start by one ulp are reported beside them.
//!
//! **The positive control**: the neighbour's `x₀` moved two f32 ulps in every component must put criterion 2 out by at
//! least ten times its bound at every level, or the run is void.
//!
//! **Where the bound's `F ≤ 100` does not hold.** At the edge of `(L_z, E)`'s feasible region the momenta go as the
//! square root of the distance to it, so a momentum `x` of slope `s` has `|f″| = s²/|x|`, thousands and more as `x` nears
//! 0, where an f32 ulp shrinks too. A row that misses a criterion gives the component furthest off in ulps, how far the
//! patch is from the exact decode there, and what the map's own curvature says that distance is.

use engine::contract::sim_config::{ChartId, SimConfig};
use engine::deep::linearise::{components, from_components};
use engine::deep::{delta, linearise, Linearised};
use engine::field::record::NoTap;
use engine::field::{Marcher, Outcome};
use engine::first_slice::narrow;
use engine::outcome_presets::Preset;
use engine::quadtree::resolve::nan_max;
use engine::quadtree::{Quad, QuadAddress};
use kernel::decode::Ic;
use kernel::slope::Components;

use super::within;
use crate::decode_f32_eps::SplitMix;

/// The edges measured a chart and level.
pub const EDGES: usize = 1000;

/// The levels measured.
const LEVELS: std::ops::RangeInclusive<i32> = 21..=25;

const SIDE: usize = 16;

/// The latent plane measured: the two shape controls, across starts near rest. Its outcomes change from place to place;
/// a plane where every start ends alike measures no flips.
fn latent() -> SimConfig {
    let mut sim = Preset::LzEnergy.sim();
    sim.chart.id = ChartId::Latent;
    sim.plane.z0 = [0.0, 0.0, 0.1, 0.0, 0.0, 0.1, 0.0, 0.0];
    sim.plane.q1 = [0.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    sim.plane.q2 = [2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    sim
}

/// What a set of edges measures.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tally {
    /// The edges taken, and the quads redrawn because they had no patch.
    pub edges: usize,
    pub redrawn: usize,
    /// The largest `|x₀|` and slope of a component.
    pub size: f64,
    pub steepest: f64,
    /// The summed steps of the exact records, `[in-quad, seam]`.
    pub exact: [f64; 2],
    /// The summed steps of the patched records.
    pub patched: [f64; 2],
    /// The summed seam step with the neighbour's `x₀` moved.
    pub moved: f64,
    /// The records compared, those that differ from the exact one, and the largest difference in ulps.
    pub records: usize,
    pub differ: usize,
    pub furthest: f64,
    /// At that difference, the exact component's value and the patch's distance from it in f64, and half the
    /// second difference of the exact decode across the centre, what the map's curvature says that distance is.
    pub there: [f64; 3],
    /// The outcome flips: in the quad, across the seam, and of a start moved one ulp.
    pub flips: [usize; 3],
}

impl Tally {
    /// The two tallies' edges together.
    pub fn with(mut self, o: &Tally) -> Tally {
        self.edges += o.edges;
        self.redrawn += o.redrawn;
        self.size = nan_max(self.size, o.size);
        self.steepest = nan_max(self.steepest, o.steepest);
        for k in 0..2 {
            self.exact[k] += o.exact[k];
            self.patched[k] += o.patched[k];
        }
        self.moved += o.moved;
        self.records += o.records;
        self.differ += o.differ;
        if further(o.furthest, self.furthest) {
            (self.furthest, self.there) = (o.furthest, o.there);
        }
        for k in 0..3 {
            self.flips[k] += o.flips[k];
        }
        self
    }

    /// The criteria the tally misses.
    pub fn misses(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.differ * 100 > self.records || !within(self.furthest, 1.0) {
            out.push(format!(
                "{} of {} records differ from the exact ones, by up to {} ulp (a component of {:.3e}, the patch {:.3e} off, its curvature's {:.3e})",
                self.differ, self.records, self.furthest, self.there[0], self.there[1], self.there[2]
            ));
        }
        let off = |a: f64, b: f64| (a / b - 1.0).abs();
        if !within(off(self.patched[1], self.exact[1]), 0.01) {
            out.push("the seam step is not the exact records'".to_owned());
        }
        let ratio = |s: [f64; 2]| s[1] / s[0];
        if !within((ratio(self.patched) - ratio(self.exact)).abs(), 0.01) {
            out.push("the seam-to-quad ratio is not the exact records'".to_owned());
        }
        let [quad, seam, _] = self.flips.map(|f| f as f64);
        if seam > quad + 3.0 * (seam + quad).sqrt() {
            out.push("more outcomes flip across the seam than in the quad".to_owned());
        }
        let moved = off(self.moved, self.exact[1]);
        if moved.is_nan() || moved < 0.1 {
            out.push("VOID: the moved neighbour does not show".to_owned());
        }
        out
    }
}

/// Whether `a` takes the place of `most` as the largest: a NaN does, and nothing takes its place.
fn further(a: f64, most: f64) -> bool {
    !most.is_nan() && (a.is_nan() || a > most)
}

/// The summed absolute step between two records.
fn step(a: &Ic<f32>, b: &Ic<f32>) -> f64 {
    let (a, b) = (wide(a), wide(b));
    a.iter().zip(&b).map(|(a, b)| (a - b).abs()).sum()
}

fn wide(ic: &Ic<f32>) -> Components {
    components(&Ic {
        m: ic.m.map(f64::from),
        r: ic.r.map(|v| v.map(f64::from)),
        p: ic.p.map(|v| v.map(f64::from)),
    })
}

/// `ic` with `ulps` f32 ulps added to component `k`, where it is not zero.
fn nudged(ic: &Ic<f64>, k: Option<usize>, ulps: f64) -> Ic<f64> {
    let mut c = components(ic);
    for (i, x) in c.iter_mut().enumerate() {
        if k.is_none_or(|k| k == i) && *x != 0.0 {
            let y = (*x as f32).abs();
            *x += ulps * (f64::from(y.next_up()) - f64::from(y));
        }
    }
    from_components(&c)
}

/// The sample `(x, y)` from a patch, before it is narrowed.
fn sum(p: &Linearised, x: usize, y: usize) -> Ic<f64> {
    p.at(delta(p.half, [SIDE; 2], y * SIDE + x)).ic
}

/// One edge: the quad `address`, its right neighbour, row `y`; `None` where either has no patch.
fn edge(
    anchor: &SimConfig,
    address: QuadAddress,
    y: usize,
    pick: usize,
    march: bool,
) -> Result<Option<Tally>, String> {
    let right = QuadAddress {
        i: address.i + 1,
        ..address
    };
    let sims = [address, right].map(|address| Quad { address, n: SIDE }.sim(anchor));
    let [Ok(a), Ok(b)] = [linearise(&sims[0]), linearise(&sims[1])] else {
        return Ok(None);
    };
    let field = |sim: &SimConfig| Marcher::new(sim, [SIDE; 2], false).map_err(|e| e.to_string());
    let (left, next) = (field(&sims[0])?, field(&sims[1])?);
    let exact = |m: &Marcher, x: usize| {
        m.decoded(y * SIDE + x)
            .map(|o| o.ic)
            .map_err(|e| e.to_string())
    };
    let sums = [sum(&a, SIDE - 2, y), sum(&a, SIDE - 1, y), sum(&b, 0, y)];
    let decoded = [
        exact(&left, SIDE - 2)?,
        exact(&left, SIDE - 1)?,
        exact(&next, 0)?,
    ];
    // Each sample's mirror image in its quad's centre.
    let across = |m: &Marcher, x: usize| {
        m.decoded(SIDE * SIDE - 1 - (y * SIDE + x))
            .map(|o| components(&o.ic))
            .map_err(|e| e.to_string())
    };
    let mirrored = [
        across(&left, SIDE - 2)?,
        across(&left, SIDE - 1)?,
        across(&next, 0)?,
    ];
    let centres = [&a, &a, &b].map(|q| components(&q.centre.ic));
    let (patched, full) = (sums.map(|x| narrow(&x)), decoded.map(|x| narrow(&x)));
    let mut off = b;
    off.centre.ic = nudged(&b.centre.ic, None, 2.0);
    let mut t = Tally {
        edges: 1,
        size: components(&a.centre.ic)
            .iter()
            .fold(0.0, |m, x| nan_max(m, x.abs())),
        steepest: a
            .slopes
            .iter()
            .flatten()
            .fold(0.0, |m, x| nan_max(m, x.abs())),
        exact: [step(&full[0], &full[1]), step(&full[1], &full[2])],
        patched: [
            step(&patched[0], &patched[1]),
            step(&patched[1], &patched[2]),
        ],
        moved: step(&patched[1], &narrow(&sum(&off, 0, y))),
        records: 3,
        ..Tally::default()
    };
    for i in 0..3 {
        t.differ += usize::from(patched[i] != full[i]);
        let (p, e) = (wide(&patched[i]), wide(&full[i]));
        let (x, d) = (components(&sums[i]), components(&decoded[i]));
        for k in 0..15 {
            let near = (e[k] as f32).abs();
            let ulps = (p[k] - e[k]).abs() / (f64::from(near.next_up()) - f64::from(near));
            if further(ulps, t.furthest) {
                let bend = 0.5 * (d[k] + mirrored[i][k]) - centres[i][k];
                (t.furthest, t.there) = (ulps, [d[k], (x[k] - d[k]).abs(), bend.abs()]);
            }
        }
    }
    if march {
        let end = |ic: &Ic<f32>| -> Outcome { left.traced_ic(ic, None, &mut NoTap) };
        let last = end(&patched[1]);
        // The same record ends the same way, so only a different one is marched.
        let flips = |ic: &Ic<f32>| usize::from(*ic != patched[1] && end(ic) != last);
        // A component that moves along the plane, so the start is one the chart could have given.
        let moving: Vec<usize> = (0..15).filter(|k| a.slopes[0][*k] != 0.0).collect();
        let ulp = narrow(&nudged(&sums[1], Some(moving[pick % moving.len()]), 1.0));
        t.flips = [flips(&patched[0]), flips(&patched[2]), flips(&ulp)];
    }
    Ok(Some(t))
}

/// `edges` random edges of `anchor` at `level`, on every core.
pub fn tally(anchor: &SimConfig, level: i32, edges: usize, march: bool) -> Result<Tally, String> {
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    // Seeded by the edge, so the draw is the same on any machine.
    let draw = |k: usize| -> Result<Tally, String> {
        let mut rng = SplitMix::new((level as u64) << 32 | k as u64);
        for redrawn in 0..1000 {
            let cell = |x: u64| (x >> (64 - level)) as i32;
            let address = QuadAddress {
                level,
                i: cell(rng.next_u64()),
                j: cell(rng.next_u64()),
            };
            let y = (rng.next_u64() >> 60) as usize;
            let pick = (rng.next_u64() >> 40) as usize;
            if let Some(mut t) = edge(anchor, address, y, pick, march)? {
                t.redrawn = redrawn;
                return Ok(t);
            }
        }
        Err("almost no quad has a patch".to_owned())
    };
    let work = |lane: usize| -> Result<Vec<(usize, Tally)>, String> {
        (lane..edges)
            .step_by(threads)
            .map(|k| Ok((k, draw(k)?)))
            .collect()
    };
    std::thread::scope(|s| {
        let lanes: Vec<_> = (0..threads).map(|l| s.spawn(move || work(l))).collect();
        let mut drawn = Vec::with_capacity(edges);
        for lane in lanes {
            drawn.extend(
                lane.join()
                    .unwrap_or_else(|p| std::panic::resume_unwind(p))?,
            );
        }
        // In the edges' order, so the sums round the same on any machine too.
        drawn.sort_by_key(|(k, _)| *k);
        Ok(drawn
            .iter()
            .fold(Tally::default(), |sum, (_, t)| sum.with(t)))
    })
}

/// The measurement over `edges` edges a chart and level, as a table.
pub fn measure(edges: usize) -> Result<String, String> {
    let mut out = String::from(
        "| chart | level | edges (redrawn) | max x₀ | max slope | seam / in-quad, patched | exact | seam step, patched / exact | moved x₀ / exact | records that differ (max ulp) | flips: quad, seam, one ulp | verdict |\n|---|---|---|---|---|---|---|---|---|---|---|---|\n",
    );
    for (name, sim) in charts() {
        for level in LEVELS {
            let t = tally(&sim, level, edges, true)?;
            let wrong = t.misses();
            out.push_str(&format!(
                "| {name} | {level} | {} ({}) | {:.2} | {:.2} | {:.4} | {:.4} | {:.5} | {:.3} | {} of {} ({:.0}) | {}, {}, {} | {} |\n",
                t.edges,
                t.redrawn,
                t.size,
                t.steepest,
                t.patched[1] / t.patched[0],
                t.exact[1] / t.exact[0],
                t.patched[1] / t.exact[1],
                t.moved / t.exact[1],
                t.differ,
                t.records,
                t.furthest,
                t.flips[0],
                t.flips[1],
                t.flips[2],
                if wrong.is_empty() {
                    "PASS".to_owned()
                } else {
                    format!("missed: {}", wrong.join("; "))
                }
            ));
        }
    }
    Ok(out)
}

/// The two charts measured.
pub fn charts() -> [(&'static str, SimConfig); 2] {
    [("latent", latent()), ("(L_z, E)", Preset::LzEnergy.sim())]
}
