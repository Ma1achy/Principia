//! The real march as a [`QuadSource`]: the field marched for each quad the planner submits, in two forms behind the one
//! seam.
//!
//! **[`Threaded`]** runs jobs on worker threads, several at a time, each job under its own [`Cancel`] flag; the backend's
//! own pool marches the lanes of each. A result is delivered by the [`JobId`] it was submitted under, in the order jobs
//! finish. The browser has no threads: it builds [`Stepped`] and never this.
//!
//! **[`Stepped`]** runs jobs on the calling thread: each [`QuadSource::poll`] marches a fixed number of samples, oldest
//! job first, so a page stays responsive. The caller chooses how many samples a poll spends: it reads the clock only to
//! say what a job cost. Its
//! samples are [`Marcher`]'s, which are [`Cpu`](crate::field::Cpu)'s bit for bit, in the coarse-first order of
//! [`Progress`], so a finished job is the same body a [`Threaded`] job over the `Cpu` backend delivers.
//!
//! **Currency is the caller's.** A source holds no key and no epoch: the planner decides which jobs are wanted and
//! cancels the rest, and the cache decides what a delivery is worth. A job cancelled is never delivered, though its
//! march had finished: [`QuadSource::cancel`] drops a finished result not yet polled, and a worker re-checks that its
//! job is still wanted under the lock before it hands the result over. Don't deliver by checking a "latest key": jobs for
//! different quads are all wanted at once.
//!
//! **A march goes on from the last landing.** A [`Threaded`] source keeps each quad copy's march between its jobs
//! ([`crate::field::Kept`], where its backend keeps one): a job at a later landing goes on from where the last stopped,
//! one at an earlier landing marches afresh from 0, and [`QuadSource::keep`] drops the marches of quads no longer
//! wanted and, past the source's byte budget ([`KEPT_MARCH_BYTES`](ledger::constants::KEPT_MARCH_BYTES)), the least
//! useful of the rest. Each kept march has its own lock, so jobs of other quads march beside it while two jobs of one quad take
//! their turns.
//!
//! **What a quad cost** ([`Delivery::cost`]) is its job's time on the clock and, for a job that went on from an earlier
//! landing, the time the kept march had already taken from `t = 0`. A wait for the kept march's lock is not in it.
//!
//! **A quad outside the chart's domain never reaches the backend**: a [`Threaded`] worker labels it itself
//! ([`super::domain`]) and keeps the labels as it keeps a march. A [`Stepped`] job settles each of its texels the same
//! way at the texel's start, and marches none.
//!
//! **Errors are values**: a refusal ([`JobError::Refused`]) or a backend that panics, as a lost device does
//! ([`JobError::Lost`]), is delivered as that job's `Err`; the worker survives it.

use std::collections::VecDeque;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;
#[cfg(target_arch = "wasm32")]
use web_time::Instant;

use super::cache::Cost;
use super::device::Device;
use super::planner::{Delivery, JobId, MarchCount, QuadSource, Request};
use crate::checkerboard::Checker;
use crate::contract::sim_config::SimConfig;
use crate::field::{FieldError, Kept, Marcher, Outcome, Record, Stored};
use crate::field_service::{Body, JobError};

pub use threaded::Threaded;

/// A fault a test's control puts in a source, to show the test that guards the property fails without it.
#[cfg(feature = "controls")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// A cancel does nothing: the job's flag is not set and a finished result is kept.
    NoCancel,
    /// A worker hands over the result of a job that was cancelled while it marched.
    NoStaleGuard,
    /// A poll hands back every finished job, whatever its budget.
    NoBudget,
    /// A job marches to the horizon, whatever landing it was asked for.
    IgnoreLanding,
    /// No march is kept: every job marches from 0.
    NoKeep,
    /// A backend's panic in the kept march unwinds out of the worker.
    Unguarded,
    /// A keep drops no kept march it does not name.
    IgnoreKeep,
    /// The kept marches have no budget.
    NoKeptBudget,
    /// A march begun again keeps the time it took before.
    KeepCost,
    /// A checkered job marched from 0 delivers the landing's whole body: its off phase a landing ahead of its bundle's.
    WholeFallback,
    /// A checkered job goes on with a kept march whose texels stand past their landings.
    IgnoreAhead,
    /// A quad wholly outside its chart's domain goes to the backend.
    MarchOutside,
}

/// The faults in a source: the type is empty without the `controls` feature, so none of it is in the shipped path.
#[derive(Clone, Copy, Debug, Default)]
struct Faults {
    #[cfg(feature = "controls")]
    fault: Option<Fault>,
}

