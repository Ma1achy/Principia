//! The persistent frontier: the planner's queue of wanted quads, kept across frames and updated only where it changed.
//!
//! **Stored and derived.** A quad's priority (`P_quad`, [`planner::score`]) is a physics term, `w_c·P_complexity`,
//! which changes only when the tree is decided again, and the camera's terms (`P_visible`, `P_focus`, and the distance
//! from the view's centre its ties are broken on), which change on every frame the camera moves. The frontier stores
//! the physics term on its entry and derives the camera's at query time, so a pan or a zoom touches no entry.
//! `P_complexity` is the share of unresolved footprints over the quad in the quad it was split from: it is not read
//! relative to the screen, so a zoom re-scores nothing either.
//!
//! **Bands, not a heap.** Entries are bucketed by the binary exponent of their complexity ([`band_of`]): log-spaced, so
//! a frontier whose complexities span orders of magnitude does not pile into one band, and exact, with no logarithm.
//! An entry is re-bucketed only when a change of its complexity crosses a band ([`Frontier::reprioritise`]).
//!
//! **The failure mode is staleness, and it is invisible.** A quad high in the queue on a priority it no longer has
//! looks exactly like a wrong criterion. So [`Frontier::agrees`] compares the frontier's order with
//! [`planner::rank`], the from-scratch path, run on the planner's own inputs and never on the frontier's entries: a
//! rebuild from the entries would agree with a missed update. The from-scratch path is the reference and stays.
//!
//! **The bounded walk** ([`Frontier::top_k_bounded`]) takes the top `k` walking bands from the highest and stops once
//! no lower band can reach the `k`-th score, and says how many entries it scored. `P_quad` is a sum, not prin-rs's
//! product of a stored term and a factor in `[0, 1]`: the camera's terms add at most `w_v` and the focus's weight
//! ([`planner::priority_bound`]), so a band can contend while its bound with them added reaches the `k`-th score.
//!
//! The plan is unclear here; chose to order the whole frontier each frame, since the planner reads every rank.

use std::collections::{BTreeMap, HashMap};

use super::planner::{self, Camera, Ranked, Settings, Wanted};
use super::QuadAddress;

/// The band of a complexity: its binary exponent, so a band holds `[2^(b−1), 2^b)`. Monotone: a higher complexity
/// never lands in a lower band. Zero and below share the bottom band. `NaN` goes to the top: [`planner::by_rank`]
/// orders a `NaN` priority first, and a walk that met it last would stop before it.
pub fn band_of(complexity: f64) -> i32 {
    if complexity.is_nan() || complexity == f64::INFINITY {
        return i32::MAX;
    }
    if complexity <= 0.0 {
        return i32::MIN;
    }
    libm::frexp(complexity).1
}

/// The least complexity above every one in band `b`: `2^b`, `None` for the top band (it holds `NaN` and `+∞`) and the
/// bottom band's is 0.
fn band_ceiling(b: i32) -> Option<f64> {
    match b {
        i32::MAX => None,
        i32::MIN => Some(0.0),
        b => Some(libm::ldexp(1.0, b)),
    }
}

/// What one update did to the frontier.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// Quads that entered.
    pub inserted: usize,
    /// Quads that left.
    pub removed: usize,
    /// Quads whose stored term changed.
    pub reprioritised: usize,
    /// Of those, the ones that moved band.
    pub rebanded: usize,
}

impl Changes {
    /// Whether the update touched no entry.
    pub fn none(&self) -> bool {
        self.inserted == 0 && self.removed == 0 && self.reprioritised == 0
    }
}

/// The frontier, bucketed by band.
#[derive(Clone, Debug, Default)]
pub struct Frontier {
    /// Each band's entries, in no order: a quad and its stored `P_complexity`.
    bands: BTreeMap<i32, Vec<Wanted>>,
    /// Where each quad sits: its band and its slot there. Every lookup and update goes through it: don't search a
    /// band for an address, since a tree update reads every retained entry and a band can hold most of them.
    at: HashMap<QuadAddress, (i32, usize)>,
    /// Entries examined by lookups, so a test can count them.
    #[cfg(test)]
    probes: std::cell::Cell<u64>,
    /// Look addresses up by searching their band, so a test's control can count the quadratic path.
    #[cfg(test)]
    scan: bool,
}

