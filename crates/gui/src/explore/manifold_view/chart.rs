//! Chart (render_gui_spec §G2): the preset, named by its axes; the two basis vectors `q₁`, `q₂`, each with an edit
//! button, which opens its eight components for drag or typing; Chart builder…, which opens its window (TASK-M6-28);
//! and the chart's kind. A preset keeps the zoom; locked, it turns about the pin, as every basis edit does
//! ([`super::about_the_pin`], §G4). A preset, or a basis edit, whose plane takes the slice normal moves it off the
//! plane by the slice-axis rule in the same edit, a target following ([`super::plane_edit`]; R-459 G4). The shape
//! sphere's projection selector is a later task's, and there is no hemisphere toggle (the chart is the whole sphere): the
//! mock's charts are all affine.
//!
//! After Chart builder…, Save view as chart ([`super::saved`]): the preset selector's Saved group lists the saved charts
//! under the presets, each with its provenance; while one is active the header shows its provenance, and the selector's
//! row renames and deletes it.

use eframe::egui::{
    self, Area, Button, ComboBox, DragValue, Frame, Grid, Id, Label, Order, Rect, RichText,
    TextEdit, Ui,
};
use engine::contract::set_field::SetField;
use engine::contract::sim_config::{ChartId, Latent, SimConfig};
use engine::outcome_presets::{
    escape_summary, masses_edit, masses_of, provenance, suvakov_edit, suvakov_m3_of, Preset,
};

use super::saved::{self, Switch};
use super::{
    about_the_pin, agreeing, axis, close_under_console, plane_edit, row, row_ui, Out, Panel,
    Scratch, View, AXES, BUILDER, DECODER, PRESET, PRESETS, Q1_COMPONENTS, Q1_EDIT, Q2_COMPONENTS,
    Q2_EDIT,
};

/// The Links row's button.
pub const DECODER_TEXT: &str = "Decoder…";
/// The Links row's label.
pub const LINKS_LABEL: &str = "Links";

/// The Links row's tooltip: the blocks off their default, or that none is.
pub fn links_tooltip(links: &engine::contract::sim_config::Links) -> String {
    let off = engine::contract::links::off_default(links);
    if off.is_empty() {
        return "every block at its default link".to_owned();
    }
    let named: Vec<&str> = off.iter().map(|b| b.title()).collect();
    format!("off the default: {}", named.join(", "))
}

/// The picker's heading over the reference apps' charts.
pub const REFERENCE_GROUP: &str = "Reference charts (prin-rs, principia-ii)";
/// The picker's heading over the outcome presets.
pub const OUTCOME_GROUP: &str = "Outcome presets (L ≠ 0)";
/// The label of the held `L_z` row.
pub const HELD_LABEL: &str = "held L_z";
/// The label of the free-fall plane's masses row, which stands where the held `L_z` row is.
pub const MASSES_LABEL: &str = "masses m₀:m₁:m₂";
/// The label of the Šuvakov plane's middle-mass row.
pub const MIDDLE_MASS_LABEL: &str = "middle mass m₃";
/// The label of the escape criterion row.
pub const ESCAPE_LABEL: &str = "escape";
/// The `L_z` a hold takes when it is first turned on: the simplex preset's.
pub const HELD_DEFAULT: f64 = 0.25;

/// The range a typed mass takes, as a ratio: any positive value, bounded so the normalised mass survives f32.
const MASS_RANGE: std::ops::RangeInclusive<f64> = 0.001..=1000.0;

/// The range a typed middle mass takes, in units of the outer bodies' mass: the atlas's eight values lie inside.
const MIDDLE_MASS_RANGE: std::ops::RangeInclusive<f64> = 0.01..=100.0;

