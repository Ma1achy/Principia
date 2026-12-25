//! The browser's march, paced: [`engine::quadtree::march::Stepped`] polled a small step at a time until the frame's budget
//! is spent. The engine's source is told its share in work, so the page's frame budget lives here.
//!
//! Don't choose one large step from how long the last took: a texel going on by one landing costs a few microseconds and
//! one that begins again from 0 costs every landing before it, so a step sized on the first stalls the page on the second.
//! A frame passes its budget by at most one step: one texel's march where that is longer, and at a quad's last step the
//! packing of all its records.

use std::time::Duration;

use engine::quadtree::cache::QuadKey;
use engine::quadtree::device::Device;
use engine::quadtree::march::Stepped;
use engine::quadtree::planner::{Delivery, JobId, MarchCount, QuadSource, Request};

use crate::clock::time::Instant;

/// What a frame spends on the field, of the 16.7 ms a 60 Hz page has: the rest is the page's own.
// 10 ms keeps the controls under a frame of lag.
pub const FRAME_BUDGET: Duration = Duration::from_millis(10);

/// The work of one step ([`Stepped::new`]'s): a few texels going on by a landing, so that reading the clock between
/// steps costs nothing beside them.
const STEP_WORK: u64 = 32;

/// What a frame spends on the page's own work: the Run window's frame budget less this is the field's.
pub const PAGE_TIME: Duration = Duration::from_micros(6_700);

/// The field's share of a frame of the Run window's `frame` budget, `None` best effort ([`FRAME_BUDGET`]). The Run
/// window's budget is the whole frame's, so the field gets the frame less the page's own [`PAGE_TIME`], at least a
/// millisecond: High's 16.7 ms is 10 ms.
pub fn field_budget(frame: Option<Duration>) -> Duration {
    frame.map_or(FRAME_BUDGET, |f| {
        f.saturating_sub(PAGE_TIME).max(Duration::from_millis(1))
    })
}

/// The Run window's frame budget in milliseconds as a duration, `None` best effort. A value past what a duration
/// holds is best effort too: don't convert with `Duration::from_secs_f64`, it panics there, and the app sets the
/// budget every frame.
pub fn frame_budget_of_ms(ms: Option<f64>) -> Option<Duration> {
    ms.and_then(|ms| Duration::try_from_secs_f64(ms.max(0.0) / 1e3).ok())
}

/// A quad source on the page's thread, paced to the frame.
pub struct Paced<S = Stepped> {
    inner: S,
    /// What a poll spends: the field's share of the frame.
    budget: Duration,
    /// The time since any fixed start.
    clock: Box<dyn Fn() -> Duration>,
}

impl Paced {
    /// The CPU's stepped march.
    pub fn new() -> Self {
        let start = Instant::now();
        Self::over(Stepped::new(STEP_WORK), move || start.elapsed())
    }
}

impl<S: QuadSource> Paced<S> {
    /// `inner`, whose poll is one step, paced by `clock`.
    pub fn over(inner: S, clock: impl Fn() -> Duration + 'static) -> Self {
        Self {
            inner,
            budget: FRAME_BUDGET,
            clock: Box::new(clock),
        }
    }

    /// What a poll spends.
    pub fn budget(&self) -> Duration {
        self.budget
    }
}

impl Default for Paced {
    fn default() -> Self {
        Self::new()
    }
}

impl<S: QuadSource> QuadSource for Paced<S> {
    fn submit(&mut self, request: &Request) -> JobId {
        self.inner.submit(request)
    }

    fn poll(&mut self, budget: usize) -> Vec<Delivery> {
        let end = (self.clock)() + self.budget;
        let mut out = self.inner.poll(budget);
        while self.inner.progress().is_some() && (self.clock)() < end {
            out.extend(self.inner.poll(budget - out.len()));
        }
        out
    }

    fn cancel(&mut self, job: JobId) {
        self.inner.cancel(job);
    }

    fn busy(&self) -> bool {
        self.inner.busy()
    }

    fn progress(&self) -> Option<(u64, u64)> {
        self.inner.progress()
    }

    fn set_frame_budget(&mut self, budget: Option<Duration>) {
        self.budget = field_budget(budget);
    }

    fn device(&self) -> Device {
        self.inner.device()
    }

    fn keep(&mut self, wanted: &[QuadKey]) {
        self.inner.keep(wanted);
    }

    fn marched(&mut self) -> MarchCount {
        self.inner.marched()
    }

    fn checkers(&self) -> bool {
        self.inner.checkers()
    }
}
