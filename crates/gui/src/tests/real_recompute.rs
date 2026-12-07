//! The real app's tile follows the sim key: the key the store holds anchors the tile, the service computes the tile at
//! its texel resolution, and the picture on the canvas is that field. Pass criteria, written before the runs:
//!
//! - An edit of the sim key that is no pan or zoom (the horizon) replaces the picture on the canvas with the tile of the
//!   new key, equal outcome for outcome to a one-shot compute of that tile at `N`. Control: a side that follows nothing
//!   keeps the field it was opened on.
//! - A pan and a zoom of the view start no job and swap in no picture; they move the tile on the figure (its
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
//!   tile on the first frame with no pass: the backend is entered no more, the field is the one first computed, and the
//!   overlay says it came from the cache. A key never seen computes, and the overlay says so. Control: a new key claimed
//!   to be cached.
//! - A pass cancelled by a newer key leaves nothing in the cache: going back to its key computes it, and the overlay
//!   says it did. Control: that return claimed to be cached.
//!
//! - The device check maps adapter facts to the tier: no adapter, a software renderer, and an adapter whose storage binding
//!   holds fewer samples than the largest tile are the CPU tier (a prompt); an adapter that holds that tile is the GPU tier
//!   (none). The boundary is the exact sample count of the largest tile. Control: a check that calls everything capable.
//! - The window's start (`cli::real::open_with`, the one the binary's window and these tests use) shows the device prompt
//!   on the CPU tier and not on the GPU tier, and the backend is entered no time before the prompt's OK and at least
//!   once after it; on the GPU tier it is entered with no OK asked. Control: a start whose side is not held enters the
//!   backend while the prompt is up.
//! - The Run window's CPU / GPU switch: a capable device opens on the GPU backend (the CPU's is entered no time); the
//!   switch to the CPU recomputes the key from `t = 0` on the CPU backend, and the switch back recomputes it on the GPU's
//!   again though its tile is in the cache; the two tiles are two cache entries; and the CPU's note is up where the CPU
//!   is chosen on a device with a GPU. Control: a switch that changes nothing.
//! - A GPU that cannot compute the field hands it to the CPU: the backend the window shows is the CPU's and the field is
//!   computed. Control: a GPU that computes.
//!
//! The service's own properties (the trigger, the cancel) are `engine`'s `field_service` tests.

use std::sync::Arc;
use std::time::{Duration, Instant};

use engine::contract::interface::EngineInterface;
use engine::contract::set_field::{Edit, RenderField, SetField, SimField};
use engine::contract::sim_config::Horizon;
use engine::field::{Cancel, Cpu, Field, FieldBackend, Outcome, Stored};
use engine::field_service::FieldService;
use engine::tile::Tile;

use super::support::{click_scope, headless, rejects};
use crate::app::App;
use crate::capture::{render_frame_on, FORMAT, PIXELS_PER_POINT, SIZE};
use crate::headless::Headless;
use crate::layout::Placement;
use crate::real::{start, tile_resolution, Payload, RealCanvas};
use crate::side::{EngineSide, FigureView, RealSide};
use crate::windows::run;

/// The tile's resolution in these tests, and the figure's viewport.
const N: usize = 16;
const VIEWPORT: [u32; 2] = [48, 32];
const HALF: [f32; 2] = [0.5, 0.5];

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
        side = side.following(FieldService::new(Arc::new(Cpu)));
    }
    side.set_tile_resolution(N);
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
        edit: Edit::Sim(SimField::Horizon(Horizon { t })),
        no_history: false,
    });
}

/// The canvas's placement for the figure at `HALF`, as the side puts the tile there.
fn placed(side: &RealSide, canvas: &RealCanvas) -> Placement {
    let _ = side.figure(Placement {
        centre: [0.0, 0.0],
        half: HALF,
    });
    canvas.placement()
}

/// Asserts that the canvas shows the tile of `anchor` at `n` texels.
fn check_shows_the_tile(
    canvas: &RealCanvas,
    anchor: &engine::contract::sim_config::SimConfig,
    n: usize,
) {
    let tile = Tile::root(n);
    let want = Cpu.field(&tile.sim(anchor), tile.size()).expect("a field");
    assert_eq!(
        canvas.drawn_field(),
        want,
        "the canvas does not show the tile of the sim key"
    );
}

