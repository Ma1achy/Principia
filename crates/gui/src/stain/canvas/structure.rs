//! What a person does to the layout of a stain and to several of its nodes at once: selecting, moving, collapsing,
//! framing with comments, copying and pasting. Each edit is an [`Ask`], so it saves with the stain and undo covers it.

use engine::contract::stain::layout::{Clip, Comment, CommentId, Point};
use serde_json::{json, Value};

use super::*;

/// A comment's title bar's height, at zoom 1.
pub const COMMENT_TITLE_H: f32 = 24.0;
/// The side of the corner a comment is sized by.
pub const CORNER: f32 = 14.0;
/// The least a comment is sized to.
pub const COMMENT_MIN: Vec2 = vec2(120.0, 60.0);
/// A comment round nothing.
const COMMENT_SIZE: Vec2 = vec2(300.0, 180.0);
/// How far a comment stands out from what it is put round: its left and top, its right and bottom.
const ROUND: [Vec2; 2] = [vec2(20.0, 44.0), vec2(20.0, 20.0)];
/// A reroute's size, at zoom 1.
pub const REROUTE: Vec2 = vec2(22.0, 14.0);
/// How far a duplicate stands from what it copies.
pub const BESIDE: f32 = 40.0;
/// A new comment's title.
pub const COMMENT_TITLE: &str = "Comment";
/// The colours a comment is given.
pub const COMMENT_COLOURS: [(&str, [u8; 3]); 6] = [
    ("Grey", [0x5a, 0x5a, 0x5a]),
    ("Blue", [0x2f, 0x6f, 0x8f]),
    ("Violet", [0x6a, 0x4f, 0x9a]),
    ("Amber", [0x8a, 0x6a, 0x2a]),
    ("Green", [0x3f, 0x7f, 0x4f]),
    ("Red", [0x8f, 0x3f, 0x3f]),
];
/// The `format` of copied nodes as text.
const FORMAT: &str = "principia-stain-nodes";

/// Where a drag found what it moves.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Drag {
    nodes: BTreeMap<NodeId, Pos2>,
    comments: BTreeMap<CommentId, Pos2>,
}

/// A comment's title being typed.
#[derive(Clone, Debug, PartialEq)]
pub struct Rename {
    pub id: CommentId,
    pub text: String,
    /// Whether the field has had the keys: it asks for them once, and is done when it loses them.
    pub begun: bool,
    /// Whether the pointer was pressed off the field.
    pub left: bool,
    /// The field, as last drawn.
    pub rect: Rect,
}

/// The part of a comment the pointer works on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Title,
    Corner,
}

/// A place on the canvas as the layout holds it: whole points.
pub(super) fn point(p: Pos2) -> Point {
    [f64::from(p.x.round()), f64::from(p.y.round())]
}

/// A layout's point on the canvas.
pub(super) fn pos(p: Point) -> Pos2 {
    pos2(p[0] as f32, p[1] as f32)
}

/// Comment `c`'s rectangle on the canvas at zoom 1.
pub fn frame_of(c: &Comment) -> Rect {
    Rect::from_min_size(pos(c.at), pos(c.size).to_vec2())
}

/// Where each node of `g` is: its own place, else the next of its kind's column.
pub fn places(g: &StainGraph) -> BTreeMap<NodeId, Pos2> {
    let mut counts = [0usize; 4];
    let place = |n: &Node| {
        let (c, _) = column(n.kind);
        let k = counts[c];
        counts[c] += 1;
        let own = g.layout().places.get(&n.id).map(|p| pos(*p));
        (n.id, own.unwrap_or_else(|| default_position(n.kind, k)))
    };
    g.nodes().map(place).collect()
}

/// `g` with every node's place written out, then laid out by `f`.
// Don't leave a node at its default once anything is laid out: a default is a slot in a column, so a node deleted
// above it would move it up.
pub fn laid(
    g: &StainGraph,
    f: impl FnOnce(&mut engine::contract::stain::layout::Layout),
) -> Result<StainGraph, String> {
    let mut next = g.clone();
    next.arrange(|l| {
        for (id, at) in places(g) {
            l.places.entry(id).or_insert_with(|| point(at));
        }
        f(l);
    })
    .map_err(|e| e.to_string())?;
    Ok(next)
}

