//! The hover trace: the pixel under the cursor, marched twice, its path projected onto the chart's plane
//! (trajectory_viewing §1, §3; principia_lines §8).
//!
//! **Two marches of one decode.** [`trace`] decodes the texel through the field's [`Marcher`]. The field's own march at
//! f32, a [`Tap`] on its sync boundaries, gives the outcome the pixel is coloured by, bit for bit, and says when the
//! march was cut. The line is of `computeIC`'s march at f64 ([`path`]): every step the integrator takes, each state
//! through the forward map `kernel::encode::project` onto the chart's `(q₁, q₂)`. Don't draw the line from the f32
//! march: it has a state per sync boundary only, and a fast path is a few long chords. The two paths part where a
//! chaotic pixel amplifies the f32 rounding ([`Trace::parts_at`]); the line is the exact trajectory, the colour the
//! field's.
//!
//! **The line** is smooth at the figure's scale: where two consecutive states are farther apart than the key's `gap` it
//! is read off the cubic Hermite through them (dense output), so no two points are more than `gap` apart in the key's
//! `view`. A state the chart does not show (no inverse, a clamped control), or a jump that stays too long at the
//! deepest halving, breaks the line ([`Trace::points`] holds `None`).
//!
//! **The budget and the stop.** A march under a boundary budget ends short where the budget is spent, and a march
//! whose stop flag is set ends at its next step; either leaves the trace [incomplete](Trace::complete), its outcome
//! unread, since the march was cut and decided nothing.
//!
//! **The worker** ([`HoverService`]): the same shape as the field service. One thread, one job at a time, the newest
//! request replacing the older one, whose march is told to stop at its next step; a trace is delivered only if its
//! request is still the current one.

use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::field::chart::Held;
use kernel::decode::descriptor::describe;
use kernel::decode::{Degenerate, Ic};
use kernel::detect::t0::t0;
use kernel::encode::encode;
use kernel::generated::links::Defaults;
use kernel::occupant::State;
use kernel::payload::STATE_DECODE_FAILED;
use kernel::stage::decode::DecodeOut;

use crate::contract::sample::Start;
use crate::contract::sim_config::{Links, Plane, SimConfig, Window};
use crate::field::occupant::bind;
use crate::field::record::Tap;
use crate::field::{FieldError, Marcher, Outcome};
use crate::precision::{march_key, state_of};
use path::{Collect, Line, Placer, Vertex};

pub mod blend;
pub mod path;
pub mod sample;

/// What a trace is of: the quad's sim key and size, the texel marched, and how far to march.
#[derive(Clone, Debug, PartialEq)]
pub struct HoverKey {
    /// The sim key of the quad the texel is in (`Quad::sim`): the field's own key.
    pub sim: SimConfig,
    /// The quad's size in texels, `[w, h]`.
    pub size: [usize; 2],
    /// The texel, `(x, y)`, `y` up from the bottom row.
    pub texel: [usize; 2],
    /// The most sync boundaries to march, or none for the whole march to the horizon.
    pub budget: Option<u32>,
    /// The farthest two consecutive points of the line may be apart on the plane: the figure's 2 px, in plane
    /// units. Compared bit for bit, so a front end quantises it.
    pub gap: f64,
    /// The plane rectangle the line is drawn smooth in, `[u₀, v₀, u₁, v₁]`: the figure's view, which a front end
    /// quantises. Beyond it the line is chords.
    pub view: [f64; 4],
    /// The state marched in place of the texel's decode, where the trace is of an orbit and not of a texel
    /// ([`orbit_key`]).
    pub start: Option<Start>,
}

/// Why a trace was not made.
#[derive(Clone, Debug, PartialEq)]
pub enum HoverError {
    /// The texel is not in the quad.
    OffQuad,
    /// The field refused the key or the decode.
    Field(FieldError),
    /// The f64 march's key or decode was refused.
    Compute(String),
}

impl HoverKey {
    /// The field the key's trace is a sample of, the words marched where `word`.
    fn marcher(&self, word: bool) -> Result<Marcher, FieldError> {
        let Some(start) = self.start else {
            return Marcher::new(&self.sim, self.size, word);
        };
        let ic = start.ic();
        let out = DecodeOut {
            ic,
            descriptor: describe(&ic),
            degenerate: start.degenerate(),
        };
        Marcher::with_source(&self.sim, self.size, word, Arc::new(move |_, _, _| out))
    }
}

impl std::fmt::Display for HoverError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::OffQuad => write!(f, "off the quad"),
            Self::Field(why) => why.fmt(f),
            Self::Compute(why) => write!(f, "{why}"),
        }
    }
}

