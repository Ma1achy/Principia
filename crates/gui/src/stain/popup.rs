//! The one popup of the editor: the add menu, every dropdown and every context menu. A title, a search, and rows of a
//! picture, a label and a few words. ↑ and ↓ move among the rows, Enter picks, Esc or a press off it closes it.

use eframe::egui::text::{LayoutJob, TextFormat, TextWrapping};
use eframe::egui::{
    self, vec2, Align, FontId, Key, Modifiers, Pos2, Rect, RichText, Sense, Stroke, Ui, WidgetInfo,
    WidgetType,
};

use super::picture::{self, Picture};
use super::search::{self, Index};

/// A popup's width, in points.
pub const WIDTH: f32 = 340.0;
/// A row's height.
const ROW_H: f32 = 22.0;
/// The list's greatest height.
const LIST_H: f32 = 400.0;
/// The search's hint.
const HINT: &str = "search…";

/// One row.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub label: String,
    /// The heading it stands under.
    pub group: String,
    /// What it is, in a few words.
    pub about: String,
    pub picture: Option<Picture>,
    /// Whether it is what is set now.
    pub current: bool,
    /// Whether it is listed and cannot be picked.
    pub disabled: bool,
    index: Index,
}

impl Item {
    /// The row `label` in `group`, `about` said of it, found by `names` too.
    pub fn new(label: &str, group: &str, about: &str, names: &str) -> Self {
        Self {
            label: label.to_owned(),
            group: group.to_owned(),
            about: about.to_owned(),
            picture: None,
            current: false,
            disabled: false,
            index: Index::new(label, &[group, about, names]),
        }
    }

    pub fn picture(mut self, picture: Option<Picture>) -> Self {
        self.picture = picture;
        self
    }

    pub fn current(mut self, current: bool) -> Self {
        self.current = current;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

/// An open popup: where, what is typed, and what that finds.
#[derive(Clone, Debug, PartialEq)]
pub struct Popup {
    pub at: Pos2,
    pub query: String,
    /// The rows shown, by their place in the list, best first.
    pub found: Vec<usize>,
    /// The words searched for in place of those typed, which find nothing.
    pub meant: Option<String>,
    /// The row Enter picks, by its place in `found`.
    pub active: usize,
    /// What `found` was made for.
    made: Option<(String, usize)>,
}

/// How a popup closes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Done {
    /// The row at this place in the list is picked.
    Pick(usize),
    /// Closed with nothing picked.
    Close,
}

impl Popup {
    pub fn new(at: Pos2) -> Self {
        Self {
            at,
            query: String::new(),
            found: Vec::new(),
            meant: None,
            active: 0,
            made: None,
        }
    }

    /// Finds the rows of `items` again where the words typed or the list changed.
    fn refresh(&mut self, items: &[Item]) {
        let now = (self.query.clone(), items.len());
        if self.made.as_ref() == Some(&now) {
            return;
        }
        self.made = Some(now);
        let rows: Vec<Index> = items.iter().map(|i| i.index.clone()).collect();
        let typed = search::words(&self.query);
        self.found = search::find(&rows, &typed);
        self.meant = None;
        if self.found.is_empty() {
            if let Some(words) = search::meant(&rows, &typed) {
                self.found = search::find(&rows, &words);
                self.meant = Some(words.join(" "));
            }
        }
        let start = |k: &usize| !items[*k].disabled && (!typed.is_empty() || items[*k].current);
        self.active = self.found.iter().position(start).unwrap_or(0);
    }

