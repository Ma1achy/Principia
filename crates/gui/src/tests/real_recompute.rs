//! The real app's quad follows the sim key: the key the store holds anchors the quad, the real march computes the quad at
//! its texel resolution, and the picture on the canvas is that field. Pass criteria, written before the runs:
//!
//! - An edit of the sim key that is no pan or zoom (the horizon) replaces the picture on the canvas with the quad of the
//!   new key, equal outcome for outcome to a one-shot compute of that quad at `N`. Control: a side that follows nothing
//!   keeps the field it was opened on.
//! - A pan and a zoom of the view start no job and swap in no picture; they move the quad on the figure (its
//!   placement) and leave the field drawn as it was. Control: a horizon edit swaps a picture in.
//! - The picture is `N × N` texels whatever the figure's size in pixels: a resize of the figure starts no job and swaps
//!   in no picture, and a change of `N` does. Control: the change of `N` swaps a picture in.
//! - A resolution the canvas cannot hold is lowered to the largest it can, never raised past the one asked for.
//!   Control: the resolution asked for, unclamped.
//! - A new field set on the canvas is what the next frame draws, pixel for pixel, at the same size as the one before
//!   (its records re-uploaded) and at another (a view built for it). Control: the frame checked against the field it
//!   replaced.
//! - The Run window's Recompute computes the field again for the key as it stands, and its Cancel stops the job in
//!   hand: the backend is entered again after Recompute, and sees its flag after Cancel. Control: neither pressed.
//! - A render-side edit (the debug view) swaps in no picture. Control: the horizon, a sim edit, does.
//! - Going back to a key already computed (the horizon edited and edited back, `N` switched and switched back) draws its
//!   quad on the first frame with no pass: the backend is entered no more, the field is the one first computed, and the
//!   overlay says it came from the cache. A key never seen computes, and the overlay says so. Control: a new key claimed
//!   to be cached.
//! - A pass cancelled by a newer key leaves nothing in the cache: going back to its key computes it, and the overlay
//!   says it did. Control: that return claimed to be cached.
//!
//! - The device check maps adapter facts to the tier: no adapter, a software renderer, and an adapter whose storage binding
//!   holds fewer samples than the largest quad are the CPU tier (a prompt); an adapter that holds that quad is the GPU tier
//!   (none). The boundary is the exact sample count of the largest quad. Control: a check that calls everything capable.
//! - The window's start (`cli::real::open_with`, the one the binary's window and these tests use) shows the device prompt
//!   on the CPU tier and not on the GPU tier, and the backend is entered no time before the prompt's OK and at least
//!   once after it; on the GPU tier it is entered with no OK asked. Control: a start whose side is not held enters the
//!   backend while the prompt is up.
//!
//! The source's own properties (cancel, failures, bits, concurrency) are `engine`'s `quadtree::march` tests.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use engine::contract::interface::EngineInterface;
use engine::contract::render_state::Playhead;
use engine::contract::set_field::{Edit, RenderField, SetField, SimField};
use engine::contract::sim_config::Horizon;
use engine::field::{Cancel, Cpu, Field, FieldBackend, Outcome, Stored};
use engine::outcome_presets::Preset;
use engine::quadtree::march::Threaded;
use engine::quadtree::planner::QuadSource;
use engine::quadtree::Quad;

use super::support::{click_scope, headless, rejects, rejects_with};
use crate::app::App;
use crate::capture::{render_frame_on, FORMAT, PIXELS_PER_POINT, SIZE};
use crate::headless::Headless;
use crate::layout::Placement;
use crate::real::{quad_resolution, start, Payload, RealCanvas};
use crate::side::{EngineSide, FigureView, RealSide};
use crate::windows::run;

/// The quad's resolution in these tests, and the figure's viewport.
const N: usize = 16;
const VIEWPORT: [u32; 2] = [48, 32];
const HALF: [f32; 2] = [0.5, 0.5];

/// The side on the start view at a short horizon, over a canvas holding a 2 × 2 field, following the real march when
/// `follow`, the figure told its size.
fn side(follow: bool) -> (RealSide, Arc<RealCanvas>) {
    let (mut sim, render) = start();
    sim.horizon.t = 4.0;
    let canvas = Arc::new(
        RealCanvas::open(&Field {
            size: [2, 2],
            outcomes: vec![Default::default(); 4],
        })
        .expect("a GPU adapter for the real canvas"),
    );
    let mut side = RealSide::with_canvas(sim, render, canvas.clone());
    if follow {
        side = side.following(Threaded::new(Arc::new(Cpu)));
    }
    side.set_quad_resolution(N);
    resize(&mut side, VIEWPORT);
    (side, canvas)
}

/// The figure told it fills `HALF` of a viewport `size` pixels wide and high.
fn resize(side: &mut RealSide, size: [u32; 2]) {
    side.figure_view(FigureView {
        size,
        placement: Placement {
            centre: [0.0, 0.0],
            half: HALF,
        },
        clip: [0, 0, size[0], size[1]],
        background: [0, 0, 0],
    });
}

/// Frames until the source has delivered what it will for the key as it stands.
fn settle(side: &mut RealSide) {
    let end = Instant::now() + Duration::from_secs(120);
    loop {
        side.show_span([0.0, 0.0, 1.0, 1.0]);
        if !side.computing() {
            break;
        }
        assert!(Instant::now() < end, "the field was never computed");
        std::thread::sleep(Duration::from_millis(2));
    }
    // The frame after the last pass is delivered draws it.
    side.show_span([0.0, 0.0, 1.0, 1.0]);
}

/// A pan of the slice within its plane: a quarter of the plane's side along its first axis.
fn pan(side: &mut RealSide) {
    let plane = side.engine().snapshot().sim.plane;
    let mut z0 = plane.z0;
    for (z, q) in z0.iter_mut().zip(plane.q1) {
        *z += 0.5 * q;
    }
    side.engine().set_field(SetField {
        edit: Edit::Sim(SimField::Z0(z0)),
        no_history: false,
    });
}

/// A zoom of the slice into the plane's centre: both axes halved.
fn zoom(side: &mut RealSide) {
    let plane = side.engine().snapshot().sim.plane;
    let halve = |v: [f64; 8]| v.map(|x| 0.5 * x);
    side.engine().set_field(SetField {
        edit: Edit::Sim(SimField::Basis {
            q1: halve(plane.q1),
            q2: halve(plane.q2),
        }),
        no_history: false,
    });
}

fn set_horizon(side: &mut RealSide, t: f64) {
    side.engine().set_field(SetField {
        edit: Edit::Sim(SimField::Horizon(Horizon::at(t))),
        no_history: false,
    });
}

/// The canvas's placement for the figure at `HALF`, as the side puts the quad there.
fn placed(side: &RealSide, canvas: &RealCanvas) -> Placement {
    let _ = side.figure(Placement {
        centre: [0.0, 0.0],
        half: HALF,
    });
    canvas.placement()
}

/// Asserts that the canvas shows the quad of `anchor` at `n` texels.
fn check_shows_the_quad(
    canvas: &RealCanvas,
    anchor: &engine::contract::sim_config::SimConfig,
    n: usize,
) {
    let quad = Quad::root(n);
    let want = Cpu.field(&quad.sim(anchor), quad.size()).expect("a field");
    assert_eq!(
        canvas.drawn_field(),
        want,
        "the canvas does not show the quad of the sim key"
    );
}

#[test]
fn a_sim_edit_replaces_the_picture_with_the_new_keys() {
    let (mut side, canvas) = side(true);
    settle(&mut side);
    let first = side.engine().snapshot().sim;
    check_shows_the_quad(&canvas, &first, N);
    set_horizon(&mut side, 5.0);
    settle(&mut side);
    let second = side.engine().snapshot().sim;
    check_shows_the_quad(&canvas, &second, N);

    let (mut idle, held) = self::side(false);
    settle(&mut idle);
    set_horizon(&mut idle, 5.0);
    settle(&mut idle);
    rejects("a side that follows nothing", || {
        check_shows_the_quad(&held, &second, N)
    });
}

