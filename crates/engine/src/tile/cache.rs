//! The tile cache: computed tiles kept by `(sim key, quad address, N, source)`, so a tile already computed is drawn at once
//! and an earlier key (an undone edit, a resolution switched back) shows its tile without a pass.
//!
//! **The key** is the anchor's sim key with its window reset, the quad's address and the texel resolution. The window is
//! the address's own rectangle ([`Tile::sim`] sets it) and an anchor carries whichever one its view had, so it is
//! reset: two anchors that differ only there compute the same tile and share its entry. The free-fall plane's window
//! is its `(ξ, η)` rectangle ([`super::holds_window`]), what the tile is a cell of, so there it stays in the key. Every
//! other field of the sim key, the render-side ones included, is in the key: a key that differs in any one misses. The
//! source says what computed the tile, and a real tile's names its [`Device`]: the backend, adapter, driver and module,
//! so a tile is served only to the device that wrote it.
//!
//! **Only whole tiles are held.** [`TileCache::insert`] refuses a body that is not `N × N` samples, so a partial pass is
//! never served as a complete tile; a cancelled pass delivers no body, so it leaves no entry. Don't store a pass's
//! samples as they arrive: a hit would draw the unfinished part as outcomes.
//!
//! **The budget** is a count of bytes ([`TileCache::bytes`]): each tile's outcomes and stored records at their size in
//! memory. Past it a tile goes by cost-weighted recency: the victim is the unpinned tile with the least `cost` times
//! its `rank` plus one, `rank` counting from the least recently used, so with equal costs it is the least recently used and a tile
//! that was dear to compute outlives a cheaper, more recent one. A hit or an insert makes a tile the most recent; the
//! tile just inserted is never the victim, and a tile larger than the whole budget is not kept.
//!
//! **Pins** ([`TileCache::pin`]) hold the tiles the view draws and the ancestors that stand in for missing ones: a
//! pinned tile is never a victim, so a budget that is too small for the view overflows rather than blanking it. The
//! caller re-pins each frame ([`TileCache::unpin_all`], then `pin`): a pin is a lease on the frame, not a property of
//! the tile. [`TileCache::nearest_ancestor`] finds the finest held tile that contains a missing one.
//!
//! In memory only, and the same code in the browser: nothing here touches a file or a clock.

use ledger::constants::TILE_CACHE_BYTES;

use super::device::Device;
use super::repeat::Repeats;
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
    /// Which quad of the anchor's plane: the canonical one.
    pub address: QuadAddress,
    /// The texels across and up.
    pub n: usize,
    /// What computed it: a stand-in's tile is never a real tile's, whatever the key's other parts.
    pub source: Source,
}

/// What computes a tile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// The engine's field, on the device named: a tile is never served to another device.
    Real(Device),
    /// The planner's test and debug source ([`super::planner::StandIn`]): hash-coloured tiles that read no state.
    StandIn,
}

impl Source {
    /// The engine's field on the CPU.
    pub fn cpu() -> Self {
        Self::Real(Device::Cpu)
    }
}

impl TileKey {
    /// The key of `tile` computed under `anchor` by `source`: its canonical address ([`Repeats::image`]), so a tile that
    /// is an image of another under the plane's repeats is the other's entry.
    pub fn from(anchor: &SimConfig, tile: &Tile, source: Source) -> Self {
        let mut sim = anchor.clone();
        if !super::holds_window(&anchor.chart.id) {
            sim.chart.window = Window::SQUARE;
        }
        let address = Repeats::of_sim(anchor).image(tile.address).canonical;
        Self {
            sim,
            address,
            n: tile.n,
            source,
        }
    }
}

struct Entry {
    key: TileKey,
    body: Body,
    bytes: usize,
    /// What the tile cost to compute, in any unit the caller keeps (1 where it does not say).
    cost: u32,
    pinned: bool,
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
    /// A lookup ignores the GPU's driver.
    IgnoreDriver,
    /// A body is stored whole or not.
    StorePartial,
    /// A lookup does not make the tile the most recent.
    NoTouch,
    /// Eviction takes the most recently used tile.
    EvictNewest,
    /// Eviction takes the pinned tiles as it takes the rest.
    IgnorePins,
    /// Eviction ignores each tile's cost: the least recently used goes.
    IgnoreCost,
}

