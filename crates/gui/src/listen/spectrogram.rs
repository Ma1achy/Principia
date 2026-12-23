//! The spectrogram of the follow track (`principia_listen.md` §11): time along, pitch up, each frame's spectrum in decibels
//! above its own mean over half an octave either side, and the run's events in a lane above it.
//!
//! **Display only.** The contrast takes a run's broad slope out of the picture. Don't let it near the analysis: the
//! slope is part of what is heard.

use eframe::egui::{self, Align2, Color32, ColorImage, Pos2, Rect, Shape, Stroke, Vec2};
use engine::inspector::sonify::{audible, Happening, Listening, Magnitudes, Pitch, WindowKind};

use super::run::Heard;
use super::view::{chip, frame, octaves, text, DIM, PLOT_TEXT, TITLE};
use crate::explore::trace_draw::{BODY, EJECTION, PAIR, SOFT, TRIPLE};
use crate::side::Ending;

/// The rows, evenly spaced in pitch over the audible range, the top one the highest.
pub const ROWS: usize = 240;

/// The rows either side a row's mean is over: half an octave's.
const HALF: usize = 16;

/// The bins from 0 that are the window's own leakage, not lines.
const LEAKAGE: usize = 4;

/// The decibels below a column's loudest row that it is floored at.
const FLOOR: f64 = 90.0;

/// The decibels above the mean the colours run over, from `LIFT` below it.
const SPAN: f64 = 14.0;
const LIFT: f64 = 3.0;
const GAMMA: f64 = 0.8;

/// The magma palette, dark to light.
const MAGMA: [[u8; 3]; 12] = [
    [0x00, 0x00, 0x04],
    [0x12, 0x0d, 0x31],
    [0x33, 0x10, 0x67],
    [0x59, 0x15, 0x7e],
    [0x7e, 0x24, 0x82],
    [0xa3, 0x30, 0x7e],
    [0xc8, 0x3e, 0x73],
    [0xe9, 0x54, 0x62],
    [0xfa, 0x7d, 0x5e],
    [0xfe, 0xa9, 0x73],
    [0xfe, 0xd3, 0x95],
    [0xfc, 0xfd, 0xbf],
];

/// The event lane's height, in points.
const LANE: f32 = 13.0;

/// The pitch of row `r`, in Hz.
pub fn row_hz(r: usize) -> f64 {
    let (lo, hi) = audible();
    let up = 1.0 - (r as f64 + 0.5) / ROWS as f64;
    libm::exp(libm::log(lo) + (libm::log(hi) - libm::log(lo)) * up)
}

/// One frame's column: how bright each row is, in `[0, 1]`; none where the row falls on the window's leakage or past the
/// last bin.
pub fn column(m: &Magnitudes, pitch: &Pitch) -> Vec<Option<f64>> {
    let db: Vec<Option<f64>> = (0..ROWS)
        .map(|r| {
            let k = pitch.frequency(row_hz(r)) / m.df;
            let bin = k as usize;
            if !(k.is_finite() && bin >= LEAKAGE && bin + 1 < m.mono.len()) {
                return None;
            }
            let (a, b) = (f64::from(m.mono[bin]), f64::from(m.mono[bin + 1]));
            let at = a + (b - a) * (k - bin as f64);
            Some(20.0 * libm::log10(at.max(f64::MIN_POSITIVE)))
        })
        .collect();
    let top = db.iter().flatten().copied().fold(f64::MIN, f64::max);
    let db: Vec<Option<f64>> = db.iter().map(|v| v.map(|v| v.max(top - FLOOR))).collect();
    (0..ROWS)
        .map(|r| {
            let around = &db[r.saturating_sub(HALF)..(r + HALF + 1).min(ROWS)];
            let (sum, n) = around
                .iter()
                .flatten()
                .fold((0.0, 0), |(s, n), v| (s + v, n + 1));
            let above = db[r]? - sum / f64::from(n) + LIFT;
            Some(libm::pow((above / SPAN).clamp(0.0, 1.0), GAMMA))
        })
        .collect()
}

