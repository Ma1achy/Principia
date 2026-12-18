//! The lock, the compass and Time on the real engine: the app over `RealSide`, its snapshot the real state store's and
//! its edits sent there. The pass criteria, written before the first run:
//!
//! - **A lock computes nothing.** K's lock and the unlock swap no picture onto the canvas and begin no pass of the
//!   field's backend: the quads are keyed on what the field reads, and it reads nothing of the lock. Control: a horizon
//!   edit swaps a picture in and begins a pass.
//! - **The field reads nothing of the lock**, which is why the quads are keyed without it: on the start view and the
//!   tilted view, through the CPU backend and the `(area, perimeter)` chart's, a locked and a free `SimConfig` give
//!   the same stored field, outcome for outcome and record for record. Control: a horizon edit gives another.
//! - **K locks at the pixel and leaves the view**, on three views of the real start state (as opened, panned and
//!   zoomed, and tilted by `(30°, −20°)` turned 25°): locked, `z_locked` within 10⁻⁶ of the plane's point at the pixel
//!   pressed, `z₀`, the basis and the window bit for bit, one history entry; the reticle within 10⁻³ points of the pixel
//!   and painted there, a gold ring of [`RETICLE_R`]. Controls: K off the figure locks nothing; the figure's centre is
//!   not the point locked; before the lock no ring is painted.
//! - **The pin is the IC the figure holds at the pixel.** On a side drawing the real field (the CPU march, 16 texels a
//!   quad, a horizon of 4, refining off), at rest, the hover's sample at the pixel pressed has its IC within half a drawn texel of
//!   `z_locked` in each chart coordinate, a texel `1/(16·2^level)` of the chart's `[0,1]²`; on the start view and after
//!   a pan by a quarter. Control: the same check one texel off.
//! - **The badge's buttons.** Centre on pin: one history entry, the basis bit for bit, the reticle within 10⁻³ points
//!   of the figure's centre. Unlock: the lock free, `(z₀, q₁, q₂)` bit for bit, one history entry. Open in Inspector:
//!   the Inspector window asked for. The compass carries the pin while locked. Controls: the reticle before centre on
//!   pin is not at the centre; free, open in Inspector asks for nothing and the compass has no pin.
//! - **The compass's two modes.** Its Tilt and Slice buttons set the mode. On the tilted view, a tilt-mode drag edits
//!   the basis and leaves `z₀` bit for bit; a slice-mode drag leaves the basis bit for bit and moves `z₀` along the
//!   drawn plane's latent normal, the move's part off that normal under 10⁻⁹ of its length; each drag is one history
//!   entry. Controls: a move along the depth axis alone is off the tilted plane's normal; the tilt drag's `z₀` check on
//!   the slice drag fails.
//! - **Time.** A step is one history entry moving the playhead by one time step; a scrub dragged across the scrubber is
//!   one history entry however many frames it moves the playhead. Controls: the step undone; a scrub of one frame read
//!   as two entries.
//! - **A pin read again as the playhead moves marches nothing.** On the real side, a pinned IC computed, then the
//!   playhead moved to 2: no second march, and the sample is the one a fresh side at that playhead computes. Control:
//!   a horizon edit marches again.
//! - **Refining.** The scrub's progress reads "refining · N%" in Time while the engine side reports one, and nothing
//!   while it reports none. Controls: a side reporting none shows no such text; 0.724 is not read as 73%.
//! - **The reading fits Time.** At the capture's size, "refining · 100%", the widest reading, lies wholly inside
//!   Time's panel. Control: the same label half past the panel's right edge, as a label beside the scrubber
//!   would be, fails.

use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, Rect};
use engine::contract::canvas::Canvas;
use engine::contract::interface::EngineInterface;
use engine::contract::profile::Trace;
use engine::contract::sample::Sample;
use engine::contract::set_field::{Edit, SetField, SimField};
use engine::contract::sim_config::{Horizon, Latent, Plane};
use engine::contract::snapshot::Snapshot;
use engine::contract::view_ui::Window;
use engine::field::{Cancel, Cpu, Field, FieldBackend, FieldError, Stored};
use engine::quadtree::march::Threaded;

