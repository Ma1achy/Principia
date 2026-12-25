//! The stain graph: a free, typed general graph with exactly one `OUT`. Nodes, their typed ports ([`ports`](super::ports)), the wires and the per-node params, a `colour`
//! node's custom-stop ramp among them ([`Ramp`]), are the stain's data, and serialise with `RenderState` as one value;
//! the canonical form ([`Canonical`]) is what the fragment key and the render key hash (lowering contract Part 5;
//! render contract Part 3; REQ-RENDER-075).
//!
//! Every construction is checked, an edit and a deserialised graph alike ([`StainGraph::check`]): `OUT` is the
//! one singleton, made by [`StainGraph::new`] and never added or deleted; an in-port takes one wire, a new one
//! replacing the old; the graph is acyclic; each param is a value of its occupant's `uniformSchema`, and only a
//! `map` node has a ramp; and the graph lowers ([`StainGraph::lower`]). A wire whose type does not fit its port is
//! no refusal: it is a problem on the node it enters ([`StainGraph::problems`]), and the assembler reads that port as
//! unwired. A refused edit leaves the graph as it was. The editor's edits, typed and each with its refusal's reason, are
//! [`edit`](super::edit)'s.
//!
//! The port rules, the occupants' declarations and the lowering are the render crate's, the fragment side's
//! (systems_architecture §7.1: `engine` depends on `render`, never the reverse).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use render::assemble::{self, AssembleError, Kind, Stain};

pub use render::assemble::{PortType, Uniform, UniformType};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::contract::canonical;
use crate::contract::stain::layout::Layout;
use crate::contract::stain::modes::{self, Mode};
use crate::contract::stain::ports::{Direction, Port, Ports, Subtype};
pub use crate::contract::stain::ramp::Ramp;
pub use crate::contract::stain::saved::Pinned;

/// A node's id: stable across edits, and not part of the canonical form.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct NodeId(pub u32);

/// A node kind: what its occupant may be and which ports it has (`render::assemble::Kind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    Source,
    Map,
    Combiner,
    Constant,
    Math,
    Reroute,
    Out,
}

impl NodeKind {
    /// The type on the kind's out-port where the kind fixes one: a source's field; `OUT` has none, and the other kinds
    /// take theirs from their occupant ([`StainGraph::ports_of`]).
    pub fn output(self) -> Option<PortType> {
        match self {
            NodeKind::Source => Some(PortType::Field),
            _ => None,
        }
    }
}

impl From<NodeKind> for Kind {
    fn from(k: NodeKind) -> Kind {
        match k {
            NodeKind::Source => Kind::Source,
            NodeKind::Map => Kind::Map,
            NodeKind::Combiner => Kind::Combiner,
            NodeKind::Constant => Kind::Constant,
            NodeKind::Math => Kind::Math,
            NodeKind::Reroute => Kind::Reroute,
            NodeKind::Out => Kind::Out,
        }
    }
}

impl From<Kind> for NodeKind {
    fn from(k: Kind) -> NodeKind {
        match k {
            Kind::Source => NodeKind::Source,
            Kind::Map => NodeKind::Map,
            Kind::Combiner => NodeKind::Combiner,
            Kind::Constant => NodeKind::Constant,
            Kind::Math => NodeKind::Math,
            Kind::Reroute => NodeKind::Reroute,
            Kind::Out => NodeKind::Out,
        }
    }
}

/// What occupies a node (render contract Part 2; gui_state_contract §5): None, a built-in source's field, a shipped
/// source by its name in its slot, a custom occupant's WGSL, or code saved from a shipped source that this build's file
/// no longer matches, held by value ([`Pinned`]). It is saved by value whatever it is ([`saved`](super::saved)).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Occupant {
    None,
    Field(String),
    Named(String),
    Custom(String),
    Pinned(Pinned),
}

impl From<&Occupant> for assemble::Occupant {
    fn from(o: &Occupant) -> assemble::Occupant {
        match o {
            Occupant::None => assemble::Occupant::None,
            Occupant::Field(f) => assemble::Occupant::Field(f.clone()),
            Occupant::Named(id) => assemble::Occupant::Named(id.clone()),
            Occupant::Custom(text) => assemble::Occupant::Custom(text.clone()),
            // Its own text, never the file its id names now: what was saved is what is drawn.
            Occupant::Pinned(p) => assemble::Occupant::Custom(p.source.clone()),
        }
    }
}

