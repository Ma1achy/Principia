//! The quad cache: computed quads kept by `(sim key, quad address, N, source, landing)`, so a quad already computed is
//! drawn at once and an earlier key (an undone edit, a resolution switched back, a scrub back) shows its quad without a
//! pass.
//!
//! **The key** is the anchor's sim key with its window and quality group reset ([`SimConfig::keyed`]), the quad's address,
//! the texel resolution and the landing its records stand at. The quality group is no march's input: `tau` is read by
//! the footprint resolve after the march, and the spread-copy add-on is the copy count. The window is
//! the address's own rectangle ([`Quad::sim`] sets it) and an anchor carries whichever one its view had, so it is
//! reset: two anchors that differ only there compute the same quad and share its entry. The free-fall plane's window
//! is its `(ξ, η)` rectangle ([`super::holds_window`]), what the quad is a cell of, so there it stays in the key. Every
//! other field of the sim key, the render-side ones included, is in the key: a key that differs in any one misses. The
//! source says what computed the quad, and a real quad's names its [`Device`]: the backend, adapter, driver and module,
//! so a quad is served only to the device that wrote it.
//!
//! **Only whole quads are held.** [`QuadCache::insert`] refuses a body that is not `N × N` samples, so a partial pass is
//! never served as a complete quad; a cancelled pass delivers no body, so it leaves no entry. Don't store a pass's
//! samples as they arrive: a hit would draw the unfinished part as outcomes.
//!
//! **The budget** is a count of bytes ([`QuadCache::bytes`]): each quad's outcomes and stored records at their size in
//! memory. Past it a quad goes by cost-weighted recency: the victim is the unpinned quad with the least `cost` times
//! its `rank` plus one, `rank` counting from the least recently used, so with equal costs it is the least recently used and a quad
//! that was dear to compute outlives a cheaper, more recent one. A hit or an insert makes a quad the most recent; the
//! quad just inserted is never the victim, and a quad larger than the whole budget is not kept.
//!
//! **Pins** ([`QuadCache::pin`]) hold the quads the view draws and the ancestors that stand in for missing ones: a
//! pinned quad is never a victim, so a budget that is too small for the view overflows rather than blanking it. The
//! caller re-pins each frame ([`QuadCache::unpin_all`], then `pin`): a pin is a lease on the frame, not a property of
//! the quad. [`QuadCache::nearest_ancestor`] finds the finest held quad that contains a missing one.
//!
//! In memory only, and the same code in the browser: nothing here touches a file or a clock.

use ledger::constants::QUAD_CACHE_BYTES;

use super::device::Device;
use super::repeat::{Image, Repeats};
use super::{Quad, QuadAddress};
use crate::contract::sim_config::{SimConfig, Window};
use crate::field::{Outcome, Record};
use crate::field_service::Body;

/// The default byte budget.
pub const BUDGET: usize = QUAD_CACHE_BYTES.number() as usize;

/// What a cached quad is: the sim key it was computed under, its quad and its resolution.
#[derive(Clone, Debug, PartialEq)]
pub struct QuadKey {
    /// The anchor's sim key, its window reset to the root's: the rectangle is the address's.
    pub sim: SimConfig,
    /// Which quad of the anchor's plane: the canonical one.
    pub address: QuadAddress,
    /// The texels across and up.
    pub n: usize,
    /// What computed it: a stand-in's quad is never a real quad's, whatever the key's other parts.
    pub source: Source,
    /// Which supersampling copy (`engine::field::ensemble`): 0 the texels' centres, `k` the centres moved by Halton
    /// point `k`. Each copy is its own entry and `E` is in no key, so a larger `E` computes only the copies it adds.
    pub copy: u32,
    /// The landing the records stand at (the playhead's, [`super::playhead_landing`]), `None` for the horizon's own
    /// top. Each landing is its own entry, so a scrub back to a landing already marched draws it with no pass. Don't
    /// key the horizon as `Some(top)`: the same quad would be two entries and a scrub to the end would march it again.
    pub landing: Option<u32>,
    /// Whether the records hold the checkerboard's off phase one landing behind (`crate::checkerboard`), which texels
    /// being [`crate::checkerboard::Checker::at`] of the address and landing: the body of a march of the live set. A
    /// whole landing otherwise. Never set at the horizon's own landing or at landing 0 ([`QuadKey::checkered_if`]).
    /// Not part of a cache entry's identity ([`QuadKey::same_entry`]): a quad copy at a landing is one entry, either
    /// body a picture of that landing, and the held key says which. A resolve takes every copy of one flavour
    /// ([`QuadCache::held_key`]); don't make each flavour its own entry, or a draw finds a copy under one and its
    /// siblings under the other.
    pub checkered: bool,
}

