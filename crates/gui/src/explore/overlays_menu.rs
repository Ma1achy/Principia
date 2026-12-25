//! Overlays ▾: the top bar's menu of the overlay set's twenty-one toggles, in their three groups, each with its Alt+digit
//! shortcut where it has one, then **all off** and **save as default**. A toggle, or all off, is one `SetField` on
//! `RenderState`'s overlay set, undoable; what is on is drawn by the overlay pass of the line engine (the mock, quad
//! bounds over its stand-in), and the GUI draws nothing else over the figure. The Debug group holds the six quad
//! toggles ([`crate::explore::quad_overlay`]) before the diagnostics of the integrator. The menu is a popup the user
//! opens over the figure. It is the top bar's `overlays` scope: Enter opens it on its first entry, the arrows move between
//! the entries, Enter on one acts as its click.
//! The line system's entries follow the toggles; on the free-fall plane they include two of its own, its landmarks and
//! its equator ([`LANDMARKS`], [`EQUATOR`]), listed on that chart only.
//!
//! **The shortcuts**: ten digits cannot give twenty-one toggles one each. Quad lines takes Alt+1, the diagnostics after the
//! quad toggles Alt+2 to Alt+9 then Alt+0, the chart and stain groups Alt+Shift+1 to Alt+Shift+6 ([`SHORTCUT_KEYS`]),
//! and the five quad toggles that hang on quad lines have none. They act whenever the egui layer is shown and no text
//! field holds the keyboard. They are read from key events, never from text, since macOS's Option+digit types a character.

use std::sync::OnceLock;

use eframe::egui::{self, Key, Modifiers, RichText, Ui};
use engine::contract::render_state::Overlays;
use engine::render::lines::axes::Preset;

use crate::app::Actions;
use crate::explore::lines::{Act, LinesState};
use crate::explore::points::{Act as PointAct, PointsState};
use crate::explore::symmetry_overlay::{Entry, NO_DUPLICATES};
use crate::keyboard::scopes::{Scope, ScopeId, ScopeTree};
use crate::keyboard::Keyboard;

/// The menu's scope, the top bar's control.
pub const MENU: ScopeId = "overlays";

/// The toggles' scopes and labels, in §G2's order.
pub const TOGGLES: [(ScopeId, &str); 21] = [
    ("ov_quad_lines", "quad lines"),
    ("ov_texel_grid", "texel grid"),
    ("ov_quad_labels", "quad address and level"),
    ("ov_queue_ranks", "queue rank"),
    ("ov_cancelled_quads", "cancelled quads"),
    ("ov_cache_state", "cache state"),
    ("ov_depth_colouring", "depth colouring"),
    ("ov_priority_heatmap", "priority heatmap"),
    ("ov_unresolved", "unresolved"),
    ("ov_split_merge", "split / merge activity"),
    ("ov_substep_density", "substep density"),
    ("ov_substep_cap", "substep cap hits"),
    ("ov_nan_invalid", "NaN / invalid pixels"),
    ("ov_energy_drift", "energy drift"),
    ("ov_forbidden_region", "forbidden region"),
    ("ov_grid", "grid"),
    ("ov_burrau_lattice", "Burrau lattice (primitive triples)"),
    ("ov_clamped_saturated", "clamped / saturated areas"),
    ("ov_chart_outline", "outline the chart's primary square"),
    ("ov_class_edges", "class edges"),
    ("ov_t_end_contours", "t_end contours"),
];

/// The grid's place among [`TOGGLES`].
pub const GRID_INDEX: usize = 15;

/// The groups, each a heading and how many toggles of [`TOGGLES`] it holds, in order (fourteen, five, two). The first is
/// every diagnostic of the quadtree (the quad lines and what hangs on them) and the integrator; the chart's grid is the
/// one the line system draws.
pub const GROUPS: [(&str, usize); 3] = [("DEBUG", 14), ("CHART", 5), ("STAIN", 2)];

/// Show or hide every line.
pub const ALL_LINES: (ScopeId, &str) = ("lines_all", "all lines");