/// One node: its id, kind, occupant and params, each a uniform's value by the uniform's name, one number per
/// component, and, on a `colour` node, its custom-stop ramp where it has one (colour_composition §9.4), serialised as
/// `ramp` and left out where it has none. Saved with its occupant's code by value ([`saved`](super::saved)).
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub id: NodeId,
    pub kind: NodeKind,
    pub occupant: Occupant,
    pub params: BTreeMap<String, Vec<f64>>,
    pub ramp: Option<Ramp>,
    /// A `field` uniform's saved field that no field of this build is, by uniform: the stain opened with the uniform at
    /// its default, and the editor says which field is gone. Saved again as it was.
    pub lost_fields: BTreeMap<String, String>,
    /// The settings of the modes a map held before the one it holds, the last held last ([`modes`](super::modes)).
    pub modes: Vec<Mode>,
}

/// One wire: from a node's out-port into another's in-port, by its position: a u32, as the graph serialises with
/// `RenderState`, and no serialised type has a `usize` field (R-329).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wire {
    pub from: NodeId,
    pub to: NodeId,
    pub port: u32,
}

/// Why a graph or an edit was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphError(pub String);

impl fmt::Display for GraphError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for GraphError {}

impl From<AssembleError> for GraphError {
    fn from(e: AssembleError) -> GraphError {
        GraphError(e.to_string())
    }
}

/// The stain graph. Serialised as its nodes and wires, in id order; deserialising checks it as an edit does.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Parts", into = "Parts")]
pub struct StainGraph {
    nodes: BTreeMap<NodeId, Node>,
    /// Each in-port's wire, keyed by `(to, port)`, its value the node feeding it.
    wires: BTreeMap<(NodeId, usize), NodeId>,
    /// Where its nodes are on the canvas, and the comments round them ([`layout`](super::layout)).
    layout: Layout,
}

/// Nodes and the wires into them, to be added to a graph as they are ([`StainGraph::with`]).
pub(crate) struct StainNodes {
    pub nodes: Vec<Node>,
    pub wires: Vec<Wire>,
}

/// The serialised form.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Parts {
    nodes: Vec<Node>,
    wires: Vec<Wire>,
    #[serde(default, skip_serializing_if = "Layout::is_empty")]
    layout: Layout,
}

impl TryFrom<Parts> for StainGraph {
    type Error = GraphError;

    fn try_from(p: Parts) -> Result<StainGraph, GraphError> {
        let mut g = StainGraph {
            nodes: BTreeMap::new(),
            wires: BTreeMap::new(),
            layout: p.layout,
        };
        for n in p.nodes {
            if g.nodes.insert(n.id, n.clone()).is_some() {
                return Err(GraphError(format!("node id {} is used twice", n.id.0)));
            }
        }
        for w in p.wires {
            if g.wires.insert((w.to, w.port as usize), w.from).is_some() {
                return Err(GraphError(format!(
                    "node {}'s in-port {} has two wires; an in-port takes one",
                    w.to.0, w.port
                )));
            }
        }
        g.check()?;
        g.layout.check(|id| g.nodes.contains_key(&id))?;
        Ok(g)
    }
}

impl From<StainGraph> for Parts {
    fn from(g: StainGraph) -> Parts {
        Parts {
            wires: g.wires(),
            nodes: g.nodes.into_values().collect(),
            layout: g.layout,
        }
    }
}

impl Default for StainGraph {
    fn default() -> StainGraph {
        StainGraph::new()
    }
}

impl StainGraph {
    /// The graph with `OUT` alone (id 0): any number of sources and nodes are added to it.
    pub fn new() -> StainGraph {
        let out = NodeId(0);
        StainGraph {
            nodes: BTreeMap::from([(
                out,
                Node {
                    id: out,
                    kind: NodeKind::Out,
                    occupant: Occupant::None,
                    params: BTreeMap::new(),
                    ramp: None,
                    lost_fields: BTreeMap::new(),
                    modes: Vec::new(),
                },
            )]),
            wires: BTreeMap::new(),
            layout: Layout::default(),
        }
    }

    /// The graph of `nodes` and `wires`, checked as any graph is ([`StainGraph::check`]): what a text opened as nodes
    /// becomes.
    pub fn from_parts(nodes: Vec<Node>, wires: Vec<Wire>) -> Result<StainGraph, GraphError> {
        StainGraph::try_from(Parts {
            nodes,
            wires,
            layout: Layout::default(),
        })
    }

    /// The graph with `more` beside what it holds, checked: no id of theirs is one of its own.
    pub(crate) fn with(&self, more: StainNodes) -> Result<StainGraph, GraphError> {
        let mut parts = Parts::from(self.clone());
        parts.nodes.extend(more.nodes);
        parts.wires.extend(more.wires);
        StainGraph::try_from(parts)
    }

    /// Where the graph's nodes are, which are collapsed, and its comments.
    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    /// Lays the graph out as `layout`, refused where that is not a layout of its nodes.
    pub fn set_layout(&mut self, layout: Layout) -> Result<(), GraphError> {
        layout.check(|id| self.nodes.contains_key(&id))?;
        self.layout = layout;
        Ok(())
    }