/// The width of a row's label, in points (a look choice, R-390).
pub const LABEL_W: f32 = 92.0;
/// The width of a basis editor's field, in points (a look choice, R-390): four to a row fit the panel.
pub const EDITOR_FIELD_W: f32 = 44.0;
/// The width of the selector's rename and delete buttons, in points (a look choice).
pub const BUTTONS_W: f32 = 96.0;
/// The height of a component's field in the basis editor, in points (a look choice, R-390).
pub const EDITOR_FIELD_H: f32 = 18.0;

/// The basis of preset `preset` at `view`'s scale: `q₁ = σ e_a`, `q₂ = σ e_b`.
pub fn preset_basis(view: View, preset: usize) -> (Latent, Latent) {
    let (a, b) = PRESETS[preset];
    (axis(a, view.scale), axis(b, view.scale))
}

/// The edit that switches `sim`'s chart, read as `view`, to preset `preset`, keeping its scale: the basis
/// [`preset_basis`], with the slice frame following the new plane in the same edit where the plane takes the normal or
/// a target ([`plane_edit`]; R-459 G4).
pub fn preset_edit(sim: &SimConfig, view: View, preset: usize) -> SetField {
    plane_edit(sim, preset_basis(view, preset))
}

/// Preset `preset`'s name, as the picker lists it and its pin is kept by.
pub fn preset_name(preset: usize) -> String {
    let (a, b) = PRESETS[preset];
    format!("{} × {}", AXES[a], AXES[b])
}

/// The pick of the outcome preset `preset`: the chart, the horizon and the stop option as one command, one history entry.
pub fn pick_outcome(
    sim: &SimConfig,
    preset: engine::outcome_presets::Preset,
    scratch: &mut Scratch,
    out: &mut Out,
) {
    let mut command: Vec<SetField> = preset
        .edits(sim)
        .into_iter()
        .map(|field| SetField {
            edit: engine::contract::set_field::Edit::Sim(field),
            no_history: false,
        })
        .collect();
    // The stain that shows the class and the time the march ended, as the preset's provenance states.
    if let Ok(graph) = engine::presets::outcome_t_end() {
        command.push(SetField {
            edit: engine::contract::set_field::Edit::Render(
                engine::contract::set_field::RenderField::StainGraph(graph),
            ),
            no_history: false,
        });
    }
    if scratch.charts.is_marked() {
        out.chart = Some(Switch::Leave(command));
    } else {
        out.send_command(command);
    }
}

/// The pick of the reference chart `preset`: the plane, its slice frame and the horizon as one command, one history entry.
pub fn pick_reference(
    sim: &SimConfig,
    preset: engine::chart_presets::ChartPreset,
    scratch: &mut Scratch,
    out: &mut Out,
) {
    let command: Vec<SetField> = preset
        .edits(sim)
        .into_iter()
        .map(|field| SetField {
            edit: engine::contract::set_field::Edit::Sim(field),
            no_history: false,
        })
        .collect();
    if scratch.charts.is_marked() {
        out.chart = Some(Switch::Leave(command));
    } else {
        out.send_command(command);
    }
}

/// The pick of preset `preset`: its edit, or, off a saved chart, the change of the active chart. A preset whose pin
/// differs from the active links sends the pin with it, one command, one history entry, and posts a notice.
pub fn pick_preset(sim: &SimConfig, preset: usize, scratch: &mut Scratch, out: &mut Out) {
    let edit = preset_edit(sim, View::read(sim), preset);
    let name = preset_name(preset);
    let pin = saved::pinned(
        scratch.charts.preset_pins.get(&name),
        &sim.links,
        &format!("Preset '{name}'"),
    );
    if scratch.charts.is_marked() {
        let mut command = agreeing(about_the_pin(vec![edit], sim), sim);
        if let Some((links, notice)) = pin {
            command.push(links);
            out.notices.push(notice);
        }
        out.chart = Some(Switch::Leave(command));
    } else if let Some((links, notice)) = pin {
        let mut command = agreeing(about_the_pin(vec![edit], sim), sim);
        command.push(links);
        out.send_command(command);
        out.notices.push(notice);
    } else {
        out.edit(edit, None, scratch);
    }
}