/// The bounds of `nodes` and `comments` of `g`, on the canvas at zoom 1.
fn bounds(
    g: &StainGraph,
    nodes: &BTreeSet<NodeId>,
    comments: &BTreeSet<CommentId>,
) -> Option<Rect> {
    let at = places(g);
    let boxes = nodes.iter().filter_map(|id| {
        let n = g.node(*id)?;
        Some(Rect::from_min_size(at[id], extent(g, n)))
    });
    let framed = comments
        .iter()
        .filter_map(|id| g.layout().comment(*id).map(frame_of));
    boxes.chain(framed).reduce(Rect::union)
}

/// `g` with a comment round `nodes` and `comments`, or about `centre` where there are none, and its id.
pub(super) fn commented(
    g: &StainGraph,
    nodes: &BTreeSet<NodeId>,
    comments: &BTreeSet<CommentId>,
    centre: Pos2,
) -> Result<(StainGraph, CommentId), String> {
    let round = match bounds(g, nodes, comments) {
        Some(b) => Rect::from_min_max(b.min - ROUND[0], b.max + ROUND[1]),
        None => Rect::from_center_size(centre, COMMENT_SIZE),
    };
    let mut id = CommentId(0);
    let next = laid(g, |l| {
        let (at, size) = (point(round.min), point(round.size().to_pos2()));
        id = l.add_comment(COMMENT_TITLE, COMMENT_COLOURS[0].1, at, size);
    })?;
    Ok((next, id))
}

/// The copy of `nodes` and `comments` of `g`, each where it is; none where nothing of them can be copied.
pub(super) fn copied(
    g: &StainGraph,
    nodes: &BTreeSet<NodeId>,
    comments: &BTreeSet<CommentId>,
) -> Option<Clip> {
    let clip = laid(g, |_| {}).ok()?.clip(nodes, comments).ok()?;
    (!clip.is_empty()).then_some(clip)
}

/// `clip` as the clipboard's text.
pub fn to_text(clip: &Clip) -> Option<String> {
    let graph = serde_json::to_value(clip).ok()?;
    serde_json::to_string(&json!({ "format": FORMAT, "graph": graph })).ok()
}

/// The nodes `text` holds; none where it is not copied nodes.
pub fn from_text(text: &str) -> Option<Clip> {
    let mut v: Value = serde_json::from_str(text).ok()?;
    if v.get("format")?.as_str()? != FORMAT {
        return None;
    }
    serde_json::from_value(v.get_mut("graph")?.take()).ok()
}

impl Canvas {
    /// How many nodes and comments are selected.
    pub fn selected(&self) -> usize {
        self.selection.len() + self.framed.len()
    }

    /// Selects nothing.
    pub fn deselect(&mut self) {
        self.selection.clear();
        self.framed.clear();
    }

    /// Selects node `id` alone.
    pub fn select(&mut self, id: NodeId) {
        self.selection = BTreeSet::from([id]);
        self.framed.clear();
    }

    /// Selects comment `id` alone.
    pub fn select_comment(&mut self, id: CommentId) {
        self.framed = BTreeSet::from([id]);
        self.selection.clear();
    }

    /// Selects every node and comment.
    pub(super) fn select_all(&mut self) {
        self.selection = self.positions.keys().copied().collect();
        self.framed = self.comments.iter().map(|c| c.id).collect();
        self.wire_selected = None;
    }

    /// Selects what the marquee takes: each node it touches, each comment wholly in it, and what was selected before
    /// it where the press added.
    pub(super) fn box_select(&mut self, nodes: &[Drawn]) {
        let Some(m) = self.marquee else {
            return;
        };
        let touched = nodes.iter().filter(|d| d.rect.intersects(m)).map(|d| d.id);
        let framed = self.comments.iter().filter(|c| {
            let r = self.on_screen(frame_of(c));
            m.contains_rect(r)
        });
        let (mut selection, mut frames) = self.base.clone();
        selection.extend(touched);
        frames.extend(framed.map(|c| c.id));
        (self.selection, self.framed) = (selection, frames);
    }

    /// `r` of the canvas at zoom 1, on the screen.
    pub(super) fn on_screen(&self, r: Rect) -> Rect {
        let min = self.origin + self.view.pan + r.min.to_vec2() * self.view.zoom;
        Rect::from_min_size(min, r.size() * self.view.zoom)
    }

