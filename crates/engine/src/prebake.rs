//! The prebake: a slice computed uniformly, the path a result comes from (philosophy § "The prebake").
//!
//! `2^depth × 2^depth` equal quads cover the sim key's own window, `n × n` samples each. Every quad is marched to one
//! time by the caller's backend, and the quads are stitched into one field, row by row from the bottom left.
//!
//! **Nothing here refines or budgets.** A [`Prebake`] holds no camera, frame budget or refinement policy, and reads
//! nothing of one quad's result before asking for the next. Don't skip or coarsen a quad that looks uniform: a fraction
//! counted over quadtree leaves is weighted by where the tree stopped, not by area.
//!
//! **The march** is the backend's own: the CPU's lanes (`crate::field::Cpu`), or the GPU's survey
//! (`crate::quadtree::gpu::SurveyField`), which dispatches in chunks that end at landings, so a long horizon trips no
//! watchdog. One quad's slots are on the device at a time, so the grid's size is bounded by host memory alone.
//!
//! **Domain** (pitfalls §10): one chart, its window and sim key held fixed.

use crate::contract::sim_config::SimConfig;
use crate::field::{Cancel, Field, FieldBackend, FieldError, Outcome, Record, Stored};
use crate::quadtree::{playhead_landing, within, Quad, QuadAddress};
use crate::uniform_echo::Echo;

/// A uniform grid over a sim key's window, at one time ([the module](self)).
#[derive(Clone, Debug, PartialEq)]
pub struct Prebake {
    sim: SimConfig,
    depth: u32,
    n: usize,
    width: usize,
    landing: Option<u32>,
    copy: u32,
}

impl Prebake {
    /// `sim`'s window in `2^depth × 2^depth` quads of `n × n` samples, marched to `sim`'s horizon. Refused where `n` is
    /// 0 or the grid's samples pass `usize`.
    pub fn new(sim: &SimConfig, depth: u32, n: usize) -> Result<Self, FieldError> {
        let width = i32::try_from(depth)
            .ok()
            .filter(|&d| n > 0 && d <= QuadAddress::deepest())
            .and_then(|_| 1usize.checked_shl(depth))
            .and_then(|side| side.checked_mul(n))
            .filter(|w| w.checked_mul(*w).is_some())
            .ok_or_else(|| {
                FieldError::Shape(format!(
                    "a prebake of 2^{depth} quads a side, {n} samples each"
                ))
            })?;
        Ok(Self {
            sim: sim.keyed(),
            depth,
            n,
            width,
            landing: None,
            copy: 0,
        })
    }

    /// The same grid at the latest landing at or before `t`, `sim`'s horizon at `t = T`. Refused past the horizon: the
    /// march stops there, and its records are not those of `t`.
    pub fn at_time(mut self, t: f64) -> Result<Self, FieldError> {
        if !(0.0..=self.sim.horizon.t).contains(&t) {
            return Err(FieldError::Shape(format!(
                "a prebake at t = {t} under the horizon {}",
                self.sim.horizon.t
            )));
        }
        self.landing = playhead_landing(&self.sim, t);
        Ok(self)
    }

    /// The same grid with every sample moved by copy `copy`'s offset (`crate::field::ensemble::offset`), under one
    /// sample spacing: another uniform survey of the same region, copy 0 the centres.
    pub fn at_copy(mut self, copy: u32) -> Self {
        self.copy = copy;
        self
    }

    /// The samples across, and up.
    pub fn width(&self) -> usize {
        self.width
    }

    /// Every quad, row by row from the bottom left.
    pub fn quads(&self) -> impl Iterator<Item = Quad> + '_ {
        let side = 1i32 << self.depth;
        (0..side).flat_map(move |j| {
            (0..side).map(move |i| Quad {
                address: QuadAddress {
                    level: self.depth as i32,
                    i,
                    j,
                },
                n: self.n,
            })
        })
    }

    /// The sim key `quad` is marched under: the prebake's, its window narrowed to the quad.
    pub fn sim_of(&self, quad: &Quad) -> SimConfig {
        // Don't call `Quad::sim`: on most charts it reads the quad on the unit square, whatever the key's window.
        let mut sim = self.sim.clone();
        sim.chart.window = within(&self.sim.chart.window, &quad.address.window());
        sim
    }

    /// Every quad marched by `backend` and stitched; `None` where `cancel` was set first. With `n` a power of two and
    /// the window [`Window::SQUARE`](crate::contract::sim_config::Window::SQUARE), whose quads' windows are exact, copy
    /// 0 is `backend`'s own field of the whole grid bit for bit. On another window a sample's chart point can round an
    /// f64 ulp apart.
    pub fn run(
        &self,
        backend: &dyn FieldBackend,
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        let samples = self.width * self.width;
        cancel.expect(samples as u64);
        let mut outcomes = vec![Outcome::default(); samples];
        let mut records = vec![Record::default(); samples];
        let mut read = None;
        let mut echoes = Vec::new();
        for quad in self.quads() {
            let part = backend.stored_at(
                &self.sim_of(&quad),
                quad.size(),
                self.copy,
                self.landing,
                cancel,
            )?;
            let Some(part) = part else { return Ok(None) };
            let held = quad.n * quad.n;
            if part.field.size != quad.size()
                || part.field.outcomes.len() != held
                || part.records.len() != held
                || read.is_some_and(|r| r != part.read)
            {
                return Err(FieldError::Shape(format!(
                    "the quad {} came back as another grid",
                    quad.address
                )));
            }
            read = Some(part.read);
            echoes.extend(part.echo);
            let corner = (quad.address.j as usize * self.width + quad.address.i as usize) * quad.n;
            for row in 0..quad.n {
                let (to, from) = (corner + row * self.width, row * quad.n);
                outcomes[to..to + quad.n]
                    .copy_from_slice(&part.field.outcomes[from..from + quad.n]);
                records[to..to + quad.n].copy_from_slice(&part.records[from..from + quad.n]);
            }
        }
        cancel.finished(samples as u64);
        Ok(read.map(|read| Stored {
            field: Field {
                size: [self.width; 2],
                outcomes,
            },
            records,
            read,
            steps: None,
            echo: Echo::over(&echoes),
        }))
    }
}
