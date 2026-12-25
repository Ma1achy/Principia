//! The stain canvas's structure tools, driven with egui's events through the app on the mock and read back from the
//! contract's graph: selecting, deleting, copying, pasting and duplicating several things, reroutes, comments and
//! collapse. Each is one edit that undo takes back and redo makes again. A node ours and a node of the user's own go
//! the same way: the mock's palette is named, its fade is custom code.
//!
//! Where a node is, a reroute, a comment and a collapse compute nothing, so the shader text is the same to the byte
//! after them; a changed occupant is the control, whose text differs.

use std::collections::BTreeSet;

use eframe::egui::{pos2, vec2, Event, Key, Modifiers, OutputCommand, Pos2, Rect, Vec2};
use engine::contract::interface::EngineInterface;
use engine::contract::render_state::{NodeId, NodeKind, Occupant, StainGraph};
use engine::contract::stain::edit::{apply, StainEdit};
use engine::contract::stain::layout::Comment;
use engine::contract::stain::outside;
use gui::mock::stain::{content, COMBINER, LATE_FADE, OUT};
use gui::side::EngineSide;
use gui::stain::canvas::{
    self, frame_of, from_text, places, resolve, to_text, wire, Ask, Canvas, PortAt, BESIDE,
    COMMENT_COLOURS, COMMENT_MIN, COMMENT_TITLE_H, REROUTE, TITLE_H,
};
use gui::stain::your_stains;

use super::stain_canvas::{empty_point, rejects, Rig, FADE, FATE, OUTCOME, PALETTE};

/// How far a place on the canvas may be from where the pointer put it: it is kept to a whole point.
const WHOLE: f32 = 0.75;

impl Rig {
    /// A click at `at` with `modifiers` held.
    fn click_with(&mut self, at: Pos2, modifiers: Modifiers) {
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: eframe::egui::PointerButton::Primary,
            pressed,
            modifiers,
        };
        let _ = self.frame(vec![Event::PointerMoved(at)]);
        let _ = self.frame(vec![button(true)]);
        let _ = self.frame(vec![button(false)]);
        self.idle(1);
    }

    fn double_click(&mut self, at: Pos2) {
        let _ = self.frame(vec![Event::PointerMoved(at)]);
        for pressed in [true, false, true, false] {
            let _ = self.frame(vec![Self::button(at, pressed)]);
        }
        self.idle(2);
    }

    fn command(&mut self, key: Key) {
        self.key_with(key, Modifiers::COMMAND);
    }

    /// Copies the selection; what the clipboard is given.
    fn copy(&mut self) -> Option<String> {
        let mut said = None;
        for events in [vec![Event::Copy], vec![], vec![]] {
            let out = self.frame(events);
            for c in out.platform_output.commands {
                if let OutputCommand::CopyText(text) = c {
                    said = Some(text);
                }
            }
        }
        said
    }

    fn paste(&mut self, text: &str, at: Pos2) {
        let _ = self.frame(vec![Event::PointerMoved(at)]);
        let _ = self.frame(vec![Event::Paste(text.to_owned())]);
        self.idle(2);
    }

    /// The screen's point `at` on the canvas at zoom 1.
    fn on_canvas(&self, at: Pos2) -> Pos2 {
        ((at - self.canvas.min - self.app.stain.canvas.view.pan) / self.zoom()).to_pos2()
    }

    /// The canvas's point `at`, zoom 1, on the screen.
    fn on_screen(&self, at: Pos2) -> Pos2 {
        self.canvas.min + self.app.stain.canvas.view.pan + at.to_vec2() * self.zoom()
    }

    fn selection(&self) -> BTreeSet<NodeId> {
        self.app.stain.canvas.selection.clone()
    }

    /// The middle of the wire into `to`'s in-port `port`.
    fn wire_middle(&self, from: NodeId, to: NodeId, port: usize) -> Pos2 {
        let c = wire(self.out_port(from), self.in_port(to, port), self.zoom());
        ((c[0].to_vec2() + (c[1].to_vec2() + c[2].to_vec2()) * 3.0 + c[3].to_vec2()) / 8.0)
            .to_pos2()
    }

    /// Asserts that one undo gives back `before` and one redo `after`, and leaves `after`.
    fn undoes_to(&mut self, before: &StainGraph, after: &StainGraph) {
        assert_ne!(before, after, "the edit changed the graph");
        self.undo();
        assert_eq!(self.graph(), *before, "one undo takes it back");
        self.redo();
        assert_eq!(self.graph(), *after, "one redo makes it again");
    }
}

/// The shader text of `g`.
fn code(g: &StainGraph) -> String {
    content(g).code
}

/// Asserts that `after` computes what `before` does: the same shader text, to the byte.
fn check_same_code(before: &StainGraph, after: &StainGraph) {
    assert_eq!(code(before), code(after), "the shader text is unchanged");
}

/// `g` without its fade: a graph that computes something else.
fn another(g: &StainGraph) -> StainGraph {
    let edit = StainEdit::Delete { node: FADE };
    match apply(g, &edit).expect("the fade is deletable").edit {
        engine::contract::set_field::Edit::Render(
            engine::contract::set_field::RenderField::StainGraph(g),
        ) => g,
        _ => unreachable!("a stain edit writes the graph"),
    }
}

/// The nodes of `after` that are not in `before`.
fn made(before: &StainGraph, after: &StainGraph) -> Vec<NodeId> {
    let new = after.nodes().filter(|n| before.node(n.id).is_none());
    new.map(|n| n.id).collect()
}