impl Faults {
    fn no_cancel(self) -> bool {
        #[cfg(feature = "controls")]
        return self.fault == Some(Fault::NoCancel);
        #[cfg(not(feature = "controls"))]
        false
    }

    fn no_guard(self) -> bool {
        #[cfg(feature = "controls")]
        return self.fault == Some(Fault::NoStaleGuard);
        #[cfg(not(feature = "controls"))]
        false
    }

    fn no_budget(self) -> bool {
        #[cfg(feature = "controls")]
        return self.fault == Some(Fault::NoBudget);
        #[cfg(not(feature = "controls"))]
        false
    }

    fn no_keep(self) -> bool {
        #[cfg(feature = "controls")]
        return self.fault == Some(Fault::NoKeep);
        #[cfg(not(feature = "controls"))]
        false
    }

    fn ignore_keep(self) -> bool {
        #[cfg(feature = "controls")]
        return self.fault == Some(Fault::IgnoreKeep);
        #[cfg(not(feature = "controls"))]
        false
    }

    fn no_kept_budget(self) -> bool {
        #[cfg(feature = "controls")]
        return self.fault == Some(Fault::NoKeptBudget);
        #[cfg(not(feature = "controls"))]
        false
    }

    fn keep_cost(self) -> bool {
        #[cfg(feature = "controls")]
        return self.fault == Some(Fault::KeepCost);
        #[cfg(not(feature = "controls"))]
        false
    }

    fn ignore_ahead(self) -> bool {
        #[cfg(feature = "controls")]
        return self.fault == Some(Fault::IgnoreAhead);
        #[cfg(not(feature = "controls"))]
        false
    }

    fn march_outside(self) -> bool {
        #[cfg(feature = "controls")]
        return self.fault == Some(Fault::MarchOutside);
        #[cfg(not(feature = "controls"))]
        false
    }

    fn whole_fallback(self) -> bool {
        #[cfg(feature = "controls")]
        return self.fault == Some(Fault::WholeFallback);
        #[cfg(not(feature = "controls"))]
        false
    }

    fn unguarded(self) -> bool {
        #[cfg(feature = "controls")]
        return self.fault == Some(Fault::Unguarded);
        #[cfg(not(feature = "controls"))]
        false
    }

    /// The landing a job asked for `landing` marches to: itself, or the horizon's under the fault.
    fn landing(self, landing: Option<u32>) -> Option<u32> {
        #[cfg(feature = "controls")]
        if self.fault == Some(Fault::IgnoreLanding) {
            return None;
        }
        landing
    }
}

