//! Where a tile is between the planner and the cache, and the moves between those places.
//!
//! A tile's [`QuadState`] is a function of five facts about its key ([`Facts`]): whether the cache holds it, whether a
//! job for it is in flight, whether its job failed, whether the plan ranks it, and whether a finer cell is drawn from
//! it. [`QuadState::of`] classifies them, and the overlay's cache-state labels name the state of each cell's own key
//! with it. [`MOVES`] is the one table of what the planner and the cache do to a tile: a fact flips, the state moves,
//! and the move is listed or it is a bug; the test over scripted camera paths drives the real planner, source and cache
//! and holds every observed move to this table, and every move of the table to an observation. `Stale` is the state of a
//! held ancestor: the overlay shows it on the cells the ancestor stands in for (a "stale draw" label), since the
//! ancestor is not a cell of the grid.
//!
//! Don't add a state for "cancelled" or "evicted": a cancelled job and an evicted tile are, afterwards, a tile not held
//! (the plan cancels only the jobs nothing wants), and the overlay's cancelled list is the planner's own record of the
//! last plan.

/// Where a tile is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum QuadState {
    /// Not held, no job, not ranked: nothing has asked for it.
    NotHeld,
    /// Ranked by the plan, not held and no job for it yet.
    Queued,
    /// A job computes it.
    InFlight,
    /// The cache holds it.
    Held,
    /// The cache holds it and the picture draws it in place of a finer cell not yet computed.
    Stale,
    /// Its job failed: the planner does not ask for it again.
    Failed,
}

/// What happens to a tile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Event {
    /// The plan ranks the tile.
    Rank,
    /// The plan no longer ranks it.
    Unrank,
    /// The plan submits its job.
    Submit,
    /// The job delivers and the cache keeps the tile.
    Deliver,
    /// The job's delivery is an error.
    Fail,
    /// The plan cancels the job.
    Cancel,
    /// The cache drops the tile.
    Evict,
    /// A finer cell not held is drawn from this tile.
    Cover,
    /// No cell is drawn from this tile any more.
    Uncover,
    /// A recompute forgets that the tile failed.
    Forget,
}

/// What the planner and the cache say of one tile's key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    /// The cache holds it.
    pub held: bool,
    /// A job for it is in flight.
    pub in_flight: bool,
    /// Its job failed and the key is not to be asked for again.
    pub failed: bool,
    /// The plan ranks it.
    pub ranked: bool,
    /// A cell not held is drawn from it ([`draw_list`](super::draw::draw_list)'s stale draws).
    pub standing_in: bool,
}

impl QuadState {
    /// The state the facts are. A tile held is held whatever else is said of it; failed beats a job, which beats the
    /// queue.
    pub fn of(f: Facts) -> Self {
        if f.held {
            if f.standing_in {
                Self::Stale
            } else {
                Self::Held
            }
        } else if f.failed {
            Self::Failed
        } else if f.in_flight {
            Self::InFlight
        } else if f.ranked {
            Self::Queued
        } else {
            Self::NotHeld
        }
    }

    /// The states `event` may leave a tile in from this one: none where the table has no such move.
    pub fn after(self, event: Event) -> impl Iterator<Item = Self> {
        MOVES
            .iter()
            .filter(move |(from, e, _)| *from == self && *e == event)
            .map(|(_, _, to)| *to)
    }

    /// The state's name as the overlay's label says it.
    pub fn name(self) -> &'static str {
        match self {
            Self::NotHeld => "not held",
            Self::Queued => "queued",
            Self::InFlight => "in flight",
            Self::Held => "held",
            Self::Stale => "stale draw",
            Self::Failed => "failed",
        }
    }

    /// Every state.
    pub const ALL: [Self; 6] = [
        Self::NotHeld,
        Self::Queued,
        Self::InFlight,
        Self::Held,
        Self::Stale,
        Self::Failed,
    ];
}

impl Event {
    /// Every event.
    pub const ALL: [Self; 10] = [
        Self::Rank,
        Self::Unrank,
        Self::Submit,
        Self::Deliver,
        Self::Fail,
        Self::Cancel,
        Self::Evict,
        Self::Cover,
        Self::Uncover,
        Self::Forget,
    ];
}

/// The legal moves: from a state, on an event, to a state. A held tile may be ranked or unranked and stays held (the
/// cache is not the queue), so a tile evicted, or a failure forgotten, is queued where the plan still ranks it and not
/// held where it does not. A tile stood in for is an ancestor of the cells the plan ranks, never itself ranked, so its
/// eviction leaves it not held.
pub const MOVES: &[(QuadState, Event, QuadState)] = &[
    (QuadState::NotHeld, Event::Rank, QuadState::Queued),
    (QuadState::Queued, Event::Unrank, QuadState::NotHeld),
    (QuadState::Queued, Event::Submit, QuadState::InFlight),
    (QuadState::InFlight, Event::Deliver, QuadState::Held),
    (QuadState::InFlight, Event::Fail, QuadState::Failed),
    (QuadState::InFlight, Event::Cancel, QuadState::NotHeld),
    (QuadState::Held, Event::Evict, QuadState::NotHeld),
    (QuadState::Held, Event::Evict, QuadState::Queued),
    (QuadState::Held, Event::Cover, QuadState::Stale),
    (QuadState::Stale, Event::Uncover, QuadState::Held),
    (QuadState::Stale, Event::Evict, QuadState::NotHeld),
    (QuadState::Failed, Event::Forget, QuadState::NotHeld),
    (QuadState::Failed, Event::Forget, QuadState::Queued),
];
