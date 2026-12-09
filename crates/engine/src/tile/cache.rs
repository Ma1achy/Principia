//! The tile cache: computed tiles kept by `(sim key, quad address, N)`, so a tile already computed is drawn at once and
//! an earlier key (an undone edit, a resolution switched back) shows its tile without a pass.
//!
//! **The key** is the anchor's sim key with its window reset, the quad's address and the texel resolution. The window is
//! the address's own rectangle ([`Tile::sim`] sets it) and an anchor carries whichever one its view had, so it is
//! reset: two anchors that differ only there compute the same tile and share its entry. Every other field of the sim
//! key, the render-side ones the service also keys on included, is in the key: a key that differs in any one misses.
//!
//! **Only whole tiles are held.** [`TileCache::insert`] refuses a body that is not `N × N` samples, so a partial pass is
//! never served as a complete tile; a cancelled pass delivers no body, so it leaves no entry. Don't store a pass's
//! samples as they arrive: a hit would draw the unfinished part as outcomes.
//!
//! **The budget** is a count of bytes ([`TileCache::bytes`]): each tile's outcomes and stored records at their size in
//! memory. Past it the least recently used tile goes first, a hit or an insert making a tile the most recent; the tile
//! just inserted is never the victim, and a tile larger than the whole budget is not kept.
//!
//! In memory only, and the same code in the browser: nothing here touches a file or a clock.

use ledger::constants::TILE_CACHE_BYTES;

use super::{QuadAddress, Tile};
use crate::contract::sim_config::{SimConfig, Window};
use crate::field::{Outcome, Record};
use crate::field_service::Body;

/// The default byte budget.
pub const BUDGET: usize = TILE_CACHE_BYTES.number() as usize;

/// What a cached tile is: the sim key it was computed under, its quad and its resolution.
#[derive(Clone, Debug, PartialEq)]
pub struct TileKey {
    /// The anchor's sim key, its window reset to the root's: the rectangle is the address's.
    pub sim: SimConfig,
    /// Which quad of the anchor's plane.
    pub address: QuadAddress,
    /// The texels across and up.
    pub n: usize,
    /// What computed it: a stand-in's tile is never a real tile's, whatever the key's other parts.
    pub source: Source,
}

/// What computes a tile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    /// The engine's field.
    Real,
    /// The planner's test and debug source ([`super::planner::StandIn`]): hash-coloured tiles that read no state.
    StandIn,
}

impl TileKey {
    /// The key of `tile` computed under `anchor`.
    pub fn new(anchor: &SimConfig, tile: &Tile) -> Self {
        Self::from(anchor, tile, Source::Real)
    }

    /// The key of `tile` computed under `anchor` by `source`.
    pub fn from(anchor: &SimConfig, tile: &Tile, source: Source) -> Self {
        let mut sim = anchor.clone();
        sim.chart.window = Window::SQUARE;
        Self {
            sim,
            address: tile.address,
            n: tile.n,
            source,
        }
    }
}

struct Entry {
    key: TileKey,
    body: Body,
    bytes: usize,
}

/// The bytes a body holds: its samples' outcomes and, where it has them, their stored records.
fn body_bytes(body: &Body) -> usize {
    let samples = match body {
        Body::Stored(s) => s.records.len(),
        Body::Outcomes { field, .. } => field.outcomes.len(),
    };
    let per = size_of::<Outcome>()
        + match body {
            Body::Stored(_) => size_of::<Record>(),
            Body::Outcomes { .. } => 0,
        };
    samples.saturating_mul(per)
}

/// The bytes a whole `n × n` tile with records holds in the cache: what [`TileCache::budget`] is divided by to say how many
/// tiles fit.
pub fn tile_bytes(n: usize) -> usize {
    n.saturating_mul(n)
        .saturating_mul(size_of::<Outcome>() + size_of::<Record>())
}

/// Whether `body` is a whole tile of `n × n` samples, with a record for each where it has records.
fn is_whole(body: &Body, n: usize) -> bool {
    let field = match body {
        Body::Stored(s) => {
            if s.records.len() != s.field.outcomes.len() {
                return false;
            }
            &s.field
        }
        Body::Outcomes { field, .. } => field,
    };
    field.size == [n; 2] && field.outcomes.len() == n * n
}

/// A fault a test's control puts in the cache, to show the test that guards the property fails without it.
#[cfg(feature = "controls")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// A lookup ignores the sim key.
    IgnoreSim,
    /// A lookup ignores the address.
    IgnoreAddress,
    /// A lookup ignores `N`.
    IgnoreN,
    /// A body is stored whole or not.
    StorePartial,
    /// A lookup does not make the tile the most recent.
    NoTouch,
    /// Eviction takes the most recently used tile.
    EvictNewest,
}

