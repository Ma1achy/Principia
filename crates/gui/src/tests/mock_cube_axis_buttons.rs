//! `mock_cube_axis_buttons` (REQ-GUI-208; render_gui_spec § "The compass: look and views (R-451, R-452)", §G3; R-459 G1 to
//! G4, G9): the cube's H, V and D buttons sit on R-451 B1's edges in both modes, each a dropdown of the dimensions not on
//! the other two; a pick is one undoable entry, H and V in step with Chart's rows, D the slice frame's normal, a target
//! on it following and the plane re-tilting; a plane that takes D moves it by the slice-axis rule; the keys reach them.
//! Each check also runs on an input it must reject (R-176, through `rejects`).

use std::f64::consts::PI;

use eframe::egui::{vec2, Key, Modifiers, Rect};
use engine::contract::set_field::SetField;
use engine::contract::sim_config::{Latent, Lock, Plane, SliceFrame};
use engine::contract::view_ui::{KeyMode, Mode};

use super::compass_support::{app_at, check_painted, compass_shapes, drawing, plane, square, view};
use super::support::{click_scope, focus, frame_texts, press, rejects};
use crate::app::App;
use crate::explore::compass::views::{CompassView, GridPlace};
use crate::explore::compass::{
    self, choices, edge_label, pick_edit, Drawing, Edge, Iso, Shows, DEPTH_EDGE, HEIGHT_EDGE,
    WIDTH_EDGE,
};
use crate::explore::manifold_view::chart::basis_text;
use crate::explore::manifold_view::{
    adjust, axis, basis_edit, frame_edit, lock_edit, normal_edit, plane_edit, slice_axis, Out,
    Scratch, Touch, View, GAMMA, PRESETS, TAU1, TAU2,
};
use crate::explore::{
    COMPASS, COMPASS_BADGE, COMPASS_CUBE, COMPASS_D, COMPASS_D_ENTRIES, COMPASS_H,
    COMPASS_H_ENTRIES, COMPASS_JACOBI, COMPASS_PLUCKER, COMPASS_SHAPE, COMPASS_SLICE, COMPASS_TILT,
    COMPASS_V, COMPASS_VIEW, COMPASS_V_ENTRIES,
};
use crate::headless::Headless;
use crate::keyboard::keymap::Direction;
use crate::keyboard::scopes::{Adjust, StepKind};
use crate::side::MockSide;

const NONE: Modifiers = Modifiers::NONE;
const Z_ALPHA: usize = 0;
const Z_BETA: usize = 1;
const Z_Q0: usize = 2;
const Z_Q1: usize = 3;
const Z_Q2: usize = 4;
const Z_Q3: usize = 5;
const Z_MU1: usize = 6;

/// The slice frame `(normal, X, Y)`.
fn frame(normal: usize, x: usize, y: usize) -> SliceFrame {
    let index = |i: usize| u32::try_from(i).expect("a latent index");
    SliceFrame {
        normal: index(normal),
        tilt_x: index(x),
        tilt_y: index(y),
        ..SliceFrame::along(0)
    }
}

/// The app at rest on the mock's preset at `(τ₁, τ₂, γ)` degrees, scale `σ`, a frame of the normal and targets given.
fn app_with(
    (tau1, tau2, gamma): (f64, f64, f64),
    sigma: f64,
    f: SliceFrame,
) -> (App<MockSide>, Headless) {
    let v = View {
        d: f.normal as usize,
        x: f.tilt_x as usize,
        y: f.tilt_y as usize,
        ..view(tau1, tau2, gamma, sigma)
    };
    let (mut app, mut h) = app_at(&plane(&v, [0.1, -0.2, 0.2]));
    app.set_field(frame_edit(f, None));
    settle(&mut h, &mut app);
    (app, h)
}

/// Frames for the snapshot and the compass to follow an edit.
fn settle(h: &mut Headless, app: &mut App<MockSide>) {
    let _ = h.frame(app, Vec::new());
    super::compass_support::settle(h, app);
}

/// Ctrl+Z, the contract's undo, then frames to follow it.
fn ctrl_z(h: &mut Headless, app: &mut App<MockSide>) {
    press(h, app, Key::Z, Modifiers::CTRL);
    settle(h, app);
}

/// The state a pick edits, and the undo depth.
fn state(app: &App<MockSide>) -> (u32, Plane, SliceFrame) {
    let s = app.snapshot();
    (s.history.undo_depth, s.sim.plane.clone(), s.sim.slice.frame)
}

/// Asserts the pick from `before` to `after` was one history entry, and `undone` the state before it.
fn check_one_entry(
    before: &(u32, Plane, SliceFrame),
    after: &(u32, Plane, SliceFrame),
    undone: &(u32, Plane, SliceFrame),
) {
    assert_eq!(after.0, before.0 + 1, "one history entry");
    assert_eq!(undone, before, "one Ctrl+Z undoes all of it");
}

/// The buttons' texts, H, third, V.
fn texts(h: &Headless, app: &App<MockSide>) -> [String; 3] {
    let d = drawing(h, app);
    assert_eq!(d.labels.len(), 3, "three labels: {:?}", d.labels);
    [
        d.labels[0].text.clone(),
        d.labels[1].text.clone(),
        d.labels[2].text.clone(),
    ]
}

/// Asserts the buttons read `want`, each centred on its edge's place, the scope placed there.
fn check_on_edges(h: &Headless, app: &App<MockSide>, want: [&str; 3]) {
    let iso = Iso::fit(square(h));
    assert_eq!(texts(h, app), want.map(str::to_owned));
    for (id, edge, text) in [
        (COMPASS_H, WIDTH_EDGE, want[0]),
        (COMPASS_D, DEPTH_EDGE, want[1]),
        (COMPASS_V, HEIGHT_EDGE, want[2]),
    ] {
        let at = edge_label(&iso, edge, text.to_owned(), false).at;
        let placed = app.keyboard.place_of(id).expect("placed").rect;
        assert!(
            (placed.center() - at).length() < 1e-3,
            "{id} at {:?}, its edge's label at {at:?}",
            placed.center()
        );
        assert!(
            placed.width() > 10.0 && placed.height() > 10.0,
            "{id} big enough to press: {placed:?}"
        );
    }
}

/// Asserts the button `id`, placed at `placed`, is its painted text's width `text_width` and the label size, each with
/// the padding round it.
fn check_padded(id: &str, placed: Rect, text_width: f32) {
    let pad = 2.0 * compass::AXIS_BUTTON_PAD;
    assert!(
        (placed.width() - (text_width + pad)).abs() < 1.0,
        "{id}'s width: {placed:?}"
    );
    assert!(
        (placed.height() - (compass::LABEL_SIZE + pad)).abs() < 0.5,
        "{id}'s height: {placed:?}"
    );
}

/// Asserts the drawing has corner numbers exactly where `shown` says.
fn check_numbers(d: &Drawing, shown: bool) {
    assert_eq!(!d.numbers.is_empty(), shown, "the numbers: {:?}", d.numbers);
}

#[test]
fn mock_cube_axis_buttons_sit_on_their_edges_in_both_modes() {
    let (mut app, mut h) = app_at(&plane(&view(0.0, 0.0, 0.0, 1.0), [0.0, 0.0, 0.0]));
    let want = ["H z_α", "D z_q3", "V z_β"];
    check_on_edges(&h, &app, want);
    let shapes = compass_shapes(&mut h, &mut app);
    check_painted(&shapes, &drawing(&h, &app));
    let tilt = drawing(&h, &app);
    check_numbers(&tilt, false);
    // Each button is its text and the padding round it, the text painted over it.
    let painted = super::compass_support::texts(&shapes);
    let mut sized = Vec::new();
    for (id, text) in [
        (COMPASS_H, want[0]),
        (COMPASS_D, want[1]),
        (COMPASS_V, want[2]),
    ] {
        let drawn = painted
            .iter()
            .find(|t| t.0 == text)
            .unwrap_or_else(|| panic!("{text} painted"));
        let placed = app.keyboard.place_of(id).expect("placed").rect;
        check_padded(id, placed, drawn.1.width());
        sized.push((id, placed, drawn.1.width()));
    }
    app.manifold.compass.mode = Touch::Slice;
    settle(&mut h, &mut app);
    check_on_edges(&h, &app, want);
    let slice = drawing(&h, &app);
    check_numbers(&slice, true);
    let shapes = compass_shapes(&mut h, &mut app);
    check_painted(&shapes, &drawing(&h, &app));
    rejects("H and V on each other's edges", || {
        check_on_edges(&h, &app, ["V z_β", "D z_q3", "H z_α"])
    });
    rejects("a button without its letter", || {
        check_on_edges(&h, &app, ["z_α", "D z_q3", "V z_β"])
    });
    for (id, placed, text_width) in sized {
        rejects("a button of its text alone, no padding", || {
            check_padded(
                id,
                Rect::from_center_size(placed.center(), vec2(text_width, compass::LABEL_SIZE)),
                text_width,
            )
        });
    }
    rejects("tilt's drawing, with no numbers, in slice mode", || {
        check_numbers(&tilt, true)
    });
    rejects("slice's drawing, with numbers, in tilt mode", || {
        check_numbers(&slice, false)
    });
}

/// Asserts each list holds the dimensions not on the other two, in order.
fn check_lists(v: &View, [h_list, v_list, d_list]: [&[usize]; 3]) {
    let all = |skip: [usize; 2]| -> Vec<usize> { (0..8).filter(|i| !skip.contains(i)).collect() };
    assert_eq!(h_list, all([v.b, v.d]), "H's list");
    assert_eq!(v_list, all([v.a, v.d]), "V's list");
    assert_eq!(d_list, all([v.a, v.b]), "D's list");
}

#[test]
fn mock_cube_axis_buttons_each_dropdown_lists_the_dimensions_not_on_the_other_two() {
    let (app, _h) = app_with((0.0, 0.0, 0.0), 1.0, frame(Z_Q3, Z_Q3, Z_Q3));
    let read = View::read(&app.snapshot().sim);
    let (h_list, v_list, d_list) = (
        choices(&read, Edge::H),
        choices(&read, Edge::V),
        choices(&read, Edge::D),
    );
    check_lists(&read, [&h_list, &v_list, &d_list]);
    // The keyboard's menus hold the same entries.
    let tree = app.keyboard.tree(Mode::Explore);
    for (id, entries, list) in [
        (COMPASS_H, COMPASS_H_ENTRIES, &h_list),
        (COMPASS_V, COMPASS_V_ENTRIES, &v_list),
        (COMPASS_D, COMPASS_D_ENTRIES, &d_list),
    ] {
        let got = tree.children(Some(id));
        check_entries(id, &got, entries, list);
        rejects("a menu missing its last entry", || {
            check_entries(id, &got[..got.len() - 1], entries, list)
        });
    }
    // A dimension not offered is no pick; nor is the one it already is.
    let sim = &app.snapshot().sim;
    for (edge, to) in [
        (Edge::H, Z_BETA),
        (Edge::H, Z_Q3),
        (Edge::H, Z_ALPHA),
        (Edge::V, Z_ALPHA),
        (Edge::V, Z_Q3),
        (Edge::V, Z_BETA),
        (Edge::D, Z_BETA),
        (Edge::D, Z_Q3),
    ] {
        check_no_pick(pick_edit(sim, edge, to, Shows::Normal), edge, to);
    }
    let mut with_v = h_list.clone();
    with_v.insert(1, read.b);
    rejects("a dropdown that offers V's dimension in H's list", || {
        check_lists(&read, [&with_v, &v_list, &d_list])
    });
    rejects("an offered dimension's pick", || {
        check_no_pick(pick_edit(sim, Edge::H, Z_Q0, Shows::Normal), Edge::H, Z_Q0)
    });
}

/// Asserts the menu `id`'s entries `got` are `entries` of the dimensions in `list`, in order.
fn check_entries(id: &str, got: &[&str], entries: [&str; 8], list: &[usize]) {
    let want: Vec<&str> = list.iter().map(|&i| entries[i]).collect();
    assert_eq!(got, want, "{id}'s entries");
}

/// Asserts `edit`, the pick of `to` on `edge`, is no edit.
fn check_no_pick(edit: Option<SetField>, edge: Edge, to: usize) {
    assert_eq!(edit, None, "{edge:?} to {to}");
}

/// Asserts the H pick `to` from `before` to `after`: `q₁ = σ e_to`, `q₂ = σ e_b`, so the tilts and `γ` are 0, `z₀` kept.
fn check_h_picked(before: &Plane, after: &Plane, to: usize, b: usize, sigma: f64) {
    assert_eq!(after.q1, axis(to, sigma), "q₁ ∝ e_to");
    assert_eq!(after.q2, axis(b, sigma), "q₂ on V's");
    assert_eq!(after.z0, before.z0, "z₀ kept");
}

#[test]
fn mock_cube_axis_buttons_picking_h_sets_the_pair_chart_following_and_one_undo() {
    let (mut app, mut h) = app_with((20.0, 10.0, 5.0), 0.5, frame(Z_Q3, Z_Q3, Z_Q3));
    let before = state(&app);
    // The scale read back off the tilted basis, which is 0.5 only to the platform's sin and cos; the pick keeps this
    // value exactly.
    let kept = View::read(&app.snapshot().sim);
    assert!(
        (kept.scale - 0.5).abs() < 1e-12,
        "the scale read: {}",
        kept.scale
    );
    let unpicked = (texts(&h, &app), frame_texts(&mut h, &mut app));
    click_scope(&mut h, &mut app, COMPASS_H);
    let _ = h.frame(&mut app, Vec::new());
    click_scope(&mut h, &mut app, COMPASS_H_ENTRIES[Z_Q0]);
    settle(&mut h, &mut app);
    let after = state(&app);
    check_h_picked(&before.1, &after.1, Z_Q0, Z_BETA, kept.scale);
    let read = View::read(&app.snapshot().sim);
    check_read_as_picked(&read, (Z_Q0, Z_BETA), &kept);
    let picked = texts(&h, &app);
    check_text(&picked[0], "H z_q0");
    // Chart's horizontal q₁ reads it.
    let rows = frame_texts(&mut h, &mut app);
    check_chart_row(&after.1.q1, &rows, "0.50·z_q0");
    ctrl_z(&mut h, &mut app);
    let undone = state(&app);
    check_one_entry(&before, &after, &undone);
    rejects("a pick that keeps the tilt", || {
        check_h_picked(&before.1, &before.1, Z_Q0, Z_BETA, kept.scale)
    });
    rejects("the new pair read at the old tilt", || {
        check_read_as_picked(&View { a: Z_Q0, ..kept }, (Z_Q0, Z_BETA), &kept)
    });
    rejects("the pair at another zoom", || {
        check_read_as_picked(&read.with_zoom(read.zoom() + 1.0), (Z_Q0, Z_BETA), &kept)
    });
    rejects("H's button left on its old dimension", || {
        check_text(&unpicked.0[0], "H z_q0")
    });
    rejects("Chart's row left on the old q₁", || {
        check_chart_row(&before.1.q1, &unpicked.1, "0.50·z_q0")
    });
    rejects("an undo that leaves the pick", || {
        check_one_entry(&before, &after, &after)
    });
    rejects("a pick that made no entry", || {
        check_one_entry(&before, &before, &undone)
    });
}

/// Asserts `read` is on the axes `(a, b)` with every angle 0, at `kept`'s zoom.
fn check_read_as_picked(read: &View, (a, b): (usize, usize), kept: &View) {
    assert_eq!(
        (read.a, read.b, read.tau1, read.tau2, read.gamma),
        (a, b, 0.0, 0.0, 0.0),
        "the new pair, every angle 0"
    );
    assert_eq!(read.zoom(), kept.zoom(), "the zoom kept");
}

/// Asserts a button's text.
fn check_text(got: &str, want: &str) {
    assert_eq!(got, want, "the button's text");
}

/// Asserts Chart's horizontal row reads `q1` as `want`, the frame's texts `rows` showing it.
fn check_chart_row(q1: &Latent, rows: &[String], want: &str) {
    assert_eq!(basis_text(q1), want);
    assert!(rows.iter().any(|t| t == want), "Chart's row: {rows:?}");
}

#[test]
fn mock_cube_axis_buttons_picking_v_and_a_chart_edit_move_v() {
    let (mut app, mut h) = app_with((0.0, 0.0, 0.0), 1.0, frame(Z_Q3, Z_Q3, Z_Q3));
    let before = state(&app);
    let unpicked = texts(&h, &app);
    let edit = pick_edit(&app.snapshot().sim, Edge::V, Z_Q2, Shows::Normal).expect("offered");
    app.set_field(edit);
    settle(&mut h, &mut app);
    let after = state(&app);
    check_v_picked(&after.1, Z_Q2, Z_ALPHA);
    let picked = texts(&h, &app);
    check_text(&picked[2], "V z_q2");
    ctrl_z(&mut h, &mut app);
    let undone = state(&app);
    check_undone(&undone, &before);
    // Chart: editing q₂ to e_q1 moves V to z_q1, as H and V are the axes the view reads.
    let sim = app.snapshot().sim.clone();
    app.set_field(plane_edit(&sim, (sim.plane.q1, axis(Z_Q1, 1.0))));
    settle(&mut h, &mut app);
    let edited = texts(&h, &app);
    check_text(&edited[2], "V z_q1");
    check_text(&edited[0], "H z_α");
    rejects("V left behind by a Chart edit", || {
        assert_eq!(texts(&h, &app)[2], "V z_β")
    });
    rejects("a V pick that left q₂", || {
        check_v_picked(&before.1, Z_Q2, Z_ALPHA)
    });
    rejects("a V pick that moved H too", || {
        check_v_picked(
            &Plane {
                q1: axis(Z_Q0, 1.0),
                ..after.1.clone()
            },
            Z_Q2,
            Z_ALPHA,
        )
    });
    rejects("V's button left on its old dimension", || {
        check_text(&unpicked[2], "V z_q2")
    });
    rejects("an undo that leaves the pick", || {
        check_undone(&after, &before)
    });
    rejects("V's button left by a Chart edit", || {
        check_text(&unpicked[2], "V z_q1")
    });
    // Control: a Chart edit of q₁ does move H.
    let sim = app.snapshot().sim.clone();
    app.set_field(plane_edit(&sim, (axis(Z_Q0, 1.0), sim.plane.q2)));
    settle(&mut h, &mut app);
    let h_moved = texts(&h, &app);
    rejects("H moved by a Chart edit of q₂", || {
        check_text(&h_moved[0], "H z_α")
    });
}

/// Asserts the V pick `to` set `q₂ = e_to` and kept `q₁ = e_h`, at scale 1.
fn check_v_picked(after: &Plane, to: usize, h: usize) {
    assert_eq!(after.q2, axis(to, 1.0), "q₂ ∝ e_to");
    assert_eq!(after.q1, axis(h, 1.0), "q₁ kept");
}

/// Asserts `got`, after one Ctrl+Z, is the state `before` the edit.
fn check_undone(got: &(u32, Plane, SliceFrame), before: &(u32, Plane, SliceFrame)) {
    assert_eq!(got, before, "one Ctrl+Z undoes it");
}

/// Asserts `read` is on the axes `(a, b)` at `τ₁` and `γ`, in degrees.
fn check_reading(read: &View, (a, b): (usize, usize), (tau1, gamma): (f64, f64)) {
    assert_eq!(
        (read.a, read.b),
        (a, b),
        "the axes, τ₁ = {tau1}, γ = {gamma}"
    );
    assert!(
        (read.tau1.to_degrees() - tau1).abs() < 1e-9,
        "τ₁ {} against {tau1}",
        read.tau1.to_degrees()
    );
    assert!(
        (read.gamma.to_degrees() - gamma).abs() < 1e-9,
        "γ {} against {gamma}",
        read.gamma.to_degrees()
    );
}

#[test]
fn mock_cube_axis_buttons_the_pair_the_other_way_round_reads_as_picked() {
    // H and V swapped by two picks: no turn of the preset whose axes they are, so it reads as picked, every angle 0.
    let (mut app, mut h) = app_with((0.0, 0.0, 0.0), 1.0, frame(Z_Q3, Z_Q3, Z_Q3));
    let unswapped = texts(&h, &app);
    swap_h_and_v(&mut h, &mut app);
    let swapped = View::read(&app.snapshot().sim);
    check_reading(&swapped, (Z_BETA, Z_ALPHA), (0.0, 0.0));
    let swapped_texts = texts(&h, &app);
    check_h_and_v(&swapped_texts, "H z_β", "V z_α");
    rejects("the buttons left on the preset's pair", || {
        check_h_and_v(&unswapped, "H z_β", "V z_α")
    });
    // The preset turned by 90°, a real turn, still reads as the preset.
    let turned = Plane {
        z0: [0.0; 8],
        q1: axis(Z_BETA, 1.0),
        q2: axis(Z_ALPHA, -1.0),
    };
    let turned = View::framed(&turned, Some(&frame(Z_Q3, Z_Q3, Z_Q3)));
    check_reading(&turned, (Z_ALPHA, Z_BETA), (0.0, 90.0));
    check_preset(&turned, Some(0));
    rejects("the swapped pair read as a turn of the preset", || {
        check_preset(&swapped, Some(0))
    });
    // And tilted, the swapped pair keeps its axes, past 45° too.
    let tilted = |tau: f64| {
        let (s, c) = tau.to_radians().sin_cos();
        let mut q1 = axis(Z_BETA, c);
        q1[Z_Q3] = s;
        Plane {
            z0: [0.0; 8],
            q1,
            q2: axis(Z_ALPHA, 1.0),
        }
    };
    for tau in [20.0, 60.0, 89.0] {
        let read = View::framed(&tilted(tau), Some(&frame(Z_Q3, Z_Q3, Z_Q3)));
        check_reading(&read, (Z_BETA, Z_ALPHA), (tau, 0.0));
    }
    rejects("the swapped pair read as the preset", || {
        check_reading(&swapped, (Z_ALPHA, Z_BETA), (0.0, 0.0))
    });
    rejects("the preset's real turn read at no angle", || {
        check_reading(&turned, (Z_ALPHA, Z_BETA), (0.0, 0.0))
    });
    rejects("a swapped pair's tilt read as another", || {
        let read = View::framed(&tilted(60.0), Some(&frame(Z_Q3, Z_Q3, Z_Q3)));
        check_reading(&read, (Z_BETA, Z_ALPHA), (20.0, 0.0))
    });
}

