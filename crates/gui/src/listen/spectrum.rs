//! The spectrum of what sounds (`principia_listen.md` §11): decibels below the run's strongest line over the pitch, the
//! left and right channels in two colours, and over it the voices heard now, a dot an ear, the four loudest named.

use eframe::egui::{self, epaint::Mesh, Align2, Color32, Pos2, Rect, Shape, Stroke, Vec2};
use engine::inspector::sonify::{audible, Analysis, Channels, Listening, Pitch};

use super::view::{chip, frame, note, octaves, text, DIM, GRID, SMALL, TITLE};
use super::{decibels, Listen};

const LEFT: Color32 = Color32::from_rgb(0x5a, 0xb4, 0xff);
const RIGHT: Color32 = Color32::from_rgb(0xe0, 0xa0, 0x30);
const MONO: Color32 = Color32::from_rgb(0xdc, 0xdc, 0xdc);
const BAND_TEXT: Color32 = Color32::from_rgb(40, 120, 160);

/// The band the octave shift fits the strongest line into, in Hz.
const FIT: (f64, f64) = (110.0, 880.0);

/// The decibels shown below the strongest bin, and their rows.
const DEPTH: f64 = 60.0;
const DB: [f64; 4] = [0.0, 20.0, 40.0, 60.0];

/// The first bin drawn: those below are the window's own leakage at 0.
const FIRST: usize = 2;

pub fn title(l: &Listening, a: &Analysis, whole: bool) -> String {
    let window = if whole {
        "whole run".into()
    } else {
        format!("at the head · t {:.1}–{:.1}", a.span[0], a.span[1])
    };
    let shift = match l.pitch.shift {
        0 => String::new(),
        n => format!(" · {n:+} oct"),
    };
    format!(
        "spectrum · {window} · entropy {:.2} · 1/t_c → {:.0} Hz{shift}",
        a.entropy, l.pitch.f_ref
    )
}

/// The voices' legend.
pub const VOICES: &str = "● voices sounding";

