//! The graph canvas (render_gui_spec Part II §7, §8; 02_stain.png): the stain graph's nodes as glyph-forward boxes,
//! their typed ports coloured by type, the wires between them, and the gestures of §7: click a node to select it,
//! opening its inspector; click empty canvas to deselect, the inspector showing the graph; drag a marquee to select
//! every node it touches; drag a node to move it, its wires following, a selection moving together; space-drag or
//! middle-drag to pan; scroll to zoom about the pointer; drag from an out-port to wire it, the in-ports that would take
//! the wire highlighted and the rest dimmed, released on empty canvas opening the menu of the nodes that take its type
//! ([`super::palette`]); Delete on the selection.
//!
//! A node's place, the pan and the zoom and the selection are the editor's own state, never the graph's, so none of
//! those gestures is a `SetField`. A wire, a node made from the menu, a
//! Delete and a Restore are edits of the graph: the machine leaves each as an [`Ask`], which the page turns into one
//! `SetField` ([`resolve`]), so it goes through the preset loaded and undo covers it.
//!
//! Delete on `OUT` or the combiner is refused (§4). Delete on a colour or brightness node sets it to None, which is the
//! identity (§13), and draws it ghosted where it was, its Restore putting back what it held (colour_composition §4.1);
//! Delete on any other node, or on a node already None, removes it, its consumers' in-ports reading None.
//!
//! [`Canvas`] holds that state and the gestures as a pure machine of pointer events, which `show` feeds from egui's
//! events, so a scripted sequence of events tests each gesture.

use std::collections::{BTreeMap, BTreeSet};

use eframe::egui::{
    self, pos2, vec2, Align, Color32, Event, FontId, Key, Layout as EguiLayout, MouseWheelUnit,
    PointerButton, Pos2, Rect, RichText, Shape, Stroke, StrokeKind, Ui, UiBuilder, Vec2,
};
use engine::contract::render_state::{Node, NodeId, NodeKind, PortType, StainGraph, Wire};
use engine::contract::set_field::{Edit, RenderField, SetField};
use engine::contract::stain::custom::Status;
use engine::contract::stain::describe::{Description, Shown};
use engine::contract::stain::edit::{apply, Refusal, StainEdit};
use engine::contract::stain::ports::Subtype;

use super::{controls, description, palette, status, tools, Content, View, NODE_IDS, VIEWS};
use crate::keyboard::scopes::ScopeId;
use crate::windows::Keys;

mod add;
mod wires;

pub use add::{Adding, OffPin};
pub use wires::WIRE_HIT;

/// A node's width on the canvas at zoom 1, in points; `OUT`'s is [`OUT_W`] (02_stain.png's, a look choice, R-390).
pub const NODE_W: f32 = 172.0;
/// `OUT`'s width.
pub const OUT_W: f32 = 132.0;
/// A node's title bar's height.
pub const TITLE_H: f32 = 26.0;
/// A port row's height.
pub const ROW_H: f32 = 22.0;
/// The state glyph's row's height.
pub const GLYPH_H: f32 = 28.0;
/// The space below a node's last row.
pub const PAD: f32 = 6.0;
/// A port's radius.
pub const PORT_R: f32 = 5.0;
/// How far the pointer moves, in points, before a press becomes a drag: at most this far it is a click.
pub const DRAG_THRESHOLD: f32 = 3.0;
/// The zoom's bounds.
pub const ZOOM_MIN: f32 = 0.25;
/// See [`ZOOM_MIN`].
pub const ZOOM_MAX: f32 = 3.0;
/// The zoom's change per point scrolled: the zoom is multiplied by `exp(ZOOM_PER_POINT · Δy)`.
pub const ZOOM_PER_POINT: f32 = 0.002;
/// A wheel line's length in points, for a wheel that scrolls by lines.
pub const LINE_POINTS: f32 = 40.0;
/// The grid's spacing at zoom 1.
pub const GRID: f32 = 24.0;
/// The most dots the grid draws along an axis: more than any screen holds at the least spacing.
pub const MAX_DOTS_PER_AXIS: f32 = 4096.0;
/// The most the whole graph is zoomed to fit the canvas.
pub const FRAME_ZOOM: f32 = 1.1;
/// The dot of a stain that compiled.
pub const OK: Color32 = Color32::from_rgb(120, 200, 120);
/// The darkest of a brightness node's ramp glyph, as a fraction of full (a look choice, R-390).
pub const RAMP_DARKEST: f32 = 0.25;
/// A selected node's accent outline's width (§8): apart from the focus ring's, so the two never read as one.
pub const SELECTED_W: f32 = 1.5;
/// The toggle's buttons' height.
pub const TOGGLE_H: f32 = 22.0;
/// How near a port's centre a press or a release lands on it, in points at zoom 1: wider than the port drawn, so a
/// pin is easy to catch.
pub const PORT_HIT: f32 = 9.0;
/// How much a ghosted node's colours keep, and a dimmed port's (a look choice).
pub const GHOST: f32 = 0.35;
/// The wire and port colour of each type (02_stain.png: `field` grey, colour salmon, brightness cyan; a look
/// choice, R-390).
pub fn type_colour(t: PortType) -> Color32 {
    match t {
        PortType::Field => Color32::from_gray(170),
        PortType::Vec3 => Color32::from_rgb(232, 112, 100),
        PortType::F32 => Color32::from_rgb(110, 196, 214),
    }
}

/// The pan and the zoom: a canvas point `p` is drawn at `origin + pan + p · zoom`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zoom {
    /// The offset, in points.
    pub pan: Vec2,
    /// The scale.
    pub zoom: f32,
}

impl Default for Zoom {
    fn default() -> Self {
        Self {
            pan: Vec2::ZERO,
            zoom: 1.0,
        }
    }
}

/// A pointer button the canvas reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    /// The primary button.
    Primary,
    /// The middle button.
    Middle,
}

/// The gesture under way.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Gesture {
    /// None.
    #[default]
    Idle,
    /// A pan: the pointer's last place.
    Pan { last: Pos2 },
    /// A primary press, on a node or on empty canvas: where it began, the pointer's last place once dragging, and
    /// whether it has become a drag.
    Press {
        node: Option<NodeId>,
        origin: Pos2,
        last: Pos2,
        dragging: bool,
    },
    /// A wire dragged from `from`'s out-port, of its type, its loose end at `at`.
    Wire {
        from: NodeId,
        ty: PortType,
        at: Pos2,
    },
    /// A wire grabbed at its head, `from` into in-port `port` of `to`, its loose end at `at`; a press that never
    /// passes [`DRAG_THRESHOLD`] is a click on `to`.
    Detach {
        from: NodeId,
        to: NodeId,
        port: u32,
        ty: PortType,
        origin: Pos2,
        at: Pos2,
    },
    /// A wire dragged off the unwired in-port `port` of `to`, of its type, its loose end at `at`; a press that never
    /// passes [`DRAG_THRESHOLD`] is a click on `to`.
    Reach {
        to: NodeId,
        port: u32,
        ty: PortType,
        origin: Pos2,
        at: Pos2,
    },
}

/// What a drag of the primary button on empty canvas does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    /// Draws a marquee.
    #[default]
    Select,
    /// Pans.
    Pan,
}

/// What is to be shown when the canvas is next drawn, which knows its size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// The whole graph.
    All,
    /// This node, selected, at the canvas's centre.
    Node(NodeId),
    /// The add menu.
    Add,
}

