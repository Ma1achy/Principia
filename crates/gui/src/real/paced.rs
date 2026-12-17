//! The browser's march, paced: [`engine::quadtree::march::Stepped`] with the share of samples a frame spends chosen from how
//! long the last frame's share took. The engine's source reads no clock, so the page's frame budget lives here.
//!
//! A share is the samples one poll marches. A poll that was slow shrinks the next share and one that was quick grows
//! it, so a frame spends about [`FRAME_BUDGET`] whatever a sample costs (a long horizon, a larger quad, a slow page).
//! Don't pace by the time of a poll that had little to do: a poll that finished the last job early says nothing of what
//! a full share costs.

use std::time::Duration;

use engine::quadtree::march::Stepped;
use engine::quadtree::planner::{Delivery, JobId, QuadSource, Request};

use crate::clock::time::Instant;

/// What a frame spends on the field, of the 16.7 ms a 60 Hz page has: the rest is the page's own.
// 10 ms keeps the controls under a frame of lag.
pub const FRAME_BUDGET: Duration = Duration::from_millis(10);

/// The share of the first frame, before any has been timed.
pub const FIRST_SHARE: usize = 16;

/// The largest factor a share grows by in a frame: a quick poll may be a lucky one.
const GROWTH: usize = 2;

/// What a frame spends on the page's own work: the Run window's frame budget less this is the field's.
pub const PAGE_TIME: Duration = Duration::from_micros(6_700);

/// The share after one that marched `share` samples in `took`: scaled to spend [`FRAME_BUDGET`], at most [`GROWTH`]
/// times larger, at least one.
pub fn next_share(share: usize, took: Duration) -> usize {
    next_share_within(share, took, FRAME_BUDGET)
}

/// [`next_share`] scaled to spend `budget`.
pub fn next_share_within(share: usize, took: Duration, budget: Duration) -> usize {
    let scaled = share as f64 * budget.as_secs_f64() / took.as_secs_f64().max(1e-9);
    (scaled as usize).clamp(1, share.saturating_mul(GROWTH).max(1))
}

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

/// The stepped march with its share paced to the frame.
pub struct Paced {
    inner: Stepped,
    share: usize,
    /// What a poll spends: the field's share of the frame.
    budget: Duration,
}

impl Paced {
    /// A march whose first share is [`FIRST_SHARE`].
    pub fn new() -> Self {
        Self::starting_at(FIRST_SHARE)
    }

    /// A march whose share is `share` until its first job is submitted: a source paced on earlier work.
    pub fn starting_at(share: usize) -> Self {
        Self {
            inner: Stepped::new(share),
            share,
            budget: FRAME_BUDGET,
        }
    }

    /// What a poll spends.
    pub fn budget(&self) -> Duration {
        self.budget
    }

    /// The samples the next poll marches.
    pub fn share(&self) -> usize {
        self.share
    }
}

impl Default for Paced {
    fn default() -> Self {
        Self::new()
    }
}

impl QuadSource for Paced {
    fn submit(&mut self, request: &Request) -> JobId {
        // A share calibrated on cheap samples would overrun a frame on costly ones (a longer horizon): a job that
        // starts on an idle source is paced afresh.
        if !self.inner.busy() {
            self.share = FIRST_SHARE;
            self.inner.set_per_poll(self.share);
        }
        self.inner.submit(request)
    }

    fn poll(&mut self, budget: usize) -> Vec<Delivery> {
        let begun = Instant::now();
        let out = self.inner.poll(budget);
        // A share was spent whole only where a job is still marching after it.
        if self.inner.progress().is_some() {
            self.share = next_share_within(self.share, begun.elapsed(), self.budget);
            self.inner.set_per_poll(self.share);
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

    fn device(&self) -> engine::quadtree::device::Device {
        self.inner.device()
    }
}
