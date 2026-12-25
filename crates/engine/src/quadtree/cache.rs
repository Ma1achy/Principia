//! The quad cache: computed quads kept by `(sim key, quad address, N, source, landing)`, so a quad already computed is
//! drawn at once and an earlier key (an undone edit, a resolution switched back, a scrub back) shows its quad without a
//! pass.
//!
//! **The key** is the anchor's sim key ([`SimKey`]), the quad's address, the texel resolution, the copy, the source and
//! the landing its records stand at. A lookup needs the quad's identity, its signature
//! ([`crate::contract::keys`]) and its landing equal. The window is
//! the address's own rectangle ([`Quad::sim`] sets it) and an anchor carries whichever one its view had, so it is
//! reset: two anchors that differ only there compute the same quad and share its entry. The free-fall plane's window
//! is its `(ξ, η)` rectangle ([`super::holds_window`]), what the quad is a cell of, so there it stays in the key. The
//! source says what computed the quad, and a real quad's names its [`Device`]: the backend, adapter, driver and module,
//! so a quad is served only to the device that wrote it.
//!
//! **Only whole quads are held.** [`QuadCache::insert`] refuses a body that is not `N × N` samples, so a partial pass is
//! never served as a complete quad; a cancelled pass delivers no body, so it leaves no entry. Don't store a pass's
//! samples as they arrive: a hit would draw the unfinished part as outcomes.
//!
//! **The budget** is a count of bytes ([`QuadCache::bytes`]): each quad's outcomes and stored records at their size in
//! memory. Past it the victim is the unpinned quad of least resistance, the least recently used of a tie. A quad's
//! resistance is set when it is inserted or hit, to `clock + rebuild_ms`: `rebuild_ms` is what marching it from `t = 0`
//! to its landing took ([`Cost::rebuild_ms`]), and `clock` starts at 0 and rises to each victim's resistance. So with
//! equal costs eviction is least recently used; of two quads used at one time the cheaper goes first, and the one at the
//! earlier landing where a landing costs the same; and a dear quad nobody comes back to outlives only about its own
//! cost's worth of cheaper evictions. Don't drop the clock and weigh cost by recency alone: a budget filled with an old
//! key's dear quads would never let one go, and the view's cheap new quads would evict each other for ever. The quad just
//! inserted is never the victim, and a quad larger than the whole budget is not kept. The budget is the caller's and may
//! move ([`QuadCache::set_budget`]): the app's is a share of the memory the device has ([`crate::memory::budget`]).
//! [`QuadCache::reclaim`] evicts in the same order down to a size the caller names.
//!
//! **Pins** ([`QuadCache::pin`]) hold the quads the view draws and asks for, the ancestors that stand in for missing
//! ones, and the baseline cover with its ancestor chain ([`super::pins`]): a pinned quad is never a victim, so a budget
//! that is too small for the view overflows rather than blanking it. The caller re-pins each frame ([`QuadCache::unpin_all`], then `pin`): a pin is a lease on the frame, not a property of
//! the quad. [`QuadCache::nearest_ancestor`] finds the finest held quad that contains a missing one.
//!
//! In memory only, and the same code in the browser: nothing here touches a file or reads the time. The costs are
//! measured by the source, so which quads are held can differ between runs, never what a quad holds.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::device::Device;
use super::repeat::{Image, Repeats};
use super::{Quad, QuadAddress};
use crate::contract::keys::SimKey;
use crate::contract::sim_config::SimConfig;
use crate::field::{Outcome, Record};
use crate::field_service::Body;
use crate::uniform_echo::Echo;

