//! Create & locate's four actions in the app (render_gui_spec §G8; ic_inspector_scratchpad § "Bridges to the main
//! view"), on the mock's engine side: the Inspector opened on a pinned pixel, its IC then edited off the slice. The
//! gui crate has no `controls` feature, so each control runs through `rejects_with` on an input it must reject.
//!
//! Pass criteria, written before the run:
//! - **Mark** draws a crosshair at `z`'s projection on the current slice: `ViewUI`'s marks hold `z`, the crosshair's
//!   place is the figure point of `z`'s least-squares projection onto the plane, and `z` minus that projection is
//!   orthogonal to `q₁` and `q₂` (each dot product within `10⁻¹²` of 0); a second Mark takes it off. Control: the
//!   check run against the projection of the slice's centre `z₀`.
//! - **Lock** sets the lock fields to `z`: after one frame, `SimConfig`'s lock is `locked` at `z_locked = z`, and `z₀ = z`,
//!   one history entry. Control: the check run against the `z` the window opened on, which the edit moved.
//! - **Centre** sets `z₀`: its one edit is `z₀ ← z`. Control: the check run against the opened `z`.
//! - **Keep** adds a kept orbit: one more kept sample, at `z`. Control: the check run against the opened `z`.
//! - **A flagged edit locates nothing** (`create_locate_actions_flagged_edit`): body 1 moved to `10⁻⁹` of the way from
//!   body 0 (`ρ → 0`, routed direct inject), there is no `z` to act on and Keep keeps nothing, as the clamped `z` decodes
//!   to another IC. Control: body 1 moved halfway, which routes through chart-encode and has a `z`.

use eframe::egui;
use engine::contract::sim_config::{Latent, Lock};
use engine::contract::view_ui::Window;

use super::support::{headless, rejects_with};
use crate::app::App;
use crate::capture::{FORMAT, PIXELS_PER_POINT};
use crate::headless::Headless;
use crate::layout::Layout;
use crate::mock::MockEngine;
use crate::side::MockSide;
use crate::windows::inspector::{self, create_locate};

fn settle(h: &mut Headless, app: &mut App<MockSide>) {
    for _ in 0..6 {
        let _ = h.frame(app, Vec::new());
    }
}

/// Enter on the Inspector's control `id`, as its click, then a frame for the app to take its actions.
fn act(
    h: &mut Headless,
    app: &mut App<MockSide>,
    id: &str,
) -> Vec<engine::contract::set_field::SetField> {
    let mut edits = Vec::new();
    let mut t = app.view.inspector.t_cursor;
    inspector::activate(
        id,
        &mut app.windows.inspector,
        &mut t,
        &mut app.view.kept_orbits,
        &mut edits,
    );
    settle(h, app);
    edits
}

fn dot(a: &Latent, b: &Latent) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn check_mark(app: &App<MockSide>, field: egui::Rect, z: &Latent) {
    let plane = &app.snapshot().sim.plane;
    let mark = app.view.marks.marks.last().expect("a mark");
    let drawn = create_locate::mark_at(mark, plane, field).expect("the mark is in the figure");
    let (s, t) = crate::explore::manifold_view::chart_coords(plane, z).expect("a projection");
    let (x, y) = (2.0 * s - 1.0, 2.0 * t - 1.0);
    let residual: Latent =
        std::array::from_fn(|i| z[i] - (plane.z0[i] + x * plane.q1[i] + y * plane.q2[i]));
    assert!(dot(&residual, &plane.q1).abs() <= 1e-12 && dot(&residual, &plane.q2).abs() <= 1e-12);
    let want = egui::pos2(
        field.min.x + field.width() * s as f32,
        field.max.y - field.height() * t as f32,
    );
    assert!(
        (drawn - want).length() < 1e-3,
        "the mark is not at z's projection: {drawn:?} against {want:?}"
    );
}