/// What computes a quad.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// The engine's field, on the device named: a quad is never served to another device.
    Real(Device),
    /// The planner's test and debug source ([`super::planner::StandIn`]): hash-coloured quads that read no state.
    StandIn,
}

impl Source {
    /// The engine's field on the CPU.
    pub fn cpu() -> Self {
        Self::Real(Device::Cpu)
    }
}

impl QuadKey {
    /// The key of `quad` computed under `anchor` by `source`: its canonical address ([`Repeats::image`]), so a quad that
    /// is an image of another under the plane's repeats is the other's entry.
    pub fn from(anchor: &SimConfig, quad: &Quad, source: Source) -> Self {
        Self::of_copy(anchor, quad, source, 0)
    }

    /// The key of copy `copy` of `quad` ([`QuadKey::from`]'s for copy 0). An image the canonical quad reaches by a
    /// translation is its entry for every copy: the offsets move with the texel. One across a pole is reflected, its
    /// copy `k` at the mirror of the canonical's Halton point, so past copy 0 it is its own quad: don't share it, or the
    /// image's copies are another set of points than every other footprint's.
    pub fn of_copy(anchor: &SimConfig, quad: &Quad, source: Source, copy: u32) -> Self {
        let mut sim = anchor.keyed();
        if !super::holds_window(&anchor.chart.id) {
            sim.chart.window = Window::SQUARE;
        }
        let address = keyed_address(
            Repeats::of_sim(anchor).image(quad.address),
            quad.address,
            copy,
        );
        Self {
            sim,
            address,
            n: quad.n,
            source,
            copy,
            landing: None,
            checkered: false,
        }
    }

    /// This key with its records at `landing` (`None`: the horizon's), not checkered: call
    /// [`QuadKey::checkered_if`] after it.
    pub fn at_landing(self, landing: Option<u32>) -> Self {
        Self {
            landing,
            checkered: false,
            ..self
        }
    }

    /// This key checkered where `on` and its landing is past 0 and not the horizon's own: a landing the checkerboard
    /// can leave half a landing behind.
    pub fn checkered_if(self, on: bool) -> Self {
        Self {
            checkered: on && self.landing.is_some_and(|k| k > 0),
            ..self
        }
    }

    /// Whether `other` names the same cache entry: every field but [`QuadKey::checkered`].
    pub fn same_entry(&self, other: &QuadKey) -> bool {
        self.landing == other.landing
            && self.address == other.address
            && self.copy == other.copy
            && self.n == other.n
            && self.source == other.source
            && self.sim == other.sim
    }
}

/// The address copy `copy` of the quad at `own` is kept under, `image` being `own`'s ([`QuadKey::of_copy`]): the
/// canonical quad's, except past copy 0 across a pole.
pub(crate) fn keyed_address(image: Image, own: QuadAddress, copy: u32) -> QuadAddress {
    if copy == 0 || image.reverse == [false; 2] {
        image.canonical
    } else {
        own
    }
}

struct Entry {
    key: QuadKey,
    body: Body,
    bytes: usize,
    /// What the quad cost to compute, in any unit the caller keeps (1 where it does not say).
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

/// The bytes a whole `n × n` quad with records holds in the cache: what [`QuadCache::budget`] is divided by to say how many
/// quads fit.
pub fn quad_bytes(n: usize) -> usize {
    n.saturating_mul(n)
        .saturating_mul(size_of::<Outcome>() + size_of::<Record>())
}

/// Whether `body` is a whole quad of `n × n` samples, with a record for each where it has records.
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
    /// A lookup ignores the copy.
    IgnoreCopy,
    /// A lookup ignores the landing.
    IgnoreLanding,
    /// A lookup ignores the GPU's driver.
    IgnoreDriver,
    /// A body is stored whole or not.
    StorePartial,
    /// A lookup does not make the quad the most recent.
    NoTouch,
    /// Eviction takes the most recently used quad.
    EvictNewest,
    /// Eviction takes the pinned quads as it takes the rest.
    IgnorePins,
    /// Eviction ignores each quad's cost: the least recently used goes.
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
pub struct QuadCache {
    /// Oldest first: the next victim is at the front.
    entries: Vec<Entry>,
    bytes: usize,
    budget: usize,
    #[cfg(feature = "controls")]
    fault: Option<Fault>,
}

impl Default for QuadCache {
    fn default() -> Self {
        Self::with_budget(BUDGET)
    }
}

impl QuadCache {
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
    fn matches(&self, entry: &Entry, key: &QuadKey) -> bool {
        #[cfg(feature = "controls")]
        {
            // Destructured, so a field added to the key fails to compile here instead of going uncompared.
            let QuadKey {
                sim,
                address,
                n,
                source,
                copy,
                landing,
                // Not compared: the flavour is the held body's, not the entry's (`QuadKey::checkered`).
                checkered: _,
            } = key;
            (self.fault(Fault::IgnoreSim) || entry.key.sim == *sim)
                && (self.fault(Fault::IgnoreAddress) || entry.key.address == *address)
                && (self.fault(Fault::IgnoreN) || entry.key.n == *n)
                && (self.fault(Fault::IgnoreCopy) || entry.key.copy == *copy)
                && (self.fault(Fault::IgnoreLanding) || entry.key.landing == *landing)
                && if self.fault(Fault::IgnoreDriver) {
                    without_driver(&entry.key.source) == without_driver(source)
                } else {
                    entry.key.source == *source
                }
        }
        #[cfg(not(feature = "controls"))]
        {
            entry.key.same_entry(key)
        }
    }

