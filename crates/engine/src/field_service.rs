//! The field service: the one thing the front end asks for a picture. Hand it the sim key and a target size
//! ([`FieldService::request`]); it delivers frames ([`FieldService::drain`]) and can be cancelled
//! ([`FieldService::cancel`]). The front end never decides when to recompute: the service does, from the key.
//!
//! **The trigger** is the key: [`FieldService::request`] starts a job when the `SimConfig` (the sim key, the fields the
//! caching contract's Part 2 says re-integrate) or the target size differs from the last request's, and does nothing
//! otherwise. A render-side change is not in the key, so it never gets here. Don't key it on a view's own state: a
//! pan, a zoom or a tilt reaches the service only as the sim key it produces, so the trigger is the same whatever
//! produces the key.
//!
//! **The job** is one pass on one worker thread behind a [`FieldBackend`]: the field of the key's sim key at its size.
//! The size is the front end's texel resolution `N` (`crate::tile`), never the screen's pixels, and a picture sharpens
//! by asking for a larger `N`; nothing here is progressive or adaptive. The tiled refinement keys its tiles the same
//! way behind the same trigger.
//!
//! **A newer key cancels the older job**: its [`Cancel`] flag is set before the new job is queued, the backend
//! stops at its next sample, and every result ([`Frame`], [`Failure`]) carries the key it was computed for
//! ([`FieldKey`]) and the epoch of the request that started it. A result whose key or epoch is no longer the current
//! one ([`FieldService::is_current`]) is dropped by the service and is never drawn by a front end that asks, even
//! one that finished as the key changed.
//!
//! **Errors are values**: a refusal ([`JobError::Refused`]) or a backend that panics, as a lost device does
//! ([`JobError::Lost`]), comes back as a [`Failure`] from [`FieldService::take_failure`]; the worker survives it and
//! the next key starts a job as usual.
//!
//! The UI thread only ever takes the lock for a few field copies; the work is on the worker, and the backend's own
//! pool.

use std::collections::VecDeque;
use std::fmt;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::contract::quality::DeviceTier;
use crate::contract::sim_config::SimConfig;
use crate::field::{Cancel, Field, FieldBackend, FieldError, Stored};

/// What a job delivers.
#[derive(Clone, Debug)]
pub enum Body {
    /// The field with each sample's stored record.
    Stored(Stored),
    /// The field's outcomes alone, from a backend that keeps no records; `why` is its refusal.
    Outcomes {
        /// The field.
        field: Field,
        /// Why the backend gave no records.
        why: FieldError,
    },
}

/// One delivered field.
#[derive(Clone, Debug)]
pub struct Frame {
    /// The key this frame was computed for.
    pub key: FieldKey,
    /// The epoch of the request that started the job: the count of requests and cancels before it.
    pub epoch: u64,
    /// The samples, `[w, h]`.
    pub size: [usize; 2],
    /// The samples.
    pub body: Body,
}

impl Frame {
    /// The frame's field.
    pub fn field(&self) -> &Field {
        self.body.field()
    }
}

impl Body {
    /// The samples' field, whichever the backend kept.
    pub fn field(&self) -> &Field {
        match self {
            Body::Stored(s) => &s.field,
            Body::Outcomes { field, .. } => field,
        }
    }
}

/// Why a job produced no field.
#[derive(Clone, Debug, PartialEq)]
pub enum JobError {
    /// The backend refused the key: a horizon dispatch rejects, a field it cannot hold. The typed error, which shows as
    /// its own labels and values.
    Refused(FieldError),
    /// The backend panicked, as a lost device does; the message it gave.
    Lost(String),
}

impl fmt::Display for JobError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(why) => why.fmt(f),
            Self::Lost(why) => write!(f, "backend lost · {why}"),
        }
    }
}

impl std::error::Error for JobError {}

/// A job that failed, with the key and epoch it ran for: a failure of an older key is dropped like a frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    /// The key the job ran for.
    pub key: FieldKey,
    /// The epoch of its request.
    pub epoch: u64,
    /// What went wrong.
    pub error: JobError,
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.error.fmt(f)
    }
}