    /// `OUT`'s id.
    pub(crate) fn out(&self) -> NodeId {
        let out = self.nodes.values().find(|n| n.kind == NodeKind::Out);
        out.expect("a checked graph has one OUT").id
    }

    /// The node `id`.
    pub fn node(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(&id)
    }

    /// The wires, in `(to, port)` order.
    pub fn wires(&self) -> Vec<Wire> {
        self.wires
            .iter()
            .map(|(&(to, port), &from)| Wire {
                from,
                to,
                // An in-port's position is below the assembler's few inputs (`assemble::MAX_INPUTS`), so it fits.
                port: u32::try_from(port).expect("an in-port's position fits a u32"),
            })
            .collect()
    }

    /// The node wired into in-port `port` of `to`.
    pub fn feeder(&self, to: NodeId, port: usize) -> Option<NodeId> {
        self.wires.get(&(to, port)).copied()
    }

    /// The nodes, in id order.
    pub fn nodes(&self) -> impl Iterator<Item = &Node> {
        self.nodes.values()
    }

    /// Node `id`'s in-ports, in order, each its type (render_gui_spec Part II §3.1): what an editor draws on its left
    /// edge.
    pub fn in_ports(&self, id: NodeId) -> Result<Vec<PortType>, GraphError> {
        let n = self.nodes.get(&id).ok_or_else(|| no_node(id))?;
        self.ports(n)
    }

    /// The uniforms node `id`'s occupant declares (its `uniformSchema`, lowering contract Part 3), each with its
    /// default and range: what a node's params are values of.
    pub fn uniforms(&self, id: NodeId) -> Result<Vec<Uniform>, GraphError> {
        let n = self.nodes.get(&id).ok_or_else(|| no_node(id))?;
        Ok(assemble::declaration(n.kind.into(), &(&n.occupant).into())?.uniforms)
    }

    /// Adds a node of `kind` with `occupant`, its id one past the largest in the graph; a second `OUT` is refused.
    pub fn add(&mut self, kind: NodeKind, occupant: Occupant) -> Result<NodeId, GraphError> {
        if kind == NodeKind::Out {
            return Err(GraphError(
                "the graph has one OUT: it is never added".into(),
            ));
        }
        let id = self.next_id();
        self.edit(|g| {
            g.nodes.insert(
                id,
                Node {
                    id,
                    kind,
                    occupant,
                    params: BTreeMap::new(),
                    ramp: None,
                    lost_fields: BTreeMap::new(),
                    modes: Vec::new(),
                },
            );
            Ok(())
        })?;
        Ok(id)
    }

    /// Adds a copy of node `id`, its kind, occupant, params and ramp, without its wires, its id one past the largest
    /// in the graph; `OUT` is refused.
    pub fn duplicate(&mut self, id: NodeId) -> Result<NodeId, GraphError> {
        let n = self.nodes.get(&id).ok_or_else(|| no_node(id))?;
        if n.kind == NodeKind::Out {
            return Err(GraphError(
                "the graph has one OUT: it is never duplicated".into(),
            ));
        }
        let copy = self.next_id();
        let mut node = n.clone();
        node.id = copy;
        self.edit(|g| {
            g.nodes.insert(copy, node);
            Ok(())
        })?;
        Ok(copy)
    }

    /// Adds a copy of node `id` whose occupant is its real source, written out as a custom: the same code, so the same
    /// fragment key and the same picture, now text to edit. Its kind, params and ramp are copied, its wires are not.
    pub fn duplicate_as_custom(&mut self, id: NodeId) -> Result<NodeId, GraphError> {
        let n = self.nodes.get(&id).ok_or_else(|| no_node(id))?;
        let text = assemble::occupant_source(n.kind.into(), &(&n.occupant).into())?
            .ok_or_else(|| GraphError(format!("node {} holds no code to copy", id.0)))?;
        let mut next = self.clone();
        let copy = next.duplicate(id)?;
        next.nodes
            .get_mut(&copy)
            .expect("the copy was just added")
            .occupant = Occupant::Custom(text);
        next.check()?;
        *self = next;
        Ok(copy)
    }

    /// The id one past the largest in the graph.
    pub(crate) fn next_id(&self) -> NodeId {
        NodeId(self.nodes.keys().last().map_or(0, |n| n.0 + 1))
    }