/// Asserts the buttons' texts `got` read `h` on H and `v` on V.
fn check_h_and_v(got: &[String; 3], h: &str, v: &str) {
    assert_eq!((got[0].as_str(), got[2].as_str()), (h, v), "H and V");
}

/// Asserts `read` is the preset `want`, or none.
fn check_preset(read: &View, want: Option<usize>) {
    assert_eq!(read.preset, want, "the preset: {read:?}");
}

/// H and V swapped by the picks: `H z_β`, `V z_α`, every angle 0.
fn swap_h_and_v(h: &mut Headless, app: &mut App<MockSide>) {
    for (edge, to) in [(Edge::H, Z_Q0), (Edge::V, Z_ALPHA), (Edge::H, Z_BETA)] {
        let edit = pick_edit(&app.snapshot().sim, edge, to, Shows::Normal).expect("offered");
        app.set_field(edit);
        settle(h, app);
    }
}

/// The view at scale 1 on `(a, b)`, in `f`, at these angles in degrees.
fn view_on((a, b): (usize, usize), f: &SliceFrame, (t1, t2, g): (f64, f64, f64)) -> View {
    let index = |i: u32| usize::try_from(i).expect("a dimension");
    View {
        preset: None,
        a,
        b,
        d: index(f.normal),
        x: index(f.tilt_x),
        y: index(f.tilt_y),
        ..view(t1, t2, g, 1.0)
    }
}

/// Asserts `plane` is `want`'s basis, and reading it in `f` keeps `want`'s axes and writes that basis back: an edit made
/// from the reading does not mirror the chart.
fn check_stays(plane: &Plane, f: &SliceFrame, want: &View) {
    let read = View::framed(plane, Some(f));
    assert_eq!((read.a, read.b), (want.a, want.b), "the axes: {read:?}");
    let (w1, w2) = want.basis();
    let (r1, r2) = read.basis();
    for (got, wanted, what) in [
        (&plane.q1, &w1, "q₁ stored"),
        (&plane.q2, &w2, "q₂ stored"),
        (&r1, &w1, "q₁ read back"),
        (&r2, &w2, "q₂ read back"),
    ] {
        for i in 0..8 {
            assert!(
                (got[i] - wanted[i]).abs() < 1e-12,
                "{what}[{i}]: {} against {}, wanting {want:?}",
                got[i],
                wanted[i]
            );
        }
    }
}

/// The edit the Up arrow makes on the angle `id`, `degrees` of it, with the keys' own [`adjust`], read from `app`'s
/// snapshot.
fn turn_key(app: &App<MockSide>, id: &'static str, degrees: f64) -> Vec<SetField> {
    let mut out = Out::default();
    let step = Adjust {
        scope: id,
        kind: StepKind::Angle,
        times: degrees,
        direction: Direction::Up,
    };
    adjust(&step, app.snapshot(), &mut Scratch::default(), &mut out);
    out.edits
}

/// R-459 G3: a pair picked the other way round stays that pair through the whole of `γ`'s range, and the next edit from
/// any reading of it keeps the chart's handedness: at `γ = 60°` a reading by the dominant axes gives `(z_α, z_β)` at
/// `γ = −30°`, whose [`View::basis`] is the stored one with `z_β`'s components negated.
#[test]
fn mock_cube_axis_buttons_a_swapped_pair_stays_editable_through_the_full_rotation() {
    // The views wanted are Lean each axis's (the helper `view`), both angles set at the end: the frame is Lean's too.
    let default = SliceFrame {
        tilt_map: engine::contract::sim_config::TiltMap::Lean,
        ..frame(Z_Q3, Z_Q3, Z_Q3)
    };
    let pair = (Z_BETA, Z_ALPHA);
    let (mut app, mut h) = app_with((0.0, 0.0, 0.0), 1.0, default);
    let unswapped = texts(&h, &app);
    swap_h_and_v(&mut h, &mut app);
    // With the keys: γ from 0 up to its end, one step at a time, each step made from the reading the last one left.
    for k in 1..=12 {
        let at = f64::from(k) * 15.0;
        for edit in turn_key(&app, GAMMA, 15.0) {
            app.set_field(edit);
        }
        settle(&mut h, &mut app);
        check_stays(
            &app.snapshot().sim.plane,
            &default,
            &view_on(pair, &default, (0.0, 0.0, at)),
        );
        check_h_and_v(&texts(&h, &app), "H z_β", "V z_α");
    }
    rejects("the buttons back on the preset's pair under a turn", || {
        check_h_and_v(&unswapped, "H z_β", "V z_α")
    });
    // Back down through 0 to the other end.
    for k in (-12..12).rev() {
        let at = f64::from(k) * 15.0;
        for edit in turn_key(&app, GAMMA, -15.0) {
            app.set_field(edit);
        }
        settle(&mut h, &mut app);
        check_stays(
            &app.snapshot().sim.plane,
            &default,
            &view_on(pair, &default, (0.0, 0.0, at)),
        );
    }
    // The finding's own place: γ = 60°, then a tilt and a turn, each from the last reading.
    app.set_field(basis_edit(
        view_on(pair, &default, (0.0, 0.0, 60.0)).basis(),
    ));
    settle(&mut h, &mut app);
    for (id, degrees, want) in [
        (TAU1, 10.0, (10.0, 0.0, 60.0)),
        (GAMMA, 5.0, (10.0, 0.0, 65.0)),
        (TAU2, -20.0, (10.0, -20.0, 65.0)),
    ] {
        for edit in turn_key(&app, id, degrees) {
            app.set_field(edit);
        }
        settle(&mut h, &mut app);
        check_stays(
            &app.snapshot().sim.plane,
            &default,
            &view_on(pair, &default, want),
        );
    }
    // Every rotation, at the tilts' ends too, in a frame of one target and of two.
    for f in [default, frame(Z_Q3, Z_Q3, Z_MU1)] {
        for (t1, t2) in [
            (0.0, 0.0),
            (20.0, -30.0),
            (90.0, 0.0),
            (0.0, -90.0),
            (90.0, 90.0),
        ] {
            for k in -36..=36 {
                let want = view_on(pair, &f, (t1, t2, f64::from(k) * 5.0));
                let (q1, q2) = want.basis();
                let plane = Plane {
                    z0: [0.0; 8],
                    q1,
                    q2,
                };
                check_stays(&plane, &f, &want);
            }
        }
    }
    // Every preset's pair swapped, in a frame holding neither axis: z_β's, or the default's where z_β is on the pair.
    for (a, b) in PRESETS {
        let pair = (b, a);
        let f = if a == Z_BETA || b == Z_BETA {
            default
        } else {
            frame(Z_BETA, Z_BETA, Z_BETA)
        };
        for k in -36..=36 {
            let want = view_on(pair, &f, (0.0, 0.0, f64::from(k) * 5.0));
            let (q1, q2) = want.basis();
            let plane = Plane {
                z0: [0.0; 8],
                q1,
                q2,
            };
            check_stays(&plane, &f, &want);
        }
    }
    // The chart mirrored: the swapped basis at 60° with z_β's components negated, the reading at −30° on (z_α, z_β).
    let mirrored = |want: &View| {
        let (q1, q2) = view_on((Z_ALPHA, Z_BETA), &default, (0.0, 0.0, -30.0)).basis();
        check_stays(
            &Plane {
                z0: [0.0; 8],
                q1,
                q2,
            },
            &default,
            want,
        );
    };
    let at_60 = view_on(pair, &default, (0.0, 0.0, 60.0));
    rejects("the chart mirrored at 60°", || mirrored(&at_60));
    let (q1, q2) = at_60.basis();
    let stored = Plane {
        z0: [0.0; 8],
        q1,
        q2,
    };
    rejects("the pair read the preset's way", || {
        check_stays(
            &stored,
            &default,
            &view_on((Z_ALPHA, Z_BETA), &default, (0.0, 0.0, -30.0)),
        )
    });
    rejects("the basis at another rotation", || {
        check_stays(
            &stored,
            &default,
            &view_on(pair, &default, (0.0, 0.0, 65.0)),
        )
    });
}

#[test]
fn mock_cube_axis_buttons_a_picked_pair_keeps_its_axes_past_45_degrees() {
    let f = frame(Z_Q3, Z_Q3, Z_MU1);
    let at = |t1: f64, t2: f64| View {
        preset: None,
        a: Z_Q0,
        b: Z_Q2,
        d: Z_Q3,
        x: Z_Q3,
        y: Z_MU1,
        ..view(t1, t2, 0.0, 1.0)
    };
    let read_at = |t1: f64, t2: f64| {
        let (q1, q2) = at(t1, t2).basis();
        View::framed(
            &Plane {
                z0: [0.0; 8],
                q1,
                q2,
            },
            Some(&f),
        )
    };
    for (t1, t2) in [
        (0.0, 0.0),
        (44.0, 10.0),
        (60.0, 70.0),
        (89.0, 89.0),
        (-70.0, 50.0),
    ] {
        check_tilted_pair(&read_at(t1, t2), (Z_Q0, Z_Q2), (t1, t2));
    }
    rejects("past 45°, a reading of the dominant axes", || {
        check_tilted_pair(
            &View {
                a: Z_Q3,
                ..read_at(60.0, 70.0)
            },
            (Z_Q0, Z_Q2),
            (60.0, 70.0),
        )
    });
    rejects("the pair read at another tilt", || {
        check_tilted_pair(&read_at(44.0, 10.0), (Z_Q0, Z_Q2), (60.0, 70.0))
    });
    // A basis leaving the pair and the targets is read by its dominant axes, as before.
    let mut q1: Latent = axis(Z_Q1, 0.8);
    q1[Z_Q2] = 0.2;
    q1[Z_Q0] = 0.1;
    let read = View::framed(
        &Plane {
            z0: [0.0; 8],
            q1,
            q2: axis(Z_MU1, 1.0),
        },
        Some(&f),
    );
    check_axes(&read, (Z_Q1, Z_MU1), "the dominant axes");
    let leaving = read;
    rejects("a basis leaving the pair, read on the pair", || {
        check_axes(&read_at(20.0, 10.0), (Z_Q1, Z_MU1), "the dominant axes")
    });
    // A vector all on the targets has nothing off them: the dominant axes too.
    let read = View::framed(
        &Plane {
            z0: [0.0; 8],
            q1: {
                let mut q = axis(Z_Q3, 0.6);
                q[Z_MU1] = 0.8;
                q
            },
            q2: {
                let mut q = axis(Z_Q0, 0.6);
                q[Z_Q2] = 0.8;
                q
            },
        },
        Some(&f),
    );
    check_axes(&read, (Z_MU1, Z_Q2), "nothing off the targets");
    rejects("a vector on the targets read as one leaving them", || {
        check_axes(&leaving, (Z_MU1, Z_Q2), "nothing off the targets")
    });
    // And one whose q₂ is all on q₁'s axis and the targets.
    let read = View::framed(
        &Plane {
            z0: [0.0; 8],
            q1: {
                let mut q = axis(Z_Q0, 0.6);
                q[Z_Q3] = 0.8;
                q
            },
            q2: {
                let mut q = axis(Z_Q0, 0.8);
                q[Z_MU1] = 0.6;
                q
            },
        },
        Some(&f),
    );
    check_first_axis(&read, Z_Q0);
    rejects("q₁ read on a target", || {
        check_first_axis(&View { a: Z_Q3, ..read }, Z_Q0)
    });
}

/// Asserts `read`'s first axis is `a`.
fn check_first_axis(read: &View, a: usize) {
    assert_eq!(read.a, a, "q₂ has nothing else off the targets: {read:?}");
}

/// Asserts `read` is on the axes `(a, b)`.
fn check_axes(read: &View, (a, b): (usize, usize), what: &str) {
    assert_eq!((read.a, read.b), (a, b), "{what}: {read:?}");
}

/// Asserts `read` is on the axes `(a, b)` at the tilts `(τ₁, τ₂)`, in degrees.
fn check_tilted_pair(read: &View, (a, b): (usize, usize), (t1, t2): (f64, f64)) {
    check_axes(read, (a, b), &format!("({t1}, {t2})"));
    assert!(
        (read.tau1.to_degrees() - t1).abs() < 1e-9,
        "τ₁ ({t1}, {t2})"
    );
    assert!(
        (read.tau2.to_degrees() - t2).abs() < 1e-9,
        "τ₂ ({t1}, {t2})"
    );
}

/// Asserts the view on the axes `(a, b)` at these angles, in `f`, reads back on `(a, b)` with its own angles.
fn check_reads_back((a, b): (usize, usize), f: SliceFrame, (t1, t2, g): (f64, f64, f64)) {
    let v = View {
        preset: None,
        a,
        b,
        d: usize::try_from(f.normal).expect("a dimension"),
        x: usize::try_from(f.tilt_x).expect("a dimension"),
        y: usize::try_from(f.tilt_y).expect("a dimension"),
        ..view(t1, t2, g, 1.0)
    };
    let (q1, q2) = v.basis();
    let read = View::framed(
        &Plane {
            z0: [0.0; 8],
            q1,
            q2,
        },
        Some(&f),
    );
    let at = format!("({t1}, {t2}, {g})");
    assert_eq!((read.a, read.b), (a, b), "{at}");
    for (got, want, what) in [
        (read.tau1, t1, "τ₁"),
        (read.tau2, t2, "τ₂"),
        (read.gamma, g, "γ"),
    ] {
        assert!((got.to_degrees() - want).abs() < 1e-9, "{what} {at}");
    }
}

/// R-459 G3: H and V move only with a pick or an edit in Chart, so no angle in the range reads another pair. At ±90° the
/// kept axis is only `cos 90°`, and at a rotation past 45° it is not the largest off the targets.
#[test]
fn mock_cube_axis_buttons_a_pair_keeps_its_axes_at_the_ends_of_the_range_and_under_a_turn() {
    let f = frame(Z_Q3, Z_Q3, Z_MU1);
    let angles = [
        (90.0, 0.0, 0.0),
        (-90.0, 0.0, 0.0),
        (0.0, 90.0, 0.0),
        (90.0, 90.0, 0.0),
        (-90.0, 45.0, 0.0),
        (90.0, -90.0, 30.0),
        (90.0, 0.0, 30.0),
        (30.0, 20.0, 60.0),
        (0.0, 0.0, 60.0),
        (0.0, 0.0, -120.0),
    ];
    for at in angles {
        check_reads_back((Z_Q0, Z_BETA), f, at);
        // A preset's axes, the other way round, are no turn of that preset (R-459 G3): the determinant says so at the
        // ends too, where it is only `cos² 90°`.
        check_reads_back((Z_BETA, Z_ALPHA), f, at);
        // And a preset stays that preset.
        check_reads_back((Z_ALPHA, Z_BETA), f, at);
    }
    // At the smallest zoom's scale too.
    let small = View {
        preset: None,
        a: Z_Q0,
        b: Z_BETA,
        d: Z_Q3,
        x: Z_Q3,
        y: Z_MU1,
        ..view(90.0, 90.0, 30.0, (-48.0_f64).exp2())
    };
    let (q1, q2) = small.basis();
    let read = View::framed(
        &Plane {
            z0: [0.0; 8],
            q1,
            q2,
        },
        Some(&f),
    );
    check_axes(&read, (Z_Q0, Z_BETA), "zoomed in");
    rejects("zoomed in, a pair read off its tilt's target", || {
        check_axes(&View { a: Z_Q3, ..read }, (Z_Q0, Z_BETA), "zoomed in")
    });
    rejects("a pair read as another's axes", || {
        check_reads_back((Z_Q0, Z_BETA), frame(Z_Q3, Z_Q3, Z_Q0), (90.0, 0.0, 0.0))
    });
}

/// The basis with `q₁` and `q₂` of the components given, each `(axis, value)`, in the frame `(z_q3, z_q3, z_μ1)`.
fn read_of(q1: &[(usize, f64)], q2: &[(usize, f64)]) -> View {
    let vector = |parts: &[(usize, f64)]| -> Latent {
        let mut v = [0.0; 8];
        for &(i, x) in parts {
            v[i] = x;
        }
        v
    };
    View::framed(
        &Plane {
            z0: [0.0; 8],
            q1: vector(q1),
            q2: vector(q2),
        },
        Some(&frame(Z_Q3, Z_Q3, Z_MU1)),
    )
}

#[test]
fn mock_cube_axis_buttons_the_frame_reading_cuts_at_their_boundaries() {
    let (s, c) = 60.0_f64.to_radians().sin_cos();
    // No component is rounding: the smallest off the pair and the targets leaves them, to its dominant axes, the first
    // on the target. Its square would read 0, so the test is on the component.
    let least = f64::MIN_POSITIVE;
    let kept = read_of(&[(Z_Q0, c), (Z_Q3, s)], &[(Z_Q2, 1.0)]);
    check_axes(&kept, (Z_Q0, Z_Q2), "on the pair and the targets");
    let left_q1 = read_of(&[(Z_Q0, c), (Z_Q3, s), (Z_Q1, least)], &[(Z_Q2, 1.0)]);
    check_axes(&left_q1, (Z_Q3, Z_Q2), "off them, by the least");
    let left_q2 = read_of(&[(Z_Q0, c), (Z_Q3, s)], &[(Z_Q2, 1.0), (Z_Q1, least)]);
    check_axes(&left_q2, (Z_Q3, Z_Q2), "off them on q₂");
    rejects("the least off them, kept on the pair", || {
        check_axes(&left_q1, (Z_Q0, Z_Q2), "on the pair and the targets")
    });
    rejects("on them, read as left", || {
        check_axes(&kept, (Z_Q3, Z_Q2), "off them, by the least")
    });
    // A preset's exact determinant: 0 is the preset. The least below it is a typed component. This basis has X on q₁,
    // which the pair the other way round cannot hold, so it reads as at 0 and as the least above it, its axes and its
    // angles not jumping. That is this basis's, not every one's with X != Y: with Y on q₁ the swap keeps the tilt, and
    // it jumps at 0 (the swaps pinned in `..._a_mirrored_basis_is_swapped_where_that_keeps_it`).
    let on = read_of(&[(Z_Q3, 1.0)], &[(Z_BETA, 1.0)]);
    check_preset(&on, Some(0));
    check_tau1(&on, 90.0);
    for component in [-least, least] {
        let near = read_of(&[(Z_ALPHA, component), (Z_Q3, 1.0)], &[(Z_BETA, 1.0)]);
        check_same_reading(&near, &on, component);
    }
    rejects("a reading jumping to another tilt", || {
        check_same_reading(
            &View {
                tau1: on.tau1 - 1e-6,
                ..on
            },
            &on,
            least,
        )
    });
    rejects("a reading jumping to another pair", || {
        check_same_reading(&View { a: Z_Q0, ..on }, &on, least)
    });
    // A preset's frame, exactly: all of it holds, whatever is on the targets.
    let within = read_of(&[(Z_ALPHA, 1.0)], &[(Z_BETA, 1.0), (Z_MU1, 0.5)]);
    check_preset(&within, Some(0));
    rejects("the preset at no tilt, read at τ₁ = 90°", || {
        check_tau1(&within, 90.0)
    });
    // Where no exact reading holds, a preset allows noise. Its determinant: 1e-12 of the total of 2 below 0.
    let noise = 1e-12;
    let on = read_of(
        &[(Z_ALPHA, -1.5e-12), (Z_Q3, 1.0), (Z_Q1, noise)],
        &[(Z_BETA, 1.0)],
    );
    check_preset(&on, Some(0));
    let off = read_of(
        &[(Z_ALPHA, -2.5e-12), (Z_Q3, 1.0), (Z_Q1, noise)],
        &[(Z_BETA, 1.0)],
    );
    check_preset(&off, None);
    rejects("past the rounding, read as the preset", || {
        check_preset(&off, Some(0))
    });
    rejects("within the rounding, read as no preset", || {
        check_preset(&on, None)
    });
    // And what leaves it: 1.5e-18 of the total of 2 holds, on either vector, and 2.5e-18 does not.
    let leak = 1.5e-18_f64.sqrt();
    let on_q2 = read_of(&[(Z_ALPHA, 1.0)], &[(Z_BETA, 1.0), (Z_Q1, leak)]);
    check_preset(&on_q2, Some(0));
    let on_q1 = read_of(&[(Z_ALPHA, 1.0), (Z_Q1, leak)], &[(Z_BETA, 1.0)]);
    check_preset(&on_q1, Some(0));
    let leak = 2.5e-18_f64.sqrt();
    let off = read_of(&[(Z_ALPHA, 1.0)], &[(Z_BETA, 1.0), (Z_Q1, leak)]);
    check_preset(&off, None);
    rejects("past the preset's cut, read as the preset", || {
        check_preset(&off, Some(0))
    });
    rejects("within the preset's cut, read as no preset", || {
        check_preset(&on_q2, None)
    });
    // The determinant, not its terms' sum: 0.36 − 0.64 is mirrored.
    let mirrored = read_of(
        &[(Z_ALPHA, 0.6), (Z_BETA, 0.8)],
        &[(Z_ALPHA, 0.8), (Z_BETA, 0.6)],
    );
    check_preset(&mirrored, None);
    rejects("a mirrored basis read as a turn of the preset", || {
        check_preset(&mirrored, Some(0))
    });
}

/// Asserts `read`'s `τ₁` is `degrees`.
fn check_tau1(read: &View, degrees: f64) {
    assert!(
        (read.tau1.to_degrees() - degrees).abs() < 1e-9,
        "τ₁ {} for {degrees}",
        read.tau1.to_degrees()
    );
}

/// Asserts `near`, the basis with `component` on a typed axis, reads as `on` does: its axes and its angles.
fn check_same_reading(near: &View, on: &View, component: f64) {
    assert_eq!((near.a, near.b), (on.a, on.b), "the axes at {component}");
    for (got, want, what) in [
        (near.tau1, on.tau1, "τ₁"),
        (near.tau2, on.tau2, "τ₂"),
        (near.gamma, on.gamma, "γ"),
    ] {
        assert!((got - want).abs() < 1e-9, "{what} at {component}");
    }
}