/// Whether the kept march `k` cannot answer a job at `landing` (`None` the horizon's) checkered by `checker`, and begins
/// again from 0: a landing behind where it stands (it only goes forward), or, for a checkered job, a texel that may stand
/// past the landing it is to stand on (`k` on its phase, `k − 1` off it). That is a march whole at the landing then asked
/// checkered there, or one whose last job was cancelled at or past the landing, its texels' landings unknown and some
/// perhaps already there. Don't let either answer: its off phase would stand a landing ahead of its bundle's. `ahead`
/// false is a control's: the checkered test left out.
fn begins_again(k: &dyn Kept, landing: Option<u32>, checker: Option<Checker>, ahead: bool) -> bool {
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

/// The milliseconds since `begun`.
fn ms_since(begun: Instant) -> f64 {
    begun.elapsed().as_secs_f64() * 1e3
}

/// What `request` is marched at: the quad's sim key, its texels across and up, the copy and the landing.
fn job_of(request: &Request) -> (SimConfig, [usize; 2], u32, Option<u32>) {
    (
        request.sim.clone(),
        request.quad.size(),
        request.copy(),
        request.landing(),
    )
}

/// Takes at most `budget` deliveries off the front of `done`, all of them under the budget fault.
fn take(done: &mut VecDeque<Delivery>, budget: usize, faults: Faults) -> Vec<Delivery> {
    let n = if faults.no_budget() {
        done.len()
    } else {
        budget.min(done.len())
    };
    done.drain(..n).collect()
}

mod threaded {
    use std::collections::{HashMap, VecDeque};
    use std::sync::{Arc, Condvar, Mutex, MutexGuard};

    use ledger::constants::{KEPT_MARCH_BYTES, MARCH_WORKERS};

    use super::super::cache::{Cost, QuadKey};
    use super::super::device::Device;
    use super::super::domain;
    use super::super::planner::{Delivery, JobId, MarchCount, QuadSource, Request};
    use super::{job_of, ms_since, take, Faults, Instant};
    use crate::checkerboard::Checker;
    use crate::contract::sim_config::SimConfig;
    use crate::field::{Cancel, FieldBackend, Kept};
    use crate::field_service::{job_body, Body, JobError};

    /// A job waiting for a worker.
    struct Job {
        id: JobId,
        sim: SimConfig,
        size: [usize; 2],
        copy: u32,
        landing: Option<u32>,
        cancel: Cancel,
        /// The quad copy's key at no landing: the kept march it goes on.
        march: QuadKey,
        /// The checkerboard at its landing, for a job of the live set.
        checker: Option<Checker>,
    }

    /// A kept march behind its own lock, `None` until its first job makes it.
    type Slot = Arc<Mutex<Option<Box<dyn Kept>>>>;

    /// A kept march, the bytes it held after its last job and the milliseconds its jobs have taken from `t = 0`.
    struct Held {
        march: QuadKey,
        kept: Slot,
        bytes: usize,
        ms: f64,
    }

    /// When a job's own work began, and what the kept march it goes on had taken before it.
    struct Timer {
        begun: Instant,
        before_ms: f64,
        job_ms: Option<f64>,
    }

    impl Timer {
        fn start() -> Self {
            Self {
                begun: Instant::now(),
                before_ms: 0.0,
                job_ms: None,
            }
        }

        /// The job's cost, its time stopped at the first call: what the kept march records is what is delivered.
        fn cost(&mut self) -> Cost {
            Cost {
                job_ms: *self.job_ms.get_or_insert_with(|| ms_since(self.begun)),
                before_ms: self.before_ms,
            }
        }
    }

    #[derive(Default)]
    struct State {
        /// Jobs not yet taken by a worker, oldest first.
        waiting: VecDeque<Job>,
        /// Every job submitted and not yet polled or cancelled, with its flag: what is wanted. A worker hands over a
        /// result only for a job still here.
        live: HashMap<JobId, Cancel>,
        /// Results not yet polled, in the order they finished.
        done: VecDeque<Delivery>,
        shutdown: bool,
        /// The kept marches, one a quad copy.
        held: Vec<Held>,
        /// The quad copies last named by [`QuadSource::keep`], most useful first.
        order: Vec<QuadKey>,
        /// The bytes the kept marches may hold.
        budget: usize,
        /// What the jobs marched since it was last taken.
        count: MarchCount,
    }

    impl State {
        /// The kept march of `march`, where one is held.
        fn kept(&mut self, march: &QuadKey) -> Option<Slot> {
            self.held
                .iter()
                .find(|h| same_march(&h.march, march))
                .map(|h| Arc::clone(&h.kept))
        }

        /// Drops the least useful marches until the rest hold at most the budget: the keep's order, then the ones it does
        /// not name, oldest first. The bytes are those each held after its last job, so this runs where they are
        /// recorded as well as at a keep; past the budget are only marches a worker has in hand. Don't keep a smaller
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
    }

    /// Whether `a` and `b` are one quad copy's march: the cheap parts first, the sim keys last.
    fn same_march(a: &QuadKey, b: &QuadKey) -> bool {
        a.address == b.address
            && a.copy == b.copy
            && a.n == b.n
            && a.source == b.source
            && a.sim == b.sim
    }

    struct Shared {
        state: Mutex<State>,
        /// Signalled when a job is waiting or the source is dropped.
        wake: Condvar,
    }

    impl Shared {
        fn lock(&self) -> MutexGuard<'_, State> {
            self.state.lock().expect("the march's lock")
        }
    }

    /// The march on worker threads ([the module](super)).
    pub struct Threaded {
        shared: Arc<Shared>,
        workers: Vec<std::thread::JoinHandle<()>>,
        next: u64,
        faults: Faults,
        device: Device,
    }

    impl Threaded {
        /// A source marching through `backend` on the register's worker count.
        pub fn new(backend: Arc<dyn FieldBackend>) -> Self {
            Self::with_workers(backend, MARCH_WORKERS.number() as usize)
        }

        /// A source with `workers` threads (at least one): that many jobs march at once. Its quads are keyed on the
        /// CPU: a backend on a device goes through [`Threaded::keyed`].
        pub fn with_workers(backend: Arc<dyn FieldBackend>, workers: usize) -> Self {
            Self::start(backend, workers, Faults::default(), Device::Cpu)
        }

        /// A source with `workers` threads whose quads are keyed on `device`, the one `backend` computes on.
        pub fn keyed(backend: Arc<dyn FieldBackend>, workers: usize, device: Device) -> Self {
            Self::start(backend, workers, Faults::default(), device)
        }

        /// A source with `fault` in it: a control's.
        #[cfg(feature = "controls")]
        pub fn faulty(backend: Arc<dyn FieldBackend>, workers: usize, fault: super::Fault) -> Self {
            Self::start(backend, workers, Faults { fault: Some(fault) }, Device::Cpu)
        }

        /// This source with `bytes` for its kept marches in place of the register's.
        pub fn with_kept_budget(self, bytes: usize) -> Self {
            if !self.faults.no_kept_budget() {
                self.shared.lock().budget = bytes;
            }
            self
        }

        fn start(
            backend: Arc<dyn FieldBackend>,
            workers: usize,
            faults: Faults,
            device: Device,
        ) -> Self {
            let budget = if faults.no_kept_budget() {
                usize::MAX
            } else {
                KEPT_MARCH_BYTES.number() as usize
            };
            let shared = Arc::new(Shared {
                state: Mutex::new(State {
                    budget,
                    ..State::default()
                }),
                wake: Condvar::new(),
            });
            let workers = (0..workers.max(1))
                .map(|k| {
                    let shared = Arc::clone(&shared);
                    let backend = Arc::clone(&backend);
                    std::thread::Builder::new()
                        .name(format!("principia-march-{k}"))
                        .spawn(move || work(&shared, backend.as_ref(), faults))
                        .expect("a march worker thread")
                })
                .collect();
            Self {
                shared,
                workers,
                next: 0,
                faults,
                device,
            }
        }
    }

    impl QuadSource for Threaded {
        fn submit(&mut self, request: &Request) -> JobId {
            let id = JobId(self.next);
            self.next += 1;
            let (sim, size, copy, landing) = job_of(request);
            let cancel = Cancel::new();
            cancel.expect((size[0] * size[1]) as u64);
            let mut st = self.shared.lock();
            st.live.insert(id, cancel.clone());
            st.waiting.push_back(Job {
                id,
                sim,
                size,
                copy,
                landing,
                cancel,
                march: request.key.clone().at_landing(None),
                checker: request.checker,
            });
            drop(st);
            self.shared.wake.notify_one();
            id
        }

        fn poll(&mut self, budget: usize) -> Vec<Delivery> {
            let mut st = self.shared.lock();
            let out = take(&mut st.done, budget, self.faults);
            for delivery in &out {
                st.live.remove(&delivery.job);
            }
            out
        }

        fn cancel(&mut self, job: JobId) {
            if self.faults.no_cancel() {
                return;
            }
            let mut st = self.shared.lock();
            if let Some(cancel) = st.live.remove(&job) {
                cancel.set();
            }
            st.waiting.retain(|j| j.id != job);
            st.done.retain(|d| d.job != job);
        }

        fn busy(&self) -> bool {
            !self.shared.lock().live.is_empty()
        }

        /// The samples done and to march summed over the jobs held: a backend that ticks its samples moves it sample
        /// by sample, else a job jumps to its end.
        fn progress(&self) -> Option<(u64, u64)> {
            let st = self.shared.lock();
            if st.live.is_empty() {
                return None;
            }
            Some(
                st.live
                    .values()
                    .map(Cancel::progress)
                    .fold((0, 0), |a, p| (a.0 + p.0, a.1 + p.1)),
            )
        }

        fn device(&self) -> Device {
            self.device.clone()
        }

        /// Drops every kept march whose quad copy no key of `wanted` names (their landings are not read), then the last of
        /// `wanted` past the budget. A march a worker holds is dropped when its job ends.
        fn keep(&mut self, wanted: &[QuadKey]) {
            let mut st = self.shared.lock();
            if !self.faults.ignore_keep() {
                st.held
                    .retain(|h| wanted.iter().any(|w| same_march(&h.march, w)));
            }
            if st.order != wanted {
                st.order = wanted.to_vec();
            }
            st.trim();
        }

        fn marched(&mut self) -> MarchCount {
            let mut st = self.shared.lock();
            let mut count = std::mem::take(&mut st.count);
            count.kept = st.held.len();
            count.kept_bytes = st.held.iter().map(|h| h.bytes).sum();
            count
        }

        /// A kept march holds the off phase; one marched from 0 splices the landing before into it.
        fn checkers(&self) -> bool {
            true
        }
    }

    impl Drop for Threaded {
        /// Joins the workers: a job that ignores its flag holds the drop until it ends.
        fn drop(&mut self) {
            {
                let mut st = self.shared.lock();
                st.shutdown = true;
                for cancel in st.live.values() {
                    cancel.set();
                }
            }
            self.shared.wake.notify_all();
            for worker in self.workers.drain(..) {
                let _ = worker.join();
            }
        }
    }

    /// `job`'s body: its kept march gone on to the landing, or, where the backend keeps none, marched from 0. A landing
    /// behind the kept march begins it again from 0. A march whose backend panicked is dropped, not kept.
    fn march(
        shared: &Shared,
        backend: &dyn FieldBackend,
        job: &Job,
        faults: Faults,
        timer: &mut Timer,
    ) -> Result<Option<Body>, JobError> {
        let landing = faults.landing(job.landing);
        let from_zero = |count: &mut MarchCount| {
            count.from_zero += 1;
            count.landings += u64::from(landing.unwrap_or(0));
            let texels = (job.size[0] * job.size[1]) as u64;
            count.texels += texels;
            count.texels_marched += texels;
        };
        let slot = if faults.no_keep() {
            None
        } else {
            let mut st = shared.lock();
            match st.kept(&job.march) {
                Some(slot) => Some(slot),
                None => {
                    let slot = Arc::new(Mutex::new(None));
                    st.held.push(Held {
                        march: job.march.clone(),
                        kept: Arc::clone(&slot),
                        bytes: 0,
                        ms: 0.0,
                    });
                    Some(slot)
                }
            }
        };
        let Some(slot) = slot else {
            from_zero(&mut shared.lock().count);
            return from_zero_body(backend, job, landing, faults);
        };
        let mut kept = slot.lock().unwrap_or_else(|p| p.into_inner());
        *timer = Timer::start();
        let checker = job.checker.filter(|_| landing.is_some());
        let behind =
            |k: &dyn Kept| super::begins_again(k, landing, checker, !faults.ignore_ahead());
        let begins = kept.as_deref().is_none_or(behind);
        if begins {
            *kept = None;
            let made = guarded(faults, || {
                let outside = (!faults.march_outside() && backend.skips_outside(&job.sim))
                    .then(|| domain::outside(&job.sim, job.size, job.copy))
                    .flatten();
                match outside {
                    Some(o) => Some(Ok(Box::new(o) as Box<dyn Kept>)),
                    None => backend.kept(&job.sim, job.size, job.copy),
                }
            });
            *kept = match made {
                Ok(Some(Ok(k))) => Some(k),
                // A backend that panicked making its march: this slot dropped, the job lost, the worker kept.
                Err(why) => {
                    drop(kept);
                    shared.lock().held.retain(|h| !Arc::ptr_eq(&h.kept, &slot));
                    return Err(why);
                }
                // A backend that keeps no march, or refuses to: the march from 0, with its own fallbacks.
                _ => {
                    drop(kept);
                    forget(shared, &job.march);
                    from_zero(&mut shared.lock().count);
                    return from_zero_body(backend, job, landing, faults);
                }
            };
        }
        let k = kept.as_mut().expect("a kept march");
        let (from, to) = (k.stands(), landing.unwrap_or(k.top()));
        if let Some(h) = shared
            .lock()
            .held
            .iter_mut()
            .find(|h| Arc::ptr_eq(&h.kept, &slot))
        {
            if begins && !faults.keep_cost() {
                h.ms = 0.0;
            }
            timer.before_ms = h.ms;
        }
        // A kept march a copy's checker reaches from behind first catches up to the landing before (`Kept::to_checkered`).
        let before = k.texels().to_vec();
        let result = guarded(faults, || {
            let stored = k.to_checkered(landing, checker, &job.cancel);
            let step = before
                .iter()
                .zip(k.texels())
                .map(|(&b, &a)| a.saturating_sub(b))
                .max()
                .unwrap_or(0);
            (stored, k.bytes(), k.marched(), step)
        });
        let outside = k.outside();
        let mut st = shared.lock();
        match result {
            Ok((Ok(stored), bytes, marched, step)) => {
                if let Some(h) = st.held.iter_mut().find(|h| Arc::ptr_eq(&h.kept, &slot)) {
                    h.bytes = bytes;
                    // A cancelled job's too: the march keeps what it did.
                    h.ms = timer.cost().rebuild_ms();
                    st.trim();
                }
                // Counted only when it lands: a cancelled march reached no landing worth showing.
                if stored.is_some() {
                    match &from {
                        _ if outside => st.count.skipped += 1,
                        Some(_) => {
                            st.count.continued += 1;
                            st.count.max_step = st.count.max_step.max(step);
                        }
                        None => st.count.from_zero += 1,
                    }
                    if !outside {
                        st.count.landings += u64::from(to - from.unwrap_or(0).min(to));
                    }
                    st.count.texels += (job.size[0] * job.size[1]) as u64;
                    st.count.texels_marched += marched as u64;
                }
                Ok(stored.map(Body::Stored))
            }
            // Refused: the march from 0 says why, and falls back as it does.
            Ok((Err(_), _, _, _)) => {
                *kept = None;
                st.held.retain(|h| !Arc::ptr_eq(&h.kept, &slot));
                from_zero(&mut st.count);
                drop((st, kept));
                *timer = Timer::start();
                from_zero_body(backend, job, landing, faults)
            }
            Err(lost) => {
                *kept = None;
                st.held.retain(|h| !Arc::ptr_eq(&h.kept, &slot));
                Err(lost)
            }
        }
    }

    /// `job`'s body marched from 0 at `landing`, where no kept march serves it. A checkered job's off-phase texels are
    /// the march from 0's at the landing before, so the body is the kept march's bit for bit ([`Kept::to_checkered`]),
    /// read under the landing's values. Don't deliver the landing's whole body for a checkered job: it is cached under
    /// its bundle's key, and its off phase would stand a landing ahead of the other copies' in the resolve.
    fn from_zero_body(
        backend: &dyn FieldBackend,
        job: &Job,
        landing: Option<u32>,
        faults: Faults,
    ) -> Result<Option<Body>, JobError> {
        let body = job_body(backend, &job.sim, job.size, job.copy, landing, &job.cancel)?;
        let checker = job.checker.filter(|_| !faults.whole_fallback());
        let (Some(checker), Some(k)) = (checker, landing.filter(|&k| k > 0)) else {
            return Ok(body);
        };
        // Outcomes alone come only at the horizon, which is never checkered.
        let Some(Body::Stored(mut at)) = body else {
            return Ok(body);
        };
        let Some(Body::Stored(before)) = job_body(
            backend,
            &job.sim,
            job.size,
            job.copy,
            Some(k - 1),
            &job.cancel,
        )?
        else {
            return Ok(None);
        };
        for i in (0..at.records.len()).filter(|&i| !checker.marches(i)) {
            at.field.outcomes[i] = before.field.outcomes[i];
            at.records[i] = before.records[i];
        }
        Ok(Some(Body::Stored(at)))
    }

    /// `f`'s value, or its panic as [`JobError::Lost`]: every call into the backend goes through this (the march from
    /// 0's in `job_body`), or a panic unwinds out of the worker, the job is never delivered and the worker is gone.
    fn guarded<T>(faults: Faults, f: impl FnOnce() -> T) -> Result<T, JobError> {
        if faults.unguarded() {
            return Ok(f());
        }
        crate::field_service::guarded(f)
    }

    /// Drops the kept march of `march`.
    fn forget(shared: &Shared, march: &QuadKey) {
        shared.lock().held.retain(|h| !same_march(&h.march, march));
    }

    /// A worker: takes the oldest waiting job and marches it, until the source is dropped.
    fn work(shared: &Shared, backend: &dyn FieldBackend, faults: Faults) {
        loop {
            let job = {
                let mut st = shared.lock();
                loop {
                    if st.shutdown {
                        return;
                    }
                    if let Some(job) = st.waiting.pop_front() {
                        break job;
                    }
                    st = shared.wake.wait(st).expect("the march's lock");
                }
            };
            let mut timer = Timer::start();
            let result = march(shared, backend, &job, faults, &mut timer);
            let cost = timer.cost();
            let mut st = shared.lock();
            // The flag is re-read under the lock: a cancel that came while the job marched has removed it from `live`.
            if !faults.no_guard() && !st.live.contains_key(&job.id) {
                continue;
            }
            let result = match result {
                Ok(Some(body)) => {
                    job.cancel.finished((job.size[0] * job.size[1]) as u64);
                    Ok(body)
                }
                // Stopped with its flag clear: nothing wanted it stopped, so it is a failure and not a silence.
                Ok(None) => Err("the march stopped before its quad was done".to_owned()),
                Err(error) => Err(error.to_string()),
            };
            let cost = result.as_ref().map_or(Cost::default(), |_| cost);
            st.done.push_back(Delivery {
                job: job.id,
                result,
                cost,
            });
        }
    }
}

