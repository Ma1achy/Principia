//! A stain that came from outside the machine: each source it carries waits to be allowed ([`render::allow`]).
//!
//! The reader of a stain someone sent, or a shader file someone gave, calls [`mark`] once on what it read. A node whose
//! source waits is drawn at its slot's default and says so; [`allow`] is the owner's one answer for that source, on this
//! machine, for every stain that carries it.

use render::allow::{self, Standing};

use crate::contract::stain::assembled::node_source;
use crate::contract::stain::graph::{NodeId, StainGraph};

/// `g`'s source at node `id`, if it carries one: a custom or pinned occupant's text.
fn text(g: &StainGraph, id: NodeId) -> Option<String> {
    let node = g.node(id)?;
    // A shipped source and a field's are ours: only a text someone wrote can wait.
    match node.occupant {
        crate::contract::stain::graph::Occupant::Custom(_)
        | crate::contract::stain::graph::Occupant::Pinned(_) => {
            node_source(node.kind, &node.occupant).ok().flatten()
        }
        _ => None,
    }
}

/// Every source `g` carries is from outside, and waits until allowed.
pub fn mark(g: &StainGraph) {
    for node in g.nodes() {
        if let Some(t) = text(g, node.id) {
            allow::mark_outside(&t);
        }
    }
}

/// Every source `g` carries that `into`, which it is added to, has not is from outside, and waits until allowed.
// Don't mark the ones `into` has: a mark is on the text, so the owner's own node with it would stop too.
pub fn mark_new(g: &StainGraph, into: &StainGraph) {
    let known: Vec<String> = into.nodes().filter_map(|n| text(into, n.id)).collect();
    let texts = g.nodes().filter_map(|n| text(g, n.id));
    for t in texts.filter(|t| !known.contains(t)) {
        allow::mark_outside(&t);
    }
}

/// The nodes of `g` whose sources wait: the stain's problems to show, each with its note.
pub fn waiting(g: &StainGraph) -> Vec<NodeId> {
    g.nodes()
        .filter(|n| text(g, n.id).is_some_and(|t| allow::standing(&t) == Standing::Waiting))
        .map(|n| n.id)
        .collect()
}

/// The owner allows node `id`'s source, and every copy of it. Nothing happens for a node with none.
pub fn allow(g: &StainGraph, id: NodeId) {
    if let Some(t) = text(g, id) {
        allow::allow(&t);
    }
}
