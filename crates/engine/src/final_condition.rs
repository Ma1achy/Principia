//! Final-condition charts (design `principia_chart_composition.md` § 10.3): a chart `ψ` describes the state at time
//! `T`, and the start that reaches it is `F_{−T}(D(ψ(u)))`, found by flipping the momenta, marching forward `T` and
//! flipping them back (`F_{−T} = R ∘ F_T ∘ R`). The pixel's axes are state functions at `T`; its start is the answer.
//!
//! **An approximate inverse.** The default integrator is not run-reversible, so the backward run misses by its own
//! error, amplified by chaos. The miss is measured per pixel: the start found is marched forward again and its state
//! compared with the target ([`round_trip_miss`]). A pixel whose miss is past the rule ([`Rule`]) is masked, with the
//! miss kept beside it. The rule's value is the owner's to confirm; this module never carries one.
//!
//! **The start stays signed.** The start found is taken through the signed `C` (`kernel::canon::canonicalise`, which
//! moves no coordinate for a mirror), never through `Enc`: the mirror half of the state space is never folded or
//! clamped. Don't compare the forward state with the target un-canonicalised, or through `Enc`: the start was moved
//! by `C`, so the forward run reaches the target's similar image, and a mirrored comparison shows a miss the size of
//! the mirror on correct physics.
//!
//! **The horizon is per pixel, the exception of these charts only.** `C` rescales a start with `I_in ≠ 1` to `I = 1`,
//! lengths by `√I_in` and momenta by `I_in^{1/4}`, so time goes as `I_in^{3/4}`: a run of the canonical start reaches
//! the target at `T' = T / I_in^{3/4}`, not at `T`. Every other chart keeps the one global horizon. A CPU batch chart
//! with a per-pixel horizon cannot be marched by a field whose horizon is one uniform, so a GPU path takes these starts
//! with a horizon per sample (a buffer where the march reads a uniform), and the stored record's read side takes a
//! horizon per sample too; neither is built, and the field does not draw this chart yet.
//!
//! **Two misses, because the march lands only on the sync grid.** `T` is taken to its boundary and the backward run
//! ends exactly on it, so the start found is marched forward for the same time and the miss is the integrator's alone
//! ([`round_trip_miss`], [`Found::miss`]). `T'` is not on the grid: the canonical run lands on the nearest boundary
//! ([`Found::boundaries`]), off `T'` by up to half a quantum, and the state it draws is off the target by that
//! offset times the speed ([`drawn_miss`], [`Found::drawn_miss`], [`Found::grid_offset`]). Don't fold the two into
//! one: the landing error is several times the integrator's and would be masked as if the integrator had failed.
//! The masks read the integrator's.

use kernel::canon::canonicalise;
use kernel::decode::Ic;

use crate::chart_authoring::registry;
use crate::chart_batch::{BatchChart, Tag};
use crate::field;
use crate::trajectory::{Integrated, Provider, Refused, Terminal};

/// A final-condition chart: the chart `ψ` of the state at time `t`.
#[derive(Clone, Copy, Debug)]
pub struct FinalCondition {
    /// The chart whose pixels are state functions at `t`.
    pub chart: BatchChart,
    /// The time `T` of the state `ψ` describes, in the scale gauge.
    pub t: f64,
}

/// A start found.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found {
    /// The state at `T` the pixel describes, `D(ψ(u))`: signed, never folded.
    pub target: Ic<f64>,
    /// The start that reaches it, `F_{−T}` of the target, signed, at the size the backward run left it.
    pub start: Ic<f64>,
    /// The start through the signed `C`: `I = 1`, the IC the march takes.
    pub canonical: Ic<f64>,
    /// `I_in`, the start's moment of inertia before `C`.
    pub i_in: f64,
    /// This pixel's horizon, `T' = T / I_in^{3/4}`: the exception of final-condition charts.
    pub horizon: f64,
    /// The sync boundaries the forward run takes to the horizon, the nearest to it.
    pub boundaries: u32,
    /// The round-trip miss ([`round_trip_miss`]): the integrator's, on the grid.
    pub miss: f64,
    /// The miss of the state the canonical run draws ([`drawn_miss`]): the integrator's and the landing offset's; NaN
    /// when that run did not finish.
    pub drawn_miss: f64,
    /// `T'` minus the time of the boundary the canonical run lands on, in the canonical gauge.
    pub grid_offset: f64,
    /// Whether the miss is past the rule: set by [`mask`], `false` before.
    pub masked: bool,
}

