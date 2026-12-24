//! The memory budget and the pressure on the quad cache (`engine::memory::{budget, pressure, device}`), and the cache's
//! cap. Pass criteria, written before the runs:
//!
//! - `pressure_states`: a session of one quad a frame under a cap of 40 quads, its view of 8 pinned, whose free memory
//!   halves at frame 30: the states from the drop on are pressured, reclaiming, comfortable, one frame each of the first
//!   two; while pressured nothing is computed and every quad held stays; from the frame after the drop's reclaim the
//!   bytes are within the new cap; every quad of the view is held on every frame. Control: a state that never comes back.
//! - `budget_before_allocate`: over the six tiers, five `N` and memories from 64 MiB to 64 GiB, against an allocator that
//!   refuses past the cap, the fit always gives settings whose view the allocator grants, asks it for no view past the
//!   cap, and says why where it lowered. And at every `N`, one byte under the full requirement is refused for memory.
//!   Control: a requirement that leaves out the quads' reductions, which admits it.
//! - `hard_cap_fraction`: for each tier, twice the free memory is twice the cap to a byte, the shares sum to the cap and
//!   the cache's share grows. Control: a cap that does not follow the device.
//! - `a_pages_marches_share_is_what_it_keeps`: at every tier on pages of 1, 2 and 4 GiB, the marches' share is at most
//!   the page's budget for them, and all of it at Potato on 4 GiB; the shares sum to the cap. Control: the worker
//!   threads' budget.
//! - `forced_tier_fallback`: an allocator that refuses Extreme's view and grants every smaller gives Ultra's copies, with
//!   the refusal and its bytes as the reason. Control: the refusal not heard.
//! - `cache_cap_bytes`: under caps of 5, 20 and 10 quads in turn, 200 inserts each at a new landing leave the bytes at
//!   most the cap after every one, each entry one landing's samples and no more. Control: a cache whose cap is not moved.
//! - `reclaim_spares_the_pinned`: a reclaim to nothing leaves exactly the pinned quads, and one to a size stops at the
//!   first at most it, cheapest first. Control: pins ignored.
//! - `growth_waits_for_memory`: a tree that may not grow stops a split none of whose quads is held, as `budget`, and
//!   counts it; with one of the four held it splits as ever. Control: a tree that grows whatever the memory.
//! - `a_tree_carried_on_is_no_growth`: a live tree of the root and its children, whose playhead moves to a landing that
//!   holds the root alone while the tree may not grow, asks for the children there and keeps their marches. Control: the
//!   tree not carried from the landing before.
//! - `leaves_fit_out_of_pressure`: for caps from 1 MiB to 8 GiB at five `N` and four plane counts, the view's quads, a
//!   third as many ancestors and the root at two landings are at most the pressure's onset, and one leaf more would not
//!   be, but for the one leaf always given. Control: leaves counted without the second landing.
//! - `a_march_size_is_of_its_own_n`: after `N` falls from 256, whose marches are larger than their share, to 64, marches are
//!   kept again, and eight of them once one's size is seen. Control: the size carried over the change.
//! - `free_memory_counts_what_is_held`: on a system that counts this process's pages as available, as macOS does, and on
//!   one that does not, quads stored leave the cap where it was to a byte. Controls: a cap on the free memory alone; the
//!   system's own figure of what is available.
//! - `a_cap_that_holds_a_view_holds_its_corner`: over caps from 1 MiB to 8 GiB and five `N`, a cap holds a view exactly
//!   where its leaves are at least the four a view across a corner of the grid needs. Control: leaves counted at two
//!   copies.
//! - `a_page_takes_half_the_machine`: a page takes half the memory the browser says the machine has, at most 4 GiB; no
//!   reading, no figure and 0 are the assumed 1 GiB. Control: the machine's memory taken whole.
//! - `a_page_is_granted_what_it_can_address`: a page that has taken 1 GiB is granted the 3 GiB up to the 4 it addresses
//!   and not a byte more, one that has taken all 4 is granted nothing, and the desktop's answer is the allocator's.
//!   Control: the page's own bytes left out.
//! - `small_moves_are_not_followed`: free memory wandering within 5 % moves nothing over 100 frames; 10 % does. Control:
//!   a budget begun again each frame.