/// Asserts that `after` is `before` and a copy of `ids`: the same occupants and settings, the same wires among them and
/// none to the rest, each as far from the first as in the original, that first one at `at`.
fn check_copied(before: &StainGraph, after: &StainGraph, ids: &[NodeId], at: Pos2) {
    let new = made(before, after);
    assert_eq!(new.len(), ids.len(), "as many nodes as were copied");
    let (was, now) = (places(before), places(after));
    let corner = |ids: &[NodeId], of: &std::collections::BTreeMap<NodeId, Pos2>| {
        ids.iter()
            .map(|id| of[id])
            .reduce(|a, b| a.min(b))
            .expect("nodes")
    };
    let (from, to) = (corner(ids, &was), corner(&new, &now));
    assert!((to - at).abs().max_elem() <= WHOLE, "at {to:?}, not {at:?}");
    for (a, b) in ids.iter().zip(&new) {
        let (x, y) = (before.node(*a).expect("old"), after.node(*b).expect("new"));
        assert_eq!(
            (x.kind, &x.occupant, &x.params),
            (y.kind, &y.occupant, &y.params)
        );
        assert_eq!(was[a] - from, now[b] - to, "it stands as it did");
    }
    let renamed = |id: NodeId| ids.iter().position(|i| *i == id).map(|k| new[k]);
    let mut want: Vec<_> = before
        .wires()
        .iter()
        .filter_map(|w| Some((renamed(w.from)?, renamed(w.to)?, w.port)))
        .collect();
    let mut got: Vec<_> = after
        .wires()
        .iter()
        .filter(|w| new.contains(&w.to) || new.contains(&w.from))
        .map(|w| (w.from, w.to, w.port))
        .collect();
    want.sort();
    got.sort();
    assert_eq!(got, want, "the wires among them, and no other");
    let rest: Vec<_> = after
        .wires()
        .into_iter()
        .filter(|w| !new.contains(&w.to))
        .collect();
    assert_eq!(rest, before.wires(), "no wire of the original moved");
}

// ── Selection ──────────────────────────────────────────────────────────────────────────────────────────────────────

/// Pass criterion: a click selects a node alone; Shift or the command key adds the next, and takes it out again; a box
/// replaces the selection by what it touches and, begun with Shift, adds it.
#[test]
fn selection_by_click_shift_and_box() {
    for held in [Modifiers::SHIFT, Modifiers::COMMAND] {
        let mut rig = Rig::new();
        let check = |rig: &Rig, want: &[NodeId]| {
            assert_eq!(rig.selection(), want.iter().copied().collect());
        };
        rig.click(rig.title(PALETTE));
        check(&rig, &[PALETTE]);
        rig.click_with(rig.title(FADE), held);
        check(&rig, &[PALETTE, FADE]);
        rejects("the click alone", || check(&rig, &[FADE]));
        rig.click_with(rig.title(PALETTE), held);
        check(&rig, &[FADE]);
        // A box over the first column, from empty canvas.
        let r = rig.drawn(OUTCOME).rect.union(rig.drawn(FATE).rect);
        let (a, b) = (r.min - Vec2::splat(6.0), r.max + Vec2::splat(6.0));
        let box_with = |rig: &mut Rig, modifiers| {
            let button = |pos, pressed| Event::PointerButton {
                pos,
                button: eframe::egui::PointerButton::Primary,
                pressed,
                modifiers,
            };
            for e in [
                Event::PointerMoved(a),
                button(a, true),
                Event::PointerMoved(r.center()),
                Event::PointerMoved(b),
                button(b, false),
            ] {
                let _ = rig.frame(vec![e]);
            }
            rig.idle(1);
        };
        box_with(&mut rig, held);
        check(&rig, &[FADE, OUTCOME, FATE]);
        box_with(&mut rig, Modifiers::NONE);
        check(&rig, &[OUTCOME, FATE]);
        rejects("the box that added", || check(&rig, &[FADE, OUTCOME, FATE]));
        rig.command(Key::A);
        let g = rig.graph();
        assert_eq!(rig.selection(), g.nodes().map(|n| n.id).collect());
        assert_eq!(g, gui::mock::stain::default_graph(), "selecting is no edit");
    }
}

// ── Moving ─────────────────────────────────────────────────────────────────────────────────────────────────────────

/// Pass criterion: a drag of two nodes writes both places once, where it is let go; one undo takes both back; the
/// shader text is the same.
#[test]
fn a_drag_is_one_edit_of_the_places() {
    let mut rig = Rig::new();
    let before = rig.graph();
    rig.click(rig.title(PALETTE));
    rig.click_with(rig.title(FADE), Modifiers::SHIFT);
    let (from, by) = (rig.title(PALETTE), vec2(48.0, 32.0));
    rig.hold(from, from + by);
    assert_eq!(rig.graph(), before, "no edit while it is held");
    rig.release(from + by);
    let after = rig.graph();
    let check = |g: &StainGraph| {
        let (was, now) = (places(&before), places(g));
        for id in [PALETTE, FADE] {
            let d = now[&id] - was[&id];
            assert!((d - by).abs().max_elem() <= WHOLE, "it moved by {d:?}");
        }
        assert_eq!(now[&OUTCOME], was[&OUTCOME], "the rest stay");
    };
    check(&after);
    rejects("the graph before", || check(&before));
    check_same_code(&before, &after);
    rejects("a graph that computes another thing", || {
        check_same_code(&before, &another(&before))
    });
    rig.undoes_to(&before, &after);
    assert_eq!(
        rig.app.stain.canvas.positions,
        places(&after),
        "drawn there"
    );
}

