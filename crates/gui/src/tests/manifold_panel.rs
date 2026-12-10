//! The Manifold view panel's naming and its typed entries (render_gui_spec §G2): every preset is named by its axes and
//! nothing else; centre `u`, `v`, the zoom and each of the eight Slice centre number boxes take a typed value as one
//! undoable edit, and Navigate holds no box of a single `z₀` coordinate; a tilted basis names the mixture it is on the
//! figure's axis; a direction says whether it is a raw control line or a physical one.
//!
//! **The criteria**, written before the first run:
//! - `preset_display_names`: for each of the six presets, `preset_name(p)` is exactly `"{AXES[a]} × {AXES[b]}"`, with
//!   no other text; the app's drawn preset selector reads the active preset's name.
//! - `navigate_z0_fields`: typing 0.25 into Slice centre box `i` leaves `z₀ᵢ = 0.25` within 1e-12 and every other
//!   coordinate bit for bit, one more undo entry, and Ctrl+Z gives the starting `z₀` bit for bit; typing `u + 0.1`
//!   into centre u moves `z₀` by 0.1 along the unit `q₁` (1e-9) and nothing else; typing "8" into the zoom box
//!   shortens `q₁` to an eighth (1e-9 relative) with `z₀` unmoved; Navigate's scopes hold no Slice centre slider.
//! - `direction_labels`: a raw mass logit reads "one mass logit", a physical in-block quantity "only m₀"; the two differ.
//! - `axis_name_of_a_tilted_basis`: a basis tilted 30° into `z_q3` is named by both coordinates, not by `z_α` alone.
//!
//! Each check is also run on an input it must reject (through `rejects`; gui's tests have no `negative_control!`,
//! `support`'s note).

use eframe::egui;
use engine::chart_authoring::axis::AxisKind;
use engine::contract::sim_config::{Latent, Plane};

use super::mock_manifold_view::{panel_geometry, type_at};
use super::support::{headless, mock_app, press, rejects, texts};
use crate::app::App;
use crate::capture::FORMAT;
use crate::explore::axis_labels::axes;
use crate::explore::direction_label;
use crate::explore::manifold_view::chart::preset_name;
use crate::explore::manifold_view::{self as mv, CENTRE_U, NAVIGATE, PRESETS, SLIDERS, ZOOM};
use crate::headless::Headless;
use crate::side::{EngineSide, RealSide};

fn place<S: EngineSide>(app: &App<S>, id: &str) -> egui::Rect {
    app.keyboard
        .place_of(id)
        .unwrap_or_else(|| panic!("{id} placed"))
        .rect
}

fn plane<S: EngineSide>(app: &App<S>) -> Plane {
    app.snapshot().sim.plane.clone()
}

fn depth<S: EngineSide>(app: &App<S>) -> u32 {
    app.snapshot().history.undo_depth
}

fn ctrl_z<S: EngineSide>(h: &mut Headless, app: &mut App<S>) {
    press(h, app, egui::Key::Z, egui::Modifiers::CTRL);
    let _ = h.frame(app, Vec::new());
}

/// The app on the real engine's state store at the start state, no canvas: the panel reads its snapshot and sends its
/// edits to it.
fn real_app() -> App<RealSide> {
    let (sim, render) = crate::real::start();
    App::new(RealSide::new(sim, render), FORMAT)
}

#[test]
fn preset_display_names() {
    preset_display_names_on(mock_app());
    preset_display_names_on(real_app());
}

fn preset_display_names_on<S: EngineSide>(mut app: App<S>) {
    for (p, &(a, b)) in PRESETS.iter().enumerate() {
        let want = format!("{} × {}", mv::AXES[a], mv::AXES[b]);
        assert_eq!(preset_name(p), want, "preset {p} is named by its axes");
    }
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    let drawn = texts(&super::support::names(&mut h, &mut app));
    assert!(
        drawn.iter().any(|t| *t == preset_name(0)),
        "the selector reads the active preset: {drawn:?}"
    );
    rejects("a nickname", || {
        assert_eq!(preset_name(0), "Alpha beta");
    });
    rejects("a name no frame draws", || {
        assert!(drawn.iter().any(|t| t == "z_q0 × z_q1 (nickname)"));
    });
}

#[test]
fn navigate_z0_fields() {
    navigate_z0_fields_on(mock_app());
    navigate_z0_fields_on(real_app());
}

