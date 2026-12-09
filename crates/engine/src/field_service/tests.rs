//! The field service: the field follows the sim key, and work for an older key never shows.
//! Pass criteria, written before the runs:
//!
//! - A sim key that differs from the last request's starts a job whose last frame is the field of the new key, equal
//!   bit for bit (outcomes and stored records) to a one-shot `Cpu::stored` at the pass's size, and unlike the old
//!   key's. Control: the trigger disconnected (a request after the first starts nothing), so no frame of the new key.
//! - The same key, asked again, starts nothing: `request` says so, the backend is entered no more times, and no frame
//!   is delivered. Control: the key differs in the horizon, so a job starts.
//! - A render-side edit leaves the sim key as it was, so asking again with the store's sim key starts nothing.
//!   Control: a sim edit (the horizon) in its place starts a job.
//! - A newer key sets the older job's flag, the older job stops (the backend sees the flag, and the service times
//!   the stop), none of its frames is delivered, and every frame that is delivered is of the newer key. Control: a
//!   service that cancels nothing, whose older job runs on and delivers.
//! - A backend that never reads its flag, its older job run to the end after the newer key, has none of that result
//!   delivered. Control: the delivery check removed, the flag still set.
//! - A cancel stops the job in hand and delivers nothing of it; the same key asked again after it starts nothing, and
//!   a restart of the same key starts a job and delivers its field. Control: a service that cancels nothing; a
//!   request where a restart is asked.
//! - A job delivers one frame, at the key's size, equal bit for bit to a one-shot compute at that size. Control: a
//!   backend that changes one outcome.
//! - Every frame carries the key it was computed for and the epoch of its request; a frame taken before a newer key
//!   arrives is no longer current (`is_current`), so a front end that checks before drawing never draws it. Control: the currency checks
//!   removed (`Fault::NoStaleGuard`), so the frame is still current.
//! - A refused key and a backend that panics each come back as a typed failure naming the key and epoch of the request,
//!   no frame is delivered for it, and the next key's job runs on the same service. A failure of a key a newer one has
//!   replaced is dropped. Control: the currency checks removed (the failure is shown); a backend that does not fail (no failure).
//! - On the real CPU backend, a stale job stops within `STOP_WITHIN` of the request that cancelled it.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use super::{Body, FieldKey, FieldService, Frame, JobError};
use crate::contract::interface::EngineInterface;
use crate::contract::render_state::{Hover, Overlays, Palette, Playhead, RenderState};
use crate::contract::set_field::{Edit, RenderField, SetField};
use crate::contract::sim_config::{Horizon, SimConfig, Window};
use crate::contract::store::StateStore;
use crate::field::FieldError;
use crate::field::{Cancel, Cpu, Field, FieldBackend, Stored};
use crate::first_slice::Quad;
use crate::stain::StainGraph;
use kernel::chart::Latent;

/// The tests run one at a time: they share the CPU backend's worker pool, and a job queued behind another test's
/// samples would be timed as slow to stop.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// How long a test waits for a frame the service owes it.
const WAIT: Duration = Duration::from_secs(120);

/// How long after the request that cancelled it a stale job on the CPU backend may take to stop.
const STOP_WITHIN: Duration = Duration::from_secs(1);

/// A small target of these tests, and a larger one in both directions.
const SMALL: [usize; 2] = [4, 4];
const FULL: [usize; 2] = [12, 8];

/// The zero view at `horizon`.
fn view(horizon: f64) -> SimConfig {
    let e = |k: usize| core::array::from_fn(|i| if i == k { 1.0f32 } else { 0.0 });
    let quad = Quad {
        chart: Latent {
            z0: [0.0; 8],
            q1: e(0),
            q2: e(1),
        },
        window: Window::SQUARE,
        size: [1, 1],
    };
    SimConfig {
        horizon: Horizon { t: horizon },
        ..quad.sim_key()
    }
}

/// The zero view panned along `z₀`'s first axis: a different field.
fn panned(horizon: f64, by: f64) -> SimConfig {
    let mut sim = view(horizon);
    sim.plane.z0[0] += by;
    sim
}

fn one_shot(sim: &SimConfig, size: [usize; 2]) -> Stored {
    Cpu.stored(sim, size).expect("a stored field")
}

