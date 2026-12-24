//! The planner: which quads to ask for, in what order, and which jobs to drop; and the seam the quads come through.
//!
//! **Pure.** Time and the pointer are inputs, never read: [`plan`] is a function of the [`Camera`], the [`Settings`],
//! the quads the view wants, what the cache holds and the jobs in flight. The same inputs give the same [`Plan`] on
//! every platform and in the browser, which is what lets one test guard both backends.
//!
//! **The seam** ([`QuadSource`]): `submit` a [`Request`] for a [`JobId`], `poll` for what has finished, `cancel` a job.
//! A source has no clock: a poll is a unit of work, and `budget` bounds the deliveries one poll hands back. The real
//! march ([`Threaded`](super::march::Threaded) on worker threads, [`Stepped`](super::march::Stepped) on the calling
//! thread) and the [`StandIn`] are sources, each holding several jobs at once; the planner does not know which it is
//! feeding.
//!
//! **Priority** (`P_quad`, the scheduler contract's Part 6): `w_v·P_visible + w_z·P_zoom + w_c·P_complexity +
//! w_f·P_focus`. `P_visible` is 1 for a quad any of which is in the view and 0 for a margin quad, so margin quads
//! rank last; don't make it the visible fraction: with no pointer the order must be [`Grid::centre_first`](super::grid::Grid::centre_first).
//! `P_zoom` is 1 for a quad at the screen's level; `P_complexity` is what the wanted quad carries (0 where unknown);
//! `P_focus = 1 / (1 + (d / r_f)²)` with `d` the distance of the quad's centre from the focus, in view widths.
//! The focus is the pointer where foveation is on and the pointer is in the view, else the view's centre. Ties go to the
//! nearer the view's centre, then the lower row, then the lower column: with no pointer the order is [`Grid::centre_first`](super::grid::Grid::centre_first).
//!
//! **Foveation** is an option, not a navigation: on, quads under the pointer go first and, while the camera has not
//! rested, the periphery is asked for coarser, one level per `r_f` of distance, at most [`Settings::max_drop`] below the
//! screen's level; at rest every quad is at the screen's level. Don't read the pointer anywhere but [`Camera::pointer`].

use super::cache::{Cost, QuadCache, QuadKey, Source};
use super::device::Device;
use super::{Quad, QuadAddress};
use crate::checkerboard::Checker;
use crate::contract::sim_config::SimConfig;
use crate::field::{Field, FieldError, Outcome};
use crate::field_service::Body;

/// A job a source holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct JobId(pub u64);

/// A quad to compute: what the source is asked for.
#[derive(Clone, Debug)]
pub struct Request {
    /// The quad.
    pub quad: Quad,
    /// The sim key the quad is computed under: the anchor's, the quad's window applied.
    pub sim: SimConfig,
    /// The cache key the result is kept under.
    pub key: QuadKey,
    /// The checkerboard the job marches half the quad's texels by (`crate::checkerboard`): set exactly where the key is
    /// [`QuadKey::checkered`], in the texels of the body the key holds ([`Checker::of_image`]).
    pub checker: Option<Checker>,
}

impl Request {
    /// The supersampling copy the source marches ([`QuadKey::copy`]): every texel at its centre moved by that copy's
    /// offset. A source that ignores it delivers copy 0 under copy `k`'s key.
    pub fn copy(&self) -> u32 {
        self.key.copy
    }

    /// The landing the source marches to ([`QuadKey::landing`]), `None` the horizon's own top. A source that ignores
    /// it delivers the horizon's records under an earlier landing's key.
    pub fn landing(&self) -> Option<u32> {
        self.key.landing
    }
}

/// One finished job.
#[derive(Clone, Debug)]
pub struct Delivery {
    /// The job.
    pub job: JobId,
    /// The whole quad, or why there is none.
    pub result: Result<Body, String>,
    /// What the quad took to compute, which the cache weighs its eviction by; nothing for a failure.
    pub cost: Cost,
}

