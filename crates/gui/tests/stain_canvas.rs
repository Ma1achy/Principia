//! The stain canvas's edits, driven with egui's pointer and key events through the app on the mock, read back from the
//! contract's stain graph (render_gui_spec Part II §4, §6, §7; colour_composition §4.1):
//!
//! - `stain_canvas_typed_wiring`: a wire dragged from an out-port attaches where the in-port's type is its own and is
//!   refused where it is not, the graph and its history as they were (§6); while it is dragged, the in-ports of its type
//!   are highlighted and the rest dimmed; released on empty canvas, it opens a menu of only the nodes with an in-port of
//!   its type, and a pick adds that node there, wired, as one undoable edit.
//! - `stain_remove_undo`: Delete on the brightness node sets it to None and draws it ghosted where it was; its Restore
//!   puts back the graph as it was; undo and redo step over both, one `SetField` each; Delete on the combiner is
//!   refused; a second Delete removes the ghost.
//!
//! The expected outcomes come from §6's table (a wire attaches iff the out-port's type is the in-port's), not from the
//! graph's own rules. gui takes no dependency on validation, so each check's control runs in its test through
//! [`rejects`]: the same check, on the outcome a GUI with the fault would leave, must fail. Nothing here needs a GPU: the
//! mock runs with no canvas.

use eframe::egui::{self, pos2, vec2, Event, Key, Modifiers, PointerButton, Pos2, Rect};
use engine::contract::render_state::{NodeId, NodeKind, Occupant, PortType, StainGraph};
use engine::contract::set_field::{Edit, RenderField};
use engine::contract::stain::edit::{apply, StainEdit};
use engine::contract::view_ui::Mode;
use gui::app::App;
use gui::capture::{FORMAT, PIXELS_PER_POINT, SIZE};
use gui::headless::{Headless, Name};
use gui::layout::Layout;
use gui::mock::stain::{default_graph, COMBINER};
use gui::mock::MockEngine;
use gui::side::{EngineSide, MockSide};
use gui::stain::canvas::{Drawn, TITLE_H};
use gui::stain::{palette, Regions};

/// The mock's nodes (`gui::mock::stain::default_graph`): its two sources, its colour and its brightness.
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

/// §6's rule, the oracle: a wire of type `from` attaches to an in-port of type `to` iff the two are one type.
fn attaches(from: PortType, to: PortType) -> bool {
    from == to
}

