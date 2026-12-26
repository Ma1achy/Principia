//! One start's f64 march, a few landings at a time: what Listen hears and draws.
//!
//! The march is the hover line's ([`super::run`]) and the Inspector's: the one loop by the sim key's pair, cut at
//! landings and resumed (`kernel::driver::march`), which is the uncut march bit for bit. Because `Δ_sync` does not
//! depend on the horizon, the march to a farther horizon passes through every state of the shorter one, so running a
//! start again to a later time is the same run going on.
//!
//! A caller with no thread of its own takes [`SteppedRun::advance`] a little each frame; a worker loops it.
//!
//! **Times.** The loop tells a cadence each step's tick only, `τ` = 0.001 at best: too coarse for a spectrum. So the
//! loop is given a tick fine enough to be the time ([`fine_tick`]). `τ` stamps events and moves nothing. Don't read the
//! stored state's own times from such a march: they are 16 bits wide and wrap.

use kernel::decode::{Degenerate, Ic};
use kernel::detect::t0::t0;
use kernel::driver::advance::Cadence;
use kernel::driver::cadence::{monitored, WrapperCadence};
use kernel::driver::carried::Carried;
use kernel::driver::march::{march_from, LoopUniforms, Mark, Pair, Start as From};
use kernel::occupant::{Geom, State};
use kernel::payload::{
    bb_budget_exhausted, sd_detail, sd_is_failed, sd_state, SimStateBaseOf, STATE_DECODE_FAILED,
    STATE_ESCAPE,
};

use super::path::{Collect, Vertex, Walk};
use super::HoverError;
use crate::contract::sample::Start;
use crate::contract::sim_config::SimConfig;
use crate::field::occupant::bind;
use crate::inspector::sonify::{Ending, Run};
use crate::precision::{march_key, state_of, MarchKey64};

/// A tick fine enough to be a step's time: `Δ_sync` over a power of two, as fine as keeps `landings` intervals of it
/// inside 31 bits, and no finer than 2²⁰ to the interval.
fn fine_tick(u: &LoopUniforms<f64>) -> f64 {
    let bits = 31 - (u.landings + 1).ilog2() - 1;
    u.delta_sync / f64::from(1_u32 << bits.min(20))
}

/// A run as Listen reads it: samples no closer than `gap` in time, the last step's always among them.
struct Samples {
    gap: f64,
    tick: f64,
    run: Run,
    /// The state of the step just made, before its tick is told.
    stepped: Option<State<f64>>,
    /// The newest step not sampled.
    newest: Option<(f64, State<f64>)>,
}

impl Samples {
    fn clock(&mut self, tick: u32) {
        let Some(state) = self.stepped.take() else {
            return;
        };
        let t = f64::from(tick) * self.tick;
        let last = self.newest.as_ref().map_or(self.run.t_end(), |n| n.0);
        // The substeps of a block without a regulariser all carry the block's own tick: only the block's end has a time.
        if t <= last {
            return;
        }
        if t - self.run.t_end() >= self.gap {
            self.run.push(t, &state);
            self.newest = None;
        } else {
            self.newest = Some((t, state));
        }
    }

    fn finish(mut self) -> Run {
        if let Some((t, state)) = self.newest.take() {
            self.run.push(t, &state);
        }
        self.run
    }
}

/// The wrapper's cadence, every call forwarded, the steps recorded.
struct Recording<'a> {
    inner: WrapperCadence<f64>,
    line: &'a mut Collect<'static>,
    samples: &'a mut Samples,
    left: &'a mut Option<f64>,
}

