//! `latent_unbounded_navigation`: on the latent chart, no control limits a pan or a zoom-out. Zoomed out to 10⁶ × the
//! home view by the wheel, by + / − and by the zoom row's box, and the centre taken to `|z| = 10⁴` by the drag, the
//! arrows, a typed centre `(u, v)`, a typed `z₀` and a typed Slice centre, each records the value asked for, unclamped,
//! and a pixel of the far view decodes to a valid system at the chart point the plane gives. The zoom row's slider
//! spans four octaves out and a clamp on the row's box was what stopped it there.
//!
//! Pass criteria, written before the run: each control's result equals the value asked for to a relative `1e-9`; a
//! result clamped to the zoom row's span, or to a unit span of `z₀`, is not that value. The mass simplex, which has a
//! square to leave, tells the two apart.

use eframe::egui::{self, Event, Modifiers, MouseWheelUnit};
use engine::contract::interface::EngineInterface;
use engine::contract::set_field::{Edit, SetField, SimField};
use engine::contract::sim_config::Plane;
use engine::contract::snapshot::Snapshot;
use kernel::chart::{Chart, Latent, MassSimplex, ValidationResult};
use kernel::generated::links::Defaults;

use super::mock_manifold_view::type_at;
use super::support::{headless, mock_app, rejects, state};
use crate::app::App;
use crate::explore::manifold_view::navigate::{
    pan, wheel_octaves, zoom_by, OCTAVES_PER_LINE, ZOOM_BOX_W,
};
use crate::explore::manifold_view::{
    self as mv, adjust, norm, point, Out, Scratch, View, SLICE_AXIS, SLIDERS, ZOOM,
};
use crate::keyboard::keymap::Direction;
use crate::keyboard::scopes::{Adjust, StepKind};
use crate::mock::MockEngine;
use crate::side::MockSide;

/// The zoom-out the test asks for, as a factor on the home view.
const OUT: f64 = 1e6;
/// The centre's distance from the origin the test asks for.
const FAR: f64 = 1e4;

fn close(got: f64, want: f64) -> bool {
    (got - want).abs() <= 1e-9 * want.abs().max(1.0)
}

fn home() -> Plane {
    MockEngine::frozen().snapshot().sim.plane
}

/// `plane` after the edits `edits`, each on the one before.
fn apply(plane: &Plane, edits: &[SetField]) -> Plane {
    let mut plane = plane.clone();
    for edit in edits {
        match &edit.edit {
            Edit::Sim(SimField::Z0(z0)) => plane.z0 = *z0,
            Edit::Sim(SimField::Basis { q1, q2 })
            | Edit::Sim(SimField::SliceFrame {
                basis: Some((q1, q2)),
                ..
            }) => {
                plane.q1 = *q1;
                plane.q2 = *q2;
            }
            other => panic!("an edit of the plane, not {other:?}"),
        }
    }
    plane
}

fn snapshot_of(plane: &Plane) -> Snapshot {
    let mut snapshot = MockEngine::frozen().snapshot();
    snapshot.sim.plane = plane.clone();
    snapshot
}

/// The plane after the key step `adjust` on `plane`.
fn stepped(plane: &Plane, adjust_: &Adjust) -> Plane {
    let mut out = Out::default();
    adjust(
        adjust_,
        &snapshot_of(plane),
        &mut Scratch::default(),
        &mut out,
    );
    apply(plane, &out.edits)
}

/// The plane zoomed out by the wheel to `OUT` times.
fn wheel_out(plane: &Plane) -> Plane {
    let notch = |lines: f32| {
        wheel_octaves(&[Event::MouseWheel {
            unit: MouseWheelUnit::Line,
            delta: egui::vec2(0.0, lines),
            phase: egui::TouchPhase::Move,
            modifiers: Modifiers::NONE,
        }])
    };
    let per_line = notch(1.0);
    assert!(per_line.abs() > 0.0 && close(per_line.abs(), OCTAVES_PER_LINE));
    let lines = (OUT.log2() / per_line.abs()) as f32;
    // The wheel's sign is the sign of the octaves: out is negative.
    let octaves = notch(if per_line > 0.0 { -lines } else { lines });
    apply(plane, &[zoom_by(plane, octaves)])
}

