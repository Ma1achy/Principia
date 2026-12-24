//! The march on the calling thread ([the module](super)).

use std::collections::VecDeque;
use std::sync::Arc;

use ledger::constants::PAGE_KEPT_MARCH_BYTES;

use super::super::cache::{Cost, QuadKey};
use super::super::device::Device;
use super::super::planner::{Delivery, JobId, MarchCount, QuadSource, Request};
use super::shelf::{guarded, ready, Job, Ready, Shelf, Slot, Stood, Timer};
use super::threaded::from_zero_body;
use super::{take, Faults};
use crate::checkerboard::Checker;
use crate::field::{stopped, Cancel, Cpu, FieldBackend};
use crate::field_service::{Body, JobError};

/// A job and, once it has begun, the kept march it goes on.
struct Marching {
    job: Job,
    on: Option<On>,
    /// The time its shares have taken.
    timer: Timer,
}

/// The kept march a job goes on, and where that stood before it.
struct On {
    slot: Slot,
    before: Stood,
}

/// The march on the calling thread ([the module](super)).
pub struct Stepped {
    backend: Arc<dyn FieldBackend>,
    device: Device,
    per_poll: u64,
    next: u64,
    jobs: VecDeque<Marching>,
    /// Results not yet polled, in the order they finished.
    done: VecDeque<Delivery>,
    faults: Faults,
    shelf: Shelf,
}

impl Stepped {
    /// The CPU's march, `work` (at least one) a poll: a texel is one, and one more for each landing it marches. A
    /// texel's march is never split, so a poll can pass its work by one texel's.
    pub fn new(work: u64) -> Self {
        Self::over(Arc::new(Cpu), Device::Cpu, work)
    }

    /// [`Stepped::new`] through `backend`, its quads keyed on `device`, the one it computes on. A backend whose kept
    /// march can't be split ([`crate::field::Kept::step`]), or that keeps none, marches a whole landing in one poll,
    /// the one before a jump's in a poll of its own.
    pub fn over(backend: Arc<dyn FieldBackend>, device: Device, work: u64) -> Self {
        Self::start(backend, device, work, Faults::default())
    }

    /// [`Stepped::over`] on the CPU's key with `fault` in it: a control's.
    #[cfg(feature = "controls")]
    pub fn faulty(backend: Arc<dyn FieldBackend>, work: u64, fault: super::Fault) -> Self {
        Self::start(backend, Device::Cpu, work, Faults { fault: Some(fault) })
    }

    /// This source with `bytes` for its kept marches in place of the register's.
    pub fn with_kept_budget(mut self, bytes: usize) -> Self {
        if !self.faults.no_kept_budget() {
            self.shelf.budget = bytes;
        }
        self
    }

    fn start(backend: Arc<dyn FieldBackend>, device: Device, work: u64, faults: Faults) -> Self {
        Self {
            backend,
            device,
            per_poll: work.max(1),
            next: 0,
            jobs: VecDeque::new(),
            done: VecDeque::new(),
            faults,
            shelf: Shelf::new(PAGE_KEPT_MARCH_BYTES.number() as usize, faults),
        }
    }

    /// Marches `work` of the oldest job, then of the next, delivering each job as it finishes.
    fn march(&mut self, mut work: u64) {
        while work > 0 {
            let Some(mut m) = self.jobs.pop_front() else {
                return;
            };
            m.timer.resume();
            let (spent, result) = self.share(&mut m, work);
            let cost = m.timer.cost();
            work = work.saturating_sub(spent.max(1));
            match result {
                Ok(None) => self.jobs.push_front(m),
                Ok(Some(body)) => self.deliver(m.job.id, Ok(body), cost),
                Err(why) => {
                    if let Some(on) = m.on {
                        self.shelf.forget(&on.slot);
                    }
                    self.deliver(m.job.id, Err(why.to_string()), Cost::default());
                }
            }
        }
    }

