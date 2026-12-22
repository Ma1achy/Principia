//! `mock_manifold_view` (REQ-GUI-171; render_gui_spec §G2, §G4; chart_decoder_contract Parts 3–4): every control of
//! the Manifold view emits a `SetField` on `z₀` or the basis, by its keys, its drag or its typed value; the preset
//! switches the basis; after a lock a slider reads the anchor plus its offset and moving it is an excursion, a
//! `SetField` on `z₀` with the anchor kept; and the precision warning follows the mock's events (R-54). Each check also
//! runs on an input it must reject (R-176, through `rejects`).

use eframe::egui::{self, Event, Key, Modifiers, PointerButton};
use engine::contract::interface::EngineInterface;
use engine::contract::set_field::{Edit, SetField, SimField};
use engine::contract::sim_config::{Latent, Lock, Plane};
use engine::contract::snapshot::{Precision, Snapshot};
use engine::contract::view_ui::{KeyMode, Mode};

use super::support::{focus, frame_texts, headless, mock_app, press, rejects};
use crate::app::App;
use crate::explore::manifold_view::centre::{offset_text, span};
use crate::explore::manifold_view::depth::{
    depth_text, digits_left, superscript, warning, NO_WARNING, QUAD_LEVEL,
};
use crate::explore::manifold_view::navigate::{
    figure_coords, magnification, pan, parse_magnification, wheel_octaves, zoom_by,
};
use crate::explore::manifold_view::tilt::{Angles, LEAN_RANGE, ROTATION_RANGE};
use crate::explore::manifold_view::{
    self as mv, activate, add, adjust, axis, basis_edit, chart_coords, dominant, in_plane,
    lock_edit, point, slice_axis, z0_edit, Out, Scratch, Touch, View, GAMMA, PRESETS, SLICE_AXIS,
    SLICE_CENTRE, SLIDERS, TAU1, ZOOM,
};
use crate::explore::{COMPASS, COMPASS_VIEW, FIGURE, MANIFOLD_VIEW};
use crate::headless::Headless;
use crate::keyboard::keymap::Direction;
use crate::keyboard::scopes::{Adjust, Arrows};
use crate::mock::{MockEngine, MOCK_Q1, MOCK_Q2, MOCK_Z0};
use crate::side::{EngineSide, MockSide};
use engine::contract::sim_config::TiltMap;

const NONE: Modifiers = Modifiers::NONE;

fn mock_snapshot() -> Snapshot {
    MockEngine::frozen().snapshot()
}

fn close(a: &Latent, b: &Latent, tol: f64) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() <= tol)
}

/// The `z₀` or basis a `SetField` sets; panics on any other edit. A tilt is one edit of the slice frame's angles carrying
/// the basis, the frame's indices the mock's own: it sets the basis.
fn sim_field(edit: &SetField) -> SimField {
    let axis = u32::try_from(mv::SLICE_AXIS).expect("a latent index");
    match &edit.edit {
        Edit::Sim(field @ (SimField::Z0(_) | SimField::Basis { .. })) => field.clone(),
        Edit::Sim(SimField::SliceFrame {
            frame,
            basis: Some((q1, q2)),
        }) if (frame.normal, frame.tilt_x, frame.tilt_y) == (axis, axis, axis) => {
            SimField::Basis { q1: *q1, q2: *q2 }
        }
        other => panic!("not a SetField on z₀ or the basis: {other:?}"),
    }
}

/// Asserts that `out` holds one undoable `SetField`, on `z₀` or the basis, that moves `plane`.
fn one_setfield_moving(out: &Out, plane: &Plane, what: &str) {
    assert_eq!(
        out.edits.len(),
        1,
        "{what}: one SetField, got {:?}",
        out.edits
    );
    let edit = &out.edits[0];
    assert!(!edit.no_history, "{what}: undoable (R-69)");
    match &sim_field(edit) {
        SimField::Z0(z0) => assert_ne!(z0, &plane.z0, "{what}: z₀ moved"),
        SimField::Basis { q1, q2 } => {
            assert_ne!((q1, q2), (&plane.q1, &plane.q2), "{what}: the basis moved")
        }
        SimField::Lock(_)
        | SimField::Horizon(_)
        | SimField::Escape(_)
        | SimField::Collision(_)
        | SimField::Quality(_)
        | SimField::Integrator(_)
        | SimField::Links(_)
        | SimField::Window(_)
        | SimField::Chart(_)
        | SimField::SliceFrame { .. } => {
            unreachable!("sim_field passes z₀ and the basis only")
        }
    }
}

/// Every value the Manifold view's sections, the figure and the compass hold, by id, with its step kind.
fn values(app: &App<MockSide>) -> Vec<Adjust> {
    let tree = app.keyboard.tree(Mode::Explore);
    let mut found = Vec::new();
    let mut stack: Vec<&str> = tree.children(Some(MANIFOLD_VIEW));
    stack.extend([FIGURE, COMPASS]);
    while let Some(id) = stack.pop() {
        let scope = tree.get(id).expect("a registered scope");
        if let Arrows::Adjust(kind) = scope.arrows {
            found.push(Adjust {
                scope: scope.id,
                kind,
                times: 1.0,
                direction: Direction::Up,
            });
        }
        stack.extend(tree.children(Some(id)));
    }
    found
}

#[test]
fn mock_manifold_view_every_value_emits_one_setfield_on_z0_or_the_basis() {
    let mut app = mock_app();
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    let snapshot = mock_snapshot();
    let values = values(&app);
    // Chart's sixteen components, Navigate's u, v and zoom, Slice centre's eight, Tilt's three, the figure and the
    // compass.
    assert_eq!(
        values.len(),
        16 + 3 + 8 + 3 + 2,
        "{:?}",
        values.iter().map(|v| v.scope).collect::<Vec<_>>()
    );
    for value in &values {
        for direction in [
            Direction::Up,
            Direction::Down,
            Direction::Left,
            Direction::Right,
        ] {
            for times in [1.0, -1.0] {
                let adjust_ = Adjust {
                    direction,
                    times,
                    ..*value
                };
                let mut out = Out::default();
                adjust(&adjust_, &snapshot, &mut Scratch::default(), &mut out);
                one_setfield_moving(&out, &snapshot.sim.plane, value.scope);
            }
        }
    }
    // Control: a value of another screen's emits nothing here.
    let mut out = Out::default();
    let other = Adjust {
        scope: "time_scrub",
        ..values[0]
    };
    adjust(&other, &snapshot, &mut Scratch::default(), &mut out);
    rejects("another screen's value", || {
        one_setfield_moving(&out, &snapshot.sim.plane, "time_scrub")
    });
    // Control: a lock edit is not on z₀ or the basis.
    let lock = lock_edit(Lock {
        locked: true,
        z_locked: MOCK_Z0,
    });
    rejects("a lock edit", || {
        let _ = sim_field(&lock);
    });
}

#[test]
fn mock_manifold_view_values_step_as_their_kind_says() {
    let snapshot = mock_snapshot();
    let plane = &snapshot.sim.plane;
    let run = |scope, kind, times, direction| {
        let mut out = Out::default();
        let mut scratch = Scratch::default();
        let a = Adjust {
            scope,
            kind,
            times,
            direction,
        };
        adjust(&a, &snapshot, &mut scratch, &mut out);
        (out.edits.first().map(|e| sim_field(e).clone()), scratch)
    };
    use crate::keyboard::scopes::StepKind::{Angle, Bounded, Pan, Tilt, ZoomLog2};
    // A z₀ value: a hundredth of its range, 2, on its own axis, in Slice centre.
    for (i, id) in SLIDERS.iter().enumerate() {
        let (edit, scratch) = run(id, Bounded, 1.0, Direction::Up);
        let mut want = plane.z0;
        want[i] += 0.02;
        assert_eq!(edit, Some(SimField::Z0(want)), "{id}");
        assert_eq!(scratch.compass.mode, Touch::Slice, "{id} shows slicing");
    }
    // A basis component: a hundredth of its range, 2.
    let (edit, _) = run(mv::Q2_COMPONENTS[3], Bounded, -1.0, Direction::Down);
    let mut q2 = plane.q2;
    q2[3] -= 0.02;
    assert_eq!(edit, Some(SimField::Basis { q1: plane.q1, q2 }));
    let (edit, _) = run(mv::Q1_COMPONENTS[0], Bounded, 1.0, Direction::Up);
    let mut q1 = plane.q1;
    q1[0] += 0.02;
    assert_eq!(edit, Some(SimField::Basis { q1, q2: plane.q2 }));
    // u and v: a twentieth of the view, along q₁ and q₂.
    let (edit, _) = run(mv::CENTRE_U, Pan, 1.0, Direction::Up);
    assert_eq!(edit, Some(SimField::Z0(add(&plane.z0, 0.1, &plane.q1))));
    let (edit, _) = run(mv::CENTRE_V, Pan, -1.0, Direction::Up);
    assert_eq!(edit, Some(SimField::Z0(add(&plane.z0, -0.1, &plane.q2))));
    // The zoom: a quarter octave.
    let (edit, _) = run(ZOOM, ZoomLog2, 4.0, Direction::Up);
    let Some(SimField::Basis { q1, q2 }) = edit else {
        panic!("a basis edit")
    };
    assert!(
        close(&q1, &MOCK_Q1.map(|v| v / 2.0), 1e-12)
            && close(&q2, &MOCK_Q2.map(|v| v / 2.0), 1e-12)
    );
    // The move along the slice normal: its dimension's Slice centre slider.
    let (edit, _) = run(SLIDERS[SLICE_AXIS], Bounded, 1.0, Direction::Up);
    let mut want = plane.z0;
    want[SLICE_AXIS] += 0.02;
    assert_eq!(edit, Some(SimField::Z0(want)));
    // An angle: a degree, shown as tilting.
    let (edit, scratch) = run(TAU1, Angle, 1.0, Direction::Up);
    let Some(SimField::Basis { q1, q2 }) = edit else {
        panic!("a basis edit")
    };
    let view = View::of(&Plane {
        z0: plane.z0,
        q1,
        q2,
    });
    assert!((view.tau1.to_degrees() - 1.0).abs() < 1e-9, "{view:?}");
    assert_eq!(scratch.compass.mode, Touch::Tilt);
    let (edit, _) = run(GAMMA, Angle, -1.0, Direction::Up);
    let Some(SimField::Basis { q1, q2 }) = edit else {
        panic!("a basis edit")
    };
    let view = View::of(&Plane {
        z0: plane.z0,
        q1,
        q2,
    });
    assert!((view.gamma.to_degrees() + 1.0).abs() < 1e-9, "{view:?}");
    // The figure: ← → along q₁, ↑ ↓ along q₂.
    let (edit, _) = run(FIGURE, Pan, 1.0, Direction::Right);
    assert_eq!(edit, Some(SimField::Z0(add(&plane.z0, 0.1, &plane.q1))));
    let (edit, _) = run(FIGURE, Pan, -1.0, Direction::Left);
    assert_eq!(edit, Some(SimField::Z0(add(&plane.z0, -0.1, &plane.q1))));
    let (edit, _) = run(FIGURE, Pan, 1.0, Direction::Up);
    assert_eq!(edit, Some(SimField::Z0(add(&plane.z0, 0.1, &plane.q2))));
    let (edit, _) = run(FIGURE, Pan, -1.0, Direction::Down);
    assert_eq!(edit, Some(SimField::Z0(add(&plane.z0, -0.1, &plane.q2))));
    // The compass, in its default Tilt mode: the arrows tilt, Shift's ×10 a larger tilt, never an orbit (R-409).
    let (edit, scratch) = run(COMPASS_VIEW, Tilt, 1.0, Direction::Right);
    assert!(matches!(edit, Some(SimField::Basis { .. })), "{edit:?}");
    assert_eq!(scratch.compass.mode, Touch::Tilt);
    let (edit, scratch) = run(COMPASS_VIEW, Tilt, 10.0, Direction::Right);
    let Some(SimField::Basis { q1, q2 }) = edit else {
        panic!("a basis edit")
    };
    let view = View::of(&Plane {
        z0: plane.z0,
        q1,
        q2,
    });
    assert!((view.tau1.to_degrees() - 10.0).abs() < 1e-9, "{view:?}");
    assert_eq!(scratch.compass, Scratch::default().compass);
    rejects("a pan along the wrong axis", || {
        let (edit, _) = run(FIGURE, Pan, 1.0, Direction::Right);
        assert_eq!(edit, Some(SimField::Z0(add(&plane.z0, 0.1, &plane.q2))));
    });
}

#[test]
fn mock_manifold_view_the_preset_cycles_the_basis() {
    let snapshot = mock_snapshot();
    let mut out = Out::default();
    activate(mv::PRESET, &snapshot, &mut Scratch::default(), &mut out);
    // The mock's chart is the first preset, z_α × z_β; the next is z_q0 × z_q1, at the same scale.
    let (a, b) = PRESETS[1];
    assert_eq!(out.edits, vec![basis_edit((axis(a, 1.0), axis(b, 1.0)))]);
    // From the last preset, back to the first.
    let mut last = snapshot.clone();
    let (a, b) = PRESETS[PRESETS.len() - 1];
    (last.sim.plane.q1, last.sim.plane.q2) = (axis(a, 0.5), axis(b, 0.5));
    let mut out = Out::default();
    activate(mv::PRESET, &last, &mut Scratch::default(), &mut out);
    let (a, b) = PRESETS[0];
    assert_eq!(out.edits, vec![basis_edit((axis(a, 0.5), axis(b, 0.5)))]);
    // An edited basis, in no preset's frame: the first preset.
    let mut edited = snapshot.clone();
    edited.sim.plane.q1 = [0.6, 0.0, 0.8, 0.0, 0.0, 0.0, 0.0, 0.0];
    edited.sim.plane.q2 = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0];
    assert_eq!(View::of(&edited.sim.plane).preset, None);
    let mut out = Out::default();
    activate(mv::PRESET, &edited, &mut Scratch::default(), &mut out);
    let (a, b) = PRESETS[0];
    let scale = View::of(&edited.sim.plane).scale;
    assert_eq!(
        out.edits,
        vec![basis_edit((axis(a, scale), axis(b, scale)))],
        "at its scale"
    );
    // Enter on a value, or on a control of another screen's, activates nothing here.
    for id in [ZOOM, "time_play"] {
        let mut out = Out::default();
        activate(id, &snapshot, &mut Scratch::default(), &mut out);
        assert_eq!(out, Out::default(), "{id}");
    }
    // Chart builder… asks for its window, and nothing else (TASK-M6-28).
    let mut out = Out::default();
    activate(mv::BUILDER, &snapshot, &mut Scratch::default(), &mut out);
    assert_eq!(
        out,
        Out {
            windows: vec![engine::contract::view_ui::Window::ChartBuilder],
            ..Default::default()
        }
    );
    rejects("the preset left as it was", || {
        let mut out = Out::default();
        activate(mv::PRESET, &snapshot, &mut Scratch::default(), &mut out);
        assert_eq!(out.edits, vec![basis_edit((MOCK_Q1, MOCK_Q2))]);
    });
}

// --- the app, by keys, drags and typing --------------------------------------------------------------------------------

fn keys(h: &mut Headless, app: &mut App<MockSide>, keys: &[Key]) {
    for key in keys {
        press(h, app, *key, NONE);
    }
}

/// Tab, Tab, Enter, ↓, ↓, Enter, Enter: Slice centre's first slider, in interaction mode (R-409).
fn to_first_slider(h: &mut Headless, app: &mut App<MockSide>) {
    keys(
        h,
        app,
        &[
            Key::Tab,
            Key::Tab,
            Key::Enter,
            Key::ArrowDown,
            Key::ArrowDown,
            Key::Enter,
            Key::Enter,
        ],
    );
    assert_eq!(focus(app), [MANIFOLD_VIEW, SLICE_CENTRE, SLIDERS[0]]);
    assert_eq!(app.view.focus.mode, KeyMode::Interaction);
}

fn place(app: &App<MockSide>, id: &str) -> egui::Rect {
    app.keyboard
        .place_of(id)
        .unwrap_or_else(|| panic!("{id} placed"))
        .rect
}

/// A primary drag from `from` by `delta`, one frame a step.
fn drag(h: &mut Headless, app: &mut App<MockSide>, from: egui::Pos2, delta: egui::Vec2) {
    let to = from + delta;
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: NONE,
    };
    for events in [
        vec![Event::PointerMoved(from)],
        vec![button(from, true)],
        vec![Event::PointerMoved(from + delta / 2.0)],
        vec![Event::PointerMoved(to)],
        vec![button(to, false)],
        Vec::new(),
    ] {
        let _ = h.frame(app, events);
    }
}

#[test]
fn mock_manifold_view_the_arrows_on_a_slider_emit_a_setfield_on_z0() {
    let mut app = mock_app();
    let mut h = headless();
    to_first_slider(&mut h, &mut app);
    let before = app.snapshot().clone();
    press(&mut h, &mut app, Key::ArrowUp, NONE);
    let _ = h.frame(&mut app, Vec::new());
    let after = app.snapshot().clone();
    let mut want = before.sim.plane.z0;
    want[0] += 0.02;
    assert!(
        close(&after.sim.plane.z0, &want, 1e-12),
        "{:?}",
        after.sim.plane.z0
    );
    assert_eq!(
        after.history.undo_depth,
        before.history.undo_depth + 1,
        "one SetField"
    );
    rejects("the slider before the key", || {
        assert!(close(&before.sim.plane.z0, &want, 1e-12))
    });
}

