//! The status line, the tool strip and the console's lines on the stain, on the mock's graph. Pass criteria, fixed
//! before the first run:
//! - A wire that does not fit its port is said once on the status line, once on its node in the error colour and once in
//!   the console; the graph without the wire says none.
//! - A click on the console's line, from Explore too, shows the graph with that node selected and centred within a point.
//! - Frame all puts every node inside the canvas at a zoom of 0.25 to 1.1, from a view with none in it.
//! - With the pan tool a primary drag moves the view by the drag and selects nothing; with the select tool the view stays.
//! - The console's commands, typed on the Stain page: `nodes` lists every node, one line each, `problems` says "none",
//!   `frame` frames, `clear` leaves only itself, and a word that is none is refused by name.
//! - A click on a node's picture lists the shaders it can hold, a field source's its fields; the click that picks one
//!   changes that node alone, in one undo step, and adds, moves and wires nothing.
//! - A shader you wrote that declares the picture a shipped one declares has the same picture; one that declares none has
//!   none.
//! - The status line names what a stain reads: a payload field's, or a shipped source's that computes its field.
//! - The `?` sheet lists each tool's key on the Stain page, and none of them on Explore.
//! - "inf" typed in the ramp's palette leaves Inferno alone, and Enter picks it.

use eframe::egui::{vec2, Event, Key, Modifiers, PointerButton, Pos2, Rect, Vec2};
use engine::contract::render_state::{NodeId, NodeKind, Occupant, StainGraph};
use engine::contract::set_field::{Edit, RenderField, SetField};
use engine::contract::stain::describe::describe;
use engine::contract::stain::preset::{self, Section};
use engine::contract::view_ui::Mode;

use super::support::{
    click_scope, frame_texts, headless, mock_app, nodes, painted, press, rejects,
};
use crate::app::App;
use crate::headless::Headless;
use crate::layout::Layout;
use crate::mock::stain::default_graph;
use crate::side::{EngineSide, MockSide};
use crate::stain::canvas::Drawn;
use crate::stain::status::node_named;
use crate::stain::{canvas, controls, tools, Regions, SHADER};
use crate::windows::console::{COMMAND, LOG};

const NONE: Modifiers = Modifiers::NONE;
/// The mock's outcome palette and its fade.
const PALETTE: NodeId = NodeId(4);
const FADE: NodeId = NodeId(5);

fn on_stain() -> (App<MockSide>, Headless) {
    let mut app = mock_app();
    app.view.mode = Mode::Stain;
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    (app, h)
}

fn set(app: &mut App<MockSide>, h: &mut Headless, g: StainGraph) {
    app.set_field(SetField {
        edit: Edit::Render(RenderField::StainGraph(g)),
        no_history: false,
    });
    for _ in 0..8 {
        let _ = h.frame(app, Vec::new());
    }
}

fn area(h: &Headless) -> Rect {
    let ppp = h.pixels_per_point();
    Regions::new(&Layout::new(h.screen(), ppp), ppp, false).canvas
}

fn drawn(app: &App<MockSide>, h: &Headless) -> Vec<Drawn> {
    let g = &app.snapshot().render.stain_graph;
    app.stain.canvas.drawn(g, area(h).min)
}

/// The mock's graph with the palette's colour wired into the fade, which takes a field.
fn misfit() -> StainGraph {
    let mut g = default_graph();
    g.connect(PALETTE, FADE, 0).expect("it attaches");
    g
}