impl std::error::Error for HoverError {}

impl From<FieldError> for HoverError {
    fn from(e: FieldError) -> Self {
        Self::Field(e)
    }
}

/// One texel's march and its path on the plane.
#[derive(Clone, Debug, PartialEq)]
pub struct Trace {
    /// The texel marched.
    pub texel: [usize; 2],
    /// The chart point (plane coordinates) the field decodes the texel at.
    pub uv: [f64; 2],
    /// The IC the field marches, the f32 it narrows its decode to, widened exactly: what the outcome is of.
    pub ic: Ic<f64>,
    /// The IC the path is of: the decode at f64, `computeIC`'s.
    pub ic64: Ic<f64>,
    /// Why that decode is degenerate, if it is.
    pub degenerate: Option<Degenerate>,
    /// The physical time of each sync boundary of the f64 march: 0, then each boundary reached, `index · quantum`.
    pub times: Vec<f64>,
    /// The f64 state at each of `times`.
    pub states: Vec<Ic<f64>>,
    /// The line on the plane `(u, v)`: the f64 march's every step, densified so no two points are farther apart than
    /// the key's `gap`; `None` where the line is broken (the path leaves the chart, or jumps).
    pub points: Vec<Option<[f64; 2]>>,
    /// The ink of each of `points`: 1 on the slice, falling to a floor off it.
    pub ink: Vec<f32>,
    /// Each sync boundary's place on the line: its time and the index into `points`.
    pub marks: Vec<(f64, usize)>,
    /// How the f32 march ended, the field's outcome for the texel; `None` where the march was cut short (a budget
    /// spent, a stop), which decided nothing.
    pub outcome: Option<Outcome>,
    /// Whether the march ran to its own end.
    pub complete: bool,
    /// The time of the first sync boundary at which the f32 march (the field's, the outcome's) and the f64 one (the
    /// line's) stand more than [`PART`] apart on the plane; none where they never do.
    pub parts_at: Option<f64>,
    /// How many pieces of the line stayed too far apart at the deepest halving, and so break it.
    pub seams: usize,
    /// The steps the f64 march took.
    pub steps: u64,
    /// The least distance between two bodies at any step of the f64 march.
    pub closest: f64,
    /// The F₂ word of the f32 march, the field's own stored word; none where the march was cut short, which decided
    /// nothing.
    pub word: Option<[u32; 4]>,
    /// The f64 march's states the line is drawn through.
    pub vertices: Vec<Vertex>,
}

impl Trace {
    /// This run's line on the plane `sim` shows, at `gap` in `view` (as [`HoverKey`]'s): no march is made, so a kept
    /// orbit follows every move of the plane.
    pub fn line_on(&self, sim: &SimConfig, gap: f64, view: [f64; 4]) -> Result<Line, HoverError> {
        let chart = Held::of(sim)?;
        placeable(&chart)?;
        Ok(path::line(&chart, &self.vertices, None, gap, view))
    }
}

/// The distance on the plane at which the f32 and f64 paths are said to have parted.
pub const PART: f64 = ledger::constants::TRACE_PART.number();

/// The state `s`, widened exactly, as an `Ic` for the forward map.
fn widen(s: &State<f32>) -> Ic<f64> {
    Ic {
        m: s.m.map(f64::from),
        r: s.r.map(|v| v.map(f64::from)),
        p: s.p.map(|v| v.map(f64::from)),
    }
}

/// `ic` through the forward map onto `chart`'s `(q₁, q₂)`: the plane's `(u, v)` where the chart shows the state.
/// Don't mark a state with no value by a NaN: it breaks the line, the same as a state the chart leaves.
pub fn plane_point(chart: &Held, ic: &Ic<f64>) -> Option<[f64; 2]> {
    chart.place(ic, None).at
}

/// Refuses a chart no trace is placed on, rather than placing its states wrongly.
fn placeable(chart: &Held) -> Result<(), HoverError> {
    if matches!(
        chart,
        Held::Latent(_) | Held::ThirdBody(_) | Held::SideRatio(_)
    ) {
        return Ok(());
    }
    Err(HoverError::Field(FieldError::Decode(
        "the hover trace places states on the latent chart, the third-body plane or the side-ratio plane only"
            .into(),
    )))
}

/// A run of the f64 march.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    /// Its states, the start first.
    pub vertices: Vec<Vertex>,
    /// The steps the march took.
    pub steps: u64,
    /// The least distance between two bodies at any step.
    pub closest: f64,
}