/// The largest difference, on any component, between `read`'s basis and `(q1, q2)`.
fn read_back_off(read: &View, q1: &Latent, q2: &Latent) -> f64 {
    let (p1, p2) = read.basis();
    (0..8)
        .map(|k| (p1[k] - q1[k]).abs().max((p2[k] - q2[k]).abs()))
        .fold(0.0, f64::max)
}

/// R-459 G3: a negative determinant is the pair the other way round where that order reads the basis back. Reading back
/// in neither order it stays as typed where that keeps strictly more of the tilt, a typed mirrored basis outside the
/// map's image keeping its tilt, and the view's own basis at another scale reading the same; otherwise, or with a target
/// on the wrong vector, it reads its dominant axes (R-705, `manifold_view_basis`).
#[test]
fn mock_cube_axis_buttons_a_mirrored_basis_is_swapped_where_that_keeps_it() {
    let vector = |parts: &[(usize, f64)]| -> Latent {
        let mut v = [0.0; 8];
        for &(i, x) in parts {
            v[i] = x;
        }
        v
    };
    // G3 is Lean each axis's rule, its angles within ±90°: under Tip as sheet, to ±180°, the basis as typed is a tilt of
    // 126.9° past the pole and reads so. The frames here are Lean's.
    let in_frame = |f: SliceFrame, q1: &[(usize, f64)], q2: &[(usize, f64)]| {
        View::framed(
            &Plane {
                z0: [0.0; 8],
                q1: vector(q1),
                q2: vector(q2),
            },
            Some(&SliceFrame {
                tilt_map: engine::contract::sim_config::TiltMap::Lean,
                ..f
            }),
        )
    };
    let (q1, q2) = ([(Z_ALPHA, -0.6), (Z_Q3, 0.8)], [(Z_BETA, 1.0)]);
    // X != Y: the swap would lose z_q3. The tilt is kept, on the axes as typed; only α's sign is lost.
    let tilt = 0.8_f64.atan2(0.6).to_degrees();
    let as_typed = in_frame(frame(Z_Q3, Z_Q3, Z_MU1), &q1, &q2);
    check_tilt_kept(&as_typed, tilt);
    // The view's own basis, at another scale, reads the same: the axes and the tilt where they were.
    let (p1, p2) = as_typed.with_zoom(1.0).basis();
    let rescaled = View::framed(
        &Plane {
            z0: [0.0; 8],
            q1: p1,
            q2: p2,
        },
        Some(&frame(Z_Q3, Z_Q3, Z_MU1)),
    );
    check_axes(&rescaled, (Z_ALPHA, Z_BETA), "rescaled");
    check_tau1(&rescaled, tilt);
    rejects("a swap that loses the tilt", || {
        assert_eq!((as_typed.a, as_typed.b), (Z_BETA, Z_ALPHA))
    });
    // X = Y: the swap holds it, exactly.
    let swapped = in_frame(frame(Z_Q3, Z_Q3, Z_Q3), &q1, &q2);
    check_swapped_tilt(&swapped, tilt);
    check_reads_basis(&swapped, &vector(&q1), &vector(&q2));
    rejects(
        "X != Y's reading, as typed, where the swap holds it",
        || check_swapped_tilt(&as_typed, tilt),
    );
    rejects("the reading as typed, which loses α's sign", || {
        check_reads_basis(&as_typed, &vector(&q1), &vector(&q2))
    });
    rejects("the swap's reading where X != Y loses z_q3", || {
        check_tilt_kept(&swapped, tilt)
    });
    rejects("a rescaled view that loses the tilt", || {
        check_tau1(
            &View {
                tau1: 0.0,
                ..rescaled
            },
            tilt,
        )
    });
    // X != Y with the tilt on the target the swap can hold: it reads back, so it is swapped.
    let (q1, q2) = ([(Z_ALPHA, -0.6), (Z_MU1, 0.8)], [(Z_BETA, 1.0)]);
    let read = in_frame(frame(Z_Q3, Z_Q3, Z_MU1), &q1, &q2);
    check_axes(&read, (Z_BETA, Z_ALPHA), "on the target the swap holds");
    check_reads_basis(&read, &vector(&q1), &vector(&q2));
    rejects("the same basis read in the order as typed", || {
        check_reads_basis(
            &View {
                a: Z_ALPHA,
                b: Z_BETA,
                ..read
            },
            &vector(&q1),
            &vector(&q2),
        )
    });
    // The read-back's cut, of a total of 2: 1.5e-18 of it left on z_q3 is the swap's noise, 2.5e-18 is not.
    let at = |left: f64| {
        in_frame(
            frame(Z_Q3, Z_Q3, Z_MU1),
            &[(Z_ALPHA, -1.0), (Z_Q3, left.sqrt())],
            &[(Z_BETA, 1.0)],
        )
    };
    check_axes(&at(1.5e-18), (Z_BETA, Z_ALPHA), "within");
    check_axes(&at(2.5e-18), (Z_ALPHA, Z_BETA), "past it");
    rejects("past the cut, read as the swap's noise", || {
        check_axes(&at(2.5e-18), (Z_BETA, Z_ALPHA), "within")
    });
    rejects("within the cut, read as past it", || {
        check_axes(&at(1.5e-18), (Z_ALPHA, Z_BETA), "past it")
    });
    // Neither order reads it back, each target on its own vector, and the swap would keep more of the tilt: the dominant
    // axes, which here are the swap's. A swap reads only where it reads back (R-705, R-459 G3, `manifold_view_basis`).
    let more = in_frame(
        frame(Z_Q3, Z_Q3, Z_MU1),
        &[(Z_ALPHA, 0.6), (Z_BETA, 0.8), (Z_Q3, 0.3)],
        &[(Z_ALPHA, 1.0), (Z_BETA, 0.2), (Z_MU1, 0.5)],
    );
    check_axes(&more, (Z_BETA, Z_ALPHA), "the dominant axes");
    // And a tie, no tilt to keep, reads its dominant axes, here the order as typed: the unequal lengths are no reading's,
    // so no read-back.
    let tie = in_frame(
        frame(Z_Q3, Z_Q3, Z_MU1),
        &[(Z_ALPHA, -0.6), (Z_BETA, 0.1)],
        &[(Z_ALPHA, 0.1), (Z_BETA, 1.0)],
    );
    check_axes(&tie, (Z_ALPHA, Z_BETA), "a tie's dominant axes");
    rejects("a tie swapped", || {
        check_axes(&tie, (Z_BETA, Z_ALPHA), "the other order")
    });
    rejects(
        "the basis that would keep more of the tilt, left as typed",
        || check_axes(&more, (Z_ALPHA, Z_BETA), "the order as typed"),
    );
}

/// Asserts `read`, of `(−0.6 e_α + 0.8 e_q3, e_β)` with X != Y, keeps the tilt `tilt` degrees on the axes as typed, and
/// only α's sign is lost from its basis.
fn check_tilt_kept(read: &View, tilt: f64) {
    check_axes(read, (Z_ALPHA, Z_BETA), "as typed");
    assert!((read.tau1.to_degrees() - tilt).abs() < 1e-9, "{read:?}");
    assert!(
        read.tau2.abs() < 1e-9 && read.gamma.abs() < 1e-9,
        "{read:?}"
    );
    let (p1, p2) = read.basis();
    assert!((p1[Z_Q3] - 0.8).abs() < 1e-12, "z_q3 kept: {p1:?}");
    assert!((p1[Z_ALPHA] - 0.6).abs() < 1e-12, "the sign is what goes");
    assert!((p2[Z_BETA] - 1.0).abs() < 1e-12, "{p2:?}");
}

/// Asserts `read`, of the same basis with X = Y, is the swap: `τ₂ = −tilt`, `γ = −90°`.
fn check_swapped_tilt(read: &View, tilt: f64) {
    check_axes(read, (Z_BETA, Z_ALPHA), "swapped");
    assert!((read.tau2.to_degrees() + tilt).abs() < 1e-9, "{read:?}");
    assert!((read.gamma.to_degrees() + 90.0).abs() < 1e-9, "{read:?}");
}

/// Asserts `read`'s basis is `(q1, q2)`.
fn check_reads_basis(read: &View, q1: &Latent, q2: &Latent) {
    assert!(read_back_off(read, q1, q2) < 1e-12, "{read:?}");
}

/// `tilted_axes`'s determinant is the difference of the products, not of a quotient: the basis below has `1 · 0.5 −
/// 0.5 · 2 = −0.5`, so it is mirrored, while `1 / 0.5 − 0.5 · 2` and `1 · 0.5 − 0.5 / 2` are both positive and would read
/// the pair as typed. Each target is on its own vector and neither order reads it back, and the swap would keep more of
/// the tilt, so it reads its dominant axes (R-459 G3), worked by hand from `View::in_frame`: on `(z_α, z_μ1)`, the target
/// `Y` being the axis and reading as `z_q3`, `γ = atan2(−2, 1)`, so `sin γ = −2/√5`, `cos γ = 1/√5`; `σ cos τ₁ = √5`,
/// `σ sin τ₁ = 0.3/√5`; `σ` read whole (R-705), counting the `1.5/√5` that `z_β` leaves on `σ u₁`; and on `q₂`'s side
/// `cos τ₂ ∝ 0.8`, `sin τ₂ ∝ −0.6/√5`.
#[test]
fn mock_cube_axis_buttons_a_mirrored_basis_is_told_by_its_determinant() {
    let read = read_of(
        &[(Z_ALPHA, 1.0), (Z_BETA, 0.5), (Z_Q3, 0.3)],
        &[(Z_ALPHA, 2.0), (Z_BETA, 0.5), (Z_MU1, 0.8)],
    );
    let check = |read: &View| {
        let root5 = 5.0_f64.sqrt();
        let (cos1, sin1) = (root5, 0.3 / root5);
        let stray = 1.5 / root5;
        assert_eq!((read.a, read.b), (Z_ALPHA, Z_MU1), "{read:?}");
        assert_eq!(read.preset, None, "{read:?}");
        for (got, want, what) in [
            (read.gamma, (-2.0_f64).atan2(1.0), "γ"),
            (read.scale, cos1.hypot(sin1).hypot(stray), "σ"),
            (read.tau1, sin1.atan2(cos1), "τ₁"),
            (read.tau2, (-0.6 / root5).atan2(0.8), "τ₂"),
        ] {
            assert!((got - want).abs() < 1e-12, "{what}: {got} for {want}");
        }
    };
    check(&read);
    // A mirrored basis that does read in the order as typed: the swap would lose its z_q3, so only the pair's assertion
    // is reached.
    let as_typed = read_of(&[(Z_ALPHA, -0.6), (Z_Q3, 0.8)], &[(Z_BETA, 1.0)]);
    assert_eq!((as_typed.a, as_typed.b), (Z_ALPHA, Z_BETA), "{as_typed:?}");
    rejects("the mirrored basis read in the order as typed", || {
        check(&as_typed)
    });
    // The same pair with another tilt: the pair's assertion holds, and the angles' do not.
    let other_tilt = read_of(
        &[(Z_ALPHA, 1.0), (Z_BETA, 0.5), (Z_Q3, 0.3)],
        &[(Z_ALPHA, 2.0), (Z_BETA, 0.5), (Z_MU1, 0.9)],
    );
    assert_eq!(
        (other_tilt.a, other_tilt.b),
        (Z_ALPHA, Z_MU1),
        "{other_tilt:?}"
    );
    rejects("the same pair with another tilt", || check(&other_tilt));
    rejects("the same axes at another turn", || {
        check(&View {
            gamma: read.gamma + 1e-6,
            ..read
        })
    });
}

/// The read-back's cut counts what the swap loses on `q₂` as it does what it loses on `q₁`, the other vector from
/// `..._a_mirrored_basis_is_swapped_where_that_keeps_it`'s cut, of a total of 2: what is left is on `q₂`'s `z_μ1`, which
/// the swap's `q₂ = u₁` cannot hold. A difference of the two vectors' losses would read this one back at any size.
#[test]
fn mock_cube_axis_buttons_the_read_back_counts_what_q2_loses() {
    let at = |left: f64| read_of(&[(Z_ALPHA, -1.0)], &[(Z_BETA, 1.0), (Z_MU1, left.sqrt())]);
    let pair = |read: View| (read.a, read.b);
    let check = |left: f64, want: (usize, usize)| {
        assert_eq!(pair(at(left)), want, "{left} left on q₂");
    };
    check(1.5e-18, (Z_BETA, Z_ALPHA));
    check(2.5e-18, (Z_ALPHA, Z_BETA));
    // Far past it, the order as typed holds the tilt: τ₂ is what is on z_μ1, turned by γ = −180° as q₁ = −e_α says.
    check(0.25, (Z_ALPHA, Z_BETA));
    let check_far = |read: &View| {
        assert!(
            (read.tau2 - (-0.5_f64).atan2(1.0)).abs() < 1e-12,
            "{read:?}"
        );
        assert!((read.gamma.abs() - PI).abs() < 1e-12, "{read:?}");
    };
    check_far(&at(0.25));
    rejects("within the cut, the swap's reading", || {
        check_far(&at(1.5e-18))
    });
    rejects("far past it, τ₂ read off z_μ1 unturned", || {
        check_far(&View {
            tau2: -(-0.5_f64).atan2(1.0),
            ..at(0.25)
        })
    });
    rejects("far past it, γ not turned", || {
        check_far(&View {
            gamma: 0.0,
            ..at(0.25)
        })
    });
    rejects("past the cut, read back as a swap", || {
        check(2.5e-18, (Z_BETA, Z_ALPHA))
    });
    rejects("within the cut, left as typed", || {
        check(1.5e-18, (Z_ALPHA, Z_BETA))
    });
}

#[test]
fn mock_cube_axis_buttons_picking_d_sets_the_normal_and_re_tilts_in_one_entry() {
    let (mut app, mut h) = app_with((20.0, 0.0, 0.0), 1.0, frame(Z_Q3, Z_Q3, Z_Q2));
    assert_eq!(
        texts(&h, &app)[1],
        "X z_q3",
        "τ₁ set: the third axis shows X"
    );
    // The button shows X while τ₁ is set: at rest in Slice mode it is D, the normal's.
    app.manifold.compass.mode = Touch::Slice;
    settle(&mut h, &mut app);
    let unpicked = texts(&h, &app);
    check_text(&unpicked[1], "D z_q3");
    let before = state(&app);
    click_scope(&mut h, &mut app, COMPASS_D);
    let _ = h.frame(&mut app, Vec::new());
    click_scope(&mut h, &mut app, COMPASS_D_ENTRIES[Z_MU1]);
    settle(&mut h, &mut app);
    let after = state(&app);
    let (s, c) = 20.0_f64.to_radians().sin_cos();
    let mut q1 = axis(Z_ALPHA, c);
    q1[Z_MU1] = s;
    check_d_picked(&before, &after, &q1);
    let picked = texts(&h, &app);
    check_text(&picked[1], "D z_μ1");
    ctrl_z(&mut h, &mut app);
    let undone = state(&app);
    check_one_entry(&before, &after, &undone);
    check_text(&texts(&h, &app)[1], "D z_q3");
    rejects("a D pick that moved nothing", || {
        check_d_picked(&before, &before, &q1)
    });
    rejects(
        "a D pick that moved the frame and left the plane in the old one",
        || check_d_picked(&before, &(after.0, before.1.clone(), after.2), &q1),
    );
    rejects("a D pick that moved Y with X", || {
        check_d_picked(
            &before,
            &(after.0, after.1.clone(), frame(Z_MU1, Z_MU1, Z_MU1)),
            &q1,
        )
    });
    rejects("D's button left on the old normal", || {
        check_text(&unpicked[1], "D z_μ1")
    });
    rejects("an undo that leaves D's button on the pick", || {
        check_text(&picked[1], "D z_q3")
    });
    // The control: the same pick as two edits, the frame then the basis, is two entries.
    let d0 = state(&app);
    app.set_field(frame_edit(frame(Z_MU1, Z_MU1, Z_Q2), None));
    app.set_field(frame_edit(
        frame(Z_MU1, Z_MU1, Z_Q2),
        Some((q1, after.1.q2)),
    ));
    settle(&mut h, &mut app);
    let d1 = state(&app);
    ctrl_z(&mut h, &mut app);
    let d2 = state(&app);
    rejects("a D pick that makes two entries", || {
        check_one_entry(&d0, &d1, &d2)
    });
}

/// Asserts the D pick of `z_μ1` from `before` to `after`, from `(z_q3, z_q3, z_q2)` at `τ₁ = 20°`: the normal and X
/// on `z_μ1`, Y kept, `q₁` re-tilted into it as `q1`, `q₂` and `z₀` kept.
fn check_d_picked(
    before: &(u32, Plane, SliceFrame),
    after: &(u32, Plane, SliceFrame),
    q1: &Latent,
) {
    let want = SliceFrame {
        tau1: 20.0,
        ..frame(Z_MU1, Z_MU1, Z_Q2)
    };
    assert_eq!(after.2, want, "X followed; Y kept");
    let off = q1
        .iter()
        .zip(&after.1.q1)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f64::max);
    assert!(off < 1e-15, "q₁ re-tilted into e_μ1: {:?}", after.1.q1);
    assert_eq!(after.1.q2, before.1.q2, "τ₂ is 0");
    assert_eq!(after.1.z0, before.1.z0, "z₀ kept");
}

/// The normal edit to `to` from the view at `(t1, t2)` on frame `(x, y)`: its normal and whether it carries a basis.
fn normal_edit_of(t1: f64, t2: f64, x: usize, y: usize, to: usize) -> Option<(usize, bool)> {
    use engine::contract::set_field::{Edit, SimField};
    let v = View {
        x,
        y,
        ..view(t1, t2, 0.0, 1.0)
    };
    normal_edit(&v, to).map(|e| match e.edit {
        Edit::Sim(SimField::SliceFrame { basis, frame }) => {
            (frame.normal as usize, basis.is_some())
        }
        other => panic!("not a frame edit: {other:?}"),
    })
}

/// No edit where `want` is `None`; otherwise an edit to normal `to` carrying a basis exactly where `want` says.
fn check_carries(got: Option<(usize, bool)>, to: usize, want: Option<bool>) {
    match (got, want) {
        (None, None) => {}
        (Some((normal, basis)), Some(want)) => {
            assert_eq!(normal, to, "the edit sets the picked normal");
            assert_eq!(
                basis, want,
                "a basis carried only where a follower is tilted"
            );
        }
        (got, want) => panic!("edit {got:?}, wanted basis presence {want:?}"),
    }
}

#[test]
fn mock_cube_axis_buttons_normal_edit_carries_the_basis_only_where_a_follower_is_tilted() {
    let carries = |t1: f64, t2: f64, x: usize, y: usize, to: usize, want: Option<bool>| {
        check_carries(normal_edit_of(t1, t2, x, y, to), to, want)
    };
    // None for the normal it is and for a dimension in the plane.
    carries(0.0, 0.0, Z_Q3, Z_Q3, Z_Q3, None);
    carries(0.0, 0.0, Z_Q3, Z_Q3, Z_ALPHA, None);
    carries(0.0, 0.0, Z_Q3, Z_Q3, Z_BETA, None);
    // Zero angles: the frame alone.
    carries(0.0, 0.0, Z_Q3, Z_Q3, Z_MU1, Some(false));
    // X follows, τ₁ set; Y follows, τ₂ set; a target that does not follow keeps the plane.
    carries(20.0, 0.0, Z_Q3, Z_Q2, Z_MU1, Some(true));
    carries(0.0, 15.0, Z_Q2, Z_Q3, Z_MU1, Some(true));
    carries(20.0, 0.0, Z_Q2, Z_Q3, Z_MU1, Some(false));
    carries(0.0, 15.0, Z_Q3, Z_Q2, Z_MU1, Some(false));
    carries(20.0, 15.0, Z_Q2, Z_Q0, Z_MU1, Some(false));
    // The controls: a wrong basis presence, a wrong normal, and an edit where there must be none.
    let tilted = normal_edit_of(20.0, 0.0, Z_Q3, Z_Q2, Z_MU1);
    rejects("a tilted follower's edit without its basis", || {
        check_carries(tilted.map(|(n, _)| (n, false)), Z_MU1, Some(true))
    });
    rejects("an untilted edit carrying a basis", || {
        check_carries(Some((Z_MU1, true)), Z_MU1, Some(false))
    });
    rejects("the edit to another normal", || {
        check_carries(tilted.map(|(_, b)| (Z_Q2, b)), Z_MU1, Some(true))
    });
    rejects("an edit for a dimension in the plane", || {
        check_carries(Some((Z_ALPHA, false)), Z_ALPHA, None)
    });
}

#[test]
fn mock_cube_axis_buttons_the_third_axis_dropdown_picks_the_target_it_shows() {
    use engine::contract::set_field::{Edit, SimField};
    let (app, _h) = app_with((20.0, 15.0, 0.0), 1.0, frame(Z_Q3, Z_Q3, Z_MU1));
    let sim = &app.snapshot().sim;
    let framed =
        |shows: Shows, to: usize| match pick_edit(sim, Edge::D, to, shows).expect("offered").edit {
            Edit::Sim(SimField::SliceFrame { frame, .. }) => frame,
            other => panic!("not a frame edit: {other:?}"),
        };
    check_routed(&framed);
    rejects("X's and Y's picks routed to each other's target", || {
        check_routed(&|shows: Shows, to: usize| {
            let swapped = match shows {
                Shows::X => Shows::Y,
                Shows::Y => Shows::X,
                Shows::Normal => Shows::Normal,
            };
            framed(swapped, to)
        })
    });
    rejects("D's pick routed to X", || {
        check_routed(&|shows: Shows, to: usize| {
            framed(
                if shows == Shows::Normal {
                    Shows::X
                } else {
                    shows
                },
                to,
            )
        })
    });
    rejects("X's pick routed to the normal", || {
        check_routed(&|shows: Shows, to: usize| {
            framed(
                if shows == Shows::X {
                    Shows::Normal
                } else {
                    shows
                },
                to,
            )
        })
    });
}