/// The plane zoomed out by `−` presses to `OUT` times, each press on the plane the one before leaves.
fn minus_out(plane: &Plane) -> Plane {
    let mut plane = plane.clone();
    let steps = (OUT.log2() / OCTAVES_PER_STEP).ceil() as usize;
    for _ in 0..steps {
        plane = apply(&plane, &[zoom_by(&plane, -OCTAVES_PER_STEP)]);
    }
    plane
}

/// The octaves of one + or − press (`StepKind::ZoomLog2`'s base).
const OCTAVES_PER_STEP: f64 = 0.25;

#[test]
fn latent_unbounded_navigation_zoom_out_by_the_wheel_and_by_minus() {
    let home = home();
    let span = View::of(&home).zoom_row_range();
    for (name, out) in [("wheel", wheel_out(&home)), ("minus", minus_out(&home))] {
        let ratio = norm(&out.q1) / norm(&home.q1);
        // 10⁶ × (the wheel's delta is an f32, a part in 10⁶), a quarter-octave step's overshoot at most.
        assert!(
            ratio >= OUT * (1.0 - 1e-6) && ratio <= OUT * 2f64.powf(OCTAVES_PER_STEP),
            "{name}: {ratio}"
        );
        // The target lies beyond the four octaves the zoom row's slider spans.
        assert!(View::of(&out).zoom_row() < *span.start() - 10.0, "{name}");
        // Control: the zoom clamped to the slider's span is not the zoom asked for.
        let clamped = View::of(&out).with_zoom_row(*span.start()).scale;
        rejects(&format!("the {name} zoom clamped to the span"), || {
            assert!(close(clamped / View::of(&home).scale, OUT))
        });
    }
}

#[test]
fn latent_unbounded_navigation_the_zoom_row_box_takes_a_far_zoom_out() {
    let mut app = mock_app();
    let mut h = headless();
    for _ in 0..2 {
        let _ = h.frame(&mut app, Vec::new());
    }
    let before = norm(&app.snapshot().sim.plane.q1);
    let row = app
        .keyboard
        .place_of(ZOOM)
        .expect("the zoom row placed")
        .rect;
    let field = egui::pos2(row.max.x - ZOOM_BOX_W / 2.0, row.center().y);
    // "× 10⁻⁶" typed: the magnification, a millionth.
    type_at(&mut h, &mut app, field, "0.000001");
    let plane = app.snapshot().sim.plane.clone();
    let ratio = norm(&plane.q1) / before;
    assert!(close(ratio / OUT, 1.0), "{ratio}");
    // Control: a box that clamps to the slider's span reads a far smaller zoom-out.
    let span = View::of(&plane).zoom_row_range();
    let clamped = (norm(&plane.q1) / before).log2().clamp(0.0, -*span.start());
    rejects("the box clamped to the span", || {
        assert!(close(2f64.powf(clamped) / OUT, 1.0))
    });
}

#[test]
fn latent_unbounded_navigation_the_centre_reaches_ten_thousand_from_each_control() {
    let far = zoomed_out();
    let unit = |v: &[f64; 8]| norm(v);
    // Each control's plane, and the centre it was asked to reach.
    let mut reached: Vec<(&str, Plane)> = Vec::new();

    // The drag: `pan` of a drag over the figure's 400 points, by the whole span of z needed.
    let size = egui::vec2(400.0, 400.0);
    let ds = FAR / (2.0 * unit(&far.q1));
    let drag = pan(&far, egui::vec2((-ds * 400.0) as f32, 0.0), size);
    reached.push(("drag", apply(&far, &[drag])));

    // The arrows: a step of `fraction` of the view along q₁.
    let arrow = |direction, times| {
        stepped(
            &far,
            &Adjust {
                scope: crate::explore::FIGURE,
                kind: StepKind::Pan,
                times,
                direction,
            },
        )
    };
    reached.push(("arrows", arrow(Direction::Right, ds / 0.05)));

    // The typed centre, the typed z₀ and the typed Slice centre, through the boxes.
    let mut app = mock_app();
    let mut h = headless();
    for _ in 0..2 {
        let _ = h.frame(&mut app, Vec::new());
    }
    let place = |app: &App<MockSide>, id| app.keyboard.place_of(id).expect("placed").rect;
    let centre = place(&app, mv::CENTRE_U);
    type_at(&mut h, &mut app, centre.center(), &format!("{FAR}"));
    reached.push(("typed centre", app.snapshot().sim.plane.clone()));
    for (name, slider) in [
        ("typed z₀", SLIDERS[1]),
        ("typed Slice centre", SLIDERS[SLICE_AXIS]),
    ] {
        let mut app = mock_app();
        for _ in 0..2 {
            let _ = h.frame(&mut app, Vec::new());
        }
        let row = place(&app, slider);
        let field = egui::pos2(row.max.x - mv::centre::VALUE_W / 2.0, row.center().y);
        type_at(&mut h, &mut app, field, &format!("{FAR}"));
        let plane = app.snapshot().sim.plane.clone();
        let index = SLIDERS.iter().position(|s| *s == slider).expect("a slider");
        assert!(close(plane.z0[index], FAR), "{name}: {:?}", plane.z0);
        reached.push((name, plane));
    }

    for (name, plane) in &reached {
        let z0 = unit(&plane.z0);
        // The drag, arrows and centre field move along the plane: |z₀| is the asked 10⁴ to the home centre's own offset.
        let home = unit(&home().z0);
        assert!(
            (z0 - FAR).abs() <= 1.0 + home,
            "{name}: |z₀| = {z0}, asked {FAR}"
        );
        // Control: a centre clamped to the unit span of z₀ is not the centre asked for.
        let clamped = plane.z0.map(|c| c.clamp(-1.0, 1.0));
        rejects(&format!("the {name} centre clamped to its span"), || {
            assert!((unit(&clamped) - FAR).abs() <= 1.0 + home)
        });
    }
}

