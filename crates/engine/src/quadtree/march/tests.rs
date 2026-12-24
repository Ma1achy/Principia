//! The real march as a quad source: jobs in flight, delivered by their own id, a cancelled one never delivered.
//! Pass criteria, written before the runs:
//!
//! - A delivery is the backend's own result for the request of its job, bit for bit: the body of each job over the
//!   `Cpu` backend equals `Cpu::stored` at the request's sim key and size, for the threaded source and the stepped one
//!   alike, and the two agree. Control: a backend that changes one outcome, whose delivery differs.
//! - Jobs march concurrently up to the worker count: with a gate shut, `workers` jobs are in the backend at once and no
//!   more, and once it opens every job is delivered under the id it was submitted with, whatever the order they
//!   finish. Control: one worker, so only one job is ever in the backend.
//! - A cancel of one of several jobs stops that job (its flag is set, the backend sees it), delivers nothing for it,
//!   and delivers the others, each its own. Control: a source whose cancel does nothing delivers the cancelled job.
//! - A job whose march ignores its flag and finishes after its cancel is never delivered; nor is one that had finished
//!   and not been polled when it was cancelled. Controls: the worker's re-check removed; a cancel that does nothing.
//! - A refused quad and a backend that panics each come back as that job's `Err`, the refusal as its typed text and the
//!   panic as `Lost`, and the worker marches the next job. Controls: a backend that refuses and panics nothing.
//! - On the real CPU backend a cancel stops a marching job within `STOP_WITHIN`. Control: a source that cancels
//!   nothing, whose job is never seen to stop.
//! - A poll delivers at most its budget and holds the rest for the next poll; every job is delivered once. Control: a
//!   source that ignores the budget.
//! - The stepped source marches its jobs only as it is polled, its work a poll, and reports the samples
//!   done and to do summed over its jobs, none when idle. Control: a total of another size.
//! - The threaded source reports a job busy until it is polled, and its samples summed over the jobs held.
//!   Control: a total of another size.
//! - A job of supersampling copy `k` delivers plane `k` of the CPU's supersampled field at the request's sim key and
//!   size, bit for bit, every record and outcome, for `k` = 0 to 3 and for the threaded source and the stepped one
//!   alike; and copies 1 to 3 differ from copy 0 somewhere (the offsets reach the march). Control: a backend that
//!   marches the centres for every copy.
//! - A backend that marches no copy but the centre refuses copy 1 as that job's `Err`, never copy 0's picture under
//!   copy 1's key. Control: a backend that serves the centres for every copy is delivered as copy 1.
//! - A quad's cost is its job's time and, before it, all of the time its kept march had taken from `t = 0`, equal bit for
//!   bit to the last delivery's. Control: a source that keeps no march.
//! - A stepped job's cost is the time of every poll it took: at least 8 times the least of its polls, one sample each
//!   of 16, and at most their sum. Control: the least poll's time.
//! - **`keep_a_walk_on_the_calling_thread_is_the_march_from_zeros`.** [`WALK`] through [`Stepped`]: every job delivered is
//!   its backend's march from 0 at its landing, byte for byte, and each goes on or begins again as the walk says, whatever
//!   the share; at a checkered landing its off phase is the march from 0's at the landing before. Controls: a kept march
//!   that drops what it carries between landings; one that skips a texel where a share ends.
//! - **`keep_a_cut_landing_leaves_no_rows_uncounted`.** A quad of 32 × 32 on the calling thread, landing 1 cut part way,
//!   then reached, then landings 2 to 11 each cut part way, through [`Stepped`] and through the kept march alone (whose
//!   last landing alone is cancelled, each before it replaced by the next): after the first cut and after the last, the
//!   bytes held on this thread's heap are at most 2% above the bytes reported. Landing 11, cut and asked again, is then
//!   the march from 0's, byte for byte. Controls: a kept march that leaves the rows, through each.
//! - **`keep_a_source_counts_each_intervals_steps`.** A jump from landing 1 to 9 cut in each of its two goes and asked
//!   again, on the calling thread, and a jump alone on a worker: the steps delivered are the totals at 9 less those at 8,
//!   one march is kept, and its bytes are the uncounted march's and the counter's once. Control: a source whose marches
//!   are not counted.
//! - **`a_stepped_march_that_stops_unasked_is_an_error`.** A backend that gives no body with its flag clear, from 0 and
//!   from a kept march: the job is that job's `Err` within 4 polls. Control: a backend that gives its body.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

#[cfg(feature = "controls")]
use super::Fault;
use super::{Stepped, Threaded};
use crate::checkerboard::Checker;
use crate::contract::sim_config::{Horizon, SimConfig, Window};
use crate::contract::tests::profile_v1::held_bytes;
use crate::field::interval_steps::Counted;
use crate::field::{Cancel, Cpu, Field, FieldBackend, FieldError, Stored};
use crate::field::{CpuKept, Kept};
use crate::field_service::Body;
use crate::first_slice::Quad as SliceQuad;
use crate::quadtree::cache::{Cost, QuadKey, Source};
use crate::quadtree::device::Device;
use crate::quadtree::gpu::{OnCpu, SurveyField};
use crate::quadtree::planner::{Delivery, JobId, QuadSource, Request};
use crate::quadtree::{Quad, QuadAddress};
use kernel::chart::Latent;

/// The tests run one at a time: they share the CPU backend's worker pool, and a job queued behind another test's
/// samples would be timed as slow to stop.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// How long a test waits for a delivery the source owes it.
const WAIT: Duration = Duration::from_secs(120);

/// How long a test waits for something that must already be happening.
const SOON: Duration = Duration::from_secs(3);

/// How long after the cancel that stopped it a marching job on the CPU backend may take to stop.
const STOP_WITHIN: Duration = Duration::from_secs(1);

/// The horizon the real CPU backend is timed at.
const MEASURED_HORIZON: f64 = 10.0;

/// A small quad's texels across, and a heavy one's.
const SMALL: usize = 4;
const HEAVY: usize = 32;

/// The zero view at `horizon`.
fn view(horizon: f64) -> SimConfig {
    let e = |k: usize| core::array::from_fn(|i| if i == k { 1.0f32 } else { 0.0 });
    let quad = SliceQuad {
        chart: Latent {
            z0: [0.0; 8],
            q1: e(0),
            q2: e(1),
        },
        window: Window::SQUARE,
        size: [1, 1],
    };
    SimConfig {
        horizon: Horizon::at(horizon),
        ..quad.sim_key()
    }
}

/// The request for the quad at column `i` of level 1, `n` texels, under the view at `horizon`.
fn request_at(horizon: f64, i: i32, n: usize) -> Request {
    let anchor = view(horizon);
    let quad = Quad {
        address: QuadAddress { level: 1, i, j: 0 },
        n,
    };
    Request {
        quad,
        sim: quad.sim(&anchor),
        key: QuadKey::from(&anchor, &quad, Source::cpu()),
        checker: None,
    }
}

fn request(i: i32) -> Request {
    request_at(4.0, i, SMALL)
}

/// The backend's own result for `request`.
fn direct(request: &Request) -> Stored {
    Cpu.stored(&request.sim, request.quad.size())
        .expect("a stored field")
}

fn stored(body: &Body) -> &Stored {
    match body {
        Body::Stored(s) => s,
        Body::Outcomes { .. } => panic!("the CPU backend keeps records"),
    }
}

/// `s` without its interval steps, which a march from 0 does not count (`tests/interval_steps.rs` holds them).
fn uncounted(s: &Stored) -> Stored {
    Stored {
        steps: None,
        echo: None,
        ..s.clone()
    }
}

/// Polls until `n` deliveries are in hand, whatever order they come in.
fn collect(source: &mut dyn QuadSource, n: usize) -> Vec<Delivery> {
    let end = Instant::now() + WAIT;
    let mut out = Vec::new();
    while out.len() < n {
        assert!(
            Instant::now() < end,
            "only {} of {n} jobs were delivered",
            out.len()
        );
        out.extend(source.poll(8));
        std::thread::sleep(Duration::from_millis(1));
    }
    out
}