fn stored(frame: &Frame) -> &Stored {
    match &frame.body {
        Body::Stored(s) => s,
        Body::Outcomes { .. } => panic!("the CPU backend keeps records"),
    }
}

/// Every frame until the service has no job, in order.
fn frames_until_idle(service: &FieldService) -> Vec<Frame> {
    assert!(service.wait_idle(WAIT), "the service never went idle");
    service.drain()
}

/// Counts what enters the backend, and holds a job at a gate while it is shut.
struct Gated {
    gate: Mutex<bool>,
    open: Condvar,
    entered: AtomicUsize,
    stopped: AtomicUsize,
    /// Whether the backend never reads its flag, as a march that cannot be interrupted does not.
    oblivious: bool,
    /// Whether the first job released from the gate is refused instead of computed.
    refuse: bool,
}

impl Gated {
    fn new(held: bool) -> Arc<Self> {
        Self::with(held, false)
    }

    fn with(held: bool, oblivious: bool) -> Arc<Self> {
        Self::build(held, oblivious, false)
    }

    /// A backend whose held job, once released, is refused.
    fn refusing(held: bool) -> Arc<Self> {
        Self::build(held, true, true)
    }

    fn build(held: bool, oblivious: bool, refuse: bool) -> Arc<Self> {
        Arc::new(Self {
            oblivious,
            refuse,
            gate: Mutex::new(!held),
            open: Condvar::new(),
            entered: AtomicUsize::new(0),
            stopped: AtomicUsize::new(0),
        })
    }

    fn release(&self) {
        *self.gate.lock().unwrap() = true;
        self.open.notify_all();
    }

    fn entered(&self) -> usize {
        self.entered.load(Ordering::SeqCst)
    }

