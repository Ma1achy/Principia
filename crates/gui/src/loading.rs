//! The loading indicator: the brand's animated mark over a rectangular progress bar, drawn on whatever the app is
//! computing. The web page's loading screen runs the brand's own script; egui cannot run it, so the app draws the
//! same frames. `assets/mark-{dark,light}.png` hold them: the brand's script rendered at 288 moments of its 36-second
//! loop (`scripts/mark_atlas/`), on the theme's plate colour, so native and web show the same picture. Don't redraw the
//! mark from its geometry in egui: it would be another picture. Frames are read two at a time and mixed, so the motion
//! is smooth at the app's frame rate.
//!
//! The bar is the job's real progress (samples done over samples to march), never a timer: a job that cannot say how far
//! it is shows no bar. Nothing shows until a job has run for [`DELAY`], so a pan whose field is back at once does not
//! flash it.

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, FontId, Id, Order, Rect, Sense, Stroke, StrokeKind,
    TextureHandle, TextureOptions,
};

/// Frames a side of the atlas holds, across.
pub const COLUMNS: usize = 20;
/// Frames in the atlas: the brand's 36-second loop sampled evenly.
pub const FRAMES: usize = 288;
/// The side of a frame, in atlas pixels.
pub const FRAME: usize = 96;
/// The seconds of the brand's loop, which the frames cover.
pub const LOOP_SECONDS: f64 = 36.0;
/// How long a job runs before its indicator shows, seconds.
pub const DELAY: f64 = 0.4;
/// The mark's side as drawn, in points.
const MARK: f32 = 96.0;
/// The bar's width, in points, and its height: thin, square ended.
pub(crate) const BAR: f32 = 96.0;
pub(crate) const BAR_HEIGHT: f32 = 2.0;
/// The room round the mark and bar inside the plate, in points.
const PAD: f32 = 12.0;

/// The brand's plate colour under the mark and its ink for the bar, for the dark theme: near-black and paper.
pub(crate) const DARK: Theme = Theme {
    plate: [13, 12, 11],
    ink: [239, 233, 220],
    atlas: include_bytes!("../assets/mark-dark.png"),
};
/// And for the light theme: paper and the warm black.
pub(crate) const LIGHT: Theme = Theme {
    plate: [239, 233, 220],
    ink: [29, 27, 25],
    atlas: include_bytes!("../assets/mark-light.png"),
};

pub(crate) struct Theme {
    pub(crate) plate: [u8; 3],
    pub(crate) ink: [u8; 3],
    pub(crate) atlas: &'static [u8],
}

pub(crate) fn theme(dark: bool) -> &'static Theme {
    if dark {
        &DARK
    } else {
        &LIGHT
    }
}

/// The frame a time falls in and the next one, with how far between them: `(frame, next, mix)`. The loop wraps.
pub fn frame_at(seconds: f64) -> (usize, usize, f32) {
    let at = (seconds / LOOP_SECONDS).rem_euclid(1.0) * FRAMES as f64;
    let frame = (at.floor() as usize) % FRAMES;
    (frame, (frame + 1) % FRAMES, (at - at.floor()) as f32)
}

/// The bar's fraction from a job's `(done, total)`: none until the job has counted a sample. A backend that cannot tick
/// (the GPU's one pass) stays at none done until it delivers, and a bar held at 0 % says nothing true about it; the mark
/// shows alone.
pub fn fraction(progress: Option<(u64, u64)>) -> Option<f64> {
    progress
        .filter(|&(done, _)| done > 0)
        .map(|(done, total)| done as f64 / total.max(1) as f64)
}

/// The track and the fill of a bar `width` wide at `top_left`, the fill `fraction` of the track (clamped to 0..=1).
pub fn bar_rects(top_left: egui::Pos2, width: f32, fraction: f64) -> (Rect, Rect) {
    let track = Rect::from_min_size(top_left, vec2(width, BAR_HEIGHT));
    let fill = Rect::from_min_size(
        top_left,
        vec2(width * fraction.clamp(0.0, 1.0) as f32, BAR_HEIGHT),
    );
    (track, fill)
}

/// The atlas of the theme, decoded once and kept in `ctx`.
fn atlas(ctx: &egui::Context, dark: bool) -> TextureHandle {
    let id = Id::new(("loading mark atlas", dark));
    if let Some(handle) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return handle;
    }
    let image = decode(theme(dark).atlas);
    let handle = ctx.load_texture(
        format!("loading mark {}", if dark { "dark" } else { "light" }),
        image,
        TextureOptions::LINEAR,
    );
    ctx.data_mut(|d| d.insert_temp(id, handle.clone()));
    handle
}

/// A palette PNG as an image.
pub(crate) fn decode(bytes: &[u8]) -> egui::ColorImage {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder.read_info().expect("the atlas is a PNG");
    let mut pixels = vec![0; reader.output_buffer_size().expect("the atlas has a size")];
    let info = reader.next_frame(&mut pixels).expect("the atlas decodes");
    assert_eq!(
        info.color_type,
        png::ColorType::Rgb,
        "the atlas is RGB once expanded"
    );
    egui::ColorImage::from_rgb(
        [info.width as usize, info.height as usize],
        &pixels[..info.buffer_size()],
    )
}

