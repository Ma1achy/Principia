//! The quad cache's eviction by resistance, and what the pins hold (`engine::quadtree::{cache, pins}`). Pass criteria,
//! written before the runs:
//!
//! - `evict_pinned_survive`: of two quads whose last jobs took the same time, used at one time, the one marched on to a
//!   later landing (4 ms before its last job) outlives the shallower one, though it is the older; and a pinned quad free
//!   to compute outlives both. Control: the march before the last job left out.
//! - `evict_cheaper_first`: with two quads used at one clock, 10 ms and 1 ms, the 1 ms one goes first in either order of
//!   arrival; with equal costs the older goes. Control: costs ignored.
//! - `evict_dear_quads_age`: a 10 ms quad nobody uses, in a cache of three, is still held after 4 inserts of 1 ms quads
//!   and gone after 40. Control: a clock that stands still, which holds it for ever.
//! - `evict_keeps_ancestors`: with the view's draws and its baseline chain pinned, after 1000 inserts of dearer quads
//!   every cell of the view is still drawn, from itself or a held ancestor, and every quad of the chain is held; and of
//!   two unpinned quads the one of less resistance goes first, whichever is the deeper. Control: pins ignored.
//! - `baseline_chain_ends_at_two_by_two`: the chain of a 5 × 3 cover is the cover and the levels above it up to the
//!   first at most 2 × 2, across a dyadic line as anywhere, past the root's level as below it. Controls: the cover
//!   alone; a chain one level longer.
//! - `kept_maps_cost_a_frame_nothing`: with 400 maps kept of one view, each quad at the same addresses, a frame's work on
//!   the cache (its pins released and taken, its quads looked up, as many quads not held looked up) visits exactly the
//!   quads it visits with the view's own map alone, whichever field the maps differ in. Controls: an index that is not by
//!   the sim key; pins released by walking the cache.
//! - `kept_and_dropped_as_ever`: over 4000 scripted steps (quads of 40 maps stored, looked up, dropped, pinned, released
//!   and reclaimed under a budget of 60) the quads held, their order, the pinned ones, the bytes and the evictions are at
//!   every step those of a plain list searched from end to end. Controls: a lookup that does not renew the quad; costs
//!   ignored; pins ignored.
//! - `either_zero_is_one_map`: a map whose fields are `-0.0` is served the quads of the one at `0.0`. Control: a field a
//!   hair off zero.

use std::collections::BTreeSet;

use engine::contract::sim_config::{ChartId, SimConfig, Window};
use engine::field::{Field, FieldError, Outcome};
use engine::field_service::Body;
#[cfg(feature = "controls")]
use engine::quadtree::cache::Fault;
use engine::quadtree::cache::{Cost, QuadCache, QuadKey, Source};
use engine::quadtree::draw::{draw_list, pin_draws};
use engine::quadtree::grid::Grid;
use engine::quadtree::pins::baseline_chain;
use engine::quadtree::{Quad, QuadAddress};
use validation::negative_control;

const N: usize = 4;

fn body() -> Body {
    Body::Outcomes {
        field: Field {
            size: [N; 2],
            outcomes: vec![Outcome::default(); N * N],
        },
        why: FieldError::NoRecords,
    }
}

fn at(level: i32, i: i32, j: i32) -> QuadAddress {
    QuadAddress { level, i, j }
}

fn key(address: QuadAddress) -> QuadKey {
    key_in(&view(), address)
}

fn key_in(map: &SimConfig, address: QuadAddress) -> QuadKey {
    QuadKey::from(map, &Quad { address, n: N }, Source::StandIn)
}

fn view() -> SimConfig {
    let e = |k: usize| core::array::from_fn(|i| if i == k { 1.0f32 } else { 0.0 });
    let slice = engine::first_slice::Quad {
        chart: kernel::chart::Latent {
            z0: [0.0; 8],
            q1: e(0),
            q2: e(1),
        },
        window: Window::SQUARE,
        size: [1, 1],
    };
    slice.sim_key()
}

/// The budget that holds exactly `quads` of [`body`].
fn budget(quads: usize) -> usize {
    quads * N * N * size_of::<Outcome>()
}

type Make<'a> = dyn Fn(usize) -> QuadCache + 'a;

