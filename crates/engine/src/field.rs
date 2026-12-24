//! The field: one entry point, [`field`], from a sim key (its chart window included) and a size to an outcome per sample,
//! behind [`FieldBackend`], whose CPU implementation is [`Cpu`] (the GPU's comes later). The GUI calls only this.
//!
//! **What the CPU backend computes** at each sample of the latent chart's `w × h` quad (`first_slice::Quad`, sample
//! `(x, y)` at the window's point `((x + ½)/w, (y + ½)/h)`, row by row from the bottom left): the chart decoded at f64
//! and narrowed once to f32, as `first_slice` does; the dispatch-time label of that IC (`kernel::detect::t0`), which
//! settles a decode failure or a start already inside `r_coll` with no march; otherwise the sim key's occupant
//! ([`occupant`]; Heggie × RK4 by default) at f32, marched by the one loop (`kernel::driver::march`, [`record`]) to
//! the last landing at or before the horizon; with the wrapper's own cadence watching every step, so the collision
//! detector, the projection and the invariant monitor run
//! as they do under any occupant (`WrapperCadence`, labelled by `monitored`). A march that reaches the horizon is
//! `bounded`; one whose step budget ran out is `running` (undetermined, as the wrapper labels it); one that went
//! non-finite is `sim_failed`. **Escape** is the cadence's too (`kernel::detect::escape_rule`): at each sync boundary
//! that is a window mark the escape rule re-reads its label, live by default, so the sample is `escape` where the last
//! mark's label is one, its `detail` the escaper's body index or 3, a triple ejection; under the stop option
//! ([`outcome_stopping`]) the first label ends the march there and stays. The default rule is Fewbody's termination
//! test (`kernel::detect::escape_rule::Fewbody`): it names the escape of the body outside the bound pair of least
//! Kepler `a` once that body is unbound from the pair, receding, and the pair's tidal ratio from it is below the
//! register's `δ`; with no bound pair, a triple ejection where every pair recedes and `E_0 > 0`.
//!
//! **The sync grid** is the register's `Δ_sync` (`kernel::regularisation::sync`), and the march stops on the latest
//! landing at or before the horizon ([`boundaries`]), never past it (integrator_contract Part 2a).
//!
//! **Every occupant pair runs** ([`occupant::check_cpu`]), one the kernel's pair table measured not to work with its
//! warning ([`occupant::warning`]).
//!
//! **Heggie's other step-control values** are calibrations with no value in the register yet. The plan is unclear here;
//! chose the integrator contract's radial-collision gate values (`η = 0.01`, the predictive limit's `f = 0.02`, the
//! landing's 4 secant retakes and 64 halvings, Eq. 22's time transformation), the reference `TINY` (`1e-37` at f32),
//! and a finite step budget (Part 3's starting rate, 4·10⁴ steps per unit time, floored at 10⁵ steps), because those
//! are the values the gate measures Heggie at, and a march with no budget can stall one sample.
//!
//! **The stored records** ([`record`]): beside each outcome the CPU backend keeps the sample's whole stored record, the
//! payload a stain's read side unpacks (its `SimState`, word and `ICDescriptor`), written from the same march
//! ([`Stored`], [`FieldBackend::stored`]).
//!
//! **Supersampling** ([`ensemble`]): each sample marched as `E + 1` copies jittered within its footprint, each with its
//! own record ([`Supersampled`], [`Cpu::supersampled_on`]); copy 0 is the field above.
//!
//! **Where it runs**: on the engine's shared CPU worker pool (`crate::pool`), which leaves a core free and returns
//! the samples in index order, so the field is the same bit for bit on any worker count.
//!
//! **Domain** (pitfalls §10): one frame, the chart, the window, the horizon and these values held fixed.

use kernel::chart::Latent;
use kernel::decode::Ic;
use kernel::detect::collision::CollisionRadius;
use kernel::driver::carried::Carried;
use kernel::driver::march::LoopUniforms;
use kernel::regularisation::heggie::{HgParams, DEFAULT_TIME};
use kernel::regularisation::sync::{boundary_at_or_before, delta_sync};
use kernel::stage::decode::DecodeOut;
use render::colour::outcome::{shown, Shown, Swatch, K, SWATCHES};

use crate::contract::sim_config::SimConfig;
use crate::first_slice::{narrow, uniforms_for, MarchKey, Quad};
use crate::uniform_echo;

pub mod chart;
pub mod chazy;
pub mod dispatch;
pub mod ensemble;
pub mod error;
pub mod interval_steps;
pub mod kept;
pub mod links;
pub mod measured;
pub mod occupant;
pub mod record;
pub mod rows;

pub use dispatch::{call_work, Batch, Dispatch, Lanes, Poll, SlotBuffers, CALL_WORK, CHUNK_WORK};

