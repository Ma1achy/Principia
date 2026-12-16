//! The time-axis row store: a column's boundary states, kept so that a pan or zoom of the time window re-reads rather
//! than re-integrates, and bounded so that it never grows into a history buffer.
//!
//! A row reads the state at the latest boundary at or before its time (its integer boundary index), so a column's rows
//! are keyed by boundary and rows that floor to one boundary share one entry. The store holds at most `cap` entries
//! (the ceiling `K`, the visible row count by default). The **required set** is the boundaries the window's rows read;
//! an entry outside it goes first when the store is full, the least recently read first, so a required boundary is never
//! evicted while one outside the set remains. Don't evict by age alone: a pan would then drop the rows on screen and
//! re-integrate the column from `t = 0` to get them back.

use std::collections::BTreeMap;

use crate::field::dispatch::{Batch, Dispatch, Lanes, Poll, SlotBuffers};
use crate::field::record::{retick, Grid};
use crate::field::{ColumnRefused, FieldError, Marcher, Outcome, Record};

/// The window asks for more distinct boundaries than the store may hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Overfull {
    /// The distinct boundaries asked for.
    pub required: usize,
    /// The store's ceiling.
    pub cap: usize,
}

/// Boundary states by boundary index, at most `cap` of them.
#[derive(Clone, Debug)]
pub struct RowStore<V> {
    cap: usize,
    held: BTreeMap<u32, (u64, V)>,
    required: Vec<u32>,
    front: u32,
    tick: u64,
}

impl<V> RowStore<V> {
    /// An empty store holding at most `cap` entries.
    pub fn new(cap: usize) -> Self {
        Self {
            cap,
            held: BTreeMap::new(),
            required: Vec::new(),
            front: 0,
            tick: 0,
        }
    }

    /// How many entries are held.
    pub fn len(&self) -> usize {
        self.held.len()
    }

    /// Whether no entry is held.
    pub fn is_empty(&self) -> bool {
        self.held.is_empty()
    }

    /// The ceiling.
    pub fn cap(&self) -> usize {
        self.cap
    }

    /// The highest boundary the column's march has reached: the front.
    pub fn front(&self) -> u32 {
        self.front
    }

    /// The required set, ascending.
    pub fn required(&self) -> &[u32] {
        &self.required
    }

    /// Whether boundary `k` is held.
    pub fn holds(&self, k: u32) -> bool {
        self.held.contains_key(&k)
    }

    /// The boundaries held, ascending.
    pub fn keys(&self) -> Vec<u32> {
        self.held.keys().copied().collect()
    }

    /// The window now reads `boundaries`, ascending and distinct. Entries are kept; those outside the set become the
    /// first to go. Refused, changing nothing, when the set is above the ceiling.
    pub fn require(&mut self, boundaries: &[u32]) -> Result<(), Overfull> {
        if boundaries.len() > self.cap {
            return Err(Overfull {
                required: boundaries.len(),
                cap: self.cap,
            });
        }
        debug_assert!(
            boundaries.windows(2).all(|w| w[0] < w[1]),
            "the required boundaries are ascending and distinct"
        );
        self.required = boundaries.to_vec();
        Ok(())
    }

    /// The required boundaries at or below the front that are not held: their rows are "arriving" until a march puts
    /// them back.
    pub fn arriving(&self) -> Vec<u32> {
        self.required
            .iter()
            .copied()
            .filter(|&k| k <= self.front && !self.holds(k))
            .collect()
    }

    /// The required boundaries not held, whether or not the march has reached them.
    pub fn missing(&self) -> Vec<u32> {
        self.required
            .iter()
            .copied()
            .filter(|&k| !self.holds(k))
            .collect()
    }

    /// Boundary `k`'s entry, which counts as read now.
    pub fn get(&mut self, k: u32) -> Option<&V> {
        self.tick += 1;
        let tick = self.tick;
        self.held.get_mut(&k).map(|e| {
            e.0 = tick;
            &e.1
        })
    }

    /// Stores boundary `k`'s state, which the march has just crossed. At the ceiling the least recently read entry
    /// outside the required set goes; one required boundary is never dropped for another, and a boundary outside the
    /// set is not stored when nothing outside the set is left to drop. Whether `k` is held after.
    pub fn put(&mut self, k: u32, v: V) -> bool {
        self.tick += 1;
        self.front = self.front.max(k);
        if let Some(e) = self.held.get_mut(&k) {
            *e = (self.tick, v);
            return true;
        }
        if self.held.len() >= self.cap {
            let required = &self.required;
            let victim = self
                .held
                .iter()
                .filter(|(key, _)| required.binary_search(key).is_err())
                .min_by_key(|(_, (tick, _))| *tick)
                .map(|(key, _)| *key);
            match victim {
                Some(key) => {
                    self.held.remove(&key);
                }
                None => return false,
            }
        }
        self.held.insert(k, (self.tick, v));
        true
    }

