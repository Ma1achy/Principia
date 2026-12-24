//! Each sample's stored record, the payload a stain's read side unpacks, in the layout of the fragment's payload-side
//! buffers (`render::bind`).
//!
//! **A record** ([`Record`]) is the three per-sample elements of the group-1 buffers: the `SimState` as the full tier's
//! `SimStateFTLE`, the free-group word and the `ICDescriptor`. [`Record::read`] unpacks one with
//! `kernel::payload::sim_state_from_ftle`, the CPU form of the shader's `sample_read`, at [`Stored::read`] and [`TIER`].
//! [`Stored::bytes`] lays the records out at the ledger's offsets (`crate::synthetic`'s writers).
//!
//! **The march** is the one loop (`kernel::driver::march::march_from`) by the bound pair, the march the GPU survey's
//! lane runs (`kernel::stage::survey::march_chunk`), with the wrapper's cadence (`WrapperCadence`, under the sim key's
//! escape rule) and, where the word is marched, the word's crossings around it (`WordCadence`). Every field of the
//! `SimState` is the loop's write and `kernel::driver::cadence::monitored`'s, so a record here is the kernel loop's
//! record on the CPU, word for word.
//!
//! **A slot marches in chunks** ([`Slot::go`]): each call runs the loop from the landing the last stopped on, ending at
//! the first landing past its count of steps, with the cadence and the carried regularised state kept between calls
//! and the loop's registers taken up from what the last call stored (`Start::resumed`). Chunks cut at any landings are
//! the uncut march, bit for bit.
//!
//! **FTLE**: no shadow is marched, so the record holds the failed shadow (`kernel::driver::failure::failed_shadow`): `S`
//! the failed mark, `r_sh` and `p_sh` the sample's own `r` and `p`; the read side reads `ftle_valid` false and `ftle`
//! NaN. `ensemble_spread` is not stored; it reads NaN.
//!
//! **The grid** ([`Grid`]) is the loop's: landings `Δ_sync` apart for every pair, the event times in ticks of `τ`. A
//! column's rows are landings.

use std::sync::Arc;

use kernel::decode::{Degenerate, Ic};
use kernel::detect::collision::CollisionRadius;
use kernel::detect::label::Fired;
use kernel::detect::t0::t0;
use kernel::driver::advance::Cadence;
use kernel::driver::cadence::monitored;
use kernel::driver::cadence::{WordCadence, WrapperCadence};
use kernel::driver::carried::Carried;
use kernel::driver::failure::{decode_failed, failed_shadow};
use kernel::driver::march::{march_from, LoopUniforms, Mark, Pair, Start};
use kernel::driver::ticks::{rescale_closure, rescale_stored, rescale_times, Ticks};
use kernel::occupant::{Geom, State};
use kernel::payload::{
    bb_budget_exhausted, fgw_pack, half, sd_detail, sd_is_failed, sd_state, FreeGroupWord,
    ICDescriptor, ICDescriptorOf, ReadParams, SimState, SimStateBase, SimStateFTLE, FGW_UNBOUND,
    STATE_DECODE_FAILED, STATE_RUNNING,
};
use kernel::word::WordBuffer;
use ledger::constants::DT_MACRO_FLOOR;
use ledger::gen::read::Tier;

use super::{Field, Outcome};
use crate::contract::sim_config::EscapeRule;
use crate::first_slice::MarchKey;
use crate::uniform_echo::Echo;

/// One sample's stored record (the module's note): its `SimState` as the full tier's stored variant, its word and its
/// `ICDescriptor`, as the fragment's group-1 buffers hold them, one element each.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Record {
    /// The `SimState` buffer's element: the full tier's `SimStateFTLE`, its shadow the failed one (no FTLE).
    pub sim: SimStateFTLE,
    /// The word buffer's element, `vec4<u32>`.
    pub word: [u32; 4],
    /// The `ICDescriptor` buffer's element.
    pub ic: ICDescriptor,
}

impl Record {
    /// The record unpacked by the read side at `params` (`kernel::payload::sim_state_from_ftle`, the shader's
    /// `sample_read` on the CPU): the word bound, no ensemble, the masses the record's own `ICDescriptor`'s.
    pub fn read(&self, params: &ReadParams) -> SimState {
        kernel::payload::sim_state_from_ftle(
            &self.sim,
            self.word,
            TIER.has_word,
            f32::NAN,
            false,
            [self.ic.m0, self.ic.m1, self.ic.m2],
            params,
        )
    }

    /// The first landing this record is no use at: the one after the last its march completed, where its step budget
    /// ran out (the sticky `budget_exhausted` bit), so its outcome is undetermined from there on and the remedy is a
    /// finer step, never finer cells. `None` where the budget held. Keyed on exhaustion alone: a step cap hit, a floor
    /// hit or `saturated` leaves the march's landings usable.
    pub fn first_unusable(&self, params: &ReadParams) -> Option<u32> {
        bb_budget_exhausted(self.sim.budget_bits).then(|| {
            let tick = kernel::payload::tm_t_end_step(self.sim.times);
            kernel::payload::landings(tick, params.delta_sync, params.dt_macro) + 1
        })
    }
}