use engine::contract::sim_config::Window;
use engine::field::ensemble::copies;
use engine::field::{Field, FieldError, Outcome};
use engine::field_service::Body;
use engine::memory::budget::{self, cap, onset, view_bytes, Budget, Fit, Limits, Shares, Why};
use engine::memory::device::{free_and_held, Available};
#[cfg(feature = "controls")]
use engine::memory::estimate::Estimate;
use engine::memory::estimate::Settings;
use engine::memory::pressure::{self, Reading, State};
use engine::quadtree::adaptive::live::Live;
use engine::quadtree::adaptive::{self, Camera, Decision, Floor, Held, Policy};
#[cfg(feature = "controls")]
use engine::quadtree::cache::Fault;
use engine::quadtree::cache::{quad_bytes, Cost, QuadCache, QuadKey, Source};
use engine::quadtree::{Quad, QuadAddress};
use ledger::constants::PAGE_KEPT_MARCH_BYTES;
use validation::negative_control;

const N: usize = 4;
/// One of [`body`]'s quads in the cache.
const QUAD: usize = N * N * size_of::<Outcome>();
const MIB: u64 = 1 << 20;
const GIB: u64 = 1 << 30;

fn body() -> Body {
    Body::Outcomes {
        field: Field {
            size: [N; 2],
            outcomes: vec![Outcome::default(); N * N],
        },
        why: FieldError::NoRecords,
    }
}

fn key(i: i32, landing: u32) -> QuadKey {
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
    let address = QuadAddress { level: 12, i, j: 0 };
    QuadKey::from(&slice.sim_key(), &Quad { address, n: N }, Source::StandIn)
        .at_landing(Some(landing))
}

/// The view of `n × n` quads at `e` copies refined to a 256² picture, as the app asks for it.
fn asked(e: u32, n: u32) -> Settings {
    Settings {
        display: [256; 2],
        render_scale: 1.0,
        copies: e,
        ftle: true,
        word: true,
        carried: true,
        n,
        checkerboard: false,
    }
}

fn limits(available: u64) -> Limits {
    Limits {
        available,
        samples: usize::MAX,
    }
}

// ── the states ───────────────────────────────────────────────────────────────────────────────────────────────────────

type Next<'a> = dyn Fn(State, &Reading) -> State + 'a;

fn check_states(next: &Next) {
    const VIEW: i32 = 8;
    const DROP: usize = 30;
    let mut cache = QuadCache::with_budget(40 * QUAD);
    let mut state = State::default();
    let mut states = Vec::new();
    let mut quads = 0;
    for frame in 0..60 {
        if frame == DROP {
            cache.set_budget(20 * QUAD);
        }
        let (before, entered) = (cache.len(), state);
        if state.grows() {
            assert!(cache.insert(key(quads, 1), body()));
            quads += 1;
        }
        cache.unpin_all();
        for i in 0..VIEW.min(quads) {
            assert!(cache.pin(&key(i, 1)), "a quad of the view was evicted");
        }
        let now = Reading {
            held: cache.bytes(),
            cap: cache.budget(),
            evictable: cache.evictable(),
            waiting: true,
            evicted: false,
        };
        state = next(state, &now);
        match state {
            State::Reclaiming => {
                cache.reclaim(pressure::mark(cache.budget()));
            }
            _ if entered == State::Pressured => {
                assert_eq!(cache.len(), before, "a quad left or came under pressure");
            }
            _ => {}
        }
        if frame > DROP {
            assert!(
                cache.bytes() <= cache.budget(),
                "frame {frame} holds past the cap"
            );
        }
        states.push(state);
    }
    use State::{Comfortable, Pressured, Reclaiming};
    assert_eq!(
        states[DROP - 1..DROP + 3],
        [Comfortable, Pressured, Reclaiming, Comfortable],
        "the states about the drop"
    );
}