#[test]
fn a_wire_that_does_not_fit_is_said_and_its_line_shows_the_node() {
    let (mut app, mut h) = on_stain();
    let line = format!("node {} · takes a field, not a colour", FADE.0);
    let logged = |app: &App<MockSide>| app.console().iter().filter(|e| e.message == line).count();
    let check = |app: &mut App<MockSide>, h: &mut Headless| {
        let texts = frame_texts(h, app);
        let first = format!("1 problem · {line}");
        assert!(texts.contains(&first), "{texts:?}");
        let on_node = painted(h, app);
        let said = on_node
            .iter()
            .filter(|t| *t == "takes a field, not a colour");
        assert_eq!(said.count(), 1);
        assert_eq!(logged(app), 1, "once in the console");
    };
    rejects("the graph with every wire fitting", || {
        let (mut app, mut h) = on_stain();
        check(&mut app, &mut h)
    });
    set(&mut app, &mut h, misfit());
    check(&mut app, &mut h);
    // The status line opens the console; its line, from Explore, shows the node.
    click_scope(&mut h, &mut app, crate::stain::PROBLEMS);
    let _ = h.frame(&mut app, Vec::new());
    app.view.mode = Mode::Explore;
    app.stain.canvas.selection.clear();
    let centred = |app: &App<MockSide>, h: &Headless| {
        assert_eq!(app.view.mode, Mode::Stain);
        assert_eq!(app.stain.selected(), Some(FADE));
        let nodes = drawn(app, h);
        let at = nodes.iter().find(|d| d.id == FADE).expect("drawn").rect;
        let off = (at.center() - area(h).center()).length();
        assert!(off < 1.0, "{off} points off the centre");
    };
    let _ = h.frame(&mut app, Vec::new());
    rejects("no click", || centred(&app, &h));
    // The footer says it too, in Explore: the console's own.
    let log = app.keyboard.place_of(LOG).expect("the console's log").rect;
    let all = nodes(&mut h, &mut app);
    let at = all
        .iter()
        .find(|n| n.text == line && log.contains_rect(n.rect));
    for events in crate::capture::click(at.expect("the line").rect.center()) {
        let _ = h.frame(&mut app, events);
    }
    let _ = h.frame(&mut app, Vec::new());
    centred(&app, &h);
}

#[test]
fn a_line_names_the_node_it_opens_with() {
    let read = node_named;
    assert_eq!(read("node 4, line 2 · no such name"), Some(NodeId(4)));
    assert_eq!(read("nodes 4 of them"), None);
    assert_eq!(read("stain recompiled"), None);
    rejects("a line on no node", || {
        assert!(read("node · none").is_some())
    });
}

#[test]
fn frame_all_brings_every_node_into_the_canvas() {
    let (mut app, mut h) = on_stain();
    let inside = |app: &App<MockSide>, h: &Headless| {
        let within = area(h);
        for d in drawn(app, h) {
            assert!(
                within.contains_rect(d.rect),
                "{:?} out of {within:?}",
                d.rect
            );
        }
        assert!((0.25..=1.1).contains(&app.stain.canvas.view.zoom));
    };
    app.stain.canvas.view.pan = vec2(-9000.0, 4000.0);
    app.stain.canvas.view.zoom = 2.5;
    let _ = h.frame(&mut app, Vec::new());
    rejects("the view as it was left", || inside(&app, &h));
    click_scope(&mut h, &mut app, tools::FRAME);
    let _ = h.frame(&mut app, Vec::new());
    inside(&app, &h);
}

#[test]
fn the_console_takes_the_stains_commands() {
    let (mut app, mut h) = on_stain();
    click_scope(&mut h, &mut app, tools::CONSOLE);
    let _ = h.frame(&mut app, Vec::new());
    let mut said = |app: &mut App<MockSide>, line: &str| -> Vec<String> {
        let rows = app.console().len();
        click_scope(&mut h, app, COMMAND);
        let _ = h.frame(app, vec![Event::Text(line.to_owned())]);
        press(&mut h, app, Key::Enter, NONE);
        let _ = h.frame(app, Vec::new());
        let rows = if line == "clear" { 0 } else { rows };
        let new = app.console()[rows..].iter();
        new.map(|e| e.message.clone()).collect()
    };
    let ids: Vec<NodeId> = default_graph().nodes().map(|n| n.id).collect();
    let lists = |lines: &[String]| {
        let named: Vec<NodeId> = lines.iter().rev().filter_map(|l| node_named(l)).collect();
        assert_eq!(named, ids);
    };
    let nodes = said(&mut app, "nodes");
    lists(&nodes);
    rejects("another command's lines", || lists(&nodes[..2]));
    assert_eq!(said(&mut app, "problems"), ["none", "› problems"]);
    assert_eq!(said(&mut app, "nods"), ["no command: nods", "› nods"]);
    app.stain.canvas.view.pan = vec2(-9000.0, 0.0);
    let _ = said(&mut app, "frame");
    assert!(app.stain.canvas.view.pan.x > -2000.0);
    assert!(said(&mut app, "clear").is_empty());
}

