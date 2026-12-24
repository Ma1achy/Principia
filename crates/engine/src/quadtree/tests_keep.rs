//! The marches a source keeps between landings ([`super::keep`], [`Threaded`], [`Stepped`]). Pass criteria, written before the first
//! run:
//!
//! - **`keep_names_the_live_trees_quads_most_useful_first`.** A pass that asks for the root alone, the tree holding two
//!   levels below it: every copy of every quad is named once, the root's first, then the level below nearest the view's
//!   centre first, a quad's copies together, and the quads out of view last whatever their level. Control: the pass's
//!   asks alone.
//! - **`keep_the_live_tree_has_a_use_for_a_quad_until_its_region_stops`.** The root held and split by the camera, its four
//!   children asked for and none held: the live tree has a use for all five marches. The playhead moves, the root not
//!   held there: still all five. The view zooms out until the held root is at the screen's floor: the root alone. Control:
//!   a live tree begun afresh at each pass, which has a use for the root alone after the move.
//! - **`keep_drops_the_least_useful_marches_past_the_budget`.** Four quads marched to landing 2 under a budget of two and a
//!   half marches: the two most useful are kept, two dropped for the budget, the bytes within it. At landing 3 the two
//!   kept go on one landing, the two dropped march from 0, all four records are the march from 0's bit for bit, and the
//!   same two are kept. A quad then left out of the keep is dropped. Controls: no budget; a keep ignored.

use std::sync::Arc;

use super::adaptive::live::Live;
use super::adaptive::{self, Floor, Held, Policy};
use super::cache::{QuadKey, Source};
use super::keep;
use super::march::{Stepped, Threaded};
use super::planner::{Camera, QuadSource, Request, Settings};
use super::{Quad, QuadAddress};
use crate::contract::sim_config::{Horizon, SimConfig, Window};
use crate::field::{Cancel, Cpu, FieldBackend, Stored};
use crate::field_service::Body;
use crate::first_slice::Quad as SliceQuad;
use kernel::chart::Latent;

const N: usize = 8;

fn anchor() -> SimConfig {
    let e = |k: usize| core::array::from_fn(|i| if i == k { 1.0f32 } else { 0.0 });
    let quad = SliceQuad {
        chart: Latent {
            z0: [0.0; 8],
            q1: e(0),
            q2: e(1),
        },
        window: Window::SQUARE,
        size: [1, 1],
    };
    SimConfig {
        horizon: Horizon::at(2.0),
        ..quad.sim_key()
    }
}

fn at(level: i32, i: i32, j: i32) -> QuadAddress {
    QuadAddress { level, i, j }
}

fn key(address: QuadAddress, copy: u32) -> QuadKey {
    QuadKey::of_copy(&anchor(), &Quad { address, n: N }, Source::cpu(), copy)
}

fn check_order(tree: &[QuadAddress]) {
    let camera = Camera {
        view: [0.0, 0.0, 0.8, 0.8],
        pointer: Some([0.0, 0.0]),
        rested: true,
    };
    let settings = Settings {
        copies: 1,
        ..Settings::default()
    };
    let asked: Vec<QuadKey> = (0..2).map(|copy| key(at(0, 0, 0), copy)).collect();
    let named: Vec<_> = keep::order(&camera, &settings, &anchor(), N, &asked, tree)
        .iter()
        .map(|k| (k.address, k.copy, k.landing))
        .collect();
    // The view's centre is (0.4, 0.4): of level 1 the lower left is nearest it, then a tie the lower row takes.
    let want: Vec<_> = [
        at(0, 0, 0),
        at(1, 0, 0),
        at(1, 1, 0),
        at(1, 0, 1),
        at(2, 1, 1),
        at(2, 3, 3),
        at(0, 1, 0),
    ]
    .into_iter()
    .flat_map(|a| [(a, 0, None), (a, 1, None)])
    .collect();
    assert_eq!(named, want, "the marches named are not the tree's in order");
}

fn tree() -> Vec<QuadAddress> {
    vec![
        at(0, 1, 0),
        at(2, 3, 3),
        at(1, 0, 1),
        at(2, 1, 1),
        at(1, 1, 0),
        at(0, 0, 0),
        at(1, 0, 0),
    ]
}

#[test]
fn keep_names_the_live_trees_quads_most_useful_first() {
    check_order(&tree());
}

validation::negative_control!(
    keep_names_the_live_trees_quads_most_useful_first,
    "the pass's asks alone",
    expected = "the marches named are not the tree's in order",
    check_order(&[])
);

fn check_live(afresh: bool) {
    let root = at(0, 0, 0);
    let mut five = vec![root];
    five.extend(root.children().expect("the root's children"));
    five.sort_by_key(|a| (a.level, a.j, a.i));
    let policy = Policy {
        grows: true,
        grain: N,
        max_rel_depth: 30,
        floor: Floor::Trigger,
        budget_level: None,
        alpha_lo: Policy::alpha_lo(),
        third_scale: true,
        integration_floor: true,
        balance: false,
    };
    let mut live = Live::new();
    let mut pass = |root_held: bool, root_px: f64| {
        if afresh {
            live = Live::new();
        }
        let held = |a: QuadAddress| {
            if a == root && root_held {
                Held::Unresolvable
            } else {
                Held::Not
            }
        };
        let camera = adaptive::Camera {
            view: [0.0, 0.0, 1.0, 1.0],
            root_px,
        };
        live.pass(&[root], N, &held, &camera, &policy);
        live.marches()
    };
    let (split, floor) = (4.0 * N as f64, 0.5 * N as f64);
    assert_eq!(pass(true, split), five, "the root split");
    assert_eq!(pass(false, split), five, "after the playhead moved");
    assert_eq!(pass(true, floor), [root], "the root stopped");
}

