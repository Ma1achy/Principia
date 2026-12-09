//! The field: one entry point, [`field`], from a sim key (its chart window included) and a size to an outcome per sample,
//! behind [`FieldBackend`], whose CPU implementation is [`Cpu`] (the GPU's comes later). The GUI calls only this.
//!
//! **What the CPU backend computes** at each sample of the latent chart's `w × h` quad (`first_slice::Quad`, sample
//! `(x, y)` at the window's point `((x + ½)/w, (y + ½)/h)`, row by row from the bottom left): the chart decoded at f64
//! and narrowed once to f32, as `first_slice` does; the dispatch-time label of that IC (`kernel::detect::t0`), which
//! settles a decode failure or a start already inside `r_coll` with no march; otherwise the sim key's occupant
//! ([`occupant`]; Heggie × RK4 by default) at f32, marched through the occupant seam over its grid
//! ([`record::Seam`]): a regularised occupant registered once at `t = 0` and landing on the sync grid, `none` on the
//! wrapper's macro-step grid under the substep law; with the wrapper's own cadence watching every step, so the collision detector, the projection and the invariant monitor run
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
//! boundary at or before the horizon ([`boundaries`]), never past it (integrator_contract Part 2a; R-565).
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
use kernel::generated::links::Defaults;
use kernel::occupant::State;
use kernel::regularisation::heggie::{HgAdvanced, HgParams, DEFAULT_TIME};
use kernel::regularisation::sync::{boundary_at_or_before, delta_sync};
use kernel::stage::decode::DecodeOut;
use render::colour::outcome::{shown, Shown, Swatch, K, SWATCHES};

use crate::contract::sim_config::SimConfig;
use crate::decode_dispatch::decode_only_with;
use crate::first_slice::{narrow, uniforms_for, MarchKey, Quad};

pub mod device;
pub mod dispatch;
pub mod ensemble;
pub mod error;
pub mod measured;
pub mod occupant;
pub mod record;

pub use device::{Device, HostLanes, Marching, SurveyBatch, Wgpu};
pub use dispatch::{Batch, Dispatch, Lanes, Poll, SlotBuffers, CHUNK_SUBSTEPS};

pub use ensemble::Supersampled;
pub use error::{check_steps, FieldError};
/// The escape rule a march takes when none is named, for a front end that shows the default.
pub use kernel::detect::escape_rule::DefaultRule;
pub use record::{Record, RecordBytes, Stored};