#[test]
fn pressure_states() {
    check_states(&pressure::next);
}

#[cfg(feature = "controls")]
negative_control!(
    pressure_states,
    "a state that never comes back",
    expected = "the states about the drop",
    check_states(&|state, now| match state {
        State::Reclaiming => State::Reclaiming,
        _ => pressure::next(state, now),
    })
);

// ── the budget ───────────────────────────────────────────────────────────────────────────────────────────────────────

fn check_before(estimate: &dyn Fn(&Settings) -> u64) {
    for n in [16, 32, 64, 128, 256] {
        for tier in budget::TIERS {
            for log in 26..=36 {
                let limits = limits(1 << log);
                let room = cap(limits.available);
                let settings = asked(copies(tier), n);
                let mut past = false;
                let fit = budget::fit_by(
                    &settings,
                    &limits,
                    &mut |bytes| {
                        past |= bytes > room;
                        bytes <= room
                    },
                    estimate,
                );
                assert!(!past, "a view past the cap was asked for");
                assert!(fit.view <= room, "a view the allocator refuses");
                let fits =
                    estimate(&settings) <= limits.available && view_bytes(&settings) <= onset(room);
                let at = format!("{tier:?} at N = {n} in 2^{log} bytes: {fit:?}");
                assert_eq!(fit.lowered.is_none(), fits, "{at}");
                assert!(
                    fits || fit.copies < settings.copies || fit.copies == 0,
                    "{at}"
                );
                assert!(!fits || fit.copies == settings.copies, "{at}");
            }
        }
    }
    for n in [4, 8, 16, 32, 64] {
        let settings = asked(0, n);
        let need = settings.estimate().with_margin();
        let fit = budget::fit_by(&settings, &limits(need - 1), &mut |_| true, estimate);
        assert!(
            matches!(fit.lowered, Some(Why::Memory { .. })),
            "N = {n} is admitted a byte short of its need: {fit:?}"
        );
    }
}

#[test]
fn budget_before_allocate() {
    check_before(&|s| s.estimate().with_margin());
}

negative_control!(
    budget_before_allocate,
    "a requirement without the quads' reductions",
    expected = "is admitted a byte short of its need",
    check_before(&|s| Estimate {
        reduction: 0,
        ..s.estimate()
    }
    .with_margin())
);

fn check_fraction(cap: &dyn Fn(u64) -> usize) {
    for tier in budget::TIERS {
        let view = view_bytes(&asked(copies(tier), 64));
        for gib in [4, 8, 16, 32] {
            let caps = [gib, 2 * gib].map(|g| cap(g * GIB));
            assert!(
                caps[1].abs_diff(2 * caps[0]) <= 1,
                "{tier:?}: the cap of {gib} GiB does not double with it: {caps:?}"
            );
            let shares = caps.map(|c| Shares::of(c, view));
            for (s, c) in shares.iter().zip(caps) {
                assert_eq!(s.cache + s.marches, c, "{tier:?}: the shares");
            }
            assert!(shares[1].cache > shares[0].cache, "{tier:?}: {shares:?}");
        }
    }
}

#[test]
fn hard_cap_fraction() {
    check_fraction(&cap);
}

negative_control!(
    hard_cap_fraction,
    "a cap that does not follow the device",
    expected = "does not double with it",
    check_fraction(&|_| 1 << 27)
);

