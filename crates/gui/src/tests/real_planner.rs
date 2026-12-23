//! The planner in the real side: which quads the side asks its source for, in what order, and which jobs it cancels.
//! Pass criteria, written before the runs. The quads come from the stand-in (deterministic counted delays, no march), so
//! the first frames after a zoom show the planner's choice alone; each check also runs on the real march (`real(..)`),
//! whose jobs are held at a gate once the root quad is in, so what is in flight after a frame is the planner's choice
//! alone there too, and the held jobs are real marches that stop when cancelled. The criteria are the same on both.
//!
//! - On the nine quads of the plane zoomed out to twice its side, with the centre quad held, the four jobs a frame
//!   submits are, with foveation on and the pointer at the figure's corner, the four still to compute nearest the
//!   pointer's point; with foveation off, the four nearest the view's centre (its neighbours). Controls: each checked
//!   against the other's expectation.
//! - A pan that takes the quads in flight off the view cancels exactly those jobs, which the overlay's queue lists; a
//!   pan that keeps them in view cancels none. Control: the small pan claimed to cancel.
//! - The queue lists the quads still to compute, none of them held, in the planner's order: the first is the nearest
//!   the focus. Control: the same list in row-major order.
//! - Zooming in on a held quad draws, on the first frame and with every finer cell still to compute, that quad's texels
//!   repeated where each cell is: texel for texel the root quad's outcome at the plane point the texel is at. Control:
//!   the same picture checked against another quad's texels.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use engine::contract::interface::EngineInterface;
use engine::contract::set_field::{Edit, RenderField, SetField, SimField};
use engine::field::{Cancel, Cpu, Field, FieldBackend, FieldError, Stored};
use engine::quadtree::march::Threaded;
use engine::quadtree::{Quad, QuadAddress, ViewMap};

use super::support::{rejects, rejects_with};
use crate::layout::Placement;
use crate::real::{start, RealCanvas};
use crate::side::{EngineSide, FigureView, PlannerControls, QuadStatus, RealSide};

const N: usize = 16;

/// The CPU backend with a gate: while it is shut a job marches nothing and waits for it to open or for its own flag.
struct Gate {
    open: AtomicBool,
}

