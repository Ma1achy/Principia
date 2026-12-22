//! The honest CPU / GPU comparison of one IC (honesty_precision §3; trajectory_viewing §5): four runs of the IC, its
//! chords on the shape sphere and the two marks, and the fates side by side.
//!
//! **The f32 run** ([`run_f32`]) is the survey's own march of a one-sample quad, the lane the atlas marches each pixel
//! with, dispatched in chunks of one interval ([`Chunk::intervals`]): every chunk ends at a landing and returns, so no
//! dispatch runs to the horizon, and between chunks the slot's mark, which holds the positions and momenta of the
//! landing the march stopped on, is read back. Concatenated, the chunks are the whole march word for word
//! (`kernel::stage::survey::march_chunk`), so the trace is the march that coloured the pixel, not a second one. It runs
//! on the device ([`OnDevice`]) or, where the survey is not built, the same lane functions on the host ([`OnHost`]);
//! the comparison names which. No kernel entry is added: the dense series is the marks read at each landing, one
//! sample's state per landing, which is all `n(t)` and `rᵢ(t)` need.
//!
//! **The f64 run** ([`run_f64`]) is `computeIC`'s march of the same decode at f64, under the same sim key (the same
//! occupant, coefficients and step rule), its states read at the same landings. The nudged twins move each of the
//! twelve components of `r` and `p` one ulp toward `+∞` at their run's precision ([`nudge32`], [`nudge64`]).
//!
//! **One landing a dispatch, on purpose.** Don't dispatch the trace in the register's chunk: a slot keeps the mark of
//! the landing it stopped on alone, so a chunk of several landings returns one state for all of them. An interval's
//! step cap bounds the dispatch.
//!
//! **The chord** between two runs at landing `k` is `|n_a − n_b|`, their signed shape-sphere vectors' distance, 0 to 2,
//! a non-finite value read as 2; it is read only at landings both runs reached ([`chords`]). "Faithful until" and
//! "parted at" are the first landings past [`FAITHFUL`] and [`PARTED`].
//!
//! **Past a first event.** The survey latches its first terminal event and stops, as the atlas does, so the f32 runs
//! end at their `t_end`; the f64 runs stop there too (`computeIC` stops on its first event). A pair's chords end where
//! the first of the two ended.
//!
//! **One in flight** ([`TraceService`]): one worker, the newest request replacing the older one, whose runs stop at
//! their next landing; a result is delivered only for the current request.

use std::sync::{Arc, Condvar, Mutex};

use kernel::chart::Latent as LatentChart;
use kernel::decode::{Degenerate, Ic};
use kernel::detect::t0::t0;
use kernel::generated::links::Defaults;
use kernel::occupant::State;
use kernel::payload::{sd_detail, sd_state, tm_t_end_step, STATE_DECODE_FAILED, STATE_ESCAPE};
use kernel::shape::{shape_vec, weighted_jacobi};
use kernel::stage::survey::{load_mark, load_state, mark_words, state_words};

use crate::contract::sim_config::{Integrator, Latent, SimConfig};
use crate::field::occupant::bind;
use crate::first_slice::{narrow, uniforms_for, MarchKey};
use crate::flat_grid::{cpu_rounds, survey_uniforms, Chunk, Index, Slots, Survey, SurveyModes};
use crate::hover::path::Walk;
use crate::precision::{decode_only, march_key};
use crate::quadtree::gpu::{flat_grid_of, pad, Modules};
use crate::variants::plain_lane;

/// The chord past which two runs are no longer faithful to each other: the reliability threshold (honesty_precision
/// §3.2).
pub const FAITHFUL: f64 = ledger::constants::HONESTY_FAITHFUL.number();
/// The chord past which two runs have parted: the decorrelation threshold (honesty_precision §3.2).
pub const PARTED: f64 = ledger::constants::HONESTY_PARTED.number();

/// Where the four runs start.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Start {
    /// A latent point, decoded at f64 as `computeIC` decodes it; the f32 runs narrow that decode once, as the atlas
    /// narrows a sample's.
    Latent(Latent),
    /// A state as built, `C(x)`, injected directly: the f32 runs narrow it once.
    State(Ic<f64>),
}

