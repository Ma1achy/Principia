//! The quick render: the draft chart's view at a small size and a short horizon, a uniform job on the engine's CPU
//! path (`engine::chart_preview::quick_render`) off the UI thread. A cell the chart forbids is blank, the view's
//! background, as in every view.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, Color32, ColorImage, TextureHandle, TextureOptions, Vec2};
use engine::chart_preview::{self, Draft};
use engine::first_slice::Outcome;

/// The long side of the render, in cells.
pub const SIDE: usize = 64;
/// The long side actually marched: the unoptimised test build marches a cell in ~0.2 s, so tests render a coarser
/// grid through the same code.
const MARCHED_SIDE: usize = if cfg!(test) { 6 } else { SIDE };
/// The horizon the render marches to.
pub const HORIZON: f64 = 20.0;

/// The label under the render.
pub fn label() -> String {
    format!("quick render {SIDE} × {SIDE} · t {HORIZON}")
}

/// The label under a 1D chart's strip and line.
pub fn strip_label() -> String {
    format!("strip {SIDE} · t {HORIZON} · line {}", super::strip::FIELD)
}

/// The grid of a 1D chart's strip, [`MARCHED_SIDE`] samples along its swept axis; `None` for a 2D chart.
pub fn strip_size(chart: &chart_preview::Built) -> Option<[usize; 2]> {
    chart.strip_size(MARCHED_SIDE)
}

/// The render's size at the view's aspect: the long side [`MARCHED_SIDE`], the short side the same ratio.
pub fn size(viewport: Vec2) -> [usize; 2] {
    if !(viewport.x > 0.0 && viewport.y > 0.0) {
        return [MARCHED_SIDE, MARCHED_SIDE];
    }
    let short =
        |long: f32, other: f32| ((MARCHED_SIDE as f32 * other / long).round() as usize).max(1);
    if viewport.x >= viewport.y {
        [MARCHED_SIDE, short(viewport.x, viewport.y)]
    } else {
        [short(viewport.y, viewport.x), MARCHED_SIDE]
    }
}

/// The colour of a cell by how its march ended: the outcome class and its detail pick from a fixed palette.
pub fn colour(cell: &Option<Outcome>) -> Color32 {
    const PALETTE: [[u8; 3]; 8] = [
        [64, 128, 200],
        [220, 90, 70],
        [230, 190, 60],
        [90, 190, 120],
        [170, 100, 200],
        [80, 200, 210],
        [240, 140, 180],
        [150, 150, 150],
    ];
    match cell {
        None => Color32::TRANSPARENT,
        Some(o) => {
            let [r, g, b] = PALETTE[(o.state as usize * 3 + o.detail as usize) % PALETTE.len()];
            Color32::from_rgb(r, g, b)
        }
    }
}

/// The cells as an image, `y` up in the cells and down in the image.
pub fn image(cells: &[Option<Outcome>], size: [usize; 2]) -> ColorImage {
    let mut pixels = vec![Color32::TRANSPARENT; size[0] * size[1]];
    for (i, cell) in cells.iter().enumerate() {
        let (x, y) = (i % size[0], i / size[0]);
        pixels[(size[1] - 1 - y) * size[0] + x] = colour(cell);
    }
    ColorImage {
        size,
        source_size: Vec2::new(size[0] as f32, size[1] as f32),
        pixels,
    }
}

type Slot = Arc<Mutex<Option<Result<Vec<Option<Outcome>>, String>>>>;

/// The job: the chart it renders, the thread's slot, and the texture it made.
#[derive(Default)]
pub struct Job {
    key: Option<(Draft, bool, [usize; 2])>,
    slot: Slot,
    /// Set to stop the thread of a render nobody waits for.
    stop: Arc<AtomicBool>,
    texture: Option<TextureHandle>,
    /// The finished render's cells.
    cells: Option<Vec<Option<Outcome>>>,
    /// Why the render is blank, where the chart is refused or the march is.
    pub refused: Option<String>,
}

impl std::fmt::Debug for Job {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Job")
            .field("refused", &self.refused)
            .field("rendered", &self.texture.is_some())
            .finish_non_exhaustive()
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Job {
    /// Whether the render asked for differs from the last: compared by bits, since a NaN draft is never `==` to itself
    /// and would restart the thread every frame.
    pub fn changed(&self, draft: &Draft, around: bool, size: [usize; 2]) -> bool {
        !self
            .key
            .as_ref()
            .is_some_and(|(d, a, s)| d.same(draft) && *a == around && *s == size)
    }

    /// Starts the render of `draft` at `size` where it differs from the last, and takes a finished one.
    pub fn update(&mut self, ctx: &egui::Context, draft: &Draft, around: bool, size: [usize; 2]) {
        if self.changed(draft, around, size) {
            self.key = Some((draft.clone(), around, size));
            self.stop.store(true, Ordering::Relaxed);
            self.stop = Arc::new(AtomicBool::new(false));
            self.slot = Slot::default();
            self.texture = None;
            self.cells = None;
            self.refused = None;
            let (slot, draft, ctx) = (self.slot.clone(), draft.clone(), ctx.clone());
            let stop = self.stop.clone();
            spawn(move || {
                let keep_going = || !stop.load(Ordering::Relaxed);
                let result = chart_preview::build(&draft, around).and_then(|chart| {
                    chart_preview::quick_render(&chart, size, HORIZON, &keep_going)
                });
                if keep_going() {
                    *slot.lock().expect("the render's slot") = Some(result);
                    crate::pace::next_frame(&ctx);
                }
            });
        }
        let done = self.slot.lock().expect("the render's slot").take();
        match done {
            Some(Ok(cells)) => {
                self.texture = Some(ctx.load_texture(
                    "chart_builder_quick_render",
                    image(&cells, size),
                    TextureOptions::NEAREST,
                ));
                self.cells = Some(cells);
            }
            Some(Err(why)) => self.refused = Some(why),
            None => {}
        }
    }

    /// The finished render.
    pub fn texture(&self) -> Option<&TextureHandle> {
        self.texture.as_ref()
    }

    /// Whether a render was asked for and has neither finished nor been refused.
    pub fn pending(&self) -> bool {
        self.key.is_some() && self.cells.is_none() && self.refused.is_none()
    }

    /// The finished render's cells, row by row from the bottom.
    pub fn cells(&self) -> Option<&[Option<Outcome>]> {
        self.cells.as_deref()
    }
}

/// Runs `job` on its own thread; the web build has none and renders nothing.
#[cfg(not(target_arch = "wasm32"))]
fn spawn(job: impl FnOnce() + Send + 'static) {
    std::thread::spawn(job);
}

#[cfg(target_arch = "wasm32")]
fn spawn(_job: impl FnOnce() + Send + 'static) {}