/// The rectangle of frame `index` in the atlas, as texture coordinates.
fn uv(index: usize, rows: usize) -> Rect {
    let (column, row) = (index % COLUMNS, index / COLUMNS);
    Rect::from_min_max(
        pos2(column as f32 / COLUMNS as f32, row as f32 / rows as f32),
        pos2(
            (column + 1) as f32 / COLUMNS as f32,
            (row + 1) as f32 / rows as f32,
        ),
    )
}

/// How long the job `which` has been running, seconds, starting its clock the first frame it is asked for; the clock
/// is forgotten by [`finished`]. Don't key `which` on the job's inputs: a restart must be the same job.
fn running(ctx: &egui::Context, which: &str) -> f64 {
    let id = Id::new(("loading started", which));
    let now = ctx.input(|i| i.time);
    let started = ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(id, || now));
    now - started
}

/// The job `which` is not running: its clock starts afresh the next time.
pub fn finished(ctx: &egui::Context, which: &str) {
    ctx.data_mut(|d| d.remove::<f64>(Id::new(("loading started", which))));
}

/// Whether the indicator of the job `which` was drawn on the last frame.
#[cfg(test)]
pub(crate) fn shown(ctx: &egui::Context, which: &str) -> bool {
    let layer = egui::LayerId::new(Order::Foreground, Id::new(("loading", which)));
    ctx.memory(|m| m.areas().visible_last_frame(&layer))
}

/// Draws the indicator of the job `which` over `over`, centred: the mark, the bar below it where `fraction` is known,
/// and the label and the value. Nothing until the job has run [`DELAY`]. Keeps the frames coming while it shows.
pub fn show(ctx: &egui::Context, over: Rect, which: &str, label: &str, fraction: Option<f64>) {
    if running(ctx, which) < DELAY {
        // Frames keep coming so the delay runs out. Don't ask for one at the delay's end instead: egui takes that
        // over an immediate request the app made, and the app's own frames for the job go late.
        crate::pace::next_frame(ctx);
        return;
    }
    let dark = ctx.global_style().visuals.dark_mode;
    let theme = theme(dark);
    let [pr, pg, pb] = theme.plate;
    let [ir, ig, ib] = theme.ink;
    let plate = Color32::from_rgb(pr, pg, pb);
    let ink = Color32::from_rgb(ir, ig, ib);
    let rows = FRAMES.div_ceil(COLUMNS);
    let texture = atlas(ctx, dark);
    let text_height = 12.0;
    let size = vec2(
        MARK.max(BAR) + 2.0 * PAD,
        MARK + 2.0 * PAD + BAR_HEIGHT + 6.0 + text_height,
    );
    egui::Area::new(Id::new(("loading", which)))
        .order(Order::Foreground)
        .interactable(false)
        .fixed_pos(over.center() - size / 2.0)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let painter = ui.painter();
            painter.rect_filled(rect, 0.0, plate);
            painter.rect_stroke(
                rect,
                0.0,
                Stroke::new(1.0, ink.gamma_multiply(0.18)),
                StrokeKind::Inside,
            );
            let mark = Rect::from_min_size(
                rect.min + vec2((size.x - MARK) / 2.0, PAD),
                vec2(MARK, MARK),
            );
            let (frame, next, mix) = frame_at(ctx.input(|i| i.time));
            painter.image(texture.id(), mark, uv(frame, rows), Color32::WHITE);
            painter.image(
                texture.id(),
                mark,
                uv(next, rows),
                Color32::from_white_alpha((mix * 255.0).round() as u8),
            );
            let bar_at = pos2(rect.min.x + (size.x - BAR) / 2.0, mark.max.y + 6.0);
            if let Some(fraction) = fraction {
                let (track, fill) = bar_rects(bar_at, BAR, fraction);
                painter.rect_filled(track, 0.0, ink.gamma_multiply(0.18));
                painter.rect_filled(fill, 0.0, ink);
                let font = FontId::monospace(9.0);
                painter.text(
                    pos2(track.min.x, track.max.y + 4.0),
                    Align2::LEFT_TOP,
                    label,
                    font.clone(),
                    ink.gamma_multiply(0.7),
                );
                painter.text(
                    pos2(track.max.x, track.max.y + 4.0),
                    Align2::RIGHT_TOP,
                    format!("{:.0} %", fraction.clamp(0.0, 1.0) * 100.0),
                    font,
                    ink.gamma_multiply(0.7),
                );
            } else {
                painter.text(
                    pos2(bar_at.x, bar_at.y + 4.0),
                    Align2::LEFT_TOP,
                    label,
                    FontId::monospace(9.0),
                    ink.gamma_multiply(0.7),
                );
            }
        });
    crate::pace::next_frame(ctx);
}