/// The tooltip of a pin toggle: the pinned links, or what turning it on does.
fn pin_tooltip(pin: Option<&engine::contract::sim_config::Links>) -> String {
    match pin {
        Some(p) => format!("pinned links: {}", engine::contract::links::row_text(p)),
        None => "Pin the active links".to_owned(),
    }
}

/// The pin toggle's text: the pin icon.
pub const PIN_TEXT: &str = "pin";

/// Enter on the preset selector: the chart after the active one, the presets then the saved charts.
// The plan is unclear here: how the keyboard picks a saved chart; chose the selector's own Enter, on past the presets,
// because the picker's entries are no scopes.
pub fn pick_next(sim: &SimConfig, scratch: &mut Scratch, out: &mut Out) {
    let saved: Vec<u64> = scratch.charts.entries().iter().map(|(id, _)| *id).collect();
    let active = scratch.charts.active(sim).map(|(id, _)| id);
    let now = match active {
        Some(id) => saved
            .iter()
            .position(|s| *s == id)
            .map(|i| PRESETS.len() + i),
        None => View::read(sim).preset,
    };
    let next = now.map_or(0, |i| (i + 1) % (PRESETS.len() + saved.len()));
    match next.checked_sub(PRESETS.len()) {
        Some(i) => out.chart = Some(Switch::Open(saved[i])),
        None => pick_preset(sim, next, scratch, out),
    }
}

/// Starts the rename of the active saved chart.
pub fn begin_rename(sim: &SimConfig, scratch: &mut Scratch) {
    let name = scratch
        .charts
        .active(sim)
        .and_then(|(id, _)| scratch.charts.get(id))
        .map(|c| c.name.clone());
    scratch.charts.naming = name;
}

/// Deletes the active saved chart from the list, the view left as it is.
pub fn delete_active(sim: &SimConfig, scratch: &mut Scratch, out: &mut Out) {
    if let Some((id, _)) = scratch.charts.active(sim) {
        scratch.charts.delete(id);
        out.save_settings = true;
    }
}

/// `q` as the Chart rows read it: its non-zero components, each with its axis, "1.00·z_α".
pub fn basis_text(q: &Latent) -> String {
    let mut text = String::new();
    for (v, name) in q.iter().zip(AXES).filter(|(v, _)| **v != 0.0) {
        let sign = if v.is_sign_negative() { "−" } else { "+" };
        if text.is_empty() {
            let lead = if v.is_sign_negative() { "−" } else { "" };
            text = format!("{lead}{:.2}·{name}", v.abs());
        } else {
            text.push_str(&format!(" {sign} {:.2}·{name}", v.abs()));
        }
    }
    if text.is_empty() {
        "0".to_owned()
    } else {
        text
    }
}

/// Draws Chart in `section`, rows `h` tall.
pub fn show(ui: &mut Ui, section: Rect, h: f32, clip: Rect, panel: &mut Panel<'_>) {
    title(ui, section, h, panel);
    let mut row1 = row_ui(ui, row(section, h, 1));
    row1.add_sized([LABEL_W, h], egui::Label::new("preset"));
    selector(&mut row1, clip, panel);
    if panel.snapshot.sim.chart.id != ChartId::Latent {
        outcome_rows(ui, section, h, panel);
    } else {
        basis_rows(ui, section, h, clip, panel);
    }
    let mut last = row_ui(ui, row(section, h, 4));
    let builder = last.add(Button::new("Chart builder…"));
    if builder.clicked() {
        panel
            .out
            .windows
            .push(engine::contract::view_ui::Window::ChartBuilder);
    }
    panel.place(BUILDER, &builder, clip);
    let save = last.add(Button::new(saved::SAVE_TEXT));
    if save.clicked() {
        panel.out.chart = Some(Switch::Save);
    }
    panel.place(saved::SAVE, &save, clip);
    links_row(ui, row(section, h, 5), h, clip, panel);
}