impl Gate {
    fn wait(&self, cancel: &Cancel) -> bool {
        while !self.open.load(Ordering::SeqCst) {
            if cancel.is_set() {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        true
    }
}

impl FieldBackend for Gate {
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
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        if !self.wait(cancel) {
            return Ok(None);
        }
        Cpu.stored_until(sim, size, cancel)
    }
}

thread_local! {
    /// The gate of the real march this test's side follows; none where the stand-in feeds it.
    static GATE: RefCell<Option<Arc<Gate>>> = const { RefCell::new(None) };
}

thread_local! {
    /// Whether the sides this test builds refine at rest; off, so a test of the planner's choice sees the screen's level.
    static REFINING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `body` with the side following the real march, its jobs held by [`hold`] once the root quad is in.
fn real<R>(body: impl FnOnce() -> R) -> R {
    GATE.with(|g| {
        *g.borrow_mut() = Some(Arc::new(Gate {
            open: AtomicBool::new(true),
        }))
    });
    let out = body();
    GATE.with(|g| *g.borrow_mut() = None);
    out
}

/// Holds the real march's jobs at the gate: what is submitted from now on stays in flight. Nothing for the stand-in,
/// whose delays are counted in frames.
fn hold() {
    GATE.with(|g| {
        if let Some(gate) = g.borrow().as_ref() {
            gate.open.store(false, Ordering::SeqCst);
        }
    });
}

/// Whether this test's side follows the real march.
fn real_march() -> bool {
    GATE.with(|g| g.borrow().is_some())
}

fn controls(foveation: bool) -> PlannerControls {
    PlannerControls {
        foveation,
        focus_weight: 1.0,
        stand_in: !real_march(),
        gpu: false,
        time: 0.0,
        motion: true,
        refine: REFINING.with(std::cell::Cell::get),
        max_rel_depth: crate::windows::quality::tier_settings(crate::windows::quality::AUTO_TIER)
            .max_rel_depth,
        frame_budget_ms: None,
    }
}

/// The frame's time, in seconds: a view that changed is a gesture for the debounce after it.
fn at(side: &mut RealSide, foveation: bool, time: f64) {
    side.set_planner(PlannerControls {
        time,
        ..controls(foveation)
    });
}

/// A side over a canvas, drawing the stand-in's quads at `N` texels, or the real march's.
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
    let side = RealSide::with_canvas(sim, render, canvas.clone());
    let gate = GATE.with(|g| g.borrow().clone());
    let mut side = match gate {
        Some(gate) => {
            // A side built after an earlier one in the same test starts with the gate open.
            gate.open.store(true, Ordering::SeqCst);
            side.following(Threaded::new(gate))
        }
        None => side.standing_in(),
    };
    side.set_quad_resolution(N);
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
    let end = std::time::Instant::now() + std::time::Duration::from_secs(300);
    while std::time::Instant::now() < end {
        frame(side);
        if !side.computing() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    panic!("the source never finished");
}

/// The side on the start view with the root quad held, then zoomed out to twice its side: the nine quads of the cells
/// -1 to 1, eight of them to compute. Returns it with the plane the cells are addressed in.
fn nine(foveation: bool) -> (RealSide, engine::contract::sim_config::Plane) {
    let mut side = side(foveation);
    settle(&mut side);
    hold();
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
    side.quad_overlay()
        .expect("an overlay")
        .quads
        .iter()
        .filter(|t| t.state == QuadStatus::Computing)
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
        .quad_overlay()
        .expect("an overlay")
        .quads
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

/// Pass criteria: after the first four jobs are in flight, a pan of `quads` quad widths cancels them if it takes them
/// off the view, and none if it does not.
fn cancelled_after_pan(quads: f64) -> (Vec<QuadAddress>, Vec<QuadAddress>) {
    let (mut side, anchor) = nine(false);
    frame(&mut side);
    assert_eq!(
        in_flight(&side).len(),
        4,
        "four jobs in flight before the pan"
    );
    let addresses = |side: &RealSide| {
        side.quad_queue()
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
        *z += quads * q;
    }
    side.engine().set_field(SetField {
        edit: Edit::Sim(SimField::Z0(z0)),
        no_history: false,
    });
    frame(&mut side);
    (before, addresses(&side))
}

#[test]
fn a_pan_off_the_quads_in_flight_cancels_exactly_those_jobs() {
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
    let queue = side.quad_queue().expect("a queue");
    let mut ranked: Vec<QuadAddress> = queue.ranked.iter().map(|(a, _)| *a).collect();
    assert_eq!(ranked.len(), 8, "eight quads to compute");
    if row_major {
        ranked.sort_by_key(|a| (a.j, a.i));
    }
    let overlay = side.quad_overlay().expect("an overlay");
    let held: Vec<QuadAddress> = overlay
        .quads
        .iter()
        .filter(|t| matches!(t.state, QuadStatus::FromCache | QuadStatus::Computed))
        .map(|t| t.address)
        .collect();
    assert!(
        ranked.iter().all(|a| !held.contains(a)),
        "a held quad is queued"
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

/// The root quad's outcome at plane point `p`, from the stand-in's own quad.
fn root_outcome(root: &Field, n: usize, p: [f64; 2]) -> (u32, u32) {
    let at = |c: f64| ((c * n as f64).floor() as usize).min(n - 1);
    let o = root.outcomes[at(p[1]) * n + at(p[0])];
    (o.state, o.detail)
}

fn check_zoom_in_fills_from_the_held_quad(against: QuadAddress) {
    let (mut side, canvas) = side_and_canvas(false);
    settle(&mut side);
    hold();
    let held_root = canvas.drawn_field();
    let held_sim = side.engine().snapshot().sim;
    zoom_to(&mut side, 0.25);
    frame(&mut side);
    let overlay = side.quad_overlay().expect("an overlay");
    assert!(
        overlay
            .quads
            .iter()
            .all(|t| t.state != QuadStatus::Computed),
        "a finer quad arrived before the first frame ended"
    );
    let cells: Vec<QuadAddress> = overlay.quads.iter().map(|t| t.address).collect();
    assert!(
        cells.iter().all(|c| c.level > 0),
        "the zoom did not refine: {cells:?}"
    );
    let (i0, j0) = (
        cells.iter().map(|c| c.i).min().expect("a cell"),
        cells.iter().map(|c| c.j).min().expect("a cell"),
    );
    // The held quad's own texels; the control's are another quad's of the same source.
    let root = if real_march() {
        if against == QuadAddress::root() {
            held_root
        } else {
            let quad = Quad {
                address: against,
                n: N,
            };
            Cpu.field(&quad.sim(&held_sim), quad.size())
                .expect("another quad's field")
        }
    } else {
        engine::quadtree::planner::StandIn::field(against, N)
    };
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
                "texel ({x}, {y}) is not the held quad's"
            );
        }
    }
}

#[test]
fn zooming_in_draws_the_held_quad_before_the_finer_ones_arrive() {
    check_zoom_in_fills_from_the_held_quad(QuadAddress::root());
    rejects("another quad's texels", || {
        check_zoom_in_fills_from_the_held_quad(QuadAddress::root().children().expect("children")[1])
    });
}

/// The levels of the jobs in flight a frame into a zoom (the view just changed) and a frame after it has held still.
fn flight_levels(motion: bool) -> (Vec<i32>, Vec<i32>) {
    let mut side = side(false);
    settle(&mut side);
    hold();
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

/// The jobs in flight a frame into a zoom by `scale` from a view whose root quad is held.
fn jobs_after_zoom(scale: f64) -> usize {
    let mut side = side(false);
    settle(&mut side);
    hold();
    zoom_to(&mut side, scale);
    at(&mut side, false, 1.0);
    frame(&mut side);
    side.jobs_in_flight().len()
}

#[test]
fn a_zoom_in_on_a_held_quad_asks_for_nothing_but_a_zoom_out_does() {
    assert_eq!(
        jobs_after_zoom(0.25),
        0,
        "a zoom in on a held quad asked for a coarser one"
    );
    assert!(jobs_after_zoom(2.0) > 0, "a zoom out asked for nothing");
    rejects("a zoom out claimed to ask for nothing", || {
        assert_eq!(jobs_after_zoom(2.0), 0, "claimed")
    });
}

// --- The same checks on the real march ---------------------------------------------------------------------------

#[test]
fn real_march_foveation_starts_under_the_pointer_and_off_it_starts_at_the_centre() {
    real(|| {
        check_first_jobs(true, true);
        check_first_jobs(false, false);
        rejects("the pointer's order with foveation off", || {
            check_first_jobs(false, true)
        });
        rejects("the centre's order with foveation on", || {
            check_first_jobs(true, false)
        });
    });
}

#[test]
fn real_march_a_pan_off_the_quads_in_flight_cancels_exactly_those_jobs() {
    real(|| {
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
    });
}

#[test]
fn real_march_the_queue_lists_what_is_left_in_the_planners_order() {
    real(|| {
        check_queue_order(false);
        rejects("row-major order", || check_queue_order(true));
    });
}

#[test]
fn real_march_zooming_in_draws_the_held_quad_before_the_finer_ones_arrive() {
    real(|| {
        check_zoom_in_fills_from_the_held_quad(QuadAddress::root());
        rejects("another quad's texels", || {
            check_zoom_in_fills_from_the_held_quad(
                QuadAddress::root().children().expect("children")[1],
            )
        });
    });
}

#[test]
fn real_march_a_gesture_asks_only_for_the_coarse_cover_and_the_full_plan_resumes_after_it() {
    real(|| {
        check_coarse_in_motion(true, true);
        rejects("a rested view's jobs claimed to be coarse", || {
            check_coarse_in_motion(false, true)
        });
        rejects("a view with motion off was asked for coarsely", || {
            check_coarse_in_motion(true, false)
        });
    });
}

#[test]
fn real_march_a_zoom_in_on_a_held_quad_asks_for_nothing_but_a_zoom_out_does() {
    real(|| {
        assert_eq!(
            jobs_after_zoom(0.25),
            0,
            "a zoom in on a held quad asked for a coarser one"
        );
        assert!(jobs_after_zoom(2.0) > 0, "a zoom out asked for nothing");
        rejects("a zoom out claimed to ask for nothing", || {
            assert_eq!(jobs_after_zoom(2.0), 0, "claimed")
        });
    });
}

/// Never blank while zooming, on the real march: the gate opens after a zoom out, and every quad arrives with the
/// held root still drawn under the finer ones until they do; the picture ends as the nine quads' lattice.
#[test]
fn real_march_the_zoomed_out_view_fills_in_as_the_quads_arrive() {
    real(|| {
        let (mut side, canvas) = side_and_canvas(false);
        settle(&mut side);
        hold();
        let root = canvas.drawn_field();
        zoom_to(&mut side, 2.0);
        at(&mut side, false, 1.0);
        frame(&mut side);
        at(&mut side, false, 2.0);
        frame(&mut side);
        let drawn = canvas.drawn_field();
        // The nine quads are three across; the held root is the middle one, still on screen while the rest wait.
        assert_eq!(
            drawn.size,
            [3 * N, 3 * N],
            "the picture is not the nine quads"
        );
        let check_root_at = |at: usize| {
            for y in 0..N {
                for x in 0..N {
                    assert_eq!(
                        drawn.outcomes[(at + y) * 3 * N + at + x],
                        root.outcomes[y * N + x],
                        "the held root is not drawn at ({x}, {y}) of its quad"
                    );
                }
            }
        };
        check_root_at(N);
        rejects("the root claimed in the corner quad", || check_root_at(0));
        GATE.with(|g| {
            g.borrow()
                .as_ref()
                .expect("a gate")
                .open
                .store(true, Ordering::SeqCst)
        });
        // The view has held still past the debounce, so the full plan asks for the view's own quads.
        at(&mut side, false, 3.0);
        settle(&mut side);
        let overlay = side.quad_overlay().expect("an overlay");
        assert!(
            overlay
                .quads
                .iter()
                .all(|t| matches!(t.state, QuadStatus::Computed | QuadStatus::FromCache)),
            "a quad is still to come"
        );
        assert_eq!(
            overlay.quads.len(),
            9,
            "the nine quads of the zoomed-out view"
        );
    });
}

// --- Hover on a cell drawn from its ancestor ---------------------------------------------------------------------

/// Pass criteria: after a zoom in on the held root quad with the compute halted, every finer cell is drawn from the
/// root. A hover over one reads the root's own texel under the cursor: the label is the root field's outcome there, and
/// the trace is of the root's sim key, its size and that texel. Control: the texel the finer cell's own index would
/// name is another one.
fn check_hover_on_a_stale_cell(claim_cells_own_texel: bool) {
    real(|| {
        let (mut side, canvas) = side_and_canvas(false);
        settle(&mut side);
        let root_field = canvas.drawn_field();
        let anchor = side.engine().snapshot().sim;
        zoom_to(&mut side, 0.25);
        frame(&mut side);
        side.cancel_compute();
        frame(&mut side);
        let overlay = side.quad_overlay().expect("an overlay");
        assert!(
            overlay
                .quads
                .iter()
                .all(|t| t.state != QuadStatus::Computed),
            "a finer quad arrived: the cells are not stale"
        );
        let at = [0.3, 0.6];
        hover_at(&mut side, Some(at));
        settle(&mut side);
        let now = side.engine().snapshot().sim.plane;
        let plane = ViewMap::between(&anchor.plane, &now)
            .expect("a pan and zoom")
            .view_to_plane(at);
        let root = Quad::root(N);
        let texel = if claim_cells_own_texel {
            // The cell that holds the point has a finer address, and the same index means another texel.
            let cell = overlay
                .quads
                .iter()
                .find(|t| {
                    let r = t.address.rect();
                    r[0] <= plane[0] && plane[0] < r[2] && r[1] <= plane[1] && plane[1] < r[3]
                })
                .expect("the cell holding the point")
                .address;
            Quad {
                address: cell,
                n: N,
            }
            .texel_at(plane)
            .expect("a texel of the cell")
        } else {
            root.texel_at(plane).expect("a texel of the root")
        };
        let want = root_field.outcomes[texel[1] * N + texel[0]];
        let path = side.hover_path().expect("a hover path over a stale cell");
        assert_eq!(
            path.label,
            engine::contract::display::name_of(want.state, want.detail).map(str::to_owned),
            "the label is not the drawn texel's outcome"
        );
        let trace = side.hover_trace().expect("a trace");
        assert!(
            trace.key.sim == root.sim(&anchor) && trace.key.size == root.size(),
            "the trace is not of the quad that is drawn"
        );
        assert_eq!(
            trace.result.as_ref().expect("a trace, not a refusal").texel,
            texel,
            "the trace is not of the drawn texel"
        );
    });
}

#[test]
fn real_march_hover_over_a_cell_drawn_from_its_ancestor_reads_the_ancestors_texel() {
    check_hover_on_a_stale_cell(false);
    rejects("the finer cell's own index", || {
        check_hover_on_a_stale_cell(true)
    });
}

/// Pass criteria, written before the run: after a zoom out from a held root quad, frames drawn only while the side
/// is computing (the app asks for no other: `computing` is its one repaint request) take the view from its gesture to
/// every quad of it held, with no input between. Control: the same run cut short after a few frames leaves quads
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
    let overlay = side.quad_overlay().expect("an overlay");
    assert!(
        overlay
            .quads
            .iter()
            .all(|t| matches!(t.state, QuadStatus::FromCache | QuadStatus::Computed)),
        "the view still has quads missing: {:?}",
        overlay.quads.iter().map(|t| t.state).collect::<Vec<_>>()
    );
}

#[test]
fn a_gesture_resolves_by_itself_with_no_further_input() {
    check_gesture_resolves_by_itself(2000);
    rejects("a view cut short claimed to be resolved", || {
        check_gesture_resolves_by_itself(3)
    });
}

// ── refinement at rest ───────────────────────────────────────────────────────────────────────────────────────────

/// A side over a figure `figure` pixels across, refining at rest, its quads from the stand-in or the real march.
fn refining_side(figure: u32) -> RealSide {
    REFINING.with(|r| r.set(true));
    let mut side = side(false);
    REFINING.with(|r| r.set(false));
    let size = [figure, figure];
    side.figure_view(FigureView {
        size,
        placement: Placement {
            centre: [0.0, 0.0],
            half: [0.5, 0.5],
        },
        clip: [0, 0, figure, figure],
        background: [0, 0, 0],
    });
    side
}

/// Frames until the side has nothing in flight, nothing queued and no finer level due.
fn settle_refinement(side: &mut RealSide) -> crate::side::Refinement {
    settle(side);
    side.refinement().expect("the side has asked for quads")
}

/// Pass criteria, written before the run. A view at rest on the default window, quads of 16 texels, REFINE_SAMPLES
/// of 65 536 so at most 256 quads:
/// - on a 48 px figure the view ends at level 2 (4 × 4 quads, 64 texels across, 0.75 px a texel, under the target of
///   1 px), every quad held, none computing, settled;
/// - on a 1000 px figure with quads of 64 texels the target is out of reach (level 4 is 256 quads of the 16 the budget
///   allows), so it ends where the budget does: level 2, 16 quads, 3.9 px a texel, settled, with no finer level due;
/// - the first frame is not settled: a capture taken then is refused by `capture::finished`, and the settled one is
///   let through;
/// - a zoom in by 2 is a new view: on the first frame after it the tree asks for level 3, where the zoomed view's texels
///   are under a pixel again (1.5 px at level 2, 0.75 px at level 3), the cached quads of level 2 drawn meanwhile.
///
/// Controls: a side that stops one level early, a budget that is passed, a capture of the first frame, a tree that
/// keeps the old view's level after the zoom, each checked against the criterion it breaks.
#[test]
fn a_view_at_rest_refines_to_the_texel_target_or_the_budget() {
    let mut small = refining_side(48);
    frame(&mut small);
    let first = small.refinement().expect("quads asked for");
    assert!(
        crate::capture::finished(Some(first)).is_err(),
        "a capture of the first frame was let through: {first:?}"
    );
    let r = settle_refinement(&mut small);
    assert_eq!(r.level, 2, "{r:?}");
    assert!(r.texel_px <= 1.0, "{r:?}");
    assert_eq!((r.held, r.quads, r.computing), (16, 16, 0), "{r:?}");
    assert!(r.settled() && crate::capture::finished(Some(r)).is_ok());
    rejects("a capture of the first frame", || {
        crate::capture::finished(Some(first)).expect("settled");
    });
    // The same side with refinement off ends at the screen's level and fails the criterion.
    let mut flat = refining_side(48);
    flat.set_planner(controls(false));
    let level_0 = settle_refinement(&mut flat);
    assert_eq!(level_0.level, 0, "{level_0:?}");
    rejects("a view that does not refine", || {
        assert_eq!(level_0.level, r.level, "{level_0:?}")
    });
    // A zoom is a new view: the tree grows from the cached quads to the zoomed view's floor.
    zoom_to(&mut small, 0.5);
    frame(&mut small);
    let zoomed = small.refinement().expect("quads asked for");
    let check_zoomed = |level: i32| {
        assert_eq!(zoomed.level, level, "{zoomed:?}");
        assert!(zoomed.texel_px <= 1.0, "{zoomed:?}");
    };
    check_zoomed(3);
    rejects("the old view's level kept after the zoom", || {
        check_zoomed(r.level)
    });
    let mut large = refining_side(1000);
    large.set_quad_resolution(64);
    let b = settle_refinement(&mut large);
    assert_eq!((b.level, b.quads), (2, 16), "{b:?}");
    assert!(b.settled() && b.texel_px > 1.0, "{b:?}");
    rejects("a budget passed", || assert!(b.level > 2, "{b:?}"));
    rejects("a view that reached the target past the budget", || {
        assert!(b.texel_px <= 1.0, "{b:?}")
    });
}

/// Pass criterion, written before the run: a view of the quad of level 20 about (0.37, 0.61) of the zero view, on a 48
/// px figure of quads of 16 texels, whose texels would be a pixel at level 22, settles with every quad held; zoomed in
/// to level 26, where f32 has no more starts to give, it settles on quads no deeper than level 24 (the samples of a 64
/// texel quad at level 22, the first at the floor there), texels larger than a pixel and none asked for below; every
/// leaf there that is a whole quad stops as the f32 floor. Control: the same zoom about (0.5003, 0.5004), where `v`
/// has starts left at level 28.
fn check_f32_floor(at: [f64; 2]) {
    let mut side = refining_side(48);
    side.engine().set_field(SetField {
        edit: Edit::Sim(SimField::Z0([0.0; 8])),
        no_history: false,
    });
    let plane = side.engine().snapshot().sim.plane;
    let look = |side: &mut RealSide, level: i32| {
        let [a, b] = at.map(|x| 2.0 * x - 1.0);
        let s = engine::quadtree::pow2(-level);
        for edit in [
            SimField::Z0(core::array::from_fn(|k| {
                plane.z0[k] + a * plane.q1[k] + b * plane.q2[k]
            })),
            SimField::Basis {
                q1: plane.q1.map(|x| s * x),
                q2: plane.q2.map(|x| s * x),
            },
        ] {
            side.engine().set_field(SetField {
                edit: Edit::Sim(edit),
                no_history: false,
            });
        }
        // The zoom is a gesture, and only the view held still past the debounce is asked for in full.
        for hold in [0.0, 1.0] {
            side.set_planner(PlannerControls {
                time: f64::from(level) + hold,
                refine: true,
                ..controls(false)
            });
            frame(side);
        }
        settle_refinement(side)
    };
    frame(&mut side);
    let near = look(&mut side, 20);
    assert!(near.settled() && near.texel_px <= 1.0, "{near:?}");
    let deep = look(&mut side, 26);
    assert!(deep.settled(), "{deep:?}");
    assert!(
        deep.level <= 24 && deep.texel_px > 1.0,
        "quads under the f32 floor: {deep:?}"
    );
    let quads = side.quad_overlay().expect("the tree").quads;
    assert!(quads.iter().all(|q| q
        .leaf
        .is_some_and(|l| l.decision == engine::quadtree::adaptive::Decision::F32Floor)));
}

#[test]
fn a_zoom_past_the_f32_floor_asks_for_no_quads_under_it() {
    check_f32_floor([0.37, 0.61]);
    rejects_with(
        "a point with starts left along one axis",
        "quads under the f32 floor",
        || check_f32_floor([0.5003, 0.5004]),
    );
}

/// The level a 48 px view at rest settles at, the Run window's `MAX_REL_DEPTH` set to `max_rel_depth`.
fn settled_level(max_rel_depth: u32) -> i32 {
    let mut side = refining_side(48);
    REFINING.with(|r| r.set(true));
    side.set_planner(PlannerControls {
        max_rel_depth,
        ..controls(false)
    });
    REFINING.with(|r| r.set(false));
    settle_refinement(&mut side).level
}

fn check_max_rel_depth(max_rel_depth: u32) {
    assert_eq!(
        settled_level(max_rel_depth),
        1,
        "the view refined past MAX_REL_DEPTH 1"
    );
}

/// Pass criteria, written before the run: the 48 px view that refines to level 2 for the floor (above) stops at level
/// 1 when the Run window's `MAX_REL_DEPTH` is 1, one level below the view's own level 0. Control: `MAX_REL_DEPTH` 2
/// reaches level 2.
#[test]
fn the_run_windows_max_rel_depth_caps_the_tree() {
    check_max_rel_depth(1);
    rejects_with(
        "MAX_REL_DEPTH 2",
        "the view refined past MAX_REL_DEPTH 1",
        || check_max_rel_depth(2),
    );
}

/// A capture is refused while a quad is missing, a job runs or a finer level is due. Criterion: `finished` is an error
/// naming the quads held for each of those, and Ok only for every quad held with no job and no finer level due (a
/// halted or failed status with everything held is a finished picture). Controls: each broken status let through.
#[test]
fn a_capture_is_refused_unless_every_quad_is_held_and_nothing_is_due() {
    use crate::side::Refinement;
    let done = Refinement {
        level: 2,
        screen_level: 0,
        texel_px: 0.75,
        quads: 16,
        held: 16,
        computing: 0,
        can_refine: false,
        halted: false,
        failed: 0,
    };
    assert!(crate::capture::finished(Some(done)).is_ok());
    assert!(crate::capture::finished(None).is_ok());
    for (what, broken) in [
        ("quads missing", Refinement { held: 15, ..done }),
        (
            "a job running",
            Refinement {
                computing: 1,
                ..done
            },
        ),
        (
            "a finer level due",
            Refinement {
                can_refine: true,
                ..done
            },
        ),
    ] {
        let message = crate::capture::finished(Some(broken)).expect_err(what);
        assert!(
            message.contains("refused") && message.contains("quads held"),
            "{message}"
        );
        rejects(what, || {
            crate::capture::finished(Some(broken)).expect("finished")
        });
    }
}

/// Pass criteria, written before the run: the chart's primary square the side hands the outline is the anchor
/// plane's `[0,1]²` in the view's coordinates. At the start it is the figure's own square; after a pan of half a view
/// and a zoom out to twice the side, its corners are the view's coordinates of the anchor's corner points, through
/// the view's own basis, to `1e-9`. Control: the view's own square, or the anchor's square as it was before the move,
/// is not the square the side reports.
#[test]
fn extension_outline_the_real_side_reports_the_anchors_square_past_a_pan_and_a_zoom() {
    let mut side = side(false);
    settle(&mut side);
    hold();
    let anchor = side.engine().snapshot().sim.plane;
    let near = |a: [f64; 4], b: [f64; 4]| a.iter().zip(&b).all(|(x, y)| (x - y).abs() <= 1e-9);
    let own = [0.0, 0.0, 1.0, 1.0];
    let at_start = side.chart_square().expect("a drawn picture");
    assert!(near(at_start, own), "{at_start:?}");
    // Pan half a view to the right, then zoom out to twice the side.
    let mut moved = anchor.clone();
    moved.z0 = crate::explore::manifold_view::add(&moved.z0, 1.0, &moved.q1);
    side.engine().set_field(SetField {
        edit: Edit::Sim(SimField::Z0(moved.z0)),
        no_history: false,
    });
    zoom_to(&mut side, 2.0);
    frame(&mut side);
    let now = side.engine().snapshot().sim.plane;
    let corner = |u: f64, v: f64| {
        let z = crate::explore::manifold_view::point(&anchor, u, v);
        let (s, t) = crate::explore::manifold_view::chart_coords(&now, &z).expect("a plane");
        [s, t]
    };
    let (a, b) = (corner(0.0, 0.0), corner(1.0, 1.0));
    let want = [
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[0].max(b[0]),
        a[1].max(b[1]),
    ];
    let got = side.chart_square().expect("a drawn picture");
    assert!(near(got, want), "{got:?} against {want:?}");
    rejects("the view's own square", || assert!(near(got, own)));
    rejects("the square where the anchor started", || {
        assert!(near(got, at_start))
    });
}

/// A side with nothing to compute has no status and the capture is let through at once: a held side (the device
/// prompt is up) never asks for a quad, and `settle_field` must not wait the hour out on it. Criterion: a held
/// side that has framed has no refinement and is not computing, `finished(None)` passes, and a side that is
/// computing has no status only until its first frame. Control: the held side claimed to be computing.
#[test]
fn a_held_side_has_nothing_to_wait_for_and_the_capture_is_let_through() {
    REFINING.with(|r| r.set(true));
    let mut held = side(false);
    REFINING.with(|r| r.set(false));
    held.hold_compute(true);
    for _ in 0..3 {
        frame(&mut held);
    }
    assert!(held.refinement().is_none(), "{:?}", held.refinement());
    assert!(!held.computing());
    assert!(crate::capture::finished(held.refinement()).is_ok());
    assert!(crate::capture::nothing_to_wait_on(
        held.refinement(),
        held.computing()
    ));
    let mut open = side(false);
    frame(&mut open);
    assert!(open.refinement().is_some() && open.computing());
    // A side that has asked for quads is waited on; the predicate the settle loop returns early on is false for it.
    assert!(!crate::capture::nothing_to_wait_on(
        open.refinement(),
        open.computing()
    ));
    rejects("a held side waited on", || {
        assert!(!crate::capture::nothing_to_wait_on(
            held.refinement(),
            held.computing()
        ))
    });
    rejects("a side computing taken as nothing to wait on", || {
        assert!(crate::capture::nothing_to_wait_on(
            open.refinement(),
            open.computing()
        ))
    });
}

// ── what the cache may evict ─────────────────────────────────────────────────────────────────────────────────────────

/// A view of nine quads and a cache with room for twelve, filled with another key's dear quads, each dearer than the
/// last; then the playhead moved to a landing none of the view's quads is held at.
fn among_dear_quads(pins_view: bool) -> RealSide {
    use engine::contract::keys::SimKey;
    use engine::quadtree::cache::{quad_bytes, Cost};
    let (side, _) = nine(false);
    let least = (1..)
        .find(|quads| engine::memory::budget::leaves_within(quads * quad_bytes(N), N, 1) >= 9)
        .expect("a cache that holds the view");
    let mut side = side.with_cache_of(least * quad_bytes(N));
    if !pins_view {
        side = side.pinning_only_draws();
    }
    settle(&mut side);
    assert!(side.at_playhead(), "the view starts complete");
    assert_eq!(side.cache_mut().len(), 9, "the view's quads");
    let cache = side.cache_mut();
    let (key, body) = {
        let key = cache.keys().next().expect("a quad").clone();
        let body = cache.peek(&key).expect("its body").clone();
        (key, body)
    };
    // The stand-in's quads hold no records, so more than `least` of them fill the budget.
    let quads = cache.budget() / (cache.bytes() / cache.len());
    for i in 0..quads {
        let mut dear = key.clone();
        let mut sim = key.sim.config().clone();
        sim.horizon.t = 100.0 + i as f64;
        dear.sim = SimKey::of(&sim);
        cache.insert_costed(dear, body.clone(), Cost::from_zero(1000.0 + i as f64));
    }
    side.engine().set_field(SetField {
        edit: Edit::Render(RenderField::Playhead(
            engine::contract::render_state::Playhead { t: 1.0 },
        )),
        no_history: false,
    });
    side
}

fn check_a_view_completes_among_dear_quads(pins_view: bool) {
    let mut side = among_dear_quads(pins_view);
    if !pins_view {
        // A reclaim makes room for the whole view, pinned or not.
        side = side.with_memory_fault(crate::side::memory::MemoryFault::EvictionsUnread);
    }
    for _ in 0..200 {
        frame(&mut side);
    }
    assert!(
        side.at_playhead() && !side.computing(),
        "the view's quads evict each other"
    );
}

/// Pass criteria, written before the run: with the budget full of quads of 1000 ms and more that no view shows, a view
/// whose own quads are free to compute (the stand-in's) moves its playhead and is complete at the new landing, with
/// nothing in flight, within 200 frames. Control: the side pinning only the quads it draws and reclaiming nothing when
/// an insert evicts, whose picture is still waiting for its quads at frame 200.
#[test]
fn a_views_quads_are_not_evicted_by_dear_ones_nobody_shows() {
    check_a_view_completes_among_dear_quads(true);
    rejects_with(
        "pins on the quads drawn alone and no reclaim",
        "the view's quads evict each other",
        || check_a_view_completes_among_dear_quads(false),
    );
}

fn check_play_keeps_the_picture_shown(pins_view: bool) {
    let mut side = among_dear_quads(pins_view).play_waiting(std::time::Duration::from_secs(60));
    let shown = side.drawn_landing();
    let mut waited = 0;
    for _ in 0..200 {
        side.standing(engine::contract::view_ui::Transport {
            playing: true,
            speed: 1.0,
            looping: false,
        });
        frame(&mut side);
        if side.drawn_landing() != shown {
            break;
        }
        waited += 1;
        // The dear quads stand at this landing too, under horizons of 100 and more.
        let held = side
            .bodies_at(shown.expect("a picture"))
            .iter()
            .filter(|(key, _)| key.sim.config().horizon.t < 100.0)
            .count();
        assert_eq!(held, 9, "the picture shown lost its cover while play waits");
    }
    assert!(waited > 0, "play waited for nothing");
    assert!(side.at_playhead(), "the next landing never came in");
}

/// Pass criteria, written before the run: the same full cache with the transport playing. On every frame play waits for
/// the next landing the cache still holds the nine quads of the picture shown, which a view moved meanwhile is drawn
/// from, and the landing comes in within 200 frames. Control: the side pinning only the quads it draws.
#[test]
fn a_picture_shown_keeps_its_cover_while_play_waits() {
    check_play_keeps_the_picture_shown(true);
    rejects_with(
        "pins on the quads coming in alone",
        "the picture shown lost its cover while play waits",
        || check_play_keeps_the_picture_shown(false),
    );
}

/// Pass criteria, written before the run: on the real march every quad the cache holds was given what it took, more
/// than 0 ms. Control: the stand-in's quads, which cost nothing.
#[test]
fn the_cache_is_given_what_each_quad_cost() {
    let check = || {
        let mut side = side(false);
        settle(&mut side);
        let cache = side.cache_mut();
        assert!(!cache.is_empty());
        let keys: Vec<_> = cache.keys().cloned().collect();
        for key in keys {
            let cost = cache.cost(&key).expect("a held quad");
            assert!(cost.rebuild_ms() > 0.0, "a quad at no cost");
        }
    };
    real(check);
    rejects_with("quads that cost nothing", "a quad at no cost", check);
}