/// A fault a test's control puts in the service, to show the test that guards the property fails without it.
#[cfg(feature = "controls")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// A request after the first never starts a job.
    NoTrigger,
    /// A newer key cancels nothing: the older job runs on and its frames are delivered.
    NoCancel,
    /// Every currency check is gone: a finished frame or failure of an older key is delivered and `is_current` says yes.
    NoStaleGuard,
}

/// The faults in a service: the type is empty without the `controls` feature, so none of it is in the shipped path.
#[derive(Clone, Copy, Debug, Default)]
struct Faults {
    #[cfg(feature = "controls")]
    fault: Option<Fault>,
}

impl Faults {
    #[cfg(feature = "controls")]
    fn no_trigger(self) -> bool {
        self.fault == Some(Fault::NoTrigger)
    }

    #[cfg(not(feature = "controls"))]
    fn no_trigger(self) -> bool {
        false
    }

    #[cfg(feature = "controls")]
    fn no_cancel(self) -> bool {
        self.fault == Some(Fault::NoCancel)
    }

    #[cfg(not(feature = "controls"))]
    fn no_cancel(self) -> bool {
        false
    }

    #[cfg(feature = "controls")]
    fn no_guard(self) -> bool {
        self.fault == Some(Fault::NoStaleGuard)
    }

    #[cfg(not(feature = "controls"))]
    fn no_guard(self) -> bool {
        false
    }
}

/// The key a job is for: the sim key, the target size and the backend that computes it, and nothing a render-side edit
/// reaches. The backend is in the key because a CPU field and a GPU field of one sim key are different fields (f32 on
/// two arithmetics): a switch is a new key, which starts a job, and a frame says which backend made it.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldKey {
    /// The sim key.
    pub sim: SimConfig,
    /// The target size, `[w, h]` samples.
    pub size: [usize; 2],
    /// Where it is computed.
    pub tier: DeviceTier,
}

impl FieldKey {
    /// The key of `sim` at `size` samples on `tier`.
    pub fn new(sim: &SimConfig, size: [usize; 2], tier: DeviceTier) -> Self {
        Self {
            sim: sim.clone(),
            size,
            tier,
        }
    }
}

/// The one view-changed trigger, shared by every backend's driver (this service's worker thread, and the browser's
/// per-frame march): a job starts where the sim key, the target size or the backend differs from the last request's, or
/// on a restart.
#[derive(Default)]
pub struct Trigger {
    last: Option<FieldKey>,
}

impl Trigger {
    /// Whether a request for `key` starts a job; the request becomes the last one where it does.
    pub fn fires(&mut self, key: FieldKey, restart: bool) -> bool {
        if self.last.as_ref() == Some(&key) && !restart {
            return false;
        }
        self.last = Some(key);
        true
    }

    /// Makes the request for `key` the last one without starting a job: its field is already in hand.
    pub fn settle(&mut self, key: FieldKey) {
        self.last = Some(key);
    }

    /// Whether `key` is the last one requested.
    pub fn is_last(&self, key: &FieldKey) -> bool {
        self.last.as_ref() == Some(key)
    }

    /// Whether any request has been made.
    pub fn started(&self) -> bool {
        self.last.is_some()
    }
}

struct Job {
    key: FieldKey,
    epoch: u64,
    cancel: Cancel,
}

#[derive(Default)]
struct State {
    /// The backend new requests ask for, [`FieldService::set_tier`]: read when a request is made and kept in its key,
    /// never when the worker starts it, so a job runs on the backend it was asked for whatever has been set since.
    tier: DeviceTier,
    /// The key last requested.
    trigger: Trigger,
    /// The count of requests started and cancels: a result of an older epoch is never delivered.
    epoch: u64,
    /// The job waiting for the worker: only ever the newest.
    waiting: Option<Job>,
    /// The flag of the job the worker is running.
    running: Option<Cancel>,
    /// When a running job was cancelled, until the worker has stopped it.
    cancelled_at: Option<Instant>,
    /// How long the last cancelled job took to stop.
    cancel_latency: Option<Duration>,
    /// Frames not yet taken, in order.
    frames: VecDeque<Frame>,
    /// Why the last job failed.
    failure: Option<Failure>,
    shutdown: bool,
}

impl State {
    /// Whether a result for `key` of `epoch` is the current one.
    fn current(&self, key: &FieldKey, epoch: u64) -> bool {
        epoch == self.epoch && self.trigger.is_last(key)
    }

