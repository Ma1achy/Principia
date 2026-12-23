//! Whether the quad cache is under pressure, watched all session: comfortable, then pressured, where the tree stops
//! growing and every quad held is still served, then reclaiming, where the quads the view does not hold are evicted in
//! the cache's own order.
//!
//! The states are read from the bytes held, never from the process's size: in the browser the page's memory never
//! shrinks, so a state read from it would never come back to comfortable. What a reclaim frees there goes back to the
//! page's allocator, for the next quads, and not to the browser.
//!
//! Reclaiming follows pressured, never comfortable directly, so a frame that finds the cache full has first stopped the
//! tree. It begins where the cache is past its cap, where an insert had to evict to stay within it, or where the tree
//! waits to grow and a quad outside the view can make room. The insert keeps the cap in every state; the reclaim then
//! takes a frame's worth at once, so the frames after it need not evict one by one. Where every quad held is the view's
//! there is nothing to give back: the state stays pressured and the picture as fine as it is, and the splits that wait
//! are counted (`adaptive::Tree::held_back`).
//!
//! No clock and no platform read is here, so the browser and the desktop run the same states.

use super::budget::onset;

/// How the quad cache stands against its cap.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    /// Room to grow.
    #[default]
    Comfortable,
    /// Nearly full: the tree does not grow, and what is held is served.
    Pressured,
    /// Quads outside the view are being evicted.
    Reclaiming,
}

impl State {
    /// The state's name as the interface shows it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Comfortable => "comfortable",
            Self::Pressured => "pressured",
            Self::Reclaiming => "reclaiming",
        }
    }

    /// Whether the tree may split a quad whose children are still to be computed.
    pub fn grows(self) -> bool {
        self == Self::Comfortable
    }
}

/// The cache as a frame finds it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reading {
    /// The bytes held.
    pub held: usize,
    /// The cap.
    pub cap: usize,
    /// The bytes an eviction could give back.
    pub evictable: usize,
    /// Whether a split waits for memory.
    pub waiting: bool,
    /// Whether an insert evicted since the last frame.
    pub evicted: bool,
}

/// What a reclaim brings the bytes held down to: as far under the onset of pressure as the cap is above it, so the tree
/// has that much to grow into before the next.
pub fn mark(cap: usize) -> usize {
    onset(cap).saturating_sub(cap - onset(cap))
}

/// The state after `state` at `now`.
pub fn next(state: State, now: &Reading) -> State {
    if now.held <= onset(now.cap) {
        State::Comfortable
    } else if state == State::Comfortable {
        State::Pressured
    } else if now.evictable > 0 && (now.held > now.cap || now.waiting || now.evicted) {
        State::Reclaiming
    } else {
        State::Pressured
    }
}

/// Whether another frame would change something with nothing new arriving: a caller that draws only on demand asks for
/// one. A split waiting with nothing left to evict is at rest.
pub fn unsettled(state: State, now: &Reading) -> bool {
    next(state, now) != state || state == State::Reclaiming || (state.grows() && now.waiting)
}
