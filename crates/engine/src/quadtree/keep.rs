//! Which quads' marches a source keeps between landings ([`QuadSource::keep`](super::planner::QuadSource::keep)), most
//! useful to the view first: the source keeps as many from the front as its budget holds.
//!
//! **Every quad of the live tree, not only those a pass asks for.** At a new landing the tree is decided top-down again:
//! the first pass asks for the roots alone and the quads below them wait. Don't keep only what the pass asks for: the
//! marches below the roots are then dropped at every landing, and each quad marches from 0 when the tree reaches it.
//!
//! **The order** reads the view and the address alone: quads in the view first, then coarser first (a coarse quad covers
//! more of the view, and no quad below it is asked for until it lands), then nearest the view's centre, then row and
//! column. A quad's copies stay together, since it is resolved only once all are held. Don't put the quads being asked
//! for first, nor the last marched: every quad of the tree is asked for at each landing, so an order that turns with the
//! asking drops, over budget, each march just before it is wanted.

use std::collections::HashSet;

use super::cache::QuadKey;
use super::planner::{overlap, score, Camera, Settings, Wanted};
use super::{Quad, QuadAddress};
use crate::contract::sim_config::SimConfig;

/// The quad copies whose marches to keep, each once and at no landing: `asked` (a plan's
/// [`keep`](super::planner::Plan::keep)) and the quads the live tree holds (`tree`), each copy up to
/// [`Settings::copies`], in [the module](self)'s order.
pub fn order(
    camera: &Camera,
    settings: &Settings,
    anchor: &SimConfig,
    n: usize,
    asked: &[QuadKey],
    tree: &[QuadAddress],
) -> Vec<QuadKey> {
    let rank = |address: QuadAddress| {
        let wanted = Wanted {
            address,
            complexity: 0.0,
        };
        let seen = overlap(address.rect(), camera.view).is_some();
        (seen, score(camera, settings, &wanted).d2_centre, address)
    };
    // Don't derive a copy's key from copy 0's: an image across a pole keeps its copies past 0 under its own address.
    let of_tree = tree.iter().flat_map(|&address| {
        let (at, quad) = (rank(address), Quad { address, n });
        (0..=settings.copies).map(move |copy| {
            let key = QuadKey::of_copy(anchor, &quad, settings.source.clone(), copy);
            (at, key)
        })
    });
    let of_asked = asked.iter().map(|k| (rank(k.address), k.clone()));
    let mut ranked: Vec<_> = of_tree.chain(of_asked).collect();
    ranked.sort_by(|((seen_a, d_a, a), key_a), ((seen_b, d_b, b), key_b)| {
        seen_b
            .cmp(seen_a)
            .then(a.level.cmp(&b.level))
            .then(d_a.total_cmp(d_b))
            .then(a.j.cmp(&b.j))
            .then(a.i.cmp(&b.i))
            .then(key_a.copy.cmp(&key_b.copy))
    });
    // Every key shares the anchor, `N` and the source, so the address and the copy tell them apart.
    let mut listed = HashSet::new();
    ranked
        .into_iter()
        .map(|(_, key)| key)
        .filter(|key| listed.insert((key.address, key.copy)))
        .collect()
}