#[test]
fn mock_manifold_view_a_drag_on_a_slider_emits_setfields_on_z0_or_the_basis() {
    for (id, on_z0) in [
        (SLIDERS[0], true),
        (SLIDERS[7], true),
        (TAU1, false),
        (GAMMA, false),
        (ZOOM, false),
    ] {
        let mut app = mock_app();
        let mut h = headless();
        let _ = h.frame(&mut app, Vec::new());
        let before = app.snapshot().clone();
        let rect = place(&app, id);
        // On the slider's rail, a third of the way along, dragged right.
        let from = egui::pos2(rect.min.x + rect.width() * 0.2, rect.center().y);
        drag(&mut h, &mut app, from, egui::vec2(30.0, 0.0));
        let after = app.snapshot().clone();
        assert!(
            after.history.undo_depth > before.history.undo_depth,
            "{id}: SetFields"
        );
        let (b, a) = (&before.sim.plane, &after.sim.plane);
        if on_z0 {
            assert_ne!(a.z0, b.z0, "{id} moves z₀");
            assert_eq!((a.q1, a.q2), (b.q1, b.q2), "{id} leaves the basis");
        } else {
            assert_ne!((a.q1, a.q2), (b.q1, b.q2), "{id} moves the basis");
            assert_eq!(a.z0, b.z0, "{id} leaves z₀");
        }
        assert_eq!(after.sim.lock, before.sim.lock, "{id} leaves the lock");
    }
    // Control: a drag on the panel's title moves nothing.
    let mut app = mock_app();
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    let before = app.snapshot().history.undo_depth;
    let title = place(&app, MANIFOLD_VIEW).min + egui::vec2(20.0, 14.0);
    drag(&mut h, &mut app, title, egui::vec2(30.0, 0.0));
    let after = app.snapshot().history.undo_depth;
    rejects("a drag on the title", || assert!(after > before));
}

#[test]
fn mock_manifold_view_a_typed_value_emits_a_setfield_on_z0() {
    let mut app = mock_app();
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    // Slice centre's z_β number box, at the right of its row.
    let row = place(&app, SLIDERS[1]);
    let field = egui::pos2(row.max.x - mv::centre::VALUE_W / 2.0, row.center().y);
    for events in crate::capture::click(field) {
        let _ = h.frame(&mut app, events);
    }
    let select_all = Event::Key {
        key: Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    };
    for events in [
        vec![select_all],
        vec![Event::Text("0.5".to_owned())],
        crate::capture::key(Key::Enter, NONE)[0].clone(),
        crate::capture::key(Key::Enter, NONE)[1].clone(),
        Vec::new(),
        Vec::new(),
    ] {
        let _ = h.frame(&mut app, events);
    }
    let z0 = app.snapshot().sim.plane.z0;
    assert!((z0[1] - 0.5).abs() < 1e-12, "z_β typed: {z0:?}");
    let mut rest = z0;
    rest[1] = MOCK_Z0[1];
    assert_eq!(rest, MOCK_Z0, "the other values kept");
    rejects("the value before typing", || {
        assert!((MOCK_Z0[1] - 0.5).abs() < 1e-12)
    });
}

// --- the lock: re-based sliders and excursions --------------------------------------------------------------------------

#[test]
fn mock_manifold_view_locked_sliders_read_anchor_plus_offset_and_move_as_an_excursion() {
    let mut app = mock_app();
    let mut h = headless();
    let free = frame_texts(&mut h, &mut app);
    let anchor = MOCK_Z0;
    app.set_field(lock_edit(Lock {
        locked: true,
        z_locked: anchor,
    }));
    let texts = frame_texts(&mut h, &mut app);
    let zero = offset_text(0.0, 0.0);
    assert_eq!(zero, "+ 0.000");
    // Slice centre's eight sliders read anchor + 0.
    let offsets = texts.iter().filter(|t| **t == zero).count();
    assert_eq!(offsets, 8, "{texts:?}");
    rejects("the sliders while free", || {
        assert_eq!(free.iter().filter(|t| **t == zero).count(), 8)
    });
    to_first_slider(&mut h, &mut app);
    let depth = app.snapshot().history.undo_depth;
    press(&mut h, &mut app, Key::ArrowUp, NONE);
    let texts = frame_texts(&mut h, &mut app);
    let snapshot = app.snapshot().clone();
    assert!(
        (snapshot.sim.plane.z0[0] - (anchor[0] + 0.02)).abs() < 1e-12,
        "z₀ moved off the anchor"
    );
    assert_eq!(
        snapshot.sim.lock,
        Lock {
            locked: true,
            z_locked: anchor
        },
        "the anchor kept: an excursion"
    );
    assert_eq!(snapshot.history.undo_depth, depth + 1, "one SetField");
    let moved = offset_text(snapshot.sim.plane.z0[0], anchor[0]);
    assert_eq!(moved, "+ 0.020");
    assert!(
        texts.contains(&moved),
        "the slider reads anchor + 0.020: {texts:?}"
    );
    rejects("the slider read against zero", || {
        assert!(texts.contains(&offset_text(snapshot.sim.plane.z0[0], 0.0)));
    });
}

#[test]
fn mock_manifold_view_slider_spans_and_offsets() {
    assert_eq!(span(None), (-1.0, 1.0), "free: [−1, 1]");
    assert_eq!(span(Some(0.25)), (-0.75, 1.25), "locked: the anchor ± 1");
    assert_eq!(offset_text(0.3, 0.25), "+ 0.050");
    assert_eq!(offset_text(0.2, 0.25), "− 0.050", "a true minus");
    assert_eq!(offset_text(0.25, 0.25), "+ 0.000", "no offset reads plus");
    rejects("a span centred on zero while locked", || {
        assert_eq!(span(Some(0.25)), (-1.0, 1.0))
    });
}

// --- the precision warning: the events, not a depth (R-54) ----------------------------------------------------------

/// The mock's app with its basis set to zoom `octaves`, and the texts of its next frame.
fn at_zoom(octaves: f64) -> (Snapshot, Vec<String>) {
    let mut app = mock_app();
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    let k = (-octaves).exp2();
    app.set_field(basis_edit((MOCK_Q1.map(|v| v * k), MOCK_Q2.map(|v| v * k))));
    let texts = frame_texts(&mut h, &mut app);
    (app.snapshot().clone(), texts)
}

#[test]
fn mock_manifold_view_the_precision_warning_follows_the_events() {
    let (calm, texts) = at_zoom(19.5);
    assert_eq!(
        calm.precision,
        Precision {
            decode_switchover: false,
            at_f32_floor: false
        }
    );
    assert!(
        texts.iter().any(|t| t == NO_WARNING),
        "no event, no warning"
    );
    let (switched, texts) = at_zoom(20.5);
    assert_eq!(
        switched.precision,
        Precision {
            decode_switchover: true,
            at_f32_floor: false
        }
    );
    let want = format!("f64 · {} digits left · linearise decode", digits_left(20.5));
    assert!(texts.contains(&want), "{want:?} in {texts:?}");
    let (floor, texts) = at_zoom(23.5);
    assert_eq!(
        floor.precision,
        Precision {
            decode_switchover: true,
            at_f32_floor: true
        }
    );
    let want = format!(
        "f64 · {} digits left · linearise decode · at the f32 floor",
        digits_left(23.5)
    );
    assert!(texts.contains(&want), "{want:?} in {texts:?}");
    rejects("the warning without the event", || {
        let (_, texts) = at_zoom(19.5);
        assert!(!texts.iter().any(|t| t == NO_WARNING));
    });
}

#[test]
fn mock_manifold_view_depth_and_warning_texts() {
    assert_eq!(superscript(0), "⁰");
    assert_eq!(superscript(-12), "⁻¹²");
    assert_eq!(superscript(305), "³⁰⁵");
    assert_eq!(depth_text(0.0), format!("2⁰ · quad level {QUAD_LEVEL}"));
    assert_eq!(depth_text(3.99), "2⁻³ · quad level —");
    assert_eq!(depth_text(4.0), "2⁻⁴ · quad level —");
    assert_eq!(depth_text(-1.5), "2² · quad level —");
    // 53 log₁₀ 2 ≈ 15.95 digits.
    assert_eq!(digits_left(0.0), 15);
    assert_eq!(digits_left(-5.0), 15, "zoomed out, no digits are spent");
    assert_eq!(digits_left(20.0), 9);
    assert_eq!(digits_left(53.0), 0);
    assert_eq!(digits_left(80.0), 0, "never below zero");
    let none = Precision {
        decode_switchover: false,
        at_f32_floor: false,
    };
    assert_eq!(
        warning(&none, 30.0),
        None,
        "no event, no warning, however deep"
    );
    let floor = Precision {
        decode_switchover: false,
        at_f32_floor: true,
    };
    assert_eq!(warning(&floor, 0.0).as_deref(), Some("at the f32 floor"));
    rejects("a warning from the depth alone", || {
        assert!(warning(&none, 30.0).is_some())
    });
}

// --- the chart's maths ------------------------------------------------------------------------------------------------

#[test]
fn mock_manifold_view_a_view_round_trips_its_basis() {
    for (p, &(a, b)) in PRESETS.iter().enumerate() {
        for (scale, tau1, tau2, gamma) in [
            (1.0, 0.0, 0.0, 0.0),
            (0.25, 0.3, -0.2, 0.7),
            (2.0f64.powi(-30), -1.2, 0.9, -2.8),
            (3.0, 0.0, 0.5, 1.4),
            (0.5, 0.4, 0.0, -1.0),
        ] {
            let d = slice_axis(a, b);
            let view = View {
                preset: Some(p),
                a,
                b,
                d,
                x: d,
                y: d,
                scale,
                tau1,
                tau2,
                gamma,
                map: engine::contract::sim_config::TiltMap::Lean,
            };
            let (q1, q2) = view.basis();
            let back = View::framed(
                &Plane {
                    z0: MOCK_Z0,
                    q1,
                    q2,
                },
                Some(&view.frame()),
            );
            assert_eq!(
                (back.preset, back.a, back.b, back.d),
                (Some(p), a, b, view.d),
                "{view:?}"
            );
            for (x, y, what) in [
                (back.scale / scale, 1.0, "scale"),
                (back.tau1, tau1, "τ₁"),
                (back.tau2, tau2, "τ₂"),
                (back.gamma, gamma, "γ"),
            ] {
                assert!((x - y).abs() < 1e-9, "{what}: {x} for {y}, {view:?}");
            }
            assert!((back.zoom() + scale.log2()).abs() < 1e-9);
        }
    }
    let view = View::of(&Plane {
        z0: MOCK_Z0,
        q1: MOCK_Q1,
        q2: MOCK_Q2,
    });
    assert_eq!(view.name(), "z_α × z_β");
    assert_eq!(view.with_zoom(2.0).scale, 0.25);
    rejects("a view that lost its rotation", || {
        let view = View {
            preset: Some(0),
            a: 0,
            b: 1,
            d: SLICE_AXIS,
            x: SLICE_AXIS,
            y: SLICE_AXIS,
            scale: 1.0,
            tau1: 0.0,
            tau2: 0.0,
            gamma: 0.5,
            map: engine::contract::sim_config::TiltMap::Lean,
        };
        let (q1, q2) = view.basis();
        assert_eq!(
            View::of(&Plane {
                z0: MOCK_Z0,
                q1,
                q2
            })
            .gamma,
            0.0
        );
    });
}

#[test]
fn mock_manifold_view_the_frame_of_an_edited_basis() {
    // Leaning on z_q1 and z_μ2, outside every preset: read in its dominant axes' frame.
    let q1 = [0.1, 0.0, 0.0, -0.9, 0.0, 0.0, 0.2, 0.0];
    let q2 = [0.0, 0.3, 0.0, 0.0, 0.0, 0.0, 0.0, 0.8];
    let view = View::of(&Plane {
        z0: MOCK_Z0,
        q1,
        q2,
    });
    assert_eq!(
        (view.preset, view.a, view.b, view.d),
        (None, 3, 7, SLICE_AXIS)
    );
    // q₂ leaning on q₁'s axis most: its next axis names it.
    let q2 = [0.0, 0.0, 0.0, 0.95, 0.0, 0.0, 0.0, 0.5];
    let view = View::of(&Plane {
        z0: MOCK_Z0,
        q1,
        q2,
    });
    assert_eq!((view.a, view.b), (3, 7));
    assert_eq!(slice_axis(0, 1), SLICE_AXIS);
    assert_eq!(
        slice_axis(SLICE_AXIS, 1),
        0,
        "the slice axis shown: the first axis neither shows"
    );
    assert_eq!(slice_axis(0, SLICE_AXIS), 1);
    assert_eq!(slice_axis(1, SLICE_AXIS), 0);
    assert_eq!(
        dominant(&[0.0, -0.5, 0.5, 0.2, 0.0, 0.0, 0.0, 0.0]),
        1,
        "the first of equals"
    );
    assert_eq!(dominant(&[0.0; 8]), 0);
    assert_eq!(dominant(&axis(7, -0.1)), 7, "by size, not sign");
    rejects("the first preset's frame", || {
        assert_eq!(view.preset, Some(0))
    });
}