#[test]
fn keep_the_live_tree_has_a_use_for_a_quad_until_its_region_stops() {
    check_live(false);
}

validation::negative_control!(
    keep_the_live_tree_has_a_use_for_a_quad_until_its_region_stops,
    "a live tree begun afresh at each pass",
    expected = "after the playhead moved",
    check_live(true)
);

/// The four quads of level 1, the most useful last.
fn quads() -> [QuadAddress; 4] {
    [at(1, 0, 0), at(1, 1, 0), at(1, 0, 1), at(1, 1, 1)]
}

fn request(address: QuadAddress, landing: u32) -> Request {
    let quad = Quad { address, n: N };
    Request {
        quad,
        sim: quad.sim(&anchor()),
        key: key(address, 0).at_landing(Some(landing)),
        checker: None,
    }
}

fn payload(s: &Stored) -> Vec<u8> {
    let b = s.bytes();
    [b.simstate, b.word, b.ic].concat()
}

/// The payload the source delivers for `address` at `landing`.
fn marched(source: &mut dyn QuadSource, address: QuadAddress, landing: u32) -> Vec<u8> {
    let job = source.submit(&request(address, landing));
    let end = std::time::Instant::now() + std::time::Duration::from_secs(120);
    while std::time::Instant::now() < end {
        if let Some(d) = source.poll(1).into_iter().find(|d| d.job == job) {
            return match d.result.expect("the job's body") {
                Body::Stored(s) => payload(&s),
                Body::Outcomes { .. } => panic!("a body with no records"),
            };
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    panic!("the job never finished");
}

/// The budget of two and a half marches: each is measured as the source measures it, after landing 2.
fn budget() -> usize {
    let cancel = Cancel::new();
    let largest = quads()
        .into_iter()
        .map(|a| {
            let sim = request(a, 2).sim;
            let mut kept = Cpu
                .kept(&sim, [N; 2], 0)
                .expect("the CPU keeps its march")
                .expect("the quad's march");
            kept.to(Some(2), &cancel).expect("landing 2");
            kept.bytes()
        })
        .max()
        .expect("four quads");
    largest * 5 / 2
}

fn check_budget(source: impl Fn(usize) -> Box<dyn QuadSource>) {
    let budget = budget();
    let mut source = source(budget);
    let source = source.as_mut();
    let order: Vec<QuadKey> = quads().iter().rev().map(|&a| key(a, 0)).collect();
    source.keep(&order);
    for a in quads() {
        marched(source, a, 2);
    }
    source.keep(&order);
    let count = source.marched();
    assert!(
        count.kept_bytes <= budget,
        "the kept marches hold {} bytes, past the budget of {budget}",
        count.kept_bytes
    );
    assert_eq!((count.kept, count.over_budget), (2, 2), "{count:?}");
    for (rank, a) in quads().into_iter().rev().enumerate() {
        let own = Cpu
            .stored_at(&request(a, 3).sim, [N; 2], 0, Some(3), &Cancel::new())
            .expect("the quad's march")
            .expect("a march nothing cancelled");
        assert!(
            marched(source, a, 3) == payload(&own),
            "{a:?}: a record differs from the march from 0's"
        );
        let count = source.marched();
        let want = if rank < 2 { (1, 0, 1) } else { (0, 1, 3) };
        assert_eq!(
            (count.continued, count.from_zero, count.landings),
            want,
            "the quad of rank {rank}: {count:?}"
        );
        assert_eq!(count.kept, 2, "the quad of rank {rank}: {count:?}");
    }
    source.keep(&order[1..]);
    assert_eq!(
        source.marched().kept,
        1,
        "the quad that left the keep is still kept"
    );
}

#[test]
fn keep_drops_the_least_useful_marches_past_the_budget() {
    check_budget(|b| Box::new(Threaded::with_workers(Arc::new(Cpu), 1).with_kept_budget(b)));
    check_budget(|b| Box::new(Stepped::new(37).with_kept_budget(b)));
}

#[cfg(feature = "controls")]
mod no_budget {
    use super::super::march::Fault;
    use super::*;
    validation::negative_control!(
        keep_drops_the_least_useful_marches_past_the_budget,
        "a source that never drops a march for the budget",
        expected = "past the budget of",
        check_budget(|b| Box::new(
            Threaded::faulty(Arc::new(Cpu), 1, Fault::NoKeptBudget).with_kept_budget(b)
        ))
    );
}

#[cfg(feature = "controls")]
mod ignores_keep {
    use super::super::march::Fault;
    use super::*;
    validation::negative_control!(
        keep_drops_the_least_useful_marches_past_the_budget,
        "a source that drops no quad that left",
        expected = "the quad that left the keep is still kept",
        check_budget(|b| Box::new(
            Threaded::faulty(Arc::new(Cpu), 1, Fault::IgnoreKeep).with_kept_budget(b)
        ))
    );
}

#[cfg(feature = "controls")]
mod stepped_no_budget {
    use super::super::march::Fault;
    use super::*;
    validation::negative_control!(
        keep_drops_the_least_useful_marches_past_the_budget,
        "the calling thread's source never drops a march for the budget",
        expected = "past the budget of",
        check_budget(|b| Box::new(
            Stepped::faulty(Arc::new(Cpu), 37, Fault::NoKeptBudget).with_kept_budget(b)
        ))
    );
}
