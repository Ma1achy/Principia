//! A shader opened as a graph (`render::graph_text`): the graph's text, each node's code and declarations in a block
//! of its own, and the graph a text is.
//!
//! The text holds what a shader is, never what its settings are, so [`open`] takes the graph it replaces and carries
//! each node's values over by the node's id. A block whose code is still the source its node had keeps that occupant,
//! a shipped source, a field or a saved one, whatever the text's marker says; any other code is that node's custom
//! occupant, and only that node's.

use std::collections::BTreeMap;

use render::assemble;
use render::graph_text::{self, Entry};

use crate::contract::stain::graph::{
    GraphError, Node, NodeId, NodeKind, Occupant, StainGraph, Wire,
};

/// What a text is.
#[derive(Clone, Debug, PartialEq)]
pub enum Opened {
    /// The graph the text is.
    Graph(StainGraph),
    /// One function of ours and nothing else: the graph with that one node, in its place on the backbone.
    Node(StainGraph),
    /// No graph form, and why. The graph it was opened over still draws.
    Code(String),
}

/// `g` as text: every node's block, in id order.
pub fn graph_text(g: &StainGraph) -> Result<String, GraphError> {
    let mut entries = Vec::new();
    for n in g.nodes() {
        let ports = g.in_ports(n.id)?.len();
        let wires = g.wires();
        let inputs = (0..ports)
            .map(|k| {
                wires
                    .iter()
                    .find(|w| w.to == n.id && w.port as usize == k)
                    .map(|w| w.from.0)
            })
            .collect();
        entries.push(Entry {
            id: n.id.0,
            kind: n.kind.into(),
            occupant: (&n.occupant).into(),
            inputs,
        });
    }
    graph_text::write(&entries).map_err(GraphError)
}

/// What `text` is, opened over `over`, the graph it replaces.
pub fn open(over: &StainGraph, text: &str) -> Result<Opened, GraphError> {
    match graph_text::open(text) {
        graph_text::Opened::Code(why) => Ok(Opened::Code(why)),
        graph_text::Opened::Single { kind, text } => single(kind.into(), text).map(Opened::Node),
        graph_text::Opened::Graph(entries) => match graph(over, &entries) {
            Ok(g) => Ok(Opened::Graph(g)),
            Err(why) => Ok(Opened::Code(why.0)),
        },
    }
}

/// The graph of `entries`, each node's values those of the node of its id in `over`.
fn graph(over: &StainGraph, entries: &[Entry]) -> Result<StainGraph, GraphError> {
    let mut wires = Vec::new();
    for e in entries {
        for (port, from) in e.inputs.iter().enumerate() {
            if let Some(from) = from {
                wires.push(Wire {
                    from: NodeId(*from),
                    to: NodeId(e.id),
                    port: u32::try_from(port).map_err(|_| GraphError("too many ports".into()))?,
                });
            }
        }
    }
    // A node whose carried values the graph refuses (a value its edited declaration no longer admits) returns to its
    // defaults alone: found by carrying one node's values at a time, so a refusal is never charged to another node.
    let build = |carry: &[bool]| {
        let nodes = entries
            .iter()
            .zip(carry)
            .map(|(e, &c)| node(over, e, c))
            .collect();
        StainGraph::from_parts(nodes, wires.clone())
    };
    let all = vec![true; entries.len()];
    if let Ok(g) = build(&all) {
        return Ok(g);
    }
    let mut carry = vec![false; entries.len()];
    // The graph must hold with every node at its defaults, or the text is no graph the values could help.
    build(&carry)?;
    for k in 0..entries.len() {
        carry[k] = true;
        if build(&carry).is_err() {
            carry[k] = false;
        }
    }
    build(&carry)
}

/// Entry `e` as a node: its occupant as `over`'s node of its id has it where the code is that node's own, and its
/// values where `carry`.
fn node(over: &StainGraph, e: &Entry, carry: bool) -> Node {
    let kind = NodeKind::from(e.kind);
    let was = over.node(NodeId(e.id)).filter(|n| n.kind == kind);
    let shipped = |o: &Occupant| assemble::occupant_source(e.kind, &o.into()).ok().flatten();
    let occupant = match (&e.occupant, was) {
        (assemble::Occupant::Custom(text), Some(w))
            if shipped(&w.occupant).as_deref() == Some(text) =>
        {
            w.occupant.clone()
        }
        (assemble::Occupant::None, _) => Occupant::None,
        (assemble::Occupant::Field(f), _) => Occupant::Field(f.clone()),
        (assemble::Occupant::BuiltIn(b), _) => Occupant::Builtin(b.clone()),
        (assemble::Occupant::Custom(text), _) => Occupant::Custom(text.clone()),
    };
    let declared: Vec<String> = assemble::declaration(e.kind, &(&occupant).into())
        .map(|d| d.uniforms.into_iter().map(|u| u.name).collect())
        .unwrap_or_default();
    let (params, ramp, lost_fields) = match was.filter(|_| carry) {
        Some(w) => (
            w.params
                .iter()
                .filter(|(name, _)| declared.contains(name))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
            w.ramp.clone(),
            w.lost_fields.clone(),
        ),
        None => (BTreeMap::new(), None, BTreeMap::new()),
    };
    Node {
        id: NodeId(e.id),
        kind,
        occupant,
        params,
        ramp,
        lost_fields,
    }
}

/// The backbone with one node of `kind` holding `text`, wired where its kind goes: a colour into the combiner's first
/// in-port, a brightness into its second, a post between the combiner and `OUT`; a combiner is the combiner; a source
/// stands alone.
// The plan is unclear here; chose the plain backbone around the node, because a pasted function says nothing of the
// rest of the graph.
fn single(kind: NodeKind, text: String) -> Result<StainGraph, GraphError> {
    let mut g = StainGraph::new();
    let (combiner, out) = (NodeId(0), NodeId(1));
    let custom = Occupant::Custom(text);
    match kind {
        NodeKind::Combiner => g.set_occupant(combiner, custom)?,
        NodeKind::Source => {
            g.add(kind, custom)?;
        }
        NodeKind::Colour | NodeKind::Brightness => {
            let id = g.add(kind, custom)?;
            let port = usize::from(kind == NodeKind::Brightness);
            g.connect(id, combiner, port)?;
        }
        NodeKind::Post => {
            let id = g.add(kind, custom)?;
            g.connect(combiner, id, 0)?;
            g.connect(id, out, 0)?;
        }
        NodeKind::Out => return Err(GraphError("OUT has no code".into())),
    }
    Ok(g)
}
