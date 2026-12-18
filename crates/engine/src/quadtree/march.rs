//! The real march as a [`QuadSource`]: the field marched for each quad the planner submits, in two forms behind the one
//! seam.
//!
//! **[`Threaded`]** runs jobs on worker threads, several at a time, each job under its own [`Cancel`] flag; the backend's
//! own pool marches the lanes of each. A result is delivered by the [`JobId`] it was submitted under, in the order jobs
//! finish. The browser has no threads: it builds [`Stepped`] and never this.
//!
//! **[`Stepped`]** runs jobs on the calling thread: each [`QuadSource::poll`] marches a fixed number of samples, oldest
//! job first, so a page stays responsive. It reads no clock; the caller chooses how many samples a poll spends. Its
//! samples are [`Marcher`]'s, which are [`Cpu`](crate::field::Cpu)'s bit for bit, in the coarse-first order of
//! [`Progress`], so a finished job is the same body a [`Threaded`] job over the `Cpu` backend delivers.
//!
//! **Currency is the caller's.** A source holds no key and no epoch: the planner decides which jobs are wanted and
//! cancels the rest, and the cache decides what a delivery is worth. A job cancelled is never delivered, though its
//! march had finished: [`QuadSource::cancel`] drops a finished result not yet polled, and a worker re-checks that its
//! job is still wanted under the lock before it hands the result over. Don't deliver by checking a "latest key": jobs for
//! different quads are all wanted at once.
//!
//! **Errors are values**: a refusal ([`JobError::Refused`]) or a backend that panics, as a lost device does
//! ([`JobError::Lost`]), is delivered as that job's `Err`; the worker survives it.

use std::collections::VecDeque;

use super::device::Device;
use super::planner::{Delivery, JobId, QuadSource, Request};
use crate::contract::sim_config::SimConfig;
use crate::field::{FieldError, Marcher, Outcome, Record, Stored};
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

    /// The landing a job asked for `landing` marches to: itself, or the horizon's under the fault.
    fn landing(self, landing: Option<u32>) -> Option<u32> {
        #[cfg(feature = "controls")]
        if self.fault == Some(Fault::IgnoreLanding) {
            return None;
        }
        landing
    }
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

    use ledger::constants::MARCH_WORKERS;

    use super::super::device::Device;
    use super::super::planner::{Delivery, JobId, QuadSource, Request};
    use super::{job_of, take, Faults};
    use crate::contract::sim_config::SimConfig;
    use crate::field::{Cancel, FieldBackend};
    use crate::field_service::job_body;

    /// A job waiting for a worker.
    struct Job {
        id: JobId,
        sim: SimConfig,
        size: [usize; 2],
        copy: u32,
        landing: Option<u32>,
        cancel: Cancel,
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

        fn start(
            backend: Arc<dyn FieldBackend>,
            workers: usize,
            faults: Faults,
            device: Device,
        ) -> Self {
            let shared = Arc::new(Shared {
                state: Mutex::default(),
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
            let result = job_body(
                backend,
                &job.sim,
                job.size,
                job.copy,
                faults.landing(job.landing),
                &job.cancel,
            );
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
            st.done.push_back(Delivery {
                job: job.id,
                result,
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
}

/// The march on the calling thread ([the module](self)).
pub struct Stepped {
    per_poll: usize,
    next: u64,
    jobs: VecDeque<Marching>,
    /// Results not yet polled, in the order they finished.
    done: VecDeque<Delivery>,
    faults: Faults,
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
            let step = job.progress.step(samples);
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
                    self.jobs.pop_front();
                    self.done.push_back(Delivery {
                        job: id,
                        result: Ok(Body::Stored(picture.stored)),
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
        });
    }
}

impl QuadSource for Stepped {
    fn submit(&mut self, request: &Request) -> JobId {
        let id = JobId(self.next);
        self.next += 1;
        let (sim, size, copy, landing) = job_of(request);
        match Progress::at_landing(&sim, size, copy, self.faults.landing(landing)) {
            Ok(progress) => self.jobs.push_back(Marching { id, progress }),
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
}

#[cfg(test)]
mod tests;