/// The two rows an outcome preset's chart has where the latent chart has `q₁` and `q₂`: the held `L_z` (on the free-fall
/// and the side-ratio planes, which hold none, the masses), and the escape criterion the field is read under, whole in
/// its tooltip.
fn outcome_rows(ui: &mut Ui, section: Rect, h: f32, panel: &mut Panel<'_>) {
    let sim = panel.snapshot.sim.clone();
    let axis = matches!(sim.chart.id, ChartId::InvariantLe { .. });
    let mut held = row_ui(ui, row(section, h, 2));
    if let Some(key) = masses_of(&sim) {
        held.add_sized([LABEL_W, h], egui::Label::new(MASSES_LABEL));
        masses_row(&mut held, key, &sim, panel);
    } else if let Some(m3) = suvakov_m3_of(&sim) {
        held.add_sized([LABEL_W, h], egui::Label::new(MIDDLE_MASS_LABEL));
        middle_mass_row(&mut held, m3, &sim, panel);
    } else {
        held.add_sized([LABEL_W, h], egui::Label::new(HELD_LABEL));
        held_row(&mut held, axis, &sim, panel);
    }
    let mut line = row_ui(ui, row(section, h, 3));
    line.add_sized([LABEL_W, h], egui::Label::new(ESCAPE_LABEL));
    let text = escape_summary(&sim);
    let tooltip = Preset::of(&sim)
        .map(|p| provenance(p, &sim, None).join("\n"))
        .unwrap_or_else(|| text.clone());
    line.add(Label::new(RichText::new(text).small()).truncate())
        .on_hover_text(tooltip);
}

/// The masses of the free-fall and side-ratio planes: three typed values, a ratio, each a drag. A value that does not
/// make a key (not positive, or too small for f32) is kept as typed and sent nowhere.
fn masses_row(held: &mut Ui, key: [f64; 3], sim: &SimConfig, panel: &mut Panel<'_>) {
    // The key is the truth: typed values that no longer normalise to it (an undo, a new preset) are replaced.
    let typed = match sim.chart.id {
        ChartId::SideRatio { .. } => ChartId::side_ratio(panel.scratch.masses),
        _ => ChartId::third_body(panel.scratch.masses),
    };
    if typed != Some(sim.chart.id) {
        panel.scratch.masses = key;
    }
    let mut changed = false;
    for m in &mut panel.scratch.masses {
        changed |= held
            .add(
                DragValue::new(m)
                    .speed(0.01)
                    .range(MASS_RANGE)
                    .max_decimals(3),
            )
            .changed();
    }
    if changed {
        if let Some(edit) = masses_edit(sim, panel.scratch.masses) {
            panel.out.send_edit(SetField {
                edit: engine::contract::set_field::Edit::Sim(edit),
                no_history: false,
            });
        }
    }
}

/// The Šuvakov plane's middle mass: one drag value, the outer bodies' mass 1. A value that does not make a key (not
/// positive, or too small for f32) is kept as typed and sent nowhere; a mass that does moves the window with it, to the
/// quadrant that holds the bound disc at that mass.
fn middle_mass_row(held: &mut Ui, m3: f64, sim: &SimConfig, panel: &mut Panel<'_>) {
    // The key is the truth: a typed value that is no longer the key's (an undo, a new preset) is replaced.
    if suvakov_edit(sim, panel.scratch.middle_mass).is_none()
        || ChartId::suvakov_plane(panel.scratch.middle_mass) != Some(ChartId::SuvakovPlane { m3 })
    {
        panel.scratch.middle_mass = m3;
    }
    let changed = held
        .add(
            DragValue::new(&mut panel.scratch.middle_mass)
                .speed(0.01)
                .range(MIDDLE_MASS_RANGE)
                .max_decimals(3),
        )
        .changed();
    if changed {
        if let Some(edit) = suvakov_edit(sim, panel.scratch.middle_mass) {
            panel.out.send_edit(SetField {
                edit: engine::contract::set_field::Edit::Sim(edit),
                no_history: false,
            });
        }
    }
}