/// Where quads come from. No clock: `poll` is a unit of work, not a span of time.
pub trait QuadSource {
    /// Starts a job for `request`.
    fn submit(&mut self, request: &Request) -> JobId;
    /// Takes the jobs finished since the last poll, at most `budget` of them, oldest first; also gives the source its
    /// unit of work. A job cancelled is never delivered.
    fn poll(&mut self, budget: usize) -> Vec<Delivery>;
    /// Drops `job`: nothing is delivered for it, and a pass in hand stops.
    fn cancel(&mut self, job: JobId);
    /// Whether a job is held or a result waits to be polled, so a front end keeps drawing until its quads are in.
    fn busy(&self) -> bool;
    /// What the source computes on: the device its quads are keyed on. Don't give this a default: a GPU source that
    /// forgot it would be keyed as the CPU and serve its quads to a CPU view.
    fn device(&self) -> Device;
    /// What marches the quads, for a march beside the planner's on the same device ([`crate::dispatch::measure`]); `None`
    /// where it has no backend a thread may call.
    fn backend(&self) -> Option<std::sync::Arc<dyn crate::field::FieldBackend>> {
        None
    }
    /// The time a frame may spend on the source's work, `None` for best effort: a source that marches on the calling
    /// thread spends about this a poll; one on worker threads ignores it.
    fn set_frame_budget(&mut self, _budget: Option<std::time::Duration>) {}
    /// The samples done and to march, `(done, total)`, summed over the jobs held; none where there is nothing to
    /// count, as a source with no march has none.
    fn progress(&self) -> Option<(u64, u64)> {
        None
    }

    /// Keeps the marches of the quad copies `wanted` names (their landings and checkering not read) between landings and
    /// drops the rest. `wanted` is most useful first ([`super::keep::order`]): a source whose marches pass its budget
    /// drops from the end. A source that keeps none ignores it, as the default does.
    fn keep(&mut self, _wanted: &[QuadKey]) {}

    /// What the jobs finished since the last call marched, and what is kept now. Nothing by default.
    fn marched(&mut self) -> MarchCount {
        MarchCount::default()
    }

    /// Whether a checkered request is marched as its checker says, the off phase held one landing behind
    /// (`crate::checkerboard`). A source that keeps no march between jobs (the stepped march) is never asked checkered:
    /// it would march the whole landing under a checkered key, and fill in by marching it again from 0.
    fn checkers(&self) -> bool {
        false
    }
}

/// What a source's jobs marched ([`QuadSource::marched`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MarchCount {
    /// Landings marched, summed over the jobs: a job that went on from landing `a` to `b` counts `b − a`, one marched
    /// from 0 to `b` counts `b` (the horizon's own counts 0 where the source does not know its top).
    pub landings: u64,
    /// Jobs that went on from a kept march.
    pub continued: u64,
    /// Jobs marched from 0.
    pub from_zero: u64,
    /// Jobs whose quad lies wholly outside its chart's domain, labelled and not marched (`super::domain`).
    pub skipped: u64,
    /// The marches kept now.
    pub kept: usize,
    /// The bytes they hold, as each was after its last job.
    pub kept_bytes: usize,
    /// Marches dropped for the budget: each quad copy marches from 0 when it is next asked for.
    pub over_budget: u64,
    /// Texels the jobs that landed delivered, summed over the jobs.
    pub texels: u64,
    /// Of those, the texels that marched to the job's landing; the rest the checkerboard held one landing behind.
    pub texels_marched: u64,
    /// The most landings one texel went on in one job that went on from a kept march: 1 where every texel marches one
    /// landing at a time.
    pub max_step: u32,
}

/// What the camera shows, in the anchor plane's coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// The view's rectangle, `[u₀, v₀, u₁, v₁]`.
    pub view: [f64; 4],
    /// The pointer, a plane point; `None` outside the view.
    pub pointer: Option<[f64; 2]>,
    /// The camera has held still: the periphery completes to the screen's level.
    pub rested: bool,
}

/// Foveation: the Run window's option.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Foveation {
    /// Whether the pointer is the focus.
    pub on: bool,
    /// `w_f`, the focus's weight.
    pub weight: f64,
}