// ── Copy, paste, duplicate, delete ─────────────────────────────────────────────────────────────────────────────────

/// Pass criterion: a source and the two maps, one ours and one the user's own code, copied and pasted at the pointer,
/// are the same nodes wired the same among themselves; one undo removes them; OUT is not copied.
#[test]
fn copy_and_paste_carry_the_nodes_and_the_wires_among_them() {
    let mut rig = Rig::new();
    let before = rig.graph();
    let ids = [OUTCOME, FATE, PALETTE, FADE];
    assert!(matches!(
        before.node(FADE).expect("fade").occupant,
        Occupant::Custom(_)
    ));
    assert!(matches!(
        before.node(PALETTE).expect("palette").occupant,
        Occupant::Named(_)
    ));
    rig.click(rig.title(OUT));
    for id in ids {
        rig.click_with(rig.title(id), Modifiers::SHIFT);
    }
    let text = rig.copy().expect("the clipboard is given the copy");
    assert_eq!(rig.graph(), before, "a copy is no edit");
    let at = empty_point(&rig);
    rig.paste(&text, at);
    let after = rig.graph();
    let place = rig.on_canvas(at);
    check_copied(&before, &after, &ids, place);
    rejects("a copy of fewer nodes", || {
        check_copied(&before, &after, &[OUTCOME, PALETTE], place)
    });
    rejects("a copy elsewhere", || {
        check_copied(&before, &after, &ids, place + vec2(5.0, 0.0))
    });
    let new: BTreeSet<_> = made(&before, &after).into_iter().collect();
    assert_eq!(rig.selection(), new, "what was pasted is selected");
    check_same_code(&before, &after);
    rig.undoes_to(&before, &after);
    // Text that is no copy pastes what was copied last.
    rig.undo();
    rig.paste("some words", at);
    check_copied(&before, &rig.graph(), &ids, place);
}

/// Pass criterion: Ctrl+D puts the copy 40 right of and below what it copies and leaves the clipboard alone.
#[test]
fn duplicate_stands_beside_what_it_copies() {
    let mut rig = Rig::new();
    let before = rig.graph();
    rig.click(rig.title(PALETTE));
    rig.click_with(rig.title(FADE), Modifiers::SHIFT);
    rig.command(Key::D);
    let after = rig.graph();
    let at = places(&before)[&PALETTE].min(places(&before)[&FADE]);
    let beside = at + Vec2::splat(BESIDE);
    check_copied(&before, &after, &[PALETTE, FADE], beside);
    rejects("a copy in the same place", || {
        check_copied(&before, &after, &[PALETTE, FADE], at)
    });
    assert_eq!(rig.app.stain.canvas.copied, None, "nothing was copied");
    rig.undoes_to(&before, &after);
}

/// Pass criterion: a node's code that came off the clipboard from elsewhere waits to be allowed, as a stain file's does.
/// The control is the user's own copy, which does not wait.
#[test]
fn pasted_code_from_elsewhere_waits() {
    let theirs = format!("{LATE_FADE}\nfn theirs() -> f32 {{ return 0.271828; }}\n");
    let mut g = StainGraph::new();
    g.add(NodeKind::Map, Occupant::Custom(theirs))
        .expect("a map");
    let ids = g.nodes().map(|n| n.id).collect();
    let text = to_text(&g.clip(&ids, &BTreeSet::new()).expect("a clip")).expect("text");
    let mut rig = Rig::new();
    let before = rig.graph();
    let at = empty_point(&rig);
    rig.paste(&text, at);
    let after = rig.graph();
    let new = made(&before, &after);
    assert_eq!(new.len(), 1, "it is pasted");
    let check = |g: &StainGraph, id: NodeId| assert!(outside::waiting(g).contains(&id));
    check(&after, new[0]);
    rejects("the user's own node", || {
        let mut rig = Rig::new();
        rig.click(rig.title(FADE));
        let text = rig.copy().expect("a copy");
        let at = empty_point(&rig);
        rig.paste(&text, at);
        let after = rig.graph();
        check(&after, made(&before, &after)[0]);
    });
    // An older copy of a node the stain has holds its code back no more than the node.
    let own: BTreeSet<_> = [FADE].into();
    let old = to_text(&before.clip(&own, &BTreeSet::new()).expect("a clip")).expect("text");
    rig.app.stain.canvas.copied = None;
    rig.paste(&old, at);
    let twice = rig.graph();
    assert_eq!(made(&after, &twice).len(), 1, "it is pasted");
    assert!(
        !outside::waiting(&twice).contains(&FADE),
        "the user's own runs"
    );
    // Not text of ours: nothing.
    assert!(from_text("{}").is_none() && from_text("words").is_none());
}

/// Pass criterion: Delete takes the selected nodes, their wires and the selected comments in one edit and leaves the
/// rest.
#[test]
fn delete_takes_nodes_and_comments_together() {
    let mut rig = Rig::new();
    rig.click(rig.title(PALETTE));
    rig.key(Key::C);
    rig.key(Key::Escape);
    let before = rig.graph();
    assert_eq!(before.layout().comments.len(), 1);
    rig.click_with(rig.title(FADE), Modifiers::SHIFT);
    assert_eq!(rig.app.stain.canvas.selected(), 2);
    rig.key(Key::Delete);
    let after = rig.graph();
    let check = |g: &StainGraph| {
        assert!(g.node(FADE).is_none() && g.layout().comments.is_empty());
        assert!(g.node(PALETTE).is_some(), "a comment's nodes stay");
    };
    check(&after);
    rejects("the graph before", || check(&before));
    rig.undoes_to(&before, &after);
}