fn zoomed_out() -> Plane {
    wheel_out(&home())
}

#[test]
fn latent_unbounded_navigation_enter_then_up_steps_from_the_far_zoom() {
    let far = zoomed_out();
    let up = Adjust {
        scope: ZOOM,
        kind: StepKind::ZoomLog2,
        times: 1.0,
        direction: Direction::Up,
    };
    let next = stepped(&far, &up);
    let k = norm(&far.q1) / norm(&next.q1);
    assert!(close(k, 2f64.powf(OCTAVES_PER_STEP)), "{k}");
    // Control: a step that snaps back inside the span is not a step from 10⁶ ×.
    let span = View::of(&far).zoom_row_range();
    let snapped = View::of(&far).with_zoom_row(*span.start());
    rejects("a step clamped to the span", || {
        assert!(close(norm(&snapped.basis().0) / norm(&next.q1), 1.0))
    });
}

#[test]
fn latent_unbounded_navigation_a_far_pixel_is_a_valid_system_and_the_simplex_is_not() {
    let far = zoomed_out();
    let moved = {
        let mut p = far.clone();
        p.z0 = mv::add(&p.z0, FAR / norm(&p.q1), &p.q1);
        p
    };
    let chart = Latent {
        z0: moved.z0,
        q1: moved.q1,
        q2: moved.q2,
    };
    let sim = state(0.0).0;
    for (s, t) in [(0.5, 0.5), (0.0, 0.0), (1.0, 1.0), (0.0, 1.0), (1.0, 0.0)] {
        assert_eq!(chart.validate(s, t), ValidationResult::Valid);
        let out =
            engine::decode_dispatch::decode_only::<Latent<f64>, Defaults>(&chart, [s, t], &sim)
                .expect("a decode");
        assert!(out.degenerate.is_none(), "({s}, {t}): {:?}", out.degenerate);
        // The readout's z is the chart point the plane gives, not a clamped one.
        let z = point(&moved, s, t);
        let want = kernel::chart::Chart::map::<f64>(&chart, s, t).z;
        assert_eq!(z.to_vec(), want.z.to_vec(), "({s}, {t})");
        // Control: z read on the plane clamped to the unit span of z₀ is not that z.
        let mut clamped = moved.clone();
        clamped.z0 = clamped.z0.map(|c| c.clamp(-1.0, 1.0));
        rejects("a clamped z", || {
            assert_eq!(point(&clamped, s, t).to_vec(), want.z.to_vec())
        });
    }
    // The mass simplex has a square to leave: the same far pixel is not a system there.
    let simplex = MassSimplex {
        nu0: 0.5,
        eps_m: 1e-4,
    };
    assert_ne!(simplex.validate(FAR, 0.5), ValidationResult::Valid);
    rejects("the simplex taken for valid", || {
        assert_eq!(simplex.validate(FAR, 0.5), ValidationResult::Valid)
    });
}