fn drag(app: &mut App<MockSide>, h: &mut Headless, from: Pos2, by: Vec2) {
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: NONE,
    };
    for events in [
        vec![Event::PointerMoved(from)],
        vec![button(from, true)],
        vec![Event::PointerMoved(from + by)],
        vec![button(from + by, false)],
    ] {
        let _ = h.frame(app, events);
    }
}

#[test]
fn the_pan_tool_pans_and_the_select_tool_does_not() {
    let (mut app, mut h) = on_stain();
    let from = area(&h).right_bottom() - vec2(120.0, 120.0);
    let by = vec2(-60.0, -40.0);
    let panned = |app: &App<MockSide>| {
        assert_eq!(app.stain.canvas.view.pan, by);
        assert!(app.stain.canvas.selection.is_empty());
    };
    drag(&mut app, &mut h, from, by);
    rejects("the select tool", || panned(&app));
    app.stain.canvas.selection.clear();
    // Its key, over the canvas.
    press(&mut h, &mut app, Key::H, NONE);
    drag(&mut app, &mut h, from, by);
    panned(&app);
    press(&mut h, &mut app, Key::V, NONE);
    drag(&mut app, &mut h, from, by);
    panned(&app);
}

#[test]
fn the_shortcuts_sheet_lists_the_tools_keys_on_the_stain_page() {
    let (app, _) = on_stain();
    let listed = |mode| {
        let rows = app.keyboard.tree(mode).shortcuts();
        for (_, name, key) in crate::stain::tools::TOOLS {
            assert!(rows.contains(&(key, name)), "{name}");
        }
    };
    listed(Mode::Stain);
    rejects("the page whose keys they are not", || listed(Mode::Explore));
}

#[test]
fn inf_finds_inferno_in_the_ramp_and_enter_picks_it() {
    let (mut app, mut h) = on_stain();
    let content = app.side().stain_content().expect("content");
    let ramp = content.choices.iter().find(|c| c.name == "Colour ramp");
    let mut g = default_graph();
    g.set_occupant(FADE, ramp.expect("the shader").occupant.clone())
        .expect("a map takes it");
    set(&mut app, &mut h, g);
    app.stain.canvas.selection = [FADE].into();
    let _ = h.frame(&mut app, Vec::new());
    let palette = |app: &mut App<MockSide>| {
        let content = app.side().stain_content().expect("content");
        let d = &content.described[&FADE];
        let k = d.controls.iter().position(|c| c.label == "Ramp");
        let k = k.expect("the palette");
        (
            controls::scope(k),
            controls::options(&d.controls[k]),
            controls::chosen(&d.controls[k]).0,
        )
    };
    let (scope, options, first) = palette(&mut app);
    let mut typed = |text: &str| {
        click_scope(&mut h, &mut app, scope);
        for _ in 0..2 {
            let _ = h.frame(&mut app, Vec::new());
        }
        let _ = h.frame(&mut app, vec![Event::Text(text.to_owned())]);
        let open = app.stain.drop.as_ref().and_then(|d| d.popup.as_ref());
        let found = &open.expect("the dropdown open").found;
        let found: Vec<String> = found.iter().map(|k| options[*k].0.label.clone()).collect();
        press(&mut h, &mut app, Key::Enter, NONE);
        let _ = h.frame(&mut app, Vec::new());
        (found, palette(&mut app).2)
    };
    let check = |(found, picked): &(Vec<String>, String)| {
        assert_eq!((found.len(), found[0].as_str()), (1, "inferno"));
        assert_eq!(picked, "inferno");
    };
    assert_ne!(first, "inferno");
    check(&typed("inf"));
    rejects("another search", || check(&typed("i")));
}

