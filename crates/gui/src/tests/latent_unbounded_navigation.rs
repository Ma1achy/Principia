//! `latent_unbounded_navigation`: on the latent chart, no control limits a pan or a zoom-out. Zoomed out to 10⁶ × the
//! home view by the wheel, by + / − and by the zoom row's box, and the centre taken to `|z| ≥ 10⁴` by the drag, the
//! arrows, a typed centre `(u, v)`, a typed `z₀` and a typed Slice centre, each records the value asked for,
//! unclamped, driven through the app's own events and keys; Enter on the zoom row then ↑ steps from the far zoom; and
//! a field computed over the far view decodes every sample to a system.
//!
//! Pass criteria, written before the run: each control's plane equals the one the asked value gives to a relative
//! `1e-9` (the wheel and − take 160 lines and 80 presses, each exactly 20 octaves, `2²⁰ ≥ 10⁶`); a result clamped to
//! the zoom row's span, or to a unit span of `z₀`, is not that value, which each arm's control shows. The mass simplex,
//! which has a square to leave, tells a clamped chart from an unbounded one.

use eframe::egui::{self, Event, Key, Modifiers, MouseWheelUnit, PointerButton};
use engine::chart_preview::{Chart, MassSimplex, ValidationResult};
use engine::contract::sim_config::Plane;
use engine::field::Marcher;

use super::mock_manifold_resets::{step, Rig};
use super::mock_manifold_view::type_at;
use super::support::{headless, keys_on, mock_app, press, rejects};
use crate::capture::PIXELS_PER_POINT;
use crate::explore::manifold_view::navigate::ZOOM_BOX_W;
use crate::explore::manifold_view::{self as mv, norm, View, SLICE_AXIS, SLIDERS, ZOOM};
use crate::explore::FIGURE;
use crate::layout::Layout;

const NONE: Modifiers = Modifiers::NONE;
/// The zoom-out the wheel and − reach: twenty octaves, `2²⁰ = 1 048 576 ≥ 10⁶`.
const OCTAVES: f64 = 20.0;
/// The zoom-out the zoom row's box is asked for.
const OUT: f64 = 1e6;
/// The centre's distance from the origin the controls are asked to reach, at least.
const FAR: f64 = 1e4;
/// The press of + or − in octaves (`StepKind::ZoomLog2`'s base).
const OCTAVES_PER_STEP: f64 = 0.25;

fn close(got: f64, want: f64) -> bool {
    (got - want).abs() <= 1e-9 * want.abs().max(1.0)
}

fn rig() -> Rig {
    let mut rig = (mock_app(), headless());
    for _ in 0..2 {
        let _ = rig.1.frame(&mut rig.0, Vec::new());
    }
    rig
}

fn plane(rig: &Rig) -> Plane {
    rig.0.snapshot().sim.plane.clone()
}

fn layout(rig: &Rig) -> Layout {
    Layout::new(rig.1.screen(), PIXELS_PER_POINT)
}

/// `lines` notches of the wheel over the figure's centre; positive narrows the window.
fn wheel(rig: &mut Rig, lines: f32) {
    let at = layout(rig).figure.center();
    let _ = rig.1.frame(&mut rig.0, vec![Event::PointerMoved(at)]);
    let _ = rig.1.frame(
        &mut rig.0,
        vec![Event::MouseWheel {
            unit: MouseWheelUnit::Line,
            delta: egui::vec2(0.0, lines),
            phase: egui::TouchPhase::Move,
            modifiers: NONE,
        }],
    );
    let _ = rig.1.frame(&mut rig.0, Vec::new());
}

/// The app after the wheel has zoomed out twenty octaves.
fn far_by_wheel() -> Rig {
    let mut rig = rig();
    wheel(&mut rig, -(OCTAVES * 8.0) as f32);
    rig
}

/// How many times larger the view's span is than at `home`.
fn zoomed_out(now: &Plane, home: &Plane) -> f64 {
    norm(&now.q1) / norm(&home.q1)
}

