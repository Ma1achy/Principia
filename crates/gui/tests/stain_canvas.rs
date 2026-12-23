//! The stain canvas's edits, driven with egui's pointer and key events through the app on the mock, read back from the
//! contract's stain graph (render_gui_spec Part II §4, §6, §7; colour_composition §4.1):
//!
//! - `stain_canvas_typed_wiring`: a wire dragged from an out-port attaches wherever the graph's rules take it (not into
//!   its own node or one upstream of it, which would loop), whatever its type: a wire that does not fit its port is a
//!   problem of the graph, the port reading as unwired, never a refusal; while it is dragged, the in-ports that take it
//!   are highlighted and the rest dimmed; released on empty canvas, it opens a menu of only the nodes with an in-port
//!   of its type, less the map modes that do not take what it carries, and a pick adds that node there, wired, as one undoable edit.
//! - `stain_remove_undo`: Delete on a map node sets it to None and draws it ghosted where it was; its Restore puts back
//!   the graph as it was; undo and redo step over both, one `SetField` each; Delete on `OUT` is refused; a second
//!   Delete removes the ghost.
//!
//! - `wire_drag_filter`, `wire_remove`, `node_palette`, `subtype_morph`: a wire dragged off a pin dims the in-ports the
//!   graph refuses and opens a menu of the nodes with an in-port of its type; both gestures that remove a wire; the
//!   right-click palette; and a categorical field wired into a gradient colour node, which morphs its editor and flags
//!   what it cannot hold.
//!
//! The expected outcomes come from the graph's rule for a wire (no loop) and the palette's rule for its menu (an
//! in-port of the wire's type), restated here, not read from the graph's own code. gui takes no dependency on validation, so each check's control runs in its test through
//! [`rejects`]: the same check, on the outcome a GUI with the fault would leave, must fail. Nothing here needs a GPU: the
//! mock runs with no canvas.

use eframe::egui::{self, pos2, vec2, Event, Key, Modifiers, PointerButton, Pos2, Rect};
use engine::contract::render_state::{NodeId, NodeKind, Occupant, PortType, StainGraph};
use engine::contract::set_field::{Edit, RenderField};
use engine::contract::stain::describe::Accepts;
use engine::contract::stain::edit::{apply, StainEdit};
use engine::contract::stain::modes;
use engine::contract::view_ui::Mode;
use gui::app::App;
use gui::capture::{FORMAT, PIXELS_PER_POINT, SIZE};
use gui::headless::{Headless, Name};
use gui::layout::Layout;
use gui::mock::stain::{default_graph, COMBINER, OUT};
use gui::mock::MockEngine;
use gui::side::{EngineSide, MockSide};
use gui::stain::canvas::{default_position, Adding, Drawn, OffPin, TITLE_H};
use gui::stain::{palette, Regions};

/// The mock's nodes (`gui::mock::stain::default_graph`): its two sources, its palette map and its fade map.
const OUTCOME: NodeId = NodeId(2);
const FATE: NodeId = NodeId(3);
const PALETTE: NodeId = NodeId(4);
const FADE: NodeId = NodeId(5);

/// Asserts that `check` panics: the check can fail on the input it was given.
fn rejects(what: &str, check: impl FnOnce()) {
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check));
    assert!(
        outcome.is_err(),
        "the check passed on {what}, which it must reject"
    );
}

/// The app on the frozen mock, no canvas, on the Stain page.
struct Rig {
    app: App<MockSide>,
    h: Headless,
    canvas: Rect,
}

