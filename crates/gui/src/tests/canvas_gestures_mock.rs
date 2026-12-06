//! `canvas_gestures_mock` (REQ-GUI-131; render_gui_spec Part II §7): scripted pointer events for each gesture of the
//! Stain canvas produce the stated selection or position change — click-select, click on empty canvas deselecting,
//! marquee multi-select, dragging a node with its wires following and a selection moving together, space-drag and
//! middle-drag panning, scroll zooming about the pointer — first on the canvas's machine, then through the app on the
//! mock with egui's events. Each check also runs on an input it must reject (R-176, through `rejects`).

use std::collections::BTreeSet;

use eframe::egui::{
    self, pos2, vec2, Event, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, Rect,
};
use engine::contract::render_state::{NodeId, StainGraph};
use engine::contract::view_ui::Mode;

use super::support::{frame_texts, headless, mock_app, rejects};
use crate::app::App;
use crate::headless::Headless;
use crate::layout::Layout;
use crate::mock::stain::{default_graph, COMBINER, OUT};
use crate::side::MockSide;
use crate::stain::canvas::{
    Button, Canvas, Drawn, DRAG_THRESHOLD, LINE_POINTS, TITLE_H, ZOOM_MAX, ZOOM_MIN, ZOOM_PER_POINT,
};
use crate::stain::Regions;

/// The mock's nodes: its two sources, its colour and its brightness.
const OUTCOME: NodeId = NodeId(2);
const FATE: NodeId = NodeId(3);
const PALETTE: NodeId = NodeId(4);
const FADE: NodeId = NodeId(5);

/// Where the test's canvas starts on screen.
const ORIGIN: Pos2 = pos2(100.0, 50.0);

/// The canvas on the mock's graph, every node at its default place.
fn rig() -> (Canvas, StainGraph) {
    let g = default_graph();
    let mut c = Canvas::default();
    c.place(&g);
    (c, g)
}

fn drawn(c: &Canvas, g: &StainGraph) -> Vec<Drawn> {
    c.drawn(g, ORIGIN)
}

fn rect_of(c: &Canvas, g: &StainGraph, id: NodeId) -> Rect {
    drawn(c, g)
        .into_iter()
        .find(|d| d.id == id)
        .expect("the node is drawn")
        .rect
}

/// A point on node `id`'s title bar.
fn title_of(c: &Canvas, g: &StainGraph, id: NodeId) -> Pos2 {
    let r = rect_of(c, g, id);
    pos2(r.min.x + 30.0, r.min.y + TITLE_H / 2.0)
}

/// A point on empty canvas, above every node.
fn empty() -> Pos2 {
    ORIGIN + vec2(10.0, 10.0)
}

/// A primary press at `a`, moves to each of `path`, and a release at the last.
fn drag(c: &mut Canvas, g: &StainGraph, a: Pos2, path: &[Pos2], button: Button, space: bool) {
    let nodes = drawn(c, g);
    c.press(a, button, space, &nodes);
    for p in path {
        c.moved(*p);
    }
    let end = path.last().copied().unwrap_or(a);
    let nodes = drawn(c, g);
    c.release(end, &nodes);
}

fn selection(ids: &[NodeId]) -> BTreeSet<NodeId> {
    ids.iter().copied().collect()
}

// --- Select and deselect -----------------------------------------------------------------------------------------

fn check_selected(c: &Canvas, want: &[NodeId]) {
    assert_eq!(c.selection, selection(want), "the selection");
}

#[test]
fn canvas_gestures_mock_click_selects_and_empty_deselects() {
    let (mut c, g) = rig();
    let at = title_of(&c, &g, PALETTE);
    drag(&mut c, &g, at, &[], Button::Primary, false);
    check_selected(&c, &[PALETTE]);
    rejects("another node selected", || check_selected(&c, &[OUTCOME]));
    // A click on another node selects it alone.
    let at = title_of(&c, &g, FATE);
    drag(&mut c, &g, at, &[], Button::Primary, false);
    check_selected(&c, &[FATE]);
    // A click on empty canvas deselects.
    drag(&mut c, &g, empty(), &[], Button::Primary, false);
    check_selected(&c, &[]);
    rejects("a selection kept", || check_selected(&c, &[FATE]));
}

/// A click on a node of a selection selects it alone; pressing it keeps the selection, so a drag takes it all.
#[test]
fn canvas_gestures_mock_click_in_a_selection_narrows_it() {
    let (mut c, g) = rig();
    c.selection = selection(&[OUTCOME, PALETTE]);
    let at = title_of(&c, &g, PALETTE);
    let nodes = drawn(&c, &g);
    c.press(at, Button::Primary, false, &nodes);
    check_selected(&c, &[OUTCOME, PALETTE]);
    c.release(at, &nodes);
    check_selected(&c, &[PALETTE]);
    // An unselected node pressed is selected at once.
    let at = title_of(&c, &g, FADE);
    c.press(at, Button::Primary, false, &nodes);
    check_selected(&c, &[FADE]);
    rejects("the old selection kept", || check_selected(&c, &[PALETTE]));
}

// --- Marquee -----------------------------------------------------------------------------------------------------

#[test]
fn canvas_gestures_mock_marquee_selects_what_it_touches() {
    let (mut c, g) = rig();
    let palette = rect_of(&c, &g, PALETTE);
    // From empty canvas left of the colour column, down and right to just inside the palette's top-left corner.
    let from = pos2(palette.min.x - 20.0, palette.min.y - 20.0);
    let to = palette.min + vec2(5.0, 5.0);
    drag(&mut c, &g, from, &[to], Button::Primary, false);
    check_selected(&c, &[PALETTE]);
    rejects("a marquee taking the source beside it", || {
        check_selected(&c, &[OUTCOME, PALETTE])
    });
    // A marquee over the whole first column takes both sources.
    let (a, b) = (rect_of(&c, &g, OUTCOME), rect_of(&c, &g, FATE));
    drag(
        &mut c,
        &g,
        a.min - vec2(10.0, 10.0),
        &[b.max + vec2(10.0, 10.0)],
        Button::Primary,
        false,
    );
    check_selected(&c, &[OUTCOME, FATE]);
    // While dragging, the marquee is drawn; after the release it is gone.
    let nodes = drawn(&c, &g);
    c.press(empty(), Button::Primary, false, &nodes);
    c.moved(empty() + vec2(50.0, 40.0));
    assert_eq!(
        c.marquee,
        Some(Rect::from_two_pos(empty(), empty() + vec2(50.0, 40.0)))
    );
    c.release(empty() + vec2(50.0, 40.0), &nodes);
    assert_eq!(c.marquee, None);
}

/// The marquee's edge: touching a node's edge takes it; stopping a point short does not.
#[test]
fn canvas_gestures_mock_marquee_edge() {
    let (c0, g) = rig();
    let palette = rect_of(&c0, &g, PALETTE);
    let from = pos2(palette.min.x - 30.0, palette.min.y + 10.0);
    let touch = |x: f32| {
        let mut c = c0.clone();
        drag(
            &mut c,
            &g,
            from,
            &[pos2(x, palette.min.y + 20.0)],
            Button::Primary,
            false,
        );
        c.selection
    };
    assert_eq!(touch(palette.min.x), selection(&[PALETTE]));
    assert_eq!(touch(palette.min.x - 1.0), selection(&[]));
    rejects("a marquee short of the edge read as touching", || {
        assert_eq!(touch(palette.min.x - 1.0), selection(&[PALETTE]))
    });
}

// --- Move ----------------------------------------------------------------------------------------------------------

#[test]
fn canvas_gestures_mock_drag_moves_a_node_and_its_wires_follow() {
    let (mut c, g) = rig();
    let before = drawn(&c, &g);
    let at = title_of(&c, &g, PALETTE);
    let path = [at + vec2(10.0, 5.0), at + vec2(40.0, 30.0)];
    drag(&mut c, &g, at, &path, Button::Primary, false);
    let after = drawn(&c, &g);
    let find = |v: &[Drawn], id| v.iter().find(|d| d.id == id).cloned().expect("drawn");
    let moved = |id| find(&after, id).rect.min - find(&before, id).rect.min;
    assert_eq!(moved(PALETTE), vec2(40.0, 30.0));
    assert_eq!(moved(OUTCOME), vec2(0.0, 0.0), "a node not dragged moved");
    // The wires follow: the palette's out-port and in-port move with it, the source's stay.
    let (b, a) = (find(&before, PALETTE), find(&after, PALETTE));
    assert_eq!(a.out_port(1.0) - b.out_port(1.0), vec2(40.0, 30.0));
    assert_eq!(a.in_port(0, 1.0) - b.in_port(0, 1.0), vec2(40.0, 30.0));
    assert_eq!(
        find(&after, OUTCOME).out_port(1.0),
        find(&before, OUTCOME).out_port(1.0)
    );
    check_selected(&c, &[PALETTE]);
    rejects("a node left in place", || {
        assert_eq!(moved(PALETTE), vec2(0.0, 0.0))
    });
}

/// The drag's threshold: a move of at most `DRAG_THRESHOLD` is still a click; past it, a drag.
#[test]
fn canvas_gestures_mock_drag_threshold() {
    let (c0, g) = rig();
    let at = title_of(&c0, &g, PALETTE);
    let start = c0.positions[&PALETTE];
    let moved_by = |dx: f32| {
        let mut c = c0.clone();
        c.selection = selection(&[OUTCOME, PALETTE]);
        drag(
            &mut c,
            &g,
            at,
            &[at + vec2(dx, 0.0)],
            Button::Primary,
            false,
        );
        (c.positions[&PALETTE] - start, c.selection)
    };
    // At the threshold: no move, and the click narrows the selection to the node.
    assert_eq!(
        moved_by(DRAG_THRESHOLD),
        (vec2(0.0, 0.0), selection(&[PALETTE]))
    );
    // Just past it: the whole move, and the selection kept.
    let (moved, kept) = moved_by(DRAG_THRESHOLD + 0.5);
    assert_eq!(moved, vec2(DRAG_THRESHOLD + 0.5, 0.0));
    assert_eq!(kept, selection(&[OUTCOME, PALETTE]));
    rejects("a move at the threshold read as a drag", || {
        assert_eq!(moved_by(DRAG_THRESHOLD).0, vec2(DRAG_THRESHOLD, 0.0))
    });
}