/// What a gesture asks of the graph: [`resolve`] makes each one `SetField`, or says why not.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// Wire `from`'s out-port into `to`'s in-port `port`.
    Wire { from: NodeId, to: NodeId, port: u32 },
    /// Add the node of `entry` at `at` on the canvas, at zoom 1, and wire `from` into its in-port `port`.
    Create {
        from: NodeId,
        entry: palette::Entry,
        port: u32,
        at: Pos2,
    },
    /// Add the node of `entry` at `at` on the canvas, at zoom 1, and wire it into `to`'s in-port `port`.
    Feed {
        entry: palette::Entry,
        to: NodeId,
        port: u32,
        at: Pos2,
    },
    /// Add the node of `entry` at `at` on the canvas, at zoom 1, wired to nothing.
    Add { entry: palette::Entry, at: Pos2 },
    /// Remove the wire into `to`'s in-port `port`.
    Unwire { to: NodeId, port: u32 },
    /// Take `from`'s wire out of in-port `old_port` of `old_to` and into in-port `port` of `to`, as one edit: refused,
    /// the old wire stays.
    Redirect {
        from: NodeId,
        old_to: NodeId,
        old_port: u32,
        to: NodeId,
        port: u32,
    },
    /// Delete these nodes.
    Delete(BTreeSet<NodeId>),
    /// Put back what a removed colour or brightness node held.
    Restore(NodeId),
}

/// What a colour or brightness node held before Delete set it to None: the node, and the wires into it.
#[derive(Clone, Debug, PartialEq)]
pub struct Removed {
    /// The node as it was.
    pub node: Node,
    /// The wires into it.
    pub ins: Vec<Wire>,
}

/// The canvas's own state: the view, the nodes' places, the selection and the gesture under way, and what the
/// gestures ask of the graph.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Canvas {
    /// The pan and the zoom.
    pub view: Zoom,
    /// The tool.
    pub tool: Tool,
    /// What the next frame shows.
    pub look: Option<Look>,
    /// The node whose picture was clicked, and where its list of shaders opens.
    pub choose: Option<(NodeId, Pos2)>,
    /// Each node's place, its top-left corner on the canvas at zoom 1.
    pub positions: BTreeMap<NodeId, Pos2>,
    /// The graph a load asked for, until it is the one drawn.
    pub arriving: Option<StainGraph>,
    /// Each placed node's column.
    columns: BTreeMap<NodeId, usize>,
    /// The selected nodes.
    pub selection: BTreeSet<NodeId>,
    /// The marquee being dragged, in points.
    pub marquee: Option<Rect>,
    /// The edits the gestures ask, not yet made.
    pub asked: Vec<Ask>,
    /// The add menu, when open.
    pub adding: Option<Adding>,
    /// The selected wire, by the node and in-port it feeds; never together with a selected node.
    pub wire_selected: Option<(NodeId, u32)>,
    /// What each colour or brightness node set to None by Delete held.
    pub removed: BTreeMap<NodeId, Removed>,
    /// Why the last edit asked was refused, until the next is made.
    pub note: Option<String>,
    /// While a wire is dragged: the node it is from, and each in-port that would take it (`true`) or not, by node and
    /// port. Asked of the graph's own rules once per drag, so what is highlighted is what is accepted.
    pub targets: Option<(NodeId, Targets)>,
    gesture: Gesture,
}

/// Each in-port, by node and port: whether it would take the wire being dragged.
pub type Targets = BTreeMap<(NodeId, u32), bool>;

/// Which port of a drawn node a point is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PortAt {
    /// The node's out-port, of its type.
    Out(NodeId, PortType),
    /// The node's in-port `port`.
    In(NodeId, u32),
}

/// The column a kind is placed in, left to right in the pipeline's order, and the first row's top in it.
fn column(kind: NodeKind) -> (usize, f32) {
    match kind {
        NodeKind::Source => (0, 64.0),
        NodeKind::Map | NodeKind::Constant | NodeKind::Math | NodeKind::Reroute => (1, 64.0),
        NodeKind::Combiner => (2, 128.0),
        NodeKind::Out => (3, 280.0),
    }
}

/// The columns' left edges, at zoom 1: four fit the canvas at the window's first size.
pub const COLUMNS: [f32; 4] = [16.0, 226.0, 436.0, 640.0];
/// The rows' spacing in a column.
pub const ROW_SPACING: f32 = 180.0;

/// Where a node of `kind` goes when it has no place yet, the `k`th of its column.
pub fn default_position(kind: NodeKind, k: usize) -> Pos2 {
    let (c, top) = column(kind);
    pos2(COLUMNS[c], top + k as f32 * ROW_SPACING)
}

/// The label of in-port `i` of the `of` a node of `kind` described by `d` has: what it is to the image for `OUT`, its
/// name where the source declares its inputs, the word its `@maps` line has for it where that lists them ("colour ·
/// lightness…", the last standing for each past it), else its number.
pub fn port_label(kind: NodeKind, d: &Description, i: usize, of: usize) -> String {
    if kind == NodeKind::Out {
        return "image".to_owned();
    }
    if let Some(p) = d.ports.get(i) {
        return p.label.to_lowercase();
    }
    let maps = d.maps.split(" → ").next().unwrap_or("");
    let words: Vec<&str> = maps.split(" · ").collect();
    match words[..] {
        [_] => {}
        [.., last] if i + 1 >= words.len() && last.ends_with('…') => {
            let last = last.trim_end_matches('…');
            return format!("{last} {}", i + 2 - words.len());
        }
        _ if i < words.len() => return words[i].to_owned(),
        _ => {}
    }
    if of == 1 {
        "in".to_owned()
    } else {
        format!("in {}", i + 1)
    }
}

/// What a port of type `t` carries, in the words the ports read; a field by its subtype `s`.
pub fn flows(t: PortType, s: Option<Subtype>) -> &'static str {
    match (t, s) {
        (PortType::Vec3, _) => "colour",
        (PortType::F32, _) => "value",
        (_, Some(Subtype::Categorical)) => "category",
        (_, Some(Subtype::Scalar)) => "scalar",
        (_, Some(Subtype::Vector)) => "vector",
        (_, Some(Subtype::Point(_))) => "position",
        (PortType::Field, None) => "field",
    }
}

/// Whether a node of `kind` draws a state glyph row (§8): every kind but `OUT`.
fn has_glyph(kind: NodeKind) -> bool {
    kind != NodeKind::Out
}

/// A node's size at zoom 1: its title, its glyph, a row per in-port and one for its out-port.
pub fn size(kind: NodeKind, in_ports: usize) -> Vec2 {
    // The out-port's row is there for every kind but `OUT`, whether or not its occupant gives it a type yet.
    let rows = in_ports + usize::from(kind != NodeKind::Out);
    let glyph = if has_glyph(kind) { GLYPH_H } else { 0.0 };
    let w = if kind == NodeKind::Out { OUT_W } else { NODE_W };
    vec2(w, TITLE_H + glyph + rows as f32 * ROW_H + PAD)
}

/// The y of a node's row `row` (0 the first port row) from its top, at zoom 1.
fn row_y(kind: NodeKind, row: usize) -> f32 {
    let glyph = if has_glyph(kind) { GLYPH_H } else { 0.0 };
    TITLE_H + glyph + (row as f32 + 0.5) * ROW_H
}

/// One node as drawn: its id, its rect in points, its in-ports and its out-port's type.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawn {
    /// The node.
    pub id: NodeId,
    /// Its kind.
    pub kind: NodeKind,
    /// Its rect, in points.
    pub rect: Rect,
    /// Its in-ports' types, in order.
    pub ins: Vec<PortType>,
    /// The node feeding each in-port, in order; none where it is unwired.
    pub sources: Vec<Option<NodeId>>,
    /// What each in-port is given, its type and in words; none where it is unwired.
    pub given: Vec<Option<(PortType, &'static str)>>,
    /// What its out-port gives, in words.
    pub gives: Option<&'static str>,
    /// The type on its out-port: its kind's where it fixes one, else its occupant's; none for `OUT` and for a node
    /// whose occupant gives none.
    pub out: Option<PortType>,
}

impl Drawn {
    /// In-port `i`'s centre.
    pub fn in_port(&self, i: usize, zoom: f32) -> Pos2 {
        pos2(
            self.rect.min.x,
            self.rect.min.y + row_y(self.kind, i) * zoom,
        )
    }