/// The tier the records are stored at: the full tier's `SimStateFTLE` (its shadow the failed one) and the word bound,
/// the checked-in WGSL's tier.
pub const TIER: Tier = Tier::FULL;

/// A field with each sample's stored record: the outcomes, the records in the same order, row by row from the bottom
/// left, and the read side's values to unpack them at.
#[derive(Clone, Debug, PartialEq)]
pub struct Stored {
    /// The field, its outcomes the march's as [`super::Cpu`] computes them.
    pub field: Field,
    /// Each sample's record, `w·h`, in the field's order.
    pub records: Vec<Record>,
    /// The read side's values for these records (the module's note, "The grid the counts are on").
    pub read: ReadParams,
    /// Each sample's steps in the interval that ends at these records' landing ([`super::interval_steps`]), in the
    /// field's order, [`NO_STEPS`] where a sample's are not known; `None` where no sample's are. Beside the records,
    /// not in them: a march's own record holds the running total alone.
    pub steps: Option<Vec<u32>>,
    /// The uniforms of the march that made the records, as sent and as received; `None` where none marched, or where they
    /// are not known.
    pub echo: Option<Arc<Echo>>,
}

/// The [`Stored::steps`] of a sample whose interval was not counted.
pub const NO_STEPS: u32 = u32::MAX;

/// The three per-sample buffers' bytes, little-endian, each element at the ledger's layout: for `render::bind::Payload`'s
/// `simstate`, `word` and `ic`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordBytes {
    /// `SimStateFTLE` per sample.
    pub simstate: Vec<u8>,
    /// `vec4<u32>` per sample.
    pub word: Vec<u8>,
    /// `ICDescriptor` per sample.
    pub ic: Vec<u8>,
}

impl Stored {
    /// The landing the records are read at. Not their tick, which past `T = 65.535` stretches with the horizon: the ends
    /// of two such runs have one tick and two times.
    pub fn landing(&self) -> u32 {
        let r = &self.read;
        kernel::payload::landings(r.horizon_steps, r.delta_sync, r.dt_macro)
    }

    /// The record of sample `(x, y)`, `y` up from the bottom row.
    pub fn record(&self, x: usize, y: usize) -> &Record {
        &self.records[y * self.field.size[0] + x]
    }

    /// Sample `(x, y)`'s record unpacked by the read side ([`Record::read`] at [`Stored::read`]).
    pub fn sample(&self, x: usize, y: usize) -> SimState {
        self.record(x, y).read(&self.read)
    }

    /// The records as the three per-sample buffers' bytes, in sample order.
    pub fn bytes(&self) -> RecordBytes {
        let le = |words: Vec<u32>| words.into_iter().flat_map(u32::to_le_bytes);
        let mut out = RecordBytes {
            simstate: Vec::new(),
            word: Vec::new(),
            ic: Vec::new(),
        };
        for r in &self.records {
            out.simstate
                .extend(le(crate::synthetic::simstate_words(&r.sim)));
            out.word.extend(r.word.iter().flat_map(|w| w.to_le_bytes()));
            out.ic.extend(le(crate::synthetic::ic_words(&r.ic)));
        }
        out
    }
}

/// The decode's `ICDescriptor`, narrowed once from f64 to f32 member by member. The plan is unclear here; chose to
/// narrow the f64 decode's because the field decodes at f64 and narrows the IC the same way.
pub fn narrow_descriptor(d: &ICDescriptorOf<f64>) -> ICDescriptor {
    let n = |x: f64| x as f32;
    ICDescriptor {
        m0: n(d.m0),
        m1: n(d.m1),
        m2: n(d.m2),
        q_mass: n(d.q_mass),
        rho_mag: n(d.rho_mag),
        lambda_mag: n(d.lambda_mag),
        rho_ratio: n(d.rho_ratio),
        rho_angle: n(d.rho_angle),
        K_0: n(d.K_0),
        V_0: n(d.V_0),
        virial_ratio: n(d.virial_ratio),
        r_min_pair_0: n(d.r_min_pair_0),
        _pad: d._pad,
        _tail: Default::default(),
    }
}

/// One sample's march and what it stores: its [`Outcome`], its `SimState` and word, and where the march ended
/// (`None` where the dispatch-time label settled it with no march).
#[derive(Clone, Copy, Debug)]
pub struct Sampled {
    /// The sample's outcome, the field's.
    pub outcome: Outcome,
    /// The full tier's stored `SimState`, the shadow the failed one.
    pub sim: SimStateFTLE,
    /// The sample's word.
    pub word: [u32; 4],
    /// The march as it ended.
    pub end: Option<Ended>,
}