// ── Reroutes ───────────────────────────────────────────────────────────────────────────────────────────────────────

/// Pass criterion: a double-click on a wire puts a reroute under the pointer, the wire through it; the shader text is
/// the same to the byte, and differs for a stain that computes another thing; one undo takes it out.
#[test]
fn a_double_click_on_a_wire_adds_a_reroute() {
    for (from, to, port) in [
        (PALETTE, COMBINER, 0),
        (FADE, COMBINER, 1),
        (FATE, FADE, 0),
        (COMBINER, OUT, 0),
    ] {
        let mut rig = Rig::new();
        let before = rig.graph();
        let at = rig.wire_middle(from, to, port);
        rig.double_click(at);
        let after = rig.graph();
        let new = made(&before, &after);
        assert_eq!(new.len(), 1, "one node");
        let dot = after.node(new[0]).expect("the reroute");
        assert_eq!(dot.kind, NodeKind::Reroute);
        let middle = rig.on_screen(places(&after)[&dot.id] + REROUTE / 2.0);
        assert!((middle - at).abs().max_elem() <= WHOLE, "{middle:?} {at:?}");
        let check = |g: &StainGraph| {
            assert_eq!(g.feeder(to, port), Some(dot.id));
            assert_eq!(g.feeder(dot.id, 0), Some(from));
        };
        check(&after);
        rejects("the graph before", || check(&before));
        check_same_code(&before, &after);
        assert_eq!(after.problems(), before.problems(), "it is no problem");
        rejects("a stain that computes another thing", || {
            check_same_code(&after, &another(&after))
        });
        rig.undoes_to(&before, &after);
    }
}

// ── Collapse ───────────────────────────────────────────────────────────────────────────────────────────────────────

/// Pass criterion: a click on a node's triangle leaves its title, its out-port and its wired in-ports drawn, the wire
/// still meeting its port; a port not wired cannot be hit; the shader text is the same; another click puts it back.
#[test]
fn a_node_collapses_to_its_wired_ports() {
    let mut rig = Rig::new();
    let opening = rig.graph();
    // The fade's wire is taken off, so its in-port has nothing to show.
    let edit = StainEdit::Unwire { to: FADE, port: 0 };
    rig.app
        .set_field(apply(&opening, &edit).expect("the wire comes off"));
    rig.idle(2);
    let before = rig.graph();
    let tall = |rig: &Rig, id| rig.drawn(id).rect.height() / rig.zoom();
    let (open_fade, open_palette) = (tall(&rig, FADE), tall(&rig, PALETTE));
    for id in [FADE, PALETTE] {
        let r = rig.drawn(id).rect;
        rig.click(pos2(r.min.x + 13.0, r.min.y + TITLE_H / 2.0));
    }
    let after = rig.graph();
    let check = |g: &StainGraph| assert_eq!(g.layout().collapsed, [FADE, PALETTE].into());
    check(&after);
    rejects("the graph before", || check(&before));
    let row = canvas::ROW_H;
    let glyph = canvas::GLYPH_H;
    assert_eq!(tall(&rig, FADE), open_fade - glyph - row, "no in-port row");
    assert_eq!(tall(&rig, PALETTE), open_palette - glyph, "its wired row");
    let nodes = rig.app.stain.canvas.drawn(&after, rig.canvas.min);
    let hit = |id| {
        let at = rig.in_port(id, 0);
        Canvas::port_at(&nodes, at, rig.zoom()) == Some(PortAt::In(id, 0))
    };
    assert!(hit(PALETTE) && !hit(FADE), "an unwired port is not there");
    check_same_code(&before, &after);
    // The two clicks are two edits.
    rig.undo();
    let one = rig.graph();
    rig.redo();
    rig.undoes_to(&one, &after);
    let r = rig.drawn(FADE).rect;
    rig.click(pos2(r.min.x + 13.0, r.min.y + TITLE_H / 2.0));
    assert_eq!(rig.graph().layout().collapsed, [PALETTE].into());
}

/// Pass criterion: every node's title starts beside its triangle, 17 in from the node's edge to within a point, however
/// short the title. The control is where a centred title would start.
#[test]
fn a_title_starts_beside_the_triangle() {
    let mut rig = Rig::new();
    let px = gui::capture::PIXELS_PER_POINT;
    let drawn: Vec<(String, Rect)> = rig
        .names()
        .into_iter()
        .filter(|n| n.name.contains(" · "))
        .filter_map(|n| {
            let [x0, y0, x1, y1] = n.rect?.map(|v| v as f32 / px);
            Some((n.name, Rect::from_min_max(pos2(x0, y0), pos2(x1, y1))))
        })
        .collect();
    let check = |inset: &dyn Fn(f32, f32) -> f32| {
        for id in [OUTCOME, FATE, PALETTE, FADE, COMBINER, OUT] {
            let bar = rig.drawn(id).title(rig.zoom());
            let titles: Vec<_> = drawn
                .iter()
                .filter(|(_, r)| bar.contains(r.center()))
                .collect();
            let [(name, r)] = titles[..] else {
                panic!("node {} has one title: {titles:?}", id.0);
            };
            let from = r.min.x - bar.min.x;
            let want = inset(bar.width(), r.width());
            assert!((from - want).abs() <= 1.0, "{name:?} at {from}, not {want}");
        }
    };
    check(&|_, _| canvas::TITLE_X * rig.zoom());
    rejects("a title centred", || {
        check(&|bar, title| (bar - title) / 2.0)
    });
}

