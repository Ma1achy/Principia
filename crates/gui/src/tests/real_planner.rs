//! The planner in the real side: which tiles the side asks its source for, in what order, and which jobs it cancels.
//! Pass criteria, written before the runs. The tiles come from the stand-in (deterministic counted delays, no march), so
//! the first frames after a zoom show the planner's choice alone.
//!
//! - On the nine tiles of the plane zoomed out to twice its side, with the centre tile held, the four jobs a frame
//!   submits are, with foveation on and the pointer at the figure's corner, the four still to compute nearest the
//!   pointer's point; with foveation off, the four nearest the view's centre (its neighbours). Controls: each checked
//!   against the other's expectation.
//! - A pan that takes the tiles in flight off the view cancels exactly those jobs, which the overlay's queue lists; a
//!   pan that keeps them in view cancels none. Control: the small pan claimed to cancel.
//! - The queue lists the tiles still to compute, none of them held, in the planner's order: the first is the nearest
//!   the focus. Control: the same list in row-major order.
//! - Zooming in on a held tile draws, on the first frame and with every finer cell still to compute, that tile's texels
//!   repeated where each cell is: texel for texel the root tile's outcome at the plane point the texel is at. Control:
//!   the same picture checked against another tile's texels.
//! - Through the field service and through the browser's stepped march the source delivers the same tiles for the same
//!   requests, each job once and in the order submitted, and a job cancelled is never delivered. Controls: the
//!   deliveries reversed; the cancelled job claimed delivered.

use std::sync::Arc;

use engine::contract::interface::EngineInterface;
use engine::contract::set_field::{Edit, RenderField, SetField, SimField};
use engine::contract::sim_config::SimConfig;
use engine::field::{Cpu, Field};
use engine::field_service::FieldService;
use engine::tile::cache::TileKey;
use engine::tile::planner::{Request, TileSource};
use engine::tile::{QuadAddress, Tile, ViewMap};

use super::support::rejects;
use crate::layout::Placement;
use crate::real::source::{Engine, Source};
use crate::real::{start, RealCanvas};
use crate::side::{EngineSide, FigureView, PlannerControls, RealSide, TileState};

const N: usize = 16;

fn controls(foveation: bool) -> PlannerControls {
    PlannerControls {
        foveation,
        focus_weight: 1.0,
        stand_in: true,
        time: 0.0,
        motion: true,
    }
}

/// The frame's time, in seconds: a view that changed is a gesture for the debounce after it.
fn at(side: &mut RealSide, foveation: bool, time: f64) {
    side.set_planner(PlannerControls {
        time,
        ..controls(foveation)
    });
}

/// A side over a canvas, drawing the stand-in's tiles at `N` texels.
fn side(foveation: bool) -> RealSide {
    side_and_canvas(foveation).0
}

