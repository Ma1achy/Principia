//! The real app's picture follows the view: the sim key the store holds is handed to the field service each frame,
//! and the picture on the canvas is the field of that key. Pass criteria, written before the runs:
//!
//! - An edit of the sim key (a pan of the slice) replaces the picture on the canvas with the field of the new key,
//!   equal outcome for outcome to a one-shot compute at the figure's size. Control: a side that follows nothing keeps
//!   the field it was opened on.
//! - The picture is the figure's size in pixels: the placement's half of the viewport. Control: the coarse size.
//! - A new pass set on the canvas is what the next frame draws, pixel for pixel, at the same size as the one before
//!   (its records re-uploaded) and at another (a view built for it). Control: the frame checked against the pass it
//!   replaced.
//! - The Run window's Recompute computes the field again for the key as it stands, and its Cancel stops the job in
//!   hand: the backend is entered again after Recompute, and sees its flag after Cancel. Control: neither pressed.
//! - A render-side edit (the debug view) swaps in no picture. Control: the horizon, a sim edit, does.
//!
//! The service's own properties (the trigger, the cancel, the passes) are `engine`'s `field_service` tests.

use std::sync::Arc;
use std::time::{Duration, Instant};

use engine::contract::interface::EngineInterface;
use engine::contract::set_field::{Edit, RenderField, SetField, SimField};
use engine::contract::sim_config::Horizon;
use engine::field::{Cancel, Cpu, Field, FieldBackend, Outcome, Stored};
use engine::field_service::{FieldService, Passes};

use super::support::{click_scope, headless, rejects};
use crate::app::App;
use crate::capture::{render_frame_on, FORMAT, PIXELS_PER_POINT, SIZE};
use crate::headless::Headless;
use crate::layout::Placement;
use crate::real::{start, target_size, Payload, RealCanvas};
use crate::side::{EngineSide, FigureView, RealSide};
use crate::windows::run;

/// The coarse pass of these tests, and the figure's viewport: the full pass is the placement's half of it, 24 × 16.
const COARSE: [usize; 2] = [4, 4];
const VIEWPORT: [u32; 2] = [48, 32];
const HALF: [f32; 2] = [0.5, 0.5];
const FULL: [usize; 2] = [24, 16];

/// The side on the start view at a short horizon, over a canvas holding a 2 × 2 field, following the service when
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
        let service = FieldService::new(Arc::new(Cpu), Passes { coarse: COARSE });
        side = side.following(service);
    }
    side.figure_view(FigureView {
        size: VIEWPORT,
        placement: Placement {
            centre: [0.0, 0.0],
            half: HALF,
        },
        clip: [0, 0, VIEWPORT[0], VIEWPORT[1]],
        background: [0, 0, 0],
    });
    (side, canvas)
}

/// Frames until the service has delivered what it will for the key as it stands.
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

fn pan(side: &mut RealSide) {
    let mut z0 = side.engine().snapshot().sim.plane.z0;
    z0[0] += 0.25;
    side.engine().set_field(SetField {
        edit: Edit::Sim(SimField::Z0(z0)),
        no_history: false,
    });
}

/// Asserts that the canvas shows the field of the sim key `side` holds, at the figure's size.
fn check_shows_the_key(side: &mut RealSide, canvas: &RealCanvas, size: [usize; 2]) {
    let sim = side.engine().snapshot().sim;
    let want = Cpu.field(&sim, sim.chart.window, size).expect("a field");
    assert_eq!(
        canvas.drawn_field(),
        want,
        "the canvas does not show the field of the sim key"
    );
}

#[test]
fn a_sim_edit_replaces_the_picture_with_the_new_keys() {
    let (mut side, canvas) = side(true);
    settle(&mut side);
    check_shows_the_key(&mut side, &canvas, FULL);
    pan(&mut side);
    settle(&mut side);
    check_shows_the_key(&mut side, &canvas, FULL);

    let (mut idle, held) = self::side(false);
    settle(&mut idle);
    pan(&mut idle);
    settle(&mut idle);
    rejects("a side that follows nothing", || {
        check_shows_the_key(&mut idle, &held, FULL)
    });
    rejects("the coarse size", || {
        check_shows_the_key(&mut side, &canvas, COARSE)
    });
}