/// Where a march stopped: its carried regularised state, the landings it completed, and whether it took a step after
/// the last of them.
#[derive(Clone, Copy, Debug)]
pub struct Ended {
    /// The trajectory's carried regularised state: the occupant's own numbers.
    pub carried: Carried<f32>,
    /// The landings completed.
    pub landings: u32,
    /// The march took a step after its last landing: it latched between landings, or its last interval did not land.
    pub between: bool,
}

impl Ended {
    /// The first landing at or after where the march latched: `landings`, or the next one where it stopped between.
    pub fn index(&self) -> u32 {
        self.landings + u32::from(self.between)
    }
}

/// The loop's values a field marches at: its landings `Δ_sync` apart, to its top, `landings`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    /// The loop's values.
    pub values: LoopUniforms<f32>,
}

impl Grid {
    /// The loop's values of `key` at its `Δ_sync` and the default `η`, the GPU survey's
    /// (`engine::flat_grid::survey_uniforms`).
    pub fn of(key: &MarchKey) -> Grid {
        Grid {
            values: key.loop_uniforms(),
        }
    }

    /// This grid with its top at landing `landings`.
    pub fn with_top(self, landings: u32) -> Grid {
        Grid {
            values: LoopUniforms {
                landings,
                ..self.values
            },
        }
    }

    /// The landings the march targets.
    pub fn steps(&self) -> u32 {
        self.values.landings
    }

    /// The landings' spacing, `Δ_sync`.
    pub fn quantum(&self) -> f32 {
        self.values.delta_sync
    }

    /// The tick of landing `k`.
    pub fn tick_of(&self, k: u32) -> u32 {
        self.ticks().landing(k)
    }

    /// The tick rule the event times are stored in: `Δ_sync` and the tick `τ`.
    pub fn ticks(&self) -> Ticks<f32> {
        Ticks::new(self.values.delta_sync, self.values.tick)
    }

    /// Whether `to` is this grid with another top and another tick, and nothing else: a raised horizon, which
    /// stretches the tick past `T = 65.535` and never moves a landing. A tick changes only from the unstretched
    /// `dt_step`, so every held tick is rescaled at most once. Don't allow a stretched tick to stretch again: each
    /// rescale floors, so chained raises drift every held tick down to its landing (a drag from 70 to 100 in steps
    /// of 0.01 moves an event 78 ticks early).
    pub fn raised_to(&self, to: &Grid) -> bool {
        let held = LoopUniforms {
            tick: self.values.tick,
            landings: self.values.landings,
            ..to.values
        };
        let once = to.values.tick == self.values.tick
            || self.values.tick == DT_MACRO_FLOOR.number() as f32;
        held == self.values && to.values.landings >= self.values.landings && once
    }
}

/// The stored record `sim` of a march on `from`, its event ticks moved to `to`'s tick: `from` raised to `to`
/// ([`Grid::raised_to`]).
pub fn retick(sim: SimStateFTLE, from: &Grid, to: &Grid) -> SimStateFTLE {
    let (a, b) = (from.ticks(), to.ticks());
    SimStateFTLE {
        times: rescale_times(sim.times, &a, &b),
        closure_step: half(rescale_closure(u32::from(sim.closure_step), &a, &b)),
        ..sim
    }
}

impl Grid {
    /// The read side's values for records marched on this grid: `dt_macro` the tick `τ` the event times are in,
    /// `horizon_steps` the top's tick, `delta_sync` the landings' spacing, `n_renorm` 0 and `delta_0` unused (no
    /// shadow).
    pub fn read(&self) -> ReadParams {
        ReadParams {
            dt_macro: self.values.tick,
            delta_0: 0.0,
            n_renorm: 0,
            horizon_steps: self.tick_of(self.values.landings),
            delta_sync: self.values.delta_sync,
        }
    }
}

/// The sample marched by the pair `P` on `grid` under the escape rule `rule`, and what it stores: [`start`]'s slot
/// marched to its end.
pub fn sample_under<P: Pair + 'static>(
    rule: EscapeRule,
    grid: &Grid,
    ic: &Ic<f32>,
    degenerate: Option<Degenerate>,
    radius: CollisionRadius,
    stop_on_escape: bool,
    word: bool,
) -> Sampled {
    sample_tapped::<P>(
        rule,
        grid,
        ic,
        degenerate,
        radius,
        stop_on_escape,
        word,
        &mut NoTap,
    )
}