    /// Removes node `id` and its wires; `OUT` is refused.
    pub fn remove(&mut self, id: NodeId) -> Result<(), GraphError> {
        if self.nodes.get(&id).is_some_and(|n| n.kind == NodeKind::Out) {
            return Err(GraphError("OUT is the one singleton: never deleted".into()));
        }
        self.edit(|g| {
            g.nodes.remove(&id).ok_or_else(|| no_node(id))?;
            g.wires.retain(|&(to, _), from| to != id && *from != id);
            g.layout.forget(id);
            Ok(())
        })
    }

    /// Wires `from`'s out-port into `to`'s in-port `port`, replacing the wire there (last write wins, §6).
    pub fn connect(&mut self, from: NodeId, to: NodeId, port: usize) -> Result<(), GraphError> {
        self.edit(|g| {
            g.wires.insert((to, port), from);
            Ok(())
        })
    }

    /// Removes the wire into `to`'s in-port `port`, if any; the input then reads as absent (§13).
    pub fn disconnect(&mut self, to: NodeId, port: usize) -> Result<(), GraphError> {
        self.edit(|g| {
            g.wires.remove(&(to, port));
            Ok(())
        })
    }

    /// Sets node `id`'s occupant; the wires into in-ports it no longer has and the params its schema no longer
    /// declares are dropped, but a map going from one mode to another keeps each mode's own ([`modes`](super::modes)).
    pub fn set_occupant(&mut self, id: NodeId, occupant: Occupant) -> Result<(), GraphError> {
        self.edit(|g| {
            let n = g.nodes.get_mut(&id).ok_or_else(|| no_node(id))?;
            if modes::change(n, &occupant) {
                return g.drop_stale_wires(id);
            }
            n.occupant = occupant;
            let d = assemble::declaration(n.kind.into(), &(&n.occupant).into())?;
            n.params
                .retain(|name, _| d.uniforms.iter().any(|u| &u.name == name));
            g.drop_stale_wires(id)
        })
    }

    /// [`StainGraph::set_occupant`], its declared uniforms then holding `values` alone, the rest at their defaults: one
    /// checked edit, for a code edit whose values follow its declaration (`custom::reconcile`).
    pub fn set_occupant_with(
        &mut self,
        id: NodeId,
        occupant: Occupant,
        values: &BTreeMap<String, Vec<f64>>,
    ) -> Result<(), GraphError> {
        // One edit, not set_occupant then the values: a value the new declaration no longer admits fails its check.
        self.edit(|g| {
            let n = g.nodes.get_mut(&id).ok_or_else(|| no_node(id))?;
            n.occupant = occupant;
            n.params = values.clone();
            g.drop_stale_wires(id)
        })
    }

    /// Removes the wires into in-ports node `id` no longer has.
    fn drop_stale_wires(&mut self, id: NodeId) -> Result<(), GraphError> {
        let ports = self.ports(&self.nodes[&id])?.len();
        self.wires.retain(|&(to, port), _| to != id || port < ports);
        Ok(())
    }

    /// Sets node `id`'s uniform `name` to `value`.
    pub fn set_param(&mut self, id: NodeId, name: &str, value: Vec<f64>) -> Result<(), GraphError> {
        self.edit(|g| {
            let n = g.nodes.get_mut(&id).ok_or_else(|| no_node(id))?;
            n.params.insert(name.to_owned(), value);
            Ok(())
        })
    }

    /// Removes node `id`'s value for uniform `name`, unchecked: the caller's next edit checks the graph.
    pub(crate) fn unset_param(&mut self, id: NodeId, name: &str) {
        if let Some(n) = self.nodes.get_mut(&id) {
            n.params.remove(name);
        }
    }

    /// Sets node `id`'s custom-stop ramp, or removes it with `None`; a ramp on any node but a `map` is refused.
    ///
    /// A node whose code declares a `gradient` parameter holds its ramp as that parameter's value, so it is edited,
    /// reset, saved and read by the shader as any parameter is; a node that declares none keeps it beside its params.
    // The plan is unclear here; chose to keep a ramp beside the params on a node whose code declares no gradient,
    // because nothing in it can read one, and a ramp set there before this must open as it was saved.
    pub fn set_ramp(&mut self, id: NodeId, ramp: Option<Ramp>) -> Result<(), GraphError> {
        self.edit(|g| {
            let n = g.nodes.get_mut(&id).ok_or_else(|| no_node(id))?;
            match gradient_uniform(n)? {
                Some(u) => {
                    n.ramp = None;
                    match ramp {
                        Some(r) => {
                            n.params.insert(u.name, r.to_gradient());
                        }
                        None => {
                            n.params.remove(&u.name);
                        }
                    }
                }
                None => n.ramp = ramp,
            }
            Ok(())
        })
    }

