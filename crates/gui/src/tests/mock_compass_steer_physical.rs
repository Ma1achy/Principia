//! `mock_compass_steer_physical` (REQ-GUI-200; render_gui_spec § "The compass: look and views (R-451, R-452)"; R-550,
//! R-633): a click on a physical cell steers to a plane whose pushforward lights the cell at ±1; a cell needing the
//! energy shell's normal is refused, logged, with no `SetField`; each steer is one `SetField`, logged, undone by one
//! Ctrl+Z; the Shape view's pole refuses, naming it. Each check also runs on an input it must reject (R-176, through
//! `rejects`).

use eframe::egui::{Event, Key, Modifiers, Rect, Shape};
use engine::contract::set_field::{Edit, SimField};
use engine::contract::sim_config::{Latent, Links, Lock, Plane, SimConfig, SliceFrame, LATENT_DIM};

use super::compass_physical_views::{leaked, linear_a, missing};
use super::compass_support::{app_at, is_tilt, plane, setfields, square, view};
use super::support::{click_scope, press, rejects};
use crate::app::App;
use crate::capture::{PIXELS_PER_POINT, SIZE};
use crate::explore::compass::physical::{
    self, latent_jacobian, pushforward, refusal_line, smaller_singular, steer, steer_on, Decoder,
    Inverse, Matrix, Refusal, Set, CUT, TOLERANCE,
};
use crate::explore::compass::views::{orthonormal, upper, CompassView, GridPlace};
use crate::explore::manifold_view::{dot, frame_edit, lock_edit, norm, point, View};
use crate::explore::{COMPASS, COMPASS_JACOBI, COMPASS_SHAPE};
use crate::headless::Headless;
use crate::layout::Layout;
use crate::side::MockSide;

/// A tilted, zoomed start plane.
fn start() -> Plane {
    plane(&view(20.0, -15.0, 10.0, 0.8), [0.1, -0.3, 0.25])
}

/// The app in the Jacobi view at `p` with the decoder `d`.
fn app_with(p: &Plane, d: Decoder, id: &'static str) -> (App<MockSide>, Headless) {
    let (mut app, mut h) = app_at(p);
    app.manifold.compass.decoder = d;
    click_scope(&mut h, &mut app, id);
    let _ = h.frame(&mut app, Vec::new());
    (app, h)
}

/// Clicks cell `(i, j)` of the grid, then a frame for the snapshot to follow.
fn click_cell(h: &mut Headless, app: &mut App<MockSide>, i: usize, j: usize) {
    let at = GridPlace::fit(square(h)).cell_rect(i, j).center();
    for events in crate::capture::click(at) {
        let _ = h.frame(app, events);
    }
    let _ = h.frame(app, Vec::new());
}

/// Asserts `after`'s pushforward through `J` at its `z₀` lights `(i, j)` at ±1 and nothing else.
fn check_lit(d: &Decoder, set: Set, after: &Plane, (i, j): (usize, usize), within: f64) {
    let links = Links::defaults();
    let push = pushforward(&latent_jacobian(d, set, &links, &after.z0), after);
    for (a, b) in upper() {
        let want = if (a, b) == (i, j) { 1.0 } else { 0.0 };
        assert!(
            (push.grid[a][b].abs() - want).abs() <= within,
            "steered to ({i}, {j}): cell ({a}, {b}) {}",
            push.grid[a][b]
        );
    }
}

/// Asserts `after` is `before` with an orthogonal pair at the lengths it had, `z₀` kept.
fn check_apply_form(before: &Plane, after: &Plane) {
    assert_eq!(after.z0, before.z0, "z₀ kept");
    assert!(dot(&after.q1, &after.q2).abs() <= 1e-12, "Gram–Schmidt");
    assert!(
        (norm(&after.q1) - norm(&before.q1)).abs() <= 1e-12,
        "|q₁| kept"
    );
    assert!(
        (norm(&after.q2) - norm(&before.q2)).abs() <= 1e-12,
        "|q₂| kept"
    );
}

/// One Ctrl+Z, then a frame.
fn ctrl_z(h: &mut Headless, app: &mut App<MockSide>) {
    press(h, app, Key::Z, Modifiers::CTRL);
    let _ = h.frame(app, Vec::new());
}

#[test]
fn mock_compass_steer_physical_every_cell_on_the_fixture_lights() {
    let d = Decoder::Linear {
        a: linear_a(),
        shell: false,
    };
    let p = start();
    let (mut app, mut h) = app_with(&p, d, COMPASS_JACOBI);
    let before = app.snapshot().sim.plane.clone();
    let start_frame = app.snapshot().sim.slice.frame;
    let mut moved = None;
    // A steer's log, `(SetField kinds, console lines)`, on the basis alone and on the frame too.
    let (mut basis_log, mut frame_log) = (None, None);
    for (i, j) in upper() {
        let (rows, depth) = (app.console().len(), app.snapshot().history.undo_depth);
        click_cell(&mut h, &mut app, i, j);
        let after = app.snapshot().sim.plane.clone();
        // One SetField carrying the basis: on the slice frame too where the plane takes it (R-459 G4).
        let frame = app.snapshot().sim.slice.frame;
        let log = (
            setfields(&app, rows),
            app.console()[rows..]
                .iter()
                .map(|e| e.message.clone())
                .collect::<Vec<_>>(),
        );
        // The frame moves where its indices do; its angles follow every steer that writes the basis.
        let indices = |f: SliceFrame| (f.normal, f.tilt_x, f.tilt_y);
        let took = indices(frame) != indices(start_frame);
        check_steer_logged(&log, took);
        if !took {
            basis_log.get_or_insert(log);
        } else {
            moved = Some(frame);
            frame_log.get_or_insert(log);
        }
        assert_eq!(app.snapshot().history.undo_depth, depth + 1);
        check_lit(&d, Set::Jacobi, &after, (i, j), 1e-9);
        check_apply_form(&before, &after);
        // The Manifold view's sliders read the plane, as after Apply.
        assert_eq!(
            View::of(&after).scale,
            View::read(&app.snapshot().sim).scale
        );
        ctrl_z(&mut h, &mut app);
        assert_eq!(app.snapshot().sim.plane, before, "undone by one Ctrl+Z");
        check_frame_undone(app.snapshot().sim.slice.frame, start_frame);
        assert_eq!(app.snapshot().history.undo_depth, depth);
    }
    let moved = moved.expect("a steer that took the slice normal");
    rejects("an undo that leaves the steer's frame", || {
        check_frame_undone(moved, start_frame)
    });
    let basis_log = basis_log.expect("a steer that kept the frame");
    let frame_log = frame_log.expect("a steer that moved the frame");
    rejects("a frame steer logged as a basis edit", || {
        check_steer_logged(&basis_log, true)
    });
    rejects("a basis steer logged as a frame edit", || {
        check_steer_logged(&frame_log, false)
    });
    rejects(
        "a frame steer's SetField with a basis edit's console line",
        || check_steer_logged(&(frame_log.0.clone(), basis_log.1.clone()), true),
    );
    rejects(
        "a basis steer's SetField with a frame edit's console line",
        || check_steer_logged(&(basis_log.0.clone(), frame_log.1.clone()), false),
    );
}