/// The run `computeIC` makes of `start` under `sim`: at most `budget` boundaries, while `stop` says no. A `degenerate`
/// decode the march refuses is its start alone.
pub fn run(
    start: &Ic<f64>,
    degenerate: Option<Degenerate>,
    sim: &SimConfig,
    budget: Option<u32>,
    stop: &dyn Fn() -> bool,
) -> Result<Run, HoverError> {
    let march = march_key(sim).map_err(|e| HoverError::Compute(e.0))?;
    let bound = bind(sim.integrator).map_err(|e| HoverError::Field(e.into()))?;
    let mut collect = Collect {
        vertices: vec![Vertex {
            t: Some(0.0),
            state: state_of(start),
        }],
        budget,
        boundaries: 0,
        steps: 0,
        closest: f64::INFINITY,
        cut: Cell::new(false),
        stop,
    };
    if t0(start, degenerate, &march.radius).state != STATE_DECODE_FAILED {
        (bound.march64)(start, &march, &mut collect);
    }
    Ok(Run {
        vertices: collect.vertices,
        steps: collect.steps,
        closest: collect.closest,
    })
}

/// What the f32 march's boundaries are recorded into, and what stops it.
struct Watch<'a> {
    chart: &'a Held,
    budget: Option<u32>,
    stop: &'a dyn Fn() -> bool,
    cut: Cell<bool>,
    points: Vec<Option<[f64; 2]>>,
}

impl Tap for Watch<'_> {
    fn boundary(&mut self, state: &State<f32>, _index: u32, _quantum: f32) {
        self.points.push(plane_point(self.chart, &widen(state)));
    }

    fn stop(&self) -> bool {
        let spent = self.budget.is_some_and(|b| self.points.len() >= b as usize);
        let stopped = spent || (self.stop)();
        if stopped {
            self.cut.set(true);
        }
        stopped
    }
}

/// The trace of `key`: the texel's march with its path, under `key.budget` boundaries and while `stop` says no.
///
/// Two marches: the field's own at f32, which gives the outcome the pixel is coloured by, and `computeIC`'s at f64,
/// which gives the line. They are the same march of the same decode, and part where a chaotic pixel amplifies the f32
/// rounding ([`Trace::parts_at`]); the line is the exact trajectory, the colour the field's.
pub fn trace(key: &HoverKey, stop: &dyn Fn() -> bool) -> Result<Trace, HoverError> {
    let [w, h] = key.size;
    let [x, y] = key.texel;
    if x >= w || y >= h {
        return Err(HoverError::OffQuad);
    }
    let i = y * w + x;
    let marcher = key.marcher(false)?;
    let chart = marcher.chart();
    placeable(chart)?;
    let mut watch = Watch {
        chart,
        budget: key.budget,
        stop,
        cut: Cell::new(false),
        points: Vec::new(),
    };
    let (outcome, narrowed) = marcher.traced(i, &mut watch)?;
    let complete = !watch.cut.get();
    let ic = widen(&State {
        m: narrowed.m,
        r: narrowed.r,
        p: narrowed.p,
    });
    let decoded = marcher.decoded(i)?;
    // A side-ratio pixel past the collinear edge decodes to a fixed state that is not the pixel's: a trace of it would
    // start at that state's own ratios, a system the pixel does not show.
    if matches!(chart, Held::SideRatio(_))
        && decoded.degenerate == Some(Degenerate::InvariantInfeasible)
    {
        return Err(HoverError::Field(FieldError::Decode(
            "the sides at this pixel close no triangle".into(),
        )));
    }
    let ic64 = decoded.ic;
    let run = run(&ic64, decoded.degenerate, &key.sim, key.budget, stop)?;
    let uv = marcher.uv(i);
    // Don't start at the texel where its state's encode is elsewhere (a held `L_z` moves the momenta, another link
    // reads them otherwise): every later state is placed by its encode, so the first piece would never close and the
    // line would break there.
    let start = path::projected(chart, &encode::<Defaults, f64>(&ic64))
        .filter(|p| p.placed && path::distance(p.point, uv) <= libm::sqrt(f64::EPSILON))
        .map(|_| uv);
    let line = path::line(chart, &run.vertices, start, key.gap, key.view);
    let boundaries: Vec<&Vertex> = run.vertices.iter().filter(|v| v.t.is_some()).collect();
    let times: Vec<f64> = boundaries.iter().filter_map(|v| v.t).collect();
    let states: Vec<Ic<f64>> = boundaries.iter().map(|v| path::ic_of(&v.state)).collect();
    // The f32 march's boundary `k` against the f64's, both on the plane.
    let parts_at = watch.points.iter().enumerate().find_map(|(k, p32)| {
        let (_, at) = line.marks.get(k + 1)?;
        let (p, q) = (p32.as_ref()?, line.points.get(*at)?.at.as_ref()?);
        let apart = libm::hypot(p[0] - q[0], p[1] - q[1]) > PART;
        apart.then(|| times[k + 1])
    });
    let (points, ink) = line.points.iter().map(|p| (p.at, p.ink)).unzip();
    // The word is the field's: a second march of the same texel that carries it, run only where the first ran to its
    // end (a trace cut short by the budget or a newer request has no use for it, and the cursor moving pays nothing).
    let word = if complete {
        Some(key.marcher(true)?.sample(i)?.1.word)
    } else {
        None
    };
    Ok(Trace {
        texel: key.texel,
        uv,
        ic,
        ic64,
        degenerate: decoded.degenerate,
        times,
        states,
        points,
        ink,
        marks: line.marks,
        outcome: complete.then_some(outcome),
        complete,
        parts_at,
        seams: line.seams,
        steps: run.steps,
        closest: run.closest,
        word,
        vertices: run.vertices,
    })
}