    /// Node `id`'s custom-stop ramp, where it has one: its `gradient` parameter's value where that is an OKLab ramp,
    /// else the one set beside its params.
    pub fn ramp_of(&self, id: NodeId) -> Result<Option<Ramp>, GraphError> {
        let n = self.nodes.get(&id).ok_or_else(|| no_node(id))?;
        let Some(u) = gradient_uniform(n)? else {
            return Ok(n.ramp.clone());
        };
        let v = n.params.get(&u.name).unwrap_or(&u.default);
        Ok(Ramp::from_gradient(v).ok())
    }

    /// The wires a node's declared inputs do not take: each into an input whose `@port` names the subtypes it accepts
    /// where the subtype arriving is another. A wire is never refused for it (the editor's rule); these are the
    /// Problems notes, with, for each, the library nodes that do accept it left to the caller.
    pub fn wire_notes(&self) -> Result<Vec<WireNote>, GraphError> {
        let mut out = Vec::new();
        for &(to, port) in self.wires.keys() {
            let n = &self.nodes[&to];
            let d = assemble::declaration(n.kind.into(), &(&n.occupant).into())?;
            let skip = usize::from(
                assemble::occupant_shape(n.kind.into(), &(&n.occupant).into())?
                    .is_some_and(assemble::Shape::takes_colour),
            );
            let Some(input) = port.checked_sub(skip).and_then(|k| d.inputs.get(k)) else {
                continue;
            };
            let Some(line) = d.described.ports.iter().find(|p| p.input == input.name) else {
                continue;
            };
            let Some(got) = self.ports_of(to)?.inputs.get(port).and_then(|p| p.subtype) else {
                continue;
            };
            let word = assemble::declare::Accepts::from(got);
            if !line.accepts.is_empty() && !line.accepts.contains(&word) {
                out.push(WireNote {
                    node: to,
                    port,
                    label: line.label.clone(),
                    got: word,
                    accepts: line.accepts.clone(),
                });
            }
        }
        Ok(out)
    }

    /// Whether node `from` feeds node `to`, through one wire or several: so a wire from `to` into `from` would close a
    /// cycle. A node does not feed itself in an acyclic graph.
    pub fn feeds(&self, from: NodeId, to: NodeId) -> bool {
        let mut seen = BTreeSet::new();
        let mut stack = vec![to];
        while let Some(id) = stack.pop() {
            for (_, &f) in self.wires.range((id, 0)..=(id, usize::MAX)) {
                if f == from {
                    return true;
                }
                if seen.insert(f) {
                    stack.push(f);
                }
            }
        }
        false
    }

    /// Node `id`'s ports (render_gui_spec Part II §3, §3.1): its in-ports in order, each with the subtype arriving on
    /// its wire where a `field` is wired from a source that states one, and its out-port, a source's with the subtype
    /// of the field it reads (§5).
    pub fn ports_of(&self, id: NodeId) -> Result<Ports, GraphError> {
        let n = self.nodes.get(&id).ok_or_else(|| no_node(id))?;
        let inputs = self
            .ports(n)?
            .into_iter()
            .enumerate()
            .map(|(k, ty)| Port {
                direction: Direction::In,
                ty,
                subtype: self
                    .origin(id, k)
                    .and_then(|f| self.source_subtype(&self.nodes[&f])),
            })
            .collect();
        let shape = assemble::occupant_shape(n.kind.into(), &(&n.occupant).into())?;
        let outputs = self
            .out_type(n, shape)
            .map(|ty| Port {
                direction: Direction::Out,
                ty,
                subtype: match n.kind {
                    NodeKind::Reroute => self
                        .origin(id, 0)
                        .and_then(|f| self.source_subtype(&self.nodes[&f])),
                    _ => self.source_subtype(n),
                },
            })
            .into_iter()
            .collect();
        Ok(Ports { inputs, outputs })
    }

    /// The subtype a source's out-port carries: that of the field it reads; `None` for any other node.
    fn source_subtype(&self, n: &Node) -> Option<Subtype> {
        assemble::field_subtype(&self.source_field(n)?)
            .ok()
            .map(Into::into)
    }

    /// The field source `n` reads, the one its `field` parameter holds; `None` for any other node, and for a source
    /// with no such parameter.
    pub fn source_field(&self, n: &Node) -> Option<String> {
        if n.kind != NodeKind::Source {
            return None;
        }
        let d = assemble::declaration(n.kind.into(), &(&n.occupant).into()).ok()?;
        let u = d
            .uniforms
            .iter()
            .find(|u| u.ty == assemble::UniformType::Field)?;
        let at = n.params.get(&u.name).and_then(|v| v.first()).copied();
        assemble::source_fields()
            .ok()?
            .into_iter()
            .nth(at.unwrap_or(u.default[0]) as usize)
    }

