//! The Listen window: its controls, its readouts, and the two views it draws: the spectrum of what sounds, on a
//! logarithmic pitch axis with the left and right channels in two colours, and the spectrogram of the follow track,
//! each frame's spectrum a column, drawn as decibels above the local mean over half an octave so a line stands out of
//! the broad slope.
//!
//! Every label and value the window can show comes from the tables and functions here, so
//! `listen_window_draws_every_glyph_it_can_show` can enumerate them against the app's font.

use eframe::egui::{self, Color32, ColorImage, Pos2, Rect, Stroke, Vec2};
use engine::inspector::sonify::{
    self, Channels, Listening, Loudness, Settings, Signal, WindowKind,
};

use crate::listen::{note, Listen};

const LEFT: Color32 = Color32::from_rgb(74, 168, 255);
const RIGHT: Color32 = Color32::from_rgb(255, 160, 64);
const MONO: Color32 = Color32::from_rgb(200, 200, 200);
const BAND: Color32 = Color32::from_rgba_premultiplied(0, 40, 56, 90);
const GRID: Color32 = Color32::from_rgb(52, 52, 52);
/// In-plot text sizes in points: the proof of concept draws 17 px / 15 px on an 1800 px canvas, which at the window's
/// width is about this.
const PLOT_TEXT: f32 = 8.0;
const SMALL: f32 = 7.0;
const DIM: Color32 = Color32::from_rgb(140, 140, 140);
const BACK: Color32 = Color32::from_rgb(10, 10, 10);

/// The pitch axis: A1 to A8, in Hz.
const AXIS: (f64, f64) = (55.0, 7040.0);
/// The decibels the spectrum shows below its strongest line.
const DEPTH: f64 = 60.0;
/// The spectrogram's colour range above the local mean, in decibels.
const SPAN: f64 = 24.0;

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
const LABELS: [&str; 15] = [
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
    "fit band",
];

/// The A notes the pitch axis is labelled at.
fn axis_notes() -> Vec<(f64, String)> {
    (1..=7)
        .map(|o| {
            let hz = 55.0 * f64::from(1_u32 << (o - 1));
            (hz, format!("A{o} {hz:.0}"))
        })
        .collect()
}

fn spectrum_title(whole: bool, entropy: f64, f_ref: f64) -> String {
    format!(
        "spectrum · {} · entropy {entropy:.2} · 1/t_c → {f_ref:.0} Hz",
        if whole { "whole run" } else { "at the head" }
    )
}

fn spectrogram_title(fixed: f64, grows: bool) -> String {
    format!(
        "spectrogram · window {} · dB over the ½-octave mean",
        if grows {
            "grows".to_string()
        } else {
            format!("{fixed:.0} t_c, centred")
        }
    )
}

