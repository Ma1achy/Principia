//! The library drawer: collapsible, left. The whole stains by what they show, each group collapsible, each row a colour
//! strip ([`super::key`]) and a name, the stain loaded highlighted; at its foot your stains, what is done with them, and
//! your shaders. Selecting a row loads its graph; the parts of a stain are in the add menu. A locked row carries the
//! lock badge.

use std::collections::BTreeSet;
use std::f32::consts::FRAC_1_SQRT_2;
use std::path::Path;

use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{
    self, pos2, vec2, Align, Button, Color32, Label, Layout as EguiLayout, Painter, Rect, Response,
    RichText, Sense, Shape, Stroke, Ui, UiBuilder, Vec2, WidgetInfo, WidgetType,
};
use engine::contract::render_state::StainGraph;
use engine::contract::stain::preset::Loaded;

use super::picture::Picture;
use super::search::{self, Index};
use super::your_stains::{Form, Kind, Stains};
use super::{
    key, yours, Content, Out, Page, Row, Scratch, BUTTONS, COLLAPSE, FILTER, FORM, FORM_CANCEL,
    FORM_OK, GROUP_IDS, ROW_IDS, YOURS_HEADING, YOURS_IDS,
};
use crate::keyboard::scopes::Scope;
use crate::keyboard::scopes::ScopeId;
use crate::windows::Keys;

/// The filter's hint.
pub const FILTER_HINT: &str = "filter stains…";
/// The lock badge's accessible name, beside a locked row and the locked stain loaded.
pub const LOCK: &str = "locked";
/// The badge's body, in points: a filled rect under its shackle.
pub const BODY: Vec2 = vec2(8.0, 6.0);
/// What the badge says, hovered.
pub const LOCK_HINT: &str = "locked: the first edit makes an editable copy";

/// The drawer's own state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// Whether the drawer is collapsed to its strip.
    pub collapsed: bool,
    /// The filter's text.
    pub filter: String,
    /// The groups closed, by their place.
    pub closed: BTreeSet<usize>,
    /// The stain of yours selected, by its place, until a row of the library is.
    pub yours_selected: Option<usize>,
    /// Whether "Your stains" is closed.
    pub yours_closed: bool,
}