impl Rig {
    fn new() -> Self {
        let mut app = App::new(MockSide::new(MockEngine::frozen(), None), FORMAT);
        app.view.mode = Mode::Stain;
        let h = Headless::new(SIZE, PIXELS_PER_POINT);
        let layout = Layout::new(h.screen(), PIXELS_PER_POINT);
        let canvas = Regions::new(&layout, PIXELS_PER_POINT, false).canvas;
        let mut rig = Self { app, h, canvas };
        rig.idle(2);
        assert_eq!(rig.graph(), default_graph(), "the mock starts on its graph");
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

    fn names(&mut self) -> Vec<Name> {
        let out = self.frame(Vec::new());
        self.h.names(&out)
    }

    fn graph(&self) -> StainGraph {
        self.app.snapshot().render.stain_graph.clone()
    }

    fn drawn(&self, id: NodeId) -> Drawn {
        let g = self.graph();
        self.app
            .stain
            .canvas
            .drawn(&g, self.canvas.min)
            .into_iter()
            .find(|d| d.id == id)
            .unwrap_or_else(|| panic!("node {} is drawn", id.0))
    }

    fn zoom(&self) -> f32 {
        self.app.stain.canvas.view.zoom
    }

    fn out_port(&self, id: NodeId) -> Pos2 {
        self.drawn(id).out_port(self.zoom())
    }

    fn in_port(&self, id: NodeId, port: usize) -> Pos2 {
        self.drawn(id).in_port(port, self.zoom())
    }

    fn title(&self, id: NodeId) -> Pos2 {
        let r = self.drawn(id).rect;
        pos2(r.min.x + 30.0, r.min.y + TITLE_H / 2.0)
    }

    fn button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    /// A press at `from` and moves towards `to`, the button still held.
    fn hold(&mut self, from: Pos2, to: Pos2) {
        let _ = self.frame(vec![Event::PointerMoved(from)]);
        let _ = self.frame(vec![Self::button(from, true)]);
        for k in 1..=4 {
            let p = from + (to - from) * (k as f32 / 4.0);
            let _ = self.frame(vec![Event::PointerMoved(p)]);
        }
    }

    fn release(&mut self, at: Pos2) {
        let _ = self.frame(vec![Self::button(at, false)]);
        self.idle(2);
    }

    fn click(&mut self, at: Pos2) {
        let _ = self.frame(vec![Event::PointerMoved(at)]);
        let _ = self.frame(vec![Self::button(at, true)]);
        let _ = self.frame(vec![Self::button(at, false)]);
        self.idle(2);
    }

    /// Clicks the first control named `name`.
    fn click_named(&mut self, name: &str) {
        let names = self.names();
        let rect = names
            .iter()
            .find(|n| n.name == name)
            .and_then(|n| n.rect)
            .unwrap_or_else(|| panic!("no `{name}` drawn"));
        let s = f64::from(PIXELS_PER_POINT);
        self.click(pos2(
            ((rect[0] + rect[2]) / 2.0 / s) as f32,
            ((rect[1] + rect[3]) / 2.0 / s) as f32,
        ));
    }

    fn key(&mut self, key: Key) {
        for pressed in [true, false] {
            let _ = self.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
        }
        self.idle(2);
    }

    fn right_click(&mut self, at: Pos2) {
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let _ = self.frame(vec![Event::PointerMoved(at)]);
        let _ = self.frame(vec![button(true)]);
        let _ = self.frame(vec![button(false)]);
        self.idle(2);
    }

    /// The add menu, open.
    fn menu(&self) -> Adding {
        self.app
            .stain
            .canvas
            .adding
            .clone()
            .expect("the menu is open")
    }

    /// The names of the rows the open menu shows, best first.
    fn found(&self) -> Vec<String> {
        let menu = self.menu();
        let offered = menu.offered.expect("read once drawn");
        let name = |&k: &usize| offered[k].0.name.clone();
        menu.popup.found.iter().map(name).collect()
    }

    /// Types `text` into what has the focus.
    fn type_text(&mut self, text: &str) {
        let _ = self.frame(vec![Event::Text(text.to_owned())]);
        self.idle(2);
    }

    /// Whether any control is named `name`.
    fn shows(&mut self, name: &str) -> bool {
        self.names().iter().any(|n| n.name == name)
    }

    fn undo(&mut self) {
        self.app.undo();
        self.idle(2);
    }

    fn redo(&mut self) {
        self.app.redo();
        self.idle(2);
    }
}

/// The node feeding `to`'s in-port `port` in `g`.
fn feeding(g: &StainGraph, to: NodeId, port: u32) -> Option<NodeId> {
    g.wires()
        .into_iter()
        .find(|w| w.to == to && w.port == port)
        .map(|w| w.from)
}

/// The nodes upstream of `id` in `g`: those that feed it, directly or through others.
fn upstream(g: &StainGraph, id: NodeId) -> std::collections::BTreeSet<NodeId> {
    let mut seen = std::collections::BTreeSet::new();
    let mut stack = vec![id];
    while let Some(at) = stack.pop() {
        for w in g.wires().into_iter().filter(|w| w.to == at) {
            if seen.insert(w.from) {
                stack.push(w.from);
            }
        }
    }
    seen
}

/// While a wire is dragged from `from` on `rig`, every in-port of the mock's graph is highlighted iff the graph takes
/// the wire there: a wire into its own node or one upstream of it would close a loop, and every other in-port takes it,
/// whatever the types.
fn check_highlights(rig: &Rig, from: NodeId) {
    let g = rig.graph();
    let refused = {
        let mut r = upstream(&g, from);
        r.insert(from);
        r
    };
    let mut seen = 0;
    for n in g.nodes() {
        for port in 0..g.in_ports(n.id).expect("ports").len() {
            let takes = rig.app.stain.canvas.takes(n.id, port as u32);
            assert_eq!(
                takes,
                Some(!refused.contains(&n.id)),
                "in-port {port} of node {} under a wire from node {}",
                n.id.0,
                from.0
            );
            seen += 1;
        }
    }
    assert!(seen >= 4, "the graph's in-ports were read ({seen})");
}

/// The wire into `to`'s in-port `port` is from `from` in `after`, and `before` was otherwise kept: one wire changed.
fn check_wired(before: &StainGraph, after: &StainGraph, from: NodeId, to: NodeId, port: u32) {
    assert_eq!(feeding(after, to, port), Some(from), "the wire attached");
    let rest = |g: &StainGraph| {
        g.wires()
            .into_iter()
            .filter(|w| !(w.to == to && w.port == port))
            .collect::<Vec<_>>()
    };
    assert_eq!(rest(before), rest(after), "no other wire moved");
}

#[test]
fn stain_canvas_typed_wiring() {
    let mut rig = Rig::new();
    let g0 = rig.graph();

    // A field wire, from the outcome source onto the fade's field in-port, which the fate source feeds now: it attaches,
    // replacing the wire there (last write wins).
    let (from, to) = (rig.out_port(OUTCOME), rig.in_port(FADE, 0));
    rig.hold(from, to);
    assert!(
        rig.app.stain.canvas.wiring().is_some(),
        "the press on an out-port drags a wire"
    );
    check_highlights(&rig, OUTCOME);
    rejects("the highlights of a wire from the combiner", || {
        check_highlights(&rig, COMBINER)
    });
    rig.release(to);
    let g1 = rig.graph();
    check_wired(&g0, &g1, OUTCOME, FADE, 0);
    rejects("the graph before the wire", || {
        check_wired(&g0, &g0, OUTCOME, FADE, 0)
    });

    // An f32 wire, from the fade onto the combiner's colour in-port, a vec3: it attaches, a value read as a grey, and
    // the graph has no problem with it.
    let (from, to) = (rig.out_port(FADE), rig.in_port(COMBINER, 0));
    rig.hold(from, to);
    check_highlights(&rig, FADE);
    rig.release(to);
    let g2 = rig.graph();
    check_wired(&g1, &g2, FADE, COMBINER, 0);
    assert_eq!(
        g2.problems().expect("the graph lowers"),
        [],
        "a value is a grey"
    );
    assert_eq!(
        rig.app.stain.canvas.note, None,
        "nothing is refused: no reason is given"
    );
    assert!(
        rig.app.stain.canvas.wiring().is_none(),
        "the wire was dropped"
    );

    // A vec3 wire, from the palette onto the fade's field in-port: it attaches too, and the graph says the wire does not
    // fit its port, which reads as unwired.
    let (from, to) = (rig.out_port(PALETTE), rig.in_port(FADE, 0));
    rig.hold(from, to);
    check_highlights(&rig, PALETTE);
    rig.release(to);
    let g3 = rig.graph();
    check_wired(&g2, &g3, PALETTE, FADE, 0);
    let problems = g3.problems().expect("the graph lowers");
    assert_eq!(
        problems.len(),
        1,
        "the wire that does not fit: {problems:?}"
    );
    assert_eq!(
        (problems[0].wants, problems[0].got),
        (PortType::Field, PortType::Vec3)
    );
    rejects("the graph before the mismatch", || {
        assert_eq!(g2.problems().expect("the graph lowers").len(), 1)
    });

    // Each accepted wire is one step of history.
    rig.undo();
    assert_eq!(rig.graph(), g2, "one undo undoes the mismatched wire");
    rig.undo();
    assert_eq!(rig.graph(), g1, "one undo undoes the grey wire");
    rig.undo();
    assert_eq!(rig.graph(), g0, "one undo undoes the field wire");
    rig.redo();
    assert_eq!(rig.graph(), g1, "redo puts it back");

    // A field wire released on empty canvas: the menu lists only nodes with a field in-port; the pick adds one there,
    // wired from the source, in one edit.
    let empty = rig.canvas.min + vec2(330.0, 440.0);
    let g = rig.graph();
    let canvas = rig.app.stain.canvas.drawn(&g, rig.canvas.min);
    assert!(
        canvas.iter().all(|d| !d.rect.expand(8.0).contains(empty)),
        "the release point is empty canvas"
    );
    rig.hold(rig.out_port(FATE), empty);
    rig.release(empty);
    let menu = rig.menu();
    assert_eq!(menu.pin, OffPin::From(FATE, PortType::Field));
    let content = rig
        .app
        .side()
        .stain_content()
        .expect("the mock serves content");
    let all = palette::entries(&content);
    let what = rig.graph().gives(FATE).expect("read");
    let scalar = Accepts::Scalar;
    assert_eq!(what, Some(modes::Arriving::Field(scalar)));
    let offered = menu.offered.expect("read once drawn");
    // The rule, restated: a map mode is offered where it takes a scalar, a maths node behind a map, and any other node
    // where a field in-port says it takes a scalar or says nothing.
    let takes = |e: &palette::Entry| {
        if let Occupant::Named(name) = &e.occupant {
            if e.kind == NodeKind::Map && modes::mode(name).is_some() {
                return modes::takes(name, modes::Arriving::Field(scalar)).expect("read");
            }
        }
        let port = |(k, t): (usize, &PortType)| {
            let words = e.accepts.get(k).cloned().unwrap_or_default();
            *t == PortType::Field && (words.is_empty() || words.contains(&scalar))
        };
        e.kind == NodeKind::Math || e.ins.iter().enumerate().any(port)
    };
    let names = |of: &[palette::Entry]| of.iter().map(|e| e.name.clone()).collect::<Vec<_>>();
    let check_menu = |offered: &[palette::Entry]| {
        let want: Vec<palette::Entry> = all.iter().filter(|e| takes(e)).cloned().collect();
        assert!(!want.is_empty(), "the menu offers something");
        assert_eq!(names(offered), names(&want));
    };
    let listed: Vec<palette::Entry> = offered.iter().map(|(e, _)| e.clone()).collect();
    check_menu(&listed);
    rejects("every node", || check_menu(&all));
    let pick = offered
        .iter()
        .find(|(e, _)| {
            e.kind == NodeKind::Map && offered.iter().filter(|(o, _)| o.name == e.name).count() == 1
        })
        .map(|(e, port)| (e.clone(), *port))
        .expect("a brightness node takes a field");
    let before = rig.graph();
    rig.type_text(&pick.0.name);
    rig.key(Key::Enter);
    let after = rig.graph();
    let made: Vec<_> = after
        .nodes()
        .filter(|n| before.node(n.id).is_none())
        .collect();
    assert_eq!(made.len(), 1, "one node was added");
    let n = made[0];
    assert_eq!((n.kind, &n.occupant), (pick.0.kind, &pick.0.occupant));
    assert_eq!(
        feeding(&after, n.id, pick.1),
        Some(FATE),
        "the new node is wired from the source"
    );
    assert!(
        rig.app.stain.canvas.adding.is_none(),
        "the pick closes the menu"
    );
    let at = rig.app.stain.canvas.positions[&n.id];
    let expect = ((empty - rig.canvas.min - rig.app.stain.canvas.view.pan) / rig.zoom()).to_pos2();
    assert!(
        (at - expect).length() < 1.0,
        "the node is where the wire was released: {at:?} vs {expect:?}"
    );
    rig.undo();
    assert_eq!(
        rig.graph(),
        before,
        "one undo removes the node and its wire"
    );
}

/// Node `id` is in `g`, a map node holding None, the fate source still wired into it: removed to None, its
/// topology kept (colour_composition §4.1: "occupants are switched off, never structurally deleted").
fn check_none(g: &StainGraph, id: NodeId) {
    let n = g.node(id).expect("the removed node is still in the graph");
    assert_eq!(n.kind, NodeKind::Map);
    assert_eq!(n.occupant, Occupant::None, "removing it sets None");
    assert_eq!(feeding(g, id, 0), Some(FATE), "the wire into it is kept");
}

/// The frame's names show node `id` ghosted: its title reads None, its Restore drawn.
fn check_ghost_drawn(names: &[Name]) {
    assert!(
        names.iter().any(|n| n.name == "map · None"),
        "the ghost's title reads None"
    );
    assert!(
        names.iter().any(|n| n.name == "Restore"),
        "its Restore is drawn"
    );
}

#[test]
fn stain_remove_undo() {
    let mut rig = Rig::new();
    let g0 = rig.graph();
    let names0 = rig.names();

    // Remove the brightness node: select it, Delete.
    rig.click(rig.title(FADE));
    assert!(
        rig.app.stain.canvas.selection.contains(&FADE),
        "the click selected it"
    );
    rig.key(Key::Delete);
    let g1 = rig.graph();
    check_none(&g1, FADE);
    rejects("the graph before the removal", || check_none(&g0, FADE));
    let deleted = match apply(&g0, &StainEdit::Delete { node: FADE })
        .expect("a brightness is deletable")
        .edit
    {
        Edit::Render(RenderField::StainGraph(g)) => g,
        _ => unreachable!("a stain edit writes the graph"),
    };
    rejects("a removal that deletes the node", || {
        check_none(&deleted, FADE)
    });
    assert_eq!(
        feeding(&g1, COMBINER, 1),
        Some(FADE),
        "the ghost still feeds the combiner"
    );
    let names1 = rig.names();
    check_ghost_drawn(&names1);
    rejects("the frame before the removal", || {
        check_ghost_drawn(&names0)
    });

    // Restore puts the graph back as it was: occupant, params and the wire into it.
    rig.click_named("Restore");
    let g2 = rig.graph();
    assert_eq!(g2, g0, "restore restores");

    // Undo steps back over the restore, then the removal; redo forward again: each one `SetField`.
    rig.undo();
    assert_eq!(rig.graph(), g1, "undo undoes the restore");
    rig.undo();
    assert_eq!(rig.graph(), g0, "undo undoes the removal");
    rig.redo();
    assert_eq!(rig.graph(), g1, "redo removes again");

    // Delete on OUT is refused, with why; the graph and its history as they were.
    rig.click(rig.title(OUT));
    rig.key(Key::Delete);
    assert_eq!(rig.graph(), g1, "OUT refuses");
    let note = rig.app.stain.canvas.note.clone().unwrap_or_default();
    assert!(note.contains("OUT stays"), "the refusal says why: {note:?}");

    // A second Delete on the ghost removes it: its consumer's in-port reads None.
    rig.click(rig.title(FADE));
    rig.key(Key::Delete);
    let g3 = rig.graph();
    assert!(g3.node(FADE).is_none(), "the ghost is removed");
    assert_eq!(
        feeding(&g3, COMBINER, 1),
        None,
        "the combiner's second input reads None"
    );
    rig.undo();
    assert_eq!(rig.graph(), g1, "undo brings the ghost back");

    // A colour node removes to None in the same way.
    rig.undo();
    assert_eq!(rig.graph(), g0);
    rig.click(rig.title(PALETTE));
    rig.key(Key::Delete);
    let n = rig
        .graph()
        .node(PALETTE)
        .cloned()
        .expect("the colour stays");
    assert_eq!(n.occupant, Occupant::None, "the colour is None");
}

/// A Delete of several nodes at once is one edit: the map among them set to None, the source removed, `OUT` refused
/// with why, the rest still made.
#[test]
fn stain_remove_undo_a_selection_is_one_edit() {
    use gui::stain::canvas::{resolve, Ask, Canvas};
    let g0 = default_graph();
    let mut c = Canvas::default();
    c.place(&g0);
    let check = |g: &StainGraph| {
        assert_eq!(
            g.node(FADE).map(|n| &n.occupant),
            Some(&Occupant::None),
            "the brightness is None"
        );
        assert!(g.node(OUTCOME).is_none(), "the source is removed");
        assert!(g.node(OUT).is_some(), "OUT stays");
        assert_eq!(
            feeding(g, PALETTE, 0),
            None,
            "the removed source's consumer reads None"
        );
    };
    let ask = Ask::Delete([OUT, OUTCOME, FADE].into_iter().collect());
    let edit = resolve(ask, &g0, &mut c).expect("the rest are made");
    let Edit::Render(RenderField::StainGraph(g1)) = edit.edit else {
        unreachable!("a stain edit writes the graph");
    };
    assert!(!edit.no_history, "it is undoable");
    check(&g1);
    rejects("the graph before", || check(&g0));
    let note = c.note.clone().unwrap_or_default();
    assert!(note.contains("OUT stays"), "the refusal is said: {note:?}");
    assert!(
        c.removed.contains_key(&FADE),
        "what the brightness held is kept for its Restore"
    );
    assert!(
        !c.removed.contains_key(&OUTCOME),
        "a removed node keeps nothing"
    );

    // OUT alone: refused, no edit.
    let mut c = Canvas::default();
    c.place(&g0);
    let refused = resolve(Ask::Delete([OUT].into_iter().collect()), &g0, &mut c);
    assert!(refused.is_none(), "no edit");
    assert!(c.note.is_some(), "with why");
}

/// The `remove_brightness` screenshot step's events, on a rig with no canvas: its click lands on the brightness node
/// and its Delete sets that node to None, the colour node untouched.
#[test]
fn stain_remove_undo_the_screenshot_step_removes_the_brightness() {
    let mut rig = Rig::new();
    let g0 = rig.graph();
    let layout = Layout::new(rig.h.screen(), PIXELS_PER_POINT);
    let at = gui::capture::brightness_point(&layout, PIXELS_PER_POINT);
    for events in gui::capture::click(at) {
        let _ = rig.frame(events);
    }
    for events in gui::capture::key(Key::Delete, Modifiers::NONE) {
        let _ = rig.frame(events);
    }
    rig.idle(2);
    let g1 = rig.graph();
    let check = |g: &StainGraph| {
        assert_eq!(
            g.node(FADE).map(|n| &n.occupant),
            Some(&Occupant::None),
            "the brightness is None"
        );
        assert_eq!(g.node(PALETTE), g0.node(PALETTE), "the colour is untouched");
    };
    check(&g1);
    rejects("the graph before the step", || check(&g0));
    let colour_removed = match apply(
        &g0,
        &StainEdit::Occupant {
            node: PALETTE,
            occupant: Occupant::None,
        },
    )
    .expect("a colour takes None")
    .edit
    {
        Edit::Render(RenderField::StainGraph(g)) => g,
        _ => unreachable!("a stain edit writes the graph"),
    };
    rejects("a step that removed the colour", || check(&colour_removed));
}

/// Restore puts back the params a node held, not only its occupant.
#[test]
fn stain_remove_undo_restore_keeps_the_params() {
    use gui::mock::stain::FADE as FADE_PARAM;
    use gui::stain::canvas::{resolve, Ask, Canvas};
    let graph = |e: engine::contract::set_field::SetField| match e.edit {
        Edit::Render(RenderField::StainGraph(g)) => g,
        _ => unreachable!("a stain edit writes the graph"),
    };
    let set = StainEdit::Param {
        node: FADE,
        name: FADE_PARAM.to_owned(),
        value: vec![0.5],
    };
    let g0 = graph(apply(&default_graph(), &set).expect("the fade takes 0.5"));
    let mut c = Canvas::default();
    c.place(&g0);
    let g1 =
        graph(resolve(Ask::Delete([FADE].into_iter().collect()), &g0, &mut c).expect("removed"));
    assert!(
        g1.node(FADE).is_some_and(|n| n.params.is_empty()),
        "None holds no params"
    );
    let restored = graph(resolve(Ask::Restore(FADE), &g1, &mut c).expect("restored"));
    let check = |g: &StainGraph| assert_eq!(*g, g0, "restore restores the params too");
    check(&restored);
    let occupant_only = graph(
        apply(
            &g1,
            &StainEdit::Occupant {
                node: FADE,
                occupant: g0.node(FADE).expect("fade").occupant.clone(),
            },
        )
        .expect("the occupant back"),
    );
    rejects("a restore of the occupant alone", || check(&occupant_only));
    // A node with nothing kept is not restored.
    let mut fresh = Canvas::default();
    assert!(
        resolve(Ask::Restore(FADE), &g1, &mut fresh).is_none(),
        "nothing kept, nothing restored"
    );
}

/// Backspace while the library's filter has the keys types there: no node is deleted, though one is selected and the
/// pointer is over the canvas. The control: the same key with no field focused deletes.
#[test]
fn stain_remove_undo_backspace_in_a_field_deletes_nothing() {
    let run = |focus_filter: bool| {
        let mut rig = Rig::new();
        rig.click(rig.title(FADE));
        if focus_filter {
            let filter = rig
                .app
                .keyboard
                .place_of("stain_lib_filter")
                .expect("the filter drawn")
                .rect;
            rig.click(filter.center());
        }
        assert!(
            rig.app.stain.canvas.selection.contains(&FADE),
            "the node stays selected"
        );
        let over = rig.canvas.min + vec2(330.0, 440.0);
        let _ = rig.frame(vec![Event::PointerMoved(over)]);
        rig.key(Key::Backspace);
        rig.graph()
    };
    let check = |g: &StainGraph| assert_eq!(*g, default_graph(), "typing deletes no node");
    check(&run(true));
    rejects("Backspace with no field focused", || check(&run(false)));
}

fn flatten(shape: egui::Shape, out: &mut Vec<egui::Shape>) {
    match shape {
        egui::Shape::Vec(v) => v.into_iter().for_each(|s| flatten(s, out)),
        s => out.push(s),
    }
}

/// The radius of the filled circle drawn at `at`, the largest there.
fn port_radius(shapes: &[egui::Shape], at: Pos2) -> Option<f32> {
    shapes
        .iter()
        .filter_map(|s| match s {
            egui::Shape::Circle(c) if c.fill.a() > 0 && (c.center - at).length() < 0.5 => {
                Some(c.radius)
            }
            _ => None,
        })
        .reduce(f32::max)
}

/// While a wire is dragged from the fade, the combiner's second in-port, which takes it, is drawn larger than the fade's
/// own in-port, which the graph refuses (it would loop); with no wire dragged they are drawn alike.
#[test]
fn stain_canvas_typed_wiring_highlights_are_drawn() {
    let mut rig = Rig::new();
    let (colour, brightness) = (rig.in_port(FADE, 0), rig.in_port(COMBINER, 1));
    let shapes_now = |rig: &mut Rig, at: Pos2| {
        let out = rig.frame(vec![Event::PointerMoved(at)]);
        let mut all = Vec::new();
        out.shapes
            .into_iter()
            .for_each(|c| flatten(c.shape, &mut all));
        all
    };
    let check = |shapes: &[egui::Shape]| {
        let (c, b) = (port_radius(shapes, colour), port_radius(shapes, brightness));
        let (c, b) = (
            c.expect("the refused port drawn"),
            b.expect("the accepting port drawn"),
        );
        assert!(
            b > c * 1.2,
            "the port that takes the wire is drawn larger: {b} vs {c}"
        );
    };
    let to = rig.canvas.min + vec2(330.0, 440.0);
    let idle = shapes_now(&mut rig, to);
    rejects("the ports with no wire dragged", || check(&idle));
    rig.hold(rig.out_port(FADE), to);
    let dragging = shapes_now(&mut rig, to);
    check(&dragging);
    rig.release(to);
}

/// The code under the canvas and the Problems pane's notes follow the graph: once the brightness is None, the
/// generated code is not the code before, and the note on the brightness's range is gone. The control is the mock's
/// placeholder text, the pane's before, which read the same either side of the removal.
#[test]
fn stain_remove_undo_the_code_pane_follows() {
    use gui::mock::stain::{assembled, content, NOTE};
    let mut rig = Rig::new();
    let g0 = rig.graph();
    rig.click(rig.title(FADE));
    rig.key(Key::Delete);
    let g1 = rig.graph();
    check_none(&g1, FADE);
    let check = |before: &str, after: &str| {
        assert_ne!(
            before, after,
            "the code changes when the brightness goes to None"
        )
    };
    let (c0, c1) = (content(&g0), content(&g1));
    check(&c0.code, &c1.code);
    rejects("the placeholder text", || {
        check(&assembled(&g0), &assembled(&g1))
    });
    assert!(
        c0.notes.iter().any(|n| n == NOTE),
        "the range note while the brightness is live"
    );
    assert!(
        !c1.notes.iter().any(|n| n == NOTE),
        "no range note once it is None"
    );
    let shown = rig.app.side().stain_content().expect("content");
    assert_eq!(
        shown.code, c1.code,
        "the page shows the code of the graph as it is"
    );
}

/// The inspector of a None node reads None, its Restore names what it brings back, it marks none of its kind's
/// shaders as its own, and offers no Shader section: no code to edit, copy or save. The control: the same checks on the node
/// before its removal.
#[test]
fn stain_remove_undo_the_inspector_of_none() {
    let mut rig = Rig::new();
    rig.click(rig.title(FADE));
    let before = rig.names();
    rig.key(Key::Delete);
    let after = rig.names();
    let has = |names: &[Name], text: &str| names.iter().any(|n| n.name == text);
    let check = |names: &[Name]| {
        assert!(has(names, "Map · None"), "the title reads None");
        assert!(
            has(names, "Restore Late fade"),
            "Restore names what it brings back"
        );
        for gone in [
            "Edit this node's WGSL",
            "Duplicate",
            "Save as a node…",
            "Revert",
        ] {
            assert!(!has(names, gone), "`{gone}` is not offered on None");
        }
    };
    check(&after);
    rejects("the node before its removal", || check(&before));
    let content = rig.app.side().stain_content().expect("content");
    let g = rig.graph();
    let n = g.node(FADE).expect("the ghost");
    let mine: Vec<_> = gui::stain::choices(n, &content)
        .into_iter()
        .filter(|c| gui::stain::chosen(n, c, &content))
        .map(|c| c.name)
        .collect();
    assert!(
        mine.is_empty(),
        "no shader is marked the None node's: {mine:?}"
    );
}

// ── Wires dragged off a pin, removed, and the palette ──────────────────────────────────────────────────────────────

/// A point of empty canvas on the default graph at the default pan and zoom.
fn empty_point(rig: &Rig) -> Pos2 {
    let at = rig.canvas.min + vec2(330.0, 440.0);
    let g = rig.graph();
    let nodes = rig.app.stain.canvas.drawn(&g, rig.canvas.min);
    assert!(
        nodes.iter().all(|d| !d.rect.expand(8.0).contains(at)),
        "the point is empty canvas"
    );
    at
}

/// Pass criterion: every entry offered has a vec3 in-port at the port given, and none is a source, which has no in-port.
fn check_vec3_menu(offered: &[(palette::Entry, u32)]) {
    assert!(!offered.is_empty(), "the menu offers something");
    for (e, port) in offered {
        assert_ne!(e.kind, NodeKind::Source, "{} takes no wire", e.name);
        assert_eq!(e.ins.get(*port as usize).copied(), Some(PortType::Vec3));
    }
}

#[test]
fn wire_drag_filter_a_wire_dims_what_the_graph_refuses_and_offers_what_takes_its_type() {
    let mut rig = Rig::new();
    let empty = empty_point(&rig);
    rig.hold(rig.out_port(PALETTE), empty);
    assert!(rig.app.stain.canvas.wiring().is_some());
    check_highlights(&rig, PALETTE);
    assert_eq!(
        rig.app.stain.canvas.takes(PALETTE, 0),
        Some(false),
        "the palette's own in-port would loop"
    );
    assert_eq!(
        rig.app.stain.canvas.takes(COMBINER, 0),
        Some(true),
        "the combiner's in-port takes a vec3"
    );
    // The control: the targets of a wire from the combiner, which refuses its upstream's in-ports as well.
    let mut other = Rig::new();
    other.hold(other.out_port(COMBINER), empty);
    rejects("a combiner wire's targets read as a palette wire's", || {
        check_highlights(&other, PALETTE)
    });
    rig.release(empty);
    assert_eq!(rig.menu().pin, OffPin::From(PALETTE, PortType::Vec3));
    let content = rig.app.side().stain_content().expect("content");
    let all = palette::entries(&content);
    let what = rig.graph().gives(PALETTE).expect("read");
    let offered = palette::accepting(all.clone(), PortType::Vec3, what);
    check_vec3_menu(&offered);
    let takers = all
        .iter()
        .filter(|e| e.kind != NodeKind::Source && e.ins.contains(&PortType::Vec3))
        .filter(|e| match &e.occupant {
            Occupant::Named(n) if e.kind == NodeKind::Map && modes::mode(n).is_some() => {
                modes::takes(n, modes::Arriving::Colour).expect("read")
            }
            _ => true,
        })
        .count();
    assert_eq!(
        offered.len(),
        takers,
        "every node with a vec3 in-port is offered"
    );
    assert!(
        offered.iter().any(|(e, _)| e.kind == NodeKind::Combiner)
            && offered.iter().any(|(e, _)| e.kind == NodeKind::Map),
        "the menu holds combiners and maps"
    );
    let fields = palette::accepting(all, PortType::Field, None);
    rejects("the menu of a field wire", || check_vec3_menu(&fields));
    // The menu on screen lists them, and no source.
    let names = rig.names();
    for (e, _) in &offered {
        assert!(
            names.iter().any(|n| n.name == e.name),
            "{} is listed",
            e.name
        );
    }
}

/// Pass criterion: `to`'s in-port `port` is unwired in `after`, every other wire is as in `before`, and the in-port
/// reads None.
fn check_removed(before: &StainGraph, after: &StainGraph, to: NodeId, port: u32) {
    assert!(feeding(before, to, port).is_some(), "the wire was there");
    assert_eq!(
        feeding(after, to, port),
        None,
        "the in-port reverted to None"
    );
    let rest = |g: &StainGraph| {
        g.wires()
            .into_iter()
            .filter(|w| !(w.to == to && w.port == port))
            .collect::<Vec<_>>()
    };
    assert_eq!(rest(before), rest(after), "no other wire moved");
    assert_eq!(
        before.nodes().count(),
        after.nodes().count(),
        "no node went"
    );
}

#[test]
fn wire_remove_dragging_off_the_head() {
    let mut rig = Rig::new();
    let g0 = rig.graph();
    assert!(
        rig.drawn(COMBINER).sources[0].is_some(),
        "the in-port is wired"
    );
    let empty = empty_point(&rig);
    rig.hold(rig.in_port(COMBINER, 0), empty);
    let n = rig.app.stain.canvas.detaching();
    assert_eq!(n, Some((COMBINER, 0)), "the head is grabbed");
    rig.release(empty);
    let g1 = rig.graph();
    check_removed(&g0, &g1, COMBINER, 0);
    assert!(
        rig.app.stain.canvas.adding.is_none(),
        "no create menu opens"
    );
    assert!(
        rig.drawn(COMBINER).sources[0].is_none(),
        "the in-port is drawn unwired, reading None"
    );
    rejects("the graph before the drag", || {
        check_removed(&g0, &g0, COMBINER, 0)
    });
    rejects("another in-port", || check_removed(&g0, &g1, COMBINER, 1));
    rig.undo();
    assert_eq!(rig.graph(), g0, "one undo restores the wire");
}

#[test]
fn wire_remove_select_the_wire_and_delete() {
    let mut rig = Rig::new();
    let g0 = rig.graph();
    let (a, b) = (rig.out_port(PALETTE), rig.in_port(COMBINER, 0));
    let c = gui::stain::canvas::wire(a, b, rig.zoom());
    let mid = ((c[0].to_vec2() + c[1].to_vec2() * 3.0 + c[2].to_vec2() * 3.0 + c[3].to_vec2())
        / 8.0)
        .to_pos2();
    // A click beside the wire selects nothing; on it, the wire, and no node.
    rig.click(mid + vec2(0.0, 40.0));
    assert_eq!(rig.app.stain.canvas.wire_selected, None);
    rig.click(mid);
    assert_eq!(rig.app.stain.canvas.wire_selected, Some((COMBINER, 0)));
    assert!(rig.app.stain.canvas.selection.is_empty());
    rig.key(Key::Delete);
    let g1 = rig.graph();
    check_removed(&g0, &g1, COMBINER, 0);
    assert_eq!(rig.app.stain.canvas.wire_selected, None);
    // Delete with the wire not selected removes no wire.
    let before = rig.graph();
    rig.key(Key::Delete);
    assert_eq!(rig.graph(), before, "nothing selected, nothing deleted");
    rejects("a delete that left the wire", || {
        check_removed(&g0, &g0, COMBINER, 0)
    });
    rig.undo();
    assert_eq!(rig.graph(), g0);
}

#[test]
fn wire_remove_a_click_on_a_head_keeps_the_wire_and_a_redirect_is_one_edit() {
    let mut rig = Rig::new();
    let g0 = rig.graph();
    // A press and release on the head, no drag: the node is selected, the wire kept.
    rig.click(rig.in_port(COMBINER, 0));
    assert_eq!(rig.graph(), g0);
    assert_eq!(rig.app.stain.canvas.selection, [COMBINER].into());
    // Dropped back on its own port: nothing changes.
    rig.hold(
        rig.in_port(PALETTE, 0),
        rig.in_port(PALETTE, 0) + vec2(40.0, 30.0),
    );
    rig.release(rig.in_port(PALETTE, 0));
    assert_eq!(rig.graph(), g0, "its own port takes it back as it was");
    // Dropped on the brightness's field in-port: the wire moves, the fate wire there replaced.
    rig.hold(rig.in_port(PALETTE, 0), rig.in_port(FADE, 0));
    rig.release(rig.in_port(FADE, 0));
    let g1 = rig.graph();
    assert_eq!(feeding(&g1, FADE, 0), Some(OUTCOME));
    assert_eq!(
        feeding(&g1, PALETTE, 0),
        None,
        "the old in-port reverted to None"
    );
    rejects("the graph before the redirect", || {
        assert_eq!(feeding(&g0, PALETTE, 0), None)
    });
    rig.undo();
    assert_eq!(rig.graph(), g0, "one undo undoes the move");
}

/// Pass criterion: the right-click palette lists, under their headings, every source field by the picker's groups,
/// then the source, map, combiner, constant and maths shaders in the inspector's order; no entry is OUT or a whole graph.
fn check_palette(entries: &[palette::Entry], content: &gui::stain::Content) {
    use gui::stain::controls::{field_groups, field_label};
    let fields = engine::contract::stain::assembled::source_fields().expect("fields");
    let mut want: Vec<(String, String)> = Vec::new();
    for (title, places) in field_groups(&fields) {
        for j in places {
            want.push((
                palette::source_group(title),
                field_label(&fields[j]).to_owned(),
            ));
        }
    }
    let shaders = content
        .choices
        .iter()
        .filter(|c| c.slot == NodeKind::Source && !matches!(c.occupant, Occupant::Field(_)));
    let shaders = shaders.map(|c| ("Source".to_owned(), c.name.to_owned()));
    want.extend(shaders);
    let sources: Vec<(String, String)> = entries
        .iter()
        .filter(|e| e.kind == NodeKind::Source)
        .map(|e| (e.group.clone(), e.name.clone()))
        .collect();
    assert_eq!(
        sources, want,
        "every ctx field, by group, in the picker's order"
    );
    for kind in [
        NodeKind::Map,
        NodeKind::Combiner,
        NodeKind::Constant,
        NodeKind::Math,
    ] {
        let names: Vec<&str> = entries
            .iter()
            .filter(|e| e.kind == kind)
            .map(|e| e.name.as_str())
            .collect();
        let shaders: Vec<&str> = content
            .choices
            .iter()
            .filter(|c| c.slot == kind)
            .map(|c| c.name)
            .collect();
        assert_eq!(
            names, shaders,
            "every {kind:?} shader, in the inspector's order"
        );
    }
    assert!(
        entries.iter().all(|e| e.kind != NodeKind::Out),
        "OUT is not offered"
    );
    let first_other = entries
        .iter()
        .position(|e| e.kind != NodeKind::Source)
        .expect("shaders");
    assert!(
        entries[..first_other]
            .iter()
            .all(|e| e.kind == NodeKind::Source),
        "sources come first"
    );
}

#[test]
fn node_palette_lists_the_sources_by_group_and_the_library_loads_whole_graphs() {
    let mut rig = Rig::new();
    let content = rig.app.side().stain_content().expect("content");
    let entries = palette::entries(&content);
    check_palette(&entries, &content);
    let mut fewer = entries.clone();
    fewer.retain(|e| e.kind != NodeKind::Source || e.name != entries[0].name);
    rejects("a palette missing a source", || {
        check_palette(&fewer, &content)
    });
    let mut shuffled = entries.clone();
    shuffled.reverse();
    rejects("a palette in the wrong order", || {
        check_palette(&shuffled, &content)
    });
    // The library is not a node source: each row loads a whole graph, with OUT.
    let graphs: Vec<&StainGraph> = content.graphs.iter().collect();
    assert!(!graphs.is_empty(), "the library holds graphs");
    for g in graphs {
        assert!(g.nodes().count() >= 3, "a library row is a whole graph");
    }
}

/// Asserts that each node of the graph drawn is in its kind's column, no two at one place; `fresh`, that each is at its
/// default place.
fn check_placed(rig: &Rig, fresh: bool) {
    let g = rig.graph();
    let mut rows = std::collections::BTreeMap::new();
    let mut taken = Vec::new();
    for n in g.nodes() {
        let at = rig.app.stain.canvas.positions[&n.id];
        let column = default_position(n.kind, 0).x;
        let k = rows.entry(column as i32).or_insert(0);
        let home = default_position(n.kind, *k);
        *k += 1;
        assert!(
            at.x == home.x && !taken.contains(&at),
            "node {} is out of place",
            n.id.0
        );
        assert!(!fresh || at == home, "node {} is not at home", n.id.0);
        taken.push(at);
    }
}

#[test]
fn a_loaded_stain_and_its_undo_are_placed_afresh() {
    let mut rig = Rig::new();
    let opening = rig.graph();
    rig.click_named("Who escapes");
    let loaded = rig.graph();
    assert_ne!(loaded, opening, "the row loads its stain");
    let kind = |g: &StainGraph, id| g.nodes().find(|n| n.id == id).map(|n| n.kind);
    assert!(
        loaded
            .nodes()
            .any(|n| kind(&opening, n.id).is_some_and(|k| k != n.kind)),
        "an id is another kind of node in each graph"
    );
    check_placed(&rig, true);
    // The next stain has the same ids in the same columns, so only its loading can send a moved node home.
    let map = loaded
        .nodes()
        .find(|n| n.kind == NodeKind::Map)
        .expect("a map")
        .id;
    let moved = rig.app.stain.canvas.positions[&map] + egui::vec2(0.0, 40.0);
    rig.app.stain.canvas.positions.insert(map, moved);
    rig.idle(1);
    assert_eq!(rig.app.stain.canvas.positions[&map], moved, "it stays put");
    rig.click_named("Time to event");
    let next = rig.graph();
    assert_eq!(kind(&next, map), Some(NodeKind::Map));
    check_placed(&rig, true);
    rig.undo();
    rig.undo();
    rig.idle(2);
    assert_eq!(rig.graph(), opening, "the load is undone");
    check_placed(&rig, true);
    // The places of the other graph's ids, as they stand without the fresh start.
    let g = rig.graph();
    for n in loaded.nodes().filter(|n| kind(&g, n.id).is_some()) {
        let at = default_position(n.kind, 0);
        rig.app.stain.canvas.positions.insert(n.id, at);
    }
    rejects("nodes at the last graph's places", || {
        check_placed(&rig, false)
    });
}

#[test]
fn node_palette_right_click_opens_it_and_a_pick_adds_an_unwired_node() {
    let mut rig = Rig::new();
    let before = rig.graph();
    let content = rig.app.side().stain_content().expect("content");
    let entries = palette::entries(&content);
    // On a node: nothing opens.
    rig.right_click(rig.title(PALETTE));
    assert_eq!(rig.app.stain.canvas.adding, None, "a node takes no palette");
    let empty = empty_point(&rig);
    let on_canvas: Vec<String> = rig.names().into_iter().map(|n| n.name).collect();
    rig.right_click(empty);
    assert_eq!((rig.menu().pin, rig.menu().popup.at), (OffPin::None, empty));
    // A press off it closes it, a right-click opens it again.
    rig.click(rig.canvas.min + vec2(4.0, 4.0));
    assert_eq!(rig.app.stain.canvas.adding, None);
    rig.right_click(empty);
    let titles = ["Map", "Combiner", "Constant", "Maths", "Source · Time"];
    for t in titles {
        assert!(rig.shows(t), "the heading {t} is listed");
    }
    // A pick: the first source field not already named on the canvas, which is listed above the menu's fold.
    let pick = entries
        .iter()
        .find(|e| {
            e.kind == NodeKind::Source
                && !on_canvas.contains(&e.name)
                && entries.iter().filter(|o| o.name == e.name).count() == 1
        })
        .expect("a source to pick")
        .clone();
    // Not the whole name, which the search would then show too.
    rig.type_text(&pick.name[..pick.name.len() - 1]);
    rig.click_named(&pick.name);
    let after = rig.graph();
    let made: Vec<_> = after
        .nodes()
        .filter(|n| before.node(n.id).is_none())
        .collect();
    assert_eq!(made.len(), 1, "one node was added");
    let id = made[0].id;
    assert_eq!(
        (made[0].kind, &made[0].occupant),
        (pick.kind, &pick.occupant)
    );
    assert!(
        after.wires().iter().all(|w| w.from != id && w.to != id),
        "it is unwired"
    );
    assert_eq!(after.wires(), before.wires(), "no wire changed");
    let at = rig.app.stain.canvas.positions[&id];
    let expect = ((empty - rig.canvas.min - rig.app.stain.canvas.view.pan) / rig.zoom()).to_pos2();
    assert!(
        (at - expect).length() < 1.0,
        "it is where the menu opened: {at:?} vs {expect:?}"
    );
    assert_eq!(rig.app.stain.canvas.selection, [id].into());
    assert_eq!(
        rig.app.stain.canvas.adding, None,
        "the pick closes the menu"
    );
    rig.undo();
    assert_eq!(rig.graph(), before, "one undo removes the node");
}

/// Asserts that `names`, the rows of an add menu, hold every one of `with` and none of `without`.
fn check_offers(names: &[String], with: &[&str], without: &[&str]) {
    let has = |n: &&str| names.iter().any(|m| m == n);
    let missing: Vec<_> = with.iter().filter(|n| !has(n)).collect();
    let extra: Vec<_> = without.iter().filter(|n| has(n)).collect();
    assert!(
        missing.is_empty() && extra.is_empty(),
        "missing {missing:?}, offered {extra:?}"
    );
}

/// Pass criterion: dragged off a scalar source, the menu holds the ramp, the curve, the bands and the maths, and neither
/// the palette nor the hue wheel; off a categorical one, the palette and not the ramp.
#[test]
fn the_add_menu_off_an_out_pin_lists_what_takes_the_field() {
    let scalar = |names: &[String]| {
        let with = ["Colour ramp", "Curve", "Bands", "One minus", "Multiply"];
        check_offers(names, &with, &["Palette", "Hue wheel"]);
    };
    let category = |names: &[String]| check_offers(names, &["Palette"], &["Colour ramp"]);
    let mut rig = Rig::new();
    let empty = empty_point(&rig);
    let mut off = |from| {
        rig.hold(rig.out_port(from), empty);
        rig.release(empty);
        let names = rig.found();
        rig.key(Key::Escape);
        assert_eq!(rig.app.stain.canvas.adding, None, "Esc closes it");
        names
    };
    let (fate, outcome) = (off(FATE), off(OUTCOME));
    scalar(&fate);
    category(&outcome);
    rejects("the category's menu", || scalar(&outcome));
    rejects("the scalar's menu", || category(&fate));
}

/// Pass criterion: a maths node picked off a scalar pin is one edit that leaves the graph with no problem it did not
/// have: a map stands between them, as a maths in-port reads no field.
#[test]
fn a_maths_node_off_a_scalar_pin_is_fed_through_a_map() {
    let mut rig = Rig::new();
    let before = rig.graph();
    let empty = empty_point(&rig);
    rig.hold(rig.out_port(FATE), empty);
    rig.release(empty);
    rig.type_text("one minus");
    rig.key(Key::Enter);
    let after = rig.graph();
    let new = |kind| {
        let made = |n: &&engine::contract::render_state::Node| {
            n.kind == kind && before.node(n.id).is_none()
        };
        after.nodes().find(made).expect("added").id
    };
    let (maths, map) = (new(NodeKind::Math), new(NodeKind::Map));
    let check = |g: &StainGraph| {
        assert_eq!(feeding(g, maths, 0), Some(map));
        assert_eq!(feeding(g, map, 0), Some(FATE));
        assert_eq!(
            g.problems().expect("read").len(),
            before.problems().expect("read").len()
        );
    };
    check(&after);
    // The control: the source wired straight in.
    let mut straight = after.clone();
    straight
        .connect(FATE, maths, 0)
        .expect("no wire is refused");
    rejects("a field wired into a value", || check(&straight));
    rig.undo();
    assert_eq!(rig.graph(), before, "one undo takes both nodes away");
}

/// Pass criterion: a wire dragged off an unwired in-pin lists only nodes whose out-port it takes, and the pick is wired
/// into it, one edit.
#[test]
fn the_add_menu_off_an_in_pin_lists_what_feeds_it() {
    let mut rig = Rig::new();
    let empty = empty_point(&rig);
    // Its wire is dragged off first, which opens nothing.
    rig.hold(rig.in_port(PALETTE, 0), empty);
    rig.release(empty);
    assert_eq!(rig.app.stain.canvas.adding, None);
    let before = rig.graph();
    rig.hold(rig.in_port(PALETTE, 0), empty);
    rig.release(empty);
    assert_eq!(rig.menu().pin, OffPin::Into(PALETTE, 0));
    let names = rig.found();
    let check = |names: &[String]| check_offers(names, &["Status now"], &["Palette", "Add"]);
    check(&names);
    let content = rig.app.side().stain_content().expect("content");
    let all: Vec<String> = palette::entries(&content)
        .into_iter()
        .map(|e| e.name)
        .collect();
    rejects("every node", || check(&all));
    rig.type_text("status now");
    rig.key(Key::Enter);
    let after = rig.graph();
    let fed = feeding(&after, PALETTE, 0).expect("wired in");
    assert!(before.node(fed).is_none(), "by the node added");
    rig.undo();
    assert_eq!(
        rig.graph(),
        before,
        "one undo removes the node and its wire"
    );
}

/// Pass criterion: A over the canvas opens the menu with nothing typed; "grdient" finds Colour ramp first and
/// "lyapunov" FTLE; "zzqx" finds nothing, offers no other word, and Enter then adds nothing.
#[test]
fn the_add_menu_is_searched_by_typo_and_synonym() {
    let mut rig = Rig::new();
    let empty = empty_point(&rig);
    let before = rig.graph();
    let _ = rig.frame(vec![Event::PointerMoved(empty)]);
    let mut search = |text: &str| {
        let _ = rig.frame(vec![
            Event::Key {
                key: Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            },
            Event::Text("a".to_owned()),
        ]);
        rig.idle(2);
        assert_eq!(
            rig.menu().popup.query,
            "",
            "the key that opened it is typed"
        );
        rig.type_text(text);
        let found = (rig.found(), rig.menu().popup.meant);
        if text == "zzqx" {
            rig.key(Key::Enter);
            assert_eq!(rig.graph(), before, "Enter on nothing found");
        }
        rig.key(Key::Escape);
        // Let go, or the next press would be a repeat.
        rig.key(Key::A);
        rig.key(Key::Escape);
        found
    };
    let first = |(names, meant): &(Vec<String>, Option<String>), want: &str| {
        assert_eq!(
            (names.first().map(String::as_str), meant),
            (Some(want), &None)
        );
    };
    let nothing = |found: &(Vec<String>, Option<String>)| assert_eq!(found, &(Vec::new(), None));
    let [typo, synonym, none] = ["grdient", "lyapunov", "zzqx"].map(&mut search);
    first(&typo, "Colour ramp");
    first(&synonym, "FTLE");
    nothing(&none);
    rejects("another search", || first(&synonym, "Colour ramp"));
    rejects("a search that finds", || nothing(&typo));
}

/// The first map shader whose controls hold a gradient and that is no mode, so it stays as it is whatever is wired in.
fn gradient_colour(content: &gui::stain::Content) -> Occupant {
    use engine::contract::stain::describe::{describe, Control};
    content
        .choices
        .iter()
        .filter(|c| c.slot == NodeKind::Map)
        .filter(|c| !matches!(&c.occupant, Occupant::Named(n) if modes::mode(n).is_some()))
        .find(|c| {
            describe(NodeKind::Map, &c.occupant, &Default::default()).is_ok_and(|d| {
                d.controls
                    .iter()
                    .any(|k| matches!(k.control, Control::Gradient(_)))
            })
        })
        .expect("a gradient colour shader")
        .occupant
        .clone()
}

/// Pass criterion, from §6 and §9: wired from `from`, the node's editor is `editor`; the gradient editor flags
/// nothing; any other flags exactly the controls that are a gradient or a curve, and at least one.
fn check_morph(g: &StainGraph, id: NodeId, editor: gui::stain::morph::Editor) {
    use engine::contract::stain::describe::{describe_node, Control};
    let d = describe_node(g.node(id).expect("node")).expect("described");
    let m = gui::stain::morph::of(g, id, &d).expect("a colour node with a wire morphs");
    assert_eq!(m.editor, editor);
    let want: Vec<String> = d
        .controls
        .iter()
        .filter(|c| {
            editor != gui::stain::morph::Editor::Gradient
                && matches!(c.control, Control::Gradient(_) | Control::Curve)
        })
        .map(|c| c.uniform.clone())
        .collect();
    assert_eq!(m.unmappable, want);
    if editor != gui::stain::morph::Editor::Gradient {
        assert!(!m.unmappable.is_empty(), "something is flagged");
    }
}

#[test]
fn subtype_morph_a_categorical_field_on_a_gradient_node() {
    use gui::stain::morph::Editor;
    let mut rig = Rig::new();
    let content = rig.app.side().stain_content().expect("content");
    let mut g = rig.graph();
    let node = g
        .add(NodeKind::Map, gradient_colour(&content))
        .expect("added");
    g.connect(FATE, node, 0).expect("a scalar field");
    rig.app.set_field(engine::contract::set_field::SetField {
        edit: Edit::Render(RenderField::StainGraph(g.clone())),
        no_history: false,
    });
    rig.idle(3);
    let scalar = rig.graph();
    check_morph(&scalar, node, Editor::Gradient);
    rig.click(rig.title(node));
    assert!(
        rig.shows("Gradient editor"),
        "the gradient editor on a scalar"
    );
    let held = scalar.node(node).expect("node").params.clone();
    // Rewire it from the categorical outcome: accepted, never gated, and the editor morphs to the palette's.
    rig.hold(rig.out_port(OUTCOME), rig.in_port(node, 0));
    rig.release(rig.in_port(node, 0));
    let cat = rig.graph();
    assert_eq!(
        feeding(&cat, node, 0),
        Some(OUTCOME),
        "the wire is accepted"
    );
    check_morph(&cat, node, Editor::Palette);
    assert!(rig.shows("Palette editor"), "the inspector morphs");
    assert!(!rig.shows("Gradient editor"));
    assert_eq!(
        cat.node(node).expect("node").params,
        held,
        "its settings are carried"
    );
    rejects("the scalar's editor on a categorical", || {
        check_morph(&cat, node, Editor::Gradient)
    });
    rejects("the categorical's editor on a scalar", || {
        check_morph(&scalar, node, Editor::Palette)
    });
    // Back to the scalar: the gradient editor and everything it held.
    rig.hold(rig.out_port(FATE), rig.in_port(node, 0));
    rig.release(rig.in_port(node, 0));
    assert_eq!(rig.graph(), scalar, "wiring back restores it exactly");
    assert!(rig.shows("Gradient editor"));
}

#[test]
fn wire_remove_the_screenshot_steps_select_the_wire_and_open_the_palette() {
    let layout = Layout::new(
        Headless::new(SIZE, PIXELS_PER_POINT).screen(),
        PIXELS_PER_POINT,
    );
    let mut rig = Rig::new();
    let wire = gui::capture::wire_point(&layout, PIXELS_PER_POINT);
    for events in gui::capture::click(wire) {
        let _ = rig.frame(events);
    }
    assert_eq!(
        rig.app.stain.canvas.wire_selected,
        Some((COMBINER, 0)),
        "the wire step selects it"
    );
    let at = gui::capture::palette_point(&layout, PIXELS_PER_POINT);
    for events in gui::capture::right_click(at) {
        let _ = rig.frame(events);
    }
    assert_eq!(rig.menu().popup.at, at, "the palette step opens it");
    // The control: a click on the empty point selects no wire and opens no palette.
    let mut other = Rig::new();
    for events in gui::capture::click(at) {
        let _ = other.frame(events);
    }
    rejects("a click on empty canvas", || {
        assert_eq!(other.app.stain.canvas.wire_selected, Some((COMBINER, 0)))
    });
}