fn legend(channels: Channels) -> [(&'static str, Color32); 2] {
    match channels {
        Channels::Winding => [("anticlockwise · left", LEFT), ("clockwise · right", RIGHT)],
        Channels::Stereo => [("θ · left", LEFT), ("φ · right", RIGHT)],
        Channels::Mono => [("mono", MONO), ("", MONO)],
    }
}

/// Every string the window can show that a run does not decide, for the glyph test; the run-dependent ones are
/// gathered from `Listen::rows`.
pub fn texts() -> Vec<String> {
    let mut out: Vec<String> = LABELS.iter().map(|s| (*s).to_string()).collect();
    out.push("Listen".into());
    out.push("spectrum".into());
    out.push("spectrogram".into());
    out.push("controls".into());
    out.extend(LOUDNESS.iter().map(|o| o.1.to_string()));
    out.extend(MODE.iter().map(|o| o.1.to_string()));
    out.extend(HORIZON.iter().map(|o| o.1.to_string()));
    out.extend(SIGNAL.iter().map(|o| o.1.to_string()));
    out.extend(CHANNELS.iter().map(|o| o.1.to_string()));
    out.extend(WINDOW.iter().map(|o| o.1.to_string()));
    out.extend(F_REF.iter().map(|o| o.1.to_string()));
    out.extend(axis_notes().into_iter().map(|n| n.1));
    for whole in [true, false] {
        out.push(spectrum_title(whole, 0.36, 220.0));
    }
    out.push(spectrogram_title(6.0, false));
    out.push(spectrogram_title(6.0, true));
    for c in [Channels::Winding, Channels::Stereo, Channels::Mono] {
        out.extend(legend(c).iter().map(|l| l.0.to_string()));
    }
    for db in [0, 20, 40, 60] {
        out.push(format!("-{db} dB"));
    }
    out.extend(crate::listen::voicing_view::texts());
    out.push("t 12.3".into());
    out.push("0 %".into());
    out.push("100 %".into());
    out
}

// ---------------------------------------------------------------------------------------------------------------
// The spectrogram's image
// ---------------------------------------------------------------------------------------------------------------

fn colour(v: f64) -> Color32 {
    const STOPS: [(f64, [f64; 3]); 4] = [
        (0.0, [16.0, 0.0, 32.0]),
        (0.4, [110.0, 20.0, 130.0]),
        (0.75, [225.0, 60.0, 120.0]),
        (1.0, [255.0, 210.0, 130.0]),
    ];
    let v = v.clamp(0.0, 1.0);
    let i = (1..STOPS.len()).find(|&i| v <= STOPS[i].0).unwrap_or(3);
    let (a, b) = (STOPS[i - 1], STOPS[i]);
    let k = (v - a.0) / (b.0 - a.0);
    let c = |j: usize| (a.1[j] + k * (b.1[j] - a.1[j])) as u8;
    Color32::from_rgb(c(0), c(1), c(2))
}

/// The follow track as an image: a column per frame, a row per grid point of the whole run's curve, the top row the
/// highest pitch; each cell the decibels its line stands above the mean of the rows within half an octave.
pub fn spectrogram(l: &Listening) -> ColorImage {
    let grid = &l.whole.curve;
    let rows = grid.mono.len();
    let cols = l.frames.len();
    if rows == 0 || cols == 0 {
        return ColorImage::filled([1, 1], BACK);
    }
    let half = (grid.per_octave / 2).max(1);
    let mut pixels = vec![BACK; rows * cols];
    for (x, (_, a)) in l.frames.iter().enumerate() {
        let c = &a.curve;
        if c.mono.is_empty() {
            continue;
        }
        // The frame's curve on the whole run's grid: window lengths differ in the growing modes, so their grids do.
        let on_grid: Vec<f64> = (0..rows)
            .map(|i| {
                let j = libm::round(libm::log2(grid.f(i) / c.f_lo) * c.per_octave as f64);
                if j < 0.0 || j as usize >= c.mono.len() {
                    0.0
                } else {
                    f64::from(c.mono[j as usize])
                }
            })
            .collect();
        let mut prefix = vec![0.0; rows + 1];
        for (i, v) in on_grid.iter().enumerate() {
            prefix[i + 1] = prefix[i] + v;
        }
        for (i, v) in on_grid.iter().enumerate() {
            let (lo, hi) = (i.saturating_sub(half), (i + half + 1).min(rows));
            let mean = (prefix[hi] - prefix[lo]) / (hi - lo) as f64;
            let db = if *v > 0.0 && mean > 0.0 {
                20.0 * libm::log10(v / mean)
            } else {
                0.0
            };
            pixels[(rows - 1 - i) * cols + x] = colour(db / SPAN);
        }
    }
    ColorImage {
        size: [cols, rows],
        source_size: Vec2::new(cols as f32, rows as f32),
        pixels,
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The window
// ---------------------------------------------------------------------------------------------------------------

fn combo<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    id: &str,
    value: &mut T,
    options: &[(T, &str)],
) -> bool {
    let before = *value;
    let shown = options.iter().find(|o| o.0 == *value).map_or("", |o| o.1);
    egui::ComboBox::from_id_salt(id)
        .selected_text(shown)
        .show_ui(ui, |ui| {
            for (v, label) in options {
                ui.selectable_value(value, *v, *label);
            }
        });
    *value != before
}

fn percent(ui: &mut egui::Ui, value: &mut f64) -> bool {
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
    )
    .changed()
}

/// The controls; whether one changed what the analysis computes.
fn controls(ui: &mut egui::Ui, listen: &mut Listen) -> bool {
    let mut changed = false;
    let s: &mut Settings = &mut listen.settings;
    egui::Grid::new("listen_controls")
        .num_columns(2)
        .spacing([10.0, 4.0])
        .show(ui, |ui| {
            crate::listen::voicing_view::controls(ui, &mut listen.voicing);
            ui.label(LABELS[0]);
            changed |= combo(ui, "listen_loudness", &mut s.loudness, &LOUDNESS);
            ui.end_row();
            ui.label(LABELS[1]);
            changed |= percent(ui, &mut s.min_level);
            ui.end_row();
            ui.label(LABELS[2]);
            changed |= percent(ui, &mut s.max_level);
            ui.end_row();
            ui.label(LABELS[3]);
            percent(ui, &mut listen.volume);
            ui.end_row();
            ui.label(LABELS[4]);
            changed |= combo(ui, "listen_mode", &mut s.listen, &MODE);
            ui.end_row();
            ui.label(LABELS[5]);
            changed |= combo(ui, "listen_horizon", &mut listen.horizon, &HORIZON);
            ui.end_row();
            ui.label(LABELS[6]);
            changed |= combo(ui, "listen_signal", &mut s.signal, &SIGNAL);
            ui.end_row();
            ui.label(LABELS[7]);
            changed |= combo(ui, "listen_channels", &mut s.channels, &CHANNELS);
            ui.end_row();
            ui.label(LABELS[8]);
            changed |= combo(ui, "listen_window", &mut s.window, &WINDOW);
            ui.end_row();
            ui.label(LABELS[9]);
            changed |= ui
                .add(egui::Slider::new(&mut s.fixed, 1.0..=30.0).step_by(0.5))
                .changed();
            ui.end_row();
            ui.label(LABELS[10]);
            changed |= combo(ui, "listen_f_ref", &mut s.f_ref, &F_REF);
            ui.end_row();
            ui.label(LABELS[11]);
            let mut voices = s.voices as u32;
            if ui.add(egui::Slider::new(&mut voices, 1..=32)).changed() {
                s.voices = voices as usize;
                changed = true;
            }
            ui.end_row();
        });
    changed |= ui.checkbox(&mut s.fit, LABELS[12]).changed();
    if ui.button(LABELS[13]).clicked() {
        listen.settings = Settings::default();
        listen.voicing = Default::default();
        listen.volume = 0.6;
        listen.horizon = 60.0;
        changed = true;
    }
    changed
}

/// The pitch axis's x for `hz`, in `[0, 1]`.
fn along(hz: f64) -> f32 {
    (libm::log2(hz / AXIS.0) / libm::log2(AXIS.1 / AXIS.0)) as f32
}

fn frame(ui: &mut egui::Ui, height: f32, header: f32) -> (egui::Painter, Rect, Rect) {
    let (resp, painter) = ui.allocate_painter(
        Vec2::new(ui.available_width(), height),
        egui::Sense::hover(),
    );
    let outer = resp.rect;
    let plot = Rect::from_min_max(
        Pos2::new(outer.left() + 40.0, outer.top() + header),
        Pos2::new(outer.right() - 6.0, outer.bottom() - 16.0),
    );
    painter.rect_filled(outer, 2.0, BACK);
    (painter, outer, plot)
}

fn text(painter: &egui::Painter, at: Pos2, align: egui::Align2, s: &str, colour: Color32) {
    painter.text(at, align, s, egui::FontId::proportional(PLOT_TEXT), colour);
}

fn pitch_grid(painter: &egui::Painter, plot: Rect) {
    for (hz, label) in axis_notes() {
        let x = plot.left() + along(hz) * plot.width();
        painter.line_segment(
            [Pos2::new(x, plot.top()), Pos2::new(x, plot.bottom())],
            Stroke::new(1.0, GRID),
        );
        text(
            painter,
            Pos2::new(x, plot.bottom() + 2.0),
            egui::Align2::CENTER_TOP,
            &label,
            DIM,
        );
    }
}

fn draw_spectrum(ui: &mut egui::Ui, listen: &Listen, head: Option<f64>) {
    let (painter, outer, plot) = frame(ui, 168.0, 32.0);
    let Some(a) = &listen.analysed else {
        text(
            &painter,
            outer.center(),
            egui::Align2::CENTER_CENTER,
            "no run",
            DIM,
        );
        return;
    };
    let l = &a.listening;
    let an = Listen::analysis_of(l, head);
    let whole = std::ptr::eq(an, &l.whole);
    text(
        &painter,
        outer.left_top() + Vec2::new(6.0, 2.0),
        egui::Align2::LEFT_TOP,
        &spectrum_title(whole, an.entropy, l.pitch.f_ref),
        Color32::from_gray(210),
    );
    for (i, (label, colour)) in legend(l.settings.channels).iter().enumerate() {
        text(
            &painter,
            outer.left_top() + Vec2::new(6.0 + 104.0 * i as f32, 15.0),
            egui::Align2::LEFT_TOP,
            label,
            *colour,
        );
    }
    pitch_grid(&painter, plot);
    for db in [0, 20, 40, 60] {
        let y = plot.top() + (f64::from(db) / DEPTH) as f32 * plot.height();
        painter.line_segment(
            [Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)],
            Stroke::new(1.0, GRID),
        );
        text(
            &painter,
            Pos2::new(plot.left() - 3.0, y),
            egui::Align2::RIGHT_CENTER,
            &format!("-{db} dB"),
            DIM,
        );
    }
    if l.settings.fit {
        let (x0, x1) = (along(110.0), along(880.0));
        let band = Rect::from_min_max(
            Pos2::new(plot.left() + x0 * plot.width(), plot.top()),
            Pos2::new(plot.left() + x1 * plot.width(), plot.bottom()),
        );
        painter.rect_filled(band, 0.0, BAND);
        text(
            &painter,
            band.left_bottom() + Vec2::new(4.0, -2.0),
            egui::Align2::LEFT_BOTTOM,
            LABELS[14],
            Color32::from_rgb(40, 120, 160),
        );
    }
    let c = &an.curve;
    if c.mono.is_empty() {
        return;
    }
    let top = c
        .mono
        .iter()
        .copied()
        .fold(0.0_f32, f32::max)
        .max(f32::MIN_POSITIVE);
    let point = |i: usize, m: f32| -> Option<Pos2> {
        let hz = l.pitch.hz(c.f(i));
        if hz < AXIS.0 || hz > AXIS.1 {
            return None;
        }
        let db = (20.0 * libm::log10(f64::from(m.max(1e-12) / top))).clamp(-DEPTH, 0.0);
        Some(Pos2::new(
            plot.left() + along(hz) * plot.width(),
            plot.top() + (-db / DEPTH) as f32 * plot.height(),
        ))
    };
    let trace = |v: &[f32], colour: Color32| {
        let pts: Vec<Pos2> = v
            .iter()
            .enumerate()
            .filter_map(|(i, m)| point(i, *m))
            .collect();
        painter.add(egui::Shape::line(pts, Stroke::new(1.2, colour)));
    };
    if l.settings.channels == Channels::Mono {
        trace(&c.mono, MONO);
    } else {
        trace(&c.left, LEFT);
        trace(&c.right, RIGHT);
    }
    // The strongest lines: a dot on the plot and a note chip beside it.
    let mut dots = Vec::new();
    let mut words = Vec::new();
    for (p, _) in an.mono.iter().take(4) {
        let hz = l.pitch.hz(p.f);
        if hz < AXIS.0 || hz > AXIS.1 {
            continue;
        }
        let db = (20.0 * libm::log10(p.weight.max(1e-6))).clamp(-DEPTH, 0.0);
        dots.push(Pos2::new(
            plot.left() + along(hz) * plot.width(),
            plot.top() + (-db / DEPTH) as f32 * plot.height(),
        ));
        words.push(note(hz));
    }
    let font = egui::FontId::proportional(SMALL);
    let widths: Vec<f32> = words
        .iter()
        .map(|w| {
            painter
                .layout_no_wrap(w.clone(), font.clone(), Color32::WHITE)
                .size()
                .x
                + 6.0
        })
        .collect();
    let chips = peak_chips(&dots, &widths, plot, SMALL + 5.0);
    for (i, ((at, chip), word)) in dots.iter().zip(&chips).zip(&words).enumerate() {
        let strongest = i == 0;
        painter.circle_filled(*at, if strongest { 3.0 } else { 2.2 }, Color32::WHITE);
        painter.rect_filled(*chip, 0.0, Color32::from_rgb(27, 27, 27));
        painter.rect_stroke(
            *chip,
            0.0,
            Stroke::new(1.0, Color32::from_rgb(60, 60, 60)),
            egui::StrokeKind::Inside,
        );
        painter.text(
            chip.left_center() + Vec2::new(3.0, 0.0),
            egui::Align2::LEFT_CENTER,
            word,
            font.clone(),
            if strongest {
                Color32::WHITE
            } else {
                Color32::from_gray(168)
            },
        );
    }
}