#[test]
fn canvas_gestures_mock_selection_moves_together() {
    let (mut c, g) = rig();
    c.selection = selection(&[OUTCOME, PALETTE]);
    let start = c.positions.clone();
    let at = title_of(&c, &g, OUTCOME);
    drag(
        &mut c,
        &g,
        at,
        &[at + vec2(-12.0, 25.0)],
        Button::Primary,
        false,
    );
    let moved = |id: NodeId| c.positions[&id] - start[&id];
    assert_eq!(moved(OUTCOME), vec2(-12.0, 25.0));
    assert_eq!(moved(PALETTE), vec2(-12.0, 25.0));
    assert_eq!(moved(FATE), vec2(0.0, 0.0));
    assert_eq!(moved(COMBINER), vec2(0.0, 0.0));
    rejects("a selected node left behind", || {
        assert_eq!(moved(PALETTE), vec2(0.0, 0.0))
    });
}

/// At zoom 2 a drag moves a node by half the pointer's move on the canvas, so it stays under the pointer.
#[test]
fn canvas_gestures_mock_drag_at_zoom() {
    let (mut c, g) = rig();
    c.view.zoom = 2.0;
    let start = c.positions[&FADE];
    let at = title_of(&c, &g, FADE);
    drag(
        &mut c,
        &g,
        at,
        &[at + vec2(20.0, -10.0)],
        Button::Primary,
        false,
    );
    assert_eq!(c.positions[&FADE] - start, vec2(10.0, -5.0));
    rejects("a drag unscaled by the zoom", || {
        assert_eq!(c.positions[&FADE] - start, vec2(20.0, -10.0))
    });
}

// --- Pan and zoom --------------------------------------------------------------------------------------------------

#[test]
fn canvas_gestures_mock_middle_and_space_drag_pan() {
    let (c0, g) = rig();
    let at = title_of(&c0, &g, PALETTE);
    let pan = |button: Button, space: bool| {
        let mut c = c0.clone();
        drag(
            &mut c,
            &g,
            at,
            &[at + vec2(15.0, 0.0), at + vec2(30.0, -20.0)],
            button,
            space,
        );
        c
    };
    for c in [
        pan(Button::Middle, false),
        pan(Button::Primary, true),
        pan(Button::Middle, true),
    ] {
        assert_eq!(c.view.pan, vec2(30.0, -20.0));
        assert_eq!(c.positions, c0.positions, "a pan moved a node");
        assert_eq!(c.selection, c0.selection, "a pan selected");
    }
    // The primary button alone drags the node instead.
    let plain = pan(Button::Primary, false);
    assert_eq!(plain.view.pan, vec2(0.0, 0.0));
    rejects("a plain drag read as a pan", || {
        assert_eq!(pan(Button::Primary, false).view.pan, vec2(30.0, -20.0))
    });
}

#[test]
fn canvas_gestures_mock_scroll_zooms_about_the_pointer() {
    let (mut c, g) = rig();
    let p = title_of(&c, &g, PALETTE);
    let canvas_point = |c: &Canvas| (p - ORIGIN - c.view.pan) / c.view.zoom;
    let before = canvas_point(&c);
    c.scroll(ORIGIN, p, 100.0);
    assert!((c.view.zoom - (100.0 * ZOOM_PER_POINT).exp()).abs() < 1e-6);
    assert!(
        (canvas_point(&c) - before).length() < 1e-3,
        "the point under the pointer moved"
    );
    c.scroll(ORIGIN, p, -100.0);
    assert!((c.view.zoom - 1.0).abs() < 1e-6, "zooming back");
    // From a panned view, at another point: that point stays too.
    c.view.pan = vec2(-35.0, 20.0);
    let q = ORIGIN + vec2(300.0, 140.0);
    let under = |c: &Canvas| (q - ORIGIN - c.view.pan) / c.view.zoom;
    let was = under(&c);
    c.scroll(ORIGIN, q, -150.0);
    assert!(
        (under(&c) - was).length() < 1e-3,
        "{:?} from {was:?}",
        under(&c)
    );
    assert!(c.view.pan != vec2(-35.0, 20.0));
    c.scroll(ORIGIN, q, 150.0);
    assert!((c.view.pan - vec2(-35.0, 20.0)).length() < 1e-3);
    // The zoom stays within its bounds.
    c.scroll(ORIGIN, p, 1e6);
    assert_eq!(c.view.zoom, ZOOM_MAX);
    c.scroll(ORIGIN, p, -1e6);
    assert_eq!(c.view.zoom, ZOOM_MIN);
    rejects("a zoom past its bound", || assert_eq!(c.view.zoom, 0.0));
}

/// A press during a gesture is ignored, and the gesture runs on.
#[test]
fn canvas_gestures_mock_a_press_during_a_gesture_is_ignored() {
    let (mut c, g) = rig();
    let nodes = drawn(&c, &g);
    c.press(empty(), Button::Middle, false, &nodes);
    assert!(c.busy());
    c.press(title_of(&c, &g, PALETTE), Button::Primary, false, &nodes);
    c.moved(empty() + vec2(5.0, 5.0));
    c.release(empty() + vec2(5.0, 5.0), &nodes);
    assert_eq!(c.view.pan, vec2(5.0, 5.0));
    check_selected(&c, &[]);
    assert!(!c.busy());
    rejects("the second press taken", || check_selected(&c, &[PALETTE]));
}

/// The focus's scroll: a node out of view is panned into it, the least; one in view stays.
#[test]
fn canvas_gestures_mock_reveal_pans_the_least() {
    let mut c = Canvas::default();
    let within = Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 100.0));
    c.reveal(
        Rect::from_min_size(pos2(120.0, 10.0), vec2(20.0, 20.0)),
        within,
    );
    assert_eq!(c.view.pan, vec2(-40.0, 0.0));
    c.reveal(
        Rect::from_min_size(pos2(-30.0, -5.0), vec2(20.0, 20.0)),
        within,
    );
    assert_eq!(c.view.pan, vec2(-10.0, 5.0));
    let kept = c.view.pan;
    c.reveal(
        Rect::from_min_size(pos2(10.0, 10.0), vec2(20.0, 20.0)),
        within,
    );
    assert_eq!(c.view.pan, kept);
    // Larger than the view: its top-left edge is shown.
    c.reveal(
        Rect::from_min_size(pos2(-10.0, 0.0), vec2(200.0, 20.0)),
        within,
    );
    assert_eq!(c.view.pan, kept + vec2(10.0, 0.0));
    rejects("a node in view moved", || assert_eq!(kept, vec2(0.0, 0.0)));
}

/// A node removed from the graph loses its place and its selection; a new one gets its column's next place.
#[test]
fn canvas_gestures_mock_places_follow_the_graph() {
    use engine::contract::render_state::{NodeKind, Occupant};
    let (mut c, mut g) = rig();
    c.selection = selection(&[FADE]);
    g.remove(FADE).expect("a brightness can go");
    let stale = c.clone();
    c.place(&g);
    assert!(!c.positions.contains_key(&FADE));
    check_selected(&c, &[]);
    let added = g
        .add(NodeKind::Source, Occupant::Field("ftle".into()))
        .expect("a source");
    c.place(&g);
    assert_eq!(
        c.positions[&added],
        crate::stain::canvas::default_position(NodeKind::Source, 2)
    );
    assert!(c.positions.contains_key(&OUT));
    rejects("a removed node's place kept", || {
        assert!(!stale.positions.contains_key(&FADE))
    });
}

// --- Through the app, with egui's events -----------------------------------------------------------------------------

/// The mock app on the Stain page, one frame drawn.
fn stain_app() -> (App<MockSide>, Headless) {
    let mut app = mock_app();
    app.view.mode = Mode::Stain;
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    (app, h)
}

fn canvas_rect(h: &Headless) -> Rect {
    let ppp = h.pixels_per_point();
    Regions::new(&Layout::new(h.screen(), ppp), ppp, false).canvas
}

fn app_title(app: &App<MockSide>, h: &Headless, id: NodeId) -> Pos2 {
    let g = &app.snapshot().render.stain_graph;
    let r = app
        .stain
        .canvas
        .drawn(g, canvas_rect(h).min)
        .into_iter()
        .find(|d| d.id == id)
        .expect("drawn")
        .rect;
    pos2(r.min.x + 30.0, r.min.y + TITLE_H / 2.0)
}