/// Asserts the third axis's pick of `z_q2` from the frame `(z_q3, z_q3, z_μ1)`, by `framed` the frame each pick sets,
/// moves the target or the normal the button shows, and only it.
fn check_routed(framed: &dyn Fn(Shows, usize) -> SliceFrame) {
    // At τ₁ = 20°, τ₂ = 15°, stored beside the basis and kept by the pick.
    let set = |f: SliceFrame| SliceFrame {
        tau1: 20.0,
        tau2: 15.0,
        ..f
    };
    assert_eq!(framed(Shows::X, Z_Q2), set(frame(Z_Q3, Z_Q2, Z_MU1)), "X's");
    assert_eq!(framed(Shows::Y, Z_Q2), set(frame(Z_Q3, Z_Q3, Z_Q2)), "Y's");
    assert_eq!(
        framed(Shows::Normal, Z_Q2),
        set(frame(Z_Q2, Z_Q2, Z_MU1)),
        "D's"
    );
}

#[test]
fn mock_cube_axis_buttons_a_plucker_steer_taking_d_moves_it_by_the_slice_axis_rule() {
    let (mut app, mut h) = app_with((0.0, 0.0, 0.0), 1.0, frame(Z_Q3, Z_Q3, Z_Q3));
    let before = state(&app);
    let unsteered = texts(&h, &app);
    app.manifold.compass.view = CompassView::Plucker;
    settle(&mut h, &mut app);
    let at = GridPlace::fit(square(&h)).cell_rect(Z_Q2, Z_Q3).center();
    for events in crate::capture::click(at) {
        let _ = h.frame(&mut app, events);
    }
    settle(&mut h, &mut app);
    let after = state(&app);
    let rule = slice_axis(Z_Q2, Z_Q3);
    assert_eq!(rule, Z_ALPHA, "the first axis the plane does not show");
    check_steered(&after, rule);
    app.manifold.compass.view = CompassView::Cube;
    settle(&mut h, &mut app);
    let steered = texts(&h, &app);
    check_steered_texts(&steered);
    ctrl_z(&mut h, &mut app);
    check_one_entry(&before, &after, &state(&app));
    rejects("a steer that leaves D in the plane", || {
        assert_eq!(after.2, frame(Z_Q3, Z_Q3, Z_Q3))
    });
    rejects("a steer that moved nothing", || {
        check_steered(&before, rule)
    });
    rejects("a steer that moved D and left the plane", || {
        check_steered(&(after.0, before.1.clone(), after.2), rule)
    });
    rejects("D moved, its target left in the plane", || {
        check_steered(&(after.0, after.1.clone(), frame(rule, Z_Q3, Z_Q3)), rule)
    });
    rejects("the buttons as before the steer", || {
        check_steered_texts(&unsteered)
    });
    // From the keyboard, Space on the cell cursor, the same rule.
    let sim = app.snapshot().sim.clone();
    check_no_cell(
        compass::views::steer_on(&sim, Z_Q3, Z_Q2),
        "the lower triangle is empty",
    );
    check_no_cell(
        compass::views::steer_on(&sim, Z_Q3, Z_Q3),
        "the diagonal is empty",
    );
    check_no_cell(compass::views::steer_on(&sim, 7, 8), "past the grid");
    let cell = compass::views::steer_on(&sim, 6, 7);
    assert!(cell.is_some());
    rejects("a cell of the upper triangle read as empty", || {
        check_no_cell(cell, "the upper triangle")
    });
}

/// Asserts the steer onto `(z_q2, z_q3)` from `(z_q3, z_q3, z_q3)` left `after`: the normal and both targets on `rule`,
/// the plane on the cell's axes.
fn check_steered(after: &(u32, Plane, SliceFrame), rule: usize) {
    assert_eq!(
        after.2,
        frame(rule, rule, rule),
        "D moved, a target with it"
    );
    assert_eq!(after.1.q1, axis(Z_Q2, 1.0));
    assert_eq!(after.1.q2, axis(Z_Q3, 1.0));
}

/// Asserts the buttons after that steer: H and V on the cell's axes, D on the rule's.
fn check_steered_texts(got: &[String; 3]) {
    assert_eq!(got, &["H z_q2", "D z_α", "V z_q3"]);
}

/// Asserts no cell steers: `got` is `None`.
fn check_no_cell<T: std::fmt::Debug>(got: Option<T>, what: &str) {
    assert!(got.is_none(), "{what}: {got:?}");
}

#[test]
fn mock_cube_axis_buttons_locked_a_pick_turns_about_the_pin() {
    let (mut app, mut h) = app_with((0.0, 0.0, 0.0), 0.5, frame(Z_Q3, Z_Q3, Z_Q3));
    let sim = app.snapshot().sim.clone();
    let anchor = crate::explore::manifold_view::point(&sim.plane, 0.75, 0.5);
    app.set_field(lock_edit(Lock {
        locked: true,
        z_locked: anchor,
    }));
    settle(&mut h, &mut app);
    click_scope(&mut h, &mut app, COMPASS_H);
    let _ = h.frame(&mut app, Vec::new());
    click_scope(&mut h, &mut app, COMPASS_H_ENTRIES[Z_Q0]);
    settle(&mut h, &mut app);
    let after = app.snapshot().sim.plane.clone();
    check_turned_about_the_pin(&sim.plane, &after, &anchor);
    rejects("a pick turned about the centre, the pin displaced", || {
        check_turned_about_the_pin(
            &sim.plane,
            &Plane {
                z0: sim.plane.z0,
                ..after.clone()
            },
            &anchor,
        )
    });
    rejects("a pick that turned nothing", || {
        check_turned_about_the_pin(&sim.plane, &sim.plane, &anchor)
    });
    rejects("the pin's chart point moved along the new q₁", || {
        let mut slid = after.clone();
        for (z, q) in slid.z0.iter_mut().zip(after.q1) {
            *z += 0.1 * q;
        }
        check_turned_about_the_pin(&sim.plane, &slid, &anchor)
    });
}

/// Asserts the locked H pick of `z_q0` turned `before` to `after` about the pin `anchor`, at chart point `(0.75, 0.5)`:
/// `q₁ = 0.5 e_q0`, the anchor at the same chart point, the centre moved.
fn check_turned_about_the_pin(before: &Plane, after: &Plane, anchor: &Latent) {
    assert_eq!(after.q1, axis(Z_Q0, 0.5));
    let (s, t) = crate::explore::manifold_view::chart_coords(after, anchor).expect("a plane");
    assert!(
        (s - 0.75).abs() < 1e-12 && (t - 0.5).abs() < 1e-12,
        "the anchor's chart point kept: ({s}, {t})"
    );
    assert_ne!(after.z0, before.z0, "the centre moved about the pin");
}

/// Tab onto the Compass, Enter in, onto the compass.
fn into_compass(h: &mut Headless, app: &mut App<MockSide>) {
    for key in [Key::Tab; 5] {
        press(h, app, key, NONE);
    }
    press(h, app, Key::Enter, NONE);
    assert_eq!(focus(app), [COMPASS, COMPASS_VIEW]);
}

#[test]
fn mock_cube_axis_buttons_keyboard_tab_enter_right_to_h_enter_down_enter_picks() {
    let (mut app, mut h) = app_with((0.0, 0.0, 0.0), 1.0, frame(Z_Q3, Z_Q3, Z_Q3));
    into_compass(&mut h, &mut app);
    let on_view = path(&app);
    for id in [
        COMPASS_TILT,
        COMPASS_SLICE,
        COMPASS_CUBE,
        COMPASS_PLUCKER,
        COMPASS_JACOBI,
        COMPASS_SHAPE,
        COMPASS_H,
    ] {
        press(&mut h, &mut app, Key::ArrowRight, NONE);
        check_path(&path(&app), &[COMPASS, id], "→ along the siblings");
    }
    rejects("→ that stays on the view", || {
        check_path(&on_view, &[COMPASS, COMPASS_TILT], "→ along the siblings")
    });
    let before = state(&app);
    let on_h = path(&app);
    press(&mut h, &mut app, Key::Enter, NONE);
    let opened = path(&app);
    check_path(
        &opened,
        &[COMPASS, COMPASS_H, COMPASS_H_ENTRIES[Z_ALPHA]],
        "Enter opens it, on its first entry",
    );
    // Esc closes it unchanged.
    press(&mut h, &mut app, Key::Escape, NONE);
    let closed = (path(&app), state(&app));
    check_path(&closed.0, &[COMPASS, COMPASS_H], "Esc closes it");
    check_undone(&closed.1, &before);
    press(&mut h, &mut app, Key::Enter, NONE);
    press(&mut h, &mut app, Key::ArrowDown, NONE);
    let down = path(&app);
    check_path(&down, &[COMPASS, COMPASS_H, COMPASS_H_ENTRIES[Z_Q0]], "↓");
    press(&mut h, &mut app, Key::Enter, NONE);
    let back = path(&app);
    check_path(&back, &[COMPASS, COMPASS_H], "back on the button");
    let back_mode = app.view.focus.mode;
    check_navigating(back_mode);
    settle(&mut h, &mut app);
    let after = state(&app);
    let picked = texts(&h, &app);
    check_key_pick(&before, &after, &picked);
    ctrl_z(&mut h, &mut app);
    check_undone(&state(&app), &before);
    rejects("Enter that leaves the menu closed", || {
        check_path(
            &on_h,
            &[COMPASS, COMPASS_H, COMPASS_H_ENTRIES[Z_ALPHA]],
            "Enter opens it, on its first entry",
        )
    });
    rejects("Esc that leaves the menu open", || {
        check_path(&opened, &[COMPASS, COMPASS_H], "Esc closes it")
    });
    rejects("↓ that stays on the first entry", || {
        check_path(&opened, &[COMPASS, COMPASS_H, COMPASS_H_ENTRIES[Z_Q0]], "↓")
    });
    rejects(
        "Enter on an entry that leaves the focus in the menu",
        || check_path(&down, &[COMPASS, COMPASS_H], "back on the button"),
    );
    rejects("Enter on an entry that picks nothing", || {
        check_key_pick(&before, &closed.1, &picked)
    });
    // V and D, then nothing more: → stops on the last sibling.
    press(&mut h, &mut app, Key::ArrowRight, NONE);
    let on_v = path(&app);
    check_path(&on_v, &[COMPASS, COMPASS_V], "→ onto V");
    press(&mut h, &mut app, Key::ArrowRight, NONE);
    check_path(&path(&app), &[COMPASS, COMPASS_D], "→ onto D");
    press(&mut h, &mut app, Key::ArrowRight, NONE);
    check_path(
        &path(&app),
        &[COMPASS, COMPASS_D],
        "D is last with no badge",
    );
    rejects("→ that stays on V", || {
        check_path(&on_v, &[COMPASS, COMPASS_D], "→ onto D")
    });
    rejects("→ past the last sibling", || {
        check_path(
            &[COMPASS.to_owned(), COMPASS_BADGE.to_owned()],
            &[COMPASS, COMPASS_D],
            "D is last with no badge",
        )
    });
    // A D pick from the keyboard, in Tilt with both angles 0: the normal.
    let unpicked = app.snapshot().sim.slice.frame;
    press(&mut h, &mut app, Key::Enter, NONE);
    for _ in 0..4 {
        press(&mut h, &mut app, Key::ArrowDown, NONE);
    }
    check_path(
        &path(&app),
        &[COMPASS, COMPASS_D, COMPASS_D_ENTRIES[Z_MU1]],
        "four ↓ in D's menu",
    );
    press(&mut h, &mut app, Key::Enter, NONE);
    settle(&mut h, &mut app);
    let d_picked = app.snapshot().sim.slice.frame;
    check_frame(d_picked, frame(Z_MU1, Z_MU1, Z_MU1));
    rejects("a D pick from the keys that left the frame", || {
        check_frame(unpicked, frame(Z_MU1, Z_MU1, Z_MU1))
    });
    // A V pick too: its menu opens on z_β, V's own, so ↓ onto z_q0 and Enter.
    press(&mut h, &mut app, Key::ArrowLeft, NONE);
    check_path(&path(&app), &[COMPASS, COMPASS_V], "← onto V");
    let v_unpicked = state(&app);
    press(&mut h, &mut app, Key::Enter, NONE);
    let v_opened = path(&app);
    check_path(
        &v_opened,
        &[COMPASS, COMPASS_V, COMPASS_V_ENTRIES[Z_BETA]],
        "V's menu on its first entry",
    );
    press(&mut h, &mut app, Key::ArrowDown, NONE);
    check_path(
        &path(&app),
        &[COMPASS, COMPASS_V, COMPASS_V_ENTRIES[Z_Q0]],
        "↓ in V's menu",
    );
    press(&mut h, &mut app, Key::Enter, NONE);
    settle(&mut h, &mut app);
    let v_picked = state(&app);
    check_key_v_pick(&v_unpicked, &v_picked);
    rejects("a V pick from the keys that changed nothing", || {
        check_key_v_pick(&v_unpicked, &v_unpicked)
    });
    rejects("a V pick from the keys that made no entry", || {
        check_key_v_pick(&v_unpicked, &(v_unpicked.0, v_picked.1.clone(), v_picked.2))
    });
    rejects("Enter on V that leaves its menu closed", || {
        check_path(
            &on_v,
            &[COMPASS, COMPASS_V, COMPASS_V_ENTRIES[Z_BETA]],
            "V's menu on its first entry",
        )
    });
    // Control: Enter on the compass itself is interaction mode, which a pick must not leave.
    app.view.focus.path = vec![COMPASS.to_owned(), COMPASS_VIEW.to_owned()];
    app.view.focus.mode = KeyMode::Navigation;
    press(&mut h, &mut app, Key::Enter, NONE);
    let interacting = app.view.focus.mode;
    rejects("a pick that leaves interaction mode", || {
        check_navigating(interacting)
    });
}

/// Asserts the focus `mode` is navigation mode.
fn check_navigating(mode: KeyMode) {
    assert_eq!(mode, KeyMode::Navigation);
}

/// Asserts the keys' V pick of `z_q0` from `before` to `after` at scale 1: `q₂ = e_q0`, one entry.
fn check_key_v_pick(before: &(u32, Plane, SliceFrame), after: &(u32, Plane, SliceFrame)) {
    assert_eq!(after.1.q2, axis(Z_Q0, 1.0), "picked");
    assert_eq!(after.0, before.0 + 1, "one entry");
}

/// `ViewUI`'s focus path, owned.
fn path(app: &App<MockSide>) -> Vec<String> {
    focus(app).into_iter().map(str::to_owned).collect()
}

/// Asserts the focus path `got` is `want`.
fn check_path(got: &[String], want: &[&str], what: &str) {
    assert_eq!(got, want, "{what}");
}

/// Asserts the slice frame `got` is `want`.
fn check_frame(got: SliceFrame, want: SliceFrame) {
    assert_eq!(got, want, "the slice frame");
}

/// Asserts the keys' H pick of `z_q0` from `before` to `after` at scale 1: `q₁ = e_q0`, H's button on it, one entry.
fn check_key_pick(
    before: &(u32, Plane, SliceFrame),
    after: &(u32, Plane, SliceFrame),
    texts: &[String; 3],
) {
    assert_eq!(after.1.q1, axis(Z_Q0, 1.0), "picked");
    check_text(&texts[0], "H z_q0");
    assert_eq!(after.0, before.0 + 1);
}

#[test]
fn mock_cube_axis_buttons_are_the_cube_views_siblings_and_leave_with_it() {
    let (mut app, mut h) = app_with((20.0, 15.0, 0.0), 1.0, frame(Z_Q3, Z_Q3, Z_MU1));
    let siblings = |app: &App<MockSide>| -> Vec<String> {
        app.keyboard
            .tree(Mode::Explore)
            .children(Some(COMPASS))
            .iter()
            .map(|s| (*s).to_owned())
            .collect()
    };
    let cube = [
        COMPASS_VIEW,
        COMPASS_TILT,
        COMPASS_SLICE,
        COMPASS_CUBE,
        COMPASS_PLUCKER,
        COMPASS_JACOBI,
        COMPASS_SHAPE,
        COMPASS_H,
        COMPASS_V,
        COMPASS_D,
        COMPASS_BADGE,
    ];
    let shown = siblings(&app);
    check_siblings(&shown, &cube, "the badge last while it is shown");
    // The third axis's breadcrumb name follows what it shows.
    let label = |app: &App<MockSide>| {
        app.keyboard
            .tree(Mode::Explore)
            .get(COMPASS_D)
            .map(|s| s.label)
    };
    let tilted = label(&app);
    check_label(tilted, "X");
    // A focus on H when the mouse picks a grid view moves to that view's button.
    app.view.focus.path = vec![COMPASS.to_owned(), COMPASS_H.to_owned()];
    let on_h = path(&app);
    app.manifold.compass.view = CompassView::Jacobi;
    settle(&mut h, &mut app);
    let in_grid = siblings(&app);
    let grid_label = label(&app);
    check_siblings(&in_grid, &cube[..7], "none of them in a grid view");
    check_path(
        &path(&app),
        &[COMPASS, COMPASS_JACOBI],
        "onto the grid view's button",
    );
    rejects("H left focused in a grid view", || {
        check_path(
            &on_h,
            &[COMPASS, COMPASS_JACOBI],
            "onto the grid view's button",
        )
    });
    rejects("the axis buttons kept in a grid view", || {
        check_siblings(&shown, &cube[..7], "none of them in a grid view")
    });
    // Back on the Cube, they come back in order.
    app.manifold.compass.view = CompassView::Cube;
    settle(&mut h, &mut app);
    check_siblings(&siblings(&app), &cube, "back on the Cube");
    rejects("the axis buttons not back on the Cube", || {
        check_siblings(&in_grid, &cube, "back on the Cube")
    });
    // The badge goes when an angle does; a focus on it moves to D.
    app.view.focus.path = vec![COMPASS.to_owned(), COMPASS_BADGE.to_owned()];
    app.view.focus.mode = KeyMode::Interaction;
    let on_badge = (path(&app), app.view.focus.mode);
    let v = View {
        y: Z_MU1,
        ..view(20.0, 0.0, 0.0, 1.0)
    };
    app.set_field(crate::explore::manifold_view::basis_edit(v.basis()));
    settle(&mut h, &mut app);
    check_siblings(&siblings(&app), &cube[..10], "no badge");
    let moved = (path(&app), app.view.focus.mode);
    check_moved_to_d(&moved);
    rejects("a focus left on the gone badge", || {
        check_moved_to_d(&on_badge)
    });
    // A focus elsewhere, and a whole path in the compass, stay where they are.
    app.view.focus.path = vec![COMPASS.to_owned(), COMPASS_V.to_owned()];
    let _ = h.frame(&mut app, Vec::new());
    check_path(&path(&app), &[COMPASS, COMPASS_V], "V stays");
    rejects("V's focus moved to D", || {
        check_path(&moved.0, &[COMPASS, COMPASS_V], "V stays")
    });
    app.view.focus.path = vec!["figure".to_owned(), "gone".to_owned()];
    let _ = h.frame(&mut app, Vec::new());
    let elsewhere = path(&app);
    check_outside(&elsewhere);
    rejects("a focus outside moved into the compass", || {
        check_outside(&moved.0)
    });
    rejects("no breadcrumb name", || check_label(grid_label, "X"));
    rejects("the badge kept as a sibling with no badge", || {
        assert_eq!(siblings(&app), cube)
    });
    // Control: in Slice mode the third axis shows D, its breadcrumb with it.
    app.manifold.compass.mode = Touch::Slice;
    settle(&mut h, &mut app);
    let sliced = label(&app);
    rejects("the third axis's breadcrumb as D while it shows X", || {
        check_label(sliced, "X")
    });
}

/// Asserts the compass's siblings `got` are `want`.
fn check_siblings(got: &[String], want: &[&str], what: &str) {
    assert_eq!(got, want, "{what}");
}

/// Asserts the third axis's breadcrumb name.
fn check_label(got: Option<&str>, want: &str) {
    assert_eq!(got, Some(want), "the third axis's breadcrumb");
}

/// Asserts a focus on the gone badge moved to D, in navigation mode.
fn check_moved_to_d((at, mode): &(Vec<String>, KeyMode)) {
    check_path(at, &[COMPASS, COMPASS_D], "onto D");
    assert_eq!(*mode, KeyMode::Navigation);
}

/// Asserts a focus outside the compass stayed outside it.
fn check_outside(at: &[String]) {
    assert_eq!(at[0], "figure", "not the compass's to move");
}

mod cube_dropdowns {
    use crate::app::App;
    use crate::capture::{FORMAT, PIXELS_PER_POINT, SIZE};
    use crate::explore::compass::physical::{Decoder, Matrix};
    use crate::explore::compass::views::{CompassView, GridPlace};
    use crate::explore::compass::{self};
    use crate::explore::manifold_view::{Touch, View, AXES, TAU1, TAU2, Z0_HALF_RANGE};
    use crate::explore::{COMPASS, COMPASS_SLICE, COMPASS_TILT, COMPASS_VIEW};
    use crate::headless::Headless;
    use crate::layout::Layout;
    use crate::mock::MockEngine;
    use crate::side::MockSide;
    use eframe::egui::accesskit::Role;
    use eframe::egui::{self, Color32, Event, Key, Modifiers, PointerButton, Pos2, Rect, Vec2};
    use engine::contract::log::Source;
    use engine::contract::set_field::{Edit, SetField, SimField};
    use engine::contract::sim_config::{Lock, SliceFrame, TiltMap};
    use engine::contract::snapshot::Snapshot;
    use engine::contract::view_ui::{KeyMode, Mode};

    type Z = [f64; 8];
    type P3 = [f64; 3];

    const NONE: Modifiers = Modifiers::NONE;
    /// A key no command binds: pressed only to turn keyboard navigation on.
    const UNBOUND: Key = Key::F12;
    const ALPHA: usize = 0;
    const BETA: usize = 1;
    const Q0: usize = 2;
    const Q1: usize = 3;
    const Q2: usize = 4;
    const Q3: usize = 5;
    const MU1: usize = 6;
    const MU2: usize = 7;
    const BADGE: &str = "4D: see Plücker";

