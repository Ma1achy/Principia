//! The GPU source as a queue: how many quads are on the device at once, which delivery is whose, and what becomes of a
//! job the view has left. The device is the host's lanes ([`OnCpu`]) behind a gate, so the tests say when each round ends.
//!
//! Pass criteria, written before the runs:
//!
//! - Of eight quads submitted, the register's number march at once and never one more, that number in 1 to 4; none of
//!   the calls holds the caller. Control: a source of one worker more.
//! - The eight let go newest first come back each under its own job with its own quad's samples, bit for bit what the
//!   survey marches of the request alone. Control: the deliveries taken for the requests' in the order they finish.
//! - A job cancelled while its round is on the device is never delivered, the other in flight is, and the source is then
//!   idle. Control: the cancel not sent.
//! - A job of the plane before that nobody cancelled is delivered whole. It is kept at no cost, so of three quads in a
//!   cache with room for two it is the one let go though it came last but one, and no cell of the new plane is drawn from
//!   it. Controls: kept at its full cost, the new plane's quad goes instead; a key without its plane, the quad is drawn.

use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use super::{gpu_source, KeptRun, Marched, OnCpu, SurveyField, SurveyRun};
use crate::contract::sim_config::{Horizon, Integrator, SimConfig, Window};
use crate::field::{Cancel, FieldBackend, FieldError, Stored};
use crate::field_service::Body;
use crate::first_slice::{MarchKey, Quad as SliceQuad};
use crate::flat_grid::Slots;
use crate::quadtree::cache::{quad_bytes, Cost, QuadCache, QuadKey, Source};
use crate::quadtree::device::{Device, Gpu, ModuleHash};
use crate::quadtree::draw::draw_list;
use crate::quadtree::march::Threaded;
use crate::quadtree::planner::{kept_cost, superseded, Delivery, JobId, QuadSource, Request};
use crate::quadtree::{Quad, QuadAddress};
use kernel::chart::Latent;
use ledger::constants::GPU_JOBS_IN_FLIGHT;

const WAIT: Duration = Duration::from_secs(120);

/// How long a count is watched for one more.
const SETTLE: Duration = Duration::from_millis(100);

/// The longest a call that must not wait may take.
const PROMPT: Duration = Duration::from_millis(250);

const N: usize = 4;

/// The plane `z_α × z_β` at zero tilts through `z_α = offset` on the third axis.
fn plane(offset: f32) -> SimConfig {
    let e = |k: usize| core::array::from_fn(|i| if i == k { 1.0f32 } else { 0.0 });
    let quad = SliceQuad {
        chart: Latent {
            z0: core::array::from_fn(|i| if i == 2 { offset } else { 0.0 }),
            q1: e(0),
            q2: e(1),
        },
        window: Window::SQUARE,
        size: [1, 1],
    };
    SimConfig {
        horizon: Horizon::at(2.0),
        ..quad.sim_key()
    }
}

fn gpu() -> Device {
    Gpu::web("test", "host-lanes", ModuleHash::of("fn main() {}"))
}

fn at(level: i32, i: i32, j: i32) -> QuadAddress {
    QuadAddress { level, i, j }
}

fn request(anchor: &SimConfig, address: QuadAddress) -> Request {
    let quad = Quad { address, n: N };
    Request {
        quad,
        sim: quad.sim(anchor),
        key: QuadKey::from(anchor, &quad, Source::Real(gpu())),
        checker: None,
    }
}

/// The quads on the device: who came, who was let go, and the most marching at once.
#[derive(Default)]
struct Rounds {
    came: usize,
    inside: usize,
    most: usize,
    let_go: Vec<usize>,
    open: bool,
}

/// The host's lanes, each quad's march held at its start until the test lets it go. A quad let go is held no more: its
/// march reaches a landing further on in two goes, to count the last interval's steps, and each comes here.
#[derive(Clone, Default)]
struct Gate(Arc<(Mutex<Rounds>, Condvar)>);