use super::compass_support::{plane as plane_at, view};
use super::support::{click, click_scope, frame_texts, headless, rejects, LEAN_FRAME};
use crate::app::App;
use crate::capture::{lock_point, FORMAT, LOCK_AT, PIXELS_PER_POINT};
use crate::clock::TimeSource;
use crate::explore::compass::{self, latent_normal};
use crate::explore::lock::{reticle_at, CENTRE_ON_PIN, GOLD, OPEN_INSPECTOR, RETICLE_R, UNLOCK};
use crate::explore::manifold_view::{frame_edit, point, Touch};
use crate::explore::time::{self, refining_text, SCRUBBER, STEP};
use crate::explore::{COMPASS_SLICE, COMPASS_TILT};
use crate::headless::Headless;
use crate::layout::{Layout, Placement};
use crate::real::{capture_view, RealCanvas};
use crate::side::{EngineSide, FigureView, MockSide, RealSide};

// --- a lock computes nothing ------------------------------------------------------------------------------------------

/// The CPU's field, counting the passes it begins.
#[derive(Default)]
struct Counting {
    entered: AtomicUsize,
}

impl FieldBackend for Counting {
    fn field(
        &self,
        sim: &engine::contract::sim_config::SimConfig,
        size: [usize; 2],
    ) -> Result<Field, FieldError> {
        Cpu.field(sim, size)
    }

    fn stored(
        &self,
        sim: &engine::contract::sim_config::SimConfig,
        size: [usize; 2],
    ) -> Result<Stored, FieldError> {
        Cpu.stored(sim, size)
    }

    fn stored_until(
        &self,
        sim: &engine::contract::sim_config::SimConfig,
        size: [usize; 2],
        _cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        self.entered.fetch_add(1, SeqCst);
        self.stored(sim, size).map(Some)
    }
}

/// The side on the start view at a short horizon and 16 texels a quad, over a canvas, following `backend`.
fn counted_side(backend: &Arc<Counting>) -> (RealSide, Arc<RealCanvas>) {
    let (mut sim, render) = crate::real::start();
    sim.horizon.t = 4.0;
    let canvas = Arc::new(
        RealCanvas::open(&Field {
            size: [2, 2],
            outcomes: vec![Default::default(); 4],
        })
        .expect("a GPU adapter for the real canvas"),
    );
    let mut side = RealSide::with_canvas(sim, render, canvas.clone())
        .following(Threaded::new(backend.clone()));
    side.set_quad_resolution(16);
    side.figure_view(FigureView {
        size: [48, 32],
        placement: Placement {
            centre: [0.0, 0.0],
            half: [0.5, 0.5],
        },
        clip: [0, 0, 48, 32],
        background: [0, 0, 0],
    });
    (side, canvas)
}

/// Frames until the source has delivered what it will for the key as it stands, and one more that draws it.
fn settle_side(side: &mut RealSide) {
    let end = Instant::now() + Duration::from_secs(120);
    loop {
        side.show_span([0.0, 0.0, 1.0, 1.0]);
        if !side.computing() {
            break;
        }
        assert!(Instant::now() < end, "the field was never computed");
        std::thread::sleep(Duration::from_millis(2));
    }
    side.show_span([0.0, 0.0, 1.0, 1.0]);
}

fn send(side: &mut RealSide, edit: SimField) {
    side.engine().set_field(SetField {
        edit: Edit::Sim(edit),
        no_history: false,
    });
}

/// The pictures swapped in and the passes begun by `edits`, each settled, after the start view's.
fn computed_by(edits: &[fn(&Plane) -> SimField]) -> (u64, usize) {
    let backend = Arc::new(Counting::default());
    let (mut side, canvas) = counted_side(&backend);
    settle_side(&mut side);
    let (shown, entered) = (canvas.shown().1, backend.entered.load(SeqCst));
    assert!(entered > 0, "the start view was computed");
    for edit in edits {
        let plane = side.engine().snapshot().sim.plane;
        send(&mut side, edit(&plane));
        settle_side(&mut side);
    }
    (
        canvas.shown().1 - shown,
        backend.entered.load(SeqCst) - entered,
    )
}

fn lock_here(plane: &Plane) -> SimField {
    SimField::Lock(engine::contract::sim_config::Lock {
        locked: true,
        z_locked: point(plane, 0.35, 0.6),
    })
}

fn unlock(_: &Plane) -> SimField {
    SimField::Lock(engine::contract::sim_config::Lock {
        locked: false,
        z_locked: [0.0; 8],
    })
}

fn longer(_: &Plane) -> SimField {
    SimField::Horizon(Horizon::at(5.0))
}

#[test]
fn real_lock_and_unlock_compute_nothing() {
    let (swapped, passes) = computed_by(&[lock_here, unlock]);
    assert_eq!(swapped, 0, "a lock and an unlock swapped in a picture");
    assert_eq!(passes, 0, "a lock and an unlock began a pass of the field");
    rejects("a horizon edit", || {
        let (swapped, passes) = computed_by(&[longer]);
        assert_eq!((swapped, passes), (0, 0), "the horizon recomputed nothing");
    });
}