    /// The comment under `at` by its title bar or its corner, the topmost: the rest of it lets the pointer through.
    pub fn comment_at(&self, at: Pos2) -> Option<(CommentId, Part)> {
        let zoom = self.view.zoom;
        self.comments.iter().rev().find_map(|c| {
            let r = self.on_screen(frame_of(c));
            let title = Rect::from_min_size(r.min, vec2(r.width(), COMMENT_TITLE_H * zoom));
            let corner = Rect::from_min_max(r.max - Vec2::splat(CORNER * zoom), r.max);
            if corner.contains(at) {
                return Some((c.id, Part::Corner));
            }
            title.contains(at).then_some((c.id, Part::Title))
        })
    }

    /// What a drag of the selection moves: the nodes and comments selected, and, of each comment that moves, the nodes
    /// whose corner is in it and the comments wholly in it.
    pub(super) fn start_drag(&mut self) {
        let selected: Vec<Rect> = self
            .comments
            .iter()
            .filter(|c| self.framed.contains(&c.id))
            .map(frame_of)
            .collect();
        let inside = |c: &Comment| selected.iter().any(|s| s.contains_rect(frame_of(c)));
        let moving = |c: &&Comment| self.framed.contains(&c.id) || inside(c);
        let frames: Vec<&Comment> = self.comments.iter().filter(moving).collect();
        let held = |id: &NodeId, p: &Pos2| {
            self.selection.contains(id) || frames.iter().any(|c| c.holds(point(*p)))
        };
        self.drag = Drag {
            nodes: self
                .positions
                .iter()
                .filter(|(id, p)| held(id, p))
                .map(|(id, p)| (*id, *p))
                .collect(),
            comments: frames.iter().map(|c| (c.id, pos(c.at))).collect(),
        };
    }

    /// Everything the drag moves `by` from where it found it, on whole points.
    pub(super) fn drag_by(&mut self, by: Vec2) {
        for (id, from) in &self.drag.nodes {
            self.positions.insert(*id, pos(point(*from + by)));
        }
        for c in &mut self.comments {
            if let Some(from) = self.drag.comments.get(&c.id) {
                c.at = point(*from + by);
            }
        }
    }

    /// The drag let go: asks for what it moved to be where it is, as one edit.
    pub(super) fn drop_drag(&mut self) {
        let drag = std::mem::take(&mut self.drag);
        let moved = |c: &&Comment| drag.comments.contains_key(&c.id);
        self.asked.push(Ask::Move {
            nodes: drag
                .nodes
                .keys()
                .filter_map(|id| Some((*id, point(*self.positions.get(id)?))))
                .collect(),
            comments: self
                .comments
                .iter()
                .filter(moved)
                .map(|c| (c.id, c.at))
                .collect(),
        });
    }

    /// Comment `id` sized so its corner is `by` from where it was at `size`.
    pub(super) fn resize_by(&mut self, id: CommentId, size: Vec2, by: Vec2) {
        if let Some(c) = self.comments.iter_mut().find(|c| c.id == id) {
            c.size = point((size + by).max(COMMENT_MIN).to_pos2());
        }
    }

    /// Starts typing comment `id`'s title.
    pub fn rename(&mut self, id: CommentId) {
        if let Some(c) = self.comments.iter().find(|c| c.id == id) {
            self.renaming = Some(Rename {
                id,
                text: c.title.clone(),
                begun: false,
                left: false,
                rect: Rect::NOTHING,
            });
        }
    }

    /// A double-click at `at`: a comment's title is typed, a wire gets a reroute.
    pub fn double_click(&mut self, at: Pos2, nodes: &[Drawn]) {
        let zoom = self.view.zoom;
        if self.tool == Tool::Pan
            || Self::hit(nodes, at).is_some()
            || Self::port_at(nodes, at, zoom).is_some()
        {
            return;
        }
        if let Some((id, part)) = self.comment_at(at) {
            if part == Part::Title {
                self.rename(id);
            }
        } else if let Some((to, port)) = Self::wire_at(nodes, at, zoom) {
            let at = self.at(at);
            self.asked.push(Ask::Reroute { to, port, at });
        }
    }

    /// The point `at` of the screen, on the canvas at zoom 1.
    pub(super) fn at(&self, at: Pos2) -> Pos2 {
        ((at - self.origin - self.view.pan) / self.view.zoom).to_pos2()
    }

    /// Copies the selection.
    pub fn copy(&mut self) {
        if self.selected() > 0 {
            self.asked.push(Ask::Copy);
        }
    }

