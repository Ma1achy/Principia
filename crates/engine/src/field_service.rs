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
//! **The job** is two passes on one worker thread behind a [`FieldBackend`]: a fixed coarse one ([`Passes::coarse`])
//! and the full one at the target size, in that order, so a picture follows the key at once and sharpens after. It
//! is a stand-in for the tiled refinement that replaces it behind the same trigger: no intermediate passes, nothing
//! adaptive. A target no bigger than the coarse size is one pass.
//!
//! **A newer key cancels the older job**: its [`Cancel`] flag is set before the new job is queued, the backend
//! stops at its next sample, and a frame carries the generation of the key it was computed for, so a frame of an
//! older generation is never delivered, even one that finished as the key changed.
//!
//! The UI thread only ever takes the lock for a few field copies; the work is on the worker, and the backend's own
//! pool.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::compute::ComputeError;
use crate::contract::sim_config::SimConfig;
use crate::field::{Cancel, Field, FieldBackend, Stored};

/// What the service computes in the first pass, given by the front end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Passes {
    /// The coarse pass's size, `[w, h]` samples.
    pub coarse: [usize; 2],
}

/// Which pass a frame is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pass {
    /// The fixed coarse pass.
    Coarse,
    /// The pass at the target size.
    Full,
}

/// What a pass delivers.
#[derive(Clone, Debug)]
pub enum Body {
    /// The field with each sample's stored record.
    Stored(Stored),
    /// The field's outcomes alone, from a backend that keeps no records; `why` is its refusal.
    Outcomes {
        /// The field.
        field: Field,
        /// Why the backend gave no records.
        why: String,
    },
}

/// One delivered pass.
#[derive(Clone, Debug)]
pub struct Frame {
    /// The request this frame answers: the count of keys the service has started a job for.
    pub generation: u64,
    /// The pass.
    pub pass: Pass,
    /// The pass's samples, `[w, h]`.
    pub size: [usize; 2],
    /// The samples.
    pub body: Body,
}

impl Frame {
    /// The frame's field.
    pub fn field(&self) -> &Field {
        match &self.body {
            Body::Stored(s) => &s.field,
            Body::Outcomes { field, .. } => field,
        }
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
    /// A finished frame is delivered whatever key it was computed for: the flag is set, but a backend that ignores it
    /// has its stale result shown.
    NoStaleGuard,
}

/// The faults in a service: none outside a control.
#[derive(Clone, Copy, Debug, Default)]
struct Faults {
    no_trigger: bool,
    no_cancel: bool,
    no_guard: bool,
}

/// The key a job was started for.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    sim: SimConfig,
    size: [usize; 2],
}

/// The one view-changed trigger, shared by every backend's driver (this service's worker thread, and the browser's
/// per-frame march): a job starts where the sim key or the target size differs from the last request's, or on a restart.
#[derive(Default)]
pub struct Trigger {
    last: Option<Key>,
}

impl Trigger {
    /// Whether a request for `sim` at `size` starts a job; the request becomes the last one where it does.
    pub fn fires(&mut self, sim: &SimConfig, size: [usize; 2], restart: bool) -> bool {
        let key = Key {
            sim: sim.clone(),
            size,
        };
        if self.last.as_ref() == Some(&key) && !restart {
            return false;
        }
        self.last = Some(key);
        true
    }

    /// Whether any request has been made.
    pub fn started(&self) -> bool {
        self.last.is_some()
    }
}

struct Job {
    key: Key,
    generation: u64,
    cancel: Cancel,
}

#[derive(Default)]
struct State {
    /// The key last requested.
    trigger: Trigger,
    /// The count of keys superseded or started: a frame of an older one is never delivered.
    generation: u64,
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
    failure: Option<String>,
    shutdown: bool,
}

impl State {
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

/// The field service ([the module](self)).
pub struct FieldService {
    shared: Arc<Shared>,
    worker: Option<std::thread::JoinHandle<()>>,
    faults: Faults,
}

impl FieldService {
    /// A service computing through `backend`, with `passes`.
    pub fn new(backend: Arc<dyn FieldBackend>, passes: Passes) -> Self {
        Self::start(backend, passes, Faults::default())
    }

