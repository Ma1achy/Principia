//! The window below the Trajectory panel's listen row: the spectrum, the spectrogram, the known orbits and the sweep, the
//! readout and the controls, and the text and frames the two plots share.
//!
//! Every label and value the window can show comes from the tables and functions here and in the plots, so
//! `listen_window_draws_every_glyph_it_can_show` can enumerate them against the app's font.

use eframe::egui::{self, Align2, Color32, Pos2, Rect, Stroke, Vec2};
use engine::inspector::sonify::{self, Channels, Loudness, Settings, Signal, WindowKind};

use super::known::{Known, SECONDS};
use super::{spectrogram, spectrum, Listen};

pub const GRID: Color32 = Color32::from_rgb(52, 52, 52);
pub const DIM: Color32 = Color32::from_rgb(140, 140, 140);
pub const TITLE: Color32 = Color32::from_rgb(210, 210, 210);
const BACK: Color32 = Color32::from_rgb(10, 10, 10);
/// In-plot text sizes in points: the proof of concept draws 17 px / 15 px on an 1800 px canvas, which at the window's
/// width is about this.
pub const PLOT_TEXT: f32 = 8.0;
pub const SMALL: f32 = 7.0;

const LOUDNESS: [(Loudness, &str); 2] = [
    (Loudness::Follows, "follows the shape's movement"),
    (
        Loudness::Normalised,
        "normalised: every system at full level",
    ),
];
const MODE: [(sonify::Listen, &str); 2] = [
    (sonify::Listen::Follow, "follow the head"),
    (sonify::Listen::WholeRun, "whole run: one chord"),
];
const HORIZON: [(f64, &str); 4] = [
    (20.0, "t ≤ 20"),
    (60.0, "t ≤ 60"),
    (150.0, "t ≤ 150"),
    (400.0, "t ≤ 400"),
];
const SIGNAL: [(Signal, &str); 3] = [
    (Signal::AnglesRotation, "angles + rotation in space"),
    (Signal::AnglesOnly, "angles only"),
    (Signal::ShapeVector, "shape vector"),
];
const CHANNELS: [(Channels, &str); 3] = [
    (Channels::Winding, "stereo by winding"),
    (Channels::Stereo, "stereo: θ left, φ right"),
    (Channels::Mono, "mono"),
];
const WINDOW: [(WindowKind, &str); 3] = [
    (WindowKind::FixedCentred, "fixed, centred on the head"),
    (WindowKind::Grows, "grows: all drawn so far"),
    (WindowKind::GrowsLastHalf, "grows: its last half"),
];
const F_REF: [(f64, &str); 3] = [
    (110.0, "110 Hz (A2)"),
    (220.0, "220 Hz (A3)"),
    (440.0, "440 Hz (A4)"),
];
/// Every control's label.
const LABELS: [&str; 17] = [
    "loudness",
    "min level",
    "max level",
    "volume",
    "mode",
    "horizon",
    "signal",
    "channels",
    "window",
    "fixed × t_c",
    "1/t_c is",
    "voices",
    "fit to hearing: shift by octaves into 110–880 Hz (ratios kept)",
    "reset",
    "known orbits",
    "sweep a row",
    "sweep s",
];

/// The A of each octave in the audible range, and its axis label.
pub fn octaves() -> impl Iterator<Item = (f64, String)> {
    (1..=7).map(|o| {
        let hz = 55.0 * f64::from(1_u32 << (o - 1));
        (hz, format!("A{o} {hz:.0}"))
    })
}

/// A pitch as its note, its cents and its Hz: "A3 +0¢ 220 Hz".
pub fn note(hz: f64) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    let m = 69.0 + 12.0 * libm::log2(hz / 440.0);
    let n = libm::round(m);
    let cents = (m - n) * 100.0;
    let n = n as i64;
    format!(
        "{}{} {:+.0}¢ {:.1} Hz",
        NAMES[n.rem_euclid(12) as usize],
        n.div_euclid(12) - 1,
        cents,
        hz
    )
}

/// Every string the window can show that a run does not decide, for the glyph test; the run-dependent ones are
/// gathered from `Listen::rows` and the plots' titles.
pub fn texts() -> Vec<String> {
    let mut out: Vec<String> = LABELS.iter().map(|s| (*s).to_string()).collect();
    out.extend(["fit band", "no run", spectrum::VOICES].map(String::from));
    out.extend(Known::ALL.iter().map(|k| k.label().to_string()));
    out.extend(LOUDNESS.iter().map(|o| o.1.to_string()));
    out.extend(MODE.iter().map(|o| o.1.to_string()));
    out.extend(HORIZON.iter().map(|o| o.1.to_string()));
    out.extend(SIGNAL.iter().map(|o| o.1.to_string()));
    out.extend(CHANNELS.iter().map(|o| o.1.to_string()));
    out.extend(WINDOW.iter().map(|o| o.1.to_string()));
    out.extend(F_REF.iter().map(|o| o.1.to_string()));
    out.extend(octaves().map(|n| n.1));
    out.extend(WINDOW.iter().map(|o| spectrogram::title(6.0, o.0)));
    for c in [Channels::Winding, Channels::Stereo, Channels::Mono] {
        out.extend(spectrum::legend(c).iter().map(|l| l.0.to_string()));
    }
    out.extend(super::voicing_view::texts());
    out.extend([0.0, 20.0, 40.0, 60.0].map(spectrum::db_label));
    out.extend(["t 12.3", "0 %", "100 %", "2f", "8f", "0.05"].map(String::from));
    out
}