    /// Duplicates the selection beside itself.
    pub fn duplicate(&mut self) {
        if self.selected() > 0 {
            self.asked.push(Ask::Duplicate);
        }
    }

    /// Pastes the nodes in `text`, or where it holds none the ones copied last, with their corner at `at` of the
    /// screen.
    pub fn paste(&mut self, text: &str, at: Pos2) {
        let ours = self.copied.as_ref().filter(|c| c.text == text);
        let theirs = from_text(text).filter(|_| ours.is_none());
        let theirs = theirs.map(|clip| (clip, true));
        let ours = || Some((self.copied.as_ref()?.clip.clone(), false));
        if let Some((clip, theirs)) = theirs.or_else(ours) {
            let at = self.at(at);
            self.asked.push(Ask::Paste { clip, at, theirs });
        }
    }
}

/// What was copied last: the nodes, and the text the clipboard was given for them.
#[derive(Clone, Debug, PartialEq)]
pub struct Copied {
    pub clip: Clip,
    pub text: String,
    /// Whether the clipboard has yet to be given it.
    pub fresh: bool,
}

/// A comment's colour, `part` of it over `under`.
fn mixed(c: [u8; 3], part: f32, under: u8) -> Color32 {
    let [r, g, b] =
        c.map(|v| (f32::from(v) * part + f32::from(under) * (1.0 - part)).round() as u8);
    Color32::from_rgb(r, g, b)
}

/// Draws the comments, under everything else; the titles' field while one is typed.
pub(super) fn comments(ui: &mut Ui, canvas: &mut Canvas, keys: &mut Keys<'_>, clip: Rect) {
    let painter = ui.painter().clone();
    let selected = ui.visuals().selection.stroke.color;
    let zoom = canvas.view.zoom;
    for c in &canvas.comments {
        let r = canvas.on_screen(frame_of(c));
        let [red, green, blue] = c.colour;
        let own = Color32::from_rgb(red, green, blue);
        painter.rect_filled(r, 4.0 * zoom, own.gamma_multiply(0.14));
        let title = Rect::from_min_size(r.min, vec2(r.width(), COMMENT_TITLE_H * zoom));
        let round = egui::CornerRadius {
            nw: 3,
            ne: 3,
            sw: 0,
            se: 0,
        };
        painter.rect_filled(title, round, mixed(c.colour, 0.55, 0x1b));
        let corner = CORNER * zoom;
        painter.add(Shape::convex_polygon(
            vec![r.max, r.max - vec2(corner, 0.0), r.max - vec2(0.0, corner)],
            own.gamma_multiply(0.7),
            Stroke::NONE,
        ));
        let stroke = match canvas.framed.contains(&c.id) {
            true => Stroke::new(SELECTED_W, selected),
            false => Stroke::new(1.0, own.gamma_multiply(0.6)),
        };
        painter.rect_stroke(r, 4.0 * zoom, stroke, StrokeKind::Inside);
        if canvas.renaming.as_ref().is_none_or(|n| n.id != c.id) {
            let ink = Color32::from_gray(0xf0);
            let mut job = egui::text::LayoutJob::simple_singleline(
                c.title.clone(),
                FontId::proportional(13.0 * zoom),
                ink,
            );
            job.wrap = egui::text::TextWrapping::truncate_at_width(title.width() - 16.0 * zoom);
            let text = painter.layout_job(job);
            let at = pos2(
                title.min.x + 8.0 * zoom,
                title.center().y - text.size().y / 2.0,
            );
            painter.galley(at, text, ink);
            let said = ui.interact(title, ui.id().with(("comment", c.id)), egui::Sense::hover());
            said.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &c.title));
        }
        if let Some(scope) = comment_scope(c.id) {
            keys.keyboard.place(scope, r.intersect(clip));
        }
    }
    let Some(mut typed) = canvas.renaming.take() else {
        return;
    };
    let Some(c) = canvas.comments.iter().find(|c| c.id == typed.id) else {
        return;
    };
    let r = canvas.on_screen(frame_of(c));
    let title = Rect::from_min_size(r.min, vec2(r.width(), COMMENT_TITLE_H * zoom));
    let field = egui::TextEdit::singleline(&mut typed.text)
        .font(FontId::proportional(13.0 * zoom))
        .margin(vec2(4.0, 1.0) * zoom);
    let field = ui.put(title.shrink2(vec2(4.0, 2.0) * zoom), field);
    keys.place(super::super::COMMENT_NAME, &field);
    typed.rect = field.rect;
    // A frame or two before the field loses the keys for it.
    typed.left |= ui.input(|i| {
        let at = i.pointer.press_origin();
        i.pointer.any_pressed() && at.is_some_and(|p| !field.rect.contains(p))
    });
    if !typed.begun {
        field.request_focus();
        typed.begun = true;
        // All of it selected, so what is typed replaces it.
        let mut state = egui::TextEdit::load_state(ui.ctx(), field.id).unwrap_or_default();
        let all = egui::text::CCursorRange::two(
            egui::text::CCursor::new(0),
            egui::text::CCursor::new(typed.text.chars().count()),
        );
        state.cursor.set_char_range(Some(all));
        state.store(ui.ctx(), field.id);
    } else if !field.has_focus() {
        // The keyboard layer takes Esc before this pass, so a field left with none of these was left by Esc.
        let ended = |i: &egui::InputState| i.key_pressed(Key::Enter) || i.key_pressed(Key::Tab);
        let kept = typed.left || ui.input(ended);
        let title = typed.text.trim();
        if kept && !title.is_empty() {
            canvas.asked.push(Ask::Retitle {
                id: typed.id,
                title: title.to_owned(),
            });
        }
        return;
    }
    canvas.renaming = Some(typed);
}