    /// The out-port's centre.
    pub fn out_port(&self, zoom: f32) -> Pos2 {
        pos2(
            self.rect.max.x,
            self.rect.min.y + row_y(self.kind, self.ins.len()) * zoom,
        )
    }

    /// The title bar's rect.
    pub fn title(&self, zoom: f32) -> Rect {
        Rect::from_min_size(self.rect.min, vec2(self.rect.width(), TITLE_H * zoom))
    }
}

impl Canvas {
    /// Gives each node of `g` without a place its default one, in id order within its column, and forgets the places
    /// and the selection of nodes no longer in it. A graph just loaded is placed afresh, as is one with a node in
    /// another column than its id had: ids recur across graphs, so an undone load would keep the other graph's places.
    pub fn place(&mut self, g: &StainGraph) {
        let ids: BTreeSet<NodeId> = g.nodes().map(|n| n.id).collect();
        let columns: BTreeMap<_, _> = g.nodes().map(|n| (n.id, column(n.kind).0)).collect();
        let moved = |(id, c): (&NodeId, &usize)| self.columns.get(id).is_some_and(|was| was != c);
        let arrived = self.arriving.as_ref() == Some(g);
        if arrived || columns.iter().any(moved) {
            self.positions.clear();
        }
        if arrived {
            self.arriving = None;
        }
        self.columns = columns;
        self.positions.retain(|id, _| ids.contains(id));
        self.selection.retain(|id| ids.contains(id));
        self.removed.retain(|id, _| ids.contains(id));
        let wires = g.wires();
        self.wire_selected = self
            .wire_selected
            .filter(|&(to, port)| wires.iter().any(|w| w.to == to && w.port == port));
        let mut counts = [0usize; 4];
        for n in g.nodes() {
            let (c, _) = column(n.kind);
            let k = counts[c];
            counts[c] += 1;
            self.positions
                .entry(n.id)
                .or_insert_with(|| default_position(n.kind, k));
        }
    }

    /// The nodes of `g` as drawn on a canvas whose top-left is `origin`, in id order, the last on top.
    pub fn drawn(&self, g: &StainGraph, origin: Pos2) -> Vec<Drawn> {
        let wires = g.wires();
        let out_of = |id| g.ports_of(id).ok()?.outputs.first().copied();
        g.nodes()
            .filter_map(|n| {
                let at = *self.positions.get(&n.id)?;
                let ins = g.in_ports(n.id).unwrap_or_default();
                let sources: Vec<Option<NodeId>> = (0..ins.len())
                    .map(|i| {
                        wires
                            .iter()
                            .find(|w| w.to == n.id && w.port as usize == i)
                            .map(|w| w.from)
                    })
                    .collect();
                let port = out_of(n.id);
                let out = port.map(|o| o.ty).or(n.kind.output());
                let given = |from: &Option<NodeId>| {
                    let o = out_of((*from)?)?;
                    Some((o.ty, flows(o.ty, o.subtype)))
                };
                let size = size(n.kind, ins.len()) * self.view.zoom;
                let min = origin + self.view.pan + at.to_vec2() * self.view.zoom;
                Some(Drawn {
                    id: n.id,
                    kind: n.kind,
                    rect: Rect::from_min_size(min, size),
                    ins,
                    given: sources.iter().map(given).collect(),
                    sources,
                    gives: out.map(|t| flows(t, port.and_then(|o| o.subtype))),
                    out,
                })
            })
            .collect()
    }

    /// Whether a gesture is under way.
    pub fn busy(&self) -> bool {
        self.gesture != Gesture::Idle
    }

    /// The node under `at`: the topmost whose rect holds it.
    pub fn hit(nodes: &[Drawn], at: Pos2) -> Option<NodeId> {
        nodes
            .iter()
            .rev()
            .find(|d| d.rect.contains(at))
            .map(|d| d.id)
    }

    /// A press of `button` at `at`, `space` held or not, over `nodes`: the middle button, or the primary with Space
    /// held, starts a pan; the primary on a node selects it, unless it is selected already (so a selection drags
    /// together), and on empty canvas starts a click or a marquee. A press during a gesture is ignored.
    pub fn press(&mut self, at: Pos2, button: Button, space: bool, nodes: &[Drawn]) {
        if self.busy() {
            return;
        }
        if button == Button::Middle || space || self.tool == Tool::Pan {
            self.gesture = Gesture::Pan { last: at };
            return;
        }
        self.adding = None;
        self.wire_selected = None;
        match Self::port_at(nodes, at, self.view.zoom) {
            Some(PortAt::Out(from, ty)) => {
                self.gesture = Gesture::Wire { from, ty, at };
                return;
            }
            Some(PortAt::In(to, port)) => {
                if let Some((from, ty)) = Self::head_of(nodes, to, port) {
                    self.gesture = Gesture::Detach {
                        from,
                        to,
                        port,
                        ty,
                        origin: at,
                        at,
                    };
                    return;
                }
                let of = nodes.iter().find(|d| d.id == to);
                if let Some(&ty) = of.and_then(|d| d.ins.get(port as usize)) {
                    self.gesture = Gesture::Reach {
                        to,
                        port,
                        ty,
                        origin: at,
                        at,
                    };
                    return;
                }
            }
            None => {}
        }
        let node = Self::hit(nodes, at);
        if let Some(n) = node {
            if !self.selection.contains(&n) {
                self.selection = BTreeSet::from([n]);
            }
        }
        self.gesture = Gesture::Press {
            node,
            origin: at,
            last: at,
            dragging: false,
        };
    }

    /// The pointer moved to `at`: a pan moves the view; a press past [`DRAG_THRESHOLD`] becomes a drag, moving the
    /// selection with it from a node, or drawing the marquee from empty canvas.
    pub fn moved(&mut self, at: Pos2) {
        let zoom = self.view.zoom;
        match &mut self.gesture {
            Gesture::Idle => {}
            Gesture::Pan { last } => {
                self.view.pan += at - *last;
                *last = at;
            }
            Gesture::Wire { at: end, .. }
            | Gesture::Detach { at: end, .. }
            | Gesture::Reach { at: end, .. } => *end = at,
            Gesture::Press {
                node,
                origin,
                last,
                dragging,
            } => {
                if !*dragging && (at - *origin).length() > DRAG_THRESHOLD {
                    *dragging = true;
                }
                if !*dragging {
                    return;
                }
                match node {
                    Some(_) => {
                        let delta = (at - *last) / zoom;
                        for id in &self.selection {
                            if let Some(p) = self.positions.get_mut(id) {
                                *p += delta;
                            }
                        }
                    }
                    None => self.marquee = Some(Rect::from_two_pos(*origin, at)),
                }
                *last = at;
            }
        }
    }

    /// The pointer released at `at`, over `nodes`: a click on a node selects it alone, a click on empty canvas
    /// deselects, and a marquee selects every node it touches. A wire released on an in-port asks to be wired there;
    /// on empty canvas it opens the menu of the nodes that take its type; anywhere else it snaps back.
    pub fn release(&mut self, at: Pos2, nodes: &[Drawn]) {
        self.moved(at);
        if let Gesture::Wire { from, ty, .. } = self.gesture {
            match Self::port_at(nodes, at, self.view.zoom) {
                Some(PortAt::In(to, port)) => self.asked.push(Ask::Wire { from, to, port }),
                _ if Self::hit(nodes, at).is_none() => self.open_add(at, OffPin::From(from, ty)),
                _ => {}
            }
            self.targets = None;
        }
        if let Gesture::Detach { .. } = self.gesture {
            self.release_detach(at, nodes);
        }
        if let Gesture::Reach {
            to, port, origin, ..
        } = self.gesture
        {
            match Self::port_at(nodes, at, self.view.zoom) {
                _ if (at - origin).length() <= DRAG_THRESHOLD => {
                    self.selection = BTreeSet::from([to]);
                }
                Some(PortAt::Out(from, _)) => self.asked.push(Ask::Wire { from, to, port }),
                None if Self::hit(nodes, at).is_none() => {
                    self.open_add(at, OffPin::Into(to, port));
                }
                _ => {}
            }
        }
        if let Gesture::Press { node, dragging, .. } = self.gesture {
            match (node, dragging) {
                (Some(n), false) => self.selection = BTreeSet::from([n]),
                (None, false) => {
                    self.selection.clear();
                    self.wire_selected = Self::wire_at(nodes, at, self.view.zoom);
                }
                (None, true) => {
                    let marquee = self.marquee.unwrap_or(Rect::NOTHING);
                    self.selection = nodes
                        .iter()
                        .filter(|d| d.rect.intersects(marquee))
                        .map(|d| d.id)
                        .collect();
                }
                (Some(_), true) => {}
            }
        }
        self.marquee = None;
        self.gesture = Gesture::Idle;
    }