/// The planner's knobs.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Jobs in flight at most.
    pub in_flight: usize,
    /// Requests one plan submits at most.
    pub budget: usize,
    /// `w_v`.
    pub w_visible: f64,
    /// `w_z`.
    pub w_zoom: f64,
    /// `w_c`.
    pub w_complexity: f64,
    /// `r_f`, in view widths.
    pub focus_radius: f64,
    /// Foveation.
    pub foveation: Foveation,
    /// Levels the periphery may drop below the screen's while the camera has not rested.
    pub max_drop: i32,
    /// What computes the quads: the key's source.
    pub source: Source,
    /// `E`, the supersampling copies asked for beside each quad's copy 0 ([`Request::copy`]).
    pub copies: u32,
    /// The landing the quads are asked for at, the playhead's ([`super::playhead_landing`]); `None` the horizon's.
    pub landing: Option<u32>,
    /// Whether this frame checkers the live set ([`crate::checkerboard::checkers`] of the quality group's setting): a
    /// quad of the live set marches half its texels, its keys checkered. Off, every quad is asked whole, which is how a
    /// picture checkered at the playhead's landing fills itself in when the playhead stops.
    pub checkerboard: bool,
    /// A fault in the plan, for a control.
    #[cfg(feature = "controls")]
    pub fault: Option<Fault>,
}

/// A planner's fault, for a control.
#[cfg(feature = "controls")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// Each copy's flavour is read afresh from copy 0's landing before, not from the copies held or in flight.
    FlavourPerRequest,
    /// A checkered job at the landing a whole key asks is not on the way: it is cancelled for the whole key.
    CancelForFillIn,
}

impl Default for Settings {
    /// The weights are the contract's 10, 2, 3, 1; `r_f` a quarter of a view; foveation on at weight 1.
    fn default() -> Self {
        Self {
            in_flight: 4,
            budget: 4,
            w_visible: 10.0,
            w_zoom: 2.0,
            w_complexity: 3.0,
            focus_radius: 0.25,
            foveation: Foveation {
                on: true,
                weight: 1.0,
            },
            max_drop: 2,
            source: Source::cpu(),
            copies: 0,
            landing: None,
            checkerboard: false,
            #[cfg(feature = "controls")]
            fault: None,
        }
    }
}

/// A quad the view wants.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wanted {
    /// Its cell, at the screen's level.
    pub address: QuadAddress,
    /// `P_complexity`, 0 where nothing is known.
    pub complexity: f64,
}

/// What to do.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    /// The requests to submit, first first.
    pub submit: Vec<Request>,
    /// The jobs in flight to drop: those whose quad nothing wants.
    pub cancel: Vec<JobId>,
    /// The wanted cells in priority order (the cell asked for, not an ancestor standing in for it): the queue's rank.
    pub rank: Vec<QuadAddress>,
    /// The quads asked for, each copy up to `E` whether or not the camera rests, at no landing: the part of what a source
    /// keeps between landings that this pass knows. The rest is the live tree's ([`super::keep::order`]).
    pub keep: Vec<QuadKey>,
}

/// The overlap of two rectangles `[u₀, v₀, u₁, v₁]`, `None` where they share no area.
pub(super) fn overlap(a: [f64; 4], b: [f64; 4]) -> Option<[f64; 4]> {
    let r = [
        a[0].max(b[0]),
        a[1].max(b[1]),
        a[2].min(b[2]),
        a[3].min(b[3]),
    ];
    (r[2] > r[0] && r[3] > r[1]).then_some(r)
}

/// A wanted cell with its priority and the two distances its ties are broken on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ranked {
    /// The cell.
    pub wanted: Wanted,
    /// `P_quad`.
    pub priority: f64,
    /// The squared distance in view widths of its centre from the focus.
    pub d2: f64,
    /// The squared distance in view widths of its centre from the view's centre: the tie-break, which the pointer does
    /// not move.
    pub d2_centre: f64,
}

