//! The real march as a [`QuadSource`]: the field marched for each quad the planner submits, in two forms behind the one
//! seam.
//!
//! **[`Threaded`]** runs jobs on worker threads, several at a time, each job under its own [`Cancel`] flag; the backend's
//! own pool marches the lanes of each. A result is delivered by the [`JobId`] it was submitted under, in the order jobs
//! finish. The browser has no threads: it builds [`Stepped`] and never this.
//!
//! **[`Stepped`]** runs jobs on the calling thread: each [`QuadSource::poll`] marches a share of work, oldest job first, so
//! a page stays responsive. The caller chooses the share: it reads the clock only to say what a job cost. A landing is marched whole texels at a time
//! ([`Kept::step`]), each texel's march the one a [`Threaded`] job marches, so a finished job is the same body bit for
//! bit.
//!
//! **Currency is the caller's.** A source holds no key and no epoch: the planner decides which jobs are wanted and
//! cancels the rest, and the cache decides what a delivery is worth. A job cancelled is never delivered, though its
//! march had finished: [`QuadSource::cancel`] drops a finished result not yet polled, and a worker re-checks that its
//! job is still wanted under the lock before it hands the result over. Don't deliver by checking a "latest key": jobs for
//! different quads are all wanted at once.
//!
//! **A march goes on from the last landing.** A source keeps each quad copy's march between its jobs
//! ([`crate::field::Kept`], where its backend keeps one): a job at a later landing goes on from where the last stopped,
//! one at an earlier landing marches afresh from 0, and [`QuadSource::keep`] drops the marches of quads no longer
//! wanted and, past the source's byte budget, the least useful of the rest. Both sources take that rule from one place
//! (`march/shelf.rs`); only the budget is each its own: [`KEPT_MARCH_BYTES`](ledger::constants::KEPT_MARCH_BYTES) for
//! [`Threaded`], [`PAGE_KEPT_MARCH_BYTES`](ledger::constants::PAGE_KEPT_MARCH_BYTES) for [`Stepped`]. In [`Threaded`]
//! each kept march has its own lock, so jobs of other quads march beside it while two jobs of one quad take their turns.
//!
//! **What a quad cost** ([`Delivery::cost`]) is its job's time on the clock, over every poll it took in [`Stepped`], and,
//! for a job that went on from an earlier landing, the time the kept march had already taken from `t = 0`. A wait for the
//! kept march's lock is not in it.
//!
//! **A quad outside the chart's domain never reaches the backend**: the source labels it itself ([`super::domain`]) and
//! keeps the labels as it keeps a march. The labels need the worker pool: a page has none, and there each texel settles
//! the same way as its march begins.
//!
//! **Errors are values**: a refusal ([`JobError::Refused`]) or a backend that panics, as a lost device does
//! ([`JobError::Lost`]), is delivered as that job's `Err`; the source survives it.

use std::collections::VecDeque;

use super::planner::Delivery;

mod shelf;
mod stepped;