pub use ensemble::Supersampled;
pub use error::{check_steps, FieldError};
pub(crate) use kept::{check_landing, stopped};
pub use kept::{CpuKept, Kept, Step};
/// The escape rule a march takes when none is named, for a front end that shows the default.
pub use kernel::detect::escape_rule::DefaultRule;
pub use record::{ColumnRefused, Record, RecordBytes, Stored, NO_STEPS};

/// How one sample ends: its outcome class's `state` and `detail` (payload §2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Outcome {
    /// `sd_state`.
    pub state: u32,
    /// `sd_detail`.
    pub detail: u32,
}

impl Outcome {
    /// The class its outcome is counted in, in `SWATCHES`' order; `None` where the sample is not a system (a decode
    /// failure), which leaves every share and the total.
    // No chart classification is bound to a sample, so none reads as forbidden: the decode is the test.
    pub fn class(self) -> Option<usize> {
        match shown(self.state, self.detail, false) {
            Shown::Swatch(k) => Some(k),
            Shown::Forbidden | Shown::DecodeFailed => None,
        }
    }
}

/// A field: an [`Outcome`] per sample of a `w × h` quad, row by row from the bottom left.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    /// `[w, h]`.
    pub size: [usize; 2],
    /// The outcomes, `w·h`, row by row from the bottom left.
    pub outcomes: Vec<Outcome>,
}

impl Field {
    /// The outcome of sample `(x, y)`, `y` up from the bottom row.
    pub fn at(&self, x: usize, y: usize) -> Outcome {
        self.outcomes[y * self.size[0] + x]
    }

    /// How many samples end in each `(state, detail)`, in order. A failure (`sim_failed`, `decode_failed`, `running`)
    /// keeps its own key here, where the outcome palette would fold it into the bounded / nothing yet class.
    pub fn histogram(&self) -> Vec<(Outcome, usize)> {
        let mut counts = std::collections::BTreeMap::new();
        for o in &self.outcomes {
            *counts.entry(*o).or_insert(0) += 1;
        }
        counts.into_iter().collect()
    }

    /// How many samples count in each outcome class ([`Outcome::class`]); their sum is the systems counted.
    pub fn classes(&self) -> [usize; K] {
        let mut counts = [0; K];
        for o in &self.outcomes {
            if let Some(k) = o.class() {
                counts[k] += 1;
            }
        }
        counts
    }

    /// The field as an image, 8-bit sRGB RGBA, rows from the top (as a texture is laid out): [`Field::rgba8_with`] the
    /// shipped outcome palette's default set.
    pub fn rgba8(&self) -> Vec<u8> {
        self.rgba8_with(&SWATCHES)
    }

    /// The field as an image in `swatches`, a set of an outcome palette (`render::colour::outcome::Palette`): each
    /// sample its class's swatch at alpha 255; a sample the palette draws as the canvas background (a decode failure)
    /// transparent, `[0, 0, 0, 0]`, for the canvas to draw its background there.
    pub fn rgba8_with(&self, swatches: &[Swatch; K]) -> Vec<u8> {
        let [w, h] = self.size;
        let mut out = Vec::with_capacity(w * h * 4);
        for row in (0..h).rev() {
            for x in 0..w {
                let o = self.at(x, row);
                out.extend_from_slice(&match shown(o.state, o.detail, false) {
                    Shown::Swatch(k) => {
                        let [r, g, b] = swatches[k].srgb8;
                        [r, g, b, 255]
                    }
                    Shown::Forbidden | Shown::DecodeFailed => [0; 4],
                });
            }
        }
        out
    }
}

