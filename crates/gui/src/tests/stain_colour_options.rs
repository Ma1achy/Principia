//! The stain inspector's controls for Replace-L and for the colour-map sphere. The pass criteria:
//!
//! - Replace-L's inspector draws a `Keep in gamut` checkbox; it is off, and a click turns it on in the graph as one edit.
//! - Replace-L's `L min` and `L max` step inside [0, 1] and stop at 0 and at 1.
//! - The sphere's inspector draws `Colour map`, a dropdown whose every map can be chosen, and `Sharpness`.
//!
//! Each check also runs on an input it must reject (through `rejects_with`).

use eframe::egui::{Key, Modifiers};
use engine::contract::render_state::{NodeId, NodeKind, Occupant};
use engine::contract::set_field::{Edit, RenderField, SetField};
use engine::contract::stain::assembled::node_source;

use super::mock_stain_preview::{graph, on_stain};
use super::node_editor::{go, holding, value};
use super::support::{click, click_scope, frame_texts, keys_on, mock_app, press, rejects_with};
use crate::app::App;
use crate::headless::Headless;
use crate::side::MockSide;

/// The app on the Stain page with a node of the shipped shader `name` selected.
fn on(kind: NodeKind, name: &str) -> (App<MockSide>, Headless, NodeId) {
    on_occupant(kind, Occupant::Named(name.to_owned()))
}

/// The app on the Stain page with a node of `occupant` selected.
fn on_occupant(kind: NodeKind, occupant: Occupant) -> (App<MockSide>, Headless, NodeId) {
    let (g, id) = holding(kind, occupant);
    let mut app = mock_app();
    app.set_field(SetField {
        edit: Edit::Render(RenderField::StainGraph(g)),
        no_history: false,
    });
    let (mut app, mut h) = on_stain(app);
    app.stain.canvas.selection = [id].into();
    for _ in 0..2 {
        let _ = h.frame(&mut app, Vec::new());
    }
    (app, h, id)
}

fn check_keep_in_gamut(locked: bool) {
    let (mut app, mut h, id) = on(NodeKind::Combiner, "replace_l");
    if locked {
        app.stain.locked = ["keep_in_gamut".to_owned()].into();
    }
    let at = |app: &App<MockSide>| value(app, id, "keep_in_gamut");
    let depth = app.snapshot().history.undo_depth;
    assert_eq!(at(&app), [0.0], "keep in gamut is off");
    click(&mut h, &mut app, "Keep in gamut");
    let _ = h.frame(&mut app, Vec::new());
    assert_eq!(at(&app), [1.0], "the click turns keep in gamut on");
    assert_eq!(app.snapshot().history.undo_depth, depth + 1, "one edit");
}

#[test]
fn keep_in_gamut_is_a_checkbox_of_replace_l() {
    check_keep_in_gamut(false);
    rejects_with(
        "a checkbox that edits nothing",
        "turns keep in gamut on",
        || {
            check_keep_in_gamut(true);
        },
    );
}

/// Replace-L as `occupant`: from the middle of the range a key moves each limit, and at 0 and at
/// 1 it stays.
fn check_limits(occupant: Occupant) {
    let (mut app, mut h, id) = on_occupant(NodeKind::Combiner, occupant);
    keys_on(&mut h, &mut app);
    for (scope, name) in [
        ("stain_insp_param_0", "l_min"),
        ("stain_insp_param_1", "l_max"),
    ] {
        for (from, key, want) in [
            (0.5, Key::ArrowRight, 0.51),
            (1.0, Key::ArrowRight, 1.0),
            (0.0, Key::ArrowLeft, 0.0),
        ] {
            let edit = crate::stain::edited(graph(&app), |g| g.set_param(id, name, vec![from]));
            app.set_field(edit.expect("a value"));
            let _ = h.frame(&mut app, Vec::new());
            go(&mut app, &mut h, scope);
            for k in [Key::Enter, key, Key::Enter] {
                press(&mut h, &mut app, k, Modifiers::NONE);
            }
            let _ = h.frame(&mut app, Vec::new());
            let got = value(&app, id, name)[0];
            assert!(
                (got - want).abs() < 1e-9,
                "{name} stepped from {from} is {got}, not {want}"
            );
        }
    }
}

#[test]
fn the_lightness_limits_stop_at_black_and_white() {
    check_limits(Occupant::Named("replace_l".to_owned()));
    let text = node_source(NodeKind::Combiner, &Occupant::Named("replace_l".to_owned()));
    let text = text.expect("a source").expect("its text");
    let unlimited = text.replace(" [0.0, 1.0]\n", "\n");
    assert_ne!(text, unlimited, "the source declares the limits' range");
    rejects_with(
        "limits with no range of their own",
        "l_min stepped from 1",
        || check_limits(Occupant::Custom(unlimited)),
    );
}

fn check_sphere(maps: &[&str]) {
    let (mut app, mut h, id) = on(NodeKind::Map, "colour_map_sphere");
    let texts = frame_texts(&mut h, &mut app);
    for name in ["Colour map", "Sharpness"] {
        assert!(
            texts.iter().any(|t| t.contains(name)),
            "no `{name}` in the inspector: {texts:?}"
        );
    }
    for (k, map) in maps.iter().enumerate() {
        go(&mut app, &mut h, "stain_insp_param_0");
        click_scope(&mut h, &mut app, "stain_insp_param_0");
        for _ in 0..2 {
            let _ = h.frame(&mut app, Vec::new());
        }
        let texts = frame_texts(&mut h, &mut app);
        assert!(
            texts.iter().any(|t| t == map),
            "no `{map}` in the dropdown: {texts:?}"
        );
        // The dropdown's box reads the map it is on too, so the rows are clicked only where another is chosen.
        if k > 0 {
            click(&mut h, &mut app, map);
        } else {
            press(&mut h, &mut app, Key::Escape, Modifiers::NONE);
        }
        let _ = h.frame(&mut app, Vec::new());
        assert_eq!(
            value(&app, id, "colour_map"),
            [k as f64],
            "`{map}` is chosen"
        );
    }
}

#[test]
fn the_colour_map_sphere_offers_every_map() {
    check_sphere(&[
        "viridis",
        "cividis",
        "plasma",
        "magma",
        "inferno",
        "coolwarm",
        "principia",
        "cubehelix",
    ]);
    rejects_with(
        "a map the sphere does not lay",
        "no `twilight` in the dropdown",
        || check_sphere(&["twilight"]),
    );
}