#[test]
fn a_sim_edit_replaces_the_picture_with_the_new_keys() {
    let (mut side, canvas) = side(true);
    settle(&mut side);
    let first = side.engine().snapshot().sim;
    check_shows_the_tile(&canvas, &first, N);
    set_horizon(&mut side, 5.0);
    settle(&mut side);
    let second = side.engine().snapshot().sim;
    check_shows_the_tile(&canvas, &second, N);

    let (mut idle, held) = self::side(false);
    settle(&mut idle);
    set_horizon(&mut idle, 5.0);
    settle(&mut idle);
    rejects("a side that follows nothing", || {
        check_shows_the_tile(&held, &second, N)
    });
}

/// What a view edit does to the picture: how many fields were swapped in, and the placement of the tile before and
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
fn a_pan_or_zoom_moves_the_tile_and_computes_nothing() {
    for (name, edit) in [("pan", pan as fn(&mut RealSide)), ("zoom", zoom)] {
        let (swapped, before, after) = view_edit(edit);
        assert_eq!(swapped, 0, "a {name} swapped in a picture");
        assert_ne!(
            before, after,
            "a {name} did not move the tile on the figure"
        );
    }
    rejects("a horizon edit", || {
        let (swapped, _, _) = view_edit(|s| set_horizon(s, 5.0));
        assert_eq!(swapped, 0, "a horizon edit swapped in a picture");
    });
}