/// The palette at `v` in `[0, 1]`.
fn magma(v: f64) -> Color32 {
    let x = v.clamp(0.0, 1.0) * (MAGMA.len() - 1) as f64;
    let i = (x as usize).min(MAGMA.len() - 2);
    let k = x - i as f64;
    let c = |j: usize| {
        let (a, b) = (f64::from(MAGMA[i][j]), f64::from(MAGMA[i + 1][j]));
        libm::round(a + k * (b - a)) as u8
    };
    Color32::from_rgb(c(0), c(1), c(2))
}

/// The picture, a column at a time.
pub struct Columns {
    width: usize,
    next: usize,
    pixels: Vec<Color32>,
}

impl Columns {
    pub fn new(l: &Listening) -> Self {
        let width = l.frames.len().max(1);
        Self {
            width,
            next: 0,
            pixels: vec![magma(0.0); width * ROWS],
        }
    }

    /// Colours the next frame's column; whether there was one.
    pub fn next(&mut self, l: &Listening) -> bool {
        let Some((_, a)) = l.frames.get(self.next) else {
            return false;
        };
        if !a.magnitudes.mono.is_empty() {
            for (r, v) in column(&a.magnitudes, &l.pitch).into_iter().enumerate() {
                self.pixels[r * self.width + self.next] = magma(v.unwrap_or(0.0));
            }
        }
        self.next += 1;
        true
    }

    pub fn finish(self) -> ColorImage {
        ColorImage {
            size: [self.width, ROWS],
            source_size: Vec2::new(self.width as f32, ROWS as f32),
            pixels: self.pixels,
        }
    }
}

/// The step of the time ticks: 1, 2 or 5 × 10ⁿ, the nearest to an eighth of `span`.
pub fn tick_step(span: f64) -> f64 {
    let want = span / 8.0;
    let ten = libm::pow(10.0, libm::floor(libm::log10(want)));
    [1.0, 2.0, 5.0, 10.0]
        .map(|k| k * ten)
        .into_iter()
        .min_by(|a, b| {
            let off = |x: f64| libm::fabs(libm::log(x / want));
            off(*a).total_cmp(&off(*b))
        })
        .unwrap_or(want)
}

pub fn title(fixed: f64, window: WindowKind) -> String {
    let window = match window {
        WindowKind::FixedCentred => format!("{fixed:.1} t_c, centred"),
        WindowKind::Grows => "grows".into(),
        WindowKind::GrowsLastHalf => "grows, last half".into(),
    };
    format!("spectrogram · window {window} · dB above the local mean over ±½ octave")
}

fn ending_colour(ending: Option<Ending>) -> Color32 {
    match ending {
        Some(Ending::Escape(b)) => BODY[usize::from(b.min(2))],
        Some(Ending::Collision(p)) => PAIR[usize::from(p.min(2))],
        Some(Ending::Triple) => TRIPLE,
        Some(Ending::Ejection) => EJECTION,
        _ => SOFT,
    }
}

/// The run's events along `lane`: a tick at each syzygy in the middle body's colour, a triangle at each close approach in
/// the pair's, a diamond at the end in the outcome's. Of those of one kind on one pixel, a long run's by the hundred, only
/// the first is drawn, and any deeper after it.
fn events(painter: &egui::Painter, lane: Rect, heard: &Heard, x: impl Fn(f64) -> f32) {
    let mid = lane.center().y;
    let ppp = painter.ctx().pixels_per_point();
    let mut last = [(f32::NAN, 0.0); 6];
    let mut hidden = |kind: usize, at: f32, depth: f64| {
        let pixel = (at * ppp).floor();
        let under = last[kind].0 == pixel && depth <= last[kind].1;
        if !under {
            last[kind] = (pixel, depth);
        }
        under
    };
    for event in heard.events.iter() {
        let at = x(event.t);
        match event.what {
            Happening::Syzygy(body) => {
                if hidden(usize::from(body), at, 0.0) {
                    continue;
                }
                painter.line_segment(
                    [Pos2::new(at, lane.top() + 1.0), Pos2::new(at, mid)],
                    Stroke::new(1.0, BODY[usize::from(body)]),
                );
            }
            Happening::Close(pair, depth) => {
                if hidden(3 + usize::from(pair), at, depth) {
                    continue;
                }
                let h = 2.5 + 3.0 * depth as f32;
                let foot = lane.bottom() - 0.5;
                painter.add(Shape::convex_polygon(
                    vec![
                        Pos2::new(at - 0.6 * h, foot - h),
                        Pos2::new(at + 0.6 * h, foot - h),
                        Pos2::new(at, foot),
                    ],
                    PAIR[usize::from(pair)],
                    Stroke::NONE,
                ));
            }
        }
    }
    if heard.marched.ending.is_some() {
        let at = Pos2::new(x(heard.marched.run.t_end()), mid);
        let half = 4.0;
        painter.add(Shape::convex_polygon(
            vec![
                at - Vec2::new(0.0, half),
                at + Vec2::new(half, 0.0),
                at + Vec2::new(0.0, half),
                at - Vec2::new(half, 0.0),
            ],
            ending_colour(Ending::of(heard.marched.ending)),
            Stroke::NONE,
        ));
    }
}

