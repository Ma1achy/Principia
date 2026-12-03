//! The stain graph (gui_state_contract §5; render_gui_spec Part II §3, §4, §6, §13; R-64): a free, typed node graph on
//! a fixed backbone. Nodes, their typed ports ([`ports`](super::ports)), the wires and the per-node params, a `colour`
//! node's custom-stop ramp among them ([`Ramp`]), are the stain's data, and serialise with `RenderState` as one value;
//! the canonical form ([`Canonical`]) is what the fragment key and the render key hash (lowering contract Part 5;
//! render contract Part 3; REQ-RENDER-075).
//!
//! Every construction is checked, an edit and a deserialised graph alike ([`StainGraph::check`]): `combiner` and
//! `OUT` are singletons, made by [`StainGraph::new`] and never added or deleted; each wire's out-port type is its
//! in-port's and it keeps the backbone (`render::assemble::check_wire`); an in-port takes one wire, a new one
//! replacing the old (§6); the graph is acyclic; each param is a value of its occupant's `uniformSchema`, and only a
//! `colour` node has a ramp; and the graph lowers ([`StainGraph::lower`]), so the live post chain keeps its bound. A
//! refused edit leaves the graph as it was. The editor's edits, typed and each with its refusal's reason, are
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
use crate::contract::stain::ports::{Direction, Port, Ports, Subtype};
pub use crate::contract::stain::ramp::Ramp;
pub use crate::contract::stain::saved::Pinned;

/// A node's id: stable across edits, and not part of the canonical form.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct NodeId(pub u32);

/// A node kind (render_gui_spec Part II §3.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    Source,
    Colour,
    Brightness,
    Combiner,
    Post,
    Out,
}

impl NodeKind {
    /// The type on the kind's out-port (render_gui_spec Part II §3.1); `OUT` has none.
    pub fn output(self) -> Option<PortType> {
        Kind::from(self).output()
    }
}

impl From<NodeKind> for Kind {
    fn from(k: NodeKind) -> Kind {
        match k {
            NodeKind::Source => Kind::Source,
            NodeKind::Colour => Kind::Colour,
            NodeKind::Brightness => Kind::Brightness,
            NodeKind::Combiner => Kind::Combiner,
            NodeKind::Post => Kind::Post,
            NodeKind::Out => Kind::Out,
        }
    }
}

impl From<Kind> for NodeKind {
    fn from(k: Kind) -> NodeKind {
        match k {
            Kind::Source => NodeKind::Source,
            Kind::Colour => NodeKind::Colour,
            Kind::Brightness => NodeKind::Brightness,
            Kind::Combiner => NodeKind::Combiner,
            Kind::Post => NodeKind::Post,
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
}

/// The serialised form.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Parts {
    nodes: Vec<Node>,
    wires: Vec<Wire>,
}

impl TryFrom<Parts> for StainGraph {
    type Error = GraphError;

    fn try_from(p: Parts) -> Result<StainGraph, GraphError> {
        let mut g = StainGraph {
            nodes: BTreeMap::new(),
            wires: BTreeMap::new(),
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
        Ok(g)
    }
}

impl From<StainGraph> for Parts {
    fn from(g: StainGraph) -> Parts {
        Parts {
            wires: g.wires(),
            nodes: g.nodes.into_values().collect(),
        }
    }
}

impl Default for StainGraph {
    fn default() -> StainGraph {
        StainGraph::new()
    }
}

impl StainGraph {
    /// The backbone alone: the combiner (id 0), the built-in pass-through (M1's), wired to `OUT` (id 1).
    pub fn new() -> StainGraph {
        let node = |id, kind, occupant| Node {
            id,
            kind,
            occupant,
            params: BTreeMap::new(),
            ramp: None,
            lost_fields: BTreeMap::new(),
        };
        let (combiner, out) = (NodeId(0), NodeId(1));
        StainGraph {
            nodes: BTreeMap::from([
                (
                    combiner,
                    node(
                        combiner,
                        NodeKind::Combiner,
                        Occupant::Named(render::registry::PASS_THROUGH.into()),
                    ),
                ),
                (out, node(out, NodeKind::Out, Occupant::None)),
            ]),
            wires: BTreeMap::from([((out, 0), combiner)]),
        }
    }