/// [`sample_under`] with `tap` watching the march: told the state at every landing, and able to end the march short
/// ([`Tap`]). The sample's outcome and stored values are [`sample_under`]'s bit for bit wherever the tap does not stop
/// it. `tap` is a trait object so the bound occupant's traced march ([`super::occupant::Bound`]) is one function
/// pointer whichever occupant it is.
#[allow(clippy::too_many_arguments)]
pub fn sample_tapped<P: Pair + 'static>(
    rule: EscapeRule,
    grid: &Grid,
    ic: &Ic<f32>,
    degenerate: Option<Degenerate>,
    radius: CollisionRadius,
    stop_on_escape: bool,
    word: bool,
    tap: &mut dyn Tap,
) -> Sampled {
    let mut slot = start::<P>(rule, grid, ic, degenerate, radius, stop_on_escape, word);
    slot.go(u32::MAX, tap);
    slot.finish()
}

/// One sample's march, resumable: not begun, marching, or settled with the sample's record. The unit every dispatch
/// advances ([`super::Dispatch`]).
pub enum Slot {
    /// Not decoded or begun.
    Unstarted,
    /// Between two counted steps of its march.
    Marching(Box<dyn Run>),
    /// Ended, with what it stores.
    Done(Box<Sampled>),
}

impl Slot {
    /// Marches to the first landing past `work` steps under `tap`, settling the slot where its march ends; whether it is
    /// settled. A
    /// settled slot is not marched again. A slot in column mode is settled where it has no row left to stop on, and
    /// is not finished: it is asked for more rows ([`Slot::want`]) and marched on.
    pub fn go(&mut self, work: u32, tap: &mut dyn Tap) -> bool {
        match self {
            Slot::Unstarted => false,
            Slot::Done(_) => true,
            Slot::Marching(run) => {
                if !run.go(work, tap) {
                    return false;
                }
                if run.is_column() {
                    return true;
                }
                let Slot::Marching(run) = std::mem::replace(self, Slot::Unstarted) else {
                    unreachable!("the match arm is `Marching`");
                };
                *self = Slot::Done(Box::new(run.finish()));
                true
            }
        }
    }

    /// Whether the march has ended, or, in column mode, has no row left to stop on.
    pub fn settled(&self) -> bool {
        match self {
            Slot::Done(_) => true,
            Slot::Marching(run) => run.idle(),
            Slot::Unstarted => false,
        }
    }

    /// The landings the march has completed: the last its record stands on; 0 before it begins.
    pub fn boundary(&self) -> u32 {
        match self {
            Slot::Marching(run) => run.boundary(),
            Slot::Unstarted | Slot::Done(_) => 0,
        }
    }

    /// Puts a begun slot in column mode and asks for the record on each grid point of `rows`, ascending and distinct:
    /// the march stops on each in turn, and what it stores there is what a march to that point stores
    /// ([`Slot::take`]). A march to the grid's top is one run, so the rows are one column's: each of its rows is read
    /// once, as the march passes it. A slot the dispatch-time label settled has the one record on every row.
    pub fn want(&mut self, rows: &[u32]) -> Result<(), ColumnRefused> {
        match self {
            Slot::Unstarted => Err(ColumnRefused::NotMarching),
            Slot::Marching(run) => run.want(rows),
            Slot::Done(done) => {
                if !rows.windows(2).all(|w| w[0] < w[1]) {
                    return Err(ColumnRefused::Order);
                }
                let frozen = Frozen {
                    sample: **done,
                    rows: Rows {
                        want: rows.iter().copied().collect(),
                        taken: Vec::new(),
                    },
                };
                *self = Slot::Marching(Box::new(frozen));
                Ok(())
            }
        }
    }

    /// A begun march's top raised to `to`'s, which must be its grid with a higher top and at most a stretched tick
    /// ([`Grid::raised_to`]): the run goes on from where it stands, its held ticks moved to the new tick
    /// ([`retick`]), so the rows it takes after are the rows of the one march to the new top, their states and counts
    /// bit for bit and their event ticks within one tick. Refused as [`ColumnRefused::NewRun`] otherwise, including a
    /// second stretch of an already stretched tick.
    pub fn raise_top(&mut self, to: &Grid) -> Result<(), ColumnRefused> {
        match self {
            Slot::Marching(run) => run.raise_top(to),
            Slot::Unstarted | Slot::Done(_) => Err(ColumnRefused::NotMarching),
        }
    }

    /// The records a slot in column mode has taken, each on its grid point; none again.
    pub fn take(&mut self) -> Vec<(u32, Sampled)> {
        match self {
            Slot::Marching(run) => run.take(),
            Slot::Unstarted | Slot::Done(_) => Vec::new(),
        }
    }

    /// The bytes behind the slot's box: its march's own state, or its settled record.
    pub fn boxed_bytes(&self) -> usize {
        match self {
            Slot::Unstarted => 0,
            Slot::Marching(run) => size_of_val(&**run),
            Slot::Done(_) => size_of::<Sampled>(),
        }
    }

    /// The march's carried regularised state dropped, its landing, positions and record kept: what a march resumed
    /// from its stored record alone would go on from. A control's fault.
    #[cfg(feature = "controls")]
    pub fn forget_carried(&mut self) {
        if let Slot::Marching(run) = self {
            run.forget_carried();
        }
    }

