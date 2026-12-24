//! The Measure tool: a square dragged on the figure, the box-counting dimension of the outcome boundaries inside it
//! (`engine::measure`), computed on the real engine a share of each frame and shown in the Measure window
//! ([`crate::windows::measure`]) with its fit and its uncertainty; and the share of the region each outcome takes, over a
//! uniform grid of it (`engine::dispatch::measure`). Don't take the shares from the count's samples or the figure's
//! quads: both are denser at the boundaries.
//!
//! **Where the grid runs.** On the figure's own backend, on a thread of the grid's: at once on the GPU, and on the CPU
//! once the count is done. In the browser it is then marched in the count's share of the frame. Don't start the CPU's
//! beside the count: they share the worker pool, and a batch the frame waits for would wait behind a whole quad. A grid
//! given up is kept until its thread ends, since dropping it before would hold the frame, and the next is begun only
//! then: its last round may still be on the device, and a measurement is one round beside the view's at most.
//!
//! **Where the count runs.** The same stepped count in both builds: each frame spends up to [`FRAME_BUDGET`] on batches of
//! simulations, the batch sized from how long the last one took. Natively a batch is marched on the engine's worker
//! pool; the browser has no worker threads, so there it is one simulation at a time and the batch stays small. Don't
//! give the count a thread of its own: the page cannot, and one code path is the one the browser's check covers.
//!
//! **The region** is limited to the quad the figure draws (the plane's unit square): outside it the chart has no
//! picture and the decode refuses. It is dragged as a square on the screen and shown clipped, as the engine measures
//! it. While the tool is armed (the window is open) the figure's pan and zoom are off, and any other edit of the sim
//! key drops the region: its boundaries belong to the key it was measured under.

use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{self, Color32, CursorIcon, Id, Pos2, Rect, Sense, Stroke, Vec2};
use engine::contract::sim_config::SimConfig;
use engine::dispatch::measure::{Cut, Uniform};
use engine::field::FieldBackend;
use engine::measure::{fit, BoxCounter, Fit, Point, Region, Settings};
use engine::quadtree::device::Device;
use engine::render::colour::outcome;

use crate::clock::time::Instant;
use crate::explore::manifold_view::navigate::figure_coords;
use crate::side::{EngineSide, RegionKey};

/// What a frame spends on the count, of the 16.7 ms a 60 Hz page has: the rest is the page's own.
pub const FRAME_BUDGET: Duration = Duration::from_millis(10);
/// A region dragged smaller than this, in points on a side, is a click, not a region.
pub const MIN_SIDE: f32 = 8.0;
/// The most boundary marks drawn on the figure: a finer boundary is thinned to this many.
pub const MAX_MARKS: usize = 4000;

/// The boundary's mark and the region's outline.
const MARK: Color32 = Color32::from_rgb(255, 70, 70);
const OUTLINE: Color32 = Color32::from_rgb(255, 200, 40);

/// What marches the grid, and the device it computes on.
pub type Backend = (Arc<dyn FieldBackend>, Device);

/// A region placed on the figure and the sim key it was measured under.
struct Placed {
    key: RegionKey,
    /// The figure's sim key when it was placed: any edit that changes it drops the region.
    sim: SimConfig,
}

/// The count in hand, and what the figure marks of it once finished.
struct Job {
    region: Region,
    counter: BoxCounter,
    /// Simulations to march in one batch: sized so a batch takes a fraction of the frame budget.
    batch: usize,
    /// The boundary cells of the finest level, as points of the region's unit square, thinned.
    marks: Vec<[f32; 2]>,
}

/// What the window shows of the uniform grid.
pub struct Shares<'a> {
    /// The samples a side.
    pub side: usize,
    /// What computes it.
    pub device: Device,
    /// The quads done and to do.
    pub quads: (usize, usize),
    /// The samples counted in each outcome class, in the palette's order, once every sample is in. A sample that is not a
    /// system is in none.
    pub counts: Option<[usize; outcome::K]>,
    /// Why there are none.
    pub failure: Option<&'a str>,
}