impl Gate {
    /// `march` once the quad is let go, the quad inside until it is over. `quad` is its place among those that came,
    /// given to it the first time.
    fn through<T>(&self, quad: &mut Option<usize>, march: impl FnOnce() -> T) -> T {
        let (rounds, changed) = &*self.0;
        let mut r = rounds.lock().expect("the gate");
        let me = *quad.get_or_insert(r.came);
        r.came = r.came.max(me + 1);
        r.inside += 1;
        r.most = r.most.max(r.inside);
        while !r.open && !r.let_go.contains(&me) {
            r = changed.wait(r).expect("the gate");
        }
        drop(r);
        let marched = march();
        self.change(|r| r.inside -= 1);
        marched
    }

    fn change(&self, f: impl FnOnce(&mut Rounds)) {
        f(&mut self.0 .0.lock().expect("the gate"));
        self.0 .1.notify_all();
    }

    fn look<T>(&self, f: impl FnOnce(&Rounds) -> T) -> T {
        f(&self.0 .0.lock().expect("the gate"))
    }

    /// Waits until `n` marches have come.
    fn until_came(&self, n: usize) {
        let begun = Instant::now();
        while self.look(|r| r.came) < n {
            assert!(begun.elapsed() < WAIT, "fewer than {n} quads march at once");
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

/// Opened on the way out, or a failed test's workers would hold its source's drop for good.
struct Opens(Gate);

impl Drop for Opens {
    fn drop(&mut self) {
        self.0.change(|r| r.open = true);
    }
}

impl SurveyRun for Gate {
    fn run(
        &self,
        key: &MarchKey,
        integrator: Integrator,
        slots: &Slots,
        cancel: &Cancel,
    ) -> Result<Option<Marched>, FieldError> {
        self.through(&mut None, || OnCpu.run(key, integrator, slots, cancel))
    }

    fn keep(
        &self,
        key: &MarchKey,
        integrator: Integrator,
        slots: Slots,
    ) -> Result<Box<dyn KeptRun>, FieldError> {
        Ok(Box::new(Gated {
            run: OnCpu.keep(key, integrator, slots)?,
            gate: self.clone(),
            quad: None,
        }))
    }
}

struct Gated {
    run: Box<dyn KeptRun>,
    gate: Gate,
    quad: Option<usize>,
}

impl KeptRun for Gated {
    fn run_to(
        &mut self,
        key: &MarchKey,
        checker: Option<(u32, u32)>,
        cancel: &Cancel,
    ) -> Result<Option<Marched>, FieldError> {
        let run = &mut self.run;
        self.gate
            .through(&mut self.quad, || run.run_to(key, checker, cancel))
    }

    fn bytes(&self) -> usize {
        self.run.bytes()
    }

    #[cfg(feature = "controls")]
    fn forget_carried(&mut self) -> Result<(), FieldError> {
        self.run.forget_carried()
    }

    #[cfg(feature = "controls")]
    fn restop(&mut self, slots: usize, k: u32) {
        self.run.restop(slots, k);
    }
}

/// The next delivery.
fn next(source: &mut Threaded) -> Delivery {
    let begun = Instant::now();
    loop {
        if let Some(d) = source.poll(1).pop() {
            return d;
        }
        assert!(begun.elapsed() < WAIT, "a quad was never delivered");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn stored(delivery: Delivery) -> Stored {
    match delivery.result.expect("the quad is computed") {
        Body::Stored(s) => s,
        Body::Outcomes { why, .. } => panic!("no records: {why}"),
    }
}

/// The registered number of quads the source may have on the device.
fn limit() -> usize {
    GPU_JOBS_IN_FLIGHT.number() as usize
}

fn eight(anchor: &SimConfig) -> Vec<Request> {
    (0..8)
        .map(|q| request(anchor, at(2, q % 4, q / 4)))
        .collect()
}

fn check_bound(source: fn(SurveyField<Gate>) -> Threaded) {
    assert!((1..=4).contains(&limit()), "the register's number");
    let gate = Gate::default();
    let mut source = source(SurveyField::new(gate.clone()));
    let _open = Opens(gate.clone());
    let call = Instant::now();
    let jobs: Vec<_> = eight(&plane(0.0))
        .iter()
        .map(|r| source.submit(r))
        .collect();
    assert!(source.poll(8).is_empty() && source.busy());
    assert!(call.elapsed() < PROMPT, "a call waited for the device");
    gate.until_came(limit());
    std::thread::sleep(SETTLE);
    for _ in 0..jobs.len() {
        // The oldest inside let go, a waiting one takes its place.
        gate.change(|r| r.let_go.push(r.let_go.len()));
        next(&mut source);
    }
    let most = gate.look(|r| r.most);
    println!(
        "queue: {most} quads at once at most, the register's {}",
        limit()
    );
    assert_eq!(
        most,
        limit(),
        "more quads on the device than the register's"
    );
    assert!(!source.busy());
}

#[test]
fn no_more_quads_march_at_once_than_the_registers_number() {
    check_bound(|field| gpu_source(field, gpu()));
}

validation::negative_control!(
    no_more_quads_march_at_once_than_the_registers_number,
    "a source of one worker more",
    expected = "more quads on the device than the register's",
    {
        check_bound(|field| Threaded::keyed(Arc::new(field), limit() + 1, gpu()));
    }
);

/// `whose` is the request a delivery is held to: its place among the deliveries, and its job.
fn check_own(whose: fn(usize, JobId, &[JobId]) -> usize) {
    let gate = Gate::default();
    let mut source = gpu_source(SurveyField::new(gate.clone()), gpu());
    let _open = Opens(gate.clone());
    let requests = eight(&plane(0.0));
    let jobs: Vec<_> = requests.iter().map(|r| source.submit(r)).collect();
    gate.until_came(limit());
    let mut order = Vec::new();
    for place in 0..jobs.len() {
        // The newest inside goes first, and is delivered before the next is let go.
        gate.until_came((limit() + place).min(jobs.len()));
        gate.change(|r| {
            let newest = (0..r.came).rev().find(|i| !r.let_go.contains(i));
            r.let_go.extend(newest);
        });
        let delivery = next(&mut source);
        let q = whose(place, delivery.job, &jobs);
        order.push(delivery.job);
        let got = stored(delivery);
        let want = SurveyField::new(OnCpu)
            .stored(&requests[q].sim, [N; 2])
            .expect("the quad alone");
        assert!(
            got.field == want.field && got.records == want.records,
            "a delivery holds another quad's samples"
        );
    }
    println!("queue: delivered {order:?} of {jobs:?}");
    assert_ne!(order, jobs, "nothing finished out of order");
    let alone = |r: &Request| SurveyField::new(OnCpu).stored(&r.sim, [N; 2]);
    let two = [&requests[0], &requests[7]].map(|r| alone(r).expect("the quad alone").records);
    assert!(two[0] != two[1], "the fixture's quads are alike");
}

#[test]
fn quads_that_finish_out_of_order_are_each_their_own() {
    check_own(|_, job, jobs| {
        jobs.iter()
            .position(|j| *j == job)
            .expect("a job submitted")
    });
}

validation::negative_control!(
    quads_that_finish_out_of_order_are_each_their_own,
    "the deliveries taken for the requests' in the order they finish",
    expected = "a delivery holds another quad's samples",
    {
        check_own(|place, _, _| place);
    }
);

fn check_cancelled(cancel: fn(&mut Threaded, JobId)) {
    let gate = Gate::default();
    let mut source = gpu_source(SurveyField::new(gate.clone()), gpu());
    let _open = Opens(gate.clone());
    let anchor = plane(0.0);
    let left = source.submit(&request(&anchor, at(1, 0, 0)));
    let stays = source.submit(&request(&anchor, at(1, 1, 0)));
    gate.until_came(2);
    let call = Instant::now();
    cancel(&mut source, left);
    assert!(call.elapsed() < PROMPT, "a cancel waited for the device");
    gate.change(|r| r.open = true);
    let begun = Instant::now();
    let mut came = Vec::new();
    while source.busy() {
        came.extend(source.poll(8).into_iter().map(|d| d.job));
        assert!(begun.elapsed() < WAIT, "the source never came to rest");
        std::thread::sleep(Duration::from_millis(1));
    }
    std::thread::sleep(SETTLE);
    came.extend(source.poll(8).into_iter().map(|d| d.job));
    assert_eq!(came, [stays], "a cancelled job was delivered");
}

#[test]
fn a_job_cancelled_on_the_device_is_never_delivered() {
    check_cancelled(|source, job| source.cancel(job));
}

validation::negative_control!(
    a_job_cancelled_on_the_device_is_never_delivered,
    "the cancel not sent",
    expected = "a cancelled job was delivered",
    {
        check_cancelled(|_, _| {});
    }
);

/// `cost_of` is what a delivered quad is kept at, `key_of` the key a cell of the new plane is looked up by.
fn check_left_plane(
    cost_of: fn(&QuadKey, Option<&QuadKey>, Cost) -> Cost,
    key_of: fn(&Request, &Request) -> QuadKey,
) {
    let gate = Gate::default();
    let mut source = gpu_source(SurveyField::new(gate.clone()), gpu());
    let _open = Opens(gate.clone());
    let (root, before, now) = (at(0, 0, 0), plane(0.0), plane(0.25));
    let old = request(&before, root);
    source.submit(&old);
    gate.until_came(1);
    // The view moves; the old plane's job is not cancelled.
    let new = request(&now, root);
    assert!(superseded(&old.key, &new.key) && !superseded(&new.key, &new.key));
    gate.change(|r| r.open = true);
    let left = next(&mut source);
    let spent = left.cost;
    assert!(spent.job_ms > 0.0, "a delivery with no cost");
    let mut cache = QuadCache::with_budget(2 * quad_bytes(N));
    let child = request(&now, at(1, 0, 0));
    let take = |source: &mut Threaded, r: &Request| {
        source.submit(r);
        stored(next(source))
    };
    // The new plane's quads cost less than the left one's, so only what the left one is kept at decides.
    let cheap = Cost::from_zero(spent.job_ms / 2.0);
    let body = Body::Stored(take(&mut source, &child));
    assert!(cache.insert_costed(child.key.clone(), body, cheap));
    let body = Body::Stored(stored(left));
    let kept = cost_of(&old.key, Some(&new.key), spent);
    assert!(cache.insert_costed(old.key.clone(), body, kept));
    let cells = [root];
    let drawn = draw_list(&cells, &cache, &|_| key_of(&old, &new));
    assert!(drawn.is_empty(), "a quad of the plane left is drawn");
    let body = Body::Stored(take(&mut source, &new));
    assert!(cache.insert_costed(new.key.clone(), body, cheap));
    assert!(
        !cache.contains(&old.key) && cache.contains(&child.key) && cache.contains(&new.key),
        "a quad of the plane left outlives one of the view's"
    );
    assert_eq!(draw_list(&cells, &cache, &|_| new.key.clone()).len(), 1);
}

#[test]
fn a_quad_of_a_plane_left_is_never_drawn_and_is_the_first_let_go() {
    check_left_plane(kept_cost, |_, new| new.key.clone());
}

validation::negative_control!(
    a_quad_of_a_plane_left_is_never_drawn_and_is_the_first_let_go,
    "the quad kept at its full cost",
    expected = "a quad of the plane left outlives one of the view's",
    {
        check_left_plane(|_, _, cost| cost, |_, new| new.key.clone());
    }
);

/// The second control: a key that forgets the plane.
#[cfg(feature = "controls")]
mod drawn_by_a_key_without_its_plane {
    use super::*;

    validation::negative_control!(
        a_quad_of_a_plane_left_is_never_drawn_and_is_the_first_let_go,
        "cells looked up by a key without its plane",
        expected = "a quad of the plane left is drawn",
        {
            check_left_plane(kept_cost, |old, _| old.key.clone());
        }
    );
}
