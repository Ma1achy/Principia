//! The memory budget on the real side: a session under a deliberately low cap, on the threaded march's
//! source. Pass criteria, written before the runs. The figure is 48 px and the quads 16² texels, so a view at rest is 16
//! leaves of a tree of 21; the device is one whose cap leaves the cache some 60 quads. The session settles on the start view, zooms in by eight and
//! pans to the middle of each of its four quarters, then zooms out again, twice, each move eight frames long.
//!
//! - `low_cap_never_blanks`: on every frame once the first quad is in, every cell of the view is drawn, the picture is
//!   of the view's own grid, no quad the view pinned has left, and the cache's bytes are within its cap; the session
//!   takes in more quads than the cap holds; and a view that waits for memory says so. Controls: a side that
//!   does not pin the coarsest quad over the view, which blanks a cell; a cache that ignores its pins as it reclaims, and
//!   one that does as it stores, each of which lets one go;
//!   a side whose pressure is not read, which never reports a split waiting. The frame times are
//!   printed beside the same session's with room for every quad.
//! - `pressure_comes_and_goes`: over the same session the state goes from comfortable to pressured to reclaiming and
//!   back to comfortable, never from comfortable to reclaiming, and the session ends at rest with no split waiting.
//!   A frame that evicts while under pressure says it is reclaiming. Controls: a state that stands still once past
//!   comfortable; an insert's evictions not read.
//! - `a_smaller_device_mid_session`: a device that loses two thirds of its memory while a view is at rest leaves the
//!   picture drawn on every frame, the bytes within the new cap within three frames, and the view settled again. Control:
//!   a side whose pressure is not read.
//! - `a_low_cap_tilts_with_a_picture_up`: the plane tilted six times under the low cap, eight frames a tilt and then at
//!   rest: on every frame the figure shows the view's own quads with no cell blank or the picture it left, blurred; no
//!   pinned quad has left; the bytes are within the cap; the planes left are reclaimed, and each new one ends drawn
//!   sharp. Controls: a side that takes the picture left down; a side whose pressure is not read.
//! - `a_tier_that_does_not_fit_is_lowered_and_named`: `E = 15` on a device that holds less runs the dearest tier that
//!   fits, with every quad drawn; the readout names both tiers and the reason in labels and values, the console says it
//!   once, and more memory brings the tier back. An allocator that refuses the view does the same, with its own reason.
//!   Control: the same check on a device that holds it, which lowers nothing.
//! - `a_view_across_a_corner_has_a_level`: for a view centred on a corner of the grid at ten zooms, and caps from nothing
//!   to 1 GiB, the level drawn covers the whole view within the most quads allowed, at most two levels coarser than the
//!   screen's. Control: one quad allowed, which no level covers the view with.
//! - `a_device_too_small_for_n_lowers_it`: a device whose cap holds a view at 16 texels and none at 32 runs 32 at 16 and
//!   says so, and a view across a corner of the grid settles with no cell blank. Control: a side that keeps `N`.
//! - `a_page_takes_no_memory_to_decide`: a side run as a page, High's three copies of quads of 64² texels, over its first
//!   two frames in the app's order, the first at the figure it opens with and the second at 940 × 780, no quad computed:
//!   the largest single allocation is smaller than one quad's bytes, and both views are granted. Control: the same frames
//!   asking the allocator, whose largest is the second view to the byte: its 29 quads at two landings in four planes.
//! - `kept_maps_cost_a_frame_nothing`: the view at rest with fifteen maps of it kept, each at another horizon: a frame, and one
//!   that comes back to it from a zoom, visit exactly the cached quads they visit with one kept. Control: a frame that looks
//!   up every quad held.
//! - `the_run_window_shows_the_memory`: each row is a label and a value, the first the state's name. Control: the rows
//!   of another state.

use std::sync::{Arc, OnceLock};