/// The stored 8 × 8 field of `sim` through `backend` at a horizon of 4, locked at the plane's point `(0.35, 0.6)` when
/// `locked`, its horizon `t` when given.
fn stored_of(
    backend: &dyn FieldBackend,
    sim: &engine::contract::sim_config::SimConfig,
    locked: bool,
    t: f64,
) -> Stored {
    let mut sim = sim.clone();
    sim.horizon.t = t;
    if locked {
        if let SimField::Lock(lock) = lock_here(&sim.plane) {
            sim.lock = lock;
        }
    }
    backend.stored(&sim, [8, 8]).expect("a field")
}

#[test]
fn real_lock_the_field_reads_nothing_of_the_lock() {
    let (start, _) = crate::real::start();
    let mut tilted = start.clone();
    let p = plane_at(&view(30.0, -20.0, 25.0, 1.0), [0.1, -0.2, 0.2]);
    tilted.plane = p;
    tilted.slice.frame = LEAN_FRAME;
    let backends: [(&str, Arc<dyn FieldBackend>); 2] = [
        ("the CPU", Arc::new(Cpu)),
        (
            "(area, perimeter)",
            crate::cli::real::backend_named("area_perimeter").expect("the chart's backend"),
        ),
    ];
    for (name, backend) in &backends {
        for (view_name, sim) in [("the start view", &start), ("the tilted view", &tilted)] {
            let free = stored_of(backend.as_ref(), sim, false, 4.0);
            assert_eq!(
                stored_of(backend.as_ref(), sim, true, 4.0),
                free,
                "{name}, {view_name}: the lock changed the field"
            );
            rejects("a horizon edit", || {
                assert_eq!(stored_of(backend.as_ref(), sim, false, 5.0), free)
            });
        }
    }
}

// --- the app on the real engine ---------------------------------------------------------------------------------------

/// The app on the real engine at the capture's view, no canvas, settled two frames.
fn real_rig() -> (App<RealSide>, Headless, Layout) {
    let (sim, render) = capture_view();
    let mut app = App::new(RealSide::new(sim, render), FORMAT);
    let mut h = headless();
    for _ in 0..2 {
        let _ = h.frame(&mut app, Vec::new());
    }
    let layout = Layout::new(h.screen(), PIXELS_PER_POINT);
    (app, h, layout)
}

/// The rig with its view moved to `view` first: `Start` as opened, `Moved` panned by a quarter and zoomed in by a
/// factor of 2, `Tilted` tilted by `(30°, −20°)` turned 25°.
#[derive(Clone, Copy, Debug)]
enum Views {
    Start,
    Moved,
    Tilted,
}

fn rig_at(which: Views) -> (App<RealSide>, Headless, Layout) {
    let (mut app, mut h, layout) = real_rig();
    match which {
        Views::Start => {}
        Views::Moved => {
            let p = app.snapshot().sim.plane.clone();
            let z0 = point(&p, 0.75, 0.5);
            app.set_field(SetField {
                edit: Edit::Sim(SimField::Z0(z0)),
                no_history: false,
            });
            app.set_field(SetField {
                edit: Edit::Sim(SimField::Basis {
                    q1: p.q1.map(|x| 0.5 * x),
                    q2: p.q2.map(|x| 0.5 * x),
                }),
                no_history: false,
            });
        }
        Views::Tilted => tilt_view(&mut app),
    }
    for _ in 0..2 {
        let _ = h.frame(&mut app, Vec::new());
    }
    (app, h, layout)
}

/// The real view tilted by `(30°, −20°)` and turned 25°, under Lean each axis, through the point `(0.1, −0.2, 0.2)`
/// of the frame: one edit of the frame with its basis, and one of `z₀`.
fn tilt_view(app: &mut App<RealSide>) {
    let p = plane_at(&view(30.0, -20.0, 25.0, 1.0), [0.1, -0.2, 0.2]);
    app.set_field(SetField {
        edit: Edit::Sim(SimField::Z0(p.z0)),
        no_history: false,
    });
    app.set_field(frame_edit(LEAN_FRAME, Some((p.q1, p.q2))));
}

fn press_k_at<S: EngineSide>(h: &mut Headless, app: &mut App<S>, at: Pos2) {
    let _ = h.frame(app, vec![Event::PointerMoved(at)]);
    for events in crate::capture::key(Key::K, Modifiers::NONE) {
        let _ = h.frame(app, events);
    }
    let _ = h.frame(app, Vec::new());
}