/// `source` with its GPU's driver made unknown: what the [`Fault::IgnoreDriver`] control compares.
#[cfg(feature = "controls")]
fn without_driver(source: &Source) -> Source {
    match source {
        Source::Real(Device::Gpu(g)) => {
            Source::Real(Device::Gpu(std::sync::Arc::new(super::device::Gpu {
                driver: super::device::Driver::Unknown,
                ..(**g).clone()
            })))
        }
        other => other.clone(),
    }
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
                && if self.fault(Fault::IgnoreDriver) {
                    without_driver(&entry.key.source) == without_driver(&key.source)
                } else {
                    entry.key.source == key.source
                }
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
        self.insert_costed(key, body, 1)
    }

    /// [`TileCache::insert`] for a tile that cost `cost` to compute: a dearer tile outlives a cheaper one of the same
    /// age.
    pub fn insert_costed(&mut self, key: TileKey, body: Body, cost: u32) -> bool {
        let whole = is_whole(&body, key.n) || self.store_partial();
        let bytes = body_bytes(&body);
        if !whole || bytes > self.budget {
            return false;
        }
        let mut pinned = false;
        if let Some(at) = self.position(&key) {
            let old = self.entries.remove(at);
            pinned = old.pinned;
            self.bytes -= old.bytes;
        }
        self.bytes += bytes;
        self.entries.push(Entry {
            key,
            body,
            bytes,
            cost: cost.max(1),
            pinned,
        });
        while self.bytes > self.budget && self.entries.len() > 1 {
            let Some(victim) = self.victim() else { break };
            self.bytes -= self.entries.remove(victim).bytes;
        }
        true
    }

    /// The entry to evict: the unpinned one, not the newest, with the least `cost × (rank + 1)`; the least recent of a
    /// tie. `None` where every other tile is pinned.
    fn victim(&self) -> Option<usize> {
        if self.evict_newest() {
            return Some(self.entries.len() - 2);
        }
        let ignore_cost = self.ignores_cost();
        let ignore_pins = self.ignores_pins();
        self.entries[..self.entries.len() - 1]
            .iter()
            .enumerate()
            .filter(|(_, e)| ignore_pins || !e.pinned)
            .min_by_key(|(rank, e)| {
                let cost = if ignore_cost { 1 } else { u64::from(e.cost) };
                (cost * (*rank as u64 + 1), *rank)
            })
            .map(|(at, _)| at)
    }

    /// Pins the tile `key` names so it is never evicted: whether it is held.
    pub fn pin(&mut self, key: &TileKey) -> bool {
        match self.position(key) {
            Some(at) => {
                self.entries[at].pinned = true;
                true
            }
            None => false,
        }
    }

    /// Releases every pin.
    pub fn unpin_all(&mut self) {
        for entry in &mut self.entries {
            entry.pinned = false;
        }
    }

    /// Whether the tile `key` names is held and pinned.
    pub fn is_pinned(&self, key: &TileKey) -> bool {
        self.position(key).is_some_and(|at| self.entries[at].pinned)
    }

    /// The finest held tile that contains the one `key` names (its parent, else its grandparent, and so on to the
    /// coarsest level there is), with its address and no change of recency: what stands in for a tile not yet computed.
    pub fn nearest_ancestor(&self, key: &TileKey) -> Option<(QuadAddress, &Body)> {
        let mut level = key.address.level;
        loop {
            level = level.checked_sub(1)?;
            let address = key.address.ancestor_at(level)?;
            let held = TileKey {
                address,
                ..key.clone()
            };
            if let Some(body) = self.peek(&held) {
                return Some((address, body));
            }
        }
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
    fn ignores_pins(&self) -> bool {
        self.fault(Fault::IgnorePins)
    }

    #[cfg(not(feature = "controls"))]
    fn ignores_pins(&self) -> bool {
        false
    }

    #[cfg(feature = "controls")]
    fn ignores_cost(&self) -> bool {
        self.fault(Fault::IgnoreCost)
    }

    #[cfg(not(feature = "controls"))]
    fn ignores_cost(&self) -> bool {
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