    /// A service with `fault` in it: a control's.
    #[cfg(feature = "controls")]
    pub fn faulty(backend: Arc<dyn FieldBackend>, passes: Passes, fault: Fault) -> Self {
        let faults = Faults {
            no_trigger: fault == Fault::NoTrigger,
            no_cancel: fault == Fault::NoCancel,
            no_guard: fault == Fault::NoStaleGuard,
        };
        Self::start(backend, passes, faults)
    }

    fn start(backend: Arc<dyn FieldBackend>, passes: Passes, faults: Faults) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::default(),
            changed: Condvar::new(),
        });
        let worker = {
            let shared = Arc::clone(&shared);
            std::thread::Builder::new()
                .name("principia-field".into())
                .spawn(move || work(&shared, backend.as_ref(), passes, faults))
                .expect("the field service's worker thread")
        };
        Self {
            shared,
            worker: Some(worker),
            faults,
        }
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
        if self.faults.no_trigger && st.trigger.started() {
            return false;
        }
        if !st.trigger.fires(sim, size, restart) {
            return false;
        }
        let key = Key {
            sim: sim.clone(),
            size,
        };
        self.supersede(&mut st);
        st.waiting = Some(Job {
            key,
            generation: st.generation,
            cancel: Cancel::new(),
        });
        drop(st);
        self.shared.changed.notify_all();
        true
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
        if self.faults.no_cancel {
            return;
        }
        st.generation += 1;
        st.waiting = None;
        st.frames.clear();
        if let Some(running) = &st.running {
            running.set();
            st.cancelled_at.get_or_insert_with(Instant::now);
        }
    }

    /// The frames delivered since the last call, in order.
    pub fn drain(&self) -> Vec<Frame> {
        self.shared.lock().frames.drain(..).collect()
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

    /// How long the last cancelled job took to stop, from the request that cancelled it to the worker having dropped
    /// it; none before any was cancelled.
    pub fn cancel_latency(&self) -> Option<Duration> {
        self.shared.lock().cancel_latency
    }

    /// Why the last job failed, taken; none where it did not.
    pub fn take_failure(&self) -> Option<String> {
        self.shared.lock().failure.take()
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

/// The passes a job at `size` runs, in order.
pub fn plan(size: [usize; 2], passes: Passes) -> Vec<(Pass, [usize; 2])> {
    let [cw, ch] = passes.coarse;
    if size[0] <= cw && size[1] <= ch {
        vec![(Pass::Full, size)]
    } else {
        vec![(Pass::Coarse, passes.coarse), (Pass::Full, size)]
    }
}

/// The worker: takes the waiting job, runs its passes, until the service is dropped.
fn work(shared: &Shared, backend: &dyn FieldBackend, passes: Passes, faults: Faults) {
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
        run(shared, backend, passes, &job, faults);
        let mut st = shared.lock();
        st.running = None;
        st.cancelled_at = None;
        drop(st);
        shared.changed.notify_all();
    }
}

/// `job`'s passes through `backend`, each frame delivered if its key is still the current one.
fn run(shared: &Shared, backend: &dyn FieldBackend, passes: Passes, job: &Job, faults: Faults) {
    let window = job.key.sim.chart.window;
    for (pass, size) in plan(job.key.size, passes) {
        let body = match backend.stored_until(&job.key.sim, window, size, &job.cancel) {
            Ok(Some(stored)) => Body::Stored(stored),
            Ok(None) => return stopped(shared),
            Err(ComputeError(why)) => match backend.field(&job.key.sim, window, size) {
                Ok(field) => Body::Outcomes { field, why },
                Err(e) => {
                    shared.lock().failure = Some(e.to_string());
                    return;
                }
            },
        };
        let mut st = shared.lock();
        if !faults.no_guard && (job.cancel.is_set() || st.generation != job.generation) {
            drop(st);
            return stopped(shared);
        }
        st.frames.push_back(Frame {
            generation: job.generation,
            pass,
            size,
            body,
        });
        drop(st);
        shared.changed.notify_all();
    }
}

/// The worker has dropped a cancelled job: how long that took.
fn stopped(shared: &Shared) {
    let mut st = shared.lock();
    if let Some(at) = st.cancelled_at.take() {
        st.cancel_latency = Some(at.elapsed());
    }
}
