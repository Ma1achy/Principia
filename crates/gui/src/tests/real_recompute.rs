//! The real app's picture follows the view: the sim key the store holds is handed to the field service each frame,
//! and the picture on the canvas is the field of that key. Pass criteria, written before the runs:
//!
//! - An edit of the sim key (a pan of the slice) replaces the picture on the canvas with the field of the new key,
//!   equal outcome for outcome to a one-shot compute at the figure's size. Control: a side that follows nothing keeps
//!   the field it was opened on.
//! - The picture is the figure's size in pixels: the placement's half of the viewport. Control: the coarse size.
//! - A render-side edit (the debug view) swaps in no picture. Control: the horizon, a sim edit, does.
//!
//! The service's own properties (the trigger, the cancel, the passes) are `engine`'s `field_service` tests.

use std::sync::Arc;
use std::time::{Duration, Instant};

use engine::contract::interface::EngineInterface;
use engine::contract::set_field::{Edit, RenderField, SetField, SimField};
use engine::contract::sim_config::Horizon;
use engine::field::{Cpu, Field, FieldBackend};
use engine::field_service::{FieldService, Passes};

use super::support::rejects;
use crate::layout::Placement;
use crate::real::{start, target_size, RealCanvas};
use crate::side::{EngineSide, FigureView, RealSide};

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
        canvas.field(),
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
    assert_eq!(target_size(VIEWPORT, HALF), FULL);
    rejects("the viewport's own size", || {
        assert_eq!(target_size(VIEWPORT, [1.0, 1.0]), FULL)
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