/// The held `L_z` row's controls.
fn held_row(held: &mut Ui, axis: bool, sim: &SimConfig, panel: &mut Panel<'_>) {
    if axis {
        held.label(RichText::new("L_z is the chart's horizontal axis").weak());
    } else {
        let mut on = sim.chart.lz_star.is_some();
        let mut value = sim.chart.lz_star.unwrap_or(HELD_DEFAULT);
        let toggled = held.checkbox(&mut on, "hold").changed();
        let dragged = held
            .add_enabled(
                on,
                egui::DragValue::new(&mut value)
                    .speed(0.01)
                    .range(-2.0..=2.0),
            )
            .changed();
        if toggled || dragged {
            let chart = engine::contract::sim_config::Chart {
                lz_star: on.then_some(value),
                ..sim.chart.clone()
            };
            panel.out.send_edit(SetField {
                edit: engine::contract::set_field::Edit::Sim(
                    engine::contract::set_field::SimField::Chart(chart),
                ),
                no_history: false,
            });
        }
    }
}

/// The two rows the latent chart has: `q₁` and `q₂`, each with its edit button and components.
fn basis_rows(ui: &mut Ui, section: Rect, h: f32, clip: Rect, panel: &mut Panel<'_>) {
    let plane = panel.snapshot.sim.plane.clone();
    for (i, (label, q, edit, components)) in [
        ("horizontal q₁", plane.q1, Q1_EDIT, Q1_COMPONENTS),
        ("vertical q₂", plane.q2, Q2_EDIT, Q2_COMPONENTS),
    ]
    .into_iter()
    .enumerate()
    {
        let mut line = row_ui(ui, row(section, h, 2 + i));
        line.add_sized([LABEL_W, h], egui::Label::new(label));
        let text_w = line.available_width() - 56.0;
        line.add_sized(
            [text_w, h],
            egui::Label::new(RichText::new(basis_text(&q)).monospace()).truncate(),
        );
        let open = panel.scratch.editing[i] || panel.focus_in(edit);
        let button = line.add(Button::selectable(open, "edit…"));
        if button.clicked() {
            panel.scratch.editing[i] = !panel.scratch.editing[i];
        }
        panel.place(edit, &button, clip);
        if open {
            let at = egui::pos2(section.min.x, button.rect.max.y);
            if editor_clear(ui, at, i, panel.scratch.console_top) {
                editor(ui, at, i, components, panel);
            } else if panel.focus.last().is_some_and(|f| f != edit) && panel.focus_in(edit) {
                // Its fields are not drawn, so the keys must not reach them.
                panel.out.focus = Some(edit);
            }
        }
    }
}

/// The Links row: the active links, tinted amber while any block is off its default, its tooltip naming them, and
/// Decoder…. The links are the decoder's: no chart edit here changes them.
fn links_row(ui: &mut Ui, rect: Rect, h: f32, clip: Rect, panel: &mut Panel<'_>) {
    let links = &panel.snapshot.sim.links;
    let off = !engine::contract::links::off_default(links).is_empty();
    let mut line = row_ui(ui, rect);
    line.add_sized([LABEL_W, h], egui::Label::new(LINKS_LABEL));
    let mut text = RichText::new(engine::contract::links::row_text(links)).small();
    if off {
        text = text.color(line.visuals().warn_fg_color);
    }
    let tooltip = links_tooltip(links);
    // The button first, at the right, so the text takes what is left and is elided to fit.
    let right = egui::Layout::right_to_left(egui::Align::Center);
    let button = line
        .with_layout(right, |ui| {
            let button = ui.add(Button::new(DECODER_TEXT).small());
            ui.add(Label::new(text).truncate()).on_hover_text(tooltip);
            button
        })
        .inner;
    if button.clicked() {
        panel
            .out
            .windows
            .push(engine::contract::view_ui::Window::Decoder);
    }
    panel.place(DECODER, &button, clip);
}