    fn busy(&self) -> bool {
        self.waiting.is_some() || self.running.is_some()
    }
}

struct Shared {
    state: Mutex<State>,
    /// Signalled when a job is waiting, a frame is delivered, or the worker has finished a job.
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("the field service's lock")
    }
}

/// The backends of a service: the CPU's, always, and the GPU's where the device can run one.
struct Backends {
    cpu: Arc<dyn FieldBackend>,
    gpu: Option<Arc<dyn FieldBackend>>,
}

impl Backends {
    /// The backend of `tier`; none where the GPU's was not given.
    fn of(&self, tier: DeviceTier) -> Option<&dyn FieldBackend> {
        match tier {
            DeviceTier::Cpu => Some(self.cpu.as_ref()),
            DeviceTier::Gpu => self.gpu.as_deref(),
        }
    }
}

/// The field service ([the module](self)).
pub struct FieldService {
    shared: Arc<Shared>,
    worker: Option<std::thread::JoinHandle<()>>,
    faults: Faults,
    has_gpu: bool,
}

impl FieldService {
    /// A service computing through `backend`, on the CPU tier.
    pub fn new(backend: Arc<dyn FieldBackend>) -> Self {
        Self::start(backend, None, Faults::default())
    }

    /// A service with the CPU's `cpu` and, where the device can run one, the GPU's `gpu`: [`FieldService::set_tier`]
    /// picks the one new requests ask for.
    pub fn with_gpu(cpu: Arc<dyn FieldBackend>, gpu: Arc<dyn FieldBackend>) -> Self {
        Self::start(cpu, Some(gpu), Faults::default())
    }

    /// A service with `fault` in it: a control's.
    #[cfg(feature = "controls")]
    pub fn faulty(backend: Arc<dyn FieldBackend>, fault: Fault) -> Self {
        let faults = Faults { fault: Some(fault) };
        Self::start(backend, None, faults)
    }

    /// [`FieldService::with_gpu`] with `fault` in it: a control's.
    #[cfg(feature = "controls")]
    pub fn faulty_with_gpu(
        cpu: Arc<dyn FieldBackend>,
        gpu: Arc<dyn FieldBackend>,
        fault: Fault,
    ) -> Self {
        Self::start(cpu, Some(gpu), Faults { fault: Some(fault) })
    }

    fn start(
        cpu: Arc<dyn FieldBackend>,
        gpu: Option<Arc<dyn FieldBackend>>,
        faults: Faults,
    ) -> Self {
        let has_gpu = gpu.is_some();
        let backends = Backends { cpu, gpu };
        let shared = Arc::new(Shared {
            state: Mutex::default(),
            changed: Condvar::new(),
        });
        let worker = {
            let shared = Arc::clone(&shared);
            std::thread::Builder::new()
                .name("principia-field".into())
                .spawn(move || work(&shared, &backends, faults))
                .expect("the field service's worker thread")
        };
        Self {
            shared,
            worker: Some(worker),
            faults,
            has_gpu,
        }
    }

    /// Whether the service has a GPU backend to ask.
    pub fn has_gpu(&self) -> bool {
        self.has_gpu
    }

    /// The backend new requests ask for.
    pub fn tier(&self) -> DeviceTier {
        self.shared.lock().tier
    }

    /// Makes `tier` the backend new requests ask for. Nothing starts here: the next request carries the new key, and a
    /// key that differs by its backend starts a job like any other. Refused (`false`, nothing changed) for the GPU's
    /// where the service has none.
    pub fn set_tier(&self, tier: DeviceTier) -> bool {
        if tier == DeviceTier::Gpu && !self.has_gpu {
            return false;
        }
        self.shared.lock().tier = tier;
        true
    }

    /// Asks for the field of `sim` at `size` samples: a job starts, the older one cancelled, where the key differs
    /// from the last request's; nothing happens where it is the same. Whether a job started. Never blocks.
    pub fn request(&self, sim: &SimConfig, size: [usize; 2]) -> bool {
        self.ask(sim, size, false)
    }

    /// [`FieldService::request`] where the key is the last one's too: the job starts afresh, as a Recompute asks.
    pub fn restart(&self, sim: &SimConfig, size: [usize; 2]) {
        self.ask(sim, size, true);
    }