/// One line of the drawer's list: a group's heading, by its place, or a row, by its place in the whole library.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    /// A heading.
    Group(usize, &'static str),
    /// A row.
    Row(usize, &'static str),
}

/// Whether a stain of yours called `name` is found by the words `typed`; every one is where nothing is typed.
fn finds(name: &str, typed: &[String]) -> bool {
    typed.is_empty() || Index::new(name, &[]).score(typed) > 0.0
}

/// The drawer's lines as they stand: each group with a row the filter passes, then, unless it is closed, those rows.
pub fn visible(c: &Content, state: &State) -> Vec<Item> {
    let typed = search::words(&state.filter);
    let mut items = Vec::new();
    for (g, group) in c.library.iter().enumerate().take(GROUP_IDS.len()) {
        let rows: Vec<Item> = group
            .rows
            .iter()
            .filter(|row| typed.is_empty() || row.index.score(&typed) > 0.0)
            .map(|row| Item::Row(row.place, row.name))
            .filter(|item| matches!(item, Item::Row(k, _) if *k < ROW_IDS.len()))
            .collect();
        if rows.is_empty() {
            continue;
        }
        items.push(Item::Group(g, group.title));
        if !state.closed.contains(&g) {
            items.extend(rows);
        }
    }
    items
}

/// The rows of your stains the filter finds, by their place.
pub fn yours_visible(stains: &Stains, state: &State) -> Vec<usize> {
    let typed = search::words(&state.filter);
    let rows = stains.list().iter().enumerate().take(YOURS_IDS.len());
    rows.filter(|(_, stain)| finds(&stain.name, &typed))
        .map(|(k, _)| k)
        .collect()
}

/// The stain of yours selected, if it is still there.
pub fn selected_stain(s: &Scratch) -> Option<usize> {
    s.library
        .yours_selected
        .filter(|k| *k < s.stains.list().len())
}

/// The keyboard's scopes for "Your stains": its heading and rows, and the line being typed.
pub fn yours_scopes(s: &Scratch) -> Vec<Scope> {
    let mut out = vec![Scope::control(YOURS_HEADING, "Your stains")];
    if !s.library.yours_closed {
        let rows = yours_visible(&s.stains, &s.library).into_iter();
        out.extend(
            rows.map(|k| Scope::control(YOURS_IDS[k], super::intern(&s.stains.list()[k].name))),
        );
    }
    // The line is drawn whether or not a row is: Import is used on an empty list.
    if let Some(form) = &s.stains.form {
        let label = match form.kind {
            Kind::Rename => "name",
            Kind::Import | Kind::Export => "file",
        };
        out.push(Scope::text(FORM, label));
        out.push(Scope::control(FORM_OK, "OK"));
        out.push(Scope::control(FORM_CANCEL, "Cancel"));
    }
    out
}

/// Loads `stain` in place of the graph `g`.
// A load is not an edit, so it never forks. What was kept of the last graph's nodes goes with it: ids recur across
// graphs.
pub fn load(stain: Loaded, s: &mut Scratch, g: &StainGraph, out: &mut Out) {
    s.yours.remembered.clear();
    s.canvas.removed.clear();
    if stain.graph != *g {
        out.loads = true;
        // Don't clear the places here: the old graph is drawn once more and would fill them again.
        s.canvas.arriving = Some(stain.graph.clone());
    }
    out.select = Some(stain);
}

/// The name of a new stain.
pub const UNTITLED: &str = "Untitled";

/// Control `id` of the drawer's "Your stains", clicked or Enter on it; whether it is one.
pub fn activate(id: &str, s: &mut Scratch, g: &StainGraph, out: &mut Out) -> bool {
    if let Some(k) = YOURS_IDS.iter().position(|y| *y == id) {
        let Some(stain) = s.stains.list().get(k) else {
            return true;
        };
        let stain = Loaded {
            from: "",
            name: stain.name.clone(),
            locked: false,
            graph: stain.graph.clone(),
        };
        s.library.yours_selected = Some(k);
        load(stain, s, g, out);
        return true;
    }
    match id {
        YOURS_HEADING => s.library.yours_closed = !s.library.yours_closed,
        "stain_lib_new" => {
            s.library.yours_selected = None;
            let blank = Loaded {
                from: "",
                name: UNTITLED.to_owned(),
                locked: false,
                graph: StainGraph::new(),
            };
            load(blank, s, g, out);
        }
        "stain_lib_save" if s.stains.list().len() >= YOURS_IDS.len() => {
            s.stains.said = Some(format!("at most {} stains", YOURS_IDS.len()));
        }
        "stain_lib_save" => {
            let name = s.preset.as_ref().map_or("", |p| p.name.as_str());
            let k = s.stains.save(g, name);
            s.library.yours_selected = Some(k);
            s.library.yours_closed = false;
            s.stains.form = None;
            s.preset = Some(Loaded {
                from: "",
                name: s.stains.list()[k].name.clone(),
                locked: false,
                graph: g.clone(),
            });
        }
        "stain_lib_rename" | "stain_lib_export" | "stain_lib_import" => {
            let chosen = selected_stain(s).map(|k| s.stains.list()[k].name.clone());
            let (kind, text) = match (id, chosen) {
                ("stain_lib_rename", Some(name)) => (Kind::Rename, name),
                ("stain_lib_export", Some(name)) => (
                    Kind::Export,
                    format!("{}.json", super::your_stains::slug(&name)),
                ),
                ("stain_lib_import", _) => (Kind::Import, String::new()),
                _ => return true,
            };
            s.stains.said = None;
            s.stains.form = Some(Form { kind, text });
        }
        FORM_CANCEL => s.stains.form = None,
        FORM_OK => {
            let Some(Form { kind, text }) = s.stains.form.take() else {
                return true;
            };
            let k = selected_stain(s);
            let done = match (kind, k) {
                (Kind::Rename, Some(k)) => s.stains.rename(k, &text),
                (Kind::Export, Some(k)) => s.stains.export_to(k, Path::new(text.trim())),
                (Kind::Import, _) if s.stains.list().len() >= YOURS_IDS.len() => {
                    Err(format!("at most {} stains", YOURS_IDS.len()))
                }
                (Kind::Import, _) => s.stains.import_from(Path::new(text.trim())).map(|k| {
                    s.library.yours_selected = Some(k);
                }),
                _ => Ok(()),
            };
            if let Err(why) = done {
                // The line stays, as typed, to be put right.
                s.stains.said = Some(why);
                s.stains.form = Some(Form { kind, text });
            }
        }
        _ => return false,
    }
    true
}

/// Row `k` of the whole library.
pub fn row(c: &Content, k: usize) -> Option<&'static str> {
    at(c, k).map(|row| row.name)
}