impl Start {
    /// The f64 state the runs start from, and its degeneracy where a decode gave one.
    pub fn decoded(&self, sim: &SimConfig) -> Result<(Ic<f64>, Option<Degenerate>), String> {
        match self {
            Start::State(ic) => Ok((*ic, None)),
            Start::Latent(z) => {
                let chart = LatentChart::<f64> {
                    z0: *z,
                    q1: [0.0; 8],
                    q2: [0.0; 8],
                };
                let out = decode_only::<_, Defaults>(&chart, [0.5, 0.5], sim).map_err(|e| e.0)?;
                Ok((out.ic, out.degenerate))
            }
        }
    }
}

/// One landing of a run: its index `k` (time `k·Δ_sync`), the state there widened exactly, and its shape `n̂`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Landing {
    /// The landing's index.
    pub k: u32,
    /// The positions.
    pub r: [[f64; 2]; 3],
    /// The momenta.
    pub p: [[f64; 2]; 3],
    /// The signed shape-sphere vector of `r`.
    pub n: [f64; 3],
}

impl Landing {
    pub(super) fn of(k: u32, m: [f64; 3], r: [[f64; 2]; 3], p: [[f64; 2]; 3]) -> Self {
        let (rho, lambda) = weighted_jacobi(r, m);
        Self {
            k,
            r,
            p,
            n: shape_vec(rho, lambda),
        }
    }
}

/// One run: its IC, its landings in order, how it ended and when.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    /// The IC marched, widened exactly where the run is f32.
    pub ic: Ic<f64>,
    /// The landings reached, the IC first at `k = 0`.
    pub landings: Vec<Landing>,
    /// The `SimState`'s `state` code.
    pub state: u32,
    /// Its `detail`: the escaper, or the colliding pair.
    pub detail: u32,
    /// The time the run's first event latched, or the horizon.
    pub t_end: f64,
}

impl Run {
    /// The escaper, 0 to 2, where one body escaped; 3 where all three did (a triple ejection).
    pub fn escaper(&self) -> Option<u32> {
        (self.state == STATE_ESCAPE).then_some(self.detail)
    }

    fn push(&mut self, landing: Landing) {
        if self.landings.last().is_none_or(|l| l.k < landing.k) {
            self.landings.push(landing);
        }
    }
}

/// What a march leaves: every slot's `SimState` words and mark words, as the survey's buffers hold them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Left {
    /// The `SimState` words.
    pub states: Vec<u32>,
    /// The marks' words.
    pub marks: Vec<u32>,
}

/// What marches the f32 trace's slots: the survey on a device ([`OnDevice`]) or its lanes on the host ([`OnHost`]).
pub trait Rounds: Send + Sync {
    /// `slots` marched under `key` by `integrator`'s survey entry in chunks of one interval, `each` handed the
    /// marks' words after every chunk but the last; `None` where `each` said stop.
    fn rounds(
        &self,
        key: &MarchKey,
        integrator: Integrator,
        slots: &Slots,
        each: &mut dyn FnMut(&[u32]) -> bool,
    ) -> Result<Option<Left>, String>;

    /// Whether the rounds run on a GPU.
    fn on_gpu(&self) -> bool;
}

/// The survey's lanes on the host: what the GPU's kernel computes, without a GPU.
#[derive(Clone, Copy, Debug, Default)]
pub struct OnHost;

impl Rounds for OnHost {
    fn rounds(
        &self,
        key: &MarchKey,
        integrator: Integrator,
        slots: &Slots,
        each: &mut dyn FnMut(&[u32]) -> bool,
    ) -> Result<Option<Left>, String> {
        let lane = plain_lane(integrator)
            .ok_or_else(|| format!("the survey bakes no entry of {integrator:?}"))?;
        let u = Chunk::intervals(1)
            .applied_to(
                survey_uniforms(key, slots.len() as u32).map_err(|e| e.to_string())?,
                integrator,
            )
            .marching_words(true);
        let mut stopped = false;
        let (b, _) = cpu_rounds(lane, &u, &key.loop_values.thresholds, slots, |_, b| {
            stopped = !each(&b.marks);
            !stopped
        });
        Ok((!stopped).then_some(Left {
            states: b.states,
            marks: b.marks,
        }))
    }