/// The lattice spacings of [`Progress`]'s passes, in samples, coarsest first: the register's first stride, halved
/// down to 1, the whole field.
pub fn strides() -> Vec<usize> {
    let first = ledger::constants::MARCH_FIRST_STRIDE.number() as usize;
    std::iter::successors(Some(first), |s| (*s > 1).then_some(s / 2)).collect()
}

/// A field being computed a few samples at a time. The samples are those [`Cpu`](crate::field::Cpu) marches, each by
/// [`Marcher`], so the finished records are `Cpu`'s bit for bit; only their order is a schedule of passes, coarse
/// first, each on a lattice twice as fine as the one before ([`strides`]). After a pass the picture is every cell at
/// the nearest computed sample of that lattice up and to the left of it, so the first picture comes from 1/64 of the
/// work and the last is the field's. Don't compute a coarser grid and scale it up: its samples are other points than
/// the field's, and the finished picture would not be `Cpu`'s.
pub struct Progress {
    marcher: Marcher,
    size: [usize; 2],
    strides: Vec<usize>,
    /// Every sample index, in the order the passes compute them.
    schedule: Vec<usize>,
    /// Where in `schedule` each pass ends.
    ends: Vec<usize>,
    done: Vec<Option<(Outcome, Record)>>,
    next: usize,
}