    fn position(&self, key: &QuadKey) -> Option<usize> {
        self.entries.iter().position(|e| self.matches(e, key))
    }

    /// The body of the quad `key` names, which becomes the most recently used; `None` where it is not held.
    pub fn get(&mut self, key: &QuadKey) -> Option<&Body> {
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

    /// The body of the quad `key` names, with no change of its recency; `None` where it is not held.
    pub fn peek(&self, key: &QuadKey) -> Option<&Body> {
        self.position(key).map(|at| &self.entries[at].body)
    }

    /// The key the quad `key` names is held under: its flavour ([`QuadKey::checkered`]) the body's, whatever `key`'s.
    pub fn held_key(&self, key: &QuadKey) -> Option<&QuadKey> {
        self.position(key).map(|at| &self.entries[at].key)
    }

    /// Whether the quad `key` names is held as `key`'s own flavour.
    pub fn holds(&self, key: &QuadKey) -> bool {
        self.held_key(key)
            .is_some_and(|held| held.checkered == key.checkered)
    }

    /// Drops the quad `key` names: whether it was held.
    pub fn remove(&mut self, key: &QuadKey) -> bool {
        let Some(at) = self.position(key) else {
            return false;
        };
        self.bytes -= self.entries.remove(at).bytes;
        true
    }

    /// Whether the quad `key` names is held, with no change of its recency.
    pub fn contains(&self, key: &QuadKey) -> bool {
        self.position(key).is_some()
    }

    /// Keeps `body` as the quad `key` names, in place of any the key already had, and evicts the least recently used
    /// quads until the budget holds. Whether it was kept: not where it is not `n × n` samples (a pass that did not
    /// finish) or is larger than the budget.
    pub fn insert(&mut self, key: QuadKey, body: Body) -> bool {
        self.insert_costed(key, body, 1)
    }

    /// [`QuadCache::insert`] for a quad that cost `cost` to compute: a dearer quad outlives a cheaper one of the same
    /// age.
    pub fn insert_costed(&mut self, key: QuadKey, body: Body, cost: u32) -> bool {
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
    /// tie. `None` where every other quad is pinned.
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

    /// Pins the quad `key` names so it is never evicted: whether it is held.
    pub fn pin(&mut self, key: &QuadKey) -> bool {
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

    /// Whether the quad `key` names is held and pinned.
    pub fn is_pinned(&self, key: &QuadKey) -> bool {
        self.position(key).is_some_and(|at| self.entries[at].pinned)
    }

    /// The finest held quad that contains the one `key` names (its parent, else its grandparent, and so on to the
    /// coarsest level there is), with its address and no change of recency: what stands in for a quad not yet computed.
    pub fn nearest_ancestor(&self, key: &QuadKey) -> Option<(QuadAddress, &Body)> {
        let mut level = key.address.level;
        loop {
            level = level.checked_sub(1)?;
            let address = key.address.ancestor_at(level)?;
            let held = QuadKey {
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

    /// The quads held.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether no quad is held.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The bytes held, never past [`QuadCache::budget`].
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// The byte budget.
    pub fn budget(&self) -> usize {
        self.budget
    }

    /// The quads held, least recently used first.
    pub fn keys(&self) -> impl Iterator<Item = &QuadKey> {
        self.entries.iter().map(|e| &e.key)
    }
}