/// What a view edit does to the picture: how many fields were swapped in, and the placement of the quad before and
/// after it.
fn view_edit(edit: impl Fn(&mut RealSide)) -> (u64, Placement, Placement) {
    let (mut side, canvas) = side(true);
    settle(&mut side);
    let (before, shown) = (placed(&side, &canvas), canvas.shown().1);
    edit(&mut side);
    settle(&mut side);
    (canvas.shown().1 - shown, before, placed(&side, &canvas))
}

#[test]
fn a_zoom_in_moves_the_quad_and_computes_nothing() {
    let (swapped, before, after) = view_edit(zoom);
    assert_eq!(swapped, 0, "a zoom swapped in a picture");
    assert_ne!(before, after, "a zoom did not move the quad on the figure");
    for (name, edit) in [
        ("a pan", pan as fn(&mut RealSide)),
        ("a horizon edit", |s: &mut RealSide| set_horizon(s, 5.0)),
    ] {
        rejects(name, || {
            let (swapped, _, _) = view_edit(edit);
            assert_eq!(swapped, 0, "{name} swapped in a picture");
        });
    }
}

/// A pan of the start view by a quarter of the plane's side shows the quad beside it as well: the picture is the
/// start quad and the neighbour side by side, `2N × N` texels, the backend is entered for the neighbour alone, and
/// panning back shows the start quad again with no pass. `panned` is the edit that moves the view.
fn check_pan_shows_the_neighbour(panned: fn(&mut RealSide)) {
    let backend = Arc::new(Whole::default());
    let (mut side, canvas) = side_on(&backend);
    settle(&mut side);
    let first = side.engine().snapshot().sim;
    assert_eq!(entered_by(&backend), 1, "the start quad's pass");
    panned(&mut side);
    settle(&mut side);
    assert_eq!(entered_by(&backend), 2, "the neighbour alone is computed");
    let drawn = canvas.drawn_field();
    assert_eq!(
        drawn.size,
        [2 * N, N],
        "the picture is the start quad and its neighbour"
    );
    let beside = |address| {
        let quad = Quad { address, n: N };
        Cpu.field(&quad.sim(&first), quad.size()).expect("a field")
    };
    let (left, right) = (
        beside(engine::quadtree::QuadAddress::root()),
        beside(engine::quadtree::QuadAddress {
            level: 0,
            i: 1,
            j: 0,
        }),
    );
    for y in 0..N {
        for x in 0..N {
            assert_eq!(
                drawn.at(x, y),
                left.at(x, y),
                "the start quad's texel ({x}, {y})"
            );
            assert_eq!(
                drawn.at(N + x, y),
                right.at(x, y),
                "the neighbour's texel ({x}, {y})"
            );
        }
    }
    let plane = side.engine().snapshot().sim.plane;
    let mut z0 = plane.z0;
    for (z, q) in z0.iter_mut().zip(plane.q1) {
        *z -= 0.5 * q;
    }
    side.engine().set_field(SetField {
        edit: Edit::Sim(SimField::Z0(z0)),
        no_history: false,
    });
    frame(&mut side);
    assert_eq!(entered_by(&backend), 2, "panning back computed a held quad");
    assert_eq!(
        canvas.drawn_field().size,
        [N; 2],
        "back to the start quad alone"
    );
}

#[test]
fn a_pan_shows_the_neighbour_and_computes_only_it() {
    check_pan_shows_the_neighbour(pan);
    rejects("a zoom, which shows no neighbour", || {
        check_pan_shows_the_neighbour(zoom)
    });
}

#[test]
fn the_picture_is_the_quads_texels_not_the_figures_pixels() {
    let (mut side, canvas) = side(true);
    settle(&mut side);
    assert_eq!(canvas.drawn_field().size, [N; 2], "the quad is not N × N");
    let shown = canvas.shown().1;
    resize(&mut side, [4 * VIEWPORT[0], 4 * VIEWPORT[1]]);
    settle(&mut side);
    assert_eq!(canvas.shown().1, shown, "a resize swapped in a picture");
    rejects("a change of N", || {
        side.set_quad_resolution(2 * N);
        settle(&mut side);
        assert_eq!(canvas.shown().1, shown, "a resize swapped in a picture");
    });
}

/// A resolution more than a storage buffer holds is lowered to fit it; one that fits is kept. A 1024 × 1024 field's
/// records are 184 549 376 B, 56 MiB over the 128 MiB a binding may be: the draw the canvas refused and drew nothing
/// for.
#[test]
fn a_resolution_too_big_for_a_buffer_is_lowered_to_fit() {
    let fits = |n: usize, max: usize, want: usize| {
        let got = quad_resolution(n, max);
        assert_eq!(got, want, "{n} under {max} samples is {got}, not {want}");
        assert!(got * got <= max.max(16 * 16) && got <= n.max(16));
    };
    fits(256, usize::MAX, 256);
    fits(128, usize::MAX, 128);
    fits(256, 10_000, 64);
    fits(256, 762_600, 256);
    fits(100, usize::MAX, 64);
    fits(256, 1, 16);
    rejects("the resolution asked for, unclamped", || {
        let got = 256;
        assert_eq!(
            got,
            quad_resolution(256, 10_000),
            "256 under 10000 samples is not 256"
        );
    });
}

#[test]
fn a_render_edit_swaps_in_no_picture() {
    let shown = |edit: Edit| {
        let (mut side, canvas) = side(true);
        settle(&mut side);
        let before = canvas.shown().1;
        side.engine().set_field(SetField {
            edit,
            no_history: false,
        });
        settle(&mut side);
        canvas.shown().1 - before
    };
    assert_eq!(
        shown(Edit::Render(RenderField::DebugView(true))),
        0,
        "a render edit swapped in a picture"
    );
    // The chart grid is a render edit: drawing lines recomputes nothing.
    let grid = engine::contract::render_state::Overlays {
        grid: true,
        ..Default::default()
    };
    assert_eq!(
        shown(Edit::Render(RenderField::Overlays(grid))),
        0,
        "the grid overlay swapped in a picture"
    );
    rejects("a sim edit", || {
        assert_eq!(
            shown(Edit::Sim(SimField::Horizon(Horizon::at(5.0)))),
            0,
            "a render edit swapped in a picture"
        )
    });
}

/// A `w × h` field whose sample `(x, y)` is a collision where `f(x, y)` and bounded where not.
fn pattern(size: [usize; 2], f: impl Fn(usize, usize) -> bool) -> Field {
    let outcomes = (0..size[0] * size[1])
        .map(|i| {
            let collides = f(i % size[0], i / size[0]);
            Outcome {
                state: if collides { 2 } else { 1 },
                detail: u32::from(collides),
            }
        })
        .collect();
    Field { size, outcomes }
}

/// Asserts that `rgba` shows `field`: at the centre of each sample, the sample's swatch.
fn check_shows(rgba: &[u8], canvas: &RealCanvas, field: &Field) {
    let p = canvas.placement();
    let [w, h] = SIZE.map(|n| n as f32);
    let [fw, fh] = field.size;
    let image = field.rgba8();
    for y in 0..fh {
        for x in 0..fw {
            let (s, t) = ((x as f32 + 0.5) / fw as f32, (y as f32 + 0.5) / fh as f32);
            let px = (p.centre[0] + (2.0 * s - 1.0) * p.half[0] + 1.0) / 2.0 * w;
            let py = (1.0 - (p.centre[1] + (2.0 * t - 1.0) * p.half[1])) / 2.0 * h;
            let i = (py as usize * SIZE[0] as usize + px as usize) * 4;
            let j = ((fh - 1 - y) * fw + x) * 4;
            assert_eq!(
                rgba[i..i + 3],
                image[j..j + 3],
                "the pixel at sample ({x}, {y}) is not the field's swatch"
            );
        }
    }
}