/// The cache ([the module](self)).
pub struct TileCache {
    /// Oldest first: the next victim is at the front.
    entries: Vec<Entry>,
    bytes: usize,
    budget: usize,
    #[cfg(feature = "controls")]
    fault: Option<Fault>,
}

impl Default for TileCache {
    fn default() -> Self {
        Self::with_budget(BUDGET)
    }
}

impl TileCache {
    /// A cache holding up to `budget` bytes.
    pub fn with_budget(budget: usize) -> Self {
        Self {
            entries: Vec::new(),
            bytes: 0,
            budget,
            #[cfg(feature = "controls")]
            fault: None,
        }
    }

    /// A cache with `fault` in it: a control's.
    #[cfg(feature = "controls")]
    pub fn faulty(budget: usize, fault: Fault) -> Self {
        Self {
            fault: Some(fault),
            ..Self::with_budget(budget)
        }
    }

    #[cfg(feature = "controls")]
    fn fault(&self, fault: Fault) -> bool {
        self.fault == Some(fault)
    }

    /// Whether `entry` is the one `key` names.
    fn matches(&self, entry: &Entry, key: &TileKey) -> bool {
        #[cfg(feature = "controls")]
        {
            (self.fault(Fault::IgnoreSim) || entry.key.sim == key.sim)
                && (self.fault(Fault::IgnoreAddress) || entry.key.address == key.address)
                && (self.fault(Fault::IgnoreN) || entry.key.n == key.n)
                && entry.key.source == key.source
        }
        #[cfg(not(feature = "controls"))]
        {
            entry.key == *key
        }
    }

    fn position(&self, key: &TileKey) -> Option<usize> {
        self.entries.iter().position(|e| self.matches(e, key))
    }

    /// The body of the tile `key` names, which becomes the most recently used; `None` where it is not held.
    pub fn get(&mut self, key: &TileKey) -> Option<&Body> {
        let at = self.position(key)?;
        if !self.touch_fault() {
            let entry = self.entries.remove(at);
            self.entries.push(entry);
            return self.entries.last().map(|e| &e.body);
        }
        Some(&self.entries[at].body)
    }

    #[cfg(feature = "controls")]
    fn touch_fault(&self) -> bool {
        self.fault(Fault::NoTouch)
    }

    #[cfg(not(feature = "controls"))]
    fn touch_fault(&self) -> bool {
        false
    }

    /// The body of the tile `key` names, with no change of its recency; `None` where it is not held.
    pub fn peek(&self, key: &TileKey) -> Option<&Body> {
        self.position(key).map(|at| &self.entries[at].body)
    }

    /// Drops the tile `key` names: whether it was held.
    pub fn remove(&mut self, key: &TileKey) -> bool {
        let Some(at) = self.position(key) else {
            return false;
        };
        self.bytes -= self.entries.remove(at).bytes;
        true
    }

    /// Whether the tile `key` names is held, with no change of its recency.
    pub fn contains(&self, key: &TileKey) -> bool {
        self.position(key).is_some()
    }

    /// Keeps `body` as the tile `key` names, in place of any the key already had, and evicts the least recently used
    /// tiles until the budget holds. Whether it was kept: not where it is not `n × n` samples (a pass that did not
    /// finish) or is larger than the budget.
    pub fn insert(&mut self, key: TileKey, body: Body) -> bool {
        let whole = is_whole(&body, key.n) || self.store_partial();
        let bytes = body_bytes(&body);
        if !whole || bytes > self.budget {
            return false;
        }
        if let Some(at) = self.position(&key) {
            self.bytes -= self.entries.remove(at).bytes;
        }
        self.bytes += bytes;
        self.entries.push(Entry { key, body, bytes });
        while self.bytes > self.budget && self.entries.len() > 1 {
            let victim = if self.evict_newest() {
                self.entries.len() - 2
            } else {
                0
            };
            self.bytes -= self.entries.remove(victim).bytes;
        }
        true
    }

    #[cfg(feature = "controls")]
    fn store_partial(&self) -> bool {
        self.fault(Fault::StorePartial)
    }

    #[cfg(not(feature = "controls"))]
    fn store_partial(&self) -> bool {
        false
    }

    #[cfg(feature = "controls")]
    fn evict_newest(&self) -> bool {
        self.fault(Fault::EvictNewest)
    }

    #[cfg(not(feature = "controls"))]
    fn evict_newest(&self) -> bool {
        false
    }

    /// The tiles held.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether no tile is held.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The bytes held, never past [`TileCache::budget`].
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// The byte budget.
    pub fn budget(&self) -> usize {
        self.budget
    }

    /// The tiles held, least recently used first.
    pub fn keys(&self) -> impl Iterator<Item = &TileKey> {
        self.entries.iter().map(|e| &e.key)
    }
}