    /// Applies `f` to a copy and keeps it only if it passes [`StainGraph::check`].
    fn edit(
        &mut self,
        f: impl FnOnce(&mut StainGraph) -> Result<(), GraphError>,
    ) -> Result<(), GraphError> {
        let mut next = self.clone();
        f(&mut next)?;
        next.check()?;
        *self = next;
        Ok(())
    }

    /// Whether the graph is one: each node's occupant one its slot takes, each param a value of its schema; each
    /// wire into an in-port its target has, its type and the backbone kept; acyclic; and it lowers, so one combiner and
    /// one `OUT` and the post chain within its bound ([`Stain::new`]).
    pub fn check(&self) -> Result<(), GraphError> {
        for n in self.nodes.values() {
            if n.ramp.is_some() && n.kind != NodeKind::Map {
                return Err(GraphError(format!(
                    "node {} is a {:?}: only a map node has a ramp",
                    n.id.0, n.kind
                )));
            }
            let d = assemble::declaration(n.kind.into(), &(&n.occupant).into())?;
            // A pair's low end is never above its high end.
            for c in &d.described.controls {
                let Some(hi) = &c.pair else { continue };
                let at = |name: &str| {
                    n.params
                        .get(name)
                        .cloned()
                        .or_else(|| {
                            d.uniforms
                                .iter()
                                .find(|u| u.name == name)
                                .map(|u| u.default.clone())
                        })
                        .and_then(|v| v.first().copied())
                };
                if let (Some(a), Some(b)) = (at(&c.uniform), at(hi)) {
                    if a > b {
                        return Err(GraphError(format!(
                            "node {}'s `{}` = {a} is above its pair `{hi}` = {b}",
                            n.id.0, c.uniform
                        )));
                    }
                }
            }
            for (name, value) in &n.params {
                let ok = d
                    .uniforms
                    .iter()
                    .any(|u| &u.name == name && u.admits(value));
                if !ok {
                    return Err(GraphError(format!(
                        "node {}'s param `{name}` = {value:?} is no value of a uniform its occupant declares",
                        n.id.0
                    )));
                }
            }
        }
        for (&(to, port), &from) in &self.wires {
            let (Some(f), Some(t)) = (self.nodes.get(&from), self.nodes.get(&to)) else {
                return Err(GraphError(format!(
                    "a wire {} → {} names no node",
                    from.0, to.0
                )));
            };
            let ports = self.ports(t)?;
            let Some(&ty) = ports.get(port) else {
                return Err(GraphError(format!(
                    "node {} has {} in-port(s); no port {port}",
                    to.0,
                    ports.len()
                )));
            };
            let _ = (f, ty);
        }
        self.lower()?;
        Ok(())
    }

    /// Node `n`'s in-ports. A node that takes any number of inputs (a combiner, a maths node) has one more than its
    /// highest wired port, and at least two, so the next wire has a port to land on.
    fn ports(&self, n: &Node) -> Result<Vec<PortType>, GraphError> {
        let occupant: assemble::Occupant = (&n.occupant).into();
        let d = assemble::declaration(n.kind.into(), &occupant)?;
        let shape = assemble::occupant_shape(n.kind.into(), &occupant)?;
        let wired = self
            .wires
            .range((n.id, 0)..=(n.id, usize::MAX))
            .next_back()
            .map_or(0, |(&(_, port), _)| port + 1);
        Ok(assemble::in_ports(
            n.kind.into(),
            shape,
            &d,
            (wired + 1).max(2),
        ))
    }

    /// The type on node `n`'s out-port: its occupant's, a reroute's the type that arrives at it.
    fn out_type(&self, n: &Node, shape: Option<assemble::Shape>) -> Option<PortType> {
        if n.kind == NodeKind::Reroute {
            let from = self.wires.get(&(n.id, 0))?;
            let f = &self.nodes[from];
            let shape = assemble::occupant_shape(f.kind.into(), &(&f.occupant).into()).ok()?;
            return self.out_type(f, shape);
        }
        assemble::out_type(n.kind.into(), shape)
    }

    /// The wires that do not fit their ports: each a problem on the node it enters, which the assembler reads as
    /// unwired. Never a refusal.
    pub fn problems(&self) -> Result<Vec<assemble::Problem>, GraphError> {
        let (order, stain) = self.lowered()?;
        let _ = order;
        Ok(stain.problems().to_vec())
    }