#[test]
fn a_click_on_a_nodes_picture_lists_what_it_can_hold() {
    let (mut app, mut h) = on_stain();
    let was = app.snapshot().render.stain_graph.clone();
    let source = NodeId(2);
    for (id, scope, typed, text) in [
        (FADE, SHADER, "ramp", "Colour ramp"),
        (source, "", "energy", "Initial energy"),
    ] {
        let before = app.snapshot().render.stain_graph.clone();
        let depth = app.snapshot().history.undo_depth;
        let all = drawn(&app, &h);
        let node = all.iter().find(|d| d.id == id).expect("drawn").rect;
        let title = canvas::TITLE_H + 12.0;
        for events in crate::capture::click(node.min + vec2(node.width() / 2.0, title)) {
            let _ = h.frame(&mut app, events);
        }
        let open = app.stain.drop.as_ref().expect("the list");
        assert_eq!((open.node, open.scope == SHADER), (id, scope == SHADER));
        let _ = h.frame(&mut app, Vec::new());
        let _ = h.frame(&mut app, vec![Event::Text(typed.to_owned())]);
        // Picked by the mouse, over the canvas: a press there is the list's.
        let rows = nodes(&mut h, &mut app);
        let row = rows.iter().rfind(|n| n.text == text).expect("the row");
        for events in crate::capture::click(row.rect.center()) {
            let _ = h.frame(&mut app, events);
        }
        let _ = h.frame(&mut app, Vec::new());
        let after = app.snapshot().render.stain_graph.clone();
        let changed = |g: &StainGraph| -> Vec<NodeId> {
            let ids = g.nodes().filter(|n| before.node(n.id) != Some(n));
            ids.map(|n| n.id).collect()
        };
        assert_eq!(changed(&after), [id]);
        rejects("a pick that changes nothing", || {
            assert_eq!(changed(&before), [id])
        });
        assert_eq!(after.wires(), was.wires());
        assert_eq!(app.snapshot().history.undo_depth, depth + 1);
        assert_eq!(drawn(&app, &h).len(), all.len());
    }
}

#[test]
fn a_shader_you_wrote_declares_its_picture_as_a_shipped_one_does() {
    use crate::stain::picture::{self, Picture};
    let of = |line: &str| {
        let code = format!(
            "// @name Mine\n{line}fn math(ctx: Ctx) -> f32 {{ return ctx.inputs[0].x; }}\n"
        );
        let d = describe(NodeKind::Math, &Occupant::Custom(code), &Default::default());
        picture::of(&d.expect("described"))
    };
    let check = |line: &str| {
        let add = Occupant::Named("add".into());
        let shipped = describe(NodeKind::Math, &add, &Default::default()).expect("described");
        let shipped = picture::of(&shipped);
        assert_eq!(shipped, Some(Picture::Text("+".into())));
        assert_eq!(of(line), shipped);
    };
    check("// @picture text \"+\"\n");
    rejects("a shader that declares none", || check(""));
}

#[test]
fn the_line_names_the_fields_a_stain_reads() {
    let said = |id: &str| {
        let g = preset::graph(Section::Production, id).expect("the preset");
        crate::stain::status::graph(&g, &crate::mock::stain::content(&g))
    };
    let check = |line: &str, reads: &str| assert!(line.ends_with(&format!(" · reads {reads}")));
    check(&said("outcome"), "state");
    check(&said("chazy_final_energy"), "chazy_final, chazy_q");
    check(&said("chazy_structure_energy"), "chazy_q, chazy_structure");
    check(&said("chazy_when_decided"), "chazy_decided, chazy_final");
    check(&said("chazy_just_changed"), "chazy_changed, chazy_final");
    rejects("a stain that reads other fields", || {
        check(&said("chazy_structure_energy"), "chazy_final, chazy_q")
    });
}