fn check_page_marches(most: f64) {
    let kept = PAGE_KEPT_MARCH_BYTES.number() as usize;
    for tier in budget::TIERS {
        let view = view_bytes(&asked(copies(tier), 64));
        for gib in [1, 2, 4] {
            let cap = cap(gib * GIB);
            let shares = Shares::keeping(cap, view.min(onset(cap)), most as usize);
            assert!(
                shares.marches <= kept,
                "{tier:?} on {gib} GiB: more is set aside for marches than the page keeps: {shares:?}"
            );
            assert_eq!(shares.cache + shares.marches, cap, "{tier:?} on {gib} GiB");
        }
    }
    let potato = view_bytes(&asked(0, 64));
    let shares = Shares::keeping(cap(4 * GIB), potato, most as usize);
    assert_eq!(shares.marches, kept, "the page's budget is not used");
}

#[test]
fn a_pages_marches_share_is_what_it_keeps() {
    check_page_marches(PAGE_KEPT_MARCH_BYTES.number());
}

negative_control!(
    a_pages_marches_share_is_what_it_keeps,
    "the worker threads' budget",
    expected = "more is set aside for marches than the page keeps",
    check_page_marches(ledger::constants::KEPT_MARCH_BYTES.number())
);

fn check_fallback(hears: bool) {
    let extreme = asked(15, 64);
    let bytes = view_bytes(&extreme);
    let fit = budget::fit(&extreme, &limits(64 * GIB), &mut |b| !hears || b < bytes);
    assert_eq!(
        fit,
        Fit {
            copies: 7,
            view: view_bytes(&asked(7, 64)),
            lowered: Some(Why::Refused { need: bytes as u64 }),
        },
        "Extreme did not fall back"
    );
}

#[test]
fn forced_tier_fallback() {
    check_fallback(true);
}

negative_control!(
    forced_tier_fallback,
    "a refusal nobody hears",
    expected = "Extreme did not fall back",
    check_fallback(false)
);

// ── the cache ────────────────────────────────────────────────────────────────────────────────────────────────────────

fn check_cap(moves: bool) {
    let mut cache = QuadCache::with_budget(20 * QUAD);
    let mut landing = 0;
    for quads in [5, 20, 10] {
        if moves {
            cache.set_budget(quads * QUAD);
        }
        for _ in 0..200 {
            landing += 1;
            assert!(cache.insert(key(0, landing), body()));
            assert!(cache.bytes() <= quads * QUAD, "past a cap of {quads} quads");
            assert_eq!(
                cache.bytes(),
                cache.len() * QUAD,
                "an entry holds more than its own landing"
            );
        }
        assert_eq!(cache.len(), quads, "the cap is not used");
    }
}

#[test]
fn cache_cap_bytes() {
    check_cap(true);
}

negative_control!(
    cache_cap_bytes,
    "a cache whose cap does not move",
    expected = "past a cap of 5 quads",
    check_cap(false)
);

fn check_reclaim(make: &dyn Fn(usize) -> QuadCache) {
    let mut cache = make(100 * QUAD);
    for i in 0..10 {
        let ms = f64::from((i * 7) % 10);
        assert!(cache.insert_costed(key(i, 1), body(), Cost::from_zero(ms)));
    }
    for i in [1, 6] {
        assert!(cache.pin(&key(i, 1)));
    }
    assert_eq!(cache.evictable(), 8 * QUAD);
    assert_eq!(cache.reclaim(6 * QUAD + 1), 4, "down to six quads");
    let mut left: Vec<i32> = cache.keys().map(|k| k.address.i).collect();
    left.sort_unstable();
    // Costs by quad: 0 7 4 1 8 5 2 9 6 3. The free, 1, 2 (pinned), 3, 4 and 5 ms ones stand cheapest first.
    assert_eq!(left, [1, 4, 5, 6, 7, 8], "not the cheapest unpinned first");
    assert_eq!(cache.reclaim(0), 4, "down to the pinned");
    assert!(
        cache.len() == 2 && [1, 6].iter().all(|&i| cache.contains(&key(i, 1))),
        "a pinned quad was reclaimed"
    );
    assert_eq!(cache.reclaim(0), 0);
}