fn check_deeper(make: &Make) {
    let (deep, shallow, held) = (at(3, 0, 0), at(3, 1, 0), at(3, 2, 0));
    let mut cache = make(budget(3));
    let went_on = Cost {
        job_ms: 1.0,
        before_ms: 4.0,
    };
    assert!(cache.insert_costed(key(deep), body(), went_on));
    assert!(cache.insert_costed(key(shallow), body(), Cost::from_zero(1.0)));
    assert!(cache.insert_costed(key(held), body(), Cost::default()));
    assert!(cache.pin(&key(held)));
    assert!(cache.insert_costed(key(at(3, 3, 0)), body(), Cost::from_zero(1.0)));
    assert!(
        cache.contains(&key(deep)) && !cache.contains(&key(shallow)),
        "the deeper quad did not outlive the shallower"
    );
    assert!(cache.contains(&key(held)), "a pinned quad was evicted");
}

#[test]
fn evict_pinned_survive() {
    check_deeper(&QuadCache::with_budget);
}

#[cfg(feature = "controls")]
negative_control!(
    evict_pinned_survive,
    "a cache that weighs the last job alone",
    expected = "the deeper quad did not outlive the shallower",
    check_deeper(&|b| QuadCache::faulty(b, Fault::IgnoreDepth))
);

/// Which of two quads of `ms`, the first inserted first, is evicted by a third.
fn first_out(make: &Make, ms: [f64; 2], addresses: [QuadAddress; 2]) -> usize {
    let mut cache = make(budget(2));
    for (a, ms) in addresses.iter().zip(ms) {
        assert!(cache.insert_costed(key(*a), body(), Cost::from_zero(ms)));
    }
    assert!(cache.insert_costed(key(at(9, 0, 0)), body(), Cost::from_zero(5.0)));
    let gone: Vec<usize> = (0..2)
        .filter(|&k| !cache.contains(&key(addresses[k])))
        .collect();
    assert_eq!(gone.len(), 1, "one quad makes room for one");
    gone[0]
}

fn check_cheaper(make: &Make) {
    let quads = [at(3, 0, 0), at(3, 1, 0)];
    assert_eq!(first_out(make, [1.0, 10.0], quads), 0, "the cheaper stayed");
    assert_eq!(first_out(make, [10.0, 1.0], quads), 1, "the cheaper stayed");
    assert_eq!(first_out(make, [2.0, 2.0], quads), 0, "the older stayed");
}

#[test]
fn evict_cheaper_first() {
    check_cheaper(&QuadCache::with_budget);
}

#[cfg(feature = "controls")]
negative_control!(
    evict_cheaper_first,
    "a cache that ignores cost",
    expected = "the cheaper stayed",
    check_cheaper(&|b| QuadCache::faulty(b, Fault::IgnoreCost))
);

fn check_aging(make: &Make) {
    let dear = at(3, 0, 0);
    let mut cache = make(budget(3));
    assert!(cache.insert_costed(key(dear), body(), Cost::from_zero(10.0)));
    for i in 0..40 {
        if i == 4 {
            assert!(cache.contains(&key(dear)), "the dear quad went at once");
        }
        assert!(cache.insert_costed(key(at(9, i, 0)), body(), Cost::from_zero(1.0)));
    }
    assert!(!cache.contains(&key(dear)), "the dear quad never aged");
}

#[test]
fn evict_dear_quads_age() {
    check_aging(&QuadCache::with_budget);
}

#[cfg(feature = "controls")]
negative_control!(
    evict_dear_quads_age,
    "a clock that stands still",
    expected = "the dear quad never aged",
    check_aging(&|b| QuadCache::faulty(b, Fault::NoAging))
);

fn check_ancestors(make: &Make) {
    // A 5 × 3 view across the root's left edge: half its cells held, the rest drawn from the chain.
    let cells = Grid {
        level: 3,
        first: [-2, 1],
        across: [5, 3],
    }
    .cells();
    let chain = baseline_chain(&cells);
    let mut cache = make(budget(chain.len() + 2));
    for a in chain.iter().filter(|a| a.level < 3 || a.i % 2 == 0) {
        assert!(cache.insert_costed(key(*a), body(), Cost::from_zero(0.1)));
    }
    let draws = draw_list(&cells, &cache, &key);
    assert_eq!(draws.len(), cells.len(), "the view starts drawn");
    pin_draws(&draws, &mut cache, &key);
    let held: Vec<QuadAddress> = chain
        .iter()
        .copied()
        .filter(|a| cache.pin(&key(*a)))
        .collect();
    assert!(held.len() < chain.len(), "some cells are still to compute");
    for i in 0..1000 {
        cache.insert_costed(key(at(9, i, 0)), body(), Cost::from_zero(50.0));
    }
    assert!(
        held.iter().all(|a| cache.contains(&key(*a))),
        "a quad of the chain was evicted"
    );
    assert_eq!(
        draw_list(&cells, &cache, &key).len(),
        cells.len(),
        "a cell of the view is blank"
    );
    let (coarse, fine) = (at(1, 0, 0), at(6, 0, 0));
    assert_eq!(first_out(make, [1.0, 10.0], [coarse, fine]), 0);
    assert_eq!(first_out(make, [1.0, 10.0], [fine, coarse]), 0);
}