/// Asserts the centre moved by at least [`FAR`] along `q₁` exactly as `want` says.
fn assert_moved(name: &str, before: &Plane, after: &Plane, want: &[f64; 8]) {
    let moved: Vec<f64> = after
        .z0
        .iter()
        .zip(&before.z0)
        .map(|(a, b)| a - b)
        .collect();
    for (i, (m, w)) in moved.iter().zip(want).enumerate() {
        assert!(
            (m - w).abs() <= 1e-9 * w.abs().max(1.0),
            "{name}: z₀[{i}] moved {m}, asked {w}"
        );
    }
    assert!(norm(want) >= FAR, "{name}: the ask is under {FAR}");
}

#[test]
fn latent_unbounded_navigation_zoom_out_by_the_wheel_and_by_minus() {
    let home = plane(&rig());
    let span = View::of(&home).zoom_row_range();
    let by_wheel = plane(&far_by_wheel());
    let mut by_minus = rig();
    by_minus.0.view.focus.path = by_minus
        .0
        .keyboard
        .tree(by_minus.0.view.mode)
        .path_to(FIGURE);
    keys_on(&mut by_minus.1, &mut by_minus.0);
    for _ in 0..(OCTAVES / OCTAVES_PER_STEP) as usize {
        press(&mut by_minus.1, &mut by_minus.0, Key::Minus, NONE);
    }
    for (name, now) in [("wheel", by_wheel), ("minus", plane(&by_minus))] {
        let ratio = zoomed_out(&now, &home);
        assert!(close(ratio, 2f64.powf(OCTAVES)), "{name}: {ratio}");
        assert!(ratio >= OUT, "{name}");
        // The target lies beyond the four octaves the zoom row's slider spans.
        let row = View::of(&now).zoom_row();
        assert!(row < *span.start(), "{name}: {row}");
        // Control: the zoom clamped to the slider's span is not the zoom asked for.
        let clamped = View::of(&now).with_zoom_row(*span.start());
        rejects(&format!("the {name} zoom clamped to the span"), || {
            assert!(close(
                norm(&clamped.basis().0) / norm(&home.q1),
                2f64.powf(OCTAVES)
            ))
        });
    }
}

#[test]
fn latent_unbounded_navigation_the_zoom_row_box_takes_a_far_zoom_out() {
    let mut rig = rig();
    let home = plane(&rig);
    let row = rig.0.keyboard.place_of(ZOOM).expect("the zoom row").rect;
    let field = egui::pos2(row.max.x - ZOOM_BOX_W / 2.0, row.center().y);
    // "× 10⁻⁶" typed: the magnification, a millionth.
    type_at(&mut rig.1, &mut rig.0, field, "0.000001");
    let ratio = zoomed_out(&plane(&rig), &home);
    assert!(close(ratio, OUT), "{ratio}");
    // Control: a box that clamps to the slider's span reads a far smaller zoom-out.
    let span = View::of(&home).zoom_row_range();
    let clamped = (-*span.start()).min(ratio.log2());
    rejects("the box clamped to the span", || {
        assert!(close(2f64.powf(clamped), OUT))
    });
}