/// The header: the title and, on a saved chart, its provenance, whole in the tooltip.
fn title(ui: &mut Ui, section: Rect, h: f32, panel: &Panel<'_>) {
    let mut line = row_ui(ui, row(section, h, 0));
    line.label(RichText::new(super::SECTION_TITLES[0]).strong());
    if let Some((_, chart)) = panel.scratch.charts.active(&panel.snapshot.sim) {
        let lines = chart.provenance();
        line.add_space(8.0);
        line.add(Label::new(RichText::new(lines.join(" · ")).weak().small()).truncate())
            .on_hover_text(lines.join("\n"));
    }
}

/// The preset selector in `row`, its Saved group under the presets; on a saved chart its rename and delete beside it, or
/// the name field in its place while it is renamed.
fn selector(row: &mut Ui, clip: Rect, panel: &mut Panel<'_>) {
    let sim = &panel.snapshot.sim;
    let view = View::read(sim);
    let charts = &mut panel.scratch.charts;
    let active = charts.active(sim).map(|(id, _)| id);
    let listed = active.filter(|id| charts.get(*id).is_some());
    let naming = listed.filter(|_| charts.naming.is_some());
    let gap = row.spacing().item_spacing.x;
    let buttons = listed.map_or(0.0, |_| BUTTONS_W + 2.0 * gap);
    let width = row.available_width() - 4.0 - buttons;
    match naming {
        Some(id) => name_field(row, width, id, clip, panel),
        None => picker(row, width, view, active, clip, panel),
    }
    let Some(id) = listed else { return };
    for (scope, text) in [
        (saved::RENAME, saved::RENAME_TEXT),
        (saved::DELETE, saved::DELETE_TEXT),
    ] {
        let button = row.add_enabled(naming.is_none(), Button::new(text).small());
        panel.place(scope, &button, clip);
        if !button.clicked() {
            continue;
        }
        if scope == saved::RENAME {
            begin_rename(&panel.snapshot.sim, panel.scratch);
        } else {
            panel.scratch.charts.delete(id);
            panel.out.save_settings = true;
        }
    }
}