#[test]
fn evict_keeps_ancestors() {
    check_ancestors(&QuadCache::with_budget);
}

#[cfg(feature = "controls")]
negative_control!(
    evict_keeps_ancestors,
    "a cache that evicts pinned quads",
    expected = "a quad of the chain was evicted",
    check_ancestors(&|b| QuadCache::faulty(b, Fault::IgnorePins))
);

type Chain = dyn Fn(&[QuadAddress]) -> Vec<QuadAddress>;

/// A 5 × 3 cover's level and first cell, and its chain's levels with their columns and rows.
type Case = (i32, [i32; 2], &'static [(i32, u32, u32)]);

fn check_chain(chain: &Chain) {
    let cases: [Case; 3] = [
        (4, [4, 4], &[(4, 5, 3), (3, 3, 2), (2, 2, 1)]),
        // Across the root's corner, where the cells never share one ancestor.
        (4, [-2, -1], &[(4, 5, 3), (3, 3, 2), (2, 2, 2)]),
        (0, [0, 0], &[(0, 5, 3), (-1, 3, 2), (-2, 2, 1)]),
    ];
    for (level, first, want) in cases {
        let cover = Grid {
            level,
            first,
            across: [5, 3],
        }
        .cells();
        let got = chain(&cover);
        let levels: BTreeSet<i32> = got.iter().map(|a| a.level).collect();
        assert_eq!(
            levels,
            want.iter().map(|w| w.0).collect(),
            "the chain's levels from {level}"
        );
        for &(l, columns, rows) in want {
            let of = |axis: fn(&QuadAddress) -> i32| -> usize {
                let on = got.iter().filter(|a| a.level == l).map(axis);
                on.collect::<BTreeSet<_>>().len()
            };
            assert_eq!(
                [of(|a| a.i), of(|a| a.j)],
                [columns as usize, rows as usize]
            );
            let cells = got.iter().filter(|a| a.level == l).count();
            assert_eq!(cells, (columns * rows) as usize, "a cell twice or missing");
        }
        for c in &cover {
            let covered = want.iter().all(|w| {
                let up = c.ancestor_at(w.0).expect("an ancestor");
                got.contains(&up)
            });
            assert!(covered, "a cell without its ancestors");
        }
    }
    assert!(chain(&[]).is_empty());
}

#[test]
fn baseline_chain_ends_at_two_by_two() {
    check_chain(&baseline_chain);
}

negative_control!(
    baseline_chain_ends_at_two_by_two,
    "the cover alone",
    expected = "the chain's levels",
    check_chain(&|cover| cover.to_vec())
);

mod chain_controls {
    use super::*;

    negative_control!(
        baseline_chain_ends_at_two_by_two,
        "a chain climbing one level too far",
        expected = "the chain's levels",
        check_chain(&|cover| {
            let mut chain = baseline_chain(cover);
            if let Some(top) = chain.last().copied() {
                chain.extend(top.ancestor_at(top.level - 1));
            }
            chain
        })
    );
}

/// Every kind of field a map can differ in, set to a value of its own for each `x > 0`.
const FIELDS: [fn(&mut SimConfig, f64); 13] = [
    |s, x| s.horizon.t += x,
    |s, x| s.horizon.delta_sync += x,
    |s, x| s.plane.z0[7] = x,
    |s, x| s.plane.q1[7] = x,
    |s, x| s.plane.q2[7] = x,
    |s, x| s.collision.r_coll += x,
    |s, x| s.chart.lz_star = Some(x),
    |s, x| {
        s.links.mass.params.insert("mu_max".into(), x);
    },
    |s, x| {
        s.escape.params.insert("a".into(), x);
    },
    |s, x| s.chart.id = ChartId::third_body([1.0, 1.0, 1.0 + x]).expect("positive masses"),
    |s, x| s.chart.id = ChartId::suvakov_plane(1.0 + x).expect("a mass"),
    |s, x| {
        s.chart.id = ChartId::ShapeSphere {
            z_mass: [0.0, x],
            z_mom: [0.0; 4],
            tilt: None,
        }
    },
    |s, x| {
        s.chart.id = ChartId::MassSimplex {
            nu0: 0.5,
            eps_m: x,
            tilt: None,
        }
    },
];

/// Map `k`: the view with one field moved, each field in turn.
fn map(k: usize) -> SimConfig {
    let mut sim = view();
    FIELDS[k % FIELDS.len()](&mut sim, (k + 1) as f64 / 1024.0);
    sim
}

/// The quads a frame of `of` visits, its own quads the last stored after those of `others`.
fn frame_visits(make: &Make, others: &[SimConfig], of: &SimConfig) -> u64 {
    let quads: Vec<QuadAddress> = (0..4).map(|i| at(2, i, 0)).collect();
    let mut cache = make(usize::MAX);
    for sim in others.iter().chain([of]) {
        for a in &quads {
            assert!(cache.insert(key_in(sim, *a), body()));
        }
    }
    let frame = |cache: &mut QuadCache| {
        cache.unpin_all();
        for a in &quads {
            assert!(cache.pin(&key_in(of, *a)) && cache.contains(&key_in(of, *a)));
            assert!(cache.get(&key_in(of, *a)).is_some());
            // The quad under it, held by no map; and the view's own quad of a map not kept.
            assert!(!cache.contains(&key_in(of, at(3, a.i, 0))));
            assert!(!cache.contains(&key_in(&map(others.len() + FIELDS.len()), *a)));
        }
    };
    frame(&mut cache);
    let before = cache.visited();
    frame(&mut cache);
    cache.visited() - before
}

fn check_visits(make: &Make) {
    let maps: Vec<SimConfig> = (0..400).map(map).collect();
    for k in 0..FIELDS.len() {
        let of = map(maps.len() + k);
        let (alone, among) = (frame_visits(make, &[], &of), frame_visits(make, &maps, &of));
        assert!(alone > 0, "a frame visits no quad");
        assert_eq!(among, alone, "the maps kept cost a frame, field {k}");
    }
}

#[test]
fn kept_maps_cost_a_frame_nothing() {
    check_visits(&QuadCache::with_budget);
}

#[cfg(feature = "controls")]
negative_control!(
    kept_maps_cost_a_frame_nothing,
    "an index that is not by the sim key",
    expected = "the maps kept cost a frame",
    check_visits(&|b| QuadCache::faulty(b, Fault::SearchesTheAddress))
);

#[cfg(feature = "controls")]
mod visit_controls {
    use super::*;

    negative_control!(
        kept_maps_cost_a_frame_nothing,
        "pins released by walking the cache",
        expected = "the maps kept cost a frame",
        check_visits(&|b| QuadCache::faulty(b, Fault::UnpinsByWalking))
    );
}

/// The cache as a plain list, least recently used first: every step searches it from end to end.
#[derive(Default)]
struct Plain {
    quads: Vec<(QuadKey, f64, f64, bool)>,
    clock: f64,
    evicted: u64,
}

impl Plain {
    fn find(&self, key: &QuadKey) -> Option<usize> {
        self.quads.iter().position(|q| q.0.same_entry(key))
    }

    fn insert(&mut self, key: &QuadKey, ms: f64, most: usize) {
        let pinned = self.find(key).is_some_and(|i| self.quads.remove(i).3);
        self.quads.push((key.clone(), ms, self.clock + ms, pinned));
        self.evict(most, 1);
    }

    fn get(&mut self, key: &QuadKey) {
        if let Some(i) = self.find(key) {
            let (key, ms, _, pinned) = self.quads.remove(i);
            self.quads.push((key, ms, self.clock + ms, pinned));
        }
    }

    /// Evicts down to `most` quads, never the `spared` newest.
    fn evict(&mut self, most: usize, spared: usize) {
        while self.quads.len() > most {
            let may = &self.quads[..self.quads.len() - spared];
            // `min_by` gives the first of equals: the least recently used.
            let least = (may.iter().enumerate())
                .filter(|(_, q)| !q.3)
                .min_by(|(_, a), (_, b)| a.2.total_cmp(&b.2));
            let Some((i, _)) = least else { return };
            self.clock = self.clock.max(self.quads.remove(i).2);
            self.evicted += 1;
        }
    }
}

fn check_script(make: &Make) {
    const HELD: usize = 60;
    let maps: Vec<SimConfig> = (0..40).map(map).collect();
    let (mut cache, mut plain) = (make(budget(HELD)), Plain::default());
    let mut seed = 1u64;
    let mut next = |below: usize| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) as usize % below
    };
    for step in 0..4000 {
        let k = key_in(&maps[next(maps.len())], at(2, next(3) as i32, 0));
        match next(16) {
            0..=6 => {
                let ms = next(4) as f64;
                assert!(cache.insert_costed(k.clone(), body(), Cost::from_zero(ms)));
                plain.insert(&k, ms, HELD);
            }
            7..=9 => {
                cache.get(&k);
                plain.get(&k);
            }
            10..=13 => {
                let at = plain.find(&k);
                assert_eq!(cache.pin(&k), at.is_some(), "step {step}: a pin");
                at.into_iter().for_each(|i| plain.quads[i].3 = true);
            }
            14 if next(8) == 0 => {
                cache.unpin_all();
                plain.quads.iter_mut().for_each(|q| q.3 = false);
            }
            14 if next(4) == 0 => {
                cache.reclaim(budget(HELD / 2));
                plain.evict(HELD / 2, 0);
            }
            _ => {
                let at = plain.find(&k);
                assert_eq!(cache.remove(&k), at.is_some(), "step {step}: a removal");
                at.into_iter().for_each(|i| drop(plain.quads.remove(i)));
            }
        }
        assert!(
            cache.keys().eq(plain.quads.iter().map(|q| &q.0)),
            "step {step}: other quads are held, or in another order"
        );
        let pinned = plain.quads.iter().filter(|q| q.3).map(|q| &q.0);
        assert!(
            cache.keys().filter(|k| cache.is_pinned(k)).eq(pinned),
            "step {step}: other quads are pinned"
        );
        let pinned = plain.quads.iter().filter(|q| q.3).count();
        assert_eq!(
            (cache.bytes(), cache.evictable(), cache.evicted()),
            (
                budget(plain.quads.len()),
                budget(plain.quads.len() - pinned),
                plain.evicted
            ),
            "step {step}: the bytes or the evictions"
        );
    }
    assert!(plain.evicted > 500, "the script evicts {}", plain.evicted);
}

