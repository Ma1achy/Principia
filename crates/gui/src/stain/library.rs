//! The library drawer (render_gui_spec Part II §1; GUI_DESIGN_NOTES § "02 Stain"; 02_stain.png): collapsible, left;
//! the catalogue's groups, each collapsible, its rows filtered by the filter, the stain loaded highlighted, and New,
//! Rename, Import and Export; under the list, a line on your shaders' folder ([`yours`]). Its rows are the engine
//! side's content; selecting one highlights it. Loading a whole graph from a row (§11) is the content's, where it has
//! one for the row. Before the catalogue's groups, which are many, comes "Your stains" ([`your_stains`]), its rows loading their graphs
//! the same way; New keeps the canvas's graph as one, and Rename, Import and Export type one line under the list. A
//! locked row carries the lock badge, and over the list stand the preset loaded, locked or not, and what it measures.

use std::collections::BTreeSet;
use std::f32::consts::FRAC_1_SQRT_2;
use std::path::Path;

use eframe::egui::{
    self, pos2, vec2, Align, Button, Color32, Label, Layout as EguiLayout, Painter, Rect, Response,
    RichText, Sense, Shape, Stroke, Ui, UiBuilder, Vec2, WidgetInfo, WidgetType,
};
use engine::contract::render_state::StainGraph;
use engine::contract::stain::preset::Loaded;

use super::your_stains::{Form, Kind, Stains};
use super::{
    yours, Content, Out, Row, Scratch, BUTTONS, COLLAPSE, FILTER, FORM, FORM_CANCEL, FORM_OK,
    GROUP_IDS, ROW_IDS, YOURS_HEADING, YOURS_IDS,
};
use crate::keyboard::scopes::Scope;
use crate::keyboard::scopes::ScopeId;
use crate::windows::Keys;

/// The filter's hint, as 02_stain.png's.
pub const FILTER_HINT: &str = "filter modes…";
/// The lock badge's accessible name, beside a locked row and the locked preset loaded.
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
    /// The row selected, by its place in the whole library; the stain loaded until one is.
    pub selected: Option<usize>,
    /// The stain of yours selected, by its place; the stain loaded until another is.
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

/// Whether `row` passes `filter`: it holds the filter's text, case aside; an empty filter passes every row.
pub fn passes(row: &str, filter: &str) -> bool {
    row.to_lowercase().contains(&filter.trim().to_lowercase())
}