/// The picker: the presets, then the saved charts, each with its provenance and its delete.
fn picker(
    row: &mut Ui,
    width: f32,
    view: View,
    active: Option<u64>,
    clip: Rect,
    panel: &mut Panel<'_>,
) {
    let sim = &panel.snapshot.sim;
    let charts = &panel.scratch.charts;
    let outcome = Preset::of(sim);
    let reference = engine::chart_presets::ChartPreset::of(sim);
    let latent = sim.chart.id == ChartId::Latent;
    let preset = view.preset.filter(|_| active.is_none() && latent);
    let mut chosen = preset;
    let mut picked = None;
    let mut picked_reference = None;
    let mut opened = None;
    let mut deleted = None;
    let mut pin_preset = None;
    let mut pin_saved = None;
    let name = match (latent, outcome) {
        (false, Some(p)) => p.name().to_owned(),
        (false, None) => "chart off the presets".to_owned(),
        (true, _) => charts.label(sim).map_or_else(
            || reference.map_or_else(|| view.name(), |p| p.name().to_owned()),
            str::to_owned,
        ),
    };
    let combo = ComboBox::from_id_salt("chart preset")
        .selected_text(name)
        .width(width)
        .show_ui(row, |ui| {
            for i in 0..PRESETS.len() {
                let name = preset_name(i);
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut chosen, Some(i), &name);
                    let pin = charts.preset_pins.get(&name);
                    let toggle = ui
                        .add(Button::selectable(pin.is_some(), PIN_TEXT).small())
                        .on_hover_text(pin_tooltip(pin));
                    if toggle.clicked() {
                        pin_preset = Some(name.clone());
                    }
                });
            }
            if !charts.entries().is_empty() {
                ui.separator();
                ui.label(RichText::new(saved::GROUP).weak());
            }
            for (id, chart) in charts.entries() {
                let lines = chart.provenance();
                ui.horizontal(|ui| {
                    let entry = ui
                        .selectable_label(active == Some(*id), &chart.name)
                        .on_hover_text(lines.join("\n"));
                    if entry.clicked() {
                        opened = Some(*id);
                    }
                    ui.label(RichText::new(lines[..2].join(" · ")).weak().small());
                    if ui.add(Button::new(saved::DELETE_TEXT).small()).clicked() {
                        deleted = Some(*id);
                    }
                    let toggle = ui
                        .add(Button::selectable(chart.pin.is_some(), PIN_TEXT).small())
                        .on_hover_text(pin_tooltip(chart.pin.as_ref()));
                    if toggle.clicked() {
                        pin_saved = Some(*id);
                    }
                });
            }
            ui.separator();
            ui.label(RichText::new(REFERENCE_GROUP).weak());
            for p in engine::chart_presets::ChartPreset::ALL {
                if ui
                    .selectable_label(latent && reference == Some(p), p.name())
                    .on_hover_text(p.provenance().join("\n"))
                    .clicked()
                {
                    picked_reference = Some(p);
                }
            }
            ui.separator();
            ui.label(RichText::new(OUTCOME_GROUP).weak());
            for p in Preset::ALL {
                let lines = provenance(p, &p.sim(), None);
                if ui
                    .selectable_label(outcome == Some(p), p.name())
                    .on_hover_text(lines.join("\n"))
                    .clicked()
                {
                    picked = Some(p);
                }
            }
        });
    close_under_console(&combo.response, panel.scratch.console_top);
    panel.place(PRESET, &combo.response, clip);
    if let Some(preset) = chosen.filter(|p| Some(*p) != preset) {
        pick_preset(&panel.snapshot.sim, preset, panel.scratch, panel.out);
    }
    if let Some(p) = picked_reference.filter(|p| !latent || reference != Some(*p)) {
        pick_reference(&panel.snapshot.sim, p, panel.scratch, panel.out);
    }
    if let Some(p) = picked.filter(|p| outcome != Some(*p)) {
        pick_outcome(&panel.snapshot.sim, p, panel.scratch, panel.out);
    }
    if let Some(id) = opened {
        panel.out.chart = Some(Switch::Open(id));
    }
    if let Some(id) = deleted {
        panel.scratch.charts.delete(id);
        panel.out.save_settings = true;
    }
    // The plan is unclear here: the pin toggle as each entry's last keyboard control; chose the mouse only, because the
    // picker's entries are no scopes.
    let active_links = panel.snapshot.sim.links.clone();
    if let Some(name) = pin_preset {
        panel.scratch.charts.toggle_preset_pin(&name, &active_links);
        panel.out.save_settings = true;
    }
    if let Some(id) = pin_saved {
        panel.scratch.charts.toggle_pin(id, &active_links);
        panel.out.save_settings = true;
    }
}

/// The active saved chart's name, typed: kept as it is typed, a blank one not, until the field loses the keyboard.
fn name_field(row: &mut Ui, width: f32, id: u64, clip: Rect, panel: &mut Panel<'_>) {
    let Some(mut name) = panel.scratch.charts.naming.take() else {
        return;
    };
    let field = row.add(TextEdit::singleline(&mut name).desired_width(width - 8.0));
    panel.place(saved::NAME, &field, clip);
    if field.changed() {
        panel.scratch.charts.rename(id, &name);
    }
    if field.lost_focus() {
        panel.out.save_settings = true;
        if panel.focus_in(saved::NAME) {
            panel.out.focus = Some(saved::RENAME);
        }
        return;
    }
    if !field.has_focus() {
        // The keyboard layer follows egui's focus into a text scope and starts typing in it.
        field.request_focus();
    }
    panel.scratch.charts.naming = Some(name);
}