pub fn legend(channels: Channels) -> [(&'static str, Color32); 2] {
    match channels {
        Channels::Winding => [("anticlockwise · left", LEFT), ("clockwise · right", RIGHT)],
        Channels::Stereo => [("θ · left", LEFT), ("φ · right", RIGHT)],
        Channels::Mono => [("mono", MONO), ("", MONO)],
    }
}

/// `hz` along the pitch axis, in `[0, 1]` over the audible range.
fn along(hz: f64) -> f32 {
    let (lo, hi) = audible();
    (libm::log(hz / lo) / libm::log(hi / lo)) as f32
}

/// The curve of the magnitudes `m` over `wide` pixels: each pixel the strongest bin that falls on it, so no line is lost
/// between two, as `(along, down)` in `[0, 1]`.
fn curve(m: &[f32], df: f64, pitch: &Pitch, top: f32, wide: f32) -> Vec<(f32, f32)> {
    let mut out: Vec<(f32, f32)> = Vec::new();
    let mut last = f32::NAN;
    for (k, &m) in m.iter().enumerate().skip(FIRST) {
        let x = along(pitch.hz(k as f64 * df));
        if !(0.0..=1.0).contains(&x) {
            continue;
        }
        let db = 20.0 * libm::log10(f64::from(m.max(f32::MIN_POSITIVE) / top));
        let down = (-db / DEPTH).clamp(0.0, 1.0) as f32;
        let pixel = (x * wide).floor();
        match out.last_mut() {
            Some(at) if pixel == last => {
                if down < at.1 {
                    *at = (x, down);
                }
            }
            _ => out.push((x, down)),
        }
        last = pixel;
    }
    out
}

pub fn draw(ui: &mut egui::Ui, height: f32, listen: &Listen, head: Option<f64>) {
    let (painter, outer, plot) = frame(ui, height, 30.0);
    let Some(heard) = &listen.heard else {
        text(
            &painter,
            outer.center(),
            Align2::CENTER_CENTER,
            "no run",
            DIM,
        );
        return;
    };
    let l = &heard.read.listening;
    let a = Listen::analysis_of(l, head);
    let whole = std::ptr::eq(a, &l.whole);
    text(
        &painter,
        outer.left_top() + Vec2::new(6.0, 2.0),
        Align2::LEFT_TOP,
        &title(l, a, whole),
        TITLE,
    );
    for (i, (label, colour)) in legend(l.settings.channels).iter().enumerate() {
        text(
            &painter,
            outer.left_top() + Vec2::new(6.0 + 104.0 * i as f32, 14.0),
            Align2::LEFT_TOP,
            label,
            *colour,
        );
    }
    text(
        &painter,
        outer.right_top() + Vec2::new(-6.0, 14.0),
        Align2::RIGHT_TOP,
        VOICES,
        TITLE,
    );
    let at = |x: f32, down: f32| {
        Pos2::new(
            plot.left() + x * plot.width(),
            plot.top() + down * plot.height(),
        )
    };
    let upright = |x: f32, stroke: Stroke| {
        painter.line_segment([at(x, 0.0), at(x, 1.0)], stroke);
    };
    if l.settings.fit {
        let band = Rect::from_min_max(at(along(FIT.0), 0.0), at(along(FIT.1), 1.0));
        painter.rect_filled(band, 0.0, Color32::from_rgba_unmultiplied(26, 124, 163, 26));
        text(
            &painter,
            band.left_bottom() + Vec2::new(4.0, -2.0),
            Align2::LEFT_BOTTOM,
            "fit band",
            BAND_TEXT,
        );
    }
    for (hz, name) in octaves() {
        let x = along(hz);
        upright(x, Stroke::new(1.0, GRID));
        text(
            &painter,
            at(x, 1.0) + Vec2::new(0.0, 2.0),
            Align2::CENTER_TOP,
            &name,
            DIM,
        );
    }
    for db in DB {
        let down = (db / DEPTH) as f32;
        painter.line_segment([at(0.0, down), at(1.0, down)], Stroke::new(1.0, GRID));
        text(
            &painter,
            at(0.0, down) - Vec2::new(3.0, 0.0),
            Align2::RIGHT_CENTER,
            &db_label(db),
            DIM,
        );
    }
    let m = &a.magnitudes;
    let mono = l.settings.channels == Channels::Mono;
    let drawn: Vec<(&[f32], Color32)> = if mono {
        vec![(&m.mono, MONO)]
    } else {
        vec![(&m.right, RIGHT), (&m.left, LEFT)]
    };
    let top = [&m.left, &m.right, &m.mono]
        .into_iter()
        .flat_map(|v| v.iter().skip(FIRST))
        .copied()
        .fold(0.0, f32::max);
    if top <= 0.0 {
        return voices(&painter, plot, listen, mono, at);
    }
    let ppp = ui.ctx().pixels_per_point();
    for (v, colour) in drawn {
        let points: Vec<Pos2> = curve(v, m.df, &l.pitch, top, plot.width() * ppp)
            .into_iter()
            .map(|(x, down)| at(x, down))
            .collect();
        painter.add(filled(&points, plot.bottom(), colour.gamma_multiply(0.12)));
        painter.add(Shape::line(points, Stroke::new(2.0 / ppp, colour)));
    }
    if let Some((first, _)) = a.mono.first() {
        for k in 2..=8 {
            let hz = f64::from(k) * l.pitch.hz(first.f);
            if hz > audible().1 {
                break;
            }
            let x = along(hz);
            painter.extend(Shape::dashed_line(
                &[at(x, 0.06), at(x, 1.0)],
                Stroke::new(1.0, Color32::from_gray(96)),
                2.0,
                3.0,
            ));
            text(
                &painter,
                at(x, 0.0),
                Align2::CENTER_TOP,
                &format!("{k}f"),
                DIM,
            );
        }
    }
    voices(&painter, plot, listen, mono, at);
}

pub fn db_label(db: f64) -> String {
    if db == 0.0 {
        "0 dB".into()
    } else {
        format!("−{db:.0} dB")
    }
}

/// The area under `points`, down to `foot`.
fn filled(points: &[Pos2], foot: f32, colour: Color32) -> Mesh {
    let mut mesh = Mesh::default();
    for p in points {
        mesh.colored_vertex(*p, colour);
        mesh.colored_vertex(Pos2::new(p.x, foot), colour);
    }
    for i in 1..points.len() as u32 {
        let k = 2 * i;
        mesh.add_triangle(k - 2, k - 1, k);
        mesh.add_triangle(k - 1, k, k + 1);
    }
    mesh
}

/// The voices heard: a dot at each one's level in each ear, below the loudest line the audio was told, and the note of
/// each of the four loudest beside it.
fn voices(
    painter: &egui::Painter,
    plot: Rect,
    listen: &Listen,
    mono: bool,
    at: impl Fn(f32, f32) -> Pos2,
) {
    let strongest = listen.strongest();
    let whole = |ears: [f64; 2]| libm::hypot(ears[0], ears[1]);
    // With nothing told, what is left dies away below its own loudest.
    let top = match (listen.loudest(), strongest.first()) {
        (told, _) if told > 0.0 => told,
        (_, Some(voice)) => whole(voice.1),
        _ => return,
    };
    let place = |hz: f64, gain: f64| {
        let (x, down) = (along(hz), (-decibels(gain / top) / DEPTH) as f32);
        ((0.0..=1.0).contains(&x) && down <= 1.0).then(|| at(x, down.max(0.0)))
    };
    let mut dots = Vec::new();
    let mut words = Vec::new();
    for (i, (hz, ears)) in strongest.into_iter().enumerate() {
        let shown = if mono {
            [(whole(ears), MONO), (0.0, MONO)]
        } else {
            [(ears[1], RIGHT), (ears[0], LEFT)]
        };
        for (gain, colour) in shown {
            if let Some(dot) = place(hz, gain) {
                painter.circle(dot, 2.6, colour, Stroke::new(1.0, Color32::BLACK));
            }
        }
        if let Some(dot) = place(hz, ears[0].max(ears[1])).filter(|_| i < 4) {
            dots.push(dot);
            words.push(note(hz));
        }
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
    for (i, (rect, word)) in chips.iter().zip(&words).enumerate() {
        let colour = if i == 0 {
            Color32::WHITE
        } else {
            Color32::from_gray(180)
        };
        chip(painter, *rect, word, colour);
    }
}

/// Where each peak's note chip goes: beside its dot (right, or left when that would leave the plot), pushed down in
/// rows until it meets no chip already placed, so no two chips overlap and none covers a peak's dot. `widths[i]` is chip
/// i's width and `height` is the same for all. Don't place by the dot alone: neighbouring harmonics sit a chip's width
/// apart.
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