/// The free-fall plane's landmarks and equator, listed on that chart only.
pub const LANDMARKS: (ScopeId, &str) = ("lines_landmarks", "landmarks");
pub const EQUATOR: (ScopeId, &str) = ("lines_equator", "equator (η = 0)");
/// The Šuvakov plane's second overlay, on the equator's toggle: the edge of the bound region, `E = 0`.
pub const BOUND_EDGE: (ScopeId, &str) = ("lines_equator", "bound edge (E = 0)");
/// The side-ratio plane's second overlay, on the equator's toggle: the edge past which the sides close no triangle.
pub const COLLINEAR_EDGE: (ScopeId, &str) = ("lines_equator", "collinear edge");
/// The symmetry filter, on every chart that declares symmetries: each pair drawn once, the other member blank.
// The plan is unclear here; chose Overlays ▾ over the Chart builder because the builder applies latent planes only, and
// no latent plane declares a symmetry.
pub const SYMMETRY: (ScopeId, &str) = ("lines_symmetry", "symmetry pairs shown once");

/// The chart whose own overlays the menu lists, where it has them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaneOverlays {
    /// The free-fall plane: its landmarks and its equator.
    FreeFall,
    /// The Šuvakov plane: its orbit markers and the edge of its bound region.
    Suvakov,
    /// The side-ratio plane: its landmarks and its collinear edge.
    SideRatio,
}

/// The most contour sets the menu has entries for.
pub const SET_IDS: [ScopeId; 4] = ["lines_set_0", "lines_set_1", "lines_set_2", "lines_set_3"];

/// Each axes setting's scope and the label the variants board gives it, in its order.
pub const AXES: [(ScopeId, &str, Preset); 8] = [
    ("lines_axes_sparse", "Sparse", Preset::Sparse),
    ("lines_axes_default", "Default", Preset::Screen),
    ("lines_axes_dense", "Dense minor", Preset::DenseMinor),
    (
        "lines_axes_stride",
        "Count, label every other",
        Preset::CountStride,
    ),
    ("lines_axes_four", "Four sides, framed", Preset::FourFramed),
    ("lines_axes_across", "Top and right, across", Preset::Across),
    ("lines_axes_inside", "Inside the figure", Preset::Inside),
    ("lines_axes_ends", "Ends only", Preset::EndsOnly),
];

/// The line system's entries in the order the menu draws them, below the toggles.
pub fn line_entries() -> Vec<ScopeId> {
    let mut ids = vec![ALL_LINES.0];
    ids.extend(SET_IDS);
    ids.extend([LANDMARKS.0, EQUATOR.0, SYMMETRY.0]);
    ids.extend(AXES.iter().map(|(id, _, _)| *id));
    ids.extend([POINTS_SHOW.0, POINTS_NAME.0, POINTS_SAVE.0]);
    ids.extend(point_ids().iter().map(|(id, _)| *id));
    ids.extend(similar_ids().iter().map(|(id, _, _)| *id));
    // Don't list these with the contour sets: the arrows would go through all of them to reach the rows below.
    ids.extend(primitive_ids().iter().map(|(id, _, _)| *id));
    ids
}

/// The removal of the point in each place of the list, by place: the list holds at most `MAX_POINTS`.
pub fn point_ids() -> &'static [(ScopeId, String)] {
    static IDS: OnceLock<Vec<(ScopeId, String)>> = OnceLock::new();
    IDS.get_or_init(|| {
        (0..crate::explore::points::MAX_POINTS)
            .map(|i| {
                let id: ScopeId = Box::leak(format!("points_remove_{i}").into_boxed_str());
                (id, format!("remove point {}", i + 1))
            })
            .collect()
    })
}

/// The scope of each registry property's similar-systems switch, with the property it names and its label: not the bare
/// property, which a row of the Manifold view may carry too.
pub fn similar_ids() -> &'static [(ScopeId, &'static str, &'static str)] {
    static IDS: OnceLock<Vec<(ScopeId, &'static str, &'static str)>> = OnceLock::new();
    IDS.get_or_init(|| {
        crate::explore::points::properties()
            .into_iter()
            .map(|name| {
                let id: ScopeId = Box::leak(format!("points_similar_{name}").into_boxed_str());
                let label: &'static str = Box::leak(format!("similar {name}").into_boxed_str());
                (id, name, label)
            })
            .collect()
    })
}

/// The scope of each registered primitive's contours, with its name and its label.
pub fn primitive_ids() -> &'static [(ScopeId, &'static str, &'static str)] {
    static IDS: OnceLock<Vec<(ScopeId, &'static str, &'static str)>> = OnceLock::new();
    IDS.get_or_init(|| {
        engine::contours::primitives()
            .map(|name| {
                let id: ScopeId = Box::leak(format!("lines_primitive_{name}").into_boxed_str());
                let label: &'static str = Box::leak(format!("contours of {name}").into_boxed_str());
                (id, name, label)
            })
            .collect()
    })
}