/// The key of the trace of the IC `z`: a one-texel field whose only sample decodes to `z`, on its own plane, so the key
/// is the same whatever plane `sim` shows. Its plane line is not drawn, so it is read at a gap no pair of points
/// exceeds ([`Trace::line_on`] draws it). `z` is rounded once to f32, as the field's chart is.
pub fn ic_key(sim: &SimConfig, z: [f64; 8]) -> Result<HoverKey, HoverError> {
    // `z` is a latent point, set as the plane's origin: a chart that does not read the plane would march its window's
    // centre instead and say it was `z`.
    if sim.chart.id != crate::contract::sim_config::ChartId::Latent {
        return Err(HoverError::Field(FieldError::Decode(
            "an initial condition is a latent point; it is traced on the latent chart only".into(),
        )));
    }
    let unit = |k: usize| std::array::from_fn(|i| if i == k { 1.0 } else { 0.0 });
    let mut sim = sim.keyed();
    sim.chart.window = Window::SQUARE;
    sim.plane = Plane {
        z0: z,
        q1: unit(0),
        q2: unit(1),
    };
    Ok(HoverKey {
        sim,
        size: [1, 1],
        texel: [0, 0],
        budget: None,
        gap: f64::MAX,
        view: [0.0, 0.0, 1.0, 1.0],
        start: None,
    })
}

/// The key of the trace of a kept or pinned orbit, from its sample's `start`. Nothing the view decodes by is in it, so
/// no plane, link or hold makes it another orbit. Refused where the start is not finite: such a key equals nothing, not
/// even itself, and would be asked for again every frame.
pub fn orbit_key(sim: &SimConfig, start: &Start) -> Result<HoverKey, HoverError> {
    if !start.is_finite() {
        return Err(HoverError::Field(FieldError::Decode(
            "the orbit's start is not finite".into(),
        )));
    }
    let mut key = ic_key(sim, [0.0; 8])?;
    key.sim.links = Links::defaults();
    key.sim.chart.lz_star = None;
    key.start = Some(*start);
    Ok(key)
}

/// The trace of the IC `z` (`computeIC`, trajectory_viewing §1): the same marches as a texel's, of [`ic_key`]'s field.
pub fn trace_ic(
    sim: &SimConfig,
    z: [f64; 8],
    stop: &dyn Fn() -> bool,
) -> Result<Trace, HoverError> {
    trace(&ic_key(sim, z)?, stop)
}

/// What a worker runs for a key: [`trace`] in the service, a test's own where it needs one.
pub type Runner =
    dyn Fn(&HoverKey, &dyn Fn() -> bool) -> Result<Trace, HoverError> + Send + Sync + 'static;

/// A delivered trace with the key and request it answers.
#[derive(Clone, Debug)]
pub struct Delivered {
    /// The key it is for.
    pub key: HoverKey,
    /// The request's number.
    pub epoch: u64,
    /// The trace, or why there is none.
    pub result: Result<Trace, HoverError>,
}

struct Job {
    key: HoverKey,
    epoch: u64,
}

#[derive(Default)]
struct Inner {
    /// The key last requested.
    last: Option<HoverKey>,
    /// The count of requests and clears: a trace of an older epoch is never delivered.
    epoch: u64,
    /// The job waiting for the worker: only ever the newest.
    waiting: Option<Job>,
    /// The epoch the worker is running, if it is running one.
    running: Option<u64>,
    /// The newest delivery not yet taken.
    ready: Option<Delivered>,
    shutdown: bool,
}