impl Frontier {
    /// An empty frontier.
    pub fn new() -> Self {
        Self::default()
    }

    /// The quads held.
    pub fn len(&self) -> usize {
        self.at.len()
    }

    /// Whether none is held.
    pub fn is_empty(&self) -> bool {
        self.at.is_empty()
    }

    /// Whether `address` is held.
    pub fn contains(&self, address: QuadAddress) -> bool {
        self.at.contains_key(&address)
    }

    /// The band and slot of `address`, if held.
    fn slot(&self, address: QuadAddress) -> Option<(i32, usize)> {
        let (b, i) = *self.at.get(&address)?;
        #[cfg(test)]
        {
            if self.scan {
                let band = &self.bands[&b];
                let found = band.iter().position(|w| w.address == address);
                self.probes
                    .set(self.probes.get() + found.map_or(band.len(), |j| j + 1) as u64);
                return found.map(|j| (b, j));
            }
            self.probes.set(self.probes.get() + 1);
        }
        Some((b, i))
    }

    /// The stored complexity of `address`, if held.
    pub fn complexity(&self, address: QuadAddress) -> Option<f64> {
        let (b, i) = self.slot(address)?;
        Some(self.bands[&b][i].complexity)
    }

    /// Adds `wanted`, or replaces its entry.
    pub fn insert(&mut self, wanted: Wanted) {
        self.remove(wanted.address);
        let b = band_of(wanted.complexity);
        let band = self.bands.entry(b).or_default();
        band.push(wanted);
        self.at.insert(wanted.address, (b, band.len() - 1));
    }

    /// Drops `address`; whether it was held.
    pub fn remove(&mut self, address: QuadAddress) -> bool {
        let Some((b, i)) = self.slot(address) else {
            return false;
        };
        self.at.remove(&address);
        let band = self.bands.get_mut(&b).expect("an indexed band is held");
        band.swap_remove(i);
        if let Some(moved) = band.get(i) {
            self.at.insert(moved.address, (b, i));
        }
        if band.is_empty() {
            self.bands.remove(&b);
        }
        true
    }

    /// Sets the stored term of a held quad, re-bucketing it only where the band changed; adds it where not held.
    /// Returns whether it moved band (an insert counts as a move).
    pub fn reprioritise(&mut self, wanted: Wanted) -> bool {
        match self.slot(wanted.address) {
            Some((b, i)) if b == band_of(wanted.complexity) => {
                self.bands.get_mut(&b).expect("an indexed band is held")[i].complexity =
                    wanted.complexity;
                false
            }
            _ => {
                self.insert(wanted);
                true
            }
        }
    }

    /// Brings the frontier to `wanted`: a quad no longer wanted leaves, a new one enters, one whose stored term changed
    /// is reprioritised; every other entry is untouched. Called when the tree is decided again, never because the camera
    /// moved: the camera's terms are not stored.
    pub fn follow(&mut self, wanted: &[Wanted]) -> Changes {
        let mut changes = Changes::default();
        let now: HashMap<QuadAddress, f64> =
            wanted.iter().map(|w| (w.address, w.complexity)).collect();
        let gone: Vec<QuadAddress> = self
            .at
            .keys()
            .filter(|a| !now.contains_key(a))
            .copied()
            .collect();
        for a in gone {
            self.remove(a);
            changes.removed += 1;
        }
        for (&address, &complexity) in &now {
            let w = Wanted {
                address,
                complexity,
            };
            match self.complexity(address) {
                None => {
                    self.insert(w);
                    changes.inserted += 1;
                }
                // Bitwise: a stored term that moved by an ulp is a different priority.
                Some(c) if c.to_bits() != complexity.to_bits() => {
                    changes.reprioritised += 1;
                    changes.rebanded += usize::from(self.reprioritise(w));
                }
                Some(_) => {}
            }
        }
        changes
    }