/// While a wire of type `ty` is dragged on `rig`, every in-port of the mock's graph is highlighted iff §6 says the
/// wire attaches there. The mock's graph has no wire a cycle or the backbone would refuse among these, so §6 alone
/// decides.
fn check_highlights(rig: &Rig, ty: PortType) {
    let g = rig.graph();
    let mut seen = 0;
    for n in g.nodes() {
        for (port, &t) in g.in_ports(n.id).expect("ports").iter().enumerate() {
            let takes = rig.app.stain.canvas.takes(n.id, port as u32);
            assert_eq!(
                takes,
                Some(attaches(ty, t)),
                "in-port {port} of node {} ({t:?}) under a {ty:?} wire",
                n.id.0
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

fn check_unchanged(before: &StainGraph, after: &StainGraph) {
    assert_eq!(before, after, "a refused wire leaves the graph as it was");
}

#[test]
fn stain_canvas_typed_wiring() {
    let mut rig = Rig::new();
    let g0 = rig.graph();

    // A field wire, from the outcome source onto the brightness's field in-port, which the fate source feeds now: the
    // same type, so it attaches, replacing the wire there (§6, last write wins).
    let (from, to) = (rig.out_port(OUTCOME), rig.in_port(FADE, 0));
    rig.hold(from, to);
    assert!(
        rig.app.stain.canvas.wiring().is_some(),
        "the press on an out-port drags a wire"
    );
    check_highlights(&rig, PortType::Field);
    rejects("a field wire's highlights read as an f32 wire's", || {
        check_highlights(&rig, PortType::F32)
    });
    rig.release(to);
    let g1 = rig.graph();
    check_wired(&g0, &g1, OUTCOME, FADE, 0);
    rejects("the graph before the wire", || {
        check_wired(&g0, &g0, OUTCOME, FADE, 0)
    });

    // An f32 wire, from the brightness onto the combiner's colour in-port, a vec3: refused, the wire snapping back.
    let (from, to) = (rig.out_port(FADE), rig.in_port(COMBINER, 0));
    rig.hold(from, to);
    check_highlights(&rig, PortType::F32);
    rig.release(to);
    let g2 = rig.graph();
    check_unchanged(&g1, &g2);
    rejects("the accepted wire's graph", || check_unchanged(&g0, &g1));
    let note = rig.app.stain.canvas.note.clone().unwrap_or_default();
    assert!(
        note == "f32 → vec3: types differ",
        "the refusal says why: {note:?}"
    );
    assert!(
        rig.app.stain.canvas.wiring().is_none(),
        "the wire snapped back"
    );

    // The refused wire made no history: one undo goes back past the accepted wire to the start.
    rig.undo();
    assert_eq!(rig.graph(), g0, "one undo undoes the one accepted wire");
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
    let menu = rig.app.stain.canvas.menu.clone().expect("the menu opened");
    assert_eq!((menu.from, menu.ty), (FATE, PortType::Field));
    let content = rig
        .app
        .side()
        .stain_content()
        .expect("the mock serves content");
    let all = palette::entries(&content);
    let offered = palette::accepting(all.clone(), PortType::Field);
    let check_menu = |offered: &[(palette::Entry, u32)]| {
        assert!(!offered.is_empty(), "the menu offers something");
        for (e, port) in offered {
            assert_eq!(
                e.ins.get(*port as usize).copied(),
                Some(PortType::Field),
                "{} takes a field at its port {port}",
                e.name
            );
        }
    };
    check_menu(&offered);
    let sources: Vec<(palette::Entry, u32)> = all
        .iter()
        .filter(|e| e.kind == NodeKind::Source)
        .map(|e| (e.clone(), 0))
        .collect();
    assert!(!sources.is_empty(), "the palette holds the sources");
    rejects("the sources, which take no wire", || check_menu(&sources));
    // Every entry with a field in-port is offered, and nothing else.
    let expected = all
        .iter()
        .filter(|e| e.ins.iter().any(|&t| attaches(PortType::Field, t)))
        .count();
    assert_eq!(
        offered.len(),
        expected,
        "the menu is the palette filtered by §6"
    );

    let pick = offered
        .iter()
        .find(|(e, _)| {
            e.kind == NodeKind::Brightness
                && offered.iter().filter(|(o, _)| o.name == e.name).count() == 1
        })
        .map(|(e, port)| (e.clone(), *port))
        .expect("a brightness node takes a field");
    let before = rig.graph();
    rig.click_named(&pick.0.name);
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
        rig.app.stain.canvas.menu.is_none(),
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

/// Node `id` is in `g`, a brightness node holding None, the fate source still wired into it: removed to None, its
/// topology kept (colour_composition §4.1: "occupants are switched off, never structurally deleted").
fn check_none(g: &StainGraph, id: NodeId) {
    let n = g.node(id).expect("the removed node is still in the graph");
    assert_eq!(n.kind, NodeKind::Brightness);
    assert_eq!(n.occupant, Occupant::None, "removing it sets None");
    assert_eq!(feeding(g, id, 0), Some(FATE), "the wire into it is kept");
}

/// The frame's names show node `id` ghosted: its title reads None, its Restore drawn.
fn check_ghost_drawn(names: &[Name]) {
    assert!(
        names.iter().any(|n| n.name == "brightness · None"),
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

    // Delete on the combiner is refused, with why; the graph and its history as they were.
    rig.click(rig.title(COMBINER));
    rig.key(Key::Delete);
    assert_eq!(rig.graph(), g1, "the combiner refuses");
    let note = rig.app.stain.canvas.note.clone().unwrap_or_default();
    assert!(
        note.contains("the combiner stays"),
        "the refusal says why: {note:?}"
    );

    // A second Delete on the ghost removes it: its consumer's in-port reads None.
    rig.click(rig.title(FADE));
    rig.key(Key::Delete);
    let g3 = rig.graph();
    assert!(g3.node(FADE).is_none(), "the ghost is removed");
    assert_eq!(
        feeding(&g3, COMBINER, 1),
        None,
        "the combiner's brightness reads None"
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

/// A Delete of several nodes at once is one edit: the colour or brightness among them set to None, the source removed,
/// the combiner refused with why, the rest still made.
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
        assert!(g.node(COMBINER).is_some(), "the combiner stays");
        assert_eq!(
            feeding(g, PALETTE, 0),
            None,
            "the removed source's consumer reads None"
        );
    };
    let ask = Ask::Delete([COMBINER, OUTCOME, FADE].into_iter().collect());
    let edit = resolve(ask, &g0, &mut c).expect("the rest are made");
    let Edit::Render(RenderField::StainGraph(g1)) = edit.edit else {
        unreachable!("a stain edit writes the graph");
    };
    assert!(!edit.no_history, "it is undoable");
    check(&g1);
    rejects("the graph before", || check(&g0));
    let note = c.note.clone().unwrap_or_default();
    assert!(
        note.contains("the combiner stays"),
        "the refusal is said: {note:?}"
    );
    assert!(
        c.removed.contains_key(&FADE),
        "what the brightness held is kept for its Restore"
    );
    assert!(
        !c.removed.contains_key(&OUTCOME),
        "a removed node keeps nothing"
    );

    // The combiner alone: refused, no edit.
    let mut c = Canvas::default();
    c.place(&g0);
    let refused = resolve(Ask::Delete([COMBINER].into_iter().collect()), &g0, &mut c);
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

/// While an f32 wire is dragged, the combiner's brightness in-port, which takes it, is drawn larger than its colour
/// in-port, which does not; with no wire dragged they are drawn alike.
#[test]
fn stain_canvas_typed_wiring_highlights_are_drawn() {
    let mut rig = Rig::new();
    let (colour, brightness) = (rig.in_port(COMBINER, 0), rig.in_port(COMBINER, 1));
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
            c.expect("the colour port drawn"),
            b.expect("the brightness port drawn"),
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
        assert!(has(names, "Brightness · None"), "the title reads None");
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