/// [`side`] and the canvas it draws on.
fn side_and_canvas(foveation: bool) -> (RealSide, Arc<RealCanvas>) {
    let (mut sim, render) = start();
    sim.horizon.t = 4.0;
    let canvas = Arc::new(
        RealCanvas::open(&Field {
            size: [2, 2],
            outcomes: vec![Default::default(); 4],
        })
        .expect("a GPU adapter for the real canvas"),
    );
    let mut side = RealSide::with_canvas(sim, render, canvas.clone()).standing_in();
    side.set_tile_resolution(N);
    side.set_planner(controls(foveation));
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

fn frame(side: &mut RealSide) {
    side.show_span([0.0, 0.0, 1.0, 1.0]);
}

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

fn hover_at(side: &mut RealSide, at: Option<[f64; 2]>) {
    side.engine().set_field(SetField {
        edit: Edit::Render(RenderField::Hover(engine::contract::render_state::Hover {
            at,
        })),
        no_history: true,
    });
}

/// Frames until nothing is in flight or waiting.
fn settle(side: &mut RealSide) {
    for _ in 0..200 {
        frame(side);
        if !side.computing() {
            return;
        }
    }
    panic!("the stand-in never finished");
}

/// The side on the start view with the root tile held, then zoomed out to twice its side: the nine tiles of the cells
/// -1 to 1, eight of them to compute. Returns it with the plane the cells are addressed in.
fn nine(foveation: bool) -> (RealSide, engine::contract::sim_config::Plane) {
    let mut side = side(foveation);
    settle(&mut side);
    let anchor = side.engine().snapshot().sim.plane;
    zoom_to(&mut side, 2.0);
    // The zoom is a gesture; the view then holds still past the debounce, and the full plan runs.
    at(&mut side, foveation, 1.0);
    frame(&mut side);
    at(&mut side, foveation, 2.0);
    (side, anchor)
}

/// The addresses the overlay says are in flight.
fn in_flight(side: &RealSide) -> Vec<QuadAddress> {
    side.tile_overlay()
        .expect("an overlay")
        .tiles
        .iter()
        .filter(|t| t.state == TileState::Computing)
        .map(|t| t.address)
        .collect()
}

/// The cell holding the plane point `at`.
fn cell_at(cells: &[QuadAddress], at: [f64; 2]) -> QuadAddress {
    *cells
        .iter()
        .find(|c| {
            let r = c.rect();
            r[0] <= at[0] && at[0] < r[2] && r[1] <= at[1] && at[1] < r[3]
        })
        .expect("a cell holding the point")
}

/// Pass criteria: see the header. `expect_pointer` is which of the two orders the check expects.
fn check_first_jobs(foveation: bool, expect_pointer: bool) {
    let (mut side, anchor) = nine(foveation);
    let pointer = [0.95, 0.95];
    hover_at(&mut side, Some(pointer));
    frame(&mut side);
    let now = side.engine().snapshot().sim.plane;
    let under = ViewMap::between(&anchor, &now)
        .expect("a pan and zoom")
        .view_to_plane(pointer);
    let flight = in_flight(&side);
    assert_eq!(flight.len(), 4, "four jobs a frame: {flight:?}");
    let all: Vec<QuadAddress> = side
        .tile_overlay()
        .expect("an overlay")
        .tiles
        .iter()
        .map(|t| t.address)
        .collect();
    // The four cells still to compute nearest the focus: the pointer's point, else the view's centre.
    let focus = if expect_pointer { under } else { [0.5, 0.5] };
    let centre = cell_at(&all, [0.5, 0.5]);
    let distance = |c: &QuadAddress| {
        let r = c.rect();
        (0.5 * (r[0] + r[2]) - focus[0]).powi(2) + (0.5 * (r[1] + r[3]) - focus[1]).powi(2)
    };
    let mut todo: Vec<QuadAddress> = all.into_iter().filter(|c| *c != centre).collect();
    todo.sort_by(|a, b| distance(a).total_cmp(&distance(b)));
    let mut want = todo[..4].to_vec();
    let mut got = flight;
    want.sort_by_key(|c| (c.j, c.i));
    got.sort_by_key(|c| (c.j, c.i));
    assert_eq!(
        got, want,
        "the jobs are not the four nearest the focus {focus:?}"
    );
}

#[test]
fn foveation_starts_under_the_pointer_and_off_it_starts_at_the_centre() {
    check_first_jobs(true, true);
    check_first_jobs(false, false);
    rejects("the pointer's order with foveation off", || {
        check_first_jobs(false, true)
    });
    rejects("the centre's order with foveation on", || {
        check_first_jobs(true, false)
    });
}

/// Pass criteria: after the first four jobs are in flight, a pan of `tiles` tile widths cancels them if it takes them
/// off the view, and none if it does not.
fn cancelled_after_pan(tiles: f64) -> (Vec<QuadAddress>, Vec<QuadAddress>) {
    let (mut side, anchor) = nine(false);
    frame(&mut side);
    assert_eq!(
        in_flight(&side).len(),
        4,
        "four jobs in flight before the pan"
    );
    let addresses = |side: &RealSide| {
        side.tile_queue()
            .expect("a queue")
            .cancelled
            .iter()
            .map(|(a, _)| *a)
            .collect::<Vec<_>>()
    };
    let before = addresses(&side);
    // The gesture `nine` ran cancelled its cover jobs, and the list persists: the pan is judged by what it adds.
    let mut z0 = anchor.z0;
    let now = side.engine().snapshot().sim.plane;
    for (z, q) in z0.iter_mut().zip(now.q1) {
        *z += tiles * q;
    }
    side.engine().set_field(SetField {
        edit: Edit::Sim(SimField::Z0(z0)),
        no_history: false,
    });
    frame(&mut side);
    (before, addresses(&side))
}

#[test]
fn a_pan_off_the_tiles_in_flight_cancels_exactly_those_jobs() {
    let (before, after) = cancelled_after_pan(200.0);
    assert!(
        after.len() == 4 && after != before,
        "the four jobs are not cancelled"
    );
    let (before, after) = cancelled_after_pan(0.05);
    assert_eq!(after, before, "a small pan cancelled a job");
    rejects("the small pan claimed to cancel", || {
        let (before, after) = cancelled_after_pan(0.05);
        assert!(after.len() == 4 && after != before, "claimed");
    });
}

fn check_queue_order(row_major: bool) {
    let (mut side, _) = nine(true);
    hover_at(&mut side, Some([0.95, 0.95]));
    frame(&mut side);
    let queue = side.tile_queue().expect("a queue");
    let mut ranked: Vec<QuadAddress> = queue.ranked.iter().map(|(a, _)| *a).collect();
    assert_eq!(ranked.len(), 8, "eight tiles to compute");
    if row_major {
        ranked.sort_by_key(|a| (a.j, a.i));
    }
    let overlay = side.tile_overlay().expect("an overlay");
    let held: Vec<QuadAddress> = overlay
        .tiles
        .iter()
        .filter(|t| matches!(t.state, TileState::FromCache | TileState::Computed))
        .map(|t| t.address)
        .collect();
    assert!(
        ranked.iter().all(|a| !held.contains(a)),
        "a held tile is queued"
    );
    // The first four ranked are the four in flight: the planner submits in rank order.
    let flight = in_flight(&side);
    assert!(
        ranked[..4].iter().all(|a| flight.contains(a)),
        "the first four of the queue are not the jobs in flight: {:?} against {flight:?}",
        &ranked[..4]
    );
}

#[test]
fn the_queue_lists_what_is_left_in_the_planners_order() {
    check_queue_order(false);
    rejects("row-major order", || check_queue_order(true));
}

// --- The source behind the seam ---------------------------------------------------------------------------------

/// Three distinct tiles of the anchor `sim`, as requests.
fn requests(sim: &SimConfig) -> Vec<Request> {
    let children = QuadAddress::root().children().expect("children");
    [QuadAddress::root(), children[0], children[3]]
        .into_iter()
        .map(|address| {
            let tile = Tile { address, n: N };
            Request {
                tile,
                sim: tile.sim(sim),
                key: TileKey::new(sim, &tile),
            }
        })
        .collect()
}

/// What a source delivers for the three requests: each job's index and its tile's outcome words, in delivery order;
/// with `cancel` the second is cancelled after the first is submitted.
fn deliveries(engine: Engine, cancel: Option<usize>) -> Vec<(usize, Vec<(u32, u32)>)> {
    let (mut sim, _) = start();
    sim.horizon.t = 4.0;
    let asked = requests(&sim);
    let mut source = Source::new(engine);
    let jobs: Vec<_> = asked.iter().map(|r| source.submit(r)).collect();
    if let Some(at) = cancel {
        source.cancel(jobs[at]);
    }
    let mut out = Vec::new();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(120);
    while out.len() < if cancel.is_some() { 2 } else { 3 } {
        assert!(
            std::time::Instant::now() < end,
            "the source never delivered"
        );
        source.step(std::time::Duration::from_millis(20));
        for d in source.poll(8) {
            let at = jobs
                .iter()
                .position(|j| *j == d.job)
                .expect("a job asked for");
            let body = d.result.expect("a tile");
            let words = body
                .field()
                .outcomes
                .iter()
                .map(|o| (o.state, o.detail))
                .collect();
            out.push((at, words));
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    // Nothing more comes: a cancelled job is never delivered.
    for _ in 0..50 {
        source.step(std::time::Duration::from_millis(1));
        assert!(
            source.poll(8).is_empty(),
            "a job delivered twice or after its cancel"
        );
    }
    out
}

fn service() -> Engine {
    Engine::Service(FieldService::new(Arc::new(Cpu)))
}

fn stepped() -> Engine {
    Engine::Stepped(Box::default())
}

#[test]
fn the_service_and_the_stepped_march_deliver_the_same_tiles_in_order() {
    let served = deliveries(service(), None);
    let marched = deliveries(stepped(), None);
    assert_eq!(
        served.iter().map(|(at, _)| *at).collect::<Vec<_>>(),
        [0, 1, 2],
        "the service delivered out of order"
    );
    assert_eq!(served, marched, "the two sources differ");
    rejects("the deliveries reversed", || {
        let mut reversed = marched.clone();
        reversed.reverse();
        assert_eq!(served, reversed, "reversed");
    });
}

#[test]
fn a_cancelled_job_is_never_delivered() {
    // The second job waits in the queue; the first is the one the backend holds, and its cancel must stop it.
    for (engine, cancelled, left) in [
        (service(), 1, [0, 2]),
        (stepped(), 1, [0, 2]),
        (service(), 0, [1, 2]),
        (stepped(), 0, [1, 2]),
    ] {
        let got = deliveries(engine, Some(cancelled));
        assert_eq!(
            got.iter().map(|(at, _)| *at).collect::<Vec<_>>(),
            left,
            "the cancelled job {cancelled} was delivered or another was lost"
        );
    }
    rejects("the cancelled job claimed delivered", || {
        let got = deliveries(service(), Some(1));
        assert!(got.iter().any(|(at, _)| *at == 1), "claimed");
    });
}

/// The root tile's outcome at plane point `p`, from the stand-in's own tile.
fn root_outcome(root: &Field, n: usize, p: [f64; 2]) -> (u32, u32) {
    let at = |c: f64| ((c * n as f64).floor() as usize).min(n - 1);
    let o = root.outcomes[at(p[1]) * n + at(p[0])];
    (o.state, o.detail)
}

fn check_zoom_in_fills_from_the_held_tile(against: QuadAddress) {
    let (mut side, canvas) = side_and_canvas(false);
    settle(&mut side);
    zoom_to(&mut side, 0.25);
    frame(&mut side);
    let overlay = side.tile_overlay().expect("an overlay");
    assert!(
        overlay.tiles.iter().all(|t| t.state != TileState::Computed),
        "a finer tile arrived before the first frame ended"
    );
    let cells: Vec<QuadAddress> = overlay.tiles.iter().map(|t| t.address).collect();
    assert!(
        cells.iter().all(|c| c.level > 0),
        "the zoom did not refine: {cells:?}"
    );
    let (i0, j0) = (
        cells.iter().map(|c| c.i).min().expect("a cell"),
        cells.iter().map(|c| c.j).min().expect("a cell"),
    );
    let root = engine::tile::planner::StandIn::field(against, N);
    let shown = canvas.drawn_field();
    let across = cells.iter().map(|c| c.i).max().expect("a cell") - i0 + 1;
    assert_eq!(
        shown.size[0],
        across as usize * N,
        "the picture is not the lattice"
    );
    for y in 0..shown.size[1] {
        for x in 0..shown.size[0] {
            let cell = QuadAddress {
                level: cells[0].level,
                i: i0 + (x / N) as i32,
                j: j0 + (y / N) as i32,
            };
            let r = cell.rect();
            let u = (x % N) as f64 + 0.5;
            let v = (y % N) as f64 + 0.5;
            let p = [
                r[0] + (r[2] - r[0]) * u / N as f64,
                r[1] + (r[3] - r[1]) * v / N as f64,
            ];
            let got = shown.outcomes[y * shown.size[0] + x];
            assert_eq!(
                (got.state, got.detail),
                root_outcome(&root, N, p),
                "texel ({x}, {y}) is not the held tile's"
            );
        }
    }
}

#[test]
fn zooming_in_draws_the_held_tile_before_the_finer_ones_arrive() {
    check_zoom_in_fills_from_the_held_tile(QuadAddress::root());
    rejects("another tile's texels", || {
        check_zoom_in_fills_from_the_held_tile(QuadAddress::root().children().expect("children")[1])
    });
}

/// The levels of the jobs in flight a frame into a zoom (the view just changed) and a frame after it has held still.
fn flight_levels(motion: bool) -> (Vec<i32>, Vec<i32>) {
    let mut side = side(false);
    settle(&mut side);
    let off = |side: &mut RealSide, time| {
        side.set_planner(PlannerControls {
            time,
            motion,
            ..controls(false)
        })
    };
    zoom_to(&mut side, 2.0);
    let levels = |side: &RealSide| {
        side.jobs_in_flight()
            .iter()
            .map(|a| a.level)
            .collect::<Vec<_>>()
    };
    off(&mut side, 1.0);
    frame(&mut side);
    let moving = levels(&side);
    off(&mut side, 2.0);
    frame(&mut side);
    (moving, levels(&side))
}

fn check_coarse_in_motion(compare_moving: bool, motion: bool) {
    let (moving, rested) = flight_levels(motion);
    let screen = *rested.iter().min().expect("jobs once the view rests");
    assert!(!moving.is_empty(), "nothing is asked for in a gesture");
    let judged = if compare_moving { &moving } else { &rested };
    assert!(
        judged.iter().all(|&l| l < screen),
        "a job in flight is not coarser than the screen's level"
    );
}

#[test]
fn a_gesture_asks_only_for_the_coarse_cover_and_the_full_plan_resumes_after_it() {
    check_coarse_in_motion(true, true);
    rejects("a rested view's jobs claimed to be coarse", || {
        check_coarse_in_motion(false, true)
    });
    rejects("a view with motion off was asked for coarsely", || {
        check_coarse_in_motion(true, false)
    });
}

/// The jobs in flight a frame into a zoom by `scale` from a view whose root tile is held.
fn jobs_after_zoom(scale: f64) -> usize {
    let mut side = side(false);
    settle(&mut side);
    zoom_to(&mut side, scale);
    at(&mut side, false, 1.0);
    frame(&mut side);
    side.jobs_in_flight().len()
}

#[test]
fn a_zoom_in_on_a_held_tile_asks_for_nothing_but_a_zoom_out_does() {
    assert_eq!(
        jobs_after_zoom(0.25),
        0,
        "a zoom in on a held tile asked for a coarser one"
    );
    assert!(jobs_after_zoom(2.0) > 0, "a zoom out asked for nothing");
    rejects("a zoom out claimed to ask for nothing", || {
        assert_eq!(jobs_after_zoom(2.0), 0, "claimed")
    });
}

/// Pass criteria, written before the run: after a zoom out from a held root tile, frames drawn only while the side
/// is computing (the app asks for no other: `computing` is its one repaint request) take the view from its gesture to
/// every tile of it held, with no input between. Control: the same run cut short after a few frames leaves tiles
/// missing, which the check refuses.
fn check_gesture_resolves_by_itself(frames: usize) {
    let mut side = side(false);
    settle(&mut side);
    zoom_to(&mut side, 2.0);
    let mut time = 1.0;
    for _ in 0..frames {
        at(&mut side, false, time);
        frame(&mut side);
        time += 0.01;
        if !side.computing() {
            break;
        }
    }
    let overlay = side.tile_overlay().expect("an overlay");
    assert!(
        overlay
            .tiles
            .iter()
            .all(|t| matches!(t.state, TileState::FromCache | TileState::Computed)),
        "the view still has tiles missing: {:?}",
        overlay.tiles.iter().map(|t| t.state).collect::<Vec<_>>()
    );
}

#[test]
fn a_gesture_resolves_by_itself_with_no_further_input() {
    check_gesture_resolves_by_itself(2000);
    rejects("a view cut short claimed to be resolved", || {
        check_gesture_resolves_by_itself(3)
    });
}