    /// The node ids in an order every wire runs forward in, each node after the nodes feeding it, ties in id order;
    /// refused on a cycle.
    fn order(&self) -> Result<Vec<NodeId>, GraphError> {
        // `true` on the walk, `false` done.
        fn visit(
            g: &StainGraph,
            id: NodeId,
            state: &mut BTreeMap<NodeId, bool>,
            order: &mut Vec<NodeId>,
        ) -> Result<(), GraphError> {
            match state.get(&id) {
                Some(true) => {
                    return Err(GraphError(format!(
                        "node {} feeds itself: the stain graph is acyclic",
                        id.0
                    )))
                }
                Some(false) => return Ok(()),
                None => {}
            }
            state.insert(id, true);
            for (_, &from) in g.wires.range((id, 0)..=(id, usize::MAX)) {
                visit(g, from, state, order)?;
            }
            state.insert(id, false);
            order.push(id);
            Ok(())
        }
        let (mut state, mut order) = (BTreeMap::new(), Vec::new());
        for &id in self.nodes.keys() {
            visit(self, id, &mut state, &mut order)?;
        }
        Ok(order)
    }

    /// Node `n`'s occupant as the assembler takes it: a node with a baked parameter has the value it holds written into
    /// its code (`render::assemble::params::specialise`), so the field it reads is what the proof, the field set and the
    /// code key see; a node with none is its occupant as it is.
    fn read_fields(&self, n: &Node) -> Result<assemble::Occupant, GraphError> {
        let occupant: assemble::Occupant = (&n.occupant).into();
        let d = assemble::declaration(n.kind.into(), &occupant)?;
        let baked: Vec<&Uniform> = d.uniforms.iter().filter(|u| u.is_baked()).collect();
        let Some(text) = assemble::occupant_source(n.kind.into(), &occupant)? else {
            return Ok(occupant);
        };
        if baked.is_empty() {
            return Ok(occupant);
        }
        let at = |u: &Uniform| {
            n.params
                .get(&u.name)
                .cloned()
                .unwrap_or_else(|| u.default.clone())
        };
        Ok(assemble::Occupant::Custom(assemble::params::specialise(
            &text, &baked, &at,
        )?))
    }

    /// The occupant node `id` is assembled as: a shipped source with parameters baked into its code (a field ramp)
    /// is its made text, what its needs and its measured range are read from, since they follow the parameters; any
    /// other node's occupant as it is.
    pub fn made(&self, id: NodeId) -> Result<Occupant, GraphError> {
        let n = self.nodes.get(&id).ok_or_else(|| no_node(id))?;
        if matches!(n.occupant, Occupant::Field(_) | Occupant::None) {
            return Ok(n.occupant.clone());
        }
        match self.read_fields(n)? {
            assemble::Occupant::Custom(text) => Ok(Occupant::Custom(text)),
            _ => Ok(n.occupant.clone()),
        }
    }

    /// The uniforms node `id`'s block holds as the node is made: [`StainGraph::uniforms`] less the baked ones and the
    /// ones a setting of the node leaves out (a measured range its curve does not read).
    pub fn block(&self, id: NodeId) -> Result<Vec<Uniform>, GraphError> {
        let n = self.nodes.get(&id).ok_or_else(|| no_node(id))?;
        let made = self.read_fields(n)?;
        Ok(assemble::declaration(n.kind.into(), &made)?
            .uniforms
            .into_iter()
            .filter(|u| !u.is_baked())
            .collect())
    }

    /// The graph as the assembler takes it, every node in [`StainGraph::order`], each in-port its feeder's position,
    /// with that order.
    fn lowered(&self) -> Result<(Vec<NodeId>, Stain), GraphError> {
        let order = self.order()?;
        let position = |id: NodeId| order.iter().position(|&o| o == id);
        let mut nodes = Vec::with_capacity(order.len());
        for &id in &order {
            let n = &self.nodes[&id];
            let inputs = (0..self.ports(n)?.len())
                .map(|k| self.wires.get(&(id, k)).and_then(|&f| position(f)))
                .collect::<Vec<_>>();
            nodes.push(assemble::Node {
                kind: n.kind.into(),
                occupant: self.read_fields(n)?,
                inputs,
            });
        }
        Ok((order, Stain::new(nodes)?))
    }

    /// The graph as the assembler takes it, every node ([`StainGraph::lower`]), with each node's id, in the stain's
    /// order: the pipeline cache's node keys, which its per-node last-valid state and its params are kept by.
    pub fn keyed(&self) -> Result<(Vec<NodeId>, Stain), GraphError> {
        self.lowered()
    }

    /// The graph as the assembler takes it ([`Stain`]); it assembles its canonical form.
    pub fn lower(&self) -> Result<Stain, GraphError> {
        Ok(self.lowered()?.1)
    }