fn button(pos: Pos2, button: PointerButton, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

/// Drags with `which` from `a` to `b`, a frame per event.
fn app_drag(app: &mut App<MockSide>, h: &mut Headless, a: Pos2, b: Pos2, which: PointerButton) {
    for events in [
        vec![Event::PointerMoved(a)],
        vec![button(a, which, true)],
        vec![Event::PointerMoved(a + (b - a) / 2.0)],
        vec![Event::PointerMoved(b)],
        vec![button(b, which, false)],
        vec![],
    ] {
        let _ = h.frame(app, events);
    }
}

#[test]
fn canvas_gestures_mock_through_the_app() {
    let (mut app, mut h) = stain_app();
    // Click a node: selected, its inspector open.
    let at = app_title(&app, &h, PALETTE);
    for events in crate::capture::click(at) {
        let _ = h.frame(&mut app, events);
    }
    check_selected(&app.stain.canvas, &[PALETTE]);
    let texts = frame_texts(&mut h, &mut app);
    assert!(
        texts.iter().any(|t| t == "Colour · Outcome palette"),
        "{texts:?}"
    );
    // Drag it: it moves.
    let start = app.stain.canvas.positions[&PALETTE];
    app_drag(
        &mut app,
        &mut h,
        at,
        at + vec2(30.0, 20.0),
        PointerButton::Primary,
    );
    assert_eq!(
        app.stain.canvas.positions[&PALETTE] - start,
        vec2(30.0, 20.0)
    );
    // Middle-drag on empty canvas: a pan.
    // Right of the last column, below the toggle: empty canvas at any pan and zoom the test reaches.
    let blank = pos2(canvas_rect(&h).max.x - 40.0, canvas_rect(&h).min.y + 80.0);
    app_drag(
        &mut app,
        &mut h,
        blank,
        blank + vec2(-25.0, 10.0),
        PointerButton::Middle,
    );
    assert_eq!(app.stain.canvas.view.pan, vec2(-25.0, 10.0));
    // Space held, a primary drag: a pan too.
    let _ = h.frame(
        &mut app,
        crate::capture::key(Key::Space, Modifiers::NONE)[0].clone(),
    );
    app_drag(
        &mut app,
        &mut h,
        blank,
        blank + vec2(5.0, 5.0),
        PointerButton::Primary,
    );
    let _ = h.frame(
        &mut app,
        crate::capture::key(Key::Space, Modifiers::NONE)[1].clone(),
    );
    assert_eq!(app.stain.canvas.view.pan, vec2(-20.0, 15.0));
    // The wheel over the canvas: a zoom.
    let _ = h.frame(
        &mut app,
        vec![
            Event::PointerMoved(blank),
            Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: vec2(0.0, 50.0),
                phase: egui::TouchPhase::Move,
                modifiers: Modifiers::NONE,
            },
        ],
    );
    assert!((app.stain.canvas.view.zoom - (50.0 * ZOOM_PER_POINT).exp()).abs() < 1e-6);
    // A click on empty canvas deselects: the inspector shows the graph.
    for events in crate::capture::click(blank) {
        let _ = h.frame(&mut app, events);
    }
    check_selected(&app.stain.canvas, &[]);
    let texts = frame_texts(&mut h, &mut app);
    assert!(texts.iter().any(|t| t == "Graph"), "{texts:?}");
    rejects("a node still selected", || {
        check_selected(&app.stain.canvas, &[PALETTE])
    });
}

/// A press on the toggle, over the canvas, is the toggle's: no gesture starts.
#[test]
fn canvas_gestures_mock_the_toggle_takes_its_press() {
    let (mut app, mut h) = stain_app();
    super::support::click_scope(&mut h, &mut app, "stain_view_pipeline");
    assert_eq!(app.stain.view, crate::stain::View::Pipeline);
    assert!(!app.stain.canvas.busy());
    check_selected(&app.stain.canvas, &[]);
    super::support::click_scope(&mut h, &mut app, "stain_view_graph");
    assert_eq!(app.stain.view, crate::stain::View::Graph);
    rejects("the toggle unmoved", || {
        assert_eq!(app.stain.view, crate::stain::View::Pipeline)
    });
}

fn wheel(at: Pos2, unit: MouseWheelUnit, dy: f32) -> Vec<Event> {
    vec![
        Event::PointerMoved(at),
        Event::MouseWheel {
            unit,
            delta: vec2(0.0, dy),
            phase: egui::TouchPhase::Move,
            modifiers: Modifiers::NONE,
        },
    ]
}

/// The wheel by lines and by pages, as by points; off the canvas it zooms nothing.
#[test]
fn canvas_gestures_mock_wheel_units() {
    let (mut app, mut h) = stain_app();
    let rect = canvas_rect(&h);
    let blank = pos2(rect.max.x - 40.0, rect.min.y + 80.0);
    let zoom_after = |app: &mut App<MockSide>, h: &mut Headless, events: Vec<Event>| {
        app.stain.canvas.view = Default::default();
        let _ = h.frame(app, events);
        app.stain.canvas.view.zoom
    };
    let lines = zoom_after(&mut app, &mut h, wheel(blank, MouseWheelUnit::Line, 1.0));
    assert!(
        (lines - (LINE_POINTS * ZOOM_PER_POINT).exp()).abs() < 1e-6,
        "{lines}"
    );
    let pages = zoom_after(&mut app, &mut h, wheel(blank, MouseWheelUnit::Page, 0.1));
    let want = (0.1 * rect.height() * ZOOM_PER_POINT).exp();
    assert!((pages - want).abs() < 1e-5, "{pages} for {want}");
    // Over the drawer: no zoom.
    let drawer = pos2(rect.min.x - 100.0, rect.min.y + 300.0);
    let off = zoom_after(&mut app, &mut h, wheel(drawer, MouseWheelUnit::Point, 50.0));
    assert_eq!(off, 1.0);
    rejects("a zoom from the drawer", || assert!(off > 1.0));
}