    /// `m` marched on by `work`: what it spent, and its body once it is done.
    fn share(&mut self, m: &mut Marching, work: u64) -> (u64, Result<Option<Body>, JobError>) {
        let (job, faults) = (&m.job, self.faults);
        let (landing, checker) = asked(job, faults);
        let whole = |shelf: &mut Shelf, backend: &dyn FieldBackend| {
            shelf.count_unkept(job, landing);
            // No body with the flag clear is a failure: kept as unfinished, the job would be marched for ever.
            let body = from_zero_body(backend, job, landing, faults)
                .and_then(|b| b.ok_or_else(|| JobError::Refused(stopped())));
            (work, body.map(Some))
        };
        if faults.no_keep() {
            return whole(&mut self.shelf, self.backend.as_ref());
        }
        if m.on.is_none() {
            let slot = self.shelf.slot(&job.march);
            let mut kept = slot.lock().unwrap_or_else(|p| p.into_inner());
            let made = ready(
                &mut kept,
                self.backend.as_ref(),
                job,
                landing,
                checker,
                faults,
            );
            let before = kept.as_deref().map(Stood::of);
            drop(kept);
            match made {
                Ok(made @ (Ready::There | Ready::Begun)) => {
                    let before = before.expect("a kept march");
                    m.timer.before_ms = self.shelf.taken(&slot, made == Ready::Begun, faults);
                    m.on = Some(On { slot, before });
                }
                Ok(Ready::Unkept) => {
                    self.shelf.forget(&slot);
                    return whole(&mut self.shelf, self.backend.as_ref());
                }
                Err(why) => {
                    self.shelf.forget(&slot);
                    return (0, Err(why));
                }
            }
        }
        let on = m.on.as_ref().expect("the job has begun");
        let mut kept = on.slot.lock().unwrap_or_else(|p| p.into_inner());
        let k = kept.as_mut().expect("a kept march");
        let step = match guarded(faults, || k.step(landing, checker, work, &job.cancel)) {
            Ok(Ok(step)) => step,
            // Don't ask the march from 0 to say why, as a worker does: a page has no pool to march it on, and the
            // reason shown would be the pool's.
            Ok(Err(why)) => return (0, Err(JobError::Refused(why))),
            Err(lost) => return (0, Err(lost)),
        };
        let Some(stored) = step.stored else {
            return (step.work, Ok(None));
        };
        self.shelf.weigh(&on.slot, k.bytes(), m.timer.cost());
        let to = landing.unwrap_or(k.top());
        self.shelf.count_landed(job, k.as_ref(), &on.before, to);
        (step.work, Ok(Some(Body::Stored(stored))))
    }

    fn deliver(&mut self, job: JobId, result: Result<Body, String>, cost: Cost) {
        self.done.push_back(Delivery { job, result, cost });
    }
}

/// The landing and the checker `job`'s march is stepped to. The horizon's own landing is never checkered.
fn asked(job: &Job, faults: Faults) -> (Option<u32>, Option<Checker>) {
    let landing = faults.landing(job.landing);
    (landing, job.checker.filter(|_| landing.is_some()))
}

impl QuadSource for Stepped {
    fn submit(&mut self, request: &Request) -> JobId {
        let id = JobId(self.next);
        self.next += 1;
        self.jobs.push_back(Marching {
            job: Job::new(id, request),
            on: None,
            timer: Timer::default(),
        });
        id
    }

    fn poll(&mut self, budget: usize) -> Vec<Delivery> {
        self.march(self.per_poll);
        take(&mut self.done, budget, self.faults)
    }

    /// A job cancelled part way through a landing leaves its march kept, its bytes and its time counted.
    fn cancel(&mut self, job: JobId) {
        if self.faults.no_cancel() {
            return;
        }
        if let Some(at) = self.jobs.iter().position(|m| m.job.id == job) {
            let mut m = self.jobs.remove(at).expect("the job found");
            if let Some(on) = m.on {
                let (job, faults) = (&m.job, self.faults);
                let (landing, checker) = asked(job, faults);
                job.cancel.set();
                let mut kept = on.slot.lock().unwrap_or_else(|p| p.into_inner());
                let k = kept.as_mut().expect("a kept march");
                // A step with its flag set marches nothing and drops the landing part done. Don't leave that to the
                // next job: the rows it holds are not in the bytes recorded here.
                let dropped = guarded(faults, || {
                    k.step(landing, checker, 1, &job.cancel).map(|_| k.bytes())
                });
                match dropped {
                    Ok(Ok(bytes)) => self.shelf.weigh(&on.slot, bytes, m.timer.cost()),
                    _ => self.shelf.forget(&on.slot),
                }
            }
        }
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
        Some(
            self.jobs
                .iter()
                .map(|m| Cancel::progress(&m.job.cancel))
                .fold((0, 0), |a, p| (a.0 + p.0, a.1 + p.1)),
        )
    }

    fn device(&self) -> Device {
        self.device.clone()
    }

    fn keep(&mut self, wanted: &[QuadKey]) {
        self.shelf.keep(wanted, self.faults);
    }

    fn marched(&mut self) -> MarchCount {
        self.shelf.marched()
    }

    fn checkers(&self) -> bool {
        true
    }
}