    /// The port of `nodes` under `at` at `zoom`: the nearest within [`PORT_HIT`] of its centre, the topmost node's on a
    /// tie. An out-port's centre is on its node's right edge, half outside its rect, so a port is looked for before a
    /// node is.
    pub fn port_at(nodes: &[Drawn], at: Pos2, zoom: f32) -> Option<PortAt> {
        let reach = PORT_HIT * zoom.max(0.5);
        let mut best: Option<(f32, PortAt)> = None;
        for d in nodes.iter().rev() {
            let outs = d.out.map(|t| (d.out_port(zoom), PortAt::Out(d.id, t)));
            let ins = (0..d.ins.len()).filter_map(|i| {
                Some((d.in_port(i, zoom), PortAt::In(d.id, u32::try_from(i).ok()?)))
            });
            for (p, port) in outs.into_iter().chain(ins) {
                let far = (p - at).length();
                if far <= reach && best.is_none_or(|(b, _)| far < b) {
                    best = Some((far, port));
                }
            }
        }
        best.map(|(_, port)| port)
    }

    /// The wire being dragged: the node it is from, its type and its loose end.
    pub fn wiring(&self) -> Option<(NodeId, PortType, Pos2)> {
        match self.gesture {
            Gesture::Wire { from, ty, at } | Gesture::Detach { from, ty, at, .. } => {
                Some((from, ty, at))
            }
            _ => None,
        }
    }

    /// The wire being dragged off an unwired in-port: the node and port, its type and its loose end.
    pub fn reaching(&self) -> Option<(NodeId, u32, PortType, Pos2)> {
        match self.gesture {
            Gesture::Reach {
                to, port, ty, at, ..
            } => Some((to, port, ty, at)),
            _ => None,
        }
    }

    /// Delete pressed: asks to delete the selection.
    pub fn delete(&mut self) {
        if let Some((to, port)) = self.wire_selected {
            self.asked.push(Ask::Unwire { to, port });
        } else if !self.selection.is_empty() {
            self.asked.push(Ask::Delete(self.selection.clone()));
        }
    }

    /// While a wire is dragged from `from` on `g`, each in-port of `g`'s: whether the graph's rules take the wire there
    /// (a wire already there is taken: dropping it again changes nothing).
    pub fn wire_targets(g: &StainGraph, from: NodeId) -> Targets {
        let mut out = BTreeMap::new();
        for n in g.nodes() {
            let ports = g.in_ports(n.id).unwrap_or_default();
            for port in 0..u32::try_from(ports.len()).unwrap_or(0) {
                let edit = StainEdit::Wire {
                    from,
                    to: n.id,
                    port,
                };
                let ok = matches!(apply(g, &edit), Ok(_) | Err(Refusal::NoChange));
                out.insert((n.id, port), ok);
            }
        }
        out
    }

    /// Whether in-port `port` of `to` would take the wire being dragged; none while no wire is.
    pub fn takes(&self, to: NodeId, port: u32) -> Option<bool> {
        self.targets.as_ref()?.1.get(&(to, port)).copied()
    }

    /// A scroll of `dy` points at `at` on a canvas whose top-left is `origin`: the zoom, about `at`, kept within
    /// [`ZOOM_MIN`, `ZOOM_MAX`].
    pub fn scroll(&mut self, origin: Pos2, at: Pos2, dy: f32) {
        let old = self.view.zoom;
        let new = (old * libm::expf(dy * ZOOM_PER_POINT)).clamp(ZOOM_MIN, ZOOM_MAX);
        let from = at - origin;
        self.view.pan = from - (from - self.view.pan) * (new / old);
        self.view.zoom = new;
    }

    /// Shows what was asked for, `nodes` as drawn on the canvas `rect`.
    fn look(&mut self, rect: Rect, nodes: &[Drawn]) {
        let bounds = |on: &dyn Fn(&Drawn) -> bool| {
            let rects = nodes.iter().filter(|d| on(d)).map(|d| d.rect);
            rects.reduce(Rect::union)
        };
        match self.look.take() {
            Some(Look::Add) => {
                let at = pos2(rect.center().x - 170.0, rect.min.y + rect.height() / 3.0);
                self.open_add(at, OffPin::None);
            }
            Some(Look::Node(id)) => {
                if let Some(at) = bounds(&|d| d.id == id) {
                    self.selection = BTreeSet::from([id]);
                    self.view.pan += rect.center() - at.center();
                }
            }
            Some(Look::All) => {
                let Some(b) = bounds(&|_| true) else {
                    return;
                };
                let old = self.view.zoom;
                let room = rect.size() - vec2(60.0, 80.0);
                let fit = (room.x / b.width()).min(room.y / b.height()) * old;
                let zoom = fit.clamp(ZOOM_MIN, FRAME_ZOOM);
                // The bounds' centre on the canvas at zoom 1 goes to the middle of `rect`.
                let centre = (b.center() - rect.min - self.view.pan) / old;
                self.view.pan = rect.size() / 2.0 - centre * zoom;
                self.view.zoom = zoom;
            }
            None => {}
        }
    }

    /// Pans the least that brings `rect` inside `within`, when it fits: the focus's scroll to a node.
    pub fn reveal(&mut self, rect: Rect, within: Rect) {
        // `a` moves the low edge to the view's, `b` the high edge: the least of the two that fits, none when it is in
        // view already, and the low edge's when it cannot fit.
        let shift = |lo: f32, hi: f32, min: f32, max: f32| {
            let (a, b) = (min - lo, max - hi);
            0.0_f32.max(a).min(b).max(a)
        };
        self.view.pan += vec2(
            shift(rect.min.x, rect.max.x, within.min.x, within.max.x),
            shift(rect.min.y, rect.max.y, within.min.y, within.max.y),
        );
    }
}

/// The graph a `SetField` from [`apply`] writes.
fn written(edit: SetField) -> Option<StainGraph> {
    match edit.edit {
        Edit::Render(RenderField::StainGraph(g)) => Some(g),
        _ => None,
    }
}

/// `edit` applied to `g`: the graph after it; `g` as it is where the edit changes nothing; why not where it is refused.
fn step(g: &StainGraph, edit: &StainEdit) -> Result<StainGraph, String> {
    match apply(g, edit) {
        Ok(e) => written(e).ok_or_else(|| "the edit writes no graph".to_owned()),
        Err(Refusal::NoChange) => Ok(g.clone()),
        Err(why) => Err(short(&why)),
    }
}

/// Why an edit was refused, in a few words, for the canvas's foot.
fn short(why: &Refusal) -> String {
    match why {
        Refusal::FixedSingleton { .. } => "OUT stays".to_owned(),
        Refusal::Cycle { .. } => "would loop".to_owned(),
        Refusal::NoNode(_) | Refusal::NoPort { .. } => "no such port".to_owned(),
        other => other.to_string(),
    }
}

/// Whether node `n` is drawn ghosted: a colour or brightness node holding None (colour_composition §4.1).
pub fn ghosted(n: &Node) -> bool {
    n.kind == NodeKind::Map && palette::holds_none(n)
}