    const WIDTH_EDGE: (P3, P3) = ([-1.0, -1.0, 1.0], [1.0, -1.0, 1.0]);
    const DEPTH_EDGE: (P3, P3) = ([1.0, -1.0, -1.0], [1.0, -1.0, 1.0]);
    const HEIGHT_EDGE: (P3, P3) = ([-1.0, -1.0, 1.0], [-1.0, 1.0, 1.0]);

    /// Asserts that `check` panics: the check can fail.
    fn rejects(what: &str, check: impl FnOnce()) {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check));
        assert!(
            outcome.is_err(),
            "the check passed on {what}, which it must reject"
        );
    }

    fn e(i: usize, k: f64) -> Z {
        std::array::from_fn(|j| if j == i { k } else { 0.0 })
    }

    fn add(a: &Z, k: f64, b: &Z) -> Z {
        std::array::from_fn(|i| a[i] + k * b[i])
    }

    fn scaled(a: &Z, k: f64) -> Z {
        a.map(|x| x * k)
    }

    fn close(a: &Z, b: &Z, tol: f64) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() <= tol)
    }

    /// The frame on `normal`, `x` and `y`, under Lean each axis: this file's map is Lean each axis, its ±90° slider ends with
    /// it, today's default being Tip as sheet.
    fn frame(normal: usize, x: usize, y: usize) -> SliceFrame {
        SliceFrame {
            normal: normal as u32,
            tilt_x: x as u32,
            tilt_y: y as u32,
            tilt_map: TiltMap::Lean,
            ..SliceFrame::along(0)
        }
    }

    /// Map: `u₁ = cos τ₁ e_a + sin τ₁ e_X`, `u₂ = cos τ₂ e_b + sin τ₂ e_Y`, turned by γ, scale σ. Degrees.
    #[allow(clippy::too_many_arguments)] // the map's own eight arguments
    fn map(a: usize, b: usize, x: usize, y: usize, t1: f64, t2: f64, g: f64, s: f64) -> (Z, Z) {
        let (t1, t2, g) = (t1.to_radians(), t2.to_radians(), g.to_radians());
        let u1 = add(&e(a, t1.cos()), t1.sin(), &e(x, 1.0));
        let u2 = add(&e(b, t2.cos()), t2.sin(), &e(y, 1.0));
        (
            scaled(&add(&scaled(&u1, g.cos()), g.sin(), &u2), s),
            scaled(&add(&scaled(&u2, g.cos()), -g.sin(), &u1), s),
        )
    }

    // --- this file's own drawing ------------------------------------------------------------------------------------------

    /// Projection, fitted to the compass's square.
    #[derive(Clone, Copy)]
    struct Iso {
        cx: f64,
        cy: f64,
        s: f64,
    }

    fn iso() -> Iso {
        let sq = compass::square(layout().compass);
        let (w, h) = (f64::from(sq.width()), f64::from(sq.height()));
        Iso {
            cx: f64::from(sq.center().x),
            cy: f64::from(sq.center().y),
            s: (0.78 * w / (2.0 * 3f64.sqrt())).min(0.78 * h / 4.0),
        }
    }

    impl Iso {
        fn at(&self, [x, y, z]: P3) -> [f64; 2] {
            [
                self.cx + self.s * 3f64.sqrt() / 2.0 * (x - z),
                self.cy + self.s * (0.5 * (x + z) - y),
            ]
        }
    }

    /// Where an edge's label goes: centred on it, pushed 20 points outward from the cube's centre.
    fn label_at(iso: &Iso, edge: (P3, P3)) -> Pos2 {
        let (a, b) = (iso.at(edge.0), iso.at(edge.1));
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = dx.hypot(dy);
        let m = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        let (mut px, mut py) = (-dy / len, dx / len);
        if (m[0] - iso.cx) * px + (m[1] - iso.cy) * py < 0.0 {
            (px, py) = (-px, -py);
        }
        egui::pos2((m[0] + 20.0 * px) as f32, (m[1] + 20.0 * py) as f32)
    }

    fn cross(a: P3, b: P3) -> P3 {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    }

    fn dot3(a: P3, b: P3) -> f64 {
        a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
    }

    /// The plane of `(q₁, q₂)` through `p`, cut with `[−1, 1]³`: the crossings of the twelve edges, as a set.
    fn cross_section(q1: P3, q2: P3, p: P3) -> Vec<P3> {
        let n = cross(q1, q2);
        let off = dot3(n, p);
        let mut out: Vec<P3> = Vec::new();
        let corner =
            |m: u32| -> P3 { std::array::from_fn(|k| if m >> k & 1 == 1 { 1.0 } else { -1.0 }) };
        for m in 0..8u32 {
            for k in 0..3 {
                if m >> k & 1 == 1 {
                    continue;
                }
                let (a, b) = (corner(m), corner(m | 1 << k));
                let (da, db) = (dot3(n, a) - off, dot3(n, b) - off);
                if da * db > 1e-18 || (da == 0.0 && db == 0.0) {
                    continue;
                }
                let t = da / (da - db);
                let at: P3 = std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t);
                if !out
                    .iter()
                    .any(|q| (0..3).all(|i| (q[i] - at[i]).abs() < 1e-9))
                {
                    out.push(at);
                }
            }
        }
        out
    }

    /// The painted polygon has the vertices of `want` (in the cube's frame), as a set, within 0.05 points.
    fn check_polygon(fill: &[Pos2], want: &[P3], iso: &Iso) {
        assert_eq!(fill.len(), want.len(), "the fill {fill:?}, want {want:?}");
        for p in want {
            let [x, y] = iso.at(*p);
            assert!(
                fill.iter()
                    .any(|f| (f64::from(f.x) - x).hypot(f64::from(f.y) - y) < 0.05),
                "no vertex of the fill {fill:?} at {p:?} ({x}, {y})"
            );
        }
    }

    // --- the rig ----------------------------------------------------------------------------------------------------------

    fn headless() -> Headless {
        Headless::new(SIZE, PIXELS_PER_POINT)
    }

    fn layout() -> Layout {
        Layout::new(headless().screen(), PIXELS_PER_POINT)
    }

    fn button(at: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: NONE,
        }
    }

    struct Rig {
        app: App<MockSide>,
        h: Headless,
    }

    fn mock() -> Rig {
        let mut rig = Rig {
            app: App::new(MockSide::new(MockEngine::frozen(), None), FORMAT),
            h: headless(),
        };
        rig.idle(2);
        rig
    }

    /// One painted text: its string, its rect, and its sections' `(text, colour)`.
    #[derive(Clone, Debug)]
    struct Painted {
        text: String,
        rect: Rect,
        sections: Vec<(String, Color32)>,
    }

    fn flatten(shape: &egui::Shape, out: &mut Vec<egui::Shape>) {
        match shape {
            egui::Shape::Vec(v) => v.iter().for_each(|s| flatten(s, out)),
            other => out.push(other.clone()),
        }
    }

    impl Rig {
        fn frame(&mut self, events: Vec<Event>) -> egui::FullOutput {
            self.h.frame(&mut self.app, events)
        }

        fn idle(&mut self, n: usize) {
            for _ in 0..n {
                let _ = self.frame(Vec::new());
            }
        }

        fn settle(&mut self) {
            for _ in 0..400 {
                self.idle(1);
                if !self.app.manifold.compass.moving {
                    self.idle(1);
                    return;
                }
            }
            panic!("the compass did not come to rest");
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

        /// The SetFields the engine has applied so far, from its `contract` log, less the hover's.
        fn applied(&self) -> usize {
            self.app
                .console()
                .iter()
                .filter(|e| {
                    e.source == Source::Contract && !e.message.starts_with("SetField Hover.at ")
                })
                .count()
        }

        fn set(&mut self, edit: SimField) {
            self.app.set_field(SetField {
                edit: Edit::Sim(edit),
                no_history: false,
            });
            self.idle(3);
        }

        /// The chart `(a, b)` at `(τ₁, τ₂, γ)`, scale σ, in the slice frame `f`, straight on the contract.
        fn chart(&mut self, (a, b): (usize, usize), f: SliceFrame, t: (f64, f64, f64), s: f64) {
            self.set(SimField::SliceFrame {
                frame: f,
                basis: None,
            });
            let (q1, q2) = map(a, b, f.tilt_x as usize, f.tilt_y as usize, t.0, t.1, t.2, s);
            self.set(SimField::Basis { q1, q2 });
            self.settle();
        }

        /// The default chart `z_α × z_β` at `(τ₁, τ₂)`, scale 1, in the slice frame `f`.
        fn tilted(&mut self, f: SliceFrame, t1: f64, t2: f64) {
            self.chart((ALPHA, BETA), f, (t1, t2, 0.0), 1.0);
        }

        /// [`Rig::tilted`] with `z₀` at the origin, so the drawn plane goes through the cube's centre.
        fn centred(&mut self, f: SliceFrame, t1: f64, t2: f64) {
            self.set(SimField::Z0([0.0; 8]));
            self.tilted(f, t1, t2);
        }

        /// A click on the compass's mode button, the real path.
        fn mode(&mut self, id: &str) {
            let at = self.app.keyboard.place_of(id).expect("placed").hit.center();
            self.click(at);
            self.settle();
        }

        fn click(&mut self, at: Pos2) {
            let _ = self.frame(vec![Event::PointerMoved(at)]);
            let _ = self.frame(vec![button(at, true)]);
            let _ = self.frame(vec![button(at, false)]);
            self.idle(2);
        }

        /// The frame's shapes, flattened.
        fn shapes(&mut self) -> Vec<egui::Shape> {
            let out = self.frame(Vec::new());
            let mut all = Vec::new();
            for c in &out.shapes {
                flatten(&c.shape, &mut all);
            }
            all
        }

        fn painted(&mut self) -> Vec<Painted> {
            Self::texts_of(&self.shapes())
        }

        fn texts_of(shapes: &[egui::Shape]) -> Vec<Painted> {
            shapes
                .iter()
                .filter_map(|s| match s {
                    egui::Shape::Text(t) => {
                        let job = &t.galley.job;
                        Some(Painted {
                            text: t.galley.text().to_owned(),
                            rect: t.galley.rect.translate(t.pos.to_vec2()),
                            sections: job
                                .sections
                                .iter()
                                .map(|sec| {
                                    (
                                        job.text[sec.byte_range.start.0..sec.byte_range.end.0]
                                            .to_owned(),
                                        t.override_text_color.unwrap_or(sec.format.color),
                                    )
                                })
                                .collect(),
                        })
                    }
                    _ => None,
                })
                .collect()
        }

        /// The text painted at the place of `edge`'s label, within a point.
        fn on_edge(&mut self, edge: (P3, P3)) -> Painted {
            let at = label_at(&iso(), edge);
            let texts = self.painted();
            texts
                .iter()
                .find(|t| (t.rect.center() - at).length() < 1.0)
                .unwrap_or_else(|| panic!("no label painted at {at:?}: {texts:?}"))
                .clone()
        }

        fn third(&mut self) -> String {
            self.on_edge(DEPTH_EDGE).text
        }

        /// The painted polygon in the compass.
        fn fill(&mut self) -> Vec<Pos2> {
            let rect = layout().compass;
            self.shapes()
                .iter()
                .find_map(|s| match s {
                    egui::Shape::Path(p)
                        if p.closed
                            && p.fill != Color32::TRANSPARENT
                            && p.points.iter().all(|q| rect.contains(*q)) =>
                    {
                        Some(p.points.clone())
                    }
                    _ => None,
                })
                .expect("no polygon painted in the compass")
        }

        /// The readout's whole text: the compass's texts together.
        fn compass_text(&mut self) -> String {
            let rect = layout().compass;
            self.painted()
                .iter()
                .filter(|t| rect.contains(t.rect.center()))
                .map(|t| t.text.clone())
                .collect::<Vec<_>>()
                .join(" | ")
        }

        fn tree_labels(&self, id: &str) -> Vec<&'static str> {
            let tree = self.app.keyboard.tree(Mode::Explore);
            tree.children(Some(id))
                .into_iter()
                .map(|c| tree.get(c).unwrap().label)
                .collect()
        }

        /// The child of the Compass scope labelled `label`.
        fn sibling(&self, label: &str) -> &'static str {
            let tree = self.app.keyboard.tree(Mode::Explore);
            tree.children(Some(COMPASS))
                .into_iter()
                .find(|c| tree.get(c).unwrap().label == label)
                .unwrap_or_else(|| panic!("no `{label}` in the Compass scope"))
        }

        fn scope(&self, parent: &str, label: &str) -> &'static str {
            let tree = self.app.keyboard.tree(Mode::Explore);
            let mut all: Vec<&'static str> = tree.children(None);
            let mut i = 0;
            while i < all.len() {
                let kids = tree.children(Some(all[i]));
                all.extend(kids);
                i += 1;
            }
            let root = *all
                .iter()
                .find(|id| tree.get(id).unwrap().label == parent)
                .unwrap_or_else(|| panic!("no scope {parent}"));
            let mut all: Vec<&'static str> = tree.children(Some(root));
            let mut i = 0;
            while i < all.len() {
                let kids = tree.children(Some(all[i]));
                all.extend(kids);
                i += 1;
            }
            all.into_iter()
                .find(|id| tree.get(id).unwrap().label == label)
                .unwrap_or_else(|| panic!("no scope {label} under {parent}"))
        }

        fn focus(&mut self, id: &str) {
            let path = self.app.keyboard.tree(Mode::Explore).path_to(id);
            assert!(!path.is_empty(), "no scope {id} in the tree");
            self.app.view.focus.path = path;
            self.app.view.focus.mode = KeyMode::Navigation;
            self.key(UNBOUND, NONE);
        }

        fn focus_labels(&self) -> Vec<String> {
            self.app
                .keyboard
                .tree(Mode::Explore)
                .labels(&self.app.view.focus.path)
                .into_iter()
                .map(str::to_owned)
                .collect()
        }

        /// How many of each latent name are painted now, by index.
        fn name_counts(&mut self) -> [usize; 8] {
            let texts = self.painted();
            std::array::from_fn(|i| texts.iter().filter(|t| t.text == AXES[i]).count())
        }

        /// A click on the label on `edge`, opening its dropdown: the dimensions it now paints, each with its place.
        fn open(&mut self, edge: (P3, P3)) -> Vec<(usize, Pos2)> {
            let before = self.painted();
            let at = self.on_edge(edge).rect.center();
            self.click(at);
            let after = self.painted();
            (0..8)
                .filter_map(|i| {
                    after
                        .iter()
                        .find(|t| {
                            t.text == AXES[i]
                                && !before.iter().any(|b| {
                                    b.text == t.text
                                        && (b.rect.center() - t.rect.center()).length() < 0.5
                                })
                        })
                        .map(|t| (i, t.rect.center()))
                })
                .collect()
        }

        /// Picks `to` on `edge` by the mouse: the SetFields applied, the entries added, before and after.
        fn pick(&mut self, edge: (P3, P3), to: usize) -> (usize, i64, Snapshot, Snapshot) {
            let (before, n0) = (self.snap(), self.applied());
            let offered = self.open(edge);
            let at = offered
                .iter()
                .find(|(i, _)| *i == to)
                .unwrap_or_else(|| panic!("{} not offered: {offered:?}", AXES[to]))
                .1;
            self.click(at);
            self.settle();
            let after = self.snap();
            let entries =
                i64::from(after.history.undo_depth) - i64::from(before.history.undo_depth);
            (self.applied() - n0, entries, before, after)
        }

        fn undo(&mut self) {
            self.key(Key::Z, Modifiers::CTRL);
            self.settle();
        }

        /// The rail of the slider placed as control `id`.
        fn rail(&mut self, id: &str) -> Rect {
            let out = self.frame(Vec::new());
            let place = self.app.keyboard.place_of(id).expect("placed").rect;
            let update = out
                .platform_output
                .accesskit_update
                .expect("accesskit is on in the headless rig");
            update
                .nodes
                .iter()
                .filter(|(_, n)| n.role() == Role::Slider)
                .filter_map(|(_, n)| {
                    let b = n.bounds()?;
                    Some(Rect::from_min_max(
                        egui::pos2(b.x0 as f32, b.y0 as f32),
                        egui::pos2(b.x1 as f32, b.y1 as f32),
                    ))
                })
                .find(|r| place.contains(r.center()))
                .unwrap_or_else(|| panic!("no slider in {id}"))
        }

        /// Presses on the slider `id`, moves it `by` points over five frames, and returns the third axis read each frame.
        fn slider_drag(&mut self, id: &str, by: f32) -> (Vec<String>, Pos2) {
            let rail = self.rail(id);
            let from = egui::pos2(rail.center().x, rail.center().y);
            let _ = self.frame(vec![Event::PointerMoved(from)]);
            let _ = self.frame(vec![button(from, true)]);
            let mut seen = Vec::new();
            for k in 1..=5 {
                let _ = self.frame(vec![Event::PointerMoved(
                    from + egui::vec2(by * k as f32 / 5.0, 0.0),
                )]);
                seen.push(self.third());
            }
            (seen, from + egui::vec2(by, 0.0))
        }

        fn release(&mut self, at: Pos2) {
            let _ = self.frame(vec![button(at, false)]);
            let _ = self.frame(vec![Event::PointerMoved(layout().figure.center())]);
            self.settle();
        }

        /// A compass drag: pressed at the cube's centre, through each of the angle pairs, degrees of `(τ₁, τ₂)` since it
        /// began(the width or height 180°, up raising τ₂); returns the third axis at each, and the press point.
        fn compass_drag(&mut self, moves: &[(f64, f64)]) -> (Vec<String>, Pos2) {
            let sq = compass::square(layout().compass);
            let from = sq.center();
            let _ = self.frame(vec![Event::PointerMoved(from)]);
            let _ = self.frame(vec![button(from, true)]);
            let mut seen = Vec::new();
            let mut last = from;
            for &(d1, d2) in moves {
                last = from
                    + Vec2::new(
                        (d1 / 180.0 * f64::from(sq.width())) as f32,
                        (-d2 / 180.0 * f64::from(sq.height())) as f32,
                    );
                let _ = self.frame(vec![Event::PointerMoved(last)]);
                seen.push(self.third());
            }
            (seen, last)
        }
    }

    /// One SetField, one history entry.
    fn check_one(n: usize, entries: i64) {
        assert_eq!((n, entries), (1, 1), "one SetField, one entry");
    }

    // === the buttons on the edges ==========================================================================

    fn check_on_edges(rig: &mut Rig, h: &str, third: &str, v: &str) {
        let iso = iso();
        let texts = rig.painted();
        for (want, edge) in [(h, WIDTH_EDGE), (third, DEPTH_EDGE), (v, HEIGHT_EDGE)] {
            let at = label_at(&iso, edge);
            let found = texts
                .iter()
                .find(|t| t.text == want)
                .unwrap_or_else(|| panic!("no label {want:?}: {texts:?}"));
            assert!(
                (found.rect.center() - at).length() < 1.0,
                "{want:?} at {:?}, its edge's place {at:?}",
                found.rect.center()
            );
        }
    }

    #[test]
    fn cube_axis_buttons_sit_on_their_edges_in_both_modes() {
        let mut rig = mock();
        rig.tilted(frame(Q3, Q3, Q3), 0.0, 0.0);
        check_on_edges(&mut rig, "H z_α", "D z_q3", "V z_β");
        let numbers = |rig: &mut Rig| {
            rig.painted()
                .iter()
                .filter(|t| t.text == "1.0" || t.text == "−1.0")
                .count()
        };
        assert_eq!(numbers(&mut rig), 0, "tilt mode has no corner numbers");
        rig.mode(COMPASS_SLICE);
        check_on_edges(&mut rig, "H z_α", "D z_q3", "V z_β");
        assert_eq!(numbers(&mut rig), 4, "Slice mode keeps its corner numbers");
        // Controls: the labels on each other's edges.
        rejects("H on the third axis's edge", || {
            check_on_edges(&mut rig, "D z_q3", "H z_α", "V z_β")
        });
        rejects("the old bare name", || {
            check_on_edges(&mut rig, "z_α", "D z_q3", "V z_β")
        });
    }

    // === the dropdowns ======================================================================================

    /// `offered` is exactly the eight dimensions less `others`, in `AXES`'s order.
    fn check_offers(offered: &[usize], others: [usize; 2], what: &str) {
        let want: Vec<usize> = (0..8).filter(|i| !others.contains(i)).collect();
        assert_eq!(offered, want, "{what}");
    }

    #[test]
    fn cube_each_dropdown_lists_the_dimensions_not_on_the_other_two() {
        for (chart, f) in [
            ((ALPHA, BETA), frame(Q3, Q3, Q3)),
            ((ALPHA, BETA), frame(Q2, Q3, MU1)),
            ((Q0, Q1), frame(MU2, MU2, MU2)),
        ] {
            let mut rig = mock();
            rig.chart(chart, f, (0.0, 0.0, 0.0), 1.0);
            let d = f.normal as usize;
            let depth = rig.snap().history.undo_depth;
            // Painted, by a click on each, then closed with Esc; and the keyboard's tree, the same lists.
            for (edge, others, what, letter) in [
                (WIDTH_EDGE, [chart.1, d], "H", "H"),
                (HEIGHT_EDGE, [chart.0, d], "V", "V"),
                (DEPTH_EDGE, [chart.0, chart.1], "D", "D"),
            ] {
                let opened: Vec<usize> = rig.open(edge).iter().map(|(i, _)| *i).collect();
                check_offers(&opened, others, what);
                rig.key(Key::Escape, NONE);
                let id = rig.sibling(letter);
                let tree: Vec<usize> = rig
                    .tree_labels(id)
                    .iter()
                    .map(|l| AXES.iter().position(|a| a == l).unwrap())
                    .collect();
                check_offers(&tree, others, what);
            }
            assert_eq!(
                rig.snap().history.undo_depth,
                depth,
                "opening edits nothing"
            );
        }
        // Control: H's list with V's dimension in it.
        let mut rig = mock();
        rig.tilted(frame(Q3, Q3, Q3), 0.0, 0.0);
        let mut opened: Vec<usize> = rig.open(WIDTH_EDGE).iter().map(|(i, _)| *i).collect();
        opened.insert(1, BETA);
        rejects("a dropdown offering V's dimension in H's list", || {
            check_offers(&opened, [BETA, Q3], "H")
        });
    }

    #[test]
    fn cube_the_lists_follow_a_pick_so_no_dimension_can_appear_twice() {
        let mut rig = mock();
        rig.tilted(frame(Q3, Q3, Q3), 0.0, 0.0);
        let _ = rig.pick(WIDTH_EDGE, Q0);
        let opened: Vec<usize> = rig.open(HEIGHT_EDGE).iter().map(|(i, _)| *i).collect();
        check_offers(&opened, [Q0, Q3], "V after H = z_q0");
        rejects("V's list as it was before the pick, z_q0 offered", || {
            check_offers(&opened, [ALPHA, Q3], "V after H = z_q0")
        });
        rig.key(Key::Escape, NONE);
        let opened: Vec<usize> = rig.open(DEPTH_EDGE).iter().map(|(i, _)| *i).collect();
        check_offers(&opened, [Q0, BETA], "D after H = z_q0");
        rejects("D's list as it was before the pick, z_q0 offered", || {
            check_offers(&opened, [ALPHA, BETA], "D after H = z_q0")
        });
    }

    // === H and V ============================================================================================

    /// Chart's row `row` ("horizontal q₁", "vertical q₂") reads a value naming `name`: the texts on that row of the panel.
    fn check_chart_row(rig: &mut Rig, row: &str, name: &str) {
        let panel = layout().manifold_view;
        let texts = rig.painted();
        let label = texts
            .iter()
            .find(|t| t.text == row && panel.contains_rect(t.rect))
            .unwrap_or_else(|| panic!("no Chart row {row}"));
        let on_row: Vec<&Painted> = texts
            .iter()
            .filter(|t| {
                panel.contains_rect(t.rect)
                    && (t.rect.center().y - label.rect.center().y).abs() < 6.0
                    && t.text != row
            })
            .collect();
        assert!(
            on_row.iter().any(|t| t.text.contains(name)),
            "Chart's {row} reads {on_row:?}, not {name}"
        );
        for other in AXES.iter().filter(|a| **a != name) {
            assert!(
                !on_row.iter().any(|t| t.text.contains(other)),
                "Chart's {row} reads {on_row:?}, naming {other}"
            );
        }
    }

    #[test]
    fn cube_picking_h_sets_the_pair_resets_the_angles_keeps_zoom_and_z0_in_one_entry() {
        let mut rig = mock();
        let (sigma, t) = (0.5, (20.0, 15.0, 10.0));
        rig.chart((ALPHA, BETA), frame(Q3, Q3, Q3), t, sigma);
        let (n, entries, before, after) = rig.pick(WIDTH_EDGE, Q0);
        assert_eq!((n, entries), (1, 1), "one SetField, one entry");
        assert!(
            close(&after.sim.plane.q1, &e(Q0, sigma), 1e-12),
            "q₁ {:?}",
            after.sim.plane.q1
        );
        assert!(
            close(&after.sim.plane.q2, &e(BETA, sigma), 1e-12),
            "q₂ {:?}",
            after.sim.plane.q2
        );
        assert_eq!(after.sim.plane.z0, before.sim.plane.z0, "z₀ kept");
        let text = rig.compass_text();
        assert!(
            text.contains("τ₁ → z_q3 0.0°")
                && text.contains("τ₂ → z_q3 0.0°")
                && text.contains("γ +0.0°"),
            "the angles reset: {text}"
        );
        check_on_edges(&mut rig, "H z_q0", "D z_q3", "V z_β");
        check_chart_row(&mut rig, "horizontal q₁", "z_q0");
        check_chart_row(&mut rig, "vertical q₂", "z_β");
        rig.undo();
        let undone = rig.snap();
        assert_eq!(undone.sim.plane, before.sim.plane, "one Ctrl+Z");
        assert_eq!(undone.sim.slice.frame, before.sim.slice.frame);
        rejects(
            "H still reading z_α after the undo checked as z_q0",
            || check_on_edges(&mut rig, "H z_q0", "D z_q3", "V z_β"),
        );
        rejects("Chart's row checked against the wrong name", || {
            check_chart_row(&mut rig, "horizontal q₁", "z_q0")
        });
    }

    #[test]
    fn cube_picking_v_sets_chart_vertical_and_one_taking_a_target_resets_it() {
        let mut rig = mock();
        rig.chart((ALPHA, BETA), frame(Q3, MU1, Q3), (0.0, 0.0, 0.0), 1.0);
        let (n, entries, before, after) = rig.pick(HEIGHT_EDGE, MU1);
        assert_eq!((n, entries), (1, 1), "one SetField, one entry");
        let check_picked = |s: &Snapshot| {
            assert!(close(&s.sim.plane.q2, &e(MU1, 1.0), 1e-12));
            assert_eq!(
                s.sim.slice.frame,
                frame(Q3, Q3, Q3),
                "a plane that takes X resets it to the normal, in the entry"
            );
        };
        check_picked(&after);
        rejects("the state before the V pick", || check_picked(&before));
        check_on_edges(&mut rig, "H z_α", "D z_q3", "V z_μ1");
        check_chart_row(&mut rig, "vertical q₂", "z_μ1");
        rejects("V left on z_β", || {
            check_on_edges(&mut rig, "H z_α", "D z_q3", "V z_β")
        });
        rig.undo();
        let check_undone = |s: &Snapshot| {
            assert_eq!(s.sim.slice.frame, before.sim.slice.frame);
            assert_eq!(s.sim.plane, before.sim.plane);
        };
        check_undone(&rig.snap());
        rejects("an undo that leaves the V pick", || check_undone(&after));
    }

    /// The anchor keeps its chart point across a basis edit (§G4): `z₀' = z₀ + (2s−1)(q₁ − q₁') + (2t−1)(q₂ − q₂')`.
    #[test]
    fn cube_a_locked_pick_turns_about_the_pin_in_one_entry() {
        let mut rig = mock();
        rig.chart((ALPHA, BETA), frame(Q3, Q3, Q3), (0.0, 0.0, 0.0), 1.0);
        let z0 = rig.snap().sim.plane.z0;
        let (s, t) = (0.75, 0.25);
        let p = rig.snap().sim.plane;
        let anchor = add(&add(&z0, 2.0 * s - 1.0, &p.q1), 2.0 * t - 1.0, &p.q2);
        rig.set(SimField::Lock(Lock {
            locked: true,
            z_locked: anchor,
        }));
        let (_, entries, before, after) = rig.pick(WIDTH_EDGE, Q0);
        assert_eq!(entries, 1, "a locked pick is one entry");
        let want = add(
            &add(&z0, 2.0 * s - 1.0, &add(&p.q1, -1.0, &e(Q0, 1.0))),
            2.0 * t - 1.0,
            &add(&p.q2, -1.0, &e(BETA, 1.0)),
        );
        assert!(
            close(&after.sim.plane.z0, &want, 1e-12),
            "z₀ {:?}, want {want:?}",
            after.sim.plane.z0
        );
        rejects("the z₀ kept as a free pick keeps it", || {
            assert!(close(&after.sim.plane.z0, &z0, 1e-12))
        });
        rig.undo();
        assert_eq!(rig.snap().sim.plane, before.sim.plane, "one Ctrl+Z");
    }

    #[test]
    fn cube_tilting_a_picked_pair_keeps_its_h_and_v_and_reads_its_angles() {
        // H = z_q0 is no preset's pair: past 45° the tilted axis is not q₁'s largest component, and H must still be z_q0.
        let mut rig = mock();
        rig.chart((Q0, BETA), frame(Q3, Q3, MU1), (60.0, 70.0, 0.0), 1.0);
        check_on_edges(&mut rig, "H z_q0", "X z_q3", "V z_β");
        rejects("H read by q₁'s largest component past 45°", || {
            check_on_edges(&mut rig, "H z_q3", "X z_q3", "V z_β")
        });
        let text = rig.compass_text();
        let check_angles = |text: &str, two: &str| {
            assert!(
                text.contains("τ₁ → z_q3 +60.0°") && text.contains(two),
                "{text}"
            );
        };
        check_angles(&text, "τ₂ → z_μ1 +70.0°");
        rejects("τ₂ read into the normal, not its own target", || {
            check_angles(&text, "τ₂ → z_q3 +70.0°")
        });
    }

    /// The pair `z_q0 × z_β`, picked with H, read at each angle to the ends of the tilt's range (±90°, TILT_RANGE;
    /// "the plane becomes the new axis pair", H and V moving only with a pick or an edit in Chart).
    #[test]
    fn cube_a_picked_pair_keeps_its_h_and_v_to_the_ends_of_the_range() {
        let read = |pair: (usize, usize), angles: &[(f64, f64)]| {
            angles
                .iter()
                .map(|&(t1, t2)| {
                    let mut rig = mock();
                    rig.chart(pair, frame(Q3, Q3, MU1), (t1, t2, 0.0), 1.0);
                    (
                        (t1, t2),
                        rig.on_edge(WIDTH_EDGE).text,
                        rig.on_edge(HEIGHT_EDGE).text,
                    )
                })
                .collect::<Vec<_>>()
        };
        let check = |seen: &[((f64, f64), String, String)]| {
            let wrong: Vec<String> = seen
                .iter()
                .filter(|(_, h, v)| (h.as_str(), v.as_str()) != ("H z_q0", "V z_β"))
                .map(|((t1, t2), h, v)| format!("({t1}°, {t2}°): {h}, {v}"))
                .collect();
            assert!(wrong.is_empty(), "H or V moved without a pick: {wrong:?}");
        };
        let seen = read(
            (Q0, BETA),
            &[
                (89.0, 0.0),
                (90.0, 0.0),
                (-90.0, 0.0),
                (0.0, 90.0),
                (90.0, 90.0),
                (-90.0, 45.0),
            ],
        );
        check(&seen);
        // Control: the preset's pair at the end of the range is not the picked pair.
        let other = read((ALPHA, BETA), &[(90.0, 0.0)]);
        rejects("another pair read as the picked one", || check(&other));
    }

    /// The user's path to it: pick H = z_q0, drag τ₁ to the slider's end, drag it back. The plane must come back on z_q0.
    #[test]
    fn cube_a_tilt_dragged_to_90_and_back_stays_on_the_picked_pair() {
        let mut rig = mock();
        rig.tilted(frame(Q3, Q3, Q3), 0.0, 0.0);
        let _ = rig.pick(WIDTH_EDGE, Q0);
        let unpicked = e(ALPHA, 1.0);
        let rail = rig.rail(TAU1);
        let (_, end) = rig.slider_drag(TAU1, rail.width());
        rig.release(end);
        let at_end = rig.snap().sim.plane.q1;
        let check_end = |q1: &Z| assert!(q1[Q3] > 0.99, "τ₁ at the slider's end: q₁ {q1:?}");
        check_end(&at_end);
        rejects("τ₁ left at 0", || check_end(&unpicked));
        let (_, end) = rig.slider_drag(TAU1, -rail.width() / 4.0);
        rig.release(end);
        let q1 = rig.snap().sim.plane.q1;
        let check_back = |q1: &Z| {
            assert!(
                q1[Q0].abs() > 0.1 && q1[ALPHA] == 0.0,
                "dragged back, q₁ {q1:?} has left the picked z_q0"
            );
        };
        check_back(&q1);
        rejects("dragged back onto z_α, the preset's pair", || {
            check_back(&add(&scaled(&unpicked, 0.8), 0.6, &e(Q3, 1.0)))
        });
    }

    #[test]
    fn cube_h_and_v_may_be_a_presets_axes_the_other_way_round() {
        // V = z_μ1, then H = z_β, then V = z_α: the pair (z_β, z_α), which is z_α × z_β's axes swapped. H and V must read
        // what was picked, and an angle set on it must read back.
        let mut rig = mock();
        rig.tilted(frame(Q3, Q3, Q3), 0.0, 0.0);
        let _ = rig.pick(HEIGHT_EDGE, MU1);
        let _ = rig.pick(WIDTH_EDGE, BETA);
        let (n, entries, before, after) = rig.pick(HEIGHT_EDGE, ALPHA);
        check_one(n, entries);
        let check_swapped = |s: &Snapshot| {
            assert!(close(&s.sim.plane.q1, &e(BETA, 1.0), 1e-12));
            assert!(close(&s.sim.plane.q2, &e(ALPHA, 1.0), 1e-12));
        };
        check_swapped(&after);
        rejects("the state before V = z_α", || check_swapped(&before));
        check_on_edges(&mut rig, "H z_β", "D z_q3", "V z_α");
        rejects("the swapped pair read as the preset's", || {
            check_on_edges(&mut rig, "H z_α", "D z_q3", "V z_β")
        });
        check_chart_row(&mut rig, "horizontal q₁", "z_β");
        check_chart_row(&mut rig, "vertical q₂", "z_α");
        rig.chart((BETA, ALPHA), frame(Q3, Q3, Q3), (30.0, 0.0, 0.0), 1.0);
        check_on_edges(&mut rig, "H z_β", "X z_q3", "V z_α");
        let text = rig.compass_text();
        assert!(text.contains("τ₁ → z_q3 +30.0°"), "{text}");
    }

    // === an edit in Chart moves H and V =====================================================================

    fn type_component(rig: &mut Rig, id: &str, value: &str) {
        rig.focus(id);
        let at = rig
            .app
            .keyboard
            .place_of(id)
            .unwrap_or_else(|| panic!("the field {id} is not drawn"))
            .hit
            .center();
        rig.click(at);
        let _ = rig.frame(vec![Event::Key {
            key: Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        }]);
        let _ = rig.frame(vec![Event::Text(value.to_owned())]);
        let _ = rig.frame(vec![Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: NONE,
        }]);
        rig.idle(3);
        rig.key(Key::Escape, NONE);
        rig.settle();
    }

    #[test]
    fn cube_editing_q2_in_chart_moves_v() {
        // Acceptance: editing q₂ in Chart to e_q1 moves V to z_q1. Typed in Chart's own editor.
        let mut rig = mock();
        rig.tilted(frame(Q3, Q3, Q3), 0.0, 0.0);
        let q1_field = rig.scope("q₂ edit…", AXES[Q1]);
        let beta_field = rig.scope("q₂ edit…", AXES[BETA]);
        type_component(&mut rig, q1_field, "1");
        type_component(&mut rig, beta_field, "0");
        let q2 = rig.snap().sim.plane.q2;
        assert!(close(&q2, &e(Q1, 1.0), 1e-12), "q₂ {q2:?}");
        check_on_edges(&mut rig, "H z_α", "D z_q3", "V z_q1");
        rejects("V left on z_β", || {
            check_on_edges(&mut rig, "H z_α", "D z_q3", "V z_β")
        });
    }

    #[test]
    fn cube_a_preset_change_moves_h_and_v() {
        let mut rig = mock();
        rig.tilted(frame(Q3, Q3, Q3), 0.0, 0.0);
        let preset = rig.scope("Chart", "preset");
        rig.focus(preset);
        rig.key(Key::Enter, NONE);
        rig.settle();
        // The next preset after z_α × z_β is z_q0 × z_q1 (§G2's list).
        check_on_edges(&mut rig, "H z_q0", "D z_q3", "V z_q1");
        check_chart_row(&mut rig, "horizontal q₁", "z_q0");
        rejects("H and V left on the old preset", || {
            check_on_edges(&mut rig, "H z_α", "D z_q3", "V z_β")
        });
        rejects("Chart's row left on the old preset", || {
            check_chart_row(&mut rig, "horizontal q₁", "z_α")
        });
    }

    // === D ==================================================================================================

    #[test]
    fn cube_picking_d_sets_the_normal_and_retilts_a_following_target_in_one_entry() {
        // Slice mode, where the third axis is D: at τ₁ = 20° with X = D, D = z_μ1 re-tilts q₁ into e_μ1.
        let mut rig = mock();
        rig.tilted(frame(Q3, Q3, Q2), 20.0, 0.0);
        rig.mode(COMPASS_SLICE);
        let (n, entries, before, after) = rig.pick(DEPTH_EDGE, MU1);
        check_one(n, entries);
        // The frame stores the angles beside the basis: τ₁ = 20° kept.
        assert_eq!(
            after.sim.slice.frame,
            SliceFrame {
                tau1: 20.0,
                ..frame(MU1, MU1, Q2)
            },
            "the normal, X following it, Y its own"
        );
        let (q1, q2) = map(ALPHA, BETA, MU1, Q2, 20.0, 0.0, 0.0, 1.0);
        assert!(
            close(&after.sim.plane.q1, &q1, 1e-12),
            "q₁ {:?}",
            after.sim.plane.q1
        );
        assert!(close(&after.sim.plane.q2, &q2, 1e-12));
        assert_eq!(after.sim.plane.z0, before.sim.plane.z0, "z₀ kept");
        check_on_edges(&mut rig, "H z_α", "D z_μ1", "V z_β");
        rig.undo();
        assert_eq!(rig.snap().sim.plane, before.sim.plane, "one Ctrl+Z: basis");
        assert_eq!(
            rig.snap().sim.slice.frame,
            before.sim.slice.frame,
            "one Ctrl+Z: frame"
        );
        // Control: the same pick made of two entries, the frame and then the basis, as a D pick must not be.
        let (d0, n0) = (rig.snap().history.undo_depth, rig.applied());
        rig.set(SimField::SliceFrame {
            frame: frame(MU1, MU1, Q2),
            basis: None,
        });
        rig.set(SimField::Basis { q1, q2 });
        let (n, entries) = (
            rig.applied() - n0,
            i64::from(rig.snap().history.undo_depth) - i64::from(d0),
        );
        rejects("a D pick that makes two entries", || check_one(n, entries));
    }

    #[test]
    fn cube_picking_d_at_rest_edits_the_frame_alone_and_a_target_off_it_keeps_its_own() {
        let mut rig = mock();
        rig.tilted(frame(Q3, Q2, Q3), 0.0, 0.0);
        let (n, entries, before, after) = rig.pick(DEPTH_EDGE, MU2);
        assert_eq!((n, entries), (1, 1));
        let check_picked = |s: &Snapshot| {
            assert_eq!(s.sim.slice.frame, frame(MU2, Q2, MU2));
            assert_eq!(s.sim.plane, before.sim.plane, "nothing re-tilted");
        };
        check_picked(&after);
        rejects("the frame before the D pick", || check_picked(&before));
        let mut retilted = after.clone();
        retilted.sim.plane.q1 = e(MU2, 1.0);
        rejects("a D pick at rest that re-tilts", || check_picked(&retilted));
        check_on_edges(&mut rig, "H z_α", "D z_μ2", "V z_β");
        rejects("D left on z_q3", || {
            check_on_edges(&mut rig, "H z_α", "D z_q3", "V z_β")
        });
    }

    #[test]
    fn cube_the_third_axis_is_the_shown_targets_dropdown_in_tilt_mode() {
        // While it shows Y, a pick is Y's: the normal and X keep, q₂ re-tilts, one entry.
        let mut rig = mock();
        rig.tilted(frame(Q3, Q3, MU1), 0.0, 15.0);
        assert_eq!(rig.third(), "Y z_μ1");
        let opened: Vec<usize> = rig.open(DEPTH_EDGE).iter().map(|(i, _)| *i).collect();
        check_offers(&opened, [ALPHA, BETA], "the target's list");
        rig.key(Key::Escape, NONE);
        let (n, entries, before, after) = rig.pick(DEPTH_EDGE, Q2);
        assert_eq!((n, entries), (1, 1));
        let (_, q2) = map(ALPHA, BETA, Q3, Q2, 0.0, 15.0, 0.0, 1.0);
        let check_picked = |s: &Snapshot| {
            // The frame stores the angles beside the basis: τ₂ = 15° kept.
            let want = SliceFrame {
                tau2: 15.0,
                ..frame(Q3, Q3, Q2)
            };
            assert_eq!(s.sim.slice.frame, want, "Y alone");
            assert!(close(&s.sim.plane.q2, &q2, 1e-12));
        };
        check_picked(&after);
        rejects("the state before the Y pick", || check_picked(&before));
        let mut normal = after.clone();
        normal.sim.slice.frame = frame(Q2, Q2, Q2);
        rejects("the pick routed to the normal", || check_picked(&normal));
        assert_eq!(rig.third(), "Y z_q2");
        rejects("the third axis left on the old target", || {
            assert_eq!(rig.third(), "Y z_μ1")
        });
        rig.undo();
        let check_undone = |s: &Snapshot| {
            assert_eq!(s.sim.slice.frame, before.sim.slice.frame);
            assert_eq!(s.sim.plane, before.sim.plane);
        };
        check_undone(&rig.snap());
        rejects("an undo that leaves the Y pick", || check_undone(&after));
    }

    // === the slice-axis rule ================================================================================

    fn steer_cell(rig: &mut Rig, i: usize, j: usize) -> (usize, i64, Snapshot, Snapshot) {
        rig.app.manifold.compass.view = CompassView::Plucker;
        rig.idle(2);
        let at = GridPlace::fit(compass::square(layout().compass))
            .cell_rect(i, j)
            .center();
        let (before, n0) = (rig.snap(), rig.applied());
        rig.click(at);
        rig.app.manifold.compass.view = CompassView::Cube;
        rig.settle();
        let after = rig.snap();
        let entries = i64::from(after.history.undo_depth) - i64::from(before.history.undo_depth);
        (rig.applied() - n0, entries, before, after)
    }

    #[test]
    fn cube_a_plucker_steer_onto_d_moves_d_by_the_slice_axis_rule_in_one_entry() {
        let mut rig = mock();
        rig.tilted(frame(Q3, Q3, Q3), 0.0, 0.0);
        let (n, entries, before, after) = steer_cell(&mut rig, Q2, Q3);
        assert_eq!((n, entries), (1, 1), "one SetField, one entry");
        assert!(close(&after.sim.plane.q2, &e(Q3, 1.0), 1e-12));
        // z_q3 is in the plane, so the first axis the plane does not show: z_α; the targets on the old normal follow.
        assert_eq!(after.sim.slice.frame, frame(ALPHA, ALPHA, ALPHA));
        check_on_edges(&mut rig, "H z_q2", "D z_α", "V z_q3");
        rig.undo();
        assert_eq!(rig.snap().sim.slice.frame, before.sim.slice.frame);
        assert_eq!(rig.snap().sim.plane, before.sim.plane);
        // A steer that leaves D keeps it.
        let (_, _, _, after) = steer_cell(&mut rig, Q0, Q1);
        assert_eq!(after.sim.slice.frame, frame(Q3, Q3, Q3));
        // Control: the plane z_q2 × z_q3 with D left on z_q3, set straight on the contract, is what the rule refuses.
        let mut rig = mock();
        rig.tilted(frame(Q3, Q3, Q3), 0.0, 0.0);
        rig.set(SimField::Basis {
            q1: e(Q2, 1.0),
            q2: e(Q3, 1.0),
        });
        let left = rig.snap().sim.slice.frame;
        rejects("a D left in the plane", || {
            assert_eq!(left, frame(ALPHA, ALPHA, ALPHA))
        });
    }

    #[test]
    fn cube_a_plucker_space_steer_moves_d_too() {
        let mut rig = mock();
        rig.tilted(frame(Q3, Q3, Q3), 0.0, 0.0);
        rig.app.manifold.compass.view = CompassView::Plucker;
        rig.idle(2);
        rig.focus(COMPASS_VIEW);
        rig.key(Key::Enter, NONE);
        assert_eq!(rig.app.view.focus.mode, KeyMode::Interaction);
        rig.app.manifold.compass.cursor = Some((Q2, Q3));
        let before = rig.snap();
        rig.key(Key::Space, NONE);
        let after = rig.snap();
        let check = |s: &Snapshot| {
            assert_eq!(
                s.history.undo_depth,
                before.history.undo_depth + 1,
                "one entry"
            );
            assert_eq!(s.sim.slice.frame, frame(ALPHA, ALPHA, ALPHA));
        };
        check(&after);
        rejects("a Space that steers nothing", || check(&before));
        let mut left = after.clone();
        left.sim.slice.frame = frame(Q3, Q3, Q3);
        rejects("a Space steer that leaves D in the plane", || check(&left));
    }

    // === the keys ===========================================================================================

    #[test]
    fn cube_h_v_d_are_siblings_after_the_view_buttons() {
        let mut rig = mock();
        rig.tilted(frame(Q3, Q3, Q3), 0.0, 0.0);
        let got = rig.tree_labels(COMPASS);
        let check = |got: &[&str]| {
            let at = |l: &str| {
                got.iter()
                    .position(|g| *g == l)
                    .unwrap_or_else(|| panic!("{l} not in {got:?}"))
            };
            assert_eq!(at("Tilt") + 1, at("Slice"));
            assert_eq!(at("Shape") + 1, at("H"), "{got:?}");
            assert_eq!(at("H") + 1, at("V"), "{got:?}");
            assert_eq!(at("V") + 1, at("D"), "{got:?}");
            assert_eq!(at("D") + 1, got.len(), "{got:?}");
        };
        check(&got);
        let mut wrong = got.clone();
        wrong.swap(1, got.len() - 1);
        rejects("H before the view buttons", || check(&wrong));
        // In a grid view the cube's buttons are not drawn, so they are no siblings.
        rig.app.manifold.compass.view = CompassView::Plucker;
        rig.idle(2);
        let grid = rig.tree_labels(COMPASS);
        assert!(
            !grid.iter().any(|l| ["H", "V", "D"].contains(l)),
            "a grid view's siblings {grid:?}"
        );
        // Back, in their order again.
        rig.app.manifold.compass.view = CompassView::Cube;
        rig.idle(2);
        check(&rig.tree_labels(COMPASS));
    }

    #[test]
    fn cube_keyboard_tab_to_the_compass_enter_right_to_h_enter_down_enter_picks() {
        let mut rig = mock();
        rig.tilted(frame(Q3, Q3, Q3), 0.0, 0.0);
        for _ in 0..12 {
            rig.key(Key::Tab, NONE);
            if rig
                .app
                .view
                .focus
                .path
                .first()
                .is_some_and(|f| f == COMPASS)
            {
                break;
            }
        }
        assert_eq!(rig.focus_labels().len(), 1, "on the Compass big scope");
        assert!(rig.app.view.focus.path[0] == COMPASS, "Tab to the Compass");
        rig.key(Key::Enter, NONE);
        for _ in 0..12 {
            if rig.focus_labels().last().is_some_and(|l| l == "H") {
                break;
            }
            rig.key(Key::ArrowRight, NONE);
        }
        assert_eq!(rig.focus_labels().last().unwrap(), "H", "→ to H");
        // Esc closes it unchanged (G9).
        let before = rig.snap();
        let closed = rig.name_counts();
        rig.key(Key::Enter, NONE);
        rig.idle(1);
        let open = rig.name_counts();
        assert_ne!(open, closed, "Enter did not open H's dropdown on screen");
        rig.key(Key::ArrowDown, NONE);
        rig.key(Key::Escape, NONE);
        assert_eq!(
            rig.snap().sim.plane,
            before.sim.plane,
            "Esc changes nothing"
        );
        assert_eq!(rig.snap().history.undo_depth, before.history.undo_depth);
        if rig.focus_labels().last().is_some_and(|l| l != "H") {
            rig.key(Key::Escape, NONE);
        }
        rig.idle(1);
        let shut = rig.name_counts();
        rejects("Enter checked against the closed dropdown", || {
            assert_ne!(shut, closed, "Enter did not open H's dropdown on screen")
        });
        assert_eq!(rig.focus_labels().last().unwrap(), "H");
        let n0 = rig.applied();
        rig.key(Key::Enter, NONE);
        rig.key(Key::ArrowDown, NONE);
        rig.key(Key::Enter, NONE);
        rig.settle();
        let after = rig.snap();
        assert_eq!(rig.applied() - n0, 1, "the pick by keys, one SetField");
        assert_eq!(after.history.undo_depth, before.history.undo_depth + 1);
        assert!(
            after.sim.plane.q1 != before.sim.plane.q1,
            "the pick moved q₁: {:?}",
            after.sim.plane.q1
        );
        let picked = (0..8).find(|&i| after.sim.plane.q1[i] != 0.0).unwrap();
        assert!(![BETA, Q3].contains(&picked), "picked {}", AXES[picked]);
        assert_eq!(rig.third(), "D z_q3");
        assert_eq!(rig.on_edge(WIDTH_EDGE).text, format!("H {}", AXES[picked]));
        rejects("a pick by keys checked as Esc's no change", || {
            assert_eq!(after.sim.plane, before.sim.plane, "Esc changes nothing")
        });
        rig.undo();
        assert_eq!(rig.snap().sim.plane, before.sim.plane, "one Ctrl+Z");
        rejects("H's button left on the pick after the undo", || {
            assert_eq!(rig.on_edge(WIDTH_EDGE).text, format!("H {}", AXES[picked]))
        });
    }

    #[test]
    fn cube_the_third_axis_scope_is_named_by_what_it_shows() {
        let mut rig = mock();
        rig.tilted(frame(Q3, Q3, MU1), 0.0, 15.0);
        assert!(rig.tree_labels(COMPASS).contains(&"Y"));
        let id = rig.sibling("Y");
        rig.focus(id);
        assert_eq!(rig.focus_labels().last().unwrap(), "Y");
        // Enter ↓ Enter picks Y's target by keys, one entry.
        let before = rig.snap();
        rig.key(Key::Enter, NONE);
        rig.key(Key::ArrowDown, NONE);
        rig.key(Key::Enter, NONE);
        rig.settle();
        let after = rig.snap();
        let check = |s: &Snapshot| {
            assert_eq!(s.history.undo_depth, before.history.undo_depth + 1);
            assert_eq!(s.sim.slice.frame.normal, Q3 as u32, "the normal keeps");
            assert_ne!(s.sim.slice.frame.tilt_y, MU1 as u32, "Y moved");
        };
        check(&after);
        rejects("Enter ↓ Enter that picks nothing", || check(&before));
        // Control: at rest with both angles 0 the scope is D's, not Y's.
        let mut rest = mock();
        rest.tilted(frame(Q3, Q3, MU1), 0.0, 0.0);
        rejects("a third axis named Y with τ₂ at 0", || {
            assert!(rest.tree_labels(COMPASS).contains(&"Y"))
        });
    }

    // === the rule at rest ===================================================================================

    #[test]
    fn cube_third_axis_at_rest_follows_the_rule_and_the_readout_names_both_targets() {
        let f = frame(Q3, Q3, MU1);
        for (mode, t1, t2, want, angles) in [
            (COMPASS_TILT, 0.0, 0.0, "D z_q3", ("0.0", "0.0")),
            (COMPASS_TILT, 20.0, 0.0, "X z_q3", ("+20.0", "0.0")),
            (COMPASS_TILT, 0.0, 15.0, "Y z_μ1", ("0.0", "+15.0")),
            (COMPASS_TILT, 20.0, 15.0, "X z_q3", ("+20.0", "+15.0")),
            (COMPASS_TILT, -20.0, 0.0, "X z_q3", ("-20.0", "0.0")),
            (COMPASS_SLICE, 0.0, 0.0, "D z_q3", ("0.0", "0.0")),
            (COMPASS_SLICE, 20.0, 15.0, "D z_q3", ("+20.0", "+15.0")),
        ] {
            let mut rig = mock();
            rig.tilted(f, t1, t2);
            rig.mode(mode);
            assert_eq!(rig.third(), want, "{mode} ({t1}°, {t2}°)");
            let text = rig.compass_text();
            let (one, two) = (
                format!("τ₁ → z_q3 {}°", angles.0),
                format!("τ₂ → z_μ1 {}°", angles.1),
            );
            assert!(
                text.contains(&one) && text.contains(&two),
                "{mode} ({t1}°, {t2}°): the readout {text}"
            );
        }
        // A normal apart from both targets: D at rest is the normal, not a target.
        let mut rig = mock();
        rig.tilted(frame(Q2, Q3, MU1), 0.0, 0.0);
        assert_eq!(rig.third(), "D z_q2");
        // Controls: a third axis staying on the normal in Tilt mode, a readout naming one target.
        let mut rig = mock();
        rig.tilted(f, 20.0, 0.0);
        rejects("a third axis on the slice normal in Tilt mode", || {
            assert_eq!(rig.third(), "D z_q3")
        });
        let text = rig.compass_text();
        rejects("a readout naming one target", || {
            assert!(text.contains("τ₁ → z_q3") && text.contains("τ₂ → z_q3"))
        });
    }

    // === while dragged ======================================================================================

    #[test]
    fn cube_third_axis_during_a_tau2_slider_drag_reads_y_back_to_x_when_it_ends() {
        let mut rig = mock();
        rig.tilted(frame(Q3, Q3, MU1), 20.0, 0.0);
        assert_eq!(rig.third(), "X z_q3");
        let (seen, end) = rig.slider_drag(TAU2, 30.0);
        assert!(
            seen.iter().all(|s| s == "Y z_μ1"),
            "during the τ₂ drag: {seen:?}"
        );
        let text = rig.compass_text();
        assert!(
            text.contains("τ₁ → z_q3 +20.0°") && text.contains("τ₂ → z_μ1 +"),
            "the readout names both targets during the drag: {text}"
        );
        rig.release(end);
        assert_eq!(rig.third(), "X z_q3", "back to X when the drag ends");
        rejects("the third axis left on Y after the drag", || {
            assert_eq!(rig.third(), "Y z_μ1")
        });
    }

    #[test]
    fn cube_third_axis_during_a_tau1_slider_drag_reads_x_from_slice_mode_too() {
        let mut rig = mock();
        rig.tilted(frame(Q3, Q2, MU1), 0.0, 15.0);
        rig.mode(COMPASS_SLICE);
        let sliced = rig.third();
        assert_eq!(sliced, "D z_q3");
        let (seen, end) = rig.slider_drag(TAU1, 30.0);
        let check_x = |seen: &[String]| {
            assert!(
                seen.iter().all(|s| s == "X z_q2"),
                "a drag on a tilt slider switches to Tilt and shows X: {seen:?}"
            );
        };
        check_x(&seen);
        rejects("the third axis left on D, Slice mode's", || {
            check_x(std::slice::from_ref(&sliced))
        });
        rig.release(end);
        let rest = rig.third();
        assert_eq!(rest, "X z_q2", "τ₁ ≠ 0 at rest");
        rejects("D at rest with τ₁ ≠ 0", || {
            assert_eq!(sliced, "X z_q2")
        });
    }

    #[test]
    fn cube_third_axis_during_a_compass_drag_shows_the_angle_moved_further_since_it_began() {
        // Acceptance: τ₁ by 10° and τ₂ by 30° reads Y.
        let mut rig = mock();
        rig.tilted(frame(Q3, Q3, MU1), 0.0, 0.0);
        let (seen, end) = rig.compass_drag(&[(5.0, 15.0), (10.0, 30.0)]);
        assert_eq!(seen.last().unwrap(), "Y z_μ1", "{seen:?}");
        rig.release(end);
        // At rest both are set: X.
        assert_eq!(rig.third(), "X z_q3");
        // τ₁ further: X.
        let mut rig = mock();
        rig.tilted(frame(Q3, Q3, MU1), 0.0, 0.0);
        let (seen, end) = rig.compass_drag(&[(15.0, 5.0), (30.0, 10.0)]);
        assert_eq!(seen.last().unwrap(), "X z_q3", "{seen:?}");
        rig.release(end);
        // A tie: τ₁.
        let mut rig = mock();
        rig.tilted(frame(Q3, Q3, MU1), 0.0, 0.0);
        let (seen, end) = rig.compass_drag(&[(20.0, 20.0)]);
        assert_eq!(seen.last().unwrap(), "X z_q3", "a tie is τ₁: {seen:?}");
        rig.release(end);
        // Since it began, not over its path: τ₂ out by 40° and back to 5°, τ₁ out to 10°, from a start with both set.
        let mut rig = mock();
        rig.tilted(frame(Q3, Q3, MU1), 20.0, 15.0);
        let (seen, end) = rig.compass_drag(&[(1.0, 40.0), (10.0, 5.0)]);
        assert_eq!(seen[0], "Y z_μ1", "{seen:?}");
        assert_eq!(seen[1], "X z_q3", "{seen:?}");
        rig.release(end);
        // Control: a rule that keeps τ₁ whatever the drag.
        let mut rig = mock();
        rig.tilted(frame(Q3, Q3, MU1), 0.0, 0.0);
        let (seen, end) = rig.compass_drag(&[(10.0, 30.0)]);
        rejects("a compass drag read as τ₁ however it moved", || {
            assert_eq!(seen.last().unwrap(), "X z_q3")
        });
        rig.release(end);
    }

    // === the colours ========================================================================================

    /// The colour the section of `text` naming `part` is painted in.
    fn section_colour(texts: &[Painted], part: &str) -> Color32 {
        texts
            .iter()
            .flat_map(|t| t.sections.iter())
            .find(|(s, _)| s.contains(part))
            .unwrap_or_else(|| panic!("no section {part} in {texts:?}"))
            .1
    }

    #[test]
    fn cube_the_third_axis_label_takes_the_active_gestures_colour() {
        let label_colour = |edge, t1, t2, mode: &str| -> (Color32, Color32, Color32, Color32) {
            let mut rig = mock();
            rig.tilted(frame(Q3, Q3, MU1), t1, t2);
            rig.mode(mode);
            let third = rig.on_edge(edge).sections[0].1;
            let h = rig.on_edge(WIDTH_EDGE).sections[0].1;
            let v = rig.on_edge(HEIGHT_EDGE).sections[0].1;
            let texts = rig.painted();
            let rect = layout().compass;
            let compass: Vec<Painted> = texts
                .into_iter()
                .filter(|t| rect.contains(t.rect.center()))
                .collect();
            let part = if t1 != 0.0 && mode == COMPASS_TILT {
                "τ₁ →"
            } else if mode == COMPASS_TILT {
                "τ₂ →"
            } else {
                "z_q3 ="
            };
            (third, h, v, section_colour(&compass, part))
        };
        let (slice, h1, v1, slice_line) = label_colour(DEPTH_EDGE, 0.0, 0.0, COMPASS_SLICE);
        let (tau1, h2, v2, tau1_line) = label_colour(DEPTH_EDGE, 20.0, 0.0, COMPASS_TILT);
        let (tau2, h3, v3, tau2_line) = label_colour(DEPTH_EDGE, 0.0, 15.0, COMPASS_TILT);
        // Three distinct gesture colours, each on its own readout line (G7).
        let distinct = |a: Color32, b: Color32, c: Color32| {
            assert!(a != b && a != c && b != c, "{a:?} {b:?} {c:?}");
        };
        distinct(slice, tau1, tau2);
        assert_eq!(tau1_line, tau1, "τ₁'s readout part takes its colour");
        assert_eq!(tau2_line, tau2, "τ₂'s readout part takes its colour");
        assert_eq!(
            slice_line, slice,
            "the slice's readout line takes its colour"
        );
        // H and V keep the theme's text colour in every case, none a gesture's.
        for c in [h1, v1, h2, v2, h3, v3] {
            assert_eq!(c, h1, "H and V take the one theme colour");
            assert!(
                ![tau1, tau2, slice].contains(&c),
                "H or V in a gesture colour"
            );
        }
        // The readout part of the other target is not in the active colour.
        let mut rig = mock();
        rig.tilted(frame(Q3, Q3, MU1), 20.0, 0.0);
        let texts = rig.painted();
        let other = section_colour(&texts, "τ₂ →");
        assert_ne!(other, tau1, "the other target's part in the active colour");
        // Control: one colour for all gestures.
        rejects("one colour for τ₁ and τ₂", || {
            distinct(slice, tau1, tau1)
        });
    }

    #[test]
    fn cube_a_tau2_drag_changes_the_labels_colour_while_it_lasts() {
        let mut rig = mock();
        rig.tilted(frame(Q3, Q3, MU1), 20.0, 0.0);
        let rest = rig.on_edge(DEPTH_EDGE).sections[0].1;
        let (_, end) = rig.slider_drag(TAU2, 30.0);
        let during = rig.on_edge(DEPTH_EDGE).sections[0].1;
        assert_ne!(
            during, rest,
            "the label's colour stays τ₁'s during τ₂'s drag"
        );
        rig.release(end);
        let after = rig.on_edge(DEPTH_EDGE).sections[0].1;
        assert_eq!(after, rest);
        rejects("the colour checked as changed after the drag ended", || {
            assert_ne!(
                after, rest,
                "the label's colour stays τ₁'s during τ₂'s drag"
            )
        });
        rejects("the drag's colour kept at rest", || {
            assert_eq!(during, rest)
        });
    }

    // === the plane ==========================================================================================

    /// `(q₁, q₂)` in `(e_a, e_b, e_T)`, of map at `(τ₁, τ₂)` with `X` and `Y`, in that frame's components.
    fn in_frame(q: &Z, t: usize) -> P3 {
        [q[ALPHA], q[BETA], q[t]]
    }

    fn plane_in(x: usize, y: usize, t1: f64, t2: f64, t: usize, p: P3) -> Vec<P3> {
        let (q1, q2) = map(ALPHA, BETA, x, y, t1, t2, 0.0, 1.0);
        cross_section(in_frame(&q1, t), in_frame(&q2, t), p)
    }

    #[test]
    fn cube_draws_the_gestures_plane_with_the_other_angle_at_0() {
        let iso = iso();
        // (20°, 15°), X = z_q3, Y = z_μ1: the cube is View::basis at (20°, 0°) in (e_a, e_b, e_q3).
        let mut rig = mock();
        rig.centred(frame(Q3, Q3, MU1), 20.0, 15.0);
        let fill = rig.fill();
        let want = plane_in(Q3, MU1, 20.0, 0.0, Q3, [0.0; 3]);
        assert_eq!(want.len(), 4, "a rectangle tilted about the cube's y");
        check_polygon(&fill, &want, &iso);
        // Controls: the plane with both angles, and the plane in Y's frame.
        let both = plane_in(Q3, Q3, 20.0, 15.0, Q3, [0.0; 3]);
        rejects("the plane drawn with τ₂ too", || {
            check_polygon(&fill, &both, &iso)
        });
        let in_y = plane_in(Q3, MU1, 0.0, 15.0, MU1, [0.0; 3]);
        rejects("the other gesture's plane", || {
            check_polygon(&fill, &in_y, &iso)
        });
        // τ₁ = 0, τ₂ = 15°: the Y gesture, in (e_a, e_b, e_μ1).
        let mut rig = mock();
        rig.centred(frame(Q3, Q3, MU1), 0.0, 15.0);
        check_polygon(
            &rig.fill(),
            &plane_in(Q3, MU1, 0.0, 15.0, MU1, [0.0; 3]),
            &iso,
        );
    }

    #[test]
    fn cube_during_a_tau2_drag_it_draws_tau2s_plane() {
        let iso = iso();
        let mut rig = mock();
        rig.centred(frame(Q3, Q3, MU1), 20.0, 15.0);
        let (_, end) = rig.slider_drag(TAU2, 30.0);
        let tau2_now = {
            let q2 = rig.snap().sim.plane.q2;
            q2[MU1].atan2(q2[BETA]).to_degrees()
        };
        // Eased: run the drawing to rest with the pointer held still.
        rig.settle();
        let during = rig.fill();
        let tau2_plane = plane_in(Q3, MU1, 0.0, tau2_now, MU1, [0.0; 3]);
        check_polygon(&during, &tau2_plane, &iso);
        rig.release(end);
        // Back at rest, X's plane.
        let tau1_plane = plane_in(Q3, MU1, 20.0, 0.0, Q3, [0.0; 3]);
        let rest = rig.fill();
        check_polygon(&rest, &tau1_plane, &iso);
        rejects("X's plane drawn during τ₂'s drag", || {
            check_polygon(&during, &tau1_plane, &iso)
        });
        rejects("τ₂'s plane kept at rest", || {
            check_polygon(&rest, &tau2_plane, &iso)
        });
    }

    #[test]
    fn cube_the_drawn_plane_passes_through_z0s_point_on_the_shown_frame() {
        // z₀'s component on the shown target over the half-range places the plane: on z_μ1 for Y, not on the normal.
        let iso = iso();
        let mut rig = mock();
        rig.centred(frame(Q3, Q3, MU1), 0.0, 15.0);
        let mut z0 = rig.snap().sim.plane.z0;
        z0[ALPHA] = 0.0;
        z0[BETA] = 0.0;
        z0[Q3] = 0.5 * Z0_HALF_RANGE;
        z0[MU1] = 0.25 * Z0_HALF_RANGE;
        rig.set(SimField::Z0(z0));
        rig.settle();
        let want = plane_in(Q3, MU1, 0.0, 15.0, MU1, [0.0, 0.0, 0.25]);
        check_polygon(&rig.fill(), &want, &iso);
        let wrong = plane_in(Q3, MU1, 0.0, 15.0, MU1, [0.0, 0.0, 0.5]);
        let fill = rig.fill();
        rejects("the plane through the normal's component", || {
            check_polygon(&fill, &wrong, &iso)
        });
    }

    #[test]
    fn cube_with_one_target_the_whole_plane_is_drawn_and_no_badge() {
        // X = Y = z_q3 at (20°, 15°): plane, both angles in (e_a, e_b, e_q3).
        let iso = iso();
        let mut rig = mock();
        rig.centred(frame(Q3, Q3, Q3), 20.0, 15.0);
        let fill = rig.fill();
        check_polygon(&fill, &plane_in(Q3, Q3, 20.0, 15.0, Q3, [0.0; 3]), &iso);
        assert!(
            !rig.painted().iter().any(|t| t.text == BADGE),
            "a badge with X = Y"
        );
        rejects("the plane with τ₂ dropped", || {
            check_polygon(&fill, &plane_in(Q3, Q3, 20.0, 0.0, Q3, [0.0; 3]), &iso)
        });
    }

    #[test]
    fn cube_slice_mode_draws_b2s_plane_in_the_normals_frame() {
        // G6: Slice mode with one angle set into a target off D: (e_a, e_b, e_D), where that tilt has no D component.
        let iso = iso();
        let mut rig = mock();
        rig.centred(frame(Q3, Q3, MU1), 0.0, 15.0);
        rig.mode(COMPASS_SLICE);
        let (q1, q2) = map(ALPHA, BETA, Q3, MU1, 0.0, 15.0, 0.0, 1.0);
        let want = cross_section(in_frame(&q1, Q3), in_frame(&q2, Q3), [0.0; 3]);
        let one = rig.fill();
        check_polygon(&one, &want, &iso);
        rejects("Y's frame's plane in Slice mode", || {
            check_polygon(&one, &plane_in(Q3, MU1, 0.0, 15.0, MU1, [0.0; 3]), &iso)
        });
        rejects("a badge with one angle set", || {
            assert!(rig.painted().iter().any(|t| t.text == BADGE), "the badge")
        });
        // G6: with both set and X ≠ Y, the third axis's rule's plane: X's, the badge shown.
        let mut rig = mock();
        rig.centred(frame(Q3, Q2, MU1), 20.0, 15.0);
        rig.mode(COMPASS_SLICE);
        assert!(rig.painted().iter().any(|t| t.text == BADGE), "the badge");
        let both = rig.fill();
        check_polygon(&both, &plane_in(Q2, MU1, 20.0, 0.0, Q2, [0.0; 3]), &iso);
        rejects("Y's plane with the badge in Slice mode", || {
            check_polygon(&both, &plane_in(Q2, MU1, 0.0, 15.0, MU1, [0.0; 3]), &iso)
        });
    }

    // === the badge ==========================================================================================

    /// Whether the badge is painted.
    fn badge(rig: &mut Rig) -> Option<Rect> {
        rig.painted()
            .iter()
            .find(|t| t.text == BADGE)
            .map(|t| t.rect)
    }

    #[test]
    fn cube_the_badge_shows_only_with_both_angles_set_into_different_targets() {
        for (f, t1, t2, want) in [
            (frame(Q3, Q3, MU1), 20.0, 15.0, true),
            (frame(Q3, Q3, MU1), -20.0, -15.0, true),
            (frame(Q3, Q3, MU1), 20.0, 0.0, false),
            (frame(Q3, Q3, MU1), 0.0, 15.0, false),
            (frame(Q3, Q3, MU1), 0.0, 0.0, false),
            (frame(Q3, Q3, Q3), 20.0, 15.0, false),
            (frame(Q3, MU1, MU1), 20.0, 15.0, false),
        ] {
            let mut rig = mock();
            rig.tilted(f, t1, t2);
            assert_eq!(badge(&mut rig).is_some(), want, "{f:?} ({t1}°, {t2}°)");
        }
        // Control: a check that reads the badge at X = Y as shown.
        let mut rig = mock();
        rig.tilted(frame(Q3, Q3, Q3), 20.0, 15.0);
        rejects("a badge at X = Y", || assert!(badge(&mut rig).is_some()));
    }

    #[test]
    fn cube_the_badge_click_sets_the_plucker_view_and_edits_nothing() {
        let mut rig = mock();
        rig.tilted(frame(Q3, Q3, MU1), 20.0, 15.0);
        let at = badge(&mut rig).expect("the badge").center();
        let (before, n0) = (rig.snap(), rig.applied());
        rig.click(at);
        assert_eq!(rig.app.manifold.compass.view, CompassView::Plucker);
        assert_eq!(rig.app.manifold.compass.mode, Touch::Tilt, "the mode stays");
        assert_eq!(rig.applied(), n0, "the view is the compass's own state");
        assert_eq!(rig.snap().history.undo_depth, before.history.undo_depth);
        assert!(badge(&mut rig).is_none(), "no badge in the Plücker view");
        // Control: a click beside it does not switch.
        let mut rig = mock();
        rig.tilted(frame(Q3, Q3, Q3), 20.0, 15.0);
        rig.click(at);
        rejects("the click where no badge is shown", || {
            assert_eq!(rig.app.manifold.compass.view, CompassView::Plucker)
        });
    }

    #[test]
    fn cube_the_badge_sits_in_the_top_right_corner_clear_of_the_drawing() {
        // G8: "the cube's top-right corner, clear of the drawing": it touches none of the cube's corners or edges.
        let mut rig = mock();
        rig.tilted(frame(Q3, Q3, MU1), 20.0, 15.0);
        let rect = badge(&mut rig).expect("the badge");
        let sq = compass::square(layout().compass);
        assert!(
            rect.center().x > sq.center().x && rect.center().y < sq.center().y,
            "the badge at {rect:?} in the square {sq:?}"
        );
        let iso = iso();
        let check = |rect: Rect| {
            // The cube's outer edges, sampled: the silhouette's hexagon and everything inside it is the drawing.
            let corners: [P3; 6] = [
                [-1.0, 1.0, -1.0],
                [1.0, 1.0, -1.0],
                [1.0, -1.0, -1.0],
                [1.0, -1.0, 1.0],
                [-1.0, -1.0, 1.0],
                [-1.0, 1.0, 1.0],
            ];
            for (i, a) in corners.iter().enumerate() {
                let b = corners[(i + 1) % 6];
                for k in 0..=50 {
                    let t = f64::from(k) / 50.0;
                    let p: P3 = std::array::from_fn(|n| a[n] + (b[n] - a[n]) * t);
                    let [px, py] = iso.at(p);
                    assert!(
                        !rect.contains(egui::pos2(px as f32, py as f32)),
                        "the badge {rect:?} covers the cube's outline at {p:?}: ({px}, {py})"
                    );
                }
            }
        };
        let button = rig
            .app
            .keyboard
            .place_of(crate::explore::COMPASS_BADGE)
            .expect("placed")
            .rect;
        check(button);
        rejects("a badge on the cube's centre", || {
            let [px, py] = iso.at([-1.0, 1.0, -1.0]);
            check(Rect::from_center_size(
                egui::pos2(px as f32, py as f32),
                egui::vec2(10.0, 10.0),
            ))
        });
    }

    #[test]
    fn cube_the_badge_is_the_last_sibling_and_enter_on_it_sets_the_plucker_view() {
        let mut rig = mock();
        rig.tilted(frame(Q3, Q3, MU1), 20.0, 15.0);
        let labels = rig.tree_labels(COMPASS);
        assert_eq!(labels.last().unwrap(), &BADGE, "{labels:?}");
        let shown = labels;
        let id = rig.sibling(BADGE);
        rig.focus(id);
        let depth = rig.snap().history.undo_depth;
        let cube = rig.app.manifold.compass.view;
        rig.key(Key::Enter, NONE);
        assert_eq!(rig.app.manifold.compass.view, CompassView::Plucker);
        rejects("the view before Enter", || {
            assert_eq!(cube, CompassView::Plucker)
        });
        assert_eq!(rig.snap().history.undo_depth, depth);
        let labels = rig.tree_labels(COMPASS);
        assert!(!labels.contains(&BADGE), "gone with the cube: {labels:?}");
        rejects("the siblings while the badge is shown", || {
            assert!(!shown.contains(&BADGE), "gone with the cube: {shown:?}")
        });
        assert!(
            !rig.focus_labels().is_empty()
                && rig
                    .app
                    .keyboard
                    .tree(Mode::Explore)
                    .valid_prefix(&rig.app.view.focus.path)
                    == rig.app.view.focus.path.len(),
            "the focus left on a scope that is gone: {:?}",
            rig.app.view.focus.path
        );
    }

    #[test]
    fn cube_a_focus_on_the_badge_when_it_goes_stays_in_the_tree() {
        let mut rig = mock();
        rig.tilted(frame(Q3, Q3, MU1), 20.0, 15.0);
        let id = rig.sibling(BADGE);
        rig.focus(id);
        let on_badge = rig.app.view.focus.path.clone();
        rig.set(SimField::Basis {
            q1: e(ALPHA, 1.0),
            q2: e(BETA, 1.0),
        });
        let tree = rig.app.keyboard.tree(Mode::Explore);
        let check = |path: &[String]| {
            assert_eq!(
                tree.valid_prefix(path),
                path.len(),
                "the focus {path:?} on a scope that left"
            );
            assert_eq!(path[0], COMPASS, "it stays in the Compass");
        };
        check(&rig.app.view.focus.path);
        rejects("the focus left on the gone badge", || check(&on_badge));
        rejects("the focus thrown out of the Compass", || {
            check(&["figure".to_owned()])
        });
    }

    // === a physical steer that takes D ==========

    /// `J` is this matrix over the ranges, so `J⁺ e_i ∝ e_i`: a cell's steer is the coordinate plane, whatever the scale.
    fn identity_j() -> &'static Matrix {
        Box::leak(Box::new(std::array::from_fn(|r| e(r, 1.0))))
    }

    /// A full-rank `J` whose preimages are off every axis, from a fixed-seed splitmix64: planes that only read on axes.
    fn dense_j() -> &'static Matrix {
        let mut x = 0x4d36_u64;
        let mut next = move || {
            x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = x;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
        };
        let a: Matrix = std::array::from_fn(|r| {
            std::array::from_fn(|c| 0.4 * (next() - 0.5) + if r == c { 1.0 } else { 0.0 })
        });
        Box::leak(Box::new(a))
    }

    /// The slice-axis rule as G4 states it, for planes on two axes: `z_q3`, or the first axis the plane does not show.
    fn slice_axis_of(i: usize, j: usize) -> usize {
        if i != Q3 && j != Q3 {
            return Q3;
        }
        (0..8).find(|k| *k != i && *k != j).unwrap()
    }

    /// A rig on the linear `J` in a physical view, at a tilted plane (`z_β × z_μ2`) no cell's steer leaves as it is, in `f`.
    fn physical_rig(view: CompassView, j: &'static Matrix, f: SliceFrame) -> Rig {
        let mut rig = mock();
        rig.chart((BETA, MU2), f, (0.35, 0.0, 0.0), 1.0);
        rig.app.manifold.compass.decoder = Decoder::Linear { a: j, shell: false };
        rig.app.manifold.compass.view = view;
        rig.idle(2);
        rig
    }

    fn click_cell(rig: &mut Rig, i: usize, j: usize) {
        let at = GridPlace::fit(compass::square(layout().compass))
            .cell_rect(i, j)
            .center();
        rig.click(at);
    }

    fn space_cell(rig: &mut Rig, i: usize, j: usize) {
        rig.focus(COMPASS_VIEW);
        rig.key(Key::Enter, NONE);
        assert_eq!(rig.app.view.focus.mode, KeyMode::Interaction);
        rig.app.manifold.compass.cursor = Some((i, j));
        rig.key(Key::Space, NONE);
    }

    #[test]
    fn cube_a_physical_steer_moves_d_and_the_targets_by_the_rule_in_one_entry() {
        let cases = [
            // Takes D: the rule's first axis not shown, the targets on the old D following.
            ((Q2, Q3), frame(Q3, Q3, Q3), frame(ALPHA, ALPHA, ALPHA)),
            ((ALPHA, Q3), frame(Q3, Q3, Q3), frame(BETA, BETA, BETA)),
            // Takes a D that is not z_q3: back to z_q3.
            ((ALPHA, BETA), frame(ALPHA, ALPHA, ALPHA), frame(Q3, Q3, Q3)),
            // Takes D, with targets of their own off the plane: they stay.
            ((Q2, Q3), frame(Q3, MU1, Q0), frame(ALPHA, MU1, Q0)),
            // Takes a target alone: it resets to D.
            ((Q0, Q1), frame(Q3, Q0, MU1), frame(Q3, Q3, MU1)),
            // Takes nothing: the frame stays.
            ((Q0, Q1), frame(Q3, Q3, Q3), frame(Q3, Q3, Q3)),
            ((Q0, Q1), frame(Q3, MU1, Q2), frame(Q3, MU1, Q2)),
        ];
        for view in [CompassView::Jacobi, CompassView::Shape] {
            for by_space in [false, true] {
                for ((i, j), start, want) in cases {
                    let at = format!("{view:?} ({i}, {j}) from {start:?}, Space {by_space}");
                    let mut rig = physical_rig(view, identity_j(), start);
                    let (before, n0) = (rig.snap(), rig.applied());
                    if by_space {
                        space_cell(&mut rig, i, j);
                    } else {
                        click_cell(&mut rig, i, j);
                    }
                    let after = rig.snap();
                    assert_eq!(rig.applied() - n0, 1, "one SetField: {at}");
                    check_one(
                        1,
                        i64::from(after.history.undo_depth) - i64::from(before.history.undo_depth),
                    );
                    assert!(close(&after.sim.plane.q1, &e(i, 1.0), 1e-9), "{at}");
                    assert!(close(&after.sim.plane.q2, &e(j, 1.0), 1e-9), "{at}");
                    assert_eq!(after.sim.slice.frame, want, "{at}");
                    rig.undo();
                    let back = rig.snap();
                    assert_eq!(back.sim.slice.frame, start, "one Ctrl+Z, the frame: {at}");
                    assert_eq!(
                        back.sim.plane, before.sim.plane,
                        "one Ctrl+Z, the plane: {at}"
                    );
                }
            }
        }
        // The cube then reads it: D left the plane, H and V on the steered pair.
        let mut rig = physical_rig(CompassView::Jacobi, identity_j(), frame(Q3, Q3, Q3));
        click_cell(&mut rig, Q2, Q3);
        rig.app.manifold.compass.view = CompassView::Cube;
        rig.settle();
        check_on_edges(&mut rig, "H z_q2", "D z_α", "V z_q3");
        // Control: the same plane by a basis edit alone, the steer before this rule, leaves D on z_q3 in the contract.
        let mut rig = physical_rig(CompassView::Jacobi, identity_j(), frame(Q3, Q3, Q3));
        rig.set(SimField::Basis {
            q1: e(Q2, 1.0),
            q2: e(Q3, 1.0),
        });
        let left = rig.snap().sim.slice.frame;
        rejects("a physical steer that leaves D in the plane", || {
            assert_eq!(left, frame(ALPHA, ALPHA, ALPHA))
        });
    }

    /// Every cell of both views, the property G1 and G4 give: no dimension twice, whatever plane a steer lands on.
    #[test]
    fn cube_no_physical_steer_leaves_d_or_a_target_on_the_plane_it_reads() {
        let distinct = |after: &Snapshot, at: &str| {
            let f = after.sim.slice.frame;
            let v = View::framed(&after.sim.plane, Some(&f));
            for (name, axis) in [("D", f.normal), ("X", f.tilt_x), ("Y", f.tilt_y)] {
                let axis = axis as usize;
                assert!(
                    axis != v.a && axis != v.b,
                    "{name} = {axis} on the plane read ({}, {}): {at}",
                    v.a,
                    v.b
                );
            }
        };
        for view in [CompassView::Jacobi, CompassView::Shape] {
            // The planes on two axes, where the rule's answer is known.
            let start = frame(Q3, Q3, Q3);
            let mut rig = physical_rig(view, identity_j(), start);
            for i in 0..8 {
                for j in i + 1..8 {
                    let at = format!("identity, {view:?} ({i}, {j})");
                    let before = rig.snap();
                    click_cell(&mut rig, i, j);
                    let after = rig.snap();
                    let d = slice_axis_of(i, j);
                    assert_eq!(after.sim.slice.frame, frame(d, d, d), "{at}");
                    distinct(&after, &at);
                    rig.undo();
                    assert_eq!(rig.snap().sim.slice.frame, start, "{at}");
                    assert_eq!(rig.snap().sim.plane, before.sim.plane, "{at}");
                }
            }
            // Planes off every axis, read by the reader.
            for start in [frame(Q3, Q3, Q3), frame(ALPHA, Q0, MU1)] {
                let mut rig = physical_rig(view, dense_j(), start);
                for i in 0..8 {
                    for j in i + 1..8 {
                        let at = format!("dense, {view:?} ({i}, {j}) from {start:?}");
                        let before = rig.snap();
                        click_cell(&mut rig, i, j);
                        let after = rig.snap();
                        assert_ne!(after.sim.plane, before.sim.plane, "it steered: {at}");
                        check_one(
                            1,
                            i64::from(after.history.undo_depth)
                                - i64::from(before.history.undo_depth),
                        );
                        distinct(&after, &at);
                        rig.undo();
                        assert_eq!(rig.snap().sim.slice.frame, start, "{at}");
                    }
                }
            }
        }
        // Control: the property fires on a D left in the plane.
        let mut rig = physical_rig(CompassView::Jacobi, identity_j(), frame(Q3, Q3, Q3));
        rig.set(SimField::Basis {
            q1: e(Q2, 1.0),
            q2: e(Q3, 1.0),
        });
        let left = rig.snap();
        rejects("a D on the plane", || distinct(&left, "control"));
    }

    /// §G4: chart changes turn about the pin; the frame moving in the same edit changes neither that nor the one entry.
    #[test]
    fn cube_a_locked_physical_steer_onto_d_turns_about_the_pin_in_one_entry() {
        let mut rig = physical_rig(CompassView::Jacobi, identity_j(), frame(Q3, Q3, Q3));
        let p = rig.snap().sim.plane;
        let (s, t) = (0.75, 0.25);
        let anchor = add(&add(&p.z0, 2.0 * s - 1.0, &p.q1), 2.0 * t - 1.0, &p.q2);
        rig.set(SimField::Lock(Lock {
            locked: true,
            z_locked: anchor,
        }));
        let before = rig.snap();
        click_cell(&mut rig, Q2, Q3);
        let after = rig.snap();
        check_one(
            1,
            i64::from(after.history.undo_depth) - i64::from(before.history.undo_depth),
        );
        assert_eq!(after.sim.slice.frame, frame(ALPHA, ALPHA, ALPHA));
        let want = add(
            &add(&p.z0, 2.0 * s - 1.0, &add(&p.q1, -1.0, &e(Q2, 1.0))),
            2.0 * t - 1.0,
            &add(&p.q2, -1.0, &e(Q3, 1.0)),
        );
        assert!(
            close(&after.sim.plane.z0, &want, 1e-9),
            "z₀ {:?}, want {want:?}",
            after.sim.plane.z0
        );
        rejects("the z₀ a free steer keeps", || {
            assert!(close(&after.sim.plane.z0, &p.z0, 1e-9))
        });
        rig.undo();
        let back = rig.snap();
        assert_eq!(back.sim.plane, before.sim.plane, "one Ctrl+Z, the plane");
        assert_eq!(back.sim.slice.frame, frame(Q3, Q3, Q3), "and the frame");
    }

    /// A refused cell edits nothing: not the basis, and not the frame the plane would have moved.
    #[test]
    fn cube_a_refused_physical_steer_keeps_the_frame() {
        // Rank 7 with the shell's normal e_q3, so √(1 − n_i² − n_j²) = 0 on any cell holding z_q3: refused.
        let mut a: Matrix = *identity_j();
        a[Q3] = [0.0; 8];
        let mut rig = physical_rig(CompassView::Jacobi, identity_j(), frame(Q3, Q3, Q3));
        rig.app.manifold.compass.decoder = Decoder::Linear {
            a: Box::leak(Box::new(a)),
            shell: true,
        };
        rig.idle(2);
        let (before, n0) = (rig.snap(), rig.applied());
        click_cell(&mut rig, Q2, Q3);
        let after = rig.snap();
        let check = |applied: usize, s: &Snapshot| {
            assert_eq!(applied, n0, "no SetField");
            assert_eq!(s.history.undo_depth, before.history.undo_depth);
            assert_eq!(s.sim.slice.frame, before.sim.slice.frame);
            assert_eq!(s.sim.plane, before.sim.plane);
        };
        check(rig.applied(), &after);
        // Control: a cell off the normal on the same J does steer, so the click was on the grid, and the check fails on it.
        click_cell(&mut rig, Q0, Q1);
        let steered = rig.snap();
        assert!(close(&steered.sim.plane.q1, &e(Q0, 1.0), 1e-9));
        let applied = rig.applied();
        rejects("an accepted steer, checked as refused", || {
            check(applied, &steered)
        });
    }
}