    /// The march has stood on boundary `k` without a state to keep there.
    pub fn reach(&mut self, k: u32) {
        self.front = self.front.max(k);
    }

    /// Each held entry changed in place by `f`, its place in the store kept.
    pub fn update(&mut self, mut f: impl FnMut(&mut V)) {
        for (_, v) in self.held.values_mut() {
            f(v);
        }
    }

    /// Everything dropped and the front back at 0: a new run.
    pub fn clear(&mut self) {
        self.held.clear();
        self.front = 0;
    }
}

/// A row as a reader sees it.
#[derive(Debug, PartialEq)]
pub enum Row<'a> {
    /// The row's own boundary's record.
    Ready(&'a (Outcome, Record)),
    /// The record is not held yet: the column is marching to it.
    Arriving,
}

/// One column of a time-axis chart: its march and its row store.
pub struct Column {
    index: usize,
    slots: SlotBuffers,
    store: RowStore<(Outcome, Record)>,
    /// The boundary the march stands on, once begun.
    at: Option<u32>,
    /// The grid the held entries were marched on, once the column has marched.
    grid: Option<Grid>,
}

impl Column {
    /// Column `index` of the field, holding at most `cap` boundary states.
    pub fn new(index: usize, cap: usize) -> Self {
        Self {
            index,
            slots: SlotBuffers::new(1, 1),
            store: RowStore::new(cap),
            at: None,
            grid: None,
        }
    }

    /// The store, for its counts.
    pub fn store(&self) -> &RowStore<(Outcome, Record)> {
        &self.store
    }

    /// The window now reads `boundaries` (ascending, distinct).
    pub fn window(&mut self, boundaries: &[u32]) -> Result<(), Overfull> {
        self.store.require(boundaries)
    }

    /// Row `k` as it reads now.
    pub fn row(&mut self, k: u32) -> Row<'_> {
        match self.store.get(k) {
            Some(record) => Row::Ready(record),
            None => Row::Arriving,
        }
    }

    /// The march after the field's horizon changed, `marcher` being the new one. A higher top on the same grid, its
    /// tick at most stretched once from `dt_step`, goes on from the front with every entry kept, their event ticks
    /// moved to the new tick ([`crate::field::record::retick`]); anything else is a new run, empty.
    pub fn retarget(&mut self, marcher: &Marcher) {
        let to = *marcher.grid();
        match self.slots.raise_top(0, &to) {
            Ok(()) | Err(ColumnRefused::NotMarching) => {}
            Err(_) => return self.reset(),
        }
        // Checked whatever the tick: a settled slot takes any raise, so a grid on another `Δ_sync` at the same tick would
        // otherwise keep rows indexed by the old grid's landings.
        if let Some(from) = self.grid {
            if !from.raised_to(&to) {
                return self.reset();
            }
            if from.values.tick != to.values.tick {
                self.store
                    .update(|(_, record)| record.sim = retick(record.sim, &from, &to));
            }
        }
        self.grid = Some(to);
    }

    /// The boundary the march stands on: 0 before it has begun or after a restart.
    pub fn stands(&self) -> u32 {
        self.slots.boundary(0)
    }

    /// A new run: the store and the march dropped.
    pub fn reset(&mut self) {
        self.store.clear();
        self.slots = SlotBuffers::new(1, 1);
        self.at = None;
        self.grid = None;
    }

    /// Marches the column `work` steps toward the required boundaries it does not hold: from where it stands when they
    /// are ahead of it, from `t = 0` when one is behind it (every held entry kept). Done when all are held.
    pub fn poll(&mut self, marcher: &Marcher, work: u32) -> Result<Poll, FieldError> {
        let missing = self.store.missing();
        let Some(&first) = missing.first() else {
            return Ok(Poll::Done);
        };
        // The march may stand past the last row taken (a poll that ran out of work part-way), so the restart test reads
        // the slot's own boundary as well: comparing with the rows taken alone leaves a refused request.
        self.grid = Some(*marcher.grid());
        let stands = self.at.map(|at| at.max(self.slots.boundary(0)));
        if stands.is_none_or(|at| first < at) {
            let (slot, descriptor) = marcher.begin(self.index, 0)?;
            self.slots.put(0, slot, descriptor);
            self.at = Some(0);
        }
        self.slots
            .want(0, &missing)
            .map_err(|e| FieldError::Shape(format!("rows refused: {e:?}")))?;
        let batch = Batch {
            marcher,
            cancel: None,
        };
        Lanes::inline().advance(&batch, &self.slots, work)?;
        for (row, outcome, record) in self.slots.take(0) {
            self.at = Some(self.at.map_or(row, |a| a.max(row)));
            self.store.put(row, (outcome, record));
        }
        Ok(if self.store.missing().is_empty() {
            Poll::Done
        } else {
            Poll::More
        })
    }
}
