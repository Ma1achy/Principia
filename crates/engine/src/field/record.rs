//! Each sample's stored record, the payload a stain's read side unpacks, in the layout of the fragment's payload-side
//! buffers (`render::bind`).
//!
//! **A record** ([`Record`]) is the three per-sample elements of the group-1 buffers: the `SimState` as the full tier's
//! `SimStateFTLE`, the free-group word and the `ICDescriptor`. [`Record::read`] unpacks one with
//! `kernel::payload::sim_state_from_ftle`, the CPU form of the shader's `sample_read`, at [`Stored::read`] and [`TIER`].
//! [`Stored::bytes`] lays the records out at the ledger's offsets (`crate::synthetic`'s writers).
//!
//! **Where each value comes from**: the field's own march, the bound occupant through its seam ([`Seam`]) or Heggie ×
//! RK4 directly ([`Direct`]), each field written by the kernel's writer for it:
//! - `(r, p)` where the march stopped, and the label, from the march;
//! - the monitored and detected fields (`E_0`, `Lz_0`, `saturated`, `dmin_pair`, `d_min`, `I_max`, `dE_max`, `dLz_max`,
//!   `dE_reg`, `floor_hits`, `cap_hits`, `coll_floor`, the lagged shape register), from the wrapper's cadence through
//!   `kernel::driver::wrapper::monitored`;
//! - `t_dmin_step`, from that cadence's clock, driven at each sync boundary ([`Sampling`]);
//! - the word and `last_symbol`, from `kernel::driver::cadence::WordCadence` around the wrapper's cadence, in
//!   [`Stored`] only ([`sample`]'s `word`);
//! - the shape readout (`theta`, `_reserved`, `closure_min`, `closure_step`, `departed`) and the Welford co-moments
//!   (`mean_y`, `C_ty`), at each sync boundary landed on ([`Boundaries`]);
//! - `t_end_step`, the grid points completed; `total_substeps`, the steps the cadence followed; `budget_exhausted`,
//!   where the step budget ran out;
//! - the `ICDescriptor`, the decode's, narrowed once from f64.
//!
//! Each wrapping cadence only reads the state and passes every call on.
//!
//! **FTLE**: no shadow is marched, so the record holds the failed shadow
//! (`kernel::driver::failure::failed_shadow`): `S` the failed mark, `r_sh` and `p_sh` the sample's own `r` and `p`;
//! the read side reads `ftle_valid` false and `ftle` NaN. `ensemble_spread` is not stored; it reads NaN.
//!
//! **The grid the counts are on** ([`Grid`]): the step counts (`t_end_step`, `t_dmin_step`, `closure_step`, the Welford
//! `n`) count the occupant's grid points, and [`Stored::read`] carries that grid's spacing as `dt_macro` and the point
//! the march targets as `horizon_steps`: sync boundaries, `Δ_sync` apart, under a regularisation, which owns its time
//! mapping; the sim key's macro-steps under `none`.

use kernel::decode::{Degenerate, Ic};
use kernel::detect::collision::CollisionRadius;
use kernel::detect::escape_rule::DefaultRule;
use kernel::detect::label::Fired;
use kernel::detect::t0::t0;
use kernel::driver::advance::{Advance, AdvanceParams, Cadence, Lent, Reached};
use kernel::driver::cadence::{WordCadence, WrapperCadence};
use kernel::driver::carried::{Carried, Resume};
use kernel::driver::failure::{decode_failed, failed_shadow};
use kernel::driver::shape::Readout;
use kernel::driver::substep::{NsubThresholds, SubstepState};
use kernel::driver::welford::{self, Welford};
use kernel::driver::wrapper::monitored;
use kernel::occupant::rk4::Rk4;
use kernel::occupant::{Geom, State};
use kernel::payload::{
    fgw_pack, pack_times, sd_detail, sd_state, set_d_min_unset, set_detail, set_dmin_pair,
    set_state, FreeGroupWord, ICDescriptor, ICDescriptorOf, ReadParams, SimState, SimStateBaseOf,
    SimStateFTLE, FGW_UNBOUND, SD_DMIN_PAIR_SENTINEL, STATE_BOUNDED, STATE_DECODE_FAILED,
    STATE_RUNNING, STATE_SIM_FAILED,
};
use kernel::regularisation::az::{End, ExplicitTest};
use kernel::regularisation::budget::latch_exhausted;
use kernel::regularisation::heggie::{march, HgAdvanced, HgParams};
use kernel::regularisation::sync::{boundary_at_or_before, delta_sync};
use kernel::word::WordBuffer;
use ledger::gen::read::Tier;

