//! Tilt on a curved chart (render_gui_spec §G2): the chart's own tilt, held in its chart id and decoded by the field.
//! `τ₁` and `τ₂` tilt the screen axes into two of the chart's hidden coordinates, each picked from a dropdown of the
//! coordinates the chart hides (`engine::field::chart::targets`); the tilt map is the latent chart's. There is no
//! rotation on a curved chart, so the rotation's row holds each physical-quantity axis's mapping instead. Each change is
//! one `SetField` on the chart group; the first tilt off zero pivots about the view's centre, held by value in the key.

use eframe::egui::{self, ComboBox, DragValue, Rect, Slider, Ui};
use engine::contract::set_field::{Edit, SetField, SimField};
use engine::contract::sim_config::{Chart, ChartTilt, Mapping, SimConfig, TiltMap};

use super::tilt::{map_tooltip, tilt_range, MAP_LABEL, TARGET_W};
use super::{
    close_under_console, row, row_ui, Panel, Touch, AXES, TAU1, TAU2, TILT_MAP_LEAN,
    TILT_MAP_SHEET, TILT_X, TILT_Y,
};

/// The note beside the section's heading on a curved chart.
pub const NOTE: &str = "into the chart's hidden coordinates";
/// The mapping row's label.
pub const MAPPING_LABEL: &str = "mapping";
/// The horizontal axis's mapping selector's label.
pub const ACROSS: &str = "across";
/// The vertical axis's mapping selector's label.
pub const UP: &str = "up";

/// The name of the hidden coordinate `k`: a latent control's, or a construction chart's physical value.
pub fn name(k: u32) -> String {
    match (AXES.get(k as usize), engine::field::chart::physical_name(k)) {
        (Some(latent), _) => (*latent).to_owned(),
        (None, Some(physical)) => physical.to_owned(),
        (None, None) => format!("#{k}"),
    }
}

/// The mapping's name in its selector.
pub fn mapping_name(m: Mapping) -> &'static str {
    match m {
        Mapping::Warped => "warped",
        Mapping::Linear => "linear",
    }
}

/// The tilt `sim`'s chart holds, or its untilted default into its first hidden coordinate about the view's centre.
pub fn current(sim: &SimConfig, targets: &[u32]) -> ChartTilt {
    sim.chart.id.tilt().copied().unwrap_or_else(|| {
        let first = targets.first().copied().unwrap_or(u32::MAX);
        ChartTilt {
            tau1: 0.0,
            tau2: 0.0,
            map: TiltMap::Sheet,
            x: first,
            y: first,
            pivot: sim.chart.window.centre,
        }
    })
}

/// The edit that gives `sim`'s chart the tilt `to`. A tilt leaving zero takes the view's centre as its pivot, so the view
/// turns about what it shows; every later change keeps the pivot. `None` where `to` is the chart's tilt already.
pub fn tilt_edit(sim: &SimConfig, to: ChartTilt) -> Option<SetField> {
    let from = sim.chart.id.tilt().copied();
    let flat = from.is_none_or(|t| t.untilted());
    let to = match flat {
        true => ChartTilt {
            pivot: sim.chart.window.centre,
            ..to
        },
        false => to,
    };
    if from == Some(to) {
        return None;
    }
    let id = sim.chart.id.with_tilt(Some(to))?;
    Some(chart_edit(Chart {
        id,
        ..sim.chart.clone()
    }))
}

/// The edit that sets axis `axis`'s mapping of `sim`'s chart to `m`; `None` where it is already.
pub fn mapping_edit(sim: &SimConfig, axis: usize, m: Mapping) -> Option<SetField> {
    if sim.chart.mapping[axis] == m {
        return None;
    }
    let mut mapping = sim.chart.mapping;
    mapping[axis] = m;
    Some(chart_edit(Chart {
        mapping,
        ..sim.chart.clone()
    }))
}

/// The chart group's one edit, undoable.
fn chart_edit(chart: Chart) -> SetField {
    SetField {
        edit: Edit::Sim(SimField::Chart(chart)),
        no_history: false,
    }
}