/// Comment `id`'s keyboard scope, while the pool holds one for it.
pub fn comment_scope(id: CommentId) -> Option<ScopeId> {
    super::super::COMMENT_IDS.get(id.0 as usize).copied()
}

/// Draws reroute `d`: a dot of a node, its pins at its ends.
pub(super) fn reroute(ui: &Ui, painter: &egui::Painter, d: &Drawn, zoom: f32, state: &NodeState) {
    let visuals = ui.visuals();
    painter.rect_filled(d.rect, 7.0 * zoom, visuals.panel_fill);
    let stroke = match state.selected {
        true => Stroke::new(SELECTED_W, visuals.selection.stroke.color),
        false => visuals.widgets.noninteractive.bg_stroke,
    };
    painter.rect_stroke(d.rect, 7.0 * zoom, stroke, StrokeKind::Inside);
    let given = d.given.first().copied().flatten().map(|(t, _)| t);
    let ink = given.map_or(visuals.weak_text_color(), type_colour);
    let (pin, into) = (d.in_port(0, zoom), state.takes.first().copied().flatten());
    match into {
        Some(false) => painter.circle_filled(pin, PORT_R * zoom, ink.gamma_multiply(GHOST)),
        _ => painter.circle_filled(pin, PORT_R * zoom, ink),
    };
    if into == Some(true) {
        let ring = Stroke::new(1.5, visuals.selection.stroke.color);
        painter.circle_stroke(pin, PORT_R * zoom * 1.4 + 2.0, ring);
    }
    painter.circle_filled(d.out_port(zoom), PORT_R * zoom, ink);
}

/// Draws the collapse toggle of the node titled in `title` at its left; whether it was clicked.
pub(super) fn toggle_collapse(ui: &Ui, d: &Drawn, title: Rect, zoom: f32) -> bool {
    let at = pos2(title.min.x + 10.0 * zoom, title.center().y);
    let place = Rect::from_center_size(at, vec2(16.0, 20.0) * zoom);
    let button = ui
        .interact(
            place,
            ui.id().with(("collapse", d.id)),
            egui::Sense::click(),
        )
        .on_hover_text(match d.collapsed {
            true => "expand",
            false => "collapse",
        });
    let name = match d.collapsed {
        true => "expand node",
        false => "collapse node",
    };
    button.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
    let ink = match button.hovered() {
        true => ui.visuals().strong_text_color(),
        false => ui.visuals().weak_text_color(),
    };
    let (long, short) = (3.5 * zoom, 2.5 * zoom);
    // Painted: not every font has the two triangles.
    let points = match d.collapsed {
        true => [vec2(-short, -long), vec2(short, 0.0), vec2(-short, long)],
        false => [vec2(-long, -short), vec2(long, -short), vec2(0.0, short)],
    };
    let points = points.iter().map(|p| at + *p).collect();
    ui.painter()
        .add(Shape::convex_polygon(points, ink, Stroke::NONE));
    button.clicked()
}