fn combo<T: Copy + PartialEq>(ui: &mut egui::Ui, id: &str, value: &mut T, options: &[(T, &str)]) {
    let shown = options.iter().find(|o| o.0 == *value).map_or("", |o| o.1);
    egui::ComboBox::from_id_salt(id)
        .selected_text(shown)
        .width(ui.available_width().min(170.0))
        .truncate()
        .show_ui(ui, |ui| {
            for (v, label) in options {
                ui.selectable_value(value, *v, *label);
            }
        });
}

fn percent(ui: &mut egui::Ui, value: &mut f64) {
    ui.add(
        egui::Slider::new(value, 0.0..=1.0)
            .custom_formatter(|v, _| format!("{:.0} %", 100.0 * v))
            .custom_parser(|s| {
                s.trim()
                    .trim_end_matches('%')
                    .parse::<f64>()
                    .ok()
                    .map(|v| v / 100.0)
            }),
    );
}

fn controls(ui: &mut egui::Ui, listen: &mut Listen) {
    let s: &mut Settings = &mut listen.settings;
    egui::Grid::new("listen_controls")
        .num_columns(2)
        .spacing([10.0, 4.0])
        .show(ui, |ui| {
            super::voicing_view::controls(ui, &mut listen.voicing);
            ui.label(LABELS[0]);
            combo(ui, "listen_loudness", &mut s.loudness, &LOUDNESS);
            ui.end_row();
            ui.label(LABELS[1]);
            percent(ui, &mut s.min_level);
            ui.end_row();
            ui.label(LABELS[2]);
            percent(ui, &mut s.max_level);
            ui.end_row();
            ui.label(LABELS[3]);
            percent(ui, &mut listen.volume);
            ui.end_row();
            ui.label(LABELS[4]);
            combo(ui, "listen_mode", &mut s.listen, &MODE);
            ui.end_row();
            ui.label(LABELS[5]);
            combo(ui, "listen_horizon", &mut listen.horizon, &HORIZON);
            ui.end_row();
            ui.label(LABELS[6]);
            combo(ui, "listen_signal", &mut s.signal, &SIGNAL);
            ui.end_row();
            ui.label(LABELS[7]);
            combo(ui, "listen_channels", &mut s.channels, &CHANNELS);
            ui.end_row();
            ui.label(LABELS[8]);
            combo(ui, "listen_window", &mut s.window, &WINDOW);
            ui.end_row();
            ui.label(LABELS[9]);
            ui.add(egui::Slider::new(&mut s.fixed, 1.0..=30.0).step_by(0.5));
            ui.end_row();
            ui.label(LABELS[10]);
            combo(ui, "listen_f_ref", &mut s.f_ref, &F_REF);
            ui.end_row();
            ui.label(LABELS[11]);
            let mut voices = s.voices as u32;
            if ui.add(egui::Slider::new(&mut voices, 1..=32)).changed() {
                s.voices = voices as usize;
            }
            ui.end_row();
        });
    ui.checkbox(&mut s.fit, LABELS[12]);
    if ui.button(LABELS[13]).clicked() {
        listen.settings = Settings::default();
        listen.voicing = Default::default();
        listen.volume = 0.6;
        listen.horizon = 60.0;
        listen.sweep_seconds = 10.0;
    }
}

/// The rows whose value changes as the sound does, between one line and two. Each keeps the height of two: the controls
/// are under the readouts and must not move as it sounds.
const TWO_LINES: [&str; 3] = ["State", "Effects", "Movement"];

/// The labels and values, each value at most `column` wide.
fn readout(ui: &mut egui::Ui, listen: &Listen, head: Option<f64>, column: f32) {
    egui::Grid::new("listen_rows")
        .num_columns(2)
        .max_col_width(column)
        .show(ui, |ui| {
            for (label, value) in &listen.rows(head) {
                ui.label(*label);
                ui.vertical(|ui| {
                    if TWO_LINES.contains(label) {
                        let line = ui.text_style_height(&egui::TextStyle::Body);
                        ui.set_min_height(2.0 * line);
                    }
                    ui.add(egui::Label::new(value).wrap());
                });
                ui.end_row();
            }
        });
}