/// What the window shows of the tool.
pub struct Reading<'a> {
    /// The region in the plane's coordinates, `[u₀, v₀, u₁, v₁]`, once one is placed.
    pub plane: Option<[f64; 4]>,
    /// The level being sampled and the levels there are, while the count runs.
    pub running: Option<(u32, u32)>,
    /// The count at each level reached so far.
    pub points: &'a [Point],
    /// The fit over the levels reached: the interim one while the count runs.
    pub fit: Option<Fit>,
    /// The simulations marched.
    pub samples: u64,
    /// The cells across at level 0 and at the finest level.
    pub cells: [u64; 2],
    /// Why the count stopped, where it did.
    pub failure: Option<&'a str>,
    /// The uniform grid, once a region is placed.
    pub shares: Option<Shares<'a>>,
}

/// The tool's state.
pub struct Tool {
    /// The levels below level 0 the count refines to.
    pub levels: u32,
    /// How the uniform grid is cut.
    pub cut: Cut,
    /// What marches the next grid; `None` marches it here.
    pub backend: Option<Backend>,
    drag: Option<[Pos2; 2]>,
    placed: Option<Placed>,
    job: Option<Job>,
    failure: Option<String>,
    /// The region the grid is of and its cut; `grid` is `None` until it is begun.
    grid_of: Option<(RegionKey, Cut)>,
    grid: Option<Uniform>,
    /// The finished grid's samples by class.
    counts: Option<[usize; outcome::K]>,
    /// The grids given up whose thread has not ended.
    ending: Vec<Uniform>,
}

impl Default for Tool {
    fn default() -> Self {
        Self {
            levels: 4,
            cut: Cut::default(),
            backend: None,
            drag: None,
            placed: None,
            job: None,
            failure: None,
            grid_of: None,
            grid: None,
            counts: None,
            ending: Vec::new(),
        }
    }
}

/// The square of the drag from `from` to `to`, on the larger of its two sides.
fn square(from: Pos2, to: Pos2) -> Rect {
    let d = to - from;
    let side = d.x.abs().max(d.y.abs());
    let corner = from + Vec2::new(side.copysign(d.x), side.copysign(d.y));
    Rect::from_two_pos(from, corner)
}

/// The screen rect of the view rectangle `view = [s₀, t₀, s₁, t₁]` in the field rect `field`.
fn on_screen(view: [f64; 4], field: Rect) -> Rect {
    let at = |s: f64, t: f64| {
        Pos2::new(
            field.min.x + s as f32 * field.width(),
            field.max.y - t as f32 * field.height(),
        )
    };
    Rect::from_two_pos(at(view[0], view[1]), at(view[2], view[3]))
}

impl Tool {
    /// Drops the region and the count.
    pub fn clear(&mut self) {
        self.drag = None;
        self.placed = None;
        self.job = None;
        self.failure = None;
        self.give_up_grid();
    }

    /// Cancels the grid, and keeps it until its thread ends.
    fn give_up_grid(&mut self) {
        self.counts = None;
        self.grid_of = None;
        if let Some(grid) = self.grid.take() {
            grid.cancel();
            self.ending.push(grid);
        }
        self.ending.retain(|g| !g.ended());
    }

    /// Whether a region is placed.
    pub fn has_region(&self) -> bool {
        self.placed.is_some()
    }

    /// Whether the count or the grid is still running.
    pub fn running(&self) -> bool {
        let failed = self.grid.as_ref().is_some_and(|g| g.failure().is_some());
        self.counting() || (self.grid_of.is_some() && self.counts.is_none() && !failed)
    }

    fn counting(&self) -> bool {
        self.job
            .as_ref()
            .is_some_and(|j| j.counter.finished().is_none())
    }

    /// Drops the region where the figure's sim key `sim` is no longer the one it was placed under.
    pub fn follow(&mut self, sim: &SimConfig) {
        if self
            .placed
            .as_ref()
            .is_some_and(|p| p.sim.keyed() != sim.keyed())
        {
            self.clear();
        }
    }