fn at(c: &Content, k: usize) -> Option<&Row> {
    let mut rows = c.library.iter().flat_map(|g| &g.rows);
    rows.find(|row| row.place == k)
}

/// The row highlighted as the stain loaded: the content's, unless that row is locked and the preset loaded is not, so a
/// fork of it is never shown as the preset itself, or a stain of yours is selected.
pub fn highlighted(c: &Content, state: &State, preset: Option<&Loaded>) -> Option<usize> {
    if state.yours_selected.is_some() {
        return None;
    }
    let k = c.loaded?;
    let forked = at(c, k).is_some_and(|row| row.locked) && preset.is_some_and(|p| !p.locked);
    (!forked).then_some(k)
}

/// The lock badge in `rect`, painted, and its accessible name.
// Painted, not a glyph: no font of the theme has U+1F512, which draws as a stray mark.
pub fn badge(ui: &Ui, rect: Rect, response: Response) -> Response {
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, LOCK));
    #[cfg(test)]
    if UNPAINTED.with(std::cell::Cell::get) {
        return response.on_hover_text(LOCK_HINT);
    }
    paint_lock(ui.painter(), rect.center(), ui.visuals().text_color());
    response.on_hover_text(LOCK_HINT)
}

/// The shackle's half circle, `(cos t, sin t)` for t = 0, π/8, …, π: a table, since production code makes no platform
/// maths call.
const ARC: [(f32, f32); 9] = [
    (1.0, 0.0),
    (0.923_88, 0.382_68),
    (FRAC_1_SQRT_2, FRAC_1_SQRT_2),
    (0.382_68, 0.923_88),
    (0.0, 1.0),
    (-0.382_68, 0.923_88),
    (-FRAC_1_SQRT_2, FRAC_1_SQRT_2),
    (-0.923_88, 0.382_68),
    (-1.0, 0.0),
];

/// A padlock centred at `c`: the [`BODY`] filled, a shackle arched over it.
fn paint_lock(painter: &Painter, c: egui::Pos2, colour: Color32) {
    let body = Rect::from_center_size(c + vec2(0.0, 2.0), BODY);
    painter.rect_filled(body, 1.0, colour);
    let (r, top) = (2.5, body.min.y - 2.0);
    let mut points = vec![pos2(c.x - r, body.min.y)];
    points.extend(ARC.iter().map(|(x, y)| pos2(c.x - r * x, top - r * y)));
    points.push(pos2(c.x + r, body.min.y));
    painter.add(Shape::line(points, Stroke::new(1.5, colour)));
}

