//! The add menu: the one popup over every node there is, opened by a right-click on empty canvas, by A, by the tool
//! strip, or by dropping a wire on empty canvas, which lists what fits the pin the wire was dragged from and wires what
//! is picked.

use super::*;
use crate::stain::popup::{self, Done, Popup};

/// The pin the menu was opened off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OffPin {
    /// None: the node picked is added unwired.
    None,
    /// A node's out-port, of this type: the node picked reads it.
    From(NodeId, PortType),
    /// A node's in-port: the node picked feeds it.
    Into(NodeId, u32),
}

/// The add menu, open.
#[derive(Clone, Debug, PartialEq)]
pub struct Adding {
    pub pin: OffPin,
    /// The entries it offers, each with the in-port the wire goes into: read once, when first drawn.
    pub offered: Option<Vec<(palette::Entry, u32)>>,
    pub popup: Popup,
}

/// Draws the add menu of `canvas` over the canvas `rect`, if it is open: a pick asks for its node where it opened.
pub(super) fn show(ui: &Ui, rect: Rect, g: &StainGraph, content: &Content, canvas: &mut Canvas) {
    let Some(mut open) = canvas.adding.take() else {
        return;
    };
    let offered = open.offered.get_or_insert_with(|| {
        let all = palette::entries(content);
        match open.pin {
            OffPin::None => all.into_iter().map(|e| (e, 0)).collect(),
            OffPin::From(from, ty) => palette::accepting(all, ty, g.gives(from).ok().flatten()),
            OffPin::Into(to, port) => g
                .node(to)
                .map(|n| palette::feeding(all, g, n, port))
                .unwrap_or_default(),
        }
    });
    let items: Vec<popup::Item> = offered.iter().map(|(e, _)| e.item.clone()).collect();
    let title = match open.pin {
        OffPin::None => "Add node",
        OffPin::From(..) => "Add and wire from",
        OffPin::Into(..) => "Add and wire into",
    };
    match popup::show(ui, "stain_add_menu", title, true, &items, &mut open.popup) {
        None => canvas.adding = Some(open),
        Some(Done::Close) => {}
        Some(Done::Pick(k)) => {
            let at = canvas.place_of(rect, open.popup.at);
            let (entry, port) = offered[k].clone();
            canvas.asked.push(match open.pin {
                OffPin::None => Ask::Add { entry, at },
                OffPin::From(from, _) => Ask::Create {
                    from,
                    entry,
                    port,
                    at,
                },
                OffPin::Into(to, port) => Ask::Feed {
                    entry,
                    to,
                    port,
                    at: at - vec2(NODE_W + PAD, TITLE_H + ROW_H / 2.0),
                },
            });
        }
    }
}

impl Canvas {
    /// Opens the add menu at `at`, off `pin`.
    pub fn open_add(&mut self, at: Pos2, pin: OffPin) {
        self.adding = Some(Adding {
            pin,
            offered: None,
            popup: Popup::new(at),
        });
    }

    /// A right-click at `at` over `nodes`: opens the add menu on empty canvas, not on a node or a port, and not during a
    /// gesture.
    pub fn right_click(&mut self, at: Pos2, nodes: &[Drawn]) {
        let free =
            Self::hit(nodes, at).is_none() && Self::port_at(nodes, at, self.view.zoom).is_none();
        if free && !self.busy() {
            self.open_add(at, OffPin::None);
        }
    }

    /// A point of the screen as a place on the canvas at zoom 1, on a canvas whose top-left is `rect`'s.
    pub fn place_of(&self, rect: Rect, at: Pos2) -> Pos2 {
        ((at - rect.min - self.view.pan) / self.view.zoom).to_pos2()
    }
}