#[test]
fn create_locate_actions() {
    let mut app = App::new(MockSide::new(MockEngine::new(), None), FORMAT);
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    let field = Layout::new(h.screen(), PIXELS_PER_POINT).field;
    let pixel = egui::pos2(
        field.min.x + 0.57 * field.width(),
        field.max.y - 0.55 * field.height(),
    );
    for events in crate::capture::click(pixel) {
        let _ = h.frame(&mut app, events);
    }
    settle(&mut h, &mut app);
    let ctx = h.ctx.clone();
    app.open_window(&ctx, Window::Inspector, None);
    settle(&mut h, &mut app);
    let opened = app.windows.inspector.locate_z().expect("the picked z");
    let _ = act(&mut h, &mut app, inspector::CREATE);
    assert!(app.windows.inspector.create);
    // An edit off the slice: body 2 moved, so the IC's z is no longer the picked pixel's.
    if let Some(ic) = &mut app.windows.inspector.ic {
        ic.r[2][0] += 0.05;
        ic.r[2][1] -= 0.03;
    }
    let z = app.windows.inspector.locate_z().expect("the edited z");
    assert_ne!(z, opened);
    let off = create_locate::placement(&z, &app.snapshot().sim.plane).off_slice;
    assert!(off > 1e-6, "the edited IC is on the slice: {off:e}");

    // Mark, and a second Mark takes it off.
    let _ = act(&mut h, &mut app, "in_mark");
    assert_eq!(app.view.marks.marks, [z]);
    check_mark(&app, field, &z);
    rejects_with("the projection of z₀", "not at z's projection", || {
        check_mark(&app, field, &app.snapshot().sim.plane.z0)
    });
    let _ = act(&mut h, &mut app, "in_mark");
    assert!(
        app.view.marks.marks.is_empty(),
        "a second Mark left the mark"
    );

    // Centre: one edit, z₀ ← z.
    let edits = act(&mut h, &mut app, "in_centre");
    let check_centre = |z: Latent| {
        assert_eq!(
            edits,
            [crate::explore::manifold_view::z0_edit(z)],
            "Centre is not z₀ ← z"
        )
    };
    check_centre(z);
    rejects_with("the opened z", "Centre is not", || check_centre(opened));

    // Keep: one more kept orbit, at z.
    let before = app.view.kept_orbits.orbits.len();
    let _ = act(&mut h, &mut app, "in_keep");
    let kept = app.view.kept_orbits.orbits.clone();
    let check_keep = |z: Latent| {
        assert_eq!(kept.len(), before + 1, "Keep kept nothing");
        assert_eq!(kept.last().map(|s| s.ic), Some(z), "Keep kept another IC");
    };
    check_keep(z);
    rejects_with("the opened z", "Keep kept another IC", || {
        check_keep(opened)
    });

    // Lock: the lock at z, the view centred on it.
    let _ = act(&mut h, &mut app, "in_lock");
    let sim = app.snapshot().sim.clone();
    let check_lock = |z: Latent| {
        assert_eq!(
            sim.lock,
            Lock {
                locked: true,
                z_locked: z
            },
            "the lock fields are not z"
        );
        assert_eq!(sim.plane.z0, z, "z₀ is not z");
    };
    check_lock(z);
    rejects_with("the opened z", "the lock fields are not z", || {
        check_lock(opened)
    });
}

fn check_flagged_edit(f: f64) {
    let mut app = App::new(MockSide::new(MockEngine::new(), None), FORMAT);
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    let field = Layout::new(h.screen(), PIXELS_PER_POINT).field;
    for events in crate::capture::click(egui::pos2(
        field.min.x + 0.57 * field.width(),
        field.max.y - 0.55 * field.height(),
    )) {
        let _ = h.frame(&mut app, events);
    }
    settle(&mut h, &mut app);
    let ctx = h.ctx.clone();
    app.open_window(&ctx, Window::Inspector, None);
    settle(&mut h, &mut app);
    let _ = act(&mut h, &mut app, inspector::CREATE);
    if let Some(ic) = &mut app.windows.inspector.ic {
        ic.r[1] = [0, 1].map(|c| ic.r[0][c] + f * (ic.r[1][c] - ic.r[0][c]));
    }
    let before = app.view.kept_orbits.orbits.len();
    let _ = act(&mut h, &mut app, "in_keep");
    assert!(
        app.windows.inspector.locate_z().is_none(),
        "Create & locate acts on a flagged edit's clamped z"
    );
    assert_eq!(
        app.view.kept_orbits.orbits.len(),
        before,
        "Keep kept a flagged edit"
    );
}

#[test]
fn create_locate_actions_flagged_edit() {
    check_flagged_edit(1e-9);
}

#[test]
fn create_locate_actions_flagged_edit_control() {
    rejects_with(
        "an edit routed through chart-encode",
        "acts on a flagged edit",
        || check_flagged_edit(0.5),
    );
}