#[cfg(test)]
thread_local! {
    /// The badge left unpainted: the fault the badge's test must catch.
    pub(crate) static UNPAINTED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The count beside the filter: the stains it finds, yours among them; every one where nothing is typed.
pub fn count(c: &Content, state: &State, stains: &Stains) -> usize {
    let typed = search::words(&state.filter);
    let rows = c.library.iter().flat_map(|g| g.rows.iter());
    let found = rows.filter(|row| typed.is_empty() || row.index.score(&typed) > 0.0);
    found.count() + yours_visible(stains, state).len()
}

/// A stain's row's height, a shader's, and how many of each the foot shows before it scrolls.
const ROW_H: f32 = 22.0;
const SHADER_H: f32 = 18.0;
const SHOWN: usize = 4;
/// A foot's heading's height.
const HEAD_H: f32 = 26.0;
/// The buttons' height.
const BUTTONS_H: f32 = 30.0;
/// The height for the line typed for Rename, Import or Export, and what came of it.
pub const FORM_H: f32 = 30.0;

/// The heights of the drawer's foot, from its top: your stains' rows, the line typed, your shaders' rows.
fn foot_rows(state: &State, stains: &Stains, shaders: usize) -> [f32; 3] {
    let rows = match state.yours_closed {
        true => 0,
        false => yours_visible(stains, state).len().min(SHOWN),
    };
    let typed = stains.form.is_some() || stains.said.is_some();
    [
        rows as f32 * ROW_H,
        if typed { FORM_H } else { 0.0 },
        shaders.min(SHOWN) as f32 * SHADER_H,
    ]
}

/// The open drawer's list and its foot, in `rect`: inset 12 points across and 10 down, the foot as tall as its rows.
pub fn areas(rect: Rect, state: &State, stains: &Stains, shaders: usize) -> (Rect, Rect) {
    let inner = rect.shrink2(vec2(12.0, 10.0));
    let rows: f32 = foot_rows(state, stains, shaders).iter().sum();
    let foot = 2.0 * HEAD_H + BUTTONS_H + rows;
    inner.split_top_bottom_at_y(inner.max.y - foot)
}

/// What a stain's row shows.
struct Shown<'a> {
    name: &'a str,
    key: Option<Picture>,
    current: bool,
    locked: bool,
}

/// Draws a stain's row: its strip, its name cut to the width, and the badge if it is locked.
fn stain_row(ui: &mut Ui, row: &Shown<'_>) -> Response {
    let size = vec2(ui.available_width(), ROW_H);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| {
        WidgetInfo::selected(WidgetType::SelectableLabel, true, row.current, row.name)
    });
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let look = ui.style().interact_selectable(&response, row.current);
    if row.current || response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 2.0, look.weak_bg_fill);
    }
    let left = rect.min.x + 14.0;
    let strip = Rect::from_center_size(pos2(left + STRIP.x / 2.0, rect.center().y), STRIP);
    ui.painter()
        .rect_filled(strip, 2.0, ui.visuals().extreme_bg_color);
    if let Some(key) = &row.key {
        key.paint(ui.painter(), strip, look.text_color());
    }
    let from = strip.max.x + 8.0;
    let to = rect.max.x - if row.locked { 24.0 } else { 4.0 };
    let font = egui::TextStyle::Button.resolve(ui.style());
    let mut job = LayoutJob::simple_singleline(row.name.to_owned(), font, look.text_color());
    job.wrap = TextWrapping::truncate_at_width(to - from);
    let text = ui.painter().layout_job(job);
    let at = pos2(from, rect.center().y - text.size().y / 2.0);
    ui.painter().galley(at, text, look.text_color());
    if row.locked {
        let place = Rect::from_min_max(pos2(rect.max.x - 24.0, rect.min.y), rect.max);
        let id = response.id.with("lock_badge");
        let hover = ui.interact(place, id, Sense::hover());
        badge(ui, place, hover);
    }
    response
}

/// A colour strip's size in the list.
const STRIP: Vec2 = vec2(40.0, 14.0);