/// How a wanted cell ranks: its priority, the squared distance in view widths of its centre from the focus and from
/// the view's centre (the tie-break, which the pointer does not move). A cell
/// is visible or it is not: a cell the view covers in part ranks as one it covers whole, so the order with no pointer
/// is the cells' distance from the view's centre and nothing else.
pub fn score(camera: &Camera, settings: &Settings, wanted: &Wanted) -> Ranked {
    let rect = wanted.address.rect();
    let visible = overlap(rect, camera.view).is_some();
    let width = (camera.view[2] - camera.view[0]).max(f64::MIN_POSITIVE);
    let centre = [
        0.5 * (camera.view[0] + camera.view[2]),
        0.5 * (camera.view[1] + camera.view[3]),
    ];
    let (focus, weight) = match camera.pointer.filter(|_| settings.foveation.on) {
        Some(p) => (p, settings.foveation.weight),
        None => (centre, 1.0),
    };
    // Distances are formed as `Grid::centre_first` forms them, so the two orders agree to the last bit; the width
    // divides afterwards.
    let from = |at: [f64; 2]| {
        (0..2)
            .map(|k| (0.5 * (rect[k] + rect[k + 2]) - at[k]).powi(2))
            .sum::<f64>()
            / (width * width)
    };
    let (d2, d2_centre) = (from(focus), from(centre));
    let r2 = settings.focus_radius * settings.focus_radius;
    let p_focus = 1.0 / (1.0 + d2 / r2);
    let priority = settings.w_visible * f64::from(u8::from(visible))
        + settings.w_zoom
        + settings.w_complexity * wanted.complexity
        + weight * p_focus;
    Ranked {
        wanted: *wanted,
        priority,
        d2,
        d2_centre,
    }
}

/// The most a cell of complexity at most `complexity` can score: [`score`]'s sum with the visible term at `w_v` and
/// the focus's at its weight (`P_focus ≤ 1`; the weight is 1 with no pointer). Added in the order [`score`] adds, so
/// rounding, monotone in each operand, keeps every score at or under the bound of its complexity. `None` where a weight
/// is negative or not finite: then no bound holds.
pub fn priority_bound(settings: &Settings, complexity: f64) -> Option<f64> {
    let focus = settings.foveation.weight.max(1.0);
    [
        settings.w_visible,
        settings.w_zoom,
        settings.w_complexity,
        focus,
    ]
    .iter()
    .all(|w| w.is_finite() && *w >= 0.0)
    .then_some(settings.w_visible + settings.w_zoom + settings.w_complexity * complexity + focus)
}

/// The queue's one order, and it is total: highest priority first; ties go to the nearer the view's centre, then the
/// lower row, then the lower column, then the coarser level. Don't drop the level: two cells at different levels may
/// tie on the rest, and an order that leaves them to the input's order makes the frontier and its rebuild disagree on
/// a tie, not on a stale entry.
pub fn by_rank(a: &Ranked, b: &Ranked) -> std::cmp::Ordering {
    b.priority
        .total_cmp(&a.priority)
        .then(a.d2_centre.total_cmp(&b.d2_centre))
        .then(a.wanted.address.j.cmp(&b.wanted.address.j))
        .then(a.wanted.address.i.cmp(&b.wanted.address.i))
        .then(a.wanted.address.level.cmp(&b.wanted.address.level))
}

/// The wanted cells in the queue's order, ranked from scratch: every cell scored and the lot sorted. The reference the
/// persistent frontier ([`super::frontier::Frontier`]) is checked against; keep it, however the frontier is built.
pub fn rank(camera: &Camera, settings: &Settings, wanted: &[Wanted]) -> Vec<Ranked> {
    let mut ranked: Vec<Ranked> = wanted.iter().map(|w| score(camera, settings, w)).collect();
    ranked.sort_by(by_rank);
    ranked
}

/// The levels the periphery drops: one per `r_f` of distance, none where the foveation is off or the camera has rested.
fn drop_of(camera: &Camera, settings: &Settings, d2: f64) -> i32 {
    if !settings.foveation.on || camera.pointer.is_none() || camera.rested {
        return 0;
    }
    let r2 = settings.focus_radius * settings.focus_radius;
    (1..=settings.max_drop)
        .take_while(|&k| d2 >= f64::from(k) * f64::from(k) * r2)
        .count() as i32
}