    fn ask(&self, sim: &SimConfig, size: [usize; 2], restart: bool) -> bool {
        let mut st = self.shared.lock();
        if self.faults.no_trigger() && st.trigger.started() {
            return false;
        }
        let key = FieldKey::new(sim, size, st.tier);
        if !st.trigger.fires(key.clone(), restart) {
            return false;
        }
        self.supersede(&mut st);
        let cancel = Cancel::new();
        cancel.expect((size[0] * size[1]) as u64);
        st.waiting = Some(Job {
            key,
            epoch: st.epoch,
            cancel,
        });
        drop(st);
        self.shared.changed.notify_all();
        true
    }

    /// Makes `sim` at `size` the key as it stands with no job: the front end has its field already (a cached tile), so
    /// the job in hand for an older key is cancelled and its frames dropped, and the same key asked again starts
    /// nothing while the older key asked again starts a job. Don't use [`FieldService::cancel`] for this: it leaves the
    /// older key the last one, which then never recomputes.
    pub fn settle(&self, sim: &SimConfig, size: [usize; 2]) {
        let mut st = self.shared.lock();
        let key = FieldKey::new(sim, size, st.tier);
        st.trigger.settle(key);
        self.supersede(&mut st);
        drop(st);
        self.shared.changed.notify_all();
    }

    /// Stops the work in hand and drops the frames not taken. The key stays the last one's: the same key asked again,
    /// as the front end does every frame, starts nothing; a new key or a [`FieldService::restart`] does.
    pub fn cancel(&self) {
        let mut st = self.shared.lock();
        self.supersede(&mut st);
        drop(st);
        self.shared.changed.notify_all();
    }

    /// Makes the running job's flag set and forgets the waiting job and the frames not taken, so nothing of an older
    /// key is shown. The generation moves on: a frame the worker finishes after this is dropped.
    fn supersede(&self, st: &mut State) {
        if self.faults.no_cancel() {
            return;
        }
        st.epoch += 1;
        st.waiting = None;
        st.frames.clear();
        if let Some(running) = &st.running {
            running.set();
            st.cancelled_at.get_or_insert_with(Instant::now);
        }
    }

    /// The frames delivered since the last call, in order; a frame that is no longer current is left out.
    pub fn drain(&self) -> Vec<Frame> {
        let mut st = self.shared.lock();
        let frames: Vec<Frame> = st.frames.drain(..).collect();
        frames
            .into_iter()
            .filter(|f| self.faults.no_guard() || st.current(&f.key, f.epoch))
            .collect()
    }

    /// Whether `frame` answers the current request: a front end that took it before a newer key came checks again
    /// before drawing it.
    pub fn is_current(&self, frame: &Frame) -> bool {
        self.faults.no_guard() || self.shared.lock().current(&frame.key, frame.epoch)
    }

    /// Waits up to `timeout` for the next frame, the oldest not taken: the tests'.
    pub fn wait_frame(&self, timeout: Duration) -> Option<Frame> {
        let mut st = self.shared.lock();
        let end = Instant::now() + timeout;
        loop {
            if let Some(f) = st.frames.pop_front() {
                return Some(f);
            }
            let left = end.checked_duration_since(Instant::now())?;
            st = self
                .shared
                .changed
                .wait_timeout(st, left)
                .expect("the field service's lock")
                .0;
        }
    }

    /// Whether a job is waiting or running, so the front end keeps drawing until its frames are in.
    pub fn busy(&self) -> bool {
        self.shared.lock().busy()
    }

    /// Waits up to `timeout` for the service to have no job; whether it has none: the tests'.
    pub fn wait_idle(&self, timeout: Duration) -> bool {
        let mut st = self.shared.lock();
        let end = Instant::now() + timeout;
        while st.busy() {
            let Some(left) = end.checked_duration_since(Instant::now()) else {
                return false;
            };
            st = self
                .shared
                .changed
                .wait_timeout(st, left)
                .expect("the field service's lock")
                .0;
        }
        true
    }

    /// The samples done and the samples to march, `(done, total)`, of the job running or waiting; none where there is
    /// none. A backend that ticks its samples ([`Cancel::tick`]) moves it sample by sample, else it jumps to the end.
    pub fn progress(&self) -> Option<(u64, u64)> {
        let st = self.shared.lock();
        st.running
            .as_ref()
            .or(st.waiting.as_ref().map(|job| &job.cancel))
            .map(Cancel::progress)
    }