#[test]
fn the_picture_is_the_tiles_texels_not_the_figures_pixels() {
    let (mut side, canvas) = side(true);
    settle(&mut side);
    assert_eq!(canvas.drawn_field().size, [N; 2], "the tile is not N × N");
    let shown = canvas.shown().1;
    resize(&mut side, [4 * VIEWPORT[0], 4 * VIEWPORT[1]]);
    settle(&mut side);
    assert_eq!(canvas.shown().1, shown, "a resize swapped in a picture");
    rejects("a change of N", || {
        side.set_tile_resolution(2 * N);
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
        let got = tile_resolution(n, max);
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
            tile_resolution(256, 10_000),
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
        _size: [usize; 2],
    ) -> Result<Field, engine::field::FieldError> {
        Cpu.field(sim, [2, 2])
    }

    fn stored(
        &self,
        sim: &engine::contract::sim_config::SimConfig,
        _size: [usize; 2],
    ) -> Result<Stored, engine::field::FieldError> {
        Cpu.stored(sim, [2, 2])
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
            if !self.hold.load(SeqCst) {
                break self.stored(sim, size).map(Some);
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
    let service = FieldService::new(probe.clone());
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

/// A backend that computes the whole tile at its size, counts the passes it begins, and holds a pass until its flag is
/// set while `hold` is.
#[derive(Default)]
struct Whole {
    entered: std::sync::atomic::AtomicUsize,
    hold: std::sync::atomic::AtomicBool,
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
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        self.stored(sim, size).map(Some)
    }
}

/// The side following `backend`, as `side` follows the CPU one.
fn side_on(backend: &Arc<Whole>) -> (RealSide, Arc<RealCanvas>) {
    let (side, canvas) = self::side(false);
    let mut side = side.following(FieldService::new(backend.clone()));
    side.set_tile_resolution(N);
    resize(&mut side, VIEWPORT);
    (side, canvas)
}

fn entered_by(backend: &Whole) -> usize {
    backend.entered.load(std::sync::atomic::Ordering::SeqCst)
}

/// What the overlay says of the tile drawn: from the cache or not, and how many tiles the cache holds.
fn overlay_of(side: &RealSide) -> (bool, usize) {
    let overlay = side.tile_overlay().expect("a tile drawn");
    (overlay.from_cache, overlay.cache.tiles)
}

/// One frame of the key as it stands: a cached tile is drawn by it, with no job.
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
    check_shows_the_tile(&canvas, &second, N);
    assert_eq!(overlay_of(&side), (false, 2), "the second key is computed");

    // The horizon edited back: the first tile on the first frame, no job.
    set_horizon(&mut side, 4.0);
    frame(&mut side);
    check_shows_the_tile(&canvas, &first, N);
    assert_eq!(
        overlay_of(&side),
        (true, 2),
        "the first key came from the cache"
    );
    assert!(!side.computing(), "a cached tile started a job");
    settle(&mut side);
    assert_eq!(entered_by(&backend), 2, "going back computed");

    // And on to the second, cached too, then a resolution switched away and back.
    set_horizon(&mut side, 5.0);
    frame(&mut side);
    check_shows_the_tile(&canvas, &second, N);
    assert_eq!(
        overlay_of(&side),
        (true, 2),
        "the second key came from the cache"
    );
    side.set_tile_resolution(2 * N);
    settle(&mut side);
    assert_eq!(entered_by(&backend), 3, "the other resolution's pass");
    assert_eq!(
        overlay_of(&side),
        (false, 3),
        "the other resolution is computed"
    );
    side.set_tile_resolution(N);
    frame(&mut side);
    check_shows_the_tile(&canvas, &second, N);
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

/// The smallest storage binding that holds the largest tile's samples, found from the one rule the canvas draws by.
fn smallest_binding_holding_the_largest_tile() -> u64 {
    let largest = *crate::real::TILE_RESOLUTIONS
        .last()
        .expect("a tile resolution");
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
    let edge = smallest_binding_holding_the_largest_tile();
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
        "a binding one byte short of the largest tile: {:?}",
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
fn going_back_to_an_earlier_key_shows_its_tile_with_no_pass() {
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
        "only the finished tile is kept"
    );
    // Back to the cancelled key: a pass, not the cache.
    set_horizon(&mut side, 4.0);
    frame(&mut side);
    assert!(side.computing(), "the cancelled key was not computed again");
    settle(&mut side);
    assert_eq!(entered_by(&backend), 3, "the cancelled key's pass again");
    let first = side.engine().snapshot().sim;
    check_shows_the_tile(&canvas, &first, N);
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

/// A backend that computes a whole tile of `state` at any size, cheaply, and counts the passes it begins: a CPU and a GPU
/// stand-in the switch tests tell apart.
struct Counting {
    state: u32,
    entered: std::sync::atomic::AtomicUsize,
    /// Fails every pass, as a GPU without its modules does.
    broken: bool,
}

impl Counting {
    fn new(state: u32, broken: bool) -> Arc<Self> {
        Arc::new(Self {
            state,
            entered: Default::default(),
            broken,
        })
    }

    fn passes(&self) -> usize {
        self.entered.load(std::sync::atomic::Ordering::SeqCst)
    }
}

impl FieldBackend for Counting {
    fn field(
        &self,
        sim: &engine::contract::sim_config::SimConfig,
        size: [usize; 2],
    ) -> Result<Field, engine::field::FieldError> {
        Ok(self.stored(sim, size)?.field)
    }

    fn stored(
        &self,
        sim: &engine::contract::sim_config::SimConfig,
        size: [usize; 2],
    ) -> Result<Stored, engine::field::FieldError> {
        self.entered
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if self.broken {
            return Err(engine::field::FieldError::Pipeline(
                "no GPU modules".to_owned(),
            ));
        }
        let n = size[0] * size[1];
        let mut stored = Cpu.stored(sim, [1, 1])?;
        let outcome = Outcome {
            state: self.state,
            detail: 0,
        };
        stored.field = Field {
            size,
            outcomes: vec![outcome; n],
        };
        stored.records = vec![stored.records[0]; n];
        Ok(stored)
    }
}

/// The app on a capable device, the CPU stand-in `cpu` and the GPU's `gpu`, its Run window open.
fn switch_app(
    cpu: &Arc<Counting>,
    gpu: &Arc<Counting>,
) -> (App<RealSide>, crate::headless::Headless) {
    let (mut sim, render) = start();
    sim.horizon.t = 4.0;
    let canvas = Arc::new(
        RealCanvas::open(&Field {
            size: [2, 2],
            outcomes: vec![Default::default(); 4],
        })
        .expect("a GPU adapter for the real canvas"),
    );
    let service = FieldService::with_gpu(cpu.clone(), gpu.clone());
    let side = RealSide::with_canvas(sim, render, canvas).following(service);
    let check = crate::device::check(Some(&facts(wgpu::DeviceType::DiscreteGpu, u64::MAX)));
    let mut app = App::new(side, FORMAT).with_device_check(&check);
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    let ctx = h.ctx.clone();
    app.open_window(&ctx, engine::contract::view_ui::Window::Run, None);
    (app, h)
}

/// The tiles in the cache, as the overlay reports them, once the frames in hand are drawn.
fn cached_tiles(app: &mut App<RealSide>) -> usize {
    let mut h = headless();
    let end = Instant::now() + Duration::from_secs(30);
    while app.side().computing() && Instant::now() < end {
        let _ = h.frame(app, Vec::new());
        std::thread::sleep(Duration::from_millis(2));
    }
    let _ = h.frame(app, Vec::new());
    app.side().tile_overlay().map_or(0, |o| o.cache.tiles)
}

/// The switch to `to` as `switch` makes it, then the pass the new backend runs; panics unless the passes and the cache are
/// as the module's note says.
fn check_switch(
    switch: impl Fn(&mut App<RealSide>, &mut crate::headless::Headless, &str),
    wait: Duration,
) {
    let (cpu, gpu) = (Counting::new(1, false), Counting::new(2, false));
    let (mut app, mut h) = switch_app(&cpu, &gpu);
    assert!(
        frames_until(
            &mut app,
            &mut h,
            || gpu.passes() >= 1,
            Duration::from_secs(60)
        ),
        "a capable device did not compute on the GPU"
    );
    assert_eq!(
        cpu.passes(),
        0,
        "a capable device entered the CPU's backend"
    );
    assert_eq!(
        app.side().backend(),
        engine::contract::quality::DeviceTier::Gpu
    );
    window_holds_still_on(&mut app, &mut h, run::BACKENDS[0].0);
    assert_eq!(cached_tiles(&mut app), 1, "the GPU's tile is one entry");
    assert!(
        !note_up(&mut app, &mut h),
        "the CPU's note is up on the GPU"
    );

    let on_gpu = gpu.passes();
    switch(&mut app, &mut h, run::BACKENDS[0].0);
    assert!(
        frames_until(&mut app, &mut h, || cpu.passes() >= 1, wait),
        "the switch to the CPU computed nothing on the CPU"
    );
    assert_eq!(
        gpu.passes(),
        on_gpu,
        "the switch to the CPU entered the GPU's backend"
    );
    assert_eq!(
        cached_tiles(&mut app),
        2,
        "the CPU's tile is not an entry of its own"
    );
    assert!(
        note_up(&mut app, &mut h),
        "the CPU is chosen and its note is not up"
    );

    // Back to the GPU: its tile is in the cache and is computed again regardless, from t = 0.
    switch(&mut app, &mut h, run::BACKENDS[1].0);
    assert!(
        frames_until(&mut app, &mut h, || gpu.passes() > on_gpu, wait),
        "the switch back to the GPU drew its cached tile with no pass"
    );
    assert_eq!(
        cached_tiles(&mut app),
        2,
        "the recomputed GPU tile is a third entry"
    );
}

/// Whether the CPU's note is on the frame.
fn note_up(app: &mut App<RealSide>, h: &mut crate::headless::Headless) -> bool {
    let output = h.frame(app, Vec::new());
    h.names(&output)
        .iter()
        .any(|n| n.name == crate::device::PROMPT_NOTE)
}

/// Frames until the Run window's control `id` is placed and has held still for ten frames.
fn window_holds_still_on(app: &mut App<RealSide>, h: &mut crate::headless::Headless, id: &str) {
    let (mut still, mut at) = (0, None);
    let end = Instant::now() + Duration::from_secs(10);
    while still < 10 && Instant::now() < end {
        let _ = h.frame(app, Vec::new());
        let now = app.keyboard.place_of(id).map(|p| p.rect);
        still = if now.is_some() && now == at {
            still + 1
        } else {
            0
        };
        at = now;
    }
    assert!(still >= 10, "the Run window's `{id}` never held still");
}

#[test]
fn the_switch_recomputes_from_t0_and_keys_its_own_cache_entry() {
    // Focus on the control scrolls it into the window before it is clicked, as `run_window` does for Recompute.
    check_switch(
        |app, h, id| {
            app.view.focus.path = vec![
                run::WINDOW.to_owned(),
                run::BACKEND.to_owned(),
                id.to_owned(),
            ];
            window_holds_still_on(app, h, id);
            click_scope(h, app, id)
        },
        Duration::from_secs(60),
    );
    rejects("a switch that changes nothing", || {
        check_switch(|_, _, _| {}, Duration::from_secs(3))
    });
}

/// A capable device whose GPU backend is `broken` or not: where the field ends up computed.
fn check_gpu_failure_hands_over(broken: bool) {
    let (cpu, gpu) = (Counting::new(1, false), Counting::new(2, broken));
    let (mut app, mut h) = switch_app(&cpu, &gpu);
    let wait = Duration::from_secs(60);
    assert!(
        frames_until(&mut app, &mut h, || gpu.passes() >= 1, wait),
        "the GPU was never asked"
    );
    // The frames after the failure carry it back.
    let _ = frames_until(
        &mut app,
        &mut h,
        || cpu.passes() >= 1,
        Duration::from_secs(5),
    );
    assert_eq!(
        app.side().backend(),
        engine::contract::quality::DeviceTier::Cpu,
        "a GPU that cannot compute the field stayed the backend"
    );
    assert!(
        cpu.passes() >= 1,
        "the CPU computed nothing after the GPU failed"
    );
}

#[test]
fn a_gpu_that_cannot_compute_hands_the_field_to_the_cpu() {
    check_gpu_failure_hands_over(true);
    rejects("a GPU that computes", || {
        check_gpu_failure_hands_over(false)
    });
}