#[test]
fn reclaim_spares_the_pinned() {
    check_reclaim(&QuadCache::with_budget);
}

#[cfg(feature = "controls")]
negative_control!(
    reclaim_spares_the_pinned,
    "a reclaim that ignores pins",
    expected = "not the cheapest unpinned first",
    check_reclaim(&|b| QuadCache::faulty(b, Fault::IgnorePins))
);

// ── the tree ─────────────────────────────────────────────────────────────────────────────────────────────────────────

fn check_growth(grows: bool) {
    let root = QuadAddress::root();
    let children = root.children().expect("the root's children");
    let camera = Camera {
        view: [0.0, 0.0, 1.0, 1.0],
        root_px: 1024.0,
    };
    let policy = Policy {
        grain: 64,
        max_rel_depth: 4,
        floor: Floor::Trigger,
        budget_level: None,
        alpha_lo: Policy::alpha_lo(),
        third_scale: true,
        integration_floor: true,
        balance: true,
        grows,
    };
    let of = |held: &[QuadAddress]| {
        let held = held.to_vec();
        adaptive::tree(
            &[root],
            64,
            &move |a| {
                if held.contains(&a) {
                    Held::Unresolvable
                } else {
                    Held::Not
                }
            },
            &camera,
            &policy,
        )
    };
    let waits = of(&[root]);
    assert_eq!(waits.held_back, [root], "the split does not wait");
    assert_eq!(waits.leaves.len(), 1);
    assert_eq!(waits.leaves[0].decision, Decision::BudgetExhausted);
    assert!(waits.pending().is_empty(), "a quad is asked for");
    let begun = of(&[root, children[2]]);
    assert_eq!(begun.held_back, [children[2]], "the split begun");
    assert_eq!(begun.pending().len(), 3, "the quads it still needs");
}

#[test]
fn growth_waits_for_memory() {
    check_growth(false);
}

negative_control!(
    growth_waits_for_memory,
    "a tree that grows whatever the memory",
    expected = "the split does not wait",
    check_growth(true)
);

fn check_same_tree(afresh: bool) {
    let root = QuadAddress::root();
    let children = root.children().expect("the root's children");
    let camera = Camera {
        view: [0.0, 0.0, 1.0, 1.0],
        root_px: 128.0,
    };
    let mut policy = Policy {
        grain: 64,
        max_rel_depth: 1,
        floor: Floor::Trigger,
        budget_level: None,
        alpha_lo: Policy::alpha_lo(),
        third_scale: true,
        integration_floor: true,
        balance: true,
        grows: true,
    };
    let mut live = Live::new();
    let every = |_| Held::Unresolvable;
    live.pass(&[root], 64, &every, &camera, &policy);
    assert_eq!(live.marches().len(), 5, "the root and its children");
    if afresh {
        live = Live::new();
    }
    policy.grows = false;
    let next = |a| {
        if a == root {
            Held::Unresolvable
        } else {
            Held::Not
        }
    };
    let tree = live.pass(&[root], 64, &next, &camera, &policy).tree;
    assert_eq!(tree.held_back, [], "the next landing's tree went coarser");
    assert_eq!(tree.pending().len(), 4);
    assert!(children.iter().all(|c| live.marches().contains(c)));
}

#[test]
fn a_tree_carried_on_is_no_growth() {
    check_same_tree(false);
}

negative_control!(
    a_tree_carried_on_is_no_growth,
    "the tree not carried from the landing before",
    expected = "the next landing's tree went coarser",
    check_same_tree(true)
);

type Leaves<'a> = dyn Fn(usize, usize, usize) -> usize + 'a;