/// Whether ghosted node `n` can be restored: the canvas holds what it held, of its kind.
pub fn restorable(canvas: &Canvas, n: &Node) -> bool {
    ghosted(n)
        && canvas
            .removed
            .get(&n.id)
            .is_some_and(|r| r.node.kind == n.kind)
}

/// The name of what Restore would put back in ghosted node `n`, as its description reads it; none where nothing is kept.
pub fn restores_to(canvas: &Canvas, n: &Node) -> Option<String> {
    let r = canvas
        .removed
        .get(&n.id)
        .filter(|_| restorable(canvas, n))?;
    engine::contract::stain::describe::describe_node(&r.node)
        .ok()
        .map(|d| d.name)
}

/// Makes `ask` on `g` one `SetField`, keeping what the canvas must know of it: the place and selection of a node made,
/// what a node set to None held. None where it changes nothing; refused, the canvas's note says why and the graph is
/// as it was.
pub fn resolve(ask: Ask, g: &StainGraph, canvas: &mut Canvas) -> Option<SetField> {
    let mut removed = Vec::new();
    let mut made = None;
    let mut beside = None;
    let mut partly = None;
    let next = match &ask {
        Ask::Wire { from, to, port } => step(
            g,
            &StainEdit::Wire {
                from: *from,
                to: *to,
                port: *port,
            },
        ),
        Ask::Create {
            from,
            entry,
            port,
            at,
        } => {
            // Through a map where the wire cannot feed the node itself: the map first, then the node beside it.
            let through = entry.through.as_ref().map(|map| {
                let (added, map) = add(g, map)?;
                let next = wired(&added, *from, map, 0)?;
                Ok::<_, String>((next, map))
            });
            let (before, from, at) = match through.transpose() {
                Err(why) => return refuse(canvas, why),
                Ok(Some((next, map))) => {
                    beside = Some((map, *at));
                    (next, map, *at + vec2(NODE_W + GRID, 0.0))
                }
                Ok(None) => (g.clone(), *from, *at),
            };
            add(&before, entry).and_then(|(added, id)| {
                made = Some((id, at));
                wired(&added, from, id, *port)
            })
        }
        Ask::Feed {
            entry,
            to,
            port,
            at,
        } => add(g, entry).and_then(|(added, id)| {
            made = Some((id, *at));
            wired(&added, id, *to, *port)
        }),
        Ask::Add { entry, at } => add(g, entry).map(|(next, id)| {
            made = Some((id, *at));
            next
        }),
        Ask::Unwire { to, port } => step(
            g,
            &StainEdit::Unwire {
                to: *to,
                port: *port,
            },
        ),
        Ask::Redirect {
            from,
            old_to,
            old_port,
            to,
            port,
        } => step(
            g,
            &StainEdit::Unwire {
                to: *old_to,
                port: *old_port,
            },
        )
        .and_then(|open| {
            step(
                &open,
                &StainEdit::Wire {
                    from: *from,
                    to: *to,
                    port: *port,
                },
            )
        }),
        Ask::Delete(ids) => {
            let mut next = g.clone();
            let mut refused = Vec::new();
            for &id in ids {
                let Some(n) = next.node(id).cloned() else {
                    continue;
                };
                // The plan is unclear here (§7 deletes a node; colour_composition §4.1 sets a removed colour or
                // brightness to None); chose None first and removal on a second Delete, so a free graph never collects
                // ghosts it cannot clear.
                let done = if n.kind == NodeKind::Map && !palette::holds_none(&n) {
                    let ins: Vec<Wire> = next.wires().into_iter().filter(|w| w.to == id).collect();
                    let unramped = match n.ramp {
                        Some(_) => step(
                            &next,
                            &StainEdit::Ramp {
                                node: id,
                                ramp: None,
                            },
                        ),
                        None => Ok(next.clone()),
                    };
                    unramped
                        .and_then(|u| step(&u, &palette::to_none(id)))
                        .inspect(|_| {
                            removed.push((id, Removed { node: n, ins }));
                        })
                } else {
                    step(&next, &StainEdit::Delete { node: id })
                };
                match done {
                    Ok(g) => next = g,
                    Err(why) => refused.push(why),
                }
            }
            match refused.is_empty() {
                true => Ok(next),
                // The rest are deleted: one refused node does not keep the others.
                false if next != *g => {
                    partly = Some(refused.join("; "));
                    Ok(next)
                }
                false => Err(refused.join("; ")),
            }
        }
        Ask::Restore(id) => {
            let r = g
                .node(*id)
                .filter(|n| restorable(canvas, n))
                .and(canvas.removed.get(id))
                .cloned();
            match r {
                None => Err("nothing to restore".to_owned()),
                Some(r) => restore(g, &r),
            }
        }
    };
    let next = match next {
        Ok(next) => next,
        Err(why) => return refuse(canvas, why),
    };
    canvas.note = partly;
    canvas.wire_selected = None;
    if next == *g {
        return None;
    }
    for (id, r) in removed {
        canvas.removed.insert(id, r);
    }
    canvas.positions.extend(beside);
    if let Some((id, at)) = made {
        canvas.positions.insert(id, at);
        canvas.selection = BTreeSet::from([id]);
    }
    Some(SetField {
        edit: Edit::Render(RenderField::StainGraph(next)),
        no_history: false,
    })
}

/// Notes on the canvas why an edit was refused.
fn refuse(canvas: &mut Canvas, why: String) -> Option<SetField> {
    canvas.note = Some(why);
    None
}

/// `g` with `from` wired into in-port `port` of `to`.
fn wired(g: &StainGraph, from: NodeId, to: NodeId, port: u32) -> Result<StainGraph, String> {
    step(g, &StainEdit::Wire { from, to, port })
}

/// `g` with a node of `entry` added, and its id.
fn add(g: &StainGraph, entry: &palette::Entry) -> Result<(StainGraph, NodeId), String> {
    let edit = StainEdit::Add {
        kind: entry.kind,
        occupant: entry.occupant.clone(),
    };
    let added = step(g, &edit)?;
    let id = added
        .nodes()
        .map(|n| n.id)
        .max()
        .filter(|id| g.node(*id).is_none());
    Ok((added, id.ok_or_else(|| "not added".to_owned())?))
}

/// `g` with node `r.node.id` holding again what `r` says it held: its occupant, params and ramp, and each wire into it
/// whose source is still in the graph and still takes it.
fn restore(g: &StainGraph, r: &Removed) -> Result<StainGraph, String> {
    let id = r.node.id;
    let mut next = g.clone();
    next.set_occupant_with(id, r.node.occupant.clone(), &r.node.params)
        .map_err(|e| e.to_string())?;
    if r.node.ramp.is_some() {
        next = step(
            &next,
            &StainEdit::Ramp {
                node: id,
                ramp: r.node.ramp.clone(),
            },
        )?;
    }
    for w in &r.ins {
        let wire = StainEdit::Wire {
            from: w.from,
            to: id,
            port: w.port,
        };
        // A wire whose source has gone, or that the graph no longer takes, is left out: the port reads None.
        if let Ok(wired) = step(&next, &wire) {
            next = wired;
        }
    }
    Ok(next)
}

/// A kind as a node's title reads it.
pub fn kind_name(kind: NodeKind) -> &'static str {
    match kind {
        NodeKind::Out => "OUT",
        other => engine::render::assemble::Kind::from(other).name(),
    }
}

/// A node's title: its kind and its description's name, as the breadcrumb and the inspector read it.
pub fn title(kind: NodeKind, d: &Description) -> String {
    format!("{} · {}", kind_name(kind), d.name)
}