    /// The canonical form (lowering contract Part 5; render contract Part 3): the assembler's ([`Stain::canonical`]),
    /// each node with its params.
    pub fn canonical(&self) -> Result<Canonical, GraphError> {
        let (order, stain) = self.lowered()?;
        let form = stain.canonical();
        let nodes = form
            .order()
            .iter()
            .zip(form.stain().nodes())
            .enumerate()
            .map(|(j, (&i, lowered))| {
                let n = &self.nodes[&order[i]];
                // The schema the form's stain parsed at construction, so it is the node's, never a fallback.
                let schema = &form.stain().declaration(j).uniforms;
                let params = schema
                    .iter()
                    .map(|u| {
                        let value = n.params.get(&u.name).unwrap_or(&u.default).clone();
                        (u.name.clone(), value)
                    })
                    .collect();
                CanonicalNode {
                    kind: n.kind,
                    occupant: n.occupant.clone(),
                    inputs: lowered.inputs.clone(),
                    params,
                    ramp: n.ramp.clone(),
                }
            })
            .collect();
        Ok(Canonical { nodes, form })
    }
}

/// A wire into an input that does not take what arrives on it ([`StainGraph::wire_notes`]).
#[derive(Clone, Debug, PartialEq)]
pub struct WireNote {
    pub node: NodeId,
    pub port: usize,
    /// The input's label.
    pub label: String,
    pub got: assemble::declare::Accepts,
    pub accepts: Vec<assemble::declare::Accepts>,
}

/// The first `gradient` uniform node `n`'s code declares: where its custom-stop ramp lives.
fn gradient_uniform(n: &Node) -> Result<Option<Uniform>, GraphError> {
    Ok(assemble::declaration(n.kind.into(), &(&n.occupant).into())?
        .uniforms
        .into_iter()
        .find(|u| matches!(u.ty, assemble::UniformType::Gradient(_))))
}

fn no_node(id: NodeId) -> GraphError {
    GraphError(format!("no node {}", id.0))
}

/// One node of the canonical form: its kind, occupant, the position of the node feeding each in-port (`None` where
/// absent), its uniforms' values, each set value or the schema's default, and its custom-stop ramp where it has one.
#[derive(Clone, Debug, PartialEq)]
pub struct CanonicalNode {
    pub kind: NodeKind,
    pub occupant: Occupant,
    pub inputs: Vec<Option<usize>>,
    pub params: BTreeMap<String, Vec<f64>>,
    pub ramp: Option<Ramp>,
}

/// The canonical form of a stain graph (lowering contract Part 5; render contract Part 3; REQ-RENDER-075): the
/// assembler's form of its lowering ([`assemble::Canonical`]), its live nodes in canonical order, each wired by
/// position, and each node's params. Node ids and the order of construction are not in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Canonical {
    pub nodes: Vec<CanonicalNode>,
    form: assemble::Canonical,
}

impl Canonical {
    /// The form's text, JCS: the fragment key's input ([`assemble::Canonical::text`]). The params are not in it.
    pub fn text(&self) -> String {
        self.form.text()
    }

    /// The form's text, each occupant its code as there, with each node's `params`, its uniforms' values, and a `colour` node's `ramp` where it has one
    /// (colour_composition §9.4), in JCS (gui_state_contract §2, R-318): the render key's graph part.
    pub fn render_text(&self) -> String {
        let nodes: Vec<Value> = self
            .nodes
            .iter()
            .enumerate()
            .map(|(j, n)| {
                // The code, as the fragment key's: whoever wrote it, and its descriptive lines removed, so a label
                // edit re-renders nothing.
                let occupant = match self.form.stain().text(j) {
                    None => Value::Null,
                    Some(code) => json!({ "code": assemble::key_text(code) }),
                };
                let mut node = json!({
                    "kind": Kind::from(n.kind).name(),
                    "occupant": occupant,
                    "inputs": n.inputs,
                    "params": n.params,
                });
                if let Some(ramp) = &n.ramp {
                    node["ramp"] = json!(ramp);
                }
                node
            })
            .collect();
        // Every number here is a position in the graph, far below 2^53, a param, a finite f64 (each value is admitted
        // by its schema), or a ramp's, finite (each ramp is checked), so JCS holds each exactly and the serialisation
        // cannot fail.
        canonical::json_to_string(&json!({ "nodes": nodes }))
            .expect("positions and finite params are JCS numbers")
    }

    /// The fragment key (lowering contract Part 5): the 64-bit FNV-1a hash of [`Canonical::text`]'s UTF-8 bytes.
    pub fn fragment_key(&self) -> u64 {
        self.form.fragment_key()
    }

    /// The render key's graph part (render contract Part 3): the 64-bit FNV-1a hash of [`Canonical::render_text`].
    pub fn render_key(&self) -> u64 {
        ledger::version::fnv1a64(self.render_text().as_bytes())
    }

    /// The form as the assembler's [`Stain`], in canonical order.
    pub fn stain(&self) -> &Stain {
        self.form.stain()
    }
}