#[test]
fn latent_unbounded_navigation_the_centre_reaches_ten_thousand_from_each_control() {
    // The drag: 20 points along the figure, at the far zoom.
    let mut rig = far_by_wheel();
    let before = plane(&rig);
    let layout = layout(&rig);
    let from = layout.figure.center();
    let to = from + egui::vec2(20.0, 0.0);
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: NONE,
    };
    for events in [
        vec![Event::PointerMoved(from)],
        vec![button(from, true)],
        vec![Event::PointerMoved(to)],
        vec![button(to, false)],
        Vec::new(),
    ] {
        let _ = rig.1.frame(&mut rig.0, events);
    }
    let after = plane(&rig);
    // The pan of a 20-point drag over the field, as the figure sends it.
    let ds = -20.0 / f64::from(layout.field.width());
    let want = mv::add(&[0.0; 8], 2.0 * ds, &before.q1);
    assert_moved("drag", &before, &after, &want);
    controls("drag", &want);

    // The arrows: two Shift presses along q₁, each a half of the view.
    let mut rig = far_by_wheel();
    let before = plane(&rig);
    step(&mut rig, FIGURE, Key::ArrowRight, Modifiers::SHIFT, 2);
    let after = plane(&rig);
    let want = mv::add(&[0.0; 8], 2.0 * 2.0 * 0.5, &before.q1);
    assert_moved("arrows", &before, &after, &want);
    controls("arrows", &want);

    // A typed centre u: the in-plane coordinate asked for.
    let mut rig = far_by_wheel();
    let centre = rig.0.keyboard.place_of(mv::CENTRE_U).expect("u").rect;
    type_at(&mut rig.1, &mut rig.0, centre.center(), &format!("{FAR}"));
    let (u, _) = mv::in_plane(&plane(&rig), &plane(&rig).z0).expect("a plane");
    assert!(close(u, FAR), "typed centre u: {u}");
    // Control: the in-plane u clamped to the unit span is not the u asked for.
    rejects("the typed centre clamped to a unit span", || {
        assert!(close(u.clamp(-1.0, 1.0), FAR))
    });

    // A typed z₀ and a typed Slice centre: the one value box, on the z_β row and on the slice axis' row.
    for (name, slider) in [
        ("typed z₀", SLIDERS[1]),
        ("typed Slice centre", SLIDERS[SLICE_AXIS]),
    ] {
        let mut rig = far_by_wheel();
        let row = rig.0.keyboard.place_of(slider).expect("a slider row").rect;
        let field = egui::pos2(row.max.x - mv::centre::VALUE_W / 2.0, row.center().y);
        type_at(&mut rig.1, &mut rig.0, field, &format!("{FAR}"));
        let i = SLIDERS.iter().position(|s| *s == slider).expect("a slider");
        let z = plane(&rig).z0[i];
        assert!(close(z, FAR), "{name}: {z}");
        rejects(&format!("{name} clamped to a unit span"), || {
            assert!(close(z.clamp(-1.0, 1.0), FAR))
        });
    }
}

/// Control for a move `want`: the same move clamped to a unit span is shorter than the 10⁴ asked.
fn controls(name: &str, want: &[f64; 8]) {
    let clamped = want.map(|c| c.clamp(-1.0, 1.0));
    rejects(&format!("the {name} clamped to a unit span"), || {
        assert!(norm(&clamped) >= FAR)
    });
}

#[test]
fn latent_unbounded_navigation_enter_then_up_steps_from_the_far_zoom() {
    let mut rig = far_by_wheel();
    let far = plane(&rig);
    step(&mut rig, ZOOM, Key::ArrowUp, NONE, 1);
    let next = plane(&rig);
    let k = norm(&far.q1) / norm(&next.q1);
    assert!(close(k, 2f64.powf(OCTAVES_PER_STEP)), "{k}");
    // Control: a step that snaps back inside the span is not a step from the far zoom.
    let span = View::of(&far).zoom_row_range();
    let snapped = View::of(&far).with_zoom_row(*span.start());
    rejects("a step clamped to the span", || {
        assert!(close(norm(&snapped.basis().0) / norm(&next.q1), 1.0))
    });
}

#[test]
fn latent_unbounded_navigation_a_far_view_is_all_systems_and_the_simplex_is_not() {
    let mut rig = far_by_wheel();
    let centre = rig.0.keyboard.place_of(mv::CENTRE_U).expect("u").rect;
    type_at(&mut rig.1, &mut rig.0, centre.center(), &format!("{FAR}"));
    let far = plane(&rig);
    let mut sim = crate::real::start().0;
    sim.plane = far.clone();
    let field = Marcher::new(&sim, [4, 4], false).expect("the far view's field");
    let decode = |field: &Marcher, i| field.decoded(i).expect("a decode");
    let first = decode(&field, 0);
    for i in 0..16 {
        let out = decode(&field, i);
        assert!(out.degenerate.is_none(), "sample {i}: {:?}", out.degenerate);
    }
    // Control: the field over the home view, what a clamp back to the start would show, decodes other systems.
    let near = Marcher::new(&crate::real::start().0, [4, 4], false).expect("the home view's field");
    rejects("the home view's field", || {
        assert_eq!(decode(&near, 0).ic, first.ic)
    });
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
