//! The stain editor's edits: add, delete, duplicate, wire, unwire, picking a node's occupant and setting its params and ramp, each a typed
//! [`StainEdit`]. [`apply`] checks one against a graph and, accepted, returns the one [`SetField`] that writes the
//! edited graph, `RenderField::StainGraph`, undoable (R-52, R-69); refused, it returns the reason ([`Refusal`]) and
//! the graph is as it was.
//!
//! - `OUT` is the one singleton: adding, deleting or duplicating it is refused.
//! - A wire attaches to any in-port. One whose type does not fit is a problem on the node it enters
//!   ([`StainGraph::problems`]), never a refusal; a wire that would close a cycle is refused.
//! - An in-port takes one wire: a wire dropped on an occupied in-port replaces the one there (last write wins); an
//!   out-port feeds any number.
//! - An edit that leaves the graph as it is (a wire dropped where it already is, an empty in-port unwired) is refused as [`Refusal::NoChange`], so every accepted edit changes the graph.

use std::fmt;

use render::assemble;

use crate::contract::set_field::{Edit, RenderField, SetField};
use crate::contract::stain::graph::{GraphError, NodeId, NodeKind, Occupant, Ramp, StainGraph};

/// One edit of the stain graph.
#[derive(Clone, Debug, PartialEq)]
pub enum StainEdit {
    /// Add a node of `kind` holding `occupant` (§7, "Add node"), its id one past the largest.
    Add { kind: NodeKind, occupant: Occupant },
    /// Delete node `node` and its wires (§7, "Delete node"); its consumers' in-ports dangle and read as None (§13).
    Delete { node: NodeId },
    /// Add a copy of node `node`, its kind, occupant, params and ramp, without its wires, its id one past the largest.
    Duplicate { node: NodeId },
    /// Wire `from`'s out-port into `to`'s in-port `port` (§7, "Wire (create)").
    Wire { from: NodeId, to: NodeId, port: u32 },
    /// Remove the wire into `to`'s in-port `port` (§7, "Wire (delete)").
    Unwire { to: NodeId, port: u32 },
    /// Pick node `node`'s occupant (gui_state_contract §5, mode 1: "Selecting writes an id. One field edit.").
    Occupant { node: NodeId, occupant: Occupant },
    /// Set node `node`'s uniform `name` to `value`.
    Param {
        node: NodeId,
        name: String,
        value: Vec<f64>,
    },
    /// Set a `map` node's custom-stop ramp, or remove it with `None` (colour_composition §9.4).
    Ramp { node: NodeId, ramp: Option<Ramp> },
    /// Replace the graph by this one, an edit made on the whole graph: a node's code updated, reverted or written out
    /// as a copy, or an occupant taken with the values carried over. Accepted where it is a graph.
    Graph(StainGraph),
}

/// What a refused add, delete or duplicate asked of `OUT`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Add,
    Delete,
    Duplicate,
}