fn check_leaves(leaves_within: &Leaves) {
    let held = |leaves: usize, n: usize, planes: usize| {
        (leaves + leaves.div_ceil(3) + 1) * planes * quad_bytes(n) * 2
    };
    for mib in [1, 16, 64, 128, 300, 1024, 8192] {
        let cache = mib << 20;
        for n in [16, 32, 64, 128, 256] {
            for planes in [1, 2, 4, 16] {
                let leaves = leaves_within(cache, n, planes);
                let at = format!("{leaves} leaves of {n}² × {planes} in {mib} MiB");
                assert!(leaves >= 1);
                assert!(
                    leaves == 1 || held(leaves, n, planes) <= onset(cache),
                    "{at} are under pressure"
                );
                assert!(held(leaves + 1, n, planes) > onset(cache), "{at}: too few");
            }
        }
    }
}

#[test]
fn leaves_fit_out_of_pressure() {
    check_leaves(&budget::leaves_within);
}

negative_control!(
    leaves_fit_out_of_pressure,
    "leaves counted without the second landing",
    expected = "are under pressure",
    check_leaves(&|cache, n, planes| budget::leaves_within(2 * cache, n, planes))
);

/// 114 MB marches at `N = 256`, then `N = 64`, whose first two frames still count the old ones and keep none after.
fn check_march_size(kind: &dyn Fn(usize) -> usize) {
    let (large, share) = (114_000_000, 57_000_000);
    let mut size = budget::MarchSize::default();
    for _ in 0..4 {
        size.see(kind(256), 2, 2 * large);
    }
    assert_eq!(size.within(share), 0, "a march larger than the share");
    for (kept, bytes) in [(2, 2 * large), (2, 2 * large), (0, 0), (0, 0)] {
        size.see(kind(64), kept, bytes);
    }
    assert!(size.within(share) > 0, "no march of the smaller N is kept");
    size.see(kind(64), 4, 4 * large / 16);
    assert_eq!(size.within(share), 8);
}

#[test]
fn a_march_size_is_of_its_own_n() {
    check_march_size(&|n| n);
}

negative_control!(
    a_march_size_is_of_its_own_n,
    "a size carried over a change of N",
    expected = "no march of the smaller N is kept",
    check_march_size(&|_| 0)
);

// ── the device ───────────────────────────────────────────────────────────────────────────────────────────────────────

/// A system as it reports itself: what it has, what is used, and what it calls available.
struct System {
    total: u64,
    used: u64,
    /// Read by the control alone.
    #[cfg_attr(not(feature = "controls"), allow(dead_code))]
    available: u64,
}