use super::{Field, Outcome};
use crate::contract::sim_config::EscapeRule;
use crate::first_slice::MarchKey;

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
}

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

/// The read side's values for records marched over `k_target` sync boundaries of `params`' `Δ_sync` (the module's
/// note): `dt_macro` is `Δ_sync`, `horizon_steps` is `k_target`, `n_renorm` 0 and `delta_0` unused (no shadow).
pub fn read_params(k_target: u32, params: &HgParams<f32>) -> ReadParams {
    ReadParams {
        dt_macro: params.delta_sync,
        delta_0: 0.0,
        n_renorm: 0,
        horizon_steps: k_target,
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

/// One sample's march and what it stores: its [`Outcome`], its `SimState` and word, and where the march ended, `X`
/// ([`March::End`]): Heggie's `HgAdvanced` for its direct march, the trajectory's carried buffer for an occupant
/// marched through the seam (`None` where the dispatch-time label settled it with no march).
#[derive(Clone, Copy, Debug)]
pub struct Sampled<X = HgAdvanced<f32>> {
    /// The sample's outcome, the field's.
    pub outcome: Outcome,
    /// The full tier's stored `SimState`, the shadow the failed one.
    pub sim: SimStateFTLE,
    /// The sample's word.
    pub word: [u32; 4],
    /// The march as it ended.
    pub end: Option<X>,
}

/// How a march from the IC ended: the state it stopped on, the steps the cadence followed, and why it stopped,
/// [`Reached::Target`] only where it completed its grid.
#[derive(Clone, Copy, Debug)]
pub struct Ran {
    /// The Cartesian state where the march stopped.
    pub state: State<f32>,
    /// The steps the cadence followed, `total_substeps`.
    pub substeps: u32,
    /// Why it stopped.
    pub reached: Reached,
}

/// A march of one sample from its IC under a cadence that wraps the wrapper's ([`Sampling`]).
pub trait March {
    /// What the march hands back beside [`Ran`].
    type End: Copy;

    /// The march from `state` at `t = 0`, `cadence` after every step and at every grid point.
    fn run<C: Cadence<f32>>(&self, state: &State<f32>, cadence: &mut C) -> (Ran, Self::End);
}

/// Heggie × RK4's direct march at runtime values (`kernel::regularisation::heggie::march`), to `k_target` sync
/// boundaries: the march the trajectory interface reads (`crate::trajectory::Integrated`) and the reference the
/// field's march through the seam is held to, bit for bit.
#[derive(Clone, Copy, Debug)]
pub struct Direct<'a> {
    /// The boundaries marched to.
    pub k_target: u32,
    /// Heggie's values.
    pub params: &'a HgParams<f32>,
}

impl March for Direct<'_> {
    type End = HgAdvanced<f32>;

    fn run<C: Cadence<f32>>(&self, state: &State<f32>, cadence: &mut C) -> (Ran, HgAdvanced<f32>) {
        let out = march::<Rk4, f32, _, _>(
            state,
            self.k_target,
            self.params,
            cadence,
            &mut ExplicitTest,
        );
        let reached = match out.count.end {
            End::NonFinite => Reached::NonFinite,
            End::Exhausted => Reached::Exhausted,
            End::Done | End::Marching if out.boundary >= self.k_target => Reached::Target,
            End::Done | End::Marching => Reached::Short,
        };
        let ran = Ran {
            state: out.state,
            substeps: out.count.accepted,
            reached,
        };
        (ran, out)
    }
}

/// The grid a march through the seam counts on, and the wrapper's substep law: an occupant that samples on its own
/// sync grid (`Advance::OWN_SAMPLING`) counts sync boundaries, `Δ_sync` apart, to the last at or before the horizon;
/// one that does not counts the sim key's macro-steps, `dt_macro` apart, to its `horizon_steps`, the wrapper's grid.
/// Don't put a stepper on the sync grid: the substep law's thresholds are sized for `dt_macro`, and at `Δ_sync` its
/// steps would be about a hundred times too long.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    /// The grid's spacing in physical time.
    pub quantum: f32,
    /// The grid points the march targets.
    pub steps: u32,
    /// The substep law's `N_sub` thresholds, the sim key's.
    pub thresholds: NsubThresholds,
    /// The substep law's `N_max`, the sim key's.
    pub n_max: u32,
}

impl Grid {
    /// The grid of an occupant that samples on its own grid where `own_sampling`, under `key` to the horizon `t`.
    pub fn of(own_sampling: bool, key: &MarchKey, t: f64) -> Grid {
        let l = &key.loop_values;
        let (quantum, steps) = if own_sampling {
            let q = delta_sync::<f32>();
            (q, boundary_at_or_before(t, f64::from(q)))
        } else {
            (l.dt_macro, l.horizon_steps)
        };
        Grid {
            quantum,
            steps,
            thresholds: l.thresholds,
            n_max: l.n_max,
        }
    }