/// The drawer's lines as they stand: each group with a row the filter passes, then, unless it is closed, those rows.
pub fn visible(c: &Content, state: &State) -> Vec<Item> {
    let mut items = Vec::new();
    for (g, group) in c.library.iter().enumerate().take(GROUP_IDS.len()) {
        let rows: Vec<Item> = group
            .rows
            .iter()
            .filter(|row| passes(row.name, &state.filter))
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

/// The your-stains rows the filter passes, by their place.
pub fn yours_visible(s: &Scratch) -> Vec<usize> {
    s.stains
        .list()
        .iter()
        .enumerate()
        .take(YOURS_IDS.len())
        .filter(|(_, stain)| passes(&stain.name, &s.library.filter))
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
    let rows = yours_visible(s);
    let mut out = Vec::new();
    if !rows.is_empty() {
        out.push(Scope::control(YOURS_HEADING, "Your stains"));
        if !s.library.yours_closed {
            out.extend(
                rows.into_iter()
                    .map(|k| Scope::control(YOURS_IDS[k], super::intern(&s.stains.list()[k].name))),
            );
        }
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

/// Control `id` of the drawer's "Your stains", clicked or Enter on it; whether it is one.
pub fn activate(id: &str, s: &mut Scratch, g: &StainGraph, out: &mut Out) -> bool {
    if let Some(k) = YOURS_IDS.iter().position(|y| *y == id) {
        let Some(stain) = s.stains.list().get(k) else {
            return true;
        };
        // A load, as a library row's: it replaces the graph and is the preset loaded, so it never forks.
        let load = Loaded {
            from: "",
            name: stain.name.clone(),
            locked: false,
            graph: stain.graph.clone(),
        };
        s.library.yours_selected = Some(k);
        s.library.selected = None;
        s.yours.remembered.clear();
        s.canvas.removed.clear();
        out.loads |= load.graph != *g;
        out.select = Some(load);
        return true;
    }
    match id {
        YOURS_HEADING => s.library.yours_closed = !s.library.yours_closed,
        "stain_lib_new" if s.stains.list().len() >= YOURS_IDS.len() => {
            s.stains.said = Some(format!("at most {} stains", YOURS_IDS.len()));
        }
        "stain_lib_new" => {
            let k = s.stains.new_stain(g);
            s.library.yours_selected = Some(k);
            s.library.yours_closed = false;
            s.library.selected = None;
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
                    s.library.selected = None;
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

/// The row highlighted as the stain loaded: the selected row, else the content's, unless that row is locked and the
/// preset loaded is not, so a fork of it is never shown as the preset itself.
pub fn highlighted(c: &Content, state: &State, preset: Option<&Loaded>) -> Option<usize> {
    if state.selected.is_some() {
        return state.selected;
    }
    let k = c.loaded?;
    let forked = at(c, k).is_some_and(|row| row.locked) && preset.is_some_and(|p| !p.locked);
    (!forked).then_some(k)
}

/// What the drawer says over its list: the preset loaded, with the badge if it is locked, and what the row it is
/// measures.
pub fn heading(
    c: &Content,
    state: &State,
    preset: Option<&Loaded>,
) -> (String, bool, Option<String>) {
    let k = highlighted(c, state, preset).filter(|_| state.selected.is_none());
    let row = k.and_then(|k| at(c, k));
    let (name, locked) = match (preset, row) {
        (Some(p), _) => (p.name.clone(), p.locked),
        (None, Some(row)) => (row.name.to_owned(), row.locked),
        (None, None) => (String::new(), false),
    };
    (name, locked, row.and_then(|row| row.measure.clone()))
}

/// The lock badge in `rect`, painted, and its accessible name.
// Painted, not a glyph: no font of the theme has U+1F512, which draws as a stray mark.
fn badge(ui: &Ui, rect: Rect, response: Response) -> Response {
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

/// The count beside the filter: the catalogue's modes, or, filtering, the rows that pass.
pub fn count(c: &Content, state: &State) -> u32 {
    if state.filter.trim().is_empty() {
        return c.modes;
    }
    let passing = c
        .library
        .iter()
        .flat_map(|g| g.rows.iter())
        .filter(|row| passes(row.name, &state.filter))
        .count();
    u32::try_from(passing).unwrap_or(u32::MAX)
}

/// The height under the list kept for the preset loaded and its measure: fixed, so loading a row never moves the rows.
pub const NOW_H: f32 = 64.0;

/// Draws, in `rect`, the preset loaded, the badge if it is locked, and what it measures.
fn loaded_box(ui: &mut Ui, rect: Rect, c: &Content, state: &State, preset: Option<&Loaded>) {
    let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
    ui.painter()
        .line_segment([rect.left_top(), rect.right_top()], stroke);
    let mut ui = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(vec2(0.0, 4.0))));
    ui.set_clip_rect(rect);
    let (name, locked, measure) = heading(c, state, preset);
    ui.horizontal(|ui| {
        ui.label(RichText::new(name).strong());
        if locked {
            let (rect, response) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
            badge(ui, rect, response);
        }
    });
    if let Some(measure) = measure {
        let text = Label::new(RichText::new(&measure).small().weak()).wrap();
        ui.add(text).on_hover_text(measure);
    }
}

/// The open drawer's list and its foot, the four buttons', in `rect`: inset 12 points across and 10 down, the foot
/// the last 30.
pub fn areas(rect: Rect) -> (Rect, Rect) {
    let inner = rect.shrink2(vec2(12.0, 10.0));
    let top = inner.max.y - 30.0;
    (
        Rect::from_min_max(inner.min, pos2(inner.max.x, top)),
        Rect::from_min_max(pos2(inner.min.x, top), inner.max),
    )
}

/// Draws the drawer in `rect`: collapsed, its strip and expand; open, its heading, filter, groups and rows, and the
/// four buttons at its foot.
#[allow(clippy::too_many_arguments)] // Reason: the drawer's parts are the page's own, borrowed apart.
pub fn show(
    ui: &mut Ui,
    rect: Rect,
    content: Option<&Content>,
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
    let (list, foot) = areas(rect);
    let (list, line) = list.split_top_bottom_at_y(list.max.y - yours::SHELF_H);
    let (list, now) = list.split_top_bottom_at_y(list.max.y - NOW_H);
    let typed = stains.form.is_some() || stains.said.is_some();
    let (list, typing) = list.split_top_bottom_at_y(list.max.y - if typed { FORM_H } else { 0.0 });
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
        let n = content.map_or(0, |c| count(c, state));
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
                // Justified, so each row spans the drawer and reads from its left edge, as 02_stain.png's.
                ui.with_layout(EguiLayout::top_down_justified(Align::LEFT), |ui| {
                    yours_rows(ui, state, stains, keys, clicked);
                    for item in visible(c, state) {
                        match item {
                            Item::Group(g, title) => {
                                ui.add_space(6.0);
                                let arrow = if state.closed.contains(&g) {
                                    "▸"
                                } else {
                                    "▾"
                                };
                                let heading = ui.add(
                                    Button::new(RichText::new(format!("{arrow} {title}")).strong())
                                        .frame(false),
                                );
                                if heading.clicked() {
                                    clicked.push(GROUP_IDS[g]);
                                }
                                keys.place(GROUP_IDS[g], &heading);
                            }
                            Item::Row(k, name) => {
                                let row = ui
                                    .add(Button::selectable(
                                        loaded == Some(k),
                                        format!("   {name}"),
                                    ))
                                    .on_hover_ui(|ui| {
                                        ui.label(at(c, k).map_or("", |row| &row.from));
                                    });
                                if row.clicked() {
                                    clicked.push(ROW_IDS[k]);
                                }
                                keys.place(ROW_IDS[k], &row);
                                // Apart from the row's text, which is its name as the keyboard and the search read it.
                                if at(c, k).is_some_and(|row| row.locked) {
                                    let r = row.rect;
                                    let badge_rect =
                                        Rect::from_min_max(pos2(r.max.x - 24.0, r.min.y), r.max);
                                    let id = ui.id().with(("lock_badge", k));
                                    let response = ui.interact(badge_rect, id, Sense::hover());
                                    badge(ui, badge_rect, response);
                                }
                            }
                        }
                    }
                });
            });
        loaded_box(ui, now, c, state, preset);
        let mut strip = ui.new_child(UiBuilder::new().max_rect(line));
        yours::line(&mut strip, &c.yours, keys, clicked);
    }
    if typed {
        let mut line = ui.new_child(
            UiBuilder::new()
                .max_rect(typing)
                .layout(EguiLayout::left_to_right(Align::Center)),
        );
        form_line(&mut line, stains, keys, clicked);
    }
    let mut row = ui.new_child(
        UiBuilder::new()
            .max_rect(foot)
            .layout(EguiLayout::left_to_right(Align::Center)),
    );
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
}

/// The height under the list for the line typed for Rename, Import or Export, and what came of it.
pub const FORM_H: f32 = 30.0;

/// "Your stains" in the list: its heading and the rows the filter passes.
fn yours_rows(
    ui: &mut Ui,
    state: &mut State,
    stains: &Stains,
    keys: &mut Keys<'_>,
    clicked: &mut Vec<ScopeId>,
) {
    let rows: Vec<usize> = stains
        .list()
        .iter()
        .enumerate()
        .take(YOURS_IDS.len())
        .filter(|(_, stain)| passes(&stain.name, &state.filter))
        .map(|(k, _)| k)
        .collect();
    if rows.is_empty() {
        return;
    }
    ui.add_space(6.0);
    let arrow = if state.yours_closed { "▸" } else { "▾" };
    let heading =
        ui.add(Button::new(RichText::new(format!("{arrow} Your stains")).strong()).frame(false));
    if heading.clicked() {
        clicked.push(YOURS_HEADING);
    }
    keys.place(YOURS_HEADING, &heading);
    if state.yours_closed {
        return;
    }
    for k in rows {
        let name = &stains.list()[k].name;
        let row = ui.add(Button::selectable(
            state.yours_selected == Some(k),
            format!("   {name}"),
        ));
        if row.clicked() {
            clicked.push(YOURS_IDS[k]);
        }
        keys.place(YOURS_IDS[k], &row);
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