/// Draws the drawer in `rect`: collapsed, its strip and expand; open, its heading, filter, groups and rows, and its
/// foot.
#[allow(clippy::too_many_arguments)] // Reason: the drawer's parts are the page's own, borrowed apart.
pub fn show(
    ui: &mut Ui,
    rect: Rect,
    page: &Page<'_>,
    state: &mut State,
    stains: &mut Stains,
    preset: Option<&Loaded>,
    keys: &mut Keys<'_>,
    clicked: &mut Vec<ScopeId>,
) {
    let visuals = ui.visuals().clone();
    ui.painter().rect_filled(rect, 0.0, visuals.panel_fill);
    ui.painter().line_segment(
        [rect.right_top(), rect.right_bottom()],
        visuals.widgets.noninteractive.bg_stroke,
    );
    if state.collapsed {
        let mut strip = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(vec2(2.0, 8.0))));
        let expand = strip.add(Button::new("▸").frame(false));
        if expand.clicked() {
            clicked.push(COLLAPSE);
        }
        keys.place(COLLAPSE, &expand);
        return;
    }
    let content = page.content;
    let shaders = content.map_or(0, |c| c.yours.shaders.len());
    let (list, foot) = areas(rect, state, stains, shaders);
    let mut panel = ui.new_child(UiBuilder::new().max_rect(list));
    panel.horizontal(|ui| {
        ui.label(RichText::new("Library").heading());
        ui.with_layout(EguiLayout::right_to_left(Align::Center), |ui| {
            let collapse = ui.add(Button::new("◂").frame(false));
            if collapse.clicked() {
                clicked.push(COLLAPSE);
            }
            keys.place(COLLAPSE, &collapse);
        });
    });
    panel.add_space(4.0);
    panel.horizontal(|ui| {
        let n = content.map_or(0, |c| count(c, state, stains));
        let width = ui.available_width() - 40.0;
        let filter = ui.add(
            egui::TextEdit::singleline(&mut state.filter)
                .hint_text(FILTER_HINT)
                .desired_width(width),
        );
        keys.place(FILTER, &filter);
        ui.label(RichText::new(n.to_string()).monospace().weak());
    });
    panel.add_space(6.0);
    if let Some(c) = content {
        let loaded = highlighted(c, state, preset);
        egui::ScrollArea::vertical()
            .id_salt("stain_library_list")
            .auto_shrink(false)
            .show(&mut panel, |ui| {
                ui.with_layout(EguiLayout::top_down_justified(Align::LEFT), |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    for item in visible(c, state) {
                        match item {
                            Item::Group(g, title) => {
                                ui.add_space(6.0);
                                let open = !state.closed.contains(&g);
                                heading(ui, title, open, GROUP_IDS[g], keys, clicked);
                            }
                            Item::Row(k, name) => {
                                let Some(row) = at(c, k) else { continue };
                                let current = loaded == Some(k);
                                let shown = Shown {
                                    name,
                                    key: match current {
                                        true => key::kept(page.graph),
                                        false => row.key.clone(),
                                    },
                                    current,
                                    locked: row.locked,
                                };
                                let drawn = stain_row(ui, &shown).on_hover_ui(|ui| {
                                    ui.label(&row.from);
                                    if let Some(measure) = &row.measure {
                                        ui.label(measure);
                                    }
                                });
                                if drawn.clicked() {
                                    clicked.push(ROW_IDS[k]);
                                }
                                keys.place(ROW_IDS[k], &drawn);
                            }
                        }
                    }
                });
            });
    }
    show_foot(ui, foot, page, state, stains, keys, clicked);
}

/// A group's heading, which opens and closes it.
fn heading(
    ui: &mut Ui,
    title: &str,
    open: bool,
    id: ScopeId,
    keys: &mut Keys<'_>,
    clicked: &mut Vec<ScopeId>,
) {
    let arrow = if open { "▾" } else { "▸" };
    let text = RichText::new(format!("{arrow} {title}")).strong();
    let heading = ui.add(Button::new(text).frame(false));
    if heading.clicked() {
        clicked.push(id);
    }
    keys.place(id, &heading);
}