struct Shared {
    state: Mutex<Inner>,
    changed: Condvar,
    /// `Inner::epoch`, readable by the march every step without the lock.
    live: AtomicU64,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.state.lock().expect("the hover service's lock")
    }
}

/// The hover worker ([the module](self)).
pub struct HoverService {
    shared: Arc<Shared>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl Default for HoverService {
    fn default() -> Self {
        Self::with_runner(Arc::new(trace))
    }
}

impl HoverService {
    /// A service tracing with [`trace`].
    pub fn new() -> Self {
        Self::default()
    }

    /// A service running `runner` for each key: a test's.
    pub fn with_runner(runner: Arc<Runner>) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::default(),
            changed: Condvar::new(),
            live: AtomicU64::new(0),
        });
        let worker = {
            let shared = Arc::clone(&shared);
            std::thread::Builder::new()
                .name("principia-hover".into())
                .spawn(move || work(&shared, runner.as_ref()))
                .expect("the hover service's worker thread")
        };
        Self {
            shared,
            worker: Some(worker),
        }
    }

    /// Asks for the trace of `key`: a job starts, the older one told to stop, where the key differs from the last
    /// request's; nothing happens where it is the same. Whether a job started. Never blocks.
    pub fn request(&self, key: &HoverKey) -> bool {
        let mut st = self.shared.lock();
        if st.last.as_ref() == Some(key) {
            return false;
        }
        st.last = Some(key.clone());
        st.epoch += 1;
        self.shared.live.store(st.epoch, Ordering::Release);
        st.ready = None;
        let epoch = st.epoch;
        st.waiting = Some(Job {
            key: key.clone(),
            epoch,
        });
        drop(st);
        self.shared.changed.notify_all();
        true
    }

    /// The cursor left: the march in hand is told to stop, nothing is delivered, and the same key asked again starts a
    /// job.
    pub fn clear(&self) {
        let mut st = self.shared.lock();
        st.last = None;
        st.epoch += 1;
        self.shared.live.store(st.epoch, Ordering::Release);
        st.waiting = None;
        st.ready = None;
        drop(st);
        self.shared.changed.notify_all();
    }

    /// The trace delivered since the last call, if it still answers the current request.
    pub fn take(&self) -> Option<Delivered> {
        let mut st = self.shared.lock();
        let ready = st.ready.take()?;
        (ready.epoch == st.epoch).then_some(ready)
    }

    /// Whether a job is waiting or running, or its trace is delivered and not yet taken, so the front end keeps drawing
    /// until its trace is in. Don't drop the delivered one: the worker clears `running` and sets `ready` in one step, so
    /// a frame that took nothing just before would then read the service as idle with the trace never drawn.
    pub fn busy(&self) -> bool {
        let st = self.shared.lock();
        st.waiting.is_some() || st.running.is_some() || st.ready.is_some()
    }

    /// Waits up to `timeout` for the worker to have no job; whether it has none: the tests'.
    pub fn wait_idle(&self, timeout: Duration) -> bool {
        let end = Instant::now() + timeout;
        let mut st = self.shared.lock();
        while st.waiting.is_some() || st.running.is_some() {
            let Some(left) = end.checked_duration_since(Instant::now()) else {
                return false;
            };
            st = self
                .shared
                .changed
                .wait_timeout(st, left)
                .expect("the hover service's lock")
                .0;
        }
        true
    }
}

impl Drop for HoverService {
    fn drop(&mut self) {
        {
            let mut st = self.shared.lock();
            st.shutdown = true;
            st.epoch += 1;
            self.shared.live.store(st.epoch, Ordering::Release);
        }
        self.shared.changed.notify_all();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// The worker's loop: take the newest job, run it with a stop that reads the epoch, deliver where it is still current.
fn work(shared: &Shared, runner: &Runner) {
    loop {
        let job = {
            let mut st = shared.lock();
            loop {
                if st.shutdown {
                    return;
                }
                if let Some(job) = st.waiting.take() {
                    st.running = Some(job.epoch);
                    break job;
                }
                st = shared.changed.wait(st).expect("the hover service's lock");
            }
        };
        let stale = || shared.live.load(Ordering::Acquire) != job.epoch;
        let result =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| runner(&job.key, &stale)));
        let mut st = shared.lock();
        st.running = None;
        if st.epoch == job.epoch {
            if let Ok(result) = result {
                st.ready = Some(Delivered {
                    key: job.key,
                    epoch: job.epoch,
                    result,
                });
            }
        }
        drop(st);
        shared.changed.notify_all();
    }
}

#[cfg(test)]
mod tests;