    /// The read side's values for records marched on this grid: `dt_macro` its spacing, `horizon_steps` its points,
    /// `n_renorm` 0 and `delta_0` unused (no shadow).
    pub fn read(&self) -> ReadParams {
        ReadParams {
            dt_macro: self.quantum,
            delta_0: 0.0,
            n_renorm: 0,
            horizon_steps: self.steps,
        }
    }
}

/// The occupant `A` marched through its seam over a [`Grid`]: one `ADVANCE` per grid step, in the kernel wrapper's
/// order (`kernel::driver::wrapper`): `N_sub` from the substep law on the cadence's `d²`, then `ADVANCE` with the
/// trajectory's carried buffer, then, where the step reached its target and `A` does not sample on its own, the
/// grid point's sample. It ends at the grid's last point, on the cadence's `done`, or where `ADVANCE` reports the
/// march ended. An occupant that owns its time mapping ignores `N_sub` and lands each call on its sync boundary.
#[derive(Clone, Copy, Debug)]
pub struct Seam<'a, A> {
    grid: &'a Grid,
    occupant: core::marker::PhantomData<A>,
}

impl<'a, A> Seam<'a, A> {
    /// `A` over `grid`.
    pub fn on(grid: &'a Grid) -> Self {
        Seam {
            grid,
            occupant: core::marker::PhantomData,
        }
    }
}

impl<A: Advance> March for Seam<'_, A> {
    type End = Carried<f32>;

    fn run<C: Cadence<f32>>(&self, state: &State<f32>, cadence: &mut C) -> (Ran, Carried<f32>) {
        let mut walk = Journey::new(state);
        walk.go::<A, C>(self.grid, cadence, u32::MAX);
        (walk.ran(self.grid), walk.carried)
    }
}

/// Why a [`Journey::go_to`] call stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Went {
    /// The march has ended: its last grid point, a terminal, or the occupant's end.
    Ended,
    /// It stands on the grid point asked for, not ended there.
    Until,
    /// It took its count of steps.
    Work,
}

/// A march through the seam that can stop between two counted steps and go on: [`Seam`]'s loop with its locals kept.
/// A call to [`Journey::go`] takes `work` counted steps, at the most the step that reaches the count, and the calls
/// concatenated are the one call with no bound, bit for bit: the loop is the same loop and its state is all here.
///
/// The unit of work is a counted step ([`Advance::advance_work`]): an occupant that owns its time mapping pauses
/// inside the interval to its next sync boundary, so no call runs a lane to a boundary, and a lane's work is the same
/// whichever lane it is. The landing's retakes are the exception: one iteration of the interval, never cut, so a call
/// that lands can run up to the landing's 68 retakes past its count.
#[derive(Clone, Copy, Debug)]
pub struct Journey {
    s: State<f32>,
    geom: Geom<f32>,
    law: SubstepState,
    /// The grid points completed.
    k: u32,
    /// The steps the cadence followed, `total_substeps`.
    substeps: u32,
    last: Reached,
    carried: Carried<f32>,
    /// The interval a paused call left, with the step it was sized for.
    resume: Resume<f32>,
    pending: Option<AdvanceParams<f32>>,
}

impl Journey {
    /// A march from `state` at grid point 0.
    pub fn new(state: &State<f32>) -> Self {
        Journey {
            s: *state,
            geom: Geom::new(&state.m, &state.r),
            law: SubstepState::default(),
            k: 0,
            substeps: 0,
            last: Reached::Target,
            carried: Carried::unregistered(),
            resume: Resume::idle(),
            pending: None,
        }
    }

    /// Takes `work` counted steps under `cadence` over `g`, or fewer where the march ends first; whether it has ended
    /// (its last grid point reached, a terminal, or the occupant's end), which `cadence`'s `done` is part of, so a tap
    /// that stops the march ends it here.
    pub fn go<A: Advance, C: Cadence<f32>>(
        &mut self,
        g: &Grid,
        cadence: &mut C,
        work: u32,
    ) -> bool {
        self.go_to::<A, C>(g, cadence, work, u32::MAX).0 == Went::Ended
    }