/// The menu's width, in points (a look choice, R-390).
pub const MENU_W: f32 = 320.0;

/// "all off".
pub const ALL_OFF: (ScopeId, &str) = ("ov_all_off", "all off");
/// "save as default".
pub const SAVE_DEFAULT: (ScopeId, &str) = ("ov_save_default", "save as default");

/// The points of interest's switch and its save button.
pub const POINTS_SHOW: (ScopeId, &str) = ("points_show", "points of interest");
pub const POINTS_SAVE: (ScopeId, &str) = ("points_save", "save point");
/// The name to save the pixel as.
pub const POINTS_NAME: (ScopeId, &str) = ("points_name", "point name");

/// Each toggle's shortcut: its digit key and whether Shift is held with Alt, or none. Ten digits and the same six with
/// Shift give sixteen, so the five quad toggles after quad lines have none: they are for reading one quad at a time,
/// reached by the menu and the keyboard's arrows.
pub const SHORTCUT_KEYS: [Option<(Key, bool)>; 21] = [
    Some((Key::Num1, false)),
    None,
    None,
    None,
    None,
    None,
    Some((Key::Num2, false)),
    Some((Key::Num3, false)),
    Some((Key::Num4, false)),
    Some((Key::Num5, false)),
    Some((Key::Num6, false)),
    Some((Key::Num7, false)),
    Some((Key::Num8, false)),
    Some((Key::Num9, false)),
    Some((Key::Num0, false)),
    Some((Key::Num1, true)),
    Some((Key::Num2, true)),
    Some((Key::Num3, true)),
    Some((Key::Num4, true)),
    Some((Key::Num5, true)),
    Some((Key::Num6, true)),
];

/// Toggle `i`'s shortcut as the menu shows it: "Alt+1", or "Alt+Shift+1"; none where it has none.
pub fn shortcut_label(i: usize) -> Option<String> {
    let (key, shift) = SHORTCUT_KEYS[i]?;
    let digit = key.name();
    Some(if shift {
        format!("Alt+Shift+{digit}")
    } else {
        format!("Alt+{digit}")
    })
}

/// Joins the menu's entries to `tree`, under the top bar's Overlays ▾: the toggles, the line system's entries, then
/// all off and save as default.
pub fn register(tree: &mut ScopeTree) {
    for (id, label) in TOGGLES {
        tree.register(Some(MENU), Scope::control(id, label));
    }
    tree.register(Some(MENU), Scope::control(ALL_LINES.0, ALL_LINES.1));
    for id in SET_IDS {
        tree.register(Some(MENU), Scope::control(id, "contour set"));
    }
    for (id, label) in [LANDMARKS, EQUATOR, SYMMETRY] {
        tree.register(Some(MENU), Scope::control(id, label));
    }
    for (id, label, _) in AXES {
        tree.register(Some(MENU), Scope::control(id, label));
    }
    for (id, label) in [POINTS_SHOW, POINTS_NAME, POINTS_SAVE] {
        tree.register(Some(MENU), Scope::control(id, label));
    }
    for (id, label) in point_ids() {
        tree.register(Some(MENU), Scope::control(id, label));
    }
    for (id, _, label) in similar_ids().iter().chain(primitive_ids()) {
        tree.register(Some(MENU), Scope::control(id, label));
    }
    tree.register(Some(MENU), Scope::control(ALL_OFF.0, ALL_OFF.1));
    tree.register(Some(MENU), Scope::control(SAVE_DEFAULT.0, SAVE_DEFAULT.1));
    tree.register_shortcut(
        "Alt+1 … Alt+0, Alt+Shift+1 … 6",
        "toggle an overlay that has one, in Overlays ▾'s order",
    );
}