/// How one sample ends: its outcome class's `state` and `detail` (payload §2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Outcome {
    /// `sd_state`.
    pub state: u32,
    /// `sd_detail`.
    pub detail: u32,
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

    /// How many samples the outcome palette draws in each of its classes, in `SWATCHES`' order; a sample it draws as
    /// the canvas background (a decode failure) is in none.
    pub fn classes(&self) -> [usize; K] {
        let mut counts = [0; K];
        for o in &self.outcomes {
            if let Shown::Swatch(k) = shown(o.state, o.detail, false) {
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
}

/// A flag a job in flight reads to know it is no longer wanted, and the count of its samples done over the samples it
/// will march, which whoever shows the job reads. Clones share both.
#[derive(Clone, Debug, Default)]
pub struct Cancel(std::sync::Arc<Shared>);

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
        self.0
            .done
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    /// `samples` marched at once: a dispatch that marches in batches ticks each as it comes back.
    pub fn tick_by(&self, samples: u64) {
        self.0
            .done
            .fetch_add(samples, std::sync::atomic::Ordering::Relaxed);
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
type Copies = (Vec<Outcome>, Vec<Record>, kernel::payload::ReadParams);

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
/// RK4 at f32 over `k_target` sync boundaries with `params` (the module's note).
pub fn outcome(
    ic: &Ic<f32>,
    degenerate: Option<kernel::decode::degenerate::Degenerate>,
    radius: CollisionRadius,
    k_target: u32,
    params: &HgParams<f32>,
) -> Outcome {
    outcome_stopping(ic, degenerate, radius, k_target, params, false)
}

/// [`outcome`] under the stop option `stop_on_escape` (`SimUniforms::stop_on_escape`; `kernel::driver::cadence`'s
/// note): off, the escape label is live and the march goes on to `k_target`; on, the first label ends it and stays.
pub fn outcome_stopping(
    ic: &Ic<f32>,
    degenerate: Option<kernel::decode::degenerate::Degenerate>,
    radius: CollisionRadius,
    k_target: u32,
    params: &HgParams<f32>,
    stop_on_escape: bool,
) -> Outcome {
    marched(ic, degenerate, radius, k_target, params, stop_on_escape).outcome
}

/// One of the field's marches: its [`Outcome`], and where the march stood when it ended, `None` where the dispatch-time
/// label settled the sample with no march.
#[derive(Clone, Copy, Debug)]
pub struct Marched {
    /// The sample's outcome, [`outcome_stopping`]'s.
    pub outcome: Outcome,
    /// Heggie's march as it ended: the state at boundary `end.boundary` on a landing, or latched between boundaries
    /// where a terminal, a non-finite step or the step budget ended it (`end.count.end`).
    pub end: Option<HgAdvanced<f32>>,
}

/// The march [`outcome_stopping`] reads its outcome from, with where it ended: Heggie × RK4's direct march
/// ([`record::Direct`]), which the trajectory interface's integrator (`crate::trajectory::Integrated`) reads. The
/// field's default occupant through the seam is this march bit for bit (`tests/field_record.rs`), so a row the
/// interface reads is a state the default field's march stands on. It is [`record::sample`]'s march, without the word.
pub fn marched(
    ic: &Ic<f32>,
    degenerate: Option<kernel::decode::degenerate::Degenerate>,
    radius: CollisionRadius,
    k_target: u32,
    params: &HgParams<f32>,
    stop_on_escape: bool,
) -> Marched {
    let s = record::sample(
        ic,
        degenerate,
        radius,
        k_target,
        params,
        stop_on_escape,
        false,
    );
    Marched {
        outcome: s.outcome,
        end: s.end,
    }
}

/// `sim_failed`'s detail for a march that ended at `s` (payload §2): 0 for a NaN in the state, else 1 for a `±∞`,
/// else 2, a non-finite quantity derived from a finite state.
fn failed_detail(s: &State<f32>) -> u32 {
    let values = || s.r.iter().chain(s.p.iter()).flatten();
    if values().any(|x| x.is_nan()) {
        0
    } else if values().any(|x| x.is_infinite()) {
        1
    } else {
        2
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
        let pool = shared_pool()?;
        let Some((outcomes, records, read)) =
            self.copies_until(pool, sim, size, true, 0, Some(cancel))?
        else {
            return Ok(None);
        };
        let stored = Stored {
            field: Field { size, outcomes },
            records,
            read,
        };
        check_steps(sim, &stored.read)?;
        Ok(Some(stored))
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
        let (outcomes, records, read) = self.copies_on(pool, sim, size, word, 0)?;
        Ok(Stored {
            field: Field { size, outcomes },
            records,
            read,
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
        // One call to the end: the lanes run each sample whole on the pool; the count a call takes is the dispatch's
        // to split, never the result's.
        march_copies(&Lanes::on(pool), sim, size, word, e, cancel)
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
        Ok(self
            .supersampled_until(pool, sim, size, e, None)?
            .expect("a job with no cancel flag is never cancelled"))
    }

    /// [`Cpu::supersampled_on`], `None` where `cancel` was set before every copy was marched. `cancel` counts the
    /// `(e + 1)` copies of every sample, not the samples.
    pub fn supersampled_until(
        &self,
        pool: &crate::pool::Pool,
        sim: &SimConfig,
        size: [usize; 2],
        e: u32,
        cancel: Option<&Cancel>,
    ) -> Result<Option<Supersampled>, FieldError> {
        let Some((outcomes, records, read)) =
            self.copies_until(pool, sim, size, true, e, cancel)?
        else {
            return Ok(None);
        };
        check_steps(sim, &read)?;
        Ok(Some(Supersampled {
            copies: e,
            size,
            outcomes,
            records,
            read,
        }))
    }
}

/// Every copy `0..=e` of every sample of `sim`'s field, copy-major, marched by `dispatch` to their ends; `None` where
/// `cancel` was set first. The one march of a field: [`Cpu`] and [`On`] differ only in the dispatch they give it.
fn march_copies(
    dispatch: &dyn Dispatch,
    sim: &SimConfig,
    size: [usize; 2],
    word: bool,
    e: u32,
    cancel: Option<&Cancel>,
) -> Result<Option<Copies>, FieldError> {
    let marcher = Marcher::new(sim, size, word)?;
    let n = marcher.len();
    let slots = SlotBuffers::new(n * (e as usize + 1), n);
    // Every copy is a sample that ticks: the count to reach is the slots', not the pixels', or the bar fills at 1/(E+1).
    if let Some(cancel) = cancel {
        cancel.expect(slots.len() as u64);
    }
    let batch = Batch {
        marcher: &marcher,
        cancel,
    };
    loop {
        match dispatch.advance(&batch, &slots, u32::MAX)? {
            Poll::Done => break,
            // A cancelled batch leaves its slots as they were.
            Poll::More | Poll::Pending if cancel.is_some_and(Cancel::is_set) => return Ok(None),
            Poll::More => {}
            Poll::Pending => std::thread::yield_now(),
        }
    }
    let (outcomes, records) = slots.into_samples().into_iter().unzip();
    Ok(Some((outcomes, records, marcher.read())))
}

/// The backend of any [`Dispatch`]: the field's decode, records, copies, cancel and step-count check, the dispatch the
/// only thing that differs. [`Cpu`] is this on the host's lanes.
#[derive(Clone, Copy, Debug, Default)]
pub struct On<D>(pub D);

impl<D: Dispatch> FieldBackend for On<D> {
    fn field(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Field, FieldError> {
        Ok(self.stored(sim, size)?.field)
    }

    fn stored(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Stored, FieldError> {
        self.stored_until(sim, size, &Cancel::new())?
            .ok_or_else(|| FieldError::Shape("a job with no cancel flag was cancelled".to_owned()))
    }

    fn stored_until(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        let Some((outcomes, records, read)) =
            march_copies(&self.0, sim, size, true, 0, Some(cancel))?
        else {
            return Ok(None);
        };
        check_steps(sim, &read)?;
        Ok(Some(Stored {
            field: Field { size, outcomes },
            records,
            read,
        }))
    }
}

impl<D: Dispatch> On<D> {
    /// The field of `e + 1` copies per sample ([`Supersampled`]) through this dispatch: [`Cpu::supersampled_on`]'s
    /// layout and refusals.
    pub fn supersampled(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        e: u32,
    ) -> Result<Supersampled, FieldError> {
        let (outcomes, records, read) = march_copies(&self.0, sim, size, true, e, None)?
            .expect("a job with no cancel flag is never cancelled");
        check_steps(sim, &read)?;
        Ok(Supersampled {
            copies: e,
            size,
            outcomes,
            records,
            read,
        })
    }
}

/// One sample of a field at a time: the CPU march [`Cpu`] runs, with its setup done once, for a caller that computes
/// the samples in a schedule of its own (the browser's, which has no worker threads and must keep its page
/// responsive). [`Cpu`]'s records are these, bit for bit, in whatever order they are asked for.
pub struct Marcher {
    quad: Quad<Latent<f32>>,
    decode_key: SimConfig,
    key: MarchKey,
    rule: crate::contract::sim_config::EscapeRule,
    occupant: occupant::Bound,
    grid: record::Grid,
    word: bool,
    horizon: f64,
    integrator: crate::contract::sim_config::Integrator,
}

/// A sample decoded and begun ([`Marcher::begin_with_ic`]).
pub struct Begun {
    /// The slot the host's march would run: settled where the dispatch-time label ended the sample.
    pub slot: record::Slot,
    /// The IC at f32.
    pub ic: Ic<f32>,
    /// The decode's tag.
    pub degenerate: Option<kernel::decode::Degenerate>,
    /// What the record stores of the decode.
    pub descriptor: kernel::payload::ICDescriptor,
}

impl Marcher {
    /// The march of `sim`'s chart over its own window (`sim.chart.window`), `size` samples, by `sim`'s occupant ([`occupant::bind`]), the words
    /// marched where `word`. An error where the sim key cannot be computed, or where the field refuses its occupant
    /// ([`occupant::OccupantRefused`]).
    pub fn new(sim: &SimConfig, size: [usize; 2], word: bool) -> Result<Self, FieldError> {
        let key = uniforms_for(sim)?;
        let occupant = occupant::bind(sim.integrator)?;
        let grid = record::Grid::of(occupant.own_sampling, &key, sim.horizon.t);
        let quad = Quad {
            chart: latent(sim),
            window: sim.chart.window,
            size,
        };
        let decode_key = SimConfig {
            kernel_variant: sim.kernel_variant,
            ..quad.sim_key()
        };
        Ok(Self {
            quad,
            decode_key,
            key,
            rule: sim.escape.rule,
            occupant,
            grid,
            word,
            horizon: sim.horizon.t,
            integrator: sim.integrator,
        })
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
        Ok((s.outcome, record, s.end))
    }

    /// Copy `copy` of sample `i` decoded and begun as a slot, with the descriptor its record stores: the unit a
    /// [`Dispatch`] advances.
    pub fn begin(
        &self,
        i: usize,
        copy: u32,
    ) -> Result<(record::Slot, kernel::payload::ICDescriptor), FieldError> {
        let out = self.decoded_copy(i, copy)?;
        let slot = (self.occupant.start)(
            self.rule,
            &self.grid,
            &narrow(&out.ic),
            out.degenerate,
            self.key.radius,
            self.key.stop_on_escape,
            self.word,
        );
        Ok((slot, record::narrow_descriptor(&out.descriptor)))
    }

    /// [`Marcher::begin`] for a dispatch that marches the slot elsewhere: the slot, which is settled where the
    /// dispatch-time label ended the sample (a decode failure, a start inside `r_coll`, decided here, once, for every
    /// dispatch), the descriptor, and the IC and decode tag to march where it is not.
    pub fn begin_with_ic(&self, i: usize, copy: u32) -> Result<Begun, FieldError> {
        let out = self.decoded_copy(i, copy)?;
        let ic = narrow(&out.ic);
        let slot = (self.occupant.start)(
            self.rule,
            &self.grid,
            &ic,
            out.degenerate,
            self.key.radius,
            self.key.stop_on_escape,
            self.word,
        );
        Ok(Begun {
            slot,
            ic,
            degenerate: out.degenerate,
            descriptor: record::narrow_descriptor(&out.descriptor),
        })
    }

    /// The escape rule the field labels with.
    pub fn rule(&self) -> crate::contract::sim_config::EscapeRule {
        self.rule
    }

    /// The pair the field's occupant marches.
    pub fn integrator(&self) -> crate::contract::sim_config::Integrator {
        self.integrator
    }

    /// The march key's values (loop, collision radius, stop option).
    pub fn key(&self) -> &MarchKey {
        &self.key
    }

    /// Copy `copy` of sample `i`'s decode at f64, the IC the field narrows and marches.
    fn decoded_copy(&self, i: usize, copy: u32) -> Result<DecodeOut<f64>, FieldError> {
        decode_only_with::<Latent<f32>, Defaults>(
            &self.quad.chart,
            ensemble::point(&self.quad, i, copy),
            &self.decode_key,
            None,
        )
        .map_err(|e| FieldError::Decode(e.0))
    }

    /// Sample `i`'s decode at f64: the IC the field marches, widened from the f32 it narrows to.
    pub fn decoded(&self, i: usize) -> Result<DecodeOut<f64>, FieldError> {
        self.decoded_copy(i, 0)
    }

    /// The chart point (plane coordinates) the field decodes sample `i` at.
    pub fn uv(&self, i: usize) -> [f64; 2] {
        ensemble::point(&self.quad, i, 0)
    }

    /// The latent chart the field decodes, at f32.
    pub fn chart(&self) -> &Latent<f32> {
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
        let out = self.decoded_copy(i, 0)?;
        let ic = narrow(&out.ic);
        let mut slot = (self.occupant.start)(
            self.rule,
            &self.grid,
            &ic,
            out.degenerate,
            self.key.radius,
            self.key.stop_on_escape,
            self.word,
        );
        slot.go(u32::MAX, tap);
        let s = slot.finish();
        Ok((s.outcome, ic))
    }

    /// Sample `i`: [`Marcher::copy`] 0.
    pub fn sample(&self, i: usize) -> Result<(Outcome, Record), FieldError> {
        self.copy(i, 0)
    }

    /// The read side's values for the records.
    pub fn read(&self) -> kernel::payload::ReadParams {
        self.grid.read()
    }

    /// The field of `outcomes` with their `records`, both `w·h` in the field's order, as [`Cpu::stored_on`] returns
    /// them. Refused as it is, where the march targets more than 65535 sync boundaries, `t_end_step`'s 16 bits.
    pub fn stored(
        &self,
        outcomes: Vec<Outcome>,
        records: Vec<Record>,
    ) -> Result<Stored, FieldError> {
        let read = self.read();
        error::check_horizon_steps(self.horizon, read.horizon_steps)?;
        Ok(Stored {
            field: Field {
                size: self.quad.size,
                outcomes,
            },
            records,
            read,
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