/// 16 GiB with 6 in use by others and `held` by this process. Linux and Windows call the unused rest available; macOS
/// counts this process's own pages in it.
fn systems(held: u64) -> [(&'static str, System); 2] {
    let (total, used) = (16 * GIB, 6 * GIB + held);
    let of = |available| System {
        total,
        used,
        available,
    };
    [("Linux", of(total - used)), ("macOS", of(10 * GIB))]
}

fn check_held(bytes: &dyn Fn(&System, u64) -> u64) {
    for held in [0, MIB, 700 * MIB, 3 * GIB] {
        for (name, system) in systems(held) {
            assert_eq!(
                cap(bytes(&system, held)),
                cap(10 * GIB),
                "{name}: {held} bytes stored moved the cap"
            );
        }
    }
}

#[test]
fn free_memory_counts_what_is_held() {
    check_held(&|s, held| free_and_held(s.total, s.used, held));
}

negative_control!(
    free_memory_counts_what_is_held,
    "a cap on the free memory alone",
    expected = "Linux: 1048576 bytes stored moved the cap",
    check_held(&|s, _| s.total - s.used)
);

/// The reading that is right on Linux and grows the cap on macOS.
#[cfg(feature = "controls")]
mod the_systems_own_figure {
    use super::*;

    negative_control!(
        free_memory_counts_what_is_held,
        "the system's own figure of what is available",
        expected = "macOS: 1048576 bytes stored moved the cap",
        check_held(&|s, held| s.available + held)
    );
}

fn check_least(leaves_within: &Leaves) {
    for log in 20..=33 {
        let cap = 1usize << log;
        for n in [16, 32, 64, 128, 256] {
            let holds = budget::holds_a_view(cap, n);
            let leaves = leaves_within(cap, n, 1);
            assert_eq!(
                holds,
                leaves >= budget::least_leaves(),
                "a cap of 2^{log} bytes at N = {n} has {leaves} leaves"
            );
        }
    }
}

#[test]
fn a_cap_that_holds_a_view_holds_its_corner() {
    check_least(&budget::leaves_within);
}

negative_control!(
    a_cap_that_holds_a_view_holds_its_corner,
    "leaves counted at two copies",
    expected = "leaves",
    check_least(&|cap, n, _| budget::leaves_within(cap, n, 2))
);

fn check_page(of_page: &dyn Fn(Option<f64>) -> Available) {
    for gib in [0.25, 2.0, 4.0, 8.0, 32.0] {
        let page = of_page(Some(gib));
        let most = (gib / 2.0).min(4.0) * GIB as f64;
        assert!(
            page.bytes <= most as u64,
            "a page takes {} of {gib} GiB",
            page.bytes
        );
        assert_eq!(page.bytes, most as u64);
    }
    for none in [None, Some(0.0), Some(f64::NAN), Some(-1.0)] {
        assert_eq!(of_page(none), Available::assumed());
    }
    assert_eq!(Available::of(Some(0)), Available::assumed());
    assert_eq!(Available::assumed().bytes, GIB);
}

#[test]
fn a_page_takes_half_the_machine() {
    check_page(&Available::of_page);
}

negative_control!(
    a_page_takes_half_the_machine,
    "the machine's memory taken whole",
    expected = "a page takes",
    check_page(&|gib| Available::of_page(gib.map(|g| 2.0 * g)))
);

fn check_grants(grants: &dyn Fn(Option<u64>, usize) -> bool) {
    let left = 3 * GIB as usize;
    assert!(
        grants(Some(GIB), left),
        "a page is refused what it can address"
    );
    assert!(
        !grants(Some(GIB), left + 1),
        "a page is granted a byte past what it can address"
    );
    assert!(grants(Some(4 * GIB), 0) && !grants(Some(4 * GIB), 1));
    assert!(grants(None, 1 << 20), "the allocator refused 1 MiB");
    assert!(!grants(None, usize::MAX), "the allocator was not asked");
}

#[test]
fn a_page_is_granted_what_it_can_address() {
    check_grants(&budget::grants);
}

negative_control!(
    a_page_is_granted_what_it_can_address,
    "the page's own bytes left out",
    expected = "a byte past what it can address",
    check_grants(&|page, bytes| budget::grants(page.map(|_| 0), bytes))
);

fn check_steady(afresh: bool) {
    let settings = asked(3, 64);
    let mut budget = Budget::default();
    assert!(budget.follow(&settings, &limits(GIB), &mut |_| true));
    let first = budget.shares();
    for frame in 0..100u64 {
        if afresh {
            budget = Budget::default();
        }
        // Up to 4.9 % either way.
        let off = GIB / 1000 * (frame * 13 % 50);
        let now = if frame % 2 == 0 { GIB + off } else { GIB - off };
        let moved = budget.follow(&settings, &limits(now), &mut |_| true);
        assert!(
            !moved && budget.shares() == first,
            "frame {frame} moved the budget"
        );
    }
    assert!(budget.follow(&settings, &limits(GIB / 10 * 9), &mut |_| true));
    assert!(budget.shares() != first, "10 % less moved nothing");
}

#[test]
fn small_moves_are_not_followed() {
    check_steady(false);
}

negative_control!(
    small_moves_are_not_followed,
    "a budget begun again each frame",
    expected = "moved the budget",
    check_steady(true)
);