/// Feeds the frame's pointer events on `rect` to `canvas`: presses inside it, off `toggles` and on its own layer;
/// every move and release, so a drag goes on past its edge; and the wheel over it. Delete or Backspace, while no text
/// is being typed and the pointer is over the canvas or the focus on one of its nodes (`focused`), deletes the
/// selection, and A opens the add menu; a tool's own key is its click.
fn gestures(
    ui: &Ui,
    rect: Rect,
    toggles: Rect,
    canvas: &mut Canvas,
    nodes: &[Drawn],
    focused: bool,
    clicked: &mut Vec<ScopeId>,
) {
    let (events, space, hover) = ui.input(|i| {
        (
            i.events.clone(),
            i.key_down(Key::Space),
            i.pointer.latest_pos(),
        )
    });
    let ctx = ui.ctx();
    // Don't read Delete while a field has the keys: Backspace in the filter or the code would delete nodes.
    let typing = ctx.egui_wants_keyboard_input();
    let ours = |p: Pos2| {
        rect.contains(p)
            && !toggles.contains(p)
            && ctx.layer_id_at(p).is_none_or(|l| l == ui.layer_id())
    };
    let mut at = hover;
    for event in events {
        match event {
            Event::PointerMoved(p) => {
                at = Some(p);
                canvas.moved(p);
            }
            Event::PointerButton {
                pos,
                button: PointerButton::Secondary,
                pressed: true,
                ..
            } if ours(pos) => canvas.right_click(pos, nodes),
            Event::PointerButton {
                pos,
                button,
                pressed: true,
                ..
            } if ours(pos) => {
                let button = match button {
                    PointerButton::Primary => Button::Primary,
                    PointerButton::Middle => Button::Middle,
                    _ => continue,
                };
                canvas.press(pos, button, space, nodes);
            }
            Event::PointerButton {
                pos,
                pressed: false,
                button: PointerButton::Primary | PointerButton::Middle,
                ..
            } => canvas.release(pos, nodes),
            Event::MouseWheel { unit, delta, .. } => {
                let Some(p) = at.filter(|p| ours(*p)) else {
                    continue;
                };
                let dy = match unit {
                    MouseWheelUnit::Point => delta.y,
                    MouseWheelUnit::Line => delta.y * LINE_POINTS,
                    MouseWheelUnit::Page => delta.y * rect.height(),
                };
                canvas.scroll(rect.min, p, dy);
            }
            Event::Key {
                key: Key::Delete | Key::Backspace,
                pressed: true,
                ..
            } if !typing && (focused || at.is_some_and(ours)) => canvas.delete(),
            Event::Key {
                key: Key::A,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } if !typing && modifiers.is_none() && (focused || at.is_some_and(ours)) => {
                let at = at.filter(|p| ours(*p)).unwrap_or(rect.center());
                canvas.open_add(at, OffPin::None);
            }
            Event::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } if !typing && modifiers.is_none() && (focused || at.is_some_and(ours)) => {
                clicked.extend(match key {
                    Key::V => Some(tools::SELECT),
                    Key::H => Some(tools::PAN),
                    Key::F => Some(tools::FRAME),
                    Key::Backtick => Some(tools::CONSOLE),
                    _ => None,
                });
            }
            _ => {}
        }
    }
}

/// What the canvas draws from: the graph, the content, and the editor's state.
pub struct Frame<'a> {
    /// The graph.
    pub graph: &'a StainGraph,
    /// The content, for the code views.
    pub content: Option<&'a Content>,
    /// The view the toggle shows.
    pub view: &'a mut View,
    /// The canvas's state.
    pub canvas: &'a mut Canvas,
}

/// Draws the canvas in `rect`: its toggle, and the graph or the code its toggle shows. The controls clicked are pushed
/// to `clicked`, for the one path a click and Enter share.
pub fn show(
    ui: &mut Ui,
    rect: Rect,
    frame: &mut Frame<'_>,
    keys: &mut Keys<'_>,
    clicked: &mut Vec<ScopeId>,
) {
    let visuals = ui.visuals().clone();
    ui.painter()
        .rect_filled(rect, 0.0, visuals.extreme_bg_color);
    let mut own = ui.new_child(UiBuilder::new().max_rect(rect).id_salt("stain_canvas"));
    own.set_clip_rect(rect.intersect(ui.clip_rect()));
    let toggles = toggle(&mut own, rect, *frame.view, keys, clicked);
    match frame.view {
        View::Graph => graph(&mut own, rect, toggles, frame, keys, clicked),
        View::Pipeline => {
            let text = frame.content.map_or("", |c| c.pipeline.as_str());
            let below = Rect::from_min_max(pos2(rect.min.x, toggles.max.y), rect.max).shrink(12.0);
            let mut code = own.new_child(UiBuilder::new().max_rect(below));
            egui::ScrollArea::both()
                .id_salt("stain_canvas_code")
                .auto_shrink(false)
                .show(&mut code, |ui| super::code_view::code(ui, text));
        }
    }
}

/// Draws the `Graph · Pipeline WGSL` toggle at the canvas's top right; returns its rect.
fn toggle(
    ui: &mut Ui,
    rect: Rect,
    view: View,
    keys: &mut Keys<'_>,
    clicked: &mut Vec<ScopeId>,
) -> Rect {
    let bar = Rect::from_min_max(
        pos2(rect.min.x, rect.min.y + 8.0),
        pos2(rect.max.x - 12.0, rect.min.y + 8.0 + TOGGLE_H),
    );
    let mut row = ui.new_child(
        UiBuilder::new()
            .max_rect(bar)
            .layout(EguiLayout::right_to_left(Align::Center)),
    );
    let mut used = Rect::NOTHING;
    for (id, this, label) in VIEWS.iter().rev() {
        let response = row.add(egui::Button::selectable(view == *this, *label));
        if response.clicked() {
            clicked.push(id);
        }
        keys.place(id, &response);
        used = used.union(response.rect);
    }
    used
}