    /// What a settled slot stores. Panics on a slot that has not ended, which no caller reaches: a march is run to its
    /// end before it is read.
    pub fn finish(self) -> Sampled {
        match self {
            Slot::Done(done) => *done,
            Slot::Unstarted | Slot::Marching(_) => {
                panic!("a slot is read only once its march has ended")
            }
        }
    }
}

/// A sample the dispatch-time label settled, asked for rows: every row is its one record.
struct Frozen {
    sample: Sampled,
    rows: Rows,
}

impl Run for Frozen {
    fn go(&mut self, _: u32, _: &mut dyn Tap) -> bool {
        while let Some(row) = self.rows.want.pop_front() {
            self.rows.taken.push((row, self.sample));
        }
        true
    }

    fn boundary(&self) -> u32 {
        0
    }

    fn finish(self: Box<Self>) -> Sampled {
        self.sample
    }

    fn column(&mut self) {}

    fn is_column(&self) -> bool {
        true
    }

    fn want(&mut self, rows: &[u32]) -> Result<(), ColumnRefused> {
        if !rows.windows(2).all(|w| w[0] < w[1]) {
            return Err(ColumnRefused::Order);
        }
        self.rows.want = rows.iter().copied().collect();
        Ok(())
    }

    fn idle(&self) -> bool {
        self.rows.want.is_empty()
    }

    fn raise_top(&mut self, _: &Grid) -> Result<(), ColumnRefused> {
        Ok(())
    }

    fn take(&mut self) -> Vec<(u32, Sampled)> {
        std::mem::take(&mut self.rows.taken)
    }
}

/// A march in progress, behind the occupant and escape rule it was started with ([`start`]).
pub trait Run: Send {
    /// Marches to the first landing past `work` steps under `tap`, or its end; whether the march has ended.
    fn go(&mut self, work: u32, tap: &mut dyn Tap) -> bool;

    /// The grid points completed.
    fn boundary(&self) -> u32;

    /// What the ended march stores.
    fn finish(self: Box<Self>) -> Sampled;

    /// Puts the march in column mode ([`Slot::want`]).
    fn column(&mut self);

    /// Whether the march is in column mode.
    fn is_column(&self) -> bool;

    /// Asks for the record on each grid point of `rows`, ascending and distinct, each not behind the march: a march
    /// in column mode stops on them in turn.
    fn want(&mut self, rows: &[u32]) -> Result<(), ColumnRefused>;

    /// Whether a march in column mode has no row left to stop on.
    fn idle(&self) -> bool;

    /// The march's top raised to `to`'s, where `to` is this grid with a higher top and nothing else changed.
    fn raise_top(&mut self, to: &Grid) -> Result<(), ColumnRefused>;

    /// The records taken so far, each on its grid point, and none left to take again.
    fn take(&mut self) -> Vec<(u32, Sampled)>;

    /// [`Slot::forget_carried`].
    #[cfg(feature = "controls")]
    fn forget_carried(&mut self) {}
}

/// Why a row is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColumnRefused {
    /// The rows are not ascending and distinct.
    Order,
    /// A row lies behind the grid point the march stands on: the march has gone past it, and keeps no history.
    Behind { row: u32, at: u32 },
    /// A row lies past the grid's last point, the march's top.
    PastTop { row: u32, top: u32 },
    /// The slot has not begun, or is not a march.
    NotMarching,
    /// The grid asked for is not this march's grid with a higher top: it steps on another quantum, its substep law is
    /// another, or its top is lower. The march is not a part of the run that grid describes: a new run.
    NewRun,
}

/// What a march in column mode asks for and has taken.
#[derive(Clone, Debug, Default)]
struct Rows {
    /// The grid points still to stop on, ascending.
    want: std::collections::VecDeque<u32>,
    /// The records taken, in the order of the rows.
    taken: Vec<(u32, Sampled)>,
}

/// The sample `ic` begun as a slot under the pair `P` on `grid` and the escape rule `rule`: the rule's type is the
/// cadence's, picked here once per sample. A sample the dispatch-time label settles (a decode failure, a start inside
/// `r_coll`) is a settled slot with no march.
pub fn start<P: Pair + 'static>(
    rule: EscapeRule,
    grid: &Grid,
    ic: &Ic<f32>,
    degenerate: Option<Degenerate>,
    radius: CollisionRadius,
    stop_on_escape: bool,
    word: bool,
) -> Slot {
    use kernel::detect::escape_rule as r;
    let go = match rule {
        EscapeRule::Fewbody => start_with::<P, r::Fewbody<f32>>,
        EscapeRule::Closure => start_with::<P, r::Closure<f32>>,
        EscapeRule::EnergyFloor => start_with::<P, r::EnergyFloor<f32>>,
        EscapeRule::DistanceFloor => start_with::<P, r::DistanceFloor<f32>>,
        EscapeRule::Chazy => start_with::<P, r::Chazy<f32>>,
    };
    go(grid, ic, degenerate, radius, stop_on_escape, word)
}

