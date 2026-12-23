//! The controls of Listen's voicing: the instrument, the strikes, the events and the effects.

use eframe::egui;

use super::graph::recipes::Instrument;
use super::graph::scene::Effects;
use super::voicing::{Strikes, Voicing};

const STRIKES: [(Strikes, &str); 3] = [
    (Strikes::Syzygy, "each syzygy"),
    (Strikes::Crossing, "every t_c ÷"),
    (Strikes::LineChange, "line changes"),
];
/// Every control's label, in the order they are drawn. Don't lengthen the first column's: the window outgrows its panel,
/// and the figure covers its left edge.
pub const LABELS: [&str; 13] = [
    "instrument",
    "strikes on",
    "÷",
    "events",
    "close approach",
    "collision",
    "escape / ejection",
    "syzygy tick",
    "event level",
    "reverb · spread",
    "doppler · expansion",
    "bit-crush · entropy",
    "width · L_z",
];

/// Every string the controls can show.
pub fn texts() -> Vec<String> {
    let mut out: Vec<String> = LABELS.iter().map(|s| (*s).to_string()).collect();
    out.extend(Instrument::all().map(|i| i.recipe().name.to_string()));
    out.extend(STRIKES.iter().map(|s| s.1.to_string()));
    out.extend([1, 2, 4].map(|n: u32| n.to_string()));
    out.push(times(1.4));
    out.extend(line(&Effects::default(), 1.0).lines().map(str::to_string));
    out
}

fn times(x: f64) -> String {
    format!("×{x:.2}")
}

/// The effects as the window reads them out, `spread` the run's `R/R₀`.
pub fn line(effects: &Effects, spread: f64) -> String {
    format!(
        "spread ×{spread:.2} · Doppler {:+.0}¢\n{} bits · width {:.0} %",
        effects.cents,
        effects.bits,
        100.0 * effects.width
    )
}

/// The rows, in a grid of two columns.
pub fn controls(ui: &mut egui::Ui, v: &mut Voicing) {
    ui.label(LABELS[0]);
    egui::ComboBox::from_id_salt("listen_instrument")
        .selected_text(v.instrument.recipe().name)
        .show_ui(ui, |ui| {
            for i in Instrument::all() {
                ui.selectable_value(&mut v.instrument, i, i.recipe().name);
            }
        });
    ui.end_row();
    ui.label(LABELS[1]);
    let shown = STRIKES.iter().find(|s| s.0 == v.strikes);
    egui::ComboBox::from_id_salt("listen_strikes")
        .selected_text(shown.map_or("", |s| s.1))
        .show_ui(ui, |ui| {
            for (strikes, label) in STRIKES {
                ui.selectable_value(&mut v.strikes, strikes, label);
            }
        });
    ui.end_row();
    ui.label(LABELS[2]);
    ui.add_enabled_ui(v.strikes == Strikes::Crossing, |ui| {
        ui.horizontal(|ui| {
            for n in [1, 2, 4] {
                ui.selectable_value(&mut v.divisions, n, n.to_string());
            }
        });
    });
    ui.end_row();
    ui.label(LABELS[3]);
    ui.vertical(|ui| {
        ui.checkbox(&mut v.close, LABELS[4]);
        ui.checkbox(&mut v.collision, LABELS[5]);
        ui.checkbox(&mut v.escape, LABELS[6]);
        ui.checkbox(&mut v.syzygy, LABELS[7]);
    });
    ui.end_row();
    ui.label(LABELS[8]);
    ui.add(
        egui::Slider::new(&mut v.event_level, 0.0..=1.5)
            .custom_formatter(|v, _| format!("{:.0} %", 100.0 * v))
            .custom_parser(|s| {
                let s = s.trim().trim_end_matches('%');
                s.parse::<f64>().ok().map(|v| v / 100.0)
            }),
    );
    ui.end_row();
    for (effect, most, label) in [
        (&mut v.reverb, 2.5, LABELS[9]),
        (&mut v.doppler, 3.0, LABELS[10]),
        (&mut v.crush, 2.0, LABELS[11]),
        (&mut v.width, 3.0, LABELS[12]),
    ] {
        ui.checkbox(&mut effect.on, label);
        ui.add_enabled(
            effect.on,
            egui::Slider::new(&mut effect.amount, 0.0..=most)
                .max_decimals(2)
                .custom_formatter(|v, _| times(v))
                .custom_parser(|s| s.trim().trim_start_matches('×').parse::<f64>().ok()),
        );
        ui.end_row();
    }
}