/// The id of the area of basis vector `which`'s editor.
fn editor_id(which: usize) -> Id {
    Id::new(("basis editor", which))
}

/// Whether basis vector `which`'s editor, at `at`, ends above the console's top edge `console_top`: its layer is above
/// the console's, so an editor the console would cover, in part or whole, is not drawn and takes no input, and comes
/// back when uncovered (R-463 K2).
fn editor_clear(ui: &Ui, at: egui::Pos2, which: usize, console_top: Option<f32>) -> bool {
    console_top.is_none_or(|top| {
        let drawn = ui.ctx().memory(|m| m.area_rect(editor_id(which)));
        editor_ends_above(at.y, drawn.map(|r| r.height()), top)
    })
}

/// Whether an editor at `y`, `drawn` tall when last drawn, ends at or above `top`; never drawn, it takes its two rows.
pub fn editor_ends_above(y: f32, drawn: Option<f32>, top: f32) -> bool {
    y + drawn.unwrap_or(2.0 * EDITOR_FIELD_H) <= top
}

/// The editor of basis vector `which` (0 for `q₁`), at `at`, under its row, over the panel and never the figure: eight
/// fields in two rows, each a `SetField` on the basis.
fn editor(
    ui: &mut Ui,
    at: egui::Pos2,
    which: usize,
    ids: [&'static str; 8],
    panel: &mut Panel<'_>,
) {
    let plane = panel.snapshot.sim.plane.clone();
    let mut basis = [plane.q1, plane.q2];
    let mut changed = false;
    let area = Area::new(editor_id(which))
        .order(Order::Foreground)
        .fixed_pos(at)
        .show(ui.ctx(), |ui| {
            Frame::popup(ui.style()).show(ui, |ui| {
                Grid::new(("basis editor grid", which))
                    .num_columns(8)
                    .show(ui, |ui| {
                        for (i, name) in AXES.iter().enumerate() {
                            ui.label(*name);
                            let field = ui.add_sized(
                                [EDITOR_FIELD_W, EDITOR_FIELD_H],
                                DragValue::new(&mut basis[which][i])
                                    .speed(0.005)
                                    .max_decimals(3),
                            );
                            changed |= field.changed();
                            let clip = field.rect;
                            panel.place(ids[i], &field, clip);
                            if i == 3 {
                                ui.end_row();
                            }
                        }
                    });
            });
        });
    let _ = area;
    if changed {
        panel.out.edit(
            plane_edit(&panel.snapshot.sim, (basis[0], basis[1])),
            None,
            panel.scratch,
        );
    }
}

#[cfg(test)]
mod reference_chart_tests {
    use crate::tests::support::{frame_texts, headless, rejects, state};
    use engine::chart_presets::ChartPreset;

    // Pass criteria, written before the run. A latent key on the plane of each reference chart shows that chart's name in
    // the picker's closed box; the default key does not show any of them. Control: the name check fails on the default key.
    fn texts_of(sim: engine::contract::sim_config::SimConfig) -> Vec<String> {
        let (_, render) = state(0.0);
        let mut app = crate::app::App::new(
            crate::side::RealSide::new(sim, render),
            crate::tests::support::FORMAT,
        );
        frame_texts(&mut headless(), &mut app)
    }

    fn check_named(p: ChartPreset, texts: &[String]) {
        assert!(
            texts.iter().any(|t| t == p.name()),
            "the picker does not show `{}`",
            p.name()
        );
    }

    #[test]
    fn the_picker_names_the_reference_chart_the_key_holds() {
        for p in ChartPreset::ALL {
            let mut sim = state(0.0).0;
            sim.plane = p.plane();
            sim.slice.frame = p.frame();
            check_named(p, &texts_of(sim));
        }
        let plain = texts_of(state(0.0).0);
        rejects("the default key's picker", || {
            check_named(ChartPreset::ConfigBasin, &plain)
        });
    }
}