    fn on_gpu(&self) -> bool {
        false
    }
}

/// The survey on a wgpu device, its pipelines compiled on first use and kept.
pub struct OnDevice {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipelines: SurveyModes,
}

impl OnDevice {
    /// The survey on `device` from the modules `cargo xtask build-kernel` wrote under `dir`, each march compiled in
    /// its key's math mode; an error where they are not built.
    pub fn open(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        dir: &std::path::Path,
    ) -> Result<Self, String> {
        let modules = Modules::read(dir)?;
        Ok(Self {
            device: device.clone(),
            queue: queue.clone(),
            pipelines: SurveyModes::new(device, &modules.base, modules.loader())
                .map_err(|e| e.0)?,
        })
    }
}

impl Rounds for OnDevice {
    fn rounds(
        &self,
        key: &MarchKey,
        integrator: Integrator,
        slots: &Slots,
        each: &mut dyn FnMut(&[u32]) -> bool,
    ) -> Result<Option<Left>, String> {
        let grid = flat_grid_of(slots.len());
        let survey = Survey::new(&self.device, &grid, key, 0, slots, true)
            .map_err(|e| e.0)?
            .marching(integrator);
        let (mut stopped, mut fault) = (false, None);
        survey
            .rounds(
                &self.device,
                &self.queue,
                self.pipelines.of(key.fast_math),
                Chunk::intervals(1),
                &Index::Compacted,
                None,
                |_, _| match survey.marks(&self.device, &self.queue) {
                    Ok(words) => {
                        stopped = !each(&words);
                        !stopped
                    }
                    Err(e) => {
                        fault = Some(e.0);
                        false
                    }
                },
            )
            .map_err(|e| e.0)?;
        if let Some(e) = fault {
            return Err(e);
        }
        if stopped {
            return Ok(None);
        }
        Ok(Some(Left {
            states: survey.states(&self.device, &self.queue).map_err(|e| e.0)?,
            marks: survey.marks(&self.device, &self.queue).map_err(|e| e.0)?,
        }))
    }

    fn on_gpu(&self) -> bool {
        true
    }
}

/// `ic` with each component of `r` and `p` moved to the next larger normal f32, or to `+0` from the least negative
/// normal; a zero and either sign's subnormals to the least normal.
///
/// Don't use `next_up` alone: it takes a zero to the least subnormal, which a device that flushes subnormals reads as
/// the zero it was, so a start at rest would keep all six momenta un-nudged there and not on the host.
pub fn nudge32(ic: &Ic<f32>) -> Ic<f32> {
    let up = |x: f32| {
        if x == 0.0 || x.is_subnormal() {
            f32::MIN_POSITIVE
        } else if x == -f32::MIN_POSITIVE {
            0.0
        } else {
            x.next_up()
        }
    };
    Ic {
        m: ic.m,
        r: ic.r.map(|v| v.map(up)),
        p: ic.p.map(|v| v.map(up)),
    }
}

/// `ic` with each component of `r` and `p` moved one ulp toward `+∞` at f64.
pub fn nudge64(ic: &Ic<f64>) -> Ic<f64> {
    Ic {
        m: ic.m,
        r: ic.r.map(|v| v.map(f64::next_up)),
        p: ic.p.map(|v| v.map(f64::next_up)),
    }
}

fn widen(ic: &Ic<f32>) -> Ic<f64> {
    Ic {
        m: ic.m.map(f64::from),
        r: ic.r.map(|v| v.map(f64::from)),
        p: ic.p.map(|v| v.map(f64::from)),
    }
}

fn widen2(v: [[f32; 2]; 3]) -> [[f64; 2]; 3] {
    v.map(|x| x.map(f64::from))
}

/// One f32 start: its f64 decode, narrowed once to be marched, its degeneracy, and whether it is the nudged twin.
pub type Narrowed = (Ic<f64>, Option<Degenerate>, bool);

