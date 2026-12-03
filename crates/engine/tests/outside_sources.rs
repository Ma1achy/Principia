//! A stain from outside: its sources wait until the owner allows each. Pass criteria, written before the run:
//! after `mark`, the node holding a custom colour is the one `waiting` names, and no other (the shipped combiner is
//! not); after `allow` on it, `waiting` is empty; a second stain carrying the same text is not waiting either; a
//! stain never marked has nothing waiting. The control marks nothing: the node is then not waiting, so the check
//! that it is fails.

use engine::contract::stain::graph::{NodeId, NodeKind, Occupant, StainGraph};
use engine::contract::stain::outside;
use validation::negative_control;

fn carrying(text: &str) -> (StainGraph, NodeId) {
    let mut g = StainGraph::new();
    let id = g
        .add(NodeKind::Colour, Occupant::Custom(text.to_owned()))
        .unwrap_or_else(|e| panic!("{e}"));
    (g, id)
}

fn check(marks: bool, text: &str) {
    let (g, id) = carrying(text);
    if marks {
        outside::mark(&g);
    }
    assert_eq!(outside::waiting(&g), vec![id], "the sent source waits");
    outside::allow(&g, id);
    assert!(outside::waiting(&g).is_empty(), "allowed, nothing waits");
    let (again, _) = carrying(text);
    outside::mark(&again);
    assert!(
        outside::waiting(&again).is_empty(),
        "the same text in another stain was allowed with it"
    );
}

const SENT: &str = "fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(0.3141); }";
#[cfg(feature = "controls")]
const SENT_CONTROL: &str = "fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(0.3142); }";

#[test]
fn outside_sources_wait_until_allowed() {
    check(true, SENT);
}

negative_control!(
    outside_sources_wait_until_allowed,
    "nothing marked",
    expected = "the sent source waits",
    check(false, SENT_CONTROL),
);