/// The known orbits and the sweep.
fn gestures(ui: &mut egui::Ui, listen: &mut Listen) {
    ui.horizontal_wrapped(|ui| {
        ui.label(LABELS[14]);
        for known in Known::ALL {
            if ui.small_button(known.label()).clicked() {
                listen.known = Some(known);
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        let sweep = egui::Button::selectable(listen.sweeping(), LABELS[15]);
        if ui.add(sweep).clicked() {
            listen.press_sweep();
        }
        ui.label(LABELS[16]);
        ui.add(egui::Slider::new(&mut listen.sweep_seconds, SECONDS).step_by(1.0));
    });
}

/// A plot's place, `height` high, `header` of it above the plot: its painter, all of it and the plot.
pub fn frame(ui: &mut egui::Ui, height: f32, header: f32) -> (egui::Painter, Rect, Rect) {
    let (resp, painter) = ui.allocate_painter(
        Vec2::new(ui.available_width(), height),
        egui::Sense::hover(),
    );
    let outer = resp.rect;
    let plot = Rect::from_min_max(
        Pos2::new(outer.left() + 34.0, outer.top() + header),
        Pos2::new(outer.right() - 6.0, outer.bottom() - 16.0),
    );
    painter.rect_filled(outer, 2.0, BACK);
    (painter, outer, plot)
}

pub fn text(painter: &egui::Painter, at: Pos2, align: Align2, s: &str, colour: Color32) {
    painter.text(at, align, s, egui::FontId::proportional(PLOT_TEXT), colour);
}

/// A value on its own dark ground, in `rect`.
pub fn chip(painter: &egui::Painter, rect: Rect, s: &str, colour: Color32) {
    painter.rect_filled(rect, 0.0, Color32::from_rgb(27, 27, 27));
    painter.rect_stroke(
        rect,
        0.0,
        Stroke::new(1.0, Color32::from_rgb(60, 60, 60)),
        egui::StrokeKind::Inside,
    );
    painter.text(
        rect.left_center() + Vec2::new(3.0, 0.0),
        Align2::LEFT_CENTER,
        s,
        egui::FontId::proportional(SMALL),
        colour,
    );
}

/// The spectrogram's picture as a texture, made again only for another reading.
fn picture(listen: &mut Listen, ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let heard = listen.heard.as_ref()?;
    if let Some((of, texture)) = &listen.texture {
        if *of == listen.generation {
            return Some(texture.clone());
        }
    }
    let texture = ctx.load_texture(
        "listen_spectrogram",
        heard.read.image.clone(),
        egui::TextureOptions::LINEAR,
    );
    listen.texture = Some((listen.generation, texture.clone()));
    Some(texture)
}

/// The window's id.
pub const WINDOW_ID: &str = "listen_window";

/// Where the window goes in the Trajectory `panel`: below the listen row's bottom, `row`, so the toggle that opened it
/// stays reachable. None in a panel too short for one, which a browser page can have.
pub fn room(panel: Rect, row: f32) -> Option<Rect> {
    const LEAST: f32 = 120.0;
    // Don't clamp without this: `clamp` panics when the panel is shorter than `LEAST`.
    if panel.height() < LEAST {
        return None;
    }
    let mut rect = panel;
    rect.min.y = (row + 4.0).clamp(panel.min.y, panel.max.y - LEAST);
    Some(rect)
}

/// The window, in `rect`, the trace's head at `head`.
pub fn window(listen: &mut Listen, ctx: &egui::Context, rect: Rect, head: Option<f64>) {
    let picture = picture(listen, ctx);
    let margin = egui::Margin::same(4);
    let inside = rect.size() - margin.sum() - Vec2::splat(2.0);
    // The two plots share what the panel shows without scrolling.
    let plots = inside.y - ctx.global_style().spacing.item_spacing.y;
    let half = (plots / 2.0 - 5.0).clamp(100.0, 190.0);
    egui::Window::new("Listen")
        .id(egui::Id::new(WINDOW_ID))
        .title_bar(false)
        .frame(egui::Frame::window(&ctx.global_style()).inner_margin(margin))
        .fixed_pos(rect.left_top())
        .fixed_size(inside)
        .show(ctx, |ui| {
            egui::ScrollArea::vertical()
                .max_height(inside.y)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let column = ui.available_width() - 110.0;
                    if listen.controls_first {
                        controls(ui, listen);
                        gestures(ui, listen);
                        ui.separator();
                    }
                    if listen.readout_first {
                        gestures(ui, listen);
                        readout(ui, listen, head, column);
                    }
                    let heard = listen.heard.as_ref();
                    spectrum::draw(ui, half, listen, head);
                    spectrogram::draw(ui, half, heard, picture.as_ref(), head);
                    if !listen.controls_first && !listen.readout_first {
                        gestures(ui, listen);
                    }
                    ui.separator();
                    if !listen.readout_first {
                        readout(ui, listen, head, column);
                    }
                    if !listen.controls_first {
                        ui.separator();
                        controls(ui, listen);
                    }
                });
        });
}