    /// Entries examined by lookups since the last call.
    #[cfg(test)]
    pub(crate) fn take_probes(&self) -> u64 {
        self.probes.take()
    }

    /// This frontier looking addresses up by searching their band.
    #[cfg(test)]
    #[cfg_attr(not(feature = "controls"), allow(dead_code))]
    pub(crate) fn scanning(mut self) -> Self {
        self.scan = true;
        self
    }

    /// Every entry, in no order.
    pub fn entries(&self) -> Vec<Wanted> {
        self.bands.values().flatten().copied().collect()
    }

    /// Entries per band, highest band first: what decides whether the bands earn their place.
    pub fn histogram(&self) -> Vec<(i32, usize)> {
        self.bands
            .iter()
            .rev()
            .map(|(b, v)| (*b, v.len()))
            .collect()
    }

    /// The whole frontier in the queue's order: each entry's stored term with the camera's derived now
    /// ([`planner::score`]), sorted by [`planner::by_rank`].
    pub fn order(&self, camera: &Camera, settings: &Settings) -> Vec<Ranked> {
        self.order_by(camera, settings, &planner::by_rank)
    }

    /// [`Self::order`] sorted by `cmp`, so a test's control can drop a tie-break.
    pub(crate) fn order_by(
        &self,
        camera: &Camera,
        settings: &Settings,
        cmp: &dyn Fn(&Ranked, &Ranked) -> std::cmp::Ordering,
    ) -> Vec<Ranked> {
        let mut out: Vec<Ranked> = self
            .bands
            .values()
            .rev()
            .flatten()
            .map(|w| planner::score(camera, settings, w))
            .collect();
        out.sort_by(cmp);
        out
    }

    /// The top `k` in the queue's order, walking bands from the highest and stopping once no lower band can contend;
    /// with the number of entries scored. Exact: every entry of band `b` scores at most
    /// [`planner::priority_bound`] of `2^b`, and the walk stops only when the `k`-th score is strictly above that (a
    /// score equal to it could still win its tie). Where no bound holds, every band is walked.
    pub fn top_k_bounded(
        &self,
        k: usize,
        camera: &Camera,
        settings: &Settings,
    ) -> (Vec<Ranked>, usize) {
        self.top_k_walk(k, camera, settings, &|c| {
            planner::priority_bound(settings, c)
        })
    }

    /// [`Self::top_k_bounded`] with the band bound `bound` of a band's ceiling complexity, so a test's control can
    /// leave the camera's terms out of it.
    pub(crate) fn top_k_walk(
        &self,
        k: usize,
        camera: &Camera,
        settings: &Settings,
        bound: &dyn Fn(f64) -> Option<f64>,
    ) -> (Vec<Ranked>, usize) {
        if k == 0 {
            return (Vec::new(), 0);
        }
        let mut best: Vec<Ranked> = Vec::with_capacity(k + 1);
        let mut scanned = 0;
        for (&b, band) in self.bands.iter().rev() {
            if best.len() >= k {
                let ceiling = band_ceiling(b).and_then(bound);
                if ceiling.is_some_and(|top| best[k - 1].priority > top) {
                    break;
                }
            }
            for w in band {
                scanned += 1;
                best.push(planner::score(camera, settings, w));
            }
            best.sort_by(planner::by_rank);
            best.truncate(k);
        }
        (best, scanned)
    }

    /// The staleness check: whether the frontier's order is, entry for entry and bit for bit, the order
    /// [`planner::rank`] builds from scratch from `truth`, the wanted quads as the planner's inputs give them now (never
    /// the frontier's own entries).
    pub fn agrees(&self, camera: &Camera, settings: &Settings, truth: &[Wanted]) -> bool {
        same_order(
            &self.order(camera, settings),
            &planner::rank(camera, settings, truth),
        )
    }
}

/// Whether two orders are the same quads in the same places with the same priorities, to the bit.
pub fn same_order(a: &[Ranked], b: &[Ranked]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            x.wanted.address == y.wanted.address
                && x.wanted.complexity.to_bits() == y.wanted.complexity.to_bits()
                && x.priority.to_bits() == y.priority.to_bits()
        })
}