/// What the plan is of: the camera, the quads the view wants, what is held, what is in flight and what failed.
#[derive(Clone, Copy)]
pub struct Now<'a> {
    /// The camera.
    pub camera: &'a Camera,
    /// The cells the view needs.
    pub wanted: &'a [Wanted],
    /// What is held.
    pub cache: &'a QuadCache,
    /// The jobs a source holds, with the key each computes.
    pub in_flight: &'a [(JobId, QuadKey)],
    /// The keys not to ask for again.
    pub failed: &'a dyn Fn(&QuadKey) -> bool,
}

/// The plan for `camera`: `wanted` are the cells the view needs, `cache` what is held, `in_flight` the jobs a source
/// holds with the key each computes, `failed` the keys not to ask for again.
///
/// A job whose key no wanted quad has, at its landing or a later one, is cancelled. Of the rest, up to [`Settings::in_flight`] less those kept, and
/// [`Settings::budget`], the highest priority quads not held, not in flight and not failed are submitted. A quad whose
/// ancestor stands in for it (the periphery's drop) is asked for as that ancestor, once.
pub fn plan(settings: &Settings, anchor: &SimConfig, n: usize, now: &Now) -> Plan {
    let ranked = rank(now.camera, settings, now.wanted);
    plan_ranked(settings, anchor, n, now, &ranked)
}

/// [`plan`] with the wanted cells already in the queue's order: `ranked`, from [`rank`] or a frontier that agrees with
/// it. `now.wanted` is not read.
pub fn plan_ranked(
    settings: &Settings,
    anchor: &SimConfig,
    n: usize,
    now: &Now,
    ranked: &[Ranked],
) -> Plan {
    let Now {
        camera,
        cache,
        in_flight,
        failed,
        ..
    } = *now;
    let key_of = |address: QuadAddress, copy: u32| {
        let quad = Quad { address, n };
        (
            quad,
            QuadKey::of_copy(anchor, &quad, settings.source.clone(), copy)
                .at_landing(settings.landing),
        )
    };
    // One flavour for every copy of a quad at the landing ([`QuadKey::checkered`]), so a texel's copies stand at one
    // landing. A copy held or in flight there decides it, copy 0 first: the bundle goes on as it began, whatever has
    // been evicted or asked since. Only a bundle with none is new, and is of the live set where its copy 0 is held at
    // the landing before (drawn there, so it goes on a landing); anything else is catch-up and marches whole.
    // The plan is unclear here; chose copy 0's landing before as a new bundle's live test, because it is drawn from
    // there and the cache says so in one lookup.
    let flavour = |address: QuadAddress| {
        let k = settings
            .landing
            .filter(|&k| settings.checkerboard && k > 0)?;
        #[cfg(feature = "controls")]
        let copies = if settings.fault == Some(Fault::FlavourPerRequest) {
            0..0
        } else {
            0..settings.copies + 1
        };
        #[cfg(not(feature = "controls"))]
        let copies = 0..settings.copies + 1;
        let begun = copies.into_iter().find_map(|copy| {
            let key = key_of(address, copy).1;
            cache.held_key(&key).map(|held| held.checkered).or_else(|| {
                in_flight
                    .iter()
                    .find(|(_, job)| job.same_entry(&key))
                    .map(|(_, job)| job.checkered)
            })
        });
        Some(begun.unwrap_or_else(|| {
            let quad = Quad { address, n };
            cache.contains(
                &QuadKey::of_copy(anchor, &quad, settings.source.clone(), 0)
                    .at_landing(Some(k - 1)),
            )
        }))
    };
    // What the wanted cells are asked for as, in rank order, each once: every cell's copy 0 first, then each copy past
    // it in turn, so the whole view is drawn before any of it is anti-aliased. Copies past 0 only at rest: in a gesture
    // the frame budget goes to the cover, and a copy of a quad the next frame leaves is thrown away.
    let copies = if camera.rested { settings.copies } else { 0 };
    let mut cells: Vec<(QuadAddress, bool)> = Vec::new();
    let mut listed = std::collections::HashSet::new();
    for r in ranked {
        let w = &r.wanted;
        let level = w
            .address
            .level
            .saturating_sub(drop_of(camera, settings, r.d2));
        let address = w.address.ancestor_at(level).unwrap_or(w.address);
        if listed.insert(address) {
            cells.push((address, flavour(address).unwrap_or(false)));
        }
    }
    let mut asked: Vec<(Quad, QuadKey)> = Vec::new();
    // Every asked key shares the anchor, `N` and the source: the address and the copy tell them apart, without comparing
    // whole sim keys `(E + 1)²` times a frame. The address is the key's, so a repeat's image is asked as its canonical
    // quad, once.
    let mut seen = std::collections::HashSet::new();
    for copy in 0..=copies {
        for &(address, checkered) in &cells {
            let (quad, key) = key_of(address, copy);
            if seen.insert((key.address, key.copy)) {
                asked.push((quad, key.checkered_if(checkered)));
            }
        }
    }
    let mut plan = Plan {
        rank: ranked.iter().map(|r| r.wanted.address).collect(),
        keep: (0..=settings.copies)
            .flat_map(|copy| {
                asked
                    .iter()
                    .filter(|(_, k)| k.copy == 0)
                    .map(move |(quad, _)| key_of(quad.address, copy).1.at_landing(None))
            })
            .collect(),
        ..Plan::default()
    };
    #[cfg(feature = "controls")]
    let fill_in = settings.fault != Some(Fault::CancelForFillIn);
    #[cfg(not(feature = "controls"))]
    let fill_in = true;
    let mut kept = 0;
    for (job, key) in in_flight {
        if asked
            .iter()
            .any(|(_, k)| k == key || on_the_way(key, k, fill_in))
        {
            kept += 1;
        } else {
            plan.cancel.push(*job);
        }
    }
    let room = settings.in_flight.saturating_sub(kept).min(settings.budget);
    let repeats = super::repeat::Repeats::of_sim(anchor);
    for (quad, key) in asked {
        if plan.submit.len() >= room {
            break;
        }
        // A job on the way to this key goes first: its march is the one this key goes on from.
        if cache.holds(&key)
            || failed(&key)
            || in_flight
                .iter()
                .any(|(_, k)| *k == key || on_the_way(k, &key, fill_in))
        {
            continue;
        }
        let sim = quad.sim(anchor);
        let checker = settings.landing.filter(|_| key.checkered).map(|k| {
            Checker::of_image(
                quad.address,
                repeats.image(quad.address),
                key.copy,
                quad.size(),
                k,
            )
        });
        plan.submit.push(Request {
            quad,
            sim,
            key,
            checker,
        });
    }
    plan
}