#[test]
fn kept_and_dropped_as_ever() {
    check_script(&QuadCache::with_budget);
}

#[cfg(feature = "controls")]
negative_control!(
    kept_and_dropped_as_ever,
    "a lookup that does not renew the quad",
    expected = "other quads are held, or in another order",
    check_script(&|b| QuadCache::faulty(b, Fault::NoTouch))
);

#[cfg(feature = "controls")]
mod script_controls {
    use super::*;

    negative_control!(
        kept_and_dropped_as_ever,
        "a cache that ignores cost",
        expected = "other quads are held, or in another order",
        check_script(&|b| QuadCache::faulty(b, Fault::IgnoreCost))
    );
}

#[cfg(feature = "controls")]
mod script_pin_controls {
    use super::*;

    negative_control!(
        kept_and_dropped_as_ever,
        "a cache that evicts pinned quads",
        expected = "other quads are held, or in another order",
        check_script(&|b| QuadCache::faulty(b, Fault::IgnorePins))
    );
}

fn check_zeros(zero: f64) {
    let quad = at(2, 0, 0);
    for (k, field) in FIELDS.iter().enumerate() {
        let (mut plus, mut minus) = (view(), view());
        field(&mut plus, 0.0);
        field(&mut minus, zero);
        let mut cache = QuadCache::default();
        assert!(cache.insert(key_in(&plus, quad), body()));
        assert!(
            cache.contains(&key_in(&minus, quad)),
            "the map at the other zero is another map, field {k}"
        );
    }
}

#[test]
fn either_zero_is_one_map() {
    check_zeros(-0.0);
}

negative_control!(
    either_zero_is_one_map,
    "a field a hair off zero",
    expected = "the map at the other zero is another map",
    check_zeros(1e-300)
);