/// The f32 run of `start` under `sim` (the module's note), nudged where `nudged`, its rounds by `rounds`, while `stop`
/// says no; `None` where it stopped.
pub fn run_f32(
    rounds: &dyn Rounds,
    sim: &SimConfig,
    start: &Start,
    nudged: bool,
    stop: &dyn Fn() -> bool,
) -> Result<Option<Run>, String> {
    let (ic, degenerate) = start.decoded(sim)?;
    let runs = run_f32_each(rounds, sim, &[(ic, degenerate, nudged)], stop)?;
    Ok(runs.and_then(|r| r.into_iter().next()))
}

/// The f32 runs of `starts` under `sim`, in order, marched together as one survey's slots: each is the run its start
/// has alone, as slots share nothing. `None` where `stop` said stop.
pub fn run_f32_each(
    rounds: &dyn Rounds,
    sim: &SimConfig,
    starts: &[Narrowed],
    stop: &dyn Fn() -> bool,
) -> Result<Option<Vec<Run>>, String> {
    crate::field::occupant::check_gpu(sim.integrator).map_err(|e| format!("{e:?}"))?;
    let key = uniforms_for(sim).map_err(|e| format!("{e:?}"))?;
    let count = flat_grid_of(starts.len()).samples();
    let mut slots = Slots::with_capacity(count);
    let mut runs = Vec::with_capacity(starts.len());
    for (ic64, degenerate, nudged) in starts {
        let narrowed = narrow(ic64);
        let ic = if *nudged {
            nudge32(&narrowed)
        } else {
            narrowed
        };
        slots.push(&ic, *degenerate, key.radius, key.loop_values.horizon_steps);
        let ic = widen(&ic);
        runs.push(Run {
            ic,
            landings: vec![Landing::of(0, ic.m, ic.r, ic.p)],
            state: 0,
            detail: 0,
            t_end: 0.0,
        });
    }
    pad(&mut slots, count);
    let record = |runs: &mut Vec<Run>, marks: &[u32]| {
        for (i, run) in runs.iter_mut().enumerate() {
            let at = load_mark(marks, i * mark_words());
            if at.marched {
                let m = run.ic.m;
                run.push(Landing::of(
                    at.mark.k,
                    m,
                    widen2(at.mark.r),
                    widen2(at.mark.p),
                ));
            }
        }
    };
    let left = rounds.rounds(&key, sim.integrator, &slots, &mut |marks| {
        record(&mut runs, marks);
        !stop()
    })?;
    let Some(left) = left else {
        return Ok(None);
    };
    record(&mut runs, &left.marks);
    for (i, run) in runs.iter_mut().enumerate() {
        let state = load_state(&left.states, i * state_words());
        run.state = sd_state(state.packed_a);
        run.detail = sd_detail(state.packed_a);
        run.t_end = f64::from(tm_t_end_step(state.times)) * f64::from(key.loop_values.dt_macro);
    }
    Ok(Some(runs))
}

/// The landings of an f64 march, while `stop` says no.
struct Landings<'a> {
    m: [f64; 3],
    list: Vec<Landing>,
    stop: &'a dyn Fn() -> bool,
}

impl Walk for Landings<'_> {
    fn at(&mut self, state: &State<f64>, boundary: Option<(u32, f64)>) {
        if let Some((k, _)) = boundary {
            if self.list.last().is_none_or(|l| l.k < k) {
                self.list.push(Landing::of(k, self.m, state.r, state.p));
            }
        }
    }

    fn stop(&self) -> bool {
        (self.stop)()
    }
}

/// The f64 run of `start` under `sim`, nudged where `nudged`: `computeIC`'s march at f64, read at its landings, and its
/// `SimState`'s fate; `None` where `stop` said stop.
pub fn run_f64(
    sim: &SimConfig,
    start: &Start,
    nudged: bool,
    stop: &dyn Fn() -> bool,
) -> Result<Option<Run>, String> {
    let (ic, degenerate) = start.decoded(sim)?;
    run_f64_from(sim, &ic, degenerate, nudged, stop)
}