// ── Comments ───────────────────────────────────────────────────────────────────────────────────────────────────────

/// The comments of the graph on `rig`.
fn comments(rig: &Rig) -> Vec<Comment> {
    rig.graph().layout().comments.clone()
}

/// The middle of comment `c`'s title bar on the screen, right of its text.
fn bar(rig: &Rig, c: &Comment) -> Pos2 {
    let r = frame_of(c);
    rig.on_screen(pos2(r.max.x - 20.0, r.min.y + COMMENT_TITLE_H / 2.0))
}

/// Pass criterion: C puts a comment round the selection, 20 out at its sides and bottom and 44 above it, titled
/// "Comment", grey, selected and its title being typed; Enter keeps what is typed as an edit of its own, Esc does not.
#[test]
fn c_frames_the_selection_and_types_its_title() {
    let mut rig = Rig::new();
    let before = rig.graph();
    rig.click(rig.title(PALETTE));
    rig.click_with(rig.title(FADE), Modifiers::SHIFT);
    let on_canvas = |rig: &Rig, id| {
        let r = rig.drawn(id).rect;
        Rect::from_min_max(rig.on_canvas(r.min), rig.on_canvas(r.max))
    };
    let of = on_canvas(&rig, PALETTE).union(on_canvas(&rig, FADE));
    rig.key(Key::C);
    let made = rig.graph();
    let check = |g: &StainGraph| {
        let c = &g.layout().comments[0];
        let r = frame_of(c);
        let off =
            (r.min - (of.min - vec2(20.0, 44.0))).abs() + (r.max - of.max - vec2(20.0, 20.0)).abs();
        assert!(off.max_elem() <= 2.0 * WHOLE, "{r:?} round {of:?}");
        assert_eq!((c.title.as_str(), c.colour), ("Comment", [0x5a; 3]));
    };
    check(&made);
    rejects("no comment", || check(&before));
    let id = comments(&rig)[0].id;
    assert_eq!(rig.app.stain.canvas.framed, [id].into());
    assert!(rig.selection().is_empty(), "the comment alone is selected");
    // The keys go to the title: a tool's letter is typed.
    let write = |rig: &mut Rig, text: &str| {
        assert!(rig.app.stain.canvas.renaming.is_some(), "being typed");
        // The whole title is selected, so what is typed replaces it.
        rig.type_text(text);
    };
    write(&mut rig, "ch and h");
    rig.key(Key::C);
    assert_eq!(comments(&rig).len(), 1, "C typed is no tool");
    rig.key(Key::Enter);
    let titled = rig.graph();
    assert_eq!(titled.layout().comments[0].title, "ch and h");
    assert_eq!(rig.app.stain.canvas.renaming, None, "Enter ends it");
    rig.undoes_to(&made, &titled);
    // Its bar double-clicked is typed again; Esc leaves it as it was.
    let at = bar(&rig, &comments(&rig)[0]);
    rig.double_click(at);
    write(&mut rig, "dropped");
    rig.key(Key::Escape);
    assert_eq!(rig.graph(), titled, "Esc keeps the title");
    assert_eq!(rig.app.stain.canvas.renaming, None, "Esc ends it");
    // A click away keeps it.
    rig.double_click(at);
    write(&mut rig, "kept");
    let away = empty_point(&rig);
    rig.click(away);
    assert_eq!(comments(&rig)[0].title, "kept");
    check_same_code(&before, &rig.graph());
}

/// Pass criterion: a comment dragged by its title takes the nodes whose corner is in it and no other; its corner sizes
/// it, down to 120 by 60; each is one edit. The control is a node outside it.
#[test]
fn a_comment_carries_what_is_in_it_and_is_sized_by_its_corner() {
    let mut rig = Rig::new();
    rig.click(rig.title(PALETTE));
    rig.key(Key::C);
    rig.key(Key::Escape);
    let before = rig.graph();
    let c = comments(&rig)[0].clone();
    let (from, by) = (bar(&rig, &c), vec2(-24.0, -16.0));
    rig.hold(from, from + by);
    rig.release(from + by);
    let after = rig.graph();
    let moved = |id: NodeId| {
        let d = places(&after)[&id] - places(&before)[&id];
        assert!((d - by).abs().max_elem() <= WHOLE, "node {} by {d:?}", id.0);
    };
    moved(PALETTE);
    rejects("a node outside it", || moved(FADE));
    let now = &after.layout().comments[0];
    let d = frame_of(now).min - frame_of(&c).min;
    assert!((d - by).abs().max_elem() <= WHOLE, "the comment by {d:?}");
    rig.undoes_to(&before, &after);
    let size = |rig: &Rig| frame_of(&comments(rig)[0]).size();
    let was = size(&rig);
    let corner = rig.on_screen(frame_of(&comments(&rig)[0]).max) - Vec2::splat(4.0);
    let nodes = rig.app.stain.canvas.drawn(&after, rig.canvas.min);
    assert_eq!(
        Canvas::hit(&nodes, corner),
        None,
        "no node covers the corner"
    );
    rig.hold(corner, corner + by);
    rig.release(corner + by);
    let sized = rig.graph();
    let grown = size(&rig) - was;
    assert!((grown - by).abs().max_elem() <= WHOLE, "by {grown:?}");
    assert_eq!(places(&sized), places(&after), "no node moves with it");
    rig.undoes_to(&after, &sized);
    let corner = rig.on_screen(frame_of(&comments(&rig)[0]).max) - Vec2::splat(4.0);
    rig.hold(corner, corner - vec2(900.0, 900.0));
    rig.release(corner - vec2(900.0, 900.0));
    assert_eq!(size(&rig), COMMENT_MIN);
}

