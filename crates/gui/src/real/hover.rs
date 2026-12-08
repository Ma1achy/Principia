//! The hover trace on the real engine: which texel the cursor is over, when to march it, and what the figure draws.
//!
//! The march is `engine::hover`'s. A native build runs it on the hover worker, off the UI thread, each request
//! replacing the last; the browser build has no worker threads, so it marches on the page's thread, which is why the
//! march is cut to [`MOVING_BUDGET`] sync boundaries while the cursor moves. A cursor that rests [`DWELL_FRAMES`]
//! frames on one texel lifts the budget and the whole march to the horizon follows.

#[cfg(not(target_arch = "wasm32"))]
use engine::hover::HoverService;
use engine::hover::{trace, Delivered, HoverKey};

/// The sync boundaries a trace is marched to while the cursor moves.
pub const MOVING_BUDGET: u32 = 48;

/// The frames the cursor rests on a texel before the march is lifted to the horizon.
pub const DWELL_FRAMES: u32 = 10;

/// The hover's driver: fed the texel under the cursor each frame, it holds the trace of the texel the cursor is on.
pub struct HoverTracer {
    /// The worker, where this build has threads and the side is not the browser's.
    #[cfg(not(target_arch = "wasm32"))]
    service: Option<HoverService>,
    /// Whether the march is run on the calling thread.
    inline: bool,
    /// The texel and tile the cursor was on last frame, and the frames it has rested there.
    resting: Option<(HoverKey, u32)>,
    /// The newest trace, for the texel it is of.
    delivered: Option<Delivered>,
}

impl HoverTracer {
    /// A tracer on the worker thread, or on the calling thread where `inline` or the build has no threads.
    pub fn new(inline: bool) -> Self {
        Self {
            #[cfg(not(target_arch = "wasm32"))]
            service: (!inline).then(HoverService::new),
            inline: inline || cfg!(target_arch = "wasm32"),
            resting: None,
            delivered: None,
        }
    }

    /// The trace the figure draws, if the cursor is on a texel.
    pub fn trace(&self) -> Option<&Delivered> {
        self.delivered.as_ref()
    }

    /// Whether frames must keep coming: the cursor is resting towards its dwell, or a march is in hand.
    pub fn pending(&self) -> bool {
        let resting = self
            .resting
            .as_ref()
            .is_some_and(|(_, frames)| *frames < DWELL_FRAMES);
        resting || self.marching()
    }

    fn marching(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(service) = &self.service {
            return service.busy();
        }
        false
    }

    /// One frame: `at` is the tile's sim key, size and the texel the cursor is over, or none where it is on no texel.
    /// A texel the cursor has just come to is marched under [`MOVING_BUDGET`], at once; one it rests on is marched to
    /// the horizon, unless the trace in hand already ran to its end.
    pub fn follow(&mut self, at: Option<HoverKey>) {
        let Some(base) = at else {
            self.clear();
            return;
        };
        let frames = match &self.resting {
            Some((was, frames)) if same_texel(was, &base) => frames + 1,
            _ => 0,
        };
        self.resting = Some((base.clone(), frames));
        // The trace of a texel the cursor has left is not drawn under the one it is on.
        if self
            .delivered
            .as_ref()
            .is_some_and(|d| !same_texel(&d.key, &base))
        {
            self.delivered = None;
        }
        let in_hand = self
            .delivered
            .as_ref()
            .and_then(|d| d.result.as_ref().ok().map(|t| (&d.key, t)));
        let whole = in_hand.is_some_and(|(k, t)| same_texel(k, &base) && t.complete);
        let budget = (frames < DWELL_FRAMES).then_some(MOVING_BUDGET);
        if whole {
            return;
        }
        let key = HoverKey { budget, ..base };
        self.ask(&key);
    }

    fn ask(&mut self, key: &HoverKey) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(service) = &self.service {
            service.request(key);
            if let Some(delivered) = service.take() {
                self.delivered = Some(delivered);
            }
            return;
        }
        debug_assert!(self.inline);
        let stale = self.delivered.as_ref().is_none_or(|d| d.key != *key);
        if stale {
            self.delivered = Some(Delivered {
                key: key.clone(),
                epoch: 0,
                result: trace(key, &|| false),
            });
        }
    }

    /// The cursor is on no texel: the march in hand is told to stop and the trace goes.
    pub fn clear(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(service) = &self.service {
            service.clear();
        }
        self.resting = None;
        self.delivered = None;
    }

    /// Takes in a trace the worker has finished since the last frame.
    pub fn poll(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(service) = &self.service {
            if let Some(delivered) = service.take() {
                self.delivered = Some(delivered);
            }
        }
    }
}

/// Whether two keys are the same texel of the same tile, budgets apart.
fn same_texel(a: &HoverKey, b: &HoverKey) -> bool {
    HoverKey {
        budget: None,
        ..a.clone()
    } == HoverKey {
        budget: None,
        ..b.clone()
    }
}