pub fn draw(
    ui: &mut egui::Ui,
    height: f32,
    heard: Option<&Heard>,
    picture: Option<&egui::TextureHandle>,
    head: Option<f64>,
) {
    let (painter, outer, mut plot) = frame(ui, height, 15.0);
    let Some(heard) = heard else {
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
    text(
        &painter,
        outer.left_top() + Vec2::new(6.0, 2.0),
        Align2::LEFT_TOP,
        &title(l.settings.fixed, l.settings.window),
        TITLE,
    );
    let lane = Rect::from_min_size(plot.min, Vec2::new(plot.width(), LANE));
    plot.min.y += LANE + 1.0;
    let end = l.t_end.max(1e-9);
    let x = |t: f64| plot.left() + (t / end).clamp(0.0, 1.0) as f32 * plot.width();
    if let (Some(picture), n @ 1..) = (picture, l.frames.len()) {
        // A frame's column is centred on its time, so the run's two ends fall inside the first and the last column.
        let hop = l.frames.get(1).map_or(end, |f| f.0);
        let u = |t: f64| ((t / hop + 0.5) / n as f64) as f32;
        painter.image(
            picture.id(),
            plot,
            Rect::from_min_max(Pos2::new(u(0.0), 0.0), Pos2::new(u(end), 1.0)),
            Color32::WHITE,
        );
    }
    events(&painter, lane, heard, x);
    let (lo, hi) = audible();
    for (hz, name) in octaves() {
        let up = (libm::log(hz / lo) / libm::log(hi / lo)) as f32;
        text(
            &painter,
            Pos2::new(plot.left() - 3.0, plot.bottom() - up * plot.height()),
            Align2::RIGHT_CENTER,
            name.split(' ').next().unwrap_or(""),
            DIM,
        );
    }
    let step = tick_step(end);
    for k in 0..=(end / step + 1e-9) as u32 {
        let t = f64::from(k) * step;
        painter.line_segment(
            [
                Pos2::new(x(t), plot.bottom()),
                Pos2::new(x(t), plot.bottom() + 2.0),
            ],
            Stroke::new(1.0, DIM),
        );
        text(
            &painter,
            Pos2::new(x(t), plot.bottom() + 3.0),
            Align2::CENTER_TOP,
            &tick(t),
            DIM,
        );
    }
    if let Some(t) = head {
        let at = x(t);
        let px = 1.0 / ui.ctx().pixels_per_point();
        painter.line_segment(
            [Pos2::new(at, lane.top()), Pos2::new(at, plot.bottom())],
            Stroke::new(2.0 * px, Color32::WHITE),
        );
        let label = format!("t {t:.1}");
        let width = painter
            .layout_no_wrap(
                label.clone(),
                egui::FontId::proportional(PLOT_TEXT),
                Color32::WHITE,
            )
            .size()
            .x
            + 6.0;
        let left = if at + 4.0 + width > plot.right() {
            at - 4.0 - width
        } else {
            at + 4.0
        };
        let rect = Rect::from_min_size(
            Pos2::new(left, plot.top() + 2.0),
            Vec2::new(width, PLOT_TEXT + 4.0),
        );
        chip(&painter, rect, &label, Color32::WHITE);
    }
}

/// A time tick's label, without a trailing zero.
pub fn tick(t: f64) -> String {
    let s = format!("{t:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}