fn start_with<
    P: Pair + 'static,
    E: kernel::detect::escape_rule::EscapeRule<f32> + Send + 'static,
>(
    grid: &Grid,
    ic: &Ic<f32>,
    degenerate: Option<Degenerate>,
    radius: CollisionRadius,
    stop_on_escape: bool,
    word: bool,
) -> Slot {
    let empty = if word {
        fgw_pack([0; 4], 0)
    } else {
        FGW_UNBOUND
    };
    let label = t0(ic, degenerate, &radius);
    if label.state == STATE_DECODE_FAILED {
        return Slot::Done(Box::new(Sampled {
            outcome: Outcome {
                state: label.state,
                detail: label.detail,
            },
            sim: failed_shadow(decode_failed::<f32>(label.detail)),
            word: empty,
            end: None,
        }));
    }
    let wrapper = WrapperCadence::<f32, E>::with_rule(&ic.m, &ic.r, &ic.p, radius)
        .stopping_on_escape(stop_on_escape);
    let cadence = if word {
        Cad::Worded(WordCadence::new(
            wrapper,
            &ic.r,
            0,
            OwnWord(FreeGroupWord {
                free_group_word: empty,
            }),
        ))
    } else {
        Cad::Plain(wrapper)
    };
    let mut run = Marching::<P, E> {
        ic: *ic,
        grid: *grid,
        cadence: Some(cadence),
        carried: Carried::unregistered(),
        stored: SimStateBase::default(),
        mark: Mark::default(),
        marched: false,
        ended: false,
        between: false,
        rows: None,
        word,
        pair: core::marker::PhantomData,
    };
    if label.state != STATE_RUNNING {
        // Settled at dispatch (a start already inside `r_coll`): the loop's write of a march that takes no step, its
        // cadence's detectors already run on the IC.
        run.advance_to(0, u32::MAX, &mut NoTap);
        let settled = run.record();
        return Slot::Done(Box::new(Sampled {
            outcome: Outcome {
                state: label.state,
                detail: label.detail,
            },
            end: None,
            ..settled
        }));
    }
    Slot::Marching(Box::new(run))
}

/// The word's one element, owned: the crossing hook's index is always 0.
#[derive(Clone)]
struct OwnWord(FreeGroupWord);

impl WordBuffer for OwnWord {
    #[inline]
    fn load(&self, _i: usize) -> [u32; 4] {
        self.0.free_group_word
    }

    #[inline]
    fn store(&mut self, _i: usize, w: [u32; 4]) {
        self.0.free_group_word = w;
    }
}

/// The wrapper's cadence, with the word's crossings around it where the word is marched.
enum Cad<E> {
    Plain(WrapperCadence<f32, E>),
    Worded(WordCadence<f32, WrapperCadence<f32, E>, OwnWord>),
}

/// Why a march call stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Went {
    /// The march has ended: its top, a terminal, a failure, a spent budget or the tap's stop.
    Ended,
    /// It stands on the landing asked for, not ended there.
    Until,
    /// It reached the first landing past its count of steps.
    Work,
}

struct Marching<P, E> {
    ic: Ic<f32>,
    grid: Grid,
    /// Always `Some` between calls: the loop takes it by value.
    cadence: Option<Cad<E>>,
    carried: Carried<f32>,
    /// What the last call stored: the loop's own write, before the cadence's.
    stored: SimStateBase,
    mark: Mark<f32>,
    /// Whether a call has run; the first starts from the IC.
    marched: bool,
    ended: bool,
    /// A step was taken after the last landing.
    between: bool,
    /// `Some` in column mode.
    rows: Option<Rows>,
    /// The word's marched, so a record carries its own.
    word: bool,
    pair: core::marker::PhantomData<fn() -> P>,
}