/// Toggle `i` of `overlays`, in [`TOGGLES`]' order.
pub fn flag(overlays: &mut Overlays, i: usize) -> &mut bool {
    match i {
        0 => &mut overlays.quad_lines,
        1 => &mut overlays.texel_grid,
        2 => &mut overlays.quad_labels,
        3 => &mut overlays.queue_ranks,
        4 => &mut overlays.cancelled_quads,
        5 => &mut overlays.cache_state,
        6 => &mut overlays.depth_colouring,
        7 => &mut overlays.priority_heatmap,
        8 => &mut overlays.unresolved,
        9 => &mut overlays.split_merge_activity,
        10 => &mut overlays.substep_density,
        11 => &mut overlays.substep_cap_hits,
        12 => &mut overlays.nan_invalid_pixels,
        13 => &mut overlays.energy_drift,
        14 => &mut overlays.forbidden_region,
        15 => &mut overlays.grid,
        16 => &mut overlays.burrau_lattice,
        17 => &mut overlays.clamped_saturated,
        18 => &mut overlays.chart_outline,
        19 => &mut overlays.class_edges,
        20 => &mut overlays.t_end_contours,
        _ => panic!("no overlay {i}: there are {}", TOGGLES.len()),
    }
}

/// How many overlays are on: Overlays ▾'s count (§G2).
pub fn count_on(overlays: &Overlays) -> u32 {
    let mut o = overlays.clone();
    (0..TOGGLES.len()).filter(|i| *flag(&mut o, *i)).count() as u32
}

/// `overlays` with toggle `i` flipped.
pub fn toggled(overlays: &Overlays, i: usize) -> Overlays {
    let mut o = overlays.clone();
    let f = flag(&mut o, i);
    *f = !*f;
    o
}

/// The toggles the key events in `events` ask for, in order: each a press of a [`SHORTCUT_KEYS`] digit with Alt, and
/// with Shift exactly when the shortcut has it, and no Ctrl or Cmd.
pub fn shortcut_presses(events: &[egui::Event]) -> Vec<usize> {
    events
        .iter()
        .filter_map(|e| match e {
            egui::Event::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } => shortcut_of(*key, *modifiers),
            _ => None,
        })
        .collect()
}

/// The toggle `key` with `modifiers` is the shortcut of, if any.
pub fn shortcut_of(key: Key, modifiers: Modifiers) -> Option<usize> {
    if !modifiers.alt || modifiers.ctrl || modifiers.command || modifiers.mac_cmd {
        return None;
    }
    SHORTCUT_KEYS
        .iter()
        .position(|s| *s == Some((key, modifiers.shift)))
}

/// Enter on the menu's entry `id`, as its click: a toggle flips its overlay, all off clears them, save as default
/// keeps the set as the default, and a line entry is an [`Act`] on the app's line settings (display only, never the
/// engine).
pub fn activate(id: &str, overlays: &Overlays, actions: &mut Actions) {
    if let Some(i) = TOGGLES.iter().position(|(t, _)| *t == id) {
        actions.overlays = Some(toggled(overlays, i));
    } else if id == ALL_OFF.0 {
        actions.overlays = Some(Overlays::off());
    } else if id == SAVE_DEFAULT.0 {
        actions.save_overlays = true;
    } else if id == ALL_LINES.0 {
        actions.lines.push(Act::All);
    } else if let Some(i) = SET_IDS.iter().position(|s| *s == id) {
        actions.lines.push(Act::Set(i));
    } else if let Some((_, name, _)) = primitive_ids().iter().find(|(s, _, _)| *s == id) {
        actions.lines.push(Act::Primitive(name));
    } else if id == LANDMARKS.0 {
        actions.lines.push(Act::Landmarks);
    } else if id == EQUATOR.0 {
        actions.lines.push(Act::Equator);
    } else if id == SYMMETRY.0 {
        actions.lines.push(Act::Symmetry);
    } else if let Some((_, _, preset)) = AXES.iter().find(|(s, _, _)| *s == id) {
        actions.lines.push(Act::Axes(*preset));
    } else if id == POINTS_SHOW.0 {
        actions.points.push(PointAct::Show);
    } else if id == POINTS_SAVE.0 || id == POINTS_NAME.0 {
        actions.points.push(PointAct::SaveDraft);
    } else if let Some(i) = point_ids().iter().position(|(p, _)| *p == id) {
        actions.points.push(PointAct::RemoveAt(i));
    } else if let Some((_, name, _)) = similar_ids().iter().find(|(s, _, _)| *s == id) {
        actions.points.push(PointAct::Similar((*name).to_owned()));
    }
}