fn close(a: &Latent, b: &Latent, tol: f64) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < tol)
}

/// Whether one more frame paints the reticle's gold ring of radius [`RETICLE_R`] centred within 10⁻³ points of `at`.
fn ring_painted<S: EngineSide>(h: &mut Headless, app: &mut App<S>, at: Pos2) -> bool {
    super::support::shapes(h, app).iter().any(|s| {
        matches!(s, egui::Shape::Circle(c) if c.radius == RETICLE_R && c.stroke.color == GOLD
            && c.center.distance(at) < 1e-3)
    })
}

fn check_k_locks_at_the_pixel(which: Views) {
    let (mut app, mut h, layout) = rig_at(which);
    let before = app.snapshot().clone();
    let pressed = lock_point(layout.field);
    assert!(
        !ring_painted(&mut h, &mut app, pressed),
        "{which:?}: a ring before the lock"
    );
    let anchor = point(
        &before.sim.plane,
        f64::from(LOCK_AT.0),
        f64::from(LOCK_AT.1),
    );
    press_k_at(&mut h, &mut app, pressed);
    let after = app.snapshot().clone();
    assert!(after.sim.lock.locked, "{which:?}: K locked");
    assert!(
        close(&after.sim.lock.z_locked, &anchor, 1e-6),
        "{which:?}: at the point pressed: {:?} against {anchor:?}",
        after.sim.lock.z_locked
    );
    assert_eq!(
        after.sim.plane, before.sim.plane,
        "{which:?}: z₀ and the basis kept"
    );
    assert_eq!(
        after.sim.chart.window, before.sim.chart.window,
        "{which:?}: the window kept"
    );
    assert_eq!(
        after.history.undo_depth,
        before.history.undo_depth + 1,
        "{which:?}: one history entry"
    );
    let at =
        reticle_at(&after.sim.lock, &after.sim.plane, layout.field).expect("the reticle in view");
    assert!(
        at.distance(pressed) < 1e-3,
        "{which:?}: the reticle at {at:?}, pressed at {pressed:?}"
    );
    assert!(
        ring_painted(&mut h, &mut app, pressed),
        "{which:?}: the ring painted at the pin"
    );
    let centre = point(&before.sim.plane, 0.5, 0.5);
    rejects("the figure's centre", || {
        assert!(close(&after.sim.lock.z_locked, &centre, 1e-6))
    });
}

#[test]
fn real_lock_k_locks_at_the_pixel_and_leaves_the_view() {
    for which in [Views::Start, Views::Moved, Views::Tilted] {
        check_k_locks_at_the_pixel(which);
    }
    let (mut off, mut h, layout) = real_rig();
    press_k_at(&mut h, &mut off, layout.compass.center());
    let free = off.snapshot().sim.lock.locked;
    rejects("K off the figure", || assert!(free, "K locked"));
}

/// The app on a side drawing the real field at a horizon of 4, 16 texels a quad, at rest: panned by a quarter first
/// when `panned`.
fn drawn_rig(panned: bool) -> (App<RealSide>, Headless, Layout) {
    let (mut sim, render) = capture_view();
    sim.horizon.t = 4.0;
    if panned {
        sim.plane.z0 = point(&sim.plane, 0.75, 0.5);
    }
    let canvas = Arc::new(
        RealCanvas::open(&Field {
            size: [2, 2],
            outcomes: vec![Default::default(); 4],
        })
        .expect("a GPU adapter for the real canvas"),
    );
    let mut side =
        RealSide::with_canvas(sim, render, canvas).following(Threaded::new(Arc::new(Cpu)));
    side.set_quad_resolution(16);
    let mut app = App::new(side, FORMAT);
    app.windows.run.quality.set_n(16);
    // The root level alone: a debug build takes minutes to refine to the screen's.
    app.windows.run.refine = false;
    let mut h = headless();
    let end = Instant::now() + Duration::from_secs(600);
    loop {
        let _ = h.frame(&mut app, Vec::new());
        if app.side().refinement().is_some_and(|r| r.settled()) && !app.side().computing() {
            break;
        }
        assert!(Instant::now() < end, "the field was never drawn");
        std::thread::sleep(Duration::from_millis(20));
    }
    let layout = Layout::new(h.screen(), PIXELS_PER_POINT);
    (app, h, layout)
}