/// Why a run gives no state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Failure {
    /// The state is not one the integrator takes.
    Refused(Refused),
    /// The run ends in a collision, an escape or a spent budget: no start, and why.
    Ended(Terminal),
}

impl From<Failure> for Pixel {
    fn from(f: Failure) -> Pixel {
        match f {
            Failure::Refused(r) => Pixel::Refused(r),
            Failure::Ended(t) => Pixel::Ended(t),
        }
    }
}

/// A pixel of a final-condition chart.
#[derive(Clone, Debug, PartialEq)]
pub enum Pixel {
    /// `ψ` has no state at this pixel: the chart's inverse found no root.
    NoTarget,
    /// A run is refused: the state is not one the integrator takes.
    Refused(Refused),
    /// The backward or the forward run ends in a collision, an escape or a spent budget: no start, and why.
    Ended(Terminal),
    /// A start, with its miss.
    Found(Box<Found>),
}

/// Which pixels are masked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rule {
    /// The miss is past the distance to the nearest neighbouring pixel's target: the round trip lands farther away
    /// than the picture resolves, so the pixel no longer says what it shows. No number to choose.
    Pitch,
    /// The miss is past a value the owner confirms.
    Above(f64),
}

/// The twelve position and momentum components of a canonical state.
fn components(ic: &Ic<f64>) -> [f64; 12] {
    let mut v = [0.0; 12];
    for (i, x) in ic.r.iter().chain(ic.p.iter()).flatten().enumerate() {
        v[i] = *x;
    }
    v
}

/// The largest component difference between two canonical states.
pub fn distance_between(a: &Ic<f64>, b: &Ic<f64>) -> f64 {
    components(a)
        .iter()
        .zip(components(b))
        .map(|(x, y)| (x - y).abs())
        .fold(0.0, |m: f64, d| {
            // `f64::max` drops a NaN: a non-finite state must not read as distance 0.
            if m.is_nan() || d.is_nan() {
                f64::NAN
            } else {
                m.max(d)
            }
        })
}

/// `ic` with the momenta flipped: `R`.
fn flipped(ic: &Ic<f64>) -> Ic<f64> {
    Ic {
        m: ic.m,
        r: ic.r,
        p: ic.p.map(|v| v.map(|x| -x)),
    }
}

/// The state `integrated` reaches from `start` at its last boundary, refused or ended where the run does not
/// survive.
fn march(integrated: &Integrated, start: &Ic<f64>) -> Result<Ic<f64>, Failure> {
    let held = Integrated::held(start);
    match integrated.terminal(&held) {
        Err(r) => return Err(Failure::Refused(r)),
        Ok(Some(t)) => return Err(Failure::Ended(t)),
        Ok(None) => {}
    }
    integrated
        .state(&held, u64::from(integrated.last()))
        .map_err(Failure::Refused)
}

/// The round-trip miss of a start: `start` marched forward for `t`, the time the backward run took, then through `C`,
/// against `C` of `target`. Both are on the canonical section, so a similarity and a rotation cancel, and the miss is
/// the integrator's non-reversibility. `t` is on the sync grid.
pub fn round_trip_miss(target: &Ic<f64>, start: &Ic<f64>, t: f64) -> Result<f64, Failure> {
    let half = f64::from(field::heggie_params().delta_sync) / 2.0;
    let forward = Integrated::new(t + half).map_err(Failure::Refused)?;
    let reached = march(&forward, start)?;
    Ok(distance_between(
        &canonicalise(&reached).ic,
        &canonicalise(target).ic,
    ))
}

/// The miss of the state the canonical start `canonical` draws when marched to the sync boundary nearest `horizon`:
/// [`round_trip_miss`]'s, plus the landing offset's.
pub fn drawn_miss(target: &Ic<f64>, canonical: &Ic<f64>, horizon: f64) -> Result<f64, Failure> {
    round_trip_miss(target, canonical, horizon)
}