/// What computes a field.
pub trait FieldBackend: Send + Sync {
    /// The field of `sim`'s chart over its own window (`sim.chart.window`), `size = [w, h]` samples; an error where the sim key cannot be
    /// computed (not the physics kernel, a horizon dispatch refuses).
    fn field(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Field, FieldError>;

    /// The field with each sample's stored record ([`Stored`]); an error where this backend keeps no records, as
    /// the default does.
    fn stored(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Stored, FieldError> {
        let _ = (sim, size);
        Err(FieldError::NoRecords)
    }

    /// [`FieldBackend::stored`] that gives up where `cancel` is set: `Ok(None)` for a cancelled field, never a part
    /// of one. A backend that cannot stop partway checks it before and after, as the default does.
    fn stored_until(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        if cancel.is_set() {
            return Ok(None);
        }
        let stored = self.stored(sim, size)?;
        Ok((!cancel.is_set()).then_some(stored))
    }

    /// Copy `copy` of every sample ([`ensemble`]'s offsets) with its record, as [`FieldBackend::stored_until`] gives
    /// copy 0: the plane a quad job of that copy delivers. A backend that marches no copy but the centre refuses every
    /// other, as the default does: don't serve copy 0 in its place, or a resolve averages one point `E + 1` times and
    /// calls it anti-aliased.
    fn stored_copy_until(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        copy: u32,
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        if copy != 0 {
            return Err(FieldError::NoCopies);
        }
        self.stored_until(sim, size, cancel)
    }

    /// [`FieldBackend::stored_copy_until`] with every record at landing `landing` of the sim key's grid
    /// ([`Marcher::with_top`]): what a march whose horizon is that landing stores, the sim key's values otherwise as
    /// they are. `None` is the horizon's own top. A backend that marches only to the horizon refuses every landing,
    /// as the default does: don't serve the horizon's records in its place, or a scrub shows the end of the run as
    /// though it were the playhead's.
    fn stored_at(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        copy: u32,
        landing: Option<u32>,
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        match landing {
            None => self.stored_copy_until(sim, size, copy, cancel),
            Some(_) => Err(FieldError::NoLandings),
        }
    }

    /// Copy `copy` of `sim`'s quad as a march kept between landings ([`Kept`]): each landing's records are
    /// [`FieldBackend::stored_at`]'s there, bit for bit. `None` where this backend keeps no march, as the default:
    /// every landing is then marched from 0.
    fn kept(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        copy: u32,
    ) -> Option<Result<Box<dyn Kept>, FieldError>> {
        let _ = (sim, size, copy);
        None
    }

    /// Whether a quad of `sim` wholly outside its chart's domain may be labelled without asking this backend
    /// (`crate::quadtree::domain`). False where the backend decodes a chart of its own, whose domain the key does not
    /// name, and where it refuses the key, so that the refusal is reported and not hidden behind labels.
    fn skips_outside(&self, sim: &SimConfig) -> bool {
        let _ = sim;
        true
    }
}

/// A flag a job in flight reads to know it is no longer wanted, and the count of its samples done over the samples it
/// will march, which whoever shows the job reads. Clones share both.
#[derive(Clone, Debug, Default)]
pub struct Cancel(std::sync::Arc<Shared>, Ticks);

/// What a [`Cancel`]'s ticks count.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Ticks {
    /// Every sample of the job.
    #[default]
    Whole,
    /// All but the last, which waits for [`Cancel::finished`].
    Part,
}

#[derive(Debug, Default)]
struct Shared {
    set: std::sync::atomic::AtomicBool,
    /// The samples the job marches, once it knows them.
    total: std::sync::atomic::AtomicU64,
    /// The samples marched, as a backend that counts them ticks them, or all of them once the job is delivered.
    done: std::sync::atomic::AtomicU64,
}

impl Cancel {
    /// A flag not set, with no samples counted.
    pub fn new() -> Self {
        Self::default()
    }

    /// The same flag and count, for a march that is one of the several its job makes. Its ticks never bring the count to
    /// the whole: only [`Cancel::finished`] does. Don't give such a march the job's own flag: the first would count every
    /// sample, and the job would read as done with the rest still to march.
    pub fn part(&self) -> Self {
        Self(self.0.clone(), Ticks::Part)
    }

    /// Sets the flag.
    pub fn set(&self) {
        self.0.set.store(true, std::sync::atomic::Ordering::Release);
    }

    /// Whether the flag is set.
    pub fn is_set(&self) -> bool {
        self.0.set.load(std::sync::atomic::Ordering::Acquire)
    }

    /// States how many samples the job marches.
    pub fn expect(&self, samples: u64) {
        self.0
            .total
            .store(samples, std::sync::atomic::Ordering::Release);
    }

    /// One sample marched. A backend that cannot say so leaves the count at nothing until [`Cancel::finished`].
    pub fn tick(&self) {
        use std::sync::atomic::Ordering::Relaxed;
        match self.1 {
            Ticks::Whole => {
                self.0.done.fetch_add(1, Relaxed);
            }
            Ticks::Part => {
                let total = self.0.total.load(Relaxed);
                // Refused at the last sample: the count is as far as a part may bring it.
                let _ = self
                    .0
                    .done
                    .fetch_update(Relaxed, Relaxed, |d| (d + 1 < total).then_some(d + 1));
            }
        }
    }

    /// The job is delivered: its `samples` count whole, whether or not they were ticked.
    pub fn finished(&self, samples: u64) {
        self.0
            .done
            .store(samples, std::sync::atomic::Ordering::Release);
    }

    /// The samples done and the samples to march, `(done, total)`, done never above total.
    pub fn progress(&self) -> (u64, u64) {
        use std::sync::atomic::Ordering::Acquire;
        let total = self.0.total.load(Acquire);
        (self.0.done.load(Acquire).min(total), total)
    }
}

/// Every copy's outcomes and records, and the read side's values ([`Cpu::copies_on`]).
pub type Copies = (Vec<Outcome>, Vec<Record>, kernel::payload::ReadParams);

/// The engine's shared worker pool, its failure to start a [`FieldError::Pool`].
fn shared_pool() -> Result<&'static crate::pool::Pool, FieldError> {
    crate::pool::shared().map_err(|e| FieldError::Pool(e.0))
}

/// The CPU backend: the module's note. Blocking, on the engine's shared worker pool (`crate::pool::shared`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Cpu;

