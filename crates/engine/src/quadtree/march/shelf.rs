//! The marches a source keeps between its jobs, and the one rule for them: which are kept, which go for the budget, when
//! one begins again from 0 and what a job counts. [`Threaded`](super::Threaded) and [`Stepped`](super::Stepped) hold a
//! [`Shelf`] each and differ only in how a landing is marched.

use std::sync::{Arc, Mutex};
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;
#[cfg(target_arch = "wasm32")]
use web_time::Instant;

use super::super::cache::{Cost, QuadKey};
use super::super::domain;
use super::super::planner::{JobId, MarchCount, Request};
use super::Faults;
use crate::checkerboard::Checker;
use crate::contract::sim_config::SimConfig;
use crate::field::interval_steps::Counted;
use crate::field::{Cancel, FieldBackend, Kept};
use crate::field_service::JobError;

/// A job a source holds.
pub(super) struct Job {
    pub id: JobId,
    pub sim: SimConfig,
    /// Its texels across and up.
    pub size: [usize; 2],
    pub copy: u32,
    pub landing: Option<u32>,
    pub cancel: Cancel,
    /// The quad copy's key at no landing: the kept march it goes on.
    pub march: QuadKey,
    /// The checkerboard at its landing, for a job of the live set.
    pub checker: Option<Checker>,
}

impl Job {
    /// The job `id` of `request`, its flag clear and its texels counted.
    pub fn new(id: JobId, request: &Request) -> Self {
        let size = request.quad.size();
        let cancel = Cancel::new();
        cancel.expect((size[0] * size[1]) as u64);
        Self {
            id,
            sim: request.sim.clone(),
            size,
            copy: request.copy(),
            landing: request.landing(),
            cancel,
            march: request.key.clone().at_landing(None),
            checker: request.checker,
        }
    }

    /// How many texels it delivers.
    pub fn texels(&self) -> u64 {
        (self.size[0] * self.size[1]) as u64
    }
}

/// A kept march behind its own lock, `None` until its first job makes it.
pub(super) type Slot = Arc<Mutex<Option<Box<dyn Kept>>>>;

/// A kept march, the bytes it held after its last job and the milliseconds its jobs have taken from `t = 0`.
struct Held {
    march: QuadKey,
    kept: Slot,
    bytes: usize,
    ms: f64,
}

/// A job's own work on the clock, and what the kept march it goes on had taken before it.
#[derive(Default)]
pub(super) struct Timer {
    /// When the work in hand began, none while the job waits for its next share.
    begun: Option<Instant>,
    job_ms: f64,
    pub before_ms: f64,
}

impl Timer {
    pub fn started() -> Self {
        Self {
            begun: Some(Instant::now()),
            ..Self::default()
        }
    }

    /// Goes on counting after a [`Timer::cost`].
    pub fn resume(&mut self) {
        self.begun = Some(Instant::now());
    }

    /// The job's cost, its time stopped here until it is resumed: what the kept march records is what is delivered.
    pub fn cost(&mut self) -> Cost {
        if let Some(begun) = self.begun.take() {
            self.job_ms += begun.elapsed().as_secs_f64() * 1e3;
        }
        Cost {
            job_ms: self.job_ms,
            before_ms: self.before_ms,
        }
    }
}

/// The kept marches, one a quad copy.
#[derive(Default)]
pub(super) struct Shelf {
    held: Vec<Held>,
    /// The quad copies last named by [`Shelf::keep`], most useful first.
    order: Vec<QuadKey>,
    /// The bytes the kept marches may hold.
    pub budget: usize,
    /// What the jobs marched since it was last taken.
    count: MarchCount,
}

impl Shelf {
    /// A shelf of `budget` bytes, of any number under the budget fault.
    pub fn new(budget: usize, faults: Faults) -> Self {
        Self {
            budget: if faults.no_kept_budget() {
                usize::MAX
            } else {
                budget
            },
            ..Self::default()
        }
    }

    /// The slot of `march`: the one held, or an empty one now held.
    pub fn slot(&mut self, march: &QuadKey) -> Slot {
        if let Some(h) = self.held.iter().find(|h| same_march(&h.march, march)) {
            return Arc::clone(&h.kept);
        }
        let slot = Slot::default();
        self.held.push(Held {
            march: march.clone(),
            kept: Arc::clone(&slot),
            bytes: 0,
            ms: 0.0,
        });
        slot
    }