/// A picture of the field after a pass.
pub struct Picture {
    /// The records and outcomes of every cell, at the pass's lattice.
    pub stored: Stored,
    /// Whether this is the field itself: the last pass.
    pub finished: bool,
}

impl Progress {
    /// The march of `sim`'s chart over its window at `size` samples.
    pub fn new(sim: &SimConfig, size: [usize; 2]) -> Result<Self, FieldError> {
        Self::of_copy(sim, size, 0)
    }

    /// [`Progress::new`] for supersampling copy `copy` ([`Marcher::at_copy`]): every sample at its copy's point.
    pub fn of_copy(sim: &SimConfig, size: [usize; 2], copy: u32) -> Result<Self, FieldError> {
        Self::at_landing(sim, size, copy, None)
    }

    /// [`Progress::of_copy`] with every sample marched to landing `landing` ([`Marcher::at_landing`]), `None` the
    /// horizon's.
    pub fn at_landing(
        sim: &SimConfig,
        size: [usize; 2],
        copy: u32,
        landing: Option<u32>,
    ) -> Result<Self, FieldError> {
        let marcher = Marcher::new(sim, size, true)?
            .at_copy(copy)
            .at_landing(landing)?;
        let [w, h] = size;
        let strides = strides();
        let mut seen = vec![false; w * h];
        let (mut schedule, mut ends) = (Vec::with_capacity(w * h), Vec::new());
        for &stride in &strides {
            for y in (0..h).step_by(stride) {
                for x in (0..w).step_by(stride) {
                    let i = y * w + x;
                    if !std::mem::replace(&mut seen[i], true) {
                        schedule.push(i);
                    }
                }
            }
            ends.push(schedule.len());
        }
        Ok(Self {
            marcher,
            size,
            strides,
            schedule,
            ends,
            done: vec![None; w * h],
            next: 0,
        })
    }