#[test]
fn a_pass_set_on_the_canvas_is_what_the_next_frame_draws() {
    let (a, b, c) = (
        pattern([2, 2], |x, y| x == y),
        pattern([2, 2], |x, y| x != y),
        // Three columns: no column edge falls on the 2×2 pictures' sample centres at ¼ and ¾, where a read lands on either side.
        pattern([3, 2], |x, y| (x + y) % 2 == 0),
    );
    let canvas = Arc::new(RealCanvas::open(&a).expect("a GPU adapter for the real canvas"));
    let (sim, render) = start();
    let mut app = App::new(RealSide::with_canvas(sim, render, canvas.clone()), FORMAT);
    let mut headless = Headless::new(SIZE, PIXELS_PER_POINT);
    let _ = headless.frame(&mut app, Vec::new());
    let mut draw = |field: &Field| {
        canvas.set_payload(Payload::outcomes(field.clone()).expect("a payload"));
        let _ = render_frame_on(canvas.as_ref(), &mut app, &mut headless);
        canvas.wait();
        render_frame_on(canvas.as_ref(), &mut app, &mut headless).rgba
    };
    let first = draw(&a);
    check_shows(&first, &canvas, &a);
    let same_size = draw(&b);
    check_shows(&same_size, &canvas, &b);
    let other_size = draw(&c);
    check_shows(&other_size, &canvas, &c);
    let back = draw(&b);
    check_shows(&back, &canvas, &b);
    rejects("the pass it replaced", || {
        check_shows(&same_size, &canvas, &a)
    });
    rejects("another size's picture", || {
        check_shows(&other_size, &canvas, &b)
    });
}

/// A backend that computes the quad at its size, counts how often it is entered, and holds a job until its flag is set
/// while `hold` is: a quad of `N` is what the cache keeps, and the wiring is what these tests are about.
#[derive(Default)]
struct Probe {
    entered: std::sync::atomic::AtomicUsize,
    stopped: std::sync::atomic::AtomicUsize,
    hold: std::sync::atomic::AtomicBool,
    /// How many jobs are inside the backend now.
    active: std::sync::atomic::AtomicUsize,
}

impl FieldBackend for Probe {
    fn field(
        &self,
        sim: &engine::contract::sim_config::SimConfig,
        size: [usize; 2],
    ) -> Result<Field, engine::field::FieldError> {
        Cpu.field(sim, size)
    }

    fn stored(
        &self,
        sim: &engine::contract::sim_config::SimConfig,
        size: [usize; 2],
    ) -> Result<Stored, engine::field::FieldError> {
        Cpu.stored(sim, size)
    }

    fn stored_until(
        &self,
        sim: &engine::contract::sim_config::SimConfig,
        size: [usize; 2],
        cancel: &Cancel,
    ) -> Result<Option<Stored>, engine::field::FieldError> {
        use std::sync::atomic::Ordering::SeqCst;
        self.entered.fetch_add(1, SeqCst);
        self.active.fetch_add(1, SeqCst);
        let out = loop {
            // Don't call `self.stored` here: it ignores `cancel`, and dropping the source joins its workers, so a pass in
            // flight at the end of a test would block that drop until the whole field was computed.
            if !self.hold.load(SeqCst) {
                break Cpu.stored_until(sim, size, cancel);
            }
            if cancel.is_set() {
                self.stopped.fetch_add(1, SeqCst);
                break Ok(None);
            }
            std::thread::sleep(Duration::from_millis(1));
        };
        self.active.fetch_sub(1, SeqCst);
        out
    }
}

/// The app on the real side following `probe` at `N` texels a quad, and the canvas it draws on.
fn app_on(probe: &Arc<Probe>) -> (App<RealSide>, crate::headless::Headless, Arc<RealCanvas>) {
    let (mut sim, render) = start();
    sim.horizon.t = 4.0;
    let canvas = Arc::new(
        RealCanvas::open(&Field {
            size: [2, 2],
            outcomes: vec![Default::default(); 4],
        })
        .expect("a GPU adapter for the real canvas"),
    );
    let service = Threaded::new(probe.clone());
    let side = RealSide::with_canvas(sim, render, canvas.clone()).following(service);
    let mut app = App::new(side, FORMAT);
    app.windows.run.quality.set_n(N);
    app.windows.run.refine = false;
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    (app, h, canvas)
}

/// The app on the real side following `probe`, its Run window open on Recompute.
fn run_window(probe: &Arc<Probe>) -> (App<RealSide>, crate::headless::Headless) {
    let (mut app, h, _) = app_on(probe);
    let ctx = h.ctx.clone();
    app.open_window(&ctx, engine::contract::view_ui::Window::Run, None);
    app.view.focus.path = vec![
        run::WINDOW.to_owned(),
        run::ACTIONS.to_owned(),
        run::RECOMPUTE.to_owned(),
    ];
    (app, h)
}