/// A press off the canvas, or by another button, starts nothing: the selection stays.
#[test]
fn canvas_gestures_mock_only_its_presses() {
    let (mut app, mut h) = stain_app();
    app.stain.canvas.selection = [PALETTE].into();
    let rect = canvas_rect(&h);
    // On the drawer, right of its heading.
    let drawer = pos2(rect.min.x - 100.0, rect.min.y + 14.0);
    for events in crate::capture::click(drawer) {
        let _ = h.frame(&mut app, events);
    }
    check_selected(&app.stain.canvas, &[PALETTE]);
    // The secondary button on another node.
    let at = app_title(&app, &h, OUTCOME);
    for pressed in [true, false] {
        let event = Event::PointerButton {
            pos: at,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let _ = h.frame(&mut app, vec![Event::PointerMoved(at), event]);
    }
    check_selected(&app.stain.canvas, &[PALETTE]);
    assert!(!app.stain.canvas.busy());
    rejects("the secondary click taken", || {
        check_selected(&app.stain.canvas, &[OUTCOME])
    });
}

/// The inspector's heading: the graph's with nothing selected, the node's with one, the count with more.
#[test]
fn canvas_gestures_mock_the_inspector_follows_the_selection() {
    let (mut app, mut h) = stain_app();
    let heading = |app: &mut App<MockSide>, h: &mut Headless, ids: &[NodeId]| {
        app.stain.canvas.selection = selection(ids);
        frame_texts(h, app)
    };
    let none = heading(&mut app, &mut h, &[]);
    assert!(none.iter().any(|t| t == "6 nodes · 5 wires"), "{none:?}");
    let one = heading(&mut app, &mut h, &[FATE]);
    assert!(
        one.iter().any(|t| t == "Source · Field · Steps completed"),
        "{one:?}"
    );
    assert!(one
        .iter()
        .any(|t| t == "reads ctx.sample.t_end_step → field"));
    let two = heading(&mut app, &mut h, &[FATE, PALETTE]);
    assert!(two.iter().any(|t| t == "2 nodes selected"), "{two:?}");
    assert!(!none.iter().any(|t| t.ends_with("nodes selected")));
    rejects("no selection read as a multi-selection", || {
        assert!(none.iter().any(|t| t.ends_with("nodes selected")))
    });
}

/// While the pointer moves, before the release, the node follows it and a marquee is drawn: each move is fed.
#[test]
fn canvas_gestures_mock_moves_are_live() {
    let (mut app, mut h) = stain_app();
    let at = app_title(&app, &h, PALETTE);
    let start = app.stain.canvas.positions[&PALETTE];
    for events in [
        vec![Event::PointerMoved(at)],
        vec![button(at, PointerButton::Primary, true)],
        vec![Event::PointerMoved(at + vec2(20.0, 10.0))],
    ] {
        let _ = h.frame(&mut app, events);
    }
    let mid = app.stain.canvas.positions[&PALETTE] - start;
    assert_eq!(mid, vec2(20.0, 10.0), "the node follows before the release");
    let _ = h.frame(
        &mut app,
        vec![button(at + vec2(20.0, 10.0), PointerButton::Primary, false)],
    );
    // A marquee from empty canvas, drawn while dragging.
    let rect = canvas_rect(&h);
    let blank = pos2(rect.max.x - 120.0, rect.min.y + 80.0);
    for events in [
        vec![Event::PointerMoved(blank)],
        vec![button(blank, PointerButton::Primary, true)],
        vec![Event::PointerMoved(blank + vec2(40.0, 30.0))],
    ] {
        let _ = h.frame(&mut app, events);
    }
    assert_eq!(
        app.stain.canvas.marquee,
        Some(Rect::from_two_pos(blank, blank + vec2(40.0, 30.0)))
    );
    rejects("a node still until the release", || {
        assert_eq!(mid, vec2(0.0, 0.0))
    });
}

mod stain_surfaces {
    use std::collections::BTreeSet;
    use std::sync::Arc;

    use crate::app::App;
    use crate::capture::{render_frame, Shot, PIXELS_PER_POINT, SIZE};
    use crate::headless::{Headless, Name};
    use crate::layout::Layout;
    use crate::mock::canvas::MockCanvas;
    use crate::mock::MockEngine;
    use crate::side::{EngineSide, MockSide};
    use eframe::egui::{
        self, pos2, vec2, Color32, Event, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2,
        Rect, Shape, TouchPhase, Vec2,
    };
    use engine::contract::render_state::{NodeId, NodeKind, Occupant, StainGraph};
    use engine::contract::stain::describe::describe_node;
    use engine::contract::view_ui::{KeyMode, Mode};

    const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
    const NONE: Modifiers = Modifiers::NONE;
    const SHIFT: Modifiers = Modifiers::SHIFT;
    const ALT: Modifiers = Modifiers::ALT;
    const NAV: KeyMode = KeyMode::Navigation;
    const INTERACT: KeyMode = KeyMode::Interaction;

    /// The Stain page's big scopes in Tab order, as the task file names them, the footer last.
    const BIG: [&str; 6] = [
        "top bar",
        "Library drawer",
        "Graph canvas",
        "Preview & node inspector",
        "Code & Problems",
        "Footer",
    ];
    /// The toggle's three views (Part II §1).
    const TOGGLE: [&str; 3] = ["Graph", "Pipeline WGSL", "Node WGSL"];
    /// A cap on every walk along siblings: more than the page holds.
    const WALK: usize = 64;

    /// Asserts that `check` panics: the check can fail.
    fn rejects(what: &str, check: impl FnOnce()) {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check));
        assert!(
            outcome.is_err(),
            "the check passed on {what}, which it must reject"
        );
    }

    fn same(a: &str, b: &str) -> bool {
        a.to_lowercase() == b.to_lowercase()
    }

    fn layout() -> Layout {
        Layout::new(
            Headless::new(SIZE, PIXELS_PER_POINT).screen(),
            PIXELS_PER_POINT,
        )
    }

    /// The app on the frozen mock, with its canvas or none, and its headless context.
    struct Rig {
        app: App<MockSide>,
        h: Headless,
        canvas: Option<Arc<MockCanvas>>,
    }

    impl Rig {
        fn new(canvas: Option<Arc<MockCanvas>>) -> Self {
            Self::sized(canvas, SIZE)
        }

        /// The app in a window `size` pixels in size.
        fn sized(canvas: Option<Arc<MockCanvas>>, size: [u32; 2]) -> Self {
            let mut rig = Self {
                app: App::new(MockSide::new(MockEngine::frozen(), canvas.clone()), FORMAT),
                h: Headless::new(size, PIXELS_PER_POINT),
                canvas,
            };
            rig.idle(2);
            rig
        }

        /// On the Stain page, reached by clicking the top bar's "Stain", as a user does.
        fn stain(canvas: Option<Arc<MockCanvas>>) -> Self {
            Self::stain_sized(canvas, SIZE)
        }

        /// [`Rig::stain`] in a window `size` pixels in size.
        fn stain_sized(canvas: Option<Arc<MockCanvas>>, size: [u32; 2]) -> Self {
            let mut rig = Self::sized(canvas, size);
            let names = rig.names();
            let at = centre_of(&names, "Stain").expect("the top bar's Stain switch drawn");
            rig.click(at, PointerButton::Primary);
            assert_eq!(
                rig.app.view.mode,
                Mode::Stain,
                "the Stain switch did not open Stain mode"
            );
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

        fn names(&mut self) -> Vec<Name> {
            let out = self.frame(Vec::new());
            self.h.names(&out)
        }

        /// The shapes of one idle frame, flattened.
        fn shapes(&mut self) -> Vec<Shape> {
            let out = self.frame(Vec::new());
            let mut all = Vec::new();
            for c in out.shapes {
                flatten(c.shape, &mut all);
            }
            all
        }

        fn key(&mut self, key: Key, modifiers: Modifiers) {
            for pressed in [true, false] {
                let _ = self.frame(vec![key_event(key, pressed, modifiers)]);
            }
            self.idle(1);
        }

        fn button(&self, pos: Pos2, button: PointerButton, pressed: bool) -> Event {
            Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: NONE,
            }
        }

        fn click(&mut self, pos: Pos2, button: PointerButton) {
            let _ = self.frame(vec![Event::PointerMoved(pos)]);
            let press = self.button(pos, button, true);
            let _ = self.frame(vec![press]);
            let release = self.button(pos, button, false);
            let _ = self.frame(vec![release]);
            self.idle(1);
        }

        /// A drag with `button` from `from` to `to`, in `steps` moves, each its own frame, then the release.
        fn drag(&mut self, from: Pos2, to: Pos2, button: PointerButton, steps: usize) {
            let _ = self.frame(vec![Event::PointerMoved(from)]);
            let press = self.button(from, button, true);
            let _ = self.frame(vec![press]);
            for k in 1..=steps {
                let p = from + (to - from) * (k as f32 / steps as f32);
                let _ = self.frame(vec![Event::PointerMoved(p)]);
            }
            let release = self.button(to, button, false);
            let _ = self.frame(vec![release]);
            self.idle(1);
        }

        fn scroll(&mut self, at: Pos2, unit: MouseWheelUnit, dy: f32) {
            let _ = self.frame(vec![Event::PointerMoved(at)]);
            let _ = self.frame(vec![Event::MouseWheel {
                unit,
                delta: vec2(0.0, dy),
                phase: TouchPhase::Move,
                modifiers: NONE,
            }]);
            self.idle(1);
        }

        fn graph(&self) -> StainGraph {
            self.app.snapshot().render.stain_graph.clone()
        }

        fn undo_depth(&self) -> u32 {
            self.app.snapshot().history.undo_depth
        }

        fn labels(&self) -> Vec<String> {
            self.app
                .keyboard
                .tree(self.app.view.mode)
                .labels(&self.app.view.focus.path)
                .into_iter()
                .map(str::to_owned)
                .collect()
        }

        fn last_label(&self) -> String {
            self.labels().last().cloned().unwrap_or_default()
        }

        /// The place the focused scope was drawn at, in points.
        fn focus_rect(&self) -> Rect {
            let id = self.app.view.focus.path.last().expect("a focus");
            self.app
                .keyboard
                .place_of(id)
                .expect("the focused scope drawn")
                .rect
        }

        /// Tabs from no focus to big scope `label`; its place.
        fn tab_to(&mut self, label: &str) -> Rect {
            self.app.view.focus.path.clear();
            for _ in 0..BIG.len() + 1 {
                self.key(Key::Tab, NONE);
                if same(&self.last_label(), label) {
                    return self.focus_rect();
                }
            }
            panic!("Tab never reaches `{label}`: at {:?}", self.labels());
        }

        /// Enter into big scope `label`, then → along its elements, at most [`WALK`], collecting their labels until the
        /// walk comes back to its first.
        fn walk(&mut self, label: &str) -> Vec<String> {
            self.tab_to(label);
            self.key(Key::Enter, NONE);
            let first = self.app.view.focus.path.clone();
            let mut seen = vec![self.last_label()];
            for _ in 0..WALK {
                self.key(Key::ArrowRight, NONE);
                if self.app.view.focus.path == first {
                    break;
                }
                let l = self.last_label();
                if seen.last() == Some(&l) {
                    break;
                }
                seen.push(l);
            }
            seen
        }

        /// Enter into big scope `scope`, then → to the element `label` (case aside), within [`WALK`].
        fn focus_element(&mut self, scope: &str, pred: impl Fn(&str) -> bool) {
            self.tab_to(scope);
            self.key(Key::Enter, NONE);
            for _ in 0..WALK {
                if pred(&self.last_label()) {
                    return;
                }
                self.key(Key::ArrowRight, NONE);
            }
            panic!("no such element in `{scope}`: at {:?}", self.labels());
        }

        fn render(&mut self) -> Shot {
            let canvas = self.canvas.clone().expect("a rig with a canvas");
            render_frame(&canvas, &mut self.app, &mut self.h)
        }
    }

    fn flatten(shape: Shape, out: &mut Vec<Shape>) {
        match shape {
            Shape::Vec(v) => {
                for s in v {
                    flatten(s, out);
                }
            }
            s => out.push(s),
        }
    }

    fn key_event(key: Key, pressed: bool, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        }
    }

    fn rect_px(r: [f64; 4]) -> Rect {
        let p = f64::from(PIXELS_PER_POINT);
        Rect::from_min_max(
            pos2((r[0] / p) as f32, (r[1] / p) as f32),
            pos2((r[2] / p) as f32, (r[3] / p) as f32),
        )
    }

    /// The centre of the first name that reads exactly `text`, in points.
    fn centre_of(names: &[Name], text: &str) -> Option<Pos2> {
        names
            .iter()
            .filter(|n| n.name == text)
            .find_map(|n| n.rect)
            .map(|r| rect_px(r).center())
    }

    /// The names drawn wholly inside `rect` (points).
    fn names_in(names: &[Name], rect: Rect) -> Vec<String> {
        names
            .iter()
            .filter(|n| {
                n.rect
                    .is_some_and(|r| rect.expand(0.5).contains_rect(rect_px(r)))
            })
            .map(|n| n.name.clone())
            .collect()
    }

    fn gpu() -> Arc<MockCanvas> {
        Arc::new(MockCanvas::new().expect("a GPU adapter for the mock's canvas"))
    }

    // --- the four surfaces --------------------------------------------------------------------------------

    /// Where the big scopes are drawn, by Tab, in order after the top bar.
    struct Surfaces {
        library: Rect,
        canvas: Rect,
        right: Rect,
        code: Rect,
    }

    fn surfaces(rig: &mut Rig) -> Surfaces {
        Surfaces {
            library: rig.tab_to("Library drawer"),
            canvas: rig.tab_to("Graph canvas"),
            right: rig.tab_to("Preview & node inspector"),
            code: rig.tab_to("Code & Problems"),
        }
    }

    /// Part II §1's layout: the drawer left of the canvas, the preview and inspector right of it, the code and Problems
    /// under it; the toggle's three views in the canvas, along its top, in order; the preview in the right column; the
    /// Problems pane with its compile status and auto-recompile under the canvas.
    fn check_layout(s: &Surfaces, names: &[Name]) {
        const EDGE: f32 = 2.0; // points: a border between two panes
        assert!(
            s.library.max.x <= s.canvas.min.x + EDGE && s.library.min.x < s.canvas.min.x,
            "the drawer {:?} is not left of the canvas {:?}",
            s.library,
            s.canvas
        );
        assert!(
            s.canvas.max.x <= s.right.min.x + EDGE,
            "the inspector {:?} is not right of the canvas {:?}",
            s.right,
            s.canvas
        );
        assert!(
            s.code.min.y >= s.canvas.max.y - EDGE
                && s.code.min.x >= s.canvas.min.x - EDGE
                && s.code.max.x <= s.canvas.max.x + EDGE,
            "the code and Problems {:?} are not under the canvas {:?}",
            s.code,
            s.canvas
        );
        // The toggle, in the canvas's top, in its order left to right.
        let xs: Vec<f32> = TOGGLE
            .iter()
            .map(|t| {
                // The inspector's heading with no node selected reads `Graph` too.
                let at = names
                    .iter()
                    .filter(|n| n.name == *t)
                    .filter_map(|n| n.rect.map(|r| rect_px(r).center()))
                    .find(|at| s.canvas.contains(*at))
                    .unwrap_or_else(|| panic!("no `{t}` drawn on the canvas"));
                assert!(
                    at.y < s.canvas.min.y + s.canvas.height() * 0.25,
                    "`{t}` at {at:?} is not on the canvas's top {:?}",
                    s.canvas
                );
                at.x
            })
            .collect();
        assert!(
            xs.windows(2).all(|w| w[0] < w[1]),
            "the toggle is not Graph · Pipeline WGSL · Node WGSL left to right: {xs:?}"
        );
        let right = names_in(names, s.right);
        assert!(
            right.iter().any(|n| same(n, "Preview")),
            "no preview in the right column: {right:?}"
        );
        let under = names_in(names, s.code);
        for want in ["problems", "auto-recompile", "compiled"] {
            assert!(
                under.iter().any(|n| n.to_lowercase().contains(want)),
                "no `{want}` under the canvas: {under:?}"
            );
        }
    }

    #[test]
    fn mock_stain_four_surfaces_laid_out_as_part_ii_1() {
        let mut rig = Rig::stain(None);
        let s = surfaces(&mut rig);
        let names = rig.names();
        check_layout(&s, &names);
        // Control: the drawer and the inspector swapped must fail.
        rejects("the drawer right of the canvas", || {
            check_layout(
                &Surfaces {
                    library: s.right,
                    canvas: s.canvas,
                    right: s.library,
                    code: s.code,
                },
                &names,
            )
        });
        // Control: the Explore page has no toggle, no Problems.
        let mut explore = Rig::new(None);
        let explore_names = explore.names();
        rejects("the Explore page", || check_layout(&s, &explore_names));
    }

    #[test]
    fn mock_stain_library_drawer_collapses_and_the_canvas_takes_its_width() {
        let mut rig = Rig::stain(None);
        let open = surfaces(&mut rig);
        // The drawer's collapse, reached by the keys, and Enter as its click(Enter on a button is its click).
        rig.focus_element("Library drawer", |l| l.to_lowercase().contains("collapse"));
        rig.key(Key::Enter, NONE);
        rig.idle(2);
        let shut = surfaces(&mut rig);
        let check = |a: &Surfaces, b: &Surfaces| {
            assert!(
                b.library.width() < a.library.width() / 2.0,
                "the drawer did not collapse: {:?} → {:?}",
                a.library,
                b.library
            );
            assert!(
                b.canvas.width() > a.canvas.width()
                    && (b.canvas.max.x - a.canvas.max.x).abs() < 1.0,
                "the canvas did not take the drawer's width: {:?} → {:?}",
                a.canvas,
                b.canvas
            );
        };
        check(&open, &shut);
        rejects("the drawer left open", || check(&open, &open));
        // And it opens again.
        rig.focus_element("Library drawer", |l| {
            l.to_lowercase().contains("collapse") || l.to_lowercase().contains("expand")
        });
        rig.key(Key::Enter, NONE);
        rig.idle(2);
        let again = surfaces(&mut rig);
        assert_eq!(
            (again.library, again.canvas),
            (open.library, open.canvas),
            "the drawer did not open back to its place"
        );
    }

    // --- the canvas's gestures ------------------------------------------------------------------------------

    /// Each node's drawn rect, by its keyboard place (the canvas places each node it draws), in id order.
    fn node_rects(rig: &mut Rig) -> Vec<(NodeId, Rect)> {
        rig.idle(1);
        let g = rig.graph();
        g.nodes()
            .filter_map(|n| {
                let scope = crate::stain::canvas::node_scope(n.id)?;
                Some((n.id, rig.app.keyboard.place_of(scope)?.rect))
            })
            .collect()
    }

    fn rect_of(rects: &[(NodeId, Rect)], id: NodeId) -> Rect {
        rects
            .iter()
            .find(|(i, _)| *i == id)
            .map(|(_, r)| *r)
            .expect("the node drawn")
    }

    fn find(g: &StainGraph, kind: NodeKind) -> Vec<NodeId> {
        g.nodes().filter(|n| n.kind == kind).map(|n| n.id).collect()
    }

    /// A point on node `r`'s title bar: its top, inside, clear of its ports.
    fn title_point(r: Rect) -> Pos2 {
        pos2(r.center().x, r.min.y + 8.0)
    }

    /// A point of the canvas at least 24 points from every node, the toggle and the canvas's edges; scanned on a fixed
    /// grid.
    fn empty_point(canvas: Rect, rects: &[(NodeId, Rect)]) -> Pos2 {
        for j in 0..40 {
            for i in 0..40 {
                let p = pos2(
                    canvas.min.x + canvas.width() * (i as f32 + 0.5) / 40.0,
                    canvas.min.y + canvas.height() * (j as f32 + 0.5) / 40.0,
                );
                if canvas.shrink(48.0).contains(p)
                    && rects.iter().all(|(_, r)| !r.expand(24.0).contains(p))
                {
                    return p;
                }
            }
        }
        panic!("no empty canvas found");
    }

    fn selection(rig: &Rig) -> BTreeSet<NodeId> {
        rig.app.stain.canvas.selection.clone()
    }

    /// The names in the inspector's column below the preview.
    fn inspector_names(rig: &mut Rig, right: Rect) -> Vec<String> {
        let names = rig.names();
        names_in(&names, right)
    }

    #[test]
    fn canvas_gestures_mock_click_selects_opening_the_inspector_and_empty_click_deselects() {
        let mut rig = Rig::stain(None);
        let canvas = rig.tab_to("Graph canvas");
        let right = rig.tab_to("Preview & node inspector");
        rig.app.view.focus.path.clear();
        let g = rig.graph();
        let rects = node_rects(&mut rig);
        let colour = find(&g, NodeKind::Colour)[0];
        let occupant = describe_node(g.node(colour).unwrap())
            .expect("a description")
            .name;
        let graph_view = inspector_names(&mut rig, right);
        assert!(
            !graph_view.iter().any(|n| n.contains(&occupant)),
            "with nothing selected the inspector already shows the colour node: {graph_view:?}"
        );
        rig.click(title_point(rect_of(&rects, colour)), PointerButton::Primary);
        let check_selected = |sel: &BTreeSet<NodeId>, shown: &[String]| {
            assert_eq!(
                sel,
                &BTreeSet::from([colour]),
                "the click did not select the node alone"
            );
            assert!(
                shown.iter().any(|n| n.contains(&occupant)),
                "the inspector does not show the clicked node `{occupant}`: {shown:?}"
            );
        };
        let shown = inspector_names(&mut rig, right);
        check_selected(&selection(&rig), &shown);
        rejects("the graph's inspector", || {
            check_selected(&selection(&rig), &graph_view)
        });
        // A click on empty canvas deselects; the inspector shows the graph (Part II §7: "graph/global").
        rig.click(empty_point(canvas, &rects), PointerButton::Primary);
        let after = inspector_names(&mut rig, right);
        let check_deselected = |sel: &BTreeSet<NodeId>, shown: &[String]| {
            assert!(sel.is_empty(), "the empty click left {sel:?} selected");
            assert!(
                shown.iter().any(|n| n.to_lowercase().contains("graph"))
                    && !shown.iter().any(|n| n.contains(&occupant)),
                "the inspector does not show the graph: {shown:?}"
            );
        };
        check_deselected(&selection(&rig), &after);
        rejects("the node's inspector", || {
            check_deselected(&BTreeSet::new(), &shown)
        });
        // A click is no graph edit (§2: the selection is the editor's own).
        assert_eq!(rig.graph(), g, "a click changed the graph");
        assert_eq!(rig.undo_depth(), 0, "a click entered the history");
    }

    #[test]
    fn canvas_gestures_mock_marquee_selects_exactly_the_nodes_it_covers() {
        let mut rig = Rig::stain(None);
        let canvas = rig.tab_to("Graph canvas");
        rig.app.view.focus.path.clear();
        let g = rig.graph();
        let rects = node_rects(&mut rig);
        let sources = find(&g, NodeKind::Source);
        assert!(
            sources.len() >= 2,
            "the mock's graph has two sources to marquee"
        );
        let (a, b) = (rect_of(&rects, sources[0]), rect_of(&rects, sources[1]));
        let cover = a.union(b).expand(10.0);
        // The marquee covers both sources wholly and touches no other node, and starts on empty canvas.
        let others: Vec<NodeId> = rects
            .iter()
            .filter(|(_, r)| r.intersects(cover))
            .map(|(id, _)| *id)
            .collect();
        assert_eq!(
            BTreeSet::from_iter(others),
            BTreeSet::from([sources[0], sources[1]]),
            "the test's marquee must cover the two sources only"
        );
        assert!(
            canvas.contains(cover.min),
            "the marquee starts off the canvas"
        );
        rig.drag(cover.min, cover.max, PointerButton::Primary, 6);
        let check = |sel: &BTreeSet<NodeId>| {
            assert_eq!(
                sel,
                &BTreeSet::from([sources[0], sources[1]]),
                "the marquee did not select the two nodes it covers"
            );
        };
        check(&selection(&rig));
        rejects("one node selected", || check(&BTreeSet::from([sources[0]])));
        // A marquee moves no node.
        assert_eq!(node_rects(&mut rig), rects, "the marquee moved a node");
        // A marquee over nothing selects nothing.
        let empty = empty_point(canvas, &rects);
        rig.drag(empty, empty + vec2(12.0, 12.0), PointerButton::Primary, 3);
        assert!(
            selection(&rig).is_empty(),
            "a marquee over no node left a selection"
        );
    }

    /// The wires as drawn: each Bézier's two ends.
    fn wire_ends(rig: &mut Rig) -> Vec<(Pos2, Pos2)> {
        rig.shapes()
            .into_iter()
            .filter_map(|s| match s {
                Shape::CubicBezier(b) => Some((b.points[0], b.points[3])),
                _ => None,
            })
            .collect()
    }

    fn near(a: Pos2, b: Pos2) -> bool {
        (a - b).length() < 0.5
    }

    /// The wires after a move of the nodes `moved` (their rects before, `before`) by `delta`: every end on a moved node's
    /// edge moved by `delta`, every other end where it was, and as many wires as before.
    fn check_wires_follow(
        before: &[(Pos2, Pos2)],
        after: &[(Pos2, Pos2)],
        moved: &[Rect],
        delta: Vec2,
    ) {
        assert_eq!(
            before.len(),
            after.len(),
            "the wires drawn changed in number"
        );
        let on = |p: Pos2| moved.iter().any(|r| r.expand(1.0).contains(p));
        let mut followed = 0;
        for &(a, b) in before {
            let want = (
                if on(a) { a + delta } else { a },
                if on(b) { b + delta } else { b },
            );
            followed += usize::from(on(a)) + usize::from(on(b));
            assert!(
                after
                    .iter()
                    .any(|&(x, y)| near(x, want.0) && near(y, want.1)),
                "the wire {a:?} → {b:?} did not follow: no wire {want:?} in {after:?}"
            );
        }
        assert!(followed > 0, "no wire ends on the moved nodes");
    }

    #[test]
    fn canvas_gestures_mock_dragging_a_node_moves_it_and_its_wires_follow() {
        let mut rig = Rig::stain(None);
        rig.idle(1);
        let g = rig.graph();
        let rects = node_rects(&mut rig);
        let wires = wire_ends(&mut rig);
        let colour = find(&g, NodeKind::Colour)[0];
        let r = rect_of(&rects, colour);
        let delta = vec2(60.0, 40.0);
        let from = title_point(r);
        rig.drag(from, from + delta, PointerButton::Primary, 8);
        let after = node_rects(&mut rig);
        let check_moved = |after: &[(NodeId, Rect)]| {
            for (id, before) in &rects {
                let now = rect_of(after, *id);
                let want = if *id == colour {
                    before.translate(delta)
                } else {
                    *before
                };
                assert!(
                    (now.min - want.min).length() < 0.5
                        && (now.size() - want.size()).length() < 0.5,
                    "node {id:?} is at {now:?}, not {want:?}"
                );
            }
        };
        check_moved(&after);
        rejects("the nodes unmoved", || check_moved(&rects));
        let wires_after = wire_ends(&mut rig);
        check_wires_follow(&wires, &wires_after, &[r], delta);
        rejects("the wires left behind", || {
            check_wires_follow(&wires, &wires, &[r], delta)
        });
        // A move is no graph edit (§2: a node's place is the editor's own).
        assert_eq!(rig.graph(), g, "a drag changed the graph");
        assert_eq!(rig.undo_depth(), 0, "a drag entered the history");
    }

    #[test]
    fn canvas_gestures_mock_a_multi_selection_moves_together() {
        let mut rig = Rig::stain(None);
        let canvas = rig.tab_to("Graph canvas");
        rig.app.view.focus.path.clear();
        let g = rig.graph();
        let rects = node_rects(&mut rig);
        let sources = find(&g, NodeKind::Source);
        let cover = rect_of(&rects, sources[0])
            .union(rect_of(&rects, sources[1]))
            .expand(10.0);
        assert!(canvas.contains(cover.min));
        rig.drag(cover.min, cover.max, PointerButton::Primary, 6);
        assert_eq!(
            selection(&rig).len(),
            2,
            "the marquee did not select both sources"
        );
        let wires = wire_ends(&mut rig);
        let delta = vec2(50.0, -30.0);
        let from = title_point(rect_of(&rects, sources[1]));
        rig.drag(from, from + delta, PointerButton::Primary, 8);
        let after = node_rects(&mut rig);
        let check = |after: &[(NodeId, Rect)]| {
            for (id, before) in &rects {
                let want = if sources[..2].contains(id) {
                    before.translate(delta)
                } else {
                    *before
                };
                let now = rect_of(after, *id);
                assert!(
                    (now.min - want.min).length() < 0.5,
                    "node {id:?} at {now:?}, not {want:?}"
                );
            }
        };
        check(&after);
        rejects("only the dragged node moved", || {
            let mut one = rects.clone();
            for (id, r) in &mut one {
                if *id == sources[1] {
                    *r = r.translate(delta);
                }
            }
            check(&one)
        });
        let moved = [rect_of(&rects, sources[0]), rect_of(&rects, sources[1])];
        check_wires_follow(&wires, &wire_ends(&mut rig), &moved, delta);
        assert_eq!(
            selection(&rig).len(),
            2,
            "the drag dropped the multi-selection"
        );
    }

    /// Every node drawn `delta` from where it was, the same size.
    /// Whether a node's place is its whole rect: a place is clipped to the canvas, so one touching its edges may be cut.
    fn whole(canvas: Rect, r: Rect) -> bool {
        canvas.shrink(1.0).contains_rect(r)
    }

    /// The pairs of a node's rect before and after, for the nodes drawn whole in both.
    fn whole_pairs(
        canvas: Rect,
        before: &[(NodeId, Rect)],
        after: &[(NodeId, Rect)],
    ) -> Vec<(NodeId, Rect, Rect)> {
        assert_eq!(
            before.len(),
            after.len(),
            "the nodes drawn changed in number"
        );
        let pairs: Vec<(NodeId, Rect, Rect)> = before
            .iter()
            .zip(after)
            .filter(|((_, b), (_, a))| whole(canvas, *b) && whole(canvas, *a))
            .map(|((id, b), (_, a))| (*id, *b, *a))
            .collect();
        assert!(
            pairs.len() >= 3,
            "fewer than three nodes stayed whole in view: {pairs:?}"
        );
        pairs
    }

    /// Every node drawn `delta` from where it was, the same size (among those drawn whole before and after).
    fn check_panned(
        canvas: Rect,
        before: &[(NodeId, Rect)],
        after: &[(NodeId, Rect)],
        delta: Vec2,
    ) {
        for (id, b, a) in whole_pairs(canvas, before, after) {
            assert!(
                (a.min - (b.min + delta)).length() < 0.5 && (a.size() - b.size()).length() < 0.5,
                "node {id:?} at {a:?}, not panned {delta:?} from {b:?}"
            );
        }
    }

    #[test]
    fn canvas_gestures_mock_middle_drag_pans() {
        let mut rig = Rig::stain(None);
        let canvas = rig.tab_to("Graph canvas");
        rig.app.view.focus.path.clear();
        let g = rig.graph();
        let rects = node_rects(&mut rig);
        // Started on a node: a middle drag pans the whole canvas, it does not move the node or select it.
        let colour = find(&g, NodeKind::Colour)[0];
        let from = title_point(rect_of(&rects, colour));
        let delta = vec2(-70.0, 45.0);
        rig.drag(from, from + delta, PointerButton::Middle, 8);
        let after = node_rects(&mut rig);
        check_panned(canvas, &rects, &after, delta);
        rejects("no pan", || check_panned(canvas, &rects, &rects, delta));
        assert!(
            selection(&rig).is_empty(),
            "a middle drag selected {:?}",
            selection(&rig)
        );
        assert_eq!(
            (rig.graph(), rig.undo_depth()),
            (g, 0),
            "a pan is no graph edit"
        );
    }

    #[test]
    fn canvas_gestures_mock_space_drag_pans() {
        let mut rig = Rig::stain(None);
        let canvas = rig.tab_to("Graph canvas");
        rig.app.view.focus.path.clear();
        let g = rig.graph();
        let rects = node_rects(&mut rig);
        let colour = find(&g, NodeKind::Colour)[0];
        let from = title_point(rect_of(&rects, colour));
        let delta = vec2(40.0, 55.0);
        // Space held through a primary drag that starts on a node.
        let _ = rig.frame(vec![key_event(Key::Space, true, NONE)]);
        let _ = rig.frame(vec![Event::PointerMoved(from)]);
        let press = rig.button(from, PointerButton::Primary, true);
        let _ = rig.frame(vec![press]);
        for k in 1..=8 {
            let _ = rig.frame(vec![Event::PointerMoved(from + delta * (k as f32 / 8.0))]);
        }
        let release = rig.button(from + delta, PointerButton::Primary, false);
        let _ = rig.frame(vec![release]);
        let _ = rig.frame(vec![key_event(Key::Space, false, NONE)]);
        rig.idle(1);
        let after = node_rects(&mut rig);
        check_panned(canvas, &rects, &after, delta);
        assert_eq!(rig.graph(), g, "a pan is no graph edit");
        // Control: the same drag without Space moves that node alone.
        let mut plain = Rig::stain(None);
        plain.drag(from, from + delta, PointerButton::Primary, 8);
        let moved = node_rects(&mut plain);
        rejects("a plain drag", || {
            check_panned(canvas, &rects, &moved, delta)
        });
    }

    #[test]
    fn canvas_gestures_mock_scroll_zooms() {
        let mut rig = Rig::stain(None);
        let canvas = rig.tab_to("Graph canvas");
        rig.app.view.focus.path.clear();
        let rects = node_rects(&mut rig);
        let g = rig.graph();
        let at = empty_point(canvas, &rects);
        let scale = |before: &[(NodeId, Rect)], after: &[(NodeId, Rect)]| -> f32 {
            let ratios: Vec<f32> = whole_pairs(canvas, before, after)
                .into_iter()
                .map(|(_, b, a)| a.width() / b.width())
                .collect();
            assert!(
                ratios.windows(2).all(|w| (w[0] - w[1]).abs() < 1e-3),
                "the nodes did not scale together: {ratios:?}"
            );
            ratios[0]
        };
        rig.scroll(at, MouseWheelUnit::Point, 60.0);
        let up = node_rects(&mut rig);
        let s_up = scale(&rects, &up);
        rig.scroll(at, MouseWheelUnit::Point, -120.0);
        let down = node_rects(&mut rig);
        let s_down = scale(&up, &down);
        let check = |s_up: f32, s_down: f32| {
            assert!((s_up - 1.0).abs() > 1e-3, "a scroll did not zoom: {s_up}");
            assert!(
                (s_up > 1.0) != (s_down > 1.0) && (s_down - 1.0).abs() > 1e-3,
                "scrolling back did not zoom the other way: {s_up}, {s_down}"
            );
        };
        check(s_up, s_down);
        rejects("no zoom", || check(1.0, 1.0));
        // A line-unit wheel (a mouse's notches) zooms too.
        let before = node_rects(&mut rig);
        rig.scroll(at, MouseWheelUnit::Line, 1.0);
        let lined = node_rects(&mut rig);
        assert!(
            (scale(&before, &lined) - 1.0).abs() > 1e-3,
            "a line scroll did not zoom"
        );
        assert_eq!(
            (rig.graph(), rig.undo_depth()),
            (g, 0),
            "a zoom is no graph edit"
        );
    }

    // --- an edit is a SetField; the preview changes and is square ---------------------------------------------

    /// The pixel box where `a` and `b` differ, in pixels, `[x0, y0, x1, y1)`, with the count of pixels differing.
    fn diff_box(a: &Shot, b: &Shot, within: Option<[usize; 4]>) -> Option<([usize; 4], usize)> {
        let w = a.size[0] as usize;
        let [x0, y0, x1, y1] = within.unwrap_or([0, 0, w, a.size[1] as usize]);
        let mut bx = [usize::MAX, usize::MAX, 0, 0];
        let mut n = 0;
        for y in y0..y1 {
            for x in x0..x1 {
                let i = (y * w + x) * 4;
                if a.rgba[i..i + 4] != b.rgba[i..i + 4] {
                    n += 1;
                    bx = [
                        bx[0].min(x),
                        bx[1].min(y),
                        bx[2].max(x + 1),
                        bx[3].max(y + 1),
                    ];
                }
            }
        }
        (n > 0).then_some((bx, n))
    }

    /// The pixels the preview is drawn in: where the app with the mock's canvas and the same app with none differ in the
    /// right column (the preview is the only thing the canvas draws on the Stain page).
    fn preview_box(canvas: &Arc<MockCanvas>) -> [usize; 4] {
        let mut with = Rig::stain(Some(canvas.clone()));
        let right = with.tab_to("Preview & node inspector");
        with.app.view.focus.path.clear();
        let mut without = Rig::stain(None);
        without.canvas = Some(canvas.clone());
        without.app.view.focus.path.clear();
        let (a, b) = (with.render(), without.render());
        let p = PIXELS_PER_POINT;
        let col = [
            (right.min.x * p) as usize,
            (right.min.y * p) as usize,
            ((right.max.x * p) as usize).min(SIZE[0] as usize),
            ((right.max.y * p) as usize).min(SIZE[1] as usize),
        ];
        diff_box(&a, &b, Some(col))
            .expect("no preview drawn in the right column")
            .0
    }

    /// The preview `w` × `h` keeps the viewport's aspect, to `slack` (its edges fall on whole pixels).
    fn check_aspect(w: f32, h: f32, viewport: Vec2, slack: f32) {
        let want_h = w * viewport.y / viewport.x;
        assert!(
            (h - want_h).abs() <= slack,
            "the preview is {w} × {h}, not the viewport's aspect {viewport:?}"
        );
    }

    #[test]
    fn mock_stain_preview_keeps_the_viewports_aspect() {
        // On the GPU, at the capture's size: the pixels the preview is drawn in keep the figure's aspect, and they are
        // the rect the editor records for its preview (read below at other sizes).
        let canvas = gpu();
        let bx = preview_box(&canvas);
        let (w, h) = ((bx[2] - bx[0]) as f32, (bx[3] - bx[1]) as f32);
        let figure = layout().figure;
        assert!(w > 32.0, "the preview is {bx:?}: too small to read");
        check_aspect(w, h, figure.size(), 1.0);
        rejects("a 2:1 preview", || {
            check_aspect(200.0, 100.0, figure.size(), 1.0)
        });
        rejects("a stretched viewport", || {
            check_aspect(w, h, vec2(2.0, 1.0), 1.0)
        });
        let mut rig = Rig::stain(None);
        rig.idle(1);
        let recorded = rig.app.stain.preview.expect("the preview's rect recorded");
        let p = PIXELS_PER_POINT;
        let drawn = Rect::from_min_max(
            pos2(bx[0] as f32 / p, bx[1] as f32 / p),
            pos2(bx[2] as f32 / p, bx[3] as f32 / p),
        );
        assert!(
            (recorded.min - drawn.min).length() <= 1.0
                && (recorded.max - drawn.max).length() <= 1.0,
            "the recorded preview {recorded:?} is not where it is drawn, {drawn:?}"
        );
    }

    /// A window size, in pixels, at the capture's width, whose figure (the viewport) is square; scanned over a fixed
    /// range of heights.
    fn square_window() -> Option<[u32; 2]> {
        (600..=3000u32).find_map(|hpx| {
            let size = [SIZE[0], hpx];
            // The window's rect in points, as the headless context gives it, built without a context.
            let screen = Rect::from_min_size(
                Pos2::ZERO,
                vec2(size[0] as f32, size[1] as f32) / PIXELS_PER_POINT,
            );
            let f = Layout::new(screen, PIXELS_PER_POINT).figure;
            ((f.width() - f.height()).abs() < 0.5 / PIXELS_PER_POINT).then_some(size)
        })
    }

    #[test]
    fn mock_stain_preview_is_square_for_a_square_viewport() {
        let size = square_window().expect("no window of the capture's width gives a square figure");
        let mut rig = Rig::stain_sized(None, size);
        rig.idle(1);
        let figure = Layout::new(rig.h.screen(), PIXELS_PER_POINT).figure;
        let preview = rig.app.stain.preview.expect("the preview's rect recorded");
        // One pixel: the rect's edges fall on whole pixels.
        let px = 1.0 / PIXELS_PER_POINT;
        let check = |r: Rect| {
            assert!(r.width() > 32.0, "the preview {r:?} is too small to read");
            assert!(
                (r.width() - r.height()).abs() <= px + 1e-3,
                "the preview {r:?} is not square for the square viewport {figure:?}"
            );
        };
        check(preview);
        rejects("a 2:1 preview", || {
            check(Rect::from_min_size(
                preview.min,
                vec2(preview.width(), preview.width() / 2.0),
            ))
        });
        // And at the capture's size, a viewport not square, it is not square either: it follows the viewport.
        let mut other = Rig::stain(None);
        other.idle(1);
        let f = layout().figure;
        let r = other
            .app
            .stain
            .preview
            .expect("the preview's rect recorded");
        if (f.width() - f.height()).abs() > 2.0 {
            rejects("a viewport not square", || check(r));
        }
    }

    /// Clicks the inspector's choice named `label` on the selected node.
    fn click_choice(rig: &mut Rig, right: Rect, label: &str) {
        let names = rig.names();
        let at = names
            .iter()
            .filter(|n| n.name == label)
            .filter_map(|n| n.rect.map(rect_px))
            .find(|r| right.contains_rect(*r))
            .unwrap_or_else(|| {
                panic!(
                    "no `{label}` in the inspector: {:?}",
                    names_in(&names, right)
                )
            })
            .center();
        rig.click(at, PointerButton::Primary);
        rig.idle(2);
    }

    #[test]
    fn mock_stain_preview_an_edit_is_a_set_field_and_the_preview_changes() {
        let canvas = gpu();
        let bx = preview_box(&canvas);
        let mut rig = Rig::stain(Some(canvas.clone()));
        let right = rig.tab_to("Preview & node inspector");
        rig.app.view.focus.path.clear();
        let g0 = rig.graph();
        let d0 = rig.undo_depth();
        let combiner = find(&g0, NodeKind::Combiner)[0];
        let rects = node_rects(&mut rig);
        rig.click(
            title_point(rect_of(&rects, combiner)),
            PointerButton::Primary,
        );
        let before = rig.render();
        // Part II §3.1's combiners: Replace-L and Multiply. Pick the one the combiner does not hold.
        let holds_multiply =
            matches!(&g0.node(combiner).unwrap().occupant, Occupant::Named(id) if id == "multiply");
        click_choice(
            &mut rig,
            right,
            if holds_multiply {
                "Replace-L"
            } else {
                "Multiply"
            },
        );
        let g1 = rig.graph();
        assert_ne!(g1, g0, "the choice did not change the graph");
        assert_ne!(
            g1.node(combiner).unwrap().occupant,
            g0.node(combiner).unwrap().occupant,
            "the combiner's occupant did not change"
        );
        assert_eq!(
            rig.undo_depth(),
            d0 + 1,
            "the edit is not one undoable SetField"
        );
        let logged = rig
            .app
            .console()
            .iter()
            .filter(|e| e.message.starts_with("SetField StainGraph"))
            .count();
        assert_eq!(logged, 1, "the engine did not log one StainGraph SetField");
        // The mock's own graph is the edited one: the edit reached the engine, not only the GUI.
        assert_eq!(
            rig.app.side().engine().graph(),
            &g1,
            "the engine does not hold the edit"
        );
        let after = rig.render();
        let changed = diff_box(&before, &after, Some(bx));
        let check_changed = |c: Option<([usize; 4], usize)>| {
            let (_, n) = c.expect("the preview did not change with the edit");
            assert!(n > 0);
        };
        check_changed(changed);
        rejects("the same frame twice", || {
            check_changed(diff_box(&before, &before, Some(bx)))
        });
        // Undo, the app's request to the contract's history, restores the graph and the preview pixel for pixel.
        rig.app.undo();
        rig.idle(2);
        assert_eq!(rig.graph(), g0, "undo did not restore the graph");
        let undone = rig.render();
        assert!(
            diff_box(&before, &undone, Some(bx)).is_none(),
            "undo did not restore the preview"
        );
    }

    // --- re-checked on the Stain page --------------------------------------------------------------------------

    fn tab_walk(rig: &mut Rig, modifiers: Modifiers) -> Vec<String> {
        rig.app.view.focus.path.clear();
        let mut seen = Vec::new();
        for _ in 0..BIG.len() {
            rig.key(Key::Tab, modifiers);
            seen.push(rig.last_label());
            assert_eq!(
                rig.app.view.focus.mode, NAV,
                "a Tab landing is not navigation mode"
            );
        }
        seen
    }

    fn check_order(got: &[String], want: &[&str]) {
        assert!(
            got.len() == want.len() && got.iter().zip(want).all(|(g, w)| same(g, w)),
            "the big scopes are {got:?}, the task gives {want:?}"
        );
    }

    #[test]
    fn mock_keyboard_stain_tab_and_shift_tab_reach_the_big_scopes_in_order() {
        let mut rig = Rig::stain(None);
        let forward = tab_walk(&mut rig, NONE);
        check_order(&forward, &BIG);
        // Shift+Tab from no focus lands on the last, the footer, and runs back.
        let back = tab_walk(&mut rig, SHIFT);
        let mut reversed = BIG;
        reversed.reverse();
        check_order(&back, &reversed);
        rejects("the reversed order forwards", || {
            check_order(&forward, &reversed)
        });
    }

    #[test]
    fn mock_keyboard_stain_enter_reaches_each_kind_of_control() {
        let mut rig = Rig::stain(None);
        // The library: a row of the catalogue (a drawn name in the drawer, not its buttons, filter or collapse).
        let library = rig.tab_to("Library drawer");
        let drawn = names_in(&rig.names(), library);
        let walk = rig.walk("Library drawer");
        let buttons = ["new", "rename", "import", "export"];
        let row = walk.iter().find(|l| {
            let l = l.to_lowercase();
            !buttons.contains(&l.as_str())
                && !l.contains("collapse")
                && !l.contains("filter")
                && drawn
                    .iter()
                    .any(|d| !d.trim().starts_with('▾') && same(d.trim(), &l))
        });
        assert!(
            row.is_some(),
            "Enter and → reach no library row: {walk:?} (drawn {drawn:?})"
        );
        // The canvas: the toggle's three buttons and every node of the graph.
        let walk = rig.walk("Graph canvas");
        for t in TOGGLE {
            assert!(
                walk.iter().any(|l| same(l, t)),
                "the walk misses the toggle's `{t}`: {walk:?}"
            );
        }
        let g = rig.graph();
        let nodes = g.nodes().count();
        let toggles = walk
            .iter()
            .filter(|l| TOGGLE.iter().any(|t| same(l, t)))
            .count();
        assert_eq!(
            walk.len() - toggles,
            nodes,
            "the walk reaches {walk:?}, not the graph's {nodes} nodes"
        );
        // The inspector: a node's field, its param, once a node holding one is selected.
        let brightness = find(&g, NodeKind::Brightness)[0];
        let param = g.uniforms(brightness).expect("the brightness's schema")[0]
            .name
            .clone();
        let rects = node_rects(&mut rig);
        rig.app.view.focus.path.clear();
        rig.click(
            title_point(rect_of(&rects, brightness)),
            PointerButton::Primary,
        );
        let walk = rig.walk("Preview & node inspector");
        assert!(
            walk.iter().any(|l| same(l, &param)),
            "the inspector's walk misses `{param}`: {walk:?}"
        );
        rejects("a walk without the param", || {
            assert!(TOGGLE.iter().any(|l| same(l, &param)))
        });
    }

    #[test]
    fn mock_keyboard_stain_enter_on_a_node_selects_it_in_navigation_mode() {
        let mut rig = Rig::stain(None);
        let g = rig.graph();
        let colour = find(&g, NodeKind::Colour)[0];
        let occupant = describe_node(g.node(colour).unwrap())
            .expect("a description")
            .name;
        rig.focus_element("Graph canvas", |l| l.contains(&occupant));
        assert_eq!(
            rig.app.view.focus.mode, NAV,
            "Enter into a scope lands in navigation mode"
        );
        rig.key(Key::Enter, NONE);
        assert_eq!(
            selection(&rig),
            BTreeSet::from([colour]),
            "Enter on the node is not its click"
        );
        assert_eq!(
            rig.app.view.focus.mode, NAV,
            "Enter on a node (a click) left navigation mode"
        );
        // The breadcrumb names the path: the canvas, then the node.
        let path = rig.labels();
        let crumb = rig
            .names()
            .into_iter()
            .filter(|n| n.name.contains('›'))
            .map(|n| n.name)
            .collect::<Vec<_>>();
        let want = path.join(" › ");
        assert!(
            crumb.iter().any(|c| c.contains(&want)),
            "the breadcrumb {crumb:?} does not name {want:?}"
        );
        assert!(same(&path[0], "Graph canvas"), "the path {path:?}");
    }

    /// The fade's value in the engine's graph.
    fn param_value(rig: &Rig, id: NodeId, name: &str) -> f64 {
        let g = rig.graph();
        let n = g.node(id).unwrap();
        match n.params.get(name) {
            Some(v) => v[0],
            None => {
                g.uniforms(id)
                    .unwrap()
                    .into_iter()
                    .find(|u| u.name == name)
                    .unwrap()
                    .default[0]
            }
        }
    }

    #[test]
    fn mock_keyboard_stain_a_param_steps_by_its_base_step_in_interaction_mode() {
        let mut rig = Rig::stain(None);
        let g = rig.graph();
        let brightness = find(&g, NodeKind::Brightness)[0];
        let u = g
            .uniforms(brightness)
            .unwrap()
            .into_iter()
            .next()
            .expect("a param");
        let (lo, hi) = u.range.expect("a scalar param has a range");
        // `Bounded`: 1/100 of the field's range; Shift ×10, Alt ×0.1.
        let base = (hi - lo) / 100.0;
        let rects = node_rects(&mut rig);
        rig.click(
            title_point(rect_of(&rects, brightness)),
            PointerButton::Primary,
        );
        rig.focus_element("Preview & node inspector", |l| same(l, &u.name));
        assert_eq!(rig.app.view.focus.mode, NAV);
        let element = rig.app.view.focus.path.clone();
        // In navigation mode an arrow moves between siblings; it never steps the value.
        let v0 = param_value(&rig, brightness, &u.name);
        let d0 = rig.undo_depth();
        rig.key(Key::ArrowRight, NONE);
        assert_ne!(
            rig.app.view.focus.path, element,
            "→ in navigation mode did not move to a sibling"
        );
        rig.key(Key::ArrowLeft, NONE);
        assert_eq!(
            rig.app.view.focus.path, element,
            "← did not come back to the param"
        );
        assert_eq!(
            (param_value(&rig, brightness, &u.name), rig.undo_depth()),
            (v0, d0),
            "an arrow in navigation mode stepped the value"
        );
        rig.key(Key::Enter, NONE);
        assert_eq!(
            rig.app.view.focus.mode, INTERACT,
            "Enter on a param did not start interaction"
        );
        let mut v = v0;
        for (k, (key, m, step)) in [
            (Key::ArrowLeft, NONE, -base),
            (Key::ArrowLeft, SHIFT, -10.0 * base),
            (Key::ArrowRight, ALT, 0.1 * base),
            (Key::ArrowRight, NONE, base),
        ]
        .into_iter()
        .enumerate()
        {
            rig.key(key, m);
            let now = param_value(&rig, brightness, &u.name);
            let want = (v + step).clamp(lo, hi);
            let check = |now: f64| {
                assert!(
                    (now - want).abs() < 1e-9 * (hi - lo),
                    "{key:?} with {m:?} stepped {v} to {now}, not {want}"
                );
            };
            check(now);
            rejects("no step", || check(v));
            assert_eq!(
                rig.undo_depth(),
                d0 + k as u32 + 1,
                "a step is not one SetField"
            );
            v = now;
            assert_eq!(rig.app.view.focus.path, element, "the step moved the focus");
        }
        // Esc: back to navigation mode on the same element; again: up one scope.
        rig.key(Key::Escape, NONE);
        assert_eq!(
            (rig.app.view.focus.mode, &rig.app.view.focus.path),
            (NAV, &element),
            "Esc in interaction mode did not return to navigation on the param"
        );
        rig.key(Key::Escape, NONE);
        assert_eq!(
            rig.app.view.focus.path.as_slice(),
            &element[..element.len() - 1],
            "Esc in navigation mode did not go up one scope"
        );
        // Undo, the app's request to the contract's history, walks the steps back.
        for _ in 0..4 {
            rig.app.undo();
            rig.idle(1);
        }
        assert!(
            (param_value(&rig, brightness, &u.name) - v0).abs() < 1e-12,
            "undo did not restore the param"
        );
    }

    /// The ring strokes drawn, `RING_WIDTH` wide, around the focused scope.
    fn rings(rig: &mut Rig) -> Vec<Color32> {
        let place = rig.focus_rect();
        rig.shapes()
            .into_iter()
            .filter_map(|s| match s {
                Shape::Rect(r)
                    if r.stroke.width == crate::explore::breadcrumb::RING_WIDTH
                        && (r.rect.center() - place.center()).length() < 3.0
                        && (r.rect.size() - place.size()).length() < 8.0 =>
                {
                    Some(r.stroke.color)
                }
                _ => None,
            })
            .collect()
    }

    fn hue(c: Color32) -> f32 {
        let [r, g, b] = [c.r(), c.g(), c.b()].map(|v| f32::from(v) / 255.0);
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let d = max - min;
        if d == 0.0 {
            0.0
        } else if max == r {
            60.0 * ((g - b) / d).rem_euclid(6.0)
        } else if max == g {
            60.0 * ((b - r) / d + 2.0)
        } else {
            60.0 * ((r - g) / d + 4.0)
        }
    }

    fn check_orange(c: Color32) {
        assert!((15.0..=45.0).contains(&hue(c)), "{c:?} is not an orange");
    }

    #[test]
    fn mock_keyboard_stain_one_ring_orange_navigating_blue_interacting() {
        let mut rig = Rig::stain(None);
        let blue = rig.h.ctx.global_style().visuals.hyperlink_color;
        // On a node, selected by Enter: one ring, orange; the selection's outline is not a second ring.
        let g = rig.graph();
        let colour = find(&g, NodeKind::Colour)[0];
        let occupant = describe_node(g.node(colour).unwrap())
            .expect("a description")
            .name;
        rig.focus_element("Graph canvas", |l| l.contains(&occupant));
        rig.key(Key::Enter, NONE);
        assert!(selection(&rig).contains(&colour));
        let on_node = rings(&mut rig);
        assert_eq!(
            on_node.len(),
            1,
            "one ring on the selected node: {on_node:?}"
        );
        check_orange(on_node[0]);
        // On a param in interaction mode: one ring, blue.
        let brightness = find(&g, NodeKind::Brightness)[0];
        let name = g.uniforms(brightness).unwrap()[0].name.clone();
        let rects = node_rects(&mut rig);
        rig.click(
            title_point(rect_of(&rects, brightness)),
            PointerButton::Primary,
        );
        rig.focus_element("Preview & node inspector", |l| same(l, &name));
        let nav = rings(&mut rig);
        rig.key(Key::Enter, NONE);
        let interact = rings(&mut rig);
        assert_eq!(
            (nav.len(), interact.len()),
            (1, 1),
            "one ring each: {nav:?} {interact:?}"
        );
        check_orange(nav[0]);
        assert_eq!(
            interact[0], blue,
            "the ring interacting is not hyperlink_color"
        );
        rejects("the blue ring", || check_orange(interact[0]));
    }
}