impl Cadence<f64> for Recording<'_> {
    fn after_step(&mut self, state: &mut State<f64>, geom: &mut Geom<f64>) {
        self.inner.after_step(state, geom);
        self.line.at(state, None);
        self.samples.stepped = Some(*state);
    }

    fn done(&self) -> bool {
        self.inner.done()
    }

    fn sample(&mut self, state: &State<f64>, index: u32, quantum: f64) {
        self.inner.sample(state, index, quantum);
        self.line.at(state, Some((index, quantum)));
        if self.left.is_none() && self.inner.events().escape.fired {
            *self.left = Some(f64::from(index) * quantum);
        }
    }

    fn bucket_d2(&self, r: &[[f64; 2]; 3]) -> f32 {
        self.inner.bucket_d2(r)
    }

    fn signals(&mut self, floored: bool, cap_hit: bool) {
        self.inner.signals(floored, cap_hit);
    }

    fn regularised_drift(&mut self, drift: f64) {
        self.inner.regularised_drift(drift);
    }

    fn non_finite(&mut self, detail: u32) {
        self.inner.non_finite(detail);
    }

    fn clock(&mut self, completed: u32) {
        self.inner.clock(completed);
        self.samples.clock(completed);
    }

    fn resume(&mut self, stored: &SimStateBaseOf<f64>) {
        self.inner.resume(stored);
    }

    fn latched(&mut self) {
        self.inner.latched();
    }

    fn escape_final(&self) -> bool {
        self.inner.escape_final()
    }

    fn finish(&self, out: SimStateBaseOf<f64>) -> SimStateBaseOf<f64> {
        self.inner.finish(out)
    }
}

/// A march between two calls: what the loop hands back and takes again.
pub struct Slot64 {
    ic: Ic<f64>,
    u: LoopUniforms<f64>,
    /// None only while a call holds it.
    cadence: Option<WrapperCadence<f64>>,
    carried: Carried<f64>,
    /// What the last call stored and where it stopped; none before the first.
    at: Option<(SimStateBaseOf<f64>, Mark<f64>)>,
}

/// One call of the loop by the pair `P`, to landing `end`: whether the march has ended.
pub fn advance64<P: Pair>(slot: &mut Slot64, end: u32, record: &mut Record64) -> bool {
    let start = match &slot.at {
        Some((stored, mark)) => From::resumed(&slot.ic, stored, mark),
        None => From::fresh(&slot.ic),
    };
    let recording = Recording {
        inner: slot.cadence.take().expect("a slot between calls"),
        line: &mut record.line,
        samples: &mut record.samples,
        left: &mut record.left,
    };
    let (out, recording, mark) = march_from::<P::Reg, P::Step, f64, _, ()>(
        &slot.u,
        recording,
        &mut (),
        &mut slot.carried,
        start,
        end,
        u32::MAX,
    );
    let ended = recording.done()
        || mark.k >= slot.u.landings
        || sd_is_failed(out.packed_a)
        || bb_budget_exhausted(out.budget_bits);
    slot.cadence = Some(recording.inner);
    slot.at = Some((out, mark));
    ended
}

/// [`advance64`] at a bound pair.
pub type Advance64 = fn(&mut Slot64, u32, &mut Record64) -> bool;

/// What a stepped march has recorded.
pub struct Record64 {
    line: Collect<'static>,
    samples: Samples,
    /// When a body was first found to have left: where a march that stops on an escape stops. With the stop option off
    /// the march goes on from there, and its last time says only where it was cut off.
    left: Option<f64>,
}

/// A march in hand ([the module](self)).
pub struct SteppedRun {
    advance: Advance64,
    slot: Slot64,
    record: Record64,
    /// The landing it stops at: the horizon's, or its budget's where that is sooner.
    end: u32,
    ended: bool,
    refused: bool,
}

/// A march done.
#[derive(Clone, Debug, PartialEq)]
pub struct Marched64 {
    /// Its samples.
    pub run: Run,
    /// Its states the line is drawn through, [`super::run`]'s.
    pub vertices: Vec<Vertex>,
    /// How and when it ended; none where its budget cut it, which decided nothing.
    pub ending: Option<Ending>,
}

impl Marched64 {
    /// Whether the start is no system to march: its decode failed.
    pub fn refused(&self) -> bool {
        self.ending.is_some_and(|e| e.state == STATE_DECODE_FAILED)
    }
}