/// Draws the drawer's foot in `rect`: your stains, the line being typed, the buttons, and your shaders.
fn show_foot(
    ui: &mut Ui,
    rect: Rect,
    page: &Page<'_>,
    state: &State,
    stains: &mut Stains,
    keys: &mut Keys<'_>,
    clicked: &mut Vec<ScopeId>,
) {
    let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
    let names = page.content.map_or(&[][..], |c| &c.yours.shaders);
    let [rows_h, form_h, shaders_h] = foot_rows(state, stains, names.len());
    let mut top = rect.min.y;
    let mut band = |ui: &mut Ui, height: f32, across: bool| {
        let r = Rect::from_min_max(pos2(rect.min.x, top), pos2(rect.max.x, top + height));
        top = r.max.y;
        let layout = match across {
            true => EguiLayout::left_to_right(Align::Center),
            false => EguiLayout::top_down_justified(Align::LEFT),
        };
        let mut ui = ui.new_child(
            UiBuilder::new()
                .id_salt(r.min.y as i32)
                .max_rect(r)
                .layout(layout),
        );
        ui.set_clip_rect(r.expand2(vec2(4.0, 0.0)));
        ui
    };
    let line = |ui: &Ui| {
        let r = ui.max_rect();
        ui.painter()
            .line_segment([r.left_top(), r.right_top()], stroke);
    };
    let mut head = band(ui, HEAD_H, true);
    line(&head);
    let title = format!("Your stains · {}", stains.list().len());
    heading(
        &mut head,
        &title,
        !state.yours_closed,
        YOURS_HEADING,
        keys,
        clicked,
    );
    let mut list = band(ui, rows_h, false);
    if rows_h > 0.0 {
        list.spacing_mut().item_spacing.y = 0.0;
        let scroll = egui::ScrollArea::vertical().id_salt("stain_library_yours");
        scroll.auto_shrink(false).show(&mut list, |ui| {
            for k in yours_visible(stains, state) {
                let stain = &stains.list()[k];
                let current = state.yours_selected == Some(k);
                let shown = Shown {
                    name: &stain.name,
                    key: key::kept(if current { page.graph } else { &stain.graph }),
                    current,
                    locked: false,
                };
                let row = stain_row(ui, &shown).on_hover_text(&stain.name);
                if row.clicked() {
                    clicked.push(YOURS_IDS[k]);
                }
                keys.place(YOURS_IDS[k], &row);
            }
        });
    }
    let mut typing = band(ui, form_h, true);
    if form_h > 0.0 {
        form_line(&mut typing, stains, keys, clicked);
    }
    let mut row = band(ui, BUTTONS_H, true);
    row.spacing_mut().item_spacing.x = 4.0;
    row.spacing_mut().button_padding.x = 5.0;
    let chosen = state
        .yours_selected
        .is_some_and(|k| k < stains.list().len());
    for (id, label) in BUTTONS {
        let on = chosen || !matches!(id, "stain_lib_rename" | "stain_lib_export");
        let button = row.add_enabled(on, Button::new(label));
        if button.clicked() {
            clicked.push(id);
        }
        keys.place(id, &button);
    }
    let Some(c) = page.content else { return };
    let mut head = band(ui, HEAD_H, true);
    line(&head);
    yours::line(&mut head, &c.yours, keys, clicked);
    let mut list = band(ui, shaders_h, false);
    if shaders_h > 0.0 {
        list.spacing_mut().item_spacing.y = 0.0;
        let scroll = egui::ScrollArea::vertical().id_salt("stain_library_shaders");
        scroll
            .auto_shrink(false)
            .show_rows(&mut list, SHADER_H, names.len(), |ui, range| {
                for (name, kind) in &names[range] {
                    let text = RichText::new(format!("{name} · {kind}")).weak();
                    ui.add_sized(
                        [ui.available_width(), SHADER_H],
                        Label::new(text).truncate(),
                    );
                }
            });
    }
}

/// The line typed, with its buttons, or what came of the last ask.
fn form_line(ui: &mut Ui, stains: &mut Stains, keys: &mut Keys<'_>, clicked: &mut Vec<ScopeId>) {
    if let Some(form) = &mut stains.form {
        let hint = match form.kind {
            Kind::Rename => "name",
            Kind::Import | Kind::Export => "file",
        };
        let width = ui.available_width() - 110.0;
        let edit = ui.add(
            egui::TextEdit::singleline(&mut form.text)
                .hint_text(hint)
                .desired_width(width),
        );
        keys.place(FORM, &edit);
        let entered = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let ok = ui.add(Button::new("OK"));
        keys.place(FORM_OK, &ok);
        if ok.clicked() || entered {
            clicked.push(FORM_OK);
        }
        let cancel = ui.add(Button::new("Cancel"));
        keys.place(FORM_CANCEL, &cancel);
        if cancel.clicked() {
            clicked.push(FORM_CANCEL);
        }
    }
    if let Some(said) = &stains.said {
        ui.add(Label::new(RichText::new(said).small().weak()).truncate())
            .on_hover_text(said);
    }
}