/// Heggie's step-control values at f32.
pub type HgParams32 = HgParams<f32>;

/// Heggie's step-control values the CPU backend marches with, at f32 (the module's note).
pub fn heggie_params() -> HgParams<f32> {
    HgParams {
        eta: 0.01,
        delta_sync: delta_sync(),
        delta_ref: kernel::regularisation::sync::delta_ref(),
        tiny: 1e-37,
        predictive_f: 0.02,
        step_budget_rate: 4e4,
        n_min: 100_000,
        clamp: true,
        secant_tries: 4,
        bisect_tries: 64,
        time: DEFAULT_TIME,
    }
}

/// The sync boundaries a march to the horizon `t` takes: the latest boundary at or before `t`, `⌊t/Δ_sync⌋` decided by
/// the products `k·Δ_sync` (`kernel::regularisation::sync`), at f64. `ADVANCE` stops only on the grid and never past
/// its target (R-565), so a horizon off the grid ends on the boundary before it.
pub fn boundaries(t: f64, params: &HgParams<f32>) -> u32 {
    boundary_at_or_before(t, f64::from(params.delta_sync))
}

/// The latent chart `sim` holds, at f32: its plane's `z₀`, `q₁` and `q₂`, each rounded once.
pub fn latent(sim: &SimConfig) -> Latent<f32> {
    let narrow = |v: [f64; 8]| v.map(|x| x as f32);
    Latent {
        z0: narrow(sim.plane.z0),
        q1: narrow(sim.plane.q1),
        q2: narrow(sim.plane.q2),
    }
}

/// How the IC `ic`, decoded with the tag `degenerate`, ends under the collision threshold `radius`, marched by Heggie ×
/// RK4 at f32 to landing `k_target` at the field's values (the module's note).
pub fn outcome(
    ic: &Ic<f32>,
    degenerate: Option<kernel::decode::degenerate::Degenerate>,
    radius: CollisionRadius,
    k_target: u32,
) -> Outcome {
    outcome_stopping(ic, degenerate, radius, k_target, false)
}

/// [`outcome`] under the stop option `stop_on_escape` (`SimUniforms::stop_on_escape`; `kernel::driver::cadence`'s
/// note): off, the escape label is live and the march goes on to `k_target`; on, the first label ends it and stays.
pub fn outcome_stopping(
    ic: &Ic<f32>,
    degenerate: Option<kernel::decode::degenerate::Degenerate>,
    radius: CollisionRadius,
    k_target: u32,
    stop_on_escape: bool,
) -> Outcome {
    marched(ic, degenerate, radius, k_target, stop_on_escape).outcome
}

/// One of the field's marches: its [`Outcome`], its stored `SimState`, and where the march stood when it ended, `None`
/// where the dispatch-time label settled the sample with no march.
#[derive(Clone, Copy, Debug)]
pub struct Marched {
    /// The sample's outcome, [`outcome_stopping`]'s.
    pub outcome: Outcome,
    /// The stored `SimState`: the state at landing `k_target`, or the one latched where a terminal, a non-finite step
    /// or the step budget ended the march.
    pub sim: kernel::payload::SimStateFTLE,
    /// Where the march ended.
    pub end: Option<record::Ended>,
}

/// The default field's grid with its top at landing `k_target`: the loop's values of the default sim key at the
/// horizon `k_target·Δ_sync`. A horizon shorter than a sim key takes (the escape window) is read on the key at
/// `T = 1`: short horizons all share the floor tick, so only the top differs.
pub fn default_grid(k_target: u32) -> record::Grid {
    let t = f64::from(k_target) * f64::from(delta_sync::<f32>());
    let key = crate::first_slice::uniforms(t)
        .or_else(|_| crate::first_slice::uniforms(1.0))
        .expect("a horizon of whole landings, or T = 1, is a sim key's");
    record::Grid::of(&key).with_top(k_target)
}

/// The march [`outcome_stopping`] reads its outcome from, with where it ended: the default field's march, Heggie × RK4
/// on the one loop to landing `k_target` ([`record::sample_under`]), without the word, which the trajectory interface's
/// integrator (`crate::trajectory::Integrated`) reads.
pub fn marched(
    ic: &Ic<f32>,
    degenerate: Option<kernel::decode::degenerate::Degenerate>,
    radius: CollisionRadius,
    k_target: u32,
    stop_on_escape: bool,
) -> Marched {
    let s = record::sample_under::<crate::first_slice::HeggieRk4>(
        crate::contract::sim_config::EscapeRule::default(),
        &default_grid(k_target),
        ic,
        degenerate,
        radius,
        stop_on_escape,
        false,
    );
    Marched {
        outcome: s.outcome,
        sim: s.sim,
        end: s.end,
    }
}