pub use stepped::Stepped;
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
    /// A kept march that stands nowhere is taken as one begun now.
    NowhereBegins,
    /// A kept march's interval steps are not counted.
    Uncounted,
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

    fn nowhere_begins(self) -> bool {
        #[cfg(feature = "controls")]
        return self.fault == Some(Fault::NowhereBegins);
        #[cfg(not(feature = "controls"))]
        false
    }

    fn uncounted(self) -> bool {
        #[cfg(feature = "controls")]
        return self.fault == Some(Fault::Uncounted);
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
    use super::super::planner::{Delivery, JobId, MarchCount, QuadSource, Request};
    use super::shelf::{guarded, ready, Job, Ready, Shelf, Stood, Timer};
    use super::{take, Faults};
    use crate::field::{Cancel, FieldBackend};
    use crate::field_service::{job_body, Body, JobError};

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
        shelf: Shelf,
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
        backend: Arc<dyn FieldBackend>,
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
                self.shared.lock().shelf.budget = bytes;
            }
            self
        }

        fn start(
            backend: Arc<dyn FieldBackend>,
            workers: usize,
            faults: Faults,
            device: Device,
        ) -> Self {
            let shared = Arc::new(Shared {
                state: Mutex::new(State {
                    shelf: Shelf::new(KEPT_MARCH_BYTES.number() as usize, faults),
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
                backend,
            }
        }
    }

    impl QuadSource for Threaded {
        fn submit(&mut self, request: &Request) -> JobId {
            let id = JobId(self.next);
            self.next += 1;
            let job = Job::new(id, request);
            let mut st = self.shared.lock();
            st.live.insert(id, job.cancel.clone());
            st.waiting.push_back(job);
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

        fn backend(&self) -> Option<Arc<dyn FieldBackend>> {
            Some(Arc::clone(&self.backend))
        }

        fn keep(&mut self, wanted: &[QuadKey]) {
            let faults = self.faults;
            self.shared.lock().shelf.keep(wanted, faults);
        }

        fn marched(&mut self) -> MarchCount {
            self.shared.lock().shelf.marched()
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
        if faults.no_keep() {
            shared.lock().shelf.count_unkept(job, landing);
            return from_zero_body(backend, job, landing, faults);
        }
        let slot = shared.lock().shelf.slot(&job.march);
        let mut kept = slot.lock().unwrap_or_else(|p| p.into_inner());
        *timer = Timer::started();
        let checker = job.checker.filter(|_| landing.is_some());
        let made = match ready(&mut kept, backend, job, landing, checker, faults) {
            Ok(made @ (Ready::There | Ready::Begun)) => made,
            // A backend that panicked making its march: this slot dropped, the job lost, the worker kept.
            Err(why) => {
                drop(kept);
                shared.lock().shelf.forget(&slot);
                return Err(why);
            }
            // A backend that keeps no march, or refuses to: the march from 0, with its own fallbacks.
            Ok(Ready::Unkept) => {
                drop(kept);
                let mut st = shared.lock();
                st.shelf.forget(&slot);
                st.shelf.count_unkept(job, landing);
                drop(st);
                return from_zero_body(backend, job, landing, faults);
            }
        };
        let k = kept.as_mut().expect("a kept march");
        let (before, to) = (Stood::of(k.as_ref()), landing.unwrap_or(k.top()));
        timer.before_ms = shared
            .lock()
            .shelf
            .taken(&slot, made == Ready::Begun, faults);
        // A kept march a copy's checker reaches from behind first catches up to the landing before (`Kept::to_checkered`).
        let result = guarded(faults, || {
            let stored = k.to_checkered(landing, checker, &job.cancel);
            (stored, k.bytes())
        });
        let mut st = shared.lock();
        match result {
            Ok((Ok(stored), bytes)) => {
                // A cancelled job's too: the march keeps what it did.
                st.shelf.weigh(&slot, bytes, timer.cost());
                // Counted only when it lands: a cancelled march reached no landing worth showing.
                if stored.is_some() {
                    st.shelf.count_landed(job, k.as_ref(), &before, to);
                }
                Ok(stored.map(Body::Stored))
            }
            // Refused: the march from 0 says why, and falls back as it does.
            Ok((Err(_), _)) => {
                *kept = None;
                st.shelf.forget(&slot);
                st.shelf.count_unkept(job, landing);
                drop((st, kept));
                *timer = Timer::started();
                from_zero_body(backend, job, landing, faults)
            }
            Err(lost) => {
                *kept = None;
                st.shelf.forget(&slot);
                Err(lost)
            }
        }
    }

    /// `job`'s body marched from 0 at `landing`, where no kept march serves it. A checkered job's off-phase texels are
    /// the march from 0's at the landing before, so the body is the kept march's bit for bit ([`Kept::to_checkered`]),
    /// read under the landing's values. Don't deliver the landing's whole body for a checkered job: it is cached under
    /// its bundle's key, and its off phase would stand a landing ahead of the other copies' in the resolve.
    pub(super) fn from_zero_body(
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
            let mut timer = Timer::started();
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

#[cfg(test)]
mod tests;