/// Draws the graph view: the grid, the wires, the nodes, the wire being dragged and the marquee, after the frame's
/// gestures; then the menu, if open, and why the last edit was refused.
fn graph(
    ui: &mut Ui,
    rect: Rect,
    toggles: Rect,
    frame: &mut Frame<'_>,
    keys: &mut Keys<'_>,
    clicked: &mut Vec<ScopeId>,
) {
    let g = frame.graph;
    let canvas = &mut *frame.canvas;
    canvas.place(g);
    canvas.look(rect, &canvas.drawn(g, rect.min));
    let nodes = canvas.drawn(g, rect.min);
    let focused = nodes
        .iter()
        .any(|d| node_scope(d.id).is_some_and(|s| keys.focused.as_deref() == Some(s)));
    gestures(ui, rect, toggles, canvas, &nodes, focused, clicked);
    match canvas.wiring() {
        Some((from, ..)) if canvas.targets.as_ref().is_none_or(|(f, _)| *f != from) => {
            canvas.targets = Some((from, Canvas::wire_targets(g, from)));
        }
        Some(_) => {}
        None => canvas.targets = None,
    }
    // The focus's scroll: a node the focus lands on is brought into view.
    if let Some(d) = nodes
        .iter()
        .find(|d| keys.focused.as_deref() == node_scope(d.id))
    {
        canvas.reveal(d.rect, rect.shrink(8.0));
    }
    let nodes = canvas.drawn(g, rect.min);
    let zoom = canvas.view.zoom;
    let painter = ui.painter().clone();
    let visuals = ui.visuals().clone();
    // The grid: dots every GRID points of the canvas.
    let dot = visuals.widgets.noninteractive.bg_stroke.color;
    for p in grid_dots(rect, canvas.view) {
        painter.circle_filled(p, 1.0, dot);
    }
    // The wires, under the nodes, from each out-port to the in-port it feeds, in the colour of what it
    // carries: a value wired to a colour is a value until it is in.
    for w in g.wires() {
        let (Some(from), Some(to)) = (
            nodes.iter().find(|d| d.id == w.from),
            nodes.iter().find(|d| d.id == w.to),
        ) else {
            continue;
        };
        let port = w.port as usize;
        let Some(t) = from.out.filter(|_| port < to.ins.len()) else {
            continue;
        };
        if canvas.detaching() == Some((w.to, w.port)) {
            continue;
        }
        let curve = wire(from.out_port(zoom), to.in_port(port, zoom), zoom);
        if canvas.wire_selected == Some((w.to, w.port)) {
            painter.add(Shape::CubicBezier(
                egui::epaint::CubicBezierShape::from_points_stroke(
                    curve,
                    false,
                    Color32::TRANSPARENT,
                    Stroke::new(
                        wire_width(zoom) + 4.0,
                        visuals.selection.stroke.color.gamma_multiply(0.6),
                    ),
                ),
            ));
        }
        painter.add(Shape::CubicBezier(
            egui::epaint::CubicBezierShape::from_points_stroke(
                curve,
                false,
                Color32::TRANSPARENT,
                Stroke::new(wire_width(zoom), type_colour(t)),
            ),
        ));
    }
    let wires = g.wires();
    for d in &nodes {
        let Some(n) = g.node(d.id) else {
            continue;
        };
        let state = NodeState {
            selected: canvas.selection.contains(&d.id),
            ghost: ghosted(n),
            restore: restorable(canvas, n),
            wired: (0..d.ins.len())
                .map(|i| wires.iter().any(|w| w.to == d.id && w.port as usize == i))
                .collect(),
            takes: (0..d.ins.len())
                .map(|i| canvas.takes(d.id, u32::try_from(i).unwrap_or(u32::MAX)))
                .collect(),
        };
        match node(ui, &painter, frame.content, n, d, zoom, &state) {
            Some(_) if state.restore => canvas.asked.push(Ask::Restore(d.id)),
            Some(at) => canvas.choose = Some((d.id, at)),
            None => {}
        }
        if let Some(scope) = node_scope(d.id) {
            keys.keyboard.place(scope, d.rect.intersect(rect));
        }
    }
    // The wire being dragged, from its out-port to the pointer.
    if let Some((from, ty, at)) = canvas.wiring() {
        if let Some(d) = nodes.iter().find(|d| d.id == from) {
            painter.add(Shape::CubicBezier(
                egui::epaint::CubicBezierShape::from_points_stroke(
                    wire(d.out_port(zoom), at, zoom),
                    false,
                    Color32::TRANSPARENT,
                    Stroke::new(wire_width(zoom), type_colour(ty)),
                ),
            ));
        }
    }
    if let Some((to, port, ty, at)) = canvas.reaching() {
        if let Some(d) = nodes.iter().find(|d| d.id == to) {
            let curve = wire(at, d.in_port(port as usize, zoom), zoom);
            let stroke = Stroke::new(wire_width(zoom), type_colour(ty));
            painter.add(Shape::CubicBezier(
                egui::epaint::CubicBezierShape::from_points_stroke(
                    curve,
                    false,
                    Color32::TRANSPARENT,
                    stroke,
                ),
            ));
        }
    }
    if let Some(m) = canvas.marquee {
        painter.rect(
            m,
            0.0,
            visuals.selection.bg_fill.gamma_multiply(0.25),
            Stroke::new(1.0, visuals.selection.stroke.color),
            StrokeKind::Inside,
        );
    }
    if let Some(c) = frame.content {
        add::show(ui, rect, g, c, canvas);
    }
    type_key(&painter, &visuals, rect);
    if let Some(note) = &canvas.note {
        refused(&painter, &visuals, rect, note);
    }
}

/// The grid's dots on `rect` under `view`: every [`GRID`] points of the canvas, from the pan's offset, each inside
/// `rect`'s right and bottom edges; none once they would be closer than 6 points.
pub fn grid_dots(rect: Rect, view: Zoom) -> Vec<Pos2> {
    let step = GRID * view.zoom;
    let mut dots = Vec::new();
    if step < 6.0 {
        return dots;
    }
    let start = rect.min + vec2(view.pan.x.rem_euclid(step), view.pan.y.rem_euclid(step));
    // Counted, not walked to the edge: each axis's dots up to the edge, never more than a screen could hold, so no
    // step can run away (a walked loop whose step went the wrong way grew without end under the mutants run).
    let count =
        |from: f32, to: f32| ((to - from) / step).ceil().clamp(0.0, MAX_DOTS_PER_AXIS) as usize;
    for j in 0..count(start.y, rect.max.y) {
        for i in 0..count(start.x, rect.max.x) {
            dots.push(pos2(start.x + i as f32 * step, start.y + j as f32 * step));
        }
    }
    dots
}

/// A wire's Bézier from the out-port at `a` to the in-port at `b`: out and in horizontally, bent by half their
/// horizontal distance, at least 30 points of the canvas.
pub fn wire(a: Pos2, b: Pos2, zoom: f32) -> [Pos2; 4] {
    let bend = ((b.x - a.x).abs() * 0.5).max(30.0 * zoom);
    [a, a + vec2(bend, 0.0), b - vec2(bend, 0.0), b]
}

/// A wire's width at `zoom`: 2 points of the canvas, never under 1.
pub fn wire_width(zoom: f32) -> f32 {
    2.0 * zoom.max(0.5)
}

/// Node `id`'s keyboard scope, while the pool holds one for it.
pub fn node_scope(id: NodeId) -> Option<ScopeId> {
    NODE_IDS.get(id.0 as usize).copied()
}

/// The types of the type key, by the names it gives them.
pub const TYPES: [(&str, PortType); 3] = [
    ("field", PortType::Field),
    ("colour", PortType::Vec3),
    ("value", PortType::F32),
];

/// The colours of the ports' types, named along the canvas's foot.
fn type_key(painter: &egui::Painter, visuals: &egui::Visuals, rect: Rect) {
    let (mut x, y) = (rect.min.x + 12.0, rect.max.y - 14.0);
    for (name, t) in TYPES {
        painter.circle_filled(pos2(x + 4.0, y), 4.0, type_colour(t));
        let drawn = painter.text(
            pos2(x + 12.0, y),
            egui::Align2::LEFT_CENTER,
            name,
            FontId::monospace(11.0),
            visuals.weak_text_color(),
        );
        x = drawn.max.x + 12.0;
    }
}

/// Why the last edit was refused, above the canvas's foot.
fn refused(painter: &egui::Painter, visuals: &egui::Visuals, rect: Rect, note: &str) {
    let ink = visuals.warn_fg_color;
    let text = painter.layout_no_wrap(note.to_owned(), FontId::proportional(12.0), ink);
    let at = rect.left_bottom() + vec2(12.0, -32.0 - text.size().y);
    let ground = Rect::from_min_size(at, text.size()).expand2(vec2(8.0, 4.0));
    painter.rect(
        ground,
        3.0,
        visuals.window_fill,
        visuals.widgets.noninteractive.bg_stroke,
        StrokeKind::Inside,
    );
    painter.galley(at, text, ink);
}

/// How a node is drawn beyond its graph: selected, ghosted, restorable, each in-port wired or not, and, while a wire
/// is dragged, whether each would take it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NodeState {
    /// Selected: the accent outline.
    pub selected: bool,
    /// A colour or brightness holding None: drawn ghosted.
    pub ghost: bool,
    /// Ghosted, with what it held kept: its Restore drawn.
    pub restore: bool,
    /// Each in-port, wired or not: an unwired one reads None.
    pub wired: Vec<bool>,
    /// Each in-port, while a wire is dragged: whether it would take it.
    pub takes: Vec<Option<bool>>,
}