use engine::contract::interface::EngineInterface;
use engine::contract::set_field::{Edit, SetField, SimField};
use engine::contract::sim_config::{Horizon, Plane, SimConfig};
use engine::field::{Cpu, Field, FieldBackend, FieldError, Stored};
use engine::memory::pressure::State;
use engine::quadtree::cache::quad_bytes;
use engine::quadtree::march::Threaded;

use super::listen::largest_allocation;
use super::real_legend::Never;
use super::support::rejects_with;
use crate::layout::Placement;
use crate::real::web::page_side;
use crate::real::{start, RealCanvas};
use crate::side::memory::MemoryFault;
use crate::side::{EngineSide, FigureView, NavigationFault, PlannerControls, RealSide};

const N: usize = 16;

/// The device whose cap leaves the cache some 60 quads: the marches' share comes out of a cap of about 90.
const LOW: u64 = 180 * (N * N * 264) as u64;

/// The CPU backend with one quad marched beforehand and that body handed to every job: what a quad holds is no part of
/// which quads are held, and a session of hundreds of real marches in a debug build is an hour. Don't march it in a job:
/// the first quad would be dearer than the rest by far, and the cache would never let it go.
struct Once(&'static Stored);

impl Once {
    fn of(sim: &SimConfig) -> Self {
        static MARCHED: OnceLock<Stored> = OnceLock::new();
        Self(MARCHED.get_or_init(|| Cpu.stored(sim, [N; 2]).expect("a quad marched")))
    }
}

impl FieldBackend for Once {
    fn field(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Field, FieldError> {
        Cpu.field(sim, size)
    }

    fn stored(&self, _: &SimConfig, size: [usize; 2]) -> Result<Stored, FieldError> {
        assert_eq!(size, [N; 2], "the side's quads");
        Ok(self.0.clone())
    }
}

fn controls() -> PlannerControls {
    PlannerControls {
        foveation: false,
        focus_weight: 1.0,
        stand_in: false,
        gpu: false,
        time: 0.0,
        motion: false,
        refine: true,
        max_rel_depth: 2,
        frame_budget_ms: None,
    }
}

fn side() -> RealSide {
    let (mut sim, render) = start();
    sim.horizon.t = 0.5;
    let canvas = Arc::new(
        RealCanvas::open(&Field {
            size: [2, 2],
            outcomes: vec![Default::default(); 4],
        })
        .expect("a GPU adapter for the real canvas"),
    );
    let march = Threaded::new(Arc::new(Once::of(&sim)));
    let mut side = RealSide::with_canvas(sim, render, canvas).following(march);
    side.set_quad_resolution(N);
    side.set_planner(controls());
    side.figure_view(FigureView {
        size: [48, 48],
        placement: Placement {
            centre: [0.0, 0.0],
            half: [0.5, 0.5],
        },
        clip: [0, 0, 48, 48],
        background: [0, 0, 0],
    });
    side
}

fn frame(side: &mut RealSide) {
    side.show_span([0.0, 0.0, 1.0, 1.0]);
}

/// Moves the view to `scale` of the plane `home` with its centre `at` in it, both in `home`'s own `[0, 1]²`.
fn look(side: &mut RealSide, home: &Plane, scale: f64, at: [f64; 2]) {
    let off = at.map(|x| 2.0 * x - 1.0);
    let z0 = core::array::from_fn(|i| home.z0[i] + off[0] * home.q1[i] + off[1] * home.q2[i]);
    let basis = SimField::Basis {
        q1: home.q1.map(|x| scale * x),
        q2: home.q2.map(|x| scale * x),
    };
    for edit in [SimField::Z0(z0), basis] {
        side.engine().set_field(SetField {
            edit: Edit::Sim(edit),
            no_history: false,
        });
    }
}

/// What the session saw.
#[derive(Default)]
struct Seen {
    states: Vec<State>,
    waited: usize,
    computed: std::collections::HashSet<String>,
    /// Each frame's time.
    ms: Vec<f64>,
    /// The frames under pressure that evicted and did not say so.
    unnamed: usize,
    fullest: f64,
}

impl Seen {
    /// The frame times' median, 95th percentile and largest, ms.
    fn times(&self) -> [f64; 3] {
        let mut ms = self.ms.clone();
        ms.sort_by(f64::total_cmp);
        [0.5, 0.95, 1.0].map(|q| ms[((ms.len() - 1) as f64 * q) as usize])
    }

    fn frame(&mut self, side: &mut RealSide) {
        let (was, gone) = (side.memory().map(|m| m.state), side.cache_mut().evicted());
        let start = std::time::Instant::now();
        frame(side);
        self.ms.push(start.elapsed().as_secs_f64() * 1e3);
        // Before the blank cells: a lost quad may be the one a cell is drawn from, and is then why it is blank.
        assert_eq!(side.pins_lost(), 0, "a quad the view pinned has left");
        assert_eq!(side.blank_cells(), Some(0), "a cell of the view is blank");
        let m = side.memory().expect("a reading");
        assert!(
            m.cache <= m.shares.cache,
            "past the cap: {} of {} bytes, {:?}",
            m.cache,
            m.shares.cache,
            m.state
        );
        if side.cache_mut().evicted() > gone && was != Some(State::Comfortable) {
            self.unnamed += usize::from(m.state != State::Reclaiming);
        }
        if self.states.last() != Some(&m.state) {
            self.states.push(m.state);
        }
        self.waited = self.waited.max(m.waiting);
        self.fullest = self.fullest.max(m.cache as f64 / m.shares.cache as f64);
        for key in side.cache_mut().keys() {
            self.computed
                .insert(format!("{} {}", key.address, key.copy));
        }
    }

    /// [`Seen::settle`] on a side just opened: nothing is drawn before the first quad is in.
    fn settle_from_blank(&mut self, side: &mut RealSide) {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while side.blank_cells() != Some(0) {
            frame(side);
            assert!(std::time::Instant::now() < end, "no quad came in");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        self.settle(side);
    }

    /// Frames until the side is at rest.
    fn settle(&mut self, side: &mut RealSide) {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(120);
        loop {
            self.frame(side);
            if !side.computing() {
                return;
            }
            assert!(std::time::Instant::now() < end, "the view never settles");
            std::thread::sleep(std::time::Duration::from_micros(200));
        }
    }
}

/// The session: the header's.
fn session(side: &mut RealSide) -> Seen {
    let home = side.engine().snapshot().sim.plane.clone();
    let mut seen = Seen::default();
    seen.settle_from_blank(side);
    let quarters = [[0.25, 0.25], [0.75, 0.25], [0.75, 0.75], [0.25, 0.75]];
    let mut at = (1.0, [0.5, 0.5]);
    for _ in 0..2 {
        let stops = quarters
            .map(|q| (0.125, q))
            .into_iter()
            .chain([(1.0, [0.5; 2])]);
        for to in stops {
            for step in 1..=8 {
                let s = f64::from(step) / 8.0;
                let mix = |a: f64, b: f64| a + s * (b - a);
                let centre = [0, 1].map(|k| mix(at.1[k], to.1[k]));
                look(side, &home, mix(at.0, to.0), centre);
                seen.frame(side);
            }
            at = to;
            seen.settle(side);
        }
    }
    seen
}

fn check_never_blank(side: RealSide) {
    let mut side = side.on_memory_of(LOW);
    let seen = session(&mut side);
    let cap = side.memory().expect("a reading").shares.cache;
    println!(
        "cap {} quads · {} quads taken in · fullest {:.3} · frame ms, median, p95 and most {:.1?} · {} splits waiting at most",
        cap / quad_bytes(N),
        seen.computed.len(),
        seen.fullest,
        seen.times(),
        seen.waited,
    );
    assert!(
        seen.computed.len() * quad_bytes(N) > cap,
        "the session fits the cap"
    );
    assert!(seen.waited > 0, "no split was reported waiting for memory");
}

#[test]
fn low_cap_never_blanks() {
    check_never_blank(side());
    let mut roomy = side();
    let [median, p95, most] = session(&mut roomy).times();
    println!(
        "the same session with room for every quad: frame ms {median:.1}, {p95:.1}, {most:.1}"
    );
    rejects_with(
        "a coarsest quad not pinned",
        "a cell of the view is blank",
        || check_never_blank(side().with_memory_fault(MemoryFault::ForgetsCoarsest)),
    );
    rejects_with(
        "a cache that ignores its pins",
        "a quad the view pinned has left",
        || check_never_blank(side().with_memory_fault(MemoryFault::IgnoresPins)),
    );
    rejects_with(
        "a cache that stores over its pins",
        "a quad the view pinned has left",
        || check_never_blank(side().with_memory_fault(MemoryFault::StoresUnpinned)),
    );
    rejects_with(
        "a side whose pressure is not read",
        "no split was reported waiting",
        || check_never_blank(side().with_memory_fault(MemoryFault::Unwatched)),
    );
}

fn check_comes_and_goes(side: RealSide) {
    let mut side = side.on_memory_of(LOW);
    let seen = session(&mut side);
    println!("{:?}", seen.states);
    use State::{Comfortable, Pressured, Reclaiming};
    for w in seen.states.windows(2) {
        assert!(
            w != [Comfortable, Reclaiming],
            "reclaiming with no pressure before it"
        );
    }
    assert!(
        seen.states
            .windows(4)
            .any(|w| w == [Comfortable, Pressured, Reclaiming, Comfortable]),
        "the pressure never came back down: {:?}",
        seen.states
    );
    assert_eq!(
        seen.unnamed, 0,
        "quads evicted in a state that says none are"
    );
    let last = side.memory().expect("a reading");
    assert_eq!(last.waiting, 0, "a split still waits at rest");
}

#[test]
fn pressure_comes_and_goes() {
    check_comes_and_goes(side());
    rejects_with(
        "a state that stands still",
        "the pressure never came back down",
        || check_comes_and_goes(side().with_memory_fault(MemoryFault::NeverBack)),
    );
    rejects_with(
        "an insert's evictions not read",
        "quads evicted in a state that says none are",
        || check_comes_and_goes(side().with_memory_fault(MemoryFault::EvictionsUnread)),
    );
}

fn check_smaller_device(side: RealSide) {
    let mut side = side.on_memory_of(3 * LOW);
    session(&mut side);
    side.memory_moves_to(LOW);
    let mut held = Vec::new();
    for _ in 0..3 {
        frame(&mut side);
        assert_eq!(side.blank_cells(), Some(0), "a cell of the view is blank");
        let m = side.memory().expect("a reading");
        held.push((m.cache, m.shares.cache));
    }
    let (cache, cap) = held[2];
    assert!(cache <= cap, "past the new cap: {held:?}");
    Seen::default().settle(&mut side);
}

#[test]
fn a_smaller_device_mid_session() {
    check_smaller_device(side());
    rejects_with(
        "a side whose pressure is not read",
        "past the new cap",
        || check_smaller_device(side().with_memory_fault(MemoryFault::Unwatched)),
    );
}

/// Turns the plane's first axis by `angle` out of `home`'s plane.
fn tilt(side: &mut RealSide, home: &Plane, angle: f64) {
    let dot = |a: &[f64; 8], b: &[f64; 8]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
    // The coordinate axis furthest from the plane, less its parts in it.
    let out = |k: usize| {
        let mut w: [f64; 8] = core::array::from_fn(|i| if i == k { 1.0 } else { 0.0 });
        for q in [&home.q1, &home.q2] {
            let along = dot(&w, q) / dot(q, q);
            w = core::array::from_fn(|i| w[i] - along * q[i]);
        }
        w
    };
    let normal = (0..8)
        .map(out)
        .max_by(|a, b| dot(a, a).total_cmp(&dot(b, b)))
        .expect("eight axes");
    let scale = (dot(&home.q1, &home.q1) / dot(&normal, &normal)).sqrt();
    let q1 = core::array::from_fn(|i| angle.cos() * home.q1[i] + angle.sin() * scale * normal[i]);
    let q2 = home.q2;
    side.engine().set_field(SetField {
        edit: Edit::Sim(SimField::Basis { q1, q2 }),
        no_history: false,
    });
}

fn check_tilts(side: RealSide) {
    let mut side = side.on_memory_of(LOW);
    let home = side.engine().snapshot().sim.plane.clone();
    Seen::default().settle_from_blank(&mut side);
    let mut states = Vec::new();
    let mut left = 0;
    let mut look = |side: &mut RealSide| {
        frame(side);
        let (blank, stale) = (side.blank_cells(), side.stale());
        assert!(
            stale || blank == Some(0),
            "no picture is up: {blank:?} cells blank"
        );
        left += usize::from(stale);
        assert_eq!(side.pins_lost(), 0, "a quad the view pinned has left");
        let m = side.memory().expect("a reading");
        assert!(m.cache <= m.shares.cache, "past the cap: {m:?}");
        states.push(m.state);
    };
    for step in 1..=48 {
        tilt(&mut side, &home, 0.01 * f64::from(step));
        look(&mut side);
        if step % 8 == 0 {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
            while side.computing() || side.stale() {
                look(&mut side);
                assert!(std::time::Instant::now() < end, "the view never settles");
                std::thread::sleep(std::time::Duration::from_micros(200));
            }
        }
    }
    println!("{left} of {} frames on the picture left", states.len());
    assert!(left > 0, "no picture was left");
    assert!(
        states.contains(&State::Reclaiming),
        "the planes left were not reclaimed"
    );
}

#[test]
fn a_low_cap_tilts_with_a_picture_up() {
    check_tilts(side());
    rejects_with("the picture left taken down", "no picture is up", || {
        let mut side = side();
        side.mislaying_the_view(Some(NavigationFault::PictureTakenDown));
        check_tilts(side)
    });
    rejects_with(
        "a side whose pressure is not read",
        "the planes left were not reclaimed",
        || check_tilts(side().with_memory_fault(MemoryFault::Unwatched)),
    );
}

/// The memory the view takes at `E = 3`, a device that does not hold it at 7.
fn holds_high() -> u64 {
    engine::memory::estimate::Settings {
        display: [48; 2],
        render_scale: 1.0,
        copies: 3,
        ftle: true,
        word: true,
        carried: true,
        n: N as u32,
        checkerboard: false,
    }
    .estimate()
    .with_margin()
}

fn warnings(side: &mut RealSide) -> Vec<String> {
    side.engine()
        .snapshot()
        .log
        .into_iter()
        .map(|l| l.message)
        .filter(|m| m.starts_with("tier:"))
        .collect()
}

fn check_lowered(memory: u64, fault: Option<MemoryFault>, limit: &str) {
    let mut side = side().on_memory_of(memory);
    if let Some(fault) = fault {
        side = side.with_memory_fault(fault);
    }
    side.set_copies(15);
    Seen::default().settle_from_blank(&mut side);
    let m = side.memory().expect("a reading");
    let rows = m.rows();
    let value = |label: &str| rows.iter().find(|r| r.0 == label).map(|r| r.1.as_str());
    assert!(
        value("tier").is_some_and(|v| v.starts_with("Extreme → ")),
        "the tier is not lowered: {rows:?}"
    );
    assert!(
        value("tier limit").is_some_and(|v| v.starts_with(limit)),
        "{rows:?}"
    );
    assert!(m.copies[1] < 15 && side.copies() == m.copies[1], "{m:?}");
    let said = warnings(&mut side);
    assert_eq!(said.len(), 1, "said other than once: {said:?}");
    // The device frees what the tier needs.
    side.memory_moves_to(64 << 30);
    let mut seen = Seen::default();
    seen.settle(&mut side);
    let back = side.memory().expect("a reading").copies[1];
    assert_eq!(back == 15, fault.is_none(), "{back}");
}

#[test]
fn a_tier_that_does_not_fit_is_lowered_and_named() {
    check_lowered(holds_high(), None, "memory: ");
    let refused = quad_bytes(N) * 100;
    check_lowered(
        8 << 30,
        Some(MemoryFault::Refuses(refused)),
        "allocation refused: ",
    );
    rejects_with("a device that holds it", "the tier is not lowered", || {
        check_lowered(8 << 30, None, "")
    });
}

fn check_corner(max_quads: &dyn Fn(usize, usize) -> usize) {
    use crate::real::quadtree::level_within;
    use engine::quadtree::grid::Grid;
    for n in crate::real::QUAD_RESOLUTIONS {
        for bytes in [0, 1 << 20, 8 << 20, 64 << 20, 1 << 30] {
            for zoom in 0..10 {
                let half = 0.5 * engine::quadtree::pow2(-zoom);
                let rect = [-half, -half, half, half];
                let max = max_quads(n, bytes);
                let level = level_within(rect, zoom, max);
                assert!(
                    level >= zoom - 2 && Grid::covering(rect, level, usize::MAX).len() <= max,
                    "no level covers the view: {level} of {zoom}, {max} quads of {n}² in {bytes}"
                );
            }
        }
    }
}

#[test]
fn a_view_across_a_corner_has_a_level() {
    check_corner(&|n, bytes| crate::real::quadtree::max_quads(n, bytes, usize::MAX));
    rejects_with("one quad allowed", "no level covers the view", || {
        check_corner(&|_, _| 1)
    });
}

fn check_small_device(side: RealSide) {
    // 14 quads of 32² under nine tenths of the cap's half take 8.4 MB, of 16² 2.1.
    let mut side = side.on_memory_of(4 << 20);
    side.set_quad_resolution(2 * N);
    frame(&mut side);
    let rows = side.memory().expect("a reading").rows();
    assert!(
        rows.contains(&("N", "32 → 16".to_owned())),
        "N is not lowered: {rows:?}"
    );
    assert!(
        rows.contains(&("N limit", "quads: 4 of 2 MiB".to_owned())),
        "{rows:?}"
    );
    let home = side.engine().snapshot().sim.plane.clone();
    look(&mut side, &home, 1.0, [1.0, 1.0]);
    Seen::default().settle_from_blank(&mut side);
}

#[test]
fn a_device_too_small_for_n_lowers_it() {
    check_small_device(side());
    rejects_with("a side that keeps N", "N is not lowered", || {
        check_small_device(side().with_memory_fault(MemoryFault::KeepsN))
    });
}

fn check_page_allocates(fault: Option<MemoryFault>) {
    let (sim, render) = start();
    let canvas = RealCanvas::of(crate::real::blank()).expect("a GPU adapter for the real canvas");
    let side = RealSide::with_canvas(sim, render, Arc::new(canvas));
    let mut side = page_side(side).following(Never(0)).in_a_page_of(64 << 20);
    if let Some(fault) = fault {
        side = side.with_memory_fault(fault);
    }
    let largest = largest_allocation(|| {
        for _ in 0..2 {
            side.set_quad_resolution(64);
            side.set_copies(3);
            side.set_planner(controls());
            frame(&mut side);
            side.figure_view(FigureView {
                size: [940, 780],
                placement: Placement::IDENTITY,
                clip: [0, 0, 940, 780],
                background: [0, 0, 0],
            });
        }
    });
    let m = side.memory().expect("a reading");
    assert_eq!((m.cache, m.copies, m.lowered), (0, [3, 3], None), "{m:?}");
    println!(
        "the largest allocation: {largest} bytes, a quad {}",
        quad_bytes(64)
    );
    assert!(
        largest < quad_bytes(64),
        "one allocation of {} quads and {} bytes",
        largest / quad_bytes(64),
        largest % quad_bytes(64)
    );
}

#[test]
fn a_page_takes_no_memory_to_decide() {
    check_page_allocates(None);
    rejects_with(
        "a page that asks the allocator",
        "one allocation of 232 quads and 0 bytes",
        || check_page_allocates(Some(MemoryFault::PageAsksAllocator)),
    );
}

fn check_rows(state: State) {
    let mut side = side();
    Seen::default().settle_from_blank(&mut side);
    let rows = side.memory().expect("a reading").rows();
    assert_eq!(rows[0], ("memory", state.name().to_owned()), "the state");
    assert_eq!(
        rows.iter().map(|r| r.0).collect::<Vec<_>>(),
        ["memory", "quads held", "marches held"]
    );
    assert!(rows[1].1.ends_with(" MiB") && rows[1].1.contains(" of "));
}

#[test]
fn the_run_window_shows_the_memory() {
    check_rows(State::Comfortable);
    rejects_with("the rows of another state", "the state", || {
        check_rows(State::Pressured)
    });
}

/// Frames until the view's quads are all in and drawn. A map just asked for is blank or coarse on the way.
fn rest(side: &mut RealSide) {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while {
        frame(side);
        side.computing() || side.blank_cells() != Some(0)
    } {
        assert!(std::time::Instant::now() < end, "the view never settles");
        std::thread::sleep(std::time::Duration::from_micros(200));
    }
}

/// The cached quads visited by a frame at rest, and by the one that comes back from a zoom to quads all held: it takes
/// the pins and draws the picture anew. `frame` is the side's.
fn frame_visits(side: &mut RealSide, frame: &dyn Fn(&mut RealSide)) -> [u64; 2] {
    let home = side.engine().snapshot().sim.plane.clone();
    [1.0, 0.125].map(|from| {
        look(side, &home, from, [0.5; 2]);
        rest(side);
        look(side, &home, 1.0, [0.5; 2]);
        let before = side.cache_mut().visited();
        frame(side);
        let visits = side.cache_mut().visited() - before;
        rest(side);
        visits
    })
}

fn set(side: &mut RealSide, edit: SimField) {
    side.engine().set_field(SetField {
        edit: Edit::Sim(edit),
        no_history: true,
    });
}

fn check_kept_maps(frame: &dyn Fn(&mut RealSide)) {
    let mut side = side();
    rest(&mut side);
    let home = side.engine().snapshot().sim.horizon.t;
    // The zoomed view's own quads are held before either count, and each view is come back to by the same edit: the tree
    // reads both.
    frame_visits(&mut side, frame);
    let [few, many] = [1..2, 2..15].map(|maps| {
        for k in maps.rev().chain([0]) {
            let t = home + f64::from(k) / 64.0;
            set(&mut side, SimField::Horizon(Horizon::at(t)));
            rest(&mut side);
        }
        let quads = side.refinement().expect("quads").quads;
        let held = side.cache_mut().len();
        (held, quads, frame_visits(&mut side, frame))
    });
    println!("held, the view's, visited at rest and coming back: {few:?}, {many:?}");
    assert!(many.0 >= 4 * few.0, "{} quads kept, then {}", few.0, many.0);
    assert_eq!(many.1, few.1, "the view is of other quads");
    assert!(few.2[0] > 0 && few.2[1] > few.2[0], "nothing drawn anew");
    assert_eq!(many.2, few.2, "the maps kept cost a frame");
}

#[test]
fn kept_maps_cost_a_frame_nothing() {
    check_kept_maps(&frame);
    rejects_with(
        "a frame that looks up every quad held",
        "the maps kept cost a frame",
        || {
            check_kept_maps(&|side| {
                frame(side);
                let cache = side.cache_mut();
                assert!(cache.keys().filter(|k| cache.is_pinned(k)).count() > 0);
            })
        },
    );
}