    /// Whether every sample is computed.
    pub fn finished(&self) -> bool {
        self.next == self.schedule.len()
    }

    /// How many samples are computed.
    pub fn computed(&self) -> usize {
        self.next
    }

    /// How many samples the whole field is.
    pub fn total(&self) -> usize {
        self.schedule.len()
    }

    /// The landing the march goes to.
    pub fn top(&self) -> u32 {
        self.marcher.top()
    }

    /// Computes up to `samples` samples, stopping early at the end of a pass: its picture, if this call finished one.
    pub fn step(&mut self, samples: usize) -> Result<Option<Picture>, FieldError> {
        for _ in 0..samples {
            if self.finished() {
                break;
            }
            let i = self.schedule[self.next];
            self.done[i] = Some(self.marcher.sample(i)?);
            self.next += 1;
            if let Some(pass) = self.ends.iter().position(|&e| e == self.next) {
                return self.picture(pass).map(Some);
            }
        }
        Ok(None)
    }

    /// The picture after pass `pass`, all of whose samples are computed.
    fn picture(&self, pass: usize) -> Result<Picture, FieldError> {
        let stride = self.strides[pass];
        let [w, h] = self.size;
        let (mut outcomes, mut records) = (Vec::with_capacity(w * h), Vec::with_capacity(w * h));
        for y in 0..h {
            for x in 0..w {
                let (o, r) = self.done[y / stride * stride * w + x / stride * stride]
                    .expect("a pass's lattice is computed");
                outcomes.push(o);
                records.push(r);
            }
        }
        let stored = self.marcher.stored(outcomes, records)?;
        Ok(Picture {
            stored,
            finished: pass + 1 == self.strides.len(),
        })
    }
}