/// Polls for a while and says what was delivered: for what must never come.
fn nothing_more(source: &mut dyn QuadSource) -> Vec<Delivery> {
    let mut out = Vec::new();
    for _ in 0..50 {
        out.extend(source.poll(8));
        std::thread::sleep(Duration::from_millis(2));
    }
    out
}

/// The delivery of `job`, if it came.
fn of(deliveries: &[Delivery], job: JobId) -> Option<&Delivery> {
    deliveries.iter().find(|d| d.job == job)
}

/// Waits until `held` is true, for something that must already be happening.
fn wait_for(what: &str, held: impl Fn() -> bool) {
    wait_within(SOON, what, held);
}

/// Waits until `held` is true, for jobs the source owes: their marching takes real time, and a loaded CI shard can
/// stretch it well past `SOON`.
fn wait_within(within: Duration, what: &str, held: impl Fn() -> bool) {
    let end = Instant::now() + within;
    while !held() {
        assert!(Instant::now() < end, "{what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Counts what enters the backend, and holds a job at a gate while it is shut.
struct Gated {
    gate: Mutex<bool>,
    open: Condvar,
    entered: AtomicUsize,
    /// The jobs in the backend now, and the most there have been at once.
    active: AtomicUsize,
    peak: AtomicUsize,
    /// The jobs that saw their flag and stopped.
    stopped: AtomicUsize,
    /// The jobs that ran to the end.
    finished: AtomicUsize,
    /// Whether the backend never reads its flag, as a march that cannot be interrupted does not.
    oblivious: bool,
}

impl Gated {
    fn new(held: bool, oblivious: bool) -> Arc<Self> {
        Arc::new(Self {
            gate: Mutex::new(!held),
            open: Condvar::new(),
            entered: AtomicUsize::new(0),
            active: AtomicUsize::new(0),
            peak: AtomicUsize::new(0),
            stopped: AtomicUsize::new(0),
            finished: AtomicUsize::new(0),
            oblivious,
        })
    }

    fn release(&self) {
        *self.gate.lock().unwrap() = true;
        self.open.notify_all();
    }

    fn entered(&self) -> usize {
        self.entered.load(Ordering::SeqCst)
    }

    fn stopped(&self) -> usize {
        self.stopped.load(Ordering::SeqCst)
    }

    /// Waits until `n` jobs have entered the backend.
    fn wait_entered(&self, n: usize) {
        wait_for("too few jobs entered the backend", || self.entered() >= n);
    }
}

impl FieldBackend for Gated {
    fn field(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Field, FieldError> {
        Cpu.field(sim, size)
    }

    fn stored(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Stored, FieldError> {
        Cpu.stored(sim, size)
    }

    /// A job that finds the gate shut waits for it to open or for its flag, as a march checks its flag.
    fn stored_until(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        self.entered.fetch_add(1, Ordering::SeqCst);
        let now = self.active.fetch_add(1, Ordering::SeqCst) + 1;
        self.peak.fetch_max(now, Ordering::SeqCst);
        let mut open = self.gate.lock().unwrap();
        while !*open {
            if cancel.is_set() && !self.oblivious {
                self.stopped.fetch_add(1, Ordering::SeqCst);
                self.active.fetch_sub(1, Ordering::SeqCst);
                return Ok(None);
            }
            open = self
                .open
                .wait_timeout(open, Duration::from_millis(1))
                .unwrap()
                .0;
        }
        drop(open);
        let out = if self.oblivious {
            Cpu.stored(sim, size).map(Some)
        } else {
            Cpu.stored_until(sim, size, cancel)
        };
        self.finished.fetch_add(1, Ordering::SeqCst);
        self.active.fetch_sub(1, Ordering::SeqCst);
        out
    }
}

/// A backend that changes one outcome of what it computes.
#[cfg(feature = "controls")]
struct Tweaked;

#[cfg(feature = "controls")]
impl FieldBackend for Tweaked {
    fn field(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Field, FieldError> {
        Cpu.field(sim, size)
    }

    fn stored(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Stored, FieldError> {
        let mut s = Cpu.stored(sim, size)?;
        s.field.outcomes[0].state ^= 1;
        Ok(s)
    }
}

// ---- A delivery is the backend's own result, bit for bit. ---------------------------------------------------------

/// Each of three jobs, over `backend` and over the stepped march, is `Cpu`'s result for its own request.
fn check_bits(backend: Arc<dyn FieldBackend>) {
    let _one = serial();
    let requests = [request(0), request(1), request_at(5.0, 0, 6)];
    let mut threaded = Threaded::new(backend);
    let mut stepped = Stepped::new(7);
    for source in [&mut threaded as &mut dyn QuadSource, &mut stepped] {
        let jobs: Vec<JobId> = requests.iter().map(|r| source.submit(r)).collect();
        let got = collect(source, jobs.len());
        for (job, request) in jobs.iter().zip(&requests) {
            let delivery = of(&got, *job).expect("a job was not delivered");
            let body = delivery.result.as_ref().expect("the job failed");
            assert_eq!(
                uncounted(stored(body)),
                direct(request),
                "a delivery differs from the backend's own result"
            );
        }
    }
}

#[test]
fn a_delivery_is_the_backends_result_bit_for_bit() {
    check_bits(Arc::new(Cpu));
}

validation::negative_control!(
    a_delivery_is_the_backends_result_bit_for_bit,
    "a backend that changes one outcome gives a delivery that is not the direct result",
    expected = "a delivery differs from the backend's own result",
    {
        check_bits(Arc::new(Tweaked));
    }
);

// ---- Jobs march concurrently, each delivered under its own id. ----------------------------------------------------

/// With the gate shut, `expect` of four jobs are in the backend at once and no more; opened, every job is delivered
/// under its own id.
fn check_concurrent(workers: usize, expect: usize) {
    let _one = serial();
    let gated = Gated::new(true, false);
    let mut source = Threaded::with_workers(gated.clone(), workers);
    let requests: Vec<Request> = (0..4)
        .map(|i| request_at(4.0 + f64::from(i), 0, SMALL))
        .collect();
    let jobs: Vec<JobId> = requests.iter().map(|r| source.submit(r)).collect();
    gated.wait_entered(expect);
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(gated.entered(), expect, "jobs entered beyond the limit");
    assert_eq!(
        gated.peak.load(Ordering::SeqCst),
        expect,
        "the jobs did not march at once"
    );
    gated.release();
    let got = collect(&mut source, jobs.len());
    assert_eq!(got.len(), jobs.len(), "a job was delivered twice");
    for (job, request) in jobs.iter().zip(&requests) {
        let body = of(&got, *job)
            .expect("a job was not delivered")
            .result
            .as_ref()
            .expect("the job failed");
        assert_eq!(stored(body), &direct(request), "a job under another's id");
    }
}

#[test]
fn jobs_march_at_once_up_to_the_workers_and_each_is_delivered_by_its_own_id() {
    check_concurrent(3, 3);
}

validation::negative_control!(
    jobs_march_at_once_up_to_the_workers_and_each_is_delivered_by_its_own_id,
    "one worker marches one job at a time, not three",
    expected = "too few jobs entered the backend",
    {
        check_concurrent(1, 3);
    }
);

// ---- A cancel of one job delivers the others. ---------------------------------------------------------------------

/// Three jobs march at once; the middle one is cancelled while it is held at the gate. Its flag is seen, and the
/// others are delivered, each its own.
fn check_cancel_one(source: &mut dyn QuadSource, gated: &Gated) {
    let requests = [request(0), request(1), request_at(5.0, 0, SMALL)];
    let jobs: Vec<JobId> = requests.iter().map(|r| source.submit(r)).collect();
    gated.wait_entered(3);
    source.cancel(jobs[1]);
    wait_for("the cancelled job was never stopped", || {
        gated.stopped() == 1
    });
    gated.release();
    let got = collect(source, 2);
    assert!(of(&got, jobs[1]).is_none(), "a cancelled job was delivered");
    for k in [0, 2] {
        let body = of(&got, jobs[k])
            .expect("a job the cancel did not name was lost")
            .result
            .as_ref()
            .expect("the job failed");
        assert_eq!(stored(body), &direct(&requests[k]));
    }
    assert!(
        nothing_more(source).is_empty(),
        "a cancelled job was delivered"
    );
}

#[test]
fn a_cancel_stops_one_job_and_delivers_the_others() {
    let _one = serial();
    let gated = Gated::new(true, false);
    let mut source = Threaded::with_workers(gated.clone(), 3);
    check_cancel_one(&mut source, &gated);
}

#[cfg(feature = "controls")]
validation::negative_control!(
    a_cancel_stops_one_job_and_delivers_the_others,
    "a source whose cancel does nothing never stops the job",
    expected = "the cancelled job was never stopped",
    {
        let _one = serial();
        let gated = Gated::new(true, false);
        let mut source = Threaded::faulty(gated.clone(), 3, Fault::NoCancel);
        check_cancel_one(&mut source, &gated);
    }
);

/// The stepped march: a job cancelled after some of its samples is never delivered, the others are.
fn check_stepped_cancel(mut source: Stepped) {
    let requests = [
        request_at(4.0, 0, 8),
        request_at(4.0, 1, 8),
        request_at(5.0, 0, 8),
    ];
    let jobs: Vec<JobId> = requests.iter().map(|r| source.submit(r)).collect();
    assert!(source.poll(8).is_empty(), "a job finished in a share of it");
    source.cancel(jobs[0]);
    let got = collect(&mut source, 2);
    assert!(of(&got, jobs[0]).is_none(), "a cancelled job was delivered");
    for k in [1, 2] {
        let body = of(&got, jobs[k])
            .expect("a job the cancel did not name was lost")
            .result
            .as_ref()
            .expect("the job failed");
        assert_eq!(uncounted(stored(body)), direct(&requests[k]));
    }
    assert!(!source.busy(), "a job is left");
}

#[test]
fn a_stepped_cancel_drops_one_job_and_delivers_the_others() {
    let _one = serial();
    check_stepped_cancel(Stepped::new(9));
}

#[cfg(feature = "controls")]
validation::negative_control!(
    a_stepped_cancel_drops_one_job_and_delivers_the_others,
    "a source whose cancel does nothing delivers the cancelled job",
    expected = "a cancelled job was delivered",
    {
        let _one = serial();
        check_stepped_cancel(Stepped::faulty(Arc::new(Cpu), 9, Fault::NoCancel));
    }
);

// ---- A job that finished after, or before, its cancel is never delivered. -----------------------------------------

/// A march that ignores its flag finishes after the cancel; one worker, so a job submitted after it is delivered only
/// once the first has been handed over or dropped. The first is never delivered.
fn check_finished_after_cancel(source: &mut dyn QuadSource, gated: &Gated) {
    let first = source.submit(&request(0));
    gated.wait_entered(1);
    source.cancel(first);
    gated.release();
    let second = source.submit(&request(1));
    let mut got = Vec::new();
    while of(&got, second).is_none() {
        got.extend(collect(source, 1));
    }
    assert!(
        of(&got, first).is_none(),
        "a job finished after its cancel was delivered"
    );
    assert!(
        nothing_more(source).is_empty(),
        "a job finished after its cancel was delivered"
    );
}

#[test]
fn a_job_finished_after_its_cancel_is_never_delivered() {
    let _one = serial();
    let gated = Gated::new(true, true);
    let mut source = Threaded::with_workers(gated.clone(), 1);
    check_finished_after_cancel(&mut source, &gated);
}

#[cfg(feature = "controls")]
validation::negative_control!(
    a_job_finished_after_its_cancel_is_never_delivered,
    "with the worker's re-check removed the finished job of a cancel is delivered",
    expected = "a job finished after its cancel was delivered",
    {
        let _one = serial();
        let gated = Gated::new(true, true);
        let mut source = Threaded::faulty(gated.clone(), 1, Fault::NoStaleGuard);
        check_finished_after_cancel(&mut source, &gated);
    }
);

/// A job that has finished and not been polled, then cancelled, is not delivered.
fn check_finished_before_poll(source: &mut dyn QuadSource) {
    let job = source.submit(&request(0));
    wait_within(WAIT, "the job never finished", || {
        source.progress().is_some_and(|(done, total)| done == total)
    });
    // `progress` is `(n, n)` once the result is queued, under the lock the cancel takes.
    std::thread::sleep(Duration::from_millis(50));
    source.cancel(job);
    assert!(
        nothing_more(source).is_empty(),
        "a finished job was delivered after its cancel"
    );
}

#[test]
fn a_finished_job_cancelled_before_its_poll_is_never_delivered() {
    let _one = serial();
    check_finished_before_poll(&mut Threaded::with_workers(Arc::new(Cpu), 1));
}

#[cfg(feature = "controls")]
validation::negative_control!(
    a_finished_job_cancelled_before_its_poll_is_never_delivered,
    "a cancel that does nothing leaves the finished job to be polled",
    expected = "a finished job was delivered after its cancel",
    {
        let _one = serial();
        check_finished_before_poll(&mut Threaded::faulty(Arc::new(Cpu), 1, Fault::NoCancel));
    }
);

// ---- Errors are values: per job, typed, and the worker lives on. --------------------------------------------------

/// A backend that refuses at one horizon and panics at another, as a lost device does, and computes at any other.
struct Fails;

impl Fails {
    const REFUSED: f64 = 7.0;
    const LOST: f64 = 9.0;
}

impl FieldBackend for Fails {
    fn field(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Field, FieldError> {
        if sim.horizon.t == Self::REFUSED {
            return Err(FieldError::Shape("the key is refused".into()));
        }
        Cpu.field(sim, size)
    }

    fn stored(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Stored, FieldError> {
        Cpu.stored(sim, size)
    }

    fn stored_until(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        assert!(sim.horizon.t != Self::LOST, "the device was lost");
        if sim.horizon.t == Self::REFUSED {
            return Err(FieldError::Shape("the key is refused".into()));
        }
        Cpu.stored_until(sim, size, cancel)
    }
}

/// A job at `horizon` fails as `fail` says, and the job after it on the same one worker is the backend's result.
fn check_failure(horizon: f64, fail: &str) {
    let _one = serial();
    let mut source = Threaded::with_workers(Arc::new(Fails), 1);
    let bad = source.submit(&request_at(horizon, 0, SMALL));
    let ok_request = request(1);
    let ok = source.submit(&ok_request);
    let got = collect(&mut source, 2);
    let why = of(&got, bad)
        .expect("the failed job delivered nothing")
        .result
        .as_ref()
        .expect_err("no failure for the failing job");
    assert!(why.contains(fail), "the failure is `{why}`, not `{fail}`");
    let body = of(&got, ok)
        .expect("the worker died with the failed job")
        .result
        .as_ref()
        .expect("the next job failed");
    assert_eq!(stored(body), &direct(&ok_request));
}

#[test]
fn a_refused_quad_is_that_jobs_typed_error_and_the_worker_lives_on() {
    // A refusal is the backend's typed text, shown as the stored march's refusal then the field's.
    check_failure(Fails::REFUSED, "the key is refused");
}

validation::negative_control!(
    a_refused_quad_is_that_jobs_typed_error_and_the_worker_lives_on,
    "a backend that refuses nothing gives no failure",
    expected = "no failure for the failing job",
    {
        check_failure(8.0, "the key is refused");
    }
);

#[test]
fn a_panicking_backend_is_lost_for_that_job_and_the_worker_lives_on() {
    check_failure(Fails::LOST, "backend lost · the device was lost");
}

validation::negative_control!(
    a_panicking_backend_is_lost_for_that_job_and_the_worker_lives_on,
    "a backend that does not panic gives no failure",
    expected = "no failure for the failing job",
    {
        check_failure(8.0, "backend lost");
    }
);

/// A quad the stepped march cannot take is that job's error, and the next job is marched.
fn check_stepped_failure(horizon: f64) {
    let mut source = Stepped::new(1000);
    let mut bad = request_at(4.0, 0, SMALL);
    bad.sim.horizon.t = horizon;
    let bad = source.submit(&bad);
    let ok_request = request(1);
    let ok = source.submit(&ok_request);
    let got = collect(&mut source, 2);
    got.iter()
        .find(|d| d.job == bad)
        .expect("the failed job delivered nothing")
        .result
        .as_ref()
        .expect_err("no failure for the failing job");
    let body = of(&got, ok)
        .expect("the failed job held up the next")
        .result
        .as_ref()
        .expect("the next job failed");
    assert_eq!(uncounted(stored(body)), direct(&ok_request));
}

#[test]
fn a_quad_the_stepped_march_refuses_is_that_jobs_error() {
    check_stepped_failure(f64::NAN);
}

validation::negative_control!(
    a_quad_the_stepped_march_refuses_is_that_jobs_error,
    "a horizon the march takes gives no failure",
    expected = "no failure for the failing job",
    {
        check_stepped_failure(4.0);
    }
);

// ---- A cancel stops a marching job promptly. ----------------------------------------------------------------------

/// Notes when a job that saw its flag gave up.
struct Timed {
    stopped_at: Mutex<Option<Instant>>,
}

impl FieldBackend for Timed {
    fn field(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Field, FieldError> {
        Cpu.field(sim, size)
    }

    fn stored(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Stored, FieldError> {
        Cpu.stored(sim, size)
    }

    fn stored_until(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        let out = Cpu.stored_until(sim, size, cancel)?;
        if out.is_none() {
            *self.stopped_at.lock().unwrap() = Some(Instant::now());
        }
        Ok(out)
    }
}

/// How long the heavy job is left to start marching before it is cancelled.
const MARCHING_AFTER: Duration = Duration::from_millis(50);

/// A heavy job on the one worker is cancelled while it marches; the small job after it is delivered, and the heavy one
/// is seen to have stopped within `STOP_WITHIN` of the cancel.
fn check_prompt_stop(faulty: bool) {
    let _one = serial();
    let timed = Arc::new(Timed {
        stopped_at: Mutex::new(None),
    });
    let mut source = if faulty {
        #[cfg(feature = "controls")]
        {
            Threaded::faulty(timed.clone(), 1, Fault::NoCancel)
        }
        #[cfg(not(feature = "controls"))]
        unreachable!("a control without the feature")
    } else {
        Threaded::with_workers(timed.clone(), 1)
    };
    let heavy = source.submit(&request_at(MEASURED_HORIZON, 0, HEAVY));
    std::thread::sleep(MARCHING_AFTER);
    let asked = Instant::now();
    source.cancel(heavy);
    source.submit(&request_at(MEASURED_HORIZON, 1, SMALL));
    let got = collect(&mut source, 1);
    let stopped = timed
        .stopped_at
        .lock()
        .unwrap()
        .expect("the stale job never stopped");
    assert!(of(&got, heavy).is_none(), "a cancelled job was delivered");
    let latency = stopped.saturating_duration_since(asked);
    eprintln!("cancel latency {latency:?}");
    assert!(
        latency < STOP_WITHIN,
        "the stale job took {latency:?} to stop"
    );
}

#[test]
fn the_cancel_stops_a_marching_job_promptly() {
    check_prompt_stop(false);
}

#[cfg(feature = "controls")]
validation::negative_control!(
    the_cancel_stops_a_marching_job_promptly,
    "a source that cancels nothing runs the stale job on and never sees it stop",
    expected = "the stale job never stopped",
    {
        check_prompt_stop(true);
    }
);

// ---- A poll delivers at most its budget. --------------------------------------------------------------------------

/// Five jobs are ready; polls of budget 2 deliver two, two, one, and every job once.
fn check_budget(source: &mut dyn QuadSource, ready: impl Fn(&mut dyn QuadSource)) {
    let requests: Vec<Request> = (0..5)
        .map(|k| request_at(4.0 + f64::from(k), 0, SMALL))
        .collect();
    let jobs: Vec<JobId> = requests.iter().map(|r| source.submit(r)).collect();
    ready(source);
    let mut sizes = Vec::new();
    let mut got = Vec::new();
    let end = Instant::now() + WAIT;
    while got.len() < jobs.len() {
        assert!(Instant::now() < end, "a job was never delivered");
        let now = source.poll(2);
        assert!(now.len() <= 2, "a poll delivered more than its budget");
        sizes.push(now.len());
        got.extend(now);
    }
    assert_eq!(sizes[0], 2, "the poll held back what its budget allowed");
    let mut ids: Vec<JobId> = got.iter().map(|d| d.job).collect();
    ids.sort();
    assert_eq!(ids, jobs, "a job was delivered twice or not at all");
    assert!(nothing_more(source).is_empty());
}

fn all_marched_threaded(source: &mut dyn QuadSource) {
    wait_within(WAIT, "the jobs never finished", || {
        source.progress().is_some_and(|(done, total)| done == total)
    });
    std::thread::sleep(Duration::from_millis(100));
}

#[test]
fn a_poll_delivers_at_most_its_budget_and_holds_the_rest() {
    let _one = serial();
    // One poll's share marches all five jobs, so the first poll has five ready.
    check_budget(&mut Stepped::new(1_000_000), |_| {});
    check_budget(
        &mut Threaded::with_workers(Arc::new(Cpu), 2),
        all_marched_threaded,
    );
}

#[cfg(feature = "controls")]
validation::negative_control!(
    a_poll_delivers_at_most_its_budget_and_holds_the_rest,
    "a source that ignores the budget hands back every finished job",
    expected = "a poll delivered more than its budget",
    {
        let _one = serial();
        check_budget(
            &mut Stepped::faulty(Arc::new(Cpu), 1_000_000, Fault::NoBudget),
            |_| {},
        );
    }
);

// ---- The samples a source reports. --------------------------------------------------------------------------------

/// The stepped source marches its work a poll over its jobs, oldest first, and reports `(done, total)` summed.
fn check_stepped_progress(total: u64) {
    // Ten texels of the first job, each the 31 landings of its first go and one.
    let mut source = Stepped::new(320);
    assert_eq!(source.progress(), None, "an idle source reports progress");
    assert!(!source.busy());
    source.submit(&request_at(4.0, 0, 8));
    source.submit(&request_at(5.0, 0, 8));
    assert_eq!(
        source.progress(),
        Some((0, total)),
        "jobs not started have not the whole jobs' samples to march"
    );
    let mut seen = Vec::new();
    while source.busy() {
        source.poll(8);
        seen.extend(source.progress());
        assert!(seen.len() < 1000, "the march never finished");
    }
    assert_eq!(seen[0].0, 10, "a poll did not march its share");
    assert!(
        seen.windows(2).all(|w| w[0].0 <= w[1].0 || w[1].1 < w[0].1),
        "done went backwards: {seen:?}"
    );
    assert_eq!(source.progress(), None, "a finished source still reports");
}

#[test]
fn the_stepped_source_marches_a_share_a_poll_and_reports_the_sum() {
    // Two 8 x 8 jobs of 64 samples each.
    check_stepped_progress(128);
}

validation::negative_control!(
    the_stepped_source_marches_a_share_a_poll_and_reports_the_sum,
    "a total of another size is not the jobs' samples",
    expected = "have not the whole jobs' samples to march",
    {
        check_stepped_progress(64);
    }
);

/// The threaded source: a job is busy until polled, and `(done, total)` is summed over the jobs held while the gate is
/// shut.
fn check_threaded_progress(total: u64) {
    let _one = serial();
    let gated = Gated::new(true, false);
    let mut source = Threaded::with_workers(gated.clone(), 2);
    assert_eq!(source.progress(), None, "an idle source reports progress");
    assert!(!source.busy());
    source.submit(&request_at(4.0, 0, 8));
    source.submit(&request_at(5.0, 0, 8));
    gated.wait_entered(2);
    assert_eq!(
        source.progress(),
        Some((0, total)),
        "jobs held before their first sample have not the whole jobs' samples to march"
    );
    gated.release();
    wait_within(WAIT, "the jobs never finished", || {
        gated.finished.load(Ordering::SeqCst) == 2
    });
    std::thread::sleep(Duration::from_millis(50));
    assert!(source.busy(), "a result not polled is not busy");
    collect(&mut source, 2);
    assert!(!source.busy(), "a polled job is still busy");
    assert_eq!(source.progress(), None, "a finished source still reports");
}

#[test]
fn the_threaded_source_is_busy_until_polled_and_reports_the_sum() {
    // Two 8 x 8 jobs of 64 samples each.
    check_threaded_progress(128);
}

validation::negative_control!(
    the_threaded_source_is_busy_until_polled_and_reports_the_sum,
    "a total of another size is not the jobs' samples",
    expected = "have not the whole jobs' samples to march",
    {
        check_threaded_progress(64);
    }
);

// ---- What the backends count. -------------------------------------------------------------------------------------

fn check_cpu_ticks(backend: &dyn FieldBackend) {
    let cancel = Cancel::default();
    cancel.expect(16);
    backend
        .stored_until(&request(0).sim, [SMALL; 2], &cancel)
        .expect("the march runs");
    assert_eq!(
        cancel.progress(),
        (16, 16),
        "the march did not count its samples"
    );
}

#[test]
fn the_cpu_march_counts_every_sample_it_marches() {
    let _one = serial();
    check_cpu_ticks(&Cpu);
}

/// A backend that marches without telling its flag, as the default `stored_until` does.
#[cfg(feature = "controls")]
struct Silent;

#[cfg(feature = "controls")]
impl FieldBackend for Silent {
    fn field(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Field, FieldError> {
        Cpu.field(sim, size)
    }

    fn stored(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Stored, FieldError> {
        Cpu.stored(sim, size)
    }
}

validation::negative_control!(
    the_cpu_march_counts_every_sample_it_marches,
    "a backend that never ticks leaves the count at nothing",
    expected = "the march did not count its samples",
    {
        let _one = serial();
        check_cpu_ticks(&Silent);
    }
);

/// `ticked` samples counted past the total read as `over`.
fn check_counting(over: u64) {
    let cancel = Cancel::default();
    cancel.expect(10);
    for _ in 0..3 {
        cancel.tick();
    }
    assert_eq!(cancel.progress(), (3, 10));
    cancel.finished(4);
    assert_eq!(cancel.progress(), (4, 10), "a delivered job counts whole");
    for _ in 0..20 {
        cancel.tick();
    }
    assert_eq!(cancel.progress().0, over, "done is not held to the total");
}

#[test]
fn a_delivered_job_is_counted_whole_and_never_above_the_total() {
    check_counting(10);
}

validation::negative_control!(
    a_delivered_job_is_counted_whole_and_never_above_the_total,
    "a count that runs past the total",
    expected = "done is not held to the total",
    check_counting(24)
);

// ---- A copy's job is that copy's plane. -----------------------------------------------------------------------------

/// The request for copy `copy` of the quad at column `i` of level 1, `n` texels, under the view at `horizon`.
fn request_copy(horizon: f64, i: i32, n: usize, copy: u32) -> Request {
    let r = request_at(horizon, i, n);
    let key = QuadKey::of_copy(&view(horizon), &r.quad, Source::cpu(), copy);
    Request { key, ..r }
}

/// Copies 0 to 3 of a quad, through `backend` threaded and through the stepped march, are the supersampled field's
/// planes 0 to 3.
fn check_copies(backend: Arc<dyn FieldBackend>) {
    let _one = serial();
    let requests: Vec<Request> = (0..4).map(|k| request_copy(4.0, 1, SMALL, k)).collect();
    let r0 = &requests[0];
    let planes =
        crate::field::supersampled(&r0.sim, r0.quad.size(), 3).expect("the supersampled field");
    for k in 1..4 {
        assert_ne!(
            planes.copy(k).records,
            planes.copy(0).records,
            "copy {k} is copy 0: the fixture cannot tell a copy from the centre"
        );
    }
    let mut threaded = Threaded::new(backend);
    let mut stepped = Stepped::new(5);
    for source in [&mut threaded as &mut dyn QuadSource, &mut stepped] {
        let jobs: Vec<JobId> = requests.iter().map(|r| source.submit(r)).collect();
        let got = collect(source, jobs.len());
        for (k, job) in (0..).zip(&jobs) {
            let delivery = of(&got, *job).expect("a copy's job was not delivered");
            let body = delivery.result.as_ref().expect("a copy's job failed");
            assert_eq!(
                uncounted(stored(body)),
                planes.copy(k),
                "copy {k}'s delivery is not the supersampled field's plane {k}"
            );
        }
    }
}

#[test]
fn a_copys_job_is_that_copys_plane_bit_for_bit() {
    check_copies(Arc::new(Cpu));
}

/// A backend that marches every sample at its centre whatever copy it is asked for.
#[cfg(feature = "controls")]
struct CentreOnly;

#[cfg(feature = "controls")]
impl FieldBackend for CentreOnly {
    fn field(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Field, FieldError> {
        Cpu.field(sim, size)
    }

    fn stored(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Stored, FieldError> {
        Cpu.stored(sim, size)
    }

    fn stored_copy_until(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        _copy: u32,
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        Cpu.stored_until(sim, size, cancel)
    }
}

validation::negative_control!(
    a_copys_job_is_that_copys_plane_bit_for_bit,
    "a backend that marches the centres for every copy",
    expected = "copy 1's delivery is not the supersampled field's plane 1",
    check_copies(Arc::new(CentreOnly))
);

/// Copy 1 of a quad through `backend`: refused, the refusal the job's.
fn check_refused_copy(backend: Arc<dyn FieldBackend>) {
    let _one = serial();
    let mut source = Threaded::new(backend);
    let job = source.submit(&request_copy(4.0, 0, SMALL, 1));
    let got = collect(&mut source, 1);
    let delivery = of(&got, job).expect("the copy's job was not delivered");
    let Err(why) = delivery.result.as_ref() else {
        panic!("a backend of centres alone delivered copy 1");
    };
    assert!(
        why.contains("copies"),
        "the refusal is not the copies': {why}"
    );
}

/// A backend that keeps records and says nothing of copies: the trait's default.
struct Centres;

impl FieldBackend for Centres {
    fn field(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Field, FieldError> {
        Cpu.field(sim, size)
    }

    fn stored(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Stored, FieldError> {
        Cpu.stored(sim, size)
    }
}

#[test]
fn a_backend_of_centres_refuses_a_copy() {
    check_refused_copy(Arc::new(Centres));
}

validation::negative_control!(
    a_backend_of_centres_refuses_a_copy,
    "a backend that serves the centres for every copy",
    expected = "a backend of centres alone delivered copy 1",
    check_refused_copy(Arc::new(CentreOnly))
);

// ---- A kept march that may stand past a checkered landing begins again. -------------------------------------------

/// A kept CPU march of the checkerboard's quad, with `ahead` the test of texels past their landing (false: a control's
/// left out). After a whole landing 1, a checkered landing 2 goes on. After landing 2 asked and cancelled (where each
/// texel stands unknown, some perhaps on 2), and after a whole landing 2, a checkered landing 2 begins again from 0;
/// a checkered landing 3 after the whole landing 2 goes on.
fn check_begins_again(ahead: bool) {
    use super::shelf::begins_again;
    use crate::checkerboard::Checker;
    use crate::field::{CpuKept, Kept};
    let sim = crate::quadtree::tests_landing::kept_view();
    let size = [4, 4];
    let at = |k| Some(Checker::at(QuadAddress::root(), size, k));
    let landed = |m: &mut CpuKept, k: u32, cancel: &Cancel| {
        m.to(Some(k), cancel).expect("a landing");
    };
    let mut cancelled = CpuKept::new(&sim, size, 0).expect("the kept march");
    landed(&mut cancelled, 1, &Cancel::new());
    assert!(
        !begins_again(&cancelled, Some(2), at(2), ahead),
        "a checkered landing 2 begins again after a whole landing 1"
    );
    let cancel = Cancel::new();
    cancel.set();
    landed(&mut cancelled, 2, &cancel);
    assert!(
        begins_again(&cancelled, Some(2), at(2), ahead),
        "a checkered landing 2 goes on after landing 2 was cancelled"
    );
    let mut whole = CpuKept::new(&sim, size, 0).expect("the kept march");
    landed(&mut whole, 2, &Cancel::new());
    assert!(
        begins_again(&whole, Some(2), at(2), ahead),
        "a checkered landing 2 goes on after a whole landing 2"
    );
    assert!(
        !begins_again(&whole, Some(3), at(3), ahead),
        "a checkered landing 3 begins again after a whole landing 2"
    );
}

#[test]
fn checkerboard_bundle_a_march_that_may_stand_past_its_landing_begins_again() {
    check_begins_again(true);
}

validation::negative_control!(
    checkerboard_bundle_a_march_that_may_stand_past_its_landing_begins_again,
    "the test of texels past their landing left out",
    expected = "goes on after landing 2 was cancelled",
    check_begins_again(false)
);

/// The costs the deliveries of one quad copy carry, taken to `landings` in turn by `source`.
fn costs_of(source: &mut dyn QuadSource, landings: &[u32]) -> Vec<Cost> {
    landings
        .iter()
        .map(|&landing| {
            let mut request = request(0);
            request.key = request.key.at_landing(Some(landing));
            let job = source.submit(&request);
            let done = collect(source, 1);
            assert_eq!(done[0].job, job);
            assert!(done[0].result.is_ok(), "{:?}", done[0].result);
            done[0].cost
        })
        .collect()
}

/// Each job's cost is its own time, and before it the whole of the job it went on from: the first from 0, and each
/// later `before_ms` the last's `rebuild_ms`, bit for bit, so the cost of rebuilding rises with the landing.
fn check_costs(source: &mut dyn QuadSource) {
    let costs = costs_of(source, &[1, 2, 4]);
    assert!(costs.iter().all(|c| c.job_ms > 0.0), "a job cost nothing");
    assert_eq!(costs[0].before_ms, 0.0, "the first job marched from 0");
    for pair in costs.windows(2) {
        assert_eq!(
            pair[1].before_ms,
            pair[0].rebuild_ms(),
            "the jobs before are not counted: {costs:?}"
        );
        assert!(
            pair[1].rebuild_ms() > pair[1].before_ms,
            "a later landing is no dearer: {costs:?}"
        );
    }
}

#[test]
fn a_quads_cost_counts_the_march_from_zero() {
    let _serial = serial();
    check_costs(&mut Threaded::with_workers(Arc::new(Cpu), 1));
    check_costs(&mut Stepped::new(37));
}

#[cfg(feature = "controls")]
validation::negative_control!(
    a_quads_cost_counts_the_march_from_zero,
    "a source that keeps no march, whose every job is from 0",
    expected = "the jobs before are not counted",
    check_costs(&mut Threaded::faulty(Arc::new(Cpu), 1, Fault::NoKeep))
);

/// The playhead back at an earlier landing, as a loop or a restart takes it: the march begins again from 0, so nothing is
/// before that job's cost, and the next landing's counts that job alone.
fn check_costs_after_a_step_back(source: &mut dyn QuadSource) {
    let costs = costs_of(source, &[1, 4, 1, 2]);
    assert_eq!(costs[1].before_ms, costs[0].rebuild_ms(), "{costs:?}");
    assert_eq!(
        costs[2].before_ms, 0.0,
        "the lap before is counted: {costs:?}"
    );
    assert_eq!(costs[3].before_ms, costs[2].rebuild_ms(), "{costs:?}");
}

#[test]
fn a_quads_cost_after_a_step_back_counts_from_zero() {
    let _serial = serial();
    check_costs_after_a_step_back(&mut Threaded::with_workers(Arc::new(Cpu), 1));
    check_costs_after_a_step_back(&mut Stepped::new(37));
}

#[cfg(feature = "controls")]
validation::negative_control!(
    a_quads_cost_after_a_step_back_counts_from_zero,
    "a march begun again that keeps the time it took before",
    expected = "the lap before is counted",
    check_costs_after_a_step_back(&mut Threaded::faulty(Arc::new(Cpu), 1, Fault::KeepCost))
);

/// A source with no room to keep a march drops each quad's after its job, so every job marches from 0 and its cost
/// names nothing before it.
fn check_dropped_costs(source: &mut dyn QuadSource) {
    let costs = costs_of(source, &[1, 2, 4]);
    assert!(
        costs.iter().all(|c| c.before_ms == 0.0 && c.job_ms > 0.0),
        "a dropped march's time is still counted: {costs:?}"
    );
    assert_eq!(source.marched().over_budget, 3, "a march dropped a job");
}

#[test]
fn a_march_dropped_for_the_budget_costs_from_zero_again() {
    let _serial = serial();
    check_dropped_costs(&mut Threaded::with_workers(Arc::new(Cpu), 1).with_kept_budget(0));
    check_dropped_costs(&mut Stepped::new(37).with_kept_budget(0));
}

#[cfg(feature = "controls")]
validation::negative_control!(
    a_march_dropped_for_the_budget_costs_from_zero_again,
    "a source whose kept marches have no budget",
    expected = "a dropped march's time is still counted",
    check_dropped_costs(
        &mut Threaded::faulty(Arc::new(Cpu), 1, Fault::NoKeptBudget).with_kept_budget(0)
    )
);

/// The stepped march's cost is the time of every poll its samples took, not the last's alone: a job of 16 samples at
/// one a poll costs at least 8 times the least poll.
fn check_stepped_cost(last_poll_alone: bool) {
    let mut source = Stepped::new(1);
    source.submit(&request(0));
    let (mut polls, mut done) = (Vec::new(), Vec::new());
    while done.is_empty() {
        let begun = Instant::now();
        done = source.poll(1);
        polls.push(begun.elapsed().as_secs_f64() * 1e3);
    }
    let least = polls.iter().copied().fold(f64::INFINITY, f64::min);
    let cost = if last_poll_alone {
        Cost::from_zero(least)
    } else {
        done[0].cost
    };
    assert_eq!(cost.before_ms, 0.0);
    assert!(
        cost.job_ms >= 8.0 * least && cost.job_ms <= polls.iter().sum(),
        "the polls' time is not the job's: {cost:?}, {polls:?}"
    );
}

#[test]
fn a_stepped_quads_cost_is_every_polls_time() {
    let _serial = serial();
    check_stepped_cost(false);
}

validation::negative_control!(
    a_stepped_quads_cost_is_every_polls_time,
    "one poll's time",
    expected = "the polls' time is not the job's",
    check_stepped_cost(true)
);

/// A playhead's walk on the calling thread: a job at each landing (`None` the horizon's own), one whose `cut` is set
/// cancelled after a poll, one whose `checkered` is set on the checkerboard, each with whether its march begins at 0.
/// Forward play, a pause's repeat, a job dropped part way and what follows it, a scrub back, two checkered landings
/// dropped part way and what follows each, the run to the horizon and a loop's restart.
const WALK: [Walked; 15] = [
    at_landing(1).begins(),
    at_landing(2),
    at_landing(2),
    at_landing(5).cut(),
    at_landing(5),
    at_landing(6).cut(),
    at_landing(9),
    at_landing(3).begins(),
    at_landing(4),
    at_landing(5).checkered().cut(),
    at_landing(6).checkered(),
    at_landing(7).checkered().cut(),
    at_landing(7),
    Walked {
        landing: None,
        ..at_landing(0)
    },
    at_landing(1).begins(),
];

/// A step of [`WALK`].
#[derive(Clone, Copy)]
struct Walked {
    landing: Option<u32>,
    cut: bool,
    begins: bool,
    checkered: bool,
}

const fn at_landing(k: u32) -> Walked {
    Walked {
        landing: Some(k),
        cut: false,
        begins: false,
        checkered: false,
    }
}

impl Walked {
    const fn cut(self) -> Self {
        Self { cut: true, ..self }
    }

    const fn begins(self) -> Self {
        Self {
            begins: true,
            ..self
        }
    }

    const fn checkered(self) -> Self {
        Self {
            checkered: true,
            ..self
        }
    }
}

/// A body's record bytes.
fn payload(s: &Stored) -> Vec<u8> {
    let b = s.bytes();
    [b.simstate, b.word, b.ic].concat()
}

fn check_walk(backend: Arc<dyn FieldBackend>, truth: &dyn FieldBackend, work: u64) {
    let mut source = Stepped::over(backend, Device::Cpu, work);
    let anchor = view(2.0);
    let quad = Quad {
        address: QuadAddress {
            level: 0,
            i: 0,
            j: 0,
        },
        n: 8,
    };
    for (step, walked) in WALK.into_iter().enumerate() {
        let Walked {
            landing,
            cut,
            begins,
            checkered,
        } = walked;
        let checker = landing
            .filter(|_| checkered)
            .map(|k| Checker::at(quad.address, quad.size(), k));
        let request = Request {
            quad,
            sim: quad.sim(&anchor),
            key: QuadKey::from(&anchor, &quad, Source::cpu())
                .at_landing(landing)
                .checkered_if(checkered),
            checker,
        };
        let job = source.submit(&request);
        if cut {
            source.poll(1);
            source.cancel(job);
            assert!(!source.busy(), "step {step}: the job dropped is still held");
            source.marched();
            continue;
        }
        let got = loop {
            if let Some(d) = source.poll(1).pop() {
                break d;
            }
        };
        assert_eq!(got.job, job, "step {step}");
        let Body::Stored(got) = got.result.expect("the job's body") else {
            panic!("a body with no records")
        };
        let from_zero = |landing: Option<u32>| {
            truth
                .stored_at(&request.sim, quad.size(), 0, landing, &Cancel::new())
                .expect("the quad's march")
                .expect("a march nothing cancelled")
        };
        let mut own = from_zero(landing);
        if let Some(checker) = checker {
            let before = from_zero(landing.map(|k| k - 1));
            for i in (0..own.records.len()).filter(|&i| !checker.marches(i)) {
                own.field.outcomes[i] = before.field.outcomes[i];
                own.records[i] = before.records[i];
            }
        }
        assert!(
            payload(&got) == payload(&own) && got.field == own.field,
            "step {step}, landing {landing:?}: not the march from 0's records"
        );
        let count = source.marched();
        assert_eq!(
            (count.continued, count.from_zero),
            if begins { (0, 1) } else { (1, 0) },
            "step {step}, landing {landing:?}: {count:?}"
        );
    }
}

/// Every step of [`WALK`] delivers its backend's march from 0 at that landing, byte for byte, and goes on or begins again
/// as the walk says, on the CPU by a texel a poll, by 37 of work and whole, and on the GPU survey's lanes on the host.
#[test]
fn keep_a_walk_on_the_calling_thread_is_the_march_from_zeros() {
    for work in [1, 37, u64::MAX] {
        check_walk(Arc::new(Cpu), &Cpu, work);
    }
    let survey = || SurveyField::new(OnCpu);
    check_walk(Arc::new(survey()), &survey(), 37);
}

/// [`Cpu`], whose kept march has a fault in it.
#[cfg(feature = "controls")]
struct Faulty(crate::field::kept::Fault);

#[cfg(feature = "controls")]
impl FieldBackend for Faulty {
    fn field(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Field, FieldError> {
        Cpu.field(sim, size)
    }

    fn kept(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        copy: u32,
    ) -> Option<Result<Box<dyn Kept>, FieldError>> {
        let kept = CpuKept::faulty(sim, size, copy, self.0);
        Some(kept.map(|k| Box::new(k) as Box<dyn Kept>))
    }
}

#[cfg(feature = "controls")]
mod walk_forgets {
    use super::*;
    use crate::field::kept::Fault;
    validation::negative_control!(
        keep_a_walk_on_the_calling_thread_is_the_march_from_zeros,
        "a kept march that drops what it carries between landings",
        expected = "not the march from 0's records",
        check_walk(Arc::new(Faulty(Fault::ForgetCarried)), &Cpu, 37)
    );
}

#[cfg(feature = "controls")]
mod walk_skips {
    use super::*;
    use crate::field::kept::Fault;
    validation::negative_control!(
        keep_a_walk_on_the_calling_thread_is_the_march_from_zeros,
        "a kept march that skips a texel where a share ends",
        expected = "took no row",
        check_walk(Arc::new(Faulty(Fault::SkipAtShare)), &Cpu, 37)
    );
}

// ---- A landing cut part way leaves nothing its march does not count. ----------------------------------------------

/// The landings cut one after another.
const CUTS: std::ops::RangeInclusive<u32> = 2..=11;

/// The work of one share: about half of the quad's texels gone on by a landing.
const HALF: u64 = (HEAVY * HEAVY) as u64;

/// Fails where the thread's heap has grown by over 2% more than `reported` since `before`.
fn check_held(what: &str, before: isize, reported: usize) {
    let held = held_bytes() - before;
    println!("{what}: {reported} bytes reported, {held} held");
    assert!(
        held as f64 <= reported as f64 * 1.02,
        "{what}: {held} bytes held, {reported} reported"
    );
}

fn check_is_from_zero(got: &Stored, request: &Request, landing: u32) {
    let own = Cpu
        .stored_at(
            &request.sim,
            request.quad.size(),
            0,
            Some(landing),
            &Cancel::new(),
        )
        .expect("the quad's march")
        .expect("a march nothing cancelled");
    assert!(
        payload(got) == payload(&own) && got.field == own.field,
        "a landing cut and asked again is not the march from 0's"
    );
}

/// The cuts through the source: each job cancelled after one poll, the first after two, as one goes to landing 0.
fn check_cut_jobs(backend: Arc<dyn FieldBackend>) {
    let at = |k| {
        let mut request = request_at(4.0, 0, HEAVY);
        request.key = request.key.at_landing(Some(k));
        request
    };
    let before = held_bytes();
    let mut source = Stepped::over(backend, Device::Cpu, HALF);
    let cut = |source: &mut Stepped, k, polls| {
        let job = source.submit(&at(k));
        for _ in 0..polls {
            assert!(source.poll(1).is_empty(), "landing {k} is not cut part way");
        }
        let (done, of) = source.progress().expect("the job in hand");
        assert!(0 < done && done < of, "landing {k} is not cut part way");
        source.cancel(job);
        source.marched().kept_bytes
    };
    let reported = cut(&mut source, 1, 2);
    check_held("the first landing cut", before, reported);
    let landed = |source: &mut Stepped, k| {
        source.submit(&at(k));
        collect(source, 1).remove(0).result.expect("the landing")
    };
    drop(landed(&mut source, 1));
    let reported = CUTS.map(|k| cut(&mut source, k, 1)).last().expect("a cut");
    check_held("ten landings cut", before, reported);
    let k = *CUTS.end();
    let body = landed(&mut source, k);
    check_is_from_zero(stored(&body), &at(k), k);
}

/// The cuts on the kept march itself: each landing replaced by the next, the last cancelled.
fn check_cut_march<K: Kept>(make: impl Fn(&Request) -> K) {
    let request = request_at(4.0, 0, HEAVY);
    let before = held_bytes();
    let mut kept = make(&request);
    let share = |kept: &mut K, k, cancel: &Cancel| {
        kept.step(Some(k), None, HALF, cancel)
            .expect("a share")
            .stored
    };
    let whole = |kept: &mut K, k| loop {
        if let Some(stored) = share(kept, k, &Cancel::new()) {
            break stored;
        }
    };
    drop(whole(&mut kept, 1));
    let cancel = Cancel::new();
    for k in CUTS {
        assert!(
            share(&mut kept, k, &cancel).is_none(),
            "landing {k} is whole"
        );
    }
    cancel.set();
    let k = *CUTS.end();
    assert!(
        share(&mut kept, k, &cancel).is_none(),
        "a cancelled landing"
    );
    check_held("ten landings replaced", before, kept.bytes());
    check_is_from_zero(&whole(&mut kept, k), &request, k);
}

fn healthy(r: &Request) -> CpuKept {
    CpuKept::new(&r.sim, r.quad.size(), 0).expect("the kept march")
}

#[test]
fn keep_a_cut_landing_leaves_no_rows_uncounted() {
    check_cut_jobs(Arc::new(Cpu));
    check_cut_march(healthy);
    check_cut_march(|r| Counted::new(Box::new(healthy(r))));
}

#[cfg(feature = "controls")]
validation::negative_control!(
    keep_a_cut_landing_leaves_no_rows_uncounted,
    "a kept march that leaves the rows of the jobs cancelled",
    expected = "the first landing cut: ",
    check_cut_jobs(Arc::new(Faulty(crate::field::kept::Fault::LeaveRows)))
);

#[cfg(feature = "controls")]
mod replaced_leaves {
    use super::*;
    use crate::field::kept::Fault;
    validation::negative_control!(
        keep_a_cut_landing_leaves_no_rows_uncounted,
        "a kept march that leaves the rows of the landings replaced",
        expected = "ten landings replaced: ",
        check_cut_march(|r| {
            CpuKept::faulty(&r.sim, r.quad.size(), 0, Fault::LeaveRows).expect("the kept march")
        })
    );
}

// ---- Every kept march counts its intervals' steps, once, whichever source keeps it. -------------------------------

/// Landing 1, then a jump to 9 cut in its first go and in its second (both by a source on the calling thread) and
/// asked again: one march is kept, and the steps delivered are the totals' difference. `source` is by whether its
/// marches are counted; the counter's bytes are in the kept march's once.
#[cfg(feature = "controls")]
fn check_counted_steps(
    source: impl Fn(bool) -> Box<dyn QuadSource>,
    cuts: &[usize],
    counted: bool,
) {
    let at = |k| {
        let mut request = request_at(4.0, 0, 8);
        request.key = request.key.at_landing(Some(k));
        request
    };
    let direct = |k| {
        let r = at(k);
        Cpu.stored_at(&r.sim, r.quad.size(), 0, Some(k), &Cancel::new())
            .expect("the quad's march")
            .expect("a march nothing cancelled")
    };
    let run = |counted: bool, cuts: &[usize]| {
        let mut source = source(counted);
        source.submit(&at(1));
        drop(collect(source.as_mut(), 1));
        for &polls in cuts {
            let job = source.submit(&at(9));
            for _ in 0..polls {
                assert!(source.poll(1).is_empty(), "the jump is not cut part way");
            }
            source.cancel(job);
        }
        source.submit(&at(9));
        let body = collect(source.as_mut(), 1).remove(0).result;
        let count = source.marched();
        assert_eq!(count.kept, 1, "one quad's march is not kept once");
        (
            stored(&body.expect("the landing")).clone(),
            count.kept_bytes,
        )
    };
    let (got, bytes) = run(counted, cuts);
    let (now, before) = (direct(9), direct(8));
    assert!(uncounted(&got) == now, "counting changed the records");
    let want: Vec<u32> = now
        .records
        .iter()
        .zip(&before.records)
        .map(|(a, b)| a.sim.total_substeps - b.sim.total_substeps)
        .collect();
    assert_eq!(got.steps, Some(want), "the steps a source delivers");
    let (_, bare) = run(false, &[]);
    assert_eq!(
        bytes - bare,
        size_of::<Counted>() + 64 * 2 * size_of::<u32>(),
        "the counter's bytes in the kept march's"
    );
}

#[cfg(feature = "controls")]
fn stepped_counting(counted: bool) -> Box<dyn QuadSource> {
    Box::new(if counted {
        Stepped::new(16)
    } else {
        Stepped::faulty(Arc::new(Cpu), 16, Fault::Uncounted)
    })
}

#[cfg(feature = "controls")]
fn threaded_counting(counted: bool) -> Box<dyn QuadSource> {
    Box::new(if counted {
        Threaded::with_workers(Arc::new(Cpu), 1)
    } else {
        Threaded::faulty(Arc::new(Cpu), 1, Fault::Uncounted)
    })
}

/// 64 texels and 16 of work a poll: a jump from 1 to 9 is 8 of work a texel in its first go and 2 in its second, so 2
/// polls cut the first, and the 34 after them, the first go's last 30 and 4 more, the second.
#[cfg(feature = "controls")]
#[test]
fn keep_a_source_counts_each_intervals_steps() {
    check_counted_steps(stepped_counting, &[2, 34], true);
    check_counted_steps(threaded_counting, &[], true);
}

#[cfg(feature = "controls")]
validation::negative_control!(
    keep_a_source_counts_each_intervals_steps,
    "a source whose marches are not counted",
    expected = "the steps a source delivers",
    check_counted_steps(stepped_counting, &[], false)
);

// ---- A march that stops with its flag clear is an error, not a job marched for ever. ------------------------------

/// A backend that gives no body, whatever its flag; `keeps` its march or not.
struct Halts {
    keeps: bool,
}

struct HaltedMarch;

impl Kept for HaltedMarch {
    fn stands(&self) -> Option<u32> {
        None
    }

    fn top(&self) -> u32 {
        8
    }

    fn to_checkered(
        &mut self,
        _: Option<u32>,
        _: Option<Checker>,
        _: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        Ok(None)
    }

    fn texels(&self) -> &[u32] {
        &[]
    }

    fn marched(&self) -> usize {
        0
    }

    fn bytes(&self) -> usize {
        0
    }
}

impl FieldBackend for Halts {
    fn field(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Field, FieldError> {
        Cpu.field(sim, size)
    }

    fn stored_at(
        &self,
        _: &SimConfig,
        _: [usize; 2],
        _: u32,
        _: Option<u32>,
        _: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        Ok(None)
    }

    fn kept(
        &self,
        _: &SimConfig,
        _: [usize; 2],
        _: u32,
    ) -> Option<Result<Box<dyn Kept>, FieldError>> {
        self.keeps
            .then(|| Ok(Box::new(HaltedMarch) as Box<dyn Kept>))
    }
}

fn check_halts(backend: Arc<dyn FieldBackend>) {
    let mut source = Stepped::over(backend, Device::Cpu, u64::MAX);
    let mut request = request(0);
    request.key = request.key.at_landing(Some(1));
    let job = source.submit(&request);
    let done: Vec<Delivery> = (0..4).flat_map(|_| source.poll(1)).collect();
    let why = of(&done, job).map(|d| d.result.as_ref().err());
    assert!(
        why.flatten()
            .is_some_and(|w| w.contains("stopped before its quad")),
        "a march that stopped is not an error"
    );
    assert!(!source.busy(), "the job is still held");
}

#[test]
fn a_stepped_march_that_stops_unasked_is_an_error() {
    check_halts(Arc::new(Halts { keeps: false }));
    check_halts(Arc::new(Halts { keeps: true }));
}

validation::negative_control!(
    a_stepped_march_that_stops_unasked_is_an_error,
    "a backend that gives its body",
    expected = "a march that stopped is not an error",
    check_halts(Arc::new(Cpu))
);
