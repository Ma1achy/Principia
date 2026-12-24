//! The Stain page's preview on the engine. The pass criteria, fixed before the first run:
//! - Opened on the Stain page, with Explore never shown, the app computes the field and the preview draws it: more
//!   than two colours (a flat field is one and the surround another), of the classes a stand-in backend answers. Until a quad is held the preview draws no field at all.
//! - `Placement::of_span` puts the span's corners at the viewport's, to 1e-6 of its half-size.
//!
//! Each check also runs on an input it must reject (through `rejects`).

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use engine::contract::view_ui::Mode;
use engine::field::Field;
use engine::quadtree::march::Threaded;

use super::mock_stain_preview::on_stain;
use super::real_stain_drawn::{picture, Counting};
use super::support::{rejects, rejects_with, FORMAT};
use crate::app::App;
use crate::layout::Placement;
use crate::real::{start, RealCanvas};
use crate::side::{EngineSide, RealSide};

/// Opens the app on the Stain page and asserts that its preview comes to show the field, the engine's quads `followed`
/// or never asked for.
fn check_previewed(followed: bool) {
    let (sim, render) = start();
    let blank = Field {
        size: [2, 2],
        outcomes: vec![Default::default(); 4],
    };
    let canvas = Arc::new(RealCanvas::open(&blank).expect("a GPU adapter for the real canvas"));
    let mut side = RealSide::with_canvas(sim, render, canvas.clone());
    if followed {
        side = side.following(Threaded::new(Arc::new(Counting::default())));
    }
    let mut app = App::new(side, FORMAT);
    app.windows.run.quality.set_n(16);
    app.windows.run.refine = false;
    let (mut app, mut h) = on_stain(app);
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        let _ = h.frame(&mut app, Vec::new());
        // With no source nothing is ever computed: one frame shows all there will be.
        if !followed || app.side().refinement().is_some_and(|r| r.settled()) {
            break;
        }
        assert!(Instant::now() < end, "the field was never computed");
        std::thread::sleep(Duration::from_millis(5));
    }
    let colours: BTreeSet<_> = picture(&mut app, &mut h, &canvas, Mode::Stain)
        .into_iter()
        .collect();
    assert!(colours.len() > 2, "the preview is flat: {colours:?}");
}

#[test]
fn the_preview_computes_its_own_field() {
    check_previewed(true);
    rejects_with("a preview with nothing asked for", "is flat", || {
        check_previewed(false)
    });
}

#[test]
fn no_field_is_previewed_before_one_is_held() {
    let blank = Field {
        size: [2, 2],
        outcomes: vec![Default::default(); 4],
    };
    let check = |opened: bool| {
        let (sim, render) = start();
        let canvas = RealCanvas::open(&blank).expect("a GPU adapter for the real canvas");
        let mut side = RealSide::with_canvas(sim.clone(), render, Arc::new(canvas))
            .following(Threaded::new(Arc::new(Counting::default())));
        if opened {
            side = side.drawing(sim, blank.clone());
        }
        assert!(side.preview().is_none(), "a field is drawn");
    };
    check(false);
    rejects_with("a side opened on a computed field", "is drawn", || {
        check(true)
    });
}

/// Asserts that `placement` puts the corners of `span` at the viewport's.
fn check_filled(span: [f64; 4], placement: Placement) {
    for k in 0..2 {
        for (at, corner) in [(span[k], -1.0), (span[k + 2], 1.0)] {
            let ndc = placement.centre[k] + (2.0 * at as f32 - 1.0) * placement.half[k];
            assert!((ndc - corner).abs() <= 1e-6, "{at} at {ndc}, not {corner}");
        }
    }
}

#[test]
fn a_span_fills_the_viewport() {
    for span in [
        [0.0, 0.0, 1.0, 1.0],
        [-0.25, 0.0, 1.25, 1.0],
        [0.25, 0.5, 0.5, 1.0],
    ] {
        check_filled(span, Placement::of_span(span));
    }
    rejects("the field over the viewport for a wider span", || {
        check_filled([-0.25, 0.0, 1.25, 1.0], Placement::IDENTITY)
    });
}