impl FieldBackend for Cpu {
    fn field(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Field, FieldError> {
        self.field_on(shared_pool()?, sim, size)
    }

    fn stored(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Stored, FieldError> {
        self.stored_on(shared_pool()?, sim, size)
    }

    /// Checked before every sample, so a cancelled job stops after the samples already marching, each a march of its
    /// own: nothing inside a march is interrupted.
    fn stored_until(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        self.stored_copy_until(sim, size, 0, cancel)
    }

    /// Copy `copy` alone, on the shared pool: [`Marcher::at_copy`] under [`Cpu::copies_with`], checked before every
    /// sample as copy 0 is.
    fn stored_copy_until(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        copy: u32,
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        self.stored_at(sim, size, copy, None, cancel)
    }

    /// Copy `copy` to landing `landing` ([`Marcher::with_top`]), as [`FieldBackend::stored_copy_until`] marches it to
    /// the horizon.
    fn stored_at(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        copy: u32,
        landing: Option<u32>,
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        let pool = shared_pool()?;
        let marcher = Marcher::new(sim, size, true)?
            .at_copy(copy)
            .at_landing(landing)?;
        let echo = marcher.echo(marcher.top());
        let Some((outcomes, records, read)) = self.copies_with(pool, marcher, 0, Some(cancel))?
        else {
            return Ok(None);
        };
        let stored = Stored {
            field: Field { size, outcomes },
            records,
            read,
            steps: None,
            echo: Some(echo),
        };
        check_steps(sim, &stored.read)?;
        Ok(Some(stored))
    }

    fn kept(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        copy: u32,
    ) -> Option<Result<Box<dyn Kept>, FieldError>> {
        Some(CpuKept::new(sim, size, copy).map(|k| Box::new(k) as Box<dyn Kept>))
    }
}

impl Cpu {
    /// [`FieldBackend::field`] on the workers of `pool`: the same field, bit for bit, on any pool.
    pub fn field_on(
        &self,
        pool: &crate::pool::Pool,
        sim: &SimConfig,
        size: [usize; 2],
    ) -> Result<Field, FieldError> {
        Ok(self.marched_on(pool, sim, size, false)?.field)
    }

    /// [`FieldBackend::stored`] on the workers of `pool`: the same records, bit for bit, on any pool. An error, beside
    /// [`Cpu::field_on`]'s, where the march targets more than 65535 sync boundaries, `t_end_step`'s 16 bits.
    pub fn stored_on(
        &self,
        pool: &crate::pool::Pool,
        sim: &SimConfig,
        size: [usize; 2],
    ) -> Result<Stored, FieldError> {
        let stored = self.marched_on(pool, sim, size, true)?;
        check_steps(sim, &stored.read)?;
        Ok(stored)
    }

    /// The field and its records, the counts unchecked, the words marched where `word` (`record::sample`).
    fn marched_on(
        &self,
        pool: &crate::pool::Pool,
        sim: &SimConfig,
        size: [usize; 2],
        word: bool,
    ) -> Result<Stored, FieldError> {
        let echo = {
            let marcher = Marcher::new(sim, size, word)?;
            marcher.echo(marcher.top())
        };
        let (outcomes, records, read) = self.copies_on(pool, sim, size, word, 0)?;
        Ok(Stored {
            field: Field { size, outcomes },
            records,
            read,
            steps: None,
            echo: Some(echo),
        })
    }

    /// Every copy `0..=e` of every sample marched, copy-major ([`Supersampled`]'s layout): element `k·w·h + i` is copy
    /// `k` of sample `i`, at the chart point [`ensemble::point`] gives it. One job per element, so the work scales by
    /// `e + 1` and the worker count changes no bit.
    fn copies_on(
        &self,
        pool: &crate::pool::Pool,
        sim: &SimConfig,
        size: [usize; 2],
        word: bool,
        e: u32,
    ) -> Result<Copies, FieldError> {
        Ok(self
            .copies_until(pool, sim, size, word, e, None)?
            .expect("a job with no cancel flag is never cancelled"))
    }

    /// [`Cpu::copies_on`], `None` where `cancel` was set before every sample was marched.
    #[allow(clippy::too_many_arguments)]
    fn copies_until(
        &self,
        pool: &crate::pool::Pool,
        sim: &SimConfig,
        size: [usize; 2],
        word: bool,
        e: u32,
        cancel: Option<&Cancel>,
    ) -> Result<Option<Copies>, FieldError> {
        self.copies_with(pool, Marcher::new(sim, size, word)?, e, cancel)
    }

    /// [`Cpu::copies_until`] over `marcher`, whose starts the caller chose.
    pub fn copies_with(
        &self,
        pool: &crate::pool::Pool,
        marcher: Marcher,
        e: u32,
        cancel: Option<&Cancel>,
    ) -> Result<Option<Copies>, FieldError> {
        let n = marcher.len();
        let slots = SlotBuffers::new(n * (e as usize + 1), n);
        let batch = Batch {
            marcher: &marcher,
            cancel,
        };
        // One call to the end: the lanes run each sample whole on the pool; the count a call takes is the dispatch's
        // to split, never the result's.
        if Lanes::on(pool).advance(&batch, &slots, u32::MAX)? != Poll::Done {
            return Ok(None);
        }
        let (outcomes, records) = slots.into_samples().into_iter().unzip();
        Ok(Some((outcomes, records, marcher.read())))
    }

    /// The field of `e + 1` copies per sample ([`Supersampled`]) on the workers of `pool`: copy 0 is
    /// [`Cpu::stored_on`]'s records, bit for bit, and the same on any pool. Refused as [`Cpu::stored_on`] is.
    pub fn supersampled_on(
        &self,
        pool: &crate::pool::Pool,
        sim: &SimConfig,
        size: [usize; 2],
        e: u32,
    ) -> Result<Supersampled, FieldError> {
        let marcher = Marcher::new(sim, size, true)?;
        let echo = marcher.echo(marcher.top());
        let (outcomes, records, read) = self
            .copies_with(pool, marcher, e, None)?
            .expect("a march with no cancellation runs to its end");
        check_steps(sim, &read)?;
        Ok(Supersampled {
            copies: e,
            size,
            outcomes,
            records,
            read,
            echo,
        })
    }
}

/// One sample of a field at a time: the CPU march [`Cpu`] runs, with its setup done once, for a caller that computes
/// the samples in a schedule of its own (the browser's, which has no worker threads and must keep its page
/// responsive). [`Cpu`]'s records are these, bit for bit, in whatever order they are asked for.
pub struct Marcher {
    source: Option<IcSource>,
    quad: Quad<chart::Held>,
    decode_key: SimConfig,
    key: MarchKey,
    rule: crate::contract::sim_config::EscapeRule,
    occupant: occupant::Bound,
    grid: record::Grid,
    word: bool,
    horizon: f64,
    /// The plane's repetition: a sample decodes at its canonical coordinate ([`crate::quadtree::repeat::Repeats::reduce`]).
    repeats: crate::quadtree::repeat::Repeats,
    /// The quad's patch, where it is deep enough and has one ([`crate::deep::switchover`]).
    patch: Option<crate::deep::Patched>,
    /// The copy the marcher's copy 0 is ([`Marcher::at_copy`]): copy `k` asked of it is copy `base + k` of the field.
    base: u32,
}

/// Where a CPU batch chart's starts come from: the decode of sample `i`'s copy `k`, given the plane point
/// `[u, v]` the sample's copy sits at. The march past it is the latent chart's, unchanged, so a GPU backend marches
/// the same starts uploaded as a buffer.
pub type IcSource = std::sync::Arc<dyn Fn(usize, u32, [f64; 2]) -> DecodeOut<f64> + Send + Sync>;

impl Marcher {
    /// The march of `sim`'s chart over its own window (`sim.chart.window`), `size` samples, by `sim`'s occupant ([`occupant::bind`]), the words
    /// marched where `word`. An error where the sim key cannot be computed, or where the field refuses its occupant
    /// ([`occupant::OccupantRefused`]).
    pub fn new(sim: &SimConfig, size: [usize; 2], word: bool) -> Result<Self, FieldError> {
        let key = uniforms_for(sim)?;
        let occupant = occupant::bind(sim.integrator)?;
        let grid = record::Grid::of(&key);
        let quad = Quad {
            chart: chart::Held::of(sim)?,
            window: sim.chart.window,
            size,
        };
        quad.chart.check_hold(sim.chart.lz_star)?;
        let decode_key = sim.clone();
        // The sim's own plane (f64), not the f32 chart's: its period is the exact `2π / 2|c|`.
        let repeats = crate::quadtree::repeat::Repeats::of_sim(sim);
        Ok(Self {
            source: None,
            quad,
            decode_key,
            key,
            rule: sim.escape.rule,
            occupant,
            grid,
            word,
            horizon: sim.horizon.t,
            repeats,
            patch: crate::deep::switchover::is_deep(sim)
                .then(|| crate::deep::Patched::of(sim).ok())
                .flatten(),
            base: 0,
        })
    }

    /// The march decoding each sample at its own chart point, with no reduction to the first period: what a decode
    /// did before a repeat shared its source's coordinate. For a control that shows what the reduction removes.
    pub fn unreduced(mut self) -> Self {
        self.repeats = crate::quadtree::repeat::Repeats::none();
        self.patch = None;
        self
    }

    /// The march decoding every sample, however deep its quad: what a patch is measured against.
    pub fn unpatched(mut self) -> Self {
        self.patch = None;
        self
    }

    /// The quad's patch, `None` where every sample is decoded.
    pub fn patch(&self) -> Option<&crate::deep::Patched> {
        self.patch.as_ref()
    }

    /// [`Marcher::new`], the starts from `source` instead of the latent chart's decode.
    pub fn with_source(
        sim: &SimConfig,
        size: [usize; 2],
        word: bool,
        source: IcSource,
    ) -> Result<Self, FieldError> {
        Ok(Self {
            source: Some(source),
            patch: None,
            ..Self::new(sim, size, word)?
        })
    }

    /// The march of copy `copy` alone: its sample `i` (copy 0 of it) is copy `copy` of the field's sample `i`, the
    /// record [`Cpu::supersampled_on`]'s plane `copy` holds there, bit for bit. A quad job marches one copy a job, so
    /// each copy is its own cache entry and a larger `E` marches only the copies it adds.
    pub fn at_copy(mut self, copy: u32) -> Self {
        self.base = copy;
        self
    }

    /// The march's top set to landing `steps`: the march a sample takes ends there, as a render whose horizon is that
    /// landing does, with the sim key's values as they were (the tick among them, which a longer horizon stretches).
    pub fn with_top(mut self, steps: u32) -> Self {
        self.grid = self.grid.with_top(steps);
        self
    }

    /// The march's top set to landing `landing` of its grid ([`Marcher::with_top`]); `None` keeps the horizon's.
    /// Refused past the horizon's own top: the sim key's march stops there, and a top past it is another run.
    pub fn at_landing(self, landing: Option<u32>) -> Result<Self, FieldError> {
        match landing {
            None => Ok(self),
            Some(k) if k <= self.top() => Ok(self.with_top(k)),
            Some(k) => Err(FieldError::Shape(format!(
                "landing {k} · past the horizon's {}",
                self.top()
            ))),
        }
    }

    /// The grid the march is on: the loop's values, its top among them.
    pub fn grid(&self) -> &record::Grid {
        &self.grid
    }

    /// The landings the march targets: the top of its columns.
    pub fn top(&self) -> u32 {
        self.grid.steps()
    }

    /// How many samples the field has, `w·h`.
    pub fn len(&self) -> usize {
        self.quad.len()
    }

    /// Whether the field has no sample.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Copy `copy` of sample `i`, row-major: copy 0 is the field's own sample.
    pub fn copy(&self, i: usize, copy: u32) -> Result<(Outcome, Record), FieldError> {
        let (outcome, record, _) = self.carrying(i, copy)?;
        Ok((outcome, record))
    }

    /// [`Marcher::copy`] with the trajectory's carried buffer where its march ended, `None` where the dispatch-time
    /// label settled the sample with no march: the occupant's own numbers, which say which occupant marched it.
    pub fn carrying(
        &self,
        i: usize,
        copy: u32,
    ) -> Result<(Outcome, Record, Option<Carried<f32>>), FieldError> {
        let (mut slot, descriptor) = self.begin(i, copy)?;
        slot.go(u32::MAX, &mut record::NoTap);
        let s = slot.finish();
        let record = Record {
            sim: s.sim,
            word: s.word,
            ic: descriptor,
        };
        Ok((s.outcome, record, s.end.map(|e| e.carried)))
    }

    /// Copy `copy` of sample `i` decoded and begun as a slot, with the descriptor its record stores: the unit a
    /// [`Dispatch`] advances.
    pub fn begin(
        &self,
        i: usize,
        copy: u32,
    ) -> Result<(record::Slot, kernel::payload::ICDescriptor), FieldError> {
        let (ic, degenerate, descriptor) = self.start(i, copy)?;
        let slot = (self.occupant.start)(
            self.rule,
            &self.grid,
            &ic,
            degenerate,
            self.key.radius,
            self.key.stop_on_escape,
            self.word,
        );
        Ok((slot, descriptor))
    }

    /// Copy `copy` of sample `i`'s start as every march takes it, on either backend, and its record keeps it: from the
    /// quad's patch where that is the decode's bit for bit, else the decode narrowed once.
    pub fn start(&self, i: usize, copy: u32) -> Result<crate::deep::Start, FieldError> {
        let patched = self.patch.as_ref().and_then(|p| {
            let off = ensemble::offset(self.base + copy);
            p.at(crate::deep::delta_at(p.half, self.quad.size, i, off))
        });
        if let Some(start) = patched {
            return Ok(start);
        }
        let out = self.decoded_copy(i, copy)?;
        Ok((
            narrow(&out.ic),
            out.degenerate,
            record::narrow_descriptor(&out.descriptor),
        ))
    }

    /// Sample `i`'s record where the label at the start settles it, with no march; `None` where it is to be marched.
    pub fn label(&self, i: usize) -> Result<Option<(Outcome, Record)>, FieldError> {
        let (slot, ic) = self.begin(i, 0)?;
        let record::Slot::Done(s) = slot else {
            return Ok(None);
        };
        let record = Record {
            sim: s.sim,
            word: s.word,
            ic,
        };
        Ok(Some((s.outcome, record)))
    }

    /// Copy `copy` of sample `i`'s decode at f64, the IC the field narrows and marches.
    fn decoded_copy(&self, i: usize, copy: u32) -> Result<DecodeOut<f64>, FieldError> {
        use chart::Decode;
        let copy = self.base + copy;
        let at = ensemble::point(&self.quad, i, copy);
        if let Some(source) = &self.source {
            return Ok(source(i, copy, at));
        }
        self.quad
            .chart
            .decode(self.repeats.reduce(at), &self.decode_key)
    }

    /// Sample `i`'s decode at f64, which narrows to the start the field marches ([`Marcher::start`]).
    pub fn decoded(&self, i: usize) -> Result<DecodeOut<f64>, FieldError> {
        self.decoded_copy(i, 0)
    }

    /// The chart point (plane coordinates) the field decodes sample `i` at.
    pub fn uv(&self, i: usize) -> [f64; 2] {
        ensemble::point(&self.quad, i, self.base)
    }

    /// The chart the field decodes, at f32.
    pub fn chart(&self) -> &chart::Held {
        &self.quad.chart
    }

    /// Sample `i` marched as the field marches it, `tap` watching: its outcome, which is the field's bit for bit where
    /// `tap` does not stop the march, and the IC narrowed from the decode. The march ends short, undecided, where `tap`
    /// stops it.
    pub fn traced(
        &self,
        i: usize,
        tap: &mut dyn record::Tap,
    ) -> Result<(Outcome, Ic<f32>), FieldError> {
        let (ic, degenerate, _) = self.start(i, 0)?;
        Ok((self.traced_ic(&ic, degenerate, tap), ic))
    }

    /// The march [`Marcher::traced`] runs, from the IC `ic` rather than a sample's decode: a start moved by an ulp, to
    /// measure how a sample answers to rounding.
    pub fn traced_ic(
        &self,
        ic: &Ic<f32>,
        degenerate: Option<kernel::decode::Degenerate>,
        tap: &mut dyn record::Tap,
    ) -> Outcome {
        let mut slot = (self.occupant.start)(
            self.rule,
            &self.grid,
            ic,
            degenerate,
            self.key.radius,
            self.key.stop_on_escape,
            self.word,
        );
        slot.go(u32::MAX, tap);
        slot.finish().outcome
    }

    /// Sample `i`: [`Marcher::copy`] 0.
    pub fn sample(&self, i: usize) -> Result<(Outcome, Record), FieldError> {
        self.copy(i, 0)
    }

    /// The read side's values for the records.
    pub fn read(&self) -> kernel::payload::ReadParams {
        self.grid.read()
    }

    /// [`Marcher::stored`] of records marched to landing `landing` of this march's grid: the read side's values are a
    /// march's topped there ([`Marcher::with_top`]).
    pub fn stored_on(
        &self,
        landing: u32,
        outcomes: Vec<Outcome>,
        records: Vec<Record>,
    ) -> Result<Stored, FieldError> {
        let read = self.grid.with_top(landing).read();
        error::check_horizon_steps(self.horizon, read.horizon_steps)?;
        Ok(Stored {
            field: Field {
                size: self.quad.size,
                outcomes,
            },
            records,
            read,
            steps: None,
            echo: Some(self.echo(landing)),
        })
    }

    /// The field of `outcomes` with their `records`, both `w·h` in the field's order, as [`Cpu::stored_on`] returns
    /// them. Refused as it is, where the march targets more than 65535 sync boundaries, `t_end_step`'s 16 bits.
    pub fn stored(
        &self,
        outcomes: Vec<Outcome>,
        records: Vec<Record>,
    ) -> Result<Stored, FieldError> {
        self.stored_on(self.top(), outcomes, records)
    }

    /// The uniforms of this march to landing `landing`: the key's, and what its samples' loops are handed.
    pub fn echo(&self, landing: u32) -> std::sync::Arc<uniform_echo::Echo> {
        let (radius, stop) = (self.key.radius, self.key.stop_on_escape);
        let sent = LoopUniforms {
            landings: landing,
            ..self.key.loop_uniforms()
        };
        let received = self.grid.with_top(landing).values;
        std::sync::Arc::new(uniform_echo::Echo {
            sent: uniform_echo::Words::of_loop(&sent, radius, stop),
            received: uniform_echo::Words::of_loop(&received, radius, stop),
        })
    }
}

/// The field through the CPU backend: [`Cpu`]'s [`FieldBackend::field`].
pub fn field(sim: &SimConfig, size: [usize; 2]) -> Result<Field, FieldError> {
    Cpu.field(sim, size)
}

/// The field with each sample's stored record through the CPU backend: [`Cpu`]'s [`FieldBackend::stored`].
pub fn stored(sim: &SimConfig, size: [usize; 2]) -> Result<Stored, FieldError> {
    Cpu.stored(sim, size)
}

/// The field of `e + 1` copies per sample through the CPU backend, on the engine's shared worker pool
/// ([`Cpu::supersampled_on`]).
pub fn supersampled(sim: &SimConfig, size: [usize; 2], e: u32) -> Result<Supersampled, FieldError> {
    Cpu.supersampled_on(shared_pool()?, sim, size, e)
}