/// Where each peak's note chip goes: beside its dot (right, or left when that would leave the plot), pushed down in
/// rows until it meets no chip already placed, so no two chips overlap and none covers a peak's dot. `widths[i]` is chip i's width and `height` is
/// the same for all. Don't place by the dot alone: neighbouring harmonics sit a chip's width apart.
pub(crate) fn peak_chips(dots: &[Pos2], widths: &[f32], plot: Rect, height: f32) -> Vec<Rect> {
    let mut placed: Vec<Rect> = Vec::new();
    for (dot, width) in dots.iter().zip(widths) {
        let left = dot.x + 6.0 + width > plot.right();
        let x = if left {
            dot.x - 6.0 - width
        } else {
            dot.x + 6.0
        };
        let mut y = (dot.y - height).max(plot.top() + 2.0);
        loop {
            let chip = Rect::from_min_size(Pos2::new(x, y), Vec2::new(*width, height));
            if !placed.iter().any(|o| o.intersects(chip.expand(1.0)))
                && !dots.iter().any(|d| chip.expand(2.0).contains(*d))
            {
                placed.push(chip);
                break;
            }
            y += height + 2.0;
        }
    }
    placed
}

fn draw_spectrogram(ui: &mut egui::Ui, listen: &mut Listen, head: Option<f64>) {
    let (painter, outer, plot) = frame(ui, 130.0, 16.0);
    let Some(a) = &listen.analysed else {
        text(
            &painter,
            outer.center(),
            egui::Align2::CENTER_CENTER,
            "no run",
            DIM,
        );
        return;
    };
    let l = &a.listening;
    let grows = l.settings.window != WindowKind::FixedCentred;
    text(
        &painter,
        outer.left_top() + Vec2::new(6.0, 2.0),
        egui::Align2::LEFT_TOP,
        &spectrogram_title(l.settings.fixed, grows),
        Color32::from_gray(210),
    );
    if listen.texture.as_ref().map(|t| t.0) != Some(listen.generation) {
        let image = a.spectrogram.clone();
        let handle =
            ui.ctx()
                .load_texture("listen_spectrogram", image, egui::TextureOptions::LINEAR);
        listen.texture = Some((listen.generation, handle));
    }
    let a = listen.analysed.as_ref().expect("checked above");
    let l = &a.listening;
    if let Some((_, tex)) = &listen.texture {
        painter.image(
            tex.id(),
            plot,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    }
    // Pitch up the side, over the whole run's curve grid.
    let grid = &l.whole.curve;
    if !grid.mono.is_empty() {
        let n = grid.mono.len();
        let (lo, hi) = (l.pitch.hz(grid.f(0)), l.pitch.hz(grid.f(n - 1)));
        for (hz, label) in axis_notes() {
            if hz > lo && hz < hi {
                let k = (libm::log2(hz / lo) / libm::log2(hi / lo)) as f32;
                text(
                    &painter,
                    Pos2::new(plot.left() - 3.0, plot.bottom() - k * plot.height()),
                    egui::Align2::RIGHT_CENTER,
                    label.split(' ').next().unwrap_or(""),
                    DIM,
                );
            }
        }
    }
    let end = l.t_end.max(1e-9);
    for k in 0..=4 {
        let t = end * f64::from(k) / 4.0;
        let x = plot.left() + (f64::from(k) / 4.0) as f32 * plot.width();
        text(
            &painter,
            Pos2::new(x, plot.bottom() + 2.0),
            egui::Align2::CENTER_TOP,
            &format!("{t:.0}"),
            DIM,
        );
    }
    if let Some(t) = head {
        let x = plot.left() + (t / end).clamp(0.0, 1.0) as f32 * plot.width();
        painter.line_segment(
            [Pos2::new(x, plot.top()), Pos2::new(x, plot.bottom())],
            Stroke::new(1.5, Color32::WHITE),
        );
        text(
            &painter,
            Pos2::new(x + 3.0, plot.top() + 2.0),
            egui::Align2::LEFT_TOP,
            &format!("t {t:.1}"),
            Color32::WHITE,
        );
    }
}

/// The Listen window under the Trajectory panel's toggles: the spectrum and the spectrogram, then the readouts and the controls.
pub fn window(listen: &mut Listen, ctx: &egui::Context, rect: Rect, head: Option<f64>) {
    egui::Window::new("Listen")
        .id(egui::Id::new("listen_window"))
        .fixed_pos(rect.left_top())
        .default_size(rect.size())
        .resizable(false)
        .collapsible(false)
        .show(ctx, |ui| {
            egui::ScrollArea::vertical()
                .max_height(rect.height() - 40.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if listen.controls_first {
                        controls(ui, listen);
                        ui.separator();
                    }
                    draw_spectrum(ui, listen, head);
                    draw_spectrogram(ui, listen, head);
                    ui.separator();
                    let rows = listen.rows(head);
                    egui::Grid::new("listen_rows")
                        .num_columns(2)
                        .show(ui, |ui| {
                            for (label, value) in &rows {
                                ui.label(*label);
                                // Wrapped: a long value would widen the window over the figure.
                                ui.vertical(|ui| {
                                    ui.set_max_width(rect.width() - 160.0);
                                    ui.label(value);
                                });
                                ui.end_row();
                            }
                        });
                    if !listen.controls_first {
                        ui.separator();
                        controls(ui, listen);
                    }
                });
        });
}