    /// Waits until `n` jobs have entered the backend.
    fn wait_entered(&self, n: usize) {
        let end = Instant::now() + WAIT;
        while self.entered() < n {
            assert!(Instant::now() < end, "no job entered the backend");
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

impl FieldBackend for Gated {
    fn field(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Field, FieldError> {
        if self.refuse && self.entered() == 1 {
            return Err(FieldError::Shape("the key is refused".into()));
        }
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
        let nth = self.entered.fetch_add(1, Ordering::SeqCst);
        let mut open = self.gate.lock().unwrap();
        while !*open {
            if cancel.is_set() && !self.oblivious {
                self.stopped.fetch_add(1, Ordering::SeqCst);
                return Ok(None);
            }
            open = self
                .open
                .wait_timeout(open, Duration::from_millis(1))
                .unwrap()
                .0;
        }
        drop(open);
        if self.refuse && nth == 0 {
            return Err(FieldError::Shape("the key is refused".into()));
        }
        if self.oblivious {
            return Cpu.stored(sim, size).map(Some);
        }
        Cpu.stored_until(sim, size, cancel)
    }
}

// ---- A key change produces a new field. -------------------------------------------------------------------------

fn check_key_change_new_field(service: &FieldService) {
    let (a, b) = (view(4.0), panned(4.0, 0.25));
    assert!(service.request(&a, FULL), "the first key started nothing");
    let first = frames_until_idle(service);
    let last = first.last().expect("no frame for the first key");
    assert_eq!(stored(last), &one_shot(&a, FULL));

    service.request(&b, FULL);
    let second = frames_until_idle(service);
    let last = second
        .last()
        .expect("no frame for the new key: the key change started no job");
    assert_eq!(
        stored(last),
        &one_shot(&b, FULL),
        "the last frame is not the field of the new key"
    );
    assert_ne!(
        stored(last).field,
        one_shot(&a, FULL).field,
        "the new key's field is the old one's"
    );
}

#[test]
fn a_key_change_produces_a_new_field() {
    let _one = serial();
    check_key_change_new_field(&FieldService::new(Arc::new(Cpu)));
}

#[cfg(feature = "controls")]
validation::negative_control!(
    a_key_change_produces_a_new_field,
    "with the trigger disconnected a changed key starts no job and no frame of it comes",
    expected = "no frame for the new key",
    {
        let _one = serial();
        check_key_change_new_field(&FieldService::faulty(
            Arc::new(Cpu),
            crate::field_service::Fault::NoTrigger,
        ));
    }
);

// ---- An occupant change produces the new occupant's field. ------------------------------------------------------

fn check_occupant_change_new_field(service: &FieldService) {
    use crate::contract::sim_config::{Integrator, Regularisation, Stepper};
    let a = view(4.0);
    let b = SimConfig {
        integrator: Integrator {
            regularisation: Regularisation::LogH,
            stepper: Stepper::Rk4,
        },
        ..a.clone()
    };
    assert!(service.request(&a, FULL), "the first key started nothing");
    frames_until_idle(service);
    service.request(&b, FULL);
    let second = frames_until_idle(service);
    let last = second
        .last()
        .expect("no frame for the new occupant: the occupant change started no job");
    assert_eq!(
        stored(last),
        &one_shot(&b, FULL),
        "the last frame is not the field of the new occupant"
    );
    assert_ne!(
        stored(last),
        &one_shot(&a, FULL),
        "the new occupant's records are the old one's"
    );
}

#[test]
fn an_occupant_change_produces_its_field() {
    let _one = serial();
    check_occupant_change_new_field(&FieldService::new(Arc::new(Cpu)));
}

#[cfg(feature = "controls")]
validation::negative_control!(
    an_occupant_change_produces_its_field,
    "with the trigger disconnected the occupant change starts no job",
    expected = "no frame for the new occupant",
    {
        let _one = serial();
        check_occupant_change_new_field(&FieldService::faulty(
            Arc::new(Cpu),
            crate::field_service::Fault::NoTrigger,
        ));
    }
);

// ---- A key unchanged produces no recompute. ---------------------------------------------------------------------

fn check_unchanged_key_recomputes_nothing(again: &SimConfig) {
    let gated = Gated::new(false);
    let service = FieldService::new(gated.clone());
    let sim = view(4.0);
    assert!(service.request(&sim, FULL));
    assert_eq!(frames_until_idle(&service).len(), 1);
    let entered = gated.entered();
    assert!(
        !service.request(again, FULL),
        "an unchanged key started a job"
    );
    assert!(service.wait_idle(WAIT));
    assert_eq!(
        gated.entered(),
        entered,
        "an unchanged key entered the backend"
    );
    assert!(
        service.drain().is_empty(),
        "an unchanged key delivered a frame"
    );
}

#[test]
fn an_unchanged_key_recomputes_nothing() {
    let _one = serial();
    check_unchanged_key_recomputes_nothing(&view(4.0));
}

validation::negative_control!(
    an_unchanged_key_recomputes_nothing,
    "a key that differs, in the horizon, is a recompute",
    expected = "an unchanged key started a job",
    {
        let _one = serial();
        check_unchanged_key_recomputes_nothing(&view(5.0));
    }
);

// ---- A change that is not the sim key's recomputes nothing. -----------------------------------------------------

fn check_render_edit_recomputes_nothing(edit: Edit) {
    let gated = Gated::new(false);
    let service = FieldService::new(gated.clone());
    let mut store = StateStore::new(
        view(4.0),
        RenderState {
            stain_graph: StainGraph::new(),
            overlays: Overlays::default(),
            palette: Palette {},
            playhead: Playhead { t: 0.0 },
            hover: Hover::default(),
            debug_view: false,
            time_axis: None,
        },
    );
    assert!(service.request(store.sim(), FULL));
    assert_eq!(frames_until_idle(&service).len(), 1);
    let entered = gated.entered();
    store.set_field(SetField {
        edit,
        no_history: false,
    });
    assert!(
        !service.request(store.sim(), FULL),
        "the edit changed the sim key and started a job"
    );
    assert!(service.wait_idle(WAIT));
    assert_eq!(gated.entered(), entered, "the edit entered the backend");
}

#[test]
fn a_render_edit_recomputes_nothing() {
    let _one = serial();
    check_render_edit_recomputes_nothing(Edit::Render(RenderField::DebugView(true)));
}

validation::negative_control!(
    a_render_edit_recomputes_nothing,
    "a sim edit, the horizon, is a recompute",
    expected = "started a job",
    check_render_edit_recomputes_nothing(Edit::Sim(crate::contract::set_field::SimField::Horizon(
        Horizon { t: 5.0 }
    )))
);

// ---- A newer key cancels the older job, and its result is never shown. ------------------------------------------

fn check_newer_key_cancels_older(service: &FieldService, gated: &Gated) {
    let (a, b) = (view(4.0), panned(4.0, 0.25));
    service.request(&a, FULL);
    gated.wait_entered(1);
    service.request(&b, FULL);
    // The older job, held at the gate, sees its flag and stops; the newer waits behind it.
    let end = Instant::now() + WAIT;
    while gated.stopped.load(Ordering::SeqCst) == 0 && gated.entered() < 2 {
        assert!(Instant::now() < end, "the older job was never cancelled");
        std::thread::sleep(Duration::from_millis(1));
    }
    gated.release();
    let frames = frames_until_idle(service);
    assert_eq!(
        gated.stopped.load(Ordering::SeqCst),
        1,
        "the older job was never cancelled"
    );
    let latency = service.cancel_latency().expect("the stop was never timed");
    assert!(
        latency < STOP_WITHIN,
        "the older job took {latency:?} to stop"
    );
    assert!(!frames.is_empty(), "no frame of the newer key");
    let want = one_shot(&b, FULL);
    for f in &frames {
        assert_eq!(stored(f), &want, "a frame of the older key was shown");
        assert_eq!(f.key.sim, b, "a frame of the older key was shown");
    }
}

#[test]
fn a_newer_key_cancels_the_older_job() {
    let _one = serial();
    let gated = Gated::new(true);
    let service = FieldService::new(gated.clone());
    check_newer_key_cancels_older(&service, &gated);
}

#[cfg(feature = "controls")]
validation::negative_control!(
    a_newer_key_cancels_the_older_job,
    "a service that cancels nothing never sets the older job's flag",
    expected = "the older job was never cancelled",
    {
        let _one = serial();
        let gated = Gated::new(true);
        let service = FieldService::faulty(gated.clone(), crate::field_service::Fault::NoCancel);
        // Nothing cancels the older job, so the gate must open for it, and the test's wait for its stop is waived.
        let (a, b) = (view(4.0), panned(4.0, 0.25));
        service.request(&a, FULL);
        gated.wait_entered(1);
        service.request(&b, FULL);
        gated.release();
        frames_until_idle(&service);
        assert_eq!(
            gated.stopped.load(Ordering::SeqCst),
            1,
            "the older job was never cancelled"
        );
    }
);

/// The older job's whole result arrives after the newer key, from a backend that did not stop: none of it is shown.
fn check_oblivious_older_result_dropped(service: &FieldService, gated: &Gated) {
    let (a, b) = (view(4.0), panned(4.0, 0.25));
    service.request(&a, FULL);
    gated.wait_entered(1);
    service.request(&b, FULL);
    gated.release();
    let frames = frames_until_idle(service);
    let want = one_shot(&b, FULL);
    for f in &frames {
        assert_eq!(stored(f), &want, "a frame of the older key was shown");
    }
    assert_eq!(frames.len(), 1, "no frame of the newer key");
}

#[test]
fn a_finished_older_result_is_never_shown() {
    let _one = serial();
    let gated = Gated::with(true, true);
    let service = FieldService::new(gated.clone());
    check_oblivious_older_result_dropped(&service, &gated);
}

validation::negative_control!(
    a_finished_older_result_is_never_shown,
    "with the delivery check removed the older job's finished result is shown",
    expected = "a frame of the older key was shown",
    {
        let _one = serial();
        let gated = Gated::with(true, true);
        let service =
            FieldService::faulty(gated.clone(), crate::field_service::Fault::NoStaleGuard);
        check_oblivious_older_result_dropped(&service, &gated);
    }
);

/// A cancel with a job held at the gate stops it, delivers nothing of it, and leaves the key asked again a no-op; a
/// restart of that key delivers its field.
fn check_cancel_and_restart(service: &FieldService, gated: &Gated, restart: bool) {
    let sim = view(4.0);
    service.request(&sim, FULL);
    gated.wait_entered(1);
    service.cancel();
    let end = Instant::now() + WAIT;
    while gated.stopped.load(Ordering::SeqCst) == 0 {
        assert!(Instant::now() < end, "the cancel never stopped the job");
        std::thread::sleep(Duration::from_millis(1));
    }
    gated.release();
    assert!(service.wait_idle(WAIT));
    assert!(service.drain().is_empty(), "a cancelled job delivered");
    assert!(
        !service.request(&sim, FULL),
        "the same key asked again after a cancel started a job"
    );
    if restart {
        service.restart(&sim, FULL);
    } else {
        service.request(&sim, FULL);
    }
    let frames = frames_until_idle(service);
    let last = frames.last().expect("the restart started no job");
    assert_eq!(stored(last), &one_shot(&sim, FULL));
}

#[test]
fn a_cancel_stops_the_job_and_a_restart_starts_it_again() {
    let _one = serial();
    let gated = Gated::new(true);
    let service = FieldService::new(gated.clone());
    check_cancel_and_restart(&service, &gated, true);
}

validation::negative_control!(
    a_cancel_stops_the_job_and_a_restart_starts_it_again,
    "a request in a restart's place starts nothing for the same key",
    expected = "the restart started no job",
    {
        let _one = serial();
        let gated = Gated::new(true);
        let service = FieldService::new(gated.clone());
        check_cancel_and_restart(&service, &gated, false);
    }
);

// ---- One pass at the key's size, the one-shot's bit for bit. ------------------------------------------------------

fn check_one_pass(backend: Arc<dyn FieldBackend>) {
    let sim = panned(4.0, 0.125);
    let service = FieldService::new(backend);
    service.request(&sim, FULL);
    let frames = frames_until_idle(&service);
    assert_eq!(frames.len(), 1, "the job took more than one pass");
    let f = &frames[0];
    assert_eq!(f.size, FULL, "the pass is not at the key's size");
    let want = one_shot(&sim, FULL);
    assert_eq!(
        stored(f).bytes(),
        want.bytes(),
        "the pass's records are not the one-shot compute's"
    );
    assert_eq!(stored(f), &want, "the pass is not the one-shot compute's");
}

#[test]
fn a_job_is_one_pass_at_its_size_and_is_the_one_shot() {
    let _one = serial();
    check_one_pass(Arc::new(Cpu));
}

/// A backend whose pass has one sample's outcome changed.
#[cfg(feature = "controls")]
struct Perturbed;

#[cfg(feature = "controls")]
impl FieldBackend for Perturbed {
    fn field(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Field, FieldError> {
        Cpu.field(sim, size)
    }

    fn stored(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Stored, FieldError> {
        let mut s = Cpu.stored(sim, size)?;
        if size == FULL {
            let o = &mut s.field.outcomes[0];
            o.detail = o.detail.wrapping_add(1);
        }
        Ok(s)
    }
}

validation::negative_control!(
    a_job_is_one_pass_at_its_size_and_is_the_one_shot,
    "a backend that changes one outcome of the pass is not the one-shot compute",
    expected = "is not the one-shot compute's",
    {
        let _one = serial();
        check_one_pass(Arc::new(Perturbed));
    }
);

// ---- Measurements on the real backend. --------------------------------------------------------------------------

/// The horizon the measurement runs at: short, so a debug build finishes; the PR's numbers are a release build's at the
/// app's horizon, 50, given by `FIELD_SERVICE_HORIZON`.
fn measured_horizon() -> f64 {
    std::env::var("FIELD_SERVICE_HORIZON")
        .ok()
        .and_then(|h| h.parse().ok())
        .unwrap_or(10.0)
}

/// A small target to replace the stale one with, and a target the CPU backend takes long over, so a cancel finds it
/// marching.
const MEASURED_SMALL: [usize; 2] = [16, 16];
const HEAVY: [usize; 2] = [32, 32];

/// How long the heavy job is left to start marching before a newer key cancels it.
const MARCHING_AFTER: Duration = Duration::from_millis(50);

/// A stale job on the real CPU backend, cancelled while it marches, stops within `STOP_WITHIN`; the job's stop is
/// printed for the PR.
#[test]
fn the_cancel_stops_a_stale_job_promptly() {
    let _one = serial();
    let horizon = measured_horizon();
    let service = FieldService::new(Arc::new(Cpu));
    service.request(&view(horizon), HEAVY);
    std::thread::sleep(MARCHING_AFTER);
    let asked = Instant::now();
    service.request(&panned(horizon, 0.25), MEASURED_SMALL);
    assert!(service.wait_idle(WAIT));
    let latency = service
        .cancel_latency()
        .expect("the stale job never stopped");
    eprintln!(
        "horizon {horizon}: cancel latency {latency:?}, {:?} until the newer key's frames were in",
        asked.elapsed()
    );
    assert!(
        latency < STOP_WITHIN,
        "the stale job took {latency:?} to stop"
    );
}

validation::negative_control!(
    the_cancel_stops_a_stale_job_promptly,
    "a stale job nothing cancels runs on and is never timed as stopped",
    expected = "the stale job never stopped",
    {
        let _one = serial();
        let service = FieldService::faulty(Arc::new(Cpu), crate::field_service::Fault::NoCancel);
        service.request(&view(measured_horizon()), HEAVY);
        std::thread::sleep(MARCHING_AFTER);
        service.request(&panned(measured_horizon(), 0.25), MEASURED_SMALL);
        assert!(service.wait_idle(WAIT));
        service
            .cancel_latency()
            .expect("the stale job never stopped");
    }
);

// ---- A frame taken before a newer key is no longer current. -----------------------------------------------------

/// A frame is taken for `a`; `newer` then asks for another key. The frame names its key and is current only while no
/// newer key has come.
fn check_taken_frame_goes_stale(service: FieldService) {
    let _one = serial();
    let a = view(4.0);
    service.request(&a, SMALL);
    let frame = service.wait_frame(WAIT).expect("a frame");
    assert_eq!(
        frame.key,
        FieldKey {
            sim: a,
            size: SMALL
        }
    );
    assert!(
        service.is_current(&frame),
        "a frame of the key asked is current"
    );
    service.request(&panned(4.0, 0.25), SMALL);
    assert!(
        !service.is_current(&frame),
        "a frame taken before a newer key is still current"
    );
    assert!(service.wait_idle(WAIT));
}

#[test]
fn a_frame_taken_before_a_newer_key_is_not_current() {
    check_taken_frame_goes_stale(FieldService::new(Arc::new(Cpu)));
}

#[cfg(feature = "controls")]
validation::negative_control!(
    a_frame_taken_before_a_newer_key_is_not_current,
    "with the currency checks removed a frame of an older key is still current",
    expected = "a frame taken before a newer key is still current",
    {
        check_taken_frame_goes_stale(FieldService::faulty(
            Arc::new(Cpu),
            crate::field_service::Fault::NoStaleGuard,
        ));
    }
);

// ---- Errors come back typed, and the service lives on. ----------------------------------------------------------

/// A backend that panics at one horizon, as a lost device does, and computes at any other.
struct Panics;

impl FieldBackend for Panics {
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
        assert!(sim.horizon.t != 9.0, "the device was lost");
        Cpu.stored_until(sim, size, cancel)
    }
}

/// A refused key: a typed failure of that key's epoch, no frame, and a later key's job still runs.
fn check_refusal_is_typed(refuse: bool) {
    let _one = serial();
    let gated = Gated::refusing(false);
    let service = FieldService::new(if refuse { gated } else { Gated::new(false) });
    let a = view(4.0);
    service.request(&a, SMALL);
    assert!(service.wait_idle(WAIT));
    let failure = service
        .take_failure()
        .expect("no failure for the refused key");
    assert!(
        service.drain().is_empty(),
        "a refused key delivered a frame"
    );
    assert_eq!(
        failure.key,
        FieldKey {
            sim: a,
            size: SMALL
        }
    );
    assert!(matches!(failure.error, JobError::Refused(_)), "{failure}");
}

#[test]
fn a_refused_key_is_a_typed_failure() {
    check_refusal_is_typed(true);
}

validation::negative_control!(
    a_refused_key_is_a_typed_failure,
    "a backend that refuses nothing reports no failure",
    expected = "no failure for the refused key",
    {
        check_refusal_is_typed(false);
    }
);

/// A panicking backend is a `Lost` failure, not a dead service: the next key computes.
fn check_panic_is_typed(horizon: f64) {
    let _one = serial();
    let service = FieldService::new(Arc::new(Panics));
    service.request(&view(horizon), SMALL);
    assert!(service.wait_idle(WAIT));
    let failure = service
        .take_failure()
        .expect("no failure for the lost backend");
    assert!(matches!(failure.error, JobError::Lost(ref m) if m.contains("device was lost")));
    let ok = view(4.0);
    service.request(&ok, SMALL);
    let frame = service.wait_frame(WAIT).expect("the service lives on");
    assert_eq!(stored(&frame), &one_shot(&ok, SMALL));
}

#[test]
fn a_panicking_backend_is_a_typed_failure_and_the_service_lives_on() {
    check_panic_is_typed(9.0);
}

validation::negative_control!(
    a_panicking_backend_is_a_typed_failure_and_the_service_lives_on,
    "a backend that does not panic reports no failure",
    expected = "no failure for the lost backend",
    {
        check_panic_is_typed(8.0);
    }
);

/// The failure of a key a newer one replaced is dropped: nothing says the field failed when the key moved on.
fn check_stale_failure_dropped(service: FieldService, gated: &Gated) {
    let _one = serial();
    service.request(&view(4.0), SMALL);
    gated.wait_entered(1);
    service.request(&panned(4.0, 0.25), SMALL);
    gated.release();
    assert!(service.wait_idle(WAIT));
    assert!(
        service.take_failure().is_none(),
        "a failure of the older key was shown"
    );
}

#[test]
fn a_failure_of_an_older_key_is_dropped() {
    let gated = Gated::refusing(true);
    check_stale_failure_dropped(FieldService::new(gated.clone()), &gated);
}

#[cfg(feature = "controls")]
validation::negative_control!(
    a_failure_of_an_older_key_is_dropped,
    "with the currency checks removed the older key's failure is shown",
    expected = "a failure of the older key was shown",
    {
        let gated = Gated::refusing(true);
        let service =
            FieldService::faulty(gated.clone(), crate::field_service::Fault::NoStaleGuard);
        check_stale_failure_dropped(service, &gated);
    }
);

fn check_settle(use_cancel: bool) {
    let _one = serial();
    let (a, b) = (view(4.0), view(5.0));
    let service = FieldService::new(Arc::new(Cpu));
    assert!(service.request(&a, SMALL));
    if use_cancel {
        service.cancel();
    } else {
        service.settle(&b, SMALL);
    }
    assert!(service.wait_idle(WAIT), "the older job never stopped");
    assert!(service.drain().is_empty(), "a frame of the older key");
    assert!(!service.request(&b, SMALL), "the settled key starts a job");
    assert!(
        service.request(&a, SMALL),
        "the key it left does not compute"
    );
    assert!(service.wait_idle(WAIT));
}

#[test]
fn settle_holds_the_key_with_no_job_and_drops_the_older_one() {
    check_settle(false);
}

validation::negative_control!(
    settle_holds_the_key_with_no_job_and_drops_the_older_one,
    "cancel in place of settle leaves the older key the last, so the settled key starts a job",
    expected = "the settled key starts a job",
    check_settle(true)
);

// ---- Progress: the samples done over the samples to march. ------------------------------------------------------

fn check_progress_while_held(expected_total: u64) {
    let gated = Gated::new(true);
    let service = FieldService::new(gated.clone());
    assert_eq!(service.progress(), None, "an idle service reports progress");
    service.request(&view(4.0), FULL);
    gated.wait_entered(1);
    assert_eq!(
        service.progress(),
        Some((0, expected_total)),
        "a job held before its first sample has not the whole job's samples to march"
    );
    gated.release();
    frames_until_idle(&service);
    assert_eq!(service.progress(), None, "a finished job still reports");
}

#[test]
fn progress_is_the_jobs_samples_and_none_when_idle() {
    let _one = serial();
    // The job's samples: the 12 x 8 target's 96.
    check_progress_while_held(96);
}

validation::negative_control!(
    progress_is_the_jobs_samples_and_none_when_idle,
    "a total of another size is not the job's samples",
    expected = "has not the whole job's samples to march",
    {
        let _one = serial();
        check_progress_while_held(16);
    }
);

fn check_cpu_ticks(backend: &dyn FieldBackend) {
    let cancel = Cancel::default();
    cancel.expect(96);
    backend
        .stored_until(&view(4.0), FULL, &cancel)
        .expect("the march runs");
    assert_eq!(
        cancel.progress(),
        (96, 96),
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