fn navigate_z0_fields_on<S: EngineSide>(mut app: App<S>) {
    let start = plane(&app).z0;
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    let (_, _, _, _) = panel_geometry(&h);
    // Slice centre's number boxes.
    for (i, slider) in SLIDERS.iter().enumerate() {
        let before = plane(&app);
        let depth_before = depth(&app);
        let row = place(&app, slider);
        let field = egui::pos2(row.max.x - mv::centre::VALUE_W / 2.0, row.center().y);
        type_at(&mut h, &mut app, field, "0.25");
        let after = plane(&app);
        assert!(
            (after.z0[i] - 0.25).abs() < 1e-12,
            "box {i}: z₀ = {:?}",
            after.z0
        );
        for k in (0..8).filter(|&k| k != i) {
            assert_eq!(
                after.z0[k].to_bits(),
                before.z0[k].to_bits(),
                "box {i} moved {k}"
            );
        }
        assert_eq!((after.q1, after.q2), (before.q1, before.q2));
        assert_eq!(depth(&app), depth_before + 1, "box {i}: one undo entry");
        ctrl_z(&mut h, &mut app);
        assert_eq!(plane(&app).z0, before.z0, "box {i}: undone bit for bit");
        if i == 0 {
            rejects("a typed value that did not land", || {
                assert!((before.z0[0] - 0.25).abs() < 1e-12)
            });
        }
    }
    // Centre u: along the unit q₁, nothing else.
    let before = plane(&app);
    let (u, _) = mv::in_plane(&before, &before.z0).expect("a plane");
    let field = place(&app, CENTRE_U);
    type_at(&mut h, &mut app, field.center(), &format!("{}", u + 0.1));
    let after = plane(&app);
    let n = mv::norm(&before.q1);
    let moved: Latent = std::array::from_fn(|k| after.z0[k] - before.z0[k]);
    for (k, m) in moved.iter().enumerate() {
        let want = 0.1 * before.q1[k] / n;
        assert!((m - want).abs() < 1e-9, "centre u moved z₀[{k}] by {m}");
    }
    assert_eq!(after.q1, before.q1, "a pan keeps the basis");
    rejects("a move of the wrong size", || {
        assert!((moved[0] - 0.5 * before.q1[0] / n).abs() < 1e-9)
    });
    ctrl_z(&mut h, &mut app);
    assert_eq!(plane(&app).z0, start);
    // Zoom: typed magnification.
    let slider = place(&app, ZOOM);
    let before = plane(&app);
    type_at(
        &mut h,
        &mut app,
        egui::pos2(slider.max.x - 20.0, slider.center().y),
        "8",
    );
    let after = plane(&app);
    let ratio = mv::norm(&after.q1) / mv::norm(&before.q1);
    assert!(
        (ratio - 0.125).abs() < 1e-9,
        "zoom ×8 shortens q₁ to {ratio}"
    );
    assert_eq!(after.z0, before.z0, "a zoom keeps the centre");
    rejects("no zoom", || assert!((1.0f64 - 0.125).abs() < 1e-9));
    // Navigate holds no single-coordinate z₀ box.
    let tree = app.keyboard.tree(engine::contract::view_ui::Mode::Explore);
    let children = tree.children(Some(NAVIGATE));
    assert!(children.contains(&ZOOM) && children.contains(&CENTRE_U));
    assert!(
        SLIDERS.iter().all(|s| !children.contains(s)),
        "Navigate's scopes: {children:?}"
    );
    rejects("a Navigate holding a z₀ box", || {
        let with_box: Vec<_> = children.iter().copied().chain([SLIDERS[0]]).collect();
        assert!(SLIDERS.iter().all(|s| !with_box.contains(s)));
    });
}

#[test]
fn direction_labels() {
    // z_μ1 and z_μ2 are the mass logits.
    let raw = direction_label::raw_control(6);
    let physical = direction_label::of_kind(AxisKind::DerivedInBlock, "m₀");
    assert_eq!(raw, "one mass logit");
    assert_eq!(physical, "only m₀");
    assert_ne!(raw, physical);
    assert!(direction_label::is_raw(AxisKind::RawLatent));
    assert!(!direction_label::is_raw(AxisKind::DerivedInBlock));
    assert_ne!(
        direction_label::raw_control(0),
        raw,
        "a config control is no mass logit"
    );
    rejects("a physical direction labelled as raw", || {
        assert_eq!(physical, direction_label::raw_control(6));
    });
}

#[test]
fn axis_name_of_a_tilted_basis() {
    axis_name_of_a_tilted_basis_on(&plane(&mock_app()));
    axis_name_of_a_tilted_basis_on(&plane(&real_app()));
}

fn axis_name_of_a_tilted_basis_on(start: &Plane) {
    let mut p = start.clone();
    let [flat, _] = axes(&p);
    assert_eq!(flat.name, "z_α");
    let (s, c) = (0.5f64, 0.866_025_403_784_438_6f64);
    let q = mv::norm(&p.q1);
    p.q1 = [0.0; 8];
    p.q1[0] = q * c;
    p.q1[5] = q * s;
    let [tilted, _] = axes(&p);
    assert!(
        tilted.name.contains("z_α") && tilted.name.contains("z_q3"),
        "a mixed name: {}",
        tilted.name
    );
    rejects("the tilted axis named by z_α alone", || {
        assert_eq!(tilted.name, "z_α")
    });
}

#[allow(dead_code)]
fn _unused(_: &Headless) {
    let _ = panel_geometry;
}