impl FinalCondition {
    /// The pixel at the plane point `uv` of the chart's window.
    pub fn pixel(&self, uv: [f64; 2]) -> Pixel {
        let Some(record) = self.chart.solve(uv) else {
            return Pixel::NoTarget;
        };
        let target = match (record.tag, record.ic) {
            (Tag::Solved, Some(ic)) => ic,
            _ => return Pixel::NoTarget,
        };
        let half = f64::from(field::heggie_params().delta_sync) / 2.0;
        let backward = match Integrated::new(self.t + half) {
            Ok(b) => b,
            Err(r) => return Pixel::Refused(r),
        };
        let start = match march(&backward, &flipped(&target)) {
            Ok(s) => flipped(&s),
            Err(p) => return p.into(),
        };
        let c = canonicalise(&start);
        let horizon = f64::from(field::heggie_params().delta_sync) * f64::from(backward.last())
            / libm::pow(c.i_in, 0.75);
        let forward = match Integrated::new(horizon + half) {
            Ok(f) => f,
            Err(r) => return Pixel::Refused(r),
        };
        let t_eff = f64::from(field::heggie_params().delta_sync) * f64::from(backward.last());
        let miss = match round_trip_miss(&target, &start, t_eff) {
            Ok(m) => m,
            Err(p) => return p.into(),
        };
        // A diagnostic: a canonical run that fails leaves NaN here and keeps the start found.
        let drawn_miss = drawn_miss(&target, &c.ic, horizon).unwrap_or(f64::NAN);
        let landed = f64::from(field::heggie_params().delta_sync) * f64::from(forward.last());
        Pixel::Found(Box::new(Found {
            target,
            start,
            canonical: c.ic,
            i_in: c.i_in,
            horizon,
            boundaries: forward.last(),
            miss,
            drawn_miss,
            grid_offset: horizon - landed,
            masked: false,
        }))
    }

    /// The pixels of a `size` grid, row by row from the bottom left, at the cell centres of the chart's window.
    pub fn grid(&self, size: [usize; 2]) -> Vec<Pixel> {
        (0..size[0] * size[1])
            .map(|i| {
                self.pixel([
                    ((i % size[0]) as f64 + 0.5) / size[0] as f64,
                    ((i / size[0]) as f64 + 0.5) / size[1] as f64,
                ])
            })
            .collect()
    }
}

/// The distance from pixel `i`'s target to its nearest found neighbour's, `None` where it has none.
fn pitch(pixels: &[Pixel], size: [usize; 2], i: usize) -> Option<f64> {
    let Pixel::Found(me) = &pixels[i] else {
        return None;
    };
    let (x, y) = (i % size[0], i / size[0]);
    let mut near: Vec<usize> = Vec::new();
    if x > 0 {
        near.push(i - 1);
    }
    if x + 1 < size[0] {
        near.push(i + 1);
    }
    if y > 0 {
        near.push(i - size[0]);
    }
    if y + 1 < size[1] {
        near.push(i + size[0]);
    }
    near.into_iter()
        .filter_map(|j| match &pixels[j] {
            Pixel::Found(f) => Some(distance_between(
                &canonicalise(&me.target).ic,
                &canonicalise(&f.target).ic,
            )),
            _ => None,
        })
        .reduce(f64::min)
}

/// Sets each found pixel's mask by `rule`; the count masked. A pixel past the rule keeps its start and its miss, so the
/// picture can show it and say it is masked. A miss or limit that is not a number is past the rule. With `Rule::Pitch`
/// a found pixel with no found neighbour has no pitch to be past, and is never masked.
pub fn mask(pixels: &mut [Pixel], size: [usize; 2], rule: Rule) -> usize {
    let limits: Vec<Option<f64>> = (0..pixels.len())
        .map(|i| match rule {
            Rule::Pitch => pitch(pixels, size, i),
            Rule::Above(v) => Some(v),
        })
        .collect();
    let mut n = 0;
    for (p, limit) in pixels.iter_mut().zip(limits) {
        if let (Pixel::Found(f), Some(limit)) = (p, limit) {
            f.masked = f.miss.is_nan() || limit.is_nan() || f.miss > limit;
            n += usize::from(f.masked);
        }
    }
    n
}

/// `L_z²E` of a state: the conserved axis, unchanged by the scale gauge.
pub fn lz2e(ic: &Ic<f64>) -> f64 {
    let l = registry::angular_momentum(ic);
    l * l * registry::energy(ic)
}

/// The target of a found pixel on the canonical section: what the round trip is compared with, and what neighbouring
/// pixels' distances are read between.
pub fn canonical_target(found: &Found) -> Ic<f64> {
    canonicalise(&found.target).ic
}
