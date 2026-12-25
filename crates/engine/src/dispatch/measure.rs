//! The measurement path: a region of the slice on one uniform grid, every sample kept.
//!
//! What the adaptive quadtree holds is denser where the picture is busier, so a count over it says nothing of the
//! plane. A statistic is taken here instead: [`Uniform`] cuts the region into equal quads at one level, marches each to
//! the horizon at its texels' centres through the same [`FieldBackend`] the figure's quads come from, the CPU's or the
//! GPU's, and puts each back by its position in the grid. [`Uniform::finished`] is then one [`Stored`] of the whole
//! region, an outcome and a record a sample.
//!
//! Nothing comes from the quad cache or goes into it: a cached quad may stand at a landing, hold half its texels one
//! behind, or be an ancestor standing in. One backend computes the whole grid, named by [`Uniform::device`]: a sample
//! near a basin's edge can end differently on the two, so a statistic says which it is of.
//!
//! The quads march one after another, on a thread of the grid's own where there are threads and a share a poll where
//! there are none, so on the GPU the view's jobs have at most one more round beside them. [`Uniform::poll`] and
//! [`Uniform::cancel`] never wait; dropping one joins its thread, so a frame keeps a cancelled one until
//! [`Uniform::ended`].
// The plan is unclear here; chose a path of its own over a flag on the quad request, because every quad's samples are
// read back whole and what sets a measurement apart is the grid.

use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;
use std::thread::JoinHandle;

use ledger::constants::{MEASURE_GRID_SIDE, MEASURE_QUAD_SIDE};

use crate::contract::sim_config::{SimConfig, Window};
use crate::field::{Cancel, CpuKept, Field, FieldBackend, FieldError, Kept, Stored};
use crate::field_service::{guarded, JobError};
use crate::quadtree::device::Device;
use crate::quadtree::shown_key;
use crate::uniform_echo::Echo;

/// How a grid is cut: `across` quads a side of `n` texels a side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cut {
    /// The quads across, and up.
    pub across: usize,
    /// The texels across a quad, and up.
    pub n: usize,
}

impl Default for Cut {
    /// The register's grid in the register's quads.
    fn default() -> Self {
        let n = MEASURE_QUAD_SIDE.number() as usize;
        Self {
            across: MEASURE_GRID_SIDE.number() as usize / n,
            n,
        }
    }
}

impl Cut {
    /// The samples across the grid, and up.
    pub fn side(self) -> usize {
        self.across * self.n
    }

    /// The window of quad `q` of `region`, row by row from the bottom left.
    fn window(self, region: Window, q: usize) -> Window {
        let across = self.across as f64;
        let cell = [q % self.across, q / self.across];
        Window {
            centre: [0, 1].map(|k| {
                region.centre[k] + region.half[k] * ((2 * cell[k] + 1) as f64 / across - 1.0)
            }),
            half: region.half.map(|h| h / across),
        }
    }
}

type Quad = Result<Stored, JobError>;

/// What marches the quads.
enum Run {
    /// A thread of the grid's own, telling each quad as it is done, in order.
    Thread(Receiver<Quad>),
    /// The calling thread: the march of the quad in hand, on the CPU, dropped with its quad. Don't march it through a quad
    /// source: that keeps every quad's march for a next landing, and the grid has none.
    Stepped(Option<Box<CpuKept>>),
}

/// A region on its uniform grid ([the module](self)).
pub struct Uniform {
    anchor: SimConfig,
    region: Window,
    cut: Cut,
    device: Device,
    cancel: Cancel,
    run: Run,
    thread: Option<JoinHandle<()>>,
    /// The quads done, by position.
    quads: Vec<Stored>,
    finished: Option<Stored>,
    failure: Option<String>,
}

impl Uniform {
    /// The region `rect = [u₀, v₀, u₁, v₁]` of `anchor`'s plane, in the coordinates of a quad's rectangle, cut as `cut`,
    /// marched on a thread through `backend`, which computes on `device`.
    pub fn threaded(
        anchor: &SimConfig,
        rect: [f64; 4],
        cut: Cut,
        backend: Arc<dyn FieldBackend>,
        device: Device,
    ) -> Self {
        let (tell, told) = channel();
        let mut grid = Self::new(anchor, rect, cut, device, Run::Thread(told));
        let sims: Vec<_> = (0..cut.across * cut.across).map(|q| grid.sim(q)).collect();
        let cancel = grid.cancel.clone();
        let marched = std::thread::Builder::new()
            .name("principia-measure".into())
            .spawn(move || {
                for sim in sims {
                    let quad = guarded(|| backend.stored_until(&sim, [cut.n; 2], &cancel));
                    let quad = match quad {
                        Ok(Ok(Some(stored))) => Ok(stored),
                        // Cancelled: nothing more is asked for.
                        Ok(Ok(None)) => return,
                        Ok(Err(why)) => Err(JobError::Refused(why)),
                        Err(lost) => Err(lost),
                    };
                    // A backend that cannot stop partway hands over the quad in hand after a cancel.
                    let last = quad.is_err() || cancel.is_set();
                    if tell.send(quad).is_err() || last {
                        return;
                    }
                }
            });
        match marched {
            Ok(thread) => grid.thread = Some(thread),
            Err(why) => grid.failure = Some(why.to_string()),
        }
        grid
    }