/// A job on the calling thread.
struct Marching {
    id: JobId,
    progress: Progress,
    /// The milliseconds its samples have taken.
    ms: f64,
}

/// The march on the calling thread ([the module](self)).
pub struct Stepped {
    per_poll: usize,
    next: u64,
    jobs: VecDeque<Marching>,
    /// Results not yet polled, in the order they finished.
    done: VecDeque<Delivery>,
    faults: Faults,
    /// What the jobs marched since it was last taken: every job from 0.
    count: MarchCount,
}

impl Stepped {
    /// A source whose every poll marches `per_poll` samples (at least one).
    pub fn new(per_poll: usize) -> Self {
        Self::start(per_poll, Faults::default())
    }

    /// A source with `fault` in it: a control's.
    #[cfg(feature = "controls")]
    pub fn faulty(per_poll: usize, fault: Fault) -> Self {
        Self::start(per_poll, Faults { fault: Some(fault) })
    }

    fn start(per_poll: usize, faults: Faults) -> Self {
        Self {
            per_poll: per_poll.max(1),
            next: 0,
            jobs: VecDeque::new(),
            done: VecDeque::new(),
            faults,
            count: MarchCount::default(),
        }
    }

    /// Sets the samples every later poll marches (at least one).
    pub fn set_per_poll(&mut self, per_poll: usize) {
        self.per_poll = per_poll.max(1);
    }