    /// How long the last cancelled job took to stop, from the request that cancelled it to the worker having dropped
    /// it; none before any was cancelled.
    pub fn cancel_latency(&self) -> Option<Duration> {
        self.shared.lock().cancel_latency
    }

    /// Why the last job failed, taken; none where it did not, or where the key has moved on since.
    pub fn take_failure(&self) -> Option<Failure> {
        let mut st = self.shared.lock();
        let failure = st.failure.take()?;
        (self.faults.no_guard() || st.current(&failure.key, failure.epoch)).then_some(failure)
    }
}

impl Drop for FieldService {
    fn drop(&mut self) {
        {
            let mut st = self.shared.lock();
            st.shutdown = true;
            if let Some(running) = &st.running {
                running.set();
            }
        }
        self.shared.changed.notify_all();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// The worker: takes the waiting job and runs it, until the service is dropped.
fn work(shared: &Shared, backends: &Backends, faults: Faults) {
    loop {
        let job = {
            let mut st = shared.lock();
            loop {
                if st.shutdown {
                    return;
                }
                if let Some(job) = st.waiting.take() {
                    st.running = Some(job.cancel.clone());
                    break job;
                }
                st = shared.changed.wait(st).expect("the field service's lock");
            }
        };
        run(shared, backends, &job, faults);
        let mut st = shared.lock();
        st.running = None;
        st.cancelled_at = None;
        drop(st);
        shared.changed.notify_all();
    }
}

/// `backend` called under a guard, so a panic in it is a [`JobError::Lost`] and not the worker's death. Don't call
/// the backend outside this: a dead worker leaves every later request waiting for a job that never runs.
fn guarded<T>(call: impl FnOnce() -> T) -> Result<T, JobError> {
    catch_unwind(AssertUnwindSafe(call)).map_err(|payload| {
        let why = payload
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "the backend panicked".to_owned());
        JobError::Lost(why)
    })
}

/// `job`'s field through `backend`: its body, `None` where it was cancelled.
fn job_body(
    backend: &dyn FieldBackend,
    key: &FieldKey,
    cancel: &Cancel,
) -> Result<Option<Body>, JobError> {
    let size = key.size;
    match guarded(|| backend.stored_until(&key.sim, size, cancel))? {
        Ok(Some(stored)) => Ok(Some(Body::Stored(stored))),
        Ok(None) => Ok(None),
        Err(why) => match guarded(|| backend.field(&key.sim, size))? {
            Ok(field) => Ok(Some(Body::Outcomes { field, why })),
            Err(e) => Err(JobError::Refused(e)),
        },
    }
}

/// `job` through `backend`, its result delivered if its key and epoch are still the current ones.
fn run(shared: &Shared, backends: &Backends, job: &Job, faults: Faults) {
    let body = match backends.of(job.key.tier).map_or_else(
        || {
            Err(JobError::Refused(FieldError::Pipeline(
                "no GPU backend on this device".to_owned(),
            )))
        },
        |backend| job_body(backend, &job.key, &job.cancel),
    ) {
        Ok(Some(body)) => body,
        Ok(None) => return stopped(shared),
        Err(error) => {
            let mut st = shared.lock();
            if faults.no_guard() || st.current(&job.key, job.epoch) {
                st.failure = Some(Failure {
                    key: job.key.clone(),
                    epoch: job.epoch,
                    error,
                });
                return;
            }
            drop(st);
            return stopped(shared);
        }
    };
    let mut st = shared.lock();
    if !faults.no_guard() && (job.cancel.is_set() || !st.current(&job.key, job.epoch)) {
        drop(st);
        return stopped(shared);
    }
    st.frames.push_back(Frame {
        key: job.key.clone(),
        epoch: job.epoch,
        size: job.key.size,
        body,
    });
    // Whole at the march's own total: it counts every copy, not only the pixels.
    job.cancel.finished(job.cancel.progress().1);
    drop(st);
    shared.changed.notify_all();
}

/// The worker has dropped a cancelled job: how long that took.
fn stopped(shared: &Shared) {
    let mut st = shared.lock();
    if let Some(at) = st.cancelled_at.take() {
        st.cancel_latency = Some(at.elapsed());
    }
}

#[cfg(test)]
mod tests;