impl<P: Pair, E: kernel::detect::escape_rule::EscapeRule<f32> + Send> Marching<P, E> {
    /// The march on to landing `until` (at most the top), ending at the first landing past `work` steps, or its end.
    /// A march stopped on `until` below the top stores what a march whose top is `until` stores.
    fn advance_to(&mut self, until: u32, work: u32, tap: &mut dyn Tap) -> Went {
        if self.ended {
            return Went::Ended;
        }
        let top = self.grid.values.landings;
        let end = until.min(top);
        if self.marched && self.mark.k >= end {
            return if end >= top { Went::Ended } else { Went::Until };
        }
        let u = LoopUniforms {
            landings: end,
            ..self.grid.values
        };
        let start = if self.marched {
            Start::resumed(&self.ic, &self.stored, &self.mark)
        } else {
            Start::fresh(&self.ic)
        };
        let cadence = self
            .cadence
            .take()
            .expect("a slot holds its cadence between calls");
        let ended;
        let (out, mark) = match cadence {
            Cad::Plain(c) => {
                let watched = Watched {
                    inner: c,
                    tap,
                    between: self.between,
                };
                let (out, w, mark) = march_from::<P::Reg, P::Step, f32, _, ()>(
                    &u,
                    watched,
                    &mut (),
                    &mut self.carried,
                    start,
                    end,
                    work,
                );
                ended = w.done();
                self.between = w.between;
                self.cadence = Some(Cad::Plain(w.inner));
                (out, mark)
            }
            Cad::Worded(c) => {
                let watched = Watched {
                    inner: c,
                    tap,
                    between: self.between,
                };
                let (out, w, mark) = march_from::<P::Reg, P::Step, f32, _, ()>(
                    &u,
                    watched,
                    &mut (),
                    &mut self.carried,
                    start,
                    end,
                    work,
                );
                ended = w.done();
                self.between = w.between;
                self.cadence = Some(Cad::Worded(w.inner));
                (out, mark)
            }
        };
        self.stored = out;
        self.mark = mark;
        self.marched = true;
        self.ended = ended
            || mark.k >= top
            || sd_is_failed(out.packed_a)
            || bb_budget_exhausted(out.budget_bits);
        if self.ended {
            Went::Ended
        } else if mark.k >= end {
            Went::Until
        } else {
            Went::Work
        }
    }

    /// What the march stores as it stands: the loop's write, the word's `last_symbol` mirrored into it, then the
    /// cadence's ([`monitored`]).
    fn record(&self) -> Sampled {
        let (packed_a, word, labelled) =
            match self.cadence.as_ref().expect("a slot holds its cadence") {
                Cad::Plain(c) => (self.stored.packed_a, FGW_UNBOUND, *c),
                Cad::Worded(c) => {
                    let packed_a = c.mirror_last_symbol(self.stored.packed_a);
                    let (cadence, words) = c.clone().into_parts();
                    (packed_a, words.0.free_group_word, cadence)
                }
            };
        debug_assert!(self.word || word == FGW_UNBOUND);
        let out = monitored(
            SimStateBase {
                packed_a,
                ..self.stored
            },
            &labelled,
        );
        Sampled {
            outcome: Outcome {
                state: sd_state(out.packed_a),
                detail: sd_detail(out.packed_a),
            },
            sim: failed_shadow(out),
            word,
            end: Some(Ended {
                carried: self.carried,
                landings: self.mark.k,
                between: self.between,
            }),
        }
    }
}

impl<P: Pair, E: kernel::detect::escape_rule::EscapeRule<f32> + Send> Run for Marching<P, E> {
    fn go(&mut self, work: u32, tap: &mut dyn Tap) -> bool {
        if self.rows.is_none() {
            return self.advance_to(u32::MAX, work, tap) == Went::Ended;
        }
        let mut left = work;
        loop {
            let Some(&next) = self.rows.as_ref().and_then(|r| r.want.front()) else {
                return true;
            };
            let before = self.stored.total_substeps;
            let went = self.advance_to(next, left, tap);
            left = left.saturating_sub(self.stored.total_substeps.saturating_sub(before));
            match went {
                Went::Work => return false,
                Went::Until => {
                    let record = self.record();
                    let rows = self.rows.as_mut().expect("column mode");
                    rows.want.pop_front();
                    rows.taken.push((next, record));
                }
                Went::Ended => {
                    // Every row left reads where the march ended: past a terminal, the terminal's record.
                    let record = self.record();
                    let rows = self.rows.as_mut().expect("column mode");
                    while let Some(row) = rows.want.pop_front() {
                        rows.taken.push((row, record));
                    }
                    return true;
                }
            }
        }
    }

    fn boundary(&self) -> u32 {
        self.mark.k
    }

    fn finish(self: Box<Self>) -> Sampled {
        self.record()
    }

    fn column(&mut self) {
        self.rows.get_or_insert_with(Rows::default);
    }

    fn is_column(&self) -> bool {
        self.rows.is_some()
    }

    fn want(&mut self, rows: &[u32]) -> Result<(), ColumnRefused> {
        if !rows.windows(2).all(|w| w[0] < w[1]) {
            return Err(ColumnRefused::Order);
        }
        let at = self.mark.k;
        let top = self.grid.values.landings;
        if let Some(&row) = rows.iter().find(|&&r| r > top) {
            return Err(ColumnRefused::PastTop { row, top });
        }
        // Rows behind the march are refused whether or not it has ended: no history is kept to read them from.
        if let Some(&row) = rows.iter().find(|&&r| r < at) {
            return Err(ColumnRefused::Behind { row, at });
        }
        let column = self.rows.get_or_insert_with(Rows::default);
        column.want = rows.iter().copied().collect();
        Ok(())
    }

    fn idle(&self) -> bool {
        self.rows.as_ref().is_some_and(|r| r.want.is_empty())
    }