    /// [`Journey::go`] that also stops, between two steps, on grid point `until` where the march has not ended there:
    /// the steps it took, and why it stopped. The loop is `go`'s, so calls that stop at different points and go on
    /// are the one call with no bound, bit for bit.
    pub fn go_to<A: Advance, C: Cadence<f32>>(
        &mut self,
        g: &Grid,
        cadence: &mut C,
        work: u32,
        until: u32,
    ) -> (Went, u32) {
        let mut used = 0u32;
        while self.k < g.steps && self.last == Reached::Target && !cadence.done() {
            if self.k >= until {
                return (Went::Until, used);
            }
            if used >= work {
                return (Went::Work, used);
            }
            // The substep law is asked once per grid step, where the step begins: a step resumed keeps its count.
            let params = self.pending.take().unwrap_or_else(|| AdvanceParams {
                dt_macro: g.quantum,
                n_sub: self
                    .law
                    .macro_step(cadence.bucket_d2(&self.s.r), &g.thresholds, g.n_max),
            });
            let steps_before = self.carried.steps;
            let (out, reached, paused) = A::advance_work(
                &self.s,
                &self.geom,
                self.k,
                self.k + 1,
                &params,
                cadence,
                &mut self.carried,
                work - used,
                &mut self.resume,
            );
            // An occupant that owns its time mapping counts its retakes in its running total; a stepper's steps are
            // its own count.
            let took = if A::OWN_SAMPLING {
                self.carried.steps - steps_before
            } else {
                out.substeps
            };
            used = used.saturating_add(took);
            self.substeps += out.substeps;
            (self.s, self.geom) = (out.state, out.geom);
            if paused {
                self.pending = Some(params);
                return (Went::Work, used);
            }
            self.last = reached;
            if reached == Reached::Target {
                self.k += 1;
                if !A::OWN_SAMPLING {
                    cadence.sample(&self.s, self.k, g.quantum);
                }
            }
        }
        (Went::Ended, used)
    }

    /// How the march stands: [`Reached::Target`] only where it completed its grid.
    pub fn ran(&self, g: &Grid) -> Ran {
        let reached = match self.last {
            Reached::NonFinite | Reached::Exhausted => self.last,
            Reached::Target | Reached::Short if self.k >= g.steps => Reached::Target,
            Reached::Target | Reached::Short => Reached::Short,
        };
        Ran {
            state: self.s,
            substeps: self.substeps,
            reached,
        }
    }

    /// The grid points completed: the last boundary a record stands on.
    pub fn boundary(&self) -> u32 {
        self.k
    }
}

/// The sample `ic`, decoded with the tag `degenerate`, marched by Heggie × RK4 at f32 over `k_target` sync boundaries
/// with `params` ([`Direct`]) under the collision threshold `radius` and the stop option `stop_on_escape` (the field
/// module's note), and what it stores (the module's note). With `word` false the word's crossing cadence is not run and
/// the word stored is `FGW_UNBOUND`, which every word-derived predicate, `last_symbol`'s among them, reads as invalid.
pub fn sample(
    ic: &Ic<f32>,
    degenerate: Option<Degenerate>,
    radius: CollisionRadius,
    k_target: u32,
    params: &HgParams<f32>,
    stop_on_escape: bool,
    word: bool,
) -> Sampled {
    sample_with::<_, DefaultRule<f32>, NoTap>(
        &Direct { k_target, params },
        ic,
        degenerate,
        radius,
        stop_on_escape,
        word,
        &mut NoTap,
    )
}