    /// Drops `slot`'s march.
    pub fn forget(&mut self, slot: &Slot) {
        self.held.retain(|h| !Arc::ptr_eq(&h.kept, slot));
    }

    /// The milliseconds `slot`'s march has taken from `t = 0`, none where it `begins` ([`Ready::Begun`]). Don't read
    /// that from [`Kept::stands`]: a quad outside its chart's domain stands nowhere at every landing, and its labels
    /// are made once.
    pub fn taken(&mut self, slot: &Slot, begins: bool, faults: Faults) -> f64 {
        let Some(h) = self.held.iter_mut().find(|h| Arc::ptr_eq(&h.kept, slot)) else {
            return 0.0;
        };
        if begins && !faults.keep_cost() {
            h.ms = 0.0;
        }
        h.ms
    }

    /// Records that `slot`'s march now holds `bytes` and that its last job cost `cost`, dropping what the bytes put past
    /// the budget.
    pub fn weigh(&mut self, slot: &Slot, bytes: usize, cost: Cost) {
        if let Some(h) = self.held.iter_mut().find(|h| Arc::ptr_eq(&h.kept, slot)) {
            h.bytes = bytes;
            h.ms = cost.rebuild_ms();
            self.trim();
        }
    }

    /// Drops every march whose quad copy no key of `wanted` names (their landings are not read), then the last of
    /// `wanted` past the budget. A march a job has in hand is dropped when the job ends.
    pub fn keep(&mut self, wanted: &[QuadKey], faults: Faults) {
        if !faults.ignore_keep() {
            self.held
                .retain(|h| wanted.iter().any(|w| same_march(&h.march, w)));
        }
        if self.order != wanted {
            self.order = wanted.to_vec();
        }
        self.trim();
    }

    /// Drops the least useful marches until the rest hold at most the budget: the keep's order, then the ones it does
    /// not name, oldest first. The bytes are those each held after its last job, so this runs where they are
    /// recorded as well as at a keep; past the budget are only marches a job has in hand. Don't keep a smaller
    /// march behind one that did not fit: the order would no longer say which quads restart.
    fn trim(&mut self) {
        if self.held.iter().map(|h| h.bytes).sum::<usize>() <= self.budget {
            return;
        }
        let rank = |h: &Held| self.order.iter().position(|w| same_march(&h.march, w));
        let mut ranked: Vec<(usize, Held)> = std::mem::take(&mut self.held)
            .into_iter()
            .map(|h| (rank(&h).unwrap_or(usize::MAX), h))
            .collect();
        ranked.sort_by_key(|(at, _)| *at);
        let mut bytes = 0;
        let fits = ranked
            .iter()
            .take_while(|(_, h)| {
                bytes += h.bytes;
                bytes <= self.budget
            })
            .count();
        self.count.over_budget += (ranked.len() - fits) as u64;
        self.held = ranked.into_iter().take(fits).map(|(_, h)| h).collect();
    }

    /// What the jobs marched since the last call, and what is held now.
    pub fn marched(&mut self) -> MarchCount {
        let mut count = std::mem::take(&mut self.count);
        count.kept = self.held.len();
        count.kept_bytes = self.held.iter().map(|h| h.bytes).sum();
        count
    }

    /// Counts a job marched from 0 with no kept march, to `landing`.
    pub fn count_unkept(&mut self, job: &Job, landing: Option<u32>) {
        self.count.from_zero += 1;
        self.count.landings += u64::from(landing.unwrap_or(0));
        self.count.texels += job.texels();
        self.count.texels_marched += job.texels();
    }

    /// Counts `job` landed on the kept march `k`, which stood as `before` it.
    pub fn count_landed(&mut self, job: &Job, k: &dyn Kept, before: &Stood, to: u32) {
        let count = &mut self.count;
        if k.outside() {
            count.skipped += 1;
        } else {
            match before.on {
                Some(_) => {
                    count.continued += 1;
                    let steps = before.texels.iter().zip(k.texels());
                    let most = steps.map(|(&b, &a)| a.saturating_sub(b)).max();
                    count.max_step = count.max_step.max(most.unwrap_or(0));
                }
                None => count.from_zero += 1,
            }
            count.landings += u64::from(to - before.on.unwrap_or(0).min(to));
        }
        count.texels += job.texels();
        count.texels_marched += k.marched() as u64;
    }
}