/// Draws Tilt on a curved chart in `section`, rows `h` tall.
pub fn show(ui: &mut Ui, section: Rect, h: f32, clip: Rect, panel: &mut Panel<'_>) {
    super::header(ui, section, h, super::SECTION_TITLES[3], NOTE);
    let sim = panel.snapshot.sim.clone();
    let targets = engine::field::chart::targets(&sim);
    let now = current(&sim, &targets);
    let range = tilt_range(now.map);
    for (i, (id, label, value)) in [(TAU1, "τ₁", now.tau1), (TAU2, "τ₂", now.tau2)]
        .into_iter()
        .enumerate()
    {
        let rect = row(section, h, 1 + 2 * i);
        let mut line = row_ui(ui, rect);
        line.add_sized([40.0, rect.height()], egui::Label::new(label));
        let gap = line.spacing().item_spacing.x;
        line.spacing_mut().slider_width =
            (line.available_width() - super::centre::VALUE_W - gap).max(40.0);
        let mut moved = value;
        let slider = line.add(Slider::new(&mut moved, range.0..=range.1).show_value(false));
        let field = line.add_sized(
            [super::centre::VALUE_W, rect.height() - 2.0],
            DragValue::new(&mut moved)
                .speed(0.1)
                .range(range.0..=range.1)
                .suffix("°")
                .max_decimals(1),
        );
        panel.place(id, &slider.union(field.clone()), clip);
        if slider.changed() || field.changed() {
            let to = match id {
                TAU1 => ChartTilt { tau1: moved, ..now },
                _ => ChartTilt { tau2: moved, ..now },
            };
            if let Some(edit) = tilt_edit(&sim, to) {
                panel.out.edit(edit, Some(Touch::Tilt), panel.scratch);
            }
        }
    }
    for (i, (id, label, at)) in [
        (TILT_X, "tilt τ₁ into", now.x),
        (TILT_Y, "tilt τ₂ into", now.y),
    ]
    .into_iter()
    .enumerate()
    {
        let rect = row(section, h, 2 + 2 * i);
        let mut line = row_ui(ui, rect);
        line.add_space(40.0 + line.spacing().item_spacing.x);
        line.label(label);
        let mut picked = at;
        let combo = ComboBox::from_id_salt(("curved", id))
            .selected_text(name(at))
            .width(TARGET_W)
            .show_ui(&mut line, |ui| {
                for &k in &targets {
                    ui.selectable_value(&mut picked, k, name(k));
                }
            });
        close_under_console(&combo.response, panel.scratch.console_top);
        panel.place(id, &combo.response, clip);
        if picked != at {
            let to = match id {
                TILT_X => ChartTilt { x: picked, ..now },
                _ => ChartTilt { y: picked, ..now },
            };
            if let Some(edit) = tilt_edit(&sim, to) {
                panel.out.edit(edit, Some(Touch::Tilt), panel.scratch);
            }
        }
    }
    mapping_row(ui, row(section, h, 5), &sim, panel);
    let rect = row(section, h, 6);
    let mut line = row_ui(ui, rect);
    line.add_sized([40.0, rect.height()], egui::Label::new(MAP_LABEL));
    let mut picked = now.map;
    for (id, map) in [
        (TILT_MAP_SHEET, TiltMap::Sheet),
        (TILT_MAP_LEAN, TiltMap::Lean),
    ] {
        let radio = line
            .radio_value(&mut picked, map, map.name())
            .on_hover_text(map_tooltip(map));
        panel.place(id, &radio, clip);
    }
    if picked != now.map {
        let (lo, hi) = tilt_range(picked);
        let to = ChartTilt {
            map: picked,
            tau1: now.tau1.clamp(lo, hi),
            tau2: now.tau2.clamp(lo, hi),
            ..now
        };
        if let Some(edit) = tilt_edit(&sim, to) {
            panel.out.edit(edit, Some(Touch::Tilt), panel.scratch);
        }
    }
}

/// The mapping row: a selector per axis the chart reads a mapping for, "warped" or "linear"; a weak "none" on a chart
/// with no physical-quantity axis.
fn mapping_row(ui: &mut Ui, rect: Rect, sim: &SimConfig, panel: &mut Panel<'_>) {
    let mut line = row_ui(ui, rect);
    line.add_sized([64.0, rect.height()], egui::Label::new(MAPPING_LABEL));
    let axes = sim.chart.id.mapped_axes();
    if !axes.contains(&true) {
        line.label(egui::RichText::new("none").weak());
        return;
    }
    for (axis, label) in [(0, ACROSS), (1, UP)] {
        if !axes[axis] {
            continue;
        }
        line.label(label);
        let now = sim.chart.mapping[axis];
        let mut picked = now;
        ComboBox::from_id_salt(("mapping", axis))
            .selected_text(mapping_name(now))
            .width(72.0)
            .show_ui(&mut line, |ui| {
                for m in [Mapping::Warped, Mapping::Linear] {
                    ui.selectable_value(&mut picked, m, mapping_name(m));
                }
            });
        if let Some(edit) = mapping_edit(sim, axis, picked) {
            panel.out.send_edit(edit);
        }
    }
}