    /// Moves to the next row that can be picked, down or up, past the end to the other.
    fn step(&mut self, items: &[Item], down: bool) {
        let n = self.found.len();
        for _ in 0..n {
            self.active = (self.active + if down { 1 } else { n - 1 }) % n;
            if !items[self.found[self.active]].disabled {
                return;
            }
        }
    }
}

/// Draws popup `p` of `items`, `searched` or not, over everything; how it closes, once it does.
pub fn show(
    ui: &Ui,
    id: &'static str,
    title: &str,
    searched: bool,
    items: &[Item],
    p: &mut Popup,
) -> Option<Done> {
    p.refresh(items);
    let ctx = ui.ctx().clone();
    // Before the search is drawn, which would take them as its own.
    let keys = ctx.input_mut(|i| {
        [Key::ArrowDown, Key::ArrowUp, Key::Enter, Key::Escape]
            .map(|k| i.consume_key(Modifiers::NONE, k))
    });
    let [down, up, enter, escape] = keys;
    if down || up {
        p.step(items, down);
    }
    let mut done = None;
    if enter {
        let row = p.found.get(p.active).copied();
        done = row.filter(|k| !items[*k].disabled).map(Done::Pick);
    } else if escape {
        done = Some(Done::Close);
    }
    let screen = ctx.content_rect().shrink(4.0);
    let shown = egui::Area::new(egui::Id::new(id))
        .order(egui::Order::Foreground)
        .fixed_pos(p.at)
        .constrain_to(screen)
        .show(&ctx, |ui| {
            egui::Frame::menu(ui.style())
                .corner_radius(6.0)
                .show(ui, |ui| {
                    ui.set_width(WIDTH);
                    if !title.is_empty() {
                        ui.label(RichText::new(title).strong());
                    }
                    if searched {
                        let edit = ui.add(
                            egui::TextEdit::singleline(&mut p.query)
                                .hint_text(HINT)
                                .desired_width(f32::INFINITY),
                        );
                        // After it is drawn: focused before, it would type the key that opened it.
                        edit.request_focus();
                    }
                    p.refresh(items);
                    list(ui, items, p, down || up, &mut done);
                });
        });
    let off = ui.input(|i| {
        let at = i.pointer.interact_pos();
        i.pointer.any_pressed()
            && at.is_some_and(|at| at != p.at && !shown.response.rect.contains(at))
    });
    if off && done.is_none() {
        done = Some(Done::Close);
    }
    done
}

/// The rows, under their headings while nothing is typed; `moved`, the active one is scrolled to.
fn list(ui: &mut Ui, items: &[Item], p: &mut Popup, moved: bool, done: &mut Option<Done>) {
    let typed = search::words(p.meant.as_deref().unwrap_or(&p.query));
    if let Some(meant) = &p.meant {
        let said = format!("no match for “{}” · did you mean {meant}?", p.query.trim());
        ui.label(RichText::new(said).weak());
    } else if p.found.is_empty() {
        let said = format!("no match for “{}”", p.query.trim());
        ui.label(RichText::new(said).weak());
    }
    let height = LIST_H.min(ui.ctx().content_rect().height() * 0.7);
    egui::ScrollArea::vertical()
        .max_height(height)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let mut group = "";
            for (at, &k) in p.found.iter().enumerate() {
                let item = &items[k];
                if typed.is_empty() && item.group != group {
                    group = &item.group;
                    ui.add_space(4.0);
                    ui.label(RichText::new(group).weak());
                }
                let size = vec2(ui.available_width(), ROW_H);
                let sense = match item.disabled {
                    true => Sense::hover(),
                    false => Sense::click(),
                };
                let (rect, row) = ui.allocate_exact_size(size, sense);
                row.widget_info(|| {
                    WidgetInfo::selected(
                        WidgetType::Button,
                        !item.disabled,
                        item.current,
                        &item.label,
                    )
                });
                // Only a pointer that moves takes the row from the keys.
                let still = ui.input(|i| i.pointer.delta() == egui::Vec2::ZERO);
                if row.hovered() && !item.disabled && !still {
                    p.active = at;
                }
                if at == p.active && moved {
                    row.scroll_to_me(None);
                }
                if row.clicked() {
                    *done = Some(Done::Pick(k));
                }
                if ui.is_rect_visible(rect) {
                    paint(ui, rect, item, at == p.active, &typed);
                }
            }
        });
}

/// Paints `item`'s row in `rect`: its picture, its label, the part `typed` matched underlined, and its few words.
fn paint(ui: &Ui, rect: Rect, item: &Item, active: bool, typed: &[String]) {
    let visuals = ui.visuals();
    let selection = visuals.selection;
    if item.current {
        ui.painter().rect_filled(rect, 2.0, selection.bg_fill);
    } else if active {
        let fill = visuals.widgets.hovered.weak_bg_fill;
        ui.painter().rect_filled(rect, 2.0, fill);
    }
    let (strong, weak) = match (item.current, item.disabled) {
        (true, _) => (selection.stroke.color, selection.stroke.color),
        (_, true) => (visuals.weak_text_color(), visuals.weak_text_color()),
        _ => (visuals.strong_text_color(), visuals.weak_text_color()),
    };
    let mut left = rect.min.x + 6.0;
    let middle = rect.center().y;
    if let Some(p) = &item.picture {
        let size = picture::SIZE;
        let place = Rect::from_center_size(egui::pos2(left + size.x / 2.0, middle), size);
        p.paint(ui.painter(), place, strong);
        left = place.max.x + 8.0;
    }
    let name = TextFormat::simple(FontId::proportional(13.0), strong);
    let mut job = LayoutJob {
        wrap: TextWrapping::truncate_at_width(rect.max.x - left - 6.0),
        halign: Align::LEFT,
        ..Default::default()
    };
    match matched(&item.label, typed) {
        Some((a, b)) => {
            let line = TextFormat {
                underline: Stroke::new(1.0, strong),
                ..name.clone()
            };
            job.append(&item.label[..a], 0.0, name.clone());
            job.append(&item.label[a..b], 0.0, line);
            job.append(&item.label[b..], 0.0, name);
        }
        None => job.append(&item.label, 0.0, name),
    }
    let mut said = item.about.clone();
    if !typed.is_empty() && !item.group.is_empty() {
        said = match said.is_empty() {
            true => item.group.clone(),
            false => format!("{} · {said}", item.group),
        };
    }
    let small = TextFormat::simple(FontId::proportional(11.0), weak);
    job.append(&said, 10.0, small);
    let text = ui.fonts_mut(|f| f.layout_job(job));
    let at = egui::pos2(left, middle - text.size().y / 2.0);
    ui.painter().galley(at, text, strong);
}

/// The bytes of `label` the first of `typed` found in it covers.
fn matched(label: &str, typed: &[String]) -> Option<(usize, usize)> {
    let lower = label.to_lowercase();
    // A letter whose lower case is another length would put the bytes out of step.
    if lower.len() != label.len() {
        return None;
    }
    typed.iter().find_map(|t| {
        let a = lower.find(t.as_str())?;
        let b = a + t.len();
        (label.is_char_boundary(a) && label.is_char_boundary(b)).then_some((a, b))
    })
}