    /// Counts again in the region as it stands, at the levels now set.
    pub fn again(&mut self) {
        if let Some(placed) = &self.placed {
            let key = placed.key.clone();
            self.start(key);
        }
    }

    fn start(&mut self, key: RegionKey) {
        let settings = Settings {
            levels: self.levels,
            ..Settings::default()
        };
        let counter = BoxCounter::new(settings);
        self.failure = None;
        // The levels are the count's alone: a grid of the same region by the same device stands. Don't let the CPU's
        // stand unfinished: the count would run beside it.
        let of = (key.clone(), self.cut);
        let stands = self.grid_of.as_ref() == Some(&of)
            && self
                .grid
                .as_ref()
                .is_none_or(|g| g.failure().is_none() && *g.device() == self.next_device())
            && (self.counts.is_some() || self.next_device() != Device::Cpu);
        if !stands {
            self.give_up_grid();
            self.grid_of = Some(of);
        }
        self.job = Some(Job {
            region: Region::new(&key.sim, key.plane, counter.settings().base, key.parallel),
            counter,
            batch: 1,
            marks: Vec::new(),
        });
        if let Some(placed) = &mut self.placed {
            placed.key = key;
        }
    }

    /// The figure's gesture while the tool is armed: a drag places a square region, which is counted at once. The
    /// figure's own pan and zoom are not read.
    pub fn gesture<S: EngineSide>(
        &mut self,
        ui: &mut egui::Ui,
        canvas: Rect,
        field: Rect,
        side: &S,
        sim: &SimConfig,
    ) {
        let response = ui.interact(canvas, Id::new("measure region"), Sense::drag());
        if response.hovered() || self.drag.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        }
        if response.drag_started_by(egui::PointerButton::Primary) {
            if let Some(p) = response.interact_pointer_pos() {
                self.drag = Some([p, p]);
            }
        }
        if let (Some(ends), Some(p)) = (&mut self.drag, response.interact_pointer_pos()) {
            ends[1] = p;
        }
        if response.drag_stopped() {
            let Some([from, to]) = self.drag.take() else {
                return;
            };
            let rect = square(from, to);
            if rect.width() < MIN_SIDE {
                return;
            }
            let (s0, t0) = figure_coords(field, rect.left_bottom());
            let (s1, t1) = figure_coords(field, rect.right_top());
            if let Some(key) = side.measure_region([s0, t0, s1, t1]) {
                self.placed = Some(Placed {
                    key: key.clone(),
                    sim: sim.clone(),
                });
                self.start(key);
            }
        }
    }

    /// Spends up to [`FRAME_BUDGET`] on the count, or the grid where it is marched here, and takes what the grid's thread
    /// has done. Whether there is more to do.
    pub fn run(&mut self) -> bool {
        self.ending.retain(|g| !g.ended());
        // A grid of the CPU's given up holds the pool until its samples in hand are done.
        let pool_held = self.ending.iter().any(|g| *g.device() == Device::Cpu);
        let counting = if pool_held {
            self.counting()
        } else {
            self.count()
        };
        let sampling = self.sample(counting);
        counting || sampling
    }

    /// What the next grid is computed on.
    fn next_device(&self) -> Device {
        self.backend
            .as_ref()
            .map_or(Device::Cpu, |(_, device)| device.clone())
    }

    fn sample(&mut self, counting: bool) -> bool {
        let began = Instant::now();
        let Some((key, cut)) = &self.grid_of else {
            return false;
        };
        if self.counts.is_some() {
            return false;
        }
        let shared = counting && self.next_device() == Device::Cpu;
        if self.grid.is_none() && (shared || !self.ending.is_empty()) {
            return true;
        }
        let grid = self.grid.get_or_insert_with(|| match self.backend.clone() {
            Some((backend, device)) => {
                Uniform::threaded(&key.sim, key.plane, *cut, backend, device)
            }
            None => Uniform::stepped(&key.sim, key.plane, *cut),
        });
        while grid.poll(1) {
            if !grid.marches_here() || began.elapsed() >= FRAME_BUDGET {
                return true;
            }
        }
        self.counts = grid.finished().map(|all| all.field.classes());
        false
    }

    fn count(&mut self) -> bool {
        let began = Instant::now();
        let Some(job) = &mut self.job else {
            return false;
        };
        while job.counter.finished().is_none() {
            let before = Instant::now();
            let batch = job.batch;
            if let Err(why) = job.counter.step(&mut job.region, batch) {
                self.failure = Some(why.to_string());
                self.job = None;
                return false;
            }
            // A batch should take a fraction of the budget: doubled where it was quick, halved where it was slow.
            let took = before.elapsed();
            if took < FRAME_BUDGET / 4 {
                job.batch = job.batch.saturating_mul(2).min(1 << 16);
            } else if took > FRAME_BUDGET / 2 {
                job.batch = (job.batch / 2).max(1);
            }
            if began.elapsed() >= FRAME_BUDGET {
                break;
            }
        }
        if job.counter.finished().is_some() && job.marks.is_empty() {
            let points = job.counter.boundary_points();
            let stride = points.len().div_ceil(MAX_MARKS).max(1);
            job.marks = points
                .into_iter()
                .step_by(stride)
                .map(|[x, y]| [x as f32, y as f32])
                .collect();
        }
        job.counter.finished().is_none()
    }

    /// What the window shows.
    pub fn reading(&self) -> Reading<'_> {
        let settings = Settings {
            levels: self.levels,
            ..Settings::default()
        }
        .clamped();
        let base = u64::from(settings.base);
        let cells = [base, base << settings.levels];
        let shares = self.grid_of.as_ref().map(|(_, cut)| {
            let grid = self.grid.as_ref();
            Shares {
                side: cut.side(),
                device: grid.map_or_else(|| self.next_device(), |g| g.device().clone()),
                quads: grid.map_or((0, cut.across * cut.across), Uniform::progress),
                counts: self.counts,
                failure: grid.and_then(Uniform::failure),
            }
        });
        let Some(job) = &self.job else {
            return Reading {
                plane: self.placed.as_ref().map(|p| p.key.plane),
                running: None,
                points: &[],
                fit: None,
                samples: 0,
                cells,
                failure: self.failure.as_deref(),
                shares,
            };
        };
        let done = job.counter.finished();
        let points = done.map_or(job.counter.points(), |m| m.points.as_slice());
        Reading {
            plane: self.placed.as_ref().map(|p| p.key.plane),
            running: done
                .is_none()
                .then(|| (job.counter.level(), job.counter.settings().levels)),
            points,
            fit: done.map_or_else(|| fit(points), |m| m.fit),
            samples: job.counter.samples(),
            cells: [base, base << job.counter.settings().levels],
            failure: self.failure.as_deref(),
            shares,
        }
    }

    /// Draws the region and, once counted, the boundary on the figure, over `field`.
    pub fn paint(&self, painter: &egui::Painter, field: Rect) {
        if let Some([from, to]) = self.drag {
            painter.rect_stroke(
                square(from, to),
                0.0,
                Stroke::new(1.0, OUTLINE),
                egui::StrokeKind::Middle,
            );
        }
        let Some(placed) = &self.placed else {
            return;
        };
        let rect = on_screen(placed.key.view, field);
        painter.rect_stroke(
            rect,
            0.0,
            Stroke::new(1.5, OUTLINE),
            egui::StrokeKind::Middle,
        );
        if let Some(job) = &self.job {
            for [x, y] in &job.marks {
                let at = Pos2::new(
                    rect.min.x + x * rect.width(),
                    rect.max.y - y * rect.height(),
                );
                painter.circle_filled(at, 1.0, MARK);
            }
        }
        let [u0, v0, u1, v1] = placed.key.plane;
        painter.text(
            rect.left_bottom() + Vec2::new(0.0, 4.0),
            egui::Align2::LEFT_TOP,
            format!("{:.3} × {:.3}", u1 - u0, v1 - v0),
            egui::FontId::monospace(11.0),
            OUTLINE,
        );
    }
}

#[cfg(test)]
mod tests;