/// The menu's content, in its popup `ui`: the groups' headings and toggles, each with its shortcut, the line system's
/// contour sets and axes settings, in a list that scrolls where the window is too short for it; then all off and save as
/// default, always in view.
pub fn show(
    ui: &mut Ui,
    overlays: &Overlays,
    lines: &LinesState,
    (free_fall, symmetry): (Option<PlaneOverlays>, Option<Entry>),
    keyboard: &mut Keyboard,
    actions: &mut Actions,
) {
    ui.set_min_width(MENU_W);
    ui.set_max_width(MENU_W);
    let room = ui.ctx().content_rect().bottom() - ui.cursor().top() - FOOT_H;
    // The least height too: a popup offers its content only a default size.
    egui::ScrollArea::vertical()
        .max_height(room)
        .min_scrolled_height(room)
        .show(ui, |ui| {
            show_entries(
                ui,
                overlays,
                lines,
                (free_fall, symmetry),
                keyboard,
                actions,
            );
        });
    ui.separator();
    ui.horizontal(|row| {
        for (id, label) in [ALL_OFF, SAVE_DEFAULT] {
            let button = row.button(label);
            keyboard.place_widget(id, &button);
            if button.clicked() {
                activate(id, overlays, actions);
            }
        }
    });
}

/// The menu's entries but its last two.
fn show_entries(
    ui: &mut Ui,
    overlays: &Overlays,
    lines: &LinesState,
    (free_fall, symmetry): (Option<PlaneOverlays>, Option<Entry>),
    keyboard: &mut Keyboard,
    actions: &mut Actions,
) {
    let mut i = 0;
    for (heading, n) in GROUPS {
        ui.label(RichText::new(heading).weak().small());
        for _ in 0..n {
            let (id, label) = TOGGLES[i];
            let mut on = *flag(&mut overlays.clone(), i);
            let row = ui.horizontal(|row| {
                let check = row.checkbox(&mut on, label);
                row.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                    if let Some(label) = shortcut_label(i) {
                        r.label(RichText::new(label).monospace().weak());
                    }
                });
                check
            });
            keyboard.place_widget(id, &row.inner);
            if row.inner.changed() {
                actions.overlays = Some(toggled(overlays, i));
            }
            i += 1;
        }
    }
    show_lines(
        ui,
        lines,
        overlays.grid,
        (free_fall, symmetry),
        keyboard,
        actions,
    );
    show_points(ui, &lines.points, keyboard, actions);
    ui.separator();
    ui.label(RichText::new("CONTOURS OF A PRIMITIVE").weak().small());
    for name in show_list(ui, primitive_ids(), keyboard, |name| {
        lines.draws_primitive(name)
    }) {
        actions.lines.push(Act::Primitive(name));
    }
}

/// The line system's part of the menu: the switch for every line (its count is the sets shown, the grid and the axes),
/// the contour sets and the axes settings. The grid is CHART's toggle, not repeated here.
fn show_lines(
    ui: &mut Ui,
    state: &LinesState,
    grid: bool,
    (free_fall, symmetry): (Option<PlaneOverlays>, Option<Entry>),
    keyboard: &mut Keyboard,
    actions: &mut Actions,
) {
    ui.separator();
    let mut all = state.visible;
    let label = format!("{} ({})", ALL_LINES.1, state.count(grid));
    let check = ui.checkbox(&mut all, label);
    keyboard.place_widget(ALL_LINES.0, &check);
    if check.changed() {
        actions.lines.push(Act::All);
    }
    ui.label(RichText::new("CONTOURS").weak().small());
    for (i, set) in state.own_sets().take_while(|(i, _)| *i < SET_IDS.len()) {
        let mut on = set.visible;
        let check = ui.checkbox(&mut on, &set.name);
        keyboard.place_widget(SET_IDS[i], &check);
        if check.changed() {
            actions.lines.push(Act::Set(i));
        }
    }
    if let Some(entry) = symmetry {
        ui.label(RichText::new("SYMMETRY").weak().small());
        let check = match entry {
            Entry::Live(legend) => {
                let mut on = state.symmetry;
                ui.checkbox(&mut on, SYMMETRY.1).on_hover_text(legend)
            }
            Entry::NoDuplicates => {
                // The box shows the filter's state, held for the next chart with pairs, though nothing paints here.
                let mut on = state.symmetry;
                ui.add_enabled(false, egui::Checkbox::new(&mut on, NO_DUPLICATES))
            }
        };
        keyboard.place_widget(SYMMETRY.0, &check);
        if check.changed() {
            actions.lines.push(Act::Symmetry);
        }
    }
    if let Some(plane) = free_fall {
        let (heading, second) = match plane {
            PlaneOverlays::Suvakov => ("ŠUVAKOV PLANE", BOUND_EDGE),
            PlaneOverlays::SideRatio => ("SIDE RATIOS", COLLINEAR_EDGE),
            PlaneOverlays::FreeFall => ("FREE-FALL PLANE", EQUATOR),
        };
        ui.label(RichText::new(heading).weak().small());
        for ((id, label), on, act) in [
            (LANDMARKS, state.landmarks, Act::Landmarks),
            (second, state.equator, Act::Equator),
        ] {
            let mut on = on;
            let check = ui.checkbox(&mut on, label);
            keyboard.place_widget(id, &check);
            if check.changed() {
                actions.lines.push(act);
            }
        }
    }
    ui.label(RichText::new("AXES").weak().small());
    for (id, label, preset) in AXES {
        let response = ui.radio(state.preset == preset, label);
        keyboard.place_widget(id, &response);
        if response.clicked() {
            actions.lines.push(Act::Axes(preset));
        }
    }
}

