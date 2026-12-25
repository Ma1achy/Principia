//! The canvas's context menus: a right-click on a node, a wire or a comment lists what is done to it.

use engine::contract::stain::layout::CommentId;

use super::structure::COMMENT_COLOURS;
use super::*;
use crate::stain::picture::Picture;
use crate::stain::popup::{self, Done, Item, Popup};

/// What a menu was opened on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum On {
    /// The selection, this node of it under the pointer.
    Node(NodeId),
    /// The wire into this in-port, at this place of the canvas.
    Wire {
        to: NodeId,
        port: u32,
        at: Pos2,
    },
    Comment(CommentId),
}

/// A context menu, open.
#[derive(Clone, Debug, PartialEq)]
pub struct Menu {
    pub on: On,
    pub popup: Popup,
}

/// What a row does.
#[derive(Clone, Debug, PartialEq)]
enum Act {
    Ask(Box<Ask>),
    Edit,
    Copy,
    Duplicate,
    Delete,
    /// A comment round the selection.
    Comment,
    Rename(CommentId),
}

fn ask(ask: Ask) -> Act {
    Act::Ask(Box::new(ask))
}

fn row(label: &str, keys: &str, act: Act) -> (Item, Act) {
    (Item::new(label, "", keys, ""), act)
}

/// The menu's title and its rows; none where what it was opened on has gone.
fn rows(
    g: &StainGraph,
    content: Option<&Content>,
    canvas: &Canvas,
    on: On,
) -> Option<(String, Vec<(Item, Act)>)> {
    let several = canvas.selected() > 1;
    Some(match on {
        On::Node(_) if several => (
            format!("{} selected", canvas.selected()),
            vec![
                row("Comment around selection", "C", Act::Comment),
                row("Copy", &tools::command("C"), Act::Copy),
                row("Duplicate", &tools::command("D"), Act::Duplicate),
                row("Delete selection", "Del", Act::Delete),
            ],
        ),
        On::Node(id) => {
            let n = g.node(id)?;
            let mut rows = Vec::new();
            if n.kind != NodeKind::Out && !palette::holds_none(n) {
                rows.push(row("Edit WGSL…", "", Act::Edit));
            }
            if n.kind != NodeKind::Out {
                rows.push(row("Copy", &tools::command("C"), Act::Copy));
                rows.push(row("Duplicate", &tools::command("D"), Act::Duplicate));
            }
            if n.kind != NodeKind::Reroute {
                let on = !g.layout().collapsed.contains(&id);
                let label = if on { "Collapse" } else { "Expand" };
                rows.push(row(label, "", ask(Ask::Collapse { node: id, on })));
            }
            rows.push(row("Disconnect", "", ask(Ask::Disconnect(id))));
            if n.kind != NodeKind::Out {
                rows.push(row("Delete", "Del", Act::Delete));
            }
            let named = match n.kind {
                NodeKind::Reroute => kind_name(n.kind).to_owned(),
                _ => super::title(n.kind, &description(content, n)),
            };
            (named, rows)
        }
        On::Wire { to, port, at } => {
            g.feeder(to, port as usize)?;
            (
                "Wire".to_owned(),
                vec![
                    row(
                        "Add a reroute here",
                        "double-click",
                        ask(Ask::Reroute { to, port, at }),
                    ),
                    row("Delete wire", "", ask(Ask::Unwire { to, port })),
                ],
            )
        }
        On::Comment(id) => {
            let c = g.layout().comment(id)?;
            let mut rows = vec![row("Rename", "", Act::Rename(id))];
            for (name, colour) in COMMENT_COLOURS {
                let [r, g, b] = colour;
                let swatch = Picture::Steps(vec![Color32::from_rgb(r, g, b)]);
                let item = Item::new(name, "Colour", "", "")
                    .picture(Some(swatch))
                    .current(c.colour == colour);
                rows.push((item, ask(Ask::Recolour { id, colour })));
            }
            let only = ask(Ask::Delete {
                nodes: BTreeSet::new(),
                comments: BTreeSet::from([id]),
            });
            rows.push((Item::new("Delete comment", "Edit", "nodes stay", ""), only));
            ("Comment".to_owned(), rows)
        }
    })
}

/// Draws the context menu of `canvas`, if one is open, and does what is picked.
pub(super) fn show(
    ui: &Ui,
    g: &StainGraph,
    content: Option<&Content>,
    canvas: &mut Canvas,
    clicked: &mut Vec<ScopeId>,
) {
    let Some(mut open) = canvas.menu.take() else {
        return;
    };
    let Some((title, rows)) = rows(g, content, canvas, open.on) else {
        return;
    };
    let (items, mut acts): (Vec<Item>, Vec<Act>) = rows.into_iter().unzip();
    match popup::show(ui, "stain_menu", &title, false, &items, &mut open.popup) {
        None => canvas.menu = Some(open),
        Some(Done::Close) => {}
        Some(Done::Pick(k)) => match acts.swap_remove(k) {
            Act::Ask(ask) => canvas.asked.push(*ask),
            Act::Edit => clicked.push(crate::stain::EDIT_WGSL),
            Act::Copy => canvas.copy(),
            Act::Duplicate => canvas.duplicate(),
            Act::Delete => canvas.delete(),
            Act::Comment => canvas.look = Some(Look::Comment),
            Act::Rename(id) => canvas.rename(id),
        },
    }
}

impl Canvas {
    /// A right-click at `at` over `nodes`, not during a gesture: the menu of the node, the comment or the wire there,
    /// a node or comment not selected selected first; on empty canvas the add menu.
    pub fn right_click(&mut self, at: Pos2, nodes: &[Drawn]) {
        if self.busy() {
            return;
        }
        let zoom = self.view.zoom;
        let on = if let Some(id) = Self::hit(nodes, at) {
            if !self.selection.contains(&id) {
                self.select(id);
            }
            Some(On::Node(id))
        } else if Self::port_at(nodes, at, zoom).is_some() {
            return;
        } else if let Some((id, _)) = self.comment_at(at) {
            if !self.framed.contains(&id) {
                self.select_comment(id);
            }
            Some(On::Comment(id))
        } else {
            Self::wire_at(nodes, at, zoom).map(|(to, port)| On::Wire {
                to,
                port,
                at: self.at(at),
            })
        };
        self.adding = None;
        self.wire_selected = None;
        self.menu = on.map(|on| Menu {
            on,
            popup: Popup::new(at),
        });
        if on.is_none() {
            self.open_add(at, OffPin::None);
        }
    }
}