    /// The graph of `nodes` and `wires`, checked as any graph is ([`StainGraph::check`]): what a text opened as nodes
    /// becomes.
    pub fn from_parts(nodes: Vec<Node>, wires: Vec<Wire>) -> Result<StainGraph, GraphError> {
        StainGraph::try_from(Parts { nodes, wires })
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

    /// Adds a node of `kind` with `occupant`, its id one past the largest in the graph; a combiner or an `OUT` is
    /// refused.
    pub fn add(&mut self, kind: NodeKind, occupant: Occupant) -> Result<NodeId, GraphError> {
        if matches!(kind, NodeKind::Combiner | NodeKind::Out) {
            return Err(GraphError(format!(
                "the {kind:?} is a fixed singleton: it is never added"
            )));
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
                },
            );
            Ok(())
        })?;
        Ok(id)
    }

    /// Adds a copy of node `id`, its kind, occupant, params and ramp, without its wires, its id one past the largest
    /// in the graph; a combiner or an `OUT` is refused.
    pub fn duplicate(&mut self, id: NodeId) -> Result<NodeId, GraphError> {
        let n = self.nodes.get(&id).ok_or_else(|| no_node(id))?;
        if matches!(n.kind, NodeKind::Combiner | NodeKind::Out) {
            return Err(GraphError(format!(
                "the {:?} is a fixed singleton: it is never duplicated",
                n.kind
            )));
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
    fn next_id(&self) -> NodeId {
        NodeId(self.nodes.keys().last().map_or(0, |n| n.0 + 1))
    }

    /// Removes node `id` and its wires; the combiner and `OUT` are refused.
    pub fn remove(&mut self, id: NodeId) -> Result<(), GraphError> {
        if self
            .nodes
            .get(&id)
            .is_some_and(|n| matches!(n.kind, NodeKind::Combiner | NodeKind::Out))
        {
            return Err(GraphError(
                "the combiner and OUT are fixed singletons: never deleted".into(),
            ));
        }
        self.edit(|g| {
            g.nodes.remove(&id).ok_or_else(|| no_node(id))?;
            g.wires.retain(|&(to, _), from| to != id && *from != id);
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
    /// declares are dropped.
    pub fn set_occupant(&mut self, id: NodeId, occupant: Occupant) -> Result<(), GraphError> {
        self.edit(|g| {
            let n = g.nodes.get_mut(&id).ok_or_else(|| no_node(id))?;
            let d = assemble::declaration(n.kind.into(), &(&occupant).into())?;
            let ports = assemble::in_ports(n.kind.into(), &d).len();
            n.occupant = occupant;
            n.params
                .retain(|name, _| d.uniforms.iter().any(|u| &u.name == name));
            g.wires.retain(|&(to, port), _| to != id || port < ports);
            Ok(())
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
            let d = assemble::declaration(n.kind.into(), &(&occupant).into())?;
            let ports = assemble::in_ports(n.kind.into(), &d).len();
            n.occupant = occupant;
            #[cfg(feature = "controls")]
            let keep = crate::contract::stain::folder::probe::lifted(
                crate::contract::stain::folder::probe::Lift::ValuesIgnored,
            );
            #[cfg(not(feature = "controls"))]
            let keep = false;
            if !keep {
                n.params = values.clone();
            }
            g.wires.retain(|&(to, port), _| to != id || port < ports);
            Ok(())
        })
    }

    /// Sets node `id`'s uniform `name` to `value`.
    pub fn set_param(&mut self, id: NodeId, name: &str, value: Vec<f64>) -> Result<(), GraphError> {
        self.edit(|g| {
            let n = g.nodes.get_mut(&id).ok_or_else(|| no_node(id))?;
            #[cfg(feature = "controls")]
            if crate::contract::stain::folder::probe::lifted(
                crate::contract::stain::folder::probe::Lift::SettingIntoSource,
            ) {
                if let Ok(Some(text)) =
                    assemble::occupant_source(n.kind.into(), &(&n.occupant).into())
                {
                    let text = crate::contract::stain::folder::probe::written(&text, name, &value);
                    n.occupant = Occupant::Custom(text);
                }
            }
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

    /// Sets node `id`'s custom-stop ramp, or removes it with `None`; a ramp on any node but a `colour` is refused.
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
            let skip = usize::from(n.kind == NodeKind::Post);
            let Some(input) = port.checked_sub(skip).and_then(|k| d.inputs.get(k)) else {
                continue;
            };
            let Some(line) = d.described.ports.iter().find(|p| p.input == input.name) else {
                continue;
            };
            let Some(got) = self.ports_of(to)?.inputs.get(port).and_then(|p| p.subtype) else {
                continue;
            };
            let word = match got {
                Subtype::Scalar => assemble::declare::Accepts::Scalar,
                Subtype::Vector => assemble::declare::Accepts::Vector,
                Subtype::Categorical => assemble::declare::Accepts::Categorical,
                Subtype::Point(_) => assemble::declare::Accepts::Position,
            };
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

    /// The live post chain (render_gui_spec Part II §4, `… → combiner → (post)* → OUT`): the posts `OUT` reads
    /// through, each feeding the next by its colour in-port, the one nearest the combiner first.
    pub fn chain(&self) -> Vec<NodeId> {
        let mut chain = Vec::new();
        let mut at = self.wires.get(&(self.out(), 0)).copied();
        while let Some(id) = at.filter(|id| self.nodes[id].kind == NodeKind::Post) {
            chain.push(id);
            at = self.wires.get(&(id, 0)).copied();
        }
        chain.reverse();
        chain
    }

    /// Moves post `post` to `position` in the live post chain ([`StainGraph::chain`]), 0 nearest the combiner, and
    /// rewires the chain in its new order: each post fed by the one before it, the first by what fed the chain before,
    /// and `OUT` by the last. One edit, checked as a whole; refused where `post` is not in the chain or `position` is
    /// past its end.
    pub fn reorder(&mut self, post: NodeId, position: usize) -> Result<(), GraphError> {
        let mut chain = self.chain();
        let at = chain
            .iter()
            .position(|&p| p == post)
            .ok_or_else(|| GraphError(format!("node {} is not in the live post chain", post.0)))?;
        if position >= chain.len() {
            return Err(GraphError(format!(
                "the live post chain holds {} post(s); no position {position}",
                chain.len()
            )));
        }
        let head = self.wires.get(&(chain[0], 0)).copied();
        chain.remove(at);
        chain.insert(position, post);
        let out = self.out();
        self.edit(|g| {
            let mut from = head;
            for &p in &chain {
                match from {
                    Some(f) => g.wires.insert((p, 0), f),
                    None => g.wires.remove(&(p, 0)),
                };
                from = Some(p);
            }
            if let Some(last) = from {
                g.wires.insert((out, 0), last);
            }
            Ok(())
        })
    }

    /// The `OUT` node's id: a checked graph holds one `OUT`, and no edit removes it.
    fn out(&self) -> NodeId {
        self.nodes
            .values()
            .find(|n| n.kind == NodeKind::Out)
            .map(|n| n.id)
            .expect("a checked graph holds one OUT")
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
                    .wires
                    .get(&(id, k))
                    .and_then(|f| self.source_subtype(&self.nodes[f])),
            })
            .collect();
        let outputs = n
            .kind
            .output()
            .map(|ty| Port {
                direction: Direction::Out,
                ty,
                subtype: self.source_subtype(n),
            })
            .into_iter()
            .collect();
        Ok(Ports { inputs, outputs })
    }

    /// The subtype a source's out-port carries: that of the field its `field` parameter holds (render_gui_spec Part II
    /// §5); `None` for any other node, and for a source with no such parameter.
    fn source_subtype(&self, n: &Node) -> Option<Subtype> {
        if n.kind != NodeKind::Source {
            return None;
        }
        let d = assemble::declaration(n.kind.into(), &(&n.occupant).into()).ok()?;
        let u = d
            .uniforms
            .iter()
            .find(|u| u.ty == assemble::UniformType::Field)?;
        let at = n.params.get(&u.name).and_then(|v| v.first()).copied();
        let name = assemble::source_fields()
            .ok()?
            .into_iter()
            .nth(at.unwrap_or(u.default[0]) as usize)?;
        assemble::field_subtype(&name).ok().map(Into::into)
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
            if n.ramp.is_some() && n.kind != NodeKind::Colour {
                return Err(GraphError(format!(
                    "node {} is a {:?}: only a colour node has a ramp",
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
            assemble::check_wire(f.kind.into(), t.kind.into(), ty)?;
        }
        self.lower()?;
        Ok(())
    }

    fn ports(&self, n: &Node) -> Result<Vec<PortType>, GraphError> {
        let d = assemble::declaration(n.kind.into(), &(&n.occupant).into())?;
        Ok(assemble::in_ports(n.kind.into(), &d))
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
                .collect();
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
