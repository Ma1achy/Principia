//! One pixel's two traces and where they part: the chart decoded once at f64 at the pixel, the f32 trace marched from
//! that decode as the atlas marches it, and the f64 trace beside it ([`traces`]). The two are compared, never
//! reconciled: neither run reads the other.
//!
//! **The decode** is the field's own ([`Decode`], at the point its axes' repeats reduce to), so the sim key's held `L_z`
//! and links are applied. Don't use `precision::decode_only` here: it reads neither, and both traces would be of another
//! system than the pixel's.
//!
//! The readings are given at any time. Past the measured f32 horizon a parting is no disagreement; the caller holds that
//! horizon, and says so.
//!
//! **The modes** ([`Mode`]). *Match-integrator* binds the f32 run's own sim key at f64, so the same occupant,
//! coefficients and step rule run at both precisions and what separates them is precision alone. *Adaptive RK45* puts
//! the independent reference ([`crate::precision::rk45`]) in the f64 place, for a near-collision the occupant's step rule
//! is in question on: what separates them is then precision and method together, so don't read its parting as f32's.
//!
//! **The readings.** The chords and marks are [`Pair`]'s; the divergence time is its "parted at" mark's. The separation
//! ([`separation`]) is the growth in real space: the mass-weighted distance between the two configurations over the f64
//! one's hyperradius, so an escape does not swamp it. The rate ([`growth`]) is the mean exponential rate between the marks.

use kernel::payload::STATE_RUNNING;
use kernel::shape::weighted_jacobi;

use super::gpu_trace::{run_f32_each, run_f64_from, Landing, Pair, Rounds, Run};
use crate::contract::sim_config::SimConfig;
use crate::field::chart::Decode;
use crate::precision::rk45::{self, Rk45End, Rk45Params};
use crate::precision::state_of;
use crate::quadtree::repeat::Repeats;

/// Which f64 run stands beside the f32 one (the module's note).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    /// The f32 run's own occupant, coefficients and step rule at f64.
    MatchIntegrator,
    /// The adaptive reference under these tolerances.
    AdaptiveRk45(Rk45Params),
}

/// The two traces of one pixel and their comparison.
#[derive(Clone, Debug, PartialEq)]
pub struct Traces {
    /// The f32 trace, the atlas's march.
    pub f32: Run,
    /// The f64 trace. RK45 detects no event, so in its mode this run's state reads running and its `t_end` is the last
    /// landing it reached.
    pub f64: Run,
    /// How RK45 ended, in its mode; not reached is a trace that stops early.
    pub reference: Option<Rk45End>,
    /// Whether the f32 trace ran on a GPU.
    pub on_gpu: bool,
    /// The sync quantum: landing `k` is at `k·quantum`.
    pub quantum: f64,
    /// The chords and the marks.
    pub pair: Pair,
    /// `(k, separation)` at each landing both reached ([`separation`]).
    pub separation: Vec<(u32, f64)>,
    /// The growth rate between the marks ([`growth`]).
    pub growth: Option<f64>,
}

impl Traces {
    /// The time the traces parted, the first landing past the "parted at" mark; `None` where they did not.
    pub fn divergence_time(&self) -> Option<f64> {
        self.pair.parted_at.map(|k| f64::from(k) * self.quantum)
    }
}

/// The separation of `a` from `b` at each landing both reached: `√(Σ mᵢ|Δrᵢ|²)` over `b`'s hyperradius, `b`'s masses. A
/// non-finite one reads `∞`, never a small number.
pub fn separation(a: &Run, b: &Run) -> Vec<(u32, f64)> {
    let mut theirs = b.landings.iter().peekable();
    let mut out = Vec::new();
    for la in &a.landings {
        while theirs.next_if(|l| l.k < la.k).is_some() {}
        let Some(lb) = theirs.next_if(|l| l.k == la.k) else {
            continue;
        };
        let gap: f64 = (0..3)
            .map(|i| {
                let d = [la.r[i][0] - lb.r[i][0], la.r[i][1] - lb.r[i][1]];
                b.ic.m[i] * (d[0] * d[0] + d[1] * d[1])
            })
            .sum();
        let (rho, lambda) = weighted_jacobi(lb.r, b.ic.m);
        let size = libm::hypot(
            libm::hypot(rho[0], rho[1]),
            libm::hypot(lambda[0], lambda[1]),
        );
        let s = libm::sqrt(gap) / size;
        out.push((la.k, if s.is_finite() { s } else { f64::INFINITY }));
    }
    out
}

/// The mean exponential rate at which `pair` grew from the mark `faithful` to the mark `parted`:
/// `ln(c_parted / c_faithful) / (t_parted − t_faithful)`, `c` the chords at the two landings. `None` where a mark was not
/// passed, both were at one landing, which bounds the rate from below only, or `parted` is the smaller mark.
pub fn growth(pair: &Pair, quantum: f64) -> Option<f64> {
    let (k0, k1) = (pair.faithful_until?, pair.parted_at?);
    if k1 <= k0 {
        return None;
    }
    let at = |k: u32| pair.chords.iter().find(|c| c.0 == k).map(|c| c.1);
    Some(libm::log(at(k1)? / at(k0)?) / (f64::from(k1 - k0) * quantum))
}

/// The two traces of `chart` at the chart point `uv` under `sim`, the f64 one by `mode`, compared under the marks `(faithful, parted)`;
/// `None` where `stop` said stop.
pub fn traces(
    rounds: &dyn Rounds,
    (chart, uv): (&dyn Decode, [f64; 2]),
    sim: &SimConfig,
    mode: Mode,
    (faithful, parted): (f64, f64),
    stop: &dyn Fn() -> bool,
) -> Result<Option<Traces>, String> {
    let out = chart
        .decode(Repeats::of_sim(sim).reduce(uv), sim)
        .map_err(|e| e.to_string())?;
    let runs = run_f32_each(rounds, sim, &[(out.ic, out.degenerate, false)], stop)?;
    let Some(f32) = runs.and_then(|r| r.into_iter().next()) else {
        return Ok(None);
    };
    let quantum = sim.horizon.delta_sync;
    let time = |k: u32| <f64 as From<u32>>::from(k) * quantum;
    let (f64, reference) = match mode {
        Mode::MatchIntegrator => match run_f64_from(sim, &out.ic, out.degenerate, false, stop)? {
            Some(run) => (run, None),
            None => return Ok(None),
        },
        Mode::AdaptiveRk45(params) => {
            let last = f32.landings.last().map_or(0, |l| l.k);
            let times: Vec<f64> = (0..=last).map(time).collect();
            let Some(run) = rk45::integrate_until(&state_of(&out.ic), &times, &params, stop) else {
                return Ok(None);
            };
            let landings: Vec<Landing> = (0..)
                .zip(&run.states)
                .map(|(k, s)| Landing::of(k, out.ic.m, s.r, s.p))
                .collect();
            let t_end = landings.last().map_or(0.0, |l| time(l.k));
            let trace = Run {
                ic: out.ic,
                landings,
                state: STATE_RUNNING,
                detail: 0,
                t_end,
            };
            (trace, Some(run.end))
        }
    };
    let pair = Pair::of(&f32, &f64, faithful, parted);
    Ok(Some(Traces {
        separation: separation(&f32, &f64),
        growth: growth(&pair, quantum),
        f32,
        f64,
        reference,
        on_gpu: rounds.on_gpu(),
        quantum,
        pair,
    }))
}