/// The points of interest's part of the menu: the switch for their stars and contours, the name to save the pixel last
/// under the cursor as, each saved point with its removal, and the registry properties whose contours pass through them.
/// A refused input has its note beside the name.
fn show_points(ui: &mut Ui, state: &PointsState, keyboard: &mut Keyboard, actions: &mut Actions) {
    ui.separator();
    let mut on = state.show;
    let check = ui.checkbox(&mut on, POINTS_SHOW.1);
    keyboard.place_widget(POINTS_SHOW.0, &check);
    if check.changed() {
        actions.points.push(PointAct::Show);
    }
    ui.horizontal(|row| {
        let mut draft = state.draft.clone();
        let name = row.add(egui::TextEdit::singleline(&mut draft).desired_width(140.0));
        keyboard.place_widget(POINTS_NAME.0, &name);
        if name.changed() {
            actions.points.push(PointAct::Draft(draft));
        }
        let save = row.button(POINTS_SAVE.1);
        keyboard.place_widget(POINTS_SAVE.0, &save);
        if save.clicked() {
            actions.points.push(PointAct::SaveDraft);
        }
    });
    if let Some(note) = &state.note {
        ui.label(RichText::new(note).small());
    }
    for ((id, _), point) in point_ids().iter().zip(state.store.points()) {
        ui.horizontal(|row| {
            row.label(&point.name);
            let remove = row.small_button("✕");
            keyboard.place_widget(id, &remove);
            if remove.clicked() {
                actions.points.push(PointAct::Remove(point.name.clone()));
            }
        });
    }
    if state.store.points().is_empty() {
        return;
    }
    ui.label(RichText::new("SIMILAR SYSTEMS").weak().small());
    for name in show_list(ui, similar_ids(), keyboard, |name| {
        state.similar.iter().any(|s| s == name)
    }) {
        actions.points.push(PointAct::Similar(name.to_owned()));
    }
}

/// The height under the menu's list, in points: its last row, the rule above it and the popup's frame.
const FOOT_H: f32 = 48.0;

/// The height of a list of the registry's rows, in points.
const LIST_H: f32 = 120.0;

/// A list of the registry's rows, scrolled on its own, each a box ticked where `on` says so; the names clicked.
fn show_list(
    ui: &mut Ui,
    rows: &'static [(ScopeId, &'static str, &'static str)],
    keyboard: &mut Keyboard,
    on: impl Fn(&str) -> bool,
) -> Vec<&'static str> {
    let mut clicked = Vec::new();
    // The list keeps the request to show a row of its own: ask the menu for the list itself.
    let reveals = rows.iter().any(|(id, _, _)| keyboard.reveals(id));
    let list = egui::ScrollArea::vertical()
        .max_height(LIST_H)
        .min_scrolled_height(LIST_H)
        .id_salt(rows.first().map(|(id, _, _)| id))
        .show(ui, |ui| {
            for (id, name, _) in rows {
                let mut ticked = on(name);
                let check = ui.checkbox(&mut ticked, *name);
                keyboard.place_widget(id, &check);
                if check.changed() {
                    clicked.push(*name);
                }
            }
        });
    if reveals {
        ui.scroll_to_rect(list.inner_rect, None);
    }
    clicked
}