/// The sample marched by the occupant `A` through its seam over `grid` ([`Seam`]) under the escape rule `rule`, and
/// what it stores: [`sample`]'s record, the march the bound occupant's. It is [`start`]'s slot marched to its end.
pub fn sample_under<A: Advance + 'static>(
    rule: EscapeRule,
    grid: &Grid,
    ic: &Ic<f32>,
    degenerate: Option<Degenerate>,
    radius: CollisionRadius,
    stop_on_escape: bool,
    word: bool,
) -> Sampled<Carried<f32>> {
    sample_tapped::<A>(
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

/// [`sample_under`] with `tap` watching the march: told the state at every sync boundary, and able to end the march
/// short ([`Tap`]). The sample's outcome and stored values are [`sample_under`]'s bit for bit wherever the tap does not
/// stop it. `tap` is a trait object so the bound occupant's traced march ([`super::occupant::Bound`]) is one function
/// pointer whichever occupant it is.
#[allow(clippy::too_many_arguments)]
pub fn sample_tapped<A: Advance + 'static>(
    rule: EscapeRule,
    grid: &Grid,
    ic: &Ic<f32>,
    degenerate: Option<Degenerate>,
    radius: CollisionRadius,
    stop_on_escape: bool,
    word: bool,
    tap: &mut dyn Tap,
) -> Sampled<Carried<f32>> {
    let mut slot = start::<A>(rule, grid, ic, degenerate, radius, stop_on_escape, word);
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
    Done(Box<Sampled<Carried<f32>>>),
}

impl Slot {
    /// Takes `work` counted steps under `tap`, settling the slot where its march ends; whether it is settled. A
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

    /// The grid points the march has completed: the last boundary its record stands on; 0 before it begins.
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

    /// A begun march's top raised to `to`'s, which must be its grid with a higher top and nothing else changed (the
    /// regularised occupants' grid never reads the horizon, and an unregularised one's does where `dt_macro` follows
    /// it): the run goes on from where it stands, so the rows it takes after are the rows of the one march to the new
    /// top, bit for bit. Refused as [`ColumnRefused::NewRun`] otherwise.
    pub fn raise_top(&mut self, to: &Grid) -> Result<(), ColumnRefused> {
        match self {
            Slot::Marching(run) => run.raise_top(to),
            Slot::Unstarted | Slot::Done(_) => Err(ColumnRefused::NotMarching),
        }
    }

    /// The records a slot in column mode has taken, each on its grid point; none again.
    pub fn take(&mut self) -> Vec<(u32, Sampled<Carried<f32>>)> {
        match self {
            Slot::Marching(run) => run.take(),
            Slot::Unstarted | Slot::Done(_) => Vec::new(),
        }
    }

    /// What a settled slot stores. Panics on a slot that has not ended, which no caller reaches: a march is run to its
    /// end before it is read.
    pub fn finish(self) -> Sampled<Carried<f32>> {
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
    sample: Sampled<Carried<f32>>,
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

    fn finish(self: Box<Self>) -> Sampled<Carried<f32>> {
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

    fn take(&mut self) -> Vec<(u32, Sampled<Carried<f32>>)> {
        std::mem::take(&mut self.rows.taken)
    }
}

/// A march in progress, behind the occupant and escape rule it was started with ([`start`]).
pub trait Run: Send {
    /// Takes `work` counted steps under `tap`; whether the march has ended ([`Journey::go`]).
    fn go(&mut self, work: u32, tap: &mut dyn Tap) -> bool;

    /// The grid points completed.
    fn boundary(&self) -> u32;

    /// What the ended march stores.
    fn finish(self: Box<Self>) -> Sampled<Carried<f32>>;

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
    fn take(&mut self) -> Vec<(u32, Sampled<Carried<f32>>)>;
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
    taken: Vec<(u32, Sampled<Carried<f32>>)>,
}

/// The sample `ic` begun as a slot under the occupant `A` over `grid` and the escape rule `rule`: the rule's type is
/// the cadence's, picked here once per sample. A sample the dispatch-time label settles (a decode failure, a start
/// inside `r_coll`) is a settled slot with no march.
pub fn start<A: Advance + 'static>(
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
        EscapeRule::Fewbody => start_with::<A, r::Fewbody<f32>>,
        EscapeRule::Closure => start_with::<A, r::Closure<f32>>,
        EscapeRule::EnergyFloor => start_with::<A, r::EnergyFloor<f32>>,
        EscapeRule::DistanceFloor => start_with::<A, r::DistanceFloor<f32>>,
        EscapeRule::Chazy => start_with::<A, r::Chazy<f32>>,
    };
    go(grid, ic, degenerate, radius, stop_on_escape, word)
}

fn start_with<
    A: Advance + 'static,
    E: kernel::detect::escape_rule::EscapeRule<f32> + Send + 'static,
>(
    grid: &Grid,
    ic: &Ic<f32>,
    degenerate: Option<Degenerate>,
    radius: CollisionRadius,
    stop_on_escape: bool,
    word: bool,
) -> Slot {
    match begin::<E, Carried<f32>>(ic, degenerate, radius, stop_on_escape, word) {
        Err(settled) => Slot::Done(settled),
        Ok(live) => {
            let cadence = if word {
                Cad::Worded(WordCadence::new(
                    live.cadence,
                    &ic.r,
                    0,
                    OwnWord(FreeGroupWord {
                        free_group_word: live.empty,
                    }),
                ))
            } else {
                Cad::Plain(live.cadence)
            };
            Slot::Marching(Box::new(Marching::<A, E> {
                grid: *grid,
                walk: Journey::new(&live.state),
                cadence,
                boundaries: live.boundaries,
                rows: None,
                word,
                occupant: core::marker::PhantomData,
            }))
        }
    }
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

struct Marching<A, E> {
    grid: Grid,
    walk: Journey,
    cadence: Cad<E>,
    boundaries: Boundaries,
    /// `Some` in column mode.
    rows: Option<Rows>,
    /// The word's marched, so a record carries its own.
    word: bool,
    occupant: core::marker::PhantomData<fn() -> A>,
}

impl<A: Advance, E: kernel::detect::escape_rule::EscapeRule<f32> + Send> Marching<A, E> {
    /// The march on to grid point `until` or `work` steps, whichever is first, or its end ([`Journey::go_to`]).
    fn advance_to(&mut self, until: u32, work: u32, tap: &mut dyn Tap) -> (Went, u32) {
        let mut tap = tap;
        match &mut self.cadence {
            Cad::Plain(c) => {
                let mut around = self.boundaries.around_tapped(c, &mut tap);
                self.walk
                    .go_to::<A, _>(&self.grid, &mut around, work, until)
            }
            Cad::Worded(c) => {
                let mut around = self.boundaries.around_tapped(c, &mut tap);
                self.walk
                    .go_to::<A, _>(&self.grid, &mut around, work, until)
            }
        }
    }

    /// What the march stores if its horizon were grid point `row`: [`Run::finish`] on a copy, the grid ending at
    /// `row`. A march that has not reached `row` has ended before it (a terminal), and says so as the march to `row`
    /// would, its labels the cadence's.
    fn record_at(&self, row: u32) -> Sampled<Carried<f32>> {
        let grid = Grid {
            steps: row,
            ..self.grid
        };
        let ran = self.walk.ran(&grid);
        let (cadence, word, last_symbol) = match &self.cadence {
            Cad::Plain(c) => (*c, FGW_UNBOUND, 0),
            Cad::Worded(c) => {
                let last_symbol = c.mirror_last_symbol(0);
                let (cadence, words) = c.clone().into_parts();
                (cadence, words.0.free_group_word, last_symbol)
            }
        };
        debug_assert!(self.word || word == FGW_UNBOUND);
        conclude(
            &self.boundaries,
            &cadence,
            ran,
            self.walk.carried,
            last_symbol,
            word,
        )
    }
}

impl<A: Advance, E: kernel::detect::escape_rule::EscapeRule<f32> + Send> Run for Marching<A, E> {
    fn go(&mut self, work: u32, tap: &mut dyn Tap) -> bool {
        if self.rows.is_none() {
            return self.advance_to(u32::MAX, work, tap).0 == Went::Ended;
        }
        let mut left = work;
        loop {
            let Some(&next) = self.rows.as_ref().and_then(|r| r.want.front()) else {
                return true;
            };
            let (went, used) = self.advance_to(next, left, tap);
            left = left.saturating_sub(used);
            match went {
                Went::Work => return false,
                Went::Until => {
                    let record = self.record_at(next);
                    let rows = self.rows.as_mut().expect("column mode");
                    rows.want.pop_front();
                    rows.taken.push((next, record));
                }
                Went::Ended => {
                    // Every row left reads where the march ended: past a terminal, the terminal's record.
                    while let Some(&row) = self.rows.as_ref().and_then(|r| r.want.front()) {
                        let record = self.record_at(row);
                        let rows = self.rows.as_mut().expect("column mode");
                        rows.want.pop_front();
                        rows.taken.push((row, record));
                    }
                    return true;
                }
            }
        }
    }

    fn boundary(&self) -> u32 {
        self.walk.boundary()
    }

    fn finish(self: Box<Self>) -> Sampled<Carried<f32>> {
        let this = *self;
        let ran = this.walk.ran(&this.grid);
        let (cadence, word, last_symbol) = match this.cadence {
            Cad::Plain(c) => (c, FGW_UNBOUND, 0),
            Cad::Worded(c) => {
                let last_symbol = c.mirror_last_symbol(0);
                let (cadence, words) = c.into_parts();
                (cadence, words.0.free_group_word, last_symbol)
            }
        };
        conclude(
            &this.boundaries,
            &cadence,
            ran,
            this.walk.carried,
            last_symbol,
            word,
        )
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
        let at = self.walk.boundary();
        let top = self.grid.steps;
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
        let same_but_top = Grid {
            steps: self.grid.steps,
            ..*to
        } == self.grid;
        if !same_but_top || to.steps < self.grid.steps {
            return Err(ColumnRefused::NewRun);
        }
        self.grid.steps = to.steps;
        Ok(())
    }

    fn take(&mut self) -> Vec<(u32, Sampled<Carried<f32>>)> {
        self.rows
            .as_mut()
            .map(|r| std::mem::take(&mut r.taken))
            .unwrap_or_default()
    }
}

/// What a march has before it begins: the cadence, the boundary samples, the IC's state and the word's empty value.
struct Live<E> {
    cadence: WrapperCadence<f32, E>,
    boundaries: Boundaries,
    state: State<f32>,
    empty: [u32; 4],
}

/// The sample's beginning: the dispatch-time label, which settles a decode failure or a start already inside `r_coll`
/// with no march (the settled sample returned), else the march's cadence and starting state.
fn begin<E: kernel::detect::escape_rule::EscapeRule<f32>, X>(
    ic: &Ic<f32>,
    degenerate: Option<Degenerate>,
    radius: CollisionRadius,
    stop_on_escape: bool,
    word: bool,
) -> Result<Live<E>, Box<Sampled<X>>> {
    let empty = if word {
        fgw_pack([0; 4], 0)
    } else {
        FGW_UNBOUND
    };
    let start = t0(ic, degenerate, &radius);
    if start.state == STATE_DECODE_FAILED {
        return Err(Box::new(Sampled {
            outcome: Outcome {
                state: start.state,
                detail: start.detail,
            },
            sim: failed_shadow(decode_failed::<f32>(start.detail)),
            word: empty,
            end: None,
        }));
    }
    let cadence = WrapperCadence::<f32, E>::with_rule(&ic.m, &ic.r, &ic.p, radius)
        .stopping_on_escape(stop_on_escape);
    let boundaries = Boundaries::fresh(ic);
    if start.state != STATE_RUNNING {
        // Settled at dispatch, with no march (a start already inside `r_coll`): the wrapper's write of a run that takes
        // no step, its cadence's detectors already run on the IC, every count 0.
        let base = boundaries.store(SimStateBaseOf {
            r: ic.r,
            p: ic.p,
            packed_a: unset_latches(set_state(0, STATE_RUNNING)),
            ..SimStateBaseOf::default()
        });
        return Err(Box::new(Sampled {
            outcome: Outcome {
                state: start.state,
                detail: start.detail,
            },
            sim: failed_shadow(monitored(base, &cadence)),
            word: empty,
            end: None,
        }));
    }
    Ok(Live {
        cadence,
        boundaries,
        state: State {
            m: ic.m,
            r: ic.r,
            p: ic.p,
        },
        empty,
    })
}

/// The sample's end: its march `ran`, labelled by `cadence` and stored with the boundary samples.
fn conclude<E: kernel::detect::escape_rule::EscapeRule<f32>, X>(
    boundaries: &Boundaries,
    cadence: &WrapperCadence<f32, E>,
    ran: Ran,
    end: X,
    last_symbol: u32,
    word: [u32; 4],
) -> Sampled<X> {
    let (code, detail) = match ran.reached {
        Reached::NonFinite => (STATE_SIM_FAILED, super::failed_detail(&ran.state)),
        Reached::Exhausted | Reached::Short => (STATE_RUNNING, 0),
        Reached::Target => (STATE_BOUNDED, 0),
    };
    let labelled_march = set_detail(set_state(last_symbol, code), detail);
    let base = boundaries.store(SimStateBaseOf {
        r: ran.state.r,
        p: ran.state.p,
        packed_a: unset_latches(labelled_march),
        total_substeps: ran.substeps,
        budget_bits: latch_exhausted(0, ran.reached == Reached::Exhausted),
        ..SimStateBaseOf::default()
    });
    let labelled = monitored(base, cadence);
    Sampled {
        outcome: Outcome {
            state: sd_state(labelled.packed_a),
            detail: sd_detail(labelled.packed_a),
        },
        sim: failed_shadow(labelled),
        word,
        end: Some(end),
    }
}

fn sample_with<M: March, E: kernel::detect::escape_rule::EscapeRule<f32>, T: Tap>(
    march: &M,
    ic: &Ic<f32>,
    degenerate: Option<Degenerate>,
    radius: CollisionRadius,
    stop_on_escape: bool,
    word: bool,
    tap: &mut T,
) -> Sampled<M::End> {
    let live = match begin::<E, M::End>(ic, degenerate, radius, stop_on_escape, word) {
        Ok(live) => live,
        Err(settled) => return *settled,
    };
    let Live {
        mut cadence,
        mut boundaries,
        state,
        empty,
    } = live;
    let mut words = [FreeGroupWord {
        free_group_word: empty,
    }];
    let ((ran, end), last_symbol) = if word {
        let mut word_cadence = WordCadence::new(Lent(&mut cadence), &ic.r, 0, Lent(&mut words[..]));
        let out = march.run(
            &state,
            &mut boundaries.around_tapped(&mut word_cadence, tap),
        );
        (out, word_cadence.mirror_last_symbol(0))
    } else {
        (
            march.run(&state, &mut boundaries.around_tapped(&mut cadence, tap)),
            0,
        )
    };
    conclude(
        &boundaries,
        &cadence,
        ran,
        end,
        last_symbol,
        words[0].free_group_word,
    )
}

/// `packed_a` with the latches a march starts from, as the wrapper's march writes them before its cadence's: `d_min`
/// unset and `dmin_pair` its sentinel, which the cadence's write replaces wherever it latched anything.
fn unset_latches(packed_a: u32) -> u32 {
    set_dmin_pair(set_d_min_unset(packed_a), SD_DMIN_PAIR_SENTINEL)
}

/// What the march's sync boundaries feed (the module's note): the Welford co-moments and the shape readout, taken on
/// the state at each boundary landed on, and the boundaries completed, `t_end_step`.
#[derive(Clone, Copy, Debug)]
pub struct Boundaries {
    /// The masses, the IC's.
    m: [f32; 3],
    diffusion: Welford<f32>,
    readout: Readout<f32>,
    completed: u32,
    /// The positions the last step left, before the cadence's COM projection: the march's image of its regularised
    /// state, the one it returns (`HgAdvanced::state`) and the record stores. Don't take the samples on the state
    /// `sample` is handed instead: that one is projected, and `theta` would then differ from the wrapper's by an ulp.
    image: [[f32; 2]; 3],
}

impl Boundaries {
    /// Before any boundary: the IC's readout, the co-moments 0, none completed.
    pub fn fresh(ic: &Ic<f32>) -> Self {
        Boundaries {
            m: ic.m,
            diffusion: Welford::default(),
            readout: Readout::fresh(ic.r, ic.m),
            completed: 0,
            image: ic.r,
        }
    }

    /// A cadence that passes every call on to `inner`, and on each sync boundary takes the samples ([`Sampling`]).
    pub fn around<'a, C>(&'a mut self, inner: &'a mut C) -> Sampling<'a, C> {
        Sampling {
            at: self,
            inner,
            tap: None,
        }
    }

    /// [`Boundaries::around`] with `tap` told each boundary's state and asked whether to stop.
    pub fn around_tapped<'a, C, T: Tap>(
        &'a mut self,
        inner: &'a mut C,
        tap: &'a mut T,
    ) -> Sampling<'a, C, T> {
        Sampling {
            at: self,
            inner,
            tap: Some(tap),
        }
    }

    /// The boundaries completed.
    pub fn completed(&self) -> u32 {
        self.completed
    }

    /// `out` with what the boundaries feed written in: `mean_y`, `C_ty`, the readout's fields (its `store`), and
    /// `t_end_step` (the boundaries completed) with `t_dmin_step` 0, for the cadence's write to replace.
    pub fn store(&self, out: SimStateBaseOf<f32>) -> SimStateBaseOf<f32> {
        self.readout.store(SimStateBaseOf {
            mean_y: self.diffusion.mean_y,
            C_ty: self.diffusion.c_ty,
            times: pack_times(self.completed, 0),
            ..out
        })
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

/// [`Boundaries::around`]'s cadence: `inner` with the boundary samples taken.
pub struct Sampling<'a, C, T = NoTap> {
    at: &'a mut Boundaries,
    inner: &'a mut C,
    tap: Option<&'a mut T>,
}

impl<C: Cadence<f32>, T: Tap> Cadence<f32> for Sampling<'_, C, T> {
    #[inline]
    fn after_step(&mut self, state: &mut State<f32>, geom: &mut Geom<f32>) {
        self.at.image = state.r;
        self.inner.after_step(state, geom);
    }

    #[inline]
    fn done(&self) -> bool {
        self.inner.done() || self.tap.as_deref().is_some_and(Tap::stop)
    }

    /// A sync boundary landed on, `index`: `inner`'s sample; then, unless the run has failed, the boundary completed
    /// and its Welford sample and shape readout taken with `h = quantum` on the unprojected positions ([`Boundaries`]'s
    /// `image`); then `inner`'s clock at the boundaries completed, so a `d_min` latched on the landing step is stamped
    /// with this boundary.
    #[inline]
    fn sample(&mut self, state: &State<f32>, index: u32, quantum: f32) {
        self.inner.sample(state, index, quantum);
        if !self.inner.failure().fired {
            let at = &mut *self.at;
            at.completed = index;
            at.diffusion =
                at.diffusion
                    .update(welford::y(at.image, at.m, at.readout.n_0), index, quantum);
            at.readout.after_macro(at.image, at.m, index);
        }
        self.inner.clock(self.at.completed);
        if let Some(tap) = self.tap.as_deref_mut() {
            tap.boundary(state, index, quantum);
        }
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
    fn resume(&mut self, stored: &SimStateBaseOf<f32>) {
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
    fn finish(&self, out: SimStateBaseOf<f32>) -> SimStateBaseOf<f32> {
        self.inner.finish(out)
    }
}