    /// Marches `samples` samples of the oldest job, then of the next, delivering each job as it finishes.
    fn march(&mut self, mut samples: usize) {
        while samples > 0 {
            let Some(job) = self.jobs.front_mut() else {
                return;
            };
            let before = job.progress.computed();
            let begun = Instant::now();
            let step = job.progress.step(samples);
            job.ms += ms_since(begun);
            samples = samples.saturating_sub(job.progress.computed() - before);
            let id = job.id;
            if step.as_ref().is_ok_and(Option::is_none) && job.progress.computed() == before {
                // A job with no samples to march would hold the poll for ever.
                self.jobs.pop_front();
                self.fail(id, FieldError::Shape("a quad with no samples".into()));
                continue;
            }
            match step {
                Err(why) => {
                    self.jobs.pop_front();
                    self.fail(id, why);
                }
                Ok(Some(picture)) if picture.finished => {
                    // The browser's march has no kept form: each job marches from 0.
                    self.count.from_zero += 1;
                    self.count.landings += u64::from(job.progress.top());
                    let texels = job.progress.total() as u64;
                    self.count.texels += texels;
                    self.count.texels_marched += texels;
                    let cost = Cost::from_zero(job.ms);
                    self.jobs.pop_front();
                    self.done.push_back(Delivery {
                        job: id,
                        result: Ok(Body::Stored(picture.stored)),
                        cost,
                    });
                }
                Ok(_) => {}
            }
        }
    }

    fn fail(&mut self, job: JobId, why: FieldError) {
        self.done.push_back(Delivery {
            job,
            result: Err(JobError::Refused(why).to_string()),
            cost: Cost::default(),
        });
    }
}

impl QuadSource for Stepped {
    fn submit(&mut self, request: &Request) -> JobId {
        let id = JobId(self.next);
        self.next += 1;
        let (sim, size, copy, landing) = job_of(request);
        match Progress::at_landing(&sim, size, copy, self.faults.landing(landing)) {
            Ok(progress) => self.jobs.push_back(Marching {
                id,
                progress,
                ms: 0.0,
            }),
            Err(why) => self.fail(id, why),
        }
        id
    }

    fn poll(&mut self, budget: usize) -> Vec<Delivery> {
        self.march(self.per_poll);
        take(&mut self.done, budget, self.faults)
    }

    fn cancel(&mut self, job: JobId) {
        if self.faults.no_cancel() {
            return;
        }
        self.jobs.retain(|j| j.id != job);
        self.done.retain(|d| d.job != job);
    }

    fn busy(&self) -> bool {
        !self.jobs.is_empty() || !self.done.is_empty()
    }

    /// The samples done and to march summed over the jobs held.
    fn progress(&self) -> Option<(u64, u64)> {
        if self.jobs.is_empty() {
            return None;
        }
        Some(self.jobs.iter().fold((0, 0), |a, j| {
            (
                a.0 + j.progress.computed() as u64,
                a.1 + j.progress.total() as u64,
            )
        }))
    }

    /// The stepped march is the CPU's field.
    fn device(&self) -> Device {
        Device::Cpu
    }

    fn marched(&mut self) -> MarchCount {
        std::mem::take(&mut self.count)
    }
}

#[cfg(test)]
mod tests;