#[test]
fn mock_manifold_view_chart_points_and_coordinates() {
    let plane = Plane {
        z0: MOCK_Z0,
        q1: [0.5, 0.0, 0.0, 0.0, 0.0, 0.2, 0.0, 0.0],
        q2: [0.1, 0.25, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    };
    for (s, t) in [(0.0, 0.0), (1.0, 1.0), (0.35, 0.6), (0.5, 0.5), (-0.2, 1.4)] {
        let z = point(&plane, s, t);
        let (s2, t2) = chart_coords(&plane, &z).expect("a sound basis");
        assert!(
            (s - s2).abs() < 1e-12 && (t - t2).abs() < 1e-12,
            "({s}, {t}) came back ({s2}, {t2})"
        );
    }
    assert!(
        close(&point(&plane, 0.5, 0.5), &plane.z0, 1e-15),
        "the centre is z₀"
    );
    assert!(
        close(
            &point(&plane, 1.0, 0.5),
            &add(&plane.z0, 1.0, &plane.q1),
            1e-15
        ),
        "s = 1 is z₀ + q₁"
    );
    assert!(
        close(
            &point(&plane, 0.5, 0.0),
            &add(&plane.z0, -1.0, &plane.q2),
            1e-15
        ),
        "t = 0 is z₀ − q₂"
    );
    // In-plane coordinates along the unit directions.
    let square = Plane {
        z0: [0.0; 8],
        q1: axis(0, 2.0),
        q2: axis(1, 0.5),
    };
    assert_eq!(
        in_plane(&square, &[0.3, -0.4, 9.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
        Some((0.3, -0.4))
    );
    let skew = Plane {
        z0: [0.0; 8],
        q1: axis(0, 1.0),
        q2: [0.6, 0.8, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    };
    let (u, v) = in_plane(&skew, &add(&axis(0, 0.5), 2.0, &skew.q2)).expect("a sound basis");
    assert!(
        (u - 0.5).abs() < 1e-12 && (v - 2.0).abs() < 1e-12,
        "({u}, {v})"
    );
    // Degenerate bases have none.
    let flat = Plane {
        z0: [0.0; 8],
        q1: axis(0, 1.0),
        q2: axis(0, 2.0),
    };
    assert_eq!(in_plane(&flat, &MOCK_Z0), None);
    assert_eq!(chart_coords(&flat, &MOCK_Z0), None);
    let zero = Plane {
        z0: [0.0; 8],
        q1: [0.0; 8],
        q2: axis(1, 1.0),
    };
    assert_eq!(in_plane(&zero, &MOCK_Z0), None);
    assert_eq!(chart_coords(&zero, &MOCK_Z0), None);
    let zero2 = Plane {
        z0: [0.0; 8],
        q1: axis(1, 1.0),
        q2: [0.0; 8],
    };
    assert_eq!(in_plane(&zero2, &MOCK_Z0), None);
    // A deep but sound basis keeps its coordinates.
    let deep = Plane {
        z0: [0.0; 8],
        q1: axis(0, 1e-15),
        q2: axis(1, 1e-15),
    };
    let (s, t) = chart_coords(&deep, &point(&deep, 0.25, 0.75)).expect("deep is not degenerate");
    assert!(
        (s - 0.25).abs() < 1e-12 && (t - 0.75).abs() < 1e-12,
        "({s}, {t})"
    );
    assert!(in_plane(&deep, &MOCK_Z0).is_some());
    rejects("the point at t = 1 for t = 0", || {
        assert!(close(
            &point(&plane, 0.5, 1.0),
            &add(&plane.z0, -1.0, &plane.q2),
            1e-15
        ));
    });
}

#[test]
fn mock_manifold_view_navigation_edits() {
    let plane = Plane {
        z0: MOCK_Z0,
        q1: MOCK_Q1,
        q2: MOCK_Q2,
    };
    // A drag right by a tenth of the figure moves the view left by a tenth: z₀ − 0.2 q₁; down, up: z₀ + 0.2 q₂.
    let edit = pan(&plane, egui::vec2(10.0, 0.0), egui::vec2(100.0, 50.0));
    assert_eq!(edit, z0_edit(add(&plane.z0, -0.2, &plane.q1)));
    let edit = pan(&plane, egui::vec2(0.0, 5.0), egui::vec2(100.0, 50.0));
    assert_eq!(edit, z0_edit(add(&plane.z0, 0.2, &plane.q2)));
    // An octave in halves the basis; out doubles it.
    assert_eq!(
        zoom_by(&plane, 1.0),
        basis_edit((MOCK_Q1.map(|v| v / 2.0), MOCK_Q2.map(|v| v / 2.0)))
    );
    assert_eq!(
        zoom_by(&plane, -1.0),
        basis_edit((MOCK_Q1.map(|v| v * 2.0), MOCK_Q2.map(|v| v * 2.0)))
    );
    assert_eq!(magnification(0.0), "× 1.00");
    assert_eq!(magnification(3.0), "× 8.00");
    // Far out the reading is scientific, not "× 0.00", and what it prints parses back to the zoom.
    let far = magnification(-20.0);
    assert_eq!(far, "× 9.54e-7");
    assert!(
        (parse_magnification(&far).expect("a magnification") + 20.0).abs() < 1e-3,
        "{far}"
    );
    rejects("two decimals far out", || assert_eq!(far, "× 0.00"));
    // The figure's coordinates: t Y-up.
    let figure = egui::Rect::from_min_size(egui::pos2(100.0, 50.0), egui::vec2(200.0, 100.0));
    assert_eq!(
        figure_coords(figure, egui::pos2(100.0, 150.0)),
        (0.0, 0.0),
        "bottom left"
    );
    assert_eq!(
        figure_coords(figure, egui::pos2(300.0, 50.0)),
        (1.0, 1.0),
        "top right"
    );
    assert_eq!(
        figure_coords(figure, egui::pos2(150.0, 125.0)),
        (0.25, 0.25)
    );
    // The wheel: a notch is an eighth of an octave, a point a sixty-fourth, a page one.
    let wheel = |unit, y: f32| Event::MouseWheel {
        unit,
        delta: egui::vec2(3.0, y),
        phase: egui::TouchPhase::Move,
        modifiers: NONE,
    };
    assert_eq!(
        wheel_octaves(&[wheel(egui::MouseWheelUnit::Line, 2.0)]),
        0.25
    );
    assert_eq!(
        wheel_octaves(&[wheel(egui::MouseWheelUnit::Point, 32.0)]),
        0.5
    );
    assert_eq!(
        wheel_octaves(&[wheel(egui::MouseWheelUnit::Page, -1.0)]),
        -1.0
    );
    let events = [
        wheel(egui::MouseWheelUnit::Line, 8.0),
        Event::PointerMoved(egui::pos2(1.0, 1.0)),
        wheel(egui::MouseWheelUnit::Line, 8.0),
    ];
    assert_eq!(wheel_octaves(&events), 2.0, "summed, other events ignored");
    rejects("a pan against the drag", || {
        assert_eq!(
            pan(&plane, egui::vec2(10.0, 0.0), egui::vec2(100.0, 50.0)),
            z0_edit(add(&plane.z0, 0.2, &plane.q1))
        );
    });
}

#[test]
fn mock_manifold_view_angles_turn_within_their_spans() {
    let mut angles = Angles {
        tau1: 89.5,
        tau2: -89.5,
        gamma: 179.0,
    };
    angles.turn(TAU1, 1.0, TiltMap::Lean);
    angles.turn(mv::TAU2, -1.0, TiltMap::Lean);
    angles.turn(GAMMA, 2.0, TiltMap::Lean);
    assert_eq!(
        angles,
        Angles {
            tau1: LEAN_RANGE.1,
            tau2: LEAN_RANGE.0,
            gamma: ROTATION_RANGE.1
        }
    );
    angles.turn(GAMMA, -400.0, TiltMap::Lean);
    assert_eq!(angles.gamma, ROTATION_RANGE.0);
    angles.turn(TAU1, -10.0, TiltMap::Lean);
    assert_eq!(angles.tau1, 80.0, "τ₁ only");
    assert_eq!(
        (angles.tau2, angles.gamma),
        (LEAN_RANGE.0, ROTATION_RANGE.0)
    );
    assert_eq!(
        Angles {
            tau1: 23.44,
            tau2: 0.0,
            gamma: 30.3
        }
        .readout(),
        "τ₁ 23.4° · τ₂ 0.0° · γ 30.3°"
    );
    let view = View {
        preset: Some(0),
        a: 0,
        b: 1,
        d: SLICE_AXIS,
        x: SLICE_AXIS,
        y: SLICE_AXIS,
        scale: 1.0,
        tau1: 0.0,
        tau2: 0.0,
        gamma: 0.0,
        map: engine::contract::sim_config::TiltMap::Lean,
    };
    let turned = Angles {
        tau1: 90.0,
        tau2: -45.0,
        gamma: 180.0,
    }
    .apply(view);
    assert_eq!(
        (turned.tau1, turned.tau2, turned.gamma),
        (
            std::f64::consts::FRAC_PI_2,
            -std::f64::consts::FRAC_PI_4,
            std::f64::consts::PI
        )
    );
    rejects("a tilt past its span", || {
        let mut a = Angles {
            tau1: 89.5,
            tau2: 0.0,
            gamma: 0.0,
        };
        a.turn(TAU1, 1.0, TiltMap::Lean);
        assert_eq!(a.tau1, 90.5);
    });
}

// --- the panel's layout: rows, fields and their places ---------------------------------------------------------------

use super::support::{nodes, shapes, Node};

fn click_at(h: &mut Headless, app: &mut App<MockSide>, at: egui::Pos2) {
    for events in crate::capture::click(at) {
        let _ = h.frame(app, events);
    }
}
use eframe::egui::accesskit::Role;

/// The panel, its body and its row height, at the capture's size.
pub(super) fn panel_geometry(h: &Headless) -> (egui::Rect, egui::Rect, f32, [egui::Rect; 4]) {
    let panel =
        crate::layout::Layout::new(h.screen(), crate::capture::PIXELS_PER_POINT).manifold_view;
    (
        panel,
        panel.shrink(mv::MARGIN),
        mv::row_height(panel),
        mv::sections(panel),
    )
}

pub(super) fn in_rect(nodes: &[Node], rect: egui::Rect, role: Role) -> Vec<Node> {
    let mut found: Vec<Node> = nodes
        .iter()
        .filter(|n| n.role == role && rect.contains(n.rect.center()))
        .cloned()
        .collect();
    found.sort_by(|a, b| {
        (a.rect.min.y, a.rect.min.x)
            .partial_cmp(&(b.rect.min.y, b.rect.min.x))
            .unwrap()
    });
    found
}

/// Asserts that every slider row in `section` (rows `rows`) holds its slider then its field, side by side, filling the
/// body to its right edge, each within its row; `offset` adds the locked offset after the field.
fn check_slider_rows(
    all: &[Node],
    section: egui::Rect,
    h: f32,
    rows: std::ops::Range<usize>,
    body: egui::Rect,
    offset: bool,
) {
    for i in rows {
        let line = mv::row(section, h, i);
        let sliders = in_rect(all, line, Role::Slider);
        let fields = in_rect(all, line, Role::SpinButton);
        assert_eq!(
            (sliders.len(), fields.len()),
            (1, 1),
            "row {i} at {line:?}: one slider, one field"
        );
        let (s, f) = (&sliders[0].rect, &fields[0].rect);
        assert!(
            s.max.x <= f.min.x && f.min.x - s.max.x <= 16.0,
            "row {i}: the field follows the slider: {s:?} {f:?}"
        );
        assert!(
            s.width() > 120.0,
            "row {i}: the slider takes the row: {s:?}"
        );
        let end = if offset {
            f.max.x + 8.0 + crate::explore::manifold_view::centre::OFFSET_W
        } else {
            f.max.x
        };
        assert!(
            (end - body.max.x).abs() <= 1.0,
            "row {i}: the row ends at the body's edge: {f:?}, {body:?}"
        );
        for r in [s, f] {
            assert!(
                r.min.y >= line.min.y - 0.5 && r.max.y <= line.max.y + 0.5,
                "row {i}: {r:?} in {line:?}"
            );
            assert!(
                r.height() >= h - 6.0,
                "row {i}: {r:?} fills its row's height {h}"
            );
        }
    }
}

#[test]
fn mock_manifold_view_slider_rows_fill_the_panel() {
    let mut app = mock_app();
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    let (_, body, rh, [_, _, centre, tilt]) = panel_geometry(&h);
    let all = nodes(&mut h, &mut app);
    check_slider_rows(&all, centre, rh, 1..9, body, false);
    // Tilt: τ₁, τ₂ and γ in rows 1, 3 and 5, each target's dropdown under its angle.
    for i in [1, 3, 5] {
        check_slider_rows(&all, tilt, rh, i..i + 1, body, false);
    }
    // Locked, the offset follows each field, inside the body.
    app.set_field(lock_edit(Lock {
        locked: true,
        z_locked: MOCK_Z0,
    }));
    let _ = h.frame(&mut app, Vec::new());
    let locked = nodes(&mut h, &mut app);
    check_slider_rows(&locked, centre, rh, 1..9, body, true);
    for i in [1, 3, 5] {
        check_slider_rows(&locked, tilt, rh, i..i + 1, body, false);
    }
    let offsets: Vec<&Node> = locked.iter().filter(|n| n.text == "+ 0.000").collect();
    assert_eq!(offsets.len(), 8, "one per Slice centre slider");
    for o in offsets {
        assert!(
            o.rect.max.x <= body.max.x + 0.5,
            "the offset inside the body: {:?}",
            o.rect
        );
    }
    rejects("the Chart section, which has no sliders", || {
        let (_, _, rh, [chart, ..]) = panel_geometry(&h);
        check_slider_rows(&all, chart, rh, 1..2, body, false);
    });
}

/// The six-decimal reading a number box gives a value by default, which the value field showed before it was fitted.
fn six_decimals(value: f64) -> String {
    egui::emath::format_with_decimals_in_range(value, mv::centre::DECIMALS)
}

#[test]
fn mock_manifold_view_a_value_field_reads_no_wider_than_it_holds() {
    use crate::explore::manifold_view::centre::value_text;
    // A field of seven characters, as the slider rows' holds of its font's digits.
    let fits = |text: &str| text.chars().count() <= 7;
    // What fits is read as before: three decimals at least, six at most.
    for (value, text) in [
        (0.410, "0.410"),
        (0.0, "0.000"),
        (-0.227, "-0.227"),
        (0.0625, "0.0625"),
        (0.123456, "0.12346"),
        (MOCK_Z0[1], "0.31758"),
        (-MOCK_Z0[1], "-0.3176"),
        (-12.345678, "-12.346"),
        (-1234.5678, "-1234.6"),
        (123456.789, "123457"),
        (-123456.789, "-123457"),
        (1e15, "1.00e15"),
        (-1e15, "-1.0e15"),
        (1.5e-7, "0.000"),
        (-1.7976931348623157e308, "-2e308"),
    ] {
        assert_eq!(value_text(value, fits), text, "{value}");
    }
    // Any value: finite or not, of any size and sign.
    let mut values = vec![
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::MAX,
        f64::MIN,
    ];
    for e in -320..=308 {
        for m in [1.0, -1.0, 3.175_769_375_570_134, -9.999_999_999_999_999] {
            values.push(m * 10f64.powi(e));
        }
    }
    for value in &values {
        let text = value_text(*value, fits);
        assert!(fits(&text), "{value}: {text}");
    }
    rejects("the six decimals of a value of more digits", || {
        assert!(fits(&six_decimals(MOCK_Z0[1])))
    });
    rejects("the three decimals of a large value", || {
        assert!(fits(&six_decimals(-123456.789)))
    });
}

#[test]
fn mock_manifold_view_slider_rows_fill_the_panel_at_any_value() {
    // Values of more digits than a field holds, none of them rounded on its way to the row: the base point's,
    // a negative, a large and a small one. Each row still ends at the body's edge, free and locked.
    let points: [Latent; 4] = [
        MOCK_Z0.map(|v| -v - 0.123_456_789),
        [
            -0.317_576_937_557,
            12.345_678_912,
            -98_765.432_123,
            123_456.789_012,
            1.5e-7,
            -2.5e-12,
            1e15,
            -3.3e9,
        ],
        [std::f64::consts::PI; 8],
        [-1e-3 / 3.0; 8],
    ];
    for z0 in points {
        let mut app = mock_app();
        let mut h = headless();
        let _ = h.frame(&mut app, Vec::new());
        let (_, body, rh, [_, _, centre, _]) = panel_geometry(&h);
        app.set_field(z0_edit(z0));
        let _ = h.frame(&mut app, Vec::new());
        assert_eq!(app.snapshot().sim.plane.z0, z0);
        let all = nodes(&mut h, &mut app);
        check_slider_rows(&all, centre, rh, 1..9, body, false);
        // Each field reads its value, in the digits that fit.
        for (i, value) in z0.iter().enumerate() {
            let field = &in_rect(&all, mv::row(centre, rh, 1 + i), Role::SpinButton)[0];
            assert_eq!(field.value, Some(*value), "row {i}");
            assert!(
                field.rect.width() <= mv::centre::VALUE_W + 0.5,
                "row {i}: {} in {:?}",
                field.text,
                field.rect
            );
        }
        app.set_field(lock_edit(Lock {
            locked: true,
            z_locked: z0,
        }));
        let _ = h.frame(&mut app, Vec::new());
        let locked = nodes(&mut h, &mut app);
        check_slider_rows(&locked, centre, rh, 1..9, body, true);
        // Control: the z_β field as wide as its six decimals made it, 4.5 points past the body's edge.
        let mut wide = all.clone();
        let z_beta = mv::row(centre, rh, 2);
        for n in &mut wide {
            if n.role == Role::SpinButton && z_beta.contains(n.rect.center()) {
                n.rect.max.x += 4.5;
            }
        }
        rejects("a field grown to its text", || {
            check_slider_rows(&wide, centre, rh, 1..9, body, false)
        });
    }
}

#[test]
fn mock_manifold_view_a_value_field_left_untyped_keeps_its_value() {
    // The z_β field shows fewer digits than its value has. Clicked into and left, by Enter or by Tab, nothing typed, it
    // writes back what it showed: that reads as the value it was shown for, bit for bit, and nothing is edited.
    for leave in [Key::Enter, Key::Tab] {
        let mut app = mock_app();
        let mut h = headless();
        let _ = h.frame(&mut app, Vec::new());
        let (_, _, rh, [_, _, centre, _]) = panel_geometry(&h);
        let all = nodes(&mut h, &mut app);
        let field = in_rect(&all, mv::row(centre, rh, 2), Role::SpinButton)[0].clone();
        let depth = app.snapshot().history.undo_depth;
        click_at(&mut h, &mut app, field.rect.center());
        for events in crate::capture::key(leave, NONE) {
            let _ = h.frame(&mut app, events);
        }
        let _ = h.frame(&mut app, Vec::new());
        let _ = h.frame(&mut app, Vec::new());
        assert_eq!(app.snapshot().sim.plane.z0, MOCK_Z0, "left by {leave:?}");
        assert_eq!(app.snapshot().history.undo_depth, depth, "no edit");
        // Control: the shown text read as a number is another value, the one a field without this would write.
        rejects("the field's text read back as its value", || {
            assert_eq!(field.text.parse::<f64>().ok(), Some(MOCK_Z0[1]))
        });
    }
    // A typed value is still read as typed: the text shown, with a digit added.
    let mut app = mock_app();
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    let (_, _, rh, [_, _, centre, _]) = panel_geometry(&h);
    let all = nodes(&mut h, &mut app);
    let field = in_rect(&all, mv::row(centre, rh, 2), Role::SpinButton)[0].clone();
    let typed = format!("{}5", field.text);
    type_at(&mut h, &mut app, field.rect.center(), &typed);
    assert_eq!(
        app.snapshot().sim.plane.z0[1],
        typed.parse::<f64>().expect("a number"),
        "{typed}"
    );
}

#[test]
fn mock_manifold_view_every_control_in_its_row_inside_the_body() {
    let mut app = mock_app();
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    let (panel, body, rh, [chart, navigate, ..]) = panel_geometry(&h);
    let all = nodes(&mut h, &mut app);
    let inside_panel: Vec<&Node> = all
        .iter()
        .filter(|n| panel.contains(n.rect.center()))
        .collect();
    for n in &inside_panel {
        assert!(
            body.expand(1.0).contains_rect(n.rect),
            "{} at {:?} outside the body {body:?}",
            n.text,
            n.rect
        );
    }
    // Navigate: u and v in row 1, the zoom in row 2, and no grid of z₀ boxes below (R-457).
    let fields = |i| in_rect(&all, mv::row(navigate, rh, i), Role::SpinButton);
    assert_eq!(fields(1).len(), 2, "u and v");
    let zoom = in_rect(&all, mv::row(navigate, rh, 2), Role::Slider);
    assert_eq!(zoom.len(), 1, "the zoom");
    assert!(
        zoom[0].rect.width() > 150.0,
        "the zoom slider takes its row: {:?}",
        zoom[0].rect
    );
    for i in 3..7 {
        assert!(fields(i).is_empty(), "no z₀ box in Navigate's row {i}");
    }
    // As tall as egui's controls (18 points), inside a row of up to 22 with its 2-point gap.
    for n in &fields(1) {
        assert!(
            (n.rect.height() - 18.0).abs() < 0.5 && n.rect.height() <= rh - 2.0 + 0.5,
            "{:?} a control's height in its row of {rh}, less 2",
            n.rect
        );
    }
    // Chart: the preset across row 1, the basis rows' edit buttons at the right, the builder in row 4.
    let preset = all
        .iter()
        .find(|n| n.text == "z_α × z_β" && n.rect.min.x < body.max.x)
        .expect("the preset");
    assert!(
        preset.rect.width() > 150.0 && preset.rect.max.x <= body.max.x + 0.5,
        "{:?}",
        preset.rect
    );
    for i in [2, 3] {
        let line = mv::row(chart, rh, i);
        let edit = all
            .iter()
            .find(|n| n.text == "edit…" && line.contains(n.rect.center()))
            .expect("an edit button");
        assert!(
            edit.rect.max.x <= body.max.x + 0.5 && edit.rect.max.x > body.max.x - 30.0,
            "{:?}",
            edit.rect
        );
    }
    let texts: Vec<&str> = all.iter().map(|n| n.text.as_str()).collect();
    for text in [
        "Chart",
        "Navigate",
        "Slice centre",
        "Tilt",
        "1.00·z_α",
        "1.00·z_β",
    ] {
        assert!(texts.contains(&text), "no {text:?}");
    }
    assert!(mv::row(chart, rh, 4).contains(
        all.iter()
            .find(|n| n.text == "Chart builder…")
            .unwrap()
            .rect
            .center()
    ));
    assert_eq!(
        mv::row(navigate, 10.0, 2).min.y,
        navigate.min.y + 20.0,
        "row i starts i rows down"
    );
    rejects("a field outside the body", || {
        let mut far = inside_panel[0].clone();
        far.rect = far.rect.translate(egui::vec2(body.width(), 0.0));
        assert!(body.expand(1.0).contains_rect(far.rect));
    });
}

#[test]
fn mock_manifold_view_the_zoom_slider_reaches_out_past_zero() {
    let mut app = mock_app();
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    app.set_field(basis_edit((
        MOCK_Q1.map(|v| v * 4.0),
        MOCK_Q2.map(|v| v * 4.0),
    )));
    let _ = h.frame(&mut app, Vec::new());
    let (_, _, rh, [_, navigate, ..]) = panel_geometry(&h);
    let all = nodes(&mut h, &mut app);
    let zoom = in_rect(&all, mv::row(navigate, rh, 2), Role::Slider);
    assert_eq!(zoom[0].value, Some(-2.0), "two octaves out reads −2");
    assert!(all.iter().any(|n| n.text == "× 0.25"));
    rejects("a zoom clamped at zero", || {
        assert_eq!(zoom[0].value, Some(0.0))
    });
}

#[test]
fn mock_manifold_view_the_anchor_marks_each_rails_centre() {
    let mut app = mock_app();
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    app.set_field(lock_edit(Lock {
        locked: true,
        z_locked: MOCK_Z0,
    }));
    let _ = h.frame(&mut app, Vec::new());
    let (_, _, rh, [_, _, centre, _]) = panel_geometry(&h);
    let all = nodes(&mut h, &mut app);
    let ticks: Vec<[egui::Pos2; 2]> = shapes(&mut h, &mut app)
        .into_iter()
        .filter_map(|s| match s {
            egui::Shape::LineSegment { points, stroke }
                if stroke.color == crate::explore::lock::GOLD =>
            {
                Some(points)
            }
            _ => None,
        })
        .collect();
    for i in 1..9 {
        let rail = in_rect(&all, mv::row(centre, rh, i), Role::Slider)[0].rect;
        let tick = ticks
            .iter()
            .find(|[a, _]| rail.contains(*a))
            .unwrap_or_else(|| panic!("no anchor mark on row {i}'s rail {rail:?}"));
        assert!(
            (tick[0].x - rail.center().x).abs() < 0.5 && tick[0].x == tick[1].x,
            "at the centre: {tick:?}"
        );
        assert_eq!(
            (tick[0].y, tick[1].y),
            (rail.min.y + 2.0, rail.max.y - 2.0),
            "across the rail: {tick:?}"
        );
    }
    rejects("a free panel's rails", || {
        let mut free = mock_app();
        let mut h = headless();
        let _ = h.frame(&mut free, Vec::new());
        let gold = shapes(&mut h, &mut free).into_iter().any(|s| {
            matches!(s, egui::Shape::LineSegment { stroke, .. } if stroke.color == crate::explore::lock::GOLD)
        });
        assert!(gold);
    });
}

/// Clicks the field at `at`, selects its text and types `text`, then Enter.
pub(super) fn type_at<S: EngineSide>(
    h: &mut Headless,
    app: &mut App<S>,
    at: egui::Pos2,
    text: &str,
) {
    for events in crate::capture::click(at) {
        let _ = h.frame(app, events);
    }
    let select_all = Event::Key {
        key: Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    };
    let [enter_down, enter_up] = crate::capture::key(Key::Enter, NONE);
    for events in [
        vec![select_all],
        vec![Event::Text(text.to_owned())],
        enter_down,
        enter_up,
        Vec::new(),
        Vec::new(),
    ] {
        let _ = h.frame(app, events);
    }
}

#[test]
fn mock_manifold_view_a_typed_angle_sets_that_angle() {
    let mut app = mock_app();
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    // From τ₁ = 10°, typing 25 sets 25°.
    let view = View {
        tau1: 10f64.to_radians(),
        ..View::of(&Plane {
            z0: MOCK_Z0,
            q1: MOCK_Q1,
            q2: MOCK_Q2,
        })
    };
    app.set_field(basis_edit(view.basis()));
    let _ = h.frame(&mut app, Vec::new());
    let (_, _, rh, [_, _, _, slice]) = panel_geometry(&h);
    let all = nodes(&mut h, &mut app);
    for (i, want) in [(1, 10.0), (3, 0.0), (5, 0.0)] {
        let field = &in_rect(&all, mv::row(slice, rh, i), Role::SpinButton)[0];
        assert!(
            (field.value.unwrap() - want).abs() < 1e-6,
            "row {i} reads {:?}",
            field.value
        );
    }
    let field = in_rect(&all, mv::row(slice, rh, 1), Role::SpinButton)[0]
        .rect
        .center();
    type_at(&mut h, &mut app, field, "25");
    let plane = app.snapshot().sim.plane.clone();
    let tau1 = View::of(&plane).tau1.to_degrees();
    assert!((tau1 - 25.0).abs() < 1e-9, "τ₁ typed to 25: {tau1}");
    // γ typed, in its own row.
    let all = nodes(&mut h, &mut app);
    let field = in_rect(&all, mv::row(slice, rh, 5), Role::SpinButton)[0]
        .rect
        .center();
    type_at(&mut h, &mut app, field, "-30");
    let gamma = View::of(&app.snapshot().sim.plane).gamma.to_degrees();
    assert!((gamma + 30.0).abs() < 1e-9, "γ typed to −30: {gamma}");
    rejects("τ₁ turned by the typed value", || {
        assert!((tau1 - 35.0).abs() < 1e-9)
    });
}

#[test]
fn mock_manifold_view_dragging_u_moves_the_centre_along_q1() {
    let mut app = mock_app();
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    // One octave in: the view spans half as much, and u steps half as fast.
    app.set_field(basis_edit((
        MOCK_Q1.map(|v| v / 2.0),
        MOCK_Q2.map(|v| v / 2.0),
    )));
    let _ = h.frame(&mut app, Vec::new());
    let u = place(&app, mv::CENTRE_U).center();
    drag(&mut h, &mut app, u, egui::vec2(40.0, 0.0));
    let z0 = app.snapshot().sim.plane.z0;
    let moved = z0[0] - MOCK_Z0[0];
    // 40 points at σ / 200 a point: 0.1 along the unit direction of q₁.
    assert!((moved - 0.1).abs() < 0.02, "u moved z_α by {moved}");
    assert_eq!(z0[1], MOCK_Z0[1], "v kept");
    rejects("a step four times smaller", || {
        assert!((moved - 0.025).abs() < 0.02)
    });
}

#[test]
fn mock_manifold_view_plus_zooms_only_the_focused_figure() {
    let mut app = mock_app();
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    // The top bar focused: + is not the figure's.
    press(&mut h, &mut app, Key::Tab, NONE);
    press(&mut h, &mut app, Key::Plus, NONE);
    let _ = h.frame(&mut app, Vec::new());
    let q1 = app.snapshot().sim.plane.q1;
    assert_eq!(q1, MOCK_Q1, "no zoom without the figure's focus");
    keys(&mut h, &mut app, &[Key::Tab, Key::Tab]);
    press(&mut h, &mut app, Key::Plus, NONE);
    let _ = h.frame(&mut app, Vec::new());
    let zoomed = app.snapshot().sim.plane.q1;
    assert_ne!(zoomed, MOCK_Q1, "the focused figure zooms");
    rejects("the unfocused +", || assert_ne!(q1, MOCK_Q1));
}

#[test]
fn mock_manifold_view_the_chart_rows() {
    use crate::explore::manifold_view::chart::basis_text;
    assert_eq!(basis_text(&MOCK_Q1), "1.00·z_α");
    assert_eq!(basis_text(&[0.0; 8]), "0");
    assert_eq!(
        basis_text(&[-0.5, 0.0, 0.25, 0.0, 0.0, -0.125, 0.0, 0.0]),
        "−0.50·z_α + 0.25·z_q0 − 0.12·z_q3"
    );
    assert_eq!(
        basis_text(&[0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 2.0]),
        "2.00·z_μ2"
    );
    rejects("a zero component listed", || {
        assert_eq!(basis_text(&MOCK_Q1), "1.00·z_α + 0.00·z_β")
    });
    // The editor opens by its button, and by the keyboard's focus inside it, and its fields edit the basis.
    let mut app = mock_app();
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    let closed = nodes(&mut h, &mut app)
        .iter()
        .filter(|n| n.role == Role::SpinButton)
        .count();
    let button = place(&app, mv::Q1_EDIT).center();
    click_at(&mut h, &mut app, button);
    let open = nodes(&mut h, &mut app);
    let fields = open.iter().filter(|n| n.role == Role::SpinButton).count();
    assert_eq!(fields, closed + 8, "q₁'s eight fields");
    assert!(
        app.manifold.editing[0] && !app.manifold.editing[1],
        "{:?}",
        app.manifold.editing
    );
    // Two rows of four, under the button, in order.
    let mut editor: Vec<&Node> = open
        .iter()
        .filter(|n| {
            n.role == Role::SpinButton
                && n.value.is_some()
                && place(&app, mv::Q1_COMPONENTS[0]).min.y <= n.rect.center().y
        })
        .filter(|n| {
            mv::Q1_COMPONENTS
                .iter()
                .any(|id| place(&app, id).contains(n.rect.center()))
        })
        .collect();
    editor.sort_by(|a, b| {
        (a.rect.min.y, a.rect.min.x)
            .partial_cmp(&(b.rect.min.y, b.rect.min.x))
            .unwrap()
    });
    let values: Vec<f64> = editor.iter().filter_map(|n| n.value).collect();
    assert_eq!(values, MOCK_Q1, "q₁'s components in order");
    assert!(editor[3].rect.min.y < editor[4].rect.min.y, "four to a row");
    assert_eq!(editor[0].rect.min.y, editor[3].rect.min.y);
    type_at(&mut h, &mut app, editor[1].rect.center(), "0.5");
    let q1 = app.snapshot().sim.plane.q1;
    assert_eq!(
        q1,
        [1.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        "z_β of q₁ typed"
    );
    // The button again closes it.
    let button = place(&app, mv::Q1_EDIT).center();
    click_at(&mut h, &mut app, button);
    assert!(!app.manifold.editing[0]);
    let after = nodes(&mut h, &mut app)
        .iter()
        .filter(|n| n.role == Role::SpinButton)
        .count();
    assert_eq!(after, closed);
    // The keyboard inside q₂'s editor opens it.
    let mut app = mock_app();
    let mut h = headless();
    keys(
        &mut h,
        &mut app,
        &[
            Key::Tab,
            Key::Tab,
            Key::Enter,
            Key::Enter,
            Key::Enter,
            Key::ArrowDown,
            Key::ArrowDown,
            Key::Enter,
        ],
    );
    assert_eq!(
        focus(&app),
        [MANIFOLD_VIEW, mv::CHART, mv::Q2_EDIT, mv::Q2_COMPONENTS[0]]
    );
    let n = nodes(&mut h, &mut app)
        .iter()
        .filter(|n| n.role == Role::SpinButton)
        .count();
    assert_eq!(n, closed + 8, "q₂'s editor open while the focus is in it");
    assert!(
        !app.manifold.editing[1],
        "opened by the focus, not the button"
    );
    rejects("the editor closed", || assert_eq!(n, closed));
}

#[test]
fn mock_manifold_view_enter_unlocks_and_opens_the_inspector() {
    let mut locked = mock_snapshot();
    locked.sim.lock = Lock {
        locked: true,
        z_locked: MOCK_Z0,
    };
    let mut out = Out::default();
    activate(mv::UNLOCK, &locked, &mut Scratch::default(), &mut out);
    assert_eq!(
        out.edits,
        vec![lock_edit(Lock {
            locked: false,
            z_locked: [0.0; 8]
        })]
    );
    let mut out = Out::default();
    activate(
        mv::OPEN_INSPECTOR,
        &locked,
        &mut Scratch::default(),
        &mut out,
    );
    assert_eq!(
        out.windows,
        vec![engine::contract::view_ui::Window::Inspector]
    );
    rejects("Enter on unlock doing nothing", || {
        let mut out = Out::default();
        activate("lock_nothing", &locked, &mut Scratch::default(), &mut out);
        assert!(!out.edits.is_empty());
    });
}

#[test]
fn mock_manifold_view_reading_views_at_their_edges() {
    // A preset's frame holds a basis whose stray components are at the floating point's noise, at any scale.
    let mut q1 = MOCK_Q1.map(|v| v * 1e-5);
    q1[3] = 1e-15;
    let q2 = MOCK_Q2.map(|v| v * 1e-5);
    assert_eq!(
        View::of(&Plane {
            z0: MOCK_Z0,
            q1,
            q2
        })
        .preset,
        Some(0)
    );
    let mut stray = q1;
    stray[3] = 1e-9;
    assert_eq!(
        View::of(&Plane {
            z0: MOCK_Z0,
            q1: stray,
            q2
        })
        .preset,
        None
    );
    // τ₁ = 90°: q₁ lies along the depth, and γ reads from the vertical axis.
    let (s, c) = 0.5f64.sin_cos();
    let q1 = [0.0, s, 0.0, 0.0, 0.0, c, 0.0, 0.0];
    let q2 = [0.0, c, 0.0, 0.0, 0.0, -s, 0.0, 0.0];
    let v = View::of(&Plane {
        z0: MOCK_Z0,
        q1,
        q2,
    });
    assert!(
        (v.gamma - 0.5).abs() < 1e-12 && (v.tau1 - std::f64::consts::FRAC_PI_2).abs() < 1e-12,
        "{v:?}"
    );
    // τ₂ = 90°: q₂'s horizontal part reads γ.
    let q1 = [c, 0.0, 0.0, 0.0, 0.0, s, 0.0, 0.0];
    let q2 = [-s, 0.0, 0.0, 0.0, 0.0, c, 0.0, 0.0];
    let v = View::of(&Plane {
        z0: MOCK_Z0,
        q1,
        q2,
    });
    assert!(
        (v.gamma - 0.5).abs() < 1e-12 && (v.tau2 - std::f64::consts::FRAC_PI_2).abs() < 1e-12,
        "{v:?}"
    );
    // A zero angle reads +0, never −0.
    let v = View::of(&Plane {
        z0: MOCK_Z0,
        q1: MOCK_Q1,
        q2: MOCK_Q2,
    });
    assert!(v.gamma.is_sign_positive(), "γ {:?}", v.gamma);
    let mut q1 = MOCK_Q1;
    q1[SLICE_AXIS] = -0.0;
    let mut q2 = MOCK_Q2;
    q2[0] = -0.0;
    let v = View::of(&Plane {
        z0: MOCK_Z0,
        q1,
        q2,
    });
    assert!(v.tau1.is_sign_positive(), "τ₁ {:?}", v.tau1);
    let mut q2 = MOCK_Q2;
    q2[0] = -0.0;
    q2[SLICE_AXIS] = -0.0;
    let v = View::of(&Plane {
        z0: MOCK_Z0,
        q1,
        q2,
    });
    assert!(v.tau2.is_sign_positive(), "τ₂ {:?}", v.tau2);
    rejects("a −0 read as it is", || {
        assert!((-0.0f64).is_sign_positive())
    });
}

#[test]
fn mock_manifold_view_the_stand_in_projects_the_chart() {
    use crate::mock::canvas::{project, HIDDEN_WEIGHTS};
    let v = [0.5, -0.25, 1.0, 2.0, 0.0, 0.0, 0.0, -1.0];
    let hidden = HIDDEN_WEIGHTS[0] + 2.0 * HIDDEN_WEIGHTS[1] - HIDDEN_WEIGHTS[5];
    assert_eq!(project(&v), [0.5, -0.25, hidden as f32, 0.0]);
    rejects("the weights divided", || {
        assert_eq!(project(&v)[2], (1.0 / 0.7 + 2.0 / 0.5 - 1.0 / 0.4) as f32)
    });
}

#[test]
fn mock_manifold_view_a_long_message_stops_short_of_the_footers_right_end() {
    let mut app = mock_app();
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    // A basis edit's message is longer than the footer.
    let view = View {
        tau1: 0.3,
        gamma: 0.7,
        ..View::of(&Plane {
            z0: MOCK_Z0,
            q1: MOCK_Q1,
            q2: MOCK_Q2,
        })
    };
    app.set_field(basis_edit(view.basis()));
    let _ = h.frame(&mut app, Vec::new());
    let all = nodes(&mut h, &mut app);
    let footer = crate::layout::Layout::new(h.screen(), crate::capture::PIXELS_PER_POINT).footer;
    let tag = all
        .iter()
        .find(|n| n.text == crate::explore::footer::MOCK_TAG)
        .expect("the mock tag")
        .rect;
    let message = all
        .iter()
        .find(|n| n.text.starts_with("SetField Plane.q1") && footer.contains(n.rect.center()))
        .expect("the latest message")
        .rect;
    assert!(
        message.max.x <= tag.min.x - 8.0,
        "the message {message:?} stops short of {tag:?}"
    );
    assert!(
        message.max.x >= tag.min.x - 24.0,
        "and uses the room up to it: {message:?}, {tag:?}"
    );
    rejects("a message running under the tag", || {
        assert!(message.max.x > tag.min.x)
    });
}

// --- the pin: locked, every basis edit turns about it (render_gui_spec §G4, §G2) -----------------------------------

/// The mock's state locked at its centre, then moved off the anchor by an excursion of `+0.4 q₁ − 0.2 q₂`: the anchor
/// sits at the chart point `(0.3, 0.6)`, off the centre.
fn after_an_excursion() -> Snapshot {
    let mut snapshot = mock_snapshot();
    snapshot.sim.lock = Lock {
        locked: true,
        z_locked: MOCK_Z0,
    };
    snapshot.sim.plane.z0 = add(&add(&MOCK_Z0, 0.4, &MOCK_Q1), -0.2, &MOCK_Q2);
    snapshot
}

/// The plane `edits` leave, applied in order to `plane`: a tilt, the slice frame's angles with the basis, sets the basis.
fn applied(plane: &Plane, edits: &[SetField]) -> Plane {
    let mut plane = plane.clone();
    for edit in edits {
        match &edit.edit {
            Edit::Sim(SimField::Z0(z0)) => plane.z0 = *z0,
            Edit::Sim(
                SimField::Basis { q1, q2 }
                | SimField::SliceFrame {
                    basis: Some((q1, q2)),
                    ..
                },
            ) => (plane.q1, plane.q2) = (*q1, *q2),
            _ => {}
        }
    }
    plane
}

/// That the anchor keeps its chart point from `before` on `after`: the pin did not move in the chart.
fn holds_the_anchor(before: &Plane, after: &Plane, anchor: &Latent, what: &str) {
    let (s, t) = chart_coords(before, anchor).expect("a chart");
    assert!(
        close(&point(after, s, t), anchor, 1e-12),
        "{what}: the anchor left ({s}, {t})"
    );
}

/// The basis edits of the manifold view and the compass, each made against `snapshot`: the zoom, the compass's tilt,
/// the τ₁, τ₂ and γ sliders, and the next preset.
fn basis_edits(snapshot: &Snapshot) -> Vec<(&'static str, Vec<SetField>)> {
    use crate::keyboard::scopes::StepKind::{Angle, Tilt, ZoomLog2};
    let mut all = Vec::new();
    for (id, kind, direction) in [
        (ZOOM, ZoomLog2, Direction::Up),
        (COMPASS_VIEW, Tilt, Direction::Right),
        (COMPASS_VIEW, Tilt, Direction::Up),
        (TAU1, Angle, Direction::Up),
        (mv::TAU2, Angle, Direction::Up),
        (GAMMA, Angle, Direction::Up),
    ] {
        let a = Adjust {
            scope: id,
            kind,
            times: 4.0,
            direction,
        };
        let mut out = Out::default();
        adjust(&a, snapshot, &mut Scratch::default(), &mut out);
        all.push((id, out.edits));
    }
    let mut out = Out::default();
    activate(mv::PRESET, snapshot, &mut Scratch::default(), &mut out);
    all.push((mv::PRESET, out.edits));
    all
}

#[test]
fn mock_manifold_view_locked_every_basis_edit_turns_about_the_pin() {
    let snapshot = after_an_excursion();
    let (plane, anchor) = (&snapshot.sim.plane, &snapshot.sim.lock.z_locked);
    assert_eq!(
        chart_coords(plane, anchor).map(|(s, t)| ((s * 10.0).round(), (t * 10.0).round())),
        Some((3.0, 6.0))
    );
    for (id, edits) in basis_edits(&snapshot) {
        assert!(
            matches!(edits.as_slice(), [e] if matches!(sim_field(e), SimField::Basis { .. })),
            "{id}: one basis edit, {edits:?}"
        );
        let pinned = mv::about_the_pin(edits.clone(), &snapshot.sim);
        assert!(
            matches!(pinned.as_slice(), [z, b] if matches!(sim_field(z), SimField::Z0(_)) && *b == edits[0]),
            "{id}: the centre moved first, then the basis as it was: {pinned:?}"
        );
        holds_the_anchor(plane, &applied(plane, &pinned), anchor, id);
        rejects("a basis edit turned about z₀", || {
            holds_the_anchor(plane, &applied(plane, &edits), anchor, id)
        });
    }
}

#[test]
fn mock_manifold_view_free_or_at_the_centre_the_basis_edits_pass_as_they_are() {
    // Free: no pin, every edit as it was.
    let mut free = after_an_excursion();
    free.sim.lock.locked = false;
    for (id, edits) in basis_edits(&free) {
        assert_eq!(
            mv::about_the_pin(edits.clone(), &free.sim),
            edits,
            "{id} free"
        );
    }
    // Locked with the anchor at the centre: z₀ is the pivot already, no edit on it.
    let mut centred = after_an_excursion();
    centred.sim.plane.z0 = MOCK_Z0;
    for (id, edits) in basis_edits(&centred) {
        assert_eq!(
            mv::about_the_pin(edits.clone(), &centred.sim),
            edits,
            "{id} at the centre"
        );
    }
    rejects("the pinned edits of the excursion", || {
        let snapshot = after_an_excursion();
        let edits = basis_edits(&snapshot).remove(0).1;
        assert_eq!(mv::about_the_pin(edits.clone(), &snapshot.sim), edits);
    });
}

#[test]
fn mock_manifold_view_the_pin_follows_the_edits_before_it() {
    let centred = {
        let mut s = after_an_excursion();
        s.sim.plane.z0 = MOCK_Z0;
        s
    };
    let excursion = after_an_excursion();
    let zoom = zoom_by(&excursion.sim.plane, 1.0);
    // An excursion and a zoom in one batch: the zoom turns about the anchor where the excursion left it.
    let edits = vec![z0_edit(excursion.sim.plane.z0), zoom.clone()];
    let pinned = mv::about_the_pin(edits.clone(), &centred.sim);
    assert_eq!(pinned.len(), 3, "{pinned:?}");
    let plane = &excursion.sim.plane;
    holds_the_anchor(
        plane,
        &applied(&centred.sim.plane, &pinned),
        &MOCK_Z0,
        "after the excursion",
    );
    rejects(
        "the zoom read against the centre before the excursion",
        || assert_eq!(mv::about_the_pin(edits.clone(), &centred.sim), edits),
    );
    // A lock and a zoom in one batch, from free: the zoom turns about the new anchor.
    let mut free = excursion.clone();
    free.sim.lock.locked = false;
    let edits = vec![lock_edit(excursion.sim.lock.clone()), zoom];
    let pinned = mv::about_the_pin(edits.clone(), &free.sim);
    assert_eq!(pinned.len(), 3, "{pinned:?}");
    holds_the_anchor(plane, &applied(plane, &pinned), &MOCK_Z0, "after the lock");
    rejects("the zoom read as free", || {
        assert_eq!(mv::about_the_pin(edits.clone(), &free.sim), edits)
    });
}

#[test]
fn mock_manifold_view_a_locked_wheel_after_an_excursion_keeps_the_pin() {
    let mut app = mock_app();
    let mut h = headless();
    let excursion = after_an_excursion();
    app.set_field(lock_edit(excursion.sim.lock.clone()));
    app.set_field(z0_edit(excursion.sim.plane.z0));
    let _ = h.frame(&mut app, Vec::new());
    let before = app.snapshot().sim.plane.clone();
    assert_eq!(before, excursion.sim.plane);
    let at = crate::layout::Layout::new(h.screen(), crate::capture::PIXELS_PER_POINT)
        .figure
        .center();
    let _ = h.frame(&mut app, vec![Event::PointerMoved(at)]);
    let _ = h.frame(
        &mut app,
        vec![Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(0.0, 8.0),
            phase: egui::TouchPhase::Move,
            modifiers: NONE,
        }],
    );
    let _ = h.frame(&mut app, Vec::new());
    let after = app.snapshot().sim.plane.clone();
    assert_eq!(after.q1, MOCK_Q1.map(|v| v / 2.0), "one octave in");
    holds_the_anchor(&before, &after, &MOCK_Z0, "the wheel");
    rejects("the wheel about z₀", || {
        let about_z0 = Plane {
            z0: before.z0,
            ..after.clone()
        };
        holds_the_anchor(&before, &about_z0, &MOCK_Z0, "the wheel")
    });
}

mod view_values {
    use std::sync::Arc;

    use crate::app::App;
    use crate::capture::{render_frame, Shot, FORMAT, PIXELS_PER_POINT, SIZE};
    use crate::explore::manifold_view::RESET_SLICE_CENTRE;
    use crate::headless::Headless;
    use crate::keyboard::scopes::Arrows;
    use crate::layout::Layout;
    use crate::mock::canvas::MockCanvas;
    use crate::mock::MockEngine;
    use crate::side::{EngineSide, MockSide, RealSide};
    use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, Rect};
    use engine::contract::log::Source;
    use engine::contract::render_state::{
        Hover, Overlays, Palette, Playhead, RenderState, StainGraph,
    };
    use engine::contract::set_field::{Edit, SetField, SimField};
    use engine::contract::sim_config::{
        Chart, Collision, Horizon, Integrator, KernelVariant, Links, Lock, Plane, Quality,
        SimConfig, Slice,
    };
    use engine::contract::snapshot::Snapshot;
    use engine::contract::view_ui::{KeyMode, Mode, Window};

    type Z = [f64; 8];

    const NONE: Modifiers = Modifiers::NONE;
    const SHIFT: Modifiers = Modifiers::SHIFT;
    const ALT: Modifiers = Modifiers::ALT;
    /// A key no command binds: pressed only to turn keyboard navigation on.
    const UNBOUND: Key = Key::F12;

    /// §G2's eight `z₀` names, in chart_decoder_contract Part 2's block order.
    const AXES: [&str; 8] = ["z_α", "z_β", "z_q0", "z_q1", "z_q2", "z_q3", "z_μ1", "z_μ2"];
    /// §G3's sub-scopes of Manifold view, in order.
    const SECTIONS: [&str; 4] = ["Chart", "Navigate", "Slice centre", "Tilt"];
    /// The lock badge's text, render_gui_spec §G2 and §G4.
    const BADGE: &str = "● locked";

    /// Asserts that `check` panics: the check can fail.
    fn rejects(what: &str, check: impl FnOnce()) {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check));
        assert!(
            outcome.is_err(),
            "the check passed on {what}, which it must reject"
        );
    }

    // --- the rig --------------------------------------------------------------------------------------------------------

    fn headless() -> Headless {
        Headless::new(SIZE, PIXELS_PER_POINT)
    }

    fn layout() -> Layout {
        Layout::new(headless().screen(), PIXELS_PER_POINT)
    }

    struct Rig<S: EngineSide> {
        app: App<S>,
        h: Headless,
    }

    fn mock() -> Rig<MockSide> {
        let mut app = App::new(MockSide::new(MockEngine::frozen(), None), FORMAT);
        // The tests that read the axis labels read the Ends only setting's.
        app.lines
            .set_axes(engine::render::lines::axes::Preset::EndsOnly);
        Rig::new(app)
    }

    /// The app on the real engine's state store at the start state, no canvas.
    fn real() -> Rig<RealSide> {
        let (sim, render) = crate::real::start();
        let mut app = App::new(RealSide::new(sim, render), FORMAT);
        app.lines
            .set_axes(engine::render::lines::axes::Preset::EndsOnly);
        Rig::new(app)
    }

    impl<S: EngineSide> Rig<S> {
        fn new(app: App<S>) -> Self {
            let mut rig = Self { app, h: headless() };
            rig.idle(2);
            rig
        }

        fn frame(&mut self, events: Vec<Event>) -> egui::FullOutput {
            self.h.frame(&mut self.app, events)
        }

        fn idle(&mut self, n: usize) {
            for _ in 0..n {
                let _ = self.frame(Vec::new());
            }
        }

        fn key(&mut self, key: Key, modifiers: Modifiers) {
            for pressed in [true, false] {
                let _ = self.frame(vec![Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers,
                }]);
            }
            self.idle(2);
        }

        fn snap(&self) -> Snapshot {
            self.app.snapshot().clone()
        }

        /// The SetFields the engine has applied so far: its `contract` log entries, less the hover's. A
        /// pointer over the figure writes the cursor, `Hover.at`, as a no-history SetField,
        /// which a gesture's pointer moves add; it is no edit of z₀, the basis or the lock.
        fn applied(&self) -> usize {
            self.app
                .console()
                .iter()
                .filter(|e| {
                    e.source == Source::Contract && !e.message.starts_with("SetField Hover.at ")
                })
                .count()
        }

        /// Puts the focus on scope `id`, by its path in the tree, in navigation mode: every landing is.
        /// The focus is set by hand, as no user can, so a key no command binds is then pressed to turn keyboard
        /// navigation on, as a user arriving there by keys has it: the GUI starts with it off, and while it is off an
        /// Enter only shows the ring and the breadcrumb draws no path.
        fn focus(&mut self, id: &str) {
            let path = self.app.keyboard.tree(Mode::Explore).path_to(id);
            assert!(!path.is_empty(), "no scope {id} in the tree");
            self.app.view.focus.path = path;
            self.app.view.focus.mode = KeyMode::Navigation;
            self.key(UNBOUND, NONE);
            assert!(
                self.app.keyboard.navigating(),
                "a key press left keyboard navigation off"
            );
        }

        /// Puts the focus on the value `id` and presses Enter on it: interaction mode, in which the arrows adjust it
        ///.
        fn interact(&mut self, id: &str) {
            self.focus(id);
            self.key(Key::Enter, NONE);
            assert_eq!(
                self.app.view.focus.mode,
                KeyMode::Interaction,
                "Enter on {id} did not start interaction mode"
            );
            assert_eq!(
                self.app.view.focus.path.last().map(String::as_str),
                Some(id),
                "Enter on {id} moved the focus"
            );
        }

        fn labels(&self) -> Vec<String> {
            self.app
                .keyboard
                .tree(Mode::Explore)
                .labels(&self.app.view.focus.path)
                .into_iter()
                .map(str::to_owned)
                .collect()
        }

        /// The texts drawn this frame, with their rects in points.
        fn texts(&mut self) -> Vec<(String, Rect)> {
            let out = self.frame(Vec::new());
            let mut found = Vec::new();
            for clipped in &out.shapes {
                flatten_texts(&clipped.shape, &mut found);
            }
            found
        }

        /// The shapes drawn this frame, flattened.
        fn shapes(&mut self) -> Vec<egui::Shape> {
            let out = self.frame(Vec::new());
            let mut flat = Vec::new();
            for clipped in &out.shapes {
                flatten(&clipped.shape, &mut flat);
            }
            flat
        }

        fn drag(&mut self, from: Pos2, to: Pos2, steps: usize) {
            let button = |pos, pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: NONE,
            };
            let _ = self.frame(vec![Event::PointerMoved(from)]);
            let _ = self.frame(vec![button(from, true)]);
            for i in 1..=steps {
                let at = from + (to - from) * (i as f32 / steps as f32);
                let _ = self.frame(vec![Event::PointerMoved(at)]);
            }
            let _ = self.frame(vec![button(to, false)]);
            self.idle(2);
        }

        fn wheel(&mut self, at: Pos2, lines: f32) {
            let _ = self.frame(vec![Event::PointerMoved(at)]);
            let _ = self.frame(vec![Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: egui::vec2(0.0, lines),
                phase: egui::TouchPhase::Move,
                modifiers: NONE,
            }]);
            self.idle(2);
        }

        /// K with the pointer over `at`.
        fn lock_at(&mut self, at: Pos2) {
            let _ = self.frame(vec![Event::PointerMoved(at)]);
            self.key(Key::K, NONE);
        }
    }

    fn flatten(shape: &egui::Shape, out: &mut Vec<egui::Shape>) {
        match shape {
            egui::Shape::Vec(v) => v.iter().for_each(|s| flatten(s, out)),
            other => out.push(other.clone()),
        }
    }

    fn flatten_texts(shape: &egui::Shape, out: &mut Vec<(String, Rect)>) {
        match shape {
            egui::Shape::Vec(v) => v.iter().for_each(|s| flatten_texts(s, out)),
            egui::Shape::Text(t) => {
                out.push((t.galley.text().to_owned(), shape.visual_bounding_rect()))
            }
            _ => {}
        }
    }

    // --- the chart, from chart_decoder_contract Part 3, written here --------------------------------------------------

    fn add(a: &Z, k: f64, b: &Z) -> Z {
        std::array::from_fn(|i| a[i] + k * b[i])
    }

    fn dot(a: &Z, b: &Z) -> f64 {
        a.iter().zip(b).map(|(x, y)| x * y).sum()
    }

    fn norm(a: &Z) -> f64 {
        dot(a, a).sqrt()
    }

    /// `z(s, t) = z₀ + (2s−1) q₁ + (2t−1) q₂`.
    fn point(p: &Plane, s: f64, t: f64) -> Z {
        add(&add(&p.z0, 2.0 * s - 1.0, &p.q1), 2.0 * t - 1.0, &p.q2)
    }

    /// The figure's `(s, t)` of a point in points: `s` left to right, `t` bottom to top (Y-up).
    fn st(figure: Rect, at: Pos2) -> (f64, f64) {
        (
            f64::from((at.x - figure.min.x) / figure.width()),
            f64::from((figure.max.y - at.y) / figure.height()),
        )
    }

    fn close(a: &Z, b: &Z, tol: f64) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() <= tol)
    }

    /// The part of `d` outside span(q₁, q₂).
    fn out_of_plane(p: &Plane, d: &Z) -> f64 {
        let (g11, g12, g22) = (dot(&p.q1, &p.q1), dot(&p.q1, &p.q2), dot(&p.q2, &p.q2));
        let (c1, c2) = (dot(d, &p.q1), dot(d, &p.q2));
        let det = g11 * g22 - g12 * g12;
        let (a, b) = ((g22 * c1 - g12 * c2) / det, (g11 * c2 - g12 * c1) / det);
        norm(&add(&add(d, -a, &p.q1), -b, &p.q2))
    }

    // --- what an edit changed -----------------------------------------------------------------------------------------

    /// Which parts of the state differ between two snapshots.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct Changed {
        z0: bool,
        basis: bool,
        lock: bool,
        render: bool,
    }

    fn changed(a: &Snapshot, b: &Snapshot) -> Changed {
        // The cursor, `Hover.at`, follows the pointer(no history), so it is left out of the render
        // state compared: a gesture's pointer moves write it, and it is not the gesture's edit.
        let unhovered = |s: &Snapshot| RenderState {
            hover: Hover::default(),
            ..s.render.clone()
        };
        Changed {
            z0: a.sim.plane.z0 != b.sim.plane.z0,
            basis: (a.sim.plane.q1, a.sim.plane.q2) != (b.sim.plane.q1, b.sim.plane.q2),
            lock: a.sim.lock != b.sim.lock,
            render: unhovered(a) != unhovered(b),
        }
    }

    /// The gesture `act` applied exactly one SetField, one undo entry, on z₀ or the basis and on nothing else.
    fn check_one_set_field_on_z0_or_basis<S: EngineSide>(
        rig: &mut Rig<S>,
        what: &str,
        act: impl FnOnce(&mut Rig<S>),
    ) -> Changed {
        let (before, n0) = (rig.snap(), rig.applied());
        act(rig);
        let after = rig.snap();
        let c = changed(&before, &after);
        assert_eq!(
            rig.applied() - n0,
            1,
            "{what}: {} SetFields applied, the gesture is one",
            rig.applied() - n0
        );
        assert_eq!(
            after.history.undo_depth,
            before.history.undo_depth + 1,
            "{what}: one undoable entry"
        );
        assert!(
            (c.z0 || c.basis) && !c.lock && !c.render,
            "{what}: the edit is not on z₀ or the basis alone: {c:?}"
        );
        c
    }

    // --- every control of the group is a SetField on z₀ or the basis ----------------------------------------

    /// Every scope under `root`, depth first, in the tree's order.
    fn scopes_under(rig: &Rig<MockSide>, root: &str) -> Vec<&'static str> {
        let tree = rig.app.keyboard.tree(Mode::Explore);
        let mut out = Vec::new();
        let mut stack: Vec<&'static str> = tree.children(Some(root)).into_iter().rev().collect();
        while let Some(id) = stack.pop() {
            out.push(id);
            stack.extend(tree.children(Some(id)).into_iter().rev());
        }
        out
    }

    fn manifold_view_id<S: EngineSide>(rig: &Rig<S>) -> &'static str {
        let tree = rig.app.keyboard.tree(Mode::Explore);
        tree.children(None)
            .into_iter()
            .find(|id| tree.get(id).is_some_and(|s| s.label == "Manifold view"))
            .expect("a Manifold view scope")
    }

    #[test]
    fn mock_manifold_view_every_value_emits_one_set_field_on_z0_or_basis() {
        let probe = mock();
        let mv = manifold_view_id(&probe);
        let tree = probe.app.keyboard.tree(Mode::Explore);
        let values: Vec<(&str, &str)> = scopes_under(&probe, mv)
            .into_iter()
            .filter(|id| matches!(tree.get(id).unwrap().arrows, Arrows::Adjust(_)))
            .map(|id| (id, tree.get(id).unwrap().label))
            .collect();
        // §G2's values: the centre (u, v), the zoom, eight z₀ in Slice centre (none in Navigate), τ₁, τ₂,
        // γ, and no slice step.
        let labels: Vec<&str> = values.iter().map(|(_, l)| *l).collect();
        let section_values = |title: &str| -> Vec<&str> {
            let section = tree
                .children(Some(mv))
                .into_iter()
                .find(|id| tree.get(id).unwrap().label == title)
                .unwrap_or_else(|| panic!("no {title}"));
            scopes_under(&probe, section)
                .into_iter()
                .filter(|id| matches!(tree.get(id).unwrap().arrows, Arrows::Adjust(_)))
                .map(|id| tree.get(id).unwrap().label)
                .collect()
        };
        let centre = section_values("Slice centre");
        let navigate = section_values("Navigate");
        for name in AXES {
            assert_eq!(
                centre.iter().filter(|l| **l == name).count(),
                1,
                "{name}: Slice centre's slider: {centre:?}"
            );
            assert!(
                !navigate.contains(&name),
                "{name}: a z₀ box under Navigate: {navigate:?}"
            );
        }
        for want in ["zoom", "τ₁", "τ₂", "γ"] {
            assert!(
                labels.iter().any(|l| l.contains(want)),
                "no {want} value: {labels:?}"
            );
        }
        assert!(
            !labels.iter().any(|l| l.contains("step")),
            "a slice step value: {labels:?}"
        );
        for (id, label) in &values {
            for (key, modifiers) in [(Key::ArrowUp, NONE), (Key::ArrowDown, SHIFT)] {
                let mut rig = mock();
                rig.interact(id);
                check_one_set_field_on_z0_or_basis(&mut rig, &format!("{key:?} on {label}"), |r| {
                    r.key(key, modifiers)
                });
            }
        }
        // The preset, a control Enter activates, is one basis edit.
        let preset = scopes_under(&probe, mv)
            .into_iter()
            .find(|id| tree.get(id).unwrap().label.contains("preset"))
            .expect("Chart's preset");
        let mut rig = mock();
        rig.focus(preset);
        let c = check_one_set_field_on_z0_or_basis(&mut rig, "Enter on the preset", |r| {
            r.key(Key::Enter, NONE)
        });
        assert!(c.basis, "a preset is a basis");
        // Control: a lock edit is not a SetField on z₀ or the basis.
        let mut rig = mock();
        rejects("a lock edit", || {
            check_one_set_field_on_z0_or_basis(&mut rig, "a lock edit", |r| {
                let z_locked = r.snap().sim.plane.z0;
                r.app.set_field(SetField {
                    edit: Edit::Sim(SimField::Lock(Lock {
                        locked: true,
                        z_locked,
                    })),
                    no_history: false,
                });
                r.idle(2);
            });
        });
    }

    // --- and §G4: K locks at the point, leaves the view, re-bases the sliders ------------------------------------

    /// The pointer's point in the figure the lock tests use: off centre in both directions.
    fn lock_point(figure: Rect) -> Pos2 {
        figure.min + egui::vec2(figure.width() * 0.3, figure.height() * 0.25)
    }

    /// K over [`lock_point`] on a fresh mock; returns the rig and the snapshot before.
    fn locked_rig() -> (Rig<MockSide>, Snapshot) {
        let mut rig = mock();
        let before = rig.snap();
        rig.lock_at(lock_point(layout().field));
        (rig, before)
    }

    /// The lock after K over `at` on `before`'s chart: the anchor is the chart point under the pointer, the view as it was.
    fn check_lock(before: &Snapshot, after: &Snapshot, figure: Rect, at: Pos2) {
        let (s, t) = st(figure, at);
        let want = point(&before.sim.plane, s, t);
        assert!(after.sim.lock.locked, "K did not lock");
        // A point's position on the figure is known to a pixel; the anchor to that.
        let tol = 2.0 * norm(&before.sim.plane.q1) / f64::from(figure.width() * PIXELS_PER_POINT);
        assert!(
            close(&after.sim.lock.z_locked, &want, tol),
            "z_locked {:?} is not z(s, t) = {want:?} at (s, t) = ({s}, {t})",
            after.sim.lock.z_locked
        );
        assert_eq!(
            after.sim.plane.z0, before.sim.plane.z0,
            "locking moved the view (render_gui_spec §G4: it does not)"
        );
        assert_eq!(
            (after.sim.plane.q1, after.sim.plane.q2),
            (before.sim.plane.q1, before.sim.plane.q2),
            "locking changed the basis"
        );
    }

    #[test]
    fn mock_lock_badge_k_locks_at_the_point_and_leaves_the_view() {
        let figure = layout().field;
        let (mut rig, before) = locked_rig();
        let after = rig.snap();
        check_lock(&before, &after, figure, lock_point(figure));
        // Control: the anchor read Y-down, the coordinate convention's one flip missed.
        let flipped = figure.min + egui::vec2(figure.width() * 0.3, figure.height() * 0.75);
        rejects("the anchor of the point mirrored in t", || {
            check_lock(&before, &after, figure, flipped)
        });
        // The lock is undoable: undoing everything K did returns the free view as it was.
        for _ in before.history.undo_depth..after.history.undo_depth {
            rig.app.undo();
            rig.idle(1);
        }
        let undone = rig.snap();
        assert_eq!(undone.sim, before.sim, "undo did not undo the lock");
    }

    /// The gold shapes' centres: circles in gold.
    fn gold_circles(shapes: &[egui::Shape]) -> Vec<Pos2> {
        let gold = crate::explore::lock::GOLD;
        shapes
            .iter()
            .filter_map(|s| match s {
                egui::Shape::Circle(c) if c.fill == gold || c.stroke.color == gold => {
                    Some(c.center)
                }
                _ => None,
            })
            .collect()
    }

    fn check_marks(shapes: &[egui::Shape], layout: &Layout, locked: bool) {
        let circles = gold_circles(shapes);
        // Locking does not move the view (render_gui_spec §G4): the reticle stays at the point locked.
        let centre = lock_point(layout.field);
        let reticle = circles.iter().any(|c| (*c - centre).length() < 1.0);
        let pin = circles.iter().any(|c| layout.compass.contains(*c));
        assert_eq!(
            (reticle, pin),
            (locked, locked),
            "locked {locked}: the gold reticle at the point locked {centre:?} and the gold pin in the compass \
             {:?}: {circles:?}",
            layout.compass
        );
    }

    #[test]
    fn mock_lock_badge_reticle_at_the_pin_and_pin_on_the_compass() {
        let lay = layout();
        let mut free = mock();
        let free_shapes = free.shapes();
        check_marks(&free_shapes, &lay, false);
        let (mut rig, _) = locked_rig();
        let locked_shapes = rig.shapes();
        check_marks(&locked_shapes, &lay, true);
        rejects("the free view read as locked", || {
            check_marks(&free_shapes, &lay, true)
        });
        // The badge reads §G4's text while locked, and not while free; unlock and open in Inspector beside it.
        let texts: Vec<String> = rig.texts().into_iter().map(|(t, _)| t).collect();
        for want in [BADGE, "unlock", "open in Inspector"] {
            assert!(
                texts.iter().any(|t| t == want),
                "no `{want}` while locked: {texts:?}"
            );
        }
        let free_texts: Vec<String> = free.texts().into_iter().map(|(t, _)| t).collect();
        assert!(
            !free_texts.iter().any(|t| t == BADGE),
            "the badge reads locked while free"
        );
        rejects("the free texts read for the locked badge", || {
            assert!(free_texts.iter().any(|t| t == BADGE))
        });
    }

    /// A number as the panel writes it: a true minus or a plus, spaces ignored.
    fn number(text: &str) -> Option<f64> {
        let t: String = text
            .chars()
            .filter(|c| !c.is_whitespace())
            .map(|c| if c == '−' { '-' } else { c })
            .collect();
        t.trim_start_matches('+').parse().ok()
    }

    /// The decimals a number's text shows.
    fn decimals(text: &str) -> i32 {
        text.split('.').nth(1).map_or(0, |d| {
            d.chars().take_while(char::is_ascii_digit).count() as i32
        })
    }

    /// The rows of Slice centre: each axis label's rect, below the section's title and above Tilt's.
    fn centre_rows(texts: &[(String, Rect)], panel: Rect) -> Vec<(usize, Rect)> {
        let title_y = |t: &str| {
            texts
                .iter()
                .find(|(s, r)| s == t && panel.contains_rect(*r))
                .map(|(_, r)| r.center().y)
                .unwrap_or_else(|| panic!("no `{t}` in the panel"))
        };
        let (top, bottom) = (title_y("Slice centre"), title_y("Tilt"));
        AXES.iter()
            .enumerate()
            .map(|(i, name)| {
                let r = texts
                    .iter()
                    .find(|(s, r)| s == name && r.center().y > top && r.center().y < bottom)
                    .unwrap_or_else(|| panic!("no Slice centre row {name}"))
                    .1;
                (i, r)
            })
            .collect()
    }

    /// Each Slice centre row shows the offset `δ = z₀ − z_locked` of its axis.
    fn check_offsets(texts: &[(String, Rect)], panel: Rect, z0: &Z, anchor: &Z) {
        for (i, row) in centre_rows(texts, panel) {
            let want = z0[i] - anchor[i];
            let shown = texts.iter().any(|(t, r)| {
                (r.center().y - row.center().y).abs() < row.height() / 2.0
                    && r.min.x > row.max.x
                    && (t.starts_with('+') || t.starts_with('−'))
                    && number(t)
                        .is_some_and(|v| (v - want).abs() <= 0.5 * 10f64.powi(-decimals(t)) + 1e-12)
            });
            assert!(
                shown,
                "row {}: no offset reading {want} (anchor plus offset)",
                AXES[i]
            );
        }
    }

    #[test]
    fn mock_manifold_view_locked_sliders_read_anchor_plus_offset_and_move_by_excursion() {
        let panel = layout().manifold_view;
        let (mut rig, _) = locked_rig();
        let s = rig.snap();
        let anchor = s.sim.lock.z_locked;
        check_offsets(&rig.texts(), panel, &s.sim.plane.z0, &anchor);
        // Each slider moves: an excursion, a SetField on z₀ alone, the anchor kept; the row then reads the offset.
        let tree = rig.app.keyboard.tree(Mode::Explore);
        let centre = tree
            .children(Some(manifold_view_id(&rig)))
            .into_iter()
            .find(|id| tree.get(id).unwrap().label == "Slice centre")
            .expect("Slice centre");
        // Its reset is its last element.
        let mut sliders = tree.children(Some(centre));
        assert_eq!(sliders.pop(), Some(RESET_SLICE_CENTRE), "the reset is last");
        assert_eq!(sliders.len(), 8, "eight sliders");
        for (i, slider) in sliders.into_iter().enumerate() {
            let before = rig.snap();
            rig.interact(slider);
            let c = check_one_set_field_on_z0_or_basis(&mut rig, AXES[i], |r| {
                r.key(Key::ArrowUp, NONE)
            });
            assert!(c.z0 && !c.basis, "{}: an excursion is on z₀", AXES[i]);
            let after = rig.snap();
            for j in 0..8 {
                assert_eq!(
                    after.sim.plane.z0[j] != before.sim.plane.z0[j],
                    j == i,
                    "{}'s slider moved z₀[{j}]",
                    AXES[i]
                );
            }
            assert!(
                after.sim.plane.z0[i] > before.sim.plane.z0[i],
                "↑ moved {} down",
                AXES[i]
            );
            assert_eq!(
                after.sim.lock, before.sim.lock,
                "the anchor moved: frozen or re-locked"
            );
        }
        let after = rig.snap();
        assert!(
            (0..8).all(|i| after.sim.plane.z0[i] != anchor[i]),
            "not every axis left the anchor"
        );
        let texts = rig.texts();
        check_offsets(&texts, panel, &after.sim.plane.z0, &anchor);
        rejects(
            "the offsets read against z₀ instead of the anchor",
            || check_offsets(&texts, panel, &after.sim.plane.z0, &after.sim.plane.z0),
        );
    }

    #[test]
    fn mock_lock_badge_unlock_keeps_the_view_and_inspector_opens_a_window() {
        let (mut rig, _) = locked_rig();
        let mv = manifold_view_id(&rig);
        let find = |rig: &Rig<MockSide>, want: &str| {
            let tree = rig.app.keyboard.tree(Mode::Explore);
            scopes_under(rig, mv)
                .into_iter()
                .find(|id| tree.get(id).unwrap().label == want)
                .unwrap_or_else(|| panic!("no `{want}` scope"))
        };
        // Open in Inspector requests the Inspector window and edits nothing.
        let inspector = find(&rig, "open in Inspector");
        let (before, n0) = (rig.snap(), rig.applied());
        rig.focus(inspector);
        rig.key(Key::Enter, NONE);
        assert_eq!(rig.applied(), n0, "open in Inspector applied a SetField");
        assert_eq!(rig.snap().sim, before.sim);
        assert!(
            rig.app.view.windows.open.contains(&Window::Inspector),
            "the Inspector was not requested"
        );
        // Unlock: one SetField, the lock cleared, the view as it stands the new free start (§G4).
        let unlock = find(&rig, "unlock");
        let (before, n0) = (rig.snap(), rig.applied());
        rig.focus(unlock);
        rig.key(Key::Enter, NONE);
        let after = rig.snap();
        assert_eq!(rig.applied() - n0, 1, "unlock is one SetField");
        assert!(!after.sim.lock.locked, "still locked");
        assert_eq!(
            after.sim.plane, before.sim.plane,
            "unlocking moved the view"
        );
        assert_eq!(
            after.history.undo_depth,
            before.history.undo_depth + 1,
            "unlock is undoable"
        );
        rejects("a lock left set", || assert!(!before.sim.lock.locked));
    }

    // --- pan and zoom on the figure ----------------------------------------------------------------------

    /// A drag on the figure from `from` to `to`: one SetField on z₀ alone, in the plane, and the picture follows the
    /// pointer: the chart point under `from` before is under `to` after.
    fn check_pan(before: &Snapshot, after: &Snapshot, figure: Rect, from: Pos2, to: Pos2) {
        let c = changed(before, after);
        assert!(
            c.z0 && !c.basis && !c.lock && !c.render,
            "a pan edits z₀ alone: {c:?}"
        );
        let d = add(&after.sim.plane.z0, -1.0, &before.sim.plane.z0);
        assert!(
            out_of_plane(&before.sim.plane, &d) < 1e-12,
            "a pan left the plane: Δz₀ = {d:?}"
        );
        let (s0, t0) = st(figure, from);
        let (s1, t1) = st(figure, to);
        let grabbed = point(&before.sim.plane, s0, t0);
        let under = point(&after.sim.plane, s1, t1);
        // Within one pixel of the chart: the pointer's position is known to a pixel.
        let pixel = 2.0 * norm(&before.sim.plane.q1) / f64::from(figure.width() * PIXELS_PER_POINT);
        assert!(
            close(&grabbed, &under, pixel),
            "the picture does not follow the pointer: {grabbed:?} grabbed, {under:?} under it after"
        );
    }

    #[test]
    fn mock_figure_navigation_a_pan_is_one_set_field_on_z0() {
        let figure = layout().field;
        let from = figure.center() + egui::vec2(-30.0, 40.0);
        let to = from + egui::vec2(-50.0, -25.0);
        let mut rig = mock();
        let before = rig.snap();
        check_one_set_field_on_z0_or_basis(&mut rig, "a pan", |r| r.drag(from, to, 1));
        let after = rig.snap();
        check_pan(&before, &after, figure, from, to);
        rejects("a pan read the other way", || {
            check_pan(&before, &after, figure, to, from)
        });
        // A drag over several frames edits z₀ and nothing else, ending where the pointer does.
        let mut rig = mock();
        let (before, n0) = (rig.snap(), rig.applied());
        rig.drag(from, to, 4);
        assert!(rig.applied() > n0, "no pan applied");
        check_pan(&before, &rig.snap(), figure, from, to);
    }

    /// A zoom about the figure's centre: the basis scaled by `k`, z₀ and the lock kept.
    fn check_zoom(before: &Snapshot, after: &Snapshot) -> f64 {
        let c = changed(before, after);
        assert!(
            c.basis && !c.z0 && !c.lock && !c.render,
            "a zoom edits the basis alone: {c:?}"
        );
        let (p, q) = (&before.sim.plane, &after.sim.plane);
        let k = norm(&q.q1) / norm(&p.q1);
        assert!(
            close(&q.q1, &p.q1.map(|v| v * k), 1e-12) && close(&q.q2, &p.q2.map(|v| v * k), 1e-12),
            "a zoom is not a scaling of the basis"
        );
        assert!((k - 1.0).abs() > 1e-6, "no zoom");
        k
    }

    #[test]
    fn mock_figure_navigation_a_zoom_is_one_set_field_on_the_basis() {
        // The cursor at the field's centre: the zoom about it is the zoom about the centre, one SetField.
        let figure = layout().field;
        let mut rig = mock();
        let before = rig.snap();
        check_one_set_field_on_z0_or_basis(&mut rig, "the wheel up", |r| {
            r.wheel(figure.center(), 1.0)
        });
        let k_in = check_zoom(&before, &rig.snap());
        let before = rig.snap();
        check_one_set_field_on_z0_or_basis(&mut rig, "the wheel down", |r| {
            r.wheel(figure.center(), -1.0)
        });
        let k_out = check_zoom(&before, &rig.snap());
        assert!(
            k_in < 1.0 && k_out > 1.0,
            "up zooms in, down out: {k_in}, {k_out}"
        );
        // Control: a pan is not a zoom.
        let mut rig = mock();
        let before = rig.snap();
        rig.drag(figure.center(), figure.center() + egui::vec2(10.0, 0.0), 1);
        let after = rig.snap();
        rejects("a pan", || {
            check_zoom(&before, &after);
        });
    }

    #[test]
    fn mock_figure_navigation_figure_keys_pan_and_zoom() {
        let figure_id = || {
            let rig = mock();
            let tree = rig.app.keyboard.tree(Mode::Explore);
            tree.children(None)
                .into_iter()
                .find(|id| tree.get(id).unwrap().label == "Figure")
                .expect("the Figure scope")
        };
        let id = figure_id();
        for key in [
            Key::ArrowLeft,
            Key::ArrowRight,
            Key::ArrowUp,
            Key::ArrowDown,
        ] {
            let mut rig = mock();
            rig.interact(id);
            let before = rig.snap();
            let c = check_one_set_field_on_z0_or_basis(
                &mut rig,
                &format!("{key:?} on the figure"),
                |r| r.key(key, NONE),
            );
            assert!(c.z0 && !c.basis, "{key:?} pans");
            let d = add(&rig.snap().sim.plane.z0, -1.0, &before.sim.plane.z0);
            assert!(
                out_of_plane(&before.sim.plane, &d) < 1e-12,
                "{key:?} left the plane"
            );
        }
        // + and − are shortcuts: they zoom in either mode.
        for ((key, zoom_in), interacting) in [(Key::Plus, true), (Key::Minus, false)]
            .into_iter()
            .flat_map(|k| [(k, false), (k, true)])
        {
            let mut rig = mock();
            if interacting {
                rig.interact(id);
            } else {
                rig.focus(id);
            }
            let before = rig.snap();
            check_one_set_field_on_z0_or_basis(&mut rig, &format!("{key:?} on the figure"), |r| {
                r.key(key, NONE)
            });
            let k = check_zoom(&before, &rig.snap());
            assert_eq!(
                k < 1.0,
                zoom_in,
                "{key:?}, interacting {interacting}: scale ×{k}"
            );
        }
        // Control: + with the figure unfocused zooms nothing.
        let mut rig = mock();
        let n0 = rig.applied();
        rig.key(Key::Plus, NONE);
        rejects("+ with no focus", || assert_eq!(rig.applied(), n0 + 1));
    }

    // --- the stand-in redrawn for the new chart, within one pixel --------------------------------------------

    struct GpuRig {
        canvas: Arc<MockCanvas>,
        rig: Rig<MockSide>,
    }

    fn gpu() -> GpuRig {
        let canvas = Arc::new(MockCanvas::new().expect("a GPU adapter for the mock's canvas"));
        let rig = Rig::new(App::new(
            MockSide::new(MockEngine::frozen(), Some(canvas.clone())),
            FORMAT,
        ));
        GpuRig { canvas, rig }
    }

    impl GpuRig {
        /// The frame, with the pointer gone from the window first: the mock draws the hover path into its
        /// stand-in while the pointer is over the figure, and these checks read the stand-in alone.
        fn shot(&mut self) -> Shot {
            let _ = self.rig.frame(vec![Event::PointerGone]);
            self.rig.idle(1);
            render_frame(&self.canvas, &mut self.rig.app, &mut self.rig.h)
        }
    }

    fn px(shot: &Shot, x: i64, y: i64) -> [u8; 4] {
        let i = (y as usize * shot.size[0] as usize + x as usize) * 4;
        shot.rgba[i..i + 4].try_into().unwrap()
    }

    /// Every pixel of `after`'s figure on a grid, whose chart point `before` shows, matches a pixel of `before` within one
    /// pixel of where `before` shows it. The chart point of a pixel centre is found from each snapshot's chart, so the
    /// expected shift or scale is the chart's, not the gesture's. Returns the pixels checked and those matching nothing.
    fn within_one_pixel(
        before: &Shot,
        b: &Plane,
        after: &Shot,
        a: &Plane,
        figure: Rect,
    ) -> (usize, Vec<(i64, i64)>) {
        let p = f64::from(PIXELS_PER_POINT);
        let [x0, y0, x1, y1] =
            [figure.min.x, figure.min.y, figure.max.x, figure.max.y].map(|v| f64::from(v) * p);
        let (w, h) = (x1 - x0, y1 - y0);
        let (mut checked, mut strays) = (0, Vec::new());
        let mut y = y0.ceil() as i64 + 2;
        while (y as f64) < y1 - 2.0 {
            let mut x = x0.ceil() as i64 + 2;
            while (x as f64) < x1 - 2.0 {
                let s = (x as f64 + 0.5 - x0) / w;
                let t = (y1 - (y as f64 + 0.5)) / h;
                let z = point(a, s, t);
                // (s, t) on `before`'s chart of the same point: z = z₀ + (2s−1) q₁ + (2t−1) q₂.
                let r = add(&z, -1.0, &b.z0);
                let (u, v) = (
                    dot(&r, &b.q1) / dot(&b.q1, &b.q1),
                    dot(&r, &b.q2) / dot(&b.q2, &b.q2),
                );
                let (sb, tb) = ((u + 1.0) / 2.0, (v + 1.0) / 2.0);
                let (bx, by) = (x0 + sb * w - 0.5, y1 - tb * h - 0.5);
                // Only a source on a pixel centre has a pixel to match; one between pixels has none of its colour.
                let on_grid = (bx - bx.round()).abs() < 0.01 && (by - by.round()).abs() < 0.01;
                if on_grid && bx >= x0 + 2.0 && bx < x1 - 3.0 && by >= y0 + 2.0 && by < y1 - 3.0 {
                    checked += 1;
                    let want = px(after, x, y);
                    let (cx, cy) = (bx.round() as i64, by.round() as i64);
                    let found = (-1..=1).any(|dy| {
                        (-1..=1).any(|dx| {
                            let got = px(before, cx + dx, cy + dy);
                            got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 1)
                        })
                    });
                    if !found {
                        strays.push((x, y));
                    }
                }
                x += 1;
            }
            y += 1;
        }
        (checked, strays)
    }

    fn check_redrawn(before: &Shot, b: &Plane, after: &Shot, a: &Plane, figure: Rect, what: &str) {
        let (checked, strays) = within_one_pixel(before, b, after, a, figure);
        assert!(checked > 10_000, "{what}: only {checked} pixels checked");
        assert!(
            strays.is_empty(),
            "{what}: {} of {checked} pixels match nothing within one pixel of their source, e.g. {:?}",
            strays.len(),
            &strays[..strays.len().min(8)]
        );
    }

    #[test]
    fn mock_figure_navigation_the_stand_in_is_redrawn_shifted_and_scaled() {
        let figure = layout().field;
        let mut g = gpu();
        let s0 = g.shot();
        let p0 = g.rig.snap().sim.plane;
        // A pan up and left by whole pixels: 40 × 20 points.
        let from = figure.center();
        g.rig.drag(from, from + egui::vec2(-40.0, -20.0), 1);
        let s1 = g.shot();
        let p1 = g.rig.snap().sim.plane;
        assert_ne!(p0, p1, "the pan edited nothing");
        check_redrawn(&s0, &p0, &s1, &p1, figure, "after a pan");
        // A zoom in about the centre by three: a third of the pixels then have their source on a pixel centre.
        let lines = 3f64.log2() / crate::explore::manifold_view::navigate::OCTAVES_PER_LINE;
        g.rig.wheel(figure.center(), lines as f32);
        let s2 = g.shot();
        let p2 = g.rig.snap().sim.plane;
        assert_ne!(p1, p2, "the zoom edited nothing");
        check_redrawn(&s1, &p1, &s2, &p2, figure, "after a zoom");
        // Controls: the frame before the pan is not the frame after it; the zoom read as no zoom.
        rejects("the picture unshifted", || {
            check_redrawn(&s0, &p0, &s1, &p0, figure, "unshifted")
        });
        rejects("the picture unscaled", || {
            check_redrawn(&s1, &p1, &s2, &p1, figure, "unscaled")
        });
    }

    // --- the axis labels follow a pan --------------------------------------------------------------------

    /// The axis labels' texts in the strip under the figure: the low end at the left, the high end at the right.
    fn horizontal_ends(texts: &[(String, Rect)], lay: &Layout) -> (String, String, Vec<String>) {
        let strip = Rect::from_min_max(
            egui::pos2(lay.figure.min.x - 2.0, lay.figure.max.y - 1.0),
            egui::pos2(lay.figure.max.x + 2.0, lay.compass.min.y + 1.0),
        );
        let mut row: Vec<&(String, Rect)> = texts
            .iter()
            .filter(|(_, r)| strip.contains_rect(*r))
            .collect();
        row.sort_by(|a, b| a.1.min.x.total_cmp(&b.1.min.x));
        let all = row.iter().map(|(t, _)| t.clone()).collect();
        let numbers: Vec<&String> = row
            .iter()
            .map(|(t, _)| t)
            .filter(|t| number(t).is_some())
            .collect();
        assert!(
            numbers.len() >= 2,
            "no two end values under the figure: {all:?}"
        );
        (numbers[0].clone(), numbers[numbers.len() - 1].clone(), all)
    }

    fn check_ends(texts: &[(String, Rect)], lay: &Layout, plane: &Plane) {
        let (low, high, all) = horizontal_ends(texts, lay);
        assert!(
            all.iter().any(|t| t.contains("z_α")),
            "the axis's short name z_α is not under the figure: {all:?}"
        );
        // The chart "z_α × z_β": z_α runs from z(0, ½) to z(1, ½) across the figure, the view square.
        let [s0, _, s1, _] = crate::explore::axis_labels::figure_in(lay.figure, lay.field).1;
        let (lo, hi) = (point(plane, s0, 0.5)[0], point(plane, s1, 0.5)[0]);
        for (text, want) in [(&low, lo), (&high, hi)] {
            let got = number(text).unwrap();
            assert!(
                (got - want).abs() <= 0.5 * 10f64.powi(-decimals(text)) + 1e-12,
                "the end `{text}` is not {want}"
            );
        }
    }

    #[test]
    fn axis_labels_ends_follow_a_pan() {
        ends_follow_a_pan(mock());
        ends_follow_a_pan(real());
    }

    fn ends_follow_a_pan<S: EngineSide>(mut rig: Rig<S>) {
        let lay = layout();
        let p0 = rig.snap().sim.plane;
        let t0 = rig.texts();
        check_ends(&t0, &lay, &p0);
        rig.drag(
            lay.figure.center(),
            lay.figure.center() + egui::vec2(-120.0, 0.0),
            1,
        );
        let p1 = rig.snap().sim.plane;
        assert_ne!(p0.z0[0], p1.z0[0], "the pan did not move z_α");
        let t1 = rig.texts();
        check_ends(&t1, &lay, &p1);
        rejects("the ends left as they were before the pan", || {
            check_ends(&t1, &lay, &p0)
        });
    }

    // --- one group, its sections in order, eight named sliders ---------------------------------------------

    /// The top of the first text in `panel` reading `want` exactly (or containing it, with `contains`).
    fn y_of(texts: &[(String, Rect)], panel: Rect, want: &str, contains: bool) -> f32 {
        texts
            .iter()
            .filter(|(t, r)| {
                panel.contains_rect(*r)
                    && if contains {
                        t.contains(want)
                    } else {
                        t == want
                    }
            })
            .map(|(_, r)| r.min.y)
            .fold(f32::INFINITY, f32::min)
    }

    fn check_order(texts: &[(String, Rect)], panel: Rect) {
        let ys = [
            y_of(texts, panel, "Manifold view", false),
            y_of(texts, panel, "Chart", false),
            y_of(texts, panel, "Navigate", false),
            y_of(texts, panel, "depth", true),
            y_of(texts, panel, "locked", true),
            y_of(texts, panel, "Slice centre", false),
            y_of(texts, panel, "Tilt", false),
        ];
        assert!(
            ys.iter().all(|y| y.is_finite()) && ys.windows(2).all(|w| w[0] < w[1]),
            "the left panel's parts are not Manifold view, Chart, Navigate, depth, Lock, Slice centre, Tilt, top \
             to bottom: {ys:?}"
        );
    }

    #[test]
    fn manifold_view_one_group_sections_in_order() {
        one_group_sections_in_order(mock());
        one_group_sections_in_order(real());
    }

    fn one_group_sections_in_order<S: EngineSide>(mut rig: Rig<S>) {
        let lay = layout();
        let texts = rig.texts();
        let panel = lay.manifold_view;
        check_order(&texts, panel);
        // Chart: the preset named by its axes, never a nickname; Chart builder….
        for want in ["z_α × z_β", "Chart builder"] {
            assert!(
                texts
                    .iter()
                    .any(|(t, r)| panel.contains_rect(*r) && t.contains(want)),
                "no `{want}` in the Manifold view"
            );
        }
        // Slice centre: the eight named sliders, in order, top to bottom.
        let rows = centre_rows(&texts, panel);
        assert!(
            rows.windows(2).all(|w| w[0].1.min.y < w[1].1.min.y),
            "the sliders out of order"
        );
        // Tilt: τ₁, τ₂ and γ, under the section's title, and no slice step.
        let slice_top = y_of(&texts, panel, "Tilt", false);
        for want in ["τ₁", "τ₂", "γ"] {
            assert!(
                texts.iter().any(|(t, r)| panel.contains_rect(*r)
                    && r.min.y > slice_top
                    && t.contains(want)),
                "no `{want}` in Tilt"
            );
        }
        assert!(
            !texts
                .iter()
                .any(|(t, r)| panel.contains_rect(*r) && r.min.y > slice_top && t.contains("step")),
            "a step in Tilt"
        );
        // §G3's sub-scopes, in order.
        let tree = rig.app.keyboard.tree(Mode::Explore);
        let subs: Vec<&str> = tree
            .children(Some(manifold_view_id(&rig)))
            .into_iter()
            .map(|id| tree.get(id).unwrap().label)
            .collect();
        assert_eq!(subs, SECTIONS);
        // Control: Slice centre taken for Tilt.
        let swapped: Vec<(String, Rect)> = texts
            .iter()
            .map(|(t, r)| {
                let t = match t.as_str() {
                    "Slice centre" => "Tilt".to_owned(),
                    "Tilt" => "Slice centre".to_owned(),
                    _ => t.clone(),
                };
                (t, *r)
            })
            .collect();
        rejects("the sections swapped", || check_order(&swapped, panel));
    }

    // --- the precision warning is raised by events, not by depth --------------------------------------------------

    fn real_app_at_depth(octaves: f64) -> Rig<RealSide> {
        let k = (-octaves).exp2();
        let mut q1 = [0.0; 8];
        let mut q2 = [0.0; 8];
        q1[0] = k;
        q2[1] = k;
        let sim = SimConfig {
            chart: Chart {
                window: engine::contract::sim_config::Window::SQUARE,
                id: Default::default(),
                mapping: Default::default(),
                lz_star: None,
            },
            plane: Plane {
                z0: [0.1; 8],
                q1,
                q2,
            },
            slice: Slice {
                // The slice frame, at its defaults: the normal and both targets z_q3.
                frame: engine::contract::sim_config::SliceFrame::along(
                    engine::contract::sim_config::Z_Q3,
                ),
            },
            lock: Lock {
                locked: false,
                z_locked: [0.0; 8],
            },
            links: Links::defaults(),
            integrator: Integrator::default(),
            kernel_variant: KernelVariant::Physics,
            fast_math: Default::default(),
            horizon: Horizon::at(0.0),
            collision: Collision::default(),
            escape: Default::default(),
            quality: Quality::default(),
        };
        let render = RenderState {
            stain_graph: StainGraph::new(),
            overlays: Overlays::default(),
            hover: Hover::default(),
            palette: Palette {},
            playhead: Playhead { t: 0.0 },
            debug_view: false,
            time_axis: None,
        };
        Rig::new(App::new(RealSide::new(sim, render), FORMAT))
    }

    fn warns(texts: &[(String, Rect)], panel: Rect) -> bool {
        texts
            .iter()
            .any(|(t, r)| panel.contains_rect(*r) && t.contains("linearise decode"))
    }

    #[test]
    fn mock_manifold_view_precision_warning_by_events_not_depth() {
        let panel = layout().manifold_view;
        // Forty octaves deep, past any fixed depth, on an engine that raises no event: no warning.
        let mut real = real_app_at_depth(40.0);
        let s = real.snap();
        assert!(!s.precision.decode_switchover && !s.precision.at_f32_floor);
        let real_texts = real.texts();
        assert!(
            !warns(&real_texts, panel),
            "a warning with no event raised, from the depth alone"
        );
        // The mock at the same depth raises DECODE_SWITCHOVER: the warning shows.
        let mut rig = mock();
        let z0 = rig.snap().sim.plane.z0;
        let k = (-40.0f64).exp2();
        rig.app.set_field(SetField {
            edit: Edit::Sim(SimField::Basis {
                q1: std::array::from_fn(|i| if i == 0 { k } else { 0.0 }),
                q2: std::array::from_fn(|i| if i == 1 { k } else { 0.0 }),
            }),
            no_history: false,
        });
        rig.idle(2);
        assert_eq!(rig.snap().sim.plane.z0, z0);
        assert!(
            rig.snap().precision.decode_switchover,
            "the mock raised no event at depth"
        );
        let texts = rig.texts();
        assert!(warns(&texts, panel), "the event raised no warning");
        // And none at the mock's start, with no event.
        let mut fresh = mock();
        assert!(!fresh.snap().precision.decode_switchover);
        assert!(!warns(&fresh.texts(), panel));
        rejects("the real engine's texts read for the event", || {
            assert!(warns(&real_texts, panel))
        });
    }

    // --- the compass ---------------------------------------------------------------------------------------

    fn scope_by_label(rig: &Rig<MockSide>, label: &str) -> &'static str {
        let tree = rig.app.keyboard.tree(Mode::Explore);
        let mut all: Vec<&'static str> = tree.children(None);
        let mut i = 0;
        while i < all.len() {
            let kids = tree.children(Some(all[i]));
            all.extend(kids);
            i += 1;
        }
        all.into_iter()
            .find(|id| tree.get(id).unwrap().label == label)
            .unwrap_or_else(|| panic!("no scope `{label}`"))
    }

    /// The compass's mode, as it draws it: the label of each of its Tilt and Slice buttons drawn selected, on a filled
    /// frame of its own (the buttons always show the current mode; egui frames a selectable button only
    /// when selected or hovered, and no pointer is over the compass here).
    fn compass_mode(shapes: &[egui::Shape], compass: Rect) -> Vec<String> {
        let mut shown = Vec::new();
        for label in ["Tilt", "Slice"] {
            let text = shapes.iter().find_map(|s| match s {
                egui::Shape::Text(t) if t.galley.text() == label => {
                    Some(s.visual_bounding_rect()).filter(|r| compass.contains_rect(*r))
                }
                _ => None,
            });
            let Some(text) = text else {
                panic!("no {label} button drawn in the compass")
            };
            let framed = shapes.iter().any(|s| match s {
                egui::Shape::Rect(r) => {
                    r.fill.a() > 0
                        && r.rect.contains_rect(text)
                        && r.rect.width() < 3.0 * text.width() + 40.0
                }
                _ => false,
            });
            if framed {
                shown.push(label.to_owned());
            }
        }
        shown
    }

    fn check_mode(shapes: &[egui::Shape], compass: Rect, want: &str) {
        let shown = compass_mode(shapes, compass);
        assert!(
            shown.len() == 1 && shown[0] == want,
            "the compass shows {shown:?}, not {want}"
        );
    }

    #[test]
    fn mock_compass_switches_mode_by_the_slider_touched() {
        let compass = layout().compass;
        let mut rig = mock();
        let tau1 = scope_by_label(&rig, "τ₁");
        let tau2 = scope_by_label(&rig, "τ₂");
        let mv = manifold_view_id(&rig);
        let tree = rig.app.keyboard.tree(Mode::Explore);
        let centre = tree
            .children(Some(mv))
            .into_iter()
            .find(|id| tree.get(id).unwrap().label == "Slice centre")
            .unwrap();
        let slider = tree.children(Some(centre))[3];
        // The slice step's place: the Slice centre slider of the slice normal's dimension, z_q3 on the mock's chart, which
        // moves the slice along its normal.
        let step = tree.children(Some(centre))[5];
        let mut seen = Vec::new();
        // Tilt is the default, so a slice slider comes first.
        for (id, want) in [
            (slider, "Slice"),
            (tau1, "Tilt"),
            (step, "Slice"),
            (tau2, "Tilt"),
        ] {
            rig.interact(id);
            rig.key(Key::ArrowUp, NONE);
            let shapes = rig.shapes();
            check_mode(&shapes, compass, want);
            seen.push(shapes);
        }
        rejects("Tilt read after a slice slider", || {
            check_mode(&seen[0], compass, "Tilt")
        });
    }

    /// The angle after `name` in the compass's readout, in degrees. The readout reads each tilt angle's
    /// target and angle, "τ₁ → <axis> +30.0°", and the rotation "γ +0.0°", signed: a target
    /// after `name` is skipped.
    fn readout(texts: &[(String, Rect)], compass: Rect, name: &str) -> f64 {
        let line = texts
            .iter()
            .find(|(t, r)| compass.contains_rect(*r) && t.contains(name) && t.contains('°'))
            .unwrap_or_else(|| panic!("no {name} readout in the compass"))
            .0
            .clone();
        let mut after = &line[line.find(name).unwrap() + name.len()..];
        if let Some(target) = after.trim_start().strip_prefix('→') {
            after = target
                .trim_start()
                .trim_start_matches(|c: char| !c.is_whitespace());
        }
        let digits: String = after
            .trim_start()
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-' || *c == '−' || *c == '+')
            .collect();
        number(&digits).unwrap_or_else(|| panic!("no angle after {name} in {line:?}"))
    }

    /// Runs frames until the compass has come to rest: its drawing, the readout with it, eases toward the
    /// plane's values (`v ← v + (target − v)·(1 − 0.0016^dt)`), so it reads the plane's only once at rest.
    fn settle(rig: &mut Rig<MockSide>) {
        for _ in 0..400 {
            if !rig.app.manifold.compass.moving {
                return;
            }
            rig.idle(1);
        }
        panic!("the compass did not come to rest");
    }

    /// The angle of `v` out of span(e_α, e_β), in degrees: the tilt of a basis vector of the chart "z_α × z_β".
    fn tilt_of(v: &Z) -> f64 {
        let inside = v[0].hypot(v[1]);
        let outside = v[2..].iter().map(|x| x * x).sum::<f64>().sqrt();
        outside.atan2(inside).to_degrees()
    }

    #[test]
    fn mock_compass_reads_out_the_tilt_and_rotation_angles() {
        let compass = layout().compass;
        // τ₁ turned by ten base steps, Shift: the compass reads q₁'s tilt out of the chart's plane (as
        // "τ₁ → <target> <angle>°").
        let mut rig = mock();
        let tau1 = scope_by_label(&rig, "τ₁");
        rig.interact(tau1);
        rig.key(Key::ArrowUp, SHIFT);
        let q1 = rig.snap().sim.plane.q1;
        let want = tilt_of(&q1);
        assert!(want > 1.0, "τ₁ did not tilt q₁: {q1:?}");
        settle(&mut rig);
        let texts = rig.texts();
        let got = readout(&texts, compass, "τ₁");
        assert!(
            (got.abs() - want).abs() < 0.06,
            "the compass reads τ₁ {got}°, q₁ is tilted {want}°"
        );
        // γ turned: the compass reads q₁'s angle in the plane.
        let mut rig = mock();
        let gamma = scope_by_label(&rig, "γ");
        rig.interact(gamma);
        rig.key(Key::ArrowUp, SHIFT);
        rig.key(Key::ArrowUp, SHIFT);
        let q1 = rig.snap().sim.plane.q1;
        let want = q1[1].atan2(q1[0]).to_degrees().abs();
        assert!(want > 1.0, "γ did not turn q₁: {q1:?}");
        settle(&mut rig);
        let got = readout(&rig.texts(), compass, "γ");
        assert!(
            (got.abs() - want).abs() < 0.06,
            "the compass reads γ {got}°, q₁ is turned {want}°"
        );
        rejects("the τ₁ readout taken for γ's angle", || {
            assert!((readout(&texts, compass, "τ₁").abs() - want).abs() < 0.06)
        });
    }

    /// The cube's edges as the compass draws them: its line segments of an edge's width, `0.8 + 1.0·near` points with
    /// `near = (x + z + 2)/4` at the edge's middle, one of 0.8, 1.05, 1.3, 1.55 and 1.8 (the edges'
    /// opacity is set by depth, so their colour no longer tells them apart; the grid is 0.7 points, the outline 1.7, the pin 2).
    fn cube_edges(rig: &mut Rig<MockSide>) -> Vec<[Pos2; 2]> {
        let compass = layout().compass;
        let edge_width = |w: f32| {
            [0.8_f32, 1.05, 1.3, 1.55, 1.8]
                .iter()
                .any(|e| (w - e).abs() < 1e-3)
        };
        rig.shapes()
            .into_iter()
            .filter_map(|s| match s {
                egui::Shape::LineSegment { points, stroke }
                    if edge_width(stroke.width)
                        && compass.contains(points[0])
                        && compass.contains(points[1]) =>
                {
                    Some(points)
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn mock_compass_arrows_tilt_and_shift_arrows_tilt_ten_times() {
        // (§G3's "Compass — arrows tilt, Shift+arrows orbit"): the compass is one element in navigation
        // mode; Enter on it starts interaction mode, where the arrows tilt in tilt mode, the default, Shift ×10 (F3); there
        // is no orbit (point 1).
        let rig = mock();
        let compass = scope_by_label(&rig, "compass");
        // ← → ↑ ↓ tilt: one SetField on the basis, and the compass shows Tilt.
        for key in [
            Key::ArrowLeft,
            Key::ArrowRight,
            Key::ArrowUp,
            Key::ArrowDown,
        ] {
            let mut rig = mock();
            rig.interact(compass);
            let c = check_one_set_field_on_z0_or_basis(
                &mut rig,
                &format!("{key:?} on the compass"),
                |r| r.key(key, NONE),
            );
            assert!(c.basis && !c.z0, "{key:?} tilts the plane");
            check_mode(&rig.shapes(), layout().compass, "Tilt");
        }
        // Shift+→ is a tilt too, ten times →'s, and does not turn the cube: there is no orbit.
        let tilt = |modifiers: Modifiers| -> (f64, Vec<[Pos2; 2]>, Vec<[Pos2; 2]>) {
            let mut rig = mock();
            rig.interact(compass);
            let before = rig.snap().sim.plane;
            let edges_before = cube_edges(&mut rig);
            check_one_set_field_on_z0_or_basis(&mut rig, "Shift+→ on the compass", |r| {
                r.key(Key::ArrowRight, modifiers)
            });
            let after = rig.snap().sim.plane;
            let edges_after = cube_edges(&mut rig);
            (
                (tilt_of(&after.q1) - tilt_of(&before.q1)).abs(),
                edges_before,
                edges_after,
            )
        };
        let (one, _, _) = tilt(NONE);
        let (ten, edges_before, edges_after) = tilt(SHIFT);
        assert!(one > 0.0, "→ tilted nothing");
        assert!(
            (ten / one - 10.0).abs() < 1e-6,
            "Shift+→ tilts {ten}°, → {one}°: not ten times"
        );
        assert_eq!(edges_before.len(), 12, "the cube's twelve edges");
        assert_eq!(edges_before, edges_after, "Shift+→ turned the cube");
        // Controls: the cube turned (its edges moved), and Shift's step taken as smaller than the arrow's.
        rejects("a turned cube", || {
            let turned: Vec<[Pos2; 2]> = edges_after
                .iter()
                .map(|[a, b]| [*a + egui::vec2(3.0, 0.0), *b])
                .collect();
            assert_eq!(edges_before, turned, "Shift+→ turned the cube");
        });
        rejects("a Shift step smaller than the arrow's", || {
            assert!((one / ten - 10.0).abs() < 1e-6)
        });
        // Control: in navigation mode an arrow on the compass moves the focus and tilts nothing (the arrows need Enter).
        let mut rig = mock();
        rig.focus(compass);
        let n0 = rig.applied();
        rig.key(Key::ArrowRight, NONE);
        assert_eq!(rig.applied(), n0, "→ in navigation mode tilted the plane");
        rejects("a tilt in navigation mode", || {
            assert_eq!(rig.applied(), n0 + 1)
        });
    }

    // --- for this screen ------------------------------------------------------------------------------------

    /// Walks `section`'s controls from its first: Enter into the section, landing on its first control in navigation mode,
    /// then ↓ to each next sibling, still in navigation mode, editing nothing (the arrows move between
    /// siblings in navigation mode, whatever the control). Returns the labels landed on.
    fn walk(rig: &mut Rig<MockSide>, section: &str) -> Vec<String> {
        let id = scope_by_label(rig, section);
        rig.focus(id);
        rig.key(Key::Enter, NONE);
        assert_eq!(
            rig.app.view.focus.mode,
            KeyMode::Navigation,
            "Enter into {section} landed in interaction mode"
        );
        let tree = rig.app.keyboard.tree(Mode::Explore);
        let n = tree.children(Some(id)).len();
        let mut seen = vec![rig.labels().last().unwrap().clone()];
        for _ in 1..n {
            let before = rig.snap();
            rig.key(Key::ArrowDown, NONE);
            assert_eq!(
                rig.snap().sim,
                before.sim,
                "walking {section} edited the chart"
            );
            assert_eq!(
                rig.app.view.focus.mode,
                KeyMode::Navigation,
                "↓ in {section} left navigation mode"
            );
            seen.push(rig.labels().last().unwrap().clone());
        }
        seen
    }

    #[test]
    fn mock_keyboard_enter_reaches_every_control_of_each_section() {
        for section in SECTIONS {
            let mut rig = mock();
            let seen = walk(&mut rig, section);
            let tree = rig.app.keyboard.tree(Mode::Explore);
            let id = scope_by_label(&rig, section);
            let want: Vec<String> = tree
                .children(Some(id))
                .into_iter()
                .map(|c| tree.get(c).unwrap().label.to_owned())
                .collect();
            assert_eq!(
                seen, want,
                "the keys did not reach every control of {section}"
            );
            // Esc backs out one level, to the section.
            rig.key(Key::Escape, NONE);
            assert_eq!(
                rig.labels(),
                ["Manifold view", section],
                "Esc from a control of {section}"
            );
        }
        // Slice centre's eight are §G2's eight names.
        let mut rig = mock();
        let mut seen = walk(&mut rig, "Slice centre");
        // And its reset, last.
        assert_eq!(seen.pop().as_deref(), Some("reset"));
        assert_eq!(seen, AXES);
        rejects("the sliders out of order", || {
            let mut swapped = AXES;
            swapped.swap(0, 1);
            assert_eq!(seen, swapped)
        });
    }

    #[test]
    fn mock_keyboard_shift_and_alt_steps_on_this_screen() {
        // A z₀ slider, τ₁, τ₂ and γ: Shift is ten steps, Alt a tenth.
        for label in ["z_q1", "τ₁", "τ₂", "γ"] {
            let step = |modifiers: Modifiers| -> f64 {
                let mut rig = mock();
                let id = if label == "z_q1" {
                    let tree = rig.app.keyboard.tree(Mode::Explore);
                    let mv = manifold_view_id(&rig);
                    let centre = tree
                        .children(Some(mv))
                        .into_iter()
                        .find(|id| tree.get(id).unwrap().label == "Slice centre")
                        .unwrap();
                    tree.children(Some(centre))[3]
                } else {
                    scope_by_label(&rig, label)
                };
                rig.interact(id);
                let before = rig.snap().sim.plane;
                rig.key(Key::ArrowUp, modifiers);
                let after = rig.snap().sim.plane;
                if label == "z_q1" {
                    norm(&add(&after.z0, -1.0, &before.z0))
                } else if label == "γ" {
                    let a = |q: &Z| q[1].atan2(q[0]).to_degrees();
                    (a(&after.q1) - a(&before.q1)).abs()
                } else {
                    let q = |p: &Plane| if label == "τ₁" { p.q1 } else { p.q2 };
                    (tilt_of(&q(&after)) - tilt_of(&q(&before))).abs()
                }
            };
            let (one, ten, tenth) = (step(NONE), step(SHIFT), step(ALT));
            assert!(one > 0.0, "{label}: ↑ moved nothing");
            assert!(
                (ten / one - 10.0).abs() < 1e-6 && (tenth / one - 0.1).abs() < 1e-6,
                "{label}: ↑ {one}, Shift+↑ {ten}, Alt+↑ {tenth}"
            );
        }
    }

    /// The breadcrumb drawn in the top bar reads `want`.
    fn check_breadcrumb(texts: &[(String, Rect)], top_bar: Rect, want: &str) {
        assert!(
            texts
                .iter()
                .any(|(t, r)| top_bar.contains_rect(*r) && t.contains(want)),
            "no breadcrumb `{want}` in the top bar"
        );
    }

    #[test]
    fn mock_keyboard_breadcrumb_names_manifold_view_navigate_zoom() {
        let top_bar = layout().top_bar;
        let mut rig = mock();
        let zoom = scope_by_label(&rig, "zoom");
        rig.focus(zoom);
        let texts = rig.texts();
        // §G3's own example.
        check_breadcrumb(&texts, top_bar, "Manifold view › Navigate › zoom");
        rejects("another path", || {
            check_breadcrumb(&texts, top_bar, "Manifold view › Chart › zoom")
        });
    }
}