/// The hover's sample at `at`, once the side has traced it.
fn hovered(h: &mut Headless, app: &mut App<RealSide>, at: Pos2) -> Sample {
    let end = Instant::now() + Duration::from_secs(300);
    let _ = h.frame(app, vec![Event::PointerMoved(at)]);
    loop {
        let _ = h.frame(app, Vec::new());
        let snapshot = app.snapshot().clone();
        if let Some(sample) = app.side().hover_sample(&snapshot) {
            return sample;
        }
        assert!(Instant::now() < end, "the hover was never traced");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Asserts `z` within half a texel of `ic` in each chart coordinate of `plane`, `texel` the texel's side in chart
/// coordinates, `shift` added to `z`'s first coordinate.
fn check_within_half_a_texel(plane: &Plane, z: &Latent, ic: &Latent, texel: f64, shift: f64) {
    let coords = crate::explore::manifold_view::chart_coords;
    let (a, b) = (
        coords(plane, z).expect("z on the chart"),
        coords(plane, ic).expect("the IC on the chart"),
    );
    let (ds, dt) = ((a.0 + shift - b.0).abs(), (a.1 - b.1).abs());
    eprintln!(
        "pin against the figure's IC: off by ({ds:e}, {dt:e}), half a texel {:e}",
        0.5 * texel
    );
    assert!(
        ds <= 0.5 * texel && dt <= 0.5 * texel,
        "z_locked ({:.6}, {:.6}) against the figure's IC ({:.6}, {:.6}): off by ({ds:e}, {dt:e}), half a texel {:e}",
        a.0 + shift,
        a.1,
        b.0,
        b.1,
        0.5 * texel
    );
}

#[test]
fn real_lock_the_pin_is_the_ic_the_figure_holds_at_the_pixel() {
    for panned in [false, true] {
        let (mut app, mut h, layout) = drawn_rig(panned);
        let at = lock_point(layout.field);
        let sample = hovered(&mut h, &mut app, at);
        let level = app.side().refinement().expect("a drawn grid").level;
        let texel = engine::quadtree::pow2(-level) / 16.0;
        press_k_at(&mut h, &mut app, at);
        let snapshot = app.snapshot().clone();
        assert!(snapshot.sim.lock.locked, "panned {panned}: K locked");
        let plane = &snapshot.sim.plane;
        check_within_half_a_texel(plane, &snapshot.sim.lock.z_locked, &sample.ic, texel, 0.0);
        rejects("one texel off", || {
            check_within_half_a_texel(plane, &snapshot.sim.lock.z_locked, &sample.ic, texel, texel)
        });
    }
}

#[test]
fn real_lock_the_badge_centres_unlocks_and_opens_the_inspector() {
    let (mut app, mut h, layout) = real_rig();
    let free_pin = compass::current(layout.compass, &app.snapshot().sim, &app.manifold.compass).pin;
    click(&mut h, &mut app, OPEN_INSPECTOR);
    let free_open = app.view.windows.open.clone();
    press_k_at(&mut h, &mut app, lock_point(layout.field));
    let locked = app.snapshot().clone();
    let pinned = compass::current(layout.compass, &locked.sim, &app.manifold.compass).pin;
    assert!(pinned.is_some(), "locked, the compass carries the pin");
    rejects("the free compass", || assert!(free_pin.is_some()));

    click(&mut h, &mut app, CENTRE_ON_PIN);
    let centred = app.snapshot().clone();
    assert_eq!(
        centred.history.undo_depth,
        locked.history.undo_depth + 1,
        "centre on pin, one entry"
    );
    assert_eq!(
        (centred.sim.plane.q1, centred.sim.plane.q2),
        (locked.sim.plane.q1, locked.sim.plane.q2),
        "centre on pin keeps the basis"
    );
    let centre = layout.field.center();
    let at = |s: &Snapshot| {
        reticle_at(&s.sim.lock, &s.sim.plane, layout.field).expect("the reticle in view")
    };
    assert!(
        at(&centred).distance(centre) < 1e-3,
        "the pin at the centre: {:?}",
        at(&centred)
    );
    rejects("the reticle before centre on pin", || {
        assert!(at(&locked).distance(centre) < 1e-3)
    });

    click(&mut h, &mut app, OPEN_INSPECTOR);
    assert!(
        app.view.windows.open.contains(&Window::Inspector),
        "the Inspector asked for"
    );
    rejects("open in Inspector while free", || {
        assert!(free_open.contains(&Window::Inspector))
    });

    click(&mut h, &mut app, UNLOCK);
    let _ = h.frame(&mut app, Vec::new());
    let unlocked = app.snapshot().clone();
    assert!(!unlocked.sim.lock.locked, "unlocked");
    assert_eq!(
        unlocked.sim.plane, centred.sim.plane,
        "(z₀, q₁, q₂) as it stood"
    );
    assert_eq!(
        unlocked.history.undo_depth,
        centred.history.undo_depth + 1,
        "unlock, one entry"
    );
}

// --- the compass ------------------------------------------------------------------------------------------------------

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

/// A drag from `from` by `delta`, in four moves, then a frame.
fn drag<S: EngineSide>(h: &mut Headless, app: &mut App<S>, from: Pos2, delta: egui::Vec2) {
    let mut frames = vec![vec![Event::PointerMoved(from)], vec![button(from, true)]];
    for i in 1..=4 {
        frames.push(vec![Event::PointerMoved(from + delta * (i as f32 / 4.0))]);
    }
    frames.push(vec![button(from + delta, false)]);
    frames.push(Vec::new());
    for events in frames {
        let _ = h.frame(app, events);
    }
}

/// The part of `d` off the unit direction of `n`, over `d`'s length.
fn off_normal(d: &Latent, n: &Latent) -> f64 {
    let dot = |a: &Latent, b: &Latent| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
    let unit = n.map(|x| x / dot(n, n).sqrt());
    let along = dot(d, &unit);
    let off: Latent = std::array::from_fn(|i| d[i] - along * unit[i]);
    dot(&off, &off).sqrt() / dot(d, d).sqrt()
}

fn sub(a: &Latent, b: &Latent) -> Latent {
    std::array::from_fn(|i| a[i] - b[i])
}

/// A drag across the middle of the cube's square in the mode set by `mode_button`: the snapshot before and after.
fn compass_drag(mode_button: &str) -> (Snapshot, Snapshot, Touch) {
    let (mut app, mut h, layout) = rig_at(Views::Tilted);
    click_scope(&mut h, &mut app, mode_button);
    let _ = h.frame(&mut app, Vec::new());
    let mode = app.manifold.compass.mode;
    let before = app.snapshot().clone();
    let square = compass::square(layout.compass);
    drag(&mut h, &mut app, square.center(), egui::vec2(-12.0, 9.0));
    (before, app.snapshot().clone(), mode)
}

#[test]
fn real_compass_modes_and_drags() {
    let (before, after, mode) = compass_drag(COMPASS_TILT);
    assert_eq!(mode, Touch::Tilt, "the Tilt button sets Tilt");
    assert_eq!(
        after.sim.plane.z0, before.sim.plane.z0,
        "a tilt drag leaves z₀"
    );
    assert_ne!(
        (after.sim.plane.q1, after.sim.plane.q2),
        (before.sim.plane.q1, before.sim.plane.q2),
        "a tilt drag edits the basis"
    );
    assert_eq!(
        after.history.undo_depth,
        before.history.undo_depth + 1,
        "a tilt drag, one entry"
    );

    let (before, after, mode) = compass_drag(COMPASS_SLICE);
    assert_eq!(mode, Touch::Slice, "the Slice button sets Slice");
    assert_eq!(
        (after.sim.plane.q1, after.sim.plane.q2),
        (before.sim.plane.q1, before.sim.plane.q2),
        "a slice drag leaves the basis"
    );
    assert_eq!(
        after.history.undo_depth,
        before.history.undo_depth + 1,
        "a slice drag, one entry"
    );
    let moved = sub(&after.sim.plane.z0, &before.sim.plane.z0);
    let normal = latent_normal(&before.sim.plane, &before.sim.slice.frame)
        .expect("the drawn plane's normal");
    assert!(moved.iter().any(|x| *x != 0.0), "a slice drag moves z₀");
    let off = off_normal(&moved, &normal);
    assert!(off < 1e-9, "z₀ moved along the normal: {off:e} of it off");
    rejects("a move along the depth axis alone", || {
        let mut depth = [0.0; 8];
        depth[crate::explore::manifold_view::SLICE_AXIS] = 1.0;
        assert!(off_normal(&depth, &normal) < 1e-9);
    });
    rejects("the tilt drag's z₀ check", || {
        assert_eq!(after.sim.plane.z0, before.sim.plane.z0)
    });
}

// --- Time -------------------------------------------------------------------------------------------------------------

fn place<S: EngineSide>(app: &App<S>, id: &str) -> Rect {
    app.keyboard
        .place_of(id)
        .unwrap_or_else(|| panic!("{id} placed"))
        .rect
}

#[test]
fn real_time_step_and_scrub_are_one_entry_each() {
    let (mut app, mut h, _) = real_rig();
    // From t = 0, with no history: the real app opens at the horizon, where a step has nowhere to go.
    app.set_field(SetField {
        edit: Edit::Render(engine::contract::set_field::RenderField::Playhead(
            engine::contract::render_state::Playhead { t: 0.0 },
        )),
        no_history: true,
    });
    let _ = h.frame(&mut app, Vec::new());
    let t_max = app.snapshot().sim.horizon.t;
    let depth = app.snapshot().history.undo_depth;
    click_scope(&mut h, &mut app, STEP);
    let _ = h.frame(&mut app, Vec::new());
    let stepped = app.snapshot().clone();
    assert_eq!(stepped.history.undo_depth, depth + 1, "a step, one entry");
    assert!(
        (stepped.render.playhead.t - time::time_step(t_max)).abs() < 1e-12,
        "a step moves the playhead one time step: {}",
        stepped.render.playhead.t
    );
    app.undo();
    let _ = h.frame(&mut app, Vec::new());
    let undone = app.snapshot().render.playhead.t;
    rejects("the step undone", || {
        assert!((undone - time::time_step(t_max)).abs() < 1e-12)
    });

    let rail = place(&app, SCRUBBER);
    let depth = app.snapshot().history.undo_depth;
    let (from, to) = (
        egui::pos2(rail.left() + 0.2 * rail.width(), rail.center().y),
        egui::pos2(rail.left() + 0.7 * rail.width(), rail.center().y),
    );
    let mut frames = vec![vec![Event::PointerMoved(from)], vec![button(from, true)]];
    for i in 1..=5 {
        frames.push(vec![Event::PointerMoved(
            from + (to - from) * (i as f32 / 5.0),
        )]);
    }
    frames.push(vec![button(to, false)]);
    frames.push(Vec::new());
    let mut seen = Vec::new();
    for events in frames {
        let _ = h.frame(&mut app, events);
        seen.push(app.snapshot().render.playhead.t);
    }
    seen.dedup();
    let scrubbed = app.snapshot().clone();
    assert!(seen.len() > 2, "the playhead followed the drag: {seen:?}");
    assert!(
        scrubbed.render.playhead.t > 0.5 * t_max,
        "scrubbed on: {}",
        scrubbed.render.playhead.t
    );
    assert_eq!(
        scrubbed.history.undo_depth,
        depth + 1,
        "the scrub, one entry"
    );
    rejects("a scrub read as two entries", || {
        assert_eq!(scrubbed.history.undo_depth, depth + 2)
    });
}

/// A real side at the capture's view at a horizon of 4 and the playhead `t`.
fn pin_side(t: f64) -> RealSide {
    let (mut sim, render) = capture_view();
    sim.horizon.t = 4.0;
    let mut side = RealSide::new(sim, render);
    side.engine().set_field(super::support::playhead(t, true));
    side
}

/// The marches a pinned IC costs: computed at the playhead 0, then again after `edit`.
fn marches_after(edit: SetField) -> u64 {
    let mut side = pin_side(0.0);
    let ic = point(&side.engine().snapshot().sim.plane, 0.35, 0.6);
    side.compute_ic(&ic, [0.35, 0.6]).expect("the pin's sample");
    side.engine().set_field(edit);
    side.compute_ic(&ic, [0.35, 0.6]).expect("the pin's sample");
    side.ic_marches()
}

#[test]
fn real_time_a_pin_read_at_a_new_playhead_marches_nothing() {
    let mut side = pin_side(0.0);
    let ic = point(&side.engine().snapshot().sim.plane, 0.35, 0.6);
    side.compute_ic(&ic, [0.35, 0.6]).expect("the pin's sample");
    side.engine().set_field(super::support::playhead(2.0, true));
    let again = side.compute_ic(&ic, [0.35, 0.6]).expect("the pin's sample");
    assert_eq!(
        side.ic_marches(),
        1,
        "the playhead moved, and the pin marched again"
    );
    let fresh = pin_side(2.0)
        .compute_ic(&ic, [0.35, 0.6])
        .expect("the pin's sample");
    assert_eq!(
        again, fresh,
        "the pin read again is a fresh march's at that playhead"
    );
    assert_eq!(marches_after(super::support::playhead(3.0, true)), 1);
    rejects("a horizon edit", || {
        let horizon = SetField {
            edit: Edit::Sim(SimField::Horizon(Horizon::at(5.0))),
            no_history: false,
        };
        assert_eq!(marches_after(horizon), 1, "the pin marched again");
    });
}

// --- refining ---------------------------------------------------------------------------------------------------------

/// The mock's side, reporting `fraction` as its scrub's progress.
struct Refining {
    inner: MockSide,
    fraction: Option<f64>,
}

impl EngineSide for Refining {
    type Engine = <MockSide as EngineSide>::Engine;
    fn engine(&mut self) -> &mut Self::Engine {
        self.inner.engine()
    }
    fn is_mock(&self) -> bool {
        self.inner.is_mock()
    }
    fn canvas(&self) -> Option<Arc<dyn Canvas>> {
        self.inner.canvas()
    }
    fn figure(&self, placement: Placement) -> Option<Arc<dyn Canvas>> {
        self.inner.figure(placement)
    }
    fn show_span(&mut self, span: [f64; 4]) {
        self.inner.show_span(span);
    }
    fn time_source(&mut self) -> Option<&mut dyn TimeSource> {
        self.inner.time_source()
    }
    fn refining(&self) -> Option<f64> {
        self.fraction
    }
    fn trace(&self) -> Option<&Trace> {
        self.inner.trace()
    }
    fn stain_content(&self) -> Option<crate::stain::Content> {
        self.inner.stain_content()
    }
    fn preview(&self) -> Option<Arc<dyn Canvas>> {
        self.inner.preview()
    }
    fn recompile(&mut self) {
        self.inner.recompile();
    }
    fn compute_ic(&mut self, ic: &Latent, at: [f64; 2]) -> Option<Sample> {
        self.inner.compute_ic(ic, at)
    }
}

/// The names of the app's frame over a side reporting `fraction`.
fn names_with(fraction: Option<f64>) -> Vec<crate::headless::Name> {
    let side = Refining {
        inner: MockSide::new(crate::mock::MockEngine::frozen(), None),
        fraction,
    };
    let mut app = App::new(side, FORMAT);
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    super::support::names(&mut h, &mut app)
}

/// Whether `rect`, in pixels, lies inside Time's panel at the capture's size.
fn check_inside_time(rect: [f64; 4]) {
    let time = crate::layout::Layout::new(headless().screen(), PIXELS_PER_POINT).time;
    let p = f64::from(PIXELS_PER_POINT);
    let panel = [time.min.x, time.min.y, time.max.x, time.max.y].map(|v| f64::from(v) * p);
    assert!(
        rect[0] >= panel[0] && rect[1] >= panel[1] && rect[2] <= panel[2] && rect[3] <= panel[3],
        "the reading at {rect:?} runs out of Time's panel {panel:?}"
    );
}

#[test]
fn real_time_refining_fits_the_panel() {
    let names = names_with(Some(1.0));
    let rect = names
        .iter()
        .find(|n| n.name == "refining · 100%")
        .and_then(|n| n.rect)
        .unwrap_or_else(|| {
            panic!(
                "no reading among {:?}",
                names.iter().map(|n| &n.name).collect::<Vec<_>>()
            )
        });
    check_inside_time(rect);
    let time = crate::layout::Layout::new(headless().screen(), PIXELS_PER_POINT).time;
    let edge = f64::from(time.max.x * PIXELS_PER_POINT);
    let half = (rect[2] - rect[0]) / 2.0;
    rejects("the reading half past the panel's edge", || {
        check_inside_time([edge - half, rect[1], edge + half, rect[3]]);
    });
}

fn texts_with(fraction: Option<f64>) -> Vec<String> {
    let side = Refining {
        inner: MockSide::new(crate::mock::MockEngine::frozen(), None),
        fraction,
    };
    let mut app = App::new(side, FORMAT);
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    frame_texts(&mut h, &mut app)
}

#[test]
fn real_time_refining_reads_the_sides_progress() {
    assert_eq!(refining_text(0.724), "refining · 72%");
    assert_eq!(refining_text(1.2), "refining · 100%");
    rejects("0.724 read as 73%", || {
        assert_eq!(refining_text(0.724), "refining · 73%")
    });
    let shown = texts_with(Some(0.724));
    assert!(
        shown.iter().any(|t| t == "refining · 72%"),
        "Time reads the progress: {shown:?}"
    );
    let none = texts_with(None);
    assert!(
        !none.iter().any(|t| t.starts_with(time::REFINING)),
        "no progress, no text: {none:?}"
    );
    rejects("a side reporting none", || {
        assert!(none.iter().any(|t| t == "refining · 72%"))
    });
    // The real side reports none until its scrub re-integrates.
    let (mut app, _, _) = real_rig();
    assert_eq!(app.side().refining(), None);
}