/// Pass criterion: a comment dragged by its title takes a comment wholly inside it, and the nodes in that one, as far as
/// itself. The control is a comment outside it.
#[test]
fn a_comment_carries_the_comments_inside_it() {
    let mut rig = Rig::new();
    let at = empty_point(&rig);
    rig.right_click(at);
    rig.type_text("comment");
    rig.click_named("Comment");
    rig.key(Key::Escape);
    rig.click(rig.title(PALETTE));
    for _ in 0..2 {
        // The second goes round the first, which is selected.
        rig.key(Key::C);
        rig.key(Key::Escape);
    }
    let before = rig.graph();
    let [apart, inner, outer] = &before.layout().comments[..] else {
        panic!("three comments");
    };
    assert!(frame_of(outer).contains_rect(frame_of(inner)));
    assert!(!frame_of(outer).contains_rect(frame_of(apart)));
    // Down, so the outer title, above the inner one, is on the canvas.
    rig.app.stain.canvas.view.pan.y += 60.0;
    rig.idle(1);
    let (from, by) = (bar(&rig, outer), vec2(-24.0, 16.0));
    rig.hold(from, from + by);
    rig.release(from + by);
    let after = rig.graph();
    let moved = |c: &Comment| {
        let now = after.layout().comment(c.id).expect("it stays");
        let d = frame_of(now).min - frame_of(c).min;
        assert!((d - by).abs().max_elem() <= WHOLE, "it moved by {d:?}");
    };
    moved(outer);
    moved(inner);
    rejects("a comment outside it", || moved(apart));
    let d = places(&after)[&PALETTE] - places(&before)[&PALETTE];
    assert!((d - by).abs().max_elem() <= WHOLE, "the node by {d:?}");
    rig.undoes_to(&before, &after);
}

/// Pass criterion: a title ended by the press that starts a drag is one step and the drag another: one undo takes back
/// the drag and keeps the title. The control sends the two under one key, as a held button's edits are.
#[test]
fn a_title_and_the_drag_that_ends_it_are_two_steps() {
    let mut rig = Rig::new();
    rig.click(rig.title(PALETTE));
    rig.key(Key::C);
    let framed = rig.graph();
    rig.type_text("kept");
    let (from, by) = (rig.title(FADE), vec2(30.0, 20.0));
    rig.hold(from, from + by);
    rig.release(from + by);
    let dragged = rig.graph();
    let place = |g: &StainGraph| places(g)[&FADE];
    assert_ne!(place(&dragged), place(&framed), "the node moved");
    let check = |rig: &mut Rig| {
        rig.undo();
        let g = rig.graph();
        assert_eq!(g.layout().comments[0].title, "kept");
        assert_eq!(place(&g), place(&framed), "the drag is undone");
    };
    check(&mut rig);
    let titled = rig.graph();
    rig.undo();
    assert_eq!(rig.graph(), framed, "the next undo takes the title");
    rejects("both under one key", || {
        for g in [&titled, &dragged] {
            let edit = engine::contract::set_field::SetField {
                edit: engine::contract::set_field::Edit::Render(
                    engine::contract::set_field::RenderField::StainGraph(g.clone()),
                ),
                no_history: false,
            };
            let key = engine::contract::set_field::HistoryKey(u64::MAX);
            rig.app.side().engine().set_field_under(edit, key);
        }
        rig.idle(2);
        assert_eq!(rig.graph(), dragged);
        check(&mut rig);
    });
}

/// Pass criterion: the comment menu's colours and Delete, the node menu's Collapse, Duplicate and Delete and the wire
/// menu's reroute each make the edit its row names, and undo takes it back.
#[test]
fn the_context_menus_edit_what_they_are_opened_on() {
    let mut rig = Rig::new();
    rig.click(rig.title(PALETTE));
    rig.key(Key::C);
    rig.key(Key::Escape);
    let g = rig.graph();
    let at = bar(&rig, &g.layout().comments[0]);
    let pick = |rig: &mut Rig, at: Pos2, row: &str| {
        rig.undo_all_to(&g);
        rig.right_click(at);
        assert!(rig.app.stain.canvas.menu.is_some(), "a menu opens");
        rig.click_named(row);
        assert!(rig.app.stain.canvas.menu.is_none(), "a pick closes it");
        let after = rig.graph();
        rig.undoes_to(&g, &after);
        after
    };
    let (name, blue) = COMMENT_COLOURS[1];
    assert_eq!(pick(&mut rig, at, name).layout().comments[0].colour, blue);
    let gone = pick(&mut rig, at, "Delete comment");
    assert!(gone.layout().comments.is_empty() && gone.node(PALETTE).is_some());
    let title = rig.title(FADE);
    let shut = pick(&mut rig, title, "Collapse");
    assert_eq!(shut.layout().collapsed, [FADE].into());
    let two = pick(&mut rig, title, "Duplicate");
    assert_eq!(made(&g, &two).len(), 1);
    assert!(pick(&mut rig, title, "Delete").node(FADE).is_none());
    let apart = pick(&mut rig, title, "Disconnect");
    assert!(apart.wires().iter().all(|w| w.to != FADE && w.from != FADE));
    let on = rig.wire_middle(COMBINER, OUT, 0);
    let bent = pick(&mut rig, on, "Add a reroute here");
    assert_eq!(
        bent.node(made(&g, &bent)[0]).expect("made").kind,
        NodeKind::Reroute
    );
    // OUT is neither copied nor deleted.
    rig.undo_all_to(&g);
    rig.right_click(rig.title(OUT));
    assert!(rig.shows("Collapse") && !rig.shows("Delete") && !rig.shows("Duplicate"));
}