/// Whether the quad of `key` is of a picture the view has left for `now`'s, any key asked for now: another plane, `N` or
/// source. The key is the epoch.
// The plan is unclear here; chose the key over a counter of epochs, because an undo makes an earlier plane the view's
// again and its quads are then the ones wanted.
pub fn superseded(key: &QuadKey, now: &QuadKey) -> bool {
    key.n != now.n || key.source != now.source || key.sim != now.sim
}

/// The cost a delivered quad is kept at: its own, or none where the view has left its picture ([`superseded`]), so that
/// it is the first the cache lets go. It is never drawn there: a cell is drawn from its own key or an ancestor's, which
/// share the plane.
pub fn kept_cost(key: &QuadKey, now: Option<&QuadKey>, cost: Cost) -> Cost {
    if now.is_some_and(|now| superseded(key, now)) {
        Cost::default()
    } else {
        cost
    }
}

/// Whether the job of `job` marches toward the key `asked` wants: the same quad and copy at an earlier landing. Its
/// records are a picture nearer the playhead than one further back, and its march is the one the asked landing goes on
/// from, so while the playhead plays forward it is kept and finished, and the asked key waits for it. A job past the
/// landing asked for (a scrub back) is not: a kept march only goes forward, so a landing behind it is a march from 0 or
/// a snapshot the cache holds. Don't cancel a job only because the playhead moved on: playing moves it every few frames,
/// faster than a quad marches, and no quad would ever arrive.
///
/// A checkered job at the landing a whole key asks is on the way too (the fill-in, when the playhead stops): the whole
/// march goes on from it, the held half one landing. Don't cancel it for the whole key: a kept march whose checkered job
/// was cancelled may stand past its landings, so the whole key would march from 0.
fn on_the_way(job: &QuadKey, asked: &QuadKey, fill_in: bool) -> bool {
    let earlier = match (job.landing, asked.landing) {
        (Some(j), Some(a)) => j < a || (fill_in && j == a && job.checkered && !asked.checkered),
        (Some(_), None) => true,
        (None, _) => false,
    };
    // The sim keys last: they are the dear part, and every asked key shares one.
    earlier
        && job.address == asked.address
        && job.copy == asked.copy
        && job.n == asked.n
        && job.source == asked.source
        && job.sim == asked.sim
}