    /// The region marched on the CPU by [`Uniform::poll`] itself, where there are no threads.
    pub fn stepped(anchor: &SimConfig, rect: [f64; 4], cut: Cut) -> Self {
        Self::new(anchor, rect, cut, Device::Cpu, Run::Stepped(None))
    }

    fn new(anchor: &SimConfig, rect: [f64; 4], cut: Cut, device: Device, run: Run) -> Self {
        let region = Window {
            centre: [(rect[0] + rect[2]) / 2.0, (rect[1] + rect[3]) / 2.0],
            half: [(rect[2] - rect[0]) / 2.0, (rect[3] - rect[1]) / 2.0],
        };
        Self {
            anchor: anchor.clone(),
            region,
            cut,
            device,
            cancel: Cancel::new(),
            run,
            thread: None,
            quads: Vec::new(),
            finished: None,
            failure: None,
        }
    }

    /// Quad `q`'s sim key, as the figure's quads are keyed. Don't set the chart's window to the quad's by hand: a chart
    /// that holds a window of its own would be sampled somewhere else than the figure draws.
    fn sim(&self, q: usize) -> SimConfig {
        shown_key(&self.anchor, self.cut.window(self.region, q))
    }

    /// Takes the quads done; a grid with no thread first marches up to `samples` samples. Whether more are to come.
    pub fn poll(&mut self, samples: usize) -> bool {
        if self.finished.is_some() || self.failure.is_some() || self.cancel.is_set() {
            return false;
        }
        while self.failure.is_none() && self.finished.is_none() {
            let next = match &mut self.run {
                Run::Thread(told) => match told.try_recv() {
                    Ok(quad) => Some(quad),
                    Err(TryRecvError::Empty) => None,
                    Err(TryRecvError::Disconnected) => {
                        Some(Err(JobError::Lost("the measurement's thread ended".into())))
                    }
                },
                Run::Stepped(_) => self.step(samples),
            };
            match next {
                None => return true,
                Some(Err(why)) => self.failure = Some(why.to_string()),
                Some(Ok(quad)) => self.place(quad),
            }
            if matches!(self.run, Run::Stepped(_)) {
                break;
            }
        }
        self.finished.is_none() && self.failure.is_none()
    }

    /// Marches up to `samples` samples of the quad in hand: the quad, once whole.
    fn step(&mut self, samples: usize) -> Option<Quad> {
        let sim = self.sim(self.quads.len());
        let Run::Stepped(hand) = &mut self.run else {
            return None;
        };
        let mut march = || -> Result<Option<Stored>, FieldError> {
            let kept = match hand {
                Some(kept) => kept,
                None => hand.insert(Box::new(CpuKept::new(&sim, [self.cut.n; 2], 0)?)),
            };
            // A sample to the horizon is one of work and one for each landing.
            let work = (samples.max(1) as u64).saturating_mul(1 + u64::from(kept.top()));
            let stored = kept.step(None, None, work, &self.cancel)?.stored;
            if stored.is_some() {
                *hand = None;
            }
            Ok(stored)
        };
        march().map_err(JobError::Refused).transpose()
    }

    /// Puts the next quad in its place, and the region together once it is the last.
    fn place(&mut self, quad: Stored) {
        let whole = quad.records.len() == self.cut.n * self.cut.n
            && quad.field.outcomes.len() == quad.records.len();
        if !whole {
            self.failure = Some("a quad came back without every sample".into());
            return;
        }
        self.quads.push(quad);
        let Cut { across, n } = self.cut;
        if self.quads.len() < across * across {
            return;
        }
        let side = self.cut.side();
        let from = |i: usize| {
            let (x, y) = (i % side, i / side);
            (y / n * across + x / n, y % n * n + x % n)
        };
        let all = side * side;
        self.finished = Some(Stored {
            field: Field {
                size: [side; 2],
                outcomes: (0..all)
                    .map(&from)
                    .map(|(q, k)| self.quads[q].field.outcomes[k])
                    .collect(),
            },
            records: (0..all)
                .map(from)
                .map(|(q, k)| self.quads[q].records[k])
                .collect(),
            read: self.quads[0].read,
            // The grid stands at the horizon alone, so no interval is counted.
            steps: None,
            echo: Echo::over(self.quads.iter().filter_map(|q| q.echo.as_ref())),
        });
        self.quads.clear();
    }

    /// Every sample of the region, row by row from the bottom left, once all are in.
    pub fn finished(&self) -> Option<&Stored> {
        self.finished.as_ref()
    }

    /// Why there will be none.
    pub fn failure(&self) -> Option<&str> {
        self.failure.as_deref()
    }

    /// The quads done and to do.
    pub fn progress(&self) -> (usize, usize) {
        let all = self.cut.across * self.cut.across;
        let done = if self.finished.is_some() {
            all
        } else {
            self.quads.len()
        };
        (done, all)
    }

    /// Whether [`Uniform::poll`] marches the samples itself.
    pub fn marches_here(&self) -> bool {
        matches!(self.run, Run::Stepped(_))
    }

    /// What computes the grid.
    pub fn device(&self) -> &Device {
        &self.device
    }

    /// Stops the march at its next check, without waiting for it.
    pub fn cancel(&self) {
        self.cancel.set();
    }

    /// Whether nothing runs any more, so that dropping it does not wait.
    pub fn ended(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }
}

impl Drop for Uniform {
    fn drop(&mut self) {
        self.cancel.set();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests;