/// The landings of [`run_f64_from`]'s run alone, up to where `stop` said stop: one march, where its fate takes a second.
pub fn landings_f64(
    sim: &SimConfig,
    ic: &Ic<f64>,
    degenerate: Option<Degenerate>,
    stop: &dyn Fn() -> bool,
) -> Result<Vec<Landing>, String> {
    let key = march_key(sim).map_err(|e| e.0)?;
    let bound = bind(sim.integrator).map_err(|e| format!("{e:?}"))?;
    let mut walk = Landings {
        m: ic.m,
        list: vec![Landing::of(0, ic.m, ic.r, ic.p)],
        stop,
    };
    if t0(ic, degenerate, &key.radius).state != STATE_DECODE_FAILED {
        (bound.march64)(ic, &key, &mut walk);
    }
    Ok(walk.list)
}

/// [`run_f64`] from the decoded `ic`, tagged `degenerate` or not.
pub fn run_f64_from(
    sim: &SimConfig,
    ic: &Ic<f64>,
    degenerate: Option<Degenerate>,
    nudged: bool,
    stop: &dyn Fn() -> bool,
) -> Result<Option<Run>, String> {
    let ic = if nudged { nudge64(ic) } else { *ic };
    let landings = landings_f64(sim, &ic, degenerate, stop)?;
    let bound = bind(sim.integrator).map_err(|e| format!("{e:?}"))?;
    // The fate is a second march, which reads no `stop`: don't start it for a run already stopped.
    if stop() {
        return Ok(None);
    }
    let marched = (bound.marched)(&ic, degenerate, sim).map_err(|e| e.0)?;
    let a = marched.sim_state.packed_a;
    Ok(Some(Run {
        ic,
        landings,
        state: sd_state(a),
        detail: sd_detail(a),
        t_end: f64::from(tm_t_end_step(marched.sim_state.times)) * marched.dt_macro,
    }))
}

/// The chords between `a` and `b` at each landing both reached, `(k, |n_a − n_b|)`; a non-finite chord reads 2.
pub fn chords(a: &[Landing], b: &[Landing]) -> Vec<(u32, f64)> {
    let mut out = Vec::new();
    let mut j = 0;
    for la in a {
        while j < b.len() && b[j].k < la.k {
            j += 1;
        }
        let Some(lb) = b.get(j).filter(|lb| lb.k == la.k) else {
            continue;
        };
        let d = (0..3)
            .map(|i| (la.n[i] - lb.n[i]).powi(2))
            .sum::<f64>()
            .sqrt();
        out.push((la.k, if d.is_finite() { d } else { 2.0 }));
    }
    out
}

/// One pair of runs compared: its chords and the first landing past each mark.
#[derive(Clone, Debug, PartialEq)]
pub struct Pair {
    /// `(k, chord)` at each landing both runs reached.
    pub chords: Vec<(u32, f64)>,
    /// The first landing whose chord is past [`FAITHFUL`]; none where none is.
    pub faithful_until: Option<u32>,
    /// The first landing whose chord is past [`PARTED`]; none where none is.
    pub parted_at: Option<u32>,
}

impl Pair {
    /// `a` against `b`, the marks at `faithful` and `parted`.
    pub fn of(a: &Run, b: &Run, faithful: f64, parted: f64) -> Self {
        Self::of_landings(&a.landings, &b.landings, faithful, parted)
    }

    /// [`Pair::of`] two runs' landings.
    pub fn of_landings(a: &[Landing], b: &[Landing], faithful: f64, parted: f64) -> Self {
        let chords = chords(a, b);
        let past = |mark: f64| chords.iter().find(|(_, c)| *c > mark).map(|(k, _)| *k);
        Self {
            faithful_until: past(faithful),
            parted_at: past(parted),
            chords,
        }
    }
}

/// How the f32 and f64 fates read beside each other (honesty_precision §3.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fates {
    /// The fates agree and the runs settled before they parted.
    Settled,
    /// The fates agree, but after the runs parted: not evidence.
    AgreeAfterParting,
    /// The fates agree, but one run ran on more than one `Δ_sync` past the other's end, where no landing is compared:
    /// not evidence.
    AgreeUnseen,
    /// The fates differ: not determined at f32 here.
    Undetermined,
}