/// Draws node `d`: its box, its title, its state glyph, its ports and their labels, and the accent outline when
/// selected (§8); ghosted, in faded colours with None for its name and its Restore in place of its glyph. Returns
/// where a list opens under its glyph or its Restore, once that is clicked.
fn node(
    ui: &mut Ui,
    painter: &egui::Painter,
    content: Option<&Content>,
    n: &Node,
    d: &Drawn,
    zoom: f32,
    state: &NodeState,
) -> Option<Pos2> {
    let shown = description(content, n);
    let visuals = &ui.visuals().clone();
    let fade = |c: Color32| {
        if state.ghost {
            c.gamma_multiply(GHOST)
        } else {
            c
        }
    };
    let r = d.rect;
    let fill = match state.ghost {
        true => visuals.extreme_bg_color,
        false => visuals.window_fill,
    };
    painter.rect_filled(r, 3.0 * zoom, fill);
    let mut wrong = content
        .into_iter()
        .flat_map(|c| status::of_node(c, n.id))
        .peekable();
    let stroke = if state.selected {
        Stroke::new(SELECTED_W, visuals.selection.stroke.color)
    } else if wrong.peek().is_some() {
        Stroke::new(SELECTED_W, visuals.error_fg_color)
    } else {
        let s = visuals.widgets.noninteractive.bg_stroke;
        Stroke::new(s.width, fade(s.color))
    };
    painter.rect_stroke(r, 3.0 * zoom, stroke, StrokeKind::Inside);
    let mut foot = r.left_bottom() + vec2(0.0, 4.0 * zoom);
    for said in wrong {
        let font = FontId::proportional(11.0 * zoom);
        let ink = visuals.error_fg_color;
        let text = painter.layout(said.to_owned(), font, ink, r.width());
        let below = foot + vec2(0.0, text.size().y);
        painter.galley(foot, text, ink);
        foot = below;
    }
    let title_rect = d.title(zoom);
    painter.line_segment(
        [title_rect.left_bottom(), title_rect.right_bottom()],
        visuals.widgets.noninteractive.bg_stroke,
    );
    let size = 13.0 * zoom;
    let mut job = egui::text::LayoutJob::default();
    job.append(
        &format!("{} · ", kind_name(n.kind)),
        0.0,
        egui::TextFormat::simple(FontId::proportional(size), visuals.weak_text_color()),
    );
    let name = if state.ghost {
        "None"
    } else {
        shown.name.as_str()
    };
    job.append(
        name,
        0.0,
        egui::TextFormat::simple(
            FontId::proportional(size),
            fade(visuals.strong_text_color()),
        ),
    );
    let mut label = title_rect.shrink2(vec2(10.0 * zoom, 0.0));
    if let Some(status) = content.and_then(|c| c.status.get(&n.id)) {
        let (mark, colour, why) = status_mark(*status, visuals);
        let at = Rect::from_min_max(pos2(label.max.x - 16.0 * zoom, label.min.y), label.max);
        label.max.x = at.min.x;
        let text = RichText::new(mark).size(size).color(colour);
        ui.put(at, egui::Label::new(text).selectable(false))
            .on_hover_text(why);
    }
    ui.put(label, egui::Label::new(job).selectable(false).truncate());
    let mut pressed = None;
    if has_glyph(n.kind) {
        let glyph = Rect::from_min_size(
            pos2(r.min.x + 12.0 * zoom, title_rect.max.y + 5.0 * zoom),
            vec2(r.width() - 24.0 * zoom, GLYPH_H * zoom - 10.0 * zoom),
        );
        if state.restore {
            let button = egui::Button::new(RichText::new("Restore").size(12.0 * zoom));
            pressed = ui.put(glyph, button).clicked().then(|| glyph.left_bottom());
        } else if !state.ghost {
            state_glyph(painter, visuals, &shown, glyph, zoom);
            let id = ui.id().with(("glyph", n.id));
            let face = ui
                .interact(glyph, id, egui::Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            face.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, &shown.name)
            });
            pressed = face.clicked().then(|| glyph.left_bottom());
        }
    }
    let font = FontId::proportional(12.0 * zoom);
    for i in 0..d.ins.len() {
        let label = port_label(n.kind, &shown, i, d.ins.len());
        let p = d.in_port(i, zoom);
        let colour = fade(type_colour(d.given[i].map_or(d.ins[i], |g| g.0)));
        match state.takes.get(i).copied().flatten() {
            Some(true) => {
                painter.circle_filled(p, PORT_R * zoom * 1.4, colour);
                painter.circle_stroke(
                    p,
                    PORT_R * zoom * 1.4 + 2.0,
                    Stroke::new(1.5, visuals.selection.stroke.color),
                );
            }
            Some(false) => {
                painter.circle_filled(p, PORT_R * zoom, colour.gamma_multiply(GHOST));
            }
            None => {
                painter.circle_filled(p, PORT_R * zoom, colour);
            }
        }
        let text = match state.wired.get(i) {
            Some(false) => format!("{label} · None"),
            _ => label,
        };
        painter.text(
            p + vec2(12.0 * zoom, 0.0),
            egui::Align2::LEFT_CENTER,
            text,
            font.clone(),
            fade(visuals.text_color()),
        );
        if let Some((_, given)) = d.given[i] {
            painter.text(
                pos2(r.max.x - 12.0 * zoom, p.y),
                egui::Align2::RIGHT_CENTER,
                given,
                font.clone(),
                fade(visuals.weak_text_color()),
            );
        }
    }
    if let Some(t) = d.out {
        let p = d.out_port(zoom);
        painter.circle_filled(p, PORT_R * zoom, fade(type_colour(t)));
        painter.text(
            p - vec2(12.0 * zoom, 0.0),
            egui::Align2::RIGHT_CENTER,
            d.gives.unwrap_or_default(),
            font,
            fade(visuals.weak_text_color()),
        );
    }
    pressed
}

/// The mark beside a node's title for its compile status, its colour, and what it means.
pub fn status_mark(
    status: Status,
    visuals: &egui::Visuals,
) -> (&'static str, Color32, &'static str) {
    match status {
        Status::Failed => (
            "✘",
            visuals.error_fg_color,
            "its code does not compile: it is drawn at its last valid code",
        ),
        Status::Compiling => ("…", visuals.weak_text_color(), "its code is compiling"),
        Status::Valid => ("✔", visuals.weak_text_color(), "its code compiled"),
    }
}

/// The state glyph (§8), the description's: its name on a dropdown's face, its colour chips, a ramp from full to its
/// darkest, its gradient, its name, or nothing.
fn state_glyph(
    painter: &egui::Painter,
    visuals: &egui::Visuals,
    d: &Description,
    rect: Rect,
    zoom: f32,
) {
    let font = FontId::proportional(12.0 * zoom);
    match &d.glyph {
        Shown::None => {}
        Shown::Dropdown => {
            painter.rect_filled(rect, 2.0, visuals.widgets.inactive.bg_fill);
            painter.text(
                rect.left_center() + vec2(8.0 * zoom, 0.0),
                egui::Align2::LEFT_CENTER,
                &d.name,
                font.clone(),
                visuals.text_color(),
            );
            painter.text(
                rect.right_center() - vec2(8.0 * zoom, 0.0),
                egui::Align2::RIGHT_CENTER,
                "▾",
                font,
                visuals.text_color(),
            );
        }
        Shown::Swatches(chips) => {
            let w = rect.width() / chips.len() as f32;
            for (i, s) in chips.iter().enumerate() {
                let chip = Rect::from_min_size(
                    pos2(rect.min.x + i as f32 * w, rect.min.y),
                    vec2(w - 1.0, rect.height()),
                );
                painter.rect_filled(chip, 0.0, controls::colour(s.rgb));
            }
        }
        Shown::Gradient(stops) => controls::gradient(painter, rect, stops),
        Shown::Ramp => {
            let steps = 24;
            let w = rect.width() / steps as f32;
            for i in 0..steps {
                let f = i as f32 / (steps - 1) as f32;
                let v = (255.0 * (1.0 - f * (1.0 - RAMP_DARKEST))).round() as u8;
                let chip = Rect::from_min_size(
                    pos2(rect.min.x + i as f32 * w, rect.min.y),
                    vec2(w + 0.5, rect.height()),
                );
                painter.rect_filled(chip, 0.0, Color32::from_gray(v));
            }
        }
        Shown::Name => {
            painter.text(
                rect.left_center(),
                egui::Align2::LEFT_CENTER,
                &d.name,
                font,
                visuals.weak_text_color(),
            );
        }
    }
}