/// A source with no engine behind it: a quad finishes after `base + hash(address) % spread` polls, counted and not
/// timed, so a run is the same everywhere and needs no thread. The body is an ordinary outcomes quad whose class comes
/// from integer hashing of `(level, i, j)` and a texel checker, so level and address show as colour through the real
/// payload, stain, palette and cache. Its keys are [`Source::StandIn`]: never a real quad's.
#[derive(Debug)]
pub struct StandIn {
    base: u32,
    spread: u32,
    next: u64,
    jobs: Vec<(JobId, Request, u32)>,
}

/// SplitMix64's finaliser: an integer hash of `x`.
fn mix(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// The hash of an address.
fn hash_of(a: QuadAddress) -> u64 {
    mix(mix(a.level as u32 as u64) ^ (u64::from(a.i as u32) << 32 | u64::from(a.j as u32)))
}

impl StandIn {
    /// A stand-in finishing a job after `base` to `base + spread - 1` polls (a `spread` of 0 is 1).
    pub fn new(base: u32, spread: u32) -> Self {
        Self {
            base,
            spread: spread.max(1),
            next: 0,
            jobs: Vec::new(),
        }
    }

    /// The polls `address` takes.
    pub fn delay(&self, address: QuadAddress) -> u32 {
        self.base + (hash_of(address) % u64::from(self.spread)) as u32
    }

    /// The quad of `address` at `n` texels: the address's class, a checker over the texels.
    pub fn field(address: QuadAddress, n: usize) -> Field {
        let class = (hash_of(address) % 4) as u32;
        let outcomes = (0..n * n)
            .map(|k| {
                let (x, y) = (k % n, k / n);
                Outcome {
                    state: class,
                    detail: u32::from((x + y) % 2 == 0),
                }
            })
            .collect();
        Field {
            size: [n, n],
            outcomes,
        }
    }

    /// The jobs held.
    pub fn len(&self) -> usize {
        self.jobs.len()
    }

    /// Whether no job is held.
    pub fn is_empty(&self) -> bool {
        self.jobs.is_empty()
    }

    /// Drops every job held.
    pub fn cancel_all(&mut self) {
        self.jobs.clear();
    }
}

impl QuadSource for StandIn {
    fn submit(&mut self, request: &Request) -> JobId {
        let id = JobId(self.next);
        self.next += 1;
        let left = self.delay(request.quad.address);
        self.jobs.push((id, request.clone(), left));
        id
    }

    fn poll(&mut self, budget: usize) -> Vec<Delivery> {
        for job in &mut self.jobs {
            job.2 = job.2.saturating_sub(1);
        }
        let mut out = Vec::new();
        let mut at = 0;
        while at < self.jobs.len() && out.len() < budget {
            if self.jobs[at].2 == 0 {
                let (job, request, _) = self.jobs.remove(at);
                out.push(Delivery {
                    job,
                    result: Ok(Body::Outcomes {
                        field: Self::field(request.quad.address, request.quad.n),
                        why: FieldError::NoRecords,
                    }),
                    cost: Cost::default(),
                });
            } else {
                at += 1;
            }
        }
        out
    }

    fn cancel(&mut self, job: JobId) {
        self.jobs.retain(|(id, _, _)| *id != job);
    }

    fn busy(&self) -> bool {
        !self.jobs.is_empty()
    }

    /// The stand-in hashes on the CPU; its keys are [`Source::StandIn`] whatever its device.
    fn device(&self) -> Device {
        Device::Cpu
    }
}
