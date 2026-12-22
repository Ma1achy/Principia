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

use std::collections::BTreeSet;

use engine::contract::sim_config::Window;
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
    let quad = Quad { address, n: N };
    QuadKey::from(&slice.sim_key(), &quad, Source::StandIn)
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