/// Pass criterion: the add menu's Comment row frames the selection, or where nothing is selected an area of 300 by 180
/// about the point the menu was opened at; its Paste row is there only once something is copied
/// and puts it at that point; the wire menu's Delete takes that wire out and no other. One undo takes back each.
#[test]
fn the_add_and_wire_menus_make_what_their_rows_say() {
    let mut rig = Rig::new();
    let g = rig.graph();
    let at = empty_point(&rig);
    let place = rig.on_canvas(at);
    rig.right_click(at);
    assert!(rig.shows("Comment") && !rig.shows("Paste"), "none copied");
    // The row is below the list's fold until it is searched for.
    rig.type_text("comment");
    rig.click_named("Comment");
    let framed = rig.graph();
    let check = |g: &StainGraph| {
        let r = frame_of(&g.layout().comments[0]);
        assert_eq!(r.size(), vec2(300.0, 180.0));
        let off = (r.center() - place).abs().max_elem();
        assert!(off <= WHOLE, "{r:?} about {place:?}");
    };
    check(&framed);
    rejects("the graph before", || check(&g));
    rig.key(Key::Escape);
    rig.undoes_to(&g, &framed);
    rig.undo();

    rig.click(rig.title(FADE));
    let _ = rig.copy().expect("a copy");
    rig.click(at);
    rig.right_click(at);
    rig.type_text("paste");
    rig.click_named("Paste");
    let pasted = rig.graph();
    check_copied(&g, &pasted, &[FADE], place);
    rejects("a paste elsewhere", || {
        check_copied(&g, &pasted, &[FADE], place + vec2(5.0, 0.0))
    });
    rig.undoes_to(&g, &pasted);
    rig.undo();

    let on = rig.wire_middle(FATE, FADE, 0);
    rig.right_click(on);
    rig.click_named("Delete wire");
    let cut = rig.graph();
    let check = |after: &StainGraph| {
        let mut want = g.wires();
        want.retain(|w| (w.from, w.to) != (FATE, FADE));
        assert_eq!(after.wires(), want);
        assert_eq!(after.nodes().count(), g.nodes().count(), "no node goes");
    };
    check(&cut);
    rejects("the wire still there", || check(&g));
    rig.undoes_to(&g, &cut);
}

/// Pass criterion: the inspector of two nodes says how many and its buttons make the edit each names, the same as the
/// key does. The control is one node selected, whose inspector has none of them.
#[test]
fn the_inspector_of_several_edits_them_together() {
    let mut rig = Rig::new();
    let g = rig.graph();
    let two = |rig: &mut Rig| {
        rig.undo_all_to(&g);
        rig.click(rig.title(PALETTE));
        rig.click_with(rig.title(FADE), Modifiers::SHIFT);
    };
    two(&mut rig);
    let check = |rig: &mut Rig| assert!(rig.shows("2 selected") && rig.shows("Comment"));
    check(&mut rig);
    let mut one = Rig::new();
    one.click(one.title(PALETTE));
    rejects("one node", || check(&mut one));
    let by = |rig: &mut Rig, button: &str| {
        two(rig);
        rig.click_named(button);
        rig.graph()
    };
    let by_key = |rig: &mut Rig, key: Key, modifiers: Modifiers| {
        two(rig);
        rig.key_with(key, modifiers);
        rig.graph()
    };
    let deleted = by(&mut rig, "Delete");
    assert!(deleted.node(PALETTE).is_none() && deleted.node(FADE).is_none());
    assert_eq!(by_key(&mut rig, Key::Delete, Modifiers::NONE), deleted);
    let doubled = by(&mut rig, "Duplicate");
    assert_eq!(made(&g, &doubled).len(), 2);
    assert_eq!(by_key(&mut rig, Key::D, Modifiers::COMMAND), doubled);
    let framed = by(&mut rig, "Comment");
    assert_eq!(framed.layout().comments.len(), 1);
    rig.key(Key::Escape);
    assert_eq!(by_key(&mut rig, Key::C, Modifiers::NONE), framed);
}

/// Pass criterion: two nodes copied in one stain are pasted into the next stain loaded, with their occupants, settings
/// and wires, the stain loaded otherwise as it was. The control is the stain loaded with nothing pasted.
#[test]
fn a_copy_is_pasted_into_another_stain() {
    let mut rig = Rig::new();
    let from = rig.graph();
    rig.click(rig.title(FATE));
    rig.click_with(rig.title(FADE), Modifiers::SHIFT);
    let text = rig.copy().expect("a copy");
    rig.click_named("Who escapes");
    let to = rig.graph();
    assert_ne!(to, from, "another stain is loaded");
    let at = empty_point(&rig);
    rig.paste(&text, at);
    let after = rig.graph();
    let check = |after: &StainGraph| {
        let new = made(&to, after);
        assert_eq!(new.len(), 2, "both nodes");
        for (was, now) in [FATE, FADE].iter().zip(&new) {
            let (a, b) = (
                from.node(*was).expect("old"),
                after.node(*now).expect("new"),
            );
            assert_eq!(
                (a.kind, &a.occupant, &a.params),
                (b.kind, &b.occupant, &b.params)
            );
        }
        assert_eq!(after.feeder(new[1], 0), Some(new[0]), "the wire between");
        assert_eq!(after.wires().len(), to.wires().len() + 1);
    };
    check(&after);
    rejects("the stain before the paste", || check(&to));
    assert!(
        outside::waiting(&after).is_empty(),
        "the user's own code runs"
    );
    rig.undoes_to(&to, &after);
}