impl SteppedRun {
    /// The march of `start` under `sim`, not begun: to the horizon, or `budget` landings where that is sooner; its
    /// samples no closer than `gap` in time.
    pub fn new(
        start: &Start,
        sim: &SimConfig,
        budget: Option<u32>,
        gap: f64,
    ) -> Result<Self, HoverError> {
        Self::to(start, sim, sim.horizon.t, budget, gap)
    }

    /// [`SteppedRun::new`] to the time `horizon` in place of `sim`'s: any, since the bound on a map's horizon is on what
    /// its thousands of marches cost, and the step reads no horizon.
    pub fn to(
        start: &Start,
        sim: &SimConfig,
        horizon: f64,
        budget: Option<u32>,
        gap: f64,
    ) -> Result<Self, HoverError> {
        let key = march_key(sim).map_err(|e| HoverError::Compute(e.0))?;
        let bound = bind(sim.integrator).map_err(|e| HoverError::Field(e.into()))?;
        Ok(Self::of(
            &start.ic(),
            start.degenerate(),
            &key,
            horizon,
            bound.advance64,
            budget,
            gap,
        ))
    }

    fn of(
        ic: &Ic<f64>,
        degenerate: Option<Degenerate>,
        key: &MarchKey64,
        horizon: f64,
        advance: Advance64,
        budget: Option<u32>,
        gap: f64,
    ) -> Self {
        let mut u = key.loop_uniforms();
        // A horizon on the landing grid is that landing, whichever way its quotient rounds.
        u.landings = libm::floor(horizon / u.delta_sync * (1.0 + f64::EPSILON)) as u32;
        u.tick = fine_tick(&u);
        let refused = t0(ic, degenerate, &key.radius).state == STATE_DECODE_FAILED;
        let state = state_of(ic);
        let mut line = Collect::new(state, None, &|| false);
        let mut run = Run::of_states(&[0.0], &[state]);
        if gap > 0.0 {
            // Grown as it goes, a long run is copied whole inside one short call.
            line.vertices.reserve(u.landings as usize * 64);
            run.reserve((horizon / gap) as usize + 2);
        }
        Self {
            advance,
            end: budget.map_or(u.landings, |b| b.min(u.landings)),
            slot: Slot64 {
                ic: *ic,
                u,
                cadence: Some(
                    WrapperCadence::with_radius(&ic.m, &ic.r, &ic.p, key.radius)
                        .stopping_on_escape(key.stop_on_escape),
                ),
                carried: Carried::unregistered(),
                at: None,
            },
            record: Record64 {
                line,
                samples: Samples {
                    gap,
                    tick: u.tick,
                    run,
                    stepped: None,
                    newest: None,
                },
                left: None,
            },
            ended: refused,
            refused,
        }
    }

    /// Marches on by at most `landings`; whether the march is over.
    pub fn advance(&mut self, landings: u32) -> bool {
        if self.done() {
            return true;
        }
        let end = self.reached().saturating_add(landings).min(self.end);
        self.ended = (self.advance)(&mut self.slot, end, &mut self.record);
        self.done()
    }

    fn reached(&self) -> u32 {
        self.slot.at.as_ref().map_or(0, |(_, mark)| mark.k)
    }

    fn done(&self) -> bool {
        self.ended || (self.slot.at.is_some() && self.reached() >= self.end)
    }

    /// The march as far as it went.
    pub fn finish(self) -> Marched64 {
        let left = self.record.left;
        let run = self.record.samples.finish();
        let outcome = if self.refused {
            Some((STATE_DECODE_FAILED, 0))
        } else {
            // The loop's own record is unlabelled: how the run ended is the cadence's to write.
            self.slot
                .at
                .filter(|_| self.ended)
                .zip(self.slot.cadence.as_ref())
                .map(|((out, _), cadence)| monitored(out, cadence).packed_a)
                .map(|word| (sd_state(word), sd_detail(word)))
        };
        let ending = outcome.map(|(state, detail)| Ending {
            state,
            detail,
            t: left
                .filter(|_| state == STATE_ESCAPE)
                .unwrap_or(run.t_end()),
        });
        Marched64 {
            run,
            vertices: self.record.line.vertices,
            ending,
        }
    }
}
