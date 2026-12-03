//! The menus that add a node: the list both draw, and the right-click palette, which lists every entry, sources
//! included, and adds the node unwired where it opened.

use super::*;

/// A foreground menu at `at` listing `entries` under their group headings: the place of the entry picked, and whether
/// a press landed off the menu, which closes it. The press that opened the menu is at `at`, so never off it.
pub(super) fn list(
    ui: &Ui,
    id: &'static str,
    at: Pos2,
    entries: &[&palette::Entry],
) -> (Option<usize>, bool) {
    let mut picked = None;
    let shown = egui::Area::new(ui.id().with(id))
        .order(egui::Order::Foreground)
        .fixed_pos(at)
        .show(ui.ctx(), |ui| {
            egui::Frame::menu(ui.style()).show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(MENU_H)
                    .show(ui, |ui| {
                        let mut group = "";
                        for (k, e) in entries.iter().enumerate() {
                            if e.group != group {
                                group = &e.group;
                                ui.label(RichText::new(group).strong());
                            }
                            if ui.button(&e.name).clicked() {
                                picked = Some(k);
                            }
                        }
                        if entries.is_empty() {
                            ui.label(RichText::new("none").weak());
                        }
                    });
            });
        });
    let off = ui.input(|i| {
        i.pointer.any_pressed()
            && i.pointer
                .interact_pos()
                .is_some_and(|p| p != at && !shown.response.rect.contains(p))
    });
    (picked, off)
}

/// Draws the right-click palette opened at `at`: a pick asks for its node there, unwired.
pub(super) fn show(ui: &Ui, rect: Rect, at: Pos2, entries: &[palette::Entry], canvas: &mut Canvas) {
    let all: Vec<&palette::Entry> = entries.iter().collect();
    let (picked, off) = list(ui, "stain_add_menu", at, &all);
    if let Some(k) = picked {
        let place = canvas.place_of(rect, at);
        canvas.asked.push(Ask::Add {
            entry: entries[k].clone(),
            at: place,
        });
        canvas.add_menu = None;
    } else if off {
        canvas.add_menu = None;
    }
}

impl Canvas {
    /// A right-click at `at` over `nodes`: opens the palette on empty canvas, not on a node or a port, and not during
    /// a gesture.
    pub fn open_add(&mut self, at: Pos2, nodes: &[Drawn]) {
        if self.busy()
            || Self::hit(nodes, at).is_some()
            || Self::port_at(nodes, at, self.view.zoom).is_some()
        {
            return;
        }
        self.menu = None;
        self.add_menu = Some(at);
    }

    /// A point of the screen as a place on the canvas at zoom 1, on a canvas whose top-left is `rect`'s.
    pub fn place_of(&self, rect: Rect, at: Pos2) -> Pos2 {
        ((at - rect.min - self.view.pan) / self.view.zoom).to_pos2()
    }
}