impl Rig {
    /// `key` pressed and let go with `modifiers` held.
    fn key_with(&mut self, key: Key, modifiers: Modifiers) {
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

    /// Undoes until the graph is `g`.
    fn undo_all_to(&mut self, g: &StainGraph) {
        for _ in 0..4 {
            if self.graph() == *g {
                return;
            }
            self.undo();
        }
        panic!("the graph is not reached by undo");
    }
}

// ── Saved ──────────────────────────────────────────────────────────────────────────────────────────────────────────

/// Pass criterion: a stain with nodes moved, a reroute, a collapsed node and a comment saves to a file's text and reads
/// back equal, and draws where it was. The control is the same stain with its layout dropped.
#[test]
fn a_laid_out_stain_saves_and_loads_the_same() {
    let mut rig = Rig::new();
    let (from, by) = (rig.title(FADE), vec2(-10.0, 50.0));
    rig.hold(from, from + by);
    rig.release(from + by);
    let at = rig.wire_middle(COMBINER, OUT, 0);
    rig.double_click(at);
    let r = rig.drawn(PALETTE).rect;
    rig.click(pos2(r.min.x + 13.0, r.min.y + TITLE_H / 2.0));
    rig.click(rig.title(PALETTE));
    rig.key(Key::C);
    rig.type_text("one");
    rig.key(Key::Enter);
    let g = rig.graph();
    let l = g.layout();
    assert!(!l.places.is_empty() && !l.collapsed.is_empty() && l.comments.len() == 1);
    let stain = your_stains::Yours {
        name: "laid out".to_owned(),
        graph: g.clone(),
    };
    let text = your_stains::to_text(&stain).expect("a file");
    let read = your_stains::from_text(&text).expect("the stain").graph;
    let check = |read: &StainGraph| {
        assert_eq!(read, &g, "read back equal");
        let mut c = Canvas::default();
        c.place(read);
        assert_eq!(c.positions, rig.app.stain.canvas.positions);
        assert_eq!(c.comments, rig.app.stain.canvas.comments);
    };
    check(&read);
    let mut bare = g.clone();
    bare.set_layout(Default::default()).expect("no layout");
    rejects("a stain saved without its layout", || check(&bare));
    check_same_code(&g, &read);
}

/// Pass criterion: a node made or deleted leaves every other where it is drawn, though none was ever moved: a default
/// place is a slot in a column. The control is the graph edited without its places written out.
#[test]
fn an_edit_moves_no_other_node() {
    let g = gui::mock::stain::default_graph();
    let mut c = Canvas::default();
    c.place(&g);
    let ask = Ask::Delete {
        nodes: [OUTCOME].into(),
        comments: BTreeSet::new(),
    };
    let edit = resolve(ask, &g, &mut c).expect("an edit");
    let engine::contract::set_field::Edit::Render(
        engine::contract::set_field::RenderField::StainGraph(next),
    ) = edit.edit
    else {
        unreachable!("a stain edit writes the graph");
    };
    let check = |next: &StainGraph| {
        let (was, now) = (places(&g), places(next));
        assert!(now.iter().all(|(id, at)| was[id] == *at), "{now:?}");
    };
    check(&next);
    let bare = apply(&g, &StainEdit::Delete { node: OUTCOME }).expect("deleted");
    let engine::contract::set_field::Edit::Render(
        engine::contract::set_field::RenderField::StainGraph(bare),
    ) = bare.edit
    else {
        unreachable!("a stain edit writes the graph");
    };
    rejects("places left to their defaults", || check(&bare));
}

/// Pass criterion: each screenshot step makes the edit it is named for. The control is the graph before it.
#[test]
fn the_screenshot_steps_edit_the_stain() {
    use gui::capture::{structure, Step, PIXELS_PER_POINT};
    let mut rig = Rig::new();
    let layout = gui::layout::Layout::new(rig.h.screen(), PIXELS_PER_POINT);
    let mut play = |step: Step| {
        let before = rig.graph();
        for events in structure(&before, &layout, &step) {
            let _ = rig.frame(events);
        }
        rig.idle(2);
        (before, rig.graph())
    };
    let _ = play(Step::SelectMaps);
    let check = |g: &StainGraph| assert_eq!(g.layout().comments[0].title, "What it becomes");
    let (before, after) = play(Step::Comment);
    check(&after);
    rejects("the graph before the comment", || check(&before));
    let check = |g: &StainGraph| assert!(g.nodes().any(|n| n.kind == NodeKind::Reroute));
    let (before, after) = play(Step::Reroute);
    check(&after);
    rejects("the graph before the reroute", || check(&before));
    let check = |g: &StainGraph| assert_eq!(g.layout().collapsed, [COMBINER].into());
    let (before, after) = play(Step::Collapse);
    check(&after);
    rejects("the graph before the collapse", || check(&before));
    let _ = play(Step::SelectMaps);
    let (before, after) = play(Step::CopyPaste);
    assert_eq!(made(&before, &after).len(), 2, "both maps are pasted");
    let _ = play(Step::NodeMenu);
    assert!(rig.app.stain.canvas.menu.is_some(), "the menu is open");
}