/// Asserts a steer logged `(kinds, lines)`: one SetField, on the frame too where it `moved` the frame and on the
/// basis alone where not, with its console line.
fn check_steer_logged((kinds, lines): &(Vec<&'static str>, Vec<String>), moved: bool) {
    // A basis steer is logged on the basis, or, where the stored angles follow it, as a tilt: the frame's angles with
    // the basis, its indices kept (`is_tilt`).
    let kind = if moved { "other" } else { "basis" };
    let logged = |m: &str| {
        if moved {
            m.starts_with("SetField Slice.frame Plane.q1 Plane.q2 ") && !is_tilt(m)
        } else {
            m.starts_with("SetField Plane.q1 Plane.q2 ") || is_tilt(m)
        }
    };
    assert_eq!(kinds, &[kind], "one SetField on the basis");
    assert!(
        lines.iter().any(|m| logged(m)),
        "the steer logged in the console"
    );
}

/// Asserts one Ctrl+Z after a steer left the slice frame `got` the frame it started on.
fn check_frame_undone(got: SliceFrame, start: SliceFrame) {
    assert_eq!(got, start, "the frame too");
}

/// `sim` from the mock at the plane `p`.
fn sim_at(p: &Plane) -> SimConfig {
    let (app, _h) = app_at(p);
    app.snapshot().sim.clone()
}

/// The basis of a steer's edit.
fn basis_of(edit: Result<engine::contract::set_field::SetField, Refusal>) -> (Latent, Latent) {
    match edit.expect("accepted").edit {
        Edit::Sim(SimField::Basis { q1, q2 }) => (q1, q2),
        other => panic!("not a basis: {other:?}"),
    }
}

#[test]
fn mock_compass_steer_physical_is_the_preimage_orthonormalised() {
    let a = linear_a();
    let d = Decoder::Linear { a, shell: false };
    let sim = sim_at(&start());
    let links = Links::defaults();
    let j = latent_jacobian(&d, Set::Shape, &links, &sim.plane.z0);
    let inverse = Inverse::of(&j, CUT);
    assert_eq!(inverse.kept, 8, "nothing dropped: J⁺ = J⁻¹");
    // J J⁺ e_i = e_i.
    for i in 0..LATENT_DIM {
        let back = physical::apply(&j, &inverse.preimage(i));
        for (k, x) in back.iter().enumerate() {
            let want = if k == i { 1.0 } else { 0.0 };
            assert!((x - want).abs() <= 1e-9, "J J⁺ e_{i} at {k}: {x}");
        }
    }
    let (q1, q2) = basis_of(steer(&d, Set::Shape, &sim, 2, 6).expect("a cell"));
    let (e1, e2) = orthonormal(&Plane {
        z0: sim.plane.z0,
        q1: inverse.preimage(2),
        q2: inverse.preimage(6),
    })
    .expect("a plane");
    let (n1, n2) = (norm(&sim.plane.q1), norm(&sim.plane.q2));
    for k in 0..LATENT_DIM {
        assert!((q1[k] - n1 * e1[k]).abs() <= 1e-12, "q₁ ∝ J⁺ e_i");
        assert!((q2[k] - n2 * e2[k]).abs() <= 1e-12, "q₂ by Gram–Schmidt");
    }
    // The diagonal, below it and off the grid: no cell.
    for (i, j) in [(0, 0), (5, 2), (7, 7), (0, LATENT_DIM)] {
        assert_eq!(steer(&d, Set::Jacobi, &sim, i, j), None, "({i}, {j})");
    }
    assert!(steer(&d, Set::Jacobi, &sim, 6, 7).is_some());
    // Control: a steer that skips the Gram–Schmidt step is no orthogonal pair.
    let raw = Plane {
        z0: sim.plane.z0,
        q1: inverse
            .preimage(2)
            .map(|x| x * n1 / norm(&inverse.preimage(2))),
        q2: inverse
            .preimage(6)
            .map(|x| x * n2 / norm(&inverse.preimage(6))),
    };
    rejects("a steer without Gram–Schmidt", || {
        check_apply_form(&sim.plane, &raw)
    });
}

/// The rank-7 fixture standing for an `E*` chart: the shell's normal is `e_row`.
fn shell_fixture(row: usize) -> Decoder {
    Decoder::Linear {
        a: missing(linear_a(), row),
        shell: true,
    }
}

#[test]
fn mock_compass_steer_physical_refuses_the_shell_normal_and_logs_it() {
    let d = shell_fixture(4);
    let (mut app, mut h) = app_with(&start(), d, COMPASS_JACOBI);
    let before = app.snapshot().sim.plane.clone();
    let (rows, depth) = (app.console().len(), app.snapshot().history.undo_depth);
    let warnings = app.counts().warnings;
    for (i, j) in [(4, 6), (0, 4)] {
        click_cell(&mut h, &mut app, i, j);
        let line = refusal_line(Set::Jacobi, i, j, Refusal::EnergyShell);
        assert!(line.contains("normal to the energy shell"), "{line}");
        assert!(
            app.console()[rows..].iter().any(|e| e.message == line),
            "logged: {line}"
        );
    }
    assert_eq!(app.counts().warnings, warnings + 2);
    assert!(setfields(&app, rows).is_empty(), "no SetField");
    assert_eq!(app.snapshot().sim.plane, before);
    assert_eq!(app.snapshot().history.undo_depth, depth);
    // A cell clear of the normal is steered.
    click_cell(&mut h, &mut app, 0, 6);
    assert_eq!(setfields(&app, rows), ["basis"]);
    check_lit(
        &d,
        Set::Jacobi,
        &app.snapshot().sim.plane.clone(),
        (0, 6),
        1e-9,
    );
    // Control: a steer accepted on the refused case fails this test's check.
    let sim = app.snapshot().sim.clone();
    let refused = steer(&d, Set::Jacobi, &sim, 4, 6).expect("a cell");
    assert_eq!(refused, Err(Refusal::EnergyShell));
    let accepted = steer(&d, Set::Jacobi, &sim, 0, 6).expect("a cell");
    rejects("a steer accepted on a refused case", || {
        assert_eq!(accepted, Err(Refusal::EnergyShell))
    });
}

#[test]
fn mock_compass_steer_physical_the_test_is_on_the_projector() {
    // RQ-344's (a2): scale-free. Scaling J moves [J⁺e_i, J⁺e_j]'s singular value, never [P e_i, P e_j]'s.
    let a = linear_a();
    let big: Matrix = a.map(|row| row.map(|x| x * 1e6));
    let (small_inverse, big_inverse) = (Inverse::of(a, CUT), Inverse::of(&big, CUT));
    let (a2_small, a2_big) = (small_inverse.smaller(1, 5), big_inverse.smaller(1, 5));
    assert!((a2_small - 1.0).abs() <= 1e-9, "P = I: {a2_small}");
    assert!((a2_big - 1.0).abs() <= 1e-9, "P = I: {a2_big}");
    assert!(a2_small >= TOLERANCE);
    // Control: the (a1) test, which scales with J, would refuse the same full-rank cell at this scale.
    let a1 = smaller_singular(&big_inverse.preimage(1), &big_inverse.preimage(5));
    rejects("a refusal test on [J⁺e_i, J⁺e_j]", || {
        assert!(a1 >= TOLERANCE, "(a1) {a1}")
    });
}

/// The boundary of the tolerance: a rank-7 fixture whose normal `n` leaves `[P e_0, P e_1]` a smaller singular value `σ`.
fn tilted_normal(sigma: f64) -> Decoder {
    // n = (√(1−σ²), 0, σ, 0, …): the projector's value on (e₀, e₁) is exactly σ.
    let c = (1.0 - sigma * sigma).sqrt();
    let mut m = [[0.0; LATENT_DIM]; LATENT_DIM];
    // x = Σ_k z_k b_k, b_k an orthonormal basis of n's complement as columns: t in the plane of n, the other axes.
    m[0][0] = sigma;
    m[2][0] = -c;
    for (k, r) in [1, 3, 4, 5, 6, 7].into_iter().enumerate() {
        m[r][k + 1] = 1.0;
    }
    Decoder::Linear {
        a: leaked(m),
        shell: true,
    }
}

#[test]
fn mock_compass_steer_physical_refuses_below_the_tolerance_only() {
    let sim = sim_at(&Plane {
        z0: [0.0; LATENT_DIM],
        ..start()
    });
    let links = Links::defaults();
    // Each side of the tolerance. The ranges rescale the rows, moving σ from the fixture's, so the check reads the value.
    let ratio = |d: &Decoder| {
        Inverse::of(&latent_jacobian(d, Set::Jacobi, &links, &sim.plane.z0), CUT).smaller(0, 1)
    };
    // The refusal flips exactly where the value crosses the tolerance.
    let mut seen = (false, false);
    for k in 1..60 {
        let s = f64::from(k) / 60.0;
        let d = tilted_normal(s);
        let value = ratio(&d);
        let verdict = steer(&d, Set::Jacobi, &sim, 0, 1).expect("a cell");
        if value < TOLERANCE {
            assert_eq!(verdict, Err(Refusal::EnergyShell), "σ = {value}");
            seen.0 = true;
        } else {
            assert!(verdict.is_ok(), "σ = {value}");
            seen.1 = true;
        }
    }
    assert_eq!(seen, (true, true), "both sides of the tolerance");
    assert_eq!(TOLERANCE, 0.1, "REQ-GUI-346's proposal");
    assert_eq!(CUT, 1e-9, "REQ-GUI-410's start");
    // The test's value is the light the steer can reach: the steered plane's cell is that smaller singular value.
    let d = tilted_normal(0.5);
    let j = latent_jacobian(&d, Set::Jacobi, &links, &sim.plane.z0);
    let value = Inverse::of(&j, CUT).smaller(0, 1);
    let (q1, q2) = basis_of(steer(&d, Set::Jacobi, &sim, 0, 1).expect("a cell"));
    let push = pushforward(
        &j,
        &Plane {
            z0: sim.plane.z0,
            q1,
            q2,
        },
    );
    assert!(
        (push.grid[0][1].abs() - value).abs() <= 1e-9,
        "the cell lit at {} for σ = {value}",
        push.grid[0][1]
    );
    rejects("a plane lit at ±1 out of J's range", || {
        assert!((push.grid[0][1].abs() - 1.0).abs() <= 1e-9)
    });
}

/// The latent point of the Shape sphere's `+w` pole, `α = π/4`, `β = π/2`, at equal-ish masses and moving.
fn at_pole() -> Latent {
    [0.0, 0.0, 0.3, -0.2, 0.5, 0.1, 0.0, 0.0]
}

/// Whether the frame's readout carries the pole's line, the pointer `off` the figure's centre.
fn pole_line_shown(p: &Plane, off: eframe::egui::Vec2) -> (bool, Latent) {
    let (mut app, mut h) = app_with(p, Decoder::default(), COMPASS_SHAPE);
    let figure = Layout::new(h.screen(), crate::capture::PIXELS_PER_POINT).figure;
    let moved = Event::PointerMoved(figure.center() + off);
    let _ = h.frame(&mut app, vec![moved]);
    let _ = h.frame(&mut app, Vec::new());
    let hover = app.manifold.compass.hover.expect("over the figure");
    let texts = super::support::frame_texts(&mut h, &mut app);
    let shown = texts.contains(&physical::POLE_LINE.to_owned());
    (shown, physical::latent_point(p, Some(hover)))
}

#[test]
fn mock_compass_steer_physical_the_pole_line_reads_the_hovered_point() {
    let (d, links) = (Decoder::default(), Links::defaults());
    let is_pole = |z: &Latent| physical::at_pole(&d, Set::Shape, &links, z);
    let off = eframe::egui::vec2(90.0, -70.0);
    // z₀ at the pole, the pixel under the pointer off it: the grid's point, so no line.
    let mut p = start();
    p.z0 = at_pole();
    let (shown, hovered) = pole_line_shown(&p, off);
    assert!(is_pole(&p.z0) && !is_pole(&hovered), "at {hovered:?}");
    assert!(!shown, "z₀'s pole under a grid taken off it");
    // z₀ off the pole, the pixel under the pointer on it: the line.
    let mut q = start();
    q.z0 = std::array::from_fn(|k| at_pole()[k] - (hovered[k] - p.z0[k]));
    let (shown, hovered) = pole_line_shown(&q, off);
    assert!(!is_pole(&q.z0) && is_pole(&hovered), "z₀ {:?}", q.z0);
    assert!(shown, "the hovered pole named");
    // Control: the line read at z₀ would say the reverse.
    rejects("the line read at z₀", || {
        assert_eq!(is_pole(&q.z0), shown)
    });
}

/// The drawn rect of the text `wanted`, and its rows, in `shapes`.
fn laid(shapes: &[Shape], wanted: &str) -> Option<(Rect, usize)> {
    shapes.iter().find_map(|s| match s {
        Shape::Text(t) if t.galley.text() == wanted => Some((
            t.galley.rect.translate(t.pos.to_vec2()),
            t.galley.rows.len(),
        )),
        _ => None,
    })
}

#[test]
fn mock_compass_steer_physical_the_pole_line_fits_the_panel() {
    // At the artboard's window size: the rates' stretch at the very pole.
    let mut p = start();
    p.z0 = at_pole();
    let (mut app, mut h) = app_with(&p, Decoder::default(), COMPASS_SHAPE);
    let size = h.screen().size() * PIXELS_PER_POINT;
    assert_eq!(
        [size.x as u32, size.y as u32],
        SIZE,
        "the artboard's window"
    );
    let grid = GridPlace::fit(square(&h)).rect();
    let shapes = super::support::shapes(&mut h, &mut app);
    let (line, rows) = laid(&shapes, physical::POLE_LINE).expect("the pole's line");
    assert_eq!(rows, 1, "one line: {line:?}");
    assert!(square(&h).contains_rect(line), "under the grid: {line:?}");
    assert!(!line.intersects(grid), "clear of the cells: {line:?}");
    // Degenerate at the pole as well: the message under the line, both in the square.
    let mut flat = p.clone();
    flat.q2 = flat.q1;
    let (mut app, mut h) = app_with(&flat, Decoder::default(), COMPASS_SHAPE);
    let shapes = super::support::shapes(&mut h, &mut app);
    let (first, _) = laid(&shapes, physical::POLE_LINE).expect("the pole's line");
    let (second, _) = laid(&shapes, physical::DEGENERATE).expect("the message");
    assert!(square(&h).contains_rect(first.union(second)), "{second:?}");
    assert!(first.max.y <= second.min.y, "{first:?} over {second:?}");
    // Control: the line a row higher is over the cells.
    let up = line.translate(eframe::egui::vec2(0.0, -line.height()));
    rejects("the line a row up", || {
        assert!(!up.intersects(grid), "over the cells: {up:?}")
    });
}

#[test]
fn mock_compass_steer_physical_at_the_shape_pole_names_it() {
    let mut p = start();
    p.z0 = at_pole();
    let d = Decoder::default();
    let (mut app, mut h) = app_with(&p, d, COMPASS_SHAPE);
    assert_eq!(app.manifold.compass.view, CompassView::Shape);
    let (rows, depth) = (app.console().len(), app.snapshot().history.undo_depth);
    click_cell(&mut h, &mut app, 4, 6);
    let line = refusal_line(Set::Shape, 4, 6, Refusal::Pole);
    assert!(line.contains("the chart's pole"), "{line}");
    assert!(
        app.console()[rows..].iter().any(|e| e.message == line),
        "logged: {:?}",
        &app.console()[rows..]
    );
    assert!(setfields(&app, rows).is_empty());
    assert_eq!(app.snapshot().history.undo_depth, depth);
    // The readout names the pole as the chart's singularity.
    let texts = super::support::frame_texts(&mut h, &mut app);
    assert!(texts.contains(&physical::POLE_LINE.to_owned()), "named");
    // Off the pole the same cell is steered, in the same view.
    let sim = app.snapshot().sim.clone();
    let mut off = sim.clone();
    off.plane.z0[0] = 0.8;
    off.plane.z0[1] = -1.1;
    assert!(steer(&d, Set::Shape, &off, 4, 6).expect("a cell").is_ok());
    // The Jacobi view has no pole there.
    assert!(steer(&d, Set::Jacobi, &sim, 4, 6).expect("a cell").is_ok());
    // A pole on an E* chart that costs J more than the shell's value names the pole first.
    let shell = Decoder::Real { e_star: Some(0.0) };
    let kept = Inverse::of(
        &latent_jacobian(&shell, Set::Shape, &sim.links, &sim.plane.z0),
        physical::CUT,
    )
    .kept;
    assert!(
        kept < 7,
        "kept {kept}: the shell alone would account for it"
    );
    assert_eq!(
        steer(&shell, Set::Shape, &sim, 4, 6),
        Some(Err(Refusal::Pole))
    );
    rejects("a refusal naming the shell at the pole", || {
        assert_eq!(
            steer(&d, Set::Shape, &sim, 4, 6),
            Some(Err(Refusal::EnergyShell))
        )
    });
}

#[test]
fn mock_compass_steer_physical_the_reasons_are_r_550_j6s() {
    assert_eq!(Refusal::EnergyShell.reason(), "normal to the energy shell");
    assert_eq!(Refusal::Pole.reason(), "the chart's pole");
    assert_eq!(Refusal::Saturated.reason(), "a saturated link");
    assert_eq!(
        refusal_line(Set::Jacobi, 0, 2, Refusal::Saturated),
        "steer to α × p_ρx refused: a saturated link"
    );
    assert_eq!(
        refusal_line(Set::Shape, 4, 5, Refusal::EnergyShell),
        "steer to L_z × dR/dt refused: normal to the energy shell"
    );
    rejects("a line that names no reason", || {
        assert!(refusal_line(Set::Shape, 4, 5, Refusal::Pole).contains("saturated"))
    });
}

#[test]
fn mock_compass_steer_physical_locked_turns_about_the_pin() {
    let d = Decoder::Linear {
        a: linear_a(),
        shell: false,
    };
    let (mut app, mut h) = app_with(&start(), d, COMPASS_JACOBI);
    let p = app.snapshot().sim.plane.clone();
    let anchor = point(&p, 0.3, 0.7);
    app.set_field(lock_edit(Lock {
        locked: true,
        z_locked: anchor,
    }));
    let _ = h.frame(&mut app, Vec::new());
    let depth = app.snapshot().history.undo_depth;
    click_cell(&mut h, &mut app, 1, 3);
    let after = app.snapshot().sim.plane.clone();
    let at = point(&after, 0.3, 0.7);
    for k in 0..LATENT_DIM {
        assert!((at[k] - anchor[k]).abs() <= 1e-12, "the pin's point moved");
    }
    assert_eq!(app.snapshot().history.undo_depth, depth + 1, "one entry");
    ctrl_z(&mut h, &mut app);
    assert_eq!(app.snapshot().sim.plane, p);
    rejects("a pin that moved", || {
        let moved = point(&after, 0.2, 0.7);
        for k in 0..LATENT_DIM {
            assert!((moved[k] - anchor[k]).abs() <= 1e-12);
        }
    });
}

#[test]
fn mock_compass_steer_physical_from_the_keyboard() {
    let d = Decoder::Linear {
        a: linear_a(),
        shell: false,
    };
    let (app, _h) = app_with(&start(), d, COMPASS_JACOBI);
    let sim = app.snapshot().sim.clone();
    let mut scratch = crate::explore::manifold_view::Scratch::default();
    scratch.compass.view = CompassView::Jacobi;
    scratch.compass.decoder = d;
    scratch.compass.cursor = Some((1, 2));
    let mut out = crate::explore::manifold_view::Out::default();
    let mut focus = app.view.focus.clone();
    // Navigating, Space does nothing; in interaction mode on the compass it steers to the cursor.
    crate::explore::compass::space(&focus, &sim, &mut scratch, &mut out);
    assert!(out.edits.is_empty(), "navigating");
    focus.path = vec![
        crate::explore::COMPASS.to_owned(),
        crate::explore::COMPASS_VIEW.to_owned(),
    ];
    focus.mode = engine::contract::view_ui::KeyMode::Interaction;
    crate::explore::compass::space(&focus, &sim, &mut scratch, &mut out);
    assert_eq!(out.edits.len(), 1, "one SetField");
    assert_eq!(
        Ok(out.edits[0].clone()),
        steer_on(&d, Set::Jacobi, &sim, 1, 2).expect("a cell")
    );
    // No cursor, or the Cube view: nothing more.
    scratch.compass.cursor = None;
    crate::explore::compass::space(&focus, &sim, &mut scratch, &mut out);
    assert_eq!(out.edits.len(), 1);
    scratch.compass.cursor = Some((1, 2));
    scratch.compass.view = CompassView::Cube;
    crate::explore::compass::space(&focus, &sim, &mut scratch, &mut out);
    assert_eq!(out.edits.len(), 1);
    // A refused cell logs, by Space too.
    scratch.compass.view = CompassView::Jacobi;
    scratch.compass.decoder = shell_fixture(1);
    crate::explore::compass::space(&focus, &sim, &mut scratch, &mut out);
    assert_eq!(out.edits.len(), 1);
    assert_eq!(
        out.refusals,
        [refusal_line(Set::Jacobi, 1, 2, Refusal::EnergyShell)]
    );
    // A degenerate view draws no values and still steers, its cells the way out of it.
    let mut degenerate = sim.clone();
    degenerate.plane.q2 = degenerate.plane.q1;
    scratch.compass.decoder = d;
    crate::explore::compass::space(&focus, &degenerate, &mut scratch, &mut out);
    assert_eq!(out.edits.len(), 2);
    // Through the app: Enter into interaction puts the cursor on the dominant cell, the arrows move it.
    let (mut app2, mut h2) = app_with(&start(), d, COMPASS_JACOBI);
    app2.view.focus.path = focus.path.clone();
    app2.view.focus.mode = engine::contract::view_ui::KeyMode::Interaction;
    let _ = h2.frame(&mut app2, Vec::new());
    let cursor = app2.manifold.compass.cursor.expect("the cursor");
    let grid =
        crate::explore::compass::pushed(&app2.snapshot().sim, &app2.manifold.compass, Set::Jacobi)
            .grid;
    assert_eq!(
        Some(cursor),
        crate::explore::compass::views::dominant(&grid)
    );
    app2.manifold.compass.cursor = Some((0, 1));
    let rows = app2.console().len();
    press(&mut h2, &mut app2, Key::ArrowRight, Modifiers::NONE);
    assert_eq!(
        app2.manifold.compass.cursor,
        Some((0, 2)),
        "→ along the row"
    );
    assert!(setfields(&app2, rows).is_empty(), "the arrows edit nothing");
    let moved = app2.manifold.compass.cursor;
    rejects("a cursor that does not move", || {
        assert_eq!(moved, Some((0, 1)))
    });
}

/// The identity decoder: a cell's preimage is its two axes, so a steer's plane reads on them.
fn identity() -> Decoder {
    Decoder::Linear {
        a: leaked(std::array::from_fn(|r| {
            std::array::from_fn(|c| f64::from(r == c))
        })),
        shell: false,
    }
}

const fn slice_frame(normal: u32, tilt_x: u32, tilt_y: u32) -> SliceFrame {
    SliceFrame {
        normal,
        tilt_x,
        tilt_y,
        ..SliceFrame::along(0)
    }
}

/// The app in the grid view `id` at `start()`, on the identity decoder, with the slice frame `frame`.
fn framed_app(id: &'static str, frame: SliceFrame) -> (App<MockSide>, Headless) {
    let (mut app, mut h) = app_with(&start(), identity(), id);
    app.set_field(frame_edit(frame, None));
    let _ = h.frame(&mut app, Vec::new());
    (app, h)
}

/// Space on cell `(i, j)` through the app, in the compass's interaction mode.
fn space_cell(h: &mut Headless, app: &mut App<MockSide>, i: usize, j: usize) {
    app.view.focus.path = vec![COMPASS.to_owned(), crate::explore::COMPASS_VIEW.to_owned()];
    app.view.focus.mode = engine::contract::view_ui::KeyMode::Interaction;
    let _ = h.frame(app, Vec::new());
    app.manifold.compass.cursor = Some((i, j));
    press(h, app, Key::Space, Modifiers::NONE);
    let _ = h.frame(app, Vec::new());
}

/// REQ-GUI-208 (R-459 G4): a physical steer whose plane takes the slice normal or a target moves it by the slice-axis
/// rule in the same entry, by a click and by Space, in both views; one that takes neither keeps the frame.
#[test]
fn mock_compass_steer_physical_moves_the_frame_by_the_slice_axis_rule() {
    let (alpha, q0, q1, q3, mu0, mu1) = (0, 2, 3, 5, 6, 7);
    let cases = [
        // Takes D: the normal moves to the first axis off the plane, a target on it follows.
        (
            (2, 5),
            slice_frame(q3, q3, q3),
            slice_frame(alpha, alpha, alpha),
        ),
        // Takes D and a target of its own: X keeps its own, Y resets to the moved normal.
        (
            (2, 5),
            slice_frame(q3, mu0, q0),
            slice_frame(alpha, mu0, alpha),
        ),
        // Takes a target alone: the normal stays, and the target resets to it.
        ((2, 3), slice_frame(q3, q0, mu1), slice_frame(q3, q3, mu1)),
        ((2, 3), slice_frame(q3, mu1, q1), slice_frame(q3, mu1, q3)),
        // Takes neither: the frame stays, and the edit is on the basis alone.
        ((2, 3), slice_frame(q3, q3, q3), slice_frame(q3, q3, q3)),
        ((0, 1), slice_frame(q3, mu0, mu1), slice_frame(q3, mu0, mu1)),
    ];
    for id in [COMPASS_JACOBI, COMPASS_SHAPE] {
        for by_space in [false, true] {
            for ((i, j), frame, want) in cases {
                let (mut app, mut h) = framed_app(id, frame);
                let before = app.snapshot().sim.plane.clone();
                let (rows, depth) = (app.console().len(), app.snapshot().history.undo_depth);
                if by_space {
                    space_cell(&mut h, &mut app, i, j);
                } else {
                    click_cell(&mut h, &mut app, i, j);
                }
                let at = format!("({i}, {j}), {frame:?}, Space {by_space}");
                let snapshot = app.snapshot();
                let steered = Steered {
                    frame: snapshot.sim.slice.frame,
                    fields: setfields(&app, rows),
                    depth: snapshot.history.undo_depth,
                    plane: snapshot.sim.plane.clone(),
                };
                let start = Steered {
                    frame,
                    fields: Vec::new(),
                    depth,
                    plane: before.clone(),
                };
                check_frame_steer(&steered, &start, want, (i, j), &at);
                ctrl_z(&mut h, &mut app);
                let snapshot = app.snapshot();
                let undone = Steered {
                    frame: snapshot.sim.slice.frame,
                    fields: Vec::new(),
                    depth: snapshot.history.undo_depth,
                    plane: snapshot.sim.plane.clone(),
                };
                check_undone_steer(&undone, &start, &at);
                if (i, j) == (2, 5) && frame == slice_frame(q3, q3, q3) {
                    rejects("a steer that moved nothing", || {
                        check_frame_steer(&start, &start, want, (i, j), &at)
                    });
                    rejects("a frame steer logged as a basis edit", || {
                        check_frame_steer(
                            &Steered {
                                fields: vec!["basis"],
                                ..steered.clone()
                            },
                            &start,
                            want,
                            (i, j),
                            &at,
                        )
                    });
                    rejects("a steer in two entries", || {
                        check_frame_steer(
                            &Steered {
                                depth: depth + 2,
                                ..steered.clone()
                            },
                            &start,
                            want,
                            (i, j),
                            &at,
                        )
                    });
                    rejects("a steer that moved z₀", || {
                        let mut moved = steered.clone();
                        moved.plane.z0[0] += 0.1;
                        check_frame_steer(&moved, &start, want, (i, j), &at)
                    });
                    rejects("a steer onto the cell's axes the other way round", || {
                        let mut swapped = steered.clone();
                        std::mem::swap(&mut swapped.plane.q1, &mut swapped.plane.q2);
                        check_frame_steer(&swapped, &start, want, (i, j), &at)
                    });
                    rejects("an undo that leaves the frame", || {
                        check_undone_steer(
                            &Steered {
                                frame: want,
                                ..undone.clone()
                            },
                            &start,
                            &at,
                        )
                    });
                    rejects("an undo that leaves the plane", || {
                        check_undone_steer(
                            &Steered {
                                plane: steered.plane.clone(),
                                ..undone.clone()
                            },
                            &start,
                            &at,
                        )
                    });
                }
                if (i, j) == (2, 3) && frame == slice_frame(q3, q3, q3) {
                    rejects("a frame left alone, logged as a frame edit", || {
                        check_frame_steer(
                            &Steered {
                                fields: vec!["other"],
                                ..steered.clone()
                            },
                            &start,
                            want,
                            (i, j),
                            &at,
                        )
                    });
                }
            }
        }
    }
    // Control: the steer's edit on the basis alone leaves z_q3 in the plane.
    let (mut app, mut h) = framed_app(COMPASS_JACOBI, slice_frame(q3, q3, q3));
    let sim = app.snapshot().sim.clone();
    app.set_field(
        steer(&identity(), Set::Jacobi, &sim, 2, 5)
            .expect("a cell")
            .expect("accepted"),
    );
    let _ = h.frame(&mut app, Vec::new());
    let left = app.snapshot().sim.slice.frame;
    rejects("a basis-only steer, D left in the plane", || {
        assert_eq!(left, slice_frame(alpha, alpha, alpha))
    });
}

/// The state a steer edits: the slice frame, the SetFields it logged, the undo depth and the plane.
#[derive(Clone, Debug)]
struct Steered {
    frame: SliceFrame,
    fields: Vec<&'static str>,
    depth: u32,
    plane: Plane,
}

/// Asserts the steer onto cell `(i, j)` from `start` left `got`: the frame `want`, one SetField, on the frame where it
/// moved and on the basis alone where not, one entry, `z₀` kept, the plane on the cell's axes.
fn check_frame_steer(
    got: &Steered,
    start: &Steered,
    want: SliceFrame,
    (i, j): (usize, usize),
    at: &str,
) {
    assert_eq!(got.frame, want, "{at}");
    let kind = if want == start.frame {
        "basis"
    } else {
        "other"
    };
    assert_eq!(got.fields, [kind], "one SetField: {at}");
    assert_eq!(got.depth, start.depth + 1, "one entry: {at}");
    assert_eq!(got.plane.z0, start.plane.z0, "{at}");
    let cut = |q: &Latent, k: usize| q[k].abs() > 0.5 * norm(q);
    assert!(
        cut(&got.plane.q1, i) && cut(&got.plane.q2, j),
        "the plane: {at}"
    );
}

/// Asserts one Ctrl+Z after a steer left `got` the state `start`: its plane, its frame and its depth.
fn check_undone_steer(got: &Steered, start: &Steered, at: &str) {
    assert_eq!(got.plane, start.plane, "one Ctrl+Z: {at}");
    assert_eq!(got.frame, start.frame, "one Ctrl+Z: {at}");
    assert_eq!(got.depth, start.depth, "{at}");
}

/// The refusals and empty cells are as they were: a refused steer leaves the frame and logs, whatever the plane would
/// have taken, and `steer_on` answers as `steer` does.
#[test]
fn mock_compass_steer_physical_a_refused_steer_keeps_the_frame() {
    let d = shell_fixture(5);
    let frame = slice_frame(5, 5, 5);
    let (mut app, mut h) = app_with(&start(), d, COMPASS_JACOBI);
    app.set_field(frame_edit(frame, None));
    let _ = h.frame(&mut app, Vec::new());
    let before = app.snapshot().sim.plane.clone();
    let (rows, depth) = (app.console().len(), app.snapshot().history.undo_depth);
    let start = Steered {
        frame,
        fields: Vec::new(),
        depth,
        plane: before.clone(),
    };
    click_cell(&mut h, &mut app, 2, 5);
    let line = refusal_line(Set::Jacobi, 2, 5, Refusal::EnergyShell);
    let logged: Vec<String> = app.console()[rows..]
        .iter()
        .map(|e| e.message.clone())
        .collect();
    let refused = Steered {
        frame: app.snapshot().sim.slice.frame,
        fields: setfields(&app, rows),
        depth: app.snapshot().history.undo_depth,
        plane: app.snapshot().sim.plane.clone(),
    };
    check_refused(&logged, &line, &refused, &start);
    rejects("a refusal not logged", || {
        check_refused(&logged[..0], &line, &refused, &start)
    });
    rejects("a refused steer that moved the frame", || {
        check_refused(
            &logged,
            &line,
            &Steered {
                frame: slice_frame(0, 0, 0),
                ..refused.clone()
            },
            &start,
        )
    });
    rejects("a refused steer that made an edit", || {
        check_refused(
            &logged,
            &line,
            &Steered {
                fields: vec!["other"],
                depth: depth + 1,
                ..refused.clone()
            },
            &start,
        )
    });
    let sim = app.snapshot().sim.clone();
    assert_eq!(
        steer_on(&d, Set::Jacobi, &sim, 2, 5),
        Some(Err(Refusal::EnergyShell))
    );
    for (i, j) in [(0, 0), (5, 2), (7, 7), (0, LATENT_DIM)] {
        check_empty_cell(steer_on(&d, Set::Jacobi, &sim, i, j), (i, j));
    }
    let cell = steer_on(&identity(), Set::Jacobi, &sim, 6, 7);
    assert!(cell.is_some());
    rejects("a cell of the upper triangle read as empty", || {
        check_empty_cell(cell, (6, 7))
    });
    // Control: an accepted steer is no refusal.
    let accepted = steer_on(&identity(), Set::Jacobi, &sim, 2, 5);
    rejects("a steer accepted on a refused case", || {
        assert_eq!(accepted, Some(Err(Refusal::EnergyShell)))
    });
}

/// Asserts a refused steer logged `line` among `logged` and left `got` the state `start`, with no SetField.
fn check_refused(logged: &[String], line: &str, got: &Steered, start: &Steered) {
    assert!(logged.iter().any(|m| m == line));
    assert!(got.fields.is_empty(), "no SetField");
    assert_eq!(got.frame, start.frame);
    assert_eq!(got.plane, start.plane);
    assert_eq!(got.depth, start.depth);
}

/// Asserts the cell `(i, j)` steers nothing: `got` is `None`.
fn check_empty_cell<T: std::fmt::Debug>(got: Option<T>, (i, j): (usize, usize)) {
    assert!(got.is_none(), "({i}, {j}): {got:?}");
}

mod latent_and_physical {
    use crate::app::App;
    use crate::capture::{self, FORMAT, PIXELS_PER_POINT, SIZE};
    use crate::explore::compass::physical::{
        self, latent_jacobian, pushforward, steer, Decoder, Matrix, Refusal, Set,
    };
    use crate::explore::compass::views::{CompassView, GridPlace};
    use crate::explore::compass::{self};
    use crate::explore::manifold_view::{basis_edit, z0_edit, View};
    use crate::headless::Headless;
    use crate::layout::Layout;
    use crate::mock::MockEngine;
    use crate::side::MockSide;
    use eframe::egui::{self, vec2, Event, Pos2};
    use engine::contract::decoded::{self, State};
    use engine::contract::log::Source;
    use engine::contract::set_field::{Edit, SetField, SimField};
    use engine::contract::sim_config::{Links, Plane, SimConfig};
    use std::f64::consts::{FRAC_PI_2, PI, TAU};

    type Z = [f64; 8];

    fn rejects(what: &str, check: impl FnOnce()) {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check));
        assert!(outcome.is_err(), "the check passed on {what}");
    }

    // --- arithmetic apart from the code ----------------------------------------------------------------------------------

    fn dot(a: &Z, b: &Z) -> f64 {
        a.iter().zip(b).map(|(x, y)| x * y).sum()
    }

    fn nrm(a: &Z) -> f64 {
        dot(a, a).sqrt()
    }

    fn apply(a: &Matrix, x: &Z) -> Z {
        a.map(|row| dot(&row, x))
    }

    fn upper() -> Vec<(usize, usize)> {
        (0..8)
            .flat_map(|i| (i + 1..8).map(move |j| (i, j)))
            .collect()
    }

    /// A fixed-seed splitmix64 on `[0, 1)`.
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> f64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut x = self.0;
            x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            x ^= x >> 31;
            (x >> 11) as f64 / (1u64 << 53) as f64
        }
        fn z(&mut self, half: f64) -> Z {
            std::array::from_fn(|_| half * (2.0 * self.next() - 1.0))
        }
        fn matrix(&mut self) -> Matrix {
            std::array::from_fn(|_| self.z(1.0))
        }
    }

    /// The raw bivector over its Gram area, with the area: needs no orthonormal pair.
    fn bivector(u1: &Z, u2: &Z) -> ([[f64; 8]; 8], f64) {
        let area = (dot(u1, u1) * dot(u2, u2) - dot(u1, u2).powi(2)).sqrt();
        let mut g = [[0.0; 8]; 8];
        for (i, j) in upper() {
            g[i][j] = (u1[i] * u2[j] - u1[j] * u2[i]) / area;
        }
        (g, area)
    }

    /// `q̂₁, q̂₂` by Gram–Schmidt.
    fn orthonormal(q1: &Z, q2: &Z) -> (Z, Z) {
        let a = q1.map(|x| x / nrm(q1));
        let k = dot(q2, &a);
        let w: Z = std::array::from_fn(|i| q2[i] - k * a[i]);
        let n = nrm(&w);
        (a, w.map(|x| x / n))
    }

    /// `A x = b` by Gaussian elimination with partial pivoting.
    fn solve(a: &Matrix, b: &Z) -> Z {
        let mut m: [[f64; 9]; 8] =
            std::array::from_fn(|r| std::array::from_fn(|c| if c < 8 { a[r][c] } else { b[r] }));
        for c in 0..8 {
            let p = (c..8)
                .max_by(|&x, &y| m[x][c].abs().total_cmp(&m[y][c].abs()))
                .unwrap();
            m.swap(c, p);
            let pivot = m[c];
            for row in m.iter_mut().skip(c + 1) {
                let f = row[c] / pivot[c];
                row.iter_mut().zip(&pivot).for_each(|(x, y)| *x -= f * y);
            }
        }
        let mut x = [0.0; 8];
        for r in (0..8).rev() {
            let s: f64 = (r + 1..8).map(|k| m[r][k] * x[k]).sum();
            x[r] = (m[r][8] - s) / m[r][r];
        }
        x
    }

    /// The last pivot over the first in Gaussian elimination with full pivoting: the numerical rank's gauge, no SVD in it.
    fn last_pivot_ratio(a: &Matrix) -> f64 {
        let mut m = *a;
        let mut first = 0.0;
        let mut last = 0.0;
        for c in 0..8 {
            let (mut pr, mut pc, mut best) = (c, c, -1.0);
            for (r, row) in m.iter().enumerate().skip(c) {
                for (k, x) in row.iter().enumerate().skip(c) {
                    if x.abs() > best {
                        (pr, pc, best) = (r, k, x.abs());
                    }
                }
            }
            m.swap(c, pr);
            for row in &mut m {
                row.swap(c, pc);
            }
            if c == 0 {
                first = best;
            }
            last = best;
            if best == 0.0 {
                return 0.0;
            }
            let pivot = m[c];
            for row in m.iter_mut().skip(c + 1) {
                let f = row[c] / pivot[c];
                row.iter_mut().zip(&pivot).for_each(|(x, y)| *x -= f * y);
            }
        }
        last / first
    }

    // --- coordinates and ranges, written out ---------------------------------------------------------

    fn q_max() -> f64 {
        Links::defaults().link_params().q_max
    }

    fn jacobi_of(s: &State) -> Z {
        [
            s.alpha,
            s.beta,
            s.p_rho[0],
            s.p_rho[1],
            s.p_lambda[0],
            s.p_lambda[1],
            s.m[0],
            s.m[1],
        ]
    }

    fn jacobi_ranges(q: f64) -> Z {
        [FRAC_PI_2, PI, q, q, q, q, 1.0, 1.0]
    }

    /// `θ, φ`, the `ρ̃̇ = p_ρ/√μ_ρ`, `λ̃̇ = p_λ/√μ_λ` rates by differencing the free motion of `ρ̃, λ̃`, `L_z` and `Ṙ`.
    fn shape_of(s: &State) -> Z {
        let m01 = s.m[0] + s.m[1];
        let (a, b) = ((s.m[0] * s.m[1] / m01).sqrt(), (s.m[2] * m01).sqrt());
        let angles = |t: f64| -> (f64, f64, f64) {
            let r: [f64; 2] = std::array::from_fn(|k| s.rho_t[k] + t * s.p_rho[k] / a);
            let l: [f64; 2] = std::array::from_fn(|k| s.lambda_t[k] + t * s.p_lambda[k] / b);
            let (aa, bb) = (r[0] * r[0] + r[1] * r[1], l[0] * l[0] + l[1] * l[1]);
            let i = aa + bb;
            let u = (aa - bb) / i;
            let v = 2.0 * (r[0] * l[0] + r[1] * l[1]) / i;
            let w = 2.0 * (r[0] * l[1] - r[1] * l[0]) / i;
            (v.atan2(u), u.hypot(v).atan2(w), i.sqrt())
        };
        let dt = 1e-5;
        let (o, x, y) = (angles(0.0), angles(-dt), angles(dt));
        let mut dtheta = y.0 - x.0;
        dtheta -= TAU * ((dtheta + PI) / TAU).floor();
        [
            o.0,
            o.1,
            dtheta / (2.0 * dt),
            (y.1 - x.1) / (2.0 * dt),
            s.l_z,
            (y.2 - x.2) / (2.0 * dt),
            s.m[0],
            s.m[1],
        ]
    }

    fn shape_ranges(q: f64) -> Z {
        let rate = 21.0_f64.sqrt() * q;
        [TAU, PI, 2.0 * rate, 2.0 * rate, rate, rate, 1.0, 1.0]
    }

    /// Column-by-column central difference at step of `f`, each row over `ranges`.
    fn own_jacobian(f: impl Fn(&Z) -> Z, ranges: &Z, wrap_first: bool, z: &Z) -> Matrix {
        let mut j = [[0.0; 8]; 8];
        for k in 0..8 {
            let h = f64::EPSILON.powf(1.0 / 3.0) * z[k].abs().max(1.0);
            let (mut up, mut down) = (*z, *z);
            up[k] += h;
            down[k] -= h;
            let taken = up[k] - down[k];
            let (a, b) = (f(&down), f(&up));
            for r in 0..8 {
                let mut d = b[r] - a[r];
                if wrap_first && r == 0 {
                    d -= TAU * ((d + PI) / TAU).floor();
                }
                j[r][k] = d / taken / ranges[r];
            }
        }
        j
    }

    fn real(e_star: Option<f64>) -> Decoder {
        Decoder::Real { e_star }
    }

    fn own_jacobi_j(e_star: Option<f64>, z: &Z) -> Matrix {
        let links = Links::defaults();
        own_jacobian(
            |x| jacobi_of(&decoded::state(x, &links, e_star)),
            &jacobi_ranges(q_max()),
            false,
            z,
        )
    }

    fn sin_phi(e_star: Option<f64>, z: &Z) -> f64 {
        decoded::Sphere::of(&decoded::state(z, &Links::defaults(), e_star)).sin_phi
    }

    // --- ------------------------------------------------------------------------------------------------------

    #[test]
    fn compass_latent_jacobian_is_r_550s_on_the_decoder() {
        let links = Links::defaults();
        let mut rng = Rng(0x35);
        let close = |a: &Matrix, b: &Matrix| -> f64 {
            let mut worst = 0.0_f64;
            for r in 0..8 {
                for c in 0..8 {
                    worst = worst.max((a[r][c] - b[r][c]).abs());
                }
            }
            worst
        };
        for _ in 0..40 {
            let z = rng.z(3.0);
            for e_star in [None, Some(0.0)] {
                let got = latent_jacobian(&real(e_star), Set::Jacobi, &links, &z);
                let want = own_jacobi_j(e_star, &z);
                // Two evaluations, at the central-difference step, over the ranges: the same to rounding in the order of division.
                assert!(close(&got, &want) <= 1e-13, "Jacobi at {z:?}");
                if sin_phi(e_star, &z) < 0.1 {
                    continue;
                }
                let got = latent_jacobian(&real(e_star), Set::Shape, &links, &z);
                // The rates differenced in t carry that difference's own error, so this holds to a bound, not exactly.
                let want = own_jacobian(
                    |x| shape_of(&decoded::state(x, &links, e_star)),
                    &shape_ranges(q_max()),
                    true,
                    &z,
                );
                let peak = got.iter().flatten().fold(0.0_f64, |m, x| m.max(x.abs()));
                assert!(close(&got, &want) <= 3e-3 * peak.max(1.0), "Shape at {z:?}");
            }
        }
        // Control: the Jacobian before η_E is not the one after it on an E* chart.
        let z = rng.z(3.0);
        let after = latent_jacobian(&real(Some(0.0)), Set::Jacobi, &links, &z);
        rejects("J before η_E", || {
            assert_eq!(after, own_jacobi_j(None, &z))
        });
    }

    #[test]
    fn compass_latent_jacobian_rank_is_8_unset_and_7_on_the_shell() {
        let links = Links::defaults();
        let mut rng = Rng(0x7);
        for _ in 0..100 {
            let z = rng.z(3.0);
            let unset = latent_jacobian(&real(None), Set::Jacobi, &links, &z);
            let shell = latent_jacobian(&real(Some(0.0)), Set::Jacobi, &links, &z);
            let (u, s) = (last_pivot_ratio(&unset), last_pivot_ratio(&shell));
            assert!(u > physical::CUT, "rank 8 with E* unset: {u:e} at {z:?}");
            assert!(s < physical::CUT, "rank 7 on the shell: {s:e} at {z:?}");
        }
        // Control: the gauge can tell them apart at all; the identity has rank 8, a repeated row does not.
        let mut one: Matrix = std::array::from_fn(|r| std::array::from_fn(|c| f64::from(r == c)));
        assert!(last_pivot_ratio(&one) > 0.5);
        one[7] = one[6];
        rejects("a repeated row at rank 8", || {
            assert!(last_pivot_ratio(&one) > physical::CUT)
        });
    }

    // --- on the linear fixture ---------------------------------------------------------------------------------

    fn leak(a: Matrix) -> &'static Matrix {
        Box::leak(Box::new(a))
    }

    fn plane(z0: Z, q1: Z, q2: Z) -> Plane {
        Plane { z0, q1, q2 }
    }

    /// `A`, over the ranges of `set`, so `J = a` scaled back: the fixture states `J` in the view's scaled coordinates.
    fn unscaled(j: &Matrix, set: Set) -> Matrix {
        let r = match set {
            Set::Jacobi => jacobi_ranges(q_max()),
            Set::Shape => shape_ranges(q_max()),
        };
        std::array::from_fn(|row| j[row].map(|x| x * r[row]))
    }

    #[test]
    fn compass_physical_views_the_grid_and_stretch_on_a_known_j() {
        let links = Links::defaults();
        let mut rng = Rng(0x199);
        for set in [Set::Jacobi, Set::Shape] {
            for _ in 0..50 {
                let want_j = rng.matrix();
                let d = Decoder::Linear {
                    a: leak(unscaled(&want_j, set)),
                    shell: false,
                };
                let (q1, q2) = (rng.z(1.0), rng.z(1.0));
                let p = plane([0.0; 8], q1, q2);
                let j = latent_jacobian(&d, set, &links, &p.z0);
                let got = pushforward(&j, &p);
                let (e1, e2) = orthonormal(&q1, &q2);
                let (grid, area) = bivector(&apply(&want_j, &e1), &apply(&want_j, &e2));
                assert!(!got.degenerate);
                for (a, b) in upper() {
                    assert!(
                        (got.grid[a][b] - grid[a][b]).abs() <= 1e-12,
                        "({a}, {b}): {} against {}",
                        got.grid[a][b],
                        grid[a][b]
                    );
                }
                assert!((got.stretch - area).abs() <= 1e-12 * area.max(1.0));
                // Unchanged when σ doubles, and when the pair shears within the plane.
                let doubled = plane(p.z0, q1.map(|x| 2.0 * x), q2.map(|x| 2.0 * x));
                let sheared: Z = std::array::from_fn(|i| q2[i] + 0.7 * q1[i]);
                for other in [doubled, plane(p.z0, q1, sheared)] {
                    let o = pushforward(&j, &other);
                    assert!((o.stretch - got.stretch).abs() <= 1e-12 * area.max(1.0));
                    for (a, b) in upper() {
                        assert!((o.grid[a][b] - got.grid[a][b]).abs() <= 1e-12);
                    }
                }
                // Control: the stretch on the un-orthonormalised q moves with σ, and differs from the un-orthonormalised one's.
                let raw = bivector(&apply(&want_j, &q1), &apply(&want_j, &q2)).1;
                rejects("a stretch on the raw q", || {
                    assert!((raw - got.stretch).abs() <= 1e-9)
                });
            }
        }
    }

    #[test]
    fn compass_physical_views_every_row_divides_by_its_range() {
        // The identity in scaled terms: A = diag(ranges), so J is I only if each row is divided by range.
        for (set, ranges) in [
            (Set::Jacobi, jacobi_ranges(q_max())),
            (Set::Shape, shape_ranges(q_max())),
        ] {
            let a: Matrix = std::array::from_fn(|r| {
                std::array::from_fn(|c| if r == c { ranges[r] } else { 0.0 })
            });
            let d = Decoder::Linear {
                a: leak(a),
                shell: false,
            };
            let j = latent_jacobian(&d, set, &Links::defaults(), &[0.0; 8]);
            for (r, row) in j.iter().enumerate() {
                for (c, x) in row.iter().enumerate() {
                    let want = if r == c { 1.0 } else { 0.0 };
                    assert!((x - want).abs() <= 1e-10, "{set:?} ({r}, {c}): {x}");
                }
            }
            assert_eq!(set.ranges(q_max()), ranges);
            // Control: a range recomputed at another q_max moves the momenta's rows.
            rejects("a range at another q_max", || {
                assert_eq!(set.ranges(q_max() * 2.0), ranges)
            });
        }
        assert_eq!(
            Set::Jacobi.names(),
            ["α", "β", "p_ρx", "p_ρy", "p_λx", "p_λy", "m₀/M", "m₁/M"]
        );
        assert_eq!(
            Set::Shape.names(),
            ["θ", "φ", "dθ/dt", "dφ/dt", "L_z", "dR/dt", "m₀/M", "m₁/M"]
        );
    }

    #[test]
    fn compass_physical_views_a_vanishing_wedge_is_degenerate_whatever_js_scale() {
        let mut rng = Rng(0x0DE6);
        for scale in [1e-6, 1.0, 1e6] {
            let mut j = rng.matrix();
            for row in &mut j {
                // Rank 1 on the plane z₀ × z₁: both columns the same.
                row[1] = row[0];
                *row = row.map(|x| x * scale);
            }
            let mut ax = [0.0; 8];
            ax[0] = 1.0;
            let mut ay = [0.0; 8];
            ay[1] = 1.0;
            let got = pushforward(&j, &plane([0.0; 8], ax, ay));
            assert!(got.degenerate, "at scale {scale}: {got:?}");
            assert_eq!(got.grid, [[0.0; 8]; 8], "said, not drawn");
            // A plane it does not flatten stays drawn at that scale: the message is not the scale's.
            let mut other = [0.0; 8];
            other[2] = 1.0;
            let kept = pushforward(&j, &plane([0.0; 8], ax, other));
            assert!(!kept.degenerate, "at scale {scale}");
            rejects("the flattened plane drawn", || assert!(!got.degenerate));
        }
    }

    #[test]
    fn compass_physical_views_are_finite_at_the_decoders_extremes() {
        // Saturated links, exact poles and overflowing latents: a grid is finite or said, and a steer is refused or finite.
        let links = Links::defaults();
        let mut cases: Vec<Z> = Vec::new();
        for x in [20.0, 40.0, 800.0, 1e6, 1e150, 1e300] {
            cases.push([x; 8]);
            cases.push([-x; 8]);
            cases.push(std::array::from_fn(|k| if k % 2 == 0 { x } else { -x }));
            for k in 0..8 {
                cases.push(std::array::from_fn(|i| if i == k { x } else { 0.1 }));
                cases.push(std::array::from_fn(|i| if i == k { -x } else { 0.1 }));
            }
        }
        cases.push([0.0; 8]);
        let mut e1 = [0.0; 8];
        e1[0] = 1.0;
        let mut e2 = [0.0; 8];
        e2[1] = 1.0;
        let mut sim = sim_of_mock();
        for z in cases {
            for e_star in [None, Some(0.0)] {
                for set in [Set::Jacobi, Set::Shape] {
                    let d = real(e_star);
                    let j = latent_jacobian(&d, set, &links, &z);
                    let p = plane(z, e1, e2);
                    let push = pushforward(&j, &p);
                    assert!(
                        push.degenerate || push.grid.iter().flatten().all(|x| x.is_finite()),
                        "a NaN grid drawn at {z:?} ({e_star:?}, {set:?})"
                    );
                    assert!(!physical::readout(set, &push).contains("NaN"), "at {z:?}");
                    sim.plane = p;
                    for (a, b) in upper() {
                        if let Some(Ok(edit)) = steer(&d, set, &sim, a, b) {
                            let (q1, q2) = basis_of(&edit);
                            assert!(
                                q1.iter().chain(&q2).all(|x| x.is_finite()),
                                "a non-finite steer at {z:?} ({e_star:?}, {set:?}, {a}, {b})"
                            );
                        }
                    }
                }
            }
        }
        rejects("a NaN steer", || {
            assert!([f64::NAN].iter().all(|x| x.is_finite()))
        });
    }

    // --- --------------------------------------------------------------------------------------------------------

    fn sim_of_mock() -> SimConfig {
        App::new(MockSide::new(MockEngine::frozen(), None), FORMAT)
            .snapshot()
            .sim
            .clone()
    }

    fn basis_of(edit: &SetField) -> (Z, Z) {
        match &edit.edit {
            Edit::Sim(SimField::Basis { q1, q2 }) => (*q1, *q2),
            other => panic!("not one basis edit: {other:?}"),
        }
    }

    /// Whether `(q1, q2)` spans the same plane as `(a, b)`, by the largest projection residue.
    fn same_plane(q1: &Z, q2: &Z, a: &Z, b: &Z) -> f64 {
        let (e1, e2) = orthonormal(a, b);
        let residue = |v: &Z| {
            let n = nrm(v);
            let (x, y) = (dot(v, &e1), dot(v, &e2));
            let w: Z = std::array::from_fn(|i| v[i] / n - (x * e1[i] + y * e2[i]) / n);
            nrm(&w)
        };
        residue(q1).max(residue(q2))
    }

    #[test]
    fn mock_compass_steer_physical_is_js_preimage_on_a_full_rank_fixture() {
        let mut rng = Rng(0x200);
        let mut sim = sim_of_mock();
        for set in [Set::Jacobi, Set::Shape] {
            for _ in 0..10 {
                let want_j = rng.matrix();
                let d = Decoder::Linear {
                    a: leak(unscaled(&want_j, set)),
                    shell: false,
                };
                sim.plane = plane([0.0; 8], rng.z(1.0), rng.z(1.0));
                let (s1, s2) = (nrm(&sim.plane.q1), nrm(&sim.plane.q2));
                for (a, b) in upper() {
                    let edit = steer(&d, set, &sim, a, b)
                        .expect("a cell")
                        .expect("accepted");
                    let (q1, q2) = basis_of(&edit);
                    // Gram–Schmidt, each axis at the length it had.
                    assert!(dot(&q1, &q2).abs() <= 1e-10 * s1 * s2, "not orthogonal");
                    assert!((nrm(&q1) - s1).abs() <= 1e-10 && (nrm(&q2) - s2).abs() <= 1e-10);
                    // The preimage, by a solve.
                    let mut ei = [0.0; 8];
                    ei[a] = 1.0;
                    let mut ej = [0.0; 8];
                    ej[b] = 1.0;
                    let (x, y) = (solve(&want_j, &ei), solve(&want_j, &ej));
                    assert!(same_plane(&q1, &q2, &x, &y) <= 1e-7, "not J⁻¹'s plane");
                    // Lit at ±1, nothing else.
                    let (g, _) = bivector(&apply(&want_j, &q1), &apply(&want_j, &q2));
                    assert!(
                        (g[a][b].abs() - 1.0).abs() <= 1e-7,
                        "({a}, {b}): {}",
                        g[a][b]
                    );
                    // Control: without Gram–Schmidt the pair is not orthogonal.
                    rejects("the raw preimages as the pair", || {
                        assert!(dot(&x, &y).abs() <= 1e-10 * nrm(&x) * nrm(&y))
                    });
                }
            }
        }
    }

    /// A rank-7 `J = (I − n nᵀ) B` with `n` the given unit normal.
    fn with_normal(n: &Z, b: &Matrix) -> Matrix {
        let along: Z = std::array::from_fn(|c| (0..8).map(|r| n[r] * b[r][c]).sum());
        std::array::from_fn(|r| std::array::from_fn(|c| b[r][c] - n[r] * along[c]))
    }

    #[test]
    fn mock_compass_steer_physical_the_refusal_is_the_projector_and_scale_free() {
        let mut rng = Rng(0x346);
        let mut sim = sim_of_mock();
        sim.plane = plane([0.0; 8], rng.z(1.0), rng.z(1.0));
        let (mut refused, mut accepted) = (0, 0);
        for round in 0..40 {
            // Normals of every lean: spread out, and nearly in a few coordinates.
            let mut n = rng.z(1.0);
            if round % 2 == 0 {
                let (a, b) = (round % 8, (round / 2 + 1) % 8);
                n = n.map(|x| 0.02 * x);
                n[a] += 1.0;
                n[b] += 0.9;
            }
            let k = nrm(&n);
            let n = n.map(|x| x / k);
            let b = rng.matrix();
            for scale in [1e-5, 1.0, 1e5] {
                let j = with_normal(&n, &b).map(|row| row.map(|x| x * scale));
                let d = Decoder::Linear {
                    a: leak(unscaled(&j, Set::Jacobi)),
                    shell: true,
                };
                for (i, jj) in upper() {
                    let want = (1.0 - n[i] * n[i] - n[jj] * n[jj]).max(0.0).sqrt();
                    // Hold back from the tolerance itself, where rounding may fall either way.
                    if (want - physical::TOLERANCE).abs() < 1e-6 {
                        continue;
                    }
                    let got = steer(&d, Set::Jacobi, &sim, i, jj).expect("a cell");
                    if want < physical::TOLERANCE {
                        assert_eq!(got, Err(Refusal::EnergyShell), "({i}, {jj}) reads {want}");
                        refused += 1;
                    } else {
                        let edit =
                            got.unwrap_or_else(|r| panic!("({i}, {jj}) reads {want}: {r:?}"));
                        let (q1, q2) = basis_of(&edit);
                        let (e1, e2) = orthonormal(&q1, &q2);
                        let (g, _) = bivector(&apply(&j, &e1), &apply(&j, &e2));
                        // The cell reads the light the steer can reach.
                        assert!(
                            (g[i][jj].abs() - want).abs() <= 1e-6,
                            "({i}, {jj}): {} against {want}",
                            g[i][jj]
                        );
                        accepted += 1;
                    }
                }
            }
        }
        assert!(
            refused > 10 && accepted > 100,
            "{refused} refused, {accepted} accepted"
        );
        // Control: the (a1) test on [J⁺e_i, J⁺e_j] scales with J, so its verdict flips with the scale.
        let inv = |scale: f64| {
            physical::Inverse::of(
                &std::array::from_fn(|r| std::array::from_fn(|c| if r == c { scale } else { 0.0 })),
                physical::CUT,
            )
        };
        let a1 = |s: f64| physical::smaller_singular(&inv(s).preimage(0), &inv(s).preimage(1));
        assert!((a1(1e5) - 1e-5).abs() < 1e-12 && (a1(1e-5) - 1e5).abs() < 1e-3);
        assert_eq!(
            inv(1e5).smaller(0, 1),
            inv(1e-5).smaller(0, 1),
            "(a2) is scale-free"
        );
        rejects("(a1)'s verdict", || {
            assert_eq!(physical::refuses(a1(1e5)), physical::refuses(a1(1e-5)))
        });
    }

    /// `H` of the Jacobi coordinates, `(α, β, p_ρ, p_λ, m₀, m₁)`, chart_reference §0.2 and §0.3.
    fn hamiltonian(x: &Z) -> f64 {
        let (m0, m1) = (x[6], x[7]);
        let m2 = 1.0 - m0 - m1;
        let m01 = m0 + m1;
        let (mr, ml) = (m0 * m1 / m01, m2 * m01);
        let t = (x[2] * x[2] + x[3] * x[3]) / (2.0 * mr) + (x[4] * x[4] + x[5] * x[5]) / (2.0 * ml);
        let rho = [x[0].cos() / mr.sqrt(), 0.0];
        let l = [
            x[0].sin() * x[1].cos() / ml.sqrt(),
            x[0].sin() * x[1].sin() / ml.sqrt(),
        ];
        let (w0, w1) = (m0 / m01, m1 / m01);
        let r02 = (l[0] + w1 * rho[0]).hypot(l[1]);
        let r12 = (l[0] - w0 * rho[0]).hypot(l[1]);
        t - m0 * m1 / rho[0].abs() - m0 * m2 / r02 - m1 * m2 / r12
    }

    /// The shell's unit normal in the scaled Jacobi coordinates: `H`'s gradient, each component times its range.
    fn shell_normal(s: &State) -> Z {
        let x = jacobi_of(s);
        let ranges = jacobi_ranges(q_max());
        let g: Z = std::array::from_fn(|k| {
            let h = 1e-6 * x[k].abs().max(1e-3);
            let (mut up, mut down) = (x, x);
            up[k] += h;
            down[k] -= h;
            (hamiltonian(&up) - hamiltonian(&down)) / (up[k] - down[k]) * ranges[k]
        });
        let n = nrm(&g);
        g.map(|v| v / n)
    }

    #[test]
    fn mock_compass_steer_physical_on_the_shell_refuses_what_h_predicts() {
        let links = Links::defaults();
        let d = real(Some(0.0));
        let mut sim = sim_of_mock();
        let mut rng = Rng(0x345);
        let (mut refused, mut accepted) = (0, 0);
        for _ in 0..200 {
            let z = rng.z(3.0);
            let s = decoded::state(&z, &links, Some(0.0));
            assert!(
                hamiltonian(&jacobi_of(&s)).abs()
                    <= 1e-9 * (1.0 + hamiltonian(&jacobi_of(&s)).abs()) + 1e-7,
                "the state is on H = 0: {}",
                hamiltonian(&jacobi_of(&s))
            );
            let n = shell_normal(&s);
            sim.plane = plane(z, rng.z(1.0), rng.z(1.0));
            let j = own_jacobi_j(Some(0.0), &z);
            for (a, b) in upper() {
                let want = (1.0 - n[a] * n[a] - n[b] * n[b]).max(0.0).sqrt();
                if (want - physical::TOLERANCE).abs() < 1e-3 {
                    continue;
                }
                let got = steer(&d, Set::Jacobi, &sim, a, b).expect("a cell");
                if want < physical::TOLERANCE {
                    assert_eq!(
                        got,
                        Err(Refusal::EnergyShell),
                        "({a}, {b}) reads {want} at {z:?}"
                    );
                    refused += 1;
                } else {
                    let edit =
                        got.unwrap_or_else(|r| panic!("({a}, {b}) reads {want} at {z:?}: {r:?}"));
                    let (q1, q2) = basis_of(&edit);
                    let (e1, e2) = orthonormal(&q1, &q2);
                    let (g, _) = bivector(&apply(&j, &e1), &apply(&j, &e2));
                    assert!(
                        (g[a][b].abs() - want).abs() <= 1e-3,
                        "lit {} against {want}",
                        g[a][b]
                    );
                    accepted += 1;
                }
            }
        }
        assert!(
            refused >= 1 && accepted > 1000,
            "{refused} refused, {accepted} accepted"
        );
        // Control: a normal in another coordinate predicts other verdicts.
        let z = Rng(0x345).z(3.0);
        let n = shell_normal(&decoded::state(&z, &links, Some(0.0)));
        rejects("the normal unscaled to e₀", || {
            let mut other = [0.0; 8];
            other[0] = 1.0;
            assert!((0..8).all(|k| (n[k].abs() - other[k]).abs() <= 1e-3))
        });
    }

    #[test]
    fn mock_compass_steer_physical_on_the_decoder_lights_its_cell() {
        let links = Links::defaults();
        let mut sim = sim_of_mock();
        let mut rng = Rng(0x201);
        for _ in 0..30 {
            let z = rng.z(2.5);
            for set in [Set::Jacobi, Set::Shape] {
                if set == Set::Shape && sin_phi(None, &z) < 0.1 {
                    continue;
                }
                sim.plane = plane(z, rng.z(1.0), rng.z(1.0));
                let j = latent_jacobian(&real(None), set, &links, &z);
                for (a, b) in upper() {
                    let edit = steer(&real(None), set, &sim, a, b)
                        .expect("a cell")
                        .unwrap_or_else(|r| panic!("{set:?} ({a}, {b}) refused at {z:?}: {r:?}"));
                    let (q1, q2) = basis_of(&edit);
                    assert_eq!(q1.iter().chain(&q2).filter(|x| !x.is_finite()).count(), 0);
                    let (e1, e2) = orthonormal(&q1, &q2);
                    let (g, _) = bivector(&apply(&j, &e1), &apply(&j, &e2));
                    // Tolerance is the task's bound for this.
                    assert!(
                        (g[a][b].abs() - 1.0).abs() <= physical::TOLERANCE,
                        "{}",
                        g[a][b]
                    );
                }
            }
        }
        // Control: a steer to the wrong cell does not light this one.
        let z = rng.z(2.5);
        sim.plane = plane(z, rng.z(1.0), rng.z(1.0));
        let j = latent_jacobian(&real(None), Set::Jacobi, &links, &z);
        let (q1, q2) = basis_of(
            &steer(&real(None), Set::Jacobi, &sim, 0, 1)
                .unwrap()
                .unwrap(),
        );
        let (g, _) = bivector(&apply(&j, &q1), &apply(&j, &q2));
        rejects("another cell", || {
            assert!((g[2][3].abs() - 1.0).abs() <= physical::TOLERANCE)
        });
    }

    // --- the running app ----------------------------------------------------------------------------------------------------

    struct Rig {
        app: App<MockSide>,
        h: Headless,
    }

    fn rig(p: &Plane, view: CompassView) -> Rig {
        let mut r = Rig {
            app: App::new(MockSide::new(MockEngine::frozen(), None), FORMAT),
            h: Headless::new(SIZE, PIXELS_PER_POINT),
        };
        r.idle(2);
        r.app.set_field(z0_edit(p.z0));
        r.app.set_field(basis_edit((p.q1, p.q2)));
        r.app.manifold.compass.view = view;
        r.idle(3);
        r
    }

    impl Rig {
        fn idle(&mut self, n: usize) {
            for _ in 0..n {
                let _ = self.h.frame(&mut self.app, Vec::new());
            }
        }
        fn layout(&self) -> Layout {
            Layout::new(self.h.screen(), PIXELS_PER_POINT)
        }
        fn cell(&self, i: usize, j: usize) -> Pos2 {
            GridPlace::fit(compass::square(self.layout().compass))
                .cell_rect(i, j)
                .center()
        }
        fn click(&mut self, at: Pos2) {
            for events in capture::click(at) {
                let _ = self.h.frame(&mut self.app, events);
            }
            self.idle(2);
        }
        fn plane(&self) -> Plane {
            self.app.snapshot().sim.plane.clone()
        }
        fn undo(&mut self) {
            for pressed in [true, false] {
                let _ = self.h.frame(
                    &mut self.app,
                    vec![Event::Key {
                        key: egui::Key::Z,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: egui::Modifiers::COMMAND,
                    }],
                );
            }
            self.idle(2);
        }
        /// The SetFields since `from`, less the hover's no-history ones.
        fn edits(&self, from: usize) -> Vec<String> {
            self.app.console()[from..]
                .iter()
                .filter(|e| {
                    e.source == Source::Contract
                        && e.message.starts_with("SetField")
                        && !e.message.starts_with("SetField Hover.at ")
                })
                .map(|e| e.message.clone())
                .collect()
        }
        fn texts(&mut self) -> Vec<String> {
            let out = self.h.frame(&mut self.app, Vec::new());
            self.h.names(&out).iter().map(|n| n.name.clone()).collect()
        }
    }

    fn start() -> Plane {
        plane(
            [0.3, -0.2, 0.5, 0.1, -0.4, 0.2, 0.3, -0.1],
            [0.6, 0.1, -0.2, 0.1, 0.05, 0.0, 0.1, -0.1],
            [0.0, 0.5, 0.1, -0.2, 0.1, 0.1, -0.05, 0.1],
        )
    }

    #[test]
    fn mock_compass_steer_physical_a_click_is_one_setfield_undone_by_one_ctrl_z() {
        let p = start();
        for (view, set) in [
            (CompassView::Jacobi, Set::Jacobi),
            (CompassView::Shape, Set::Shape),
        ] {
            for (a, b) in [(0, 1), (2, 5), (4, 7)] {
                let mut r = rig(&p, view);
                let before = r.plane();
                let frame_before = r.app.snapshot().sim.slice.frame;
                let depth = r.app.snapshot().history.undo_depth;
                let from = r.app.console().len();
                r.click(r.cell(a, b));
                assert_eq!(r.edits(from).len(), 1, "{:?}", r.edits(from));
                // One SetField carrying the basis: on the basis alone, or, where the plane took the slice normal or a target,
                // on the slice frame too, in the same edit.
                let want_edit = if r.app.snapshot().sim.slice.frame == frame_before {
                    "SetField Plane.q1 Plane.q2"
                } else {
                    "SetField Slice.frame Plane.q1 Plane.q2"
                };
                assert!(
                    r.edits(from)[0].starts_with(want_edit),
                    "{:?}",
                    r.edits(from)
                );
                assert_eq!(r.app.snapshot().history.undo_depth, depth + 1);
                let after = r.plane();
                assert_eq!(after.z0, before.z0, "z₀ kept");
                let want = steer(&Decoder::default(), set, &r.app.snapshot().sim, a, b)
                    .unwrap()
                    .unwrap();
                let (wq1, wq2) = basis_of(&want);
                // Steered from the steered plane the result is the same plane, J being taken at the same z₀.
                assert!(same_plane(&after.q1, &after.q2, &wq1, &wq2) <= 1e-9);
                // The Manifold view follows, as after Apply: the same one basis edit, and on a cell whose preimage lies along
                // two axes (J's α and β rows are z_α's and z_β's alone) its sliders name that pair, untilted.
                if set == Set::Jacobi && (a, b) == (0, 1) {
                    let v = View::read(&r.app.snapshot().sim);
                    assert_eq!((v.a, v.b), (0, 1), "{v:?}");
                    assert!(v.tau1.abs() <= 1e-9 && v.tau2.abs() <= 1e-9, "{v:?}");
                    let (vq1, vq2) = v.basis();
                    assert!(
                        same_plane(&vq1, &vq2, &after.q1, &after.q2) <= 1e-9,
                        "{v:?}"
                    );
                }
                r.undo();
                assert_eq!(r.plane(), before, "one Ctrl+Z restores it");
                assert_eq!(
                    r.app.snapshot().sim.slice.frame,
                    frame_before,
                    "the frame too"
                );
                assert_eq!(r.app.snapshot().history.undo_depth, depth);
                // Control: the steer did move the plane, so the restore can fail.
                rejects("a steer that moved nothing", || assert_eq!(after, before));
            }
        }
    }

    #[test]
    fn mock_compass_steer_physical_a_refused_click_logs_and_edits_nothing() {
        // A shell chart whose normal is e₀ alone: every cell in row 0 needs it.
        let n: Z = std::array::from_fn(|k| if k == 0 { 1.0 } else { 0.0 });
        let b: Matrix = std::array::from_fn(|r| std::array::from_fn(|c| f64::from(r == c)));
        let d = Decoder::Linear {
            a: leak(unscaled(&with_normal(&n, &b), Set::Jacobi)),
            shell: true,
        };
        let mut r = rig(&start(), CompassView::Jacobi);
        r.app.manifold.compass.decoder = d;
        r.idle(1);
        let before = r.plane();
        let depth = r.app.snapshot().history.undo_depth;
        let warnings = r.app.counts().warnings;
        let from = r.app.console().len();
        r.click(r.cell(0, 3));
        assert!(r.edits(from).is_empty(), "no SetField: {:?}", r.edits(from));
        assert_eq!(r.plane(), before);
        assert_eq!(r.app.snapshot().history.undo_depth, depth);
        assert_eq!(r.app.counts().warnings, warnings + 1);
        assert!(
            r.app.console()[from..]
                .iter()
                .any(|e| e.message.contains("normal to the energy shell")),
            "logged"
        );
        // A cell clear of the normal is steered on the same chart: the refusal is the cell's, not the chart's.
        let from = r.app.console().len();
        r.click(r.cell(2, 3));
        assert_eq!(r.edits(from).len(), 1);
        rejects("a cell refused and steered at once", || {
            assert_eq!(r.edits(from).len(), 0)
        });
    }

    #[test]
    fn compass_physical_views_the_pointer_leaving_the_figure_for_the_compass_returns_to_z0() {
        let p = start();
        let mut r = rig(&p, CompassView::Jacobi);
        let at_z0 = compass::pushed(&r.app.snapshot().sim, &r.app.manifold.compass, Set::Jacobi);
        let figure = r.layout().figure;
        let _ = r.h.frame(
            &mut r.app,
            vec![Event::PointerMoved(figure.center() + vec2(120.0, -60.0))],
        );
        r.idle(2);
        let hover = r.app.manifold.compass.hover.expect("over the figure");
        let on_figure =
            compass::pushed(&r.app.snapshot().sim, &r.app.manifold.compass, Set::Jacobi);
        let z = physical::latent_point(&p, Some(hover));
        // The pixel's latent point, formula written out.
        for (k, x) in z.iter().enumerate() {
            let want =
                p.z0[k] + (2.0 * hover[0] - 1.0) * p.q1[k] + (2.0 * hover[1] - 1.0) * p.q2[k];
            assert!((x - want).abs() <= 1e-14);
        }
        assert_ne!(on_figure, at_z0, "the hovered J differs here");
        // Straight onto a compass cell, with no PointerGone between: J is z₀'s again, and the steer is from z₀.
        let at = r.cell(1, 4);
        let _ = r.h.frame(&mut r.app, vec![Event::PointerMoved(at)]);
        r.idle(2);
        assert_eq!(r.app.manifold.compass.hover, None, "off the figure");
        let back = compass::pushed(&r.app.snapshot().sim, &r.app.manifold.compass, Set::Jacobi);
        assert_eq!(back, at_z0);
        let want = steer(
            &Decoder::default(),
            Set::Jacobi,
            &r.app.snapshot().sim,
            1,
            4,
        )
        .unwrap()
        .unwrap();
        let (wq1, wq2) = basis_of(&want);
        r.click(at);
        let after = r.plane();
        assert!(
            same_plane(&after.q1, &after.q2, &wq1, &wq2) <= 1e-12,
            "the steer's J is z₀'s"
        );
        // Control: the figure's J is a different picture from z₀'s.
        rejects("z₀'s grid under the pointer", || {
            assert_eq!(on_figure, at_z0)
        });
    }

    #[test]
    fn compass_physical_views_the_readout_and_help_are_said() {
        let mut r = rig(&start(), CompassView::Shape);
        let push = compass::pushed(&r.app.snapshot().sim, &r.app.manifold.compass, Set::Shape);
        let texts = r.texts().join(" | ");
        // The dominant cell by this file's own search.
        let mut best = (0, 1);
        for (a, b) in upper() {
            if push.grid[a][b].abs() > push.grid[best.0][best.1].abs() {
                best = (a, b);
            }
        }
        let names = Set::Shape.names();
        assert!(
            texts.contains(&format!("{} × {}", names[best.0], names[best.1])),
            "the dominant pair: {texts}"
        );
        assert!(
            texts.contains(&format!("stretch {:.3}", push.stretch)),
            "{texts}"
        );
        // The help says where J is taken and that a click steers, short: it is the view buttons' hover tip, not a line on
        // screen.
        for needed in ["J at the hovered pixel", "steer"] {
            assert!(physical::HELP.contains(needed), "{needed} in the help");
        }
        assert_eq!(CompassView::Shape.help(), Some(physical::HELP));
        assert!(
            !texts.contains(physical::HELP),
            "the help is a line on screen: {texts}"
        );
        rejects("a word the help lacks", || {
            assert!(physical::HELP.contains("Euclidean"))
        });
    }

    #[test]
    fn compass_physical_views_a_slice_edit_moves_j_and_not_plucker() {
        let p = start();
        let mut r = rig(&p, CompassView::Jacobi);
        let before = compass::pushed(&r.app.snapshot().sim, &r.app.manifold.compass, Set::Jacobi);
        let plucker = crate::explore::compass::views::plucker(&r.app.snapshot().sim.plane);
        let mut z = p.z0;
        z[0] += 0.8;
        z[3] -= 0.6;
        r.app.set_field(z0_edit(z));
        r.idle(2);
        let after = compass::pushed(&r.app.snapshot().sim, &r.app.manifold.compass, Set::Jacobi);
        assert_eq!(
            crate::explore::compass::views::plucker(&r.app.snapshot().sim.plane),
            plucker
        );
        let moved = upper()
            .into_iter()
            .map(|(a, b)| (after.grid[a][b] - before.grid[a][b]).abs())
            .fold(0.0, f64::max);
        assert!(moved > 1e-3, "J depends on z₀: {moved}");
        rejects("a grid that did not move", || assert_eq!(after, before));
    }
}