/// Frames until `done`, at most ten seconds: the job is on another thread.
fn frames_until(
    app: &mut App<RealSide>,
    h: &mut crate::headless::Headless,
    done: impl Fn() -> bool,
    within: Duration,
) -> bool {
    let end = Instant::now() + within;
    while Instant::now() < end {
        let _ = h.frame(app, Vec::new());
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    false
}

/// Frames until the Run window's buttons have held still for ten frames. The window grows into its clip over the first
/// frames and the buttons move up with it: a click at the place of the first frames lands below the window, whenever
/// the job settles fast, so a test clicks only after this.
fn window_holds_still(app: &mut App<RealSide>, h: &mut crate::headless::Headless) {
    let (mut still, mut at) = (0, None);
    let end = Instant::now() + Duration::from_secs(10);
    while still < 10 && Instant::now() < end {
        let _ = h.frame(app, Vec::new());
        let now = app.keyboard.place_of(run::RECOMPUTE).map(|p| p.rect);
        still = if now.is_some() && now == at {
            still + 1
        } else {
            0
        };
        at = now;
    }
    assert!(still >= 10, "the Run window never held still");
}

/// The opening key has been through the backend and none is in it.
fn settled(probe: &Probe) -> bool {
    use std::sync::atomic::Ordering::SeqCst;
    probe.entered.load(SeqCst) >= 1 && probe.active.load(SeqCst) == 0
}

fn entered(probe: &Probe) -> usize {
    probe.entered.load(std::sync::atomic::Ordering::SeqCst)
}

fn check_recompute(press: bool) {
    let probe = Arc::new(Probe::default());
    let (mut app, mut h) = run_window(&probe);
    assert!(frames_until(
        &mut app,
        &mut h,
        || settled(&probe),
        Duration::from_secs(60)
    ));
    let opened = entered(&probe);
    window_holds_still(&mut app, &mut h);
    if press {
        click_scope(&mut h, &mut app, run::RECOMPUTE);
    }
    let again = frames_until(
        &mut app,
        &mut h,
        || entered(&probe) > opened,
        Duration::from_secs(if press { 60 } else { 1 }),
    );
    assert!(again, "Recompute computed nothing again");
}

#[test]
fn recompute_computes_the_field_again() {
    check_recompute(true);
    rejects("a Recompute never pressed", || check_recompute(false));
}

fn check_cancel(press: bool) {
    use std::sync::atomic::Ordering::SeqCst;
    let probe = Arc::new(Probe::default());
    let (mut app, mut h) = run_window(&probe);
    assert!(frames_until(
        &mut app,
        &mut h,
        || settled(&probe),
        Duration::from_secs(60)
    ));
    window_holds_still(&mut app, &mut h);
    // Recompute, its job held; then Cancel.
    let held = entered(&probe);
    probe.hold.store(true, SeqCst);
    click_scope(&mut h, &mut app, run::RECOMPUTE);
    assert!(frames_until(
        &mut app,
        &mut h,
        || entered(&probe) > held && probe.active.load(SeqCst) > 0,
        Duration::from_secs(60)
    ));
    if press {
        app.view.focus.path = vec![
            run::WINDOW.to_owned(),
            run::ACTIONS.to_owned(),
            run::CANCEL.to_owned(),
        ];
        let _ = h.frame(&mut app, Vec::new());
        click_scope(&mut h, &mut app, run::CANCEL);
    }
    let stopped = frames_until(
        &mut app,
        &mut h,
        || probe.stopped.load(SeqCst) > 0,
        Duration::from_secs(if press { 60 } else { 1 }),
    );
    probe.hold.store(false, SeqCst);
    assert!(stopped, "Cancel stopped nothing");
}

#[test]
fn cancel_stops_the_job_in_hand() {
    check_cancel(true);
    rejects("a Cancel never pressed", || check_cancel(false));
}

/// A backend that computes the whole quad at its size, counts the passes it begins, and holds a pass until its flag is
/// set while `hold` is.
#[derive(Default)]
struct Whole {
    entered: std::sync::atomic::AtomicUsize,
    hold: std::sync::atomic::AtomicBool,
    /// How many held passes were stopped by a cancel.
    stopped: std::sync::atomic::AtomicUsize,
}

impl FieldBackend for Whole {
    fn field(
        &self,
        sim: &engine::contract::sim_config::SimConfig,
        size: [usize; 2],
    ) -> Result<Field, engine::field::FieldError> {
        Cpu.field(sim, size)
    }

    fn stored(
        &self,
        sim: &engine::contract::sim_config::SimConfig,
        size: [usize; 2],
    ) -> Result<Stored, engine::field::FieldError> {
        Cpu.stored(sim, size)
    }

    fn stored_until(
        &self,
        sim: &engine::contract::sim_config::SimConfig,
        size: [usize; 2],
        cancel: &Cancel,
    ) -> Result<Option<Stored>, engine::field::FieldError> {
        use std::sync::atomic::Ordering::SeqCst;
        self.entered.fetch_add(1, SeqCst);
        while self.hold.load(SeqCst) {
            if cancel.is_set() {
                self.stopped.fetch_add(1, SeqCst);
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        self.stored(sim, size).map(Some)
    }
}

/// The side following `backend`, as `side` follows the CPU one.
fn side_on(backend: &Arc<Whole>) -> (RealSide, Arc<RealCanvas>) {
    side_on_source(Threaded::new(backend.clone()))
}

/// The side following `source`, at the tests' quad resolution and viewport.
fn side_on_source(source: Threaded) -> (RealSide, Arc<RealCanvas>) {
    let (side, canvas) = self::side(false);
    let mut side = side.following(source);
    side.set_quad_resolution(N);
    resize(&mut side, VIEWPORT);
    (side, canvas)
}

fn entered_by(backend: &Whole) -> usize {
    backend.entered.load(std::sync::atomic::Ordering::SeqCst)
}

/// What the overlay says of the quad drawn: from the cache or not, and how many quads the cache holds.
fn overlay_of(side: &RealSide) -> (bool, usize) {
    let overlay = side.quad_overlay().expect("a quad drawn");
    assert_eq!(overlay.quads.len(), 1, "one quad of the start view");
    (
        overlay.quads[0].state == crate::side::QuadStatus::FromCache,
        overlay.cache.quads,
    )
}

/// One frame of the key as it stands: a cached quad is drawn by it, with no job.
fn frame(side: &mut RealSide) {
    side.show_span([0.0, 0.0, 1.0, 1.0]);
}

fn check_back_to_a_cached_key(claim_new_key_cached: bool) {
    let backend = Arc::new(Whole::default());
    let (mut side, canvas) = side_on(&backend);
    settle(&mut side);
    let first = side.engine().snapshot().sim;
    assert_eq!(entered_by(&backend), 1, "the first key's pass");
    assert_eq!(overlay_of(&side), (false, 1), "the first key is computed");

    set_horizon(&mut side, 5.0);
    settle(&mut side);
    assert_eq!(entered_by(&backend), 2, "the second key's pass");
    let second = side.engine().snapshot().sim;
    check_shows_the_quad(&canvas, &second, N);
    assert_eq!(overlay_of(&side), (false, 2), "the second key is computed");

    // The horizon edited back: the first quad on the first frame, no job.
    set_horizon(&mut side, 4.0);
    frame(&mut side);
    check_shows_the_quad(&canvas, &first, N);
    assert_eq!(
        overlay_of(&side),
        (true, 2),
        "the first key came from the cache"
    );
    assert!(!side.computing(), "a cached quad started a job");
    settle(&mut side);
    assert_eq!(entered_by(&backend), 2, "going back computed");

    // And on to the second, cached too, then a resolution switched away and back.
    set_horizon(&mut side, 5.0);
    frame(&mut side);
    check_shows_the_quad(&canvas, &second, N);
    assert_eq!(
        overlay_of(&side),
        (true, 2),
        "the second key came from the cache"
    );
    side.set_quad_resolution(2 * N);
    settle(&mut side);
    assert_eq!(entered_by(&backend), 3, "the other resolution's pass");
    assert_eq!(
        overlay_of(&side),
        (false, 3),
        "the other resolution is computed"
    );
    side.set_quad_resolution(N);
    frame(&mut side);
    check_shows_the_quad(&canvas, &second, N);
    assert_eq!(
        overlay_of(&side),
        (true, 3),
        "the first resolution came from the cache"
    );
    settle(&mut side);
    assert_eq!(entered_by(&backend), 3, "switching back computed");

    // A key never seen is a pass.
    set_horizon(&mut side, 6.0);
    settle(&mut side);
    assert_eq!(entered_by(&backend), 4, "a new key is a pass");
    assert_eq!(
        overlay_of(&side).0,
        claim_new_key_cached,
        "a key never seen is said to be from the cache"
    );
}

/// The adapter facts of a `kind` with a storage binding of `storage_binding` bytes.
fn facts(kind: wgpu::DeviceType, storage_binding: u64) -> crate::device::AdapterFacts {
    crate::device::AdapterFacts {
        name: "adapter".to_owned(),
        kind,
        storage_binding,
    }
}

/// The smallest storage binding that holds the largest quad's samples, found from the one rule the canvas draws by.
fn smallest_binding_holding_the_largest_quad() -> u64 {
    let largest = *crate::real::QUAD_RESOLUTIONS
        .last()
        .expect("a quad resolution");
    let need = largest * largest;
    let (mut lo, mut hi) = (0u64, u64::MAX);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if crate::real::samples_held(mid) >= need {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    lo
}

/// Asserts that `check` maps each fact to its tier, and the boundary to either side of it.
fn check_maps_facts_to_tiers(
    check: impl Fn(Option<&crate::device::AdapterFacts>) -> crate::device::Check,
) {
    use crate::device::{Found, Weakness};
    use engine::contract::quality::DeviceTier::{Cpu as CpuTier, Gpu as GpuTier};
    use wgpu::DeviceType::{Cpu as Software, DiscreteGpu, IntegratedGpu};
    let edge = smallest_binding_holding_the_largest_quad();
    let tier = |c: &crate::device::Check| (c.found, c.settings.tier, c.prompts());
    assert_eq!(
        tier(&check(None)),
        (Found::NoGpu, CpuTier, true),
        "no adapter"
    );
    let soft = check(Some(&facts(Software, u64::MAX)));
    assert_eq!(
        tier(&soft),
        (Found::Weak(Weakness::Software), CpuTier, true),
        "a software renderer"
    );
    let below = check(Some(&facts(DiscreteGpu, edge - 1)));
    assert!(
        matches!(below.found, Found::Weak(Weakness::SmallBuffers { .. })) && below.prompts(),
        "a binding one byte short of the largest quad: {:?}",
        below.found
    );
    for kind in [DiscreteGpu, IntegratedGpu] {
        let at = check(Some(&facts(kind, edge)));
        assert_eq!(
            tier(&at),
            (Found::Capable, GpuTier, false),
            "{kind:?} at the edge"
        );
    }
}

#[test]
fn the_device_check_maps_adapter_facts_to_tiers() {
    check_maps_facts_to_tiers(crate::device::check);
    rejects("a check that calls everything capable", || {
        check_maps_facts_to_tiers(|facts| {
            let mut c = crate::device::check(facts);
            c.found = crate::device::Found::Capable;
            c.settings.tier = engine::contract::quality::DeviceTier::Gpu;
            c
        })
    });
}

/// The window's start as `value` forces the check, its backend `probe`, and the app on it as the window builds it.
fn device_app(value: &str, probe: &Arc<Probe>) -> (App<RealSide>, crate::headless::Headless) {
    let (side, _canvas, check) =
        crate::cli::real::open_with(probe.clone(), Some(value)).expect("a GPU adapter");
    let mut app = App::new(side, FORMAT).with_device_check(&check);
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    (app, h)
}

/// A watchdog for a test's blocking calls that have no deadline of their own, such as dropping a service whose worker
/// is mid-pass: unless disarmed (dropped) within `limit`, `on_expiry` runs with the message, and the test process's
/// default is to print it and abort, so a hang fails in seconds with a reason instead of holding a CI shard.
struct Deadline {
    disarm: Option<std::sync::mpsc::Sender<()>>,
    watcher: Option<std::thread::JoinHandle<()>>,
}

impl Deadline {
    fn arm(what: &'static str, limit: Duration) -> Self {
        Self::arm_with(what, limit, |message| {
            eprintln!("{message}");
            std::process::abort();
        })
    }

    fn arm_with(
        what: &'static str,
        limit: Duration,
        on_expiry: impl FnOnce(String) + Send + 'static,
    ) -> Self {
        let (disarm, armed) = std::sync::mpsc::channel::<()>();
        let watcher = std::thread::spawn(move || {
            if armed.recv_timeout(limit) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
                on_expiry(format!("{what}: still blocked after {limit:?}"));
            }
        });
        Self {
            disarm: Some(disarm),
            watcher: Some(watcher),
        }
    }
}

impl Drop for Deadline {
    fn drop(&mut self) {
        drop(self.disarm.take());
        if let Some(watcher) = self.watcher.take() {
            let _ = watcher.join();
        }
    }
}

/// A backend whose pass ignores its cancel until `released`: what a hung pass looks like to the source's drop.
#[derive(Default)]
struct Stuck {
    entered: std::sync::atomic::AtomicBool,
    released: std::sync::atomic::AtomicBool,
}

impl FieldBackend for Stuck {
    fn field(
        &self,
        sim: &engine::contract::sim_config::SimConfig,
        size: [usize; 2],
    ) -> Result<Field, engine::field::FieldError> {
        Cpu.field(sim, size)
    }

    fn stored(
        &self,
        sim: &engine::contract::sim_config::SimConfig,
        size: [usize; 2],
    ) -> Result<Stored, engine::field::FieldError> {
        Cpu.stored(sim, size)
    }

    fn stored_until(
        &self,
        _sim: &engine::contract::sim_config::SimConfig,
        _size: [usize; 2],
        _cancel: &Cancel,
    ) -> Result<Option<Stored>, engine::field::FieldError> {
        use std::sync::atomic::Ordering::SeqCst;
        self.entered.store(true, SeqCst);
        while !self.released.load(SeqCst) {
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(None)
    }
}

/// Whether the watchdog fires while a service is dropped over a pass that ignores its cancel; a helper frees the pass
/// after the limit so the drop always returns.
fn drop_over_stuck_pass_fires(arm: bool) -> bool {
    use std::sync::atomic::Ordering::SeqCst;
    let backend = Arc::new(Stuck::default());
    let mut service = Threaded::new(backend.clone());
    let (sim, _) = start();
    let quad = Quad::root(N);
    service.submit(&engine::quadtree::planner::Request {
        quad,
        sim: quad.sim(&sim),
        key: engine::quadtree::cache::QuadKey::from(
            &sim,
            &quad,
            engine::quadtree::cache::Source::cpu(),
        ),
        checker: None,
    });
    let end = Instant::now() + Duration::from_secs(60);
    while !backend.entered.load(SeqCst) {
        assert!(Instant::now() < end, "the pass never began");
        std::thread::sleep(Duration::from_millis(1));
    }
    let fired = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = fired.clone();
    let watch = arm.then(|| {
        Deadline::arm_with("the source's drop", Duration::from_millis(300), move |_| {
            flag.store(true, SeqCst);
        })
    });
    let freed = backend.clone();
    let release = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(1200));
        freed.released.store(true, SeqCst);
    });
    drop(service);
    drop(watch);
    release.join().expect("the release thread");
    fired.load(SeqCst)
}

#[test]
fn a_source_dropped_over_a_pass_that_will_not_stop_trips_the_deadline() {
    assert!(
        drop_over_stuck_pass_fires(true),
        "the deadline did not fire while the drop was blocked"
    );
    rejects("no deadline armed", || {
        assert!(
            drop_over_stuck_pass_fires(false),
            "the deadline did not fire while the drop was blocked"
        )
    });
}

/// Clicks the prompt's OK button, found by its accessible name.
fn click_ok(app: &mut App<RealSide>, h: &mut crate::headless::Headless) {
    let output = h.frame(app, Vec::new());
    let ok = h
        .names(&output)
        .into_iter()
        .find(|n| n.name == "OK")
        .and_then(|n| n.rect)
        .expect("an OK button on the prompt");
    let centre = eframe::egui::pos2(
        ((ok[0] + ok[2]) / 2.0) as f32 / PIXELS_PER_POINT,
        ((ok[1] + ok[3]) / 2.0) as f32 / PIXELS_PER_POINT,
    );
    for events in crate::capture::click(centre) {
        let _ = h.frame(app, events);
    }
}

/// Whether the device check's prompt is up for the check `value` forces, and the backend's entries after a second of
/// frames before any OK.
fn prompt_and_entries(value: &str) -> (bool, usize) {
    let probe = Arc::new(Probe::default());
    let (mut app, mut h) = device_app(value, &probe);
    frames_until(&mut app, &mut h, || false, Duration::from_secs(1));
    (app.device_prompt_up(), entered(&probe))
}

fn check_prompt_and_gate() {
    for value in ["none", "weak"] {
        let (up, before) = prompt_and_entries(value);
        assert!(up, "{value}: no prompt");
        assert_eq!(before, 0, "{value}: the backend was entered before the OK");
    }
    let (up, entries) = prompt_and_entries("capable");
    assert!(!up, "a capable device is asked nothing");
    assert!(entries >= 1, "a capable device computed nothing");
    // The OK releases the computing, once, and the prompt goes.
    let probe = Arc::new(Probe::default());
    let (mut app, mut h) = device_app("weak", &probe);
    app.side().recompute();
    frames_until(&mut app, &mut h, || false, Duration::from_millis(500));
    assert_eq!(
        entered(&probe),
        0,
        "a Recompute started a job under the prompt"
    );
    click_ok(&mut app, &mut h);
    assert!(!app.device_prompt_up(), "the OK left the prompt up");
    assert!(
        frames_until(
            &mut app,
            &mut h,
            || entered(&probe) >= 1,
            Duration::from_secs(60)
        ),
        "nothing was computed after the OK"
    );
}

#[test]
fn the_prompt_shows_on_the_cpu_tier_and_nothing_computes_before_its_ok() {
    // Every app here is dropped with a pass possibly in flight; a drop that waits on one fails by this deadline.
    let _deadline = Deadline::arm("the prompt test", Duration::from_secs(600));
    check_prompt_and_gate();
    rejects("a side that is not held under the prompt", || {
        let probe = Arc::new(Probe::default());
        let (mut app, mut h) = device_app("weak", &probe);
        app.side().hold_compute(false);
        frames_until(&mut app, &mut h, || false, Duration::from_secs(1));
        assert_eq!(entered(&probe), 0, "the backend was entered before the OK");
    });
}

#[test]
fn going_back_to_an_earlier_key_shows_its_quad_with_no_pass() {
    check_back_to_a_cached_key(false);
    rejects("a new key claimed to be cached", || {
        check_back_to_a_cached_key(true)
    });
}

fn check_cancelled_pass_is_not_kept(claim_cached: bool) {
    use std::sync::atomic::Ordering::SeqCst;
    let backend = Arc::new(Whole::default());
    backend.hold.store(true, SeqCst);
    let (mut side, canvas) = side_on(&backend);
    frame(&mut side);
    let end = Instant::now() + Duration::from_secs(60);
    while entered_by(&backend) == 0 {
        assert!(Instant::now() < end, "the first pass never began");
        std::thread::sleep(Duration::from_millis(1));
    }
    // A newer key cancels it; the new pass is let run.
    set_horizon(&mut side, 5.0);
    backend.hold.store(false, SeqCst);
    settle(&mut side);
    assert_eq!(entered_by(&backend), 2, "the passes begun");
    assert_eq!(
        overlay_of(&side),
        (false, 1),
        "only the finished quad is kept"
    );
    // Back to the cancelled key: a pass, not the cache.
    set_horizon(&mut side, 4.0);
    frame(&mut side);
    assert!(side.computing(), "the cancelled key was not computed again");
    settle(&mut side);
    assert_eq!(entered_by(&backend), 3, "the cancelled key's pass again");
    let first = side.engine().snapshot().sim;
    check_shows_the_quad(&canvas, &first, N);
    assert_eq!(
        overlay_of(&side).0,
        claim_cached,
        "a cancelled pass is said to be from the cache"
    );
}

#[test]
fn a_cancelled_pass_leaves_nothing_in_the_cache() {
    check_cancelled_pass_is_not_kept(false);
    rejects("a cancelled key claimed to be cached", || {
        check_cancelled_pass_is_not_kept(true)
    });
}

/// The real app zoomed out to a 3 × 3 grid of quads, panned a quad to the right and back, with the quad lines overlay
/// `on`, rendered: the screenshot of the grid after a pan. `PRIN_SHOT_DIR` names a directory to write it into.
fn overlay_shot(on: bool) -> crate::capture::Shot {
    use engine::contract::render_state::Overlays;
    use engine::contract::set_field::RenderField;
    let probe = Arc::new(Probe::default());
    let (mut app, mut h, canvas) = app_on(&probe);
    // The passes are counted as entered, and a coarse cover job cancelled as the view rests is one: the count is of the
    // quads the view asks for.
    app.windows.run.motion = false;
    let edit = |app: &mut App<RealSide>, edit| {
        app.set_field(SetField {
            edit,
            no_history: false,
        })
    };
    if on {
        edit(
            &mut app,
            Edit::Render(RenderField::Overlays(Overlays {
                quad_lines: true,
                ..Default::default()
            })),
        );
    }
    let anchor = app.snapshot().sim.plane.clone();
    // Zoomed out to twice the plane's side: the cells -1 to 1 of both axes.
    let double = |v: [f64; 8]| v.map(|x| 2.0 * x);
    edit(
        &mut app,
        Edit::Sim(SimField::Basis {
            q1: double(anchor.q1),
            q2: double(anchor.q2),
        }),
    );
    let at = |app: &mut App<RealSide>, shift: f64| {
        let mut z0 = anchor.z0;
        for (z, q) in z0.iter_mut().zip(anchor.q1) {
            *z += 2.0 * shift * q;
        }
        edit(app, Edit::Sim(SimField::Z0(z0)));
    };
    let settled_at = |app: &mut App<RealSide>, h: &mut crate::headless::Headless, passes| {
        let done = || {
            entered(&probe) >= passes && probe.active.load(std::sync::atomic::Ordering::SeqCst) == 0
        };
        assert!(
            frames_until(app, h, done, Duration::from_secs(300)),
            "the {passes}th pass never finished"
        );
        for _ in 0..20 {
            let _ = h.frame(app, Vec::new());
        }
        assert_eq!(
            entered(&probe),
            passes,
            "more passes than the quads asked for"
        );
    };
    settled_at(&mut app, &mut h, 9);
    at(&mut app, 1.0);
    settled_at(&mut app, &mut h, 12);
    at(&mut app, 0.0);
    // Back where it was: every quad is held, none computes.
    settled_at(&mut app, &mut h, 12);
    let shot = render_frame_on(canvas.as_ref(), &mut app, &mut h);
    if let Some(dir) = std::env::var_os("PRIN_SHOT_DIR") {
        let name = if on {
            "grid_overlay"
        } else {
            "grid_no_overlay"
        };
        crate::capture::write(&shot, &std::path::Path::new(&dir).join(name)).expect("written");
    }
    shot
}

/// How many pixels of `shot` are within 12 of `rgb` on every channel.
fn pixels_near(shot: &crate::capture::Shot, rgb: [u8; 3]) -> usize {
    shot.rgba
        .chunks_exact(4)
        .filter(|p| (0..3).all(|k| p[k].abs_diff(rgb[k]) <= 12))
        .count()
}

/// Pass criteria, written before the run: on the grid of nine quads zoomed out, then panned a quad right (three new
/// quads computed, twelve passes in all) and back (no pass: all nine held), the overlay's border colours for a quad
/// computed and one drawn from the cache are each on at least 200 pixels of the frame; with the overlay off neither
/// is on 20. The quad lines overlay is what the owner checks the grid by, so a frame that has neither colour is no grid
/// drawn.
#[test]
fn the_grid_overlay_is_drawn_on_the_real_app_after_a_pan() {
    let computed = [255, 200, 40];
    let cached = [60, 200, 255];
    let shot = overlay_shot(true);
    assert!(
        pixels_near(&shot, computed) >= 200,
        "no computed quad's border"
    );
    assert!(pixels_near(&shot, cached) >= 200, "no cached quad's border");
    let bare = overlay_shot(false);
    rejects("a frame with the overlay off", || {
        assert!(
            pixels_near(&bare, computed) >= 200,
            "no computed quad's border"
        );
    });
}

/// Edits the view to the plane's basis scaled by `scale`, about its centre: a zoom out to `scale` times the plane's side.
fn zoom_to(side: &mut RealSide, scale: f64) {
    let plane = side.engine().snapshot().sim.plane;
    side.engine().set_field(SetField {
        edit: Edit::Sim(SimField::Basis {
            q1: plane.q1.map(|x| scale * x),
            q2: plane.q2.map(|x| scale * x),
        }),
        no_history: false,
    });
}

/// Pans the view by `quads` quad widths along its first axis, from where it was anchored.
fn pan_quads(side: &mut RealSide, anchor: &engine::contract::sim_config::Plane, quads: f64) {
    let mut z0 = anchor.z0;
    for (z, q) in z0.iter_mut().zip(anchor.q1) {
        *z += 2.0 * quads * q;
    }
    side.engine().set_field(SetField {
        edit: Edit::Sim(SimField::Z0(z0)),
        no_history: false,
    });
}

/// A backend that writes down the centre of each pass's window, in the order the passes begin, and marches nothing: it
/// keeps no records and its outcomes are blank.
///
/// Don't march here: only the order is read, and a march runs on a pool of a thread a core. Beside other tests' marches,
/// each on a pool of its own, the passes then take minutes and reach [`settle`]'s deadline.
#[derive(Default)]
struct Order {
    seen: Mutex<Vec<[f64; 2]>>,
}

impl FieldBackend for Order {
    fn field(
        &self,
        _: &engine::contract::sim_config::SimConfig,
        size: [usize; 2],
    ) -> Result<Field, engine::field::FieldError> {
        Ok(Field {
            size,
            outcomes: vec![Default::default(); size[0] * size[1]],
        })
    }

    fn stored(
        &self,
        sim: &engine::contract::sim_config::SimConfig,
        _: [usize; 2],
    ) -> Result<Stored, engine::field::FieldError> {
        let centre = sim.chart.window.centre;
        self.seen.lock().expect("the seen lock").push(centre);
        Err(engine::field::FieldError::NoRecords)
    }
}

/// Pass criteria, written before the run: on the grid of nine quads (the plane zoomed out to twice its side, the cells
/// -1 to 1), the passes begin nearest the view's centre first: the first pass is the cell holding the centre and each
/// later pass's window is no nearer the centre than the one before. Control: the cells in row-major order.
fn check_passes_begin_at_the_centre(row_major: bool) {
    let backend = Arc::new(Order::default());
    // One worker: the source starts its jobs in the order they were submitted, which is the order checked. Don't use
    // the register's count: two workers that take the centre and a neighbour in turn reach the backend in either order.
    let (mut side, _canvas) = side_on_source(Threaded::with_workers(backend.clone(), 1));
    // The first frame anchors the view; the zoom then shows its neighbours.
    frame(&mut side);
    let anchor = side.engine().snapshot().sim.plane;
    zoom_to(&mut side, 2.0);
    settle(&mut side);
    let mut seen = backend.seen.lock().expect("the seen lock").clone();
    assert_eq!(seen.len(), 9, "a pass for each of nine quads");
    assert_eq!(
        anchor.q1.map(|x| x * 2.0),
        side.engine().snapshot().sim.plane.q1,
        "the zoom"
    );
    if row_major {
        seen.sort_by(|a, b| a[1].total_cmp(&b[1]).then(a[0].total_cmp(&b[0])));
    }
    let centre = [0.5, 0.5];
    let d = |c: &[f64; 2]| (c[0] - centre[0]).powi(2) + (c[1] - centre[1]).powi(2);
    assert_eq!(
        seen[0], centre,
        "nearest: the first pass is not the cell holding the centre"
    );
    for pair in seen.windows(2) {
        assert!(
            d(&pair[0]) <= d(&pair[1]),
            "nearest: the pass at {:?} began before the nearer one at {:?}",
            pair[0],
            pair[1]
        );
    }
}

#[test]
fn passes_begin_at_the_view_centre_and_work_outwards() {
    check_passes_begin_at_the_centre(false);
    rejects("row-major order", || check_passes_begin_at_the_centre(true));
}

/// Pass criteria: with the centre quad's pass held, a pan that takes its quad off the view (a hundred quads) cancels
/// that pass; a pan that keeps it in view (a quarter quad) cancels nothing within two seconds. Control: the quarter pan
/// claimed to cancel.
fn leaving_cancels(quads: f64, within: Duration) -> bool {
    use std::sync::atomic::Ordering::SeqCst;
    let backend = Arc::new(Whole::default());
    backend.hold.store(true, SeqCst);
    let (mut side, _canvas) = side_on(&backend);
    frame(&mut side);
    let anchor = side.engine().snapshot().sim.plane;
    zoom_to(&mut side, 2.0);
    let end = Instant::now() + Duration::from_secs(60);
    while entered_by(&backend) < 1 {
        frame(&mut side);
        assert!(Instant::now() < end, "the centre quad's pass never began");
        std::thread::sleep(Duration::from_millis(2));
    }
    pan_quads(&mut side, &anchor, quads);
    let end = Instant::now() + within;
    while Instant::now() < end && backend.stopped.load(SeqCst) == 0 {
        frame(&mut side);
        std::thread::sleep(Duration::from_millis(2));
    }
    let stopped = backend.stopped.load(SeqCst) > 0;
    backend.hold.store(false, SeqCst);
    side.cancel_compute();
    stopped
}

#[test]
fn a_quad_that_leaves_the_view_cancels_its_pass() {
    assert!(
        leaving_cancels(100.0, Duration::from_secs(60)),
        "a quad off the view kept its pass"
    );
    assert!(
        !leaving_cancels(0.25, Duration::from_secs(2)),
        "a quad still in view had its pass cancelled"
    );
    rejects("a quad still in view", || {
        assert!(leaving_cancels(0.25, Duration::from_secs(2)), "kept");
    });
}

/// The quads the side holds for `span` with the egui layer `shown` or hidden, once the passes are delivered: the overlay
/// lists the grid drawn.
fn quads_for(span: [f64; 4], layer_shown: bool) -> usize {
    let (mut side, _canvas) = side(true);
    side.layer_shown(layer_shown);
    let end = Instant::now() + Duration::from_secs(120);
    loop {
        side.show_span(span);
        if !side.computing() {
            break;
        }
        assert!(Instant::now() < end, "the field was never computed");
        std::thread::sleep(Duration::from_millis(2));
    }
    side.show_span(span);
    side.quad_overlay().expect("a quad wanted").quads.len()
}

/// With the egui layer hidden the figure shows more of the plane, and the quads follow it: the grid the side wants
/// covers the span of the field shown. Shown, the quads stay on `[0,1]²` whatever span the figure shows. Criterion: the
/// shown span `[0,1]²` is one quad in both states; a span reaching half a unit past each side wants more quads hidden
/// and still one quad with the layer shown. Control: the shown span asked of a hidden layer leaves one quad, so a side
/// that ignored the span fails the growth check; a layer shown that followed the span fails the one-quad check.
fn check_quads_follow_the_span(span: [f64; 4], layer_shown: bool) {
    assert_eq!(
        quads_for([0.0, 0.0, 1.0, 1.0], layer_shown),
        1,
        "start view"
    );
    let got = quads_for(span, layer_shown);
    if layer_shown {
        assert_eq!(
            got, 1,
            "{got} quads for the span {span:?} with the layer shown"
        );
    } else {
        assert!(
            got > 1,
            "{got} quads for the span {span:?}, no more than one"
        );
    }
}

#[test]
fn the_quads_follow_the_span_of_the_field_shown() {
    let wide = [-0.5, -0.5, 1.5, 1.5];
    check_quads_follow_the_span(wide, false);
    check_quads_follow_the_span(wide, true);
    rejects("the shown span, which wants no more quads", || {
        check_quads_follow_the_span([0.0, 0.0, 1.0, 1.0], false)
    });
    rejects("a layer shown whose quads follow the span", || {
        check_quads_follow_the_span(wide, false);
        assert_eq!(quads_for(wide, false), 1, "followed the span");
    });
}

/// Pass criteria, written before the run. On the real app switched to the free-fall plane (window ±1.5) the landmarks'
/// markers are drawn in the points' ink where the plane puts them: the body-1 marker's diamond at `ξ = ½`, `η = 0`, and a
/// Lagrange marker at `(0, √3/2)`, each with at least 40 ink pixels within 8 pixels of the point's expected pixel, which
/// is the field rectangle's `(ξ + 3/2)/3` of its width and `(η + 3/2)/3` of its height up from the bottom (the field is
/// the figure's, so this does not read the overlay's own placement). Controls: the pixel the unit square would put them
/// at (half-width 1, the latent chart's window) has no ink; and with the landmarks switched off there is none at the
/// right one.
fn free_fall_marker_pixels(landmarks_on: bool) -> (usize, usize) {
    use engine::outcome_presets::Preset;
    let probe = Arc::new(Probe::default());
    let (mut app, mut h, canvas) = app_on(&probe);
    app.windows.run.motion = false;
    app.lines.landmarks = landmarks_on;
    app.set_field(SetField {
        edit: Edit::Sim(SimField::Chart(Preset::FreeFall.sim().chart)),
        no_history: false,
    });
    assert!(
        frames_until(
            &mut app,
            &mut h,
            || entered(&probe) >= 1 && probe.active.load(std::sync::atomic::Ordering::SeqCst) == 0,
            Duration::from_secs(300)
        ),
        "the free-fall field was never computed"
    );
    for _ in 0..20 {
        let _ = h.frame(&mut app, Vec::new());
    }
    let shot = render_frame_on(canvas.as_ref(), &mut app, &mut h);
    let ppp = f64::from(PIXELS_PER_POINT);
    let layout = crate::layout::Layout::new(h.screen(), PIXELS_PER_POINT);
    let field = layout.field;
    let ink = [0xF2, 0xC1, 0x4E];
    let near = |at: [f64; 2]| -> usize {
        let (cx, cy) = (at[0] * ppp, at[1] * ppp);
        let mut n = 0;
        for y in (cy as i64 - 8)..=(cy as i64 + 8) {
            for x in (cx as i64 - 8)..=(cx as i64 + 8) {
                let k = 4 * (y as usize * shot.size[0] as usize + x as usize);
                if (0..3).all(|c| shot.rgba[k + c].abs_diff(ink[c]) <= 40) {
                    n += 1;
                }
            }
        }
        n
    };
    let point = |xi: f64, eta: f64, half: f64| -> [f64; 2] {
        [
            f64::from(field.min.x) + (xi + half) / (2.0 * half) * f64::from(field.width()),
            f64::from(field.max.y) - (eta + half) / (2.0 * half) * f64::from(field.height()),
        ]
    };
    let h3 = 3f64.sqrt() / 2.0;
    (
        near(point(0.5, 0.0, 1.5)).min(near(point(0.0, h3, 1.5))),
        near(point(0.5, 0.0, 1.0)).max(near(point(0.0, h3, 1.0))),
    )
}

#[test]
fn the_free_fall_markers_are_drawn_where_the_plane_puts_them_on_the_real_app() {
    let (at_window, at_unit_square) = free_fall_marker_pixels(true);
    assert!(
        at_window >= 40,
        "no marker at the plane's point: {at_window} ink pixels"
    );
    rejects("the pixel the unit square would put the markers at", || {
        assert!(at_unit_square >= 40, "no marker at {at_unit_square}")
    });
    let (off, _) = free_fall_marker_pixels(false);
    rejects("the landmarks switched off", || {
        assert!(off >= 40, "no marker with the landmarks off: {off}")
    });
}

/// Pass criteria, written before the run. On the real app switched to the Šuvakov plane at equal masses (window
/// `[0, r]²`, `r` the bound radius √(5/6)) the landmarks' markers are drawn in the points' ink where the plane puts them:
/// butterfly I at the velocity `(0.30689, 0.12551)` and moth I at `(0.46444, 0.39606)`, each with at least 40 ink pixels
/// within 8 pixels of the point's expected pixel, which is the field rectangle's `p₁/r` of its width and `p₂/r` of its
/// height up from the bottom. Controls: the pixel the axes swapped would put them at has no ink (its distance from the
/// true one is far over the 8 pixels), and with the landmarks switched off there is none at the right one.
fn suvakov_marker_pixels(landmarks_on: bool) -> (usize, usize) {
    use engine::outcome_presets::Preset;
    let probe = Arc::new(Probe::default());
    let (mut app, mut h, canvas) = app_on(&probe);
    app.windows.run.motion = false;
    app.lines.landmarks = landmarks_on;
    app.set_field(SetField {
        edit: Edit::Sim(SimField::Chart(Preset::SuvakovPlane.sim().chart)),
        no_history: false,
    });
    assert!(
        frames_until(
            &mut app,
            &mut h,
            || entered(&probe) >= 1 && probe.active.load(std::sync::atomic::Ordering::SeqCst) == 0,
            Duration::from_secs(300)
        ),
        "the Šuvakov field was never computed"
    );
    for _ in 0..20 {
        let _ = h.frame(&mut app, Vec::new());
    }
    let shot = render_frame_on(canvas.as_ref(), &mut app, &mut h);
    let ppp = f64::from(PIXELS_PER_POINT);
    let layout = crate::layout::Layout::new(h.screen(), PIXELS_PER_POINT);
    let field = layout.field;
    let ink = [0xF2, 0xC1, 0x4E];
    let near = |at: [f64; 2]| -> usize {
        let (cx, cy) = (at[0] * ppp, at[1] * ppp);
        let mut n = 0;
        for y in (cy as i64 - 8)..=(cy as i64 + 8) {
            for x in (cx as i64 - 8)..=(cx as i64 + 8) {
                let k = 4 * (y as usize * shot.size[0] as usize + x as usize);
                if (0..3).all(|c| shot.rgba[k + c].abs_diff(ink[c]) <= 40) {
                    n += 1;
                }
            }
        }
        n
    };
    let r = engine::chart_authoring::suvakov::SuvakovPreset::equal().radius();
    let point = |p: [f64; 2]| -> [f64; 2] {
        [
            f64::from(field.min.x) + p[0] / r * f64::from(field.width()),
            f64::from(field.max.y) - p[1] / r * f64::from(field.height()),
        ]
    };
    let butterfly = [0.30689, 0.12551];
    let moth = [0.46444, 0.39606];
    (
        near(point(butterfly)).min(near(point(moth))),
        near(point([butterfly[1], butterfly[0]])).max(near(point([moth[1], moth[0]]))),
    )
}

#[test]
fn the_suvakov_markers_are_drawn_where_the_plane_puts_them_on_the_real_app() {
    let (at_velocity, swapped) = suvakov_marker_pixels(true);
    assert!(
        at_velocity >= 40,
        "no marker at the plane's point: {at_velocity} ink pixels"
    );
    rejects(
        "the pixel the swapped axes would put the markers at",
        || assert!(swapped >= 40, "no marker at {swapped}"),
    );
    let (off, _) = suvakov_marker_pixels(false);
    rejects("the landmarks switched off", || {
        assert!(off >= 40, "no marker with the landmarks off: {off}")
    });
}

/// The outcomes-only payload's read side is well defined: its Δ_sync is the default, so `t·τ/Δ_sync` is a number for
/// every tick, never 0/0 at τ = 0.
fn check_outcomes_grid(inputs: &engine::contract::stain::view::FrameInputs) {
    assert_eq!(
        inputs.delta_sync,
        engine::time_coordinate::sync_quantum() as f32,
        "the outcomes-only payload's Δ_sync is not the default"
    );
    let x = 1000.0f32 * inputs.dt_macro / inputs.delta_sync;
    assert!(
        x.is_finite(),
        "the outcomes-only read side's t·τ/Δ_sync is {x}"
    );
}

#[test]
fn real_outcomes_only_payload_reads_on_the_default_grid() {
    check_outcomes_grid(&crate::real::blank().inputs);
    rejects("a payload whose Δ_sync is 0", || {
        let mut inputs = crate::real::blank().inputs;
        inputs.delta_sync = 0.0;
        check_outcomes_grid(&inputs)
    });
}

/// The app's horizon, written `alone` or as it is, taken to `to` by the Run window's Recompute, the playhead at rest on it, and undone.
fn check_horizon_playhead(to: f64, alone: bool) {
    let probe = Arc::new(Probe::default());
    let (mut app, mut h) = run_window(&probe);
    let t = app.side().engine().snapshot().sim.horizon.t;
    app.side().engine().set_field(SetField {
        edit: Edit::Render(RenderField::Playhead(Playhead { t })),
        no_history: true,
    });
    let read = |app: &mut App<RealSide>| {
        let s = app.side().engine().snapshot();
        [s.sim.horizon.t, s.render.playhead.t]
    };
    let before = read(&mut app);
    window_holds_still(&mut app, &mut h);
    app.windows.run.t_horizon = to;
    click_scope(&mut h, &mut app, run::RECOMPUTE);
    if alone {
        app.side().engine().set_field(SetField {
            edit: Edit::Render(RenderField::Playhead(Playhead { t })),
            no_history: true,
        });
    }
    assert_eq!(read(&mut app), [to, to], "the horizon and the playhead");
    app.side().engine().undo();
    assert_eq!(read(&mut app), before, "undone");
}

// Criterion: the Run window's horizon, lowered or raised, takes the playhead at rest on it along, and one undo restores
// both. Control: the horizon written alone.
#[test]
fn the_run_windows_horizon_takes_the_playhead() {
    check_horizon_playhead(2.0, false);
    check_horizon_playhead(60.0, false);
    let (what, expected) = ("the horizon alone", "the horizon and the playhead");
    rejects_with(what, expected, || check_horizon_playhead(2.0, true));
}

/// Fails unless a capture opened with these flags shows its horizon's time.
fn check_capture(preset: Option<Preset>, horizon: Option<&str>, want: f64, on: fn(&mut RealSide)) {
    let (mut side, _) = crate::cli::real::open_capture_following(
        Arc::new(Cpu),
        preset,
        &[],
        None,
        horizon,
        (None, None),
        &[],
    )
    .expect("the capture's side");
    on(&mut side);
    let s = side.engine().snapshot();
    assert_eq!(
        [s.sim.horizon.t, s.render.playhead.t],
        [want, want],
        "the capture's horizon and playhead"
    );
}

// Criterion: a capture opens with its playhead on its horizon, given by its flag, by its preset or by neither. Control:
// the capture view's own time under a horizon of 2.
#[test]
fn a_capture_starts_at_its_horizon() {
    check_capture(None, Some("2"), 2.0, |_| {});
    check_capture(None, None, crate::defaults::T_MAX, |_| {});
    let own = Preset::ShapeSphere.sim().horizon.t;
    check_capture(Some(Preset::ShapeSphere), None, own, |_| {});
    let (what, expected) = (
        "the capture view's time",
        "the capture's horizon and playhead",
    );
    rejects_with(what, expected, || {
        check_capture(None, Some("2"), 2.0, |side| {
            let t = crate::real::capture_view().1.playhead.t;
            side.engine().set_field(SetField {
                edit: Edit::Render(RenderField::Playhead(Playhead { t })),
                no_history: true,
            });
        })
    });
}