/// The four runs of one IC and their comparison.
#[derive(Clone, Debug, PartialEq)]
pub struct Comparison {
    /// The f32 run, the atlas's.
    pub f32: Run,
    /// The f32 run nudged.
    pub f32_nudged: Run,
    /// The f64 run, `computeIC`'s.
    pub f64: Run,
    /// The f64 run nudged.
    pub f64_nudged: Run,
    /// Whether the f32 runs ran on a GPU, or the survey's lanes on the host.
    pub on_gpu: bool,
    /// The sync quantum: landing `k` is at `k·quantum`.
    pub quantum: f64,
    /// f32 against f64: what the atlas's precision costs.
    pub f32_f64: Pair,
    /// f64 against its nudged twin: f64's own horizon.
    pub f64_f64: Pair,
    /// f32 against its nudged twin: f32's own horizon.
    pub f32_f32: Pair,
}

impl Comparison {
    /// The four runs compared under the marks `faithful` and `parted`.
    pub fn of(runs: [Run; 4], on_gpu: bool, quantum: f64, (faithful, parted): (f64, f64)) -> Self {
        let [f32, f32_nudged, f64, f64_nudged] = runs;
        Self {
            f32_f64: Pair::of(&f32, &f64, faithful, parted),
            f64_f64: Pair::of(&f64, &f64_nudged, faithful, parted),
            f32_f32: Pair::of(&f32, &f32_nudged, faithful, parted),
            f32,
            f32_nudged,
            f64,
            f64_nudged,
            on_gpu,
            quantum,
        }
    }

    /// The time of landing `k`.
    pub fn time(&self, k: u32) -> f64 {
        f64::from(k) * self.quantum
    }

    /// Whether the f32 and f64 runs end in the same class with the same escaper or pair.
    pub fn agree(&self) -> bool {
        self.f32.state == self.f64.state && self.f32.detail == self.f64.detail
    }

    /// How the fates read: differing; agreeing after the f32–f64 pair parted; agreeing with one run's fate more than one
    /// `Δ_sync` past the other's end, where the chords cannot see; else settled before the runs parted. Every run stops
    /// at its first event, so the chords end at the earlier `t_end`: don't read "settled" on that alone, as a fate
    /// latched long after the comparison went blind would pass.
    pub fn fates(&self) -> Fates {
        if !self.agree() {
            return Fates::Undetermined;
        }
        let (a, b) = (self.f32.t_end, self.f64.t_end);
        let (first, last) = (a.min(b), a.max(b));
        match self.f32_f64.parted_at {
            Some(k) if self.time(k) <= first => Fates::AgreeAfterParting,
            _ if last - first > self.quantum => Fates::AgreeUnseen,
            _ => Fates::Settled,
        }
    }
}

/// The four runs of `start` under `sim` (the f32 two by `rounds`), compared under the marks; `None` where `stop` said
/// stop first.
pub fn compare(
    rounds: &dyn Rounds,
    sim: &SimConfig,
    start: &Start,
    marks: (f64, f64),
    stop: &dyn Fn() -> bool,
) -> Result<Option<Comparison>, String> {
    let Some(f32) = run_f32(rounds, sim, start, false, stop)? else {
        return Ok(None);
    };
    let Some(f32_nudged) = run_f32(rounds, sim, start, true, stop)? else {
        return Ok(None);
    };
    let Some(f64) = run_f64(sim, start, false, stop)? else {
        return Ok(None);
    };
    let Some(f64_nudged) = run_f64(sim, start, true, stop)? else {
        return Ok(None);
    };
    Ok(Some(Comparison::of(
        [f32, f32_nudged, f64, f64_nudged],
        rounds.on_gpu(),
        sim.horizon.delta_sync,
        marks,
    )))
}

/// Where a comparison is asked for (honesty_precision §3.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Host {
    /// The Inspector window: on by default.
    Inspector,
    /// The Trajectory panel, showing a pinned or kept trajectory.
    Pinned,
    /// The Trajectory panel following the cursor.
    Following,
}