/// Why an edit was refused; the graph is as it was.
#[derive(Clone, Debug, PartialEq)]
pub enum Refusal {
    /// `OUT` is the one singleton: never added, deleted or duplicated.
    FixedSingleton { kind: NodeKind, action: Action },
    /// The graph has no node `0`.
    NoNode(NodeId),
    /// Node `node` has `ports` in-port(s), so no in-port `port`.
    NoPort {
        node: NodeId,
        port: u32,
        ports: usize,
    },
    /// `to` already feeds `from`, so the wire would close a cycle (§4).
    Cycle { from: NodeId, to: NodeId },
    /// The edit leaves the graph as it is.
    NoChange,
    /// The graph refuses the result for another reason: an occupant its slot does not take, a param no uniform
    /// admits, or a ramp off a `map` node.
    Graph(GraphError),
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::FixedSingleton { kind, action } => {
                let done = match action {
                    Action::Add => "added",
                    Action::Delete => "deleted",
                    Action::Duplicate => "duplicated",
                };
                let kind = match kind {
                    NodeKind::Out => "OUT",
                    other => assemble::Kind::from(*other).name(),
                };
                write!(f, "the {kind} is a fixed singleton: it is never {done}")
            }
            Refusal::NoNode(id) => write!(f, "no node {}", id.0),
            Refusal::NoPort { node, port, ports } => {
                write!(f, "node {} has {ports} in-port(s); no port {port}", node.0)
            }
            Refusal::Cycle { from, to } => write!(
                f,
                "node {} already feeds node {}: the wire would close a cycle",
                to.0, from.0
            ),
            Refusal::NoChange => f.write_str("the edit leaves the graph as it is"),
            Refusal::Graph(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for Refusal {}

impl From<GraphError> for Refusal {
    fn from(e: GraphError) -> Refusal {
        Refusal::Graph(e)
    }
}

/// Checks `edit` against `graph`: accepted, the one `SetField` writing the edited graph, undoable (R-52); refused,
/// why.
pub fn apply(graph: &StainGraph, edit: &StainEdit) -> Result<SetField, Refusal> {
    let mut next = graph.clone();
    match edit {
        StainEdit::Add { kind, occupant } => {
            singleton(*kind, Action::Add)?;
            next.add(*kind, occupant.clone())?;
        }
        StainEdit::Delete { node } => {
            singleton(kind_of(graph, *node)?, Action::Delete)?;
            next.remove(*node)?;
        }
        StainEdit::Duplicate { node } => {
            singleton(kind_of(graph, *node)?, Action::Duplicate)?;
            next.duplicate(*node)?;
        }
        StainEdit::Wire { from, to, port } => {
            wire(graph, *from, *to, *port)?;
            next.connect(*from, *to, *port as usize)?;
            if *port == 0 {
                next.follow_into(*to)?;
            }
        }
        StainEdit::Unwire { to, port } => {
            kind_of(graph, *to)?;
            next.disconnect(*to, *port as usize)?;
        }
        StainEdit::Occupant { node, occupant } => {
            kind_of(graph, *node)?;
            next.set_occupant(*node, occupant.clone())?;
            // The mode picked for a map stands, whatever arrives.
            follow(graph, &mut next, *node)?;
        }
        StainEdit::Param { node, name, value } => {
            kind_of(graph, *node)?;
            next.set_param(*node, name, value.clone())?;
            follow(graph, &mut next, *node)?;
        }
        StainEdit::Ramp { node, ramp } => {
            kind_of(graph, *node)?;
            next.set_ramp(*node, ramp.clone())?;
        }
        StainEdit::Graph(g) => {
            g.check()?;
            next = g.clone();
        }
    }
    if next == *graph {
        return Err(Refusal::NoChange);
    }
    Ok(SetField {
        edit: Edit::Render(RenderField::StainGraph(next)),
        no_history: false,
    })
}

/// The maps node `node` feeds follow what it gives, where the edit from `was` to `now` changed that: any other edit of it
/// leaves a mode picked against the type standing.
pub fn follow(was: &StainGraph, now: &mut StainGraph, node: NodeId) -> Result<(), GraphError> {
    if was.ports_of(node)?.outputs != now.ports_of(node)?.outputs {
        now.follow(node)?;
    }
    Ok(())
}

/// Refuses `action` on a fixed singleton.
fn singleton(kind: NodeKind, action: Action) -> Result<(), Refusal> {
    match kind {
        NodeKind::Out => Err(Refusal::FixedSingleton { kind, action }),
        _ => Ok(()),
    }
}

/// Node `id`'s kind, or [`Refusal::NoNode`].
fn kind_of(graph: &StainGraph, id: NodeId) -> Result<NodeKind, Refusal> {
    graph.node(id).map(|n| n.kind).ok_or(Refusal::NoNode(id))
}

/// Checks a wire `from` → `to`.`port`: both nodes exist, the port does, and no cycle closes. The types are not
/// checked: a wire that does not fit is a problem on `to`, shown on the node.
fn wire(graph: &StainGraph, from: NodeId, to: NodeId, port: u32) -> Result<(), Refusal> {
    kind_of(graph, from)?;
    kind_of(graph, to)?;
    let ports = graph.in_ports(to)?;
    if port as usize >= ports.len() {
        return Err(Refusal::NoPort {
            node: to,
            port,
            ports: ports.len(),
        });
    }
    if from == to || graph.feeds(to, from) {
        return Err(Refusal::Cycle { from, to });
    }
    Ok(())
}