/// Where a kept march stood before a job: its furthest landing and each texel's, as [`Kept::stands`] and
/// [`Kept::texels`] have them.
pub(super) struct Stood {
    pub on: Option<u32>,
    pub texels: Vec<u32>,
}

impl Stood {
    pub fn of(k: &dyn Kept) -> Self {
        Self {
            on: k.stands(),
            texels: k.texels().to_vec(),
        }
    }
}

/// Whether `a` and `b` are one quad copy's march: the cheap parts first, the sim keys last.
fn same_march(a: &QuadKey, b: &QuadKey) -> bool {
    a.address == b.address
        && a.copy == b.copy
        && a.n == b.n
        && a.source == b.source
        && a.sim == b.sim
}

/// What [`ready`] left in a job's slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Ready {
    /// The march that was there, which goes on.
    There,
    /// A march made now, at 0.
    Begun,
    /// None: the backend keeps no march, or refuses to.
    Unkept,
}

/// Makes `kept` a march that can answer `job` at `landing`: the one there, or, where there is none or it cannot
/// ([`begins_again`]), one begun at 0, its intervals' steps counted ([`Counted`]). An error where the backend panics.
pub(super) fn ready(
    kept: &mut Option<Box<dyn Kept>>,
    backend: &dyn FieldBackend,
    job: &Job,
    landing: Option<u32>,
    checker: Option<Checker>,
    faults: Faults,
) -> Result<Ready, JobError> {
    let behind = |k: &dyn Kept| begins_again(k, landing, checker, !faults.ignore_ahead());
    if let Some(k) = kept.as_deref().filter(|&k| !behind(k)) {
        return Ok(if faults.nowhere_begins() && k.stands().is_none() {
            Ready::Begun
        } else {
            Ready::There
        });
    }
    *kept = None;
    let made = guarded(faults, || {
        let outside = (!faults.march_outside() && backend.skips_outside(&job.sim))
            .then(|| domain::outside(&job.sim, job.size, job.copy))
            .flatten();
        match outside {
            Some(o) => Some(Ok(Box::new(o) as Box<dyn Kept>)),
            None => backend.kept(&job.sim, job.size, job.copy),
        }
    })?;
    *kept = made.and_then(Result::ok).map(|k| {
        if faults.uncounted() {
            k
        } else {
            Box::new(Counted::new(k)) as Box<dyn Kept>
        }
    });
    Ok(match kept {
        Some(_) => Ready::Begun,
        None => Ready::Unkept,
    })
}

/// Whether the kept march `k` cannot answer a job at `landing` (`None` the horizon's) checkered by `checker`, and begins
/// again from 0: a landing behind where it stands (it only goes forward), or, for a checkered job, a texel that may stand
/// past the landing it is to stand on (`k` on its phase, `k − 1` off it). That is a march whole at the landing then asked
/// checkered there, or one whose last job was cancelled at or past the landing, its texels' landings unknown and some
/// perhaps already there. Don't let either answer: its off phase would stand a landing ahead of its bundle's. `ahead`
/// false is a control's: the checkered test left out.
pub(super) fn begins_again(
    k: &dyn Kept,
    landing: Option<u32>,
    checker: Option<Checker>,
    ahead: bool,
) -> bool {
    let to = landing.unwrap_or(k.top());
    if k.stands().is_some_and(|at| to < at) {
        return true;
    }
    let (Some(checker), Some(to)) = (checker, landing) else {
        return false;
    };
    if !ahead {
        return false;
    }
    let texels = k.texels();
    if texels.is_empty() {
        return k.stands().is_some_and(|at| at >= to);
    }
    texels
        .iter()
        .enumerate()
        .any(|(i, &t)| t + u32::from(!checker.marches(i)) > to)
}

/// `f`'s value, or its panic as [`JobError::Lost`]: every call into the backend goes through this (the march from
/// 0's in `job_body`), or a panic unwinds out of the source and the job is never delivered.
pub(super) fn guarded<T>(faults: Faults, f: impl FnOnce() -> T) -> Result<T, JobError> {
    if faults.unguarded() {
        return Ok(f());
    }
    crate::field_service::guarded(f)
}