/// Whether `host` runs the comparison: the Inspector and a pinned or kept trajectory do, the cursor followed does not.
pub fn runs_for(host: Host) -> bool {
    !matches!(host, Host::Following)
}

/// What the service compares: the sim key and the start.
#[derive(Clone, Debug, PartialEq)]
pub struct TraceKey {
    /// The sim key the four runs run under, the trajectory's own.
    pub sim: SimConfig,
    /// The IC.
    pub start: Start,
    /// The marks, `(faithful, parted)`.
    pub marks: (f64, f64),
}

/// A delivered comparison and the request it answers.
#[derive(Clone, Debug)]
pub struct Delivered {
    /// The key.
    pub key: TraceKey,
    /// The request's number.
    pub epoch: u64,
    /// The comparison, or why there is none.
    pub result: Result<Comparison, String>,
}

#[derive(Default)]
struct Slot {
    job: Option<(TraceKey, u64)>,
    current: u64,
    done: Option<Delivered>,
    quit: bool,
    dispatched: u64,
}

/// The comparison's worker (the module's note): one job in flight, the newest replacing the older.
pub struct TraceService {
    shared: Arc<(Mutex<Slot>, Condvar)>,
    worker: Option<std::thread::JoinHandle<()>>,
    on_gpu: bool,
}

impl TraceService {
    /// The service, its f32 runs by `rounds`.
    pub fn spawn(rounds: Arc<dyn Rounds>) -> Self {
        let on_gpu = rounds.on_gpu();
        let shared = Arc::new((Mutex::new(Slot::default()), Condvar::new()));
        let inner = shared.clone();
        let worker = std::thread::spawn(move || loop {
            let (key, epoch) = {
                let (lock, wake) = &*inner;
                let mut slot = lock.lock().unwrap_or_else(|e| e.into_inner());
                loop {
                    if slot.quit {
                        return;
                    }
                    if let Some(job) = slot.job.take() {
                        break job;
                    }
                    slot = wake.wait(slot).unwrap_or_else(|e| e.into_inner());
                }
            };
            let stale = || {
                let slot = inner.0.lock().unwrap_or_else(|e| e.into_inner());
                slot.quit || slot.current != epoch
            };
            let result = compare(rounds.as_ref(), &key.sim, &key.start, key.marks, &stale);
            let mut slot = inner.0.lock().unwrap_or_else(|e| e.into_inner());
            if slot.current == epoch {
                if let Some(result) = result.transpose() {
                    slot.done = Some(Delivered { key, epoch, result });
                }
            }
        });
        Self {
            shared,
            worker: Some(worker),
            on_gpu,
        }
    }

    /// Asks for `key`'s comparison, replacing any request in flight; returns the request's number.
    pub fn request(&self, key: TraceKey) -> u64 {
        let (lock, wake) = &*self.shared;
        let mut slot = lock.lock().unwrap_or_else(|e| e.into_inner());
        slot.current += 1;
        slot.dispatched += 1;
        let epoch = slot.current;
        slot.job = Some((key, epoch));
        slot.done = None;
        wake.notify_one();
        epoch
    }

    /// Drops the request in flight: its runs stop at their next landing and deliver nothing.
    pub fn cancel(&self) {
        let mut slot = self.shared.0.lock().unwrap_or_else(|e| e.into_inner());
        slot.current += 1;
        slot.job = None;
        slot.done = None;
    }

    /// The comparison delivered for the current request, taken.
    pub fn take(&self) -> Option<Delivered> {
        self.shared
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .done
            .take()
    }

    /// The requests dispatched so far.
    pub fn dispatched(&self) -> u64 {
        self.shared
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .dispatched
    }

    /// Whether the f32 runs run on a GPU.
    pub fn on_gpu(&self) -> bool {
        self.on_gpu
    }
}

impl Drop for TraceService {
    fn drop(&mut self) {
        {
            let (lock, wake) = &*self.shared;
            lock.lock().unwrap_or_else(|e| e.into_inner()).quit = true;
            wake.notify_all();
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