    fn raise_top(&mut self, to: &Grid) -> Result<(), ColumnRefused> {
        if !self.grid.raised_to(to) {
            return Err(ColumnRefused::NewRun);
        }
        // A stretched tick moves the ticks the march holds, the loop's write and the cadence's clock and `d_min` stamp;
        // integration never reads the tick, so the march goes on.
        if to.values.tick != self.grid.values.tick {
            let (from, onto) = (self.grid.ticks(), to.ticks());
            self.stored = rescale_stored(self.stored, &from, &onto);
            let moved = |t: u32| from.rescale(t, &onto);
            match self.cadence.as_mut().expect("a slot holds its cadence") {
                Cad::Plain(c) => c.retick(moved),
                Cad::Worded(c) => c.inner_mut().retick(moved),
            }
            if let Some(rows) = self.rows.as_mut() {
                for (_, taken) in rows.taken.iter_mut() {
                    taken.sim = retick(taken.sim, &self.grid, to);
                }
            }
        }
        self.grid = *to;
        // A march that ended on its old top only: it goes on to the new one.
        if self.ended
            && self.mark.k < to.values.landings
            && !self.cadence.as_ref().is_some_and(|c| match c {
                Cad::Plain(c) => c.done(),
                Cad::Worded(c) => c.done(),
            })
            && !sd_is_failed(self.stored.packed_a)
            && !bb_budget_exhausted(self.stored.budget_bits)
        {
            self.ended = false;
        }
        Ok(())
    }

    fn take(&mut self) -> Vec<(u32, Sampled)> {
        self.rows
            .as_mut()
            .map(|r| std::mem::take(&mut r.taken))
            .unwrap_or_default()
    }

    #[cfg(feature = "controls")]
    fn forget_carried(&mut self) {
        self.carried = Carried::unregistered();
    }
}

/// The cadence a slot marches under: `inner`, with the tap told each landing and asked whether to stop, and whether a
/// step was taken after the last landing.
struct Watched<'a, C> {
    inner: C,
    tap: &'a mut dyn Tap,
    between: bool,
}

impl<C: Cadence<f32>> Cadence<f32> for Watched<'_, C> {
    #[inline]
    fn after_step(&mut self, state: &mut State<f32>, geom: &mut Geom<f32>) {
        self.between = true;
        self.inner.after_step(state, geom);
    }

    #[inline]
    fn done(&self) -> bool {
        self.inner.done() || self.tap.stop()
    }

    #[inline]
    fn sample(&mut self, state: &State<f32>, index: u32, quantum: f32) {
        self.between = false;
        self.inner.sample(state, index, quantum);
        self.tap.boundary(state, index, quantum);
    }

    #[inline]
    fn signals(&mut self, floored: bool, cap_hit: bool) {
        self.inner.signals(floored, cap_hit);
    }

    #[inline]
    fn regularised_drift(&mut self, drift: f32) {
        self.inner.regularised_drift(drift);
    }

    #[inline]
    fn bucket_d2(&self, r: &[[f32; 2]; 3]) -> f32 {
        self.inner.bucket_d2(r)
    }

    #[inline]
    fn clock(&mut self, completed: u32) {
        self.inner.clock(completed);
    }

    #[inline]
    fn resume(&mut self, stored: &SimStateBase) {
        self.inner.resume(stored);
    }

    #[inline]
    fn escape_final(&self) -> bool {
        self.inner.escape_final()
    }

    #[inline]
    fn latched(&mut self) {
        self.inner.latched();
    }

    #[inline]
    fn non_finite(&mut self, detail: u32) {
        self.inner.non_finite(detail);
    }

    #[inline]
    fn failure(&self) -> Fired {
        self.inner.failure()
    }

    #[inline]
    fn finish(&self, out: SimStateBase) -> SimStateBase {
        self.inner.finish(out)
    }
}

/// What a caller watching a march sees of it: the state at each sync boundary, and a stop it can ask for. The tap only
/// reads: the march and its outcome are the same bit for bit with one or without.
pub trait Tap {
    /// The state the march stands on at boundary `index` of a grid of `quantum`, the cadence's own (projected) state.
    fn boundary(&mut self, state: &State<f32>, index: u32, quantum: f32);

    /// Whether the march should stop now; the march then ends short, undecided.
    fn stop(&self) -> bool;
}

impl<T: Tap + ?Sized> Tap for &mut T {
    #[inline]
    fn boundary(&mut self, state: &State<f32>, index: u32, quantum: f32) {
        (**self).boundary(state, index, quantum);
    }

    #[inline]
    fn stop(&self) -> bool {
        (**self).stop()
    }
}

/// A tap that sees nothing and never stops.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoTap;

impl Tap for NoTap {
    #[inline]
    fn boundary(&mut self, _: &State<f32>, _: u32, _: f32) {}

    #[inline]
    fn stop(&self) -> bool {
        false
    }
}