/// What a cached quad is: the sim key it was computed under, its quad and its resolution.
#[derive(Clone, Debug, PartialEq)]
pub struct QuadKey {
    /// The anchor's sim key.
    pub sim: SimKey,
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
        let address = keyed_address(
            Repeats::of_sim(anchor).image(quad.address),
            quad.address,
            copy,
        );
        Self {
            sim: SimKey::of(anchor),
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

    /// Whether `other` names the same cache entry: the same quad of the same picture, made the same way, at the same
    /// landing. [`QuadKey::checkered`] is not compared.
    pub fn same_entry(&self, other: &QuadKey) -> bool {
        self.landing == other.landing && self.parts() == other.parts()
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

/// What a quad took to compute, in milliseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cost {
    /// The job that delivered it.
    pub job_ms: f64,
    /// The jobs before that one, which marched the quad from `t = 0` to the landing it went on from; 0 where the job
    /// marched from 0.
    pub before_ms: f64,
}

impl Cost {
    /// The cost of a quad one job marched from `t = 0`.
    pub fn from_zero(job_ms: f64) -> Self {
        Self {
            job_ms,
            before_ms: 0.0,
        }
    }

    /// What marching the quad from `t = 0` to its landing took: what its eviction would spend again. Don't weigh the
    /// job alone: a quad that went on by one landing to a deep `t` took one landing's time and would cost them all.
    pub fn rebuild_ms(&self) -> f64 {
        let ms = |x: f64| if x.is_finite() { x.max(0.0) } else { 0.0 };
        ms(self.before_ms) + ms(self.job_ms)
    }
}

struct Entry {
    key: QuadKey,
    body: Body,
    bytes: usize,
    cost: Cost,
    /// The clock at its last use plus what rebuilding it takes ([the module](self)).
    resistance: f64,
    pinned: bool,
}

/// The bytes a body holds: its samples' outcomes and, where it has them, their stored records and interval steps, and
/// its march's uniforms.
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
    let steps = match body {
        Body::Stored(s) => s.steps.as_ref().map_or(0, Vec::len),
        Body::Outcomes { .. } => 0,
    };
    let echo = match body {
        Body::Stored(s) => s.echo.as_ref().map_or(0, |_| size_of::<Echo>()),
        Body::Outcomes { .. } => 0,
    };
    samples
        .saturating_mul(per)
        .saturating_add(steps.saturating_mul(size_of::<u32>()))
        .saturating_add(echo)
}

/// The bytes a whole `n × n` quad with records holds in the cache: what [`QuadCache::budget`] is divided by to say how many
/// quads fit.
pub fn quad_bytes(n: usize) -> usize {
    n.saturating_mul(n)
        .saturating_mul(size_of::<Outcome>() + size_of::<Record>() + size_of::<u32>())
        .saturating_add(size_of::<Echo>())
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
    /// Eviction weighs the last job alone, not the march from `t = 0` before it.
    IgnoreDepth,
    /// The clock stands still: a dear quad never ages.
    NoAging,
    /// The index is not by the sim key: a lookup compares every map's quad at the address.
    SearchesTheAddress,
    /// Releasing the pins walks every quad held.
    UnpinsByWalking,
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

/// What the index is by: the sim key's hash and the parts of a key that are quick to hash. A lookup compares whole keys
/// only among the entries that share them. Don't leave the sim key out: every map kept of one view has a quad at the
/// same address, and each of a frame's lookups would compare them all.
type Slot = (u64, QuadAddress, usize, u32, Option<u32>);

/// The cache ([the module](self)).
pub struct QuadCache {
    /// Each entry under the count of its last use, so the least recently used is first.
    entries: BTreeMap<u64, Entry>,
    /// The entries' places by [`slot`]. Don't look a key up by walking the entries: a frame looks up hundreds, and a
    /// budget of gigabytes holds thousands.
    index: HashMap<Slot, Vec<u64>>,
    /// The next use's count.
    uses: u64,
    /// The pinned entries' places, so releasing them walks no others.
    pinned: BTreeSet<u64>,
    /// [`QuadCache::visited`].
    visited: Cell<u64>,
    bytes: usize,
    /// Of them, the pinned entries'.
    pinned_bytes: usize,
    evicted: u64,
    budget: usize,
    /// The highest resistance evicted so far.
    clock: f64,
    #[cfg(feature = "controls")]
    fault: Option<Fault>,
}

/// A cache with no budget, which never evicts.
impl Default for QuadCache {
    fn default() -> Self {
        Self::with_budget(usize::MAX)
    }
}

impl QuadCache {
    /// A cache holding up to `budget` bytes.
    pub fn with_budget(budget: usize) -> Self {
        Self {
            entries: BTreeMap::new(),
            index: HashMap::new(),
            uses: 0,
            pinned: BTreeSet::new(),
            visited: Cell::new(0),
            bytes: 0,
            pinned_bytes: 0,
            evicted: 0,
            budget,
            clock: 0.0,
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

    fn slot(&self, key: &QuadKey) -> Slot {
        #[cfg(feature = "controls")]
        let sim = if self.fault(Fault::SearchesTheAddress) {
            0
        } else {
            key.sim.hash()
        };
        #[cfg(not(feature = "controls"))]
        let sim = key.sim.hash();
        (sim, key.address, key.n, key.copy, key.landing)
    }

    /// Whether a lookup compares every entry: under a fault that leaves out a part of the key the index is by.
    #[cfg(feature = "controls")]
    fn unindexed(&self) -> bool {
        matches!(
            self.fault,
            Some(
                Fault::IgnoreSim
                    | Fault::IgnoreAddress
                    | Fault::IgnoreN
                    | Fault::IgnoreCopy
                    | Fault::IgnoreLanding
            )
        )
    }

    #[cfg(not(feature = "controls"))]
    fn unindexed(&self) -> bool {
        false
    }

    fn position(&self, key: &QuadKey) -> Option<u64> {
        if self.unindexed() {
            return self
                .entries
                .iter()
                .find(|(_, e)| self.matches(e, key))
                .map(|(at, _)| *at);
        }
        self.index.get(&self.slot(key))?.iter().copied().find(|at| {
            self.visit(1);
            self.matches(&self.entries[at], key)
        })
    }

    fn visit(&self, quads: usize) {
        self.visited.set(self.visited.get() + quads as u64);
    }

    /// The quads visited so far by lookups, which compare them with a key, and by [`QuadCache::unpin_all`]: a frame's
    /// work on the cache, as a count.
    pub fn visited(&self) -> u64 {
        self.visited.get()
    }

    /// Puts `entry` in as the most recently used.
    fn put(&mut self, entry: Entry) -> u64 {
        let at = self.uses;
        self.uses += 1;
        self.bytes += entry.bytes;
        if entry.pinned {
            self.pinned_bytes += entry.bytes;
            self.pinned.insert(at);
        }
        self.index
            .entry(self.slot(&entry.key))
            .or_default()
            .push(at);
        self.entries.insert(at, entry);
        at
    }

    /// Takes the entry at `at` out.
    fn take(&mut self, at: u64) -> Option<Entry> {
        let entry = self.entries.remove(&at)?;
        self.bytes -= entry.bytes;
        if entry.pinned {
            self.pinned_bytes -= entry.bytes;
            self.pinned.remove(&at);
        }
        let of = self.slot(&entry.key);
        if let Some(places) = self.index.get_mut(&of) {
            places.retain(|p| *p != at);
            if places.is_empty() {
                self.index.remove(&of);
            }
        }
        Some(entry)
    }

    /// The body of the quad `key` names, which becomes the most recently used; `None` where it is not held.
    pub fn get(&mut self, key: &QuadKey) -> Option<&Body> {
        let mut at = self.position(key)?;
        if !self.touch_fault() {
            let mut entry = self.take(at)?;
            entry.resistance = self.resistance(&entry.cost);
            at = self.put(entry);
        }
        Some(&self.entries[&at].body)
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
        self.position(key).map(|at| &self.entries[&at].body)
    }

    /// The key the quad `key` names is held under: its flavour ([`QuadKey::checkered`]) the body's, whatever `key`'s.
    pub fn held_key(&self, key: &QuadKey) -> Option<&QuadKey> {
        self.position(key).map(|at| &self.entries[&at].key)
    }

    /// Whether the quad `key` names is held as `key`'s own flavour.
    pub fn holds(&self, key: &QuadKey) -> bool {
        self.held_key(key)
            .is_some_and(|held| held.checkered == key.checkered)
    }

    /// Drops the quad `key` names: whether it was held.
    pub fn remove(&mut self, key: &QuadKey) -> bool {
        self.position(key).and_then(|at| self.take(at)).is_some()
    }

    /// Whether the quad `key` names is held, with no change of its recency.
    pub fn contains(&self, key: &QuadKey) -> bool {
        self.position(key).is_some()
    }

    /// [`QuadCache::insert_costed`] for a quad whose cost is not known: it is taken as free to compute again.
    pub fn insert(&mut self, key: QuadKey, body: Body) -> bool {
        self.insert_costed(key, body, Cost::default())
    }

    /// Keeps `body`, which took `cost` to compute, as the quad `key` names, in place of any the key already had, and
    /// evicts the quads of least resistance until the budget holds ([the module](self)). Whether it was kept: not where
    /// it is not `n × n` samples (a pass that did not finish) or is larger than the budget.
    pub fn insert_costed(&mut self, key: QuadKey, body: Body, cost: Cost) -> bool {
        let whole = is_whole(&body, key.n) || self.store_partial();
        let bytes = body_bytes(&body);
        if !whole || bytes > self.budget {
            return false;
        }
        let old = self.position(&key).and_then(|at| self.take(at));
        let entry = Entry {
            resistance: self.resistance(&cost),
            key,
            body,
            bytes,
            cost,
            pinned: old.is_some_and(|old| old.pinned),
        };
        let newest = self.put(entry);
        self.evict_to(self.budget, Some(newest));
        true
    }

    /// Evicts the unpinned quads of least resistance until at most `bytes` are held or only pinned quads are left: how
    /// many went.
    pub fn reclaim(&mut self, bytes: usize) -> usize {
        self.evict_to(bytes, None)
    }

    /// [`QuadCache::reclaim`], never taking the entry at `spare`.
    fn evict_to(&mut self, bytes: usize, spare: Option<u64>) -> usize {
        // An insert mostly takes one. More are taken from one sorted list, since no eviction changes another's
        // resistance: don't look for each anew, which walks the whole cache once a quad on the frame's thread.
        let mut rest: Option<std::vec::IntoIter<u64>> = None;
        let mut gone = 0;
        while self.bytes > bytes {
            let next = if gone == 0 {
                self.victim(spare)
            } else {
                rest.get_or_insert_with(|| self.victims(spare).into_iter())
                    .next()
            };
            let Some(victim) = next.and_then(|at| self.take(at)) else {
                break;
            };
            gone += 1;
            self.evicted += 1;
            if !self.no_aging() {
                self.clock = self.clock.max(victim.resistance);
            }
        }
        gone
    }

    /// Moves the budget. Nothing is evicted until the next insert or [`QuadCache::reclaim`].
    pub fn set_budget(&mut self, budget: usize) {
        self.budget = budget;
    }

    /// The resistance of a quad of `cost` used now.
    fn resistance(&self, cost: &Cost) -> f64 {
        #[cfg(feature = "controls")]
        match self.fault {
            Some(Fault::IgnoreCost) => return self.clock,
            Some(Fault::IgnoreDepth) => return self.clock + cost.job_ms,
            _ => {}
        }
        self.clock + cost.rebuild_ms()
    }

    /// The entry to evict: the unpinned one, not `spare`, of least resistance; the least recent of a tie. `None` where
    /// every other quad is pinned.
    fn victim(&self, spare: Option<u64>) -> Option<u64> {
        let mut others = self.entries.iter().filter(|(at, _)| Some(**at) != spare);
        if self.evict_newest() {
            return others.next_back().map(|(at, _)| *at);
        }
        let ignore_pins = self.ignores_pins();
        others
            .filter(|(_, e)| ignore_pins || !e.pinned)
            .min_by(|(a, x), (b, y)| x.resistance.total_cmp(&y.resistance).then(a.cmp(b)))
            .map(|(at, _)| *at)
    }

    /// Every entry [`QuadCache::victim`] would give in turn, in its order.
    fn victims(&self, spare: Option<u64>) -> Vec<u64> {
        let ignore_pins = self.ignores_pins();
        let mut order: Vec<(f64, u64)> = self
            .entries
            .iter()
            .filter(|(at, e)| Some(**at) != spare && (ignore_pins || !e.pinned))
            .map(|(at, e)| (e.resistance, *at))
            .collect();
        order.sort_unstable_by(|(x, a), (y, b)| x.total_cmp(y).then(a.cmp(b)));
        order.into_iter().map(|(_, at)| at).collect()
    }

    /// Pins the quad `key` names so it is never evicted: whether it is held.
    pub fn pin(&mut self, key: &QuadKey) -> bool {
        let Some(at) = self.position(key) else {
            return false;
        };
        if self.pinned.insert(at) {
            let entry = self.entries.get_mut(&at).expect("a held quad");
            entry.pinned = true;
            self.pinned_bytes += entry.bytes;
        }
        true
    }

    /// Releases every pin.
    pub fn unpin_all(&mut self) {
        #[cfg(feature = "controls")]
        if self.fault(Fault::UnpinsByWalking) {
            self.visit(self.entries.values().filter(|e| !e.pinned).count());
        }
        self.visit(self.pinned.len());
        for at in std::mem::take(&mut self.pinned) {
            self.entries.get_mut(&at).expect("a held quad").pinned = false;
        }
        self.pinned_bytes = 0;
    }

    /// The pinned quads, least recently used first.
    pub fn pinned(&self) -> impl Iterator<Item = &QuadKey> {
        self.pinned.iter().map(|at| &self.entries[at].key)
    }

    /// What the quad `key` names took to compute; `None` where it is not held.
    pub fn cost(&self, key: &QuadKey) -> Option<Cost> {
        self.position(key).map(|at| self.entries[&at].cost)
    }

    /// Whether the quad `key` names is held and pinned.
    pub fn is_pinned(&self, key: &QuadKey) -> bool {
        self.position(key)
            .is_some_and(|at| self.entries[&at].pinned)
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

    /// The coarsest held quad that contains the one `key` names.
    pub fn coarsest_ancestor(&self, key: &QuadKey) -> Option<QuadAddress> {
        let mut at = key.clone();
        let mut coarsest = None;
        while let Some(up) = at.address.parent() {
            at.address = up;
            if self.contains(&at) {
                coarsest = Some(up);
            }
        }
        coarsest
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
    fn no_aging(&self) -> bool {
        self.fault(Fault::NoAging)
    }

    #[cfg(not(feature = "controls"))]
    fn no_aging(&self) -> bool {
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

    /// The bytes held: past [`QuadCache::budget`] only where the pinned quads are.
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// The bytes an eviction could give back: the unpinned quads'.
    pub fn evictable(&self) -> usize {
        self.bytes - self.pinned_bytes
    }

    /// The quads evicted so far, by an insert at the budget or a reclaim.
    pub fn evicted(&self) -> u64 {
        self.evicted
    }

    /// The byte budget.
    pub fn budget(&self) -> usize {
        self.budget
    }

    /// The quads held, least recently used first.
    pub fn keys(&self) -> impl DoubleEndedIterator<Item = &QuadKey> {
        self.entries.values().map(|e| &e.key)
    }
}