#[test]
fn the_full_pass_is_the_figures_size_in_pixels() {
    assert_eq!(target_size(VIEWPORT, HALF, usize::MAX), FULL);
    rejects("the viewport's own size", || {
        assert_eq!(target_size(VIEWPORT, [1.0, 1.0], usize::MAX), FULL)
    });
}

/// A figure with more samples than a storage buffer holds is scaled down to fit it, its shape kept; a buffer that
/// holds it all changes nothing. A 1024 × 1024 field's records are 184 549 376 B, 56 MiB over the 128 MiB a binding may
/// be: the draw the canvas refused and drew nothing for.
#[test]
fn a_figure_too_big_for_a_buffer_is_scaled_down_to_fit() {
    let fits = |max: usize| {
        let [w, h] = target_size([2048, 1024], [1.0, 1.0], max);
        assert!(w * h <= max, "{w} × {h} is more than {max} samples");
        assert!(
            w.abs_diff(2 * h) <= 2,
            "{w} × {h} is not the figure's shape"
        );
    };
    fits(762_600);
    fits(10_000);
    assert_eq!(
        target_size([2048, 1024], [1.0, 1.0], usize::MAX),
        [2048, 1024]
    );
    rejects("a size clamped to the wrong count", || {
        let [w, h] = target_size([2048, 1024], [1.0, 1.0], usize::MAX);
        assert!(w * h <= 762_600, "{w} × {h} is over 762600 samples");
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
    rejects("a sim edit", || {
        assert_eq!(
            shown(Edit::Sim(SimField::Horizon(Horizon { t: 5.0 }))),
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
        pattern([4, 2], |x, y| (x + y) % 2 == 0),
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

/// A backend that answers every size with a 2 × 2 field, counts how often it is entered, and holds a job until its flag
/// is set while `hold` is: a figure-sized field would take minutes, and the wiring is what these tests are about.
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
        window: engine::contract::sim_config::Window,
        _size: [usize; 2],
    ) -> Result<Field, engine::compute::ComputeError> {
        Cpu.field(sim, window, [2, 2])
    }

    fn stored(
        &self,
        sim: &engine::contract::sim_config::SimConfig,
        window: engine::contract::sim_config::Window,
        _size: [usize; 2],
    ) -> Result<Stored, engine::compute::ComputeError> {
        Cpu.stored(sim, window, [2, 2])
    }

    fn stored_until(
        &self,
        sim: &engine::contract::sim_config::SimConfig,
        window: engine::contract::sim_config::Window,
        size: [usize; 2],
        cancel: &Cancel,
    ) -> Result<Option<Stored>, engine::compute::ComputeError> {
        use std::sync::atomic::Ordering::SeqCst;
        self.entered.fetch_add(1, SeqCst);
        self.active.fetch_add(1, SeqCst);
        let out = loop {
            if !self.hold.load(SeqCst) {
                break self.stored(sim, window, size).map(Some);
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

/// The app on the real side following `probe`, its Run window open on Recompute.
fn run_window(probe: &Arc<Probe>) -> (App<RealSide>, crate::headless::Headless) {
    let (mut sim, render) = start();
    sim.horizon.t = 4.0;
    let canvas = Arc::new(
        RealCanvas::open(&Field {
            size: [2, 2],
            outcomes: vec![Default::default(); 4],
        })
        .expect("a GPU adapter for the real canvas"),
    );
    let service = FieldService::new(probe.clone(), Passes { coarse: COARSE });
    let side = RealSide::with_canvas(sim, render, canvas).following(service);
    let mut app = App::new(side, FORMAT);
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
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

/// Both passes of the opening key have been through the backend and none is in it.
fn settled(probe: &Probe) -> bool {
    use std::sync::atomic::Ordering::SeqCst;
    probe.entered.load(SeqCst) >= 2 && probe.active.load(SeqCst) == 0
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
